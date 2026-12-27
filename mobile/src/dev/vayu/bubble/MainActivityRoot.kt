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

/** Root layout scaffold and primary tab renderer. */
internal fun MainActivity.buildRoot(): View {
    val frame = FrameLayout(this).apply {
        setBackgroundColor(UiPalette.bg)
    }
    drawerWidthPx = (resources.displayMetrics.widthPixels * 0.86f).toInt().coerceAtLeast(dp(260))

    val root = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(UiPalette.bg)
        layoutParams = FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
    }

    // Top bar: FrameLayout so Chat|Swarm toggle and title sit at exact screen center
    // regardless of how many action buttons are on the right.
    val header = FrameLayout(this).apply {
        setPadding(dp(12), dp(10), dp(12), dp(6))
        menuBtn = makeCircleBtn("≡", 40, UiPalette.surface, UiPalette.text, UiPalette.border) {
            when {
                inSettings && activeTab != "settings" -> selectTab("settings")
                inSettings -> exitSettings()
                else -> setDrawerOpen(true)
            }
        }
        addView(
            menuBtn,
            FrameLayout.LayoutParams(dp(40), dp(40), Gravity.START or Gravity.CENTER_VERTICAL),
        )
        headerTitle = TextView(this@buildRoot).apply {
            text = ""
            textSize = 18f
            setTextColor(UiPalette.text)
            typeface = Typeface.SERIF
            gravity = Gravity.CENTER
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        addView(
            headerTitle,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER).apply {
                marginStart = dp(52)
                marginEnd = dp(96)
            },
        )
        val toggle = LinearLayout(this@buildRoot).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(3), dp(3), dp(3), dp(3))
        }
        chatModePill = TextView(this@buildRoot).apply {
            text = "Chat"
            textSize = 12f
            gravity = Gravity.CENTER
            setPadding(dp(14), dp(6), dp(14), dp(6))
            setOnClickListener { setChatViewMode("chat") }
        }
        swarmModePill = TextView(this@buildRoot).apply {
            text = "Swarm"
            textSize = 12f
            gravity = Gravity.CENTER
            setPadding(dp(14), dp(6), dp(14), dp(6))
            setOnClickListener { setChatViewMode("swarm") }
        }
        toggle.addView(chatModePill)
        toggle.addView(swarmModePill)
        chatSwarmToggle = toggle
        addView(
            toggle,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER),
        )
        val rightCluster = LinearLayout(this@buildRoot).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        searchTopBtn = makeIconCircleBtn("search", 40, UiPalette.surface, UiPalette.text, UiPalette.border) {
            setSearchMode(true)
        }.apply {
            layoutParams = LinearLayout.LayoutParams(dp(40), dp(40)).apply { marginEnd = dp(8) }
        }
        rightCluster.addView(searchTopBtn)
        newChatTopBtn = makeIconCircleBtn("edit", 40, UiPalette.surface, UiPalette.text, UiPalette.border) {
            startNewChat(activeProjectId)
        }
        rightCluster.addView(newChatTopBtn)
        artifactsMoreBtn = makeIconCircleBtn("more", 40, UiPalette.surface, UiPalette.text, UiPalette.border) {
            ArtifactsView.showOverflowSheet(
                ctx = this@buildRoot,
                gridMode = artifactsGridMode,
                categoryFilter = artifactsCategoryFilter,
                onSetGrid = { g -> artifactsGridMode = g; selectTab("artifacts") },
                onSetCategory = { c -> artifactsCategoryFilter = c; selectTab("artifacts") },
                onImport = { ArtifactsView.showImportSheet(this@buildRoot) { m, h -> handleImportArtifact(m, h) } },
                onRefresh = { refreshArtifactsAndJobs() },
            )
        }.apply { visibility = View.GONE }
        rightCluster.addView(artifactsMoreBtn)
        headerRightSpacer = View(this@buildRoot).apply {
            layoutParams = LinearLayout.LayoutParams(dp(40), dp(40))
            visibility = View.GONE
        }
        rightCluster.addView(headerRightSpacer)
        addView(
            rightCluster,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.END or Gravity.CENTER_VERTICAL),
        )
    }
    headerNormalRow = header

    val sRow = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        visibility = View.GONE
        setPadding(dp(12), dp(10), dp(12), dp(6))
        addView(makeIconCircleBtn("back", 40, UiPalette.surface, UiPalette.text, UiPalette.border) {
            setSearchMode(false)
        })
        val pill = LinearLayout(this@buildRoot).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedBg(UiPalette.surface, dp(999).toFloat(), UiPalette.border, dp(1))
            setPadding(dp(14), dp(2), dp(8), dp(2))
        }
        pill.addView(NavIconView(this@buildRoot, "search", sizeDp = 16, color = UiPalette.muted).apply {
            layoutParams = LinearLayout.LayoutParams(dp(16), dp(16)).apply { marginEnd = dp(8) }
        })
        headerSearchInput = EditText(this@buildRoot).apply {
            hint = "Search"
            setHintTextColor(UiPalette.muted)
            setTextColor(UiPalette.text)
            textSize = 14f
            background = null
            isSingleLine = true
            setPadding(0, dp(8), 0, dp(8))
            addTextChangedListener(object : android.text.TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    searchQuery = s?.toString().orEmpty()
                    if (searchMode) selectTab(activeTab)
                }
                override fun afterTextChanged(s: android.text.Editable?) {}
            })
        }
        pill.addView(headerSearchInput, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        pill.addView(makeCircleBtn("✕", 28, Color.TRANSPARENT, UiPalette.muted) {
            headerSearchInput?.setText("")
        })
        addView(pill, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(10) })
    }
    headerSearchRow = sRow
    root.addView(header)
    root.addView(sRow)

    val scroll = ScrollView(this).apply {
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        isFillViewport = true
    }
    contentBox = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(14), dp(6), dp(14), dp(10))
    }
    scroll.addView(contentBox)
    contentScroll = scroll
    root.addView(scroll)

    // Floating rounded composer with attachment chip row
    val composer = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = roundedBg(UiPalette.surface, dp(28).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(8), dp(7), dp(8), dp(7))
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
            leftMargin = dp(12)
            rightMargin = dp(12)
            topMargin = dp(4)
            bottomMargin = dp(10)
        }
    }
    // Compact inline waveform bar for STT dictation & duplex Speech (never pollutes chat space)
    voiceWaveView = VoiceWaveView(this)
    voiceStripLabel = makeLabel("Listening…", 12f, UiPalette.text).apply {
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
    }
    voiceStrip = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        visibility = View.GONE
        setPadding(dp(10), dp(4), dp(6), dp(6))
        addView(voiceWaveView, LinearLayout.LayoutParams(dp(52), dp(20)).apply { marginEnd = dp(10) })
        addView(voiceStripLabel, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) })
        addView(makeCircleBtn("✕", 24, Color.TRANSPARENT, UiPalette.muted) {
            stopVoiceMode(notifyDaemon = voiceLoopActive)
        }.apply { layoutParams = LinearLayout.LayoutParams(dp(26), dp(26)) })
    }
    composer.addView(voiceStrip)

    attachChipRow = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(dp(6), dp(2), dp(6), dp(6))
    }
    val chipScroll = android.widget.HorizontalScrollView(this).apply {
        isHorizontalScrollBarEnabled = false
        visibility = View.GONE
        addView(attachChipRow)
    }
    attachChipScroll = chipScroll
    composer.addView(chipScroll)

    val composerRow = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
    }
    var plusBtnRef: View? = null
    val plusBtn = makeIconCircleBtn("plus", 40, UiPalette.composerPlusBg, UiPalette.navActiveText) {
        plusBtnRef?.let { showComposerAddMenu(it) }
    }
    plusBtnRef = plusBtn
    composerRow.addView(plusBtn)
    composerInput = EditText(this).apply {
        hint = "Ask Vayu"
        setHintTextColor(UiPalette.muted)
        setTextColor(UiPalette.text)
        textSize = 15f
        background = null
        maxLines = 4
        setPadding(dp(10), dp(6), dp(6), dp(6))
        addTextChangedListener(object : android.text.TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                updateComposerActions()
            }
            override fun afterTextChanged(s: android.text.Editable?) {}
        })
    }
    composerRow.addView(composerInput, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
    micIcon = NavIconView(this, "voice", sizeDp = 19, color = UiPalette.composerMic)
    micBtn = FrameLayout(this).apply {
        layoutParams = LinearLayout.LayoutParams(dp(40), dp(40)).apply { marginEnd = dp(4) }
        isClickable = true
        isFocusable = true
        addView(micIcon, FrameLayout.LayoutParams(dp(19), dp(19), Gravity.CENTER))
        setOnClickListener { handleMicDictate() }
    }
    composerRow.addView(micBtn)
    primaryActionIcon = NavIconView(this, "waveform", sizeDp = 19, color = UiPalette.ink)
    primaryActionBtn = FrameLayout(this).apply {
        background = roundedBg(UiPalette.white, dp(999).toFloat())
        layoutParams = LinearLayout.LayoutParams(dp(40), dp(40))
        isClickable = true
        isFocusable = true
        addView(primaryActionIcon, FrameLayout.LayoutParams(dp(19), dp(19), Gravity.CENTER))
        setOnClickListener { handlePrimaryAction() }
    }
    composerRow.addView(primaryActionBtn)
    composer.addView(composerRow)
    composerBar = composer
    root.addView(composer)

    // Sticky sub-artifact action bar placed directly above the bottom nav bar.
    val actBar = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setBackgroundColor(UiPalette.bg)
        setPadding(dp(14), dp(8), dp(14), dp(8))
        visibility = View.GONE
        addView(
            makeButton("Preview", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                selectedArtifact?.let { handlePreviewArtifactJob(it, openPopup = true) }
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.30f).apply { marginEnd = dp(8) },
        )
        addView(
            makeButton("Run", UiPalette.white, UiPalette.ink) {
                selectedArtifact?.let { handleRunArtifactJob(it, selectedArtifactActionId, JSONObject(artifactParamsDraft.toString())) }
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.36f).apply { marginEnd = dp(8) },
        )
        addView(
            makeButton("Automate", UiPalette.surfaceAlt, UiPalette.accent, UiPalette.border) {
                selectedArtifact?.let { handleAutomateArtifact(it) }
            },
            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.34f),
        )
    }
    artifactActionBar = actBar
    root.addView(actBar)

    // Seamless full-width bottom bar matching main canvas (#151515)
    val nav = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(UiPalette.bg)
    }
    mainNavBar = buildNavBar(
        listOf("chat" to "Chat", "projects" to "Projects", "code" to "Code", "artifacts" to "Artifacts"),
        mainTabButtons,
    )
    nav.addView(mainNavBar)
    navBackdrop = nav
    root.addView(nav)
    frame.addView(root)

    // Clickable scrim behind drawer
    drawerScrim = View(this).apply {
        setBackgroundColor(Color.parseColor("#99000000"))
        alpha = 0f
        visibility = View.GONE
        layoutParams = FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        setOnClickListener { setDrawerOpen(false) }
    }
    frame.addView(drawerScrim)

    // Animated left slide-out sidebar drawer
    drawerView = SidebarViews.buildDrawer(
        ctx = this,
        drawerWidthPx = drawerWidthPx,
        searchInputRef = { drawerSearchInput = it },
        listContainerRef = { drawerListBox = it },
        onQueryChanged = { q ->
            drawerQuery = q
            refreshDrawerList()
        },
        onOpenSettings = { openSettings() },
        onNewChat = { startNewChat(activeProjectId) },
        onClose = { setDrawerOpen(false) },
    ).apply {
        translationX = -drawerWidthPx.toFloat()
        visibility = View.GONE
    }
    frame.addView(drawerView)

    // Clickable scrim & animated right slide-out panel for Artifact concepts/presets
    artifactPanelScrim = View(this).apply {
        setBackgroundColor(Color.parseColor("#99000000"))
        alpha = 0f
        visibility = View.GONE
        layoutParams = FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        setOnClickListener { setArtifactPanelOpen(false) }
    }
    frame.addView(artifactPanelScrim)
    artifactPanelView = ArtifactPanel.buildPanel(
        ctx = this,
        widthPx = drawerWidthPx,
        contentRef = { artifactPanelBox = it },
        onClose = { setArtifactPanelOpen(false) },
    ).apply {
        translationX = drawerWidthPx.toFloat()
        visibility = View.GONE
    }
    frame.addView(artifactPanelView)
    return frame
}


