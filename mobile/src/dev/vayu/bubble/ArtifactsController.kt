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

/** Artifact concept drawer, presets, live format fetch, preview/run, and pickers. */
internal fun MainActivity.setArtifactPanelOpen(open: Boolean) {
    artifactPanelOpen = open
    val pv = artifactPanelView ?: return
    val scrim = artifactPanelScrim ?: return
    val art = selectedArtifact
    if (open && art != null) {
        hideKeyboard(composerInput)
        refreshArtifactPanelContent(art)
        pv.visibility = View.VISIBLE
        scrim.visibility = View.VISIBLE
        pv.animate().translationX(0f).setDuration(200L).start()
        scrim.animate().alpha(1f).setDuration(200L).start()
    } else {
        pv.animate().translationX(drawerWidthPx.toFloat()).setDuration(180L)
            .withEndAction { pv.visibility = View.GONE }.start()
        scrim.animate().alpha(0f).setDuration(180L)
            .withEndAction { scrim.visibility = View.GONE }.start()
    }
}

internal fun MainActivity.refreshArtifactPanelContent(art: ArtifactItem) {
    val box = artifactPanelBox ?: return
    ArtifactPanel.renderContent(
        ctx = this,
        box = box,
        artifact = art,
        selectedConceptId = selectedConceptId,
        selectedPresetId = selectedPresetId,
        presetDirty = artifactPresetDirty,
        onSelectConcept = { cid ->
            selectedConceptId = cid
            val concept = ArtifactPanel.activeConcept(art, cid)
            val firstAction = ArtifactPanel.scopedActions(art, concept).firstOrNull()?.optString("id").orEmpty()
            if (firstAction.isNotBlank()) selectedArtifactActionId = firstAction
            val firstPreset = ArtifactPanel.allPresetsFor(art, concept).firstOrNull()?.first
            if (firstPreset != null) {
                artifactParamsDraft = ArtifactPanel.buildPresetDraft(art, concept, firstPreset, artifactParamsDraft)
                selectedPresetId = firstPreset.optString("id")
                val pAct = firstPreset.optString("action")
                if (pAct.isNotBlank()) selectedArtifactActionId = pAct
            } else {
                selectedPresetId = ""
            }
            activeArtifactJobId = ""
            artifactShowVerboseLogs = false
            artifactPresetDirty = false
            artifactPreviewCmd = ""
            artifactError = ""
            refreshArtifactPanelContent(art)
            selectTab("artifacts")
        },
        onLoadPreset = { concept, preset ->
            selectedConceptId = concept.optString("id")
            artifactParamsDraft = ArtifactPanel.buildPresetDraft(art, concept, preset, artifactParamsDraft)
            selectedPresetId = preset.optString("id")
            activeArtifactJobId = ""
            artifactShowVerboseLogs = false
            artifactPresetDirty = false
            val pAct = preset.optString("action")
            if (pAct.isNotBlank()) selectedArtifactActionId = pAct
            artifactPreviewCmd = ""
            artifactError = ""
            setArtifactPanelOpen(false)
            selectTab("artifacts")
        },
        onDeleteSavedPreset = { cid, pid ->
            handleDeleteSavedPreset(art, cid, pid)
        },
        onMakeYourOwn = {
            setArtifactPanelOpen(false)
            openMakeYourOwnArtifact(art)
        },
    )
}


internal fun MainActivity.openArtifactDepsSheet(art: ArtifactItem) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val live = ArtifactClient.fetchArtifactDeps(endpoint, token, art.id)
        runOnUiThread {
            val status = live?.first ?: art.binStatus
            val versions = live?.second ?: emptyMap()
            ArtifactsView.showDependenciesSheet(this, art, status, versions) { bin ->
                handleInstallArtifactDep(art, bin)
            }
        }
    }
}

