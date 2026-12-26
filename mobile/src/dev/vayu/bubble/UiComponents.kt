package dev.vayu.bubble

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.LinearLayout
import android.widget.Spinner
import android.widget.TextView
import android.widget.Toast

/** Clean ChatGPT-inspired dark neutral design tokens (2025/2026 mobile style). */
object UiPalette {
    val bg = Color.parseColor("#212121")        // Main neutral charcoal canvas
    val surface = Color.parseColor("#171717")   // Elevated composer / header / bubble core
    val surfaceAlt = Color.parseColor("#2F2F2F")// User bubble / suggestion chips / secondary buttons
    val border = Color.parseColor("#383838")    // Subtle hairline dividers
    val text = Color.parseColor("#ECECF1")      // Primary crisp off-white
    val muted = Color.parseColor("#9B9BA5")     // Metadata / placeholders
    val green = Color.parseColor("#10A37F")     // ChatGPT brand / voice active accent
    val mint = Color.parseColor("#36C9A7")      // Processing / subtle highlight
    val amber = Color.parseColor("#EAB308")
    val red = Color.parseColor("#EF4444")
    val white = Color.parseColor("#FFFFFF")
    val ink = Color.parseColor("#0D0D0D")

    fun stateColor(voice: String): Int = when (voice.uppercase()) {
        "IDLE" -> text
        "LISTENING" -> green
        "RECORDING" -> red
        "PROCESSING" -> mint
        "SPEAKING" -> white
        "ERROR" -> red
        else -> muted
    }
}

fun Context.dp(value: Int): Int =
    TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value.toFloat(), resources.displayMetrics).toInt()

fun roundedBg(fillColor: Int, radiusPx: Float, strokeColor: Int = Color.TRANSPARENT, strokePx: Int = 0): GradientDrawable =
    GradientDrawable().apply {
        shape = GradientDrawable.RECTANGLE
        cornerRadius = radiusPx
        setColor(fillColor)
        if (strokePx > 0) setStroke(strokePx, strokeColor)
    }

fun Context.makeCard(fill: Int = UiPalette.surface): LinearLayout = LinearLayout(this).apply {
    orientation = LinearLayout.VERTICAL
    background = roundedBg(fill, dp(18).toFloat(), UiPalette.border, dp(1))
    val pad = dp(14)
    setPadding(pad, pad, pad, pad)
}

fun Context.makeLabel(value: String, sizeSp: Float = 14f, color: Int = UiPalette.text, bold: Boolean = false, mono: Boolean = false): TextView =
    TextView(this).apply {
        text = value
        setTextSize(TypedValue.COMPLEX_UNIT_SP, sizeSp)
        setTextColor(color)
        typeface = when {
            mono -> Typeface.MONOSPACE
            bold -> Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            else -> Typeface.DEFAULT
        }
    }

fun Context.makePillBadge(label: String, accent: Int, fill: Int = UiPalette.surfaceAlt): TextView = TextView(this).apply {
    text = label
    setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
    setTextColor(accent)
    typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
    background = roundedBg(fill, dp(999).toFloat(), UiPalette.border, dp(1))
    setPadding(dp(10), dp(4), dp(10), dp(4))
}

fun Context.makeButton(label: String, fill: Int, textColor: Int = UiPalette.text, stroke: Int = Color.TRANSPARENT, radiusDp: Int = 999, onClick: () -> Unit): Button =
    Button(this).apply {
        text = label
        isAllCaps = false
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        setTextColor(textColor)
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        background = roundedBg(fill, dp(radiusDp).toFloat(), stroke, if (stroke != Color.TRANSPARENT) dp(1) else 0)
        setPadding(dp(14), dp(8), dp(14), dp(8))
        minHeight = 0
        minimumHeight = 0
        setOnClickListener { onClick() }
    }

fun Context.makeCircleBtn(label: String, sizeDp: Int, fill: Int, textColor: Int, stroke: Int = Color.TRANSPARENT, onClick: () -> Unit): TextView =
    TextView(this).apply {
        text = label
        gravity = Gravity.CENTER
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
        setTextColor(textColor)
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        background = roundedBg(fill, dp(999).toFloat(), stroke, if (stroke != Color.TRANSPARENT) dp(1) else 0)
        layoutParams = LinearLayout.LayoutParams(dp(sizeDp), dp(sizeDp))
        setOnClickListener { onClick() }
    }

