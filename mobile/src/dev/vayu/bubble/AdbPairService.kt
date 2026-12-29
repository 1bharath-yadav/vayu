package dev.vayu.bubble

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.database.ContentObserver
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.Settings
import org.json.JSONObject

/**
 * Short-lived ForegroundService keeping the Wireless Debugging `ContentObserver` +
 * `NsdManager` alive while the user is inside Android Settings → Developer Options.
 * Zero `androidx` deps; pushes state updates to Rune via `VayuAndroidBridge.emitEvent`.
 */
class AdbPairService : Service() {
    companion object {
        const val ACTION_STOP = "dev.vayu.bubble.ACTION_STOP_ADB_PAIR"
        private const val WATCH_CHANNEL_ID = "vayu_adb_watch"
        private const val WATCH_NOTIF_ID = 7881
        private val WIFI_ADB_URI = Settings.Global.getUriFor("adb_wifi_enabled")
    }

    private val handler = Handler(Looper.getMainLooper())
    private var observer: ContentObserver? = null
    @Volatile private var promptPosted = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            SelfAdbPairManager.stop(this)
            SelfAdbPairManager.cancelNotification(this)
            emitState(0, "Stopped")
            stopWatching()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }

        startWatchForeground()
        SelfAdbPairManager.startListening(this)
        registerObserver()

        if (isWifiAdbEnabled(this)) {
            onWifiAdbReady()
        } else {
            emitState(1, "Enable Wireless debugging in Developer options")
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        stopWatching()
        super.onDestroy()
    }

    private fun startWatchForeground() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            nm?.createNotificationChannel(
                NotificationChannel(WATCH_CHANNEL_ID, "Wireless ADB Watcher", NotificationManager.IMPORTANCE_LOW),
            )
        }
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, WATCH_CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        val notif = builder
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setContentTitle("Watching for Wireless Debugging")
            .setContentText("Toggle Wireless debugging on to pair 127.0.0.1:5555")
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()
        startForeground(WATCH_NOTIF_ID, notif)
    }

    private fun registerObserver() {
        if (observer != null) return
        val obs = object : ContentObserver(handler) {
            override fun onChange(selfChange: Boolean) {
                if (isWifiAdbEnabled(this@AdbPairService)) {
                    onWifiAdbReady()
                }
            }
        }
        observer = obs
        runCatching { contentResolver.registerContentObserver(WIFI_ADB_URI, false, obs) }
    }

    private fun stopWatching() {
        observer?.let { runCatching { contentResolver.unregisterContentObserver(it) } }
        observer = null
        promptPosted = false
    }

    private fun onWifiAdbReady() {
        if (!promptPosted) {
            promptPosted = true
            SelfAdbPairManager.postNotification(this, "Enter pairing code", "Open Pair device with pairing code")
        }
        emitState(2, "Open Pair device with pairing code")
    }

    private fun isWifiAdbEnabled(ctx: Context): Boolean = try {
        Settings.Global.getInt(ctx.contentResolver, "adb_wifi_enabled", 0) == 1
    } catch (_: Throwable) {
        false
    }

    private fun emitState(state: Int, detail: String) {
        VayuAndroidBridge.emitEvent(
            "adb_pair_state",
            JSONObject().put("state", state).put("detail", detail).toString(),
        )
    }
}
