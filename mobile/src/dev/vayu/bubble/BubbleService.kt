package dev.vayu.bubble

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.graphics.Color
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
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private var executor: ScheduledExecutorService? = null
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
    private var runtimeId: String = "omp"
    private var expanded: Boolean = false
    private var lastSnapshot: DaemonSnapshot = DaemonSnapshot.offline()

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        startForeground(NOTIF_ID, buildNotification())
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !Settings.canDrawOverlays(this)) {
            stopSelf()
            return
        }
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
        executor?.shutdownNow()
        executor = null
        mainHandler.removeCallbacksAndMessages(null)
        rootView?.let { v -> runCatching { windowManager?.removeView(v) } }
        rootView = null
        super.onDestroy()
    }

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
            .setContentText("Connected target: $endpoint")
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

        val bubbleFrame = FrameLayout(this).apply {
            layoutParams = LinearLayout.LayoutParams(dp(58), dp(58))
        }
        bubbleRing = TextView(this).apply {
            text = "V"
            gravity = Gravity.CENTER
            textSize = 20f
            setTextColor(UiPalette.text)
            background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.slate, dp(3))
            layoutParams = FrameLayout.LayoutParams(dp(56), dp(56), Gravity.CENTER)
        }
        bubbleFrame.addView(bubbleRing)

        workerBadge = TextView(this).apply {
            visibility = View.GONE
            gravity = Gravity.CENTER
            textSize = 10f
            setTextColor(UiPalette.bg)
            background = roundedBg(UiPalette.cyan, dp(999).toFloat())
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

        cardView = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            background = roundedBg(Color.parseColor("#E60F172A"), dp(16).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(dp(260), LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                marginStart = dp(8)
            }
        }

        val topRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        stateDotText = makeLabel("● OFFLINE", 12f, UiPalette.slate, bold = true)
        metaText = makeLabel("$runtimeId · $endpoint", 10f, UiPalette.muted, mono = true)
        topRow.addView(stateDotText, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        topRow.addView(metaText)
        cardView?.addView(topRow)

        bodyText = makeLabel("Connecting...", 12f, UiPalette.text)
        bodyText?.setPadding(0, dp(4), 0, dp(4))
        cardView?.addView(bodyText)

        workersText = makeLabel("", 10f, UiPalette.cyan, mono = true).apply { visibility = View.GONE }
        cardView?.addView(workersText)
        cardView?.addView(spacer(6))

        val btns = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        btns.addView(makeButton("Listen", Color.parseColor("#0284C7")) { sendCommand("listen") }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(4) })
        btns.addView(makeButton("Stop", UiPalette.surfaceAlt, stroke = UiPalette.border) { sendCommand("stop") }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(4) })
        btns.addView(makeButton("Hide", UiPalette.surfaceAlt, stroke = UiPalette.border) { sendCommand("hide") }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(4) })
        btns.addView(makeButton("App", UiPalette.surfaceAlt, UiPalette.cyan, UiPalette.cyan) { openApp() })
        cardView?.addView(btns)
        root.addView(cardView)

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
            y = dp(64)
        }
        params = lp
        rootView = root
        windowManager?.addView(root, lp)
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
            val snap = DaemonClient.send(endpoint, method, token, "btn-$method")
            mainHandler.post { renderSnapshot(snap) }
        }
    }

    private fun renderSnapshot(snap: DaemonSnapshot) {
        lastSnapshot = snap
        val color = UiPalette.stateColor(snap.voice)
        bubbleRing?.background = roundedBg(UiPalette.surface, dp(999).toFloat(), color, dp(3))
        if (snap.workers.isNotEmpty()) {
            workerBadge?.visibility = View.VISIBLE
            workerBadge?.text = snap.workers.size.toString()
        } else {
            workerBadge?.visibility = View.GONE
        }
        stateDotText?.text = "● ${snap.voice}"
        stateDotText?.setTextColor(color)
        metaText?.text = if (snap.online) "$runtimeId · ${snap.latencyMs}ms" else "$runtimeId · $endpoint"
        bodyText?.text = snap.text
        if (snap.workers.isNotEmpty()) {
            workersText?.visibility = View.VISIBLE
            val shown = snap.workers.take(4).joinToString("\n") { "${it.id} (${it.agent}): ${it.status}" }
            val extra = if (snap.workers.size > 4) "\n+${snap.workers.size - 4} more" else ""
            workersText?.text = shown + extra
        } else {
            workersText?.visibility = View.GONE
        }
    }
}
