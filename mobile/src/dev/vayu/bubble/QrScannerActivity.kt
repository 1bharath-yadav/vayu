package dev.vayu.bubble

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.graphics.drawable.GradientDrawable
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.ImageReader
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.util.Size
import android.util.TypedValue
import android.view.Gravity
import android.view.Surface
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.sin

/**
 * Pure Android-framework Camera2 QR scanner (zero androidx / Play Services / MLKit deps).
 * Extracts Y-plane grayscale frames and decodes them offline via `VayuAndroidBridge.nativeDecodeQr`
 * (`rqrr` pure Rust).
 */
class QrScannerActivity : Activity() {
    companion object {
        private const val REQ_CAMERA = 2201
        private const val SCAN_INTERVAL_MS = 220L
        private const val MAX_SCAN_PIXELS = 640 * 480
    }

    private lateinit var surfaceView: SurfaceView
    @Volatile private var surfaceReady = false
    private lateinit var torchBtn: TextView
    private lateinit var statusView: TextView

    private var cameraThread: HandlerThread? = null
    private var cameraHandler: Handler? = null
    private var cameraDevice: CameraDevice? = null
    private var captureSession: CameraCaptureSession? = null
    private var previewBuilder: CaptureRequest.Builder? = null
    private var imageReader: ImageReader? = null
    private var cameraId: String? = null
    private var hasFlash = false
    private var torchOn = false
    private var lastScanMs = 0L
    private val decoded = AtomicBoolean(false)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        window.statusBarColor = Color.BLACK
        window.navigationBarColor = Color.BLACK

        val root = FrameLayout(this).apply { setBackgroundColor(Color.BLACK) }

        surfaceView = SurfaceView(this).apply {
            holder.addCallback(holderCallback)
        }
        root.addView(surfaceView, FrameLayout.LayoutParams(-1, -1))

        root.addView(ScanOverlayView(this), FrameLayout.LayoutParams(-1, -1))

        // Top controls: Close (left) and Torch toggle (right).
        val topBar = FrameLayout(this).apply {
            val padH = dp(18)
            val padTop = dp(42)
            setPadding(padH, padTop, padH, dp(12))
        }
        val closeBtn = pillButton("×") {
            finish()
        }.apply {
            textSize = 22f
            minWidth = dp(44)
            minimumHeight = dp(44)
            setPadding(0, 0, 0, dp(2))
        }
        topBar.addView(closeBtn, FrameLayout.LayoutParams(dp(44), dp(44), Gravity.START or Gravity.CENTER_VERTICAL))

        torchBtn = pillButton("Torch") { toggleTorch() }.apply {
            visibility = View.GONE
            setPadding(dp(16), 0, dp(16), 0)
        }
        topBar.addView(torchBtn, FrameLayout.LayoutParams(-2, dp(40), Gravity.END or Gravity.CENTER_VERTICAL))
        root.addView(topBar, FrameLayout.LayoutParams(-1, -2, Gravity.TOP))

