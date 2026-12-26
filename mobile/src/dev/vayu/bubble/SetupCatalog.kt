package dev.vayu.bubble

data class SetupItem(
    val id: String,
    val group: String,      // "Agents" | "Speech & Voice" | "LLM & Tools"
    val title: String,
    val badge: String,      // "BINARY" | "PKG" | "WHEEL" | "MODEL"
    val size: String,
    val summary: String,
    val recommended: Boolean,
    val probeCmd: String,   // Shell test returning 0 if already installed
    val installCmd: String, // Binary-first idempotent shell block
)

/**
 * Single source of truth for selectable Termux components.
 * Always prefers prebuilt binaries, official installers, or `pkg install` over building from source.
 */
object SetupCatalog {
    const val STATE_FILE = "\$HOME/.local/state/vayu/termux-installed.list"

    val items: List<SetupItem> = listOf(
        // ── Agents ───────────────────────────────────────────────────────────────────
        SetupItem(
            id = "omp",
            group = "Agents",
            title = "Oh My Pi (omp)",
            badge = "BINARY",
            size = "~45 MB",
            summary = "Prebuilt glibc binary via glibc-repo + omp-termux (no PRoot).",
            recommended = true,
            probeCmd = "command -v omp >/dev/null 2>&1",
            installCmd = "pkg install -y glibc-repo && pkg update -y && pkg install -y glibc-runner nodejs-lts git && npm i -g omp-termux",
        ),
        SetupItem(
            id = "codex",
            group = "Agents",
            title = "OpenAI Codex CLI (codex)",
            badge = "PKG",
            size = "~35 MB",
            summary = "Installs directly via pkg install codex (fallback: @aryanxispe/codex-termux).",
            recommended = false,
            probeCmd = "command -v codex >/dev/null 2>&1",
            installCmd = "if pkg install -y codex >/dev/null 2>&1; then echo 'installed codex pkg'; else pkg install -y nodejs-lts git curl && npm i -g @aryanxispe/codex-termux; fi",
        ),
        SetupItem(
            id = "claude",
            group = "Agents",
            title = "Claude Code (claude)",
            badge = "BINARY",
            size = "~180 MB",
            summary = "Official native binary inside PRoot Ubuntu (glibc userland).",
            recommended = false,
            probeCmd = "command -v proot-distro >/dev/null 2>&1 && proot-distro login ubuntu -- command -v claude >/dev/null 2>&1",
            installCmd = "pkg install -y proot-distro curl && { [ -d \"\$PREFIX/var/lib/proot-distro/installed-rootfs/ubuntu\" ] || proot-distro install ubuntu; } && proot-distro login ubuntu -- bash -lc 'command -v claude >/dev/null 2>&1 || curl -fsSL https://claude.ai/install.sh | bash'",
        ),
        SetupItem(
            id = "opencode",
            group = "Agents",
            title = "OpenCode (opencode)",
            badge = "BINARY",
            size = "~80 MB",
            summary = "Official prebuilt binary inside PRoot Ubuntu (`opencode serve`).",
            recommended = false,
            probeCmd = "command -v proot-distro >/dev/null 2>&1 && proot-distro login ubuntu -- command -v opencode >/dev/null 2>&1",
            installCmd = "pkg install -y proot-distro curl && { [ -d \"\$PREFIX/var/lib/proot-distro/installed-rootfs/ubuntu\" ] || proot-distro install ubuntu; } && proot-distro login ubuntu -- bash -lc 'command -v opencode >/dev/null 2>&1 || curl -fsSL https://opencode.ai/install | bash'",
        ),

        // ── Speech & Voice ───────────────────────────────────────────────────────────
        SetupItem(
            id = "silero-vad-v5",
            group = "Speech & Voice",
            title = "Silero VAD v5",
            badge = "MODEL",
            size = "~2 MB",
            summary = "Direct ONNX model download — wakes STT only on speech.",
            recommended = true,
            probeCmd = "[ -s \"\$HOME/.local/share/vayu/models/silero_vad.onnx\" ]",
            installCmd = "mkdir -p \"\$HOME/.local/share/vayu/models\" && curl -fSL -o \"\$HOME/.local/share/vayu/models/silero_vad.onnx\" https://github.com/snakers4/silero-vad/raw/master/src/silero_vad/data/silero_vad.onnx",
        ),
        SetupItem(
            id = "sherpa-onnx",
            group = "Speech & Voice",
            title = "sherpa-onnx (Parakeet / Whisper / Piper)",
            badge = "WHEEL",
            size = "~18 MB",
            summary = "Prebuilt Python wheel (--only-binary) for offline STT/TTS; zero compile.",
            recommended = false,
            probeCmd = "python3 -c 'import sherpa_onnx' >/dev/null 2>&1",
            installCmd = "pkg install -y python python-pip && pip install --upgrade pip && pip install --only-binary=:all: sherpa-onnx",
        ),
        SetupItem(
            id = "moonshine-tiny",
            group = "Speech & Voice",
            title = "Moonshine Tiny (English STT)",
            badge = "WHEEL",
            size = "~27 MB",
            summary = "Prebuilt binary wheel + tiny English model for fast offline commands.",
            recommended = false,
            probeCmd = "python3 -c 'import moonshine_onnx' >/dev/null 2>&1",
            installCmd = "pkg install -y python python-pip && pip install --prefer-binary useful-moonshine-onnx",
        ),
        SetupItem(
            id = "whisper-cpp",
            group = "Speech & Voice",
            title = "whisper.cpp (Telugu / Multilingual)",
            badge = "BINARY",
            size = "~75 MB",
            summary = "Prefers Termux pkg / release binary; builds with clang only if missing.",
            recommended = false,
            probeCmd = "command -v whisper-cli >/dev/null 2>&1 || [ -x \"\$HOME/.local/bin/whisper-cli\" ]",
            installCmd = "if pkg install -y whisper-cpp >/dev/null 2>&1; then echo 'installed whisper-cpp pkg'; else pkg install -y git cmake make clang curl && { [ -d \"\$HOME/.local/src/whisper.cpp\" ] || git clone --depth 1 https://github.com/ggml-org/whisper.cpp \"\$HOME/.local/src/whisper.cpp\"; } && cmake -B \"\$HOME/.local/src/whisper.cpp/build\" -S \"\$HOME/.local/src/whisper.cpp\" && cmake --build \"\$HOME/.local/src/whisper.cpp/build\" -j && install -Dm755 \"\$HOME/.local/src/whisper.cpp/build/bin/whisper-cli\" \"\$HOME/.local/bin/whisper-cli\"; fi",
        ),

        // ── LLM & Tools ──────────────────────────────────────────────────────────────
        SetupItem(
            id = "termux-api",
            group = "LLM & Tools",
            title = "Termux:API CLI Helpers",
            badge = "PKG",
            size = "~3 MB",
            summary = "Fallback STT/TTS, clipboard, battery & notifications when Android blocks APIs.",
            recommended = true,
            probeCmd = "command -v termux-tts-speak >/dev/null 2>&1 && command -v termux-clipboard-set >/dev/null 2>&1",
            installCmd = "pkg install -y termux-api",
        ),
        SetupItem(
            id = "vayu-cli",
            group = "LLM & Tools",
            title = "Vayu CLI (native bionic / release binary)",
            badge = "BINARY",
            size = "~12 MB",
            summary = "Downloads native aarch64-linux-android bionic tarball on Termux (no glibc-runner needed).",
            recommended = true,
            probeCmd = "command -v vayu >/dev/null 2>&1 || [ -x \"\$HOME/.local/bin/vayu\" ]",
            installCmd = "ARCH=\$(uname -m); if [ -n \"\${TERMUX_VERSION:-}\" ] || [ \"\$(uname -o 2>/dev/null)\" = \"Android\" ]; then TARGET=\"aarch64-linux-android\"; else TARGET=\"\${ARCH}-unknown-linux-gnu\"; fi; VER=\$(curl -fsSL https://api.github.com/repos/1bharath-yadav/vayu/releases/latest | sed -n 's/.*\"tag_name\": *\"v\\([^\"]*\\)\".*/\\1/p'); [ -n \"\$VER\" ] || { echo 'error: could not resolve latest vayu version' >&2; exit 1; }; mkdir -p \"\$HOME/.local/bin\"; curl -fSL \"https://github.com/1bharath-yadav/vayu/releases/download/v\${VER}/vayu-\${VER}-\${TARGET}.tar.gz\" -o /tmp/vayu.tar.gz && tar -xzf /tmp/vayu.tar.gz -C /tmp && install -Dm755 \"/tmp/vayu-\${VER}-\${TARGET}/vayu\" \"\$HOME/.local/bin/vayu\" && rm -rf /tmp/vayu.tar.gz \"/tmp/vayu-\${VER}-\${TARGET}\"",
        ),
        SetupItem(
            id = "llama-cpp",
            group = "LLM & Tools",
            title = "llama.cpp (Vulkan / NEON LLM)",
            badge = "BINARY",
            size = "~40 MB",
            summary = "Prefers Termux pkg or prebuilt release; falls back to Vulkan cmake only if absent.",
            recommended = false,
            probeCmd = "command -v llama-cli >/dev/null 2>&1 || [ -x \"\$HOME/.local/bin/llama-cli\" ]",
            installCmd = "if pkg install -y llama-cpp >/dev/null 2>&1; then echo 'installed llama-cpp pkg'; else pkg install -y git cmake ninja clang vulkan-loader vulkan-headers glslang && { [ -d \"\$HOME/.local/src/llama.cpp\" ] || git clone --depth 1 https://github.com/ggml-org/llama.cpp \"\$HOME/.local/src/llama.cpp\"; } && cmake -B \"\$HOME/.local/src/llama.cpp/build\" -S \"\$HOME/.local/src/llama.cpp\" -G Ninja -DGGML_VULKAN=ON && cmake --build \"\$HOME/.local/src/llama.cpp/build\" --target llama-cli -j && install -Dm755 \"\$HOME/.local/src/llama.cpp/build/bin/llama-cli\" \"\$HOME/.local/bin/llama-cli\"; fi",
        ),
    )