internal fun MainActivity.handleInstallArtifactDep(art: ArtifactItem, bin: String?) {
    val (endpoint, token) = savePrefs()
    artifactError = ""
    io.execute {
        val (job, err) = ArtifactClient.installArtifactDep(endpoint, token, art.id, bin)
        runOnUiThread {
            if (job == null) {
                artifactError = err.ifBlank { "Failed to start install" }
            } else {
                activeArtifactJobId = job.id
                artifactShowVerboseLogs = false
                jobsList = listOf(job) + jobsList.filter { it.id != job.id }
                mainHandler.removeCallbacks(jobPollRunnable)
                mainHandler.postDelayed(jobPollRunnable, 500L)
            }
            if (activeTab == "artifacts") selectTab("artifacts")
        }
    }
}

internal fun MainActivity.openMakeYourOwnArtifact(source: ArtifactItem?) {
    val schema = buildString {
        appendLine("# Vayu Artifact Bundle Context")
        appendLine("Output a valid `artifact.json` manifest (and optional single-file `ui.html` using `window.vayu.invoke(actionId, params)`).")
        appendLine("Rules:")
        appendLine("- Parameterized `argv[]` ONLY (never `/bin/sh -c`). Placeholders like `{input}`, `{output}`, `{crf}`, `{cwd}` expand safely per argv element.")
        appendLine("- Declare every binary in `requires.bins`, optional stated versions in `requires.versions`, and verified install scripts INSIDE `requires.install_cmd` and per-binary `requires.install_cmds` (the daemon executes only what the artifact declares via `install_artifact_dep`; there are no app-side fallback commands).")
        appendLine("- Supported `fields[].kind`: `file`, `folder`, `project`, `text`, `number` (with `min`/`max`), `select` (with `options`), `toggle`, `extra_flags` (quote-aware argv tokenizer, zero shell).")
        appendLine("- Optional `fields[].flag` (e.g. `\"-crf\"`, `\"-an\"`) + `fields[].group` (`\"core\"` | `\"advanced\"`) splice into `\"{flags}\"` in `action.args`.")
        appendLine("- Optional `concepts[]`: `{id, label, description, actions[], fields[], presets: [{id, label, description, action, values: {...}}]}` populate the right-side slide-out panel.")
        appendLine("- Supported `actions[].progress`: `ffmpeg`, `yt-dlp`, `lines`, `json` (untruncated single-line JSON up to 256 KB).")
        appendLine("- Optional `ui.html` runs in a sandboxed WebView (`https://vayu.local/`, strict CSP, typed JS bridge only).")
        appendLine("- To install directly in Vayu daemon, user can paste into Artifacts -> Import or call RPC `install_artifact` with `{\"manifest\": ..., \"html\": ...}`.")
        if (source != null) {
            appendLine()
            appendLine("## Current artifact to modify (`${source.id}`)")
            appendLine("```json")
            appendLine(source.manifestJson.toString(2))
            appendLine("```")
        }
    }
    val bytes = schema.toByteArray(Charsets.UTF_8)
    val fileName = if (source != null) "vayu-artifact-${source.id}.md" else "vayu-artifact-schema.md"
    attachedFile = AttachedFile(name = fileName, content = schema, sizeBytes = bytes.size.toLong(), truncated = false)
    chatViewMode = "chat"
    selectedArtifact = null
    if (searchMode) setSearchMode(false, rerender = false)
    if (inSettings) exitSettings() else selectTab("chat")
    renderAttachChip()
    val starter = if (source != null) "Modify ${source.name} to " else "Create a Vayu artifact that "
    composerInput?.setText(starter)
    composerInput?.setSelection(starter.length)
    composerInput?.requestFocus()
    val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
    imm?.showSoftInput(composerInput, InputMethodManager.SHOW_IMPLICIT)
}

internal fun MainActivity.refreshArtifactsAndJobs() {
    val (endpoint, token) = savePrefs()
    io.execute {
        val arts = ArtifactClient.listArtifacts(endpoint, token)
        val jobs = ArtifactClient.listJobs(endpoint, token)
        runOnUiThread {
            artifactsList = arts
            jobsList = jobs
            selectedArtifact?.let { cur ->
                arts.find { it.id == cur.id }?.let { selectedArtifact = it }
            }
            if (activeTab == "artifacts" && !inSettings) selectTab("artifacts")
            if (jobs.any { it.status == "running" } && activeTab == "artifacts" && !inSettings) {
                mainHandler.removeCallbacks(jobPollRunnable)
                mainHandler.postDelayed(jobPollRunnable, 650L)
            }
        }
    }
}

