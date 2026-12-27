package dev.vayu.bubble

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject
import java.util.concurrent.Executors

/** Swarm/Chat toggle, constellation polling, and swarm settings tab. */
internal fun MainActivity.updateChatSwarmToggleUi() {
    val isSwarm = chatViewMode == "swarm"
    chatModePill?.apply {
        setTextColor(if (!isSwarm) UiPalette.ink else UiPalette.muted)
        typeface = if (!isSwarm) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
        background = if (!isSwarm) roundedBg(UiPalette.white, dp(999).toFloat()) else null
    }
    val activeCnt = swarmWorkers.count { it.status.lowercase() in setOf("working", "running") }
    swarmModePill?.apply {
        text = when {
            activeCnt > 0 -> "Swarm · $activeCnt"
            swarmWorkers.isNotEmpty() -> "Swarm · ${swarmWorkers.size}"
            else -> "Swarm"
        }
        setTextColor(
            when {
                isSwarm -> UiPalette.ink
                activeCnt > 0 -> UiPalette.green
                else -> UiPalette.muted
            },
        )
        typeface = if (isSwarm || activeCnt > 0) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
        background = if (isSwarm) roundedBg(UiPalette.white, dp(999).toFloat()) else null
    }
}

internal fun MainActivity.setChatViewMode(mode: String) {
    if (chatViewMode == mode && activeTab == "chat") return
    chatViewMode = mode
    if (mode == "swarm") {
        hideKeyboard(composerInput)
        startSwarmPolling()
    } else {
        stopSwarmPolling()
    }
    if (activeTab == "chat") selectTab("chat") else updateHeaderTitle()
}

internal fun MainActivity.startSwarmPolling() {
    mainHandler.removeCallbacks(swarmPollRunnable)
    mainHandler.post(swarmPollRunnable)
}

internal fun MainActivity.stopSwarmPolling() {
    mainHandler.removeCallbacks(swarmPollRunnable)
}

internal fun MainActivity.buildSwarmOrbitNodes(): Pair<SwarmOrbitNode, List<SwarmOrbitNode>> {
    val defaultAgent = activeChatAgentOverride.ifBlank { prefs().getString(MainActivity.KEY_RUNTIME, "codex") ?: "codex" }
    val mainSub = when {
        activeWorkerLabel.isNotBlank() -> activeWorkerLabel
        activeProjectName.isNotBlank() -> activeProjectName
        lastSnapshot.online -> "Main · ${lastSnapshot.voice.lowercase()}"
        else -> "Offline"
    }
    val mainNode = SwarmOrbitNode(
        id = "parent",
        label = defaultAgent,
        subtitle = mainSub,
        status = if (lastSnapshot.online) lastSnapshot.phase else "offline",
        kind = "main",
        agent = defaultAgent,
        sessionId = activeSessionId,
    )
    val workerNodes = swarmWorkers.map { w ->
        SwarmOrbitNode(
            id = w.id,
            label = w.id,
            subtitle = if (w.stalled) "stalled · ${w.agent}" else "${w.agent} · ${w.status}",
            status = w.status,
            kind = "worker",
            agent = w.agent,
            task = w.task,
            stalled = w.stalled,
        )
    }
    val sessionNodes = sessions
        .filter { it.id != activeSessionId }
        .take(6)
        .map { s ->
            val lbl = s.title.ifBlank { "Chat" }
            SwarmOrbitNode(
                id = "sess:${s.id}",
                label = lbl,
                subtitle = if (s.turns > 0) "${s.turns} turns" else "saved",
                status = "idle",
                kind = "session",
                sessionId = s.id,
            )
        }
    return mainNode to (workerNodes + sessionNodes)
}

internal fun MainActivity.pollSwarmOnce() {
    val (endpoint, token) = savePrefs()
    io.execute {
        val snap = DaemonClient.fetchSwarmSnapshot(endpoint, token)
        runOnUiThread {
            if (!snap.online) {
                swarmCanvasView?.setState(
                    buildSwarmOrbitNodes().first,
                    buildSwarmOrbitNodes().second,
                    "OFFLINE",
                    false,
                )
                return@runOnUiThread
            }
            val workersChanged = snap.workers != swarmWorkers
            swarmWorkers = snap.workers
            if (workersChanged) updateChatSwarmToggleUi()
            val (mainNode, orbiters) = buildSwarmOrbitNodes()
            if (activeTab == "chat" && chatViewMode == "swarm") {
                swarmCanvasView?.setState(mainNode, orbiters, lastSnapshot.voice, true)
                if (snap.linkSeq > lastSwarmLinkSeq) {
                    val fresh = snap.links.filter { it.seq > lastSwarmLinkSeq }
                    val toPlay = if (lastSwarmLinkSeq == 0L) fresh.takeLast(4) else fresh
                    toPlay.forEach { ev -> swarmCanvasView?.firePulse(ev.from, ev.to) }
                    lastSwarmLinkSeq = snap.linkSeq
                }
                if (workersChanged) {
                    val box = contentBox
                    if (box != null && box.childCount == 0) renderRefresh()
                }
            }
        }
    }
}

