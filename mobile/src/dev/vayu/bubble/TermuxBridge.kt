package dev.vayu.bubble

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.widget.Toast

/** Bridge for Termux `RUN_COMMAND` execution and `Termux:API` fallbacks when Android APIs lack permission or services. */
object TermuxBridge {
    const val TERMUX_PKG = "com.termux"
    const val TERMUX_API_PKG = "com.termux.api"
    const val TERMUX_BASH = "/data/data/com.termux/files/usr/bin/bash"
    const val TERMUX_ALLOW_PROP = "mkdir -p ~/.termux && grep -q '^allow-external-apps=true' ~/.termux/termux.properties 2>/dev/null || echo 'allow-external-apps=true' >> ~/.termux/termux.properties && termux-reload-settings"
    const val PHANTOM_FIX_CMD = "adb shell settings put global max_phantom_processes 2147483647"

    fun isTermuxInstalled(context: Context): Boolean = isPackageInstalled(context, TERMUX_PKG)
    fun isTermuxApiInstalled(context: Context): Boolean = isPackageInstalled(context, TERMUX_API_PKG)

    private fun isPackageInstalled(context: Context, pkg: String): Boolean = try {
        @Suppress("DEPRECATION")
        context.packageManager.getPackageInfo(pkg, PackageManager.GET_ACTIVITIES)
        true
    } catch (_: Exception) {
        false
    }

    /** Launch a bash script inside Termux (copies to clipboard with clear instructions if Termux or permission is missing). */
    fun runScript(
        context: Context,
        script: String,
        label: String = "Vayu setup script",
        background: Boolean = false,
    ): Boolean {
        if (!isTermuxInstalled(context)) {
            context.copyToClipboard(label, script)
            Toast.makeText(context, "Termux not installed — $label copied", Toast.LENGTH_LONG).show()
            return false
        }
        return try {
            val intent = Intent("com.termux.RUN_COMMAND").apply {
                setClassName(TERMUX_PKG, "com.termux.app.RunCommandService")
                putExtra("com.termux.RUN_COMMAND_PATH", TERMUX_BASH)
                putExtra("com.termux.RUN_COMMAND_ARGUMENTS", arrayOf("-lc", script))
                putExtra("com.termux.RUN_COMMAND_BACKGROUND", background)
                putExtra("com.termux.RUN_COMMAND_SESSION_ACTION", "0")
            }
            context.startService(intent)
            Toast.makeText(context, "Sent $label to Termux", Toast.LENGTH_SHORT).show()
            true
        } catch (_: SecurityException) {
            context.copyToClipboard(label, script)
            Toast.makeText(
                context,
                "Grant Termux RUN_COMMAND permission & allow-external-apps=true — script copied",
                Toast.LENGTH_LONG,
            ).show()
            false
        } catch (_: Exception) {
            context.copyToClipboard(label, script)
            Toast.makeText(
                context,
                "Enable allow-external-apps=true in ~/.termux/termux.properties — script copied",
                Toast.LENGTH_LONG,
            ).show()
            false
        }
    }

    /** Speak text via `termux-tts-speak` when Android TTS engine isn't ready or user prefers Termux:API. */
    fun speakViaTermuxApi(context: Context, text: String, lang: String): Boolean {
        val safe = text.replace("'", "'\"'\"'")
        val langFlag = if (lang != "auto") "-l '$lang'" else ""
        val cmd = "command -v termux-tts-speak >/dev/null && termux-tts-speak $langFlag '$safe'"
        return runScript(context, cmd, label = "termux-tts-speak", background = true)
    }

    /** Trigger `termux-speech-to-text` and copy recognized text to clipboard when native SpeechRecognizer is missing. */
    fun listenViaTermuxApi(context: Context): Boolean {
        val cmd = "command -v termux-speech-to-text >/dev/null && out=\$(termux-speech-to-text) && echo \"\$out\" | termux-clipboard-set && echo \"Heard: \$out\""
        return runScript(context, cmd, label = "termux-speech-to-text", background = false)
    }

