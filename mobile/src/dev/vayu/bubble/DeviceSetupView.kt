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

/** Device permissions/ADB setup and runtimes/models setup tabs. */
internal fun MainActivity.renderDeviceTab(box: LinearLayout) {
    val p = prefs()
    val savedEndpoint = p.getString(MainActivity.KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
    val savedToken = p.getString(MainActivity.KEY_TOKEN, "") ?: ""
    val gpuPref = p.getString(MainActivity.KEY_GPU_PREF, "auto") ?: "auto"

    val conn = makeCard(UiPalette.surface)
    val statusRow = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(0, 0, 0, dp(6))
        addView(
            makeLabel("Status", 14f, UiPalette.text, bold = true),
            LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f),
        )
        if (lastSnapshot.online) {
            addView(makePillBadge("● ${lastSnapshot.voice}", UiPalette.green, UiPalette.bg))
        } else {
            addView(makePillBadge("Connect", UiPalette.white, UiPalette.accent).apply {
                setOnClickListener { connectDaemonInTermux() }
            })
        }
    }
    conn.addView(statusRow)
    conn.addView(makeHairline())
    conn.addView(spacer(4))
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
                        SelfAdbPairManager.stop(this@renderDeviceTab)
                        selectTab("device")
                    }
                })
                addView(View(this@renderDeviceTab).apply { layoutParams = LinearLayout.LayoutParams(dp(6), 1) })
                addView(makePillBadge("Dev Options", UiPalette.ink, UiPalette.white).apply {
                    setOnClickListener { SelfAdbPairManager.openDevOptionsWithPrompt(this@renderDeviceTab) }
                })
            }
            else -> addView(makePillBadge("Setup", UiPalette.ink, UiPalette.white).apply {
                setOnClickListener {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                        checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED
                    ) {
                        requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), MainActivity.REQ_NOTIF)
                    }
                    SelfAdbPairManager.startListening(this@renderDeviceTab)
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
                        .onFailure { Toast.makeText(this@renderDeviceTab, "Open Accessibility Settings", Toast.LENGTH_SHORT).show() }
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
        showSimpleChoiceSheet("Compute", MainActivity.GPU_MODES, gpuPref) { chosen ->
            p.edit().putString(MainActivity.KEY_GPU_PREF, chosen).apply()
            selectTab("device")
        }
    })
    box.addView(hw)
    box.addView(spacer(10))

    // Live Observe Pipeline — honest status of what actually runs on Android.
    box.addView(makeLabel("Observe Pipeline", 12f, UiPalette.muted, bold = true))
    box.addView(spacer(6))
    val visCard = makeCard(UiPalette.surface)
    val installedIds = getInstalledModels() + (p.getStringSet(MainActivity.KEY_SETUP_INSTALLED, emptySet())?.toSet() ?: emptySet())
    val ollamaTags = getOllamaTags()
    val vlmList = InferenceCatalog.vlmEngines(ollamaTags)
    val vlmEng = p.getString(MainActivity.KEY_VISION_ENGINE, "llama.cpp") ?: "llama.cpp"
    val vlmMod = p.getString(MainActivity.KEY_VISION_MODEL, null)

    InferenceCatalog.visionLayers.forEachIndexed { idx, layer ->
        val ready = when (layer.id) {
            "fast-ax" -> VayuAccessibilityService.isRunning
            "raw-grid" -> true
            else -> layer.setupId != null && installedIds.contains(layer.setupId)
        }
        val subtitle = if (layer.configurable) {
            InferenceCatalog.formatValue(vlmList, vlmEng, vlmMod, installedIds)
        } else {
            layer.role
        }
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(9), 0, dp(9))
            val info = LinearLayout(this@renderDeviceTab).apply {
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
                        onPick = { eng, mod ->
                            p.edit()
                                .putString(MainActivity.KEY_VISION_ENGINE, eng)
                                .putString(MainActivity.KEY_VISION_MODEL, mod)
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
            val info = LinearLayout(this@renderDeviceTab).apply {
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

internal fun MainActivity.renderSetupTab(box: LinearLayout) {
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
            Toast.makeText(this@renderSetupTab, "Syncing catalog & Termux…", Toast.LENGTH_SHORT).show()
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
                        val info = LinearLayout(this@renderSetupTab).apply {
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
                    val info = LinearLayout(this@renderSetupTab).apply {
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

internal fun MainActivity.divider(): View = View(this).apply {
    setBackgroundColor(UiPalette.border)
    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1)
}

