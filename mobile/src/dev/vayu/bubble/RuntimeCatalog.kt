package dev.vayu.bubble

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.widget.Toast

object RuntimeCatalog {
    const val TERMUX_PKG = "com.termux"
    const val PHANTOM_FIX_CMD = "adb shell settings put global max_phantom_processes 2147483647"
    const val LLAMA_VULKAN_CMD =
        "pkg install git cmake ninja clang vulkan-loader vulkan-headers glslang && cmake -B build -DGGML_VULKAN=ON && cmake --build build -j"

    val runtimes: List<RuntimeSpec> = listOf(
        RuntimeSpec(
            id = "omp",
            title = "Oh My Pi (omp)",
            androidMode = "Termux glibc (no PRoot)",
            remoteBridge = "omp --mode rpc  (Unix sock / Vayu bridge)",
            installCmd = "pkg update && pkg install -y glibc-runner git && npm i -g omp-termux",
            launchCmd = "omp --mode rpc",
            note = "Best fit on ARM64 Android: omp-termux runs via Termux glibc without PRoot overhead; pair with Vayu daemon for desktop steering.",
        ),
        RuntimeSpec(
            id = "claude",
            title = "Claude Code (claude)",
            androidMode = "PRoot Ubuntu / AVF Linux VM",
            remoteBridge = "claude -p <prompt> via SSH / Tailscale + tmux",
            installCmd = "pkg install -y proot-distro && proot-distro install ubuntu && proot-distro login ubuntu -- bash -c 'curl -fsSL https://claude.ai/install.sh | bash'",
            launchCmd = "proot-distro login ubuntu -- claude",
            note = "Needs glibc userland (PRoot Ubuntu or Android 15+ AVF Debian terminal). Use max_phantom_processes fix to avoid signal 9 kills.",
        ),
        RuntimeSpec(
            id = "codex",
            title = "OpenAI Codex CLI (codex)",
            androidMode = "Bionic Termux fork or PRoot Debian",
            remoteBridge = "codex via SSH / Tailscale + tmux",
            installCmd = "pkg install -y nodejs-lts git curl && npm i -g @aryanxispe/codex-termux",
            launchCmd = "codex",
            note = "Official binary targets glibc/musl; use @aryanxispe/codex-termux on bare Termux or @openai/codex inside proot-distro debian.",
        ),
        RuntimeSpec(
            id = "opencode",
            title = "OpenCode (opencode)",
            androidMode = "Remote HTTP server / PRoot",
            remoteBridge = "opencode serve --port 4096",
            installCmd = "proot-distro login ubuntu -- bash -c 'curl -fsSL https://opencode.ai/install | bash'",
            launchCmd = "opencode serve --port 4096",
            note = "Built-in HTTP/SSE server mode lets the Android bubble drive desktop/VPS sessions over Tailscale cleanly.",
        ),
    )

    fun isTermuxInstalled(context: Context): Boolean = try {
        @Suppress("DEPRECATION")
        context.packageManager.getPackageInfo(TERMUX_PKG, PackageManager.GET_ACTIVITIES)
        true
    } catch (_: Exception) {
        false
    }

    fun launchInTermux(context: Context, command: String) {
        if (!isTermuxInstalled(context)) {
            context.copyToClipboard("Termux command", command)
            Toast.makeText(context, "Termux not installed — command copied", Toast.LENGTH_SHORT).show()
            return
        }
        try {
            val intent = Intent("com.termux.RUN_COMMAND").apply {
                setClassName(TERMUX_PKG, "com.termux.app.RunCommandService")
                putExtra("com.termux.RUN_COMMAND_PATH", "/data/data/com.termux/files/usr/bin/bash")
                putExtra("com.termux.RUN_COMMAND_ARGUMENTS", arrayOf("-lc", command))
                putExtra("com.termux.RUN_COMMAND_BACKGROUND", false)
            }
            context.startService(intent)
            Toast.makeText(context, "Sent command to Termux", Toast.LENGTH_SHORT).show()
        } catch (e: Exception) {
            context.copyToClipboard("Termux command", command)
            Toast.makeText(context, "Allow Termux external apps — command copied", Toast.LENGTH_LONG).show()
        }
    }
}
