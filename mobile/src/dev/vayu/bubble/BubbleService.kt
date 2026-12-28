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
        internal const val TRANSCRIPT_WAIT_MS = 3000L
        @Volatile var isRunning: Boolean = false
        @Volatile var instance: BubbleService? = null
    }

    internal val mainHandler = Handler(Looper.getMainLooper())
    internal var executor: ScheduledExecutorService? = null
    internal var voiceEngine: VoiceEngine? = null
    private var windowManager: WindowManager? = null
    private var rootView: LinearLayout? = null
    private var params: WindowManager.LayoutParams? = null
    internal var orbView: ChakraOrbView? = null
    private var workerBadge: TextView? = null
    internal var cardView: LinearLayout? = null
    internal var waveRow: LinearLayout? = null
    internal var waveView: VoiceWaveView? = null
    internal var userText: TextView? = null
    internal var replyText: TextView? = null
    private var menuRow: LinearLayout? = null
    internal var toggleBtn: TextView? = null

    internal var endpoint: String = ""
    internal var token: String = ""
    private var runtimeId: String = "codex"
    private var menuOpen: Boolean = false
    internal var duplexActive: Boolean = false
    internal var liveModeActive: Boolean = false
    internal var lastSnapshot: DaemonSnapshot = DaemonSnapshot.offline()
    internal val pendingVoiceParts = mutableListOf<String>()
    internal var pendingVoiceFlush: Runnable? = null
    internal var pendingReopenListen: Runnable? = null
    internal var lastSpeechActivityMs: Long = 0L
    internal var duplexRetryMs: Long = 500L
    internal var consecutiveErrors: Int = 0

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        LocalBridgeServer.ensureStarted(this)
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
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        attachOverlay()
        startPolling()
        instance = this
        isRunning = true
        VayuAndroidBridge.emitEvent("bubble_state", "{\"active\":true,\"can_draw\":true}")
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        intent?.getStringExtra(EXTRA_ENDPOINT)?.takeIf { it.isNotBlank() }?.let { endpoint = it }
        intent?.getStringExtra(EXTRA_TOKEN)?.let { token = it }
        intent?.getStringExtra(EXTRA_RUNTIME)?.takeIf { it.isNotBlank() }?.let { runtimeId = it }
        return START_STICKY
    }

    override fun onDestroy() {
        stopDuplex(notifyDaemon = false)
        instance = null
        voiceEngine?.shutdown()
        voiceEngine = null
        executor?.shutdownNow()
        executor = null
        mainHandler.removeCallbacksAndMessages(null)
        rootView?.let { v -> runCatching { windowManager?.removeView(v) } }
        rootView = null
        isRunning = false
        VayuAndroidBridge.emitEvent("bubble_state", "{\"active\":false}")
        super.onDestroy()
    }

    /** Pushed by the Rune app (`VayuAndroidBridge` `"bubble_sync"`) so the HUD stays coupled to app state. */
    fun syncFromApp(ep: String?, tok: String?, voice: String?, workerCount: Int?) {
        if (!ep.isNullOrBlank()) endpoint = ep
        if (!tok.isNullOrEmpty()) token = tok
        mainHandler.post {
            if (!duplexActive && !voice.isNullOrBlank()) {
                val vs = voice.lowercase()
                val orbState = when {
                    vs.contains("listen") || vs.contains("record") -> "listening"
                    vs.contains("speak") -> "speaking"
                    vs.contains("process") || vs.contains("think") -> "thinking"
                    vs.contains("wait") -> "waiting"
                    vs.contains("error") -> "error"
                    else -> "standby"
                }
                orbView?.setState(orbState)
            }
            if (workerCount != null) {
                if (workerCount > 0) {
                    workerBadge?.visibility = View.VISIBLE
                    workerBadge?.text = workerCount.toString()
                } else {
                    workerBadge?.visibility = View.GONE
                }
            }
        }
    }

    internal fun prefs() = getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
    internal fun activeAgent(): String = prefs().getString(VayuPrefs.KEY_RUNTIME, runtimeId) ?: runtimeId
    internal fun activeTts(): String {
        val raw = prefs().getString(VayuPrefs.KEY_TTS, "android") ?: "android"
        return if (raw == "termux") "android" else raw
    }
    internal fun activeLang(): String = prefs().getString(VayuPrefs.KEY_LANG, "te-IN") ?: "te-IN"
    internal fun activeSarvamKey(): String = prefs().getString(VayuPrefs.KEY_SARVAM_KEY, "") ?: ""

    private fun buildNotification(): Notification {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val mgr = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val ch = NotificationChannel(CHANNEL_ID, "Vayu Bubble", NotificationManager.IMPORTANCE_LOW)
            mgr.createNotificationChannel(ch)
        }
        val launchIntent = (packageManager.getLaunchIntentForPackage(packageName)
            ?: Intent().setClassName(packageName, "dev.rune.RuneActivity")).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            putExtra("from_bubble", true)
        }
        val pi = PendingIntent.getActivity(
            this,
            0,
            launchIntent,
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

    internal fun animateHide(view: View?) {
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

    internal fun updateCard(user: String? = null, reply: String? = null, waveColor: Int? = null, pulse: Boolean = false) {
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

    private fun startPolling() {
        executor = Executors.newSingleThreadScheduledExecutor().also { exec ->
            exec.scheduleWithFixedDelay({
                val sp = prefs()
                val liveEp = sp.getString(VayuPrefs.KEY_ENDPOINT, "")?.trim().orEmpty()
                val liveTok = sp.getString(VayuPrefs.KEY_TOKEN, "")?.trim().orEmpty()
                // Stay passively synced to the Rune app until paired — never spam local 127.0.0.1:7878.
                if (liveEp.isEmpty() || liveTok.isEmpty()) return@scheduleWithFixedDelay
                endpoint = liveEp
                token = liveTok
                val snap = DaemonClient.send(liveEp, "state", liveTok, "poll")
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
