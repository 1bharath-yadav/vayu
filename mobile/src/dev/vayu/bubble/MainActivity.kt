package dev.vayu.bubble

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.util.concurrent.Executors

private data class ChatMessage(val fromUser: Boolean, val text: String, val meta: String = "")

class MainActivity : Activity() {
    companion object {
        const val PREFS = "vayu_bubble_prefs"
        const val KEY_ENDPOINT = "endpoint"
        const val KEY_TOKEN = "token"
        const val KEY_RUNTIME = "selected_runtime"
        const val KEY_STT = "stt_provider"
        const val KEY_STT_MODEL = "stt_model"
        const val KEY_TTS = "tts_provider"
        const val KEY_TTS_MODEL = "tts_model"
        const val KEY_VISION_ENGINE = "vision_engine"
        const val KEY_VISION_MODEL = "vision_model"
        const val KEY_LANG = "voice_lang"
        const val KEY_SARVAM_KEY = "sarvam_key"
        const val KEY_SETUP_INSTALLED = "setup_installed_ids"
        const val KEY_GPU_PREF = "gpu_backend_pref"
        private const val REQ_OVERLAY = 1001
        private const val REQ_AUDIO = 1002
        private const val REQ_NOTIF = 1004
        private const val TRANSCRIPT_WAIT_MS = 3000L
        private val AGENT_IDS = listOf("omp", "codex", "claude", "opencode")
        private val GPU_MODES = listOf("auto", "remote", "vulkan", "opencl")
    }