internal fun MainActivity.openArtifactRunner(art: ArtifactItem) {
    selectedArtifact = art
    setArtifactPanelOpen(false)
    artifactShowAdvanced = false
    artifactShowVerboseLogs = false
    activeArtifactJobId = ""
    artifactBatchInputs.clear()
    selectedConceptId = ""
    selectedPresetId = ""
    artifactPresetDirty = false
    artifactParamsDraft = JSONObject()
    artifactPreviewCmd = ""
    artifactError = ""
    artifactCustomHtml = null
    artifactHttpUrl = ""
    ytFormatsData = null
    ytFormatsUrl = ""
    ytFormatsLoading = false
    ytFormatsError = ""
    artifactHtmlMode = art.hasHtml && ArtifactPanel.concepts(art).isEmpty()
    if (ArtifactPanel.concepts(art).isEmpty()) {
        val actions = art.manifestJson.optJSONArray("actions")
        selectedArtifactActionId = actions?.optJSONObject(0)?.optString("id").orEmpty()
    }
    if (art.hasHtml) loadArtifactHtml(art.id)
    selectTab("artifacts")
}

internal fun MainActivity.openArtifactConcept(art: ArtifactItem, conceptId: String) {
    val concept = ArtifactPanel.activeConcept(art, conceptId) ?: return
    selectedConceptId = conceptId
    artifactShowAdvanced = false
    artifactShowVerboseLogs = false
    activeArtifactJobId = ""
    val firstAction = ArtifactPanel.scopedActions(art, concept).firstOrNull()?.optString("id").orEmpty()
    selectedArtifactActionId = firstAction
    val firstPreset = ArtifactPanel.allPresetsFor(art, concept).firstOrNull()?.first
    if (firstPreset != null) {
        artifactParamsDraft = ArtifactPanel.buildPresetDraft(art, concept, firstPreset, artifactParamsDraft)
        selectedPresetId = firstPreset.optString("id")
        val pAct = firstPreset.optString("action")
        if (pAct.isNotBlank()) selectedArtifactActionId = pAct
    } else {
        selectedPresetId = ""
    }
    artifactPresetDirty = false
    artifactPreviewCmd = ""
    artifactError = ""
    selectTab("artifacts")
}

internal fun MainActivity.fetchArtifactFormats(art: ArtifactItem) {
    val url = artifactParamsDraft.optString("url", "").trim()
    if (url.isBlank()) {
        ytFormatsError = "Enter a media URL first."
        selectTab("artifacts")
        return
    }
    ytFormatsLoading = true
    ytFormatsError = ""
    selectTab("artifacts")
    val (endpoint, token) = savePrefs()
    io.execute {
        val (job, err) = ArtifactClient.runArtifactJob(endpoint, token, art.id, "list-formats", JSONObject().put("url", url))
        if (job == null) {
            runOnUiThread {
                ytFormatsLoading = false
                ytFormatsError = err.ifBlank { "Failed to fetch formats." }
                selectTab("artifacts")
            }
            return@execute
        }
        var finalJob: JobItem? = job
        val deadline = System.currentTimeMillis() + 30_000L
        while (finalJob?.status == "running" && System.currentTimeMillis() < deadline) {
            runCatching { Thread.sleep(220L) }
            finalJob = ArtifactClient.getJob(endpoint, token, job.id) ?: finalJob
        }
        val parsed = if (finalJob?.status == "done") {
            val raw = finalJob.logs.joinToString("\n").trim()
            runCatching { JSONObject(raw) }.getOrNull()
                ?: Regex("\\{[\\s\\S]*\\}").find(raw)?.value?.let { runCatching { JSONObject(it) }.getOrNull() }
        } else {
            null
        }
        runOnUiThread {
            ytFormatsLoading = false
            if (parsed != null) {
                ytFormatsData = parsed
                ytFormatsUrl = url
                val jsRt = parsed.optString("js_runtime")
                if (jsRt.isNotBlank() && artifactParamsDraft.optString("js_runtime", "").isBlank()) {
                    artifactParamsDraft.put("js_runtime", jsRt)
                }
                ytFormatsError = ""
            } else {
                ytFormatsError = finalJob?.logs?.lastOrNull()
                    ?: finalJob?.statusLine
                    ?: "Format probe failed."
            }
            selectTab("artifacts")
        }
    }
}

