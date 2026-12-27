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

/** Chat tab rendering, file attach chip, and prompt dispatch. */
internal fun MainActivity.updateComposerActions() {
    val hasContent = !composerInput?.text?.toString()?.trim().isNullOrEmpty() || attachedFiles.isNotEmpty()
    micBtn?.background = if (micDictating) roundedBg(UiPalette.surfaceAlt, dp(999).toFloat()) else null
    micIcon?.setIconColor(
        if (micDictating) UiPalette.accent else UiPalette.composerMic,
        isFilled = micDictating,
    )
    val activeSpeech = liveRunning || voiceLoopActive
    val kind = when {
        activeSpeech -> "stop"
        hasContent -> "arrow_up"
        else -> "waveform"
    }
    val fill = if (activeSpeech || hasContent) UiPalette.accent else UiPalette.white
    val fg = if (activeSpeech || hasContent) UiPalette.white else UiPalette.ink
    primaryActionBtn?.background = roundedBg(fill, dp(999).toFloat())
    val iconView = NavIconView(this, kind, sizeDp = 19, color = fg, filled = activeSpeech)
    primaryActionBtn?.removeAllViews()
    primaryActionBtn?.addView(iconView, FrameLayout.LayoutParams(dp(19), dp(19), Gravity.CENTER))
    primaryActionIcon = iconView
}


internal fun MainActivity.renderChatTab(box: LinearLayout) {
    if (messages.isEmpty()) {
        val activeAgent = activeChatAgentOverride.ifBlank { prefs().getString(MainActivity.KEY_RUNTIME, "codex") ?: "codex" }
        val empty = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(24), dp(36), dp(24), dp(24))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        }
        empty.addView(TextView(this).apply {
            text = "✦"
            textSize = 34f
            setTextColor(UiPalette.accent)
            gravity = Gravity.CENTER
        })
        empty.addView(spacer(10))
        empty.addView(TextView(this).apply {
            text = activeProjectName.ifBlank { "Vayu" }
            textSize = 30f
            setTextColor(UiPalette.text)
            typeface = Typeface.SERIF
            gravity = Gravity.CENTER
        })
        empty.addView(spacer(6))
        empty.addView(makeLabel(
            if (lastSnapshot.online) "$activeAgent · ready" else "Daemon offline",
            13f,
            UiPalette.muted,
        ).apply { gravity = Gravity.CENTER })
        if (!lastSnapshot.online) {
            empty.addView(spacer(16))
            val connectBtn = makeButton("Connect", UiPalette.accent, UiPalette.white) {
                connectDaemonInTermux()
            }
            empty.addView(connectBtn, LinearLayout.LayoutParams(dp(156), LinearLayout.LayoutParams.WRAP_CONTENT))
        }
        box.addView(empty)
        return
    }

    messages.forEach { msg ->
        if (msg.fromUser && msg.attachments.isNotEmpty()) {
            val attRow = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(0, dp(4), 0, dp(2))
            }
            msg.attachments.forEach { att -> attRow.addView(buildAttachmentCard(att, onRemove = null)) }
            val sc = android.widget.HorizontalScrollView(this).apply {
                isHorizontalScrollBarEnabled = false
                addView(attRow)
            }
            box.addView(sc, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = if (msg.fromUser) Gravity.END else Gravity.START
            setPadding(0, dp(4), 0, dp(4))
        }
        val bubble = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            if (msg.fromUser) {
                background = roundedBg(UiPalette.surfaceAlt, dp(18).toFloat())
                setPadding(dp(13), dp(9), dp(13), dp(9))
            } else {
                setPadding(dp(2), dp(2), dp(8), dp(2))
            }
            addView(makeLabel(msg.text, 14f, UiPalette.text))
            if (msg.meta.isNotBlank()) {
                addView(spacer(2))
                addView(makeLabel(msg.meta, 10f, UiPalette.muted, mono = true))
            }
        }
        row.addView(bubble, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            if (!msg.fromUser) weight = 1f
        })
        box.addView(row)
    }
    contentScroll?.post { contentScroll?.fullScroll(View.FOCUS_DOWN) }
}


