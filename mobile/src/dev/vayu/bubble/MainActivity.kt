package dev.vayu.bubble

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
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
        private const val REQ_OVERLAY = 1001
        private const val REQ_AUDIO = 1002
    }

    private val io = Executors.newSingleThreadExecutor()
    private val messages = mutableListOf<ChatMessage>()
    private var voiceEngine: VoiceEngine? = null
    private var endpointInput: EditText? = null
    private var tokenInput: EditText? = null
    private var sarvamKeyInput: EditText? = null
    private var voiceStatusText: TextView? = null
    private var composerInput: EditText? = null
    private var statusBadge: TextView? = null
    private var contentBox: LinearLayout? = null
    private var contentScroll: ScrollView? = null
    private var composerBar: LinearLayout? = null
    private var tabButtons: MutableMap<String, TextView> = mutableMapOf()
    private var activeTab: String = "chat"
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
    }

    override fun onDestroy() {
        voiceEngine?.shutdown()
        voiceEngine = null
        io.shutdownNow()
        super.onDestroy()
    }

    private fun canDrawOverlays(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Settings.canDrawOverlays(this)

    private fun buildRoot(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(UiPalette.bg)
            setPadding(dp(16), dp(12), dp(16), dp(12))
        }

        // Minimal ChatGPT-style top header: [New]   [Vayu ▾]   [• status]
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
                val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                val rt = prefs.getString(KEY_RUNTIME, "omp") ?: "omp"
                addView(makePillBadge("Vayu · $rt ▾", UiPalette.text, UiPalette.surface).apply {
                    setOnClickListener { selectTab("agents") }
                })
            }
            addView(center, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            statusBadge = makePillBadge("● Offline", UiPalette.muted, UiPalette.surface).apply {
                setOnClickListener { refreshDaemonStatus() }
            }
            addView(statusBadge)
        }
        root.addView(header)
        root.addView(spacer(10))

        // Clean minimal pill tab bar: Chat · Agents · Device
        val tabs = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(3), dp(3), dp(3), dp(3))
        }
        listOf("chat" to "Chat", "voice" to "Voice", "agents" to "Agents", "device" to "Device").forEach { (key, title) ->
            val tv = makeLabel(title, 12f, UiPalette.muted, bold = true).apply {
                gravity = Gravity.CENTER
                setPadding(dp(10), dp(7), dp(10), dp(7))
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

        // Signature ChatGPT floating rounded composer pill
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
            hint = "Message Vayu (status, listen, stop, hide, swarm, gpu)..."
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
            if (raw.isNotEmpty()) {
                composerInput?.setText("")
                handleUserPrompt(raw)
            } else {
                handleUserPrompt("status")
            }
        })
        composerBar = composer
        root.addView(composer)
        return root
    }

    private fun selectTab(tab: String) {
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
        }
    }

    private fun renderVoiceTab(box: LinearLayout) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val stt = prefs.getString(KEY_STT, "android") ?: "android"
        val tts = prefs.getString(KEY_TTS, "android") ?: "android"
        val lang = prefs.getString(KEY_LANG, "te-IN") ?: "te-IN"
        val sarvamKey = prefs.getString(KEY_SARVAM_KEY, "") ?: ""

        val cfgCard = makeCard(UiPalette.surface)
        cfgCard.addView(makeLabel("Voice & Speech Providers", 16f, UiPalette.text, bold = true))
        cfgCard.addView(makeStatRow("Android SpeechRecognizer", if (voiceEngine?.isSttAvailable() == true) "Available" else "Not installed", if (voiceEngine?.isSttAvailable() == true) UiPalette.green else UiPalette.muted))
        cfgCard.addView(spacer(6))

        cfgCard.addView(makeLabel("STT Provider", 11f, UiPalette.muted))
        val sttRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        SpeechCatalog.sttProviders.forEachIndexed { i, p ->
            sttRow.addView(makeButton(p, if (stt == p) UiPalette.green else UiPalette.surfaceAlt, if (stt == p) UiPalette.white else UiPalette.text, UiPalette.border) {
                prefs.edit().putString(KEY_STT, p).apply()
                selectTab("voice")
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { if (i < 2) marginEnd = dp(6) })
        }
        cfgCard.addView(sttRow)
        cfgCard.addView(spacer(8))

        cfgCard.addView(makeLabel("TTS Provider", 11f, UiPalette.muted))
        val ttsRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        SpeechCatalog.ttsProviders.forEachIndexed { i, p ->
            ttsRow.addView(makeButton(p, if (tts == p) UiPalette.green else UiPalette.surfaceAlt, if (tts == p) UiPalette.white else UiPalette.text, UiPalette.border) {
                prefs.edit().putString(KEY_TTS, p).apply()
                selectTab("voice")
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { if (i < 2) marginEnd = dp(6) })
        }
        cfgCard.addView(ttsRow)
        cfgCard.addView(spacer(8))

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

        cfgCard.addView(makeLabel("Sarvam API Key (optional, for saaras:v4 / bulbul:v4-flash)", 11f, UiPalette.muted))
        sarvamKeyInput = EditText(this).apply {
            setText(sarvamKey)
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            hint = "SARVAM_API_KEY"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.bg, dp(10).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }
        cfgCard.addView(sarvamKeyInput)
        cfgCard.addView(spacer(8))

        voiceStatusText = makeLabel("Select provider and tap Test Voice or Test Mic.", 12f, UiPalette.muted)
        cfgCard.addView(voiceStatusText)
        cfgCard.addView(spacer(8))

        val testRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        testRow.addView(makeButton("Test Voice (TTS)", UiPalette.white, UiPalette.ink) {
            val k = sarvamKeyInput?.text?.toString()?.trim().orEmpty()
            prefs.edit().putString(KEY_SARVAM_KEY, k).apply()
            val sample = if (lang == "te-IN") "నమస్కారం! వాయు మొబైల్ సిద్ధంగా ఉంది." else "Hello! Vayu mobile voice is ready."
            if (tts == "sarvam") {
                voiceEngine?.speakSarvam(sample, k, "bulbul:v4-flash", lang) { msg -> runOnUiThread { voiceStatusText?.text = msg } }
            } else if (tts == "phonon") {
                voiceStatusText?.text = "Desktop Phonon runs on host :8880 via Vayu daemon."
            } else {
                voiceEngine?.speakAndroid(sample, lang) { msg -> runOnUiThread { voiceStatusText?.text = msg } }
            }
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
        testRow.addView(makeButton("Test Mic (STT)", UiPalette.green, UiPalette.white) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), REQ_AUDIO)
                return@makeButton
            }
            voiceEngine?.startListeningAndroid(
                lang,
                onResult = { heard -> runOnUiThread {
                    voiceStatusText?.text = "Heard: $heard"
                    handleUserPrompt(heard)
                }},
                onStatus = { msg -> runOnUiThread { voiceStatusText?.text = msg } },
            )
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        cfgCard.addView(testRow)
        box.addView(cfgCard)
        box.addView(spacer(10))

        box.addView(makeLabel("On-Device & Cloud Speech Models", 14f, UiPalette.text, bold = true))
        box.addView(spacer(6))
        SpeechCatalog.models.forEach { m ->
            val card = makeCard(UiPalette.surface)
            val top = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(makeLabel(m.title, 14f, UiPalette.text, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                addView(makePillBadge(m.size, UiPalette.green, UiPalette.surfaceAlt))
            }
            card.addView(top)
            card.addView(makeStatRow("Type", m.kind))
            card.addView(makeStatRow("Languages", m.languages, UiPalette.muted))
            card.addView(makeStatRow("Backend", m.backend, UiPalette.muted))
            card.addView(makeLabel(m.note, 11f, UiPalette.muted))
            card.addView(spacer(6))
            card.addView(makeButton("Copy Setup Command", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                copyToClipboard(m.id, m.command)
            })
            box.addView(card)
            box.addView(spacer(8))
        }
    }

    private fun renderChatTab(box: LinearLayout) {
        if (messages.isEmpty()) {
            val empty = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER
                setPadding(dp(24), dp(36), dp(24), dp(24))
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
            }
            empty.addView(makeLabel("What can I automate?", 24f, UiPalette.text, bold = true).apply { gravity = Gravity.CENTER })
            empty.addView(spacer(6))
            empty.addView(makeLabel("Control Vayu desktop daemon, swarm workers, and floating overlay.", 13f, UiPalette.muted).apply { gravity = Gravity.CENTER })
            empty.addView(spacer(22))

            val chipRow = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER
            }
            listOf("Status" to "status", "Listen" to "listen", "Swarm" to "swarm", "GPU Check" to "gpu").forEachIndexed { idx, (label, cmd) ->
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

    private fun renderAgentsTab(box: LinearLayout) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val selected = prefs.getString(KEY_RUNTIME, "omp") ?: "omp"
        val termuxOk = RuntimeCatalog.isTermuxInstalled(this)

        val top = makeCard(UiPalette.surface)
        top.addView(makeLabel("Agent Runtimes", 16f, UiPalette.text, bold = true))
        top.addView(makeStatRow("Termux", if (termuxOk) "Installed" else "Not installed", if (termuxOk) UiPalette.green else UiPalette.muted))
        top.addView(makeLabel("Android 12+ anti-kill fix: ${RuntimeCatalog.PHANTOM_FIX_CMD}", 11f, UiPalette.muted, mono = true))
        top.addView(spacer(8))
        top.addView(makeButton("Copy ADB Fix", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            copyToClipboard("phantom fix", RuntimeCatalog.PHANTOM_FIX_CMD)
        })
        box.addView(top)
        box.addView(spacer(10))

        RuntimeCatalog.runtimes.forEach { rt ->
            val card = makeCard(UiPalette.surface)
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(makeLabel(rt.title, 15f, UiPalette.text, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                addView(makePillBadge(if (selected == rt.id) "Selected" else rt.id, if (selected == rt.id) UiPalette.green else UiPalette.muted, UiPalette.surfaceAlt))
            }
            card.addView(row)
            card.addView(spacer(4))
            card.addView(makeStatRow("Local Android", rt.androidMode))
            card.addView(makeStatRow("Remote RPC", rt.remoteBridge, UiPalette.muted))
            card.addView(makeLabel(rt.note, 12f, UiPalette.muted))
            card.addView(spacer(8))
            val actions = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            actions.addView(makeButton("Use", if (selected == rt.id) UiPalette.green else UiPalette.white, if (selected == rt.id) UiPalette.white else UiPalette.ink) {
                prefs.edit().putString(KEY_RUNTIME, rt.id).apply()
                selectTab("agents")
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(8) })
            actions.addView(makeButton("Copy Install", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                copyToClipboard("${rt.id} install", rt.installCmd)
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(8) })
            actions.addView(makeButton("Termux", UiPalette.surfaceAlt, UiPalette.green, UiPalette.border) {
                RuntimeCatalog.launchInTermux(this, rt.launchCmd)
            })
            card.addView(actions)
            box.addView(card)
            box.addView(spacer(10))
        }
    }

    private fun renderDeviceTab(box: LinearLayout) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val savedEndpoint = prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val savedToken = prefs.getString(KEY_TOKEN, "") ?: ""

        val conn = makeCard(UiPalette.surface)
        conn.addView(makeLabel("Desktop Bridge", 16f, UiPalette.text, bold = true))
        conn.addView(makeLabel("Loopback via adb reverse tcp:7878 tcp:7878, LAN, or Tailscale.", 12f, UiPalette.muted))
        conn.addView(spacer(10))
        endpointInput = EditText(this).apply {
            setText(savedEndpoint)
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            hint = DaemonClient.DEFAULT_ENDPOINT
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.bg, dp(10).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(12), dp(9), dp(12), dp(9))
        }
        conn.addView(endpointInput)
        conn.addView(spacer(8))
        tokenInput = EditText(this).apply {
            setText(savedToken)
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            hint = "Optional bearer token"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.bg, dp(10).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(12), dp(9), dp(12), dp(9))
        }
        conn.addView(tokenInput)
        conn.addView(spacer(10))
        val btns = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        btns.addView(makeButton("Start Bubble", UiPalette.white, UiPalette.ink) { onStartBubble() }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
        btns.addView(makeButton("Stop Bubble", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            stopService(Intent(this, BubbleService::class.java))
            Toast.makeText(this, "Bubble stopped", Toast.LENGTH_SHORT).show()
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(8) })
        btns.addView(makeButton("Save", UiPalette.surfaceAlt, UiPalette.green, UiPalette.border) {
            savePrefs()
            refreshDaemonStatus()
        })
        conn.addView(btns)
        box.addView(conn)
        box.addView(spacer(10))

        val gpu = DeviceGpuProbe.probe(this)
        val hw = makeCard(UiPalette.surface)
        hw.addView(makeLabel("GPU & On-Device Inference", 16f, UiPalette.text, bold = true))
        hw.addView(spacer(4))
        hw.addView(makeStatRow("ABI / API", "${gpu.abi} · API ${gpu.sdkInt}"))
        hw.addView(makeStatRow("CPU / RAM", "${gpu.cpuCores} cores · ${gpu.availRamMb}/${gpu.totalRamMb} MB"))
        hw.addView(makeStatRow("OpenGL ES", gpu.glEsVersion))
        hw.addView(makeStatRow("Vulkan", if (gpu.vulkanSupported) "${gpu.vulkanVersion} (lvl ${gpu.vulkanLevel})" else "No", if (gpu.vulkanSupported) UiPalette.green else UiPalette.muted))
        hw.addView(spacer(8))
        hw.addView(makePillBadge(gpu.recommendedBackend, UiPalette.green, UiPalette.surfaceAlt), LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        hw.addView(spacer(4))
        hw.addView(makeLabel(gpu.recommendationReason, 12f, UiPalette.muted))
        hw.addView(spacer(8))
        hw.addView(makeButton("Copy llama.cpp Vulkan Build", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            copyToClipboard("llama.cpp vulkan", RuntimeCatalog.LLAMA_VULKAN_CMD)
        })
        box.addView(hw)
    }

    private fun handleUserPrompt(raw: String) {
        val lower = raw.trim().lowercase()
        messages.add(ChatMessage(fromUser = true, text = raw.trim()))
        if (activeTab != "chat") selectTab("chat") else renderRefresh()

        if (lower == "gpu" || lower == "gpu check" || lower == "device") {
            val g = DeviceGpuProbe.probe(this)
            messages.add(ChatMessage(false, "${g.recommendedBackend}\n${g.recommendationReason}", "${g.abi} · Vulkan ${g.vulkanVersion} · ${g.availRamMb}/${g.totalRamMb} MB RAM"))
            renderRefresh()
            return
        }

        val method = when {
            lower.startsWith("listen") || lower == "voice" -> "listen"
            lower.startsWith("stop") || lower == "idle" -> "stop"
            lower.startsWith("hide") -> "hide"
            lower.startsWith("show") -> "show"
            lower.startsWith("swarm") -> "swarm"
            lower.startsWith("ping") -> "ping"
            else -> "state"
        }
        val (endpoint, token) = savePrefs()
        io.execute {
            val snap = DaemonClient.send(endpoint, method, token, "chat-$method")
            runOnUiThread {
                applySnapshot(snap)
                val reply = if (!snap.online) {
                    "${snap.text}\nRun `vayu daemon start --tcp 127.0.0.1:7878` on desktop and `adb reverse tcp:7878 tcp:7878`."
                } else when (method) {
                    "swarm" -> if (snap.workers.isEmpty()) "0 swarm workers active right now." else snap.workers.joinToString("\n") { "${it.id} (${it.agent}) — ${it.status}" }
                    "hide" -> "Floating desktop HUD hidden."
                    "show" -> "Floating desktop HUD visible."
                    "listen" -> "Voice state switched to LISTENING."
                    "stop" -> "Voice state reset to IDLE."
                    else -> "${snap.text} (${snap.platform}, ${snap.workers.size} swarm workers)"
                }
                messages.add(ChatMessage(false, reply, if (snap.online) "${snap.voice} · ${snap.latencyMs}ms" else "OFFLINE"))
                renderRefresh()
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