internal fun MainActivity.selectTab(tab: String) {
    if (activeTab == "voice") voiceTestInput?.text?.toString()?.let { voiceTestText = it }
    activeTab = tab
    mainTabButtons.forEach { (key, item) ->
        val on = !inSettings && key == tab
        item.icon.setIconColor(if (on) UiPalette.navActiveText else UiPalette.navInactiveIcon, isFilled = on)
        item.label.setTextColor(if (on) UiPalette.navActiveText else UiPalette.navInactiveText)
        item.label.typeface = if (on) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
        item.box.background = if (on) roundedBg(UiPalette.surfaceAlt, dp(999).toFloat()) else null
    }
    val inSwarmCanvas = !inSettings && tab == "chat" && chatViewMode == "swarm"
    if (!inSwarmCanvas) stopSwarmPolling()
    val curArt = selectedArtifact
    val inArtifactShowcase = !inSettings && tab == "artifacts" && curArt != null && ArtifactPanel.concepts(curArt).isNotEmpty() && selectedConceptId.isBlank()
    val inArtifactRunner = !inSettings && tab == "artifacts" && curArt != null && !inArtifactShowcase
    val inArtifactDetail = inArtifactShowcase || inArtifactRunner
    val showSearchBtn = !inSettings && tab in setOf("chat", "projects", "artifacts") && !inArtifactDetail
    val showMoreArt = !inSettings && tab == "artifacts" && curArt == null
    headerNormalRow?.visibility = if (inArtifactDetail || searchMode) View.GONE else View.VISIBLE
    menuBtn?.visibility = if (inArtifactDetail) View.GONE else View.VISIBLE
    navBackdrop?.visibility = if (inSettings || inArtifactDetail) View.GONE else View.VISIBLE
    composerBar?.visibility = if (!inSettings && tab == "chat" && !inSwarmCanvas && !searchMode) View.VISIBLE else View.GONE
    artifactActionBar?.visibility = if (inArtifactRunner && !artifactHtmlMode) View.VISIBLE else View.GONE
    contentBox?.let { cb ->
        if (inArtifactRunner && artifactHtmlMode) {
            cb.setPadding(dp(12), dp(6), dp(12), 0)
        } else {
            cb.setPadding(dp(14), dp(6), dp(14), dp(10))
        }
    }
    searchTopBtn?.visibility = if (showSearchBtn) View.VISIBLE else View.GONE
    artifactsMoreBtn?.visibility = if (showMoreArt) View.VISIBLE else View.GONE
    newChatTopBtn?.visibility = if (!inSettings && !showMoreArt && !inArtifactRunner) View.VISIBLE else View.GONE
    headerRightSpacer?.visibility = if (inSettings) View.VISIBLE else View.GONE
    if (searchMode && !showSearchBtn) setSearchMode(false, rerender = false)
    updateHeaderTitle()
    val box = contentBox ?: return
    box.removeAllViews()
    when (tab) {
        "settings" -> renderSettingsHome(box)
        "chat" -> if (searchMode) {
            renderSearchResults(box, includeProjects = false)
        } else if (inSwarmCanvas) {
            val (mainNode, orbiters) = buildSwarmOrbitNodes()
            val view = SwarmView.build(
                ctx = this,
                online = lastSnapshot.online,
                mainNode = mainNode,
                orbitNodes = orbiters,
                workerCount = swarmWorkers.size,
                sessionCount = sessions.count { it.id != activeSessionId },
                daemonVoice = lastSnapshot.voice,
                onCanvasRef = { swarmCanvasView = it },
                onRefresh = {
                    refreshSessionsAndProjects()
                    pollSwarmOnce()
                },
                onSelectNode = { node -> handleSwarmNodeSelected(node) },
            )
            box.addView(view, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
            startSwarmPolling()
        } else {
            swarmCanvasView = null
            renderChatTab(box)
        }
        "projects" -> if (searchMode) {
            renderSearchResults(box, includeProjects = true)
        } else SidebarViews.renderProjectsTab(
            ctx = this,
            box = box,
            online = lastSnapshot.online,
            projects = projects,
            activeProjectId = activeProjectId,
            onNewProject = { name, cwd, inst, ag -> handleCreateProject(name, cwd, inst, ag) },
            onEditProject = { proj, name, cwd, inst, ag -> handleUpdateProject(proj, name, cwd, inst, ag) },
            onSelectProject = { proj ->
                activeProjectId = proj.id
                activeProjectName = proj.name
                selectTab("chat")
            },
            onDeleteProject = { proj -> confirmDeleteProject(proj) },
        )
        "code" -> SidebarViews.renderPlannedTab(
            ctx = this,
            box = box,
            title = "Code",
            subtitle = "Live repo, worktree, and swarm coding sessions will appear here.",
            taskId = "vayu-code-tab",
        )
        "artifacts" -> {
            val cur = selectedArtifact
            if (cur == null) {
                if (artifactsList.isEmpty() && lastSnapshot.online) refreshArtifactsAndJobs()
                ArtifactsView.renderGallery(
                    ctx = this,
                    box = box,
                    online = lastSnapshot.online,
                    artifacts = artifactsList,
                    jobs = jobsList,
                    searchQuery = if (searchMode) searchQuery else "",
                    gridMode = artifactsGridMode,
                    categoryFilter = artifactsCategoryFilter,
                    onOpen = { art ->
                        if (searchMode) setSearchMode(false, rerender = false)
                        openArtifactRunner(art)
                    },
                    onOpenImport = {
                        ArtifactsView.showImportSheet(this) { mJson, html -> handleImportArtifact(mJson, html) }
                    },
                    onMakeYourOwn = { openMakeYourOwnArtifact(null) },
                    onDelete = { art -> handleDeleteArtifact(art) },
                    onCancelJob = { jid -> handleCancelJob(jid) },
                    onRefresh = { refreshArtifactsAndJobs() },
                )
            } else if (ArtifactPanel.concepts(cur).isNotEmpty() && selectedConceptId.isBlank()) {
                ArtifactPanel.renderShowcase(
                    ctx = this,
                    box = box,
                    artifact = cur,
                    onOpenConcept = { cid -> openArtifactConcept(cur, cid) },
                    onOpenMenu = {
                        ArtifactPanel.showMenuSheet(
                            ctx = this,
                            artifact = cur,
                            htmlMode = artifactHtmlMode,
                            httpUrl = artifactHttpUrl,
                            onToggleHtmlMode = if (cur.hasHtml) { en ->
                                artifactHtmlMode = en
                                if (en && artifactCustomHtml == null) loadArtifactHtml(cur.id) else selectTab("artifacts")
                            } else null,
                            onOpenBrowser = { url ->
                                runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
                                    .onFailure { Toast.makeText(this, "No browser found", Toast.LENGTH_SHORT).show() }
                            },
                            onOpenDeps = { openArtifactDepsSheet(cur) },
                            onMakeYourOwn = { openMakeYourOwnArtifact(cur) },
                            onDelete = if (cur.source != "builtin") { { handleDeleteArtifact(cur) } } else null,
                        )
                    },
                )
            } else {
                val activeJob = if (activeArtifactJobId.isNotEmpty()) {
                    jobsList.find { it.id == activeArtifactJobId && it.artifactId == cur.id }
                } else {
                    null
                }
                ArtifactRunnerView.renderRunner(
                    ctx = this,
                    box = box,
                    artifact = cur,
                    selectedConceptId = selectedConceptId,
                    selectedPresetId = selectedPresetId,
                    presetDirty = artifactPresetDirty,
                    showAdvanced = artifactShowAdvanced,
                    showVerboseLogs = artifactShowVerboseLogs,
                    selectedActionId = selectedArtifactActionId,
                    paramsDraft = artifactParamsDraft,
                    batchInputs = artifactBatchInputs,
                    outputDir = artifactOutputDir,
                    renameTemplate = artifactRenameTemplate,
                    projects = projects,
                    htmlMode = artifactHtmlMode,
                    customHtml = artifactCustomHtml,
                    httpUrl = artifactHttpUrl,
                    errorText = artifactError,
                    activeJob = activeJob,
                    onOpenPanel = { setArtifactPanelOpen(true) },
                    onOpenMenu = {
                        val hasC = ArtifactPanel.concepts(cur).isNotEmpty()
                        ArtifactPanel.showMenuSheet(
                            ctx = this,
                            artifact = cur,
                            htmlMode = artifactHtmlMode,
                            httpUrl = artifactHttpUrl,
                            onOpenConcepts = if (hasC) { { setArtifactPanelOpen(true) } } else null,
                            onToggleHtmlMode = if (cur.hasHtml) { en ->
                                artifactHtmlMode = en
                                if (en && artifactCustomHtml == null) loadArtifactHtml(cur.id) else selectTab("artifacts")
                            } else null,
                            onOpenBrowser = { url ->
                                runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
                                    .onFailure { Toast.makeText(this, "No browser found", Toast.LENGTH_SHORT).show() }
                            },
                            onOpenDeps = { openArtifactDepsSheet(cur) },
                            onMakeYourOwn = { openMakeYourOwnArtifact(cur) },
                            onDelete = if (cur.source != "builtin") { { handleDeleteArtifact(cur) } } else null,
                        )
                    },
                    onSavePreset = { handleSaveArtifactPreset(cur) },
                    onToggleAdvanced = {
                        artifactShowAdvanced = !artifactShowAdvanced
                        selectTab("artifacts")
                    },
                    onToggleVerboseLogs = {
                        artifactShowVerboseLogs = !artifactShowVerboseLogs
                        selectTab("artifacts")
                    },
                    onFieldChanged = { fid ->
                        if (fid !in setOf("input", "output", "cwd", "url") && selectedPresetId.isNotBlank()) {
                            artifactPresetDirty = true
                        }
                    },
                    onSelectAction = { aid ->
                        selectedArtifactActionId = aid
                        artifactPreviewCmd = ""
                        artifactError = ""
                        selectTab("artifacts")
                    },
                    onPickFile = { fieldId ->
                        pendingWebViewPickId = ""
                        pendingArtifactFileField = fieldId
                        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                            addCategory(Intent.CATEGORY_OPENABLE)
                            type = "*/*"
                            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, fieldId == "input")
                        }
                        runCatching { @Suppress("DEPRECATION") startActivityForResult(intent, MainActivity.REQ_PICK_ARTIFACT_FILE) }
                    },
                    onWebViewPickFile = { reqId, accept, multi ->
                        pendingArtifactFileField = ""
                        pendingWebViewPickId = reqId
                        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                            addCategory(Intent.CATEGORY_OPENABLE)
                            type = accept.ifBlank { "*/*" }
                            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multi)
                        }
                        runCatching { @Suppress("DEPRECATION") startActivityForResult(intent, MainActivity.REQ_PICK_ARTIFACT_FILE) }
                    },
                    onWebViewRef = { wv -> activeArtifactWebView = wv },
                    onRemoveBatchInput = { idx ->
                        if (idx in artifactBatchInputs.indices) {
                            artifactBatchInputs.removeAt(idx)
                            if (artifactBatchInputs.isNotEmpty()) {
                                artifactParamsDraft.put("input", artifactBatchInputs.first())
                            } else {
                                artifactParamsDraft.put("input", "")
                            }
                            selectTab("artifacts")
                        }
                    },
                    onPickOutputFolder = {
                        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                        runCatching { @Suppress("DEPRECATION") startActivityForResult(intent, MainActivity.REQ_PICK_ARTIFACT_TREE) }
                    },
                        onOutputDirChanged = { v ->
                            artifactOutputDir = v
                            prefs().edit().putString(MainActivity.KEY_ARTIFACT_OUT_DIR, v).apply()
                        },
                    onRenameTemplateChanged = { v -> artifactRenameTemplate = v },
                    onRun = { aid, pObj -> handleRunArtifactJob(cur, aid, pObj) },
                    onCancelJob = { jid -> handleCancelJob(jid) },
                    formatsData = ytFormatsData.takeIf {
                        ytFormatsUrl.isNotBlank() && ytFormatsUrl == artifactParamsDraft.optString("url", "").trim()
                    },
                    formatsLoading = ytFormatsLoading,
                    formatsError = ytFormatsError,
                    onFetchFormats = { fetchArtifactFormats(cur) },
                    onSelectFormat = { sel, isAudio ->
                        artifactParamsDraft.put("format", sel)
                        val targetAction = if (isAudio) "download-audio" else "download"
                        val hasTarget = (cur.manifestJson.optJSONArray("actions") ?: org.json.JSONArray()).let { arr ->
                            (0 until arr.length()).any { arr.optJSONObject(it)?.optString("id") == targetAction }
                        }
                        if (hasTarget) selectedArtifactActionId = targetAction
                        if (selectedPresetId.isNotBlank()) artifactPresetDirty = true
                        artifactPreviewCmd = ""
                        artifactError = ""
                        selectTab("artifacts")
                    },
                )
            }
        }
        "voice" -> renderVoiceTab(box)
        "live" -> renderLiveSettingsTab(box)
        "agents" -> renderAgentsTab(box)
        "swarm" -> renderSwarmSettingsTab(box)
        "plugins" -> PluginsView.render(
            ctx = this,
            box = box,
            online = lastSnapshot.online,
            subTab = pluginsSubTab,
            skills = skillsList,
            searchQuery = skillsSearchQuery,
            searchResults = skillsSearchResults,
            searchBusy = skillsSearchBusy,
            searchError = skillsSearchError,
            installingSkillId = installingSkillId,
            onSubTab = { st -> pluginsSubTab = st; selectTab("plugins") },
            onToggleSkill = { s, en -> handleToggleSkill(s, en) },
            onDeleteSkill = { s -> handleDeleteSkill(s) },
            onSearch = { q -> handleSearchSkills(q) },
            onInstallRemote = { item -> handleInstallRemoteSkill(item) },
            onPickFile = { pickSkillFile() },
            onPickFolder = { pickSkillFolder() },
        )
        "device" -> renderDeviceTab(box)
        "setup" -> renderSetupTab(box)
    }
}

