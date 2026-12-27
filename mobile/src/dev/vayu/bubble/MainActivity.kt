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

internal data class ChatMessage(val fromUser: Boolean, val text: String, val meta: String = "")
internal data class AttachedFile(val name: String, val content: String, val sizeBytes: Long, val truncated: Boolean)
internal data class NavTabItem(val box: LinearLayout, val icon: NavIconView, val label: TextView)

class MainActivity : Activity() {
    companion object {
        const val PREFS = "vayu_bubble_prefs"
        const val KEY_ENDPOINT = "endpoint"
        const val KEY_TOKEN = "token"
        const val KEY_ARTIFACT_OUT_DIR = "artifact_output_dir"
        const val DEFAULT_ARTIFACT_OUT_DIR = "/storage/emulated/0/Download/Vayu"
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
        const val KEY_ACTIVE_PROJECT = "active_project_id"
        internal const val REQ_OVERLAY = 1001
        internal const val REQ_AUDIO = 1002
        internal const val REQ_NOTIF = 1004
        internal const val REQ_PICK_FILE = 1005
        internal const val REQ_PICK_SKILL_FILE = 1006
        internal const val REQ_PICK_SKILL_DIR = 1007
        internal const val REQ_PICK_ARTIFACT_FILE = 1008
        internal const val REQ_PICK_ARTIFACT_TREE = 1009
        internal const val MAX_ATTACH_BYTES = 16_000
        internal const val TRANSCRIPT_WAIT_MS = 3000L
        internal val AGENT_IDS = listOf("codex", "claude", "omp", "opencode", "agy")
        internal val GPU_MODES = listOf("auto", "remote", "vulkan", "opencl")
    }

