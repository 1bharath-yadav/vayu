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

/** Skills toggle, delete, remote search/install, and local file/folder import. */
internal fun MainActivity.handleToggleSkill(skill: SkillItem, enabled: Boolean) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val updated = DaemonClient.toggleSkill(endpoint, token, skill.id, enabled)
        runOnUiThread {
            if (updated == null) {
                Toast.makeText(this, "Could not update skill", Toast.LENGTH_SHORT).show()
            } else {
                refreshSessionsAndProjects()
            }
        }
    }
}

internal fun MainActivity.handleDeleteSkill(skill: SkillItem) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val ok = DaemonClient.deleteSkill(endpoint, token, skill.id)
        runOnUiThread {
            if (ok) refreshSessionsAndProjects()
            else Toast.makeText(this, "Remove failed", Toast.LENGTH_SHORT).show()
        }
    }
}

internal fun MainActivity.handleSearchSkills(query: String) {
    skillsSearchQuery = query.trim()
    if (skillsSearchQuery.isEmpty()) {
        skillsSearchResults = emptyList()
        skillsSearchError = ""
        selectTab("plugins")
        return
    }
    skillsSearchBusy = true
    skillsSearchError = ""
    selectTab("plugins")
    val q = skillsSearchQuery
    io.execute {
        val (rows, err) = SkillsShClient.search(q)
        runOnUiThread {
            skillsSearchBusy = false
            skillsSearchResults = rows
            skillsSearchError = err
            if (activeTab == "plugins") selectTab("plugins")
        }
    }
}

internal fun MainActivity.handleInstallRemoteSkill(item: SkillsShResult) {
    if (installingSkillId.isNotEmpty()) return
    installingSkillId = item.id
    selectTab("plugins")
    val (endpoint, token) = savePrefs()
    io.execute {
        val md = SkillsShClient.fetchSkillMarkdown(item)
        val saved = if (md != null) {
            DaemonClient.installSkill(
                endpoint,
                token,
                id = item.skillId,
                name = item.name,
                description = "",
                source = "skills.sh",
                origin = item.id,
                content = md,
            )
        } else null
        runOnUiThread {
            installingSkillId = ""
            if (saved != null) {
                Toast.makeText(this, "Installed ${saved.name}", Toast.LENGTH_SHORT).show()
                refreshSessionsAndProjects()
            } else {
                Toast.makeText(
                    this,
                    if (md == null) "Could not locate SKILL.md on GitHub" else "Daemon rejected skill install",
                    Toast.LENGTH_SHORT,
                ).show()
                if (activeTab == "plugins") selectTab("plugins")
            }
        }
    }
}

internal fun MainActivity.pickSkillFile() {
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
        addCategory(Intent.CATEGORY_OPENABLE)
        type = "*/*"
    }
    runCatching { @Suppress("DEPRECATION") startActivityForResult(intent, MainActivity.REQ_PICK_SKILL_FILE) }
        .onFailure { Toast.makeText(this, "No file picker available", Toast.LENGTH_SHORT).show() }
}

internal fun MainActivity.pickSkillFolder() {
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
    runCatching { @Suppress("DEPRECATION") startActivityForResult(intent, MainActivity.REQ_PICK_SKILL_DIR) }
        .onFailure { Toast.makeText(this, "No folder picker available", Toast.LENGTH_SHORT).show() }
}

internal fun MainActivity.importSkillFromUri(uri: android.net.Uri) {
    val (endpoint, token) = savePrefs()
    io.execute {
        var name = uri.lastPathSegment?.substringAfterLast('/') ?: "custom-skill"
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0)?.takeIf { it.isNotBlank() }?.let { name = it }
        }
        val cleanName = name.removeSuffix(".md").removeSuffix(".txt").ifBlank { "custom-skill" }
        val text = runCatching {
            contentResolver.openInputStream(uri)?.use { it.readBytes().toString(Charsets.UTF_8) }
        }.getOrNull().orEmpty()
        val saved = if (text.isNotBlank()) {
            DaemonClient.installSkill(endpoint, token, cleanName, cleanName, "", "local", name, text)
        } else null
        runOnUiThread {
            if (saved != null) {
                Toast.makeText(this, "Uploaded ${saved.name}", Toast.LENGTH_SHORT).show()
                pluginsSubTab = "installed"
                refreshSessionsAndProjects()
            } else {
                Toast.makeText(this, "Could not import skill file", Toast.LENGTH_SHORT).show()
            }
        }
    }
}

internal fun MainActivity.importSkillFromFolder(treeUri: android.net.Uri) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val treeId = android.provider.DocumentsContract.getTreeDocumentId(treeUri)
        val folderName = treeId.substringAfterLast('/').substringAfterLast(':').ifBlank { "local-skill" }
        val childrenUri = android.provider.DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, treeId)
        var skillMdUri: android.net.Uri? = null
        var fallbackMdUri: android.net.Uri? = null
        val colId = android.provider.DocumentsContract.Document.COLUMN_DOCUMENT_ID
        val colName = android.provider.DocumentsContract.Document.COLUMN_DISPLAY_NAME
        contentResolver.query(childrenUri, arrayOf(colId, colName), null, null, null)?.use { c ->
            while (c.moveToNext()) {
                val docId = c.getString(0) ?: continue
                val disp = c.getString(1) ?: continue
                val docUri = android.provider.DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                if (disp.equals("SKILL.md", ignoreCase = true)) {
                    skillMdUri = docUri
                    break
                } else if (fallbackMdUri == null && disp.endsWith(".md", ignoreCase = true)) {
                    fallbackMdUri = docUri
                }
            }
        }
        val target = skillMdUri ?: fallbackMdUri
        val content = target?.let { u ->
            runCatching { contentResolver.openInputStream(u)?.use { it.readBytes().toString(Charsets.UTF_8) } }.getOrNull()
        }.orEmpty()
        val saved = if (content.isNotBlank()) {
            DaemonClient.installSkill(endpoint, token, folderName, folderName, "", "local", folderName, content)
        } else null
        runOnUiThread {
            if (saved != null) {
                Toast.makeText(this, "Uploaded folder ${saved.name}", Toast.LENGTH_SHORT).show()
                pluginsSubTab = "installed"
                refreshSessionsAndProjects()
            } else {
                Toast.makeText(this, "No SKILL.md or .md found in folder", Toast.LENGTH_SHORT).show()
            }
        }
    }
}

