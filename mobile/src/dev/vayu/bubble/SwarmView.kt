package dev.vayu.bubble

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.Shader
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

data class SwarmOrbitNode(
    val id: String,
    val label: String,
    val subtitle: String,
    val status: String,
    val kind: String, // "main" | "worker" | "session"
    val agent: String = "",
    val sessionId: String = "",
    val task: String = "",
    val stalled: Boolean = false,
)

private data class OrbitParams(
    val ringFrac: Float,
    val aspect: Float,
    val baseAngle: Double,
    val speed: Double,
    val wobbleAmp: Float,
    val wobbleFreq: Double,
    val phase: Double,
)

private data class LightningPulse(
    val fromId: String,
    val toId: String,
    var progress: Float,
    val seed: Float,
    val color: Int,
)

/**
 * Interactive orbital swarm constellation replacing the chat space when Swarm mode is active.
 * - Center: fluid 12-lobe ChakraCore orb representing the main agent
 * - Orbits: real swarm workers + saved chat sessions revolving smoothly on organic elliptical paths
 * - Links: jagged lightning electron arcs with plasma glow on real `swarm_link` events (+ subtle ambient electron on active workers)
 * - Tap any node to switch directly to that agent's chat session and flip back to Chat.
 */
class SwarmConstellationView(
    context: Context,
    private val onNodeSelected: (SwarmOrbitNode) -> Unit,
) : View(context) {
    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val orbitRingPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = dpF(1f)
        color = Color.parseColor("#18ECECE9")
    }
    private val tetherPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = dpF(1.2f)
    }
    private val boltGlowPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val boltCorePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val nodeFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val nodeStrokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val orbPath = Path()
    private val boltPath = Path()
    private val orbFillPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val orbBloomPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val orbCorePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.parseColor("#3AFaf9f5") }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
    }
    private val subPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = Typeface.DEFAULT
    }

    private var mainNode = SwarmOrbitNode(
        id = "parent",
        label = "codex",
        subtitle = "Main agent",
        status = "idle",
        kind = "main",
        agent = "codex",
    )
    private var orbitNodes: List<SwarmOrbitNode> = emptyList()
    private val orbitCache = mutableMapOf<String, OrbitParams>()
    private val positions = mutableMapOf<String, Pair<Float, Float>>()
    private val pulses = mutableListOf<LightningPulse>()
    private val targetFlash = mutableMapOf<String, Float>()

    private var animTime = 0.0
    private var lastFrameMs = 0L
    private var running = false
    private var pressedId: String? = null
    private var voiceState = "IDLE"
    private var hasOnlineDaemon = false

    private val frameRunnable = object : Runnable {
        override fun run() {
            if (!running || visibility != VISIBLE || !isAttachedToWindow) {
                running = false
                return
            }
            val nowMs = System.currentTimeMillis()
            val dt = if (lastFrameMs == 0L) 0.016 else ((nowMs - lastFrameMs).coerceIn(1L, 64L) / 1000.0)
            lastFrameMs = nowMs
            animTime += dt

            val it = pulses.iterator()
            while (it.hasNext()) {
                val p = it.next()
                p.progress += (dt * 0.92f).toFloat()
                if (p.progress >= 1.0f) {
                    targetFlash[p.toId] = 1.0f
                    it.remove()
                }
            }
            val fIt = targetFlash.iterator()
            while (fIt.hasNext()) {
                val entry = fIt.next()
                val next = entry.value - (dt * 2.8f).toFloat()
                if (next <= 0f) fIt.remove() else entry.setValue(next)
            }

            invalidate()
            postOnAnimation(this)
        }
    }

    fun setState(
        main: SwarmOrbitNode,
        orbiters: List<SwarmOrbitNode>,
        daemonVoice: String,
        online: Boolean,
    ) {
        mainNode = main
        orbitNodes = orbiters
        voiceState = daemonVoice.uppercase()
        hasOnlineDaemon = online
        orbiters.forEachIndexed { idx, node ->
            orbitCache.getOrPut(node.id) { computeOrbit(node.id, idx, orbiters.size) }
        }
        val aliveIds = orbiters.map { it.id }.toSet()
        orbitCache.keys.retainAll(aliveIds)
        invalidate()
    }

    fun firePulse(fromId: String, toId: String) {
        val color = when {
            toId == "parent" || fromId == "parent" -> UiPalette.accent
            else -> UiPalette.mint
        }
        pulses.add(
            LightningPulse(
                fromId = fromId.ifBlank { "parent" },
                toId = toId.ifBlank { "parent" },
                progress = 0f,
                seed = ((fromId.hashCode() xor toId.hashCode() xor pulses.size * 31) and 0xFF).toFloat(),
                color = color,
            ),
        )
        if (pulses.size > 12) pulses.removeAt(0)
        ensureRunning()
    }

    private fun computeOrbit(id: String, idx: Int, total: Int): OrbitParams {
        val h = abs(id.hashCode())
        val baseAngle = (idx.toDouble() / total.coerceAtLeast(1)) * (2.0 * PI) + (((h % 41) - 20) * 0.018)
        val band = if (total <= 3) 0.56f + (idx % 2) * 0.14f else 0.44f + (idx % 3) * 0.17f
        val jitterR = ((h / 7) % 13 - 6) * 0.012f
        val dir = if ((h and 1) == 0) 1.0 else -1.0
        val speed = dir * (0.14 + ((h / 13) % 11) * 0.016)
        val aspect = 0.72f + ((h / 23) % 9) * 0.03f
        val wobbleAmp = 0.035f + ((h / 29) % 5) * 0.008f
        val wobbleFreq = 0.35 + ((h / 37) % 5) * 0.09
        val phase = ((h / 43) % 628) / 100.0
        return OrbitParams(
            ringFrac = (band + jitterR).coerceIn(0.40f, 0.80f),
            aspect = aspect.coerceIn(0.66f, 0.96f),
            baseAngle = baseAngle,
            speed = speed,
            wobbleAmp = wobbleAmp,
            wobbleFreq = wobbleFreq,
            phase = phase,
        )
    }

    private fun dpF(v: Float): Float = v * resources.displayMetrics.density

    private fun ensureRunning() {
        if (!running && visibility == VISIBLE && isAttachedToWindow) {
            running = true
            lastFrameMs = 0L
            removeCallbacks(frameRunnable)
            postOnAnimation(frameRunnable)
        }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        ensureRunning()
    }

    override fun onVisibilityChanged(changedView: View, visibility: Int) {
        super.onVisibilityChanged(changedView, visibility)
        if (visibility == VISIBLE) ensureRunning() else {
            running = false
            removeCallbacks(frameRunnable)
        }
    }

    override fun onDetachedFromWindow() {
        running = false
        removeCallbacks(frameRunnable)
        super.onDetachedFromWindow()
    }

    private fun statusColor(node: SwarmOrbitNode): Int {
        if (node.stalled) return UiPalette.amber
        return when (node.status.lowercase()) {
            "working", "running" -> UiPalette.green
            "blocked", "stalled" -> UiPalette.amber
            "done", "idle" -> if (node.kind == "session") UiPalette.muted else UiPalette.mint
            "error", "failed" -> UiPalette.red
            else -> if (node.kind == "session") UiPalette.muted else UiPalette.mint
        }
    }

    private fun resolvePos(id: String, cx: Float, cy: Float): Pair<Float, Float> {
        if (id == "parent" || id == "main" || id == mainNode.id) return cx to cy
        positions[id]?.let { return it }
        return cx to cy
    }

    override fun onDraw(canvas: Canvas) {
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val cx = w * 0.5f
        val cy = h * 0.47f
        val maxR = (w.coerceAtMost(h) * 0.44f).coerceAtLeast(dpF(90f))

        // 1. Subtle deep radial atmosphere behind the constellation
        bgPaint.shader = RadialGradient(
            cx, cy, maxR * 1.15f,
            intArrayOf(Color.parseColor("#1ED97757"), Color.parseColor("#0B7DD3B0"), Color.TRANSPARENT),
            floatArrayOf(0f, 0.45f, 1f),
            Shader.TileMode.CLAMP,
        )
        canvas.drawCircle(cx, cy, maxR * 1.15f, bgPaint)

        // 2. Faint orbital guide rings
        orbitRingPaint.color = Color.parseColor("#14ECECE9")
        canvas.drawOval(cx - maxR * 0.48f, cy - maxR * 0.39f, cx + maxR * 0.48f, cy + maxR * 0.39f, orbitRingPaint)
        orbitRingPaint.color = Color.parseColor("#0DECECE9")
        canvas.drawOval(cx - maxR * 0.72f, cy - maxR * 0.58f, cx + maxR * 0.72f, cy + maxR * 0.58f, orbitRingPaint)
        canvas.drawOval(cx - maxR * 0.94f, cy - maxR * 0.76f, cx + maxR * 0.94f, cy + maxR * 0.76f, orbitRingPaint)

        // 3. Compute organic orbiting positions for every node
        positions.clear()
        positions[mainNode.id] = cx to cy
        positions["parent"] = cx to cy
        orbitNodes.forEach { node ->
            val op = orbitCache.getOrPut(node.id) { computeOrbit(node.id, 0, orbitNodes.size) }
            val ang = op.baseAngle + animTime * op.speed
            val radialMod = 1f + op.wobbleAmp * sin(animTime * op.wobbleFreq + op.phase).toFloat()
            val rx = maxR * op.ringFrac * radialMod
            val ry = rx * op.aspect
            val px = (cx + cos(ang).toFloat() * rx).coerceIn(dpF(42f), w - dpF(42f))
            val py = (cy + sin(ang).toFloat() * ry).coerceIn(dpF(42f), h - dpF(72f))
            positions[node.id] = px to py
        }

        // 4. Subtle tethers + ambient electron bead for active working workers
        orbitNodes.forEach { node ->
            val (px, py) = positions[node.id] ?: return@forEach
            val active = node.status.lowercase() in setOf("working", "running")
            val acc = statusColor(node)
            tetherPaint.color = if (active) {
                Color.argb(85, Color.red(acc), Color.green(acc), Color.blue(acc))
            } else {
                Color.parseColor("#22ECECE9")
            }
            drawCurvedTether(canvas, cx, cy, px, py, node.id.hashCode())

            if (active) {
                // Smooth ambient electron sliding along tether between worker & main agent
                val phase = ((animTime * 0.55 + (abs(node.id.hashCode()) % 100) / 100.0) % 1.0).toFloat()
                val dirT = if ((node.id.hashCode() and 1) == 0) phase else 1f - phase
                val (ex, ey) = curvedPoint(cx, cy, px, py, node.id.hashCode(), dirT)
                nodeFillPaint.color = Color.argb(72, Color.red(acc), Color.green(acc), Color.blue(acc))
                canvas.drawCircle(ex, ey, dpF(6.5f), nodeFillPaint)
                nodeFillPaint.color = UiPalette.white
                canvas.drawCircle(ex, ey, dpF(2.4f), nodeFillPaint)
            }
        }

        // 5. Real `swarm_link` jagged lightning electron arcs
        pulses.forEach { pl ->
            val (ax, ay) = resolvePos(pl.fromId, cx, cy)
            val (bx, by) = resolvePos(pl.toId, cx, cy)
            drawLightningBolt(canvas, ax, ay, bx, by, pl)
        }

        // 6. Central 12-lobe fluid ChakraCore main agent orb
        drawMainOrb(canvas, cx, cy, maxR)

        // 7. Orbiting agent/session nodes
        orbitNodes.forEach { node ->
            val (px, py) = positions[node.id] ?: return@forEach
            drawOrbitNode(canvas, node, px, py)
        }
    }

    private fun curvedPoint(x0: Float, y0: Float, x1: Float, y1: Float, seed: Int, t: Float): Pair<Float, Float> {
        val dx = x1 - x0
        val dy = y1 - y0
        val len = hypot(dx, dy).coerceAtLeast(1f)
        val nx = -dy / len
        val ny = dx / len
        val curve = (if ((seed and 2) == 0) 1f else -1f) * len * 0.14f
        val mx = (x0 + x1) * 0.5f + nx * curve
        val my = (y0 + y1) * 0.5f + ny * curve
        val u = 1f - t
        return (u * u * x0 + 2f * u * t * mx + t * t * x1) to (u * u * y0 + 2f * u * t * my + t * t * y1)
    }

    private fun drawCurvedTether(canvas: Canvas, x0: Float, y0: Float, x1: Float, y1: Float, seed: Int) {
        val dx = x1 - x0
        val dy = y1 - y0
        val len = hypot(dx, dy).coerceAtLeast(1f)
        val nx = -dy / len
        val ny = dx / len
        val curve = (if ((seed and 2) == 0) 1f else -1f) * len * 0.14f
        boltPath.reset()
        boltPath.moveTo(x0, y0)
        boltPath.quadTo((x0 + x1) * 0.5f + nx * curve, (y0 + y1) * 0.5f + ny * curve, x1, y1)
        canvas.drawPath(boltPath, tetherPaint)
    }

    private fun drawLightningBolt(canvas: Canvas, ax: Float, ay: Float, bx: Float, by: Float, pl: LightningPulse) {
        val dx = bx - ax
        val dy = by - ay
        val len = hypot(dx, dy).coerceAtLeast(1f)
        val nx = -dy / len
        val ny = dx / len
        val head = (pl.progress * 1.28f).coerceAtMost(1f)
        val tail = (head - 0.46f).coerceAtLeast(0f)
        val alpha = ((1f - pl.progress * 0.85f).coerceIn(0f, 1f) * 255).toInt()
        val segs = 7

        boltPath.reset()
        for (i in 0..segs) {
            val u = tail + (head - tail) * (i.toFloat() / segs)
            val jitter = if (i == 0 || i == segs) 0f else {
                sin((pl.seed + i * 2.9 + animTime * 34.0)).toFloat() * dpF(6.5f)
            }
            val px = ax + dx * u + nx * jitter
            val py = ay + dy * u + ny * jitter
            if (i == 0) boltPath.moveTo(px, py) else boltPath.lineTo(px, py)
        }

        boltGlowPaint.strokeWidth = dpF(5.5f)
        boltGlowPaint.color = Color.argb((alpha * 0.35f).toInt(), Color.red(pl.color), Color.green(pl.color), Color.blue(pl.color))
        canvas.drawPath(boltPath, boltGlowPaint)

        boltGlowPaint.strokeWidth = dpF(2.6f)
        boltGlowPaint.color = Color.argb((alpha * 0.78f).toInt(), Color.red(pl.color), Color.green(pl.color), Color.blue(pl.color))
        canvas.drawPath(boltPath, boltGlowPaint)

        boltCorePaint.strokeWidth = dpF(1.3f)
        boltCorePaint.color = Color.argb(alpha, 255, 255, 255)
        canvas.drawPath(boltPath, boltCorePaint)

        // Leading glowing electron bead
        val hx = ax + dx * head
        val hy = ay + dy * head
        nodeFillPaint.color = Color.argb((alpha * 0.48f).toInt(), Color.red(pl.color), Color.green(pl.color), Color.blue(pl.color))
        canvas.drawCircle(hx, hy, dpF(8f), nodeFillPaint)
        nodeFillPaint.color = Color.argb(alpha, 255, 255, 255)
        canvas.drawCircle(hx, hy, dpF(3.2f), nodeFillPaint)
    }

    private fun drawMainOrb(canvas: Canvas, cx: Float, cy: Float, maxR: Float) {
        val baseR = (maxR * 0.23f).coerceIn(dpF(28f), dpF(42f))
        val breathe = 1f + 0.04f * sin(animTime * 2.1).toFloat()
        val press = if (pressedId == mainNode.id) 0.93f else 1f
        val r = baseR * breathe * press
        val spin = (animTime * 28.0).toFloat() % 360f

        val (c1, c2) = when {
            !hasOnlineDaemon -> UiPalette.muted to UiPalette.border
            voiceState == "LISTENING" -> UiPalette.green to UiPalette.mint
            voiceState == "PROCESSING" || voiceState == "THINKING" -> UiPalette.mint to UiPalette.accent
            voiceState == "ERROR" -> UiPalette.red to UiPalette.amber
            else -> UiPalette.accent to UiPalette.white
        }

        // Arrival flash ring when electron hits main agent
        val flash = targetFlash["parent"] ?: 0f
        if (flash > 0f) {
            nodeStrokePaint.strokeWidth = dpF(2.2f)
            nodeStrokePaint.color = Color.argb((flash * 200).toInt(), 250, 249, 245)
            canvas.drawCircle(cx, cy, r * (1.15f + (1f - flash) * 0.45f), nodeStrokePaint)
        }

        orbBloomPaint.shader = RadialGradient(
            cx, cy, r * 2.0f,
            intArrayOf(Color.argb(if (hasOnlineDaemon) 72 else 24, Color.red(c1), Color.green(c1), Color.blue(c1)), Color.TRANSPARENT),
            floatArrayOf(0.2f, 1f),
            Shader.TileMode.CLAMP,
        )
        canvas.drawCircle(cx, cy, r * 2.0f, orbBloomPaint)

        // 12-lobe organic scalloped ChakraCore silhouette
        val lobes = 12
        val samples = 72
        orbPath.reset()
        for (i in 0..samples) {
            val a = (i.toDouble() / samples) * 2.0 * PI
            val wave = 1.0 + 0.085 * sin(a * lobes + spin * 0.04) + 0.03 * cos(a * 5 - animTime * 1.6)
            val px = cx + (cos(a) * r * wave).toFloat()
            val py = cy + (sin(a) * r * wave).toFloat()
            if (i == 0) orbPath.moveTo(px, py) else orbPath.lineTo(px, py)
        }
        orbPath.close()

        orbFillPaint.shader = LinearGradient(
            cx - r, cy - r, cx + r, cy + r,
            intArrayOf(c1, c2),
            null,
            Shader.TileMode.CLAMP,
        )
        canvas.drawPath(orbPath, orbFillPaint)
        canvas.drawCircle(cx, cy, r * 0.36f, orbCorePaint)

        // Center label below main orb
        textPaint.textSize = dpF(13f)
        textPaint.color = UiPalette.text
        canvas.drawText(mainNode.label, cx, cy + r + dpF(17f), textPaint)
        subPaint.textSize = dpF(10f)
        subPaint.color = if (hasOnlineDaemon) UiPalette.muted else UiPalette.amber
        canvas.drawText(mainNode.subtitle.take(20), cx, cy + r + dpF(30f), subPaint)
    }

    private fun drawOrbitNode(canvas: Canvas, node: SwarmOrbitNode, px: Float, py: Float) {
        val isWorker = node.kind == "worker"
        val acc = statusColor(node)
        val active = node.status.lowercase() in setOf("working", "running")
        val press = if (pressedId == node.id) 0.90f else 1f
        val baseR = dpF(if (isWorker) 20f else 16f) * press

        // Pulse ring when working or struck by lightning bolt
        val flash = targetFlash[node.id] ?: 0f
        if (active) {
            val pulse = (sin(animTime * 4.5 + node.id.hashCode()).toFloat() * 0.5f + 0.5f)
            nodeStrokePaint.strokeWidth = dpF(1.6f)
            nodeStrokePaint.color = Color.argb((45 + pulse * 95).toInt(), Color.red(acc), Color.green(acc), Color.blue(acc))
            canvas.drawCircle(px, py, baseR + dpF(4f + pulse * 5f), nodeStrokePaint)
        }
        if (flash > 0f) {
            nodeStrokePaint.strokeWidth = dpF(2.2f)
            nodeStrokePaint.color = Color.argb((flash * 220).toInt(), 255, 255, 255)
            canvas.drawCircle(px, py, baseR + dpF((1f - flash) * 14f), nodeStrokePaint)
        }

        // Translucent warm-charcoal circle node
        nodeFillPaint.color = if (isWorker) Color.parseColor("#EA20201F") else Color.parseColor("#D91D1D1C")
        canvas.drawCircle(px, py, baseR, nodeFillPaint)
        nodeStrokePaint.strokeWidth = dpF(if (isWorker) 2.0f else 1.3f)
        nodeStrokePaint.color = acc
        canvas.drawCircle(px, py, baseR, nodeStrokePaint)

        // Inner status spark dot
        nodeFillPaint.color = acc
        canvas.drawCircle(px, py, dpF(if (isWorker) 5.0f else 3.6f), nodeFillPaint)

        // Clean short label below node
        val shortLabel = if (node.label.length > 13) node.label.take(12) + "…" else node.label
        textPaint.textSize = dpF(if (isWorker) 11f else 10f)
        textPaint.color = if (isWorker) UiPalette.text else UiPalette.muted
        canvas.drawText(shortLabel, px, py + baseR + dpF(13f), textPaint)
        if (node.subtitle.isNotBlank()) {
            subPaint.textSize = dpF(9f)
            subPaint.color = if (node.stalled) UiPalette.amber else UiPalette.navInactiveText
            canvas.drawText(node.subtitle.take(14), px, py + baseR + dpF(24f), subPaint)
        }
    }

    private fun hitTest(x: Float, y: Float): SwarmOrbitNode? {
        val hitPad = dpF(34f)
        for (node in orbitNodes.asReversed()) {
            val (px, py) = positions[node.id] ?: continue
            if (hypot(x - px, y - py) <= hitPad) return node
        }
        val (cx, cy) = positions[mainNode.id] ?: return null
        if (hypot(x - cx, y - cy) <= dpF(48f)) return mainNode
        return null
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                pressedId = hitTest(event.x, event.y)?.id
                invalidate()
                return pressedId != null
            }
            MotionEvent.ACTION_MOVE -> {
                val nowHit = hitTest(event.x, event.y)?.id
                if (nowHit != pressedId) {
                    pressedId = nowHit
                    invalidate()
                }
                return true
            }
            MotionEvent.ACTION_UP -> {
                val hit = hitTest(event.x, event.y)
                pressedId = null
                invalidate()
                if (hit != null) {
                    performClick()
                    onNodeSelected(hit)
                }
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                pressedId = null
                invalidate()
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    override fun performClick(): Boolean = super.performClick()
}

