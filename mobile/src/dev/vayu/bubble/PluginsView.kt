package dev.vayu.bubble

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

data class SkillsShResult(
    val id: String,
    val source: String,
    val skillId: String,
    val name: String,
    val installs: Long,
)

/**
 * Live Vercel Labs `skills.sh` discovery & direct GitHub raw `SKILL.md` fetcher (zero Node/npm).
 */
object SkillsShClient {
    fun search(query: String, limit: Int = 20): Pair<List<SkillsShResult>, String> {
        val q = query.trim()
        if (q.isEmpty()) return emptyList<SkillsShResult>() to ""
        return try {
            val encoded = URLEncoder.encode(q, "UTF-8")
            val url = URL("https://skills.sh/api/search?q=$encoded&limit=$limit")
            val conn = (url.openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = 6000
                readTimeout = 8000
                setRequestProperty("Accept", "application/json")
            }
            val code = conn.responseCode
            if (code !in 200..299) {
                return emptyList<SkillsShResult>() to "skills.sh HTTP $code"
            }
            val raw = conn.inputStream.bufferedReader().readText()
            val arr = JSONObject(raw).optJSONArray("skills") ?: return emptyList<SkillsShResult>() to ""
            val rows = buildList {
                for (i in 0 until arr.length()) {
                    val o = arr.optJSONObject(i) ?: continue
                    val id = o.optString("id")
                    val src = o.optString("source")
                    val sid = o.optString("skillId", o.optString("name"))
                    val name = o.optString("name", sid)
                    val installs = o.optLong("installs", 0L)
                    if (src.isNotBlank() && sid.isNotBlank()) {
                        add(SkillsShResult(id, src, sid, name, installs))
                    }
                }
            }
            rows to ""
        } catch (e: Exception) {
            emptyList<SkillsShResult>() to (e.message ?: "Network error")
        }
    }

    /** Fetch `SKILL.md` directly from GitHub raw across common layout conventions. */
    fun fetchSkillMarkdown(item: SkillsShResult): String? {
        if (!item.source.contains('/')) return null
        val candidates = mutableListOf<String>()
        for (branch in listOf("main", "master")) {
            candidates.add("https://raw.githubusercontent.com/${item.source}/$branch/skills/${item.skillId}/SKILL.md")
            candidates.add("https://raw.githubusercontent.com/${item.source}/$branch/${item.skillId}/SKILL.md")
            candidates.add("https://raw.githubusercontent.com/${item.source}/$branch/.agents/skills/${item.skillId}/SKILL.md")
            candidates.add("https://raw.githubusercontent.com/${item.source}/$branch/SKILL.md")
        }
        for (u in candidates) {
            val text = tryGetText(u)
            if (!text.isNullOrBlank()) return text
        }
        return null
    }

    private fun tryGetText(urlStr: String): String? = runCatching {
        val conn = (URL(urlStr).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = 5000
            readTimeout = 8000
        }
        if (conn.responseCode in 200..299) {
            val bytes = conn.inputStream.readBytes()
            if (bytes.size <= 128 * 1024) String(bytes, Charsets.UTF_8) else null
        } else {
            null
        }
    }.getOrNull()

    fun formatInstalls(n: Long): String = when {
        n >= 1_000_000L -> String.format("%.1fM", n / 1_000_000.0)
        n >= 1_000L -> String.format("%.1fk", n / 1_000.0)
        n > 0L -> "$n"
        else -> ""
    }
}

/**
 * Settings → Plugins → Skills view matching Vayu's warm-charcoal bottom-sheet & pill UI/UX.
 * Sections: Installed (Primary built-in + On-demand) · Discover (skills.sh) · Upload (file/folder).
 */
