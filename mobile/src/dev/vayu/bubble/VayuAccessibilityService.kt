package dev.vayu.bubble

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.graphics.Path
import android.graphics.Rect
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * In-process AccessibilityService serving the active window hierarchy as XML
 * (bearer-authenticated loopback `/dump` route) and raw framed PCM16 duplex audio (`/audio`).
 */
class VayuAccessibilityService : AccessibilityService() {
    companion object {
        const val BRIDGE_PORT = LocalBridgeServer.BRIDGE_PORT
        private const val MAX_DEPTH = 32
        private const val MAX_NODES = 600

        @Volatile
        var isRunning: Boolean = false
            private set
    }

    override fun onServiceConnected() {
        super.onServiceConnected()
        isRunning = true
        LocalBridgeServer.axDumper = { dumpActiveWindowXml() }
        LocalBridgeServer.gestureRunner = { pts, durationMs -> dispatchStrokeGesture(pts, durationMs) }
        LocalBridgeServer.ensureStarted(this)
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Pull-based via bearer-authenticated loopback :7880 to avoid per-event CPU churn.
    }

    override fun onInterrupt() {}

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        LocalBridgeServer.axDumper = null
        LocalBridgeServer.gestureRunner = null
        isRunning = false
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        LocalBridgeServer.axDumper = null
        LocalBridgeServer.gestureRunner = null
        isRunning = false
        super.onDestroy()
    }

    private fun dispatchStrokeGesture(pts: List<Pair<Float, Float>>, durationMs: Long): Boolean {
        if (pts.isEmpty()) return false
        val path = Path()
        path.moveTo(pts[0].first, pts[0].second)
        if (pts.size == 1) {
            path.lineTo(pts[0].first + 0.5f, pts[0].second + 0.5f)
        } else {
            for (i in 1 until pts.size) {
                path.lineTo(pts[i].first, pts[i].second)
            }
        }
        val clampedMs = durationMs.coerceIn(20L, 4000L)
        val stroke = GestureDescription.StrokeDescription(path, 0L, clampedMs)
        val gesture = GestureDescription.Builder().addStroke(stroke).build()
        val ok = AtomicBoolean(false)
        val done = CountDownLatch(1)
        val dispatched = dispatchGesture(gesture, object : GestureResultCallback() {
            override fun onCompleted(gestureDescription: GestureDescription?) {
                ok.set(true)
                done.countDown()
            }
            override fun onCancelled(gestureDescription: GestureDescription?) {
                ok.set(false)
                done.countDown()
            }
        }, null)
        if (!dispatched) return false
        done.await(clampedMs + 600L, TimeUnit.MILLISECONDS)
        return ok.get()
    }

    private fun dumpActiveWindowXml(): String {
        val root = try {
            rootInActiveWindow
        } catch (_: Exception) {
            null
        } ?: return "<hierarchy rotation=\"0\" />"

        val sb = StringBuilder(4096)
        sb.append("<hierarchy rotation=\"0\">\n")
        val counter = intArrayOf(0)
        try {
            writeNode(root, sb, 0, counter)
        } finally {
            @Suppress("DEPRECATION")
            runCatching { root.recycle() }
        }
        sb.append("</hierarchy>")
        return sb.toString()
    }

    private fun writeNode(node: AccessibilityNodeInfo, sb: StringBuilder, depth: Int, counter: IntArray) {
        if (depth > MAX_DEPTH || counter[0] >= MAX_NODES) return
        if (!node.isVisibleToUser) return
        val rect = Rect()
        node.getBoundsInScreen(rect)
        if (rect.width() <= 0 || rect.height() <= 0) return
        counter[0]++

        val text = escapeXml(node.text?.toString().orEmpty())
        val desc = escapeXml(node.contentDescription?.toString().orEmpty())
        val resId = escapeXml(node.viewIdResourceName.orEmpty())
        val cls = escapeXml(node.className?.toString().orEmpty())

        sb.append("  <node text=\"").append(text)
            .append("\" resource-id=\"").append(resId)
            .append("\" class=\"").append(cls)
            .append("\" content-desc=\"").append(desc)
            .append("\" clickable=\"").append(node.isClickable)
            .append("\" editable=\"").append(node.isEditable)
            .append("\" checkable=\"").append(node.isCheckable)
            .append("\" scrollable=\"").append(node.isScrollable)
            .append("\" enabled=\"").append(node.isEnabled)
            .append("\" bounds=\"[").append(rect.left).append(',').append(rect.top)
            .append("][").append(rect.right).append(',').append(rect.bottom)
            .append("]\" />\n")

        val count = node.childCount
        for (i in 0 until count) {
            if (counter[0] >= MAX_NODES) break
            val child = try {
                node.getChild(i)
            } catch (_: Exception) {
                null
            } ?: continue
            try {
                writeNode(child, sb, depth + 1, counter)
            } finally {
                @Suppress("DEPRECATION")
                runCatching { child.recycle() }
            }
        }
    }

    private fun escapeXml(s: String): String {
        if (s.isEmpty()) return ""
        return s.replace("&", "&amp;")
            .replace("<", "&lt;")
            .replace(">", "&gt;")
            .replace("\"", "&quot;")
            .replace("\n", " ")
            .replace("\r", "")
    }
}