/** Layout wrapper hosting `SwarmConstellationView` + clean bottom status pill strip. */
object SwarmView {
    fun build(
        ctx: Context,
        online: Boolean,
        mainNode: SwarmOrbitNode,
        orbitNodes: List<SwarmOrbitNode>,
        workerCount: Int,
        sessionCount: Int,
        daemonVoice: String,
        onCanvasRef: (SwarmConstellationView) -> Unit,
        onRefresh: () -> Unit,
        onSelectNode: (SwarmOrbitNode) -> Unit,
    ): LinearLayout {
        val wrap = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        }
        val canvas = SwarmConstellationView(ctx, onSelectNode)
        canvas.setState(mainNode, orbitNodes, daemonVoice, online)
        onCanvasRef(canvas)
        wrap.addView(
            canvas,
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )

        // Compact honest status / legend footer pill
        val footer = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = roundedBg(UiPalette.surface, ctx.dp(18).toFloat(), UiPalette.border, ctx.dp(1))
            setPadding(ctx.dp(14), ctx.dp(10), ctx.dp(12), ctx.dp(10))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply {
                topMargin = ctx.dp(4)
                bottomMargin = ctx.dp(6)
            }
        }
        val infoCol = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        val summary = when {
            !online -> "Daemon offline — connect to inspect live swarm"
            workerCount == 0 && sessionCount == 0 -> "Main agent active · no workers or saved chats yet"
            workerCount > 0 && sessionCount > 0 -> "$workerCount workers · $sessionCount chats orbiting"
            workerCount > 0 -> "$workerCount live swarm workers"
            else -> "$sessionCount saved sessions orbiting"
        }
        infoCol.addView(ctx.makeLabel(summary, 12f, if (online) UiPalette.text else UiPalette.amber, bold = true).apply {
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        infoCol.addView(ctx.makeLabel("Tap any orbiting agent to open its chat", 11f, UiPalette.muted))
        footer.addView(infoCol, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = ctx.dp(8) })
        footer.addView(ctx.makePillBadge("Refresh", UiPalette.text, UiPalette.surfaceAlt).apply {
            setOnClickListener { onRefresh() }
        })
        wrap.addView(footer)
        return wrap
    }
}
