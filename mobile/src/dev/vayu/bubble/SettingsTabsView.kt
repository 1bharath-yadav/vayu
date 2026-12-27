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

/** Settings home, voice config, agents config, and direct install pills. */
internal fun MainActivity.triggerDirectInstall(id: String, label: String, script: String) {
    if (script.isBlank() || id in installingIds) return
    installingIds.add(id)
    selectTab(activeTab)
    val started = TermuxBridge.installDirect(this, script, label, id)
    if (!started) {
        installingIds.remove(id)
        selectTab(activeTab)
    }
}

internal fun MainActivity.makeDirectInstallPill(id: String, label: String, installed: Boolean, script: String): TextView {
    val busy = id in installingIds
    return when {
        installed -> makePillBadge("Installed", UiPalette.green, UiPalette.bg)
        busy -> makePillBadge("Installing…", UiPalette.mint, UiPalette.surfaceAlt)
        else -> makePillBadge("Install", UiPalette.ink, UiPalette.white).apply {
            setOnClickListener { triggerDirectInstall(id, label, script) }
        }
    }
}

internal fun MainActivity.makeInstallPill(setupId: String): TextView {
    val installed = setupId in getInstalledIds() || setupId in getInstalledModels()
    val rt = CatalogStore.runtimeById(setupId)
    val mod = CatalogStore.modelById(setupId)
    val title = rt?.title ?: mod?.label ?: setupId
    val cmd = rt?.installCmd ?: mod?.installCmd ?: ""
    return makeDirectInstallPill(setupId, title, installed, cmd)
}