internal fun MainActivity.handleUserPrompt(raw: String, fromVoice: Boolean = false) {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return
    val lower = trimmed.lowercase()

    if (fromVoice && lower !in setOf("stop", "idle", "cancel", "abort", "hide", "show", "listen", "voice")) {
        queueVoiceTranscript(trimmed)
        return
    }
    if (lower in setOf("stop", "idle", "cancel", "abort")) {
        voiceLoopActive = false
        updateComposerActions()
        if (pendingVoiceBubbleIdx in messages.indices) messages.removeAt(pendingVoiceBubbleIdx)
        cancelPendingVoiceFlush(clearParts = true)
    } else if (!fromVoice && pendingVoiceParts.isNotEmpty() && lower !in setOf("listen", "voice")) {
        val merged = (pendingVoiceParts + trimmed).joinToString(" ")
        if (pendingVoiceBubbleIdx in messages.indices) messages.removeAt(pendingVoiceBubbleIdx)
        cancelPendingVoiceFlush(clearParts = true)
        dispatchPromptNow(merged, fromVoice = false)
        return
    }
    dispatchPromptNow(trimmed, fromVoice = fromVoice)
}

internal fun MainActivity.pickFileToAttach() {
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
        addCategory(Intent.CATEGORY_OPENABLE)
        type = "*/*"
    }
    runCatching {
        @Suppress("DEPRECATION")
        startActivityForResult(intent, MainActivity.REQ_PICK_FILE)
    }.onFailure {
        Toast.makeText(this, "No file picker available", Toast.LENGTH_SHORT).show()
    }
}

internal fun MainActivity.isReadableTextFile(name: String, mime: String): Boolean {
    if (mime.startsWith("text/") || mime in setOf("application/json", "application/xml", "application/javascript")) return true
    val ext = name.substringAfterLast('.', "").lowercase()
    return ext in setOf(
        "txt", "md", "rs", "kt", "kts", "java", "py", "js", "jsx", "ts", "tsx",
        "json", "toml", "yaml", "yml", "sh", "zsh", "log", "csv", "xml", "html",
        "css", "sql", "ini", "cfg", "conf", "c", "h", "cpp", "go",
    )
}

internal fun MainActivity.renderAttachChip() {
    val row = attachChipRow ?: return
    val scroll = attachChipScroll
    row.removeAllViews()
    if (attachedFiles.isEmpty()) {
        scroll?.visibility = View.GONE
        row.visibility = View.GONE
        updateComposerActions()
        return
    }
    scroll?.visibility = View.VISIBLE
    row.visibility = View.VISIBLE
    updateComposerActions()
    attachedFiles.toList().forEach { att ->
        row.addView(buildAttachmentCard(att) {
            attachedFiles.remove(att)
            renderAttachChip()
        })
    }
}


