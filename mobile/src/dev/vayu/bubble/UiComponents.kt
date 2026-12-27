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
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast

/** Pixel-sampled dark warm-charcoal palette. */
object UiPalette {
    val bg = Color.parseColor("#151515")          // Main canvas
    val drawerBg = Color.parseColor("#111111")    // Left slide-out sidebar
    val surface = Color.parseColor("#20201F")     // Composer, cards, Settings surface
    val surfaceAlt = Color.parseColor("#262626")  // Active bottom nav pill, user bubble
    val searchBg = Color.parseColor("#343434")    // Drawer search pill
    val composerPlusBg = Color.parseColor("#313131") // Composer attach circle
    val composerMic = Color.parseColor("#9A9A92") // Composer mic glyph
    val navBackdrop = Color.parseColor("#0B0B0B") // Header / chrome wash
    val navActiveText = Color.parseColor("#F0EFEC") // Bottom nav active icon & label
    val navInactiveIcon = Color.parseColor("#898781") // Bottom nav inactive icon
    val navInactiveText = Color.parseColor("#6B6965") // Bottom nav inactive label
    val border = Color.parseColor("#2F2F2F")      // Subtle hairline dividers
    val accent = Color.parseColor("#D97757")      // Warm terracotta spark
    val text = Color.parseColor("#ECECE9")        // Crisp warm off-white
    val muted = Color.parseColor("#9A9A95")       // Metadata / placeholders
    val green = Color.parseColor("#4CAF82")       // Online / active indicator
    val mint = Color.parseColor("#7DD3B0")        // Processing accent
    val amber = Color.parseColor("#E5A94C")       // Attention / offline warning
    val red = Color.parseColor("#E05A5A")         // Error
    val white = Color.parseColor("#FAF9F5")       // Warm cream primary button
    val ink = Color.parseColor("#141413")         // Text on cream button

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

fun Context.makeSideBySide(left: View, right: View, gapDp: Int = 8, leftWeight: Float = 1f, rightWeight: Float = 1f): LinearLayout =
    LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        addView(left, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, leftWeight).apply { marginEnd = dp(gapDp) })
        addView(right, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, rightWeight))
    }

fun Context.makeFieldRow(label: String, control: View, labelWidthDp: Int = 86): LinearLayout =
    LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(0, dp(4), 0, dp(4))
        addView(makeLabel(label, 12f, UiPalette.muted, bold = true), LinearLayout.LayoutParams(dp(labelWidthDp), LinearLayout.LayoutParams.WRAP_CONTENT))
        addView(control, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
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

/** Smooth 9-bar animated waveform driven by live mic `rmsdB` or pulse mode (Thinking/Speaking). */
class VoiceWaveView(context: Context) : View(context) {
    private val barCount = 9
    private val bars = FloatArray(barCount) { 0.18f }
    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        color = UiPalette.green
        style = android.graphics.Paint.Style.FILL
    }
    private var targetLevel = 0.18f
    private var pulseMode = false
    private var phase = 0f
    private var active = false
    private val tick = object : Runnable {
        override fun run() {
            if (!active || visibility != VISIBLE) return
            phase += 0.28f
            for (i in 0 until barCount) {
                val centerWeight = 1f - kotlin.math.abs(i - (barCount - 1) / 2f) / (barCount / 2f) * 0.55f
                val wave = if (pulseMode) {
                    0.22f + 0.62f * centerWeight * (0.5f + 0.5f * kotlin.math.sin((phase + i * 0.65f).toDouble()).toFloat())
                } else {
                    val ripple = 0.72f + 0.28f * kotlin.math.sin((phase + i * 0.8f).toDouble()).toFloat()
                    (0.14f + targetLevel * 0.86f * centerWeight * ripple).coerceIn(0.12f, 1f)
                }
                bars[i] += (wave - bars[i]) * 0.35f
            }
            targetLevel = (targetLevel * 0.88f).coerceAtLeast(0.14f)
            invalidate()
            postDelayed(this, 45L)
        }
    }

    fun start(color: Int = UiPalette.green, pulse: Boolean = false) {
        paint.color = color
        pulseMode = pulse
        if (!active) {
            active = true
            removeCallbacks(tick)
            post(tick)
        } else {
            invalidate()
        }
    }

    fun setBarColor(color: Int, pulse: Boolean = false) {
        paint.color = color
        pulseMode = pulse
        invalidate()
    }

    fun setRmsDb(rmsDb: Float) {
        val norm = ((rmsDb + 2f) / 10f).coerceIn(0f, 1f)
        targetLevel = targetLevel.coerceAtLeast(norm)
    }

    fun stop() {
        active = false
        removeCallbacks(tick)
    }

    override fun onDetachedFromWindow() {
        stop()
        super.onDetachedFromWindow()
    }

    override fun onDraw(canvas: android.graphics.Canvas) {
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val slot = w / barCount
        val barW = (slot * 0.54f).coerceAtLeast(2f)
        val radius = barW / 2f
        val cy = h / 2f
        for (i in 0 until barCount) {
            val bh = (bars[i] * h * 0.86f).coerceAtLeast(barW)
            val left = i * slot + (slot - barW) / 2f
            canvas.drawRoundRect(left, cy - bh / 2f, left + barW, cy + bh / 2f, radius, radius, paint)
        }
    }
}