internal fun MainActivity.handleSaveArtifactPreset(art: ArtifactItem) {
    val concept = ArtifactPanel.activeConcept(art, selectedConceptId) ?: return
    val cid = concept.optString("id")
    val curPreset = ArtifactPanel.allPresetsFor(art, concept)
        .firstOrNull { it.first.optString("id") == selectedPresetId }?.first
    val defName = curPreset?.optString("label")?.let { "$it (custom)" } ?: "${concept.optString("label")} Preset"
    val defDesc = curPreset?.optString("description").orEmpty()
    ArtifactsView.showSavePresetSheet(this, defName, defDesc) { name, desc ->
        val vals = JSONObject()
        ArtifactPanel.scopedFields(art, concept).forEach { f ->
            val fid = f.optString("id")
            if (fid in setOf("input", "output", "cwd", "url")) return@forEach
            val v = artifactParamsDraft.optString(fid, "").trim()
            if (v.isNotEmpty()) vals.put(fid, v)
        }
        val (endpoint, token) = savePrefs()
        io.execute {
            val (list, err) = ArtifactClient.saveArtifactPreset(endpoint, token, art.id, cid, name, desc, selectedArtifactActionId, vals)
            runOnUiThread {
                if (list == null) {
                    Toast.makeText(this, err.ifBlank { "Save failed" }, Toast.LENGTH_SHORT).show()
                } else {
                    val updated = art.copy(savedPresets = list)
                    selectedArtifact = updated
                    artifactsList = artifactsList.map { if (it.id == updated.id) updated else it }
                    val savedOne = list.lastOrNull { it.optString("concept_id") == cid && it.optString("label") == name }
                    if (savedOne != null) selectedPresetId = savedOne.optString("id")
                    artifactPresetDirty = false
                    Toast.makeText(this, "Saved preset: $name", Toast.LENGTH_SHORT).show()
                    selectTab("artifacts")
                }
            }
        }
    }
}

internal fun MainActivity.handleDeleteSavedPreset(art: ArtifactItem, conceptId: String, presetId: String) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val ok = ArtifactClient.deleteArtifactPreset(endpoint, token, art.id, conceptId, presetId)
        runOnUiThread {
            if (ok) {
                val updated = art.copy(savedPresets = art.savedPresets.filterNot {
                    it.optString("concept_id") == conceptId && it.optString("id") == presetId
                })
                selectedArtifact = updated
                artifactsList = artifactsList.map { if (it.id == updated.id) updated else it }
                if (selectedPresetId == presetId) selectedPresetId = ""
                refreshArtifactPanelContent(updated)
                Toast.makeText(this, "Preset deleted", Toast.LENGTH_SHORT).show()
            }
        }
    }
}

internal fun MainActivity.handleAutomateArtifact(art: ArtifactItem) {
    val (endpoint, token) = savePrefs()
    val concept = ArtifactPanel.activeConcept(art, selectedConceptId)
    val aid = selectedArtifactActionId
    val pObj = JSONObject(artifactParamsDraft.toString())
    val inputsCopy = artifactBatchInputs.toList()
    io.execute {
        val (preview, _) = ArtifactClient.previewArtifactJob(
            endpoint, token, art.id, aid, pObj, selectedConceptId,
            inputsCopy, artifactOutputDir, artifactRenameTemplate, selectedPresetId,
        )
        val bundle = buildString {
            appendLine("# Automate Vayu Artifact: ${art.name}")
            if (concept != null) appendLine("Concept: ${concept.optString("label")} (`${concept.optString("id")}`)")
            if (selectedPresetId.isNotBlank()) appendLine("Preset: `$selectedPresetId`${if (artifactPresetDirty) " (edited)" else ""}")
            appendLine("Action: `$aid`")
            if (inputsCopy.isNotEmpty()) appendLine("Batch inputs (${inputsCopy.size}):\n${inputsCopy.joinToString("\n") { "- $it" }}")
            if (artifactOutputDir.isNotBlank()) appendLine("Output folder: `$artifactOutputDir`")
            if (artifactRenameTemplate.isNotBlank()) appendLine("Rename template: `$artifactRenameTemplate`")
            appendLine()
            appendLine("## Exact command")
            appendLine("```sh")
            appendLine(preview.ifBlank { "(configure required fields first)" })
            appendLine("```")
            appendLine()
            appendLine("## Selected options")
            appendLine("```json")
            appendLine(pObj.toString(2))
            appendLine("```")
        }
        runOnUiThread {
            val bytes = bundle.toByteArray(Charsets.UTF_8)
            attachedFile = AttachedFile("automate-${art.id}.md", bundle, bytes.size.toLong(), false)
            chatViewMode = "chat"
            selectedArtifact = null
            selectedConceptId = ""
            if (inSettings) exitSettings() else selectTab("chat")
            renderAttachChip()
            val starter = "Automate this ${art.name} workflow so it "
            composerInput?.setText(starter)
            composerInput?.setSelection(starter.length)
            composerInput?.requestFocus()
            val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
            imm?.showSoftInput(composerInput, InputMethodManager.SHOW_IMPLICIT)
        }
    }
}

