package dev.vayu.bubble

import android.app.ActivityManager
import android.app.Application
import android.app.ApplicationExitInfo
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Process
import android.os.SystemClock
import android.provider.Settings
import android.system.Os
import android.util.Log
import java.io.BufferedReader
import java.io.InputStreamReader
import java.util.ArrayDeque
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Hardware-agnostic GPU health watchdog for Rune on Android.
 *
 * No device/SoC/model names are hardcoded. Any phone starts on Vulkan by default and
 * automatically latches `RUNE_CPU_FIRST=only` (Rune's built-in `CpuPainter` via
 * `ANativeWindow_lock`) for the current OS fingerprint + app version if:
 * 1. A previous foreground session ended in a reboot (`BOOT_COUNT` increased), native crash,
 *    ANR, or repeated abnormal foreground kills (`>= 2`).
 * 2. The app's own PID logs a Vulkan/GPU/swapchain error (`logcat --pid=<myPid>`).
 * 3. `SurfaceView` recreates rapidly (`>= 4` times in `8 s`) while continuously resumed.
 */
object GpuHealthGuard {
    private const val TAG = "VayuGpu"
    private const val PREFS_NAME = "vayu_gpu_health"
    private const val KEY_ENV = "env_key"
    private const val KEY_FORCE_CPU = "force_cpu"
    private const val KEY_PENDING = "probe_pending"
    private const val KEY_BOOT = "probe_boot_count"
    private const val KEY_STRIKES = "probe_strikes"
    private const val FLICKER_WINDOW_MS = 8_000L
    private const val FLICKER_LIMIT = 4

    private val FATAL_LOG_TOKENS = listOf(
        "a gpu error went uncaptured",
        "vulkan out of memory",
        "out_of_device_memory",
        "out_of_host_memory",
        "error_device_lost",
        "device lost",
        "egl_bad_alloc",
        "surface abandoned",
        "dequeuebuffer failed",
        "swapchain refused",
        "swapchain configuration failed",
        "graphics rendering failed",
    )

    @Volatile private var usingCpu = false
    @Volatile private var foreground = false
    @Volatile private var appRef: Application? = null
    private val watcherStarted = AtomicBoolean(false)
    private val switchedOnce = AtomicBoolean(false)
    private val surfaceTimes = ArrayDeque<Long>()

    fun applyBeforeNativeLoad(app: Application) {
        appRef = app
        val prefs = app.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val envKey = currentEnvKey(app)
        if (prefs.getString(KEY_ENV, null) != envKey) {
            prefs.edit()
                .clear()
                .putString(KEY_ENV, envKey)
                .commit()
        }

        if (!prefs.getBoolean(KEY_FORCE_CPU, false) && prefs.getBoolean(KEY_PENDING, false)) {
            val prevBoot = prefs.getInt(KEY_BOOT, -1)
            val currBoot = currentBootCount(app)
            val rebooted = prevBoot >= 0 && currBoot > prevBoot
            val exitReason = lastExitReason(app)
            val benignExit = isBenignExit(exitReason)
            val badExit = exitReason == ApplicationExitInfo.REASON_CRASH_NATIVE ||
                exitReason == ApplicationExitInfo.REASON_ANR
            if (benignExit && !rebooted) {
                // Ignore `adb install`, `am force-stop`, and user swipe-away kills.
                prefs.edit()
                    .putBoolean(KEY_PENDING, false)
                    .commit()
            } else {
                val strikes = prefs.getInt(KEY_STRIKES, 0) + 1
                if (rebooted || badExit || strikes >= 2) {
                    Log.w(TAG, "Auto-switching to CPU fallback (rebooted=$rebooted badExit=$badExit strikes=$strikes exit=$exitReason)")
                    prefs.edit()
                        .putBoolean(KEY_FORCE_CPU, true)
                        .putBoolean(KEY_PENDING, false)
                        .putInt(KEY_STRIKES, strikes)
                        .commit()
                } else {
                    prefs.edit()
                        .putBoolean(KEY_PENDING, false)
                        .putInt(KEY_STRIKES, strikes)
                        .commit()
                }
            }
        }

        if (prefs.getBoolean(KEY_FORCE_CPU, false)) {
            usingCpu = true
            setCpuEnv()
            Log.i(TAG, "CPU fallback active (RUNE_CPU_FIRST=only)")
            return
        }

        startLogWatcher(app)
    }

