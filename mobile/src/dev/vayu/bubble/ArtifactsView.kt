package dev.vayu.bubble

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/** Claude-style Artifacts gallery and bottom sheets (import, deps, preview, save preset, overflow). */
object ArtifactsView {
    private fun categoryIcon(cat: String, hasHtml: Boolean): String = when {
        hasHtml -> "code"
        cat.equals("Media", ignoreCase = true) -> "media"
        cat.equals("Audio", ignoreCase = true) -> "waveform"
        cat.equals("DevStack", ignoreCase = true) -> "code"
        else -> "doc"
    }

    fun renderGallery(
        ctx: Context,
        box: LinearLayout,
        online: Boolean,
        artifacts: List<ArtifactItem>,
        jobs: List<JobItem>,
        searchQuery: String,
        gridMode: Boolean,
        categoryFilter: String,
        onOpen: (ArtifactItem) -> Unit,
        onOpenImport: () -> Unit,
        onMakeYourOwn: () -> Unit,
        onDelete: (ArtifactItem) -> Unit,
        onCancelJob: (String) -> Unit,
        onRefresh: () -> Unit,
    ) {
        if (searchQuery.isBlank()) {
            // Bold Claude-style section title + "Make your own" CTA
            val headRow = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(ctx.dp(2), ctx.dp(4), ctx.dp(2), ctx.dp(12))
                addView(
                    TextView(ctx).apply {
                        text = "Artifacts"
                        textSize = 26f
                        setTextColor(UiPalette.text)
                        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                    },
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(ctx.makeButton("Make your own", UiPalette.white, UiPalette.ink) { onMakeYourOwn() })
            }
            box.addView(headRow)

            // Sleek Claude-inspired "Explore artifacts" banner card (opens Import/Share sheet)
            val banner = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = roundedBg(UiPalette.surface, ctx.dp(18).toFloat(), UiPalette.border, ctx.dp(1))
                setPadding(ctx.dp(16), ctx.dp(14), ctx.dp(14), ctx.dp(14))
                isClickable = true
                isFocusable = true
                addView(
                    NavIconView(ctx, "artifacts", sizeDp = 22, color = UiPalette.text),
                    LinearLayout.LayoutParams(ctx.dp(22), ctx.dp(22)).apply { marginEnd = ctx.dp(12) },
                )
                val tCol = LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(ctx.makeLabel("Import & share artifacts", 15f, UiPalette.text, bold = true))
                    addView(ctx.makeLabel("Add .vayu.json or sandboxed HTML tools", 11f, UiPalette.muted))
                }
                addView(tCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
                addView(NavIconView(ctx, "chevron", sizeDp = 16, color = UiPalette.muted))
                setOnClickListener { onOpenImport() }
            }
            box.addView(banner)
            box.addView(ctx.spacer(14))
        }

        if (!online) {
            val card = ctx.makeCard(UiPalette.surface)
            card.addView(ctx.makeLabel("Daemon offline — connect in Chat to load artifacts.", 13f, UiPalette.amber))
            box.addView(card)
            return
        }

        // Only show active running jobs strip while something is actually running
        val activeJobs = jobs.filter { it.status == "running" }
        if (activeJobs.isNotEmpty()) {
            val jCard = ctx.makeCard(UiPalette.surface)
            activeJobs.forEachIndexed { i, j ->
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(0, ctx.dp(4), 0, ctx.dp(4))
                    val info = LinearLayout(ctx).apply {
                        orientation = LinearLayout.VERTICAL
                        val pct = j.progressPct?.let { " · ${it.toInt()}%" }.orEmpty()
                        addView(ctx.makeLabel("${j.label}$pct", 13f, UiPalette.green, bold = true))
                        addView(ctx.makeLabel(j.statusLine.ifBlank { "running..." }, 11f, UiPalette.muted))
                    }
                    addView(info, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
                    addView(ctx.makePillBadge("Cancel", UiPalette.red, UiPalette.surfaceAlt).apply {
                        setOnClickListener { onCancelJob(j.id) }
                    })
                }
                jCard.addView(row)
                if (i < activeJobs.lastIndex) jCard.addView(ctx.makeHairline())
            }
            box.addView(jCard)
            box.addView(ctx.spacer(12))
        }