    fun byId(id: String): SetupItem? = items.firstOrNull { it.id == id }
    fun recommendedIds(): Set<String> = items.filter { it.recommended }.map { it.id }.toSet()
    fun groups(): List<String> = listOf("Agents", "Speech & Voice", "LLM & Tools")

    /**
     * Build a clean, idempotent bash script that installs ONLY selected & missing items.
     * Re-running after toggling one more option skips everything already present.
     */
    fun buildIdempotentScript(selectedIds: Set<String>, markedInstalled: Set<String>, forceReinstall: Boolean = false): String {
        val chosen = items.filter { it.id in selectedIds }
        val sb = StringBuilder()
        sb.appendLine("#!/usr/bin/env bash")
        sb.appendLine("# Generated by Vayu Mobile — binary-first idempotent Termux setup")
        sb.appendLine("set -euo pipefail")
        sb.appendLine("STATE_FILE=\"$STATE_FILE\"")
        sb.appendLine("mkdir -p \"\$(dirname \"\$STATE_FILE\")\" \"\$HOME/.local/bin\" \"\$HOME/.local/share/vayu/models\"")
        sb.appendLine("touch \"\$STATE_FILE\"")
        sb.appendLine("export PATH=\"\$HOME/.local/bin:\$PATH\"")
        sb.appendLine("INSTALLED=0; SKIPPED=0")
        sb.appendLine("mark_done() { grep -qxF \"\$1\" \"\$STATE_FILE\" || echo \"\$1\" >> \"\$STATE_FILE\"; }")
        sb.appendLine()

        if (chosen.isEmpty()) {
            sb.appendLine("echo 'No items selected in Vayu Setup tab.'")
            return sb.toString()
        }

        val unrecorded = chosen.filter { it.id !in markedInstalled }
        // If everything selected is already marked installed, re-run live probes so missing binaries self-heal.
        val targets = if (forceReinstall || unrecorded.isEmpty()) chosen else unrecorded
        val pending = targets

        sb.appendLine("pkg update -y || true")
        sb.appendLine()
        pending.forEach { item ->
            sb.appendLine("echo '==> [${item.badge}] ${item.id}'")
            if (forceReinstall) {
                sb.appendLine("${item.installCmd}")
                sb.appendLine("mark_done '${item.id}'")
                sb.appendLine("INSTALLED=\$((INSTALLED + 1))")
            } else {
                sb.appendLine("if ${item.probeCmd}; then")
                sb.appendLine("  echo '  ✓ already installed (skip)'")
                sb.appendLine("  mark_done '${item.id}'")
                sb.appendLine("  SKIPPED=\$((SKIPPED + 1))")
                sb.appendLine("else")
                sb.appendLine("  ${item.installCmd}")
                sb.appendLine("  mark_done '${item.id}'")
                sb.appendLine("  INSTALLED=\$((INSTALLED + 1))")
                sb.appendLine("fi")
            }
            sb.appendLine()
        }
        sb.appendLine("echo \"Done — installed: \$INSTALLED, skipped: \$SKIPPED\"")
        return sb.toString()
    }
}