internal fun MainActivity.renderVoiceTab(box: LinearLayout) {
    val p = prefs()
    val stt = activeStt()
    val tts = activeTts()
    val sttModel = p.getString(MainActivity.KEY_STT_MODEL, null)
    val ttsModel = p.getString(MainActivity.KEY_TTS_MODEL, null)
    val lang = p.getString(MainActivity.KEY_LANG, "te-IN") ?: "te-IN"
    val sarvamKey = p.getString(MainActivity.KEY_SARVAM_KEY, "") ?: ""
    val installedIds = getInstalledModels() + (p.getStringSet(MainActivity.KEY_SETUP_INSTALLED, emptySet())?.toSet() ?: emptySet())
    val ollamaTags = getOllamaTags()
    val sttList = InferenceCatalog.sttEngines(ollamaTags)
    val ttsList = InferenceCatalog.ttsEngines(ollamaTags)

    val card = makeCard(UiPalette.surface)
    card.addView(makeSettingRow(
        "STT",
        InferenceCatalog.formatValue(sttList, stt, sttModel, installedIds),
    ) {
        showEngineModelSheet(
            title = "Speech to Text",
            engines = sttList,
            currentEngineId = stt,
            currentModelId = sttModel,
            installedIds = installedIds,
            onPick = { eng, mod ->
                p.edit().putString(MainActivity.KEY_STT, eng).putString(MainActivity.KEY_STT_MODEL, mod).apply()
                selectTab("voice")
            },
            onOpenSetup = { setupStep = "models"; selectTab("setup") },
        )
    })
    card.addView(makeHairline())
    card.addView(makeSettingRow(
        "TTS",
        InferenceCatalog.formatValue(ttsList, tts, ttsModel, installedIds),
    ) {
        showEngineModelSheet(
            title = "Text to Speech",
            engines = ttsList,
            currentEngineId = tts,
            currentModelId = ttsModel,
            installedIds = installedIds,
            onPick = { eng, mod ->
                p.edit().putString(MainActivity.KEY_TTS, eng).putString(MainActivity.KEY_TTS_MODEL, mod).apply()
                selectTab("voice")
            },
            onOpenSetup = { setupStep = "models"; selectTab("setup") },
        )
    })
    card.addView(makeHairline())
    card.addView(makeSettingRow("Language", lang) {
        showSimpleChoiceSheet("Language", InferenceCatalog.languages, lang) { chosen ->
            p.edit().putString(MainActivity.KEY_LANG, chosen).apply()
            selectTab("voice")
        }
    })
    if (stt == "sarvam" || tts == "sarvam") {
        card.addView(makeHairline())
        sarvamKeyInput = makeInput(sarvamKey, "SARVAM_API_KEY", password = true)
        card.addView(makeFieldRow("API Key", sarvamKeyInput!!, labelWidthDp = 72))
    }
    val testBox = EditText(this).apply {
        setText(voiceTestText)
        hint = "Type text to speak, or tap Test Mic…"
        setHintTextColor(UiPalette.muted)
        setTextColor(UiPalette.text)
        textSize = 13f
        minLines = 2
        maxLines = 4
        gravity = Gravity.TOP or Gravity.START
        isSingleLine = false
        background = roundedBg(UiPalette.bg, dp(10).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(11), dp(8), dp(11), dp(8))
    }
    voiceTestInput = testBox
    card.addView(spacer(6))
    card.addView(testBox, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
    voiceStatusText = makeLabel("", 11f, UiPalette.muted)
    card.addView(spacer(4))
    card.addView(voiceStatusText)
    card.addView(spacer(6))

    card.addView(makeSideBySide(
        makeButton("Test Voice", UiPalette.white, UiPalette.ink) {
            val k = sarvamKeyInput?.text?.toString()?.trim() ?: sarvamKey
            p.edit().putString(MainActivity.KEY_SARVAM_KEY, k).apply()
            val typed = voiceTestInput?.text?.toString()?.trim().orEmpty()
            voiceTestText = typed
            val sample = typed.ifEmpty {
                if (lang == "te-IN") "నమస్కారం! వాయు సిద్ధంగా ఉంది." else "Vayu voice ready."
            }
            val daemonHost = DaemonClient.parseHostPort(
                p.getString(MainActivity.KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT,
            )?.first ?: "127.0.0.1"
            voiceEngine?.speakConfigured(
                text = sample,
                provider = tts,
                model = ttsModel,
                langTag = lang,
                sarvamKey = k,
                daemonHost = daemonHost,
                onStatus = { m -> runOnUiThread { voiceStatusText?.text = m } },
            )
        },
        makeButton("Test Mic", UiPalette.green, UiPalette.white) {
            if (!ensureMicReady()) return@makeButton
            voiceEngine?.startListeningAndroid(
                lang,
                onResult = { heard -> runOnUiThread {
                    voiceTestText = heard
                    voiceTestInput?.setText(heard)
                    voiceTestInput?.setSelection(heard.length)
                    voiceStatusText?.text = "Transcribed"
                }},
                onStatus = { m -> runOnUiThread { voiceStatusText?.text = m } },
                onErrorCode = { _, label -> runOnUiThread { voiceStatusText?.text = label } },
            )
        },
    ))
    box.addView(card)
    box.addView(spacer(10))

    // Dedicated always-on Voice Activity Detection row (separate from STT models).
    box.addView(makeLabel("Voice Activity (VAD)", 12f, UiPalette.muted, bold = true))
    box.addView(spacer(6))
    val vadCard = makeCard(UiPalette.surface)
    vadCard.addView(LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        val info = LinearLayout(this@renderVoiceTab).apply {
            orientation = LinearLayout.VERTICAL
            addView(makeLabel(InferenceCatalog.vadTitle, 14f, UiPalette.text, bold = true))
            addView(makeLabel(InferenceCatalog.vadRole, 11f, UiPalette.green))
        }
        addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
        val vadInst = getInstalledModels().contains(InferenceCatalog.vadSetupId)
        addView(if (vadInst) makePillBadge("Installed", UiPalette.green, UiPalette.bg) else makeInstallPill(InferenceCatalog.vadSetupId))
    })
    box.addView(vadCard)
    box.addView(spacer(10))

    box.addView(makeLabel("Models", 12f, UiPalette.muted, bold = true))
    box.addView(spacer(6))
    val mCard = makeCard(UiPalette.surface)
    val voiceModels = CatalogStore.models.filter { it.kind in setOf("stt", "tts") }
    voiceModels.forEachIndexed { i, m ->
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(6), 0, dp(6))
            val info = LinearLayout(this@renderVoiceTab).apply {
                orientation = LinearLayout.VERTICAL
                addView(makeLabel(m.label, 13f, UiPalette.text, bold = true))
                addView(makeLabel("${m.runtime} · ${m.kind.uppercase()} · ${m.size}", 11f, UiPalette.muted))
            }
            addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
            addView(makeInstallPill(m.id))
        }
        mCard.addView(row)
        if (i < voiceModels.lastIndex) mCard.addView(divider())
    }
    box.addView(mCard)
}

