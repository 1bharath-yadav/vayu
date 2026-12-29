package dev.vayu.bubble

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.Context
import android.content.Intent
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Handler
import android.os.Looper

/**
 * Shizuku-style Wireless Debugging listener:
 * 1. `startListening()` discovers pairing/connect ports via `NsdManager` (no UI clutter).
 * 2. As soon as pairing service is found (or Dev Options tapped), posts the code-only notification.
 * 3. User enters only the 6-digit code -> `AdbPairReceiver` pairs, pins `:5555`, and re-probes.
 */
object SelfAdbPairManager {
    const val CHANNEL_ID = "vayu_adb_pair"
    const val NOTIF_ID = 7880
    const val KEY_PAIR_CODE = "adb_pair_code"
    const val PREF_PAIR_PORT = "adb_nsd_pair_port"
    const val PREF_CONNECT_PORT = "adb_nsd_connect_port"
    private const val SERVICE_PAIR = "_adb-tls-pairing._tcp."
    private const val SERVICE_CONNECT = "_adb-tls-connect._tcp."

    @Volatile var listening: Boolean = false
        private set
    @Volatile var notifActive: Boolean = false
        private set
    @Volatile private var connectedShown: Boolean = false

    private val mainHandler = Handler(Looper.getMainLooper())
    private var dismissRunnable: Runnable? = null
    private var nsd: NsdManager? = null
    private var pairListener: NsdManager.DiscoveryListener? = null
    private var connListener: NsdManager.DiscoveryListener? = null

    fun startListening(context: Context) {
        val appCtx = context.applicationContext
        stop(appCtx)
        val prefs = appCtx.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
        prefs.edit().remove(PREF_PAIR_PORT).remove(PREF_CONNECT_PORT).apply()

        val mgr = appCtx.getSystemService(Context.NSD_SERVICE) as? NsdManager ?: return
        nsd = mgr
        listening = true
        pairListener = makeDiscoveryListener(appCtx, mgr, isPairing = true)
        connListener = makeDiscoveryListener(appCtx, mgr, isPairing = false)
        runCatching { mgr.discoverServices(SERVICE_PAIR, NsdManager.PROTOCOL_DNS_SD, pairListener) }
        runCatching { mgr.discoverServices(SERVICE_CONNECT, NsdManager.PROTOCOL_DNS_SD, connListener) }
    }

    fun openDevOptionsWithPrompt(context: Context) {
        val appCtx = context.applicationContext
        if (!listening) startListening(appCtx)
        postNotification(appCtx, "Enter pairing code", "Open Pair device with pairing code")
        SelfAdbHelper.openDevOptions(appCtx)
    }

    fun stop(context: Context) {
        val mgr = nsd ?: context.applicationContext.getSystemService(Context.NSD_SERVICE) as? NsdManager
        pairListener?.let { runCatching { mgr?.stopServiceDiscovery(it) } }
        connListener?.let { runCatching { mgr?.stopServiceDiscovery(it) } }
        pairListener = null
        connListener = null
        nsd = null
        listening = false
    }

    private fun makeDiscoveryListener(
        context: Context,
        mgr: NsdManager,
        isPairing: Boolean,
    ): NsdManager.DiscoveryListener = object : NsdManager.DiscoveryListener {
        override fun onStartDiscoveryFailed(serviceType: String?, errorCode: Int) {}
        override fun onStopDiscoveryFailed(serviceType: String?, errorCode: Int) {}
        override fun onDiscoveryStarted(serviceType: String?) {}
        override fun onDiscoveryStopped(serviceType: String?) {}
        override fun onServiceLost(serviceInfo: NsdServiceInfo?) {}

        override fun onServiceFound(serviceInfo: NsdServiceInfo) {
            runCatching {
                @Suppress("DEPRECATION")
                mgr.resolveService(serviceInfo, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(si: NsdServiceInfo?, errorCode: Int) {}
                    override fun onServiceResolved(resolved: NsdServiceInfo) {
                        val port = resolved.port
                        if (port <= 0) return
                        val prefs = context.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
                        if (isPairing) {
                            prefs.edit().putInt(PREF_PAIR_PORT, port).apply()
                            postNotification(context, "Pairing found (:$port)", "Enter the 6-digit code")
                            VayuAndroidBridge.emitEvent(
                                "adb_pair_state",
                                org.json.JSONObject().put("state", 2).put("detail", "Pairing found on :$port").toString(),
                            )
                        } else {
                            prefs.edit().putInt(PREF_CONNECT_PORT, port).apply()
                        }
                    }
                })
            }
        }
    }

    fun postNotification(context: Context, title: String, text: String) {
        cancelPendingDismiss()
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, "Self-ADB Pairing", NotificationManager.IMPORTANCE_HIGH),
            )
        }
        val remoteInput = RemoteInput.Builder(KEY_PAIR_CODE).setLabel("6-digit code").build()
        val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
        } else {
            PendingIntent.FLAG_UPDATE_CURRENT
        }
        val replyPi = PendingIntent.getBroadcast(context, 7880, Intent(context, AdbPairReceiver::class.java), flags)
        val action = Notification.Action.Builder(null, "Enter code", replyPi).addRemoteInput(remoteInput).build()
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(context, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(context)
        }
        notifActive = true
        connectedShown = false
        nm.notify(
            NOTIF_ID,
            builder
                .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
                .setContentTitle(title)
                .setContentText(text)
                .addAction(action)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .build(),
        )
    }

    fun postStatus(context: Context, title: String, text: String, timeoutMs: Long = 15_000L) {
        val appCtx = context.applicationContext
        cancelPendingDismiss()
        val nm = appCtx.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, "Self-ADB Pairing", NotificationManager.IMPORTANCE_HIGH),
            )
        }
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(appCtx, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(appCtx)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && timeoutMs > 0L) {
            builder.setTimeoutAfter(timeoutMs)
        }
        notifActive = true
        nm.notify(
            NOTIF_ID,
            builder
                .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
                .setContentTitle(title)
                .setContentText(text)
                .setOngoing(false)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .build(),
        )
        if (timeoutMs > 0L) {
            val r = Runnable { cancelNotification(appCtx) }
            dismissRunnable = r
            mainHandler.postDelayed(r, timeoutMs)
        }
    }

    fun notifyConnected(context: Context) {
        val appCtx = context.applicationContext
        stop(appCtx)
        runCatching { appCtx.stopService(Intent(appCtx, AdbPairService::class.java)) }
        connectedShown = true
        postStatus(appCtx, "Wireless debugging connected", "Connected to 127.0.0.1:5555", timeoutMs = 3_000L)
        VayuAndroidBridge.emitEvent(
            "adb_pair_state",
            org.json.JSONObject().put("state", 0).put("detail", "Connected").toString(),
        )
    }

    fun dismissIfActive(context: Context) {
        if (connectedShown) return
        val nm = context.applicationContext.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
        val hasShadeNotif = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && nm != null) {
            runCatching { nm.activeNotifications.any { it.id == NOTIF_ID || it.id == 7881 } }.getOrDefault(false)
        } else {
            false
        }
        if (listening || notifActive || hasShadeNotif) {
            notifyConnected(context)
        }
    }

    fun cancelNotification(context: Context) {
        cancelPendingDismiss()
        notifActive = false
        connectedShown = false
        val nm = context.applicationContext.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
        nm?.cancel(NOTIF_ID)
    }

    private fun cancelPendingDismiss() {
        dismissRunnable?.let { mainHandler.removeCallbacks(it) }
        dismissRunnable = null
    }
}
