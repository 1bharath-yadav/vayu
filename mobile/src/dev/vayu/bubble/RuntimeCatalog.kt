package dev.vayu.bubble

/** Pure display metadata for agent runtimes; installation is centralized in `SetupCatalog`. */
object RuntimeCatalog {
    val runtimes: List<RuntimeSpec> = listOf(
        RuntimeSpec(
            id = "omp",
            title = "Oh My Pi (omp)",
            androidMode = "Termux glibc binary (via glibc-repo)",
            remoteBridge = "omp -p / omp --mode rpc",
            installCmd = "",
            launchCmd = "omp --mode rpc",
            note = "Needs glibc-repo + glibc-runner in Termux; fast prebuilt binary with RPC steering.",
        ),
        RuntimeSpec(
            id = "claude",
            title = "Claude Code (claude)",
            androidMode = "PRoot Ubuntu / AVF Debian VM",
            remoteBridge = "claude -p <prompt> via SSH / Tailscale",
            installCmd = "",
            launchCmd = "proot-distro login ubuntu -- claude",
            note = "Uses official native binary inside PRoot Ubuntu or Android 15+ Linux Terminal.",
        ),
        RuntimeSpec(
            id = "codex",
            title = "OpenAI Codex CLI (codex)",
            androidMode = "Termux pkg install codex",
            remoteBridge = "codex exec (via Vayu daemon)",
            installCmd = "",
            launchCmd = "codex",
            note = "Direct native package via `pkg install -y codex` (fallback: @aryanxispe/codex-termux).",
        ),
        RuntimeSpec(
            id = "opencode",
            title = "OpenCode (opencode)",
            androidMode = "Remote HTTP server / PRoot",
            remoteBridge = "opencode serve --port 4096",
            installCmd = "",
            launchCmd = "opencode serve --port 4096",
            note = "Built-in HTTP/SSE server lets the mobile bubble drive desktop/VPS sessions.",
        ),
    )
}