        // Bottom caption + manual code fallback.
        val bottom = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(24), dp(12), dp(24), dp(48))
        }
        bottom.addView(TextView(this).apply {
            text = "Scan QR Code"
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 20f)
            paint.isFakeBoldText = true
            gravity = Gravity.CENTER
        })
        statusView = TextView(this).apply {
            text = "Point at the QR from vayu pair --remote"
            setTextColor(Color.parseColor("#B8B8B2"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
            gravity = Gravity.CENTER
            setPadding(0, dp(6), 0, dp(18))
        }
        bottom.addView(statusView)

        val manualBtn = pillButton("Enter code manually") {
            VayuAndroidBridge.emitEvent("qr_manual", "{}")
            finish()
        }.apply {
            setPadding(dp(22), dp(11), dp(22), dp(11))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
        }
        bottom.addView(manualBtn, LinearLayout.LayoutParams(-2, -2))
        root.addView(bottom, FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM))

        setContentView(root)
    }

    override fun onResume() {
        super.onResume()
        startCameraThread()
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQ_CAMERA)
            return
        }
        if (surfaceReady) {
            openCamera(surfaceView.width, surfaceView.height)
        }
    }

    override fun onPause() {
        closeCamera()
        stopCameraThread()
        super.onPause()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        if (requestCode == REQ_CAMERA) {
            if (grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
                if (surfaceReady) {
                    openCamera(surfaceView.width, surfaceView.height)
                }
            } else {
                statusView.text = "Camera permission denied — tap Enter code manually"
            }
        }
    }

    private val holderCallback = object : SurfaceHolder.Callback {
        override fun surfaceCreated(holder: SurfaceHolder) {
            surfaceReady = true
            if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                openCamera(surfaceView.width, surfaceView.height)
            }
        }
        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {}
        override fun surfaceDestroyed(holder: SurfaceHolder) {
            surfaceReady = false
            closeCamera()
        }
    }

    private fun startCameraThread() {
        if (cameraThread != null) return
        cameraThread = HandlerThread("vayu-qr-camera").also {
            it.start()
            cameraHandler = Handler(it.looper)
        }
    }

    private fun stopCameraThread() {
        cameraThread?.quitSafely()
        runCatching { cameraThread?.join(400L) }
        cameraThread = null
        cameraHandler = null
    }

    @Suppress("MissingPermission")
    private fun openCamera(viewW: Int, viewH: Int) {
        val manager = getSystemService(Context.CAMERA_SERVICE) as CameraManager
        val chosen = pickBackCamera(manager) ?: run {
            statusView.text = "No camera available — tap Enter code manually"
            return
        }
        cameraId = chosen.first
        val chars = chosen.second
        hasFlash = chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true
        runOnUiThread { torchBtn.visibility = if (hasFlash) View.VISIBLE else View.GONE }

        val map = chars.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP) ?: return
        val yuvSizes = map.getOutputSizes(android.graphics.ImageFormat.YUV_420_888) ?: return
        val scanSize = pickScanSize(yuvSizes)
        val previewSizes = map.getOutputSizes(SurfaceHolder::class.java) ?: return
        val previewSize = pickPreviewSize(previewSizes, viewW, viewH)
        surfaceView.holder.setFixedSize(previewSize.width, previewSize.height)

        imageReader?.close()
        imageReader = ImageReader.newInstance(
            scanSize.width,
            scanSize.height,
            android.graphics.ImageFormat.YUV_420_888,
            2,
        ).also { reader ->
            reader.setOnImageAvailableListener({ r -> processFrame(r) }, cameraHandler)
        }

        runCatching {
            manager.openCamera(chosen.first, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) {
                    cameraDevice = camera
                    createPreviewSession(camera)
                }
                override fun onDisconnected(camera: CameraDevice) {
                    camera.close()
                    cameraDevice = null
                }
                override fun onError(camera: CameraDevice, error: Int) {
                    camera.close()
                    cameraDevice = null
                    runOnUiThread { statusView.text = "Camera error ($error) — enter code manually" }
                }
            }, cameraHandler)
        }.onFailure {
            statusView.text = "Could not start camera — enter code manually"
        }
    }

    @Suppress("DEPRECATION")
    private fun createPreviewSession(camera: CameraDevice) {
        val previewSurface: Surface = surfaceView.holder.surface
        if (!previewSurface.isValid) return
        val readerSurface = imageReader?.surface ?: return
        val builder = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply {
            addTarget(previewSurface)
            addTarget(readerSurface)
            set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
            set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_ON)
        }
        previewBuilder = builder
        runCatching {
            camera.createCaptureSession(
                listOf(previewSurface, readerSurface),
                object : CameraCaptureSession.StateCallback() {
                    override fun onConfigured(session: CameraCaptureSession) {
                        if (cameraDevice == null) return
                        captureSession = session
                        runCatching { session.setRepeatingRequest(builder.build(), null, cameraHandler) }
                    }
                    override fun onConfigureFailed(session: CameraCaptureSession) {
                        runOnUiThread { statusView.text = "Preview setup failed — enter code manually" }
                    }
                },
                cameraHandler,
            )
        }
    }

    private fun processFrame(reader: ImageReader) {
        val img = reader.acquireLatestImage() ?: return
        try {
            if (decoded.get()) return
            val now = SystemClock.elapsedRealtime()
            if (now - lastScanMs < SCAN_INTERVAL_MS) return
            lastScanMs = now

            val w = img.width
            val h = img.height
            if (w <= 0 || h <= 0 || w * h > MAX_SCAN_PIXELS) return

            val plane = img.planes[0]
            val buf = plane.buffer
            val rowStride = plane.rowStride
            val pixelStride = plane.pixelStride
            val luma = ByteArray(w * h)
            if (pixelStride == 1 && rowStride == w) {
                buf.get(luma, 0, w * h)
            } else {
                var dst = 0
                for (y in 0 until h) {
                    val rowBase = y * rowStride
                    if (pixelStride == 1) {
                        buf.position(rowBase)
                        buf.get(luma, dst, w)
                        dst += w
                    } else {
                        for (x in 0 until w) {
                            luma[dst++] = buf.get(rowBase + x * pixelStride)
                        }
                    }
                }
            }

            val result = runCatching { VayuAndroidBridge.nativeDecodeQr(w, h, luma) }.getOrNull()
            if (!result.isNullOrBlank() && decoded.compareAndSet(false, true)) {
                VayuAndroidBridge.emitEvent("qr_scanned", result)
                runOnUiThread {
                    hapticAck()
                    finish()
                }
            }
        } finally {
            img.close()
        }
    }

    private fun toggleTorch() {
        val session = captureSession ?: return
        val builder = previewBuilder ?: return
        if (!hasFlash) return
        torchOn = !torchOn
        builder.set(
            CaptureRequest.FLASH_MODE,
            if (torchOn) CaptureRequest.FLASH_MODE_TORCH else CaptureRequest.FLASH_MODE_OFF,
        )
        runCatching { session.setRepeatingRequest(builder.build(), null, cameraHandler) }
        torchBtn.text = if (torchOn) "Torch On" else "Torch"
    }

    private fun closeCamera() {
        runCatching { captureSession?.close() }
        captureSession = null
        runCatching { cameraDevice?.close() }
        cameraDevice = null
        runCatching { imageReader?.close() }
        imageReader = null
    }

    private fun hapticAck() {
        runCatching {
            val vib = getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                vib?.vibrate(VibrationEffect.createOneShot(40L, VibrationEffect.DEFAULT_AMPLITUDE))
            } else {
                @Suppress("DEPRECATION")
                vib?.vibrate(40L)
            }
        }
    }

    private fun pickBackCamera(manager: CameraManager): Pair<String, CameraCharacteristics>? {
        var fallback: Pair<String, CameraCharacteristics>? = null
        for (id in manager.cameraIdList) {
            val c = manager.getCameraCharacteristics(id)
            val facing = c.get(CameraCharacteristics.LENS_FACING)
            if (facing == CameraCharacteristics.LENS_FACING_BACK) return id to c
            if (fallback == null) fallback = id to c
        }
        return fallback
    }

    private fun pickScanSize(sizes: Array<Size>): Size {
        val eligible = sizes.filter { it.width * it.height in (320 * 240)..MAX_SCAN_PIXELS }
        return eligible.minByOrNull { abs(it.width - 640) + abs(it.height - 480) }
            ?: sizes.minByOrNull { it.width * it.height }
            ?: Size(640, 480)
    }

    private fun pickPreviewSize(sizes: Array<Size>, viewW: Int, viewH: Int): Size {
        val target = if (viewW > 0 && viewH > 0) viewW.toFloat() / viewH else 0.56f
        return sizes
            .filter { it.width <= 1280 && it.height <= 960 }
            .minByOrNull { abs((it.height.toFloat() / it.width) - target) + abs(it.width - 640) * 0.0005f }
            ?: sizes.minByOrNull { it.width * it.height }
            ?: Size(640, 480)
    }

    private fun pillButton(label: String, onClick: () -> Unit): TextView = TextView(this).apply {
        text = label
        setTextColor(Color.WHITE)
        gravity = Gravity.CENTER
        background = GradientDrawable().apply {
            setColor(Color.parseColor("#CC1A1A1A"))
            cornerRadius = dp(999).toFloat()
            setStroke(dp(1), Color.parseColor("#33FFFFFF"))
        }
        setOnClickListener { onClick() }
    }

    private fun dp(v: Int): Int =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

    /** Minimalist dark viewfinder scrim with coral corner brackets and sweeping scan line. */
    private class ScanOverlayView(ctx: Context) : View(ctx) {
        private val scrim = Paint().apply { color = Color.parseColor("#A6000000") }
        private val bracket = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.parseColor("#D97757")
            strokeWidth = 8f
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
        }
        private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.parseColor("#E57757")
            strokeWidth = 5f
            strokeCap = Paint.Cap.ROUND
        }
        private val box = RectF()
        private val startMs = SystemClock.elapsedRealtime()

        init {
            // Avoid GPU freelist contention on older PowerVR/MediaTek drivers alongside RuneActivity.
            setLayerType(View.LAYER_TYPE_SOFTWARE, null)
        }

        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            val w = width.toFloat()
            val h = height.toFloat()
            val side = min(w, h) * 0.66f
            val left = (w - side) * 0.5f
            val top = (h - side) * 0.42f
            val right = left + side
            val bottom = top + side
            box.set(left, top, right, bottom)

            // 4 scrim rectangles around the viewfinder (fast, hardware-accelerated).
            canvas.drawRect(0f, 0f, w, top, scrim)
            canvas.drawRect(0f, bottom, w, h, scrim)
            canvas.drawRect(0f, top, left, bottom, scrim)
            canvas.drawRect(right, top, w, bottom, scrim)

            val seg = side * 0.14f
            // Top-left
            canvas.drawLine(left, top + seg, left, top, bracket)
            canvas.drawLine(left, top, left + seg, top, bracket)
            // Top-right
            canvas.drawLine(right - seg, top, right, top, bracket)
            canvas.drawLine(right, top, right, top + seg, bracket)
            // Bottom-left
            canvas.drawLine(left, bottom - seg, left, bottom, bracket)
            canvas.drawLine(left, bottom, left + seg, bottom, bracket)
            // Bottom-right
            canvas.drawLine(right - seg, bottom, right, bottom, bracket)
            canvas.drawLine(right, bottom - seg, right, bottom, bracket)

            val phase = (sin(((SystemClock.elapsedRealtime() - startMs) / 950.0)) * 0.5 + 0.5).toFloat()
            val scanY = top + 14f + (side - 28f) * phase
            canvas.drawLine(left + 18f, scanY, right - 18f, scanY, line)
            postInvalidateDelayed(45L)
        }
    }
}
