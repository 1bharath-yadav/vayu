package dev.vayu.bubble

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/**
 * Settings → Agents view matching Vayu's warm-charcoal pill & card UI/UX.
 * Exposes verified headless CLI options for codex, claude, omp, opencode, and agy.
 */
object AgentsView {
    private val AGY_MODEL_PRESETS = listOf(
        "Gemini Helium (High)",
        "Gemini Helium (Medium)",
        "Gemini Hydrogen (High)",
        "Gemini Hydrogen (Medium)",
    )

    fun render(
        ctx: Context,
        box: LinearLayout,
        online: Boolean,
        agentIds: List<String>,
        defaultAgent: String,
        selectedAgent: String,
        draft: JSONObject,
        saving: Boolean,
        statusNote: String,
        statusColor: Int,
        installPill: View,
        onSelectAgent: (String) -> Unit,
        onSetDefault: (String) -> Unit,
        onSave: (String, JSONObject) -> Unit,
        onReset: (String) -> Unit,
    ) {
        // Horizontal agent pill selector
        val chipRow = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        agentIds.forEach { id ->
            val selected = id == selectedAgent
            val isDefault = id == defaultAgent
            val chip = TextView(ctx).apply {
                text = if (isDefault) "$id  •" else id
                textSize = 13f
                setTextColor(
                    when {
                        selected -> UiPalette.ink
                        isDefault -> UiPalette.green
                        else -> UiPalette.text
                    },
                )
                typeface = if (selected || isDefault) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
                background = roundedBg(
                    if (selected) UiPalette.white else UiPalette.surface,
                    ctx.dp(999).toFloat(),
                    if (selected) Color.TRANSPARENT else UiPalette.border,
                    ctx.dp(1),
                )
                setPadding(ctx.dp(15), ctx.dp(8), ctx.dp(15), ctx.dp(8))
                setOnClickListener { onSelectAgent(id) }
            }
            chipRow.addView(
                chip,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginEnd = ctx.dp(8)
                },
            )
        }
        box.addView(
            HorizontalScrollView(ctx).apply {
                isHorizontalScrollBarEnabled = false
                addView(chipRow)
            },
        )
        box.addView(ctx.spacer(12))