object PluginsView {
    fun render(
        ctx: Context,
        box: LinearLayout,
        online: Boolean,
        subTab: String,
        skills: List<SkillItem>,
        searchQuery: String,
        searchResults: List<SkillsShResult>,
        searchBusy: Boolean,
        searchError: String,
        installingSkillId: String,
        onSubTab: (String) -> Unit,
        onToggleSkill: (SkillItem, Boolean) -> Unit,
        onDeleteSkill: (SkillItem) -> Unit,
        onSearch: (String) -> Unit,
        onInstallRemote: (SkillsShResult) -> Unit,
        onPickFile: () -> Unit,
        onPickFolder: () -> Unit,
    ) {
        // Segmented 3-pill tab bar matching Setup & Models aesthetic
        val bar = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            background = roundedBg(UiPalette.surface, ctx.dp(999).toFloat(), UiPalette.border, ctx.dp(1))
            setPadding(ctx.dp(4), ctx.dp(4), ctx.dp(4), ctx.dp(4))
        }
        listOf("installed" to "Installed", "discover" to "Discover", "upload" to "Upload").forEach { (id, label) ->
            val on = subTab == id
            val tab = TextView(ctx).apply {
                text = label
                textSize = 13f
                gravity = Gravity.CENTER
                setTextColor(if (on) UiPalette.ink else UiPalette.muted)
                typeface = if (on) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
                background = if (on) roundedBg(UiPalette.white, ctx.dp(999).toFloat()) else null
                setPadding(ctx.dp(10), ctx.dp(8), ctx.dp(10), ctx.dp(8))
                setOnClickListener { onSubTab(id) }
            }
            bar.addView(tab, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        box.addView(bar)
        box.addView(ctx.spacer(14))

        if (!online && subTab == "installed") {
            val card = ctx.makeCard(UiPalette.surface)
            card.addView(ctx.makeLabel("Daemon offline — connect to manage and sync skills.", 13f, UiPalette.muted))
            box.addView(card)
            return
        }

        when (subTab) {
            "discover" -> renderDiscover(ctx, box, skills, searchQuery, searchResults, searchBusy, searchError, installingSkillId, onSearch, onInstallRemote)
            "upload" -> renderUpload(ctx, box, onPickFile, onPickFolder)
            else -> renderInstalled(ctx, box, skills, onToggleSkill, onDeleteSkill)
        }
    }

    private fun renderInstalled(
        ctx: Context,
        box: LinearLayout,
        skills: List<SkillItem>,
        onToggleSkill: (SkillItem, Boolean) -> Unit,
        onDeleteSkill: (SkillItem) -> Unit,
    ) {
        val primary = skills.filter { it.tier == "primary" }
        val onDemand = skills.filter { it.tier != "primary" }

        box.addView(ctx.makeLabel("Primary Skills (Built-in)", 12f, UiPalette.muted, bold = true).apply {
            setPadding(ctx.dp(4), 0, ctx.dp(4), ctx.dp(6))
        })
        val pCard = ctx.makeCard(UiPalette.surface)
        if (primary.isEmpty()) {
            pCard.addView(ctx.makeLabel("No built-in skills reported — update Termux vayu daemon.", 13f, UiPalette.amber))
        } else {
            primary.forEachIndexed { idx, s ->
                pCard.addView(buildSkillRow(ctx, s, onToggleSkill, onDeleteSkill))
                if (idx < primary.lastIndex) pCard.addView(ctx.makeHairline())
            }
        }
        box.addView(pCard)
        box.addView(ctx.spacer(16))

        box.addView(ctx.makeLabel("On-Demand Skills", 12f, UiPalette.muted, bold = true).apply {
            setPadding(ctx.dp(4), 0, ctx.dp(4), ctx.dp(6))
        })
        val dCard = ctx.makeCard(UiPalette.surface)
        if (onDemand.isEmpty()) {
            dCard.addView(ctx.makeLabel("No extra skills installed yet.", 13f, UiPalette.text))
            dCard.addView(ctx.spacer(3))
            dCard.addView(ctx.makeLabel("Search skills.sh in Discover or upload a SKILL.md file/folder.", 12f, UiPalette.muted))
        } else {
            onDemand.forEachIndexed { idx, s ->
                dCard.addView(buildSkillRow(ctx, s, onToggleSkill, onDeleteSkill))
                if (idx < onDemand.lastIndex) dCard.addView(ctx.makeHairline())
            }
        }
        box.addView(dCard)
        box.addView(ctx.spacer(10))
        box.addView(ctx.makeLabel(
            "Primary skills stay active when enabled. On-demand skills auto-load only when relevant to your prompt.",
            11f,
            UiPalette.muted,
        ))
    }

    private fun buildSkillRow(
        ctx: Context,
        skill: SkillItem,
        onToggleSkill: (SkillItem, Boolean) -> Unit,
        onDeleteSkill: (SkillItem) -> Unit,
    ): LinearLayout = LinearLayout(ctx).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(0, ctx.dp(10), 0, ctx.dp(10))
        val info = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            val titleRow = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                addView(ctx.makeLabel(skill.name, 14f, UiPalette.text, bold = true).apply {
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                if (skill.source != "builtin") {
                    addView(ctx.makeLabel(skill.source, 10f, UiPalette.muted, mono = true).apply {
                        setPadding(ctx.dp(6), 0, 0, 0)
                    })
                }
            }
            addView(titleRow)
            if (skill.description.isNotBlank()) {
                addView(ctx.spacer(2))
                addView(ctx.makeLabel(skill.description, 12f, UiPalette.muted).apply {
                    maxLines = 2
                    ellipsize = TextUtils.TruncateAt.END
                })
            }
            setOnClickListener { showSkillDetailSheet(ctx, skill, onToggleSkill, onDeleteSkill) }
        }
        addView(info, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(10) })
        val pill = TextView(ctx).apply {
            text = if (skill.enabled) "ON" else "OFF"
            textSize = 11f
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            setTextColor(if (skill.enabled) UiPalette.ink else UiPalette.muted)
            background = roundedBg(
                if (skill.enabled) UiPalette.green else UiPalette.surfaceAlt,
                ctx.dp(999).toFloat(),
                if (skill.enabled) Color.TRANSPARENT else UiPalette.border,
                ctx.dp(1),
            )
            setPadding(ctx.dp(13), ctx.dp(6), ctx.dp(13), ctx.dp(6))
            setOnClickListener { onToggleSkill(skill, !skill.enabled) }
        }
        addView(pill)
    }

    private fun renderDiscover(
        ctx: Context,
        box: LinearLayout,
        installed: List<SkillItem>,
        query: String,
        results: List<SkillsShResult>,
        busy: Boolean,
        error: String,
        installingId: String,
        onSearch: (String) -> Unit,
        onInstallRemote: (SkillsShResult) -> Unit,
    ) {
        val searchRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val input = EditText(ctx).apply {
            setText(query)
            hint = "Search skills.sh (android, react, git…)"
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            textSize = 14f
            isSingleLine = true
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            background = roundedBg(UiPalette.surface, ctx.dp(999).toFloat(), UiPalette.border, ctx.dp(1))
            setPadding(ctx.dp(16), ctx.dp(10), ctx.dp(16), ctx.dp(10))
            setOnEditorActionListener { _, _, _ ->
                onSearch(text?.toString().orEmpty())
                true
            }
        }
        searchRow.addView(input, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
        searchRow.addView(ctx.makeButton(if (busy) "…" else "Search", UiPalette.white, UiPalette.ink) {
            onSearch(input.text?.toString().orEmpty())
        })
        box.addView(searchRow)
        box.addView(ctx.spacer(12))

        if (error.isNotBlank()) {
            val c = ctx.makeCard(UiPalette.surface)
            c.addView(ctx.makeLabel(error, 13f, UiPalette.amber))
            box.addView(c)
            return
        }
        if (busy) {
            box.addView(ctx.makeLabel("Searching skills.sh…", 13f, UiPalette.muted).apply {
                setPadding(ctx.dp(6), ctx.dp(10), 0, 0)
            })
            return
        }
        if (results.isEmpty()) {
            val c = ctx.makeCard(UiPalette.surface)
            c.addView(ctx.makeLabel(
                if (query.isBlank()) "Powered by Vercel Labs skills.sh" else "No matching skills found.",
                14f,
                UiPalette.text,
                bold = true,
            ))
            c.addView(ctx.spacer(4))
            c.addView(ctx.makeLabel(
                "Query any topic (android, python, tailwind, git, postgres…) and install SKILL.md directly without Node/npm.",
                12f,
                UiPalette.muted,
            ))
            box.addView(c)
            return
        }

        val installedIds = installed.map { it.id.lowercase() }.toSet()
        val card = ctx.makeCard(UiPalette.surface)
        results.forEachIndexed { idx, item ->
            val slug = item.skillId.lowercase().replace(Regex("[^a-z0-9_-]"), "-").trim('-')
            val isInst = slug in installedIds || item.id.lowercase() in installedIds
            val isBusy = installingId == item.id
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, ctx.dp(10), 0, ctx.dp(10))
                val info = LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(ctx.makeLabel(item.name, 14f, UiPalette.text, bold = true).apply {
                        maxLines = 1
                        ellipsize = TextUtils.TruncateAt.END
                    })
                    val instTxt = SkillsShClient.formatInstalls(item.installs)
                    val meta = if (instTxt.isNotBlank()) "${item.source} · $instTxt installs" else item.source
                    addView(ctx.makeLabel(meta, 11f, UiPalette.muted, mono = true).apply {
                        maxLines = 1
                        ellipsize = TextUtils.TruncateAt.END
                    })
                }
                addView(info, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
                val btn = when {
                    isInst -> ctx.makePillBadge("Installed", UiPalette.green, UiPalette.surfaceAlt)
                    isBusy -> ctx.makePillBadge("Fetching…", UiPalette.accent, UiPalette.surfaceAlt)
                    else -> ctx.makeButton("Install", UiPalette.white, UiPalette.ink) { onInstallRemote(item) }
                }
                addView(btn)
            }
            card.addView(row)
            if (idx < results.lastIndex) card.addView(ctx.makeHairline())
        }
        box.addView(card)
    }

    private fun renderUpload(
        ctx: Context,
        box: LinearLayout,
        onPickFile: () -> Unit,
        onPickFolder: () -> Unit,
    ) {
        val fileCard = ctx.makeCard(UiPalette.surface).apply {
            setOnClickListener { onPickFile() }
        }
        fileCard.addView(ctx.makeLabel("Upload SKILL.md file", 15f, UiPalette.text, bold = true))
        fileCard.addView(ctx.spacer(4))
        fileCard.addView(ctx.makeLabel("Pick a single .md or .txt skill file from device storage.", 12f, UiPalette.muted))
        fileCard.addView(ctx.spacer(10))
        fileCard.addView(ctx.makeButton("Choose file", UiPalette.white, UiPalette.ink) { onPickFile() })
        box.addView(fileCard)
        box.addView(ctx.spacer(12))

        val dirCard = ctx.makeCard(UiPalette.surface).apply {
            setOnClickListener { onPickFolder() }
        }
        dirCard.addView(ctx.makeLabel("Upload skill folder", 15f, UiPalette.text, bold = true))
        dirCard.addView(ctx.spacer(4))
        dirCard.addView(ctx.makeLabel("Pick a local folder containing SKILL.md (or markdown docs).", 12f, UiPalette.muted))
        dirCard.addView(ctx.spacer(10))
        dirCard.addView(ctx.makeButton("Choose folder", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { onPickFolder() })
        box.addView(dirCard)
        box.addView(ctx.spacer(12))

        box.addView(ctx.makeLabel(
            "Uploaded skills are stored under ~/.local/state/vayu/skills/ as on-demand context (max 128 KB each).",
            11f,
            UiPalette.muted,
        ))
    }

    private fun showSkillDetailSheet(
        ctx: Context,
        skill: SkillItem,
        onToggleSkill: (SkillItem, Boolean) -> Unit,
        onDeleteSkill: (SkillItem) -> Unit,
    ) {
        val (dialog, root) = ctx.createBottomSheet(skill.name)
        val scroll = ScrollView(ctx)
        val body = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        scroll.addView(body)
        root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        val badgeRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(ctx.makePillBadge(
                if (skill.tier == "primary") "PRIMARY" else "ON-DEMAND",
                if (skill.tier == "primary") UiPalette.accent else UiPalette.mint,
                UiPalette.surface,
            ))
            addView(View(ctx).apply { layoutParams = LinearLayout.LayoutParams(ctx.dp(6), 1) })
            addView(ctx.makePillBadge(skill.source.uppercase(), UiPalette.muted, UiPalette.surface))
        }
        body.addView(badgeRow)
        body.addView(ctx.spacer(10))
        if (skill.description.isNotBlank()) {
            body.addView(ctx.makeLabel(skill.description, 13f, UiPalette.text))
            body.addView(ctx.spacer(8))
        }
        if (skill.promptRule.isNotBlank()) {
            val ruleCard = ctx.makeCard(UiPalette.surface)
            ruleCard.addView(ctx.makeLabel(skill.promptRule, 12f, UiPalette.muted, mono = true))
            body.addView(ruleCard)
            body.addView(ctx.spacer(8))
        }
        if (skill.path.isNotBlank()) {
            body.addView(ctx.makeLabel(skill.path, 11f, UiPalette.muted, mono = true))
            body.addView(ctx.spacer(12))
        }

        val toggleBtn = ctx.makeButton(
            if (skill.enabled) "Disable skill" else "Enable skill",
            if (skill.enabled) UiPalette.surfaceAlt else UiPalette.green,
            if (skill.enabled) UiPalette.text else UiPalette.ink,
            if (skill.enabled) UiPalette.border else Color.TRANSPARENT,
        ) {
            dialog.dismiss()
            onToggleSkill(skill, !skill.enabled)
        }
        if (skill.source == "builtin") {
            root.addView(toggleBtn)
        } else {
            val removeBtn = ctx.makeButton("Remove", UiPalette.surfaceAlt, UiPalette.red, UiPalette.border) {
                dialog.dismiss()
                onDeleteSkill(skill)
            }
            root.addView(ctx.makeSideBySide(removeBtn, toggleBtn, gapDp = 10, leftWeight = 0.38f, rightWeight = 0.62f))
        }
        dialog.show()
    }
}
