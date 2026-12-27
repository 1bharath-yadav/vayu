package dev.vayu.bubble

import android.accessibilityservice.AccessibilityService
import android.graphics.Rect
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo

/**
 * In-process AccessibilityService serving the active window hierarchy as XML
 * (`127.0.0.1:7880/dump`) and raw framed PCM16 duplex audio (`127.0.0.1:7880/audio`).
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
        LocalBridgeServer.ensureStarted(this)
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Pull-based via 127.0.0.1:7880/dump to avoid per-event CPU churn.
    }

    override fun onInterrupt() {}

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        LocalBridgeServer.axDumper = null
        isRunning = false
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        LocalBridgeServer.axDumper = null
        isRunning = false
        super.onDestroy()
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
