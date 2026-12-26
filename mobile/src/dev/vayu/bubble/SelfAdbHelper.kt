package dev.vayu.bubble

import android.content.Context
import android.content.Intent
import android.provider.Settings
import android.widget.Toast

/**
 * Minimal Termux self-ADB helper (`127.0.0.1:5555`).
 * Zero bottom-sheet clutter: pairs via Shizuku-style notification code prompt.
 */
object SelfAdbHelper {
    const val PINNED_SERIAL = "127.0.0.1:5555"

    fun openDevOptions(context: Context) {
        runCatching {
            context.startActivity(
                Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }.onFailure {
            Toast.makeText(context, "Open Settings → Developer options", Toast.LENGTH_SHORT).show()
        }
    }

    fun pairAndPin(context: Context, pairPort: String, code: String, connectPort: String): Boolean {
        val pp = pairPort.trim()
        val cc = code.trim()
        val cp = connectPort.trim()
        if (pp.isEmpty() || cc.isEmpty()) return false
        val postFix = "(command -v adb >/dev/null 2>&1 || pkg install -y android-tools) && " +
            "adb -s $PINNED_SERIAL shell 'settings put global settings_enable_monitor_phantom_procs false; cmd deviceidle whitelist +com.termux' >/dev/null 2>&1 || true"
        val script = if (cp.isNotEmpty()) {
            "(command -v adb >/dev/null 2>&1 || pkg install -y android-tools) && " +
                "adb pair 127.0.0.1:$pp $cc && " +
                "adb connect 127.0.0.1:$cp && " +
                "adb -s 127.0.0.1:$cp tcpip 5555 && sleep 1 && " +
                "adb connect $PINNED_SERIAL && " +
                "adb disconnect 127.0.0.1:$cp >/dev/null 2>&1 || true; $postFix"
        } else {
            "(command -v adb >/dev/null 2>&1 || pkg install -y android-tools) && " +
                "adb pair 127.0.0.1:$pp $cc && " +
                "adb connect $PINNED_SERIAL >/dev/null 2>&1 || true; $postFix"
        }
        return TermuxBridge.installDirect(context, script, "Self-ADB", "self-adb")
    }
}
