package dev.vayu.bubble

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.view.View

/** Crisp 24x24 monochrome Canvas vector icons (zero emoji or asset deps). */
class NavIconView(
    ctx: Context,
    private val kind: String,
    sizeDp: Int = 22,
    color: Int = UiPalette.navInactiveIcon,
    private var filled: Boolean = false,
) : View(ctx) {
    private val sizePx = ctx.dp(sizeDp)
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        this.color = color
    }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        this.color = color
    }
    private val path = Path()
    private val rect = RectF()

    init {
        layoutParams = android.widget.LinearLayout.LayoutParams(sizePx, sizePx)
    }

    fun setIconColor(color: Int, isFilled: Boolean = filled) {
        if (strokePaint.color != color || filled != isFilled) {
            strokePaint.color = color
            fillPaint.color = color
            filled = isFilled
            invalidate()
        }
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        setMeasuredDimension(sizePx, sizePx)
    }

    override fun onDraw(canvas: Canvas) {
        val s = width.coerceAtMost(height).toFloat() / 24f
        strokePaint.strokeWidth = 1.75f * s
        path.reset()

        when (kind) {
            "chat" -> {
                if (filled) {
                    // Back rounded bubble (right)
                    rect.set(9.2f * s, 4.4f * s, 21.0f * s, 14.4f * s)
                    canvas.drawRoundRect(rect, 5.0f * s, 5.0f * s, fillPaint)
                    path.moveTo(19.6f * s, 13.0f * s)
                    path.lineTo(20.6f * s, 16.0f * s)
                    path.lineTo(17.2f * s, 14.2f * s)
                    path.close()
                    canvas.drawPath(path, fillPaint)
                    path.reset()
                    // Front rounded bubble (left, slightly lower with dark cutout ring)
                    rect.set(2.4f * s, 8.6f * s, 15.8f * s, 19.2f * s)
                    val ring = Paint(fillPaint).apply { color = UiPalette.surfaceAlt }
                    canvas.drawRoundRect(RectF(1.6f * s, 7.8f * s, 16.6f * s, 20.0f * s), 5.6f * s, 5.6f * s, ring)
                    canvas.drawRoundRect(rect, 5.2f * s, 5.2f * s, fillPaint)
                    path.moveTo(4.0f * s, 17.6f * s)
                    path.lineTo(2.9f * s, 20.6f * s)
                    path.lineTo(6.6f * s, 18.8f * s)
                    path.close()
                    canvas.drawPath(path, fillPaint)
                } else {
                    rect.set(3.2f * s, 5.2f * s, 19.8f * s, 17.6f * s)
                    canvas.drawRoundRect(rect, 5.4f * s, 5.4f * s, strokePaint)
                    path.moveTo(5.6f * s, 16.8f * s)
                    path.lineTo(3.8f * s, 20.2f * s)
                    path.lineTo(8.4f * s, 17.6f * s)
                    canvas.drawPath(path, strokePaint)
                }
            }
            "projects" -> {
                // Stacked layers over rounded tray box
                canvas.drawLine(8.2f * s, 4.4f * s, 15.8f * s, 4.4f * s, strokePaint)
                canvas.drawLine(6.2f * s, 7.8f * s, 17.8f * s, 7.8f * s, strokePaint)
                rect.set(4.0f * s, 11.2f * s, 20.0f * s, 19.8f * s)
                if (filled) {
                    canvas.drawRoundRect(rect, 2.8f * s, 2.8f * s, fillPaint)
                } else {
                    canvas.drawRoundRect(rect, 2.8f * s, 2.8f * s, strokePaint)
                }
            }
            "code" -> {
                rect.set(3.6f * s, 4.4f * s, 20.4f * s, 19.6f * s)
                if (filled) {
                    canvas.drawRoundRect(rect, 3.2f * s, 3.2f * s, fillPaint)
                    val cut = Paint(strokePaint).apply { color = UiPalette.surfaceAlt; strokeWidth = 1.9f * s }
                    path.moveTo(10.0f * s, 9.0f * s)
                    path.lineTo(7.0f * s, 12.0f * s)
                    path.lineTo(10.0f * s, 15.0f * s)
                    path.moveTo(14.0f * s, 9.0f * s)
                    path.lineTo(17.0f * s, 12.0f * s)
                    path.lineTo(14.0f * s, 15.0f * s)
                    canvas.drawPath(path, cut)
                } else {
                    canvas.drawRoundRect(rect, 3.2f * s, 3.2f * s, strokePaint)
                    path.moveTo(10.0f * s, 9.2f * s)
                    path.lineTo(7.2f * s, 12.0f * s)
                    path.lineTo(10.0f * s, 14.8f * s)
                    path.moveTo(14.0f * s, 9.2f * s)
                    path.lineTo(16.8f * s, 12.0f * s)
                    path.lineTo(14.0f * s, 14.8f * s)
                    canvas.drawPath(path, strokePaint)
                }
            }
            "artifacts" -> {
                // Two overlapping cards (slightly tilted)
                canvas.save()
                canvas.rotate(-12f, 9.0f * s, 12.5f * s)
                rect.set(4.0f * s, 5.2f * s, 13.0f * s, 18.6f * s)
                if (filled) canvas.drawRoundRect(rect, 2.0f * s, 2.0f * s, fillPaint)
                else canvas.drawRoundRect(rect, 2.0f * s, 2.0f * s, strokePaint)
                canvas.restore()

                canvas.save()
                canvas.rotate(10f, 15.0f * s, 12.5f * s)
                rect.set(11.0f * s, 5.6f * s, 19.6f * s, 19.0f * s)
                if (filled) {
                    val bg = Paint(fillPaint).apply { color = UiPalette.surfaceAlt }
                    canvas.drawRoundRect(RectF(10.1f * s, 4.7f * s, 20.5f * s, 19.9f * s), 2.4f * s, 2.4f * s, bg)
                    canvas.drawRoundRect(rect, 2.0f * s, 2.0f * s, fillPaint)
                } else {
                    val bg = Paint(fillPaint).apply { color = UiPalette.bg }
                    canvas.drawRoundRect(rect, 2.0f * s, 2.0f * s, bg)
                    canvas.drawRoundRect(rect, 2.0f * s, 2.0f * s, strokePaint)
                }
                canvas.restore()
            }
            "voice" -> {
                rect.set(9.0f * s, 3.6f * s, 15.0f * s, 13.2f * s)
                if (filled) canvas.drawRoundRect(rect, 3.0f * s, 3.0f * s, fillPaint)
                else canvas.drawRoundRect(rect, 3.0f * s, 3.0f * s, strokePaint)
                rect.set(6.0f * s, 7.6f * s, 18.0f * s, 16.4f * s)
                canvas.drawArc(rect, 0f, 180f, false, strokePaint)
                canvas.drawLine(12.0f * s, 16.4f * s, 12.0f * s, 20.4f * s, strokePaint)
                canvas.drawLine(8.8f * s, 20.4f * s, 15.2f * s, 20.4f * s, strokePaint)
            }
            "agents" -> {
                path.moveTo(12.0f * s, 3.2f * s)
                path.quadTo(12.8f * s, 11.2f * s, 20.8f * s, 12.0f * s)
                path.quadTo(12.8f * s, 12.8f * s, 12.0f * s, 20.8f * s)
                path.quadTo(11.2f * s, 12.8f * s, 3.2f * s, 12.0f * s)
                path.quadTo(11.2f * s, 11.2f * s, 12.0f * s, 3.2f * s)
                if (filled) canvas.drawPath(path, fillPaint) else canvas.drawPath(path, strokePaint)
            }
            "device" -> {
                rect.set(6.8f * s, 3.0f * s, 17.2f * s, 21.0f * s)
                if (filled) {
                    canvas.drawRoundRect(rect, 2.6f * s, 2.6f * s, fillPaint)
                    val cut = Paint(strokePaint).apply { color = UiPalette.surfaceAlt }
                    canvas.drawLine(10.5f * s, 17.8f * s, 13.5f * s, 17.8f * s, cut)
                } else {
                    canvas.drawRoundRect(rect, 2.6f * s, 2.6f * s, strokePaint)
                    canvas.drawLine(10.5f * s, 17.8f * s, 13.5f * s, 17.8f * s, strokePaint)
                }
            }
            "setup" -> {
                canvas.drawLine(4.0f * s, 7.0f * s, 20.0f * s, 7.0f * s, strokePaint)
                canvas.drawLine(4.0f * s, 12.0f * s, 20.0f * s, 12.0f * s, strokePaint)
                canvas.drawLine(4.0f * s, 17.0f * s, 20.0f * s, 17.0f * s, strokePaint)
                canvas.drawCircle(9.0f * s, 7.0f * s, 2.0f * s, fillPaint)
                canvas.drawCircle(15.5f * s, 12.0f * s, 2.0f * s, fillPaint)
                canvas.drawCircle(10.5f * s, 17.0f * s, 2.0f * s, fillPaint)
            }
            "edit" -> {
                path.moveTo(11.5f * s, 4.5f * s)
                path.lineTo(6.2f * s, 4.5f * s)
                path.quadTo(4.0f * s, 4.5f * s, 4.0f * s, 6.7f * s)
                path.lineTo(4.0f * s, 17.8f * s)
                path.quadTo(4.0f * s, 20.0f * s, 6.2f * s, 20.0f * s)
                path.lineTo(17.3f * s, 20.0f * s)
                path.quadTo(19.5f * s, 20.0f * s, 19.5f * s, 17.8f * s)
                path.lineTo(19.5f * s, 12.5f * s)
                path.moveTo(18.0f * s, 3.8f * s)
                path.lineTo(20.2f * s, 6.0f * s)
                path.lineTo(12.2f * s, 14.0f * s)
                path.lineTo(9.4f * s, 14.6f * s)
                path.lineTo(10.0f * s, 11.8f * s)
                path.close()
                canvas.drawPath(path, strokePaint)
            }
            "plus" -> {
                canvas.drawLine(12.0f * s, 5.2f * s, 12.0f * s, 18.8f * s, strokePaint)
                canvas.drawLine(5.2f * s, 12.0f * s, 18.8f * s, 12.0f * s, strokePaint)
            }
            "arrow_up" -> {
                strokePaint.strokeWidth = 2.1f * s
                canvas.drawLine(12.0f * s, 18.2f * s, 12.0f * s, 5.8f * s, strokePaint)
                path.moveTo(6.6f * s, 11.0f * s)
                path.lineTo(12.0f * s, 5.6f * s)
                path.lineTo(17.4f * s, 11.0f * s)
                canvas.drawPath(path, strokePaint)
            }
            "waveform" -> {
                strokePaint.strokeWidth = 2.0f * s
                canvas.drawLine(5.2f * s, 10.6f * s, 5.2f * s, 13.4f * s, strokePaint)
                canvas.drawLine(8.6f * s, 7.6f * s, 8.6f * s, 16.4f * s, strokePaint)
                canvas.drawLine(12.0f * s, 5.2f * s, 12.0f * s, 18.8f * s, strokePaint)
                canvas.drawLine(15.4f * s, 8.2f * s, 15.4f * s, 15.8f * s, strokePaint)
                canvas.drawLine(18.8f * s, 10.4f * s, 18.8f * s, 13.6f * s, strokePaint)
            }
            "stop" -> {
                rect.set(7.4f * s, 7.4f * s, 16.6f * s, 16.6f * s)
                canvas.drawRoundRect(rect, 2.0f * s, 2.0f * s, fillPaint)
            }
            "chevron" -> {
                strokePaint.strokeWidth = 1.9f * s
                path.moveTo(9.5f * s, 6.5f * s)
                path.lineTo(15.0f * s, 12.0f * s)
                path.lineTo(9.5f * s, 17.5f * s)
                canvas.drawPath(path, strokePaint)
            }
            "overlay" -> {
                canvas.drawCircle(12.0f * s, 12.0f * s, 7.8f * s, strokePaint)
                canvas.drawCircle(12.0f * s, 12.0f * s, 3.0f * s, strokePaint)
            }
            "plugins" -> {
                // Minimal plug icon matching Vayu stroke style
                rect.set(6.5f * s, 8.2f * s, 17.5f * s, 15.2f * s)
                canvas.drawRoundRect(rect, 3.0f * s, 3.0f * s, strokePaint)
                canvas.drawLine(9.5f * s, 4.2f * s, 9.5f * s, 8.2f * s, strokePaint)
                canvas.drawLine(14.5f * s, 4.2f * s, 14.5f * s, 8.2f * s, strokePaint)
                canvas.drawLine(12.0f * s, 15.2f * s, 12.0f * s, 19.8f * s, strokePaint)
            }
            "swarm" -> {
                // Minimal orbital constellation icon matching SwarmConstellationView
                canvas.drawCircle(12.0f * s, 12.0f * s, 2.5f * s, fillPaint)
                canvas.drawCircle(12.0f * s, 12.0f * s, 7.6f * s, strokePaint)
                canvas.drawCircle(18.6f * s, 8.2f * s, 1.8f * s, fillPaint)
                canvas.drawCircle(5.4f * s, 15.8f * s, 1.6f * s, fillPaint)
            }
            "search" -> {
                canvas.drawCircle(10.8f * s, 10.8f * s, 6.2f * s, strokePaint)
                canvas.drawLine(15.4f * s, 15.4f * s, 20.0f * s, 20.0f * s, strokePaint)
            }
            "more" -> {
                canvas.drawCircle(12.0f * s, 6.2f * s, 1.45f * s, fillPaint)
                canvas.drawCircle(12.0f * s, 12.0f * s, 1.45f * s, fillPaint)
                canvas.drawCircle(12.0f * s, 17.8f * s, 1.45f * s, fillPaint)
            }
            "back" -> {
                strokePaint.strokeWidth = 1.9f * s
                canvas.drawLine(19.0f * s, 12.0f * s, 5.5f * s, 12.0f * s, strokePaint)
                path.moveTo(11.0f * s, 6.5f * s)
                path.lineTo(5.2f * s, 12.0f * s)
                path.lineTo(11.0f * s, 17.5f * s)
                canvas.drawPath(path, strokePaint)
            }
            "camera" -> {
                path.moveTo(4.0f * s, 8.5f * s)
                path.lineTo(7.0f * s, 8.5f * s)
                path.lineTo(8.5f * s, 5.8f * s)
                path.lineTo(15.5f * s, 5.8f * s)
                path.lineTo(17.0f * s, 8.5f * s)
                path.lineTo(20.0f * s, 8.5f * s)
                path.lineTo(20.0f * s, 18.8f * s)
                path.lineTo(4.0f * s, 18.8f * s)
                path.close()
                canvas.drawPath(path, strokePaint)
                canvas.drawCircle(12.0f * s, 13.4f * s, 3.2f * s, strokePaint)
            }
            "photos" -> {
                rect.set(3.6f * s, 4.6f * s, 20.4f * s, 19.4f * s)
                canvas.drawRoundRect(rect, 2.4f * s, 2.4f * s, strokePaint)
                canvas.drawCircle(9.0f * s, 9.6f * s, 1.5f * s, fillPaint)
                path.moveTo(4.5f * s, 17.0f * s)
                path.lineTo(9.0f * s, 12.4f * s)
                path.lineTo(12.6f * s, 15.8f * s)
                path.lineTo(15.2f * s, 13.4f * s)
                path.lineTo(19.5f * s, 17.4f * s)
                canvas.drawPath(path, strokePaint)
            }
            "file_plus" -> {
                path.moveTo(6.0f * s, 3.6f * s)
                path.lineTo(14.0f * s, 3.6f * s)
                path.lineTo(18.2f * s, 7.8f * s)
                path.lineTo(18.2f * s, 19.2f * s)
                path.lineTo(6.0f * s, 19.2f * s)
                path.close()
                canvas.drawPath(path, strokePaint)
                canvas.drawLine(14.0f * s, 3.6f * s, 14.0f * s, 7.8f * s, strokePaint)
                canvas.drawLine(14.0f * s, 7.8f * s, 18.2f * s, 7.8f * s, strokePaint)
                canvas.drawLine(12.0f * s, 11.4f * s, 12.0f * s, 16.2f * s, strokePaint)
                canvas.drawLine(9.6f * s, 13.8f * s, 14.4f * s, 13.8f * s, strokePaint)
            }
            "skills" -> {
                rect.set(5.0f * s, 3.8f * s, 19.0f * s, 20.2f * s)
                canvas.drawRoundRect(rect, 2.2f * s, 2.2f * s, strokePaint)
                canvas.drawLine(8.6f * s, 8.6f * s, 15.4f * s, 8.6f * s, strokePaint)
                canvas.drawLine(8.6f * s, 12.2f * s, 15.4f * s, 12.2f * s, strokePaint)
                canvas.drawLine(8.6f * s, 15.8f * s, 12.8f * s, 15.8f * s, strokePaint)
            }
            "media" -> {
                rect.set(4.0f * s, 5.5f * s, 20.0f * s, 18.5f * s)
                canvas.drawRoundRect(rect, 3.0f * s, 3.0f * s, strokePaint)
                path.moveTo(10.2f * s, 9.2f * s)
                path.lineTo(15.2f * s, 12.0f * s)
                path.lineTo(10.2f * s, 14.8f * s)
                path.close()
                canvas.drawPath(path, fillPaint)
            }
            "doc" -> {
                path.moveTo(7.0f * s, 3.8f * s)
                path.lineTo(14.5f * s, 3.8f * s)
                path.lineTo(18.2f * s, 7.6f * s)
                path.lineTo(18.2f * s, 20.2f * s)
                path.lineTo(7.0f * s, 20.2f * s)
                path.close()
                canvas.drawPath(path, strokePaint)
                canvas.drawLine(14.0f * s, 4.0f * s, 14.0f * s, 8.0f * s, strokePaint)
                canvas.drawLine(14.0f * s, 8.0f * s, 18.0f * s, 8.0f * s, strokePaint)
            }
            "info" -> {
                canvas.drawCircle(12.0f * s, 12.0f * s, 8.4f * s, strokePaint)
                canvas.drawLine(12.0f * s, 11.2f * s, 12.0f * s, 16.4f * s, strokePaint)
                canvas.drawCircle(12.0f * s, 8.0f * s, 0.9f * s, fillPaint)
            }
            "live" -> {
                canvas.drawCircle(12.0f * s, 12.0f * s, 2.2f * s, fillPaint)
                rect.set(7.0f * s, 7.0f * s, 17.0f * s, 17.0f * s)
                canvas.drawArc(rect, 135f, 90f, false, strokePaint)
                canvas.drawArc(rect, -45f, 90f, false, strokePaint)
                rect.set(3.2f * s, 3.2f * s, 20.8f * s, 20.8f * s)
                canvas.drawArc(rect, 135f, 90f, false, strokePaint)
                canvas.drawArc(rect, -45f, 90f, false, strokePaint)
            }
            "settings" -> {
                canvas.drawCircle(12.0f * s, 12.0f * s, 3.2f * s, strokePaint)
                canvas.drawCircle(12.0f * s, 12.0f * s, 7.2f * s, strokePaint)
                canvas.drawLine(12.0f * s, 2.6f * s, 12.0f * s, 4.8f * s, strokePaint)
                canvas.drawLine(12.0f * s, 19.2f * s, 12.0f * s, 21.4f * s, strokePaint)
                canvas.drawLine(2.6f * s, 12.0f * s, 4.8f * s, 12.0f * s, strokePaint)
                canvas.drawLine(19.2f * s, 12.0f * s, 21.4f * s, 12.0f * s, strokePaint)
            }
            "close" -> {
                canvas.drawLine(6.2f * s, 6.2f * s, 17.8f * s, 17.8f * s, strokePaint)
                canvas.drawLine(17.8f * s, 6.2f * s, 6.2f * s, 17.8f * s, strokePaint)
            }
            "pin" -> {
                canvas.drawLine(12.0f * s, 16.5f * s, 12.0f * s, 21.0f * s, strokePaint)
                rect.set(7.5f * s, 4.5f * s, 16.5f * s, 10.5f * s)
                canvas.drawRoundRect(rect, 2.0f * s, 2.0f * s, strokePaint)
                canvas.drawLine(5.8f * s, 16.5f * s, 18.2f * s, 16.5f * s, strokePaint)
                canvas.drawLine(7.8f * s, 10.5f * s, 6.2f * s, 16.5f * s, strokePaint)
                canvas.drawLine(16.2f * s, 10.5f * s, 17.8f * s, 16.5f * s, strokePaint)
            }
            "key" -> {
                canvas.drawCircle(8.2f * s, 15.2f * s, 4.0f * s, strokePaint)
                canvas.drawLine(11.1f * s, 12.3f * s, 19.8f * s, 3.6f * s, strokePaint)
                canvas.drawLine(16.8f * s, 6.6f * s, 19.4f * s, 9.2f * s, strokePaint)
                canvas.drawLine(14.4f * s, 9.0f * s, 16.6f * s, 11.2f * s, strokePaint)
            }
            "shield" -> {
                path.moveTo(12.0f * s, 3.2f * s)
                path.lineTo(19.4f * s, 6.2f * s)
                path.lineTo(19.4f * s, 11.5f * s)
                path.quadTo(19.4f * s, 17.2f * s, 12.0f * s, 20.8f * s)
                path.quadTo(4.6f * s, 17.2f * s, 4.6f * s, 11.5f * s)
                path.lineTo(4.6f * s, 6.2f * s)
                path.close()
                canvas.drawPath(path, strokePaint)
                path.reset()
                path.moveTo(9.0f * s, 12.0f * s)
                path.lineTo(11.0f * s, 14.2f * s)
                path.lineTo(15.2f * s, 9.8f * s)
                canvas.drawPath(path, strokePaint)
            }
            "copy" -> {
                rect.set(9.0f * s, 9.0f * s, 19.8f * s, 19.8f * s)
                canvas.drawRoundRect(rect, 2.0f * s, 2.0f * s, strokePaint)
                path.moveTo(5.2f * s, 14.8f * s)
                path.lineTo(4.2f * s, 14.8f * s)
                path.lineTo(4.2f * s, 4.2f * s)
                path.lineTo(14.8f * s, 4.2f * s)
                path.lineTo(14.8f * s, 5.2f * s)
                canvas.drawPath(path, strokePaint)
            }
            "trash" -> {
                canvas.drawLine(4.5f * s, 7.0f * s, 19.5f * s, 7.0f * s, strokePaint)
                canvas.drawLine(9.5f * s, 4.0f * s, 14.5f * s, 4.0f * s, strokePaint)
                path.moveTo(6.6f * s, 7.0f * s)
                path.lineTo(7.6f * s, 19.8f * s)
                path.lineTo(16.4f * s, 19.8f * s)
                path.lineTo(17.4f * s, 7.0f * s)
                canvas.drawPath(path, strokePaint)
            }
            "refresh" -> {
                rect.set(4.5f * s, 4.5f * s, 19.5f * s, 19.5f * s)
                canvas.drawArc(rect, -35f, 300f, false, strokePaint)
                canvas.drawLine(19.5f * s, 5.0f * s, 19.5f * s, 10.6f * s, strokePaint)
                canvas.drawLine(14.0f * s, 10.6f * s, 19.5f * s, 10.6f * s, strokePaint)
            }
            "external" -> {
                canvas.drawLine(7.0f * s, 17.0f * s, 17.0f * s, 7.0f * s, strokePaint)
                path.moveTo(9.0f * s, 7.0f * s)
                path.lineTo(17.0f * s, 7.0f * s)
                path.lineTo(17.0f * s, 15.0f * s)
                canvas.drawPath(path, strokePaint)
            }
            "theme" -> {
                canvas.drawCircle(12.0f * s, 12.0f * s, 8.2f * s, strokePaint)
                rect.set(5.4f * s, 5.4f * s, 18.6f * s, 18.6f * s)
                canvas.drawArc(rect, 90f, 180f, true, fillPaint)
            }
            "keyboard" -> {
                rect.set(2.8f * s, 6.2f * s, 21.2f * s, 17.8f * s)
                canvas.drawRoundRect(rect, 2.4f * s, 2.4f * s, strokePaint)
                canvas.drawLine(7.5f * s, 14.2f * s, 16.5f * s, 14.2f * s, strokePaint)
                canvas.drawCircle(7.0f * s, 10.2f * s, 0.9f * s, fillPaint)
                canvas.drawCircle(10.3f * s, 10.2f * s, 0.9f * s, fillPaint)
                canvas.drawCircle(13.7f * s, 10.2f * s, 0.9f * s, fillPaint)
                canvas.drawCircle(17.0f * s, 10.2f * s, 0.9f * s, fillPaint)
            }
            "power" -> {
                canvas.drawLine(12.0f * s, 3.6f * s, 12.0f * s, 11.4f * s, strokePaint)
                rect.set(4.8f * s, 5.4f * s, 19.2f * s, 19.8f * s)
                canvas.drawArc(rect, -55f, 290f, false, strokePaint)
            }
            "grid" -> {
                rect.set(4.0f * s, 4.0f * s, 10.5f * s, 10.5f * s)
                canvas.drawRoundRect(rect, 1.4f * s, 1.4f * s, strokePaint)
                rect.set(13.5f * s, 4.0f * s, 20.0f * s, 10.5f * s)
                canvas.drawRoundRect(rect, 1.4f * s, 1.4f * s, strokePaint)
                rect.set(4.0f * s, 13.5f * s, 10.5f * s, 20.0f * s)
                canvas.drawRoundRect(rect, 1.4f * s, 1.4f * s, strokePaint)
                rect.set(13.5f * s, 13.5f * s, 20.0f * s, 20.0f * s)
                canvas.drawRoundRect(rect, 1.4f * s, 1.4f * s, strokePaint)
            }
            "list" -> {
                canvas.drawLine(8.0f * s, 6.5f * s, 20.0f * s, 6.5f * s, strokePaint)
                canvas.drawLine(8.0f * s, 12.0f * s, 20.0f * s, 12.0f * s, strokePaint)
                canvas.drawLine(8.0f * s, 17.5f * s, 20.0f * s, 17.5f * s, strokePaint)
                canvas.drawCircle(4.2f * s, 6.5f * s, 1.0f * s, fillPaint)
                canvas.drawCircle(4.2f * s, 12.0f * s, 1.0f * s, fillPaint)
                canvas.drawCircle(4.2f * s, 17.5f * s, 1.0f * s, fillPaint)
            }
            "export" -> {
                canvas.drawLine(12.0f * s, 4.2f * s, 12.0f * s, 14.8f * s, strokePaint)
                path.moveTo(7.8f * s, 10.6f * s)
                path.lineTo(12.0f * s, 14.8f * s)
                path.lineTo(16.2f * s, 10.6f * s)
                canvas.drawPath(path, strokePaint)
                canvas.drawLine(5.0f * s, 19.4f * s, 19.0f * s, 19.4f * s, strokePaint)
            }
        }
    }
}