internal fun MainActivity.loadArtifactHtml(id: String) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val bundle = ArtifactClient.fetchArtifactHtmlBundle(endpoint, token, id)
        runOnUiThread {
            artifactCustomHtml = bundle?.first
            artifactHttpUrl = bundle?.second.orEmpty()
            if (activeTab == "artifacts" && selectedArtifact?.id == id) selectTab("artifacts")
        }
    }
}

internal fun MainActivity.handleImportArtifact(manifestJson: String, html: String?) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val (saved, err) = ArtifactClient.installArtifact(endpoint, token, manifestJson, html)
        runOnUiThread {
            if (saved == null) {
                Toast.makeText(this, err.ifBlank { "Import failed" }, Toast.LENGTH_LONG).show()
            } else {
                Toast.makeText(this, "Imported ${saved.name}", Toast.LENGTH_SHORT).show()
                refreshArtifactsAndJobs()
            }
        }
    }
}

internal fun MainActivity.handleDeleteArtifact(art: ArtifactItem) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val ok = ArtifactClient.deleteArtifact(endpoint, token, art.id)
        runOnUiThread {
            if (ok) refreshArtifactsAndJobs()
            else Toast.makeText(this, "Delete failed", Toast.LENGTH_SHORT).show()
        }
    }
}

internal fun MainActivity.handlePreviewArtifactJob(art: ArtifactItem, openPopup: Boolean = false) {
    val (endpoint, token) = savePrefs()
    val aid = selectedArtifactActionId
    val pObj = JSONObject(artifactParamsDraft.toString())
    val inputsCopy = artifactBatchInputs.toList()
    io.execute {
        val (preview, err) = ArtifactClient.previewArtifactJob(
            endpoint, token, art.id, aid, pObj, selectedConceptId,
            inputsCopy, artifactOutputDir, artifactRenameTemplate, selectedPresetId,
        )
        runOnUiThread {
            artifactPreviewCmd = preview
            artifactError = err
            if (openPopup && err.isBlank()) {
                ArtifactsView.showPreviewSheet(this, preview) { extra ->
                    val cur = artifactParamsDraft.optString("extra_flags", "").trim()
                    artifactParamsDraft.put("extra_flags", if (cur.isEmpty()) extra else "$cur $extra")
                    artifactShowAdvanced = true
                    if (selectedPresetId.isNotBlank()) artifactPresetDirty = true
                    Toast.makeText(this, "Applied to extra flags", Toast.LENGTH_SHORT).show()
                    if (activeTab == "artifacts") selectTab("artifacts")
                }
            } else if (activeTab == "artifacts") {
                selectTab("artifacts")
            }
        }
    }
}

