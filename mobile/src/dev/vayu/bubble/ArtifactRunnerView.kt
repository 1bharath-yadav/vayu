package dev.vayu.bubble

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.Editable
import android.text.InputType
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/** Artifact runner UI: concept header, form fields, live format picker, output folder, and job card. */
object ArtifactRunnerView {
    fun renderRunner(
        ctx: Context,
        box: LinearLayout,
        artifact: ArtifactItem,
        selectedConceptId: String,
        selectedPresetId: String,
        presetDirty: Boolean,
        showAdvanced: Boolean,
        showVerboseLogs: Boolean,
        selectedActionId: String,
        paramsDraft: JSONObject,
        batchInputs: List<String>,
        outputDir: String,
        renameTemplate: String,
        projects: List<ProjectItem>,
        htmlMode: Boolean,
        customHtml: String?,
        httpUrl: String,
        errorText: String,
        activeJob: JobItem?,
        onOpenPanel: () -> Unit,
        onOpenMenu: () -> Unit,
        onSavePreset: () -> Unit,
        onToggleAdvanced: () -> Unit,
        onToggleVerboseLogs: () -> Unit,
        onFieldChanged: (String) -> Unit,
        onSelectAction: (String) -> Unit,
        onPickFile: (String) -> Unit,
        onWebViewPickFile: (reqId: String, accept: String, multi: Boolean) -> Unit,
        onWebViewRef: (WebView?) -> Unit,
        onRemoveBatchInput: (Int) -> Unit,
        onPickOutputFolder: () -> Unit,
        onOutputDirChanged: (String) -> Unit,
        onRenameTemplateChanged: (String) -> Unit,
        onRun: (String, JSONObject) -> Unit,
        onCancelJob: (String) -> Unit,
        formatsData: JSONObject? = null,
        formatsLoading: Boolean = false,
        formatsError: String = "",
        onFetchFormats: (() -> Unit)? = null,
        onSelectFormat: ((selector: String, isAudio: Boolean) -> Unit)? = null,
    ) {
        val activeConcept = ArtifactPanel.activeConcept(artifact, selectedConceptId)
        val hasConcepts = activeConcept != null
        val headerTitle = activeConcept?.optString("label")?.takeIf { it.isNotBlank() } ?: artifact.name
        // Clean unified header: Concepts drawer button (if any) + ⋮ overflow menu.
        val top = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(
                ctx.makeLabel(headerTitle, 19f, UiPalette.text, bold = true).apply {
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) },
            )
            if (hasConcepts) {
                addView(
                    ctx.makeCircleBtn("◫", 36, UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                        onOpenPanel()
                    },
                    LinearLayout.LayoutParams(ctx.dp(36), ctx.dp(36)).apply { marginEnd = ctx.dp(6) },
                )
            }
            addView(
                ctx.makeCircleBtn("⋮", 36, UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
                    onOpenMenu()
                },
            )
        }
        box.addView(top)
        var presetChip: TextView? = null
        var savePresetChip: TextView? = null
        val activePreset = activeConcept?.let { c ->
            ArtifactPanel.allPresetsFor(artifact, c)
                .firstOrNull { it.first.optString("id") == selectedPresetId }?.first
        }
        if (activeConcept != null) {
            box.addView(ctx.spacer(6))
            val metaRow = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
            if (activePreset != null) {
                val pText = if (presetDirty) "${activePreset.optString("label")} · edited" else activePreset.optString("label")
                val chip = ctx.makePillBadge(pText, if (presetDirty) UiPalette.amber else UiPalette.accent, UiPalette.surfaceAlt).apply {
                    setOnClickListener { onOpenPanel() }
                }
                presetChip = chip
                metaRow.addView(
                    chip,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = ctx.dp(8)
                    },
                )
            }
            val saveBtn = ctx.makePillBadge("Save preset", UiPalette.ink, UiPalette.white).apply {
                visibility = if (presetDirty || activePreset == null) View.VISIBLE else View.GONE
                setOnClickListener { onSavePreset() }
            }
            savePresetChip = saveBtn
            metaRow.addView(saveBtn)
            box.addView(HorizontalScrollView(ctx).apply {
                isHorizontalScrollBarEnabled = false
                addView(metaRow)
            })
        }
        // Update preset/save chips in-place on edits so EditText never loses focus.
        val handleFieldEdited: (String) -> Unit = { fid ->
            if (fid !in setOf("input", "output", "cwd", "url")) {
                if (activePreset != null) {
                    presetChip?.text = "${activePreset.optString("label")} · edited"
                    presetChip?.setTextColor(UiPalette.amber)
                }
                savePresetChip?.visibility = View.VISIBLE
            }
            onFieldChanged(fid)
        }
        box.addView(ctx.spacer(12))

        if (htmlMode && (httpUrl.isNotBlank() || !customHtml.isNullOrBlank())) {
            val wv = ArtifactWebView.build(ctx, artifact, customHtml.orEmpty(), httpUrl, onRun, onWebViewPickFile)
            onWebViewRef(wv)
            box.addView(wv, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
            return
        }
        onWebViewRef(null)

        // Scoped action selector (only shown when concept exposes multiple outputs/actions)
        val actions = ArtifactPanel.scopedActions(artifact, activeConcept)
        if (actions.size > 1) {
            val actRow = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
            actions.forEach { a ->
                val aid = a.optString("id")
                val lbl = a.optString("label", aid)
                val active = aid == selectedActionId
                val chip = TextView(ctx).apply {
                    text = lbl
                    textSize = 12f
                    setTextColor(if (active) UiPalette.ink else UiPalette.text)
                    typeface = if (active) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
                    background = roundedBg(
                        if (active) UiPalette.white else UiPalette.surface,
                        ctx.dp(999).toFloat(),
                        if (active) Color.TRANSPARENT else UiPalette.border,
                        ctx.dp(1),
                    )
                    setPadding(ctx.dp(14), ctx.dp(8), ctx.dp(14), ctx.dp(8))
                    setOnClickListener { onSelectAction(aid) }
                }
                actRow.addView(
                    chip,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = ctx.dp(8)
                    },
                )
            }
            box.addView(HorizontalScrollView(ctx).apply {
                isHorizontalScrollBarEnabled = false
                addView(actRow)
            })
            box.addView(ctx.spacer(12))
        }

        val scoped = ArtifactPanel.scopedFields(artifact, activeConcept)
        val hasBatch = ArtifactPanel.hasFileInput(artifact, activeConcept)
        val allActionsArr = artifact.manifestJson.optJSONArray("actions") ?: JSONArray()
        val curAct = (0 until allActionsArr.length())
            .mapNotNull { allActionsArr.optJSONObject(it) }
            .firstOrNull { it.optString("id") == selectedActionId }
            ?: actions.firstOrNull()
        val curActExt = curAct?.optString("output_ext").orEmpty()
        val curActBin = curAct?.optString("bin").orEmpty()
        val hasFileOut = hasBatch || curActExt.isNotBlank()
        // Hide the raw single `output` text field when the dedicated Output folder card is shown.
        val filtered = if (hasFileOut) scoped.filter { it.optString("id") != "output" } else scoped
        val coreFields = filtered.filter { it.optString("group") != "advanced" }
        val advFields = filtered.filter { it.optString("group") == "advanced" }
        if (coreFields.isNotEmpty()) {
            val formCard = ctx.makeCard(UiPalette.surface)
            coreFields.forEach { f ->
                renderField(ctx, formCard, f, paramsDraft, projects, onPickFile, handleFieldEdited)
                if (hasBatch && f.optString("id") == "input" && batchInputs.size > 1) {
                    renderBatchChips(ctx, formCard, batchInputs, onRemoveBatchInput)
                }
            }
            box.addView(formCard)
            box.addView(ctx.spacer(10))
        }
        val hasListFormats = (artifact.manifestJson.optJSONArray("actions") ?: JSONArray()).let { arr ->
            (0 until arr.length()).any { arr.optJSONObject(it)?.optString("id") == "list-formats" }
        }
        if (hasListFormats && onFetchFormats != null && onSelectFormat != null) {
            renderFormatsCard(
                ctx = ctx,
                box = box,
                selectedFormat = paramsDraft.optString("format", ""),
                formatsData = formatsData,
                loading = formatsLoading,
                errorText = formatsError,
                onFetch = onFetchFormats,
                onPick = onSelectFormat,
            )
            box.addView(ctx.spacer(10))
        }
        if (hasFileOut) {
            val curExt = curActExt.ifBlank { "out" }
            val isYtdlp = curActBin == "yt-dlp"
            val sampleInput = batchInputs.firstOrNull() ?: paramsDraft.optString("input").ifBlank { "clip.mp4" }
            val sampleStem = sampleInput.substringAfterLast('/').substringBeforeLast('.', sampleInput.substringAfterLast('/'))
            val samplePreset = selectedPresetId.ifBlank { selectedActionId }.lowercase().replace(Regex("[^a-z0-9_-]"), "-")
            val outCard = ctx.makeCard(UiPalette.surface)
            outCard.addView(ctx.makeLabel("Output folder", 12f, UiPalette.muted, bold = true))
            outCard.addView(ctx.spacer(4))
            val dirRow = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
            val dirInput = styledInput(ctx, outputDir, "/storage/emulated/0/Download/Vayu")
            dirInput.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) { onOutputDirChanged(s?.toString()?.trim().orEmpty()) }
            })
            dirRow.addView(dirInput, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
            dirRow.addView(ctx.makePillBadge("Folder", UiPalette.ink, UiPalette.white).apply { setOnClickListener { onPickOutputFolder() } })
            outCard.addView(dirRow)
            if (hasBatch) {
                outCard.addView(ctx.spacer(10))
                outCard.addView(ctx.makeLabel("Rename template", 12f, UiPalette.muted, bold = true))
                outCard.addView(ctx.spacer(4))
                val tplInput = styledInput(ctx, renameTemplate, "{stem}_{preset}.{ext}")
                val tplPreview = ctx.makeLabel("", 10.5f, UiPalette.mint, mono = true)
                fun updatePreview(raw: String) {
                    val t = raw.ifBlank { "{stem}_{preset}.{ext}" }
                    val rendered = t.replace("{name}", sampleInput.substringAfterLast('/'))
                        .replace("{stem}", sampleStem)
                        .replace("{preset}", samplePreset)
                        .replace("{index}", "001")
                        .replace("{ext}", curExt)
                    tplPreview.text = "→ $rendered"
                }
                updatePreview(renameTemplate)
                tplInput.addTextChangedListener(object : TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                    override fun afterTextChanged(s: Editable?) {
                        val v = s?.toString()?.trim().orEmpty()
                        updatePreview(v)
                        onRenameTemplateChanged(v)
                    }
                })
                outCard.addView(tplInput)
                outCard.addView(ctx.spacer(3))
                outCard.addView(tplPreview)
            } else if (isYtdlp) {
                outCard.addView(ctx.spacer(4))
                val shownDir = outputDir.ifBlank { "/storage/emulated/0/Download/Vayu" }
                outCard.addView(ctx.makeLabel("→ $shownDir/<title>.$curExt", 10.5f, UiPalette.mint, mono = true))
            }
            box.addView(outCard)
            box.addView(ctx.spacer(10))
        }
        if (advFields.isNotEmpty()) {
            val advBtn = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = roundedBg(UiPalette.surface, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
                setPadding(ctx.dp(14), ctx.dp(10), ctx.dp(14), ctx.dp(10))
                addView(
                    ctx.makeLabel("Advanced flags (${advFields.size})", 12.5f, UiPalette.text, bold = true),
                    LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                )
                addView(ctx.makeLabel(if (showAdvanced) "Hide ▴" else "Show ▾", 11.5f, UiPalette.accent, bold = true))
                setOnClickListener { onToggleAdvanced() }
            }
            box.addView(advBtn)
            if (showAdvanced) {
                box.addView(ctx.spacer(8))
                val advCard = ctx.makeCard(UiPalette.surface)
                advFields.forEach { f -> renderField(ctx, advCard, f, paramsDraft, projects, onPickFile, handleFieldEdited) }
                box.addView(advCard)
            }
            box.addView(ctx.spacer(12))
        }

        if (errorText.isNotBlank()) {
            box.addView(ctx.spacer(6))
            val eCard = ctx.makeCard(UiPalette.surface)
            eCard.addView(ctx.makeLabel(errorText, 12f, UiPalette.red))
            box.addView(eCard)
        }
        if (activeJob != null) {
            box.addView(ctx.spacer(10))
            ArtifactJobCard.render(ctx, box, activeJob, showVerboseLogs, onToggleVerboseLogs, onCancelJob)
        }
        box.addView(ctx.spacer(16))
    }

    private fun renderFormatsCard(
        ctx: Context,
        box: LinearLayout,
        selectedFormat: String,
        formatsData: JSONObject?,
        loading: Boolean,
        errorText: String,
        onFetch: () -> Unit,
        onPick: (selector: String, isAudio: Boolean) -> Unit,
    ) {
        val card = ctx.makeCard(UiPalette.surface)
        val top = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(
                ctx.makeLabel("Available formats", 12f, UiPalette.muted, bold = true),
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            addView(
                ctx.makePillBadge(
                    when {
                        loading -> "Loading…"
                        formatsData != null -> "Refresh"
                        else -> "Fetch formats"
                    },
                    if (loading) UiPalette.muted else UiPalette.ink,
                    if (loading) UiPalette.surfaceAlt else UiPalette.white,
                ).apply {
                    isEnabled = !loading
                    setOnClickListener { onFetch() }
                },
            )
        }
        card.addView(top)
        if (errorText.isNotBlank()) {
            card.addView(ctx.spacer(6))
            card.addView(ctx.makeLabel(errorText, 11.5f, UiPalette.red))
        }
        if (formatsData != null) {
            val title = formatsData.optString("title")
            if (title.isNotBlank()) {
                card.addView(ctx.spacer(6))
                card.addView(ctx.makeLabel(title, 11.5f, UiPalette.text, bold = true).apply {
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                })
            }
            fun chipRow(label: String, arr: JSONArray?, isAudio: Boolean) {
                if (arr == null || arr.length() == 0) return
                card.addView(ctx.spacer(8))
                card.addView(ctx.makeLabel(label, 10.5f, UiPalette.muted, bold = true))
                card.addView(ctx.spacer(4))
                val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    val sel = o.optString("selector")
                    val lbl = o.optString("label", sel)
                    val active = sel.isNotBlank() && sel == selectedFormat
                    row.addView(
                        TextView(ctx).apply {
                            text = lbl
                            textSize = 11.5f
                            setTextColor(if (active) UiPalette.ink else UiPalette.text)
                            typeface = if (active) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
                            background = roundedBg(
                                if (active) UiPalette.white else UiPalette.surfaceAlt,
                                ctx.dp(999).toFloat(),
                                if (active) Color.TRANSPARENT else UiPalette.border,
                                ctx.dp(1),
                            )
                            setPadding(ctx.dp(11), ctx.dp(6), ctx.dp(11), ctx.dp(6))
                            setOnClickListener { onPick(sel, isAudio) }
                        },
                        LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                            marginEnd = ctx.dp(6)
                        },
                    )
                }
                card.addView(HorizontalScrollView(ctx).apply {
                    isHorizontalScrollBarEnabled = false
                    addView(row)
                })
            }
            chipRow("VIDEO (merged with best audio)", formatsData.optJSONArray("video"), false)
            chipRow("AUDIO ONLY (saved as M4A)", formatsData.optJSONArray("audio"), true)
        } else if (!loading && errorText.isBlank()) {
            card.addView(ctx.spacer(4))
            card.addView(ctx.makeLabel("Tap Fetch formats to pick an exact video or audio stream, or run a preset directly.", 11f, UiPalette.muted))
        }
        box.addView(card)
    }

    private fun renderBatchChips(ctx: Context, card: LinearLayout, files: List<String>, onRemove: (Int) -> Unit) {
        card.addView(ctx.makeLabel("${files.size} files selected", 11f, UiPalette.accent, bold = true))
        card.addView(ctx.spacer(4))
        val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        files.forEachIndexed { idx, p ->
            val shortName = p.substringAfterLast('/')
            row.addView(
                ctx.makePillBadge("$shortName  ×", UiPalette.text, UiPalette.surfaceAlt).apply {
                    setOnClickListener { onRemove(idx) }
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginEnd = ctx.dp(6)
                },
            )
        }
        card.addView(HorizontalScrollView(ctx).apply {
            isHorizontalScrollBarEnabled = false
            addView(row)
        })
        card.addView(ctx.spacer(8))
    }

    private fun renderField(
        ctx: Context,
        card: LinearLayout,
        f: JSONObject,
        draft: JSONObject,
        projects: List<ProjectItem>,
        onPickFile: (String) -> Unit,
        onFieldChanged: (String) -> Unit,
    ) {
        val fid = f.optString("id")
        val label = f.optString("label", fid)
        val kind = f.optString("kind", "text")
        val def = f.optString("default", "")
        val hint = f.optString("hint", "")
        val required = f.optBoolean("required", false)
        if (!draft.has(fid) && def.isNotEmpty()) draft.put(fid, def)

        card.addView(ctx.makeLabel(label, 12f, UiPalette.muted, bold = true))
        card.addView(ctx.spacer(4))

        when (kind) {
            "toggle" -> {
                lateinit var pill: TextView
                fun paint() {
                    val on = draft.optString(fid, def).equals("true", ignoreCase = true)
                    pill.text = if (on) "On" else "Off"
                    pill.setTextColor(if (on) UiPalette.ink else UiPalette.muted)
                    pill.background = roundedBg(
                        if (on) UiPalette.white else UiPalette.surfaceAlt,
                        ctx.dp(999).toFloat(),
                        if (on) Color.TRANSPARENT else UiPalette.border,
                        ctx.dp(1),
                    )
                }
                pill = TextView(ctx).apply {
                    textSize = 12f
                    typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                    setPadding(ctx.dp(16), ctx.dp(7), ctx.dp(16), ctx.dp(7))
                    setOnClickListener {
                        val on = draft.optString(fid, def).equals("true", ignoreCase = true)
                        draft.put(fid, if (on) "" else "true")
                        paint()
                        onFieldChanged(fid)
                    }
                }
                paint()
                card.addView(pill, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            "select" -> {
                val opts = f.optJSONArray("options") ?: JSONArray()
                val list = buildList { for (i in 0 until opts.length()) add(opts.optString(i)) }
                val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
                lateinit var renderRow: () -> Unit
                renderRow = {
                    row.removeAllViews()
                    val cur = draft.optString(fid, def)
                    list.forEach { opt ->
                        val active = opt == cur
                        row.addView(
                            TextView(ctx).apply {
                                text = opt
                                textSize = 12f
                                setTextColor(if (active) UiPalette.ink else UiPalette.text)
                                typeface = if (active) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
                                background = roundedBg(
                                    if (active) UiPalette.white else UiPalette.surfaceAlt,
                                    ctx.dp(999).toFloat(),
                                    if (active) Color.TRANSPARENT else UiPalette.border,
                                    ctx.dp(1),
                                )
                                setPadding(ctx.dp(12), ctx.dp(6), ctx.dp(12), ctx.dp(6))
                                setOnClickListener {
                                    // Tapping an active optional select unsets the flag cleanly.
                                    draft.put(fid, if (active && !required) "" else opt)
                                    renderRow()
                                    onFieldChanged(fid)
                                }
                            },
                            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                                marginEnd = ctx.dp(6)
                            },
                        )
                    }
                }
                renderRow()
                card.addView(HorizontalScrollView(ctx).apply {
                    isHorizontalScrollBarEnabled = false
                    addView(row)
                })
            }
            "project" -> {
                val input = styledInput(ctx, draft.optString(fid, def), hint)
                if (projects.isNotEmpty()) {
                    val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
                    projects.filter { it.cwd.isNotBlank() }.forEach { proj ->
                        row.addView(
                            ctx.makePillBadge(proj.name, UiPalette.text, UiPalette.surfaceAlt).apply {
                                setOnClickListener {
                                    draft.put(fid, proj.cwd)
                                    input.setText(proj.cwd)
                                    onFieldChanged(fid)
                                }
                            },
                            LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                                marginEnd = ctx.dp(6)
                            },
                        )
                    }
                    card.addView(HorizontalScrollView(ctx).apply {
                        isHorizontalScrollBarEnabled = false
                        setPadding(0, 0, 0, ctx.dp(6))
                        addView(row)
                    })
                }
                bindWatcher(input, draft, fid) { onFieldChanged(fid) }
                card.addView(input)
            }
            "file" -> {
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                }
                val input = styledInput(ctx, draft.optString(fid, def), hint)
                bindWatcher(input, draft, fid) { onFieldChanged(fid) }
                row.addView(input, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
                row.addView(ctx.makePillBadge("Pick", UiPalette.ink, UiPalette.white).apply {
                    setOnClickListener { onPickFile(fid) }
                })
                card.addView(row)
            }
            else -> {
                val input = styledInput(ctx, draft.optString(fid, def), hint).apply {
                    if (kind == "number") {
                        inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
                    }
                }
                bindWatcher(input, draft, fid) { onFieldChanged(fid) }
                card.addView(input)
            }
        }
        card.addView(ctx.spacer(10))
    }

    internal fun styledInput(ctx: Context, value: String, hint: String): EditText = EditText(ctx).apply {
        setText(value)
        this.hint = hint
        setTextColor(UiPalette.text)
        setHintTextColor(UiPalette.muted)
        textSize = 13f
        isSingleLine = true
        background = roundedBg(UiPalette.bg, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
        setPadding(ctx.dp(12), ctx.dp(9), ctx.dp(12), ctx.dp(9))
    }

    private fun bindWatcher(input: EditText, draft: JSONObject, key: String, onFieldChanged: () -> Unit) {
        input.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                val next = s?.toString()?.trim().orEmpty()
                if (draft.optString(key, "") != next) {
                    draft.put(key, next)
                    onFieldChanged()
                }
            }
        })
    }

}
