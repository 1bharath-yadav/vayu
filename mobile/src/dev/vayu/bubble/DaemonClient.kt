package dev.vayu.bubble

import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedReader
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.InetSocketAddress
import java.net.Socket

data class SessionItem(
    val id: String,
    val title: String,
    val projectId: String,
    val turns: Int,
    val updatedAt: Long,
)

data class ProjectItem(
    val id: String,
    val name: String,
    val cwd: String,
    val instructions: String = "",
    val defaultAgent: String = "",
    val sessionCount: Int = 0,
    val cwdExists: Boolean = false,
)

data class SkillItem(
    val id: String,
    val name: String,
    val description: String,
    val tier: String,   // "primary" | "on_demand"
    val source: String, // "builtin" | "skills.sh" | "local"
    val origin: String,
    val enabled: Boolean,
    val path: String = "",
    val promptRule: String = "",
)

data class AgentConfigSnapshot(
    val defaultBackend: String,
    val supportedAgents: List<String>,
    val agents: JSONObject,
)

data class LiveConfigSnapshot(
    val running: Boolean,
    val featureLiveWs: Boolean,
    val config: JSONObject,
    val keys: JSONObject,
)

data class ActiveSessionState(
    val id: String,
    val title: String,
    val projectId: String,
    val history: List<Pair<String, String>>,
)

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
    @Volatile var lastSessionsError: String = ""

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

    internal fun rpcLine(
        endpoint: String,
        method: String,
        token: String,
        reqId: String,
        params: JSONObject = JSONObject(),
    ): Pair<String, Long>? {
        val (host, port) = parseHostPort(endpoint) ?: return null
        val startNs = System.nanoTime()
        return try {
            Socket().use { sock ->
                sock.connect(InetSocketAddress(host, port), 2000)
                sock.soTimeout = 2000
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

    fun send(
        endpoint: String,
        method: String,
        token: String,
        reqId: String = "m1",
        agent: String = "",
        extraParams: JSONObject? = null,
    ): DaemonSnapshot {
        val parsed = parseHostPort(endpoint) ?: return DaemonSnapshot.offline("Invalid host:port")
        val (host, port) = parsed
        val params = extraParams ?: JSONObject()
        if (agent.isNotBlank()) params.put("agent", agent)
        val raw = rpcLine(endpoint, method, token, reqId, params)
            ?: return DaemonSnapshot.offline("Offline ($host:$port)")
        return parseResponse(raw.first, raw.second)
    }

    private fun parseHistoryPairs(root: JSONObject): List<Pair<String, String>> {
        val arr = root.optJSONObject("result")?.optJSONArray("history") ?: return emptyList()
        return buildList {
            for (i in 0 until arr.length()) {
                val pair = arr.optJSONArray(i) ?: continue
                val u = pair.optString(0).trim()
                val a = pair.optString(1).trim()
                if (u.isNotEmpty() || a.isNotEmpty()) add(u to a)
            }
        }
    }

    fun fetchActiveSession(endpoint: String, token: String): ActiveSessionState? {
        val raw = rpcLine(endpoint, "get_history", token, "chat-history") ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val res = root.optJSONObject("result") ?: return null
            ActiveSessionState(
                id = res.optString("session", ""),
                title = res.optString("title", "New chat"),
                projectId = res.optString("project_id", ""),
                history = parseHistoryPairs(root),
            )
        }.getOrNull()
    }

    fun fetchHistory(endpoint: String, token: String): List<Pair<String, String>> =
        fetchActiveSession(endpoint, token)?.history ?: emptyList()

    fun listSessions(endpoint: String, token: String, projectId: String = ""): List<SessionItem> {
        lastSessionsError = ""
        val params = JSONObject().apply { if (projectId.isNotBlank()) put("project_id", projectId) }
        val raw = rpcLine(endpoint, "list_sessions", token, "sess-list", params) ?: return emptyList()
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) {
                lastSessionsError = root.optJSONObject("error")?.optString("code", "error").orEmpty()
                return emptyList()
            }
            val arr = root.optJSONObject("result")?.optJSONArray("sessions") ?: return emptyList()
            buildList {
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    add(SessionItem(
                        id = o.optString("id"),
                        title = o.optString("title", "Untitled"),
                        projectId = o.optString("project_id", ""),
                        turns = o.optInt("turns", 0),
                        updatedAt = o.optLong("updated_at", 0L),
                    ))
                }
            }
        }.getOrDefault(emptyList())
    }

    fun switchSession(endpoint: String, token: String, sessionId: String): Pair<String, List<Pair<String, String>>>? {
        val raw = rpcLine(endpoint, "switch_session", token, "sess-sw", JSONObject().put("id", sessionId)) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val res = root.optJSONObject("result") ?: return null
            res.optString("project_id", "") to parseHistoryPairs(root)
        }.getOrNull()
    }

    fun deleteSession(endpoint: String, token: String, sessionId: String): Boolean {
        val raw = rpcLine(endpoint, "delete_session", token, "sess-del", JSONObject().put("id", sessionId)) ?: return false
        return runCatching { JSONObject(raw.first).optBoolean("ok", false) }.getOrDefault(false)
    }

    private fun parseProject(o: JSONObject): ProjectItem = ProjectItem(
        id = o.optString("id"),
        name = o.optString("name", "Project"),
        cwd = o.optString("cwd", ""),
        instructions = o.optString("instructions", ""),
        defaultAgent = o.optString("default_agent", ""),
        sessionCount = o.optInt("session_count", 0),
        cwdExists = o.optBoolean("cwd_exists", false),
    )

    fun listProjects(endpoint: String, token: String): List<ProjectItem> {
        val raw = rpcLine(endpoint, "list_projects", token, "proj-list") ?: return emptyList()
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return emptyList()
            val arr = root.optJSONObject("result")?.optJSONArray("projects") ?: return emptyList()
            buildList {
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    add(parseProject(o))
                }
            }
        }.getOrDefault(emptyList())
    }

    fun createProject(
        endpoint: String,
        token: String,
        name: String,
        cwd: String = "",
        instructions: String = "",
        defaultAgent: String = "",
    ): ProjectItem? {
        val params = JSONObject()
            .put("name", name)
            .put("cwd", cwd)
            .put("instructions", instructions)
            .put("default_agent", defaultAgent)
        val raw = rpcLine(endpoint, "create_project", token, "proj-new", params) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val o = root.optJSONObject("result")?.optJSONObject("project") ?: return null
            parseProject(o)
        }.getOrNull()
    }

    fun updateProject(
        endpoint: String,
        token: String,
        projectId: String,
        name: String,
        cwd: String,
        instructions: String,
        defaultAgent: String,
    ): ProjectItem? {
        val params = JSONObject()
            .put("id", projectId)
            .put("name", name)
            .put("cwd", cwd)
            .put("instructions", instructions)
            .put("default_agent", defaultAgent)
        val raw = rpcLine(endpoint, "update_project", token, "proj-upd", params) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val o = root.optJSONObject("result")?.optJSONObject("project") ?: return null
            parseProject(o)
        }.getOrNull()
    }

    fun deleteProject(endpoint: String, token: String, projectId: String): Boolean {
        val raw = rpcLine(endpoint, "delete_project", token, "proj-del", JSONObject().put("id", projectId)) ?: return false
        return runCatching { JSONObject(raw.first).optBoolean("ok", false) }.getOrDefault(false)
    }

    private fun parseSkill(o: JSONObject): SkillItem = SkillItem(
        id = o.optString("id"),
        name = o.optString("name", "Skill"),
        description = o.optString("description", ""),
        tier = o.optString("tier", "on_demand"),
        source = o.optString("source", "local"),
        origin = o.optString("origin", ""),
        enabled = o.optBoolean("enabled", true),
        path = o.optString("path", ""),
        promptRule = o.optString("prompt_rule", ""),
    )

    fun listSkills(endpoint: String, token: String): List<SkillItem> {
        val raw = rpcLine(endpoint, "list_skills", token, "skill-list") ?: return emptyList()
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return emptyList()
            val arr = root.optJSONObject("result")?.optJSONArray("skills") ?: return emptyList()
            buildList {
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    add(parseSkill(o))
                }
            }
        }.getOrDefault(emptyList())
    }

    fun toggleSkill(endpoint: String, token: String, id: String, enabled: Boolean): SkillItem? {
        val params = JSONObject().put("id", id).put("enabled", enabled)
        val raw = rpcLine(endpoint, "toggle_skill", token, "skill-tog", params) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val o = root.optJSONObject("result")?.optJSONObject("skill") ?: return null
            parseSkill(o)
        }.getOrNull()
    }

    fun installSkill(
        endpoint: String,
        token: String,
        id: String,
        name: String,
        description: String,
        source: String,
        origin: String,
        content: String,
    ): SkillItem? {
        val params = JSONObject()
            .put("id", id)
            .put("name", name)
            .put("description", description)
            .put("source", source)
            .put("origin", origin)
            .put("content", content)
        val raw = rpcLine(endpoint, "install_skill", token, "skill-inst", params) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val o = root.optJSONObject("result")?.optJSONObject("skill") ?: return null
            parseSkill(o)
        }.getOrNull()
    }

    fun deleteSkill(endpoint: String, token: String, id: String): Boolean {
        val raw = rpcLine(endpoint, "delete_skill", token, "skill-del", JSONObject().put("id", id)) ?: return false
        return runCatching { JSONObject(raw.first).optBoolean("ok", false) }.getOrDefault(false)
    }

    fun fetchSwarmSnapshot(endpoint: String, token: String): SwarmSnapshot {
        val raw = rpcLine(endpoint, "swarm", token, "sw-poll")
            ?: return SwarmSnapshot(online = false, workers = emptyList(), links = emptyList(), linkSeq = 0L)
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) {
                return SwarmSnapshot(online = false, workers = emptyList(), links = emptyList(), linkSeq = 0L)
            }
            val res = root.optJSONObject("result") ?: JSONObject()
            val wArr = res.optJSONArray("workers")
            val workers = buildList {
                if (wArr != null) {
                    for (i in 0 until wArr.length()) {
                        val w = wArr.optJSONObject(i) ?: continue
                        add(
                            SwarmWorker(
                                id = w.optString("id", "?"),
                                agent = w.optString("agent", "?"),
                                status = w.optString("status", "idle"),
                                task = w.optString("task", ""),
                                stalled = w.optBoolean("stalled", false),
                            ),
                        )
                    }
                }
            }
            val lArr = res.optJSONArray("links")
            val links = buildList {
                if (lArr != null) {
                    for (i in 0 until lArr.length()) {
                        val l = lArr.optJSONObject(i) ?: continue
                        add(
                            SwarmLinkEvent(
                                from = l.optString("from", "parent"),
                                to = l.optString("to", "worker"),
                                seq = l.optLong("seq", 0L),
                            ),
                        )
                    }
                }
            }
            SwarmSnapshot(
                online = true,
                workers = workers,
                links = links,
                linkSeq = res.optLong("link_seq", 0L),
            )
        }.getOrDefault(SwarmSnapshot(online = false, workers = emptyList(), links = emptyList(), linkSeq = 0L))
    }

    private fun parseAgentConfig(root: JSONObject): AgentConfigSnapshot? {
        if (!root.optBoolean("ok", false)) return null
        val res = root.optJSONObject("result") ?: return null
        val agents = res.optJSONObject("agents") ?: JSONObject()
        val arr = res.optJSONArray("supported_agents")
        val supported = buildList {
            if (arr != null) {
                for (i in 0 until arr.length()) {
                    val v = arr.optString(i)
                    if (v.isNotBlank()) add(v)
                }
            }
        }
        return AgentConfigSnapshot(
            defaultBackend = res.optString("default_backend", "codex"),
            supportedAgents = supported.ifEmpty { listOf("codex", "omp", "claude", "opencode", "agy") },
            agents = agents,
        )
    }

    fun fetchAgentConfig(endpoint: String, token: String): AgentConfigSnapshot? {
        val raw = rpcLine(endpoint, "get_agent_config", token, "ag-get") ?: return null
        return runCatching { parseAgentConfig(JSONObject(raw.first)) }.getOrNull()
    }

    fun saveAgentConfig(
        endpoint: String,
        token: String,
        defaultBackend: String? = null,
        agent: String? = null,
        configPatch: JSONObject? = null,
    ): AgentConfigSnapshot? {
        val params = JSONObject().apply {
            if (!defaultBackend.isNullOrBlank()) put("default_backend", defaultBackend)
            if (!agent.isNullOrBlank() && configPatch != null) {
                put("agent", agent)
                put("config", configPatch)
            }
        }
        val raw = rpcLine(endpoint, "set_agent_config", token, "ag-set", params) ?: return null
        return runCatching { parseAgentConfig(JSONObject(raw.first)) }.getOrNull()
    }

    fun fetchSwarmConfig(endpoint: String, token: String): JSONObject? {
        val raw = rpcLine(endpoint, "get_swarm_config", token, "swcfg-get") ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            root.optJSONObject("result")?.optJSONObject("swarm")
        }.getOrNull()
    }

    fun saveSwarmConfig(endpoint: String, token: String, swarmCfg: JSONObject): JSONObject? {
        val params = JSONObject().put("swarm", swarmCfg)
        val raw = rpcLine(endpoint, "set_swarm_config", token, "swcfg-set", params) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            root.optJSONObject("result")?.optJSONObject("swarm")
        }.getOrNull()
    }


    fun sendPrompt(
        endpoint: String,
        text: String,
        agent: String,
        token: String,
        timeoutMs: Int = 65_000,
        projectId: String = "",
        dotId: String = "",
        graceMs: Long = 0L,
        jobId: String = "",
        uiPlugin: String = "",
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
                    if (projectId.isNotBlank()) put("project_id", projectId)
                    if (dotId.isNotBlank()) put("dot_id", dotId)
                    if (graceMs > 0L) put("grace_ms", graceMs)
                    if (jobId.isNotBlank()) put("job_id", jobId)
                    if (uiPlugin.isNotBlank()) put("ui_plugin", uiPlugin)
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

    private fun parseLiveConfigSnapshot(raw: String): LiveConfigSnapshot? = runCatching {
        val root = JSONObject(raw)
        if (!root.optBoolean("ok", false)) return null
        val res = root.optJSONObject("result") ?: return null
        LiveConfigSnapshot(
            running = res.optBoolean("running", false),
            featureLiveWs = res.optBoolean("feature_live_ws", false),
            config = res.optJSONObject("live") ?: JSONObject(),
            keys = res.optJSONObject("keys") ?: JSONObject(),
        )
    }.getOrNull()

    fun fetchLiveConfig(endpoint: String, token: String): LiveConfigSnapshot? {
        val raw = rpcLine(endpoint, "get_live_config", token, "live-get") ?: return null
        return parseLiveConfigSnapshot(raw.first)
    }

    fun saveLiveConfig(endpoint: String, token: String, patch: JSONObject): LiveConfigSnapshot? {
        val raw = rpcLine(endpoint, "set_live_config", token, "live-set", JSONObject().put("live", patch)) ?: return null
        return parseLiveConfigSnapshot(raw.first)
    }

    fun setApiKey(endpoint: String, token: String, name: String, value: String?, clear: Boolean = false): LiveConfigSnapshot? {
        val params = JSONObject().apply {
            put("name", name)
            if (clear || value.isNullOrBlank()) {
                put("clear", true)
            } else {
                put("value", value.trim())
            }
        }
        val raw = rpcLine(endpoint, "set_api_key", token, "live-key", params) ?: return null
        return parseLiveConfigSnapshot(raw.first)
    }

    fun liveStart(endpoint: String, token: String): Pair<Boolean, String> {
        val raw = rpcLine(endpoint, "live_start", token, "live-start") ?: return false to "Daemon offline"
        return runCatching {
            val root = JSONObject(raw.first)
            if (root.optBoolean("ok", false)) {
                val res = root.optJSONObject("result")
                val audioOk = res?.optBoolean("audio_connected", true) ?: true
                if (audioOk) {
                    true to "Gemini Live active"
                } else {
                    true to "Live connected — UID-checked Android audio bridge unavailable"
                }
            } else {
                false to (root.optJSONObject("error")?.optString("message").orEmpty().ifBlank { "live_start failed" })
            }
        }.getOrElse { false to (it.message ?: "live_start error") }
    }

    fun cancelGrace(endpoint: String, token: String, jobId: String): Boolean {
        val raw = rpcLine(endpoint, "cancel_grace", token, "cancel-grace", JSONObject().put("job_id", jobId)) ?: return false
        return runCatching { JSONObject(raw.first).optBoolean("ok", false) }.getOrDefault(false)
    }

    fun confirmReply(endpoint: String, token: String, reqId: String, confirmId: String?, approved: Boolean, deviceId: String = "android"): Boolean {
        val p = JSONObject().put("req_id", reqId).put("approved", approved).put("device_id", deviceId)
        if (!confirmId.isNullOrBlank()) p.put("confirm_id", confirmId)
        val raw = rpcLine(endpoint, "confirm_reply", token, "confirm-reply", p) ?: return false
        return runCatching { JSONObject(raw.first).optBoolean("ok", false) }.getOrDefault(false)
    }

    fun liveStop(endpoint: String, token: String): Pair<Boolean, String> {
        val raw = rpcLine(endpoint, "live_stop", token, "live-stop") ?: return false to "Daemon offline"
        return runCatching {
            val root = JSONObject(raw.first)
            if (root.optBoolean("ok", false)) true to "Live session stopped"
            else false to (root.optJSONObject("error")?.optString("message").orEmpty().ifBlank { "live_stop failed" })
        }.getOrElse { false to (it.message ?: "live_stop error") }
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
                        task = if (w.isNull("task")) "" else w.optString("task", ""),
                        stalled = w.optBoolean("stalled", false),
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
