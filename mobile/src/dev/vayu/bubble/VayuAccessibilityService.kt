package dev.vayu.bubble

import android.accessibilityservice.AccessibilityService
import android.graphics.Rect
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket

/**
 * In-process AccessibilityService serving the active window hierarchy as XML
 * over loopback IPv4 (`127.0.0.1:7880/dump`) for sub-30 ms hybrid grounding in `vayu observe`.
 */
class VayuAccessibilityService : AccessibilityService() {
    companion object {
        const val BRIDGE_PORT = 7880
        private const val MAX_DEPTH = 32
        private const val MAX_NODES = 600

        @Volatile
        var isRunning: Boolean = false
            private set
    }

    private var serverSocket: ServerSocket? = null
    private var serverThread: Thread? = null

    override fun onServiceConnected() {
        super.onServiceConnected()
        isRunning = true
        startLoopbackServer()
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Pull-based via 127.0.0.1:7880/dump to avoid per-event CPU churn.
    }

    override fun onInterrupt() {}

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        stopLoopbackServer()
        isRunning = false
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        stopLoopbackServer()
        isRunning = false
        super.onDestroy()
    }

    private fun startLoopbackServer() {
        stopLoopbackServer()
        isRunning = true
        val thread = Thread {
            try {
                // Explicit IPv4 bind so Termux/Rust connects cleanly to 127.0.0.1 (avoids Android IPv6 ::1-only bind).
                val ss = ServerSocket(BRIDGE_PORT, 4, InetAddress.getByName("127.0.0.1"))
                serverSocket = ss
                while (isRunning && !ss.isClosed) {
                    val sock = try {
                        ss.accept()
                    } catch (_: Exception) {
                        break
                    }
                    handleClient(sock)
                }
            } catch (_: Exception) {
                // Port unavailable or service shutting down.
            }
        }
        thread.isDaemon = true
        thread.name = "vayu-ax-bridge"
        serverThread = thread
        thread.start()
    }

    private fun stopLoopbackServer() {
        runCatching { serverSocket?.close() }
        serverSocket = null
        serverThread = null
    }

    private fun handleClient(sock: Socket) {
        sock.use { s ->
            runCatching {
                s.soTimeout = 1000
                val reader = BufferedReader(InputStreamReader(s.getInputStream(), Charsets.UTF_8))
                val requestLine = reader.readLine() ?: return
                val path = requestLine.split(' ').getOrNull(1)?.substringBefore('?') ?: "/"
                val (status, contentType, body) = when (path) {
                    "/health" -> Triple("200 OK", "application/json", """{"ok":true,"service":"ax"}""")
                    "/dump" -> {
                        val xml = dumpActiveWindowXml()
                        Triple("200 OK", "application/xml; charset=utf-8", xml)
                    }
                    else -> Triple("404 Not Found", "text/plain", "not found")
                }
                val bodyBytes = body.toByteArray(Charsets.UTF_8)
                val headers = "HTTP/1.1 $status\r\nContent-Type: $contentType\r\nContent-Length: ${bodyBytes.size}\r\nConnection: close\r\n\r\n"
                val out = s.getOutputStream()
                out.write(headers.toByteArray(Charsets.US_ASCII))
                out.write(bodyBytes)
                out.flush()
            }
        }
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