fun Context.makeStatRow(key: String, value: String, valueColor: Int = UiPalette.text): LinearLayout =
    LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(0, dp(4), 0, dp(4))
        addView(makeLabel(key, 12f, UiPalette.muted), LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        addView(makeLabel(value, 12f, valueColor, bold = true), LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT))
    }

fun Context.copyToClipboard(label: String, content: String) {
    val cm = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
    cm.setPrimaryClip(ClipData.newPlainText(label, content))
    Toast.makeText(this, "Copied $label", Toast.LENGTH_SHORT).show()
}

fun Context.spacer(heightDp: Int): View = View(this).apply {
    layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(heightDp))
}

fun Context.makeSideBySide(left: View, right: View, gapDp: Int = 8): LinearLayout =
    LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        addView(left, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(gapDp) })
        addView(right, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
    }

fun Context.makeFieldRow(label: String, control: View, labelWidthDp: Int = 86): LinearLayout =
    LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(0, dp(4), 0, dp(4))
        addView(makeLabel(label, 12f, UiPalette.muted, bold = true), LinearLayout.LayoutParams(dp(labelWidthDp), LinearLayout.LayoutParams.WRAP_CONTENT))
        addView(control, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
    }

fun Context.makeSpinner(
    options: List<String>,
    selected: String,
    compact: Boolean = false,
    onSelect: (String) -> Unit,
): Spinner {
    val ctx = this
    val adapter = object : ArrayAdapter<String>(ctx, android.R.layout.simple_spinner_item, options) {
        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            val tv = (convertView as? TextView) ?: TextView(ctx)
            tv.text = "${options[position]} ▾"
            tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, if (compact) 12f else 13f)
            tv.setTextColor(UiPalette.text)
            tv.typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            tv.gravity = if (compact) Gravity.CENTER else Gravity.START or Gravity.CENTER_VERTICAL
            tv.setPadding(ctx.dp(if (compact) 10 else 12), ctx.dp(if (compact) 5 else 8), ctx.dp(if (compact) 10 else 12), ctx.dp(if (compact) 5 else 8))
            tv.setSingleLine(true)
            return tv
        }

        override fun getDropDownView(position: Int, convertView: View?, parent: ViewGroup): View {
            val tv = (convertView as? TextView) ?: TextView(ctx)
            val isCur = options[position] == selected
            tv.text = options[position]
            tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            tv.setTextColor(if (isCur) UiPalette.green else UiPalette.text)
            tv.typeface = if (isCur) Typeface.create(Typeface.DEFAULT, Typeface.BOLD) else Typeface.DEFAULT
            tv.setBackgroundColor(UiPalette.surface)
            tv.setPadding(ctx.dp(14), ctx.dp(11), ctx.dp(14), ctx.dp(11))
            return tv
        }
    }
    return Spinner(ctx, Spinner.MODE_DROPDOWN).apply {
        this.adapter = adapter
        background = roundedBg(
            if (compact) UiPalette.surface else UiPalette.surfaceAlt,
            dp(if (compact) 999 else 10).toFloat(),
            UiPalette.border,
            dp(1),
        )
        setPopupBackgroundDrawable(roundedBg(UiPalette.surface, dp(12).toFloat(), UiPalette.border, dp(1)))
        val idx = options.indexOf(selected).coerceAtLeast(0)
        setSelection(idx, false)
        var ready = false
        onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
            override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, id: Long) {
                if (!ready) {
                    ready = true
                    return
                }
                val chosen = options.getOrNull(position) ?: return
                if (chosen != selected) onSelect(chosen)
            }

            override fun onNothingSelected(parent: AdapterView<*>?) {}
        }
    }
}

fun Context.makeInput(text: String, hintText: String, password: Boolean = false): android.widget.EditText =
    android.widget.EditText(this).apply {
        setText(text)
        hint = hintText
        setTextColor(UiPalette.text)
        setHintTextColor(UiPalette.muted)
        if (password) {
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD
        }
        textSize = 13f
        isSingleLine = true
        background = roundedBg(UiPalette.bg, dp(10).toFloat(), UiPalette.border, dp(1))
        setPadding(dp(11), dp(7), dp(11), dp(7))
    }