    /**
     * Silently probe installed Termux binaries, model files, tessdata, and live Ollama tags.
     * Result arrives asynchronously in `TermuxProbeReceiver` via `PendingIntent` callback.
     */
    fun probeEnvironment(context: Context, requestId: Int = 7001): Boolean {
        if (!isTermuxInstalled(context)) return false
        val extraBins = CatalogStore.runtimes.map { it.probeBin }.distinct().joinToString(" ")
        val checkBins = (listOf(
            "sherpa-onnx-offline", "llama-mtmd-cli", "llama-cli", "tesseract",
            "ollama", "whisper-cli", "uv", "termux-tts-speak", "vayu",
            "omp", "codex", "claude", "opencode", "rish",
        ) + extraBins.split(" ").filter { it.isNotBlank() }).distinct().joinToString(" ")

        val probeCmd = """
            export PATH="${'$'}HOME/.local/bin:${'$'}HOME/.bun/bin:${'$'}HOME/.local/share/mise/shims:${'$'}PREFIX/bin:${'$'}PATH"
            bins=""
            for b in __CHECK_BINS__; do
              if command -v "${'$'}b" >/dev/null 2>&1; then bins="${'$'}{bins}\"${'$'}b\","; fi
            done
            bins="${'$'}{bins%,}"
            files=""
            for f in ${'$'}(ls -1 "${'$'}HOME/.local/share/vayu/models" 2>/dev/null || true); do
              files="${'$'}{files}\"${'$'}f\",";
            done
            if [ -f "${'$'}PREFIX/share/tessdata/tel.traineddata" ]; then files="${'$'}{files}\"tel.traineddata\","; fi
            files="${'$'}{files%,}"
            ollama=""
            if command -v curl >/dev/null 2>&1; then
              raw=${'$'}(curl -sS -m 1 http://127.0.0.1:11434/api/tags 2>/dev/null || true)
              if [ -n "${'$'}raw" ]; then
                ollama=${'$'}(printf '%s' "${'$'}raw" | sed -n 's/.*"name":"\([^"]*\)".*/"\1"/p' | paste -sd, - 2>/dev/null || true)
              fi
            fi
            adb_ok=false
            if command -v adb >/dev/null 2>&1; then
              st=${'$'}(adb -s 127.0.0.1:5555 get-state 2>/dev/null || true)
              if [ "${'$'}st" = "device" ]; then adb_ok=true; fi
            fi
            printf '{"bins":[%s],"files":[%s],"ollama":[%s],"adb_ok":%s}\n' "${'$'}bins" "${'$'}files" "${'$'}ollama" "${'$'}adb_ok"
        """.trimIndent().replace("__CHECK_BINS__", checkBins)

        val cbIntent = Intent(context, TermuxProbeReceiver::class.java).putExtra("probe_id", requestId)
        return dispatchRunCommand(context, probeCmd, requestId, cbIntent, fallbackToService = true)
    }

    /**
     * Run an install command silently in Termux background with completion callback;
     * if background execution fails, falls back to launching Termux foreground session.
     */
    fun installDirect(
        context: Context,
        script: String,
        label: String,
        installId: String,
    ): Boolean {
        if (!isTermuxInstalled(context)) {
            context.copyToClipboard(label, script)
            Toast.makeText(context, "Termux not installed — $label copied", Toast.LENGTH_LONG).show()
            return false
        }
        val reqId = (installId.hashCode() and 0x7fff) + 8000
        val cbIntent = Intent(context, TermuxProbeReceiver::class.java)
            .putExtra("install_id", installId)
            .putExtra("install_label", label)
        if (dispatchRunCommand(context, script, reqId, cbIntent, fallbackToService = false)) {
            Toast.makeText(context, "Installing $label…", Toast.LENGTH_SHORT).show()
            return true
        }
        // Fallback: open Termux so the user can watch or complete the install.
        return runScript(context, script, label = label, background = false)
    }

    private fun dispatchRunCommand(
        context: Context,
        script: String,
        requestId: Int,
        callbackIntent: Intent,
        fallbackToService: Boolean,
    ): Boolean {
        val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            PendingIntent.FLAG_ONE_SHOT or PendingIntent.FLAG_MUTABLE
        } else {
            PendingIntent.FLAG_ONE_SHOT
        }
        val pending = PendingIntent.getBroadcast(context, requestId, callbackIntent, flags)
        val runIntent = Intent("com.termux.RUN_COMMAND").apply {
            setClassName(TERMUX_PKG, "com.termux.app.RunCommandService")
            putExtra("com.termux.RUN_COMMAND_PATH", TERMUX_BASH)
            putExtra("com.termux.RUN_COMMAND_ARGUMENTS", arrayOf("-lc", script))
            putExtra("com.termux.RUN_COMMAND_WORKDIR", "/data/data/com.termux/files/home")
            putExtra("com.termux.RUN_COMMAND_BACKGROUND", true)
            putExtra("com.termux.RUN_COMMAND_PENDING_INTENT", pending)
        }
        return runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(runIntent)
            } else {
                context.startService(runIntent)
            }
            true
        }.getOrElse {
            if (fallbackToService) {
                runCatching { context.startService(runIntent); true }.getOrDefault(false)
            } else {
                false
            }
        }
    }
}