/**
 * 12-lobe fluid-gradient Chakra orb mirroring `omarchy-automation`'s `ChakraCore.qml`.
 * Renders softly dimmed when standby; rotates, blooms, and breathes with live RMS when active.
 */
class ChakraOrbView(context: Context) : View(context) {
    private val path = android.graphics.Path()
    private val fillPaint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val bloomPaint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val corePaint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#33FAF9F5")
    }
    private val lobeCount = 12
    private val samples = 96

    private var state = "standby" // standby | listening | waiting | thinking | speaking | error
    private var spinDeg = 0f
    private var phase = 0f
    private var smoothRms = 0f
    private var targetRms = 0f
    private var running = false

    private val tick = object : Runnable {
        override fun run() {
            if (!running) return
            val speed = when (state) {
                "thinking" -> 3.6f
                "speaking" -> 2.0f
                "listening" -> 1.5f
                "waiting" -> 2.4f
                else -> 0.4f
            }
            spinDeg = (spinDeg + speed) % 360f
            phase += if (state == "speaking" || state == "listening") 0.22f else 0.12f
            smoothRms += (targetRms - smoothRms) * 0.28f
            targetRms *= 0.86f
            invalidate()
            if (state == "standby") {
                running = false
                return
            }
            postDelayed(this, 33L)
        }
    }

    fun setState(newState: String) {
        if (state == newState && (running || newState == "standby")) return
        state = newState
        if (newState == "standby") {
            targetRms = 0f
            smoothRms = 0f
            invalidate()
        } else if (!running) {
            running = true
            removeCallbacks(tick)
            post(tick)
        } else {
            invalidate()
        }
    }

    fun setRmsDb(rmsDb: Float) {
        val norm = ((rmsDb + 2f) / 10f).coerceIn(0f, 1f)
        if (norm > targetRms) targetRms = norm
    }

    override fun onDetachedFromWindow() {
        running = false
        removeCallbacks(tick)
        super.onDetachedFromWindow()
    }

    override fun onDraw(canvas: android.graphics.Canvas) {
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val cx = w / 2f
        val cy = h / 2f
        val maxR = kotlin.math.min(w, h) * 0.48f

        val (cA, cB) = when (state) {
            "listening" -> UiPalette.green to UiPalette.mint
            "waiting" -> UiPalette.mint to UiPalette.accent
            "thinking" -> UiPalette.mint to UiPalette.green
            "speaking" -> UiPalette.accent to UiPalette.amber
            "error" -> UiPalette.red to Color.parseColor("#9B2C2C")
            else -> Color.parseColor("#4A4945") to Color.parseColor("#2B2A28")
        }

        val breathe = when (state) {
            "listening" -> 0.84f + smoothRms * 0.16f + 0.03f * kotlin.math.sin(phase.toDouble()).toFloat()
            "speaking" -> 0.86f + 0.10f * kotlin.math.sin(phase.toDouble()).toFloat()
            "waiting", "thinking" -> 0.85f + 0.06f * kotlin.math.sin(phase.toDouble()).toFloat()
            "error" -> 0.86f + 0.05f * kotlin.math.sin(phase.toDouble()).toFloat()
            else -> 0.82f
        }
        val baseR = maxR * breathe

        // Soft outer bloom glow when active
        if (state != "standby") {
            bloomPaint.shader = android.graphics.RadialGradient(
                cx, cy, maxR * 1.15f,
                intArrayOf((cA and 0x00FFFFFF) or 0x55000000, Color.TRANSPARENT),
                floatArrayOf(0.45f, 1f),
                android.graphics.Shader.TileMode.CLAMP,
            )
            canvas.drawCircle(cx, cy, maxR * 1.15f, bloomPaint)
        }

        // 12-lobe scalloped silhouette
        path.reset()
        val amp = baseR * if (state == "standby") 0.065f else (0.08f + smoothRms * 0.04f)
        for (i in 0..samples) {
            val theta = (Math.PI * 2.0 * i) / samples
            val r = baseR + amp * kotlin.math.sin(theta * lobeCount).toFloat()
            val px = cx + r * kotlin.math.cos(theta).toFloat()
            val py = cy + r * kotlin.math.sin(theta).toFloat()
            if (i == 0) path.moveTo(px, py) else path.lineTo(px, py)
        }
        path.close()

        val rad = Math.toRadians(spinDeg.toDouble())
        val dx = (kotlin.math.cos(rad) * baseR).toFloat()
        val dy = (kotlin.math.sin(rad) * baseR).toFloat()
        fillPaint.shader = android.graphics.LinearGradient(
            cx - dx, cy - dy, cx + dx, cy + dy,
            cA, cB, android.graphics.Shader.TileMode.CLAMP,
        )

        canvas.save()
        canvas.rotate(spinDeg * 0.5f, cx, cy)
        canvas.drawPath(path, fillPaint)
        canvas.restore()

        // Crisp subtle inner sheen dot
        val innerR = baseR * if (state == "standby") 0.24f else 0.18f
        canvas.drawCircle(cx - baseR * 0.12f, cy - baseR * 0.12f, innerR, corePaint)
    }
}
