package dev.vayu.bubble

import android.app.*
import android.content.Context
import android.content.Intent
import android.graphics.*
import android.graphics.drawable.GradientDrawable
import android.os.*
import android.provider.Settings
import android.text.TextUtils
import android.view.*
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.*
import org.json.JSONArray
import org.json.JSONObject
import java.io.*
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.charset.StandardCharsets
import java.util.concurrent.*
import kotlin.math.abs

class BubbleService : Service() {
    private lateinit var windowManager: WindowManager
    private lateinit var layoutParams: WindowManager.LayoutParams
    private lateinit var rootView: LinearLayout
    private lateinit var circleView: TextView
    private lateinit var badgeView: TextView
    private lateinit var cardView: LinearLayout
    private lateinit var dotView: View
    private lateinit var stateView: TextView
    private lateinit var endpointView: TextView
    private lateinit var textView: TextView
    private lateinit var workersView: TextView

    private val mainHandler = Handler(Looper.getMainLooper())
    private var executor: ScheduledExecutorService? = null

    @Volatile private var host = "127.0.0.1"
    @Volatile private var port = 7878
    @Volatile private var token = ""
    @Volatile private var destroyed = false
    private var overlayAdded = false
    private var expanded = false

    private data class Snapshot(val state: String, val phase: String, val text: String, val workers: List<String>)

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(NotificationChannel(CHANNEL_ID, "Vayu Bubble", NotificationManager.IMPORTANCE_LOW))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        loadConnectionConfig(intent)
        startForeground(NOTIFICATION_ID, buildNotification("Watching $host:$port"))
        if (!Settings.canDrawOverlays(this)) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (!overlayAdded) {
            buildOverlay()
            overlayAdded = true
        } else {
            endpointView.text = "$host:$port"
        }
        startPollerIfNeeded()
        executor?.execute { pollState() }
        return START_STICKY
    }

    override fun onDestroy() {
        destroyed = true
        mainHandler.removeCallbacksAndMessages(null)
        executor?.shutdownNow()
        executor = null
        if (overlayAdded) {
            try { windowManager.removeView(rootView) } catch (_: Exception) {}
            overlayAdded = false
        }
        super.onDestroy()
    }

    private fun loadConnectionConfig(intent: Intent?) {
        val prefs = getSharedPreferences(MainActivity.PREFS_NAME, Context.MODE_PRIVATE)
        val saved = MainActivity.parseHostPort(
            prefs.getString(MainActivity.KEY_HOST_PORT, MainActivity.DEFAULT_HOST_PORT) ?: MainActivity.DEFAULT_HOST_PORT,
        )
        host = intent?.getStringExtra(MainActivity.EXTRA_HOST)?.takeIf { it.isNotBlank() } ?: saved?.first ?: "127.0.0.1"
        val intentPort = intent?.getIntExtra(MainActivity.EXTRA_PORT, -1) ?: -1
        port = if (intentPort in 1..65535) intentPort else (saved?.second ?: 7878)
        token = intent?.getStringExtra(MainActivity.EXTRA_TOKEN) ?: prefs.getString(MainActivity.KEY_TOKEN, "") ?: ""
    }

    private fun startPollerIfNeeded() {
        if (executor != null) return
        val exec = Executors.newSingleThreadScheduledExecutor { r ->
            Thread(r, "vayu-bubble-net").apply { isDaemon = true }
        }
        exec.scheduleWithFixedDelay({ if (!destroyed) pollState() }, POLL_SECONDS, POLL_SECONDS, TimeUnit.SECONDS)
        executor = exec
    }

    private fun buildOverlay() {
        val density = resources.displayMetrics.density
        rootView = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.TOP or Gravity.START }
        val bubbleHolder = FrameLayout(this).apply { layoutParams = LinearLayout.LayoutParams(dp(62), dp(62)) }
        circleView = TextView(this).apply {
            text = "V"; textSize = 20f; typeface = Typeface.DEFAULT_BOLD; gravity = Gravity.CENTER
            setTextColor(Color.WHITE); elevation = 6f * density; background = circleDrawable(stateColor("OFFLINE"))
            layoutParams = FrameLayout.LayoutParams(dp(56), dp(56), Gravity.BOTTOM or Gravity.START)
        }
        badgeView = TextView(this).apply {
            textSize = 10f; typeface = Typeface.DEFAULT_BOLD; gravity = Gravity.CENTER
            setTextColor(Color.WHITE); minWidth = dp(20); setPadding(dp(5), 0, dp(5), 0)
            elevation = 8f * density; visibility = View.GONE
            background = roundedRect("#0284C7", 10f, "#0F172A", 1)
            layoutParams = FrameLayout.LayoutParams(WRAP_CONTENT, dp(20), Gravity.TOP or Gravity.END)
        }
        bubbleHolder.addView(circleView)
        bubbleHolder.addView(badgeView)
        attachDragAndTap(bubbleHolder)
        cardView = buildCardView().apply { visibility = View.GONE }
        rootView.addView(bubbleHolder)
        rootView.addView(cardView)
        layoutParams = WindowManager.LayoutParams(
            WRAP_CONTENT, WRAP_CONTENT, WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply { gravity = Gravity.TOP or Gravity.START; x = dp(20); y = dp(120) }
        windowManager.addView(rootView, layoutParams)
        applySnapshot(Snapshot("OFFLINE", "offline", "Connecting to $host:$port...", emptyList()))
    }

    private fun buildCardView(): LinearLayout {
        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL; minimumWidth = dp(224)
            background = roundedRect("#E60F172A", 16f, "#334155", 1)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(dp(256), WRAP_CONTENT).apply { marginStart = dp(8) }
        }
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL; setPadding(0, 0, 0, dp(6))
        }
        dotView = View(this).apply {
            background = GradientDrawable().apply { shape = GradientDrawable.OVAL; setColor(stateColor("OFFLINE")) }
            layoutParams = LinearLayout.LayoutParams(dp(8), dp(8)).apply { marginEnd = dp(6) }
        }
        stateView = TextView(this).apply {
            textSize = 12f; typeface = Typeface.DEFAULT_BOLD; setTextColor(Color.parseColor("#F8FAFC"))
            layoutParams = LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f)
        }
        endpointView = TextView(this).apply { text = "$host:$port"; textSize = 10f; setTextColor(Color.parseColor("#64748B")) }
        header.addView(dotView); header.addView(stateView); header.addView(endpointView)

        textView = TextView(this).apply {
            textSize = 12f; maxLines = 3; ellipsize = TextUtils.TruncateAt.END
            setTextColor(Color.parseColor("#CBD5E1")); setPadding(0, 0, 0, dp(6))
        }
        workersView = TextView(this).apply {
            textSize = 11f; setTextColor(Color.parseColor("#94A3B8"))
            setPadding(0, 0, 0, dp(8)); visibility = View.GONE
        }
        val divider = View(this).apply {
            setBackgroundColor(Color.parseColor("#1E293B"))
            layoutParams = LinearLayout.LayoutParams(MATCH_PARENT, dp(1)).apply { bottomMargin = dp(8) }
        }
        val actions = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        actions.addView(actionButton("Listen", "#0369A1", "#38BDF8", true) { sendAction("m2", "listen") })
        actions.addView(actionButton("Stop", "#334155", "#64748B", true) { sendAction("m3", "stop") })
        actions.addView(actionButton("Hide", "#1E293B", "#475569", false) { sendAction("m4", "hide") })
        card.addView(header); card.addView(textView); card.addView(workersView); card.addView(divider); card.addView(actions)
        return card
    }

    private fun actionButton(label: String, fill: String, stroke: String, trailingGap: Boolean, onClick: () -> Unit): Button =
        Button(this).apply {
            text = label; isAllCaps = false; textSize = 11f; typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.parseColor("#F8FAFC")); background = roundedRect(fill, 10f, stroke, 1)
            setPadding(dp(4), 0, dp(4), 0); minHeight = 0; minimumHeight = 0
            layoutParams = LinearLayout.LayoutParams(0, dp(32), 1f).apply { if (trailingGap) marginEnd = dp(4) }
            setOnClickListener { onClick() }
        }

    private fun attachDragAndTap(target: View) {
        val touchSlop = ViewConfiguration.get(this).scaledTouchSlop
        var startX = 0; var startY = 0; var rawStartX = 0f; var rawStartY = 0f; var dragging = false
        target.setOnTouchListener { _, event ->
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    startX = layoutParams.x; startY = layoutParams.y; rawStartX = event.rawX; rawStartY = event.rawY
                    dragging = false; true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = (event.rawX - rawStartX).toInt(); val dy = (event.rawY - rawStartY).toInt()
                    if (!dragging && (abs(dx) > touchSlop || abs(dy) > touchSlop)) dragging = true
                    if (dragging && overlayAdded) {
                        val metrics = resources.displayMetrics
                        layoutParams.x = (startX + dx).coerceIn(0, (metrics.widthPixels - rootView.width).coerceAtLeast(0))
                        layoutParams.y = (startY + dy).coerceIn(0, (metrics.heightPixels - rootView.height).coerceAtLeast(0))
                        windowManager.updateViewLayout(rootView, layoutParams)
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    if (!dragging) {
                        expanded = !expanded
                        cardView.visibility = if (expanded) View.VISIBLE else View.GONE
                        if (expanded) {
                            val maxX = (resources.displayMetrics.widthPixels - dp(326)).coerceAtLeast(0)
                            if (layoutParams.x > maxX) layoutParams.x = maxX
                            if (overlayAdded) windowManager.updateViewLayout(rootView, layoutParams)
                            executor?.execute { pollState() }
                        }
                    }
                    true
                }
                else -> false
            }
        }
    }

    private fun pollState() {
        val resp = sendRpc("m1", "state") ?: return postSnapshot(
            Snapshot("OFFLINE", "offline", "Daemon unreachable ($host:$port)", emptyList()),
        )
        postSnapshot(parseStateResponse(resp))
    }

    private fun sendAction(id: String, method: String) {
        executor?.execute {
            val resp = sendRpc(id, method)
            when {
                resp == null -> postSnapshot(Snapshot("OFFLINE", "offline", "$method failed: daemon unreachable", emptyList()))
                !resp.optBoolean("ok", false) ->
                    postSnapshot(Snapshot("ERROR", "error", optText(resp.optJSONObject("error"), "message").ifEmpty { "$method rejected" }, emptyList()))
                else -> pollState()
            }
        }
    }

    private fun sendRpc(id: String, method: String): JSONObject? {
        val payload = JSONObject().apply {
            put("id", id); put("method", method); put("params", JSONObject())
            if (token.isNotEmpty()) put("token", token)
        }
        return try {
            Socket().use { sock ->
                sock.connect(InetSocketAddress(host, port), TIMEOUT_MS)
                sock.soTimeout = TIMEOUT_MS
                val writer = OutputStreamWriter(sock.getOutputStream(), StandardCharsets.UTF_8)
                writer.write(payload.toString()); writer.write("\n"); writer.flush()
                BufferedReader(InputStreamReader(sock.getInputStream(), StandardCharsets.UTF_8)).readLine()?.let { JSONObject(it) }
            }
        } catch (_: Exception) { null }
    }

    private fun parseStateResponse(resp: JSONObject): Snapshot {
        if (!resp.optBoolean("ok", false)) {
            return Snapshot("ERROR", "error", optText(resp.optJSONObject("error"), "message").ifEmpty { "RPC error" }, emptyList())
        }
        val result = resp.optJSONObject("result") ?: JSONObject()
        val state = optText(result, "voice").ifEmpty { optText(result, "state").ifEmpty { "IDLE" } }.uppercase()
        val phase = optText(result, "phase").ifEmpty { state.lowercase() }
        return Snapshot(state, phase, optText(result, "text"), parseWorkers(result.optJSONArray("workers")))
    }

    private fun parseWorkers(arr: JSONArray?): List<String> {
        if (arr == null || arr.length() == 0) return emptyList()
        return (0 until arr.length()).mapNotNull { i ->
            val node = arr.optJSONObject(i) ?: return@mapNotNull null
            val label = optText(node, "agent").ifEmpty { optText(node, "id").ifEmpty { "worker" } }
            val status = optText(node, "status")
            if (status.isNotEmpty()) "$label ($status)" else label
        }
    }

    private fun optText(obj: JSONObject?, key: String): String =
        if (obj == null || !obj.has(key) || obj.isNull(key)) "" else obj.optString(key, "")

    private fun postSnapshot(snap: Snapshot) {
        mainHandler.post { if (!destroyed && overlayAdded) applySnapshot(snap) }
    }

    private fun applySnapshot(snap: Snapshot) {
        val color = stateColor(snap.state)
        circleView.background = circleDrawable(color)
        dotView.background = GradientDrawable().apply { shape = GradientDrawable.OVAL; setColor(color) }
        val suffix = if (snap.phase.isNotEmpty() && !snap.phase.equals(snap.state, ignoreCase = true)) " · ${snap.phase}" else ""
        stateView.text = "${snap.state}$suffix"
        endpointView.text = "$host:$port"
        textView.text = snap.text.ifEmpty { "Ready" }
        if (snap.workers.isEmpty()) {
            badgeView.visibility = View.GONE; workersView.visibility = View.GONE
        } else {
            badgeView.text = snap.workers.size.toString(); badgeView.visibility = View.VISIBLE
            val shown = snap.workers.take(4).joinToString("\n") { "• $it" }
            val extra = snap.workers.size - 4
            workersView.text = if (extra > 0) "$shown\n+$extra more" else shown
            workersView.visibility = View.VISIBLE
        }
    }

    private fun buildNotification(content: String): Notification {
        val pi = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentTitle("Vayu Bubble").setContentText(content)
            .setOngoing(true).setContentIntent(pi).build()
    }

    private fun stateColor(state: String): Int = Color.parseColor(when (state.uppercase()) {
        "IDLE" -> "#38BDF8"; "LISTENING" -> "#22C55E"; "RECORDING" -> "#EF4444"
        "PROCESSING" -> "#F59E0B"; "SPEAKING" -> "#A855F7"; "ERROR" -> "#F43F5E"
        else -> "#64748B"
    })

    private fun circleDrawable(ringColor: Int): GradientDrawable = GradientDrawable().apply {
        shape = GradientDrawable.OVAL; setColor(Color.parseColor("#0F172A")); setStroke(dp(3), ringColor)
    }

    private fun roundedRect(fill: String, radiusDp: Float, stroke: String, strokeDp: Int): GradientDrawable =
        GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = radiusDp * resources.displayMetrics.density
            setColor(Color.parseColor(fill))
            setStroke(dp(strokeDp), Color.parseColor(stroke))
        }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density + 0.5f).toInt()

    companion object {
        private const val CHANNEL_ID = "vayu_bubble"
        private const val NOTIFICATION_ID = 7878
        private const val TIMEOUT_MS = 2000
        private const val POLL_SECONDS = 2L
    }
}
