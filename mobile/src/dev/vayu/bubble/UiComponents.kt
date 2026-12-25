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
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast

object UiPalette {
    val bg = Color.parseColor("#080D18")
    val surface = Color.parseColor("#0F172A")
    val surfaceAlt = Color.parseColor("#162033")
    val border = Color.parseColor("#263449")
    val text = Color.parseColor("#F8FAFC")
    val muted = Color.parseColor("#94A3B8")
    val cyan = Color.parseColor("#38BDF8")
    val green = Color.parseColor("#22C55E")
    val amber = Color.parseColor("#F59E0B")
    val red = Color.parseColor("#EF4444")
    val rose = Color.parseColor("#F43F5E")
    val violet = Color.parseColor("#A855F7")
    val slate = Color.parseColor("#64748B")

    fun stateColor(voice: String): Int = when (voice.uppercase()) {
        "IDLE" -> cyan
        "LISTENING" -> green
        "RECORDING" -> red
        "PROCESSING" -> amber
        "SPEAKING" -> violet
        "ERROR" -> rose
        else -> slate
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

fun Context.makeCard(): LinearLayout = LinearLayout(this).apply {
    orientation = LinearLayout.VERTICAL
    background = roundedBg(UiPalette.surface, dp(16).toFloat(), UiPalette.border, dp(1))
    val pad = dp(14)
    setPadding(pad, pad, pad, pad)
}

fun Context.makeLabel(value: String, sizeSp: Float = 13f, color: Int = UiPalette.text, bold: Boolean = false, mono: Boolean = false): TextView =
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

fun Context.makePillBadge(label: String, accent: Int): TextView = TextView(this).apply {
    text = label
    setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
    setTextColor(accent)
    typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
    background = roundedBg(Color.argb(40, Color.red(accent), Color.green(accent), Color.blue(accent)), dp(999).toFloat(), accent, dp(1))
    setPadding(dp(8), dp(3), dp(8), dp(3))
}

fun Context.makeButton(label: String, fill: Int, textColor: Int = UiPalette.text, stroke: Int = Color.TRANSPARENT, onClick: () -> Unit): Button =
    Button(this).apply {
        text = label
        isAllCaps = false
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        setTextColor(textColor)
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        background = roundedBg(fill, dp(10).toFloat(), stroke, if (stroke != Color.TRANSPARENT) dp(1) else 0)
        setPadding(dp(12), dp(8), dp(12), dp(8))
        minHeight = 0
        minimumHeight = 0
        setOnClickListener { onClick() }
    }

fun Context.makeStatRow(key: String, value: String, valueColor: Int = UiPalette.text): LinearLayout =
    LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(0, dp(3), 0, dp(3))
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
