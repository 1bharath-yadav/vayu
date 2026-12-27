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
import org.json.JSONObject

/**
 * Settings → Live Providers UI matching Rune desktop `ui/settings_live.rs` feature-for-feature:
 * Live session controls, provider/model/thinking/duplex chips, frame & coordinate-grid options,
 * and `0600` API key setup saved to `~/.config/vayu/env` (values are never echoed back).
 */
object LiveSettingsView {
    private val GEMINI_MODELS = listOf(
        "gemini-4-live",
        "gemini-3.8-live",
        "gemini-3.1-flash-live-preview",
        "gemini-3.5-transcribe-live",
    )
    private val THINKING_LEVELS = listOf("minimal", "low", "medium", "high")
    private val API_KEYS = listOf(
        Triple("GEMINI_API_KEY", "Gemini Live (primary)", "Used by models/gemini-4-live & fallbacks"),
        Triple("VAYU_LIVE_API_KEY", "Live API key override", "Optional override taking priority over GEMINI_API_KEY"),
        Triple("OPENAI_API_KEY", "OpenAI Realtime (reserved)", "Saved for future OpenAI Realtime adapter"),
        Triple("SARVAM_API_KEY", "Sarvam Voice (STT/TTS)", "Used when Sarvam is selected in Voice & Audio"),
    )