    internal val io = Executors.newSingleThreadExecutor()
    internal val mainHandler = Handler(Looper.getMainLooper())
    internal val pendingVoiceParts = mutableListOf<String>()
    internal var pendingVoiceBubbleIdx: Int = -1
    internal var pendingVoiceFlush: Runnable? = null
    internal var pendingCountdownTick: Runnable? = null
    internal var pendingReopenListen: Runnable? = null
    internal var pendingCountdownSec: Int = 0
    internal var lastSpeechActivityMs: Long = 0L
    internal var duplexRetryMs: Long = 500L
    internal val messages = mutableListOf<ChatMessage>()
    internal var voiceEngine: VoiceEngine? = null
    internal var endpointInput: EditText? = null
    internal var tokenInput: EditText? = null
    internal var sarvamKeyInput: EditText? = null
    internal var voiceStatusText: TextView? = null
    internal var voiceTestInput: EditText? = null
    internal var voiceTestText: String = ""
    internal var composerInput: EditText? = null
    internal var attachChipRow: LinearLayout? = null
    internal var attachedFile: AttachedFile? = null
    internal var micDictating: Boolean = false
    internal var voiceLoopActive: Boolean = false
    internal var micBtn: FrameLayout? = null
    internal var micIcon: NavIconView? = null
    internal var primaryActionBtn: FrameLayout? = null
    internal var primaryActionIcon: NavIconView? = null
    internal var contentBox: LinearLayout? = null
    internal var contentScroll: ScrollView? = null
    internal var composerBar: LinearLayout? = null
    internal var voiceStrip: LinearLayout? = null
    internal var voiceWaveView: VoiceWaveView? = null
    internal var voiceStripLabel: TextView? = null
    internal var navBackdrop: LinearLayout? = null
    internal var mainNavBar: LinearLayout? = null
    internal var menuBtn: TextView? = null
    internal var newChatTopBtn: FrameLayout? = null
    internal var headerRightSpacer: View? = null
    internal var headerTitle: TextView? = null
    internal var chatSwarmToggle: LinearLayout? = null
    internal var chatModePill: TextView? = null
    internal var swarmModePill: TextView? = null
    internal var chatViewMode: String = "chat" // "chat" | "swarm"
    internal var swarmWorkers: List<SwarmWorker> = emptyList()
    internal var swarmCanvasView: SwarmConstellationView? = null
    internal var lastSwarmLinkSeq: Long = 0L
    internal var activeChatAgentOverride: String = ""
    internal var activeWorkerLabel: String = ""
    internal val swarmPollRunnable = object : Runnable {
        override fun run() {
            if (inSettings || activeTab != "chat" || chatViewMode != "swarm") return
            pollSwarmOnce()
            mainHandler.postDelayed(this, 1500L)
        }
    }
    internal var drawerView: LinearLayout? = null
    internal var drawerScrim: View? = null
    internal var drawerListBox: LinearLayout? = null
    internal var drawerSearchInput: EditText? = null
    internal var drawerWidthPx: Int = 0
    internal var drawerOpen: Boolean = false
    internal var inSettings: Boolean = false
    internal var drawerQuery: String = ""
    internal var sessions: List<SessionItem> = emptyList()
    internal var projects: List<ProjectItem> = emptyList()
    internal var activeSessionId: String = ""
    internal var activeProjectId: String = ""
    internal var activeProjectName: String = ""
    internal var sessionsNotice: String = ""
    internal var skillsList: List<SkillItem> = emptyList()
    internal var pluginsSubTab: String = "installed"
    internal var skillsSearchQuery: String = ""
    internal var skillsSearchResults: List<SkillsShResult> = emptyList()
    internal var skillsSearchBusy: Boolean = false
    internal var skillsSearchError: String = ""
    internal var installingSkillId: String = ""
    internal var selectedAgentTab: String = "codex"
    internal var agentConfigs: JSONObject = JSONObject()
    internal var agentDrafts: MutableMap<String, JSONObject> = mutableMapOf()
    internal var agentConfigSaving: Boolean = false
    internal var agentConfigNote: String = ""
    internal var agentConfigNoteColor: Int = UiPalette.muted
    internal var swarmConfig: JSONObject = JSONObject()
    internal var swarmConfigDraft: JSONObject? = null
    internal var swarmConfigSaving: Boolean = false
    internal var swarmConfigNote: String = ""
    internal var swarmConfigNoteColor: Int = UiPalette.muted
    internal var liveRunning: Boolean = false
    internal var liveFeatureWs: Boolean = false
    internal var liveConfig: JSONObject = JSONObject().put("coordinate_grid", true).put("duplex_mode", "half_duplex")
    internal var liveKeys: JSONObject = JSONObject()
    internal var liveConfigDraft: JSONObject? = null
    internal var liveConfigSaving: Boolean = false
    internal var liveConfigNote: String = ""
    internal var liveConfigNoteColor: Int = UiPalette.muted
    internal var artifactsList: List<ArtifactItem> = emptyList()
    internal var jobsList: List<JobItem> = emptyList()
    internal var selectedArtifact: ArtifactItem? = null
    internal var selectedArtifactActionId: String = ""
    internal var artifactParamsDraft: JSONObject = JSONObject()
    internal var artifactHtmlMode: Boolean = false
    internal var artifactCustomHtml: String? = null
    internal var artifactHttpUrl: String = ""
    internal var artifactPreviewCmd: String = ""
    internal var artifactError: String = ""
    internal var activeArtifactJobId: String = ""
    internal var pendingArtifactFileField: String = ""
    internal var pendingWebViewPickId: String = ""
    internal var activeArtifactWebView: android.webkit.WebView? = null
    internal var headerNormalRow: LinearLayout? = null
    internal var headerSearchRow: LinearLayout? = null
    internal var headerSearchInput: EditText? = null
    internal var searchTopBtn: FrameLayout? = null
    internal var artifactsMoreBtn: FrameLayout? = null
    internal var searchMode: Boolean = false
    internal var searchQuery: String = ""
    internal var artifactsGridMode: Boolean = false
    internal var artifactsCategoryFilter: String = "all"
    internal var artifactPanelOpen: Boolean = false
    internal var artifactPanelView: LinearLayout? = null
    internal var artifactPanelScrim: View? = null
    internal var artifactPanelBox: LinearLayout? = null
    internal var selectedConceptId: String = ""
    internal var selectedPresetId: String = ""
    internal var artifactPresetDirty: Boolean = false
    internal var artifactShowAdvanced: Boolean = false
    internal var artifactShowVerboseLogs: Boolean = false
    internal var artifactBatchInputs: MutableList<String> = mutableListOf()
    internal var artifactOutputDir: String = DEFAULT_ARTIFACT_OUT_DIR
    internal var artifactRenameTemplate: String = "{stem}_{preset}.{ext}"
    internal var artifactActionBar: LinearLayout? = null
    internal var ytFormatsData: JSONObject? = null
    internal var ytFormatsUrl: String = ""
    internal var ytFormatsLoading: Boolean = false
    internal var ytFormatsError: String = ""
    internal val jobPollRunnable = object : Runnable {
        override fun run() {
            if (activeTab != "artifacts" || inSettings) return
            pollArtifactJobsOnce()
            if (jobsList.any { it.status == "running" } || activeArtifactJobId.isNotEmpty()) {
                mainHandler.postDelayed(this, 650L)
            }
        }
    }
    internal val mainTabButtons: MutableMap<String, NavTabItem> = mutableMapOf()
    internal var activeTab: String = "chat"
    internal var setupModelFilter: String = "all"
    internal var setupStep: String = "runtimes" // "runtimes" | "models"
    internal val installingIds: MutableSet<String> = mutableSetOf()
    internal var lastSnapshot: DaemonSnapshot = DaemonSnapshot.offline()

