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

/** Android ACTION_SEND share routing and lazy file staging. */
internal fun MainActivity.extractFirstUrl(text: String?): String? {
    if (text.isNullOrBlank()) return null
    return Regex("""https?://\S+""").find(text)?.value?.trimEnd(')', ']', '.', ',', ';', '"', '\'')
}

internal fun MainActivity.handleIncomingShare(incoming: Intent?) {
    val action = incoming?.action ?: return
    if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) return
    val rawUris = SharedFiles.extractSharedUris(incoming)
    val sharedText = SharedFiles.extractSharedText(incoming)
    val sharedUrl = extractFirstUrl(sharedText)
    val shareMime = incoming.type.orEmpty().lowercase()
    // Consume action so rotation/resume doesn't re-trigger the sheet.
    incoming.action = Intent.ACTION_MAIN
    // Chrome shares YouTube links with a stray preview PNG in EXTRA_STREAM; treat links as URLs.
    val isLinkShare = sharedUrl != null && (shareMime.startsWith("text/") || shareMime.isEmpty())
    val effectiveUris = if (isLinkShare) emptyList() else rawUris
    if (effectiveUris.isEmpty() && sharedText.isNullOrBlank()) return
    // NEVER stage/save files before the user picks a destination.
    showShareRouteSheet(effectiveUris, sharedText, sharedUrl, if (isLinkShare) "text/plain" else shareMime)
}

internal fun MainActivity.mimeMatches(accept: String, mime: String): Boolean {
    val a = accept.trim().lowercase()
    val m = mime.trim().lowercase()
    if (a == "*/*" || a.isEmpty() || m.isEmpty() || m == "*/*") return true
    if (a.endsWith("/*")) return m.startsWith(a.removeSuffix("*"))
    return a == m
}

internal fun MainActivity.stageThenRun(uris: List<Uri>, onReady: (List<String>) -> Unit) {
    if (uris.isEmpty()) { onReady(emptyList()); return }
    Toast.makeText(this, "Saving ${uris.size} file(s)…", Toast.LENGTH_SHORT).show()
    io.execute {
        val paths = SharedFiles.stageUrisToShared(this, uris)
        runOnUiThread {
            if (paths.isEmpty()) {
                Toast.makeText(this, "Could not save shared file(s)", Toast.LENGTH_LONG).show()
            } else {
                onReady(paths)
            }
        }
    }
}

internal fun MainActivity.showShareRouteSheet(uris: List<Uri>, sharedText: String?, sharedUrl: String?, shareMime: String) {
    val isUrl = !sharedUrl.isNullOrBlank()
    val title = when {
        uris.isNotEmpty() -> "Shared ${uris.size} file(s)"
        isUrl -> "Shared link"
        else -> "Shared text"
    }
    val (dialog, root) = createBottomSheet(title)
    if (uris.isNotEmpty()) {
        root.addView(makeLabel("Saves to /sdcard/${SharedFiles.RELATIVE_DIR}/ only when you pick a target.", 11.5f, UiPalette.muted))
    } else if (isUrl) {
        root.addView(makeLabel(sharedUrl.orEmpty().take(120), 12f, UiPalette.accent, mono = true))
    } else if (!sharedText.isNullOrBlank()) {
        root.addView(makeLabel(sharedText.take(180), 12f, UiPalette.muted))
    }
    root.addView(spacer(12))
    val card = makeCard(UiPalette.surface)
    var needSep = false
    fun row(label: String, sub: String, onClick: () -> Unit) {
        if (needSep) card.addView(makeHairline())
        needSep = true
        val r = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(4), dp(10), dp(4), dp(10))
            addView(makeLabel(label, 14f, UiPalette.text, bold = true))
            addView(makeLabel(sub, 11.5f, UiPalette.muted))
            setOnClickListener {
                dialog.dismiss()
                onClick()
            }
        }
        card.addView(r)
    }
    if (isUrl) {
        row("Media Grabber (yt-dlp)", "Download video or audio from URL") {
            routeSharedToArtifact("yt-dlp-grab", emptyList(), sharedUrl)
        }
    }
    row("Send to Chat", "Attach link, text, or file paths into composer") {
        stageThenRun(uris) { paths ->
            chatViewMode = "chat"
            selectedArtifact = null
            selectedConceptId = ""
            if (inSettings) exitSettings() else selectTab("chat")
            val body = buildString {
                if (paths.isNotEmpty()) appendLine(paths.joinToString("\n"))
                if (!sharedText.isNullOrBlank()) append(sharedText)
            }.trim()
            if (paths.isNotEmpty()) {
                attachedFile = AttachedFile(
                    if (paths.size == 1) paths[0].substringAfterLast('/') else "${paths.size}-shared-files.txt",
                    body, body.toByteArray().size.toLong(), false,
                )
                renderAttachChip()
            } else {
                composerInput?.setText(body)
                composerInput?.setSelection(body.length)
            }
        }
    }
    val effectiveMime = if (uris.isNotEmpty()) shareMime else "text/plain"
    val matched = artifactsList.filter { art ->
        if (isUrl && art.id == "yt-dlp-grab") return@filter false
        val acc = art.manifestJson.optJSONArray("share_accept") ?: return@filter false
        (0 until acc.length()).any { mimeMatches(acc.optString(it), effectiveMime) }
    }
    if (matched.isNotEmpty()) {
        matched.forEach { art ->
            row(art.name, art.description.take(68)) {
                stageThenRun(uris) { paths ->
                    routeSharedToArtifact(art.id, paths, if (uris.isEmpty()) (sharedUrl ?: sharedText) else null)
                }
            }
        }
    } else if (uris.isNotEmpty()) {
        row("FFmpeg Media Studio", "Transcode, trim, resize, extract audio") {
            stageThenRun(uris) { paths -> routeSharedToArtifact("ffmpeg-studio", paths, null) }
        }
        row("Voice & Podcast Cleaner", "GTCRN neural denoise or FFmpeg clean") {
            stageThenRun(uris) { paths -> routeSharedToArtifact("audio-cleaner", paths, null) }
        }
    }
    if (artifactsList.isEmpty() && lastSnapshot.online) {
        val (endpoint, token) = savePrefs()
        io.execute {
            val fetched = ArtifactClient.listArtifacts(endpoint, token)
            runOnUiThread { if (fetched.isNotEmpty()) artifactsList = fetched }
        }
    }
    root.addView(card)
    dialog.show()
}

internal fun MainActivity.routeSharedToArtifact(artifactId: String, paths: List<String>, url: String?) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val arts = if (artifactsList.isEmpty()) ArtifactClient.listArtifacts(endpoint, token) else artifactsList
        runOnUiThread {
            artifactsList = arts
            val target = arts.firstOrNull { it.id == artifactId }
            if (target == null) {
                Toast.makeText(this, "Artifact '$artifactId' not loaded — connect daemon first", Toast.LENGTH_LONG).show()
                return@runOnUiThread
            }
            if (inSettings) exitSettings()
            openArtifactRunner(target)
            if (paths.isNotEmpty()) {
                artifactBatchInputs.clear()
                artifactBatchInputs.addAll(paths)
                artifactParamsDraft.put("input", paths.first())
            }
            if (!url.isNullOrBlank()) {
                artifactParamsDraft.put("url", url)
            }
            selectTab("artifacts")
        }
    }
}