internal fun MainActivity.handleRunArtifactJob(art: ArtifactItem, actionId: String, paramsObj: JSONObject) {
    val (endpoint, token) = savePrefs()
    artifactError = ""
    val inputsCopy = artifactBatchInputs.toList()
    io.execute {
        val (job, err) = ArtifactClient.runArtifactJob(
            endpoint, token, art.id, actionId, paramsObj, selectedConceptId,
            inputsCopy, artifactOutputDir, artifactRenameTemplate, selectedPresetId,
        )
        runOnUiThread {
            if (job == null) {
                artifactError = err.ifBlank { "Failed to start job" }
            } else {
                activeArtifactJobId = job.id
                artifactShowVerboseLogs = false
                jobsList = listOf(job) + jobsList.filter { it.id != job.id }
                mainHandler.removeCallbacks(jobPollRunnable)
                mainHandler.postDelayed(jobPollRunnable, 500L)
            }
            if (activeTab == "artifacts") selectTab("artifacts")
        }
    }
}

internal fun MainActivity.handleCancelJob(jobId: String) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val updated = ArtifactClient.cancelJob(endpoint, token, jobId)
        runOnUiThread {
            if (updated != null) {
                jobsList = jobsList.map { if (it.id == jobId) updated else it }
            }
            if (activeTab == "artifacts") selectTab("artifacts")
        }
    }
}

internal fun MainActivity.pollArtifactJobsOnce() {
    val (endpoint, token) = savePrefs()
    io.execute {
        val jobs = ArtifactClient.listJobs(endpoint, token)
        runOnUiThread {
            jobsList = jobs
            val curJob = jobs.find { it.id == activeArtifactJobId }
            if (curJob != null && curJob.status != "running") {
                mainHandler.removeCallbacks(jobPollRunnable)
                if (curJob.actionId == "install-dep") refreshArtifactsAndJobs()
            }
            if (activeTab == "artifacts" && !inSettings && !artifactHtmlMode) selectTab("artifacts")
        }
    }
}

internal fun MainActivity.handleArtifactPickedUris(uris: List<Uri>) {
    val webReqId = pendingWebViewPickId
    pendingWebViewPickId = ""
    val fid = pendingArtifactFileField
    pendingArtifactFileField = ""
    if (webReqId.isBlank() && fid.isBlank()) return
    if (uris.isEmpty()) {
        if (webReqId.isNotBlank()) {
            activeArtifactWebView?.evaluateJavascript("window.__vayuPickDone(${JSONObject.quote(webReqId)},[]);", null)
        }
        return
    }
    io.execute {
        val staged = SharedFiles.stageUrisToShared(this, uris)
        runOnUiThread {
            if (webReqId.isNotBlank()) {
                val arrJson = org.json.JSONArray(staged).toString()
                activeArtifactWebView?.evaluateJavascript("window.__vayuPickDone(${JSONObject.quote(webReqId)},$arrJson);", null)
                return@runOnUiThread
            }
            if (staged.isNotEmpty()) {
                if (fid == "input") {
                    artifactBatchInputs.clear()
                    artifactBatchInputs.addAll(staged)
                }
                artifactParamsDraft.put(fid, staged.first())
                val msg = if (staged.size == 1) "Saved: ${staged[0].substringAfterLast('/')}" else "Saved ${staged.size} files to Download/Vayu/shared"
                Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
            } else {
                Toast.makeText(this, "Could not stage file(s) — enter /sdcard/... path manually", Toast.LENGTH_LONG).show()
            }
            if (activeTab == "artifacts") selectTab("artifacts")
        }
    }
}

internal fun MainActivity.handleArtifactPickedTree(uri: Uri) {
    val docId = runCatching { android.provider.DocumentsContract.getTreeDocumentId(uri) }.getOrNull().orEmpty()
    val path = when {
        docId.startsWith("primary:") -> "/sdcard/${docId.removePrefix("primary:").trimStart('/')}"
        docId.contains(':') -> "/storage/${docId.substringBefore(':')}/${docId.substringAfter(':').trimStart('/')}"
        else -> ""
    }
    if (path.isNotBlank()) {
        artifactOutputDir = path
        prefs().edit().putString(MainActivity.KEY_ARTIFACT_OUT_DIR, path).apply()
        Toast.makeText(this, "Output: $path", Toast.LENGTH_SHORT).show()
    } else {
        Toast.makeText(this, "Enter output folder path manually", Toast.LENGTH_SHORT).show()
    }
    if (activeTab == "artifacts") selectTab("artifacts")
}

