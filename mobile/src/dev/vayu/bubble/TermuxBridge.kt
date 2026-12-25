package dev.vayu.bubble

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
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
}
