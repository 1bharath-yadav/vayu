package dev.vayu.bubble

import org.json.JSONObject
import java.io.BufferedReader
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.InetSocketAddress
import java.net.Socket

data class DaemonPromptResult(
    val ok: Boolean,
    val agent: String,
    val reply: String,
    val latencyMs: Long,
    val error: String = "",
    val hint: String = "",
    val snapshot: DaemonSnapshot,
)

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

    private fun rpcLine(endpoint: String, method: String, token: String, reqId: String, agent: String = ""): Pair<String, Long>? {
        val (host, port) = parseHostPort(endpoint) ?: return null
        val startNs = System.nanoTime()
        return try {
            Socket().use { sock ->
                sock.connect(InetSocketAddress(host, port), 2000)
                sock.soTimeout = 2000
                val params = JSONObject().apply {
                    if (agent.isNotBlank()) put("agent", agent)
                }
                val payload = JSONObject().apply {
                    put("id", reqId)
                    put("method", method)
                    put("params", params)
                    if (token.isNotBlank()) put("token", token.trim())
                }
                val writer = OutputStreamWriter(sock.getOutputStream(), Charsets.UTF_8)
                writer.write(payload.toString())
                writer.write("\n")
                writer.flush()
                val reader = BufferedReader(InputStreamReader(sock.getInputStream(), Charsets.UTF_8))
                val line = reader.readLine() ?: return null
                line to ((System.nanoTime() - startNs) / 1_000_000L)
            }
        } catch (_: Exception) {
            null
        }
    }

    fun send(endpoint: String, method: String, token: String, reqId: String = "m1", agent: String = ""): DaemonSnapshot {
        val parsed = parseHostPort(endpoint) ?: return DaemonSnapshot.offline("Invalid host:port")
        val (host, port) = parsed
        val raw = rpcLine(endpoint, method, token, reqId, agent)
            ?: return DaemonSnapshot.offline("Offline ($host:$port)")
        return parseResponse(raw.first, raw.second)
    }

    fun fetchHistory(endpoint: String, token: String): List<Pair<String, String>> {
        val raw = rpcLine(endpoint, "get_history", token, "chat-history") ?: return emptyList()
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return emptyList()
            val arr = root.optJSONObject("result")?.optJSONArray("history") ?: return emptyList()
            buildList {
                for (i in 0 until arr.length()) {
                    val pair = arr.optJSONArray(i) ?: continue
                    val u = pair.optString(0).trim()
                    val a = pair.optString(1).trim()
                    if (u.isNotEmpty() || a.isNotEmpty()) add(u to a)
                }
            }
        }.getOrDefault(emptyList())
    }

    fun sendPrompt(
        endpoint: String,
        text: String,
        agent: String,
        token: String,
        timeoutMs: Int = 65_000,
    ): DaemonPromptResult {
        val parsed = parseHostPort(endpoint)
            ?: return DaemonPromptResult(
                ok = false,
                agent = agent,
                reply = "Invalid host:port",
                latencyMs = -1L,
                error = "Invalid host:port",
                snapshot = DaemonSnapshot.offline("Invalid host:port"),
            )
        val (host, port) = parsed
        val startNs = System.nanoTime()
        return try {
            Socket().use { sock ->
                sock.connect(InetSocketAddress(host, port), 3000)
                sock.soTimeout = timeoutMs
                val params = JSONObject().apply {
                    put("text", text)
                    if (agent.isNotBlank()) put("agent", agent)
                    put("timeout_sec", (timeoutMs / 1000).coerceIn(5, 300))
                }
                val payload = JSONObject().apply {
                    put("id", "chat-p")
                    put("method", "prompt")
                    put("params", params)
                    if (token.isNotBlank()) put("token", token.trim())
                }
                val writer = OutputStreamWriter(sock.getOutputStream(), Charsets.UTF_8)
                writer.write(payload.toString())
                writer.write("\n")
                writer.flush()

                val reader = BufferedReader(InputStreamReader(sock.getInputStream(), Charsets.UTF_8))
                val line = reader.readLine()
                    ?: return DaemonPromptResult(
                        ok = false,
                        agent = agent,
                        reply = "Empty reply from daemon",
                        latencyMs = -1L,
                        error = "Empty reply",
                        snapshot = DaemonSnapshot.offline("Empty reply"),
                    )
                val latencyMs = (System.nanoTime() - startNs) / 1_000_000L
                val root = JSONObject(line)
                if (!root.optBoolean("ok", false)) {
                    val errObj = root.optJSONObject("error")
                    val msg = errObj?.optString("message").orEmpty().ifBlank { "RPC error" }
                    val hint = errObj?.optString("help").orEmpty()
                        .ifBlank { errObj?.optString("hint").orEmpty() }
                    return DaemonPromptResult(
                        ok = false,
                        agent = agent,
                        reply = if (hint.isNotBlank()) "$msg\n$hint" else msg,
                        latencyMs = latencyMs,
                        error = msg,
                        hint = hint,
                        snapshot = DaemonSnapshot.offline(msg),
                    )
                }
                val res = root.optJSONObject("result") ?: JSONObject()
                val resolvedAgent = res.optString("agent", agent).ifBlank { agent }
                val replyText = res.optString("reply", res.optString("text", "OK"))
                val snap = parseResponse(line, latencyMs)
                DaemonPromptResult(
                    ok = true,
                    agent = resolvedAgent,
                    reply = replyText,
                    latencyMs = res.optLong("latency_ms", latencyMs),
                    snapshot = snap,
                )
            }
        } catch (e: Exception) {
            val msg = "Offline ($host:$port): ${e.message ?: "connection failed"}"
            DaemonPromptResult(
                ok = false,
                agent = agent,
                reply = msg,
                latencyMs = -1L,
                error = msg,
                snapshot = DaemonSnapshot.offline("Offline ($host:$port)"),
            )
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
