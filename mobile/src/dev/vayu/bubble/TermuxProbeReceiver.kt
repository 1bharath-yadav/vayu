package dev.vayu.bubble

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import org.json.JSONObject

/**
 * Receives silent stdout/stderr/exitCode from Termux `RUN_COMMAND` probes
 * and updates installed runtimes, models, and live Ollama tags automatically.
 */
class TermuxProbeReceiver : BroadcastReceiver() {
    companion object {
        const val ACTION_PROBE_UPDATED = "dev.vayu.bubble.PROBE_UPDATED"
        const val KEY_INSTALLED_MODELS = "probed_installed_models"
        const val KEY_OLLAMA_TAGS = "probed_ollama_tags"
        const val KEY_ADB_OK = "probed_adb_ok"
        const val KEY_LAST_PROBE_MS = "last_probe_ms"
        const val KEY_LAST_PROBE_ERR = "last_probe_err"
    }

    override fun onReceive(context: Context, intent: Intent) {
        val prefs = context.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
        val bundle = intent.getBundleExtra("result") ?: return
        val internalErr = bundle.getInt("err", Activity.RESULT_OK)
        val exitCode = bundle.getInt("exitCode", -1)
        val stdout = bundle.getString("stdout").orEmpty().trim()
        val stderr = bundle.getString("stderr").orEmpty().trim()

        if (intent.getBooleanExtra("daemon_start", false)) {
            val ok = internalErr == Activity.RESULT_OK && exitCode == 0
            val errMsg = if (ok) "" else {
                bundle.getString("errmsg")?.takeIf { it.isNotBlank() }
                    ?: stderr.ifBlank { stdout.ifBlank { "daemon exit $exitCode" } }
            }
            android.widget.Toast.makeText(
                context,
                if (ok) "Vayu daemon started" else "Daemon failed: ${errMsg.take(120)}",
                if (ok) android.widget.Toast.LENGTH_SHORT else android.widget.Toast.LENGTH_LONG,
            ).show()
            val out = Intent(ACTION_PROBE_UPDATED)
                .setPackage(context.packageName)
                .putExtra("daemon_started", ok)
            if (errMsg.isNotEmpty()) out.putExtra("daemon_err", errMsg)
            context.sendBroadcast(out)
            return
        }

        val installId = intent.getStringExtra("install_id")
        if (installId != null) {
            val label = intent.getStringExtra("install_label") ?: installId
            val ok = internalErr == Activity.RESULT_OK && exitCode == 0
            if (installId == "self-adb") {
                if (ok) {
                    SelfAdbPairManager.notifyConnected(context)
                } else {
                    SelfAdbPairManager.postStatus(
                        context,
                        "Self-ADB pairing failed",
                        "Check code and try Setup again",
                    )
                }
            } else {
                android.widget.Toast.makeText(
                    context,
                    if (ok) "Installed $label" else "Failed $label (exit $exitCode)",
                    android.widget.Toast.LENGTH_SHORT,
                ).show()
            }
            context.sendBroadcast(
                Intent(ACTION_PROBE_UPDATED)
                    .setPackage(context.packageName)
                    .putExtra("finished_install_id", installId),
            )
            // Re-probe installed runtimes/models immediately after install completes.
            TermuxBridge.probeEnvironment(context)
            return
        }

        if (internalErr != Activity.RESULT_OK || exitCode != 0 || stdout.isEmpty()) {
            val msg = bundle.getString("errmsg") ?: stderr.ifBlank { "probe exit $exitCode" }
            prefs.edit().putString(KEY_LAST_PROBE_ERR, msg).apply()
            context.sendBroadcast(Intent(ACTION_PROBE_UPDATED).setPackage(context.packageName))
            return
        }

        runCatching {
            val json = JSONObject(stdout)
            val bins = mutableSetOf<String>()
            json.optJSONArray("bins")?.let { arr ->
                for (i in 0 until arr.length()) bins.add(arr.getString(i))
            }
            val files = mutableSetOf<String>()
            json.optJSONArray("files")?.let { arr ->
                for (i in 0 until arr.length()) files.add(arr.getString(i))
            }
            val ollama = mutableSetOf<String>()
            json.optJSONArray("ollama")?.let { arr ->
                for (i in 0 until arr.length()) ollama.add(arr.getString(i))
            }

            // Map discovered binaries -> runtime IDs.
            val installedRuntimes = mutableSetOf<String>()
            CatalogStore.runtimes.forEach { rt ->
                if (bins.contains(rt.probeBin) || bins.contains(rt.id)) {
                    installedRuntimes.add(rt.id)
                }
            }
            // Fallback static bin names if catalog hasn't loaded yet.
            for (b in bins) {
                when (b) {
                    "sherpa-onnx-offline" -> installedRuntimes.add("sherpa-onnx")
                    "llama-mtmd-cli", "llama-cli" -> installedRuntimes.add("llama-cpp")
                    "whisper-cli" -> installedRuntimes.add("whisper-cpp")
                    "termux-clipboard-set" -> installedRuntimes.add("termux-api")
                    "vayu" -> installedRuntimes.add("vayu-cli")
                    else -> installedRuntimes.add(b)
                }
            }

            // Map discovered model files + tessdata + ollama tags -> model IDs.
            val installedModels = mutableSetOf<String>()
            if (bins.contains("tesseract")) installedModels.add("tesseract-eng")
            CatalogStore.models.forEach { m ->
                val hit = files.any { f -> f == m.match || f.contains(m.match, ignoreCase = true) } ||
                    ollama.any { t -> t.equals(m.match, ignoreCase = true) }
                if (hit) installedModels.add(m.id)
            }
            installedModels.addAll(files)

            val adbOk = json.optBoolean("adb_ok", false)
            if (adbOk) {
                SelfAdbPairManager.dismissIfActive(context)
            }
            prefs.edit()
                .putStringSet(VayuPrefs.KEY_SETUP_INSTALLED, installedRuntimes)
                .putStringSet(KEY_INSTALLED_MODELS, installedModels)
                .putStringSet(KEY_OLLAMA_TAGS, ollama)
                .putBoolean(KEY_ADB_OK, adbOk)
                .putLong(KEY_LAST_PROBE_MS, System.currentTimeMillis())
                .remove(KEY_LAST_PROBE_ERR)
                .apply()
        }.onFailure { e ->
            prefs.edit().putString(KEY_LAST_PROBE_ERR, e.message ?: "parse error").apply()
        }

        context.sendBroadcast(Intent(ACTION_PROBE_UPDATED).setPackage(context.packageName))
    }
}
