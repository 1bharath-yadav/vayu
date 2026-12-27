package dev.vayu.bubble

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.ViewGroup
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/**
 * Settings → Swarm (First Mate) configuration UI matching Vayu's warm-charcoal pill & card design.
 * Covers First Mate role/contract, supervision/calm mode, lane/project capacity, and crew dispatch profiles.
 */
object SwarmConfigView {
    private val AGENTS = listOf("codex", "claude", "omp", "opencode", "agy")
    private val EFFORTS = listOf("", "low", "medium", "high", "xhigh", "max")

    private fun firstmatePresetRules(): JSONArray = JSONArray().apply {
        put(JSONObject().apply {
            put("when", "Big multi-file feature, complex architecture, deep debugging, or heavy reasoning")
            put("agent", "codex")
            put("model", "")
            put("effort", "high")
            put("why", "High-reasoning model for architectural and multi-file work")
        })
        put(JSONObject().apply {
            put("when", "Frontend UI components, styling, themes, plugins, or visual design")
            put("agent", "agy")
            put("model", "Gemini Helium (High)")
            put("effort", "medium")
            put("why", "Strong visual/UI design iteration")
        })
        put(JSONObject().apply {
            put("when", "Fresh web context, online docs lookup, or external research")
            put("agent", "claude")
            put("model", "")
            put("effort", "low")
            put("why", "Fast grounded research & synthesis")
        })
        put(JSONObject().apply {
            put("when", "Narrow mechanical edit, typo fix, small test update, or file gathering")
            put("agent", "codex")
            put("model", "")
            put("effort", "low")
            put("why", "Fast, low-cost execution on small tasks")
        })
    }