        val q = searchQuery.trim().lowercase()
        val filtered = artifacts.filter { art ->
            val catOk = categoryFilter == "all" || art.category.equals(categoryFilter, ignoreCase = true)
            val qOk = q.isEmpty() ||
                art.name.lowercase().contains(q) ||
                art.description.lowercase().contains(q) ||
                art.category.lowercase().contains(q) ||
                art.id.lowercase().contains(q)
            catOk && qOk
        }

        if (filtered.isEmpty()) {
            val msg = when {
                artifacts.isEmpty() -> "No artifacts reported — restart Termux vayu daemon."
                q.isNotEmpty() -> "No artifacts matching \"$searchQuery\"."
                else -> "No artifacts in $categoryFilter."
            }
            val empty = ctx.makeCard(UiPalette.surface)
            empty.addView(ctx.makeLabel(msg, 13f, UiPalette.muted))
            if (artifacts.isEmpty()) {
                empty.addView(ctx.spacer(8))
                empty.addView(ctx.makePillBadge("Refresh", UiPalette.text, UiPalette.surfaceAlt).apply {
                    setOnClickListener { onRefresh() }
                })
            }
            box.addView(empty)
            return
        }

        if (gridMode) {
            filtered.chunked(2).forEach { pair ->
                val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
                pair.forEachIndexed { idx, art ->
                    val tile = buildGridTile(ctx, art, onOpen, onDelete)
                    row.addView(
                        tile,
                        LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                            if (idx == 0) marginEnd = ctx.dp(10)
                        },
                    )
                }
                if (pair.size == 1) {
                    row.addView(View(ctx), LinearLayout.LayoutParams(0, 1, 1f))
                }
                box.addView(row)
                box.addView(ctx.spacer(10))
            }
        } else {
            filtered.forEach { art ->
                box.addView(buildListRow(ctx, art, onOpen, onDelete))
            }
        }
    }

    private fun buildListRow(
        ctx: Context,
        art: ArtifactItem,
        onOpen: (ArtifactItem) -> Unit,
        onDelete: (ArtifactItem) -> Unit,
    ): LinearLayout = LinearLayout(ctx).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(ctx.dp(2), ctx.dp(10), ctx.dp(2), ctx.dp(10))
        isClickable = true
        isFocusable = true

        // Claude-style double-framed dark icon thumbnail
        val thumb = FrameLayout(ctx).apply {
            background = roundedBg(UiPalette.surface, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
            layoutParams = LinearLayout.LayoutParams(ctx.dp(62), ctx.dp(46)).apply { marginEnd = ctx.dp(14) }
            val inner = FrameLayout(ctx).apply {
                background = roundedBg(UiPalette.surfaceAlt, ctx.dp(7).toFloat(), UiPalette.border, ctx.dp(1))
                addView(
                    NavIconView(ctx, categoryIcon(art.category, art.hasHtml), sizeDp = 18, color = UiPalette.muted),
                    FrameLayout.LayoutParams(ctx.dp(18), ctx.dp(18), Gravity.CENTER),
                )
            }
            addView(inner, FrameLayout.LayoutParams(ctx.dp(34), ctx.dp(34), Gravity.CENTER))
        }
        addView(thumb)

        val textCol = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            addView(ctx.makeLabel(art.name, 15f, UiPalette.text, bold = true).apply {
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
            })
            addView(ctx.spacer(2))
            val meta = buildList {
                add(art.category)
                if (art.hasHtml) add("HTML")
            }.joinToString(" · ")
            addView(ctx.makeLabel(meta, 12f, UiPalette.muted).apply { maxLines = 1 })
        }
        addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        setOnClickListener { onOpen(art) }
        if (art.source != "builtin") {
            setOnLongClickListener {
                onDelete(art)
                true
            }
        }
    }

    private fun buildGridTile(
        ctx: Context,
        art: ArtifactItem,
        onOpen: (ArtifactItem) -> Unit,
        onDelete: (ArtifactItem) -> Unit,
    ): LinearLayout = ctx.makeCard(UiPalette.surface).apply {
        val thumb = FrameLayout(ctx).apply {
            background = roundedBg(UiPalette.surfaceAlt, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
            addView(
                NavIconView(ctx, categoryIcon(art.category, art.hasHtml), sizeDp = 26, color = UiPalette.muted),
                FrameLayout.LayoutParams(ctx.dp(26), ctx.dp(26), Gravity.CENTER),
            )
        }
        addView(thumb, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ctx.dp(74)))
        addView(ctx.spacer(10))
        addView(ctx.makeLabel(art.name, 14f, UiPalette.text, bold = true).apply {
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        addView(ctx.spacer(2))
        addView(ctx.makeLabel(art.category, 11f, UiPalette.muted))
        setOnClickListener { onOpen(art) }
        if (art.source != "builtin") {
            setOnLongClickListener {
                onDelete(art)
                true
            }
        }
    }


    fun showPreviewSheet(
        ctx: Context,
        previewCmd: String,
        onApplyFlags: (String) -> Unit,
    ) {
        val (dialog, root) = ctx.createBottomSheet("Command Preview")
        var editing = false
        val readView = ctx.makeLabel(previewCmd.ifBlank { "(empty)" }, 12f, UiPalette.mint, mono = true)
        val editInput = EditText(ctx).apply {
            setText(previewCmd)
            setTextColor(UiPalette.mint)
            textSize = 12f
            typeface = Typeface.MONOSPACE
            background = roundedBg(UiPalette.bg, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
            setPadding(ctx.dp(12), ctx.dp(10), ctx.dp(12), ctx.dp(10))
            visibility = View.GONE
        }
        val card = ctx.makeCard(UiPalette.surface).apply {
            addView(readView)
            addView(editInput)
        }
        root.addView(card)
        root.addView(ctx.spacer(12))
        val copyBtn = ctx.makeButton("Copy", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            val txt = if (editing) editInput.text?.toString().orEmpty() else previewCmd
            ctx.copyToClipboard("command", txt)
        }
        lateinit var editBtn: TextView
        editBtn = ctx.makeButton("Edit", UiPalette.white, UiPalette.ink) {
            if (!editing) {
                editing = true
                readView.visibility = View.GONE
                editInput.visibility = View.VISIBLE
                editInput.requestFocus()
                editBtn.text = "Apply flags"
            } else {
                // Extract any trailing flags added after the base command into extra_flags.
                val edited = editInput.text?.toString()?.trim().orEmpty()
                val diff = if (edited.startsWith(previewCmd)) edited.removePrefix(previewCmd).trim() else edited
                dialog.dismiss()
                if (diff.isNotBlank()) onApplyFlags(diff)
            }
        }
        root.addView(ctx.makeSideBySide(copyBtn, editBtn, gapDp = 10, leftWeight = 0.45f, rightWeight = 0.55f))
        dialog.show()
    }

    fun showSavePresetSheet(
        ctx: Context,
        defaultName: String,
        defaultDescription: String = "",
        onSave: (name: String, description: String) -> Unit,
    ) {
        val (dialog, root) = ctx.createBottomSheet("Save Preset")
        root.addView(ctx.makeLabel("Name", 12f, UiPalette.muted, bold = true))
        root.addView(ctx.spacer(4))
        val nameInput = ArtifactRunnerView.styledInput(ctx, defaultName, "Preset name").apply { selectAll() }
        root.addView(nameInput)
        root.addView(ctx.spacer(10))
        root.addView(ctx.makeLabel("Description", 12f, UiPalette.muted, bold = true))
        root.addView(ctx.spacer(4))
        val descInput = ArtifactRunnerView.styledInput(ctx, defaultDescription, "What this preset does (optional)")
        root.addView(descInput)
        root.addView(ctx.spacer(14))
        val cancel = ctx.makeButton("Cancel", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { dialog.dismiss() }
        val save = ctx.makeButton("Save", UiPalette.white, UiPalette.ink) {
            val name = nameInput.text?.toString()?.trim().orEmpty()
            val desc = descInput.text?.toString()?.trim().orEmpty()
            if (name.isNotBlank()) {
                dialog.dismiss()
                onSave(name, desc)
            }
        }
        root.addView(ctx.makeSideBySide(cancel, save, gapDp = 10, leftWeight = 0.42f, rightWeight = 0.58f))
        dialog.show()
    }

    /** Bottom sheet showing each dependency, stated/detected version, live state, and per-binary Install action. */
    fun showDependenciesSheet(
        ctx: Context,
        artifact: ArtifactItem,
        binStatus: Map<String, Boolean>,
        detectedVersions: Map<String, String>,
        onInstallDep: (bin: String?) -> Unit,
    ) {
        val (dialog, root) = ctx.createBottomSheet("Deps")
        val card = ctx.makeCard(UiPalette.surface)
        if (binStatus.isEmpty()) {
            card.addView(ctx.makeLabel("No external binaries declared.", 13f, UiPalette.muted))
        } else {
            binStatus.entries.forEachIndexed { idx, (bin, ok) ->
                val requiredVer = artifact.requiredVersions[bin].orEmpty()
                val detectedVer = detectedVersions[bin].orEmpty()
                val hasScript = artifact.installCmds[bin]?.isNotBlank() == true
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(0, ctx.dp(8), 0, ctx.dp(8))
                    val info = LinearLayout(ctx).apply {
                        orientation = LinearLayout.VERTICAL
                        addView(ctx.makeLabel(bin, 14f, UiPalette.text, bold = true, mono = true))
                        val verText = buildList {
                            if (requiredVer.isNotBlank()) add("Requires $requiredVer")
                            if (detectedVer.isNotBlank()) add(detectedVer)
                        }.joinToString(" · ")
                        if (verText.isNotBlank()) {
                            addView(ctx.makeLabel(verText, 11f, UiPalette.muted).apply {
                                maxLines = 2
                                ellipsize = TextUtils.TruncateAt.END
                            })
                        }
                    }
                    addView(info, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
                    if (ok) {
                        addView(ctx.makePillBadge("Installed", UiPalette.green, UiPalette.bg))
                    } else if (hasScript) {
                        addView(ctx.makeButton("Install", UiPalette.white, UiPalette.ink) {
                            dialog.dismiss()
                            onInstallDep(bin)
                        })
                    } else {
                        addView(ctx.makePillBadge("No script", UiPalette.surfaceAlt, UiPalette.muted))
                    }
                }
                card.addView(row)
                if (idx < binStatus.size - 1) card.addView(ctx.makeHairline())
            }
        }
        root.addView(card)
        if (artifact.installHint.isNotBlank()) {
            root.addView(ctx.spacer(10))
            root.addView(ctx.makeLabel(artifact.installHint, 12f, UiPalette.muted))
        }
        root.addView(ctx.spacer(14))
        val anyMissing = binStatus.values.any { !it }
        val closeBtn = ctx.makeButton("Close", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { dialog.dismiss() }
        if (anyMissing && artifact.installCmd.isNotBlank()) {
            val instBtn = ctx.makeButton("Install all", UiPalette.white, UiPalette.ink) {
                dialog.dismiss()
                onInstallDep(null)
            }
            root.addView(ctx.makeSideBySide(closeBtn, instBtn, gapDp = 10, leftWeight = 0.4f, rightWeight = 0.6f))
        } else {
            root.addView(closeBtn)
        }
        dialog.show()
    }

    /** Claude-style overflow sheet for Artifacts (`Grid`/`List`, category filters, `Import`, `Refresh`). */
    fun showOverflowSheet(
        ctx: Context,
        gridMode: Boolean,
        categoryFilter: String,
        onSetGrid: (Boolean) -> Unit,
        onSetCategory: (String) -> Unit,
        onImport: () -> Unit,
        onRefresh: () -> Unit,
    ) {
        val (dialog, root) = ctx.createBottomSheet("Artifacts View")
        val card = ctx.makeCard(UiPalette.surface)
        fun optionRow(label: String, active: Boolean, onClick: () -> Unit) {
            val r = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(ctx.dp(6), ctx.dp(11), ctx.dp(6), ctx.dp(11))
                if (active) background = roundedBg(UiPalette.surfaceAlt, ctx.dp(10).toFloat())
                addView(ctx.makeLabel(label, 14f, if (active) UiPalette.white else UiPalette.text, bold = active), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                if (active) addView(ctx.makeLabel("✓", 14f, UiPalette.accent, bold = true))
                setOnClickListener {
                    dialog.dismiss()
                    onClick()
                }
            }
            card.addView(r)
        }
        optionRow("List view", !gridMode) { onSetGrid(false) }
        optionRow("Grid view", gridMode) { onSetGrid(true) }
        card.addView(ctx.makeHairline())
        listOf("all" to "All types", "Media" to "Media", "Audio" to "Audio", "DevStack" to "DevStack", "Utility" to "Utility").forEach { (id, lbl) ->
            optionRow(lbl, categoryFilter.equals(id, ignoreCase = true)) { onSetCategory(id) }
        }
        card.addView(ctx.makeHairline())
        optionRow("Import artifact", false) { onImport() }
        optionRow("Refresh", false) { onRefresh() }
        root.addView(card)
        dialog.show()
    }


    fun showImportSheet(ctx: Context, onImport: (manifestJson: String, html: String?) -> Unit) {
        val (dialog, root) = ctx.createBottomSheet("Import Artifact")
        val scroll = ScrollView(ctx)
        val form = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        scroll.addView(form)
        root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        fun multiInput(hint: String): EditText = EditText(ctx).apply {
            this.hint = hint
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            textSize = 12f
            typeface = Typeface.MONOSPACE
            gravity = Gravity.TOP or Gravity.START
            minLines = 5
            maxLines = 8
            background = roundedBg(UiPalette.surface, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
            setPadding(ctx.dp(12), ctx.dp(10), ctx.dp(12), ctx.dp(10))
        }

        form.addView(ctx.makeLabel("artifact.json manifest", 12f, UiPalette.muted, bold = true))
        form.addView(ctx.spacer(4))
        val mIn = multiInput("{\"id\":\"my-tool\",\"name\":\"...\",\"requires\":{\"bins\":[\"echo\"]},\"actions\":[...]}")
        form.addView(mIn)
        form.addView(ctx.spacer(10))
        form.addView(ctx.makeLabel("Optional ui.html (sandboxed WebView)", 12f, UiPalette.muted, bold = true))
        form.addView(ctx.spacer(4))
        val hIn = multiInput("Optional HTML/CSS/JS calling window.vayu.invoke(action, params)")
        form.addView(hIn)
        form.addView(ctx.spacer(8))
        form.addView(ctx.makeLabel("Only import bundles you trust. Check declared binaries and install scripts in Deps before running Install.", 11f, UiPalette.amber))
        form.addView(ctx.spacer(12))

        val cancelBtn = ctx.makeButton("Cancel", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { dialog.dismiss() }
        val saveBtn = ctx.makeButton("Import", UiPalette.white, UiPalette.ink) {
            val m = mIn.text?.toString()?.trim().orEmpty()
            if (m.isNotEmpty()) {
                dialog.dismiss()
                onImport(m, hIn.text?.toString()?.trim()?.takeIf { it.isNotEmpty() })
            }
        }
        root.addView(ctx.makeSideBySide(cancelBtn, saveBtn, gapDp = 10, leftWeight = 0.42f, rightWeight = 0.58f))
        dialog.show()
    }
}
