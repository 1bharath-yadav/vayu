package dev.vayu.bubble

import android.accessibilityservice.AccessibilityService
import android.graphics.Rect
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket

/**
 * In-process AccessibilityService serving the active window hierarchy as XML
 * (`127.0.0.1:7880/dump`) and raw framed PCM16 duplex audio (`127.0.0.1:7880/audio`).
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
                    // Dispatch per-connection so a long-lived /audio duplex stream never blocks /dump or /health.
                    Thread({ handleClient(sock) }, "vayu-ax-conn").apply {
                        isDaemon = true
                        start()
                    }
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
        AudioLoopbackBridge.stopActive()
        runCatching { serverSocket?.close() }
        serverSocket = null
        serverThread = null
    }

    /** Read HTTP request headers byte-by-byte up to `\r\n\r\n` so /audio never loses binary bytes. */
    private fun readHttpHead(inp: InputStream): String? {
        val buf = java.io.ByteArrayOutputStream(256)
        var state = 0
        while (buf.size() < 4096) {
            val b = inp.read()
            if (b < 0) return if (buf.size() == 0) null else buf.toString(Charsets.ISO_8859_1.name())
            buf.write(b)
            state = when {
                state == 0 && b == '\r'.code -> 1
                state == 1 && b == '\n'.code -> 2
                state == 2 && b == '\r'.code -> 3
                state == 3 && b == '\n'.code -> return buf.toString(Charsets.ISO_8859_1.name())
                b == '\r'.code -> 1
                else -> 0
            }
        }
        return buf.toString(Charsets.ISO_8859_1.name())
    }

    private fun handleClient(sock: Socket) {
        val head = try {
            sock.soTimeout = 1000
            readHttpHead(sock.getInputStream())
        } catch (_: Exception) {
            runCatching { sock.close() }
            return
        } ?: run {
            runCatching { sock.close() }
            return
        }
        val requestLine = head.lineSequence().firstOrNull() ?: run {
            runCatching { sock.close() }
            return
        }
        val fullPath = requestLine.split(' ').getOrNull(1) ?: "/"
        val path = fullPath.substringBefore('?')
        if (path == "/audio") {
            AudioLoopbackBridge.handleUpgrade(this, sock, fullPath)
            return
        }
        sock.use { s ->
            runCatching {
                val (status, contentType, body) = when (path) {
                    "/health" -> Triple("200 OK", "application/json", """{"ok":true,"service":"ax","audio":true}""")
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
