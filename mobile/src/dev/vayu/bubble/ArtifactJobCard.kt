package dev.vayu.bubble

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView

/** Animated job progress/completion card with output open/share/copy actions. */
object ArtifactJobCard {
    fun render(
        ctx: Context,
        box: LinearLayout,
        job: JobItem,
        showVerboseLogs: Boolean,
        onToggleVerboseLogs: () -> Unit,
        onCancelJob: (String) -> Unit,
    ) {
        val jCard = ctx.makeCard(UiPalette.surface)
        val statusColor = when (job.status) {
            "running" -> UiPalette.green
            "done" -> UiPalette.mint
            "cancelled" -> UiPalette.amber
            else -> UiPalette.red
        }
        val head = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            if (job.status != "running") {
                val badge = TextView(ctx).apply {
                    text = if (job.status == "done") "✓" else "✕"
                    textSize = 12f
                    gravity = Gravity.CENTER
                    setTextColor(UiPalette.ink)
                    typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
                    background = roundedBg(statusColor, ctx.dp(999).toFloat())
                    scaleX = 0.5f
                    scaleY = 0.5f
                    alpha = 0f
                    animate()
                        .scaleX(1f)
                        .scaleY(1f)
                        .alpha(1f)
                        .setDuration(260L)
                        .setInterpolator(android.view.animation.OvershootInterpolator(2.0f))
                        .start()
                }
                addView(badge, LinearLayout.LayoutParams(ctx.dp(22), ctx.dp(22)).apply { marginEnd = ctx.dp(8) })
            }
            val info = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                val pct = job.progressPct?.let { " · ${it.toInt()}%" }.orEmpty()
                addView(ctx.makeLabel("${job.label} · ${job.status}$pct", 13f, statusColor, bold = true))
                if (job.statusLine.isNotBlank()) addView(ctx.makeLabel(job.statusLine, 11f, UiPalette.muted))
            }
            addView(info, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
            if (job.logs.isNotEmpty() || job.status == "running") {
                addView(
                    ctx.makePillBadge(
                        if (showVerboseLogs) "Hide logs" else "Verbose",
                        UiPalette.muted,
                        UiPalette.surfaceAlt,
                    ).apply { setOnClickListener { onToggleVerboseLogs() } },
                    LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                        if (job.status == "running") marginEnd = ctx.dp(6)
                    },
                )
            }
            if (job.status == "running") {
                addView(ctx.makePillBadge("Cancel", UiPalette.red, UiPalette.surfaceAlt).apply {
                    setOnClickListener { onCancelJob(job.id) }
                })
            }
        }
        jCard.addView(head)
        if (job.status == "running" || job.progressPct != null) {
            jCard.addView(ctx.spacer(6))
            val bar = ProgressBar(ctx, null, android.R.attr.progressBarStyleHorizontal).apply {
                isIndeterminate = job.status == "running" && job.progressPct == null
                max = 100
                progress = (job.progressPct ?: 0f).toInt().coerceIn(0, 100)
            }
            jCard.addView(bar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ctx.dp(6)))
        }
        val outList = if (job.status == "done" && job.actionId != "install-dep") {
            job.outputs.ifEmpty { if (job.outputPath.isNotBlank()) listOf(job.outputPath) else emptyList() }
        } else {
            emptyList()
        }
        if (outList.isNotEmpty()) {
            jCard.addView(ctx.spacer(10))
            if (outList.size > 1) {
                val batchHead = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    addView(
                        ctx.makeLabel("${outList.size} outputs ready", 11.5f, UiPalette.text, bold = true),
                        LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f),
                    )
                    addView(ctx.makePillBadge("Share all", UiPalette.ink, UiPalette.white).apply {
                        setOnClickListener { VayuFileProvider.shareFiles(ctx, outList) }
                    })
                }
                jCard.addView(batchHead)
                jCard.addView(ctx.spacer(6))
            }
            outList.forEachIndexed { idx, p ->
                val fName = p.substringAfterLast('/')
                val kind = VayuFileProvider.readerHint(p)
                val outRow = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(0, ctx.dp(5), 0, ctx.dp(5))
                    val info = LinearLayout(ctx).apply {
                        orientation = LinearLayout.VERTICAL
                        addView(ctx.makeLabel(fName, 12f, UiPalette.text, bold = true).apply {
                            maxLines = 1
                            ellipsize = TextUtils.TruncateAt.MIDDLE
                        })
                        addView(ctx.makeLabel(kind, 10.5f, UiPalette.muted))
                    }
                    addView(info, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(6) })
                    addView(ctx.makePillBadge("Open", UiPalette.ink, UiPalette.white).apply {
                        setOnClickListener { VayuFileProvider.openFile(ctx, p) }
                    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ctx.dp(6) })
                    addView(ctx.makePillBadge("Share", UiPalette.text, UiPalette.surfaceAlt).apply {
                        setOnClickListener { VayuFileProvider.shareFiles(ctx, listOf(p)) }
                    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = ctx.dp(6) })
                    addView(ctx.makePillBadge("Copy", UiPalette.muted, UiPalette.surfaceAlt).apply {
                        setOnClickListener { ctx.copyToClipboard("output path", p) }
                    })
                }
                jCard.addView(outRow)
                if (idx < outList.lastIndex) jCard.addView(ctx.makeHairline())
            }
        }
        if (showVerboseLogs && job.logs.isNotEmpty()) {
            jCard.addView(ctx.spacer(8))
            jCard.addView(ctx.makeLabel(job.logs.takeLast(14).joinToString("\n"), 10.5f, UiPalette.muted, mono = true))
        }
        box.addView(jCard)
    }

}
