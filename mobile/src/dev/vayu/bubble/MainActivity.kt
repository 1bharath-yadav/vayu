package dev.vayu.bubble

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.media.projection.MediaProjectionManager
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
import android.widget.Spinner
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
        const val KEY_TTS = "tts_provider"
        const val KEY_LANG = "voice_lang"
        const val KEY_SARVAM_KEY = "sarvam_key"
        const val KEY_SETUP_SELECTED = "setup_selected_ids"
        const val KEY_SETUP_INSTALLED = "setup_installed_ids"
        const val KEY_GPU_PREF = "gpu_backend_pref"
        private const val REQ_OVERLAY = 1001
        private const val REQ_AUDIO = 1002
        private const val REQ_SCREEN_CAPTURE = 1003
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
    private var composerInput: EditText? = null
    private var statusBadge: TextView? = null
    private var headerSlot: LinearLayout? = null
    private var contentBox: LinearLayout? = null
    private var contentScroll: ScrollView? = null
    private var composerBar: LinearLayout? = null
    private var setupBar: LinearLayout? = null
    private var setupRunBtn: TextView? = null
    private var setupTabLabel: TextView? = null
    private val tabButtons: MutableMap<String, TextView> = mutableMapOf()
    private var activeTab: String = "chat"
    private var showPendingOnly: Boolean = false
    private var showScriptPreview: Boolean = false
    private var lastSnapshot: DaemonSnapshot = DaemonSnapshot.offline()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        voiceEngine = VoiceEngine(this)
        window.statusBarColor = UiPalette.bg
        window.navigationBarColor = UiPalette.bg
        setContentView(buildRoot())
        selectTab("chat")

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
        updateSetupCounts()
    }

    override fun onDestroy() {
        cancelPendingVoiceFlush(clearParts = true)
        voiceEngine?.shutdown()
        voiceEngine = null
        io.shutdownNow()
        super.onDestroy()
    }

    private fun canDrawOverlays(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Settings.canDrawOverlays(this)

    private fun prefs() = getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun getSelectedIds(): MutableSet<String> {
        val p = prefs()
        if (!p.contains(KEY_SETUP_SELECTED)) return SetupCatalog.recommendedIds().toMutableSet()
        return (p.getStringSet(KEY_SETUP_SELECTED, emptySet()) ?: emptySet()).toMutableSet()
    }

    private fun saveSelectedIds(ids: Set<String>) {
        prefs().edit().putStringSet(KEY_SETUP_SELECTED, ids.toSet()).apply()
        updateSetupCounts()
    }

    private fun getInstalledIds(): MutableSet<String> =
        (prefs().getStringSet(KEY_SETUP_INSTALLED, emptySet()) ?: emptySet()).toMutableSet()

    private fun saveInstalledIds(ids: Set<String>) {
        prefs().edit().putStringSet(KEY_SETUP_INSTALLED, ids.toSet()).apply()
        updateSetupCounts()
    }

    private fun toggleSelected(id: String) {
        val set = getSelectedIds()
        if (!set.add(id)) set.remove(id)
        saveSelectedIds(set)
    }

    private fun toggleInstalled(id: String) {
        val set = getInstalledIds()
        if (!set.add(id)) set.remove(id)
        saveInstalledIds(set)
    }

    private fun pendingIds(): List<String> {
        val sel = getSelectedIds()
        val inst = getInstalledIds()
        return SetupCatalog.items.filter { it.id in sel && it.id !in inst }.map { it.id }
    }

    private fun rebuildHeaderAgentSpinner() {
        val slot = headerSlot ?: return
        slot.removeAllViews()
        val cur = prefs().getString(KEY_RUNTIME, "omp") ?: "omp"
        val sp: Spinner = makeSpinner(AGENT_IDS, cur, compact = true) { chosen ->
            prefs().edit().putString(KEY_RUNTIME, chosen).apply()
            rebuildHeaderAgentSpinner()
            if (activeTab == "agents") selectTab("agents")
        }
        slot.addView(sp, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT))
    }

    private fun buildRoot(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(UiPalette.bg)
            setPadding(dp(12), dp(10), dp(12), dp(10))
        }

        // Top bar: [＋]   [omp ▾]   [● status]
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(makeCircleBtn("＋", 34, UiPalette.surface, UiPalette.text, UiPalette.border) {
                messages.clear()
                selectTab("chat")
            })
            val slot = LinearLayout(this@MainActivity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER
            }
            headerSlot = slot
            addView(slot, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            statusBadge = makePillBadge("● Offline", UiPalette.muted, UiPalette.surface).apply {
                setOnClickListener { refreshDaemonStatus() }
            }
            addView(statusBadge)
        }
        root.addView(header)
        rebuildHeaderAgentSpinner()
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
            if (key == "setup") setupTabLabel = tv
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

        // Setup bottom bar
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            visibility = View.GONE
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        }
        setupRunBtn = makeLabel("Run in Termux", 13f, UiPalette.white, bold = true).apply {
            gravity = Gravity.CENTER
            background = roundedBg(UiPalette.green, dp(999).toFloat())
            setPadding(dp(14), dp(10), dp(14), dp(10))
            setOnClickListener { runSetupInTermux(forceReinstall = false) }
        }
        bar.addView(setupRunBtn, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
        bar.addView(makeButton("Copy", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            copyToClipboard("Vayu setup script", SetupCatalog.buildIdempotentScript(getSelectedIds(), getInstalledIds()))
        })
        setupBar = bar
        root.addView(bar)
        updateSetupCounts()
        return root
    }

    private fun updateSetupCounts() {
        val pending = pendingIds().size
        setupTabLabel?.text = if (pending > 0) "Setup ($pending)" else "Setup"
        setupRunBtn?.text = if (pending > 0) "Run in Termux ($pending)" else "Re-check in Termux"
    }

    private fun selectTab(tab: String) {
        activeTab = tab
        tabButtons.forEach { (key, tv) ->
            val on = key == tab
            tv.setTextColor(if (on) UiPalette.text else UiPalette.muted)
            tv.background = if (on) roundedBg(UiPalette.surfaceAlt, dp(999).toFloat()) else null
        }
        composerBar?.visibility = if (tab == "chat") View.VISIBLE else View.GONE
        setupBar?.visibility = if (tab == "setup") View.VISIBLE else View.GONE
        val box = contentBox ?: return
        box.removeAllViews()
        when (tab) {
            "chat" -> renderChatTab(box)
            "voice" -> renderVoiceTab(box)
            "agents" -> renderAgentsTab(box)
            "device" -> renderDeviceTab(box)
            "setup" -> renderSetupTab(box)
        }
        updateSetupCounts()
    }

    private fun makeQueuePill(setupId: String): TextView {
        val selected = setupId in getSelectedIds()
        val installed = setupId in getInstalledIds()
        val (label, accent) = when {
            installed -> "Installed" to UiPalette.green
            selected -> "Queued" to UiPalette.mint
            else -> "+ Queue" to UiPalette.muted
        }
        return makePillBadge(label, accent, if (selected) UiPalette.surfaceAlt else UiPalette.bg).apply {
            setOnClickListener {
                toggleSelected(setupId)
                selectTab(activeTab)
            }
        }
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
        val lang = p.getString(KEY_LANG, "te-IN") ?: "te-IN"
        val sarvamKey = p.getString(KEY_SARVAM_KEY, "") ?: ""

        val card = makeCard(UiPalette.surface)
        card.addView(makeSideBySide(
            makeFieldRow("STT", makeSpinner(SpeechCatalog.sttProviders, stt) {
                p.edit().putString(KEY_STT, it).apply()
                selectTab("voice")
            }, labelWidthDp = 36),
            makeFieldRow("TTS", makeSpinner(SpeechCatalog.ttsProviders, tts) {
                p.edit().putString(KEY_TTS, it).apply()
                selectTab("voice")
            }, labelWidthDp = 36),
        ))
        card.addView(spacer(4))
        card.addView(makeFieldRow("Language", makeSpinner(SpeechCatalog.languages, lang) {
            p.edit().putString(KEY_LANG, it).apply()
            selectTab("voice")
        }, labelWidthDp = 72))
        sarvamKeyInput = makeInput(sarvamKey, "SARVAM_API_KEY (optional)", password = true)
        card.addView(makeFieldRow("API Key", sarvamKeyInput!!, labelWidthDp = 72))
        card.addView(spacer(6))

        val sttReady = voiceEngine?.isSttAvailable() == true
        val apiReady = TermuxBridge.isTermuxApiInstalled(this)
        card.addView(makeSideBySide(
            makeStatRow("Android STT", if (sttReady) "OK" else "No", if (sttReady) UiPalette.green else UiPalette.muted),
            makeStatRow("Termux:API", if (apiReady) "OK" else "No", if (apiReady) UiPalette.green else UiPalette.muted),
            gapDp = 14,
        ))
        voiceStatusText = makeLabel("", 11f, UiPalette.muted)
        card.addView(voiceStatusText)
        card.addView(spacer(6))

        card.addView(makeSideBySide(
            makeButton("Test Voice", UiPalette.white, UiPalette.ink) {
                val k = sarvamKeyInput?.text?.toString()?.trim().orEmpty()
                p.edit().putString(KEY_SARVAM_KEY, k).apply()
                val sample = if (lang == "te-IN") "నమస్కారం! వాయు సిద్ధంగా ఉంది." else "Vayu voice ready."
                when (tts) {
                    "sarvam" -> voiceEngine?.speakSarvam(sample, k, "bulbul:v4-flash", lang) { m -> runOnUiThread { voiceStatusText?.text = m } }
                    "termux" -> {
                        TermuxBridge.speakViaTermuxApi(this, sample, lang)
                        voiceStatusText?.text = "Sent to termux-tts-speak"
                    }
                    "phonon" -> voiceStatusText?.text = "Phonon runs on host :8880"
                    else -> voiceEngine?.speakAndroid(sample, lang) { m -> runOnUiThread { voiceStatusText?.text = m } }
                }
            },
            makeButton("Test Mic", UiPalette.green, UiPalette.white) {
                if (stt == "termux") {
                    TermuxBridge.listenViaTermuxApi(this)
                    voiceStatusText?.text = "Launched termux-speech-to-text"
                    return@makeButton
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), REQ_AUDIO)
                    return@makeButton
                }
                voiceEngine?.startListeningAndroid(
                    lang,
                    onResult = { heard -> runOnUiThread {
                        voiceStatusText?.text = heard
                        handleUserPrompt(heard, fromVoice = true)
                    }},
                    onStatus = { m -> runOnUiThread { voiceStatusText?.text = m } },
                )
            },
        ))
        box.addView(card)
        box.addView(spacer(10))

        box.addView(makeLabel("Models", 12f, UiPalette.muted, bold = true))
        box.addView(spacer(6))
        val mCard = makeCard(UiPalette.surface)
        SpeechCatalog.models.forEachIndexed { i, m ->
            val installable = SetupCatalog.byId(m.id) != null
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(6), 0, dp(6))
                val info = LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(makeLabel(m.title, 13f, UiPalette.text, bold = true))
                    addView(makeLabel("${m.kind} · ${m.size}", 11f, UiPalette.muted))
                }
                addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                addView(if (installable) makeQueuePill(m.id) else makePillBadge(m.size, UiPalette.muted, UiPalette.bg))
                if (installable) setOnClickListener { toggleSelected(m.id); selectTab("voice") }
            }
            mCard.addView(row)
            if (i < SpeechCatalog.models.lastIndex) mCard.addView(divider())
        }
        box.addView(mCard)
    }

    private fun renderAgentsTab(box: LinearLayout) {
        val p = prefs()
        val selectedAgent = p.getString(KEY_RUNTIME, "omp") ?: "omp"

        val topCard = makeCard(UiPalette.surface)
        topCard.addView(makeFieldRow("Default", makeSpinner(AGENT_IDS, selectedAgent) { chosen ->
            p.edit().putString(KEY_RUNTIME, chosen).apply()
            rebuildHeaderAgentSpinner()
            selectTab("agents")
        }, labelWidthDp = 72))
        box.addView(topCard)
        box.addView(spacer(10))

        val listCard = makeCard(UiPalette.surface)
        RuntimeCatalog.runtimes.forEachIndexed { i, rt ->
            val isDefault = selectedAgent == rt.id
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(7), 0, dp(7))
                val info = LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(makeLabel(rt.id + if (isDefault) "  •" else "", 14f, if (isDefault) UiPalette.green else UiPalette.text, bold = true))
                    addView(makeLabel(rt.androidMode, 11f, UiPalette.muted))
                }
                addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                addView(makeQueuePill(rt.id))
                setOnClickListener {
                    p.edit().putString(KEY_RUNTIME, rt.id).apply()
                    rebuildHeaderAgentSpinner()
                    selectTab("agents")
                }
            }
            listCard.addView(row)
            if (i < RuntimeCatalog.runtimes.lastIndex) listCard.addView(divider())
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
        val capOn = ScreenCaptureService.running
        conn.addView(makeSideBySide(
            makeButton(if (capOn) "Screen ON (:7879)" else "Allow Screen", if (capOn) UiPalette.green else UiPalette.surfaceAlt, if (capOn) UiPalette.white else UiPalette.text, UiPalette.border) {
                if (capOn) {
                    stopService(Intent(this, ScreenCaptureService::class.java))
                    selectTab("device")
                } else {
                    requestScreenCapture()
                }
            },
            makeButton("Stop Screen", UiPalette.surfaceAlt, UiPalette.muted, UiPalette.border) {
                stopService(Intent(this, ScreenCaptureService::class.java))
                selectTab("device")
            },
        ))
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
        hw.addView(makeFieldRow("Compute", makeSpinner(GPU_MODES, gpuPref) { chosen ->
            p.edit().putString(KEY_GPU_PREF, chosen).apply()
            selectTab("device")
        }, labelWidthDp = 72))
        box.addView(hw)
        box.addView(spacer(10))

        box.addView(makeLabel("Tools", 12f, UiPalette.muted, bold = true))
        box.addView(spacer(6))
        val toolCard = makeCard(UiPalette.surface)
        val tools = SetupCatalog.items.filter { it.group == "LLM & Tools" }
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
                addView(makeQueuePill(item.id))
                setOnClickListener { toggleSelected(item.id); selectTab("device") }
            }
            toolCard.addView(row)
            if (i < tools.lastIndex) toolCard.addView(divider())
        }
        box.addView(toolCard)
    }

    private fun renderSetupTab(box: LinearLayout) {
        val selected = getSelectedIds()
        val installed = getInstalledIds()
        val pending = pendingIds()

        val summary = makeCard(UiPalette.surface)
        summary.addView(makeSideBySide(
            makeStatRow("Selected / Done", "${selected.size} / ${installed.size}"),
            makeStatRow("Pending", "${pending.size}", if (pending.isEmpty()) UiPalette.green else UiPalette.mint),
            gapDp = 12,
        ))
        summary.addView(spacer(6))
        val filters = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        filters.addView(makeButton(if (showPendingOnly) "All" else "Pending", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            showPendingOnly = !showPendingOnly
            selectTab("setup")
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        filters.addView(makeButton("Recommended", UiPalette.surfaceAlt, UiPalette.green, UiPalette.border) {
            saveSelectedIds(SetupCatalog.recommendedIds())
            selectTab("setup")
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        filters.addView(makeButton("Clear", UiPalette.surfaceAlt, UiPalette.muted, UiPalette.border) {
            saveSelectedIds(emptySet())
            selectTab("setup")
        })
        summary.addView(filters)
        box.addView(summary)
        box.addView(spacer(10))

        SetupCatalog.groups().forEach { groupName ->
            val groupItems = SetupCatalog.items.filter { it.group == groupName }
                .filter { !showPendingOnly || (it.id in selected && it.id !in installed) }
            if (groupItems.isEmpty()) return@forEach

            box.addView(makeLabel(groupName, 12f, UiPalette.muted, bold = true))
            box.addView(spacer(5))
            val gCard = makeCard(UiPalette.surface)
            groupItems.forEachIndexed { idx, item ->
                val isSel = item.id in selected
                val isDone = item.id in installed
                val row = LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(0, dp(6), 0, dp(6))
                    addView(TextView(this@MainActivity).apply {
                        text = if (isSel) "✓" else ""
                        gravity = Gravity.CENTER
                        textSize = 12f
                        setTextColor(UiPalette.white)
                        background = roundedBg(if (isSel) UiPalette.green else UiPalette.bg, dp(6).toFloat(), if (isSel) UiPalette.green else UiPalette.border, dp(1))
                        layoutParams = LinearLayout.LayoutParams(dp(22), dp(22)).apply { marginEnd = dp(10) }
                    })
                    val info = LinearLayout(this@MainActivity).apply {
                        orientation = LinearLayout.VERTICAL
                        addView(makeLabel(item.id, 13f, UiPalette.text, bold = true))
                        addView(makeLabel("${item.badge} · ${item.size}", 11f, UiPalette.muted))
                    }
                    addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                    addView(makePillBadge(if (isDone) "Done" else "Mark", if (isDone) UiPalette.green else UiPalette.muted, UiPalette.bg).apply {
                        setOnClickListener { toggleInstalled(item.id); selectTab("setup") }
                    })
                    setOnClickListener { toggleSelected(item.id); selectTab("setup") }
                }
                gCard.addView(row)
                if (idx < groupItems.lastIndex) gCard.addView(divider())
            }
            box.addView(gCard)
            box.addView(spacer(8))
        }

        val footer = makeCard(UiPalette.surface)
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(makeButton(if (showScriptPreview) "Hide Script" else "Script", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                showScriptPreview = !showScriptPreview
                selectTab("setup")
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
            addView(makeButton("Termux Prop", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                copyToClipboard("Termux allow-external-apps", TermuxBridge.TERMUX_ALLOW_PROP)
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
            addView(makeButton("ADB Fix", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                copyToClipboard("ADB phantom fix", TermuxBridge.PHANTOM_FIX_CMD)
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        }
        footer.addView(row)
        if (showScriptPreview) {
            footer.addView(spacer(6))
            footer.addView(makeLabel(SetupCatalog.buildIdempotentScript(selected, installed), 10f, UiPalette.mint, mono = true))
        }
        box.addView(footer)
        box.addView(spacer(8))
    }

    private fun divider(): View = View(this).apply {
        setBackgroundColor(UiPalette.border)
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1)
    }

    private fun runSetupInTermux(forceReinstall: Boolean) {
        val selected = getSelectedIds()
        if (selected.isEmpty()) {
            Toast.makeText(this, "Select at least one item", Toast.LENGTH_SHORT).show()
            return
        }
        val installed = getInstalledIds()
        val pending = selected.filter { forceReinstall || it !in installed }
        val script = SetupCatalog.buildIdempotentScript(selected, installed, forceReinstall)
        val launched = TermuxBridge.runScript(this, script, label = "Vayu setup (${pending.size.coerceAtLeast(1)})")
        if (launched && pending.isNotEmpty()) {
            val updated = installed.toMutableSet()
            updated.addAll(pending)
            saveInstalledIds(updated)
            selectTab("setup")
        }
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
        val activeAgent = p.getString(KEY_RUNTIME, "omp") ?: "omp"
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
                val snap = DaemonClient.send(endpoint, controlMethod, token, "chat-$controlMethod")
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

    private fun requestScreenCapture() {
        val mgr = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        @Suppress("DEPRECATION")
        startActivityForResult(mgr.createScreenCaptureIntent(), REQ_SCREEN_CAPTURE)
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_SCREEN_CAPTURE) {
            if (resultCode == RESULT_OK && data != null) {
                val svc = Intent(this, ScreenCaptureService::class.java)
                    .setAction(ScreenCaptureService.ACTION_START)
                    .putExtra(ScreenCaptureService.EXTRA_RESULT_CODE, resultCode)
                    .putExtra(ScreenCaptureService.EXTRA_RESULT_DATA, data)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) startForegroundService(svc) else startService(svc)
                Toast.makeText(this, "Screen capture active on 127.0.0.1:7879", Toast.LENGTH_SHORT).show()
                mainHandler.postDelayed({ selectTab("device") }, 350)
            } else {
                Toast.makeText(this, "Screen capture denied", Toast.LENGTH_SHORT).show()
            }
        }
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
            putExtra(BubbleService.EXTRA_RUNTIME, prefs().getString(KEY_RUNTIME, "omp") ?: "omp")
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) startForegroundService(svc) else startService(svc)
    }

    private fun refreshDaemonStatus() {
        val (endpoint, token) = savePrefs()
        io.execute {
            val snap = DaemonClient.send(endpoint, "state", token, "app-state")
            runOnUiThread { applySnapshot(snap) }
        }
    }

    private fun applySnapshot(snap: DaemonSnapshot) {
        lastSnapshot = snap
        val color = if (snap.online) UiPalette.stateColor(snap.voice) else UiPalette.muted
        statusBadge?.text = if (snap.online) "● ${snap.voice}" else "● Offline"
        statusBadge?.setTextColor(if (snap.online && snap.voice == "LISTENING") UiPalette.green else color)
    }
}
