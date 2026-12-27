package dev.vayu.bubble

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.Settings
import android.speech.SpeechRecognizer
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowManager
import android.view.animation.OvershootInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit
import kotlin.math.abs

/**
 * Floating duplex voice bubble styled after `omarchy-automation`'s `ChakraCore.qml`:
 * - 12-lobe fluid animated orb (glows/spins/breathes by voice state)
 * - Card shows ONLY user transcript and agent reply (+ waveform while active)
 * - Tapping the orb toggles a sleek 2-option control pill: Start/Stop duplex & Quit
 */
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
    private var orbView: ChakraOrbView? = null
    private var workerBadge: TextView? = null
    private var cardView: LinearLayout? = null
    private var waveRow: LinearLayout? = null
    private var waveView: VoiceWaveView? = null
    private var userText: TextView? = null
    private var replyText: TextView? = null
    private var menuRow: LinearLayout? = null
    private var toggleBtn: TextView? = null

    private var endpoint: String = DaemonClient.DEFAULT_ENDPOINT
    private var token: String = ""
    private var runtimeId: String = "codex"
    private var menuOpen: Boolean = false
    private var duplexActive: Boolean = false
    private var liveModeActive: Boolean = false
    private var lastSnapshot: DaemonSnapshot = DaemonSnapshot.offline()
    private val pendingVoiceParts = mutableListOf<String>()
    private var pendingVoiceFlush: Runnable? = null
    private var pendingReopenListen: Runnable? = null
    private var lastSpeechActivityMs: Long = 0L
    private var duplexRetryMs: Long = 500L
    private var consecutiveErrors: Int = 0

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            startForeground(NOTIF_ID, buildNotification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIF_ID, buildNotification())
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !Settings.canDrawOverlays(this)) {
            stopSelf()
            return
        }
        voiceEngine = VoiceEngine(this)
        LocalBridgeServer.ensureStarted(this)
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        attachOverlay()
        startPolling()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        intent?.getStringExtra(EXTRA_ENDPOINT)?.takeIf { it.isNotBlank() }?.let { endpoint = it }
        intent?.getStringExtra(EXTRA_TOKEN)?.let { token = it }
        intent?.getStringExtra(EXTRA_RUNTIME)?.takeIf { it.isNotBlank() }?.let { runtimeId = it }
        return START_STICKY
    }

    override fun onDestroy() {
        stopDuplex(notifyDaemon = false)
        LocalBridgeServer.stopIfOwned()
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
    private fun activeTts(): String {
        val raw = prefs().getString(MainActivity.KEY_TTS, "android") ?: "android"
        return if (raw == "termux") "android" else raw
    }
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
            .setContentText("Tap orb for Start/Stop or Quit")
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentIntent(pi)
            .setOngoing(true)
            .build()
    }

    private fun attachOverlay() {
        val touchSlop = ViewConfiguration.get(this).scaledTouchSlop
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.BOTTOM or Gravity.END
        }

        // Left floating stack: transcript/response card (no clutter!) + 2-button orb menu
        val sideStack = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.END
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                marginEnd = dp(10)
            }
        }

        // Borderless translucent pill mirroring `omarchy-automation` Style.qml (alpha 0.90, border.width: 0).
        // Stays GONE until actual user transcript, agent reply, or error text exists.
        cardView = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            background = roundedBg(android.graphics.Color.parseColor("#E620201F"), dp(22).toFloat())
            setPadding(dp(14), dp(9), dp(14), dp(9))
            elevation = dp(6).toFloat()
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT,
            )
        }
        waveView = VoiceWaveView(this)
        waveRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            visibility = View.GONE
            setPadding(0, 0, 0, dp(3))
            addView(waveView, LinearLayout.LayoutParams(dp(44), dp(16)))
        }
        cardView?.addView(waveRow)

        userText = makeLabel("", 12f, UiPalette.muted).apply {
            visibility = View.GONE
            maxWidth = dp(260)
            maxLines = 3
            ellipsize = TextUtils.TruncateAt.END
            setPadding(0, 0, 0, dp(2))
        }
        cardView?.addView(userText)

        replyText = makeLabel("", 13f, UiPalette.text).apply {
            visibility = View.GONE
            maxWidth = dp(260)
            maxLines = 6
            ellipsize = TextUtils.TruncateAt.END
        }
        cardView?.addView(replyText)
        sideStack.addView(cardView)

        // Compact 2-option menu shown only when orb is tapped: [Start/Stop] [Quit]
        menuRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            visibility = View.GONE
            background = roundedBg(UiPalette.bg, dp(999).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(5), dp(5), dp(5), dp(5))
            elevation = dp(8).toFloat()
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        }
        toggleBtn = TextView(this).apply {
            text = "Start"
            textSize = 13f
            setTextColor(UiPalette.ink)
            typeface = android.graphics.Typeface.create(android.graphics.Typeface.DEFAULT, android.graphics.Typeface.BOLD)
            background = roundedBg(UiPalette.white, dp(999).toFloat())
            setPadding(dp(16), dp(8), dp(16), dp(8))
            setOnClickListener {
                if (duplexActive) stopDuplex(notifyDaemon = true) else startDuplex()
                setMenuOpen(false)
            }
        }
        val quitBtn = TextView(this).apply {
            text = "Quit"
            textSize = 13f
            setTextColor(UiPalette.red)
            typeface = android.graphics.Typeface.create(android.graphics.Typeface.DEFAULT, android.graphics.Typeface.BOLD)
            background = roundedBg(UiPalette.surfaceAlt, dp(999).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(16), dp(8), dp(16), dp(8))
            setOnClickListener {
                stopDuplex(notifyDaemon = true)
                stopSelf()
            }
        }
        menuRow?.addView(toggleBtn, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
            marginEnd = dp(6)
        })
        menuRow?.addView(quitBtn)
        sideStack.addView(menuRow)
        root.addView(sideStack)

        // 12-lobe fluid animated Chakra orb
        val bubbleFrame = FrameLayout(this).apply {
            layoutParams = LinearLayout.LayoutParams(dp(60), dp(60))
        }
        orbView = ChakraOrbView(this).apply {
            layoutParams = FrameLayout.LayoutParams(dp(58), dp(58), Gravity.CENTER)
        }
        bubbleFrame.addView(orbView)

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
                    if (!dragging) {
                        bubbleFrame.animate().scaleX(0.92f).scaleY(0.92f).setDuration(80).withEndAction {
                            bubbleFrame.animate().scaleX(1f).scaleY(1f).setInterpolator(OvershootInterpolator(2.2f)).setDuration(180).start()
                        }.start()
                        setMenuOpen(!menuOpen)
                    }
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

    private fun refreshLayout() {
        rootView?.let { v -> params?.let { p -> runCatching { windowManager?.updateViewLayout(v, p) } } }
    }

    private fun animateShow(view: View?) {
        if (view == null) return
        view.animate().cancel()
        if (view.visibility != View.VISIBLE || view.alpha < 0.99f) {
            if (view.visibility != View.VISIBLE) {
                view.alpha = 0f
                view.scaleX = 0.94f
                view.scaleY = 0.94f
                view.visibility = View.VISIBLE
            }
            view.animate()
                .alpha(1f)
                .scaleX(1f)
                .scaleY(1f)
                .setDuration(180)
                .setInterpolator(android.view.animation.DecelerateInterpolator(1.8f))
                .start()
        }
        refreshLayout()
    }

    private fun animateHide(view: View?) {
        if (view == null || view.visibility == View.GONE) return
        view.animate().cancel()
        view.animate()
            .alpha(0f)
            .scaleX(0.94f)
            .scaleY(0.94f)
            .setDuration(140)
            .withEndAction {
                view.visibility = View.GONE
                refreshLayout()
            }
            .start()
    }

    private fun setMenuOpen(open: Boolean) {
        menuOpen = open
        toggleBtn?.text = if (duplexActive) "Stop" else "Start"
        toggleBtn?.setTextColor(if (duplexActive) UiPalette.white else UiPalette.ink)
        toggleBtn?.background = roundedBg(if (duplexActive) UiPalette.accent else UiPalette.white, dp(999).toFloat())
        if (open) animateShow(menuRow) else animateHide(menuRow)
    }

    private fun updateCard(user: String? = null, reply: String? = null, waveColor: Int? = null, pulse: Boolean = false) {
        if (user != null) {
            userText?.text = user
            userText?.visibility = if (user.isNotBlank()) View.VISIBLE else View.GONE
        }
        if (reply != null) {
            replyText?.text = reply
            replyText?.visibility = if (reply.isNotBlank()) View.VISIBLE else View.GONE
        }
        if (waveColor != null) {
            waveRow?.visibility = View.VISIBLE
            waveView?.start(waveColor, pulse)
        } else {
            waveView?.stop()
            waveRow?.visibility = View.GONE
        }
        // Mirror HudState.qml `pillVisible`: show text pill ONLY for real transcript, reply, or error text.
        val hasText = !userText?.text.isNullOrBlank() || !replyText?.text.isNullOrBlank()
        if (hasText) {
            animateShow(cardView)
        } else {
            waveView?.stop()
            waveRow?.visibility = View.GONE
            animateHide(cardView)
        }
    }

    private fun cancelPendingVoice() {
        pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
        pendingVoiceFlush = null
        pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
        pendingReopenListen = null
        pendingVoiceParts.clear()
    }

    private fun startDuplex() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M &&
            checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED
        ) {
            orbView?.setState("error")
            updateCard(user = "", reply = "Grant mic permission in Vayu app.")
            return
        }
        val p = prefs()
        val liveEndpoint = p.getString(MainActivity.KEY_ENDPOINT, endpoint)?.ifBlank { endpoint } ?: endpoint
        val liveToken = p.getString(MainActivity.KEY_TOKEN, token) ?: token
        LocalBridgeServer.ensureStarted(this)
        duplexActive = true
        toggleBtn?.text = "Stop"
        orbView?.setState("thinking")
        executor?.execute {
            val cfg = DaemonClient.fetchLiveConfig(liveEndpoint, liveToken)
            val gemStatus = cfg?.keys?.optString("GEMINI_API_KEY", "unset").orEmpty()
            val ovStatus = cfg?.keys?.optString("VAYU_LIVE_API_KEY", "unset").orEmpty()
            val hasKey = gemStatus != "unset" && gemStatus.isNotBlank() || ovStatus != "unset" && ovStatus.isNotBlank()
            if (cfg != null && cfg.featureLiveWs && (hasKey || cfg.running)) {
                val (ok, msg) = DaemonClient.liveStart(liveEndpoint, liveToken)
                mainHandler.post {
                    if (!duplexActive) return@post
                    if (ok) {
                        liveModeActive = true
                        orbView?.setState("listening")
                        updateCard(user = "", reply = msg, waveColor = UiPalette.green, pulse = true)
                    } else {
                        duplexActive = false
                        liveModeActive = false
                        toggleBtn?.text = "Start"
                        orbView?.setState("error")
                        updateCard(user = "", reply = msg, waveColor = null)
                    }
                }
                return@execute
            }
            mainHandler.post {
                if (!duplexActive) return@post
                if (voiceEngine?.isSttAvailable() != true) {
                    duplexActive = false
                    toggleBtn?.text = "Start"
                    orbView?.setState("error")
                    updateCard(user = "", reply = "SpeechRecognizer unavailable.")
                    return@post
                }
                liveModeActive = false
                lastSpeechActivityMs = System.currentTimeMillis()
                duplexRetryMs = 500L
                startDuplexListen()
            }
        }
    }

    private fun stopDuplex(notifyDaemon: Boolean) {
        val wasLive = liveModeActive
        duplexActive = false
        liveModeActive = false
        cancelPendingVoice()
        voiceEngine?.stopListening()
        voiceEngine?.stopSpeaking()
        orbView?.setState("standby")
        waveView?.stop()
        waveRow?.visibility = View.GONE
        toggleBtn?.text = "Start"
        userText?.text = ""
        userText?.visibility = View.GONE
        replyText?.text = ""
        replyText?.visibility = View.GONE
        animateHide(cardView)
        if (notifyDaemon) {
            val p = prefs()
            val liveEndpoint = p.getString(MainActivity.KEY_ENDPOINT, endpoint)?.ifBlank { endpoint } ?: endpoint
            val liveToken = p.getString(MainActivity.KEY_TOKEN, token) ?: token
            executor?.execute {
                if (wasLive) {
                    DaemonClient.liveStop(liveEndpoint, liveToken)
                }
                DaemonClient.send(liveEndpoint, "stop", liveToken, "bubble-stop", agent = activeAgent())
            }
        }
    }

    private fun scheduleDuplexReopen(delayMs: Long) {
        pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
        if (!duplexActive) return
        if (System.currentTimeMillis() - lastSpeechActivityMs >= VoiceEngine.IDLE_AUTO_STOP_MS) {
            stopDuplex(notifyDaemon = true)
            return
        }
        val reopen = Runnable {
            if (duplexActive && pendingVoiceFlush == null) startDuplexListen()
        }
        pendingReopenListen = reopen
        mainHandler.postDelayed(reopen, delayMs)
    }

    private fun startDuplexListen() {
        if (!duplexActive) return
        if (System.currentTimeMillis() - lastSpeechActivityMs >= VoiceEngine.IDLE_AUTO_STOP_MS) {
            stopDuplex(notifyDaemon = true)
            return
        }
        pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
        pendingReopenListen = null
        orbView?.setState("listening")
        if (pendingVoiceParts.isEmpty()) {
            // Orb alone communicates listening state; keep text pill hidden until words arrive.
            updateCard(user = "", reply = "", waveColor = null)
        }
        val lang = activeLang()
        voiceEngine?.startListeningAndroid(
            lang,
            onResult = { heard -> mainHandler.post {
                if (!duplexActive) return@post
                lastSpeechActivityMs = System.currentTimeMillis()
                duplexRetryMs = 500L
                consecutiveErrors = 0
                val lower = heard.trim().lowercase()
                if (lower in setOf("stop", "cancel", "abort", "exit")) {
                    stopDuplex(notifyDaemon = true)
                    return@post
                }
                pendingVoiceParts.add(heard.trim())
                scheduleFlush()
                val reopen = Runnable {
                    if (duplexActive && pendingVoiceFlush != null) startDuplexListen()
                }
                pendingReopenListen = reopen
                mainHandler.postDelayed(reopen, 450L)
            }},
            onStatus = { status -> mainHandler.post {
                if (duplexActive && status == "Listening…") {
                    duplexRetryMs = 500L
                    consecutiveErrors = 0
                }
            }},
            onErrorCode = { code, label -> mainHandler.post {
                if (!duplexActive) return@post
                if (VoiceEngine.isFatalSttError(code)) {
                    orbView?.setState("error")
                    updateCard(reply = label)
                    duplexActive = false
                    toggleBtn?.text = "Start"
                    return@post
                }
                // Never auto-stop on transient silence/client/server/busy errors; retry until Stop or 15 min idle.
                if (pendingVoiceFlush == null) {
                    val isSilence = code == SpeechRecognizer.ERROR_NO_MATCH || code == SpeechRecognizer.ERROR_SPEECH_TIMEOUT
                    if (!isSilence) {
                        consecutiveErrors += 1
                        if (consecutiveErrors >= 3) {
                            orbView?.setState("error")
                            updateCard(reply = label)
                        }
                    } else {
                        consecutiveErrors = 0
                    }
                    val wait = duplexRetryMs
                    duplexRetryMs = (duplexRetryMs * 3L / 2L).coerceAtMost(2000L)
                    scheduleDuplexReopen(wait)
                }
            }},
            onPartial = { partial -> mainHandler.post {
                if (!duplexActive) return@post
                lastSpeechActivityMs = System.currentTimeMillis()
                duplexRetryMs = 500L
                consecutiveErrors = 0
                val combined = (pendingVoiceParts + partial).joinToString(" ")
                updateCard(user = combined, waveColor = UiPalette.green, pulse = false)
                if (pendingVoiceFlush != null) scheduleFlush()
            }},
            onRms = { db ->
                orbView?.setRmsDb(db)
                waveView?.setRmsDb(db)
            },
        )
    }

    private fun scheduleFlush() {
        pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
        val combined = pendingVoiceParts.joinToString(" ")
        orbView?.setState("waiting")
        updateCard(user = combined, reply = "", waveColor = UiPalette.mint, pulse = true)
        val flush = Runnable {
            val prompt = pendingVoiceParts.joinToString(" ").trim()
            cancelPendingVoice()
            voiceEngine?.stopListening()
            if (prompt.isNotEmpty()) dispatchPrompt(prompt)
        }
        pendingVoiceFlush = flush
        mainHandler.postDelayed(flush, TRANSCRIPT_WAIT_MS)
    }

    private fun dispatchPrompt(prompt: String) {
        val p = prefs()
        val liveEndpoint = p.getString(MainActivity.KEY_ENDPOINT, endpoint)?.ifBlank { endpoint } ?: endpoint
        val liveToken = p.getString(MainActivity.KEY_TOKEN, token) ?: token
        val liveProjectId = p.getString(MainActivity.KEY_ACTIVE_PROJECT, "").orEmpty()
        val agent = activeAgent()
        orbView?.setState("thinking")
        updateCard(user = prompt, reply = "", waveColor = UiPalette.mint, pulse = true)
        executor?.execute {
            val res = DaemonClient.sendPrompt(liveEndpoint, prompt, agent, liveToken, projectId = liveProjectId)
            mainHandler.post {
                if (res.snapshot.online) lastSnapshot = res.snapshot
                if (res.ok) {
                    orbView?.setState("speaking")
                    updateCard(user = prompt, reply = res.reply.take(280), waveColor = UiPalette.accent, pulse = true)
                    speakReply(res.reply) {
                        mainHandler.postDelayed({
                            if (duplexActive) {
                                lastSpeechActivityMs = System.currentTimeMillis()
                                startDuplexListen()
                            } else {
                                orbView?.setState("standby")
                                updateCard(user = "", reply = "", waveColor = null)
                            }
                        }, 350L)
                    }
                } else {
                    orbView?.setState("error")
                    updateCard(user = prompt, reply = res.reply.take(220), waveColor = null)
                    if (duplexActive) {
                        mainHandler.postDelayed({ if (duplexActive) startDuplexListen() }, 1500L)
                    }
                }
            }
        }
    }

    private fun speakReply(text: String, onDone: () -> Unit) {
        val p = prefs()
        val tts = activeTts()
        val model = p.getString(MainActivity.KEY_TTS_MODEL, null)
        val lang = activeLang()
        val liveEndpoint = p.getString(MainActivity.KEY_ENDPOINT, endpoint)?.ifBlank { endpoint } ?: endpoint
        val daemonHost = DaemonClient.parseHostPort(liveEndpoint)?.first ?: "127.0.0.1"
        voiceEngine?.speakConfigured(
            text = text.take(400),
            provider = tts,
            model = model,
            langTag = lang,
            sarvamKey = activeSarvamKey(),
            daemonHost = daemonHost,
            onStatus = { msg -> mainHandler.post {
                if (msg.contains("missing") || msg.contains("isn't playable") || msg.contains("unreachable") || msg.contains("failed")) {
                    updateCard(reply = msg, waveColor = null)
                }
            }},
            onDone = onDone,
        )
    }

    private fun startPolling() {
        executor = Executors.newSingleThreadScheduledExecutor().also { exec ->
            exec.scheduleWithFixedDelay({
                val snap = DaemonClient.send(endpoint, "state", token, "poll")
                mainHandler.post {
                    lastSnapshot = snap
                    if (liveModeActive && snap.online) {
                        val vs = snap.voice.lowercase()
                        when {
                            vs.contains("speak") -> orbView?.setState("speaking")
                            vs.contains("listen") -> orbView?.setState("listening")
                            vs.contains("idle") -> {
                                if (snap.text.contains("no audio", ignoreCase = true)) {
                                    orbView?.setState("error")
                                    updateCard(reply = snap.text, waveColor = null)
                                }
                            }
                        }
                    }
                    if (snap.workers.isNotEmpty()) {
                        workerBadge?.visibility = View.VISIBLE
                        workerBadge?.text = snap.workers.size.toString()
                    } else {
                        workerBadge?.visibility = View.GONE
                    }
                }
            }, 0L, 3L, TimeUnit.SECONDS)
        }
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()
}
