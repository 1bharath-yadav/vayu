package dev.vayu.bubble

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONObject

/**
 * Right-side slide-out panel mirroring `SidebarViews.buildDrawer()` at `Gravity.END`,
 * plus the Artifact Concepts Showcase page (where `Deps` lives).
 */
object ArtifactPanel {
    fun buildPanel(
        ctx: Context,
        widthPx: Int,
        contentRef: (LinearLayout) -> Unit,
        onClose: () -> Unit,
    ): LinearLayout {
        val panel = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(UiPalette.drawerBg)
            layoutParams = FrameLayout.LayoutParams(widthPx, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.END)
            isClickable = true
            isFocusable = true
        }
        val top = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ctx.dp(18), ctx.dp(16), ctx.dp(12), ctx.dp(10))
            addView(
                TextView(ctx).apply {
                    text = "Concepts"
                    textSize = 20f
                    setTextColor(UiPalette.text)
                    typeface = Typeface.SERIF
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
            )
            addView(ctx.makeCircleBtn("✕", 32, Color.TRANSPARENT, UiPalette.muted) { onClose() })
        }
        panel.addView(top)
        panel.addView(ctx.makeHairline())

        val scroll = ScrollView(ctx).apply {
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f)
        }
        val box = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(ctx.dp(14), ctx.dp(10), ctx.dp(14), ctx.dp(18))
        }
        contentRef(box)
        scroll.addView(box)
        panel.addView(scroll)
        return panel
    }

    fun concepts(art: ArtifactItem): List<JSONObject> {
        val arr = art.manifestJson.optJSONArray("concepts") ?: return emptyList()
        return buildList { for (i in 0 until arr.length()) arr.optJSONObject(i)?.let(::add) }
    }

    fun activeConcept(art: ArtifactItem, conceptId: String): JSONObject? {
        val list = concepts(art)
        if (list.isEmpty()) return null
        return list.firstOrNull { it.optString("id") == conceptId }
    }

    fun builtinPresets(concept: JSONObject?): List<JSONObject> {
        val arr = concept?.optJSONArray("presets") ?: return emptyList()
        return buildList { for (i in 0 until arr.length()) arr.optJSONObject(i)?.let(::add) }
    }

    fun savedPresetsFor(art: ArtifactItem, conceptId: String): List<JSONObject> =
        art.savedPresets.filter { it.optString("concept_id") == conceptId }

    fun allPresetsFor(art: ArtifactItem, concept: JSONObject?): List<Pair<JSONObject, Boolean>> {
        if (concept == null) return emptyList()
        val cid = concept.optString("id")
        val saved = savedPresetsFor(art, cid).map { it to true }
        val builtin = builtinPresets(concept).map { it to false }
        return saved + builtin
    }

    fun scopedActions(art: ArtifactItem, concept: JSONObject?): List<JSONObject> {
        val arr = art.manifestJson.optJSONArray("actions") ?: return emptyList()
        val all = buildList { for (i in 0 until arr.length()) arr.optJSONObject(i)?.let(::add) }
        val ids = concept?.optJSONArray("actions") ?: return all
        if (ids.length() == 0) return all
        val allow = buildSet { for (i in 0 until ids.length()) add(ids.optString(i)) }
        return all.filter { allow.contains(it.optString("id")) }.ifEmpty { all }
    }

    fun scopedFields(art: ArtifactItem, concept: JSONObject?): List<JSONObject> {
        val arr = art.manifestJson.optJSONArray("fields") ?: return emptyList()
        val all = buildList { for (i in 0 until arr.length()) arr.optJSONObject(i)?.let(::add) }
        val ids = concept?.optJSONArray("fields") ?: return all
        if (ids.length() == 0) return all
        val allow = buildSet { for (i in 0 until ids.length()) add(ids.optString(i)) }
        return all.filter { allow.contains(it.optString("id")) }
    }

    fun hasFileInput(art: ArtifactItem, concept: JSONObject?): Boolean =
        scopedFields(art, concept).any { it.optString("id") == "input" && it.optString("kind") == "file" }

    /** Load preset values into a fresh draft while preserving user-chosen paths/URLs. */
    fun buildPresetDraft(art: ArtifactItem, concept: JSONObject?, preset: JSONObject, existing: JSONObject): JSONObject {
        val next = JSONObject()
        listOf("input", "output", "cwd", "url").forEach { keep ->
            val v = existing.optString(keep, "")
            if (v.isNotBlank()) next.put(keep, v)
        }
        scopedFields(art, concept).forEach { f ->
            val fid = f.optString("id")
            if (f.optString("flag").isNotBlank() || f.optString("kind") == "extra_flags") {
                next.put(fid, "")
            }
        }
        val vals = preset.optJSONObject("values")
        vals?.keys()?.forEach { k -> next.put(k, vals.optString(k, "")) }
        return next
    }

    /** Unified overflow menu sheet for every artifact page (Showcase, Runner, HTML). */
    fun showMenuSheet(
        ctx: Context,
        artifact: ArtifactItem,
        htmlMode: Boolean,
        httpUrl: String,
        onOpenConcepts: (() -> Unit)? = null,
        onToggleHtmlMode: ((Boolean) -> Unit)? = null,
        onOpenBrowser: ((String) -> Unit)? = null,
        onOpenDeps: () -> Unit,
        onMakeYourOwn: () -> Unit,
        onDelete: (() -> Unit)? = null,
    ) {
        val (dialog, root) = ctx.createBottomSheet(artifact.name)
        val card = ctx.makeCard(UiPalette.surface)
        var needSep = false
        fun item(label: String, sub: String = "", tint: Int = UiPalette.text, onClick: () -> Unit) {
            if (needSep) card.addView(ctx.makeHairline())
            needSep = true
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(ctx.dp(6), ctx.dp(11), ctx.dp(6), ctx.dp(11))
                addView(ctx.makeLabel(label, 14f, tint, bold = true))
                if (sub.isNotBlank()) addView(ctx.makeLabel(sub, 11.5f, UiPalette.muted))
                setOnClickListener {
                    dialog.dismiss()
                    onClick()
                }
            }
            card.addView(row)
        }
        if (onOpenConcepts != null) {
            item("Concepts & Presets", "Switch mode or load saved presets") { onOpenConcepts() }
        }
        if (artifact.hasHtml && httpUrl.isNotBlank() && onOpenBrowser != null) {
            item("Open in Browser", "Launch live artifact UI in Chrome") { onOpenBrowser(httpUrl) }
        }
        if (artifact.hasHtml && onToggleHtmlMode != null) {
            item(
                if (htmlMode) "Switch to Native" else "Switch to HTML",
                if (htmlMode) "Open declarative form runner" else "Open interactive WebView UI",
            ) { onToggleHtmlMode(!htmlMode) }
        }
        item("Deps", "Check required tools and versions") { onOpenDeps() }
        item("Make your own", "Customize this artifact in Chat", tint = UiPalette.accent) { onMakeYourOwn() }
        if (artifact.source != "builtin" && onDelete != null) {
            item("Delete artifact", "Remove custom bundle from Vayu", tint = UiPalette.red) { onDelete() }
        }
        root.addView(card)
        dialog.show()
    }

    /** Clean concept showcase page shown when opening an artifact. */
    fun renderShowcase(
        ctx: Context,
        box: LinearLayout,
        artifact: ArtifactItem,
        onOpenConcept: (String) -> Unit,
        onOpenMenu: () -> Unit,
    ) {
        val top = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(
                ctx.makeLabel(artifact.name, 20f, UiPalette.text, bold = true).apply {
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                },
                LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) },
            )
            addView(ctx.makeCircleBtn("⋮", 36, UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { onOpenMenu() })
        }
        box.addView(top)
        box.addView(ctx.spacer(4))
        box.addView(ctx.makeLabel(artifact.category, 12f, UiPalette.muted))
        if (artifact.description.isNotBlank()) {
            box.addView(ctx.spacer(10))
            box.addView(ctx.makeLabel(artifact.description, 13f, UiPalette.muted))
        }
        box.addView(ctx.spacer(16))

        concepts(artifact).forEach { c ->
            val cid = c.optString("id")
            val totalPresets = builtinPresets(c).size + savedPresetsFor(artifact, cid).size
            val card = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = roundedBg(UiPalette.surface, ctx.dp(14).toFloat(), UiPalette.border, ctx.dp(1))
                setPadding(ctx.dp(16), ctx.dp(14), ctx.dp(14), ctx.dp(14))
                val col = LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(ctx.makeLabel(c.optString("label", cid), 15f, UiPalette.text, bold = true))
                    val desc = c.optString("description")
                    if (desc.isNotBlank()) {
                        addView(ctx.spacer(3))
                        addView(ctx.makeLabel(desc, 12f, UiPalette.muted).apply {
                            maxLines = 2
                            ellipsize = TextUtils.TruncateAt.END
                        })
                    }
                    if (totalPresets > 0) {
                        addView(ctx.spacer(5))
                        addView(ctx.makeLabel("$totalPresets presets", 11f, UiPalette.accent, bold = true))
                    }
                }
                addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(10) })
                addView(ctx.makeLabel("›", 20f, UiPalette.muted))
                setOnClickListener { onOpenConcept(cid) }
            }
            box.addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = ctx.dp(10)
            })
        }
        box.addView(ctx.spacer(14))
    }

    fun renderContent(
        ctx: Context,
        box: LinearLayout,
        artifact: ArtifactItem,
        selectedConceptId: String,
        selectedPresetId: String,
        presetDirty: Boolean,
        onSelectConcept: (String) -> Unit,
        onLoadPreset: (concept: JSONObject, preset: JSONObject) -> Unit,
        onDeleteSavedPreset: (conceptId: String, presetId: String) -> Unit,
        onMakeYourOwn: () -> Unit,
    ) {
        box.removeAllViews()
        box.addView(ctx.makeLabel(artifact.name, 14f, UiPalette.text, bold = true).apply {
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        box.addView(ctx.makeLabel(artifact.category, 11f, UiPalette.muted))
        box.addView(ctx.spacer(12))

        val conceptList = concepts(artifact)
        val curConcept = activeConcept(artifact, selectedConceptId) ?: conceptList.firstOrNull()
        if (conceptList.isNotEmpty()) {
            box.addView(ctx.makeLabel("MENU", 11f, UiPalette.muted, bold = true))
            box.addView(ctx.spacer(6))
            conceptList.forEach { c ->
                val cid = c.optString("id")
                val active = curConcept?.optString("id") == cid
                val pCount = builtinPresets(c).size + savedPresetsFor(artifact, cid).size
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    background = roundedBg(
                        if (active) UiPalette.surfaceAlt else Color.TRANSPARENT,
                        ctx.dp(12).toFloat(),
                        if (active) UiPalette.border else Color.TRANSPARENT,
                        ctx.dp(1),
                    )
                    setPadding(ctx.dp(12), ctx.dp(10), ctx.dp(12), ctx.dp(10))
                    val info = LinearLayout(ctx).apply {
                        orientation = LinearLayout.VERTICAL
                        addView(ctx.makeLabel(c.optString("label", cid), 13.5f, if (active) UiPalette.white else UiPalette.text, bold = active))
                        val desc = c.optString("description")
                        if (desc.isNotBlank()) {
                            addView(ctx.makeLabel(desc, 11f, UiPalette.muted).apply {
                                maxLines = 1
                                ellipsize = TextUtils.TruncateAt.END
                            })
                        }
                    }
                    addView(info, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
                    if (pCount > 0) {
                        addView(ctx.makeLabel("$pCount", 11f, if (active) UiPalette.accent else UiPalette.muted, bold = active, mono = true))
                    }
                    setOnClickListener { onSelectConcept(cid) }
                }
                box.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = ctx.dp(4)
                })
            }
        }

        val pList = allPresetsFor(artifact, curConcept)
        if (curConcept != null && pList.isNotEmpty()) {
            val cid = curConcept.optString("id")
            box.addView(ctx.spacer(12))
            box.addView(ctx.makeHairline())
            box.addView(ctx.spacer(12))
            box.addView(ctx.makeLabel("PRESETS", 11f, UiPalette.muted, bold = true))
            box.addView(ctx.spacer(6))
            pList.forEach { (p, isSaved) ->
                val pid = p.optString("id")
                val active = pid == selectedPresetId
                val vals = p.optJSONObject("values")
                val summary = buildString {
                    vals?.keys()?.asSequence()?.take(4)?.forEachIndexed { idx, k ->
                        if (idx > 0) append(" · ")
                        append("$k=${vals.optString(k)}")
                    }
                }
                val card = LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    background = roundedBg(
                        if (active) UiPalette.surfaceAlt else UiPalette.surface,
                        ctx.dp(12).toFloat(),
                        if (active) UiPalette.accent else UiPalette.border,
                        ctx.dp(1),
                    )
                    setPadding(ctx.dp(12), ctx.dp(10), ctx.dp(12), ctx.dp(10))
                    val head = LinearLayout(ctx).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                        addView(
                            ctx.makeLabel(p.optString("label", pid), 13f, if (active) UiPalette.white else UiPalette.text, bold = true),
                            LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                        )
                        if (isSaved && !active) {
                            addView(ctx.makePillBadge("Saved", UiPalette.mint, UiPalette.bg))
                        } else if (active) {
                            addView(
                                ctx.makePillBadge(
                                    if (presetDirty) "Edited" else "Loaded",
                                    if (presetDirty) UiPalette.amber else UiPalette.accent,
                                    UiPalette.bg,
                                ),
                            )
                        }
                    }
                    addView(head)
                    val desc = p.optString("description")
                    if (desc.isNotBlank()) {
                        addView(ctx.spacer(2))
                        addView(ctx.makeLabel(desc, 11f, UiPalette.muted))
                    } else if (isSaved) {
                        addView(ctx.spacer(2))
                        addView(ctx.makeLabel("Long-press to delete", 10.5f, UiPalette.muted))
                    }
                    if (summary.isNotBlank()) {
                        addView(ctx.spacer(4))
                        addView(ctx.makeLabel(summary, 10f, UiPalette.mint, mono = true).apply {
                            maxLines = 2
                            ellipsize = TextUtils.TruncateAt.END
                        })
                    }
                    setOnClickListener { onLoadPreset(curConcept, p) }
                    if (isSaved) {
                        setOnLongClickListener {
                            onDeleteSavedPreset(cid, pid)
                            true
                        }
                    }
                }
                box.addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = ctx.dp(8)
                })
            }
        }

        box.addView(ctx.spacer(12))
        box.addView(ctx.makeHairline())
        box.addView(ctx.spacer(12))
        box.addView(ctx.makeButton("Make your own", UiPalette.surfaceAlt, UiPalette.accent, UiPalette.border) { onMakeYourOwn() })
    }
}