    fun render(
        ctx: Context,
        box: LinearLayout,
        online: Boolean,
        draft: JSONObject,
        saving: Boolean,
        statusNote: String,
        statusColor: Int,
        onRerender: () -> Unit,
        onSave: (JSONObject) -> Unit,
        onReset: () -> Unit,
    ) {
        // Status strip
        if (!online) {
            val warn = ctx.makeCard(UiPalette.surface)
            warn.addView(ctx.makeLabel("Daemon offline — changes save locally until reconnected.", 12f, UiPalette.amber))
            box.addView(warn)
            box.addView(ctx.spacer(12))
        } else if (statusNote.isNotBlank()) {
            val note = ctx.makeCard(UiPalette.surface)
            note.addView(ctx.makeLabel(statusNote, 12f, statusColor))
            box.addView(note)
            box.addView(ctx.spacer(12))
        }

        // 1. First Mate & Delivery Contract
        sectionHeader(ctx, box, "First Mate & Contract")
        val fmCard = ctx.makeCard(UiPalette.surface)
        addChips(ctx, fmCard, draft, "role", "Role", listOf("firstmate", "captain", "solo"), "firstmate")
        addChips(ctx, fmCard, draft, "backend", "Runtime backend", listOf("auto", "herdr", "tmux"), "auto")
        addChips(ctx, fmCard, draft, "worktree_tool", "Worktree tool", listOf("auto", "git", "treehouse"), "auto")
        addChips(ctx, fmCard, draft, "default_agent", "Default crew agent", AGENTS, "omp")
        addChips(ctx, fmCard, draft, "default_delivery_mode", "Delivery mode", listOf("direct-PR", "local-only", "no-mistakes"), "direct-PR")
        addText(ctx, fmCard, draft, "branch_prefix", "Branch prefix", "fm/")
        addToggle(
            ctx, fmCard, draft, "default_yolo",
            "Standing auto-merge (yolo)",
            "Warning: allows merging without asking per task",
            danger = true,
            defaultVal = false,
        )
        box.addView(fmCard)
        box.addView(ctx.spacer(14))

        // 2. Supervision & Calm Mode
        sectionHeader(ctx, box, "Supervision & Calm")
        val supCard = ctx.makeCard(UiPalette.surface)
        addText(ctx, supCard, draft, "supervision_model", "Supervision model", "Optional model pin for watcher triage")
        addChips(ctx, supCard, draft, "supervision_effort", "Supervision effort", EFFORTS, "")
        addToggle(ctx, supCard, draft, "calm", "Calm mode", "Hide routine mid-turn chatter", defaultVal = false)
        addChips(ctx, supCard, draft, "calm_ship", "Calm sprite", listOf("boat", "spaceship"), "boat")
        addToggle(ctx, supCard, draft, "wait_no_turns", "Wait spends zero turns", "Keep idle watchers in deterministic scripts", defaultVal = true)
        addToggle(ctx, supCard, draft, "fast_wake", "Fast watcher wake", "Low-latency crew completion wakeups", defaultVal = true)
        addToggle(ctx, supCard, draft, "orphan_terminal_alarms", "Orphan terminal alarms", "Alert when a worker pane exits unexpectedly", defaultVal = true)
        box.addView(supCard)
        box.addView(ctx.spacer(14))

        // 3. Capacity & Limits
        sectionHeader(ctx, box, "Lane & Project Capacity")
        val capCard = ctx.makeCard(UiPalette.surface)
        addInt(ctx, capCard, draft, "max_workers", "Max concurrent workers (0 = auto)", 3)
        addInt(ctx, capCard, draft, "stall_sec", "Stall timeout (seconds)", 300)
        addInt(ctx, capCard, draft, "progress_sweep_sec", "Progress sweep cadence (seconds)", 120)
        addInt(ctx, capCard, draft, "min_avail_gb", "Min free RAM reserve (GB)", 2)
        addInt(ctx, capCard, draft, "min_disk_gb", "Min free disk reserve (GB)", 10)
        addInt(ctx, capCard, draft, "startup_memory_budget", "Startup memory budget (words)", 7500)

        capCard.addView(ctx.spacer(4))
        capCard.addView(ctx.makeLabel("Per-project caps", 12f, UiPalette.muted, bold = true))
        capCard.addView(ctx.spacer(4))
        val projCaps = draft.optJSONObject("project_capacity") ?: JSONObject().also { draft.put("project_capacity", it) }
        val keys = projCaps.keys().asSequence().toList().sorted()
        keys.forEach { k ->
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, ctx.dp(4), 0, ctx.dp(4))
                addView(ctx.makeLabel("$k  →  ${projCaps.optInt(k, 1)} max", 13f, UiPalette.text, mono = true), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                addView(ctx.makePillBadge("Remove", UiPalette.red, UiPalette.surfaceAlt).apply {
                    setOnClickListener {
                        projCaps.remove(k)
                        onRerender()
                    }
                })
            }
            capCard.addView(row)
        }
        val addProjRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, ctx.dp(6), 0, 0)
        }
        val pNameIn = styledInput(ctx, "", "repo name")
        val pCapIn = styledInput(ctx, "2", "cap").apply { inputType = InputType.TYPE_CLASS_NUMBER }
        addProjRow.addView(pNameIn, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(6) })
        addProjRow.addView(pCapIn, LinearLayout.LayoutParams(ctx.dp(60), ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ctx.dp(6) })
        addProjRow.addView(ctx.makePillBadge("Add", UiPalette.ink, UiPalette.white).apply {
            setOnClickListener {
                val name = pNameIn.text?.toString()?.trim().orEmpty()
                val cap = pCapIn.text?.toString()?.trim()?.toIntOrNull() ?: 1
                if (name.isNotEmpty() && cap > 0) {
                    projCaps.put(name, cap)
                    onRerender()
                }
            }
        })
        capCard.addView(addProjRow)
        box.addView(capCard)
        box.addView(ctx.spacer(14))

        // 4. Crew Dispatch Profiles (crew-dispatch.json parity)
        val dispHead = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(ctx.dp(4), 0, ctx.dp(4), ctx.dp(6))
            addView(ctx.makeLabel("Crew Dispatch Profiles", 12f, UiPalette.muted, bold = true), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(ctx.makePillBadge("Load presets", UiPalette.accent, UiPalette.surfaceAlt).apply {
                setOnClickListener {
                    draft.put("dispatch_rules", firstmatePresetRules())
                    onRerender()
                }
            })
        }
        box.addView(dispHead)

        val dispCard = ctx.makeCard(UiPalette.surface)
        addChips(ctx, dispCard, draft, "preferred_provider", "Preferred provider", listOf("") + AGENTS, "")
        addToggle(ctx, dispCard, draft, "shared_quota", "Shared quota budget", "Skip per-provider quota ranking", defaultVal = false)

        val rules = draft.optJSONArray("dispatch_rules") ?: JSONArray().also { draft.put("dispatch_rules", it) }
        if (rules.length() == 0) {
            dispCard.addView(ctx.spacer(6))
            dispCard.addView(ctx.makeLabel("No dispatch rules yet — tap Load presets or + Add rule.", 12f, UiPalette.muted))
        } else {
            for (i in 0 until rules.length()) {
                val rule = rules.optJSONObject(i) ?: continue
                dispCard.addView(ctx.spacer(10))
                val rBox = LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    background = roundedBg(UiPalette.surfaceAlt, ctx.dp(14).toFloat(), UiPalette.border, ctx.dp(1))
                    setPadding(ctx.dp(12), ctx.dp(10), ctx.dp(12), ctx.dp(10))
                }
                val rTop = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    addView(ctx.makeLabel("Rule ${i + 1}", 12f, UiPalette.accent, bold = true), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    addView(ctx.makePillBadge("Delete", UiPalette.red, UiPalette.surface).apply {
                        setOnClickListener {
                            val next = JSONArray()
                            for (j in 0 until rules.length()) if (j != i) next.put(rules.get(j))
                            draft.put("dispatch_rules", next)
                            onRerender()
                        }
                    })
                }
                rBox.addView(rTop)
                rBox.addView(ctx.spacer(6))
                addText(ctx, rBox, rule, "when", "When (task match)", "e.g. UI design, architecture, tests")
                addChips(ctx, rBox, rule, "agent", "Agent", AGENTS, "codex")
                addText(ctx, rBox, rule, "model", "Model override", "Optional exact model name")
                addChips(ctx, rBox, rule, "effort", "Effort", EFFORTS, "")
                addText(ctx, rBox, rule, "why", "Rationale", "Optional note for First Mate")
                dispCard.addView(rBox)
            }
        }
        dispCard.addView(ctx.spacer(10))
        dispCard.addView(ctx.makeButton("+ Add dispatch rule", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) {
            rules.put(JSONObject().apply {
                put("when", "")
                put("agent", draft.optString("default_agent", "codex").ifBlank { "codex" })
                put("model", "")
                put("effort", "medium")
                put("why", "")
            })
            onRerender()
        })
        box.addView(dispCard)
        box.addView(ctx.spacer(14))

        // Save / Reset footer
        val resetBtn = ctx.makeButton("Reset", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { onReset() }
        val saveBtn = ctx.makeButton(if (saving) "Saving…" else "Save configuration", UiPalette.white, UiPalette.ink) {
            if (!saving) onSave(JSONObject(draft.toString()))
        }
        box.addView(ctx.makeSideBySide(resetBtn, saveBtn, gapDp = 10, leftWeight = 0.34f, rightWeight = 0.66f))
        box.addView(ctx.spacer(8))
        box.addView(
            ctx.makeLabel(
                "Persisted to [swarm] in ~/.config/vayu/config.toml and injected automatically when role = firstmate.",
                11f,
                UiPalette.muted,
            ),
        )
        box.addView(ctx.spacer(12))
    }

    private fun sectionHeader(ctx: Context, box: LinearLayout, title: String) {
        box.addView(
            ctx.makeLabel(title, 12f, UiPalette.muted, bold = true).apply {
                setPadding(ctx.dp(4), 0, ctx.dp(4), ctx.dp(6))
            },
        )
    }

    private fun styledInput(ctx: Context, value: String, hint: String): EditText = EditText(ctx).apply {
        setText(value)
        this.hint = hint
        setTextColor(UiPalette.text)
        setHintTextColor(UiPalette.muted)
        textSize = 13f
        isSingleLine = true
        background = roundedBg(UiPalette.bg, ctx.dp(12).toFloat(), UiPalette.border, ctx.dp(1))
        setPadding(ctx.dp(12), ctx.dp(9), ctx.dp(12), ctx.dp(9))
    }

    private fun addText(ctx: Context, card: LinearLayout, d: JSONObject, key: String, label: String, hint: String) {
        card.addView(ctx.makeLabel(label, 12f, UiPalette.muted, bold = true))
        card.addView(ctx.spacer(4))
        val input = styledInput(ctx, d.optString(key, ""), hint)
        input.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                d.put(key, s?.toString()?.trim().orEmpty())
            }
        })
        card.addView(input)
        card.addView(ctx.spacer(10))
    }

    private fun addInt(ctx: Context, card: LinearLayout, d: JSONObject, key: String, label: String, fallback: Int) {
        card.addView(ctx.makeLabel(label, 12f, UiPalette.muted, bold = true))
        card.addView(ctx.spacer(4))
        val cur = if (d.has(key)) d.optInt(key, fallback) else fallback
        val input = styledInput(ctx, cur.toString(), fallback.toString()).apply {
            inputType = InputType.TYPE_CLASS_NUMBER
        }
        input.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                val n = s?.toString()?.trim()?.toIntOrNull()
                if (n != null && n >= 0) d.put(key, n)
            }
        })
        card.addView(input)
        card.addView(ctx.spacer(10))
    }

    private fun addChips(ctx: Context, card: LinearLayout, d: JSONObject, key: String, label: String, options: List<String>, fallback: String) {
        card.addView(ctx.makeLabel(label, 12f, UiPalette.muted, bold = true))
        card.addView(ctx.spacer(5))
        val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        lateinit var renderRow: () -> Unit
        renderRow = {
            row.removeAllViews()
            val cur = if (d.has(key)) d.optString(key, fallback) else fallback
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
        card.addView(HorizontalScrollView(ctx).apply {
            isHorizontalScrollBarEnabled = false
            addView(row)
        })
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
        defaultVal: Boolean = false,
    ) {
        val row = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, ctx.dp(6), 0, ctx.dp(6))
        }
        val col = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            addView(ctx.makeLabel(label, 13f, if (danger) UiPalette.amber else UiPalette.text, bold = danger))
            addView(ctx.makeLabel(subtitle, 11f, UiPalette.muted))
        }
        row.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
        val pill = TextView(ctx).apply {
            textSize = 11f
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            setPadding(ctx.dp(12), ctx.dp(5), ctx.dp(12), ctx.dp(5))
        }
        fun sync() {
            val on = if (d.has(key)) d.optBoolean(key, defaultVal) else defaultVal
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
        sync()
        val toggle = {
            val next = !(if (d.has(key)) d.optBoolean(key, defaultVal) else defaultVal)
            d.put(key, next)
            sync()
        }
        pill.setOnClickListener { toggle() }
        row.setOnClickListener { toggle() }
        row.addView(pill)
        card.addView(row)
        card.addView(ctx.makeHairline())
    }
}