    fun render(
        ctx: Context,
        box: LinearLayout,
        online: Boolean,
        running: Boolean,
        featureLiveWs: Boolean,
        draft: JSONObject,
        keys: JSONObject,
        saving: Boolean,
        statusNote: String,
        statusColor: Int,
        onRerender: () -> Unit,
        onRefresh: () -> Unit,
        onStart: () -> Unit,
        onStop: () -> Unit,
        onSave: (JSONObject) -> Unit,
        onSaveKey: (String, String) -> Unit,
        onClearKey: (String) -> Unit,
    ) {
        val provider = draft.optString("provider", "gemini").ifBlank { "gemini" }
        val model = draft.optString("model", "gemini-4-live").ifBlank { "gemini-4-live" }
        val thinking = draft.optString("thinking_level", "minimal").ifBlank { "minimal" }

        if (!online) {
            val warn = ctx.makeCard(UiPalette.surface)
            warn.addView(ctx.makeLabel("Daemon offline — connect in Device & Daemon to control Live sessions.", 12f, UiPalette.amber))
            box.addView(warn)
            box.addView(ctx.spacer(12))
        } else if (statusNote.isNotBlank()) {
            val note = ctx.makeCard(UiPalette.surface)
            note.addView(ctx.makeLabel(statusNote, 12f, statusColor))
            box.addView(note)
            box.addView(ctx.spacer(12))
        }

        // 1. Live Session Status card
        val statusCard = ctx.makeCard(UiPalette.surface)
        val topRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val dot = TextView(ctx).apply {
            text = "●"
            textSize = 14f
            setTextColor(if (running) UiPalette.green else UiPalette.muted)
            setPadding(0, 0, ctx.dp(8), 0)
        }
        val infoCol = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
        }
        val titleRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        titleRow.addView(ctx.makeLabel(
            if (running) "Live Session Running" else "Live Session Idle",
            14f,
            UiPalette.white,
            bold = true,
        ))
        titleRow.addView(LinearLayout(ctx).apply { layoutParams = LinearLayout.LayoutParams(ctx.dp(8), 1) })
        titleRow.addView(
            ctx.makePillBadge(
                if (featureLiveWs) "live-ws" else "no live-ws",
                if (featureLiveWs) UiPalette.green else UiPalette.accent,
                UiPalette.bg,
            ),
        )
        infoCol.addView(titleRow)
        infoCol.addView(ctx.makeLabel("$provider · $model · thinking=$thinking", 11f, UiPalette.muted))
        topRow.addView(dot)
        topRow.addView(infoCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        statusCard.addView(topRow)
        statusCard.addView(ctx.spacer(10))
        statusCard.addView(ctx.makeSideBySide(
            ctx.makeButton("Refresh", UiPalette.surfaceAlt, UiPalette.text, UiPalette.border) { onRefresh() },
            if (running) {
                ctx.makeButton("Stop", UiPalette.accent, UiPalette.white) { onStop() }
            } else {
                ctx.makeButton("Start", UiPalette.white, UiPalette.ink) { onStart() }
            },
        ))
        box.addView(statusCard)
        box.addView(ctx.spacer(14))

        // 2. Provider card
        sectionHeader(ctx, box, "Provider")
        val provCard = ctx.makeCard(UiPalette.surface)
        addChips(
            ctx, provCard, draft, "provider", "Active provider",
            listOf("gemini" to "Gemini Live (active)", "openai" to "OpenAI Realtime (reserved)"),
            "gemini",
            onRerender,
        )
        provCard.addView(ctx.spacer(4))
        provCard.addView(ctx.makeLabel(
            if (provider == "openai") {
                "OpenAI Realtime adapter is reserved behind RealtimeSession; Gemini Live is active today."
            } else {
                "Streams 16 kHz mic + 24 kHz audio + speech-gated JPEG frames with full-screen [0..1000] grid rulers."
            },
            11f,
            UiPalette.muted,
        ))
        box.addView(provCard)
        box.addView(ctx.spacer(14))

        // 3. Model & Streaming card
        sectionHeader(ctx, box, "Model & Streaming")
        val cfgCard = ctx.makeCard(UiPalette.surface)
        addToggle(
            ctx, cfgCard, draft, "enabled",
            "Enable live mode",
            "Persist live mode preference in ~/.config/vayu/config.toml",
            onRerender,
        )
        cfgCard.addView(ctx.makeHairline())
        addChips(
            ctx, cfgCard, draft, "model", "Model preset",
            GEMINI_MODELS.map { it to it },
            "gemini-4-live",
            onRerender,
        )
        addText(ctx, cfgCard, draft, "model", "Model ID (custom override)", "gemini-4-live", numeric = false)
        addChips(
            ctx, cfgCard, draft, "thinking_level", "Thinking level",
            THINKING_LEVELS.map { it to it },
            "minimal",
            onRerender,
        )
        addChips(
            ctx, cfgCard, draft, "duplex_mode", "Audio duplex mode",
            listOf("half_duplex" to "Half-duplex (safe default)", "full_duplex" to "Full-duplex (headphones/AEC)"),
            "half_duplex",
            onRerender,
        )
        cfgCard.addView(ctx.makeHairline())
        addToggle(
            ctx, cfgCard, draft, "proactive_video",
            "Proactive video (watch mode)",
            "Off = turn-gated frames only (lowest cost). On = idle dirty-gated 1 FPS",
            onRerender,
        )
        addToggle(
            ctx, cfgCard, draft, "coordinate_grid",
            "Coordinate grid overlay (0–1000)",
            "Burn 4-border ruler & post-click crosshair onto live frames and zoom patches",
            onRerender,
            defaultVal = true,
        )
        addText(ctx, cfgCard, draft, "max_frame_edge", "Max frame edge (px)", "1024", numeric = true)
        addText(ctx, cfgCard, draft, "jpeg_quality", "JPEG quality (30–100)", "75", numeric = true)
        addText(ctx, cfgCard, draft, "default_ttl_ms", "Overlay TTL ms (0 = persist)", "5000", numeric = true)
        addText(ctx, cfgCard, draft, "post_action_delay_ms", "Post-action frame delay (ms)", "200", numeric = true)
        cfgCard.addView(ctx.spacer(8))
        cfgCard.addView(ctx.makeButton(
            if (saving) "Saving…" else "Save Configuration",
            UiPalette.white,
            UiPalette.ink,
        ) {
            if (!saving) onSave(draft)
        })
        box.addView(cfgCard)
        box.addView(ctx.spacer(14))

        // 4. API Keys card (`0600` ~/.config/vayu/env)
        sectionHeader(ctx, box, "API Keys (~/.config/vayu/env)")
        val keysCard = ctx.makeCard(UiPalette.surface)
        API_KEYS.forEachIndexed { idx, (keyName, title, desc) ->
            if (idx > 0) keysCard.addView(ctx.makeHairline())
            val state = keys.optString(keyName, "missing")
            val headerRow = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, ctx.dp(6), 0, ctx.dp(2))
            }
            val titleCol = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
            titleCol.addView(ctx.makeLabel(title, 13f, UiPalette.text, bold = true))
            titleCol.addView(ctx.makeLabel(desc, 10.5f, UiPalette.muted))
            headerRow.addView(titleCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            val badge = when (state) {
                "env" -> ctx.makePillBadge("Env", UiPalette.green, UiPalette.bg)
                "env_file" -> ctx.makePillBadge("Saved 0600", UiPalette.mint, UiPalette.bg)
                else -> ctx.makePillBadge("Not set", UiPalette.muted, UiPalette.surfaceAlt)
            }
            headerRow.addView(badge)
            keysCard.addView(headerRow)

            val input = ctx.makeInput("", "Enter $keyName…", password = true)
            keysCard.addView(ctx.spacer(4))
            keysCard.addView(input, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            keysCard.addView(ctx.spacer(6))
            keysCard.addView(ctx.makeSideBySide(
                ctx.makeButton("Save", UiPalette.white, UiPalette.ink) {
                    val v = input.text?.toString()?.trim().orEmpty()
                    if (v.isNotEmpty()) {
                        input.setText("")
                        onSaveKey(keyName, v)
                    }
                },
                ctx.makeButton("Clear", UiPalette.surfaceAlt, UiPalette.accent, UiPalette.border) {
                    input.setText("")
                    onClearKey(keyName)
                },
            ))
            keysCard.addView(ctx.spacer(4))
        }
        box.addView(keysCard)
    }