internal fun MainActivity.dispatchPromptNow(trimmed: String, fromVoice: Boolean = false) {
    val files = attachedFiles.filter { !it.uploading }.toList()
    if (files.isNotEmpty()) {
        attachedFiles.clear()
        renderAttachChip()
    }
    val lower = trimmed.lowercase()
    val payloadParts = files.map { f ->
        when {
            f.content.isNotEmpty() -> {
                val note = if (f.truncated) " (truncated to 16 KB)" else ""
                "Attached file: ${f.name}$note\n```\n${f.content}\n```"
            }
            !f.sharedPath.isNullOrBlank() -> "Attached file: ${f.name} (path: ${f.sharedPath})"
            else -> "Attached file: ${f.name}"
        }
    }
    val payloadMsg = if (payloadParts.isNotEmpty()) {
        payloadParts.joinToString("\n\n") + "\n\n" + trimmed
    } else {
        trimmed
    }
    messages.add(ChatMessage(fromUser = true, text = trimmed, meta = if (files.isNotEmpty()) "FILE" else "", attachments = files))
    if (activeTab != "chat") selectTab("chat") else renderRefresh()

    if (lower == "gpu" || lower == "gpu check" || lower == "device") {
        val g = DeviceGpuProbe.probe(this)
        messages.add(ChatMessage(false, "${g.recommendedBackend}\n${g.recommendationReason}", "${g.abi} · Vulkan ${g.vulkanVersion} · ${g.availRamMb}/${g.totalRamMb} MB"))
        renderRefresh()
        return
    }

    val p = prefs()
    val activeAgent = activeChatAgentOverride.ifBlank { p.getString(MainActivity.KEY_RUNTIME, "codex") ?: "codex" }
    val stt = activeStt()
    val lang = p.getString(MainActivity.KEY_LANG, "te-IN") ?: "te-IN"

    if (lower == "listen" || lower == "voice") {
        // Never log listening state into chat; trigger duplex voice strip directly.
        if (messages.isNotEmpty() && messages.last().fromUser && messages.last().text.equals(trimmed, ignoreCase = true)) {
            messages.removeAt(messages.lastIndex)
            renderRefresh()
        }
        if (ensureMicReady()) {
            voiceLoopActive = true
            updateComposerActions()
            startDuplexListen()
        }
        return
    }

    val controlMethod = if (files.isNotEmpty()) null else when (lower) {
        "status" -> "state"
        "stop", "idle" -> "stop"
        "hide" -> "hide"
        "show" -> "show"
        "swarm" -> "swarm"
        "ping" -> "ping"
        "listen", "voice" -> "listen"
        else -> null
    }

    val (endpoint, token) = savePrefs()
    if (controlMethod != null) {
        io.execute {
            val snap = DaemonClient.send(endpoint, controlMethod, token, "chat-$controlMethod", agent = activeAgent)
            runOnUiThread {
                applySnapshot(snap)
                val reply = if (!snap.online) {
                    "${snap.text}\nTap ● Offline to reconnect, or run: vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt"
                } else when (controlMethod) {
                    "swarm" -> if (snap.workers.isEmpty()) "0 active workers." else snap.workers.joinToString("\n") { "${it.id} (${it.agent}) — ${it.status}" }
                    "hide" -> "HUD hidden."
                    "show" -> "HUD visible."
                    "listen" -> snap.text
                    "stop" -> "Idle."
                    else -> "${snap.text} · ${snap.platform} · ${snap.workers.size} workers"
                }
                messages.add(ChatMessage(false, reply, if (snap.online) "${snap.voice} · ${snap.latencyMs}ms" else "OFFLINE"))
                renderRefresh()
            }
        }
        return
    }

    val pendingIdx = messages.size
    messages.add(ChatMessage(false, "Thinking…", activeAgent))
    if (voiceLoopActive) showVoiceStrip("Thinking…", UiPalette.mint, pulse = true)
    renderRefresh()
    io.execute {
        val res = DaemonClient.sendPrompt(endpoint, payloadMsg, activeAgent, token, projectId = activeProjectId)
        runOnUiThread {
            if (res.snapshot.online) applySnapshot(res.snapshot)
            val meta = if (res.ok) "${res.agent} · ${res.latencyMs}ms" else "ERROR"
            if (pendingIdx < messages.size) {
                messages[pendingIdx] = ChatMessage(false, res.reply, meta)
            } else {
                messages.add(ChatMessage(false, res.reply, meta))
            }
            renderRefresh()
            if (res.ok) {
                refreshSessionsAndProjects()
                if (fromVoice || voiceLoopActive) {
                    speakIfConfigured(res.reply) {
                        if (voiceLoopActive) {
                            // Brief echo guard so mic doesn't capture TTS tail
                            mainHandler.postDelayed({ if (voiceLoopActive) startDuplexListen() }, 350L)
                        } else {
                            hideVoiceStrip()
                        }
                    }
                }
            } else if (voiceLoopActive) {
                showVoiceStrip(res.error.ifBlank { "Agent offline" }, UiPalette.red, pulse = false)
                mainHandler.postDelayed({
                    if (voiceLoopActive && pendingVoiceFlush == null) startDuplexListen()
                }, 1800L)
            }
        }
    }
}