    private val io = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())
    private val pendingVoiceParts = mutableListOf<String>()
    private var pendingVoiceBubbleIdx: Int = -1
    private var pendingVoiceFlush: Runnable? = null
    private val messages = mutableListOf<ChatMessage>()
    private var voiceEngine: VoiceEngine? = null
    private var endpointInput: EditText? = null
    private var tokenInput: EditText? = null
    private var sarvamKeyInput: EditText? = null
    private var voiceStatusText: TextView? = null
    private var voiceTestInput: EditText? = null
    private var voiceTestText: String = ""
    private var composerInput: EditText? = null
    private var statusBadge: TextView? = null
    private var contentBox: LinearLayout? = null
    private var contentScroll: ScrollView? = null
    private var composerBar: LinearLayout? = null
    private val tabButtons: MutableMap<String, TextView> = mutableMapOf()
    private var activeTab: String = "chat"
    private var setupModelFilter: String = "all"
    private var setupStep: String = "runtimes" // "runtimes" | "models"
    private val installingIds: MutableSet<String> = mutableSetOf()
    private var lastSnapshot: DaemonSnapshot = DaemonSnapshot.offline()

    private val probeReceiver = object : android.content.BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            intent?.getStringExtra("finished_install_id")?.let { installingIds.remove(it) }
            if (activeTab in setOf("voice", "device", "agents", "setup")) {
                selectTab(activeTab)
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        CatalogStore.loadCached(this)
        voiceEngine = VoiceEngine(this)
        window.statusBarColor = UiPalette.bg
        window.navigationBarColor = UiPalette.bg
        setContentView(buildRoot())
        selectTab("chat")

        val filter = android.content.IntentFilter(TermuxProbeReceiver.ACTION_PROBE_UPDATED)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(probeReceiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(probeReceiver, filter)
        }

        syncCatalogAndProbe(forceCatalog = false)

        if (canDrawOverlays() && intent?.getBooleanExtra("from_bubble", false) != true) {
            val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            startBubbleService(
                prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT,
                prefs.getString(KEY_TOKEN, "") ?: "",
            )
        }
        refreshDaemonStatus()
    }

    override fun onResume() {
        super.onResume()
        refreshDaemonStatus()
        if (activeTab == "device") selectTab("device")
        val lastProbe = prefs().getLong(TermuxProbeReceiver.KEY_LAST_PROBE_MS, 0L)
        if (System.currentTimeMillis() - lastProbe > 15_000L) {
            TermuxBridge.probeEnvironment(this)
        }
    }

    override fun onDestroy() {
        runCatching { unregisterReceiver(probeReceiver) }
        cancelPendingVoiceFlush(clearParts = true)
        voiceEngine?.shutdown()
        voiceEngine = null
        io.shutdownNow()
        super.onDestroy()
    }

    private fun syncCatalogAndProbe(forceCatalog: Boolean) {
        io.execute {
            CatalogStore.refresh(this, force = forceCatalog)
            runOnUiThread {
                TermuxBridge.probeEnvironment(this)
                if (activeTab in setOf("voice", "device", "setup")) {
                    selectTab(activeTab)
                }
            }
        }
    }

    private fun getInstalledModels(): Set<String> =
        prefs().getStringSet(TermuxProbeReceiver.KEY_INSTALLED_MODELS, emptySet())?.toSet() ?: emptySet()

    private fun getOllamaTags(): Set<String> =
        prefs().getStringSet(TermuxProbeReceiver.KEY_OLLAMA_TAGS, emptySet())?.toSet() ?: emptySet()

    private fun canDrawOverlays(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Settings.canDrawOverlays(this)

    private fun prefs() = getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun getInstalledIds(): MutableSet<String> =
        (prefs().getStringSet(KEY_SETUP_INSTALLED, emptySet()) ?: emptySet()).toMutableSet()

    private fun buildRoot(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(UiPalette.bg)
            setPadding(dp(12), dp(10), dp(12), dp(10))
        }

        // Top bar: [＋]   Vayu   [● status]
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(makeCircleBtn("＋", 34, UiPalette.surface, UiPalette.text, UiPalette.border) {
                messages.clear()
                selectTab("chat")
                val (endpoint, token) = savePrefs()
                io.execute {
                    val snap = DaemonClient.send(endpoint, "reset_session", token, "chat-reset")
                    runOnUiThread { if (snap.online) applySnapshot(snap) }
                }
            })
            addView(makeLabel("Vayu", 16f, UiPalette.text, bold = true).apply {
                gravity = Gravity.CENTER
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            statusBadge = makePillBadge("● Offline", UiPalette.muted, UiPalette.surface).apply {
                setOnClickListener { refreshDaemonStatus() }
            }
            addView(statusBadge)
        }
        root.addView(header)
        root.addView(spacer(8))

        // Segmented 5-tab bar
        val tabs = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(3), dp(3), dp(3), dp(3))
        }
        listOf("chat" to "Chat", "voice" to "Voice", "agents" to "Agents", "device" to "Device", "setup" to "Setup").forEach { (key, title) ->
            val tv = makeLabel(title, 11f, UiPalette.muted, bold = true).apply {
                gravity = Gravity.CENTER
                setPadding(dp(4), dp(7), dp(4), dp(7))
                setOnClickListener { selectTab(key) }
            }
            tabButtons[key] = tv
            tabs.addView(tv, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        }
        root.addView(tabs)
        root.addView(spacer(10))

        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
            isFillViewport = true
        }
        contentBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        scroll.addView(contentBox)
        contentScroll = scroll
        root.addView(scroll)

        // Chat composer
        val composer = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedBg(UiPalette.surfaceAlt, dp(26).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(8), dp(6), dp(8), dp(6))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        }
        composer.addView(makeCircleBtn("◎", 34, UiPalette.surface, UiPalette.green, UiPalette.border) {
            val next = if (lastSnapshot.voice.equals("LISTENING", true)) "stop" else "listen"
            handleUserPrompt(next)
        })
        composerInput = EditText(this).apply {
            hint = "Message…"
            setHintTextColor(UiPalette.muted)
            setTextColor(UiPalette.text)
            textSize = 14f
            background = null
            isSingleLine = true
            setPadding(dp(10), dp(6), dp(8), dp(6))
        }
        composer.addView(composerInput, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        composer.addView(makeCircleBtn("↑", 34, UiPalette.white, UiPalette.ink) {
            val raw = composerInput?.text?.toString()?.trim().orEmpty()
            composerInput?.setText("")
            handleUserPrompt(if (raw.isNotEmpty()) raw else "status")
        })
        composerBar = composer
        root.addView(composer)

        return root
    }

    private fun selectTab(tab: String) {
        if (activeTab == "voice") voiceTestInput?.text?.toString()?.let { voiceTestText = it }
        activeTab = tab
        tabButtons.forEach { (key, tv) ->
            val on = key == tab
            tv.setTextColor(if (on) UiPalette.text else UiPalette.muted)
            tv.background = if (on) roundedBg(UiPalette.surfaceAlt, dp(999).toFloat()) else null
        }
        composerBar?.visibility = if (tab == "chat") View.VISIBLE else View.GONE
        val box = contentBox ?: return
        box.removeAllViews()
        when (tab) {
            "chat" -> renderChatTab(box)
            "voice" -> renderVoiceTab(box)
            "agents" -> renderAgentsTab(box)
            "device" -> renderDeviceTab(box)
            "setup" -> renderSetupTab(box)
        }
    }

    private fun triggerDirectInstall(id: String, label: String, script: String) {
        if (script.isBlank() || id in installingIds) return
        installingIds.add(id)
        selectTab(activeTab)
        val started = TermuxBridge.installDirect(this, script, label, id)
        if (!started) {
            installingIds.remove(id)
            selectTab(activeTab)
        }
    }

    private fun makeDirectInstallPill(id: String, label: String, installed: Boolean, script: String): TextView {
        val busy = id in installingIds
        return when {
            installed -> makePillBadge("Installed", UiPalette.green, UiPalette.bg)
            busy -> makePillBadge("Installing…", UiPalette.mint, UiPalette.surfaceAlt)
            else -> makePillBadge("Install", UiPalette.ink, UiPalette.white).apply {
                setOnClickListener { triggerDirectInstall(id, label, script) }
            }
        }
    }

    private fun makeInstallPill(setupId: String): TextView {
        val installed = setupId in getInstalledIds() || setupId in getInstalledModels()
        val rt = CatalogStore.runtimeById(setupId)
        val mod = CatalogStore.modelById(setupId)
        val title = rt?.title ?: mod?.label ?: setupId
        val cmd = rt?.installCmd ?: mod?.installCmd ?: ""
        return makeDirectInstallPill(setupId, title, installed, cmd)
    }

    private fun renderChatTab(box: LinearLayout) {
        if (messages.isEmpty()) {
            val empty = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER
                setPadding(dp(16), dp(36), dp(16), dp(16))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
            }
            empty.addView(makeLabel("Vayu", 26f, UiPalette.text, bold = true).apply { gravity = Gravity.CENTER })
            if (!lastSnapshot.online) {
                empty.addView(spacer(10))
                val connectBtn = makeButton("Connect", UiPalette.green, UiPalette.white) {
                    connectDaemonInTermux()
                }
                empty.addView(connectBtn, LinearLayout.LayoutParams(dp(160), LinearLayout.LayoutParams.WRAP_CONTENT))
            }
            empty.addView(spacer(16))
            val r1 = makeSideBySide(
                makeButton("Status", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { handleUserPrompt("status") },
                makeButton("Swarm", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { handleUserPrompt("swarm") },
            )
            val r2 = makeSideBySide(
                makeButton("Listen", UiPalette.surfaceAlt, UiPalette.green, UiPalette.border) { handleUserPrompt("listen") },
                makeButton("GPU", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { handleUserPrompt("gpu") },
            )
            empty.addView(r1)
            empty.addView(spacer(8))
            empty.addView(r2)
            box.addView(empty)
            return
        }

        messages.forEach { msg ->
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

    private fun renderVoiceTab(box: LinearLayout) {
        val p = prefs()
        val stt = p.getString(KEY_STT, "android") ?: "android"
        val tts = p.getString(KEY_TTS, "android") ?: "android"
        val sttModel = p.getString(KEY_STT_MODEL, null)
        val ttsModel = p.getString(KEY_TTS_MODEL, null)
        val lang = p.getString(KEY_LANG, "te-IN") ?: "te-IN"
        val sarvamKey = p.getString(KEY_SARVAM_KEY, "") ?: ""
        val installedIds = getInstalledModels() + (p.getStringSet(KEY_SETUP_INSTALLED, emptySet())?.toSet() ?: emptySet())
        val ollamaTags = getOllamaTags()
        val apiReady = TermuxBridge.isTermuxApiInstalled(this)
        val sttList = InferenceCatalog.sttEngines(ollamaTags)
        val ttsList = InferenceCatalog.ttsEngines(ollamaTags)

        val card = makeCard(UiPalette.surface)
        card.addView(makeSettingRow(
            "STT",
            InferenceCatalog.formatValue(sttList, stt, sttModel, installedIds, apiReady),
        ) {
            showEngineModelSheet(
                title = "Speech to Text",
                engines = sttList,
                currentEngineId = stt,
                currentModelId = sttModel,
                installedIds = installedIds,
                termuxApiInstalled = apiReady,
                onPick = { eng, mod ->
                    p.edit().putString(KEY_STT, eng).putString(KEY_STT_MODEL, mod).apply()
                    selectTab("voice")
                },
                onOpenSetup = { setupStep = "models"; selectTab("setup") },
            )
        })
        card.addView(makeHairline())
        card.addView(makeSettingRow(
            "TTS",
            InferenceCatalog.formatValue(ttsList, tts, ttsModel, installedIds, apiReady),
        ) {
            showEngineModelSheet(
                title = "Text to Speech",
                engines = ttsList,
                currentEngineId = tts,
                currentModelId = ttsModel,
                installedIds = installedIds,
                termuxApiInstalled = apiReady,
                onPick = { eng, mod ->
                    p.edit().putString(KEY_TTS, eng).putString(KEY_TTS_MODEL, mod).apply()
                    selectTab("voice")
                },
                onOpenSetup = { setupStep = "models"; selectTab("setup") },
            )
        })
        card.addView(makeHairline())
        card.addView(makeSettingRow("Language", lang) {
            showSimpleChoiceSheet("Language", InferenceCatalog.languages, lang) { chosen ->
                p.edit().putString(KEY_LANG, chosen).apply()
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
                p.edit().putString(KEY_SARVAM_KEY, k).apply()
                val typed = voiceTestInput?.text?.toString()?.trim().orEmpty()
                voiceTestText = typed
                val sample = typed.ifEmpty {
                    if (lang == "te-IN") "నమస్కారం! వాయు సిద్ధంగా ఉంది." else "Vayu voice ready."
                }
                when (tts) {
                    "sarvam" -> voiceEngine?.speakSarvam(sample, k, "bulbul:v4-flash", lang) { m -> runOnUiThread { voiceStatusText?.text = m } }
                    "termux" -> {
                        TermuxBridge.speakViaTermuxApi(this, sample, lang)
                        voiceStatusText?.text = "termux-tts-speak"
                    }
                    "openai-http" -> voiceStatusText?.text = "OpenAI HTTP :8880"
                    "ollama" -> voiceStatusText?.text = "Ollama LAN"
                    "sherpa-onnx" -> voiceStatusText?.text = "sherpa-onnx · ${ttsModel ?: "local"}"
                    else -> voiceEngine?.speakAndroid(sample, lang) { m -> runOnUiThread { voiceStatusText?.text = m } }
                }
            },
            makeButton("Test Mic", UiPalette.green, UiPalette.white) {
                if (stt == "termux") {
                    TermuxBridge.listenViaTermuxApi(this)
                    voiceStatusText?.text = "termux-speech-to-text"
                    return@makeButton
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), REQ_AUDIO)
                    return@makeButton
                }
                voiceEngine?.startListeningAndroid(
                    lang,
                    onResult = { heard -> runOnUiThread {
                        voiceTestText = heard
                        voiceTestInput?.setText(heard)
                        voiceTestInput?.setSelection(heard.length)
                        voiceStatusText?.text = "Transcribed"
                    }},
                    onStatus = { m -> runOnUiThread { voiceStatusText?.text = m } },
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
            val info = LinearLayout(this@MainActivity).apply {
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
                val info = LinearLayout(this@MainActivity).apply {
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

    private fun renderAgentsTab(box: LinearLayout) {
        val p = prefs()
        val selectedAgent = p.getString(KEY_RUNTIME, "codex") ?: "codex"

        val topCard = makeCard(UiPalette.surface)
        topCard.addView(makeSettingRow("Default", selectedAgent) {
            showSimpleChoiceSheet("Default Agent", AGENT_IDS, selectedAgent) { chosen ->
                p.edit().putString(KEY_RUNTIME, chosen).apply()
                selectTab("agents")
            }
        })
        box.addView(topCard)
        box.addView(spacer(10))

        val listCard = makeCard(UiPalette.surface)
        val agents = CatalogStore.runtimes.filter { it.group == "Agents" }
        agents.forEachIndexed { i, rt ->
            val isDefault = selectedAgent == rt.id
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(7), 0, dp(7))
                val info = LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(makeLabel(rt.id + if (isDefault) "  •" else "", 14f, if (isDefault) UiPalette.green else UiPalette.text, bold = true))
                    addView(makeLabel("${rt.badge} · ${rt.size}", 11f, UiPalette.muted))
                }
                addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                addView(makeInstallPill(rt.id))
                setOnClickListener {
                    p.edit().putString(KEY_RUNTIME, rt.id).apply()
                    selectTab("agents")
                }
            }
            listCard.addView(row)
            if (i < agents.lastIndex) listCard.addView(divider())
        }
        box.addView(listCard)
    }

    private fun renderDeviceTab(box: LinearLayout) {
        val p = prefs()
        val savedEndpoint = p.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val savedToken = p.getString(KEY_TOKEN, "") ?: ""
        val gpuPref = p.getString(KEY_GPU_PREF, "auto") ?: "auto"

        val conn = makeCard(UiPalette.surface)
        endpointInput = makeInput(savedEndpoint, DaemonClient.DEFAULT_ENDPOINT)
        tokenInput = makeInput(savedToken, "Bearer token (optional)", password = true)
        conn.addView(makeFieldRow("Daemon", endpointInput!!, labelWidthDp = 64))
        conn.addView(makeFieldRow("Token", tokenInput!!, labelWidthDp = 64))
        conn.addView(spacer(6))
        val btns = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        btns.addView(makeButton("Start Bubble", UiPalette.white, UiPalette.ink) { onStartBubble() }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        btns.addView(makeButton("Stop", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            stopService(Intent(this, BubbleService::class.java))
            Toast.makeText(this, "Bubble stopped", Toast.LENGTH_SHORT).show()
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        btns.addView(makeButton("Save", UiPalette.surfaceAlt, UiPalette.green, UiPalette.border) {
            savePrefs()
            refreshDaemonStatus()
        })
        conn.addView(btns)
        conn.addView(spacer(6))
        val adbOk = p.getBoolean(TermuxProbeReceiver.KEY_ADB_OK, false)
        val adbListening = SelfAdbPairManager.listening
        conn.addView(spacer(4))
        conn.addView(makeHairline())
        val adbRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(8), 0, dp(2))
            addView(
                makeLabel("Self-ADB", 14f, UiPalette.text),
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f),
            )
            when {
                adbOk -> addView(makePillBadge("Connected", UiPalette.green, UiPalette.bg))
                adbListening -> {
                    addView(makePillBadge("Listening…", UiPalette.mint, UiPalette.surfaceAlt).apply {
                        setOnClickListener {
                            SelfAdbPairManager.stop(this@MainActivity)
                            selectTab("device")
                        }
                    })
                    addView(View(this@MainActivity).apply { layoutParams = LinearLayout.LayoutParams(dp(6), 1) })
                    addView(makePillBadge("Dev Options", UiPalette.ink, UiPalette.white).apply {
                        setOnClickListener { SelfAdbPairManager.openDevOptionsWithPrompt(this@MainActivity) }
                    })
                }
                else -> addView(makePillBadge("Setup", UiPalette.ink, UiPalette.white).apply {
                    setOnClickListener {
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                            checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED
                        ) {
                            requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), REQ_NOTIF)
                        }
                        SelfAdbPairManager.startListening(this@MainActivity)
                        selectTab("device")
                    }
                })
            }
        }
        conn.addView(adbRow)
        conn.addView(spacer(4))
        conn.addView(makeHairline())
        val axRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(8), 0, dp(2))
            addView(
                makeLabel("Fast AX", 14f, UiPalette.text),
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f),
            )
            if (VayuAccessibilityService.isRunning) {
                addView(makePillBadge("ON", UiPalette.green, UiPalette.bg))
            } else {
                addView(makePillBadge("Enable", UiPalette.ink, UiPalette.white).apply {
                    setOnClickListener {
                        runCatching { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
                            .onFailure { Toast.makeText(this@MainActivity, "Open Accessibility Settings", Toast.LENGTH_SHORT).show() }
                    }
                })
            }
        }
        conn.addView(axRow)
        box.addView(conn)
        box.addView(spacer(10))

        val gpu = DeviceGpuProbe.probe(this)
        val hw = makeCard(UiPalette.surface)
        hw.addView(makeSideBySide(
            makeStatRow("ABI", "${gpu.abi} · API ${gpu.sdkInt}"),
            makeStatRow("RAM", "${gpu.availRamMb}/${gpu.totalRamMb} MB"),
            gapDp = 12,
        ))
        hw.addView(makeSideBySide(
            makeStatRow("GL ES", gpu.glEsVersion),
            makeStatRow("Vulkan", if (gpu.vulkanSupported) gpu.vulkanVersion else "no"),
            gapDp = 12,
        ))
        hw.addView(makeHairline())
        hw.addView(makeSettingRow("Compute", gpuPref) {
            showSimpleChoiceSheet("Compute", GPU_MODES, gpuPref) { chosen ->
                p.edit().putString(KEY_GPU_PREF, chosen).apply()
                selectTab("device")
            }
        })
        box.addView(hw)
        box.addView(spacer(10))

        // Live Observe Pipeline — honest status of what actually runs on Android.
        box.addView(makeLabel("Observe Pipeline", 12f, UiPalette.muted, bold = true))
        box.addView(spacer(6))
        val visCard = makeCard(UiPalette.surface)
        val installedIds = getInstalledModels() + (p.getStringSet(KEY_SETUP_INSTALLED, emptySet())?.toSet() ?: emptySet())
        val ollamaTags = getOllamaTags()
        val vlmList = InferenceCatalog.vlmEngines(ollamaTags)
        val vlmEng = p.getString(KEY_VISION_ENGINE, "llama.cpp") ?: "llama.cpp"
        val vlmMod = p.getString(KEY_VISION_MODEL, null)

        InferenceCatalog.visionLayers.forEachIndexed { idx, layer ->
            val ready = when (layer.id) {
                "fast-ax" -> VayuAccessibilityService.isRunning
                "raw-grid" -> true
                else -> layer.setupId != null && installedIds.contains(layer.setupId)
            }
            val subtitle = if (layer.configurable) {
                InferenceCatalog.formatValue(vlmList, vlmEng, vlmMod, installedIds, false)
            } else {
                layer.role
            }
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(9), 0, dp(9))
                val info = LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(makeLabel(layer.title, 13f, UiPalette.text, bold = true))
                    addView(makeLabel(subtitle, 11f, UiPalette.muted))
                }
                addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                val chipText = when {
                    layer.alwaysOn -> "Always"
                    ready -> "Ready"
                    else -> "Off"
                }
                addView(
                    makePillBadge(
                        chipText,
                        if (ready) UiPalette.green else UiPalette.muted,
                        if (ready) UiPalette.surfaceAlt else UiPalette.bg,
                    ),
                )
                if (layer.configurable) {
                    setOnClickListener {
                        showEngineModelSheet(
                            title = "VLM Grounding",
                            engines = vlmList,
                            currentEngineId = vlmEng,
                            currentModelId = vlmMod,
                            installedIds = installedIds,
                            termuxApiInstalled = false,
                            onPick = { eng, mod ->
                                p.edit()
                                    .putString(KEY_VISION_ENGINE, eng)
                                    .putString(KEY_VISION_MODEL, mod)
                                    .apply()
                                selectTab("device")
                            },
                            onOpenSetup = { setupStep = "models"; selectTab("setup") },
                        )
                    }
                }
            }
            visCard.addView(row)
            if (idx < InferenceCatalog.visionLayers.lastIndex) visCard.addView(makeHairline())
        }
        box.addView(visCard)
        box.addView(spacer(10))

        box.addView(makeLabel("Tools", 12f, UiPalette.muted, bold = true))
        box.addView(spacer(6))
        val toolCard = makeCard(UiPalette.surface)
        val tools = CatalogStore.runtimes.filter { it.group == "Tools" }
        tools.forEachIndexed { i, item ->
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(6), 0, dp(6))
                val info = LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(makeLabel(item.title, 13f, UiPalette.text, bold = true))
                    addView(makeLabel("${item.badge} · ${item.size}", 11f, UiPalette.muted))
                }
                addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                addView(makeInstallPill(item.id))
            }
            toolCard.addView(row)
            if (i < tools.lastIndex) toolCard.addView(divider())
        }
        box.addView(toolCard)
    }

    private fun renderSetupTab(box: LinearLayout) {
        val installedRts = getInstalledIds()
        val installedMods = getInstalledModels()
        val probeErr = prefs().getString(TermuxProbeReceiver.KEY_LAST_PROBE_ERR, null)

        // Clean 2-step switcher: 1. Runtimes -> 2. Models + live Sync button
        val topCard = makeCard(UiPalette.surface)
        val stepRow = makeSideBySide(
            makeButton(
                "1 · Runtimes",
                if (setupStep == "runtimes") UiPalette.white else UiPalette.surfaceAlt,
                if (setupStep == "runtimes") UiPalette.ink else UiPalette.text,
                UiPalette.border,
            ) { setupStep = "runtimes"; selectTab("setup") },
            makeButton(
                "2 · Models",
                if (setupStep == "models") UiPalette.white else UiPalette.surfaceAlt,
                if (setupStep == "models") UiPalette.ink else UiPalette.text,
                UiPalette.border,
            ) { setupStep = "models"; selectTab("setup") },
        )
        topCard.addView(stepRow)
        topCard.addView(spacer(6))
        val metaRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            val srcText = if (probeErr != null) "Probe: $probeErr" else "Catalog: ${CatalogStore.lastSource} · ${installedRts.size} runtimes, ${installedMods.size} models"
            addView(makeLabel(srcText, 11f, if (probeErr != null) UiPalette.amber else UiPalette.muted),
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
            addView(makeButton("↻ Sync", UiPalette.surfaceAlt, UiPalette.green, UiPalette.border) {
                syncCatalogAndProbe(forceCatalog = true)
                Toast.makeText(this@MainActivity, "Syncing catalog & Termux…", Toast.LENGTH_SHORT).show()
            })
        }
        topCard.addView(metaRow)
        box.addView(topCard)
        box.addView(spacer(10))

        if (setupStep == "runtimes") {
            val rts = CatalogStore.runtimes
            if (rts.isEmpty()) {
                val empty = makeCard(UiPalette.surface)
                empty.addView(makeLabel("Tap ↻ Sync to load runtime catalog.", 13f, UiPalette.muted))
                box.addView(empty)
            } else {
                listOf("Inferences", "Tools", "Agents").forEach { grp ->
                    val items = rts.filter { it.group == grp }
                    if (items.isEmpty()) return@forEach
                    box.addView(makeLabel(grp, 12f, UiPalette.muted, bold = true))
                    box.addView(spacer(5))
                    val card = makeCard(UiPalette.surface)
                    items.forEachIndexed { idx, rt ->
                        val isInst = rt.id in installedRts
                        val row = LinearLayout(this).apply {
                            orientation = LinearLayout.HORIZONTAL
                            gravity = Gravity.CENTER_VERTICAL
                            setPadding(0, dp(7), 0, dp(7))
                            val info = LinearLayout(this@MainActivity).apply {
                                orientation = LinearLayout.VERTICAL
                                addView(makeLabel(rt.title, 13f, UiPalette.text, bold = true))
                                addView(makeLabel("${rt.kind.uppercase()} · ${rt.size}", 11f, UiPalette.muted))
                            }
                            addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                            addView(makeDirectInstallPill(rt.id, rt.title, isInst, rt.installCmd))
                        }
                        card.addView(row)
                        if (idx < items.lastIndex) card.addView(divider())
                    }
                    box.addView(card)
                    box.addView(spacer(8))
                }
            }
        } else {
            // Step 2: Models filtered dynamically by runtime chips
            val filterRts = listOf("all") + CatalogStore.models.map { it.runtime }.distinct()
            val chipBar = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            val chipScroll = android.widget.HorizontalScrollView(this).apply {
                isHorizontalScrollBarEnabled = false
                addView(chipBar)
            }
            filterRts.forEach { rid ->
                val active = setupModelFilter == rid
                val chip = TextView(this).apply {
                    text = if (rid == "all") "All" else rid
                    textSize = 12f
                    setTextColor(if (active) UiPalette.ink else UiPalette.text)
                    typeface = if (active) android.graphics.Typeface.create(android.graphics.Typeface.DEFAULT, android.graphics.Typeface.BOLD) else android.graphics.Typeface.DEFAULT
                    background = roundedBg(if (active) UiPalette.white else UiPalette.surfaceAlt, dp(999).toFloat(), UiPalette.border, dp(1))
                    setPadding(dp(12), dp(6), dp(12), dp(6))
                    setOnClickListener { setupModelFilter = rid; selectTab("setup") }
                }
                chipBar.addView(chip, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(6) })
            }
            box.addView(chipScroll)
            box.addView(spacer(8))

            val list = CatalogStore.models.filter { setupModelFilter == "all" || it.runtime == setupModelFilter }
            val mCard = makeCard(UiPalette.surface)
            if (list.isEmpty()) {
                mCard.addView(makeLabel("Tap ↻ Sync to load models from catalog.", 13f, UiPalette.muted))
            } else {
                list.forEachIndexed { idx, m ->
                    val isInst = m.id in installedMods
                    val row = LinearLayout(this).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                        setPadding(0, dp(7), 0, dp(7))
                        val info = LinearLayout(this@MainActivity).apply {
                            orientation = LinearLayout.VERTICAL
                            addView(makeLabel(m.label, 13f, UiPalette.text, bold = true))
                            addView(makeLabel("${m.runtime} · ${m.kind.uppercase()} · ${m.size}", 11f, UiPalette.muted))
                        }
                        addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                        addView(makeDirectInstallPill(m.id, m.label, isInst, m.installCmd))
                    }
                    mCard.addView(row)
                    if (idx < list.lastIndex) mCard.addView(divider())
                }
            }
            box.addView(mCard)
            box.addView(spacer(8))
        }
    }

    private fun divider(): View = View(this).apply {
        setBackgroundColor(UiPalette.border)
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1)
    }

    private fun speakIfConfigured(text: String) {
        val p = prefs()
        val tts = p.getString(KEY_TTS, "android") ?: "android"
        val lang = p.getString(KEY_LANG, "te-IN") ?: "te-IN"
        val sarvamKey = p.getString(KEY_SARVAM_KEY, "") ?: ""
        val snippet = text.take(450)
        when (tts) {
            "sarvam" -> if (sarvamKey.isNotBlank()) voiceEngine?.speakSarvam(snippet, sarvamKey, "bulbul:v4-flash", lang) {}
            "termux" -> if (TermuxBridge.isTermuxApiInstalled(this)) TermuxBridge.speakViaTermuxApi(this, snippet, lang)
            "android" -> voiceEngine?.speakAndroid(snippet, lang) {}
        }
    }

    private fun cancelPendingVoiceFlush(clearParts: Boolean) {
        pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
        pendingVoiceFlush = null
        if (clearParts) {
            pendingVoiceParts.clear()
            pendingVoiceBubbleIdx = -1
        }
    }

    private fun queueVoiceTranscript(chunk: String) {
        val text = chunk.trim()
        if (text.isEmpty()) return
        cancelPendingVoiceFlush(clearParts = false)
        pendingVoiceParts.add(text)
        val pendingMsg = ChatMessage(fromUser = true, text = pendingVoiceParts.joinToString(" "), meta = "Waiting 3s…")
        if (pendingVoiceBubbleIdx in messages.indices) {
            messages[pendingVoiceBubbleIdx] = pendingMsg
        } else {
            pendingVoiceBubbleIdx = messages.size
            messages.add(pendingMsg)
        }
        if (activeTab != "chat") selectTab("chat") else renderRefresh()

        val flush = Runnable {
            val parts = pendingVoiceParts.toList()
            val idx = pendingVoiceBubbleIdx
            cancelPendingVoiceFlush(clearParts = true)
            if (idx in messages.indices) messages.removeAt(idx)
            val fullPrompt = parts.joinToString(" ").trim()
            if (fullPrompt.isNotEmpty()) dispatchPromptNow(fullPrompt, fromVoice = true)
        }
        pendingVoiceFlush = flush
        mainHandler.postDelayed(flush, TRANSCRIPT_WAIT_MS)
    }

    private fun handleUserPrompt(raw: String, fromVoice: Boolean = false) {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return
        val lower = trimmed.lowercase()

        if (fromVoice && lower !in setOf("stop", "idle", "cancel", "abort", "hide", "show", "listen", "voice")) {
            queueVoiceTranscript(trimmed)
            return
        }
        if (lower in setOf("stop", "idle", "cancel", "abort")) {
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

    private fun dispatchPromptNow(trimmed: String, fromVoice: Boolean = false) {
        val lower = trimmed.lowercase()
        messages.add(ChatMessage(fromUser = true, text = trimmed))
        if (activeTab != "chat") selectTab("chat") else renderRefresh()

        if (lower == "gpu" || lower == "gpu check" || lower == "device") {
            val g = DeviceGpuProbe.probe(this)
            messages.add(ChatMessage(false, "${g.recommendedBackend}\n${g.recommendationReason}", "${g.abi} · Vulkan ${g.vulkanVersion} · ${g.availRamMb}/${g.totalRamMb} MB"))
            renderRefresh()
            return
        }

        val p = prefs()
        val activeAgent = p.getString(KEY_RUNTIME, "codex") ?: "codex"
        val stt = p.getString(KEY_STT, "android") ?: "android"
        val lang = p.getString(KEY_LANG, "te-IN") ?: "te-IN"

        if (lower == "listen" || lower == "voice") {
            if (stt == "android" && voiceEngine?.isSttAvailable() == true) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), REQ_AUDIO)
                    messages.add(ChatMessage(false, "Grant mic permission and retry.", "MIC"))
                    renderRefresh()
                    return
                }
                val idx = messages.size
                messages.add(ChatMessage(false, "Listening ($lang)…", "MIC"))
                renderRefresh()
                voiceEngine?.startListeningAndroid(
                    lang,
                    onResult = { heard -> runOnUiThread {
                        if (idx < messages.size) messages.removeAt(idx)
                        handleUserPrompt(heard, fromVoice = true)
                    }},
                    onStatus = { status -> runOnUiThread {
                        if (idx < messages.size) {
                            messages[idx] = ChatMessage(false, status, "MIC")
                            renderRefresh()
                        }
                    }},
                )
                return
            }
            if (stt == "termux" && TermuxBridge.isTermuxApiInstalled(this)) {
                TermuxBridge.listenViaTermuxApi(this)
                messages.add(ChatMessage(false, "Launched termux-speech-to-text.", "TERMUX:API"))
                renderRefresh()
                return
            }
        }

        val controlMethod = when (lower) {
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
                        "${snap.text}\nStart: vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt"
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
        renderRefresh()
        io.execute {
            val res = DaemonClient.sendPrompt(endpoint, trimmed, activeAgent, token)
            runOnUiThread {
                if (res.snapshot.online) applySnapshot(res.snapshot)
                val meta = if (res.ok) "${res.agent} · ${res.latencyMs}ms" else "ERROR"
                if (pendingIdx < messages.size) {
                    messages[pendingIdx] = ChatMessage(false, res.reply, meta)
                } else {
                    messages.add(ChatMessage(false, res.reply, meta))
                }
                renderRefresh()
                if (res.ok && fromVoice) speakIfConfigured(res.reply)
            }
        }
    }

    private fun renderRefresh() {
        val box = contentBox ?: return
        if (activeTab == "chat") {
            box.removeAllViews()
            renderChatTab(box)
        }
    }

    private fun savePrefs(): Pair<String, String> {
        val p = prefs()
        val endpoint = endpointInput?.text?.toString()?.trim()?.ifBlank { DaemonClient.DEFAULT_ENDPOINT }
            ?: p.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val token = tokenInput?.text?.toString()?.trim() ?: p.getString(KEY_TOKEN, "") ?: ""
        p.edit().putString(KEY_ENDPOINT, endpoint).putString(KEY_TOKEN, token).apply()
        return endpoint to token
    }

    private fun onStartBubble() {
        val (endpoint, token) = savePrefs()
        if (!canDrawOverlays()) {
            @Suppress("DEPRECATION")
            startActivityForResult(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")), REQ_OVERLAY)
            return
        }
        startBubbleService(endpoint, token)
        finish()
    }

    private fun startBubbleService(endpoint: String, token: String) {
        val svc = Intent(this, BubbleService::class.java).apply {
            putExtra(BubbleService.EXTRA_ENDPOINT, endpoint)
            putExtra(BubbleService.EXTRA_TOKEN, token)
            putExtra(BubbleService.EXTRA_RUNTIME, prefs().getString(KEY_RUNTIME, "codex") ?: "codex")
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) startForegroundService(svc) else startService(svc)
    }

    private fun refreshDaemonStatus() {
        val (endpoint, token) = savePrefs()
        val needHistory = messages.isEmpty()
        io.execute {
            val snap = DaemonClient.send(endpoint, "state", token, "app-state")
            val hist = if (snap.online && needHistory) DaemonClient.fetchHistory(endpoint, token) else emptyList()
            runOnUiThread {
                applySnapshot(snap)
                if (messages.isEmpty() && hist.isNotEmpty()) {
                    hist.forEach { (u, a) ->
                        if (u.isNotEmpty()) messages.add(ChatMessage(fromUser = true, text = u, meta = "History"))
                        if (a.isNotEmpty()) messages.add(ChatMessage(fromUser = false, text = a, meta = "History"))
                    }
                    renderRefresh()
                }
            }
        }
    }

    private fun connectDaemonInTermux() {
        val (endpoint, _) = savePrefs()
        val port = DaemonClient.parseHostPort(endpoint)?.second ?: 7878
        val cmd = """
            export PATH="${'$'}HOME/.local/bin:${'$'}HOME/.local/share/mise/shims:${'$'}PREFIX/bin:${'$'}PATH"
            pkill -x vayu 2>/dev/null || true
            sleep 0.2
            nohup vayu daemon start --tcp 127.0.0.1:$port --allow-prompt >"${'$'}{TMPDIR:-/data/data/com.termux/files/usr/tmp}/vayu-daemon.log" 2>&1 </dev/null &
        """.trimIndent()
        val ok = TermuxBridge.runScript(this, cmd, label = "Start Vayu daemon", background = true)
        if (ok) {
            Toast.makeText(this, "Starting Vayu daemon…", Toast.LENGTH_SHORT).show()
            mainHandler.postDelayed({ refreshDaemonStatus() }, 1200L)
            mainHandler.postDelayed({ refreshDaemonStatus() }, 2800L)
        }
    }

    private fun applySnapshot(snap: DaemonSnapshot) {
        val wasOnline = lastSnapshot.online
        lastSnapshot = snap
        val color = if (snap.online) UiPalette.stateColor(snap.voice) else UiPalette.muted
        statusBadge?.text = if (snap.online) "● ${snap.voice}" else "● Offline"
        statusBadge?.setTextColor(if (snap.online && snap.voice == "LISTENING") UiPalette.green else color)
        if (wasOnline != snap.online && activeTab == "chat" && messages.isEmpty()) {
            renderRefresh()
        }
    }
}