    internal val probeReceiver = object : android.content.BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.hasExtra("daemon_started") == true) {
                val ok = intent.getBooleanExtra("daemon_started", false)
                val err = intent.getStringExtra("daemon_err").orEmpty()
                if (ok) {
                    refreshDaemonStatus()
                    mainHandler.postDelayed({ refreshDaemonStatus() }, 700L)
                } else if (err.isNotBlank() && activeTab == "chat") {
                    messages.add(ChatMessage(fromUser = false, text = "Daemon failed to start:\n$err", meta = "TERMUX"))
                    renderRefresh()
                }
                return
            }
            intent?.getStringExtra("finished_install_id")?.let { installingIds.remove(it) }
            if (activeTab in setOf("voice", "device", "agents", "setup")) {
                selectTab(activeTab)
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        artifactOutputDir = prefs().getString(KEY_ARTIFACT_OUT_DIR, DEFAULT_ARTIFACT_OUT_DIR)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }
            ?: DEFAULT_ARTIFACT_OUT_DIR
        CatalogStore.loadCached(this)
        voiceEngine = VoiceEngine(this)
        LocalBridgeServer.ensureStarted(this)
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
        handleIncomingShare(intent)
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingShare(intent)
    }

    override fun onResume() {
        super.onResume()
        refreshDaemonStatus()
        if (activeTab == "device") selectTab("device")
        if (!inSettings && activeTab == "chat" && chatViewMode == "swarm") startSwarmPolling()
        val lastProbe = prefs().getLong(TermuxProbeReceiver.KEY_LAST_PROBE_MS, 0L)
        if (System.currentTimeMillis() - lastProbe > 15_000L) {
            TermuxBridge.probeEnvironment(this)
        }
    }

    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        when {
            artifactPanelOpen -> setArtifactPanelOpen(false)
            searchMode -> setSearchMode(false)
            drawerOpen -> setDrawerOpen(false)
            !inSettings && activeTab == "artifacts" && selectedArtifact != null && selectedConceptId.isNotBlank() -> {
                selectedConceptId = ""
                selectedPresetId = ""
                activeArtifactJobId = ""
                artifactShowVerboseLogs = false
                artifactPresetDirty = false
                artifactPreviewCmd = ""
                artifactError = ""
                artifactHtmlMode = false
                selectTab("artifacts")
            }
            !inSettings && activeTab == "artifacts" && selectedArtifact != null -> {
                selectedArtifact = null
                activeArtifactJobId = ""
                artifactShowVerboseLogs = false
                artifactCustomHtml = null
                artifactPreviewCmd = ""
                artifactError = ""
                refreshArtifactsAndJobs()
                selectTab("artifacts")
            }
            inSettings && activeTab != "settings" -> selectTab("settings")
            inSettings -> exitSettings()
            activeTab != "chat" -> selectTab("chat")
            else -> super.onBackPressed()
        }
    }

    override fun onPause() {
        stopSwarmPolling()
        mainHandler.removeCallbacks(jobPollRunnable)
        super.onPause()
    }

    override fun onDestroy() {
        stopSwarmPolling()
        runCatching { unregisterReceiver(probeReceiver) }
        cancelPendingVoiceFlush(clearParts = true)
        voiceEngine?.shutdown()
        voiceEngine = null
        io.shutdownNow()
        super.onDestroy()
    }

    internal fun syncCatalogAndProbe(forceCatalog: Boolean) {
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

    internal fun getInstalledModels(): Set<String> =
        prefs().getStringSet(TermuxProbeReceiver.KEY_INSTALLED_MODELS, emptySet())?.toSet() ?: emptySet()

    internal fun getOllamaTags(): Set<String> =
        prefs().getStringSet(TermuxProbeReceiver.KEY_OLLAMA_TAGS, emptySet())?.toSet() ?: emptySet()

    internal fun canDrawOverlays(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Settings.canDrawOverlays(this)

    internal fun prefs() = getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    internal fun getInstalledIds(): MutableSet<String> =
        (prefs().getStringSet(KEY_SETUP_INSTALLED, emptySet()) ?: emptySet()).toMutableSet()

    internal fun buildNavBar(
        items: List<Pair<String, String>>,
        targetMap: MutableMap<String, NavTabItem>,
    ): LinearLayout {
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(8), dp(8), dp(8), dp(10))
        }
        items.forEach { (key, title) ->
            val icon = NavIconView(this, key, sizeDp = 22, color = UiPalette.muted)
            val label = makeLabel(title, 12f, UiPalette.muted, bold = false).apply {
                gravity = Gravity.CENTER
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
            }
            val btn = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER
                minimumHeight = dp(56)
                setPadding(dp(10), dp(8), dp(10), dp(8))
                isClickable = true
                isFocusable = true
                addView(icon)
                addView(View(this@MainActivity).apply { layoutParams = LinearLayout.LayoutParams(1, dp(3)) })
                addView(label)
                setOnClickListener { selectTab(key) }
            }
            targetMap[key] = NavTabItem(btn, icon, label)
            bar.addView(
                btn,
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
                    marginStart = dp(2)
                    marginEnd = dp(2)
                },
            )
        }
        return bar
    }

    internal fun makeIconCircleBtn(iconKind: String, sizeDp: Int, fill: Int, iconColor: Int, stroke: Int = Color.TRANSPARENT, onClick: () -> Unit): FrameLayout =
        FrameLayout(this).apply {
            background = roundedBg(fill, dp(999).toFloat(), stroke, if (stroke != Color.TRANSPARENT) dp(1) else 0)
            layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
            isClickable = true
            isFocusable = true
            addView(
                NavIconView(this@MainActivity, iconKind, sizeDp = 19, color = iconColor),
                FrameLayout.LayoutParams(dp(19), dp(19), Gravity.CENTER),
            )
            setOnClickListener { onClick() }
        }

    internal fun hideKeyboard(target: View?) {
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager ?: return
        target?.windowToken?.let { imm.hideSoftInputFromWindow(it, 0) }
    }

    internal fun setDrawerOpen(open: Boolean, focusSearch: Boolean = false) {
        drawerOpen = open
        val dv = drawerView ?: return
        val scrim = drawerScrim ?: return
        if (open) {
            hideKeyboard(composerInput)
            dv.visibility = View.VISIBLE
            scrim.visibility = View.VISIBLE
            dv.animate().translationX(0f).setDuration(200L).withEndAction {
                if (focusSearch) {
                    drawerSearchInput?.requestFocus()
                    val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
                    imm?.showSoftInput(drawerSearchInput, InputMethodManager.SHOW_IMPLICIT)
                }
            }.start()
            scrim.animate().alpha(1f).setDuration(200L).start()
            refreshDrawerList()
            refreshSessionsAndProjects()
        } else {
            hideKeyboard(drawerSearchInput)
            dv.animate().translationX(-drawerWidthPx.toFloat()).setDuration(180L)
                .withEndAction { dv.visibility = View.GONE }.start()
            scrim.animate().alpha(0f).setDuration(180L)
                .withEndAction { scrim.visibility = View.GONE }.start()
        }
    }

    internal fun openSettings() {
        stopSwarmPolling()
        setDrawerOpen(false)
        inSettings = true
        menuBtn?.text = "←"
        newChatTopBtn?.visibility = View.GONE
        headerRightSpacer?.visibility = View.VISIBLE
        navBackdrop?.visibility = View.GONE
        selectTab("settings")
    }

    internal fun exitSettings() {
        inSettings = false
        menuBtn?.text = "≡"
        newChatTopBtn?.visibility = View.VISIBLE
        headerRightSpacer?.visibility = View.GONE
        navBackdrop?.visibility = View.VISIBLE
        selectTab("chat")
    }

    internal fun updateHeaderTitle() {
        val showToggle = !inSettings && activeTab == "chat"
        chatSwarmToggle?.visibility = if (showToggle) View.VISIBLE else View.GONE
        headerTitle?.visibility = if (showToggle) View.GONE else View.VISIBLE
        if (showToggle) {
            updateChatSwarmToggleUi()
        }
        headerTitle?.text = when {
            inSettings && activeTab == "settings" -> "Settings"
            inSettings && activeTab == "voice" -> "Voice"
            inSettings && activeTab == "live" -> "Live Providers"
            inSettings && activeTab == "agents" -> "Agents"
            inSettings && activeTab == "swarm" -> "Swarm"
            inSettings && activeTab == "plugins" -> "Plugins"
            inSettings && activeTab == "device" -> "Device & Daemon"
            inSettings && activeTab == "setup" -> "Setup & Models"
            activeTab == "chat" && activeProjectName.isNotBlank() -> activeProjectName
            else -> ""
        }
    }

    @Deprecated("Uses legacy Activity result API without AndroidX")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (resultCode != RESULT_OK) return
        if (requestCode == REQ_PICK_ARTIFACT_FILE) {
            val uris = mutableListOf<Uri>()
            data?.clipData?.let { cd ->
                for (i in 0 until cd.itemCount) cd.getItemAt(i)?.uri?.let(uris::add)
            }
            if (uris.isEmpty()) data?.data?.let(uris::add)
            handleArtifactPickedUris(uris)
            return
        }
        val uri = data?.data ?: return
        when (requestCode) {
            REQ_PICK_SKILL_FILE -> { importSkillFromUri(uri); return }
            REQ_PICK_ARTIFACT_TREE -> { handleArtifactPickedTree(uri); return }
            REQ_PICK_SKILL_DIR -> { importSkillFromFolder(uri); return }
            REQ_PICK_FILE -> {}
            else -> return
        }
        io.execute {
            var name = uri.lastPathSegment?.substringAfterLast('/') ?: "file"
            var size = 0L
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst()) {
                    c.getString(0)?.takeIf { it.isNotBlank() }?.let { name = it }
                    if (!c.isNull(1)) size = c.getLong(1)
                }
            }
            val mime = contentResolver.getType(uri).orEmpty()
            if (!isReadableTextFile(name, mime)) {
                runOnUiThread {
                    Toast.makeText(this, "Only text files up to 16 KB can be sent inline", Toast.LENGTH_SHORT).show()
                }
                return@execute
            }
            val res = runCatching {
                contentResolver.openInputStream(uri)?.use { stream ->
                    val buf = ByteArray(MAX_ATTACH_BYTES + 1)
                    var total = 0
                    while (total < buf.size) {
                        val n = stream.read(buf, total, buf.size - total)
                        if (n <= 0) break
                        total += n
                    }
                    val truncated = total > MAX_ATTACH_BYTES
                    val bytes = buf.copyOf(total.coerceAtMost(MAX_ATTACH_BYTES))
                    AttachedFile(name, String(bytes, Charsets.UTF_8), if (size > 0) size else bytes.size.toLong(), truncated)
                }
            }.getOrNull()
            runOnUiThread {
                if (res == null) {
                    Toast.makeText(this, "Could not read $name", Toast.LENGTH_SHORT).show()
                } else {
                    attachedFile = res
                    renderAttachChip()
                }
            }
        }
    }

    internal fun renderRefresh() {
        val box = contentBox ?: return
        if (activeTab == "chat") {
            box.removeAllViews()
            renderChatTab(box)
        }
    }

    internal fun savePrefs(): Pair<String, String> {
        val p = prefs()
        val endpoint = endpointInput?.text?.toString()?.trim()?.ifBlank { DaemonClient.DEFAULT_ENDPOINT }
            ?: p.getString(KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT
        val token = tokenInput?.text?.toString()?.trim() ?: p.getString(KEY_TOKEN, "") ?: ""
        p.edit().putString(KEY_ENDPOINT, endpoint).putString(KEY_TOKEN, token).apply()
        return endpoint to token
    }

    internal fun onStartBubble() {
        val (endpoint, token) = savePrefs()
        if (!canDrawOverlays()) {
            @Suppress("DEPRECATION")
            startActivityForResult(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")), REQ_OVERLAY)
            return
        }
        startBubbleService(endpoint, token)
        finish()
    }

    internal fun startBubbleService(endpoint: String, token: String) {
        val svc = Intent(this, BubbleService::class.java).apply {
            putExtra(BubbleService.EXTRA_ENDPOINT, endpoint)
            putExtra(BubbleService.EXTRA_TOKEN, token)
            putExtra(BubbleService.EXTRA_RUNTIME, prefs().getString(KEY_RUNTIME, "codex") ?: "codex")
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) startForegroundService(svc) else startService(svc)
    }

    internal fun refreshDaemonStatus() {
        val (endpoint, token) = savePrefs()
        val needHistory = messages.isEmpty()
        io.execute {
            val snap = DaemonClient.send(endpoint, "state", token, "app-state")
            val active = if (snap.online && needHistory) DaemonClient.fetchActiveSession(endpoint, token) else null
            val sList = if (snap.online) DaemonClient.listSessions(endpoint, token) else emptyList()
            val pList = if (snap.online) DaemonClient.listProjects(endpoint, token) else emptyList()
            val liveSnap = if (snap.online) DaemonClient.fetchLiveConfig(endpoint, token) else null
            runOnUiThread {
                applySnapshot(snap)
                if (snap.online) {
                    sessions = sList
                    projects = pList
                    if (liveSnap != null) {
                        liveRunning = liveSnap.running
                        liveFeatureWs = liveSnap.featureLiveWs
                        liveConfig = liveSnap.config
                        liveKeys = liveSnap.keys
                        if (activeTab != "live") liveConfigDraft = JSONObject(liveSnap.config.toString())
                        updateComposerActions()
                    }
                }
                if (active != null && messages.isEmpty()) {
                    activeSessionId = active.id
                    if (active.projectId.isNotBlank()) {
                        activeProjectId = active.projectId
                        activeProjectName = pList.find { it.id == active.projectId }?.name.orEmpty()
                    }
                    if (active.history.isNotEmpty()) {
                        active.history.forEach { (u, a) ->
                            if (u.isNotEmpty()) messages.add(ChatMessage(fromUser = true, text = u))
                            if (a.isNotEmpty()) messages.add(ChatMessage(fromUser = false, text = a))
                        }
                        renderRefresh()
                    }
                }
                updateHeaderTitle()
                refreshDrawerList()
            }
        }
    }

    internal fun connectDaemonInTermux() {
        val (endpoint, _) = savePrefs()
        val port = DaemonClient.parseHostPort(endpoint)?.second ?: 7878
        if (TermuxBridge.startDaemon(this, port)) {
            mainHandler.postDelayed({ refreshDaemonStatus() }, 1400L)
            mainHandler.postDelayed({ refreshDaemonStatus() }, 3000L)
        }
    }

    internal fun applySnapshot(snap: DaemonSnapshot) {
        val wasOnline = lastSnapshot.online
        lastSnapshot = snap
        if (snap.online && snap.workers.isNotEmpty() && snap.workers != swarmWorkers) {
            swarmWorkers = snap.workers
            if (!inSettings && activeTab == "chat") updateChatSwarmToggleUi()
        }
        if (!snap.online) voiceLoopActive = false
        updateComposerActions()
        if (wasOnline != snap.online && activeTab == "chat" && messages.isEmpty()) {
            renderRefresh()
        } else if (wasOnline != snap.online && activeTab in setOf("settings", "device")) {
            selectTab(activeTab)
        }
    }
}
