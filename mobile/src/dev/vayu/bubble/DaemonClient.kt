package dev.vayu.bubble

import org.json.JSONObject
import java.io.BufferedReader
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.InetSocketAddress
import java.net.Socket

object DaemonClient {
    const val DEFAULT_ENDPOINT = "127.0.0.1:7878"

    fun parseHostPort(endpoint: String): Pair<String, Int>? {
        val raw = endpoint.trim()
        if (raw.isEmpty()) return null
        val host: String
        val portStr: String
        if (raw.startsWith("[")) {
            val close = raw.indexOf(']')
            if (close < 0 || close + 1 >= raw.length || raw[close + 1] != ':') return null
            host = raw.substring(1, close)
            portStr = raw.substring(close + 2)
        } else {
            val sep = raw.lastIndexOf(':')
            if (sep <= 0 || sep + 1 >= raw.length) return null
            host = raw.substring(0, sep).trim()
            portStr = raw.substring(sep + 1).trim()
        }
        val port = portStr.toIntOrNull() ?: return null
        if (host.isEmpty() || port !in 1..65535) return null
        return host to port
    }

    fun send(endpoint: String, method: String, token: String, reqId: String = "m1"): DaemonSnapshot {
        val parsed = parseHostPort(endpoint) ?: return DaemonSnapshot.offline("Invalid host:port")
        val (host, port) = parsed
        val startNs = System.nanoTime()
        return try {
            Socket().use { sock ->
                sock.connect(InetSocketAddress(host, port), 2000)
                sock.soTimeout = 2000
                val payload = JSONObject().apply {
                    put("id", reqId)
                    put("method", method)
                    put("params", JSONObject())
                    if (token.isNotBlank()) put("token", token.trim())
                }
                val writer = OutputStreamWriter(sock.getOutputStream(), Charsets.UTF_8)
                writer.write(payload.toString())
                writer.write("\n")
                writer.flush()

                val reader = BufferedReader(InputStreamReader(sock.getInputStream(), Charsets.UTF_8))
                val line = reader.readLine() ?: return DaemonSnapshot.offline("Empty reply")
                val latencyMs = (System.nanoTime() - startNs) / 1_000_000L
                parseResponse(line, latencyMs)
            }
        } catch (e: Exception) {
            DaemonSnapshot.offline("Offline ($host:$port)")
        }
    }

    private fun parseResponse(line: String, latencyMs: Long): DaemonSnapshot {
        val root = JSONObject(line)
        if (!root.optBoolean("ok", false)) {
            val errObj = root.optJSONObject("error")
            val msg = errObj?.optString("message").orEmpty().ifBlank { "RPC error" }
            return DaemonSnapshot.offline(msg)
        }
        val res = root.optJSONObject("result") ?: return DaemonSnapshot(
            online = true,
            voice = "IDLE",
            phase = "idle",
            text = "OK",
            platform = "-",
            hudHidden = false,
            latencyMs = latencyMs,
            workers = emptyList(),
        )
        val workers = mutableListOf<SwarmWorker>()
        val arr = res.optJSONArray("workers")
        if (arr != null) {
            for (i in 0 until arr.length()) {
                val w = arr.optJSONObject(i) ?: continue
                workers.add(
                    SwarmWorker(
                        id = if (w.isNull("id")) "?" else w.optString("id", "?"),
                        agent = if (w.isNull("agent")) "?" else w.optString("agent", "?"),
                        status = if (w.isNull("status")) "?" else w.optString("status", "?"),
                    ),
                )
            }
        }
        return DaemonSnapshot(
            online = true,
            voice = if (res.isNull("voice")) "IDLE" else res.optString("voice", "IDLE"),
            phase = if (res.isNull("phase")) "idle" else res.optString("phase", "idle"),
            text = if (res.isNull("text")) "Ready" else res.optString("text", "Ready"),
            platform = if (res.isNull("platform")) "-" else res.optString("platform", "-"),
            hudHidden = res.optBoolean("hud_hidden", false),
            latencyMs = latencyMs,
            workers = workers,
        )
    }
}
