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
    const val PERM_RUN_COMMAND = "com.termux.permission.RUN_COMMAND"
    const val TERMUX_ALLOW_PROP = "mkdir -p ~/.termux && grep -q '^allow-external-apps=true' ~/.termux/termux.properties 2>/dev/null || echo 'allow-external-apps=true' >> ~/.termux/termux.properties && termux-reload-settings"
    const val PHANTOM_FIX_CMD = "adb shell settings put global max_phantom_processes 2147483647"

    fun isTermuxInstalled(context: Context): Boolean = isPackageInstalled(context, TERMUX_PKG)
    fun isTermuxApiInstalled(context: Context): Boolean = isPackageInstalled(context, TERMUX_API_PKG)
    fun hasRunCommandPermission(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.M ||
            context.checkSelfPermission(PERM_RUN_COMMAND) == PackageManager.PERMISSION_GRANTED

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
            Toast.makeText(context, "Termux is not installed", Toast.LENGTH_LONG).show()
            return false
        }
        if (!hasRunCommandPermission(context)) {
            Toast.makeText(
                context,
                "Allow 'Run commands in Termux' permission in Vayu App info",
                Toast.LENGTH_LONG,
            ).show()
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
            if (background && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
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

    /**
     * Silently probe installed Termux binaries, model files, tessdata, and live Ollama tags.
     * Result arrives asynchronously in `TermuxProbeReceiver` via `PendingIntent` callback.
     */
    fun probeEnvironment(context: Context, requestId: Int = 7001): Boolean {
        if (!isTermuxInstalled(context)) return false
        val extraBins = CatalogStore.runtimes.map { it.probeBin }.distinct().joinToString(" ")
        val checkBins = (listOf(
            "sherpa-onnx-offline", "llama-mtmd-cli", "llama-cli", "tesseract",
            "ollama", "whisper-cli", "uv", "termux-clipboard-set", "vayu",
            "omp", "codex", "claude", "opencode", "agy", "rish",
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

    /** Start `vayu daemon` cleanly in Termux with wake-lock + exit verification callback. */
    fun startDaemon(context: Context, port: Int): Boolean {
        if (!isTermuxInstalled(context)) {
            Toast.makeText(context, "Termux not installed", Toast.LENGTH_LONG).show()
            return false
        }
        val script = """
            export PREFIX="${'$'}{PREFIX:-/data/data/com.termux/files/usr}"
            export HOME="${'$'}{HOME:-/data/data/com.termux/files/home}"
            export TMPDIR="${'$'}{TMPDIR:-${'$'}PREFIX/tmp}"
            export PATH="${'$'}HOME/.local/bin:${'$'}HOME/.local/share/mise/shims:${'$'}PREFIX/bin:${'$'}PATH"
            mkdir -p "${'$'}TMPDIR"
            log="${'$'}TMPDIR/vayu-daemon.log"
            if ! command -v vayu >/dev/null 2>&1; then
              echo "vayu binary not found in PATH" >&2
              exit 127
            fi
            command -v termux-wake-lock >/dev/null 2>&1 && termux-wake-lock || true
            export SVDIR="${'$'}PREFIX/var/service"
            if command -v sv >/dev/null 2>&1 && command -v runsvdir >/dev/null 2>&1 && [ -x "${'$'}SVDIR/vayu/run" ]; then
              if ! pgrep -x runsvdir >/dev/null 2>&1; then
                pkill -x vayu 2>/dev/null || true
                sleep 0.2
                if command -v setsid >/dev/null 2>&1; then
                  setsid nohup runsvdir -P "${'$'}SVDIR" >"${'$'}TMPDIR/runsvdir.log" 2>&1 </dev/null &
                else
                  nohup runsvdir -P "${'$'}SVDIR" >"${'$'}TMPDIR/runsvdir.log" 2>&1 </dev/null &
                fi
                sleep 0.5
              fi
              rm -f "${'$'}SVDIR/vayu/down"
              sv-enable vayu >/dev/null 2>&1 || true
              sv up vayu >/dev/null 2>&1 || true
              sleep 0.8
              st=${'$'}(sv status vayu 2>&1 || true)
              case "${'$'}st" in
                run:*) echo "${'$'}st"; exit 0 ;;
              esac
              echo "${'$'}st" >&2
              exit 1
            fi
            pkill -x vayu 2>/dev/null || true
            sleep 0.25
            if command -v setsid >/dev/null 2>&1; then
              setsid nohup vayu daemon start --tcp 127.0.0.1:__PORT__ --allow-prompt >"${'$'}log" 2>&1 </dev/null &
            else
              nohup vayu daemon start --tcp 127.0.0.1:__PORT__ --allow-prompt >"${'$'}log" 2>&1 </dev/null &
            fi
            pid=${'$'}!
            sleep 0.8
            if kill -0 "${'$'}pid" 2>/dev/null; then
              echo "STARTED pid=${'$'}pid"
              exit 0
            fi
            tail -n 6 "${'$'}log" 2>/dev/null >&2 || echo "vayu exited immediately" >&2
            exit 1
        """.trimIndent().replace("__PORT__", port.toString())

        val cbIntent = Intent(context, TermuxProbeReceiver::class.java)
            .putExtra("daemon_start", true)
        if (dispatchRunCommand(context, script, 7099, cbIntent, fallbackToService = true)) {
            Toast.makeText(context, "Starting Vayu daemon…", Toast.LENGTH_SHORT).show()
            return true
        }
        return runScript(context, script, label = "Start Vayu daemon", background = false)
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
            Toast.makeText(context, "Termux is not installed", Toast.LENGTH_LONG).show()
            return false
        }
        if (!hasRunCommandPermission(context)) {
            Toast.makeText(
                context,
                "Allow 'Run commands in Termux' permission in Vayu App info",
                Toast.LENGTH_LONG,
            ).show()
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
