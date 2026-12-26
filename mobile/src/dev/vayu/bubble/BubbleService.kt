package dev.vayu.bubble

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.PixelFormat
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.Settings
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit
import kotlin.math.abs

class BubbleService : Service() {
    companion object {
        const val EXTRA_ENDPOINT = "endpoint"
        const val EXTRA_TOKEN = "token"
        const val EXTRA_RUNTIME = "runtime"
        private const val CHANNEL_ID = "vayu_bubble_channel"
        private const val NOTIF_ID = 7878
        private const val TRANSCRIPT_WAIT_MS = 3000L
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private var executor: ScheduledExecutorService? = null
    private var voiceEngine: VoiceEngine? = null
    private var windowManager: WindowManager? = null
    private var rootView: LinearLayout? = null
    private var params: WindowManager.LayoutParams? = null
    private var bubbleRing: TextView? = null
    private var workerBadge: TextView? = null
    private var cardView: LinearLayout? = null
    private var stateDotText: TextView? = null
    private var metaText: TextView? = null
    private var bodyText: TextView? = null
    private var workersText: TextView? = null

    private var endpoint: String = DaemonClient.DEFAULT_ENDPOINT
    private var token: String = ""
    private var runtimeId: String = "codex"
    private var expanded: Boolean = false
    private var localVoiceBusy: Boolean = false
    private var lastSnapshot: DaemonSnapshot = DaemonSnapshot.offline()
    private val pendingVoiceParts = mutableListOf<String>()
    private var pendingVoiceFlush: Runnable? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        startForeground(NOTIF_ID, buildNotification())
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !Settings.canDrawOverlays(this)) {
            stopSelf()
            return
        }
        voiceEngine = VoiceEngine(this)
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        attachOverlay()
        startPolling()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        intent?.getStringExtra(EXTRA_ENDPOINT)?.takeIf { it.isNotBlank() }?.let { endpoint = it }
        intent?.getStringExtra(EXTRA_TOKEN)?.let { token = it }
        intent?.getStringExtra(EXTRA_RUNTIME)?.takeIf { it.isNotBlank() }?.let { runtimeId = it }
        renderSnapshot(lastSnapshot)
        return START_STICKY
    }

    override fun onDestroy() {
        cancelPendingVoice()
        voiceEngine?.shutdown()
        voiceEngine = null
        executor?.shutdownNow()
        executor = null
        mainHandler.removeCallbacksAndMessages(null)
        rootView?.let { v -> runCatching { windowManager?.removeView(v) } }
        rootView = null
        super.onDestroy()
    }

    private fun prefs() = getSharedPreferences(MainActivity.PREFS, Context.MODE_PRIVATE)

    private fun activeAgent(): String = prefs().getString(MainActivity.KEY_RUNTIME, runtimeId) ?: runtimeId
    private fun activeStt(): String = prefs().getString(MainActivity.KEY_STT, "android") ?: "android"
    private fun activeTts(): String = prefs().getString(MainActivity.KEY_TTS, "android") ?: "android"
    private fun activeLang(): String = prefs().getString(MainActivity.KEY_LANG, "te-IN") ?: "te-IN"
    private fun activeSarvamKey(): String = prefs().getString(MainActivity.KEY_SARVAM_KEY, "") ?: ""

    private fun buildNotification(): Notification {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val mgr = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val ch = NotificationChannel(CHANNEL_ID, "Vayu Bubble", NotificationManager.IMPORTANCE_LOW)
            mgr.createNotificationChannel(ch)
        }
        val pi = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).putExtra("from_bubble", true),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        return builder
            .setContentTitle("Vayu Bubble Active")
            .setContentText("Bridge: $endpoint")
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentIntent(pi)
            .setOngoing(true)
            .build()
    }

    private fun attachOverlay() {
        val touchSlop = ViewConfiguration.get(this).scaledTouchSlop
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }

        cardView = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            background = roundedBg(UiPalette.surface, dp(20).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(14), dp(12), dp(14), dp(12))
            layoutParams = LinearLayout.LayoutParams(dp(296), LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                marginEnd = dp(10)
            }
        }
        val topRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        stateDotText = makeLabel("● Offline", 12f, UiPalette.muted, bold = true)
        metaText = makeLabel("", 10f, UiPalette.muted, mono = true)
        topRow.addView(stateDotText, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        topRow.addView(metaText)
        cardView?.addView(topRow)

        bodyText = makeLabel("Connecting…", 12f, UiPalette.text).apply { setPadding(0, dp(4), 0, dp(4)) }
        cardView?.addView(bodyText)

        workersText = makeLabel("", 10f, UiPalette.green, mono = true).apply { visibility = View.GONE }
        cardView?.addView(workersText)
        cardView?.addView(spacer(6))

        val btns = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        listOf(
            makeButton("Listen", UiPalette.green, UiPalette.white) { onListenClicked() },
            makeButton("Idle", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { onIdleClicked() },
            makeButton("Hide", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { sendCommand("hide") },
            makeButton("Open", UiPalette.white, UiPalette.ink) { openApp() },
        ).forEachIndexed { idx, b ->
            b.setPadding(dp(8), dp(7), dp(8), dp(7))
            b.setSingleLine(true)
            btns.addView(b, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
                if (idx < 3) marginEnd = dp(5)
            })
        }
        cardView?.addView(btns)
        root.addView(cardView)

        val bubbleFrame = FrameLayout(this).apply {
            layoutParams = LinearLayout.LayoutParams(dp(56), dp(56))
        }
        bubbleRing = TextView(this).apply {
            text = "V"
            gravity = Gravity.CENTER
            textSize = 18f
            setTextColor(UiPalette.text)
            background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.border, dp(2))
            layoutParams = FrameLayout.LayoutParams(dp(54), dp(54), Gravity.CENTER)
        }
        bubbleFrame.addView(bubbleRing)

        workerBadge = TextView(this).apply {
            visibility = View.GONE
            gravity = Gravity.CENTER
            textSize = 10f
            setTextColor(UiPalette.ink)
            background = roundedBg(UiPalette.white, dp(999).toFloat())
            layoutParams = FrameLayout.LayoutParams(dp(18), dp(18), Gravity.TOP or Gravity.END)
        }
        bubbleFrame.addView(workerBadge)

        var downX = 0f
        var downY = 0f
        var startWinX = 0
        var startWinY = 0
        var dragging = false
        bubbleFrame.setOnTouchListener { _, ev ->
            val p = params ?: return@setOnTouchListener false
            when (ev.action) {
                MotionEvent.ACTION_DOWN -> {
                    downX = ev.rawX
                    downY = ev.rawY
                    startWinX = p.x
                    startWinY = p.y
                    dragging = false
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = (ev.rawX - downX).toInt()
                    val dy = (ev.rawY - downY).toInt()
                    if (abs(dx) > touchSlop || abs(dy) > touchSlop) dragging = true
                    if (dragging) {
                        p.x = (startWinX - dx).coerceAtLeast(0)
                        p.y = (startWinY - dy).coerceAtLeast(0)
                        runCatching { windowManager?.updateViewLayout(root, p) }
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    if (!dragging) toggleCard()
                    true
                }
                else -> false
            }
        }
        root.addView(bubbleFrame)

        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
        } else {
            @Suppress("DEPRECATION")
            WindowManager.LayoutParams.TYPE_PHONE
        }
        val lp = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            type,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.BOTTOM or Gravity.END
            x = dp(20)
            y = dp(76)
        }
        params = lp
        rootView = root
        windowManager?.addView(root, lp)
    }

    private fun showLocalState(label: String, text: String, color: Int) {
        localVoiceBusy = true
        stateDotText?.text = "● $label"
        stateDotText?.setTextColor(color)
        bubbleRing?.background = roundedBg(UiPalette.surface, dp(999).toFloat(), color, dp(2))
        bodyText?.text = text
    }

    private fun cancelPendingVoice() {
        pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
        pendingVoiceFlush = null
        pendingVoiceParts.clear()
        localVoiceBusy = false
    }

    /** Uses the exact STT/TTS providers configured in the app (not forced to Termux mic). */
    private fun onListenClicked() {
        val stt = activeStt()
        val lang = activeLang()
        when (stt) {
            "android" -> {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M &&
                    checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED
                ) {
                    showLocalState("MIC", "Grant microphone permission inside Vayu app.", UiPalette.amber)
                    return
                }
                if (voiceEngine?.isSttAvailable() != true) {
                    showLocalState("MIC", "Android SpeechRecognizer unavailable. Pick termux/sarvam in Voice tab.", UiPalette.amber)
                    return
                }
                showLocalState("LISTENING", "Listening (android · $lang)…", UiPalette.green)
                voiceEngine?.startListeningAndroid(
                    lang,
                    onResult = { heard -> mainHandler.post { queueVoiceChunk(heard) } },
                    onStatus = { status -> mainHandler.post {
                        if (pendingVoiceParts.isEmpty()) bodyText?.text = status
                        if (status.startsWith("STT error") || status.startsWith("No ")) localVoiceBusy = false
                    }},
                )
            }
            "termux" -> {
                if (TermuxBridge.isTermuxApiInstalled(this)) {
                    showLocalState("LISTENING", "Launched termux-speech-to-text…", UiPalette.green)
                    TermuxBridge.listenViaTermuxApi(this)
                } else {
                    sendCommand("listen")
                }
            }
            else -> {
                if (!lastSnapshot.online) {
                    showLocalState("OFFLINE", "$stt runs on daemon host (offline).", UiPalette.amber)
                } else {
                    sendCommand("listen")
                }
            }
        }
    }

    private fun queueVoiceChunk(chunk: String) {
        val trimmed = chunk.trim()
        if (trimmed.isEmpty()) {
            localVoiceBusy = false
            return
        }
        val lower = trimmed.lowercase()
        if (lower in setOf("stop", "cancel", "abort", "idle")) {
            onIdleClicked()
            return
        }
        pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
        pendingVoiceParts.add(trimmed)
        val combined = pendingVoiceParts.joinToString(" ")
        showLocalState("WAIT 3s", combined, UiPalette.mint)

        val flush = Runnable {
            val prompt = pendingVoiceParts.joinToString(" ").trim()
            pendingVoiceParts.clear()
            pendingVoiceFlush = null
            if (prompt.isNotEmpty()) dispatchPrompt(prompt) else localVoiceBusy = false
        }
        pendingVoiceFlush = flush
        mainHandler.postDelayed(flush, TRANSCRIPT_WAIT_MS)
    }

    private fun dispatchPrompt(prompt: String) {
        val agent = activeAgent()
        showLocalState("THINKING", prompt, UiPalette.mint)
        executor?.execute {
            val res = DaemonClient.sendPrompt(endpoint, prompt, agent, token)
            mainHandler.post {
                localVoiceBusy = false
                if (res.ok) {
                    if (res.snapshot.online) lastSnapshot = res.snapshot
                    stateDotText?.text = "● ${res.agent}"
                    stateDotText?.setTextColor(UiPalette.green)
                    bodyText?.text = res.reply.take(260)
                    speakReply(res.reply)
                } else {
                    stateDotText?.text = "● ERROR"
                    stateDotText?.setTextColor(UiPalette.red)
                    bodyText?.text = res.reply.take(220)
                }
            }
        }
    }

    private fun speakReply(text: String) {
        val tts = activeTts()
        val lang = activeLang()
        val snippet = text.take(400)
        when (tts) {
            "android" -> voiceEngine?.speakAndroid(snippet, lang) {}
            "sarvam" -> {
                val key = activeSarvamKey()
                if (key.isNotBlank()) voiceEngine?.speakSarvam(snippet, key, "bulbul:v4-flash", lang) {}
            }
            "termux" -> if (TermuxBridge.isTermuxApiInstalled(this)) TermuxBridge.speakViaTermuxApi(this, snippet, lang)
        }
    }

    private fun onIdleClicked() {
        cancelPendingVoice()
        sendCommand("stop")
    }

    private fun toggleCard() {
        expanded = !expanded
        cardView?.visibility = if (expanded) View.VISIBLE else View.GONE
        rootView?.let { v -> params?.let { p -> runCatching { windowManager?.updateViewLayout(v, p) } } }
    }

    private fun openApp() {
        val intent = Intent(this, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            putExtra("from_bubble", true)
        }
        startActivity(intent)
        expanded = false
        cardView?.visibility = View.GONE
    }

    private fun startPolling() {
        executor = Executors.newSingleThreadScheduledExecutor().also { exec ->
            exec.scheduleWithFixedDelay({
                val snap = DaemonClient.send(endpoint, "state", token, "poll")
                mainHandler.post { renderSnapshot(snap) }
            }, 0L, 2L, TimeUnit.SECONDS)
        }
    }

    private fun sendCommand(method: String) {
        executor?.execute {
            val snap = DaemonClient.send(endpoint, method, token, "btn-$method", agent = activeAgent())
            mainHandler.post { renderSnapshot(snap) }
        }
    }

    private fun renderSnapshot(snap: DaemonSnapshot) {
        lastSnapshot = snap
        val agent = activeAgent()
        val stt = activeStt()
        val tts = activeTts()
        metaText?.text = "$agent · $stt/$tts"
        if (snap.workers.isNotEmpty()) {
            workerBadge?.visibility = View.VISIBLE
            workerBadge?.text = snap.workers.size.toString()
            workersText?.visibility = View.VISIBLE
            val shown = snap.workers.take(4).joinToString("\n") { "${it.id} (${it.agent}): ${it.status}" }
            val extra = if (snap.workers.size > 4) "\n+${snap.workers.size - 4} more" else ""
            workersText?.text = shown + extra
        } else {
            workerBadge?.visibility = View.GONE
            workersText?.visibility = View.GONE
        }
        if (localVoiceBusy) return
        val color = if (snap.online) UiPalette.stateColor(snap.voice) else UiPalette.border
        bubbleRing?.background = roundedBg(UiPalette.surface, dp(999).toFloat(), color, dp(2))
        stateDotText?.text = if (snap.online) "● ${snap.voice}" else "● Offline"
        stateDotText?.setTextColor(if (snap.online) UiPalette.stateColor(snap.voice) else UiPalette.muted)
        bodyText?.text = snap.text
    }
}
