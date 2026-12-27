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

/** Drawer history, session switching, projects CRUD, and top search. */
internal fun MainActivity.refreshDrawerList() {
    val box = drawerListBox ?: return
    SidebarViews.populateDrawerList(
        ctx = this,
        box = box,
        online = lastSnapshot.online,
        sessions = sessions,
        projects = projects,
        activeSessionId = activeSessionId,
        activeProjectId = activeProjectId,
        query = drawerQuery,
        historyNotice = sessionsNotice,
        onSelectSession = { s -> handleSelectSession(s) },
        onDeleteSession = { s -> confirmDeleteSession(s) },
        onSelectProject = { proj ->
            activeProjectId = proj.id
            activeProjectName = proj.name
            prefs().edit().putString(MainActivity.KEY_ACTIVE_PROJECT, activeProjectId).apply()
            setDrawerOpen(false)
            if (inSettings) exitSettings() else selectTab("chat")
        },
        onClearProject = {
            activeProjectId = ""
            activeProjectName = ""
            prefs().edit().putString(MainActivity.KEY_ACTIVE_PROJECT, "").apply()
            updateHeaderTitle()
            refreshDrawerList()
            if (activeTab == "chat" && messages.isEmpty()) renderRefresh()
        },
        onOpenProjects = {
            setDrawerOpen(false)
            if (inSettings) exitSettings()
            selectTab("projects")
        },
    )
}

internal fun MainActivity.refreshSessionsAndProjects() {
    val (endpoint, token) = savePrefs()
    io.execute {
        val sList = DaemonClient.listSessions(endpoint, token)
        val errCode = DaemonClient.lastSessionsError
        val pList = DaemonClient.listProjects(endpoint, token)
        val skList = DaemonClient.listSkills(endpoint, token)
        runOnUiThread {
            sessions = sList
            projects = pList
            skillsList = skList
            sessionsNotice = when (errCode) {
                "forbidden_tcp" -> "Termux vayu daemon is outdated — rebuild & restart it to load saved chats."
                else -> ""
            }
            if (activeProjectId.isNotBlank()) {
                val match = pList.find { it.id == activeProjectId }
                activeProjectName = match?.name ?: ""
                if (match == null) {
                    activeProjectId = ""
                    prefs().edit().putString(MainActivity.KEY_ACTIVE_PROJECT, "").apply()
                }
            }
            updateHeaderTitle()
            refreshDrawerList()
            if (activeTab == "projects") selectTab("projects")
            if (activeTab == "plugins") selectTab("plugins")
            if (activeTab == "settings") selectTab("settings")
        }
    }
}

internal fun MainActivity.startNewChat(projectId: String) {
    messages.clear()
    activeSessionId = ""
    activeChatAgentOverride = ""
    activeWorkerLabel = ""
    chatViewMode = "chat"
    stopSwarmPolling()
    if (projectId != activeProjectId) {
        activeProjectId = projectId
        activeProjectName = projects.find { it.id == projectId }?.name.orEmpty()
    }
    setDrawerOpen(false)
    if (inSettings) exitSettings() else selectTab("chat")
    val (endpoint, token) = savePrefs()
    val extra = JSONObject().apply {
        if (projectId.isNotBlank()) put("project_id", projectId)
    }
    io.execute {
        val snap = DaemonClient.send(endpoint, "reset_session", token, "chat-reset", extraParams = extra)
        runOnUiThread {
            if (snap.online) applySnapshot(snap)
            refreshSessionsAndProjects()
        }
    }
}

internal fun MainActivity.handleSelectSession(s: SessionItem) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val switched = DaemonClient.switchSession(endpoint, token, s.id)
        runOnUiThread {
            if (switched == null) {
                Toast.makeText(this, "Could not open session", Toast.LENGTH_SHORT).show()
                return@runOnUiThread
            }
            val (pid, hist) = switched
            activeSessionId = s.id
            activeProjectId = pid
            activeProjectName = projects.find { it.id == pid }?.name.orEmpty()
            messages.clear()
            hist.forEach { (u, a) ->
                if (u.isNotEmpty()) messages.add(ChatMessage(fromUser = true, text = u))
                if (a.isNotEmpty()) messages.add(ChatMessage(fromUser = false, text = a))
            }
            setDrawerOpen(false)
            if (inSettings) exitSettings() else selectTab("chat")
        }
    }
}

internal fun MainActivity.confirmDeleteSession(s: SessionItem) {
    AlertDialog.Builder(this)
        .setTitle("Delete chat?")
        .setMessage(s.title)
        .setPositiveButton("Delete") { _, _ ->
            val (endpoint, token) = savePrefs()
            io.execute {
                val ok = DaemonClient.deleteSession(endpoint, token, s.id)
                runOnUiThread {
                    if (ok) {
                        if (activeSessionId == s.id) {
                            activeSessionId = ""
                            messages.clear()
                            if (activeTab == "chat") renderRefresh()
                        }
                        refreshSessionsAndProjects()
                    } else {
                        Toast.makeText(this, "Delete failed", Toast.LENGTH_SHORT).show()
                    }
                }
            }
        }
        .setNegativeButton("Cancel", null)
        .show()
}

internal fun MainActivity.handleCreateProject(name: String, cwd: String, instructions: String, agent: String) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val created = DaemonClient.createProject(endpoint, token, name, cwd, instructions, agent)
        runOnUiThread {
            if (created == null) {
                Toast.makeText(this, "Could not create project (check agent name)", Toast.LENGTH_SHORT).show()
                return@runOnUiThread
            }
            activeProjectId = created.id
            activeProjectName = created.name
            refreshSessionsAndProjects()
        }
    }
}

