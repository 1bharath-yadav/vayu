package dev.vayu.bubble

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Color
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

class MainActivity : Activity() {
    companion object {
        const val PREFS = "vayu_bubble_prefs"
        const val KEY_ENDPOINT = "endpoint"
        const val KEY_TOKEN = "token"
        const val KEY_RUNTIME = "selected_runtime"
        private const val REQ_OVERLAY = 1001
    }

    private val io = Executors.newSingleThreadExecutor()
    private var endpointInput: EditText? = null
    private var tokenInput: EditText? = null
    private var statusBadge: TextView? = null
    private var liveSummary: TextView? = null
    private var tabContent: LinearLayout? = null
    private var tabButtons: MutableMap<String, TextView> = mutableMapOf()
    private var activeTab: String = "daemon"

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.statusBarColor = UiPalette.bg
        window.navigationBarColor = UiPalette.bg

        setContentView(buildRoot())
        selectTab("daemon")

        if (canDrawOverlays()) {
            val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            if (intent?.getBooleanExtra("from_bubble", false) != true) {
                startBubbleService(
                    prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT,
                    prefs.getString(KEY_TOKEN, "") ?: "",
                )
            }
            refreshDaemonStatus()
        }
    }

    override fun onDestroy() {
        io.shutdownNow()
        super.onDestroy()
    }

    override fun onResume() {
        super.onResume()
        updatePermissionLabel()
        refreshDaemonStatus()
    }

    private fun canDrawOverlays(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Settings.canDrawOverlays(this)

    private fun buildRoot(): View {
        val outer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(UiPalette.bg)
            setPadding(dp(16), dp(14), dp(16), dp(14))
        }

        // Header
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            val orb = TextView(this@MainActivity).apply {
                text = "V"
                gravity = Gravity.CENTER
                setTextColor(UiPalette.text)
                textSize = 16f
                background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.cyan, dp(2))
                layoutParams = LinearLayout.LayoutParams(dp(40), dp(40))
            }
            addView(orb)
            val titleBox = LinearLayout(this@MainActivity).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(12), 0, 0, 0)
                addView(makeLabel("Vayu Mobile", 18f, UiPalette.text, bold = true))
                addView(makeLabel("Overlay · Agent Runtimes · GPU Probe", 12f, UiPalette.muted))
            }
            addView(titleBox, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            statusBadge = makePillBadge("CHECK", UiPalette.slate)
            addView(statusBadge)
        }
        outer.addView(header)
        outer.addView(spacer(12))

        // Tab Bar
        val tabs = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            background = roundedBg(UiPalette.surface, dp(12).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(4), dp(4), dp(4), dp(4))
        }
        listOf("daemon" to "Bridge", "runtimes" to "Agents", "gpu" to "GPU / ML").forEach { (key, title) ->
            val tv = makeLabel(title, 13f, UiPalette.muted, bold = true).apply {
                gravity = Gravity.CENTER
                setPadding(dp(10), dp(8), dp(10), dp(8))
                setOnClickListener { selectTab(key) }
            }
            tabButtons[key] = tv
            tabs.addView(tv, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        }
        outer.addView(tabs)
        outer.addView(spacer(12))

        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        }
        tabContent = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        scroll.addView(tabContent)
        outer.addView(scroll)
        return outer
    }

    private fun selectTab(tab: String) {
        activeTab = tab
        tabButtons.forEach { (key, view) ->
            val active = key == tab
            view.setTextColor(if (active) UiPalette.text else UiPalette.muted)
            view.background = if (active) roundedBg(UiPalette.surfaceAlt, dp(8).toFloat(), UiPalette.cyan, dp(1)) else null
        }
        val box = tabContent ?: return
        box.removeAllViews()
        when (tab) {
            "daemon" -> renderDaemonTab(box)
            "runtimes" -> renderRuntimesTab(box)
            "gpu" -> renderGpuTab(box)
        }
    }

    private fun renderDaemonTab(box: LinearLayout) {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val savedEndpoint = prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val savedToken = prefs.getString(KEY_TOKEN, "") ?: ""

        val connCard = makeCard()
        connCard.addView(makeLabel("Desktop Daemon Bridge", 14f, UiPalette.text, bold = true))
        connCard.addView(makeLabel("Use adb reverse tcp:7878 tcp:7878 on Waydroid, or LAN/Tailscale IP.", 11f, UiPalette.muted))
        connCard.addView(spacer(10))

        connCard.addView(makeLabel("Daemon host:port", 11f, UiPalette.muted))
        endpointInput = EditText(this).apply {
            setText(savedEndpoint)
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.slate)
            hint = DaemonClient.DEFAULT_ENDPOINT
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.bg, dp(8).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(10), dp(8), dp(10), dp(8))
        }
        connCard.addView(endpointInput)
        connCard.addView(spacer(8))

        connCard.addView(makeLabel("Bearer token (optional)", 11f, UiPalette.muted))
        tokenInput = EditText(this).apply {
            setText(savedToken)
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.slate)
            hint = "Optional VAYU_DAEMON_TOKEN"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.bg, dp(8).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(10), dp(8), dp(10), dp(8))
        }
        connCard.addView(tokenInput)
        connCard.addView(spacer(10))

        liveSummary = makeLabel("Tap Ping to inspect live daemon state.", 12f, UiPalette.muted)
        connCard.addView(liveSummary)
        connCard.addView(spacer(10))

        val btnRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        btnRow.addView(makeButton("Start Bubble", Color.parseColor("#0284C7")) { onStartBubble() }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        btnRow.addView(makeButton("Stop Bubble", UiPalette.surfaceAlt, stroke = UiPalette.border) {
            stopService(Intent(this, BubbleService::class.java))
            Toast.makeText(this, "Bubble stopped", Toast.LENGTH_SHORT).show()
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        btnRow.addView(makeButton("Ping", UiPalette.surfaceAlt, UiPalette.cyan, UiPalette.cyan) {
            savePrefs()
            refreshDaemonStatus()
        })
        connCard.addView(btnRow)
        box.addView(connCard)
        box.addView(spacer(10))

        // Quick actions card
        val actCard = makeCard()
        actCard.addView(makeLabel("Allowlisted Bubble Actions", 14f, UiPalette.text, bold = true))
        actCard.addView(makeLabel("Desktop input injection stays blocked over TCP (forbidden_tcp).", 11f, UiPalette.muted))
        actCard.addView(spacer(8))
        val qRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        listOf("listen" to "Listen", "stop" to "Idle", "hide" to "Hide HUD", "show" to "Show HUD").forEachIndexed { idx, (method, title) ->
            qRow.addView(makeButton(title, UiPalette.surfaceAlt, stroke = UiPalette.border) { sendQuick(method) }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { if (idx < 3) marginEnd = dp(6) })
        }
        actCard.addView(qRow)
        box.addView(actCard)
        updatePermissionLabel()
    }

    private fun renderRuntimesTab(box: LinearLayout) {
        val termuxOk = RuntimeCatalog.isTermuxInstalled(this)
        val headerCard = makeCard()
        headerCard.addView(makeLabel("Agent Runtimes on Android", 14f, UiPalette.text, bold = true))
        headerCard.addView(makeStatRow("Termux installed", if (termuxOk) "Yes" else "Not found", if (termuxOk) UiPalette.green else UiPalette.amber))
        headerCard.addView(makeLabel("Android 12+ anti-kill fix (run once via adb):", 11f, UiPalette.muted))
        headerCard.addView(makeLabel(RuntimeCatalog.PHANTOM_FIX_CMD, 11f, UiPalette.cyan, mono = true))
        headerCard.addView(spacer(6))
        headerCard.addView(makeButton("Copy ADB Phantom Fix", UiPalette.surfaceAlt, stroke = UiPalette.border) {
            copyToClipboard("phantom fix", RuntimeCatalog.PHANTOM_FIX_CMD)
        })
        box.addView(headerCard)
        box.addView(spacer(10))

        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val selected = prefs.getString(KEY_RUNTIME, "omp") ?: "omp"

        RuntimeCatalog.runtimes.forEach { rt ->
            val card = makeCard()
            val top = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(makeLabel(rt.title, 14f, UiPalette.text, bold = true), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                addView(makePillBadge(if (selected == rt.id) "ACTIVE" else rt.id.uppercase(), if (selected == rt.id) UiPalette.green else UiPalette.cyan))
            }
            card.addView(top)
            card.addView(makeStatRow("On-device", rt.androidMode, UiPalette.cyan))
            card.addView(makeStatRow("Remote RPC", rt.remoteBridge, UiPalette.muted))
            card.addView(makeLabel(rt.note, 11f, UiPalette.muted))
            card.addView(spacer(6))
            card.addView(makeLabel(rt.installCmd, 10f, UiPalette.text, mono = true))
            card.addView(spacer(8))
            val actions = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            actions.addView(makeButton("Use", Color.parseColor("#0284C7")) {
                prefs.edit().putString(KEY_RUNTIME, rt.id).apply()
                selectTab("runtimes")
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(6) })
            actions.addView(makeButton("Copy Install", UiPalette.surfaceAlt, stroke = UiPalette.border) {
                copyToClipboard("${rt.id} install", rt.installCmd)
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(6) })
            actions.addView(makeButton("Run in Termux", UiPalette.surfaceAlt, UiPalette.green, UiPalette.green) {
                RuntimeCatalog.launchInTermux(this, rt.launchCmd)
            })
            card.addView(actions)
            box.addView(card)
            box.addView(spacer(10))
        }
    }

    private fun renderGpuTab(box: LinearLayout) {
        val gpu = DeviceGpuProbe.probe(this)
        val hw = makeCard()
        hw.addView(makeLabel("Device GPU & Inference Probe", 14f, UiPalette.text, bold = true))
        hw.addView(spacer(4))
        hw.addView(makeStatRow("SoC / Hardware", gpu.socHint))
        hw.addView(makeStatRow("ABI / SDK", "${gpu.abi} · API ${gpu.sdkInt}"))
        hw.addView(makeStatRow("CPU / RAM", "${gpu.cpuCores} cores · ${gpu.availRamMb}/${gpu.totalRamMb} MB free"))
        hw.addView(makeStatRow("OpenGL ES", gpu.glEsVersion))
        hw.addView(makeStatRow("Vulkan", if (gpu.vulkanSupported) "Yes · ${gpu.vulkanVersion} (lvl ${gpu.vulkanLevel})" else "No", if (gpu.vulkanSupported) UiPalette.green else UiPalette.amber))
        hw.addView(spacer(8))
        hw.addView(makePillBadge(gpu.recommendedBackend, UiPalette.cyan), LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        hw.addView(spacer(4))
        hw.addView(makeLabel(gpu.recommendationReason, 12f, UiPalette.muted))
        box.addView(hw)
        box.addView(spacer(10))

        val stack = makeCard()
        stack.addView(makeLabel("2026 Android GPU Stack Options", 14f, UiPalette.text, bold = true))
        stack.addView(spacer(4))
        stack.addView(makeStatRow("LiteRT / LiteRT-LM", "OpenCL primary · Kotlin CompiledModel"))
        stack.addView(makeStatRow("llama.cpp (GGML)", "Vulkan / OpenCL · GGUF models"))
        stack.addView(makeStatRow("ExecuTorch", "Vulkan / QNN · .pte models"))
        stack.addView(makeStatRow("Qualcomm QNN", "Hexagon NPU · fastest SD8 decode"))
        stack.addView(spacer(8))
        stack.addView(makeLabel("Build llama.cpp Vulkan in Termux:", 11f, UiPalette.muted))
        stack.addView(makeLabel(RuntimeCatalog.LLAMA_VULKAN_CMD, 10f, UiPalette.cyan, mono = true))
        stack.addView(spacer(8))
        val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        row.addView(makeButton("Copy Vulkan Build", UiPalette.surfaceAlt, stroke = UiPalette.border) {
            copyToClipboard("llama.cpp vulkan", RuntimeCatalog.LLAMA_VULKAN_CMD)
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        row.addView(makeButton("Launch in Termux", UiPalette.surfaceAlt, UiPalette.green, UiPalette.green) {
            RuntimeCatalog.launchInTermux(this, RuntimeCatalog.LLAMA_VULKAN_CMD)
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        stack.addView(row)
        box.addView(stack)
    }

    private fun savePrefs(): Pair<String, String> {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val endpoint = endpointInput?.text?.toString()?.trim()?.ifBlank { DaemonClient.DEFAULT_ENDPOINT }
            ?: prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val token = tokenInput?.text?.toString()?.trim()
            ?: prefs.getString(KEY_TOKEN, "") ?: ""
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

    private fun updatePermissionLabel() {
        if (!canDrawOverlays()) {
            statusBadge?.text = "NO OVERLAY"
            statusBadge?.setTextColor(UiPalette.amber)
        }
    }

    private fun sendQuick(method: String) {
        val (endpoint, token) = savePrefs()
        io.execute {
            val snap = DaemonClient.send(endpoint, method, token, "app-$method")
            runOnUiThread { applySnapshot(snap) }
        }
    }

    private fun refreshDaemonStatus() {
        val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val endpoint = endpointInput?.text?.toString()?.trim()?.ifBlank { DaemonClient.DEFAULT_ENDPOINT }
            ?: prefs.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val token = tokenInput?.text?.toString()?.trim()
            ?: prefs.getString(KEY_TOKEN, "") ?: ""
        io.execute {
            val snap = DaemonClient.send(endpoint, "state", token, "app-state")
            runOnUiThread { applySnapshot(snap) }
        }
    }

    private fun applySnapshot(snap: DaemonSnapshot) {
        val color = UiPalette.stateColor(snap.voice)
        statusBadge?.text = if (snap.online) "${snap.voice} · ${snap.latencyMs}ms" else "OFFLINE"
        statusBadge?.setTextColor(color)
        statusBadge?.background = roundedBg(Color.argb(38, Color.red(color), Color.green(color), Color.blue(color)), dp(999).toFloat(), color, dp(1))
        liveSummary?.text = if (snap.online) {
            "Connected (${snap.platform}) · ${snap.text} · ${snap.workers.size} swarm workers"
        } else {
            "${snap.text} — start desktop daemon with `vayu daemon start --tcp 127.0.0.1:7878`"
        }
        liveSummary?.setTextColor(if (snap.online) UiPalette.green else UiPalette.muted)
    }
}
