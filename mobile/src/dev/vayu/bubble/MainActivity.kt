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
import android.text.InputType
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
        const val KEY_TTS = "tts_provider"
        const val KEY_LANG = "voice_lang"
        const val KEY_SARVAM_KEY = "sarvam_key"
        const val KEY_SETUP_SELECTED = "setup_selected_ids"
        const val KEY_SETUP_INSTALLED = "setup_installed_ids"
        const val KEY_GPU_PREF = "gpu_backend_pref"
        private const val REQ_OVERLAY = 1001
        private const val REQ_AUDIO = 1002
        private const val TRANSCRIPT_WAIT_MS = 3000L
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
    private var headerPill: TextView? = null
    private var contentBox: LinearLayout? = null
    private var contentScroll: ScrollView? = null
    private var composerBar: LinearLayout? = null
    private var setupBar: LinearLayout? = null
    private var setupRunBtn: TextView? = null
    private var setupTabLabel: TextView? = null
    private var tabButtons: MutableMap<String, TextView> = mutableMapOf()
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

        if (canDrawOverlays()) {
            val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            if (intent?.getBooleanExtra("from_bubble", false) != true) {
                startBubbleService(
                    prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT,
                    prefs.getString(KEY_TOKEN, "") ?: "",
                )
            }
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

    private fun getSelectedIds(): MutableSet<String> {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (!prefs.contains(KEY_SETUP_SELECTED)) {
            return SetupCatalog.recommendedIds().toMutableSet()
        }
        return (prefs.getStringSet(KEY_SETUP_SELECTED, emptySet()) ?: emptySet()).toMutableSet()
    }

    private fun saveSelectedIds(ids: Set<String>) {
        getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putStringSet(KEY_SETUP_SELECTED, ids.toSet())
            .apply()
        updateSetupCounts()
    }

    private fun getInstalledIds(): MutableSet<String> {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        return (prefs.getStringSet(KEY_SETUP_INSTALLED, emptySet()) ?: emptySet()).toMutableSet()
    }

    private fun saveInstalledIds(ids: Set<String>) {
        getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putStringSet(KEY_SETUP_INSTALLED, ids.toSet())
            .apply()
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

    private fun buildRoot(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(UiPalette.bg)
            setPadding(dp(14), dp(12), dp(14), dp(12))
        }

        // Minimal ChatGPT-style top bar: [＋]  [Vayu · omp ▾]  [● status]
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(makeCircleBtn("＋", 34, UiPalette.surface, UiPalette.text, UiPalette.border) {
                messages.clear()
                selectTab("chat")
            })
            val center = LinearLayout(this@MainActivity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER
                val rt = getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_RUNTIME, "omp") ?: "omp"
                headerPill = makePillBadge("Vayu · $rt ▾", UiPalette.text, UiPalette.surface).apply {
                    setOnClickListener { selectTab("agents") }
                }
                addView(headerPill)
            }
            addView(center, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            statusBadge = makePillBadge("● Offline", UiPalette.muted, UiPalette.surface).apply {
                setOnClickListener { refreshDaemonStatus() }
            }
            addView(statusBadge)
        }
        root.addView(header)
        root.addView(spacer(10))

        // Clean 5-tab pill bar: Chat · Voice · Agents · Device · Setup
        val tabs = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(3), dp(3), dp(3), dp(3))
        }
        listOf("chat" to "Chat", "voice" to "Voice", "agents" to "Agents", "device" to "Device", "setup" to "Setup").forEach { (key, title) ->
            val tv = makeLabel(title, 11f, UiPalette.muted, bold = true).apply {
                gravity = Gravity.CENTER
                setPadding(dp(6), dp(7), dp(6), dp(7))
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

        // Sticky composer bar (Chat tab only)
        val composer = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedBg(UiPalette.surfaceAlt, dp(28).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(10), dp(7), dp(8), dp(7))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
            }
        }
        composer.addView(makeCircleBtn("◎", 34, UiPalette.surface, UiPalette.green, UiPalette.border) {
            val next = if (lastSnapshot.voice.equals("LISTENING", true)) "stop" else "listen"
            handleUserPrompt(next)
        })
        composerInput = EditText(this).apply {
            hint = "Ask agent, or status / listen / swarm / gpu..."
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

        // Sticky bottom Termux runner bar (Setup tab only)
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            visibility = View.GONE
            background = roundedBg(UiPalette.surface, dp(20).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(10), dp(9), dp(10), dp(9))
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
            val script = SetupCatalog.buildIdempotentScript(getSelectedIds(), getInstalledIds())
            copyToClipboard("Vayu setup script", script)
        })
        setupBar = bar
        root.addView(bar)
        updateSetupCounts()
        return root
    }

    private fun updateSetupCounts() {
        val pending = pendingIds().size
        setupTabLabel?.text = if (pending > 0) "Setup ($pending)" else "Setup"
        setupRunBtn?.text = if (pending > 0) {
            "Run in Termux ($pending pending)"
        } else {
            "All selected installed · Re-check"
        }
        val rt = getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_RUNTIME, "omp") ?: "omp"
        headerPill?.text = "Vayu · $rt ▾"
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

    private fun makeQueueChip(setupId: String): TextView {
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
                setPadding(dp(20), dp(34), dp(20), dp(20))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
            }
            empty.addView(makeLabel("What can I automate?", 24f, UiPalette.text, bold = true).apply { gravity = Gravity.CENTER })
            empty.addView(spacer(6))
            empty.addView(makeLabel("Pick Voice, Agents & Device options, then install once in Setup.", 13f, UiPalette.muted).apply { gravity = Gravity.CENTER })
            empty.addView(spacer(20))
            val chipRow = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER
            }
            listOf("Status" to "status", "Listen" to "listen", "Swarm" to "swarm", "GPU" to "gpu").forEachIndexed { idx, (label, cmd) ->
                chipRow.addView(makeButton(label, UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                    handleUserPrompt(cmd)
                }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                    if (idx < 3) marginEnd = dp(8)
                })
            }
            empty.addView(chipRow)
            box.addView(empty)
            return
        }

        messages.forEach { msg ->
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = if (msg.fromUser) Gravity.END else Gravity.START
                setPadding(0, dp(5), 0, dp(5))
            }
            if (!msg.fromUser) {
                val av = TextView(this).apply {
                    text = "V"
                    gravity = Gravity.CENTER
                    textSize = 11f
                    setTextColor(UiPalette.text)
                    background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.border, dp(1))
                    layoutParams = LinearLayout.LayoutParams(dp(26), dp(26)).apply { marginEnd = dp(8) }
                }
                row.addView(av)
            }
            val bubble = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                if (msg.fromUser) {
                    background = roundedBg(UiPalette.surfaceAlt, dp(20).toFloat())
                    setPadding(dp(14), dp(10), dp(14), dp(10))
                } else {
                    setPadding(dp(2), dp(2), dp(8), dp(2))
                }
                addView(makeLabel(msg.text, 14f, UiPalette.text))
                if (msg.meta.isNotBlank()) {
                    addView(spacer(2))
                    addView(makeLabel(msg.meta, 11f, UiPalette.muted, mono = true))
                }
            }
            row.addView(bubble, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                if (!msg.fromUser) weight = 1f
            })
            box.addView(row)
        }
        contentScroll?.post { contentScroll?.fullScroll(View.FOCUS_DOWN) }
    }

    /** Choose-only Voice tab: providers, language, live tests, and selectable models (no per-card Termux buttons). */
    private fun renderVoiceTab(box: LinearLayout) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val stt = prefs.getString(KEY_STT, "android") ?: "android"
        val tts = prefs.getString(KEY_TTS, "android") ?: "android"
        val lang = prefs.getString(KEY_LANG, "te-IN") ?: "te-IN"
        val sarvamKey = prefs.getString(KEY_SARVAM_KEY, "") ?: ""

        val cfgCard = makeCard(UiPalette.surface)
        cfgCard.addView(makeLabel("Voice Providers", 16f, UiPalette.text, bold = true))
        cfgCard.addView(makeStatRow("Android SpeechRecognizer", if (voiceEngine?.isSttAvailable() == true) "Ready" else "Missing (use Termux/Sarvam)", if (voiceEngine?.isSttAvailable() == true) UiPalette.green else UiPalette.muted))
        cfgCard.addView(makeStatRow("Termux:API fallback", if (TermuxBridge.isTermuxApiInstalled(this)) "Installed" else "Optional (queue in Setup)", if (TermuxBridge.isTermuxApiInstalled(this)) UiPalette.green else UiPalette.muted))
        cfgCard.addView(spacer(6))

        cfgCard.addView(makeLabel("STT", 11f, UiPalette.muted))
        val sttRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        SpeechCatalog.sttProviders.forEachIndexed { i, p ->
            sttRow.addView(makeButton(p, if (stt == p) UiPalette.green else UiPalette.surfaceAlt, if (stt == p) UiPalette.white else UiPalette.text, UiPalette.border) {
                prefs.edit().putString(KEY_STT, p).apply()
                selectTab("voice")
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { if (i < SpeechCatalog.sttProviders.lastIndex) marginEnd = dp(5) })
        }
        cfgCard.addView(sttRow)
        cfgCard.addView(spacer(6))

        cfgCard.addView(makeLabel("TTS", 11f, UiPalette.muted))
        val ttsRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        SpeechCatalog.ttsProviders.forEachIndexed { i, p ->
            ttsRow.addView(makeButton(p, if (tts == p) UiPalette.green else UiPalette.surfaceAlt, if (tts == p) UiPalette.white else UiPalette.text, UiPalette.border) {
                prefs.edit().putString(KEY_TTS, p).apply()
                selectTab("voice")
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { if (i < SpeechCatalog.ttsProviders.lastIndex) marginEnd = dp(5) })
        }
        cfgCard.addView(ttsRow)
        cfgCard.addView(spacer(6))

        cfgCard.addView(makeLabel("Language", 11f, UiPalette.muted))
        val langRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        SpeechCatalog.languages.forEachIndexed { i, l ->
            langRow.addView(makeButton(l, if (lang == l) UiPalette.white else UiPalette.surfaceAlt, if (lang == l) UiPalette.ink else UiPalette.text, UiPalette.border) {
                prefs.edit().putString(KEY_LANG, l).apply()
                selectTab("voice")
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { if (i < SpeechCatalog.languages.lastIndex) marginEnd = dp(4) })
        }
        cfgCard.addView(langRow)
        cfgCard.addView(spacer(8))

        sarvamKeyInput = EditText(this).apply {
            setText(sarvamKey)
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            hint = "Optional SARVAM_API_KEY (saaras:v4 / bulbul:v4-flash)"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.bg, dp(10).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }
        cfgCard.addView(sarvamKeyInput)
        cfgCard.addView(spacer(6))
        voiceStatusText = makeLabel("Tap Test Voice or Test Mic.", 12f, UiPalette.muted)
        cfgCard.addView(voiceStatusText)
        cfgCard.addView(spacer(8))

        val testRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        testRow.addView(makeButton("Test Voice", UiPalette.white, UiPalette.ink) {
            val k = sarvamKeyInput?.text?.toString()?.trim().orEmpty()
            prefs.edit().putString(KEY_SARVAM_KEY, k).apply()
            val sample = if (lang == "te-IN") "నమస్కారం! వాయు సిద్ధంగా ఉంది." else "Hello! Vayu voice is ready."
            when (tts) {
                "sarvam" -> voiceEngine?.speakSarvam(sample, k, "bulbul:v4-flash", lang) { m -> runOnUiThread { voiceStatusText?.text = m } }
                "termux" -> {
                    TermuxBridge.speakViaTermuxApi(this, sample, lang)
                    voiceStatusText?.text = "Sent to termux-tts-speak."
                }
                "phonon" -> voiceStatusText?.text = "Desktop Phonon runs on host :8880 via daemon."
                else -> voiceEngine?.speakAndroid(sample, lang) { m -> runOnUiThread { voiceStatusText?.text = m } }
            }
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
        testRow.addView(makeButton("Test Mic", UiPalette.green, UiPalette.white) {
            if (stt == "termux") {
                TermuxBridge.listenViaTermuxApi(this)
                voiceStatusText?.text = "Launched termux-speech-to-text."
                return@makeButton
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), REQ_AUDIO)
                return@makeButton
            }
            voiceEngine?.startListeningAndroid(
                lang,
                onResult = { heard -> runOnUiThread {
                    voiceStatusText?.text = "Heard: $heard"
                    handleUserPrompt(heard, fromVoice = true)
                }},
                onStatus = { m -> runOnUiThread { voiceStatusText?.text = m } },
            )
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        cfgCard.addView(testRow)
        box.addView(cfgCard)
        box.addView(spacer(10))

        box.addView(makeLabel("Choose Speech Models (install via Setup tab)", 13f, UiPalette.muted, bold = true))
        box.addView(spacer(6))
        SpeechCatalog.models.forEach { m ->
            val installable = SetupCatalog.byId(m.id) != null
            val card = makeCard(UiPalette.surface)
            val top = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(makeLabel(m.title, 14f, UiPalette.text, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                if (installable) {
                    addView(makeQueueChip(m.id))
                } else {
                    addView(makePillBadge(m.size, UiPalette.muted, UiPalette.surfaceAlt))
                }
            }
            card.addView(top)
            card.addView(makeLabel("${m.kind} · ${m.size} · ${m.languages}", 11f, UiPalette.muted))
            card.addView(makeLabel(m.note, 11f, UiPalette.muted))
            if (installable) card.setOnClickListener { toggleSelected(m.id); selectTab("voice") }
            box.addView(card)
            box.addView(spacer(8))
        }
    }

    /** Choose-only Agents tab: select default agent & queue runtimes for the Setup tab. */
    private fun renderAgentsTab(box: LinearLayout) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val selectedAgent = prefs.getString(KEY_RUNTIME, "omp") ?: "omp"

        val intro = makeCard(UiPalette.surface)
        intro.addView(makeLabel("Choose Agent Runtimes", 16f, UiPalette.text, bold = true))
        intro.addView(makeLabel("Pick your active default agent and queue any runtimes you want — install everything together in the Setup tab.", 12f, UiPalette.muted))
        box.addView(intro)
        box.addView(spacer(10))

        RuntimeCatalog.runtimes.forEach { rt ->
            val isDefault = selectedAgent == rt.id
            val card = makeCard(UiPalette.surface)
            val top = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(makeLabel(rt.title, 15f, UiPalette.text, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                addView(makeQueueChip(rt.id))
            }
            card.addView(top)
            card.addView(spacer(4))
            card.addView(makeStatRow("On-device", rt.androidMode))
            card.addView(makeStatRow("Remote RPC", rt.remoteBridge, UiPalette.muted))
            card.addView(makeLabel(rt.note, 11f, UiPalette.muted))
            card.addView(spacer(6))
            card.addView(makeButton(if (isDefault) "Active Default" else "Set as Default", if (isDefault) UiPalette.green else UiPalette.surfaceAlt, if (isDefault) UiPalette.white else UiPalette.text, UiPalette.border) {
                prefs.edit().putString(KEY_RUNTIME, rt.id).apply()
                selectTab("agents")
            })
            box.addView(card)
            box.addView(spacer(10))
        }
    }

    /** Choose-only Device tab: bridge config, bubble controls, GPU probe, and backend/tool toggles. */
    private fun renderDeviceTab(box: LinearLayout) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val savedEndpoint = prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val savedToken = prefs.getString(KEY_TOKEN, "") ?: ""
        val gpuPref = prefs.getString(KEY_GPU_PREF, "auto") ?: "auto"

        val conn = makeCard(UiPalette.surface)
        conn.addView(makeLabel("Desktop Bridge & Bubble", 16f, UiPalette.text, bold = true))
        conn.addView(makeLabel("Loopback via adb reverse tcp:7878 tcp:7878, LAN, or Tailscale.", 12f, UiPalette.muted))
        conn.addView(spacer(8))
        endpointInput = EditText(this).apply {
            setText(savedEndpoint)
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            hint = DaemonClient.DEFAULT_ENDPOINT
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.bg, dp(10).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }
        conn.addView(endpointInput)
        conn.addView(spacer(6))
        tokenInput = EditText(this).apply {
            setText(savedToken)
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            hint = "Optional bearer token"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.bg, dp(10).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }
        conn.addView(tokenInput)
        conn.addView(spacer(8))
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
        box.addView(conn)
        box.addView(spacer(10))

        val gpu = DeviceGpuProbe.probe(this)
        val hw = makeCard(UiPalette.surface)
        hw.addView(makeLabel("GPU & Compute Preference", 16f, UiPalette.text, bold = true))
        hw.addView(makeStatRow("ABI / API", "${gpu.abi} · API ${gpu.sdkInt}"))
        hw.addView(makeStatRow("CPU / RAM", "${gpu.cpuCores} cores · ${gpu.availRamMb}/${gpu.totalRamMb} MB"))
        hw.addView(makeStatRow("OpenGL ES / Vulkan", "${gpu.glEsVersion} · ${if (gpu.vulkanSupported) gpu.vulkanVersion else "no"}"))
        hw.addView(spacer(6))
        hw.addView(makePillBadge(gpu.recommendedBackend, UiPalette.green, UiPalette.surfaceAlt), LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        hw.addView(spacer(4))
        hw.addView(makeLabel(gpu.recommendationReason, 11f, UiPalette.muted))
        hw.addView(spacer(8))
        val prefRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        listOf("auto", "remote", "vulkan", "opencl").forEachIndexed { idx, mode ->
            prefRow.addView(makeButton(mode, if (gpuPref == mode) UiPalette.green else UiPalette.surfaceAlt, if (gpuPref == mode) UiPalette.white else UiPalette.text, UiPalette.border) {
                prefs.edit().putString(KEY_GPU_PREF, mode).apply()
                selectTab("device")
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { if (idx < 3) marginEnd = dp(5) })
        }
        hw.addView(prefRow)
        box.addView(hw)
        box.addView(spacer(10))

        box.addView(makeLabel("Choose CLI & LLM Tools (install via Setup tab)", 13f, UiPalette.muted, bold = true))
        box.addView(spacer(6))
        SetupCatalog.items.filter { it.group == "LLM & Tools" }.forEach { item ->
            val card = makeCard(UiPalette.surface)
            val top = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(makeLabel(item.title, 14f, UiPalette.text, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                addView(makeQueueChip(item.id))
            }
            card.addView(top)
            card.addView(makeLabel("${item.badge} · ${item.size} — ${item.summary}", 11f, UiPalette.muted))
            card.setOnClickListener { toggleSelected(item.id); selectTab("device") }
            box.addView(card)
            box.addView(spacer(8))
        }
    }

    /** Unified idempotent Setup tab: toggle any component, skip already-installed, Run in Termux at bottom. */
    private fun renderSetupTab(box: LinearLayout) {
        val selected = getSelectedIds()
        val installed = getInstalledIds()
        val pending = pendingIds()
        val termuxOk = TermuxBridge.isTermuxInstalled(this)
        val apiOk = TermuxBridge.isTermuxApiInstalled(this)

        val summary = makeCard(UiPalette.surface)
        summary.addView(makeLabel("Idempotent Termux Setup", 16f, UiPalette.text, bold = true))
        summary.addView(makeLabel("Always prefers prebuilt binaries & pkg install. Re-running skips anything already installed — toggle one more item anytime and run again.", 12f, UiPalette.muted))
        summary.addView(spacer(6))
        summary.addView(makeStatRow("Termux / Termux:API", "${if (termuxOk) "Yes" else "Missing"} / ${if (apiOk) "Yes" else "Optional"}", if (termuxOk) UiPalette.green else UiPalette.amber))
        summary.addView(makeStatRow("Queue", "${selected.size} selected · ${installed.size} installed · ${pending.size} pending", UiPalette.mint))
        summary.addView(spacer(8))

        val filters = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        filters.addView(makeButton(if (showPendingOnly) "Show All" else "Pending Only", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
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

            box.addView(makeLabel(groupName, 13f, UiPalette.muted, bold = true))
            box.addView(spacer(6))
            groupItems.forEach { item ->
                val isSel = item.id in selected
                val isDone = item.id in installed
                val card = makeCard(if (isSel) UiPalette.surface else UiPalette.bg)
                val row = LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                }
                val check = TextView(this).apply {
                    text = if (isSel) "✓" else ""
                    gravity = Gravity.CENTER
                    textSize = 13f
                    setTextColor(UiPalette.white)
                    background = roundedBg(if (isSel) UiPalette.green else UiPalette.surfaceAlt, dp(7).toFloat(), if (isSel) UiPalette.green else UiPalette.border, dp(1))
                    layoutParams = LinearLayout.LayoutParams(dp(24), dp(24)).apply { marginEnd = dp(10) }
                }
                row.addView(check)
                val info = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
                info.addView(makeLabel(item.title, 14f, UiPalette.text, bold = true))
                info.addView(makeLabel("${item.badge} · ${item.size} — ${item.summary}", 11f, UiPalette.muted))
                row.addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
                val donePill = makePillBadge(if (isDone) "Installed" else "Mark done", if (isDone) UiPalette.green else UiPalette.muted, UiPalette.surfaceAlt).apply {
                    setOnClickListener {
                        toggleInstalled(item.id)
                        selectTab("setup")
                    }
                }
                row.addView(donePill)
                card.addView(row)
                card.setOnClickListener {
                    toggleSelected(item.id)
                    selectTab("setup")
                }
                box.addView(card)
                box.addView(spacer(6))
            }
            box.addView(spacer(4))
        }

        // Expandable script preview + one-tap Termux prerequisite hints
        val previewCard = makeCard(UiPalette.surface)
        val pTop = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(makeLabel("Idempotent Script Preview", 13f, UiPalette.text, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            addView(makeButton(if (showScriptPreview) "Hide" else "Show", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                showScriptPreview = !showScriptPreview
                selectTab("setup")
            })
        }
        previewCard.addView(pTop)
        if (showScriptPreview) {
            previewCard.addView(spacer(6))
            previewCard.addView(makeLabel(SetupCatalog.buildIdempotentScript(selected, installed), 10f, UiPalette.mint, mono = true))
        }
        previewCard.addView(spacer(6))
        previewCard.addView(makeLabel("One-time Termux external-apps enable (if blocked): allow-external-apps=true in ~/.termux/termux.properties.", 11f, UiPalette.muted))
        previewCard.addView(spacer(4))
        val fixRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        fixRow.addView(makeButton("Copy Termux Prop", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            copyToClipboard("Termux allow-external-apps", TermuxBridge.TERMUX_ALLOW_PROP)
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        fixRow.addView(makeButton("Copy ADB Phantom Fix", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            copyToClipboard("ADB phantom fix", TermuxBridge.PHANTOM_FIX_CMD)
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        previewCard.addView(fixRow)
        box.addView(previewCard)
        box.addView(spacer(10))
    }

    private fun runSetupInTermux(forceReinstall: Boolean) {
        val selected = getSelectedIds()
        if (selected.isEmpty()) {
            Toast.makeText(this, "Select at least one component first", Toast.LENGTH_SHORT).show()
            return
        }
        val installed = getInstalledIds()
        val pending = selected.filter { forceReinstall || it !in installed }
        val script = SetupCatalog.buildIdempotentScript(selected, installed, forceReinstall)
        val launched = TermuxBridge.runScript(this, script, label = "Vayu setup (${pending.size.coerceAtLeast(1)} items)")
        if (launched && pending.isNotEmpty()) {
            // Track optimistically so user can come back, toggle one more item, and run only the delta.
            // (Script itself probes live binary/file presence before skipping anything.)
            val updated = installed.toMutableSet()
            updated.addAll(pending)
            saveInstalledIds(updated)
            selectTab("setup")
        }
    }

    private fun speakIfConfigured(text: String) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val tts = prefs.getString(KEY_TTS, "android") ?: "android"
        val lang = prefs.getString(KEY_LANG, "te-IN") ?: "te-IN"
        val sarvamKey = prefs.getString(KEY_SARVAM_KEY, "") ?: ""
        val snippet = text.take(450)
        when (tts) {
            "sarvam" -> if (sarvamKey.isNotBlank()) {
                voiceEngine?.speakSarvam(snippet, sarvamKey, "bulbul:v4-flash", lang) {}
            }
            "termux" -> if (TermuxBridge.isTermuxApiInstalled(this)) {
                TermuxBridge.speakViaTermuxApi(this, snippet, lang)
            }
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
        val combined = pendingVoiceParts.joinToString(" ")
        val pendingMsg = ChatMessage(
            fromUser = true,
            text = combined,
            meta = "WAITING 3s — tap ◎ to add more",
        )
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
            if (fullPrompt.isNotEmpty()) {
                dispatchPromptNow(fullPrompt, fromVoice = true)
            }
        }
        pendingVoiceFlush = flush
        mainHandler.postDelayed(flush, TRANSCRIPT_WAIT_MS)
    }

    private fun handleUserPrompt(raw: String, fromVoice: Boolean = false) {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return
        val lower = trimmed.lowercase()

        // Wait 3s after transcribed voice input so the user can add more before sending to the agent.
        if (fromVoice && lower !in setOf("stop", "idle", "cancel", "abort", "hide", "show", "listen", "voice")) {
            queueVoiceTranscript(trimmed)
            return
        }

        // Flush/cancel any queued voice buffer on immediate typed or control command.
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
            messages.add(ChatMessage(false, "${g.recommendedBackend}\n${g.recommendationReason}", "${g.abi} · Vulkan ${g.vulkanVersion} · ${g.availRamMb}/${g.totalRamMb} MB RAM"))
            renderRefresh()
            return
        }

        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val activeAgent = prefs.getString(KEY_RUNTIME, "omp") ?: "omp"
        val stt = prefs.getString(KEY_STT, "android") ?: "android"
        val lang = prefs.getString(KEY_LANG, "te-IN") ?: "te-IN"

        // Mic capture routes directly through on-device SpeechRecognizer / Termux:API instead of faking a stub.
        if (lower == "listen" || lower == "voice") {
            if (stt == "android" && voiceEngine?.isSttAvailable() == true) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M &&
                    checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED
                ) {
                    requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), REQ_AUDIO)
                    messages.add(ChatMessage(false, "Grant microphone permission, then tap ◎ again.", "PERMISSION"))
                    renderRefresh()
                    return
                }
                val idx = messages.size
                messages.add(ChatMessage(false, "Listening on device ($lang)...", "MIC"))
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
                messages.add(ChatMessage(false, "Launched termux-speech-to-text in Termux.", "TERMUX:API"))
                renderRefresh()
                return
            }
        }

        val controlMethod = when {
            lower == "status" -> "state"
            lower == "stop" || lower == "idle" -> "stop"
            lower == "hide" -> "hide"
            lower == "show" -> "show"
            lower == "swarm" -> "swarm"
            lower == "ping" -> "ping"
            lower == "listen" || lower == "voice" -> "listen"
            else -> null
        }

        val (endpoint, token) = savePrefs()
        if (controlMethod != null) {
            io.execute {
                val snap = DaemonClient.send(endpoint, controlMethod, token, "chat-$controlMethod")
                runOnUiThread {
                    applySnapshot(snap)
                    val reply = if (!snap.online) {
                        "${snap.text}\nStart daemon: `vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt` (and `adb reverse tcp:7878 tcp:7878` over USB)."
                    } else when (controlMethod) {
                        "swarm" -> if (snap.workers.isEmpty()) "0 swarm workers active right now." else snap.workers.joinToString("\n") { "${it.id} (${it.agent}) — ${it.status}" }
                        "hide" -> "Floating desktop HUD hidden."
                        "show" -> "Floating desktop HUD visible."
                        "listen" -> snap.text
                        "stop" -> "Voice state reset to IDLE."
                        else -> "${snap.text} (${snap.platform}, ${snap.workers.size} swarm workers)"
                    }
                    messages.add(ChatMessage(false, reply, if (snap.online) "${snap.voice} · ${snap.latencyMs}ms" else "OFFLINE"))
                    renderRefresh()
                }
            }
            return
        }

        // Send natural prompts to the real configured agent via daemon `"prompt"` RPC.
        val pendingIdx = messages.size
        messages.add(ChatMessage(false, "Thinking ($activeAgent)...", "RUNNING"))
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
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val endpoint = endpointInput?.text?.toString()?.trim()?.ifBlank { DaemonClient.DEFAULT_ENDPOINT }
            ?: prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val token = tokenInput?.text?.toString()?.trim() ?: prefs.getString(KEY_TOKEN, "") ?: ""
        prefs.edit().putString(KEY_ENDPOINT, endpoint).putString(KEY_TOKEN, token).apply()
        return endpoint to token
    }

    private fun onStartBubble() {
        val (endpoint, token) = savePrefs()
        if (!canDrawOverlays()) {
            val intent = Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName"))
            @Suppress("DEPRECATION")
            startActivityForResult(intent, REQ_OVERLAY)
            return
        }
        startBubbleService(endpoint, token)
        finish()
    }

    private fun startBubbleService(endpoint: String, token: String) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val runtime = prefs.getString(KEY_RUNTIME, "omp") ?: "omp"
        val svc = Intent(this, BubbleService::class.java).apply {
            putExtra(BubbleService.EXTRA_ENDPOINT, endpoint)
            putExtra(BubbleService.EXTRA_TOKEN, token)
            putExtra(BubbleService.EXTRA_RUNTIME, runtime)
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
        statusBadge?.text = if (snap.online) "● ${snap.voice} · ${snap.latencyMs}ms" else "● Offline"
        statusBadge?.setTextColor(if (snap.online && snap.voice == "LISTENING") UiPalette.green else color)
    }
}