        // Summary / default / install header card
        val rt = CatalogStore.runtimeById(selectedAgent)
        val isDefault = selectedAgent == defaultAgent
        val headerCard = ctx.makeCard(UiPalette.surface)
        val headRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            val info = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                addView(ctx.makeLabel(agentTitle(selectedAgent), 16f, UiPalette.text, bold = true))
                val meta = buildList {
                    if (rt != null) add("${rt.badge} · ${rt.size}")
                    add(if (isDefault) "Default agent" else "Click Set default to use")
                }.joinToString(" · ")
                addView(ctx.makeLabel(meta, 11f, if (isDefault) UiPalette.green else UiPalette.muted))
            }
            addView(info, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
            addView(installPill)
        }
        headerCard.addView(headRow)
        headerCard.addView(ctx.spacer(10))
        val defBtn = ctx.makeButton(
            if (isDefault) "Default  •" else "Set as default",
            if (isDefault) UiPalette.surfaceAlt else UiPalette.white,
            if (isDefault) UiPalette.green else UiPalette.ink,
            if (isDefault) UiPalette.border else Color.TRANSPARENT,
        ) {
            if (!isDefault) onSetDefault(selectedAgent)
        }
        headerCard.addView(defBtn)
        if (!online) {
            headerCard.addView(ctx.spacer(8))
            headerCard.addView(ctx.makeLabel("Daemon offline — changes save locally until reconnected.", 11f, UiPalette.amber))
        } else if (statusNote.isNotBlank()) {
            headerCard.addView(ctx.spacer(8))
            headerCard.addView(ctx.makeLabel(statusNote, 11f, statusColor))
        }
        box.addView(headerCard)
        box.addView(ctx.spacer(12))

        // Per-agent CLI options card
        box.addView(
            ctx.makeLabel("Options (${selectedAgent})", 12f, UiPalette.muted, bold = true).apply {
                setPadding(ctx.dp(4), 0, ctx.dp(4), ctx.dp(6))
            },
        )
        val optCard = ctx.makeCard(UiPalette.surface)
        when (selectedAgent) {
            "codex" -> renderCodex(ctx, optCard, draft)
            "omp" -> renderOmp(ctx, optCard, draft)
            "claude" -> renderClaude(ctx, optCard, draft)
            "opencode" -> renderOpencode(ctx, optCard, draft)
            "agy" -> renderAgy(ctx, optCard, draft)
        }
        box.addView(optCard)
        box.addView(ctx.spacer(14))

        // Bottom Save + Reset pills
        val resetBtn = ctx.makeButton("Reset", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            onReset(selectedAgent)
        }
        val saveBtn = ctx.makeButton(
            if (saving) "Saving…" else "Save configuration",
            UiPalette.white,
            UiPalette.ink,
        ) {
            if (!saving) onSave(selectedAgent, JSONObject(draft.toString()))
        }
        box.addView(ctx.makeSideBySide(resetBtn, saveBtn, gapDp = 10, leftWeight = 0.34f, rightWeight = 0.66f))
        box.addView(ctx.spacer(8))
        box.addView(
            ctx.makeLabel(
                "Persisted to ~/.config/vayu/config.toml on the daemon and applied live on the next turn.",
                11f,
                UiPalette.muted,
            ),
        )
        box.addView(ctx.spacer(12))
    }

    private fun agentTitle(id: String): String = when (id) {
        "agy" -> "agy · Google Antigravity"
        "codex" -> "codex · OpenAI Codex"
        "claude" -> "claude · Claude Code"
        "omp" -> "omp · Oh My Pi"
        "opencode" -> "opencode · OpenCode"
        else -> id
    }

    private fun renderCodex(ctx: Context, card: LinearLayout, d: JSONObject) {
        addText(ctx, card, d, "model", "Model", "e.g. o4-mini, gpt-5")
        addChips(ctx, card, d, "effort", "Effort", listOf("", "low", "medium", "high", "xhigh"))
        addChips(ctx, card, d, "sandbox", "Sandbox", listOf("", "read-only", "workspace-write", "danger-full-access"))
        addChips(ctx, card, d, "service_tier", "Service tier", listOf("", "fast", "flex"))
        addChips(ctx, card, d, "web_search", "Web search", listOf("", "disabled", "cached", "indexed", "live"))
        addChips(ctx, card, d, "reasoning_summary", "Reasoning summary", listOf("", "auto", "concise", "detailed", "none"))
        addChips(ctx, card, d, "verbosity", "Verbosity", listOf("", "low", "medium", "high"))
        addChips(ctx, card, d, "local_provider", "Local OSS provider", listOf("", "lmstudio", "ollama"))
        addText(ctx, card, d, "profile", "Profile", "Optional --profile name")
        addToggle(ctx, card, d, "ephemeral", "Ephemeral", "Don't persist CLI session files")
        addToggle(ctx, card, d, "approve_for_me", "Approve for me", "Auto-approve safe actions")
        addToggle(ctx, card, d, "no_read_memories", "Skip memories", "Pass --no-read-memories")
        addToggle(ctx, card, d, "no_subagents", "Disable subagents", "Pass --no-subagents")
        addToggle(ctx, card, d, "oss", "OSS mode", "Use local OSS provider")
        addToggle(
            ctx, card, d, "bypass_approvals_and_sandbox",
            "Bypass approvals & sandbox",
            "Warning: runs commands without prompts or sandbox",
            danger = true,
        )
        addListText(ctx, card, d, "extra_args", "Extra args", "Comma or space separated flags", spaceSplit = true)
    }

    private fun renderOmp(ctx: Context, card: LinearLayout, d: JSONObject) {
        addText(ctx, card, d, "model", "Model", "e.g. sonnet, openai/gpt-5.2")
        addChips(ctx, card, d, "thinking", "Thinking", listOf("", "off", "minimal", "low", "medium", "high", "xhigh", "max", "auto"))
        addChips(ctx, card, d, "approval_mode", "Approval mode", listOf("", "always-ask", "always-ask-cached", "write", "yolo"))
        addText(ctx, card, d, "profile", "Profile", "Isolated profile name")
        addText(ctx, card, d, "service_tier", "Service tier", "Optional OpenAI service tier")
        addText(ctx, card, d, "tools", "Tools", "Comma-separated tools (blank = default)")
        addText(ctx, card, d, "max_time", "Max time", "e.g. 120, 5m")
        addText(ctx, card, d, "max_cost", "Max cost (USD)", "e.g. 1.50", number = true)
        addText(ctx, card, d, "session_dir", "Session dir", "Optional --session-dir path")
        addToggle(ctx, card, d, "auto_approve", "Auto-approve", "Skip tool approval prompts", danger = true)
        addToggle(ctx, card, d, "print_thoughts", "Print thoughts", "Include thinking blocks in reply")
        addToggle(ctx, card, d, "no_session", "Ephemeral", "Pass --no-session")
        addToggle(ctx, card, d, "no_skills", "No skills", "Disable skill discovery")
        addToggle(ctx, card, d, "no_rules", "No rules", "Disable rules discovery")
        addToggle(ctx, card, d, "no_context_files", "No context files", "Skip AGENTS.md / CLAUDE.md")
        addToggle(ctx, card, d, "no_judge", "No external judge", "Keep judge calls on active provider")
        addToggle(ctx, card, d, "no_spotlight", "No external spotlight", "Keep Spotlight on active provider")
        addListText(ctx, card, d, "add_dirs", "Extra workspace dirs", "Comma-separated paths", spaceSplit = false)
        addListText(ctx, card, d, "extra_args", "Extra args", "Space-separated flags", spaceSplit = true)
    }

    private fun renderClaude(ctx: Context, card: LinearLayout, d: JSONObject) {
        addText(ctx, card, d, "model", "Model", "e.g. sonnet, opus, claude-sonnet-4-6")
        addText(ctx, card, d, "fallback_model", "Fallback model", "Optional fallback when overloaded")
        addChips(ctx, card, d, "effort", "Effort", listOf("", "low", "medium", "high", "xhigh", "max"))
        addChips(ctx, card, d, "permission_mode", "Permission mode", listOf("", "acceptEdits", "auto", "manual", "bypassPermissions"))
        addText(ctx, card, d, "max_budget_usd", "Max budget (USD)", "e.g. 2.00", number = true)
        addText(ctx, card, d, "tools", "Built-in tools", "default, \"\", or Bash,Edit,Read")
        addListText(ctx, card, d, "allowed_tools", "Allowed tools", "Comma-separated tool rules", spaceSplit = false)
        addListText(ctx, card, d, "disallowed_tools", "Disallowed tools", "Comma-separated tool rules", spaceSplit = false)
        addText(ctx, card, d, "append_system_prompt", "Append system prompt", "Optional extra instructions")
        addToggle(ctx, card, d, "bare", "Bare mode", "Skip hooks & settings discovery")
        addToggle(ctx, card, d, "disable_slash_commands", "Disable slash commands", "Disable skills & commands")
        addToggle(ctx, card, d, "no_session_persistence", "No session persistence", "Don't save CLI session to disk")
        addToggle(
            ctx, card, d, "dangerously_skip_permissions",
            "Skip all permission checks",
            "Warning: passes --dangerously-skip-permissions",
            danger = true,
        )
        addListText(ctx, card, d, "add_dirs", "Extra workspace dirs", "Comma-separated paths", spaceSplit = false)
        addListText(ctx, card, d, "extra_args", "Extra args", "Space-separated flags", spaceSplit = true)
    }

    private fun renderOpencode(ctx: Context, card: LinearLayout, d: JSONObject) {
        addText(ctx, card, d, "model", "Model", "provider/model#variant")
        addText(ctx, card, d, "agent", "Agent", "Optional --agent name")
        addChips(ctx, card, d, "format", "Output format", listOf("", "default", "json"))
        addChips(ctx, card, d, "log_level", "Log level", listOf("", "debug", "info", "warn", "error"))
        addToggle(ctx, card, d, "auto_approve", "Auto-approve", "Pass --auto for permissions", danger = true)
        addToggle(ctx, card, d, "thinking", "Show thinking", "Include thinking blocks")
        addToggle(ctx, card, d, "archived", "Archived session", "Keep scripted runs out of lists")
        addToggle(ctx, card, d, "standalone", "Standalone server", "Private server instead of shared daemon")
        addToggle(ctx, card, d, "worktree", "New git worktree", "Isolate session in a worktree")
        addListText(ctx, card, d, "extra_args", "Extra args", "Space-separated flags", spaceSplit = true)
    }

    private fun renderAgy(ctx: Context, card: LinearLayout, d: JSONObject) {
        val modelInput = addText(ctx, card, d, "model", "Model (exact display name)", "e.g. Gemini Helium (High)")
        // Quick model preset chips verified from `agy models`
        val presetRow = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        AGY_MODEL_PRESETS.forEach { preset ->
            val chip = TextView(ctx).apply {
                text = preset.replace("Gemini ", "")
                textSize = 11f
                setTextColor(UiPalette.text)
                background = roundedBg(UiPalette.surfaceAlt, ctx.dp(999).toFloat(), UiPalette.border, ctx.dp(1))
                setPadding(ctx.dp(10), ctx.dp(5), ctx.dp(10), ctx.dp(5))
                setOnClickListener {
                    d.put("model", preset)
                    modelInput.setText(preset)
                }
            }
            presetRow.addView(
                chip,
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginEnd = ctx.dp(6)
                },
            )
        }
        card.addView(
            HorizontalScrollView(ctx).apply {
                isHorizontalScrollBarEnabled = false
                setPadding(0, 0, 0, ctx.dp(10))
                addView(presetRow)
            },
        )
        addChips(ctx, card, d, "effort", "Effort", listOf("", "none", "low", "medium", "high", "xhigh", "max"))
        addChips(ctx, card, d, "mode", "Execution mode", listOf("", "accept-edits", "auto", "plan"))
        addChips(ctx, card, d, "output_format", "Output format", listOf("", "text", "json", "stream-json"))
        addText(ctx, card, d, "print_timeout", "Print timeout", "e.g. 0s, 120s, 3m")
        addText(ctx, card, d, "project", "Project", "Optional --project ID or name")
        addText(ctx, card, d, "agent", "Agent profile", "Optional --agent name")
        addToggle(ctx, card, d, "sandbox", "Sandbox", "Run with terminal restrictions")
        addToggle(ctx, card, d, "no_server", "Embedded server", "Pass --no-server (skip shared server)")
        addToggle(ctx, card, d, "disable_slash_commands", "Disable slash commands", "Disable skills & slash expansion")
        addToggle(
            ctx, card, d, "dangerously_skip_permissions",
            "Skip all permission checks",
            "Warning: passes --dangerously-skip-permissions",
            danger = true,
        )
        addListText(ctx, card, d, "add_dirs", "Extra workspace dirs", "Comma-separated paths", spaceSplit = false)
        addListText(ctx, card, d, "extra_args", "Extra args", "Space-separated flags", spaceSplit = true)
    }

    private fun addText(
        ctx: Context,
        card: LinearLayout,
        d: JSONObject,
        key: String,
        label: String,
        hint: String,
        number: Boolean = false,
    ): EditText {
        card.addView(ctx.makeLabel(label, 12f, UiPalette.muted, bold = true))
        card.addView(ctx.spacer(4))
        val input = EditText(ctx).apply {
            setText(d.optString(key, ""))
            this.hint = hint
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            textSize = 13f
            isSingleLine = true
            if (number) {
                inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
            }
            background = roundedBg(UiPalette.surfaceAlt, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
            setPadding(ctx.dp(12), ctx.dp(9), ctx.dp(12), ctx.dp(9))
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    d.put(key, s?.toString()?.trim().orEmpty())
                }
            })
        }
        card.addView(input)
        card.addView(ctx.spacer(10))
        return input
    }

    private fun addListText(
        ctx: Context,
        card: LinearLayout,
        d: JSONObject,
        key: String,
        label: String,
        hint: String,
        spaceSplit: Boolean,
    ) {
        val existing = d.optJSONArray(key)
        val joined = buildList {
            if (existing != null) {
                for (i in 0 until existing.length()) {
                    val v = existing.optString(i).trim()
                    if (v.isNotEmpty()) add(v)
                }
            }
        }.joinToString(if (spaceSplit) " " else ", ")
        card.addView(ctx.makeLabel(label, 12f, UiPalette.muted, bold = true))
        card.addView(ctx.spacer(4))
        val input = EditText(ctx).apply {
            setText(joined)
            this.hint = hint
            setTextColor(UiPalette.text)
            setHintTextColor(UiPalette.muted)
            textSize = 13f
            isSingleLine = true
            background = roundedBg(UiPalette.surfaceAlt, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
            setPadding(ctx.dp(12), ctx.dp(9), ctx.dp(12), ctx.dp(9))
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    val raw = s?.toString()?.trim().orEmpty()
                    val arr = JSONArray()
                    if (raw.isNotEmpty()) {
                        val parts = if (spaceSplit) raw.split(Regex("\\s+")) else raw.split(",")
                        parts.map { it.trim() }.filter { it.isNotEmpty() }.forEach { arr.put(it) }
                    }
                    d.put(key, arr)
                }
            })
        }
        card.addView(input)
        card.addView(ctx.spacer(10))
    }

    private fun addChips(
        ctx: Context,
        card: LinearLayout,
        d: JSONObject,
        key: String,
        label: String,
        options: List<String>,
    ) {
        card.addView(ctx.makeLabel(label, 12f, UiPalette.muted, bold = true))
        card.addView(ctx.spacer(5))
        val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        lateinit var renderRow: () -> Unit
        renderRow = {
            row.removeAllViews()
            val cur = d.optString(key, "")
            options.forEach { opt ->
                val active = opt == cur
                val chip = TextView(ctx).apply {
                    text = opt.ifBlank { "default" }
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
                        d.put(key, opt)
                        renderRow()
                    }
                }
                row.addView(
                    chip,
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        marginEnd = ctx.dp(6)
                    },
                )
            }
        }
        renderRow()
        card.addView(
            HorizontalScrollView(ctx).apply {
                isHorizontalScrollBarEnabled = false
                addView(row)
            },
        )
        card.addView(ctx.spacer(11))
    }

    private fun addToggle(
        ctx: Context,
        card: LinearLayout,
        d: JSONObject,
        key: String,
        label: String,
        subtitle: String,
        danger: Boolean = false,
    ) {
        val row = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, ctx.dp(6), 0, ctx.dp(6))
        }
        val textCol = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            addView(ctx.makeLabel(label, 13f, if (danger) UiPalette.amber else UiPalette.text, bold = danger))
            addView(ctx.makeLabel(subtitle, 11f, UiPalette.muted))
        }
        row.addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
        val pill = TextView(ctx).apply {
            textSize = 11f
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            setPadding(ctx.dp(12), ctx.dp(5), ctx.dp(12), ctx.dp(5))
        }
        fun syncPill() {
            val on = d.optBoolean(key, false)
            pill.text = if (on) "ON" else "OFF"
            pill.setTextColor(if (on) (if (danger) UiPalette.ink else UiPalette.bg) else UiPalette.muted)
            pill.background = roundedBg(
                when {
                    on && danger -> UiPalette.amber
                    on -> UiPalette.green
                    else -> UiPalette.surfaceAlt
                },
                ctx.dp(999).toFloat(),
                if (on) Color.TRANSPARENT else UiPalette.border,
                ctx.dp(1),
            )
        }
        syncPill()
        val toggle = {
            d.put(key, !d.optBoolean(key, false))
            syncPill()
        }
        pill.setOnClickListener { toggle() }
        row.setOnClickListener { toggle() }
        row.addView(pill)
        card.addView(row)
        card.addView(ctx.makeHairline())
    }
}