internal fun MainActivity.handleUpdateProject(
    proj: ProjectItem,
    name: String,
    cwd: String,
    instructions: String,
    agent: String,
) {
    val (endpoint, token) = savePrefs()
    io.execute {
        val updated = DaemonClient.updateProject(endpoint, token, proj.id, name, cwd, instructions, agent)
        runOnUiThread {
            if (updated == null) {
                Toast.makeText(this, "Could not update project (check agent name)", Toast.LENGTH_SHORT).show()
                return@runOnUiThread
            }
            if (activeProjectId == updated.id) activeProjectName = updated.name
            refreshSessionsAndProjects()
        }
    }
}

internal fun MainActivity.confirmDeleteProject(proj: ProjectItem) {
    AlertDialog.Builder(this)
        .setTitle("Delete project?")
        .setMessage(proj.name)
        .setPositiveButton("Delete") { _, _ ->
            val (endpoint, token) = savePrefs()
            io.execute {
                val ok = DaemonClient.deleteProject(endpoint, token, proj.id)
                runOnUiThread {
                    if (ok) {
                        if (activeProjectId == proj.id) {
                            activeProjectId = ""
                            activeProjectName = ""
                        }
                        refreshSessionsAndProjects()
                    } else {
                        Toast.makeText(this, "Delete failed", Toast.LENGTH_SHORT).show()
                    }
                }
            }
        }
        .setNegativeButton("Cancel", null)
        .show()
}


internal fun MainActivity.setSearchMode(enabled: Boolean, rerender: Boolean = true) {
    searchMode = enabled
    headerNormalRow?.visibility = if (enabled) View.GONE else View.VISIBLE
    headerSearchRow?.visibility = if (enabled) View.VISIBLE else View.GONE
    if (enabled) {
        val hint = when (activeTab) {
            "projects" -> "Search projects & chats"
            "artifacts" -> "Search artifacts"
            else -> "Search chats"
        }
        headerSearchInput?.hint = hint
        headerSearchInput?.setText("")
        searchQuery = ""
        headerSearchInput?.requestFocus()
        val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
        imm?.showSoftInput(headerSearchInput, InputMethodManager.SHOW_IMPLICIT)
    } else {
        searchQuery = ""
        hideKeyboard(headerSearchInput)
    }
    if (rerender) selectTab(activeTab)
}

internal fun MainActivity.renderSearchResults(box: LinearLayout, includeProjects: Boolean) {
    val q = searchQuery.trim().lowercase()
    if (includeProjects) {
        val pMatches = projects.filter {
            q.isEmpty() || it.name.lowercase().contains(q) || it.cwd.lowercase().contains(q)
        }
        box.addView(makeLabel("Projects", 12f, UiPalette.muted, bold = true).apply {
            setPadding(dp(4), dp(4), dp(4), dp(6))
        })
        if (pMatches.isEmpty()) {
            box.addView(makeLabel("No matching projects.", 13f, UiPalette.muted).apply {
                setPadding(dp(4), dp(4), dp(4), dp(10))
            })
        } else {
            val pCard = makeCard(UiPalette.surface)
            pMatches.forEachIndexed { idx, proj ->
                val r = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(0, dp(8), 0, dp(8))
                    addView(makeLabel(proj.name, 14f, UiPalette.text, bold = true))
                    if (proj.cwd.isNotBlank()) addView(makeLabel(proj.cwd, 11f, UiPalette.muted, mono = true))
                    setOnClickListener {
                        setSearchMode(false, rerender = false)
                        activeProjectId = proj.id
                        activeProjectName = proj.name
                        selectTab("chat")
                    }
                }
                pCard.addView(r)
                if (idx < pMatches.lastIndex) pCard.addView(makeHairline())
            }
            box.addView(pCard)
        }
        box.addView(spacer(14))
    }

    val sMatches = sessions.filter { s ->
        if (q.isEmpty()) true
        else s.title.lowercase().contains(q) ||
            (includeProjects && projects.find { it.id == s.projectId }?.name?.lowercase()?.contains(q) == true)
    }
    box.addView(makeLabel(if (includeProjects) "Project chats" else "Chats", 12f, UiPalette.muted, bold = true).apply {
        setPadding(dp(4), dp(4), dp(4), dp(6))
    })
    if (sMatches.isEmpty()) {
        box.addView(makeLabel(if (q.isEmpty()) "No saved chats yet." else "No chats matching \"$searchQuery\".", 13f, UiPalette.muted).apply {
            setPadding(dp(4), dp(4), dp(4), dp(10))
        })
    } else {
        val sCard = makeCard(UiPalette.surface)
        sMatches.forEachIndexed { idx, sess ->
            val projName = projects.find { it.id == sess.projectId }?.name.orEmpty()
            val r = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, dp(10), 0, dp(10))
                val col = LinearLayout(this@renderSearchResults).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(makeLabel(sess.title, 14f, UiPalette.text, bold = true).apply {
                        maxLines = 1
                        ellipsize = TextUtils.TruncateAt.END
                    })
                    if (projName.isNotBlank()) addView(makeLabel(projName, 11f, UiPalette.accent))
                }
                addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                if (sess.turns > 0) addView(makeLabel("${sess.turns}", 11f, UiPalette.muted, mono = true))
                setOnClickListener {
                    setSearchMode(false, rerender = false)
                    handleSelectSession(sess)
                }
            }
            sCard.addView(r)
            if (idx < sMatches.lastIndex) sCard.addView(makeHairline())
        }
        box.addView(sCard)
    }
}

