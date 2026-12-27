package dev.vayu.bubble

import android.app.Dialog
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/**
 * ChatGPT-style hairline settings rows and dark rounded bottom-sheet pickers.
 * Replaces cramped side-by-side Android Spinners with clean full-width choices.
 */
fun Context.makeSettingRow(
    label: String,
    value: String,
    valueColor: Int = UiPalette.text,
    showChevron: Boolean = true,
    onClick: (() -> Unit)? = null,
): LinearLayout = LinearLayout(this).apply {
    orientation = LinearLayout.HORIZONTAL
    gravity = Gravity.CENTER_VERTICAL
    setPadding(0, dp(10), 0, dp(10))
    addView(
        makeLabel(label, 14f, UiPalette.text, bold = false),
        LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 0.36f),
    )
    val right = LinearLayout(this@makeSettingRow).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.END or Gravity.CENTER_VERTICAL
        val v = makeLabel(value, 13f, valueColor).apply {
            setSingleLine(true)
            ellipsize = android.text.TextUtils.TruncateAt.END
            gravity = Gravity.END
        }
        addView(v, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        if (showChevron) {
            addView(makeLabel("  ›", 16f, UiPalette.muted))
        }
    }
    addView(right, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 0.64f))
    if (onClick != null) setOnClickListener { onClick() }
}

fun Context.makeHairline(): View = View(this).apply {
    setBackgroundColor(UiPalette.border)
    layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(1))
}

internal fun Context.createBottomSheet(title: String): Pair<Dialog, LinearLayout> {
    val dialog = Dialog(this)
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    val root = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = roundedBg(UiPalette.bg, dp(24).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(18), dp(10), dp(18), dp(22))
        // Drag handle pill
        val handle = View(this@createBottomSheet).apply {
            background = roundedBg(UiPalette.border, dp(999).toFloat())
        }
        val hWrap = LinearLayout(this@createBottomSheet).apply {
            gravity = Gravity.CENTER
            setPadding(0, dp(2), 0, dp(12))
            addView(handle, LinearLayout.LayoutParams(dp(40), dp(4)))
        }
        addView(hWrap)
        addView(makeLabel(title, 17f, UiPalette.text, bold = true))
        addView(spacer(10))
    }
    dialog.setContentView(root)
    dialog.window?.apply {
        setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
        setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        setGravity(Gravity.BOTTOM)
        setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
    }
    return dialog to root
}

fun Context.showSimpleChoiceSheet(
    title: String,
    options: List<String>,
    selected: String,
    onPick: (String) -> Unit,
) {
    val (dialog, root) = createBottomSheet(title)
    options.forEachIndexed { idx, opt ->
        val isSel = opt == selected
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(12), dp(12), dp(12))
            background = if (isSel) roundedBg(UiPalette.surfaceAlt, dp(12).toFloat()) else null
            addView(makeLabel(opt, 14f, if (isSel) UiPalette.white else UiPalette.text, bold = isSel),
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            if (isSel) addView(makeLabel("✓", 15f, UiPalette.green, bold = true))
            setOnClickListener {
                dialog.dismiss()
                onPick(opt)
            }
        }
        root.addView(row)
        if (idx < options.lastIndex) root.addView(spacer(2))
    }
    dialog.show()
}

fun Context.showEngineModelSheet(
    title: String,
    engines: List<EngineOption>,
    currentEngineId: String,
    currentModelId: String?,
    installedIds: Set<String>,
    onPick: (engineId: String, modelId: String) -> Unit,
    onOpenSetup: () -> Unit,
) {
    val (dialog, root) = createBottomSheet(title)
    var activeEngine = InferenceCatalog.find(engines, currentEngineId)

    val chipRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
    val chipScroll = HorizontalScrollView(this).apply {
        isHorizontalScrollBarEnabled = false
        addView(chipRow)
    }
    root.addView(chipScroll)
    root.addView(spacer(12))

    val listBox = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    val listScroll = ScrollView(this).apply { addView(listBox) }
    root.addView(listScroll, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))

    lateinit var renderContent: () -> Unit
    renderContent = {
        chipRow.removeAllViews()
        engines.forEach { eng ->
            val sel = eng.id == activeEngine.id
            val chip = TextView(this).apply {
                text = eng.label
                textSize = 13f
                setTextColor(if (sel) UiPalette.ink else UiPalette.text)
                typeface = if (sel) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
                background = roundedBg(
                    if (sel) UiPalette.white else UiPalette.surfaceAlt,
                    dp(999).toFloat(),
                    if (sel) Color.TRANSPARENT else UiPalette.border,
                    dp(1),
                )
                setPadding(dp(14), dp(7), dp(14), dp(7))
                setOnClickListener {
                    activeEngine = eng
                    renderContent()
                }
            }
            chipRow.addView(chip, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                marginEnd = dp(8)
            })
        }

        listBox.removeAllViews()
        val tagRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4), 0, dp(4), dp(6))
            addView(makeLabel(activeEngine.tag.uppercase(), 11f, UiPalette.muted, bold = true))
        }
        listBox.addView(tagRow)

        val models = InferenceCatalog.availableModels(activeEngine, installedIds)
        if (models.isEmpty()) {
            val empty = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = roundedBg(UiPalette.surface, dp(14).toFloat(), UiPalette.border, dp(1))
                setPadding(dp(14), dp(14), dp(14), dp(14))
                addView(makeLabel("None installed for ${activeEngine.label}", 13f, UiPalette.muted),
                    LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                addView(makeButton("Setup", UiPalette.white, UiPalette.ink) {
                    dialog.dismiss()
                    onOpenSetup()
                })
            }
            listBox.addView(empty)
        } else {
            models.forEachIndexed { idx, m ->
                val isCur = activeEngine.id == currentEngineId && (m.id == currentModelId || m.label == currentModelId)
                val row = LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    background = roundedBg(if (isCur) UiPalette.surfaceAlt else UiPalette.surface, dp(14).toFloat(), UiPalette.border, dp(1))
                    setPadding(dp(14), dp(12), dp(14), dp(12))
                    val info = LinearLayout(this@showEngineModelSheet).apply {
                        orientation = LinearLayout.VERTICAL
                        addView(makeLabel(m.label, 14f, if (isCur) UiPalette.white else UiPalette.text, bold = isCur))
                        addView(makeLabel(m.meta, 11f, UiPalette.muted))
                    }
                    addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                    if (isCur) addView(makeLabel("✓", 16f, UiPalette.green, bold = true))
                    setOnClickListener {
                        dialog.dismiss()
                        onPick(activeEngine.id, m.id)
                    }
                }
                listBox.addView(row)
                if (idx < models.lastIndex) listBox.addView(spacer(6))
            }
        }
    }
    renderContent()
    dialog.show()
}
