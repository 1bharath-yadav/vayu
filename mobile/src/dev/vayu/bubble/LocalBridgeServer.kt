package dev.vayu.bubble

import android.content.Context
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Shared singleton IPv4 loopback server on `127.0.0.1:7880` for Fast AX (`/dump`),
 * gestures (`/gesture`), and PCM16 duplex audio (`/audio`).
 * Android SELinux denies cross-app abstract Unix sockets between Termux and this app,
 * so loopback TCP is protected by fail-closed bearer-token authentication (`VayuPrefs.KEY_TOKEN`).
 */
object LocalBridgeServer {
    const val BRIDGE_PORT = 7880

    private val running = AtomicBoolean(false)
    @Volatile
    private var serverSocket: ServerSocket? = null
    @Volatile
    private var appContext: Context? = null
    @Volatile
    var axDumper: (() -> String)? = null
    @Volatile
    var gestureRunner: ((List<Pair<Float, Float>>, Long) -> Boolean)? = null

    fun ensureStarted(context: Context) {
        appContext = context.applicationContext
        if (running.getAndSet(true)) return
        val thread = Thread({
            try {
                val ss = ServerSocket(BRIDGE_PORT, 8, InetAddress.getByName("127.0.0.1"))
                serverSocket = ss
                while (running.get() && !ss.isClosed) {
                    val sock = try {
                        ss.accept()
                    } catch (_: Exception) {
                        break
                    }
                    Thread({ handleClient(sock) }, "vayu-bridge-conn").apply {
                        isDaemon = true
                        start()
                    }
                }
            } catch (_: Exception) {
                // Another Vayu process/component may already own 127.0.0.1:7880.
            } finally {
                running.set(false)
                serverSocket = null
            }
        }, "vayu-loopback-bridge").apply {
            isDaemon = true
            start()
        }
        val _ignored = thread
    }

    private fun isAuthorized(head: String): Boolean {
        val ctx = appContext ?: return false
        val expected = ctx.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
            .getString(VayuPrefs.KEY_TOKEN, "")
            ?.trim()
            .orEmpty()
        if (expected.isEmpty()) return false
        val presented = head.lineSequence()
            .drop(1)
            .mapNotNull { line ->
                val idx = line.indexOf(':')
                if (idx <= 0) return@mapNotNull null
                val name = line.substring(0, idx).trim().lowercase()
                val value = line.substring(idx + 1).trim()
                when {
                    name == "x-vayu-token" -> value
                    name == "authorization" && value.startsWith("Bearer ", ignoreCase = true) ->
                        value.substring(7).trim()
                    else -> null
                }
            }
            .firstOrNull()
            .orEmpty()
        if (presented.isEmpty()) return false
        return MessageDigest.isEqual(
            expected.toByteArray(Charsets.UTF_8),
            presented.toByteArray(Charsets.UTF_8),
        )
    }

    fun stopIfOwned() {
        // Keep running if AccessibilityService still provides /dump or app foreground is active.
        if (axDumper != null) return
        AudioLoopbackBridge.stopActive()
        running.set(false)
        runCatching { serverSocket?.close() }
        serverSocket = null
    }

    private fun readHttpHead(inp: InputStream): String? {
        val buf = ByteArrayOutputStream(256)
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
            sock.tcpNoDelay = true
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
        if (path != "/health" && !isAuthorized(head)) {
            sock.use { s ->
                runCatching {
                    val body = """{"ok":false,"error":"unauthorized"}""".toByteArray(Charsets.UTF_8)
                    val headers = "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n"
                    val out = s.getOutputStream()
                    out.write(headers.toByteArray(Charsets.US_ASCII))
                    out.write(body)
                    out.flush()
                }
            }
            return
        }
        if (path == "/audio") {
            val ctx = appContext
            if (ctx == null) {
                runCatching { sock.close() }
                return
            }
            AudioLoopbackBridge.handleUpgrade(ctx, sock, fullPath)
            return
        }
        sock.use { s ->
            runCatching {
                val (status, contentType, body) = when (path) {
                    "/health" -> {
                        val axOn = axDumper != null
                        val gestOn = gestureRunner != null
                        Triple("200 OK", "application/json", """{"ok":true,"service":"vayu","ax":$axOn,"gesture":$gestOn,"audio":true}""")
                    }
                    "/dump" -> {
                        val dumper = axDumper
                        if (dumper == null) {
                            Triple("503 Service Unavailable", "application/json", """{"ok":false,"error":"accessibility service not enabled"}""")
                        } else {
                            Triple("200 OK", "application/xml; charset=utf-8", dumper())
                        }
                    }
                    "/gesture" -> {
                        val runner = gestureRunner
                        if (runner == null) {
                            Triple("503 Service Unavailable", "application/json", """{"ok":false,"error":"accessibility gesture service not enabled"}""")
                        } else {
                            val cl = head.lineSequence()
                                .firstOrNull { it.startsWith("content-length:", ignoreCase = true) }
                                ?.substringAfter(':')?.trim()?.toIntOrNull()?.coerceIn(0, 32768) ?: 0
                            val bodyBuf = ByteArray(cl)
                            var got = 0
                            val inp = s.getInputStream()
                            while (got < cl) {
                                val n = inp.read(bodyBuf, got, cl - got)
                                if (n <= 0) break
                                got += n
                            }
                            val obj = org.json.JSONObject(String(bodyBuf, 0, got, Charsets.UTF_8))
                            val arr = obj.optJSONArray("points")
                            val dur = obj.optLong("duration_ms", 120L)
                            val pts = ArrayList<Pair<Float, Float>>()
                            if (arr != null) {
                                for (i in 0 until arr.length()) {
                                    val p = arr.optJSONArray(i) ?: continue
                                    if (p.length() >= 2) pts.add(p.getDouble(0).toFloat() to p.getDouble(1).toFloat())
                                }
                            }
                            if (pts.isEmpty()) {
                                Triple("400 Bad Request", "application/json", """{"ok":false,"error":"missing points"}""")
                            } else if (runner(pts, dur)) {
                                Triple("200 OK", "application/json", """{"ok":true,"points":${pts.size}}""")
                            } else {
                                Triple("500 Internal Server Error", "application/json", """{"ok":false,"error":"gesture cancelled"}""")
                            }
                        }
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
}