    private fun sectionHeader(ctx: Context, box: LinearLayout, title: String) {
        box.addView(ctx.makeLabel(title.uppercase(), 10.5f, UiPalette.muted, bold = true).apply {
            setPadding(ctx.dp(4), 0, 0, ctx.dp(6))
        })
    }

    private fun addChips(
        ctx: Context,
        card: LinearLayout,
        draft: JSONObject,
        key: String,
        label: String,
        options: List<Pair<String, String>>,
        defaultVal: String,
        onRerender: () -> Unit,
    ) {
        card.addView(ctx.makeLabel(label, 11.5f, UiPalette.muted).apply { setPadding(0, ctx.dp(6), 0, ctx.dp(4)) })
        val cur = draft.optString(key, defaultVal).ifBlank { defaultVal }
        val hs = HorizontalScrollView(ctx).apply { isHorizontalScrollBarEnabled = false }
        val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        options.forEach { (id, text) ->
            val on = cur == id
            val chip = TextView(ctx).apply {
                this.text = text
                textSize = 12f
                typeface = if (on) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
                setTextColor(if (on) UiPalette.ink else UiPalette.text)
                background = roundedBg(
                    if (on) UiPalette.white else UiPalette.bg,
                    ctx.dp(999).toFloat(),
                    if (on) UiPalette.white else UiPalette.border,
                    ctx.dp(1),
                )
                setPadding(ctx.dp(12), ctx.dp(6), ctx.dp(12), ctx.dp(6))
                setOnClickListener {
                    draft.put(key, id)
                    onRerender()
                }
            }
            row.addView(chip, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                marginEnd = ctx.dp(6)
            })
        }
        hs.addView(row)
        card.addView(hs)
    }

    private fun addToggle(
        ctx: Context,
        card: LinearLayout,
        draft: JSONObject,
        key: String,
        title: String,
        desc: String,
        onRerender: () -> Unit,
        defaultVal: Boolean = false,
    ) {
        val on = draft.optBoolean(key, defaultVal)
        val row = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, ctx.dp(8), 0, ctx.dp(8))
            isClickable = true
            setOnClickListener {
                draft.put(key, !on)
                onRerender()
            }
        }
        val textCol = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        textCol.addView(ctx.makeLabel(title, 13f, UiPalette.text, bold = true))
        textCol.addView(ctx.makeLabel(desc, 11f, UiPalette.muted))
        row.addView(textCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(10) })
        row.addView(ctx.makePillBadge(
            if (on) "ON" else "OFF",
            if (on) UiPalette.bg else UiPalette.muted,
            if (on) UiPalette.green else UiPalette.surfaceAlt,
        ))
        card.addView(row)
    }

    private fun addText(
        ctx: Context,
        card: LinearLayout,
        draft: JSONObject,
        key: String,
        label: String,
        hint: String,
        numeric: Boolean,
    ) {
        card.addView(ctx.makeLabel(label, 11.5f, UiPalette.muted).apply { setPadding(0, ctx.dp(6), 0, ctx.dp(3)) })
        val cur = if (draft.has(key) && !draft.isNull(key)) draft.opt(key)?.toString().orEmpty() else ""
        val ed = EditText(ctx).apply {
            setText(cur)
            this.hint = hint
            setHintTextColor(UiPalette.muted)
            setTextColor(UiPalette.text)
            textSize = 13f
            isSingleLine = true
            inputType = if (numeric) InputType.TYPE_CLASS_NUMBER else InputType.TYPE_CLASS_TEXT
            background = roundedBg(UiPalette.bg, ctx.dp(10).toFloat(), UiPalette.border, ctx.dp(1))
            setPadding(ctx.dp(11), ctx.dp(8), ctx.dp(11), ctx.dp(8))
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    val v = s?.toString()?.trim().orEmpty()
                    if (numeric) {
                        v.toLongOrNull()?.let { draft.put(key, it) }
                    } else if (v.isNotEmpty()) {
                        draft.put(key, v)
                    }
                }
                override fun afterTextChanged(s: Editable?) {}
            })
        }
        card.addView(ed, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
}