internal fun MainActivity.renderAgentsTab(box: LinearLayout) {
    val p = prefs()
    val defaultAgent = p.getString(MainActivity.KEY_RUNTIME, "codex") ?: "codex"
    if (selectedAgentTab !in MainActivity.AGENT_IDS) selectedAgentTab = defaultAgent
    val draft = agentDrafts.getOrPut(selectedAgentTab) {
        val fromDaemon = agentConfigs.optJSONObject(selectedAgentTab)
        val fromLocal = p.getString("agent_cfg_$selectedAgentTab", null)
        runCatching {
            when {
                fromDaemon != null -> JSONObject(fromDaemon.toString())
                !fromLocal.isNullOrBlank() -> JSONObject(fromLocal)
                else -> JSONObject()
            }
        }.getOrDefault(JSONObject())
    }
    AgentsView.render(
        ctx = this,
        box = box,
        online = lastSnapshot.online,
        agentIds = MainActivity.AGENT_IDS,
        defaultAgent = defaultAgent,
        selectedAgent = selectedAgentTab,
        draft = draft,
        saving = agentConfigSaving,
        statusNote = agentConfigNote,
        statusColor = agentConfigNoteColor,
        installPill = makeInstallPill(selectedAgentTab),
        onSelectAgent = { chosen ->
            selectedAgentTab = chosen
            agentConfigNote = ""
            selectTab("agents")
        },
        onSetDefault = { chosen ->
            p.edit().putString(MainActivity.KEY_RUNTIME, chosen).apply()
            agentConfigNote = "Default agent set to $chosen"
            agentConfigNoteColor = UiPalette.green
            selectTab("agents")
            val (endpoint, token) = savePrefs()
            io.execute {
                val updated = DaemonClient.saveAgentConfig(endpoint, token, defaultBackend = chosen)
                runOnUiThread {
                    if (updated != null) {
                        agentConfigs = updated.agents
                        agentConfigNote = "Saved default '$chosen' to daemon"
                        agentConfigNoteColor = UiPalette.green
                    } else if (lastSnapshot.online) {
                        agentConfigNote = "Daemon rejected default change"
                        agentConfigNoteColor = UiPalette.amber
                    }
                    if (activeTab == "agents") selectTab("agents")
                }
            }
        },
        onSave = { agent, patch ->
            agentConfigSaving = true
            agentConfigNote = ""
            selectTab("agents")
            val (endpoint, token) = savePrefs()
            p.edit().putString("agent_cfg_$agent", patch.toString()).apply()
            io.execute {
                val updated = DaemonClient.saveAgentConfig(
                    endpoint,
                    token,
                    defaultBackend = p.getString(MainActivity.KEY_RUNTIME, "codex") ?: "codex",
                    agent = agent,
                    configPatch = patch,
                )
                runOnUiThread {
                    agentConfigSaving = false
                    if (updated != null) {
                        agentConfigs = updated.agents
                        agentDrafts[agent] = JSONObject(updated.agents.optJSONObject(agent)?.toString() ?: "{}")
                        agentConfigNote = "Saved $agent config to daemon"
                        agentConfigNoteColor = UiPalette.green
                    } else {
                        agentConfigNote = if (lastSnapshot.online) "Saved locally (daemon update failed)" else "Saved locally (offline)"
                        agentConfigNoteColor = UiPalette.amber
                    }
                    if (activeTab == "agents") selectTab("agents")
                }
            }
        },
        onReset = { agent ->
            val fresh = agentConfigs.optJSONObject(agent)?.toString() ?: "{}"
            agentDrafts[agent] = JSONObject(fresh)
            agentConfigNote = "Reverted unsaved changes for $agent"
            agentConfigNoteColor = UiPalette.muted
            selectTab("agents")
        },
    )
}

