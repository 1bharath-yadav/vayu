package dev.vayu.bubble

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.util.DisplayMetrics
import android.view.WindowManager
import java.io.BufferedReader
import java.io.ByteArrayOutputStream
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference

/**
 * Standard Android MediaProjection foreground service (no Shizuku, root, or ADB required).
 * Serves latest PNG frame strictly on loopback `127.0.0.1:7879` for `vayu observe`.
 */
class ScreenCaptureService : Service() {
    companion object {
        const val ACTION_START = "dev.vayu.bubble.CAPTURE_START"
        const val ACTION_STOP = "dev.vayu.bubble.CAPTURE_STOP"
        const val EXTRA_RESULT_CODE = "result_code"
        const val EXTRA_RESULT_DATA = "result_data"
        const val LOOPBACK_PORT = 7879
        private const val CHANNEL_ID = "vayu_capture_channel"
        private const val NOTIF_ID = 7879

        @Volatile
        var running: Boolean = false
            private set
    }

    private val handler = Handler(Looper.getMainLooper())
    private val serverExec = Executors.newCachedThreadPool()
    private val latestPng = AtomicReference<ByteArray?>(null)
    private var projection: MediaProjection? = null
    private var virtualDisplay: VirtualDisplay? = null
    private var imageReader: ImageReader? = null
    private var serverSocket: ServerSocket? = null
    private var captureWidth: Int = 0
    private var captureHeight: Int = 0

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }
        val code = intent?.getIntExtra(EXTRA_RESULT_CODE, Activity.RESULT_CANCELED) ?: Activity.RESULT_CANCELED
        @Suppress("DEPRECATION")
        val data: Intent? = intent?.getParcelableExtra(EXTRA_RESULT_DATA)
        if (code != Activity.RESULT_OK || data == null) {
            stopSelf()
            return START_NOT_STICKY
        }

        val notif = buildNotification()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIF_ID, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        } else {
            startForeground(NOTIF_ID, notif)
        }
        running = true
        startLoopbackServer()
        startProjection(code, data)
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        running = false
        runCatching { serverSocket?.close() }
        serverSocket = null
        serverExec.shutdownNow()
        runCatching { virtualDisplay?.release() }
        virtualDisplay = null
        runCatching { imageReader?.close() }
        imageReader = null
        runCatching { projection?.stop() }
        projection = null
        latestPng.set(null)
        super.onDestroy()
    }

    private fun buildNotification(): Notification {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val mgr = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val ch = NotificationChannel(CHANNEL_ID, "Vayu Screen Capture", NotificationManager.IMPORTANCE_LOW)
            mgr.createNotificationChannel(ch)
        }
        val stopPi = PendingIntent.getService(
            this,
            1,
            Intent(this, ScreenCaptureService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        return builder
            .setContentTitle("Vayu Screen Capture")
            .setContentText("Loopback 127.0.0.1:$LOOPBACK_PORT")
            .setSmallIcon(android.R.drawable.ic_menu_camera)
            .addAction(Notification.Action.Builder(null, "Stop", stopPi).build())
            .setOngoing(true)
            .build()
    }

    private fun startProjection(resultCode: Int, data: Intent) {
        val mgr = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        val proj = mgr.getMediaProjection(resultCode, data) ?: run {
            android.util.Log.e("VayuCapture", "getMediaProjection returned null")
            stopSelf()
            return
        }
        // Required on Android 14+ before createVirtualDisplay().
        proj.registerCallback(object : MediaProjection.Callback() {
            override fun onStop() {
                android.util.Log.i("VayuCapture", "MediaProjection stopped")
                handler.post { stopSelf() }
            }
        }, handler)

        val metrics = DisplayMetrics()
        val wm = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        @Suppress("DEPRECATION")
        wm.defaultDisplay.getRealMetrics(metrics)
        captureWidth = metrics.widthPixels.coerceAtLeast(1)
        captureHeight = metrics.heightPixels.coerceAtLeast(1)
        val density = metrics.densityDpi.coerceAtLeast(1)

        val reader = ImageReader.newInstance(captureWidth, captureHeight, PixelFormat.RGBA_8888, 2)
        reader.setOnImageAvailableListener({ r ->
            val img = r.acquireLatestImage() ?: return@setOnImageAvailableListener
            try {
                val plane = img.planes[0]
                val buf = plane.buffer
                val pixelStride = plane.pixelStride
                val rowStride = plane.rowStride
                val rowPad = rowStride - pixelStride * captureWidth
                val raw = Bitmap.createBitmap(
                    captureWidth + rowPad / pixelStride,
                    captureHeight,
                    Bitmap.Config.ARGB_8888,
                )
                raw.copyPixelsFromBuffer(buf)
                val cropped = if (rowPad == 0) raw else Bitmap.createBitmap(raw, 0, 0, captureWidth, captureHeight)
                val out = ByteArrayOutputStream()
                cropped.compress(Bitmap.CompressFormat.PNG, 100, out)
                if (cropped !== raw) raw.recycle()
                cropped.recycle()
                latestPng.set(out.toByteArray())
            } catch (t: Throwable) {
                android.util.Log.e("VayuCapture", "frame encode error", t)
            } finally {
                img.close()
            }
        }, handler)

        virtualDisplay = proj.createVirtualDisplay(
            "vayu-observe",
            captureWidth,
            captureHeight,
            density,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            reader.surface,
            null,
            handler,
        )
        imageReader = reader
        projection = proj
    }

    private fun startLoopbackServer() {
        serverExec.execute {
            try {
                // Bind IPv4 127.0.0.1 explicitly — getLoopbackAddress() can return ::1 (IPv6-only) on Android 17.
                val ss = ServerSocket(LOOPBACK_PORT, 4, InetAddress.getByName("127.0.0.1"))
                serverSocket = ss
                android.util.Log.i("VayuCapture", "listening on 127.0.0.1:$LOOPBACK_PORT")
                while (running && !ss.isClosed) {
                    val client = ss.accept()
                    serverExec.execute { handleClient(client) }
                }
            } catch (t: Throwable) {
                android.util.Log.e("VayuCapture", "loopback server error", t)
            }
        }
    }

    private fun handleClient(sock: Socket) {
        sock.use { s ->
            runCatching {
                s.soTimeout = 3000
                val reader = BufferedReader(InputStreamReader(s.getInputStream(), Charsets.UTF_8))
                val reqLine = reader.readLine() ?: return@runCatching
                val path = reqLine.split(" ").getOrNull(1) ?: "/"
                val os = s.getOutputStream()
                when {
                    path.startsWith("/screen.png") -> {
                        var png = latestPng.get()
                        var tries = 0
                        while (png == null && tries < 8 && running) {
                            Thread.sleep(60)
                            png = latestPng.get()
                            tries++
                        }
                        if (png != null) {
                            os.write("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: ${png.size}\r\nConnection: close\r\n\r\n".toByteArray())
                            os.write(png)
                        } else {
                            val body = "no frame yet".toByteArray()
                            os.write("HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/plain\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n".toByteArray())
                            os.write(body)
                        }
                    }
                    path.startsWith("/size") -> {
                        val body = "Physical size: ${captureWidth}x${captureHeight}\n".toByteArray()
                        os.write("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n".toByteArray())
                        os.write(body)
                    }
                    else -> {
                        val body = "{\"ok\":true,\"width\":$captureWidth,\"height\":$captureHeight}\n".toByteArray()
                        os.write("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n".toByteArray())
                        os.write(body)
                    }
                }
                os.flush()
            }
        }
    }
}