    fun onRuneResumed() {
        foreground = true
        synchronized(surfaceTimes) { surfaceTimes.clear() }
        if (usingCpu) return
        val app = appRef ?: return
        app.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_PENDING, true)
            .putInt(KEY_BOOT, currentBootCount(app))
            .commit()
    }

    fun onRunePaused() {
        foreground = false
        synchronized(surfaceTimes) { surfaceTimes.clear() }
        if (usingCpu) return
        val app = appRef ?: return
        app.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_PENDING, false)
            .commit()
    }

    private fun startLogWatcher(app: Application) {
        if (!watcherStarted.compareAndSet(false, true)) return
        val pid = Process.myPid()
        Thread({
            try {
                val proc = ProcessBuilder("logcat", "--pid=$pid", "-T", "1", "-v", "raw")
                    .redirectErrorStream(true)
                    .start()
                BufferedReader(InputStreamReader(proc.inputStream)).use { reader ->
                    while (!switchedOnce.get()) {
                        val line = reader.readLine() ?: break
                        val lower = line.lowercase()
                        val matchedFault = FATAL_LOG_TOKENS.firstOrNull { lower.contains(it) }
                        if (matchedFault != null) {
                            tripAndRestart(app, "gpu-fault: $matchedFault")
                            proc.destroy()
                            return@Thread
                        }
                        if (foreground && lower.contains("creating surface for consumer") && lower.contains("surfaceview[dev.vayu.bubble/")) {
                            if (recordSurfaceChurn()) {
                                tripAndRestart(app, "surface-flicker: >=$FLICKER_LIMIT recreations/${FLICKER_WINDOW_MS}ms")
                                proc.destroy()
                                return@Thread
                            }
                        }
                    }
                }
            } catch (t: Throwable) {
                Log.w(TAG, "GPU log watcher exited: ${t.message}")
            }
        }, "vayu-gpu-watch").apply {
            isDaemon = true
            start()
        }
    }

    private fun recordSurfaceChurn(): Boolean {
        val now = SystemClock.uptimeMillis()
        synchronized(surfaceTimes) {
            surfaceTimes.addLast(now)
            while (surfaceTimes.isNotEmpty() && now - surfaceTimes.first() > FLICKER_WINDOW_MS) {
                surfaceTimes.removeFirst()
            }
            return surfaceTimes.size >= FLICKER_LIMIT
        }
    }

    private fun tripAndRestart(app: Application, reason: String) {
        if (!switchedOnce.compareAndSet(false, true)) return
        Log.w(TAG, "Tripped auto CPU fallback ($reason); restarting onto RUNE_CPU_FIRST=only")
        app.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_FORCE_CPU, true)
            .putBoolean(KEY_PENDING, false)
            .commit()
        setCpuEnv()
        try {
            val intent = Intent.makeRestartActivityTask(ComponentName(app, "dev.rune.RuneActivity")).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            }
            app.startActivity(intent)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to relaunch RuneActivity: ${t.message}")
        }
        Thread.sleep(150L)
        Process.killProcess(Process.myPid())
    }

    private fun setCpuEnv() {
        try {
            Os.setenv("RUNE_CPU_FIRST", "only", true)
            Os.setenv("RUNE_SYNC_PRESENT", "1", true)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to set RUNE_CPU_FIRST=only: ${t.message}")
        }
    }

    private fun currentBootCount(app: Application): Int = try {
        Settings.Global.getInt(app.contentResolver, Settings.Global.BOOT_COUNT, -1)
    } catch (_: Throwable) {
        -1
    }

    private fun lastExitReason(app: Application): Int {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return -1
        return try {
            val am = app.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager ?: return -1
            am.getHistoricalProcessExitReasons(app.packageName, 0, 1).firstOrNull()?.reason ?: -1
        } catch (_: Throwable) {
            -1
        }
    }

    private fun isBenignExit(reason: Int): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return false
        return reason == ApplicationExitInfo.REASON_USER_REQUESTED ||
            reason == ApplicationExitInfo.REASON_USER_STOPPED ||
            reason == ApplicationExitInfo.REASON_PACKAGE_UPDATED ||
            reason == ApplicationExitInfo.REASON_PACKAGE_STATE_CHANGE ||
            reason == ApplicationExitInfo.REASON_EXIT_SELF
    }

    @Suppress("DEPRECATION")
    private fun currentEnvKey(app: Application): String {
        val (code, updatedAt) = try {
            val info = app.packageManager.getPackageInfo(app.packageName, 0)
            val vc = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) info.longVersionCode else info.versionCode.toLong()
            vc to info.lastUpdateTime
        } catch (_: Throwable) {
            0L to 0L
        }
        return "${Build.FINGERPRINT}|$code|$updatedAt"
    }
}
