package dev.vayu.bubble

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.ImageReader
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.util.Base64
import android.util.Size
import org.json.JSONObject
import kotlin.math.abs

/**
 * Pure Android-framework Camera2 streamer (zero androidx / Play Services / Termux:API deps).
 * Captures compact JPEG frames at ~1 FPS and emits base64 payloads to Rust via
 * `VayuAndroidBridge.emitEvent("camera_frame", ...)`, keeping lines well under 256 KB.
 */
object LiveCameraStreamer {
    private const val REQ_LIVE_CAMERA = 2204
    private const val FRAME_INTERVAL_MS = 1000L
    private const val MAX_B64_CHARS = 200_000
    private const val TARGET_WIDTH = 640
    private const val TARGET_HEIGHT = 480

    @Volatile private var running = false
    private var cameraThread: HandlerThread? = null
    private var cameraHandler: Handler? = null
    private var cameraDevice: CameraDevice? = null
    private var captureSession: CameraCaptureSession? = null
    private var imageReader: ImageReader? = null
    private var lastEmitMs = 0L

    fun start(ctx: Context, activity: Activity?, facing: String): Boolean {
        if (ctx.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            if (activity != null) {
                runCatching { activity.requestPermissions(arrayOf(Manifest.permission.CAMERA), REQ_LIVE_CAMERA) }
            }
            VayuAndroidBridge.emitEvent("toast", "Grant Camera permission and toggle Camera again")
            return false
        }
        stop()
        val mgr = ctx.getSystemService(Context.CAMERA_SERVICE) as? CameraManager ?: return false
        val camId = pickCameraId(mgr, facing) ?: run {
            VayuAndroidBridge.emitEvent("toast", "No Android camera found")
            return false
        }
        val size = pickJpegSize(mgr, camId)
        running = true
        lastEmitMs = 0L

        val thread = HandlerThread("vayu-live-cam").also { it.start() }
        val handler = Handler(thread.looper)
        cameraThread = thread
        cameraHandler = handler

        val reader = ImageReader.newInstance(size.width, size.height, ImageFormat.JPEG, 2)
        reader.setOnImageAvailableListener({ r ->
            val img = runCatching { r.acquireLatestImage() }.getOrNull() ?: return@setOnImageAvailableListener
            try {
                if (!running) return@setOnImageAvailableListener
                val now = SystemClock.elapsedRealtime()
                if (now - lastEmitMs < FRAME_INTERVAL_MS) return@setOnImageAvailableListener
                val buf = img.planes.firstOrNull()?.buffer ?: return@setOnImageAvailableListener
                val bytes = ByteArray(buf.remaining())
                buf.get(bytes)
                if (bytes.size < 128) return@setOnImageAvailableListener
                val b64 = Base64.encodeToString(bytes, Base64.NO_WRAP)
                if (b64.length > MAX_B64_CHARS) return@setOnImageAvailableListener
                lastEmitMs = now
                VayuAndroidBridge.emitEvent(
                    "camera_frame",
                    JSONObject().put("jpeg_b64", b64).toString(),
                )
            } finally {
                runCatching { img.close() }
            }
        }, handler)
        imageReader = reader

        return try {
            mgr.openCamera(camId, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) {
                    if (!running) {
                        runCatching { camera.close() }
                        return
                    }
                    cameraDevice = camera
                    startRepeating(camera, reader, handler)
                }

                override fun onDisconnected(camera: CameraDevice) {
                    runCatching { camera.close() }
                    stop()
                }

                override fun onError(camera: CameraDevice, error: Int) {
                    runCatching { camera.close() }
                    stop()
                    VayuAndroidBridge.emitEvent("toast", "Camera error ($error)")
                }
            }, handler)
            true
        } catch (_: SecurityException) {
            stop()
            VayuAndroidBridge.emitEvent("toast", "Camera permission denied")
            false
        } catch (e: Exception) {
            stop()
            VayuAndroidBridge.emitEvent("toast", "Camera failed: ${e.message ?: "error"}")
            false
        }
    }

    private fun startRepeating(camera: CameraDevice, reader: ImageReader, handler: Handler) {
        val surface = reader.surface
        val req = runCatching {
            camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply {
                addTarget(surface)
                set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO)
                set(CaptureRequest.CONTROL_AE_MODE, CaptureRequest.CONTROL_AE_MODE_ON)
                set(CaptureRequest.JPEG_QUALITY, 60.toByte())
            }
        }.getOrNull() ?: return

        @Suppress("DEPRECATION")
        runCatching {
            camera.createCaptureSession(listOf(surface), object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(session: CameraCaptureSession) {
                    if (!running) return
                    captureSession = session
                    runCatching { session.setRepeatingRequest(req.build(), null, handler) }
                }

                override fun onConfigureFailed(session: CameraCaptureSession) {
                    stop()
                    VayuAndroidBridge.emitEvent("toast", "Camera session configure failed")
                }
            }, handler)
        }
    }

    fun stop() {
        running = false
        runCatching { captureSession?.stopRepeating() }
        runCatching { captureSession?.close() }
        captureSession = null
        runCatching { cameraDevice?.close() }
        cameraDevice = null
        runCatching { imageReader?.close() }
        imageReader = null
        cameraThread?.quitSafely()
        cameraThread = null
        cameraHandler = null
    }

    private fun pickCameraId(mgr: CameraManager, facing: String): String? {
        val want = if (facing.equals("back", ignoreCase = true) || facing.equals("rear", ignoreCase = true)) {
            CameraCharacteristics.LENS_FACING_BACK
        } else {
            CameraCharacteristics.LENS_FACING_FRONT
        }
        val ids = runCatching { mgr.cameraIdList }.getOrNull().orEmpty()
        var fallback: String? = null
        for (id in ids) {
            val chars = runCatching { mgr.getCameraCharacteristics(id) }.getOrNull() ?: continue
            val lens = chars.get(CameraCharacteristics.LENS_FACING)
            if (lens == want) return id
            if (fallback == null) fallback = id
        }
        return fallback
    }

    private fun pickJpegSize(mgr: CameraManager, camId: String): Size {
        val chars = runCatching { mgr.getCameraCharacteristics(camId) }.getOrNull()
        val map = chars?.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
        val sizes = map?.getOutputSizes(ImageFormat.JPEG).orEmpty()
        val targetPixels = TARGET_WIDTH * TARGET_HEIGHT
        return sizes
            .filter { it.width in 320..960 && it.height in 240..720 }
            .minByOrNull { abs(it.width * it.height - targetPixels) }
            ?: sizes.minByOrNull { it.width * it.height }
            ?: Size(TARGET_WIDTH, TARGET_HEIGHT)
    }
}