internal fun MainActivity.renderLiveSettingsTab(box: LinearLayout) {
    val draft = liveConfigDraft ?: JSONObject(liveConfig.toString()).also { liveConfigDraft = it }
    LiveSettingsView.render(
        ctx = this,
        box = box,
        online = lastSnapshot.online,
        running = liveRunning,
        featureLiveWs = liveFeatureWs,
        draft = draft,
        keys = liveKeys,
        saving = liveConfigSaving,
        statusNote = liveConfigNote,
        statusColor = liveConfigNoteColor,
        onRerender = { selectTab("live") },
        onRefresh = { refreshLiveConfig() },
        onStart = { startLiveFromUi() },
        onStop = { stopLiveFromUi() },
        onSave = { patch ->
            val (endpoint, token) = savePrefs()
            liveConfigSaving = true
            selectTab("live")
            io.execute {
                val updated = DaemonClient.saveLiveConfig(endpoint, token, patch)
                runOnUiThread {
                    liveConfigSaving = false
                    if (updated != null) {
                        liveRunning = updated.running
                        liveFeatureWs = updated.featureLiveWs
                        liveConfig = updated.config
                        liveKeys = updated.keys
                        liveConfigDraft = JSONObject(updated.config.toString())
                        liveConfigNote = "Saved live configuration to daemon"
                        liveConfigNoteColor = UiPalette.green
                    } else {
                        liveConfigNote = "Failed to save (daemon offline or invalid config)"
                        liveConfigNoteColor = UiPalette.amber
                    }
                    updateComposerActions()
                    if (activeTab == "live") selectTab("live")
                }
            }
        },
        onSaveKey = { keyName, value ->
            val (endpoint, token) = savePrefs()
            io.execute {
                val updated = DaemonClient.setApiKey(endpoint, token, keyName, value, clear = false)
                runOnUiThread {
                    if (updated != null) {
                        liveKeys = updated.keys
                        liveConfigNote = "Saved $keyName (0600)"
                        liveConfigNoteColor = UiPalette.green
                    } else {
                        liveConfigNote = "Failed to save $keyName"
                        liveConfigNoteColor = UiPalette.amber
                    }
                    if (activeTab == "live") selectTab("live")
                }
            }
        },
        onClearKey = { keyName ->
            val (endpoint, token) = savePrefs()
            io.execute {
                val updated = DaemonClient.setApiKey(endpoint, token, keyName, null, clear = true)
                runOnUiThread {
                    if (updated != null) {
                        liveKeys = updated.keys
                        liveConfigNote = "Cleared $keyName"
                        liveConfigNoteColor = UiPalette.muted
                    } else {
                        liveConfigNote = "Failed to clear $keyName"
                        liveConfigNoteColor = UiPalette.amber
                    }
                    if (activeTab == "live") selectTab("live")
                }
            }
        },
    )
}

internal fun MainActivity.refreshLiveConfig() {
    val (endpoint, token) = savePrefs()
    io.execute {
        val snap = DaemonClient.fetchLiveConfig(endpoint, token) ?: return@execute
        runOnUiThread {
            liveRunning = snap.running
            liveFeatureWs = snap.featureLiveWs
            liveConfig = snap.config
            liveKeys = snap.keys
            liveConfigDraft = JSONObject(snap.config.toString())
            updateComposerActions()
            if (activeTab == "live" && !liveConfigSaving) selectTab("live")
        }
    }
}

internal fun MainActivity.startLiveFromUi() {
    LocalBridgeServer.ensureStarted(this)
    val (endpoint, token) = savePrefs()
    io.execute {
        val (ok, msg) = DaemonClient.liveStart(endpoint, token)
        runOnUiThread {
            val warnAudio = msg.contains("audio bridge", ignoreCase = true)
            if (ok) {
                liveRunning = true
                liveConfigNote = msg
                liveConfigNoteColor = if (warnAudio) UiPalette.amber else UiPalette.green
                if (activeTab != "live" || warnAudio) {
                    Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
                }
            } else {
                liveConfigNote = msg
                liveConfigNoteColor = UiPalette.amber
                Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
            }
            updateComposerActions()
            if (activeTab == "live") selectTab("live")
        }
    }
}

internal fun MainActivity.stopLiveFromUi() {
    val (endpoint, token) = savePrefs()
    io.execute {
        val (ok, msg) = DaemonClient.liveStop(endpoint, token)
        runOnUiThread {
            if (ok) liveRunning = false
            liveConfigNote = msg
            liveConfigNoteColor = if (ok) UiPalette.muted else UiPalette.amber
            updateComposerActions()
            if (activeTab == "live") selectTab("live")
        }
    }
}

