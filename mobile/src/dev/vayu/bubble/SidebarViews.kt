package dev.vayu.bubble

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

data class SettingsNavRow(
    val icon: String,
    val title: String,
    val subtitle: String = "",
    val trailing: String = "",
    val trailingColor: Int = UiPalette.muted,
    val onClick: () -> Unit,
)

/**
 * Left slide-out sidebar drawer (Projects, Recents, bottom-left Settings, Search, New chat)
 * plus Projects, Code, and Artifacts tab views. Zero mock data or fake buttons.
 */
object SidebarViews {
    fun buildDrawer(
        ctx: Context,
        drawerWidthPx: Int,
        searchInputRef: (EditText) -> Unit,
        listContainerRef: (LinearLayout) -> Unit,
        onQueryChanged: (String) -> Unit,
        onOpenSettings: () -> Unit,
        onNewChat: () -> Unit,
        onClose: () -> Unit,
    ): LinearLayout {
        val drawer = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(UiPalette.drawerBg)
            layoutParams = FrameLayout.LayoutParams(drawerWidthPx, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.START)
            isClickable = true
            isFocusable = true
        }

        // Top header ("Vayu" serif)
        val top = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ctx.dp(18), ctx.dp(16), ctx.dp(12), ctx.dp(10))
            addView(
                TextView(ctx).apply {
                    text = "Vayu"
                    textSize = 22f
                    setTextColor(UiPalette.text)
                    typeface = Typeface.SERIF
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            addView(
                FrameLayout(ctx).apply {
                    layoutParams = LinearLayout.LayoutParams(ctx.dp(32), ctx.dp(32))
                    addView(NavIconView(ctx, "close", sizeDp = 18, color = UiPalette.muted), FrameLayout.LayoutParams(ctx.dp(18), ctx.dp(18), Gravity.CENTER))
                    setOnClickListener { onClose() }
                },
            )
        }
        drawer.addView(top)

        // Scrollable Projects & Recents list
        val scroll = ScrollView(ctx).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
            isFillViewport = false
        }
        val listBox = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(ctx.dp(16), ctx.dp(6), ctx.dp(16), ctx.dp(12))
        }
        listContainerRef(listBox)
        scroll.addView(listBox)
        drawer.addView(scroll)

        // Bottom bar: [Settings]  [Search...]  [New chat]
        val bottom = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(UiPalette.drawerBg)
            setPadding(ctx.dp(12), ctx.dp(10), ctx.dp(12), ctx.dp(14))
        }
        bottom.addView(
            FrameLayout(ctx).apply {
                background = roundedBg(UiPalette.surfaceAlt, ctx.dp(21).toFloat(), UiPalette.border, ctx.dp(1))
                addView(NavIconView(ctx, "settings", sizeDp = 19, color = UiPalette.text), FrameLayout.LayoutParams(ctx.dp(19), ctx.dp(19), Gravity.CENTER))
                setOnClickListener { onOpenSettings() }
            },
            LinearLayout.LayoutParams(ctx.dp(42), ctx.dp(42)).apply { marginEnd = ctx.dp(10) },
        )

        val searchPill = EditText(ctx).apply {
            hint = "Search"
            setHintTextColor(UiPalette.muted)
            setTextColor(UiPalette.text)
            textSize = 14f
            isSingleLine = true
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            background = roundedBg(UiPalette.searchBg, ctx.dp(999).toFloat())
            setPadding(ctx.dp(16), ctx.dp(10), ctx.dp(16), ctx.dp(10))
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    onQueryChanged(s?.toString().orEmpty())
                }
                override fun afterTextChanged(s: Editable?) {}
            })
        }
        searchInputRef(searchPill)
        bottom.addView(
            searchPill,
            LinearLayout.LayoutParams(0, ctx.dp(42), 1f).apply { marginEnd = ctx.dp(10) },
        )

        bottom.addView(
            FrameLayout(ctx).apply {
                background = roundedBg(UiPalette.surfaceAlt, ctx.dp(21).toFloat(), UiPalette.border, ctx.dp(1))
                addView(NavIconView(ctx, "edit", sizeDp = 18, color = UiPalette.text), FrameLayout.LayoutParams(ctx.dp(18), ctx.dp(18), Gravity.CENTER))
                setOnClickListener { onNewChat() }
            },
            LinearLayout.LayoutParams(ctx.dp(42), ctx.dp(42)),
        )
        drawer.addView(bottom)
        return drawer
    }

    fun populateDrawerList(
        ctx: Context,
        box: LinearLayout,
        online: Boolean,
        sessions: List<SessionItem>,
        projects: List<ProjectItem>,
        activeSessionId: String,
        activeProjectId: String,
        query: String,
        historyNotice: String = "",
        onSelectSession: (SessionItem) -> Unit,
        onDeleteSession: (SessionItem) -> Unit,
        onSelectProject: (ProjectItem) -> Unit,
        onClearProject: () -> Unit,
        onOpenProjects: () -> Unit,
    ) {
        box.removeAllViews()
        val q = query.trim().lowercase()

        // Projects quick section
        if (projects.isNotEmpty()) {
            val projHeader = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(
                    ctx.makeLabel("Projects", 12f, UiPalette.muted, bold = true),
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                if (activeProjectId.isNotBlank()) {
                    addView(
                        ctx.makeLabel("All chats", 11f, UiPalette.accent).apply {
                            setPadding(ctx.dp(6), ctx.dp(2), ctx.dp(2), ctx.dp(2))
                            setOnClickListener { onClearProject() }
                        },
                    )
                }
            }
            box.addView(projHeader)
            box.addView(ctx.spacer(4))
            val projMatches = projects.filter { q.isEmpty() || it.name.lowercase().contains(q) }
            projMatches.forEach { proj ->
                val active = proj.id == activeProjectId
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(ctx.dp(8), ctx.dp(10), ctx.dp(8), ctx.dp(10))
                    if (active) background = roundedBg(UiPalette.surface, ctx.dp(10).toFloat())
                    addView(
                        NavIconView(ctx, "projects", sizeDp = 16, color = if (active) UiPalette.accent else UiPalette.muted),
                        LinearLayout.LayoutParams(ctx.dp(16), ctx.dp(16)).apply { marginEnd = ctx.dp(9) },
                    )
                    addView(
                        ctx.makeLabel(proj.name, 14f, if (active) UiPalette.accent else UiPalette.text).apply {
                            maxLines = 1
                            ellipsize = TextUtils.TruncateAt.END
                        },
                        LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                    )
                    setOnClickListener { onSelectProject(proj) }
                }
                box.addView(row)
            }
            box.addView(ctx.spacer(12))
        }

        // Recents (real session history from daemon)
        box.addView(ctx.makeLabel("Recents", 12f, UiPalette.muted, bold = true))
        box.addView(ctx.spacer(4))
        val filtered = sessions.filter { q.isEmpty() || it.title.lowercase().contains(q) }
        when {
            !online -> box.addView(
                ctx.makeLabel("Connect daemon to load chat history.", 13f, UiPalette.muted).apply {
                    setPadding(ctx.dp(4), ctx.dp(10), ctx.dp(4), ctx.dp(10))
                },
            )
            filtered.isEmpty() -> box.addView(
                ctx.makeLabel(
                    when {
                        historyNotice.isNotBlank() && q.isEmpty() -> historyNotice
                        q.isEmpty() -> "No saved sessions yet."
                        else -> "No chats matching \"$query\"."
                    },
                    13f,
                    if (historyNotice.isNotBlank() && q.isEmpty()) UiPalette.amber else UiPalette.muted,
                ).apply { setPadding(ctx.dp(4), ctx.dp(10), ctx.dp(4), ctx.dp(10)) },
            )
            else -> filtered.forEach { s ->
                val active = s.id == activeSessionId
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(ctx.dp(8), ctx.dp(11), ctx.dp(8), ctx.dp(11))
                    if (active) background = roundedBg(UiPalette.surface, ctx.dp(10).toFloat())
                    addView(
                        ctx.makeLabel(s.title, 14f, if (active) UiPalette.white else UiPalette.text).apply {
                            maxLines = 1
                            ellipsize = TextUtils.TruncateAt.END
                        },
                        LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                            marginEnd = ctx.dp(8)
                        },
                    )
                    if (s.turns > 0) {
                        addView(ctx.makeLabel("${s.turns}", 11f, UiPalette.muted, mono = true))
                    }
                    setOnClickListener { onSelectSession(s) }
                    setOnLongClickListener {
                        onDeleteSession(s)
                        true
                    }
                }
                box.addView(row)
            }
        }

        if (projects.isEmpty() && online) {
            box.addView(ctx.spacer(16))
            box.addView(ctx.makeLabel("Projects", 12f, UiPalette.muted, bold = true))
            box.addView(
                LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(ctx.dp(4), ctx.dp(10), ctx.dp(4), ctx.dp(10))
                    addView(
                        NavIconView(ctx, "plus", sizeDp = 15, color = UiPalette.accent),
                        LinearLayout.LayoutParams(ctx.dp(15), ctx.dp(15)).apply { marginEnd = ctx.dp(8) },
                    )
                    addView(ctx.makeLabel("Create a project", 13f, UiPalette.accent))
                    setOnClickListener { onOpenProjects() }
                },
            )
        }
    }

    fun renderProjectsTab(
        ctx: Context,
        box: LinearLayout,
        online: Boolean,
        projects: List<ProjectItem>,
        activeProjectId: String,
        onNewProject: (name: String, cwd: String, instructions: String, agent: String) -> Unit,
        onEditProject: (ProjectItem, name: String, cwd: String, instructions: String, agent: String) -> Unit,
        onSelectProject: (ProjectItem) -> Unit,
        onDeleteProject: (ProjectItem) -> Unit,
    ) {
        val topRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(
                TextView(ctx).apply {
                    text = "Projects"
                    textSize = 24f
                    setTextColor(UiPalette.text)
                    typeface = Typeface.SERIF
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            addView(
                ctx.makeButton("＋ New", UiPalette.white, UiPalette.ink) {
                    showProjectDialog(ctx, title = "New Project", existing = null, onSave = onNewProject)
                },
            )
        }
        box.addView(topRow)
        box.addView(ctx.spacer(12))

        if (!online) {
            val card = ctx.makeCard(UiPalette.surface)
            card.addView(ctx.makeLabel("Daemon offline — connect in Chat to load projects.", 13f, UiPalette.muted))
            box.addView(card)
            return
        }
        if (projects.isEmpty()) {
            val card = ctx.makeCard(UiPalette.surface)
            card.addView(ctx.makeLabel("No projects yet.", 14f, UiPalette.text, bold = true))
            card.addView(ctx.spacer(4))
            card.addView(ctx.makeLabel("Create a project to scope folder, instructions, default agent, and chats.", 13f, UiPalette.muted))
            box.addView(card)
            return
        }
        projects.forEach { proj ->
            val active = proj.id == activeProjectId
            val card = ctx.makeCard(if (active) UiPalette.surfaceAlt else UiPalette.surface).apply {
                setOnClickListener { onSelectProject(proj) }
                setOnLongClickListener { onDeleteProject(proj); true }
            }
            val header = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(
                    ctx.makeLabel(
                        proj.name + if (active) "  •" else "",
                        15f,
                        if (active) UiPalette.accent else UiPalette.text,
                        bold = true,
                    ),
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                val metaParts = buildList {
                    if (proj.defaultAgent.isNotBlank()) add(proj.defaultAgent)
                    add("${proj.sessionCount} chats")
                }.joinToString(" · ")
                addView(ctx.makeLabel(metaParts, 11f, UiPalette.muted, mono = true))
                addView(
                    ctx.makeLabel("  Edit", 12f, UiPalette.accent).apply {
                        setPadding(ctx.dp(6), ctx.dp(2), ctx.dp(2), ctx.dp(2))
                        setOnClickListener {
                            showProjectDialog(ctx, title = "Edit Project", existing = proj) { n, c, inst, ag ->
                                onEditProject(proj, n, c, inst, ag)
                            }
                        }
                    },
                )
            }
            card.addView(header)
            if (proj.cwd.isNotBlank()) {
                card.addView(ctx.spacer(3))
                val cwdLabel = if (proj.cwdExists) proj.cwd else "${proj.cwd} (missing)"
                card.addView(ctx.makeLabel(cwdLabel, 12f, if (proj.cwdExists) UiPalette.muted else UiPalette.amber, mono = true))
            }
            if (proj.instructions.isNotBlank()) {
                card.addView(ctx.spacer(3))
                card.addView(ctx.makeLabel(proj.instructions, 12f, UiPalette.muted).apply {
                    maxLines = 2
                    ellipsize = TextUtils.TruncateAt.END
                })
            }
            box.addView(card)
            box.addView(ctx.spacer(8))
        }
        box.addView(ctx.spacer(4))
        box.addView(ctx.makeLabel("Tap to open · Edit for cwd/instructions/agent · Long-press to remove.", 11f, UiPalette.muted))
    }

    fun renderPlannedTab(
        ctx: Context,
        box: LinearLayout,
        title: String,
        subtitle: String,
        taskId: String,
    ) {
        val wrap = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(ctx.dp(24), ctx.dp(48), ctx.dp(24), ctx.dp(24))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        }
        wrap.addView(TextView(ctx).apply {
            text = "✦"
            textSize = 28f
            setTextColor(UiPalette.accent)
            gravity = Gravity.CENTER
        })
        wrap.addView(ctx.spacer(10))
        wrap.addView(TextView(ctx).apply {
            text = title
            textSize = 24f
            setTextColor(UiPalette.text)
            typeface = Typeface.SERIF
            gravity = Gravity.CENTER
        })
        wrap.addView(ctx.spacer(8))
        wrap.addView(ctx.makeLabel(subtitle, 13f, UiPalette.muted).apply { gravity = Gravity.CENTER })
        wrap.addView(ctx.spacer(12))
        wrap.addView(
            ctx.makePillBadge("tasks-axi: $taskId", UiPalette.muted, UiPalette.surface),
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )
        box.addView(wrap)
    }

    fun renderSettingsHome(
        ctx: Context,
        box: LinearLayout,
        sections: List<Pair<String, List<SettingsNavRow>>>,
    ) {
        sections.forEachIndexed { sIdx, (sectionTitle, rows) ->
            if (sIdx > 0) box.addView(ctx.spacer(18))
            box.addView(
                ctx.makeLabel(sectionTitle, 12f, UiPalette.muted, bold = true).apply {
                    setPadding(ctx.dp(6), 0, ctx.dp(6), ctx.dp(8))
                },
            )
            val card = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                background = roundedBg(UiPalette.surface, ctx.dp(18).toFloat(), UiPalette.border, ctx.dp(1))
            }
            rows.forEachIndexed { rIdx, row ->
                val item = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(ctx.dp(16), ctx.dp(15), ctx.dp(14), ctx.dp(15))
                    isClickable = true
                    isFocusable = true
                    addView(
                        NavIconView(ctx, row.icon, sizeDp = 20, color = UiPalette.text),
                        LinearLayout.LayoutParams(ctx.dp(20), ctx.dp(20)).apply { marginEnd = ctx.dp(14) },
                    )
                    val textCol = LinearLayout(ctx).apply {
                        orientation = LinearLayout.VERTICAL
                        addView(ctx.makeLabel(row.title, 15f, UiPalette.text))
                        if (row.subtitle.isNotBlank()) {
                            addView(ctx.makeLabel(row.subtitle, 12f, UiPalette.muted))
                        }
                    }
                    addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(10) })
                    if (row.trailing.isNotBlank()) {
                        addView(
                            ctx.makeLabel(row.trailing, 12f, row.trailingColor).apply {
                                maxLines = 1
                                ellipsize = TextUtils.TruncateAt.END
                            },
                            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ctx.dp(6) },
                        )
                    }
                    addView(NavIconView(ctx, "chevron", sizeDp = 16, color = UiPalette.muted))
                    setOnClickListener { row.onClick() }
                }
                card.addView(item)
                if (rIdx < rows.lastIndex) {
                    card.addView(
                        android.view.View(ctx).apply {
                            setBackgroundColor(UiPalette.border)
                            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1).apply {
                                marginStart = ctx.dp(50)
                            }
                        },
                    )
                }
            }
            box.addView(card)
        }
        box.addView(ctx.spacer(16))
    }

    private fun showProjectDialog(
        ctx: Context,
        title: String,
        existing: ProjectItem?,
        onSave: (String, String, String, String) -> Unit,
    ) {
        val (dialog, root) = ctx.createBottomSheet(title)
        val scroll = ScrollView(ctx)
        val form = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        scroll.addView(form)
        root.addView(
            scroll,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT),
        )

        fun fieldInput(value: String, hint: String, multiLine: Boolean = false): EditText =
            EditText(ctx).apply {
                setText(value)
                this.hint = hint
                setTextColor(UiPalette.text)
                setHintTextColor(UiPalette.muted)
                textSize = 14f
                background = roundedBg(UiPalette.surface, ctx.dp(14).toFloat(), UiPalette.border, ctx.dp(1))
                setPadding(ctx.dp(14), ctx.dp(11), ctx.dp(14), ctx.dp(11))
                if (multiLine) {
                    isSingleLine = false
                    gravity = Gravity.TOP or Gravity.START
                    minLines = 3
                    maxLines = 5
                } else {
                    isSingleLine = true
                }
            }

        form.addView(ctx.makeLabel("Name", 12f, UiPalette.muted, bold = true))
        form.addView(ctx.spacer(5))
        val nameInput = fieldInput(existing?.name.orEmpty(), "e.g. Vayu")
        form.addView(nameInput)
        val errorLabel = ctx.makeLabel("Enter a project name.", 11f, UiPalette.accent).apply {
            visibility = android.view.View.GONE
            setPadding(ctx.dp(2), ctx.dp(4), 0, 0)
        }
        form.addView(errorLabel)
        form.addView(ctx.spacer(12))

        form.addView(ctx.makeLabel("Folder", 12f, UiPalette.muted, bold = true))
        form.addView(ctx.spacer(5))
        val cwdInput = fieldInput(existing?.cwd.orEmpty(), "Optional path (supports ~/…)")
        form.addView(cwdInput)
        form.addView(ctx.spacer(12))

        form.addView(ctx.makeLabel("Default agent", 12f, UiPalette.muted, bold = true))
        form.addView(ctx.spacer(6))
        val agentChoices = listOf("" to "Default", "codex" to "codex", "omp" to "omp", "claude" to "claude", "opencode" to "opencode", "agy" to "agy")
        var selectedAgent = existing?.defaultAgent.orEmpty().lowercase()
        val chipRow = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        lateinit var renderChips: () -> Unit
        renderChips = {
            chipRow.removeAllViews()
            agentChoices.forEach { (id, label) ->
                val active = id == selectedAgent
                val chip = TextView(ctx).apply {
                    text = label
                    textSize = 12f
                    setTextColor(if (active) UiPalette.ink else UiPalette.text)
                    typeface = if (active) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
                    background = roundedBg(
                        if (active) UiPalette.white else UiPalette.surfaceAlt,
                        ctx.dp(999).toFloat(),
                        if (active) Color.TRANSPARENT else UiPalette.border,
                        ctx.dp(1),
                    )
                    setPadding(ctx.dp(13), ctx.dp(7), ctx.dp(13), ctx.dp(7))
                    setOnClickListener {
                        selectedAgent = id
                        renderChips()
                    }
                }
                chipRow.addView(
                    chip,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = ctx.dp(7)
                    },
                )
            }
        }
        renderChips()
        form.addView(HorizontalScrollView(ctx).apply {
            isHorizontalScrollBarEnabled = false
            addView(chipRow)
        })
        form.addView(ctx.spacer(12))

        form.addView(ctx.makeLabel("Instructions", 12f, UiPalette.muted, bold = true))
        form.addView(ctx.spacer(5))
        val instInput = fieldInput(
            existing?.instructions.orEmpty(),
            "Context or rules prepended to every chat in this project",
            multiLine = true,
        )
        form.addView(instInput)
        form.addView(ctx.spacer(16))

        val cancelBtn = ctx.makeButton("Cancel", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            dialog.dismiss()
        }
        val saveBtn = ctx.makeButton(
            if (existing == null) "Create project" else "Save changes",
            UiPalette.white,
            UiPalette.ink,
        ) {
            val name = nameInput.text?.toString()?.trim().orEmpty()
            if (name.isEmpty()) {
                errorLabel.visibility = android.view.View.VISIBLE
                nameInput.requestFocus()
                return@makeButton
            }
            dialog.dismiss()
            onSave(
                name,
                cwdInput.text?.toString()?.trim().orEmpty(),
                instInput.text?.toString()?.trim().orEmpty(),
                selectedAgent,
            )
        }
        root.addView(ctx.makeSideBySide(cancelBtn, saveBtn, gapDp = 10, leftWeight = 0.42f, rightWeight = 0.58f))
        dialog.show()
    }
}