internal fun MainActivity.handleSwarmNodeSelected(node: SwarmOrbitNode) {
    when (node.kind) {
        "main" -> {
            activeChatAgentOverride = ""
            activeWorkerLabel = ""
            setChatViewMode("chat")
        }
        "session" -> {
            val match = sessions.find { it.id == node.sessionId }
            setChatViewMode("chat")
            if (match != null) handleSelectSession(match)
        }
        "worker" -> {
            val match = sessions.find {
                it.id == node.id || it.title.contains(node.id, ignoreCase = true)
            }
            if (match != null) {
                activeChatAgentOverride = node.agent
                activeWorkerLabel = node.id
                setChatViewMode("chat")
                handleSelectSession(match)
            } else {
                activeChatAgentOverride = node.agent
                activeWorkerLabel = node.id
                messages.clear()
                activeSessionId = ""
                setChatViewMode("chat")
                val info = if (node.task.isNotBlank()) "Connected to worker ${node.id} (${node.agent}).\nTask: ${node.task}" else "Switched chat to worker ${node.id} (${node.agent})."
                messages.add(ChatMessage(fromUser = false, text = info, meta = node.status.uppercase()))
                renderRefresh()
            }
        }
    }
}


internal fun MainActivity.renderSwarmSettingsTab(box: LinearLayout) {
    val p = prefs()
    val draft = swarmConfigDraft ?: run {
        val local = p.getString("swarm_cfg_json", null)
        runCatching {
            when {
                swarmConfig.length() > 0 -> JSONObject(swarmConfig.toString())
                !local.isNullOrBlank() -> JSONObject(local)
                else -> JSONObject()
            }
        }.getOrDefault(JSONObject())
    }.also { swarmConfigDraft = it }

    SwarmConfigView.render(
        ctx = this,
        box = box,
        online = lastSnapshot.online,
        draft = draft,
        saving = swarmConfigSaving,
        statusNote = swarmConfigNote,
        statusColor = swarmConfigNoteColor,
        onRerender = { selectTab("swarm") },
        onSave = { payload ->
            swarmConfigSaving = true
            swarmConfigNote = ""
            selectTab("swarm")
            val (endpoint, token) = savePrefs()
            p.edit().putString("swarm_cfg_json", payload.toString()).apply()
            io.execute {
                val saved = DaemonClient.saveSwarmConfig(endpoint, token, payload)
                runOnUiThread {
                    swarmConfigSaving = false
                    if (saved != null) {
                        swarmConfig = saved
                        swarmConfigDraft = JSONObject(saved.toString())
                        p.edit().putString("swarm_cfg_json", saved.toString()).apply()
                        swarmConfigNote = "Saved Swarm config to daemon"
                        swarmConfigNoteColor = UiPalette.green
                    } else {
                        swarmConfigNote = if (lastSnapshot.online) "Saved locally (daemon update failed)" else "Saved locally (offline)"
                        swarmConfigNoteColor = UiPalette.amber
                    }
                    if (activeTab == "swarm") selectTab("swarm")
                }
            }
        },
        onReset = {
            swarmConfigDraft = JSONObject(swarmConfig.toString())
            swarmConfigNote = "Reverted unsaved changes"
            swarmConfigNoteColor = UiPalette.muted
            selectTab("swarm")
        },
    )
}

internal fun MainActivity.refreshSwarmConfig() {
    val (endpoint, token) = savePrefs()
    io.execute {
        val remote = DaemonClient.fetchSwarmConfig(endpoint, token) ?: return@execute
        runOnUiThread {
            swarmConfig = remote
            prefs().edit().putString("swarm_cfg_json", remote.toString()).apply()
            if (activeTab == "swarm" && !swarmConfigSaving) {
                swarmConfigDraft = JSONObject(remote.toString())
                selectTab("swarm")
            }
        }
    }
}