internal fun MainActivity.refreshAgentConfig() {
    val (endpoint, token) = savePrefs()
    io.execute {
        val snap = DaemonClient.fetchAgentConfig(endpoint, token) ?: return@execute
        runOnUiThread {
            agentConfigs = snap.agents
            if (snap.defaultBackend in MainActivity.AGENT_IDS) {
                prefs().edit().putString(MainActivity.KEY_RUNTIME, snap.defaultBackend).apply()
            }
            if (activeTab == "agents" && !agentConfigSaving) {
                agentDrafts.remove(selectedAgentTab)
                selectTab("agents")
            }
        }
    }
}


internal fun MainActivity.renderSettingsHome(box: LinearLayout) {
    val p = prefs()
    val stt = p.getString(MainActivity.KEY_STT, "android") ?: "android"
    val tts = p.getString(MainActivity.KEY_TTS, "android") ?: "android"
    val lang = p.getString(MainActivity.KEY_LANG, "te-IN") ?: "te-IN"
    val runtime = p.getString(MainActivity.KEY_RUNTIME, "codex") ?: "codex"
    val endpoint = p.getString(MainActivity.KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
    val rts = getInstalledIds().size
    val mods = getInstalledModels().size
    val daemonLabel = if (lastSnapshot.online) lastSnapshot.voice else "Offline"
    val daemonColor = if (lastSnapshot.online) UiPalette.green else UiPalette.muted
    val ver = runCatching { packageManager.getPackageInfo(packageName, 0).versionName }.getOrNull().orEmpty()

    SidebarViews.renderSettingsHome(
        ctx = this,
        box = box,
        sections = listOf(
            "Preferences" to listOf(
                SettingsNavRow("voice", "Voice", "Speech, TTS, language & VAD", "$stt · $lang") {
                    selectTab("voice")
                },
                SettingsNavRow(
                    "live",
                    "Live Providers",
                    "Gemini Live, grid overlay & API keys",
                    if (liveRunning) "Running" else liveConfig.optString("model", "gemini-4-live"),
                    if (liveRunning) UiPalette.green else UiPalette.muted,
                ) {
                    liveConfigNote = ""
                    refreshLiveConfig()
                    selectTab("live")
                },
                SettingsNavRow("agents", "Agents", "Default agent & CLI flags", runtime) {
                    selectedAgentTab = runtime
                    agentConfigNote = ""
                    refreshAgentConfig()
                    selectTab("agents")
                },
                SettingsNavRow(
                    "swarm",
                    "Swarm",
                    "First Mate, capacity & crew dispatch",
                    "${swarmConfig.optString("role", "firstmate").ifBlank { "firstmate" }} · ${swarmConfig.optString("backend", "auto").ifBlank { "auto" }}",
                ) {
                    swarmConfigNote = ""
                    refreshSwarmConfig()
                    selectTab("swarm")
                },
                SettingsNavRow(
                    "plugins",
                    "Plugins",
                    "Skills, built-ins & skills.sh",
                    "${skillsList.count { it.enabled }} on",
                ) {
                    refreshSessionsAndProjects()
                    selectTab("plugins")
                },
            ),
            "System" to listOf(
                SettingsNavRow("device", "Device & Daemon", "Self-ADB, Fast AX, GPU & bubble", daemonLabel, daemonColor) {
                    selectTab("device")
                },
                SettingsNavRow("setup", "Setup & Models", "Runtimes, local weights & sync", "$rts · $mods") {
                    selectTab("setup")
                },
            ),
            "App" to listOf(
                SettingsNavRow("overlay", "Bubble Overlay", "Launch floating quick bubble") {
                    onStartBubble()
                },
                SettingsNavRow("info", "About", "Version & daemon endpoint", ver.ifBlank { "dev" }) {
                    AlertDialog.Builder(this)
                        .setTitle("Vayu")
                        .setMessage("Version: ${ver.ifBlank { "dev" }}\nDaemon: $endpoint\nVoice: $stt / $tts")
                        .setPositiveButton("OK", null)
                        .show()
                },
            ),
        ),
    )
}

