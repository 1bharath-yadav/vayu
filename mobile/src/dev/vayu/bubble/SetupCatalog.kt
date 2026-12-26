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
            summary = "Direct Termux installer (gtbuchanan/claude-code-termux, no PRoot).",
            recommended = false,
            probeCmd = "command -v claude >/dev/null 2>&1",
            installCmd = "pkg install -y curl bash && curl -fsSL https://raw.githubusercontent.com/gtbuchanan/claude-code-termux/main/install.sh | bash",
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
            badge = "UV VENV",
            size = "~18 MB",
            summary = "Isolated uv venv (`~/.local/share/vayu/venv`) — falls back to python -m venv.",
            recommended = false,
            probeCmd = "[ -x \"\$HOME/.local/share/vayu/venv/bin/python\" ] && \"\$HOME/.local/share/vayu/venv/bin/python\" -c 'import sherpa_onnx' >/dev/null 2>&1 || python3 -c 'import sherpa_onnx' >/dev/null 2>&1",
            installCmd = "pkg install -y python && VENV=\"\$HOME/.local/share/vayu/venv\" && if command -v uv >/dev/null 2>&1; then uv venv \"\$VENV\" && uv pip install --python \"\$VENV/bin/python\" --only-binary=:all: sherpa-onnx; else python3 -m venv \"\$VENV\" && \"\$VENV/bin/pip\" install --only-binary=:all: sherpa-onnx; fi",
        ),
        SetupItem(
            id = "moonshine-tiny",
            group = "Speech & Voice",
            title = "Moonshine Tiny (English STT)",
            badge = "UV VENV",
            size = "~27 MB",
            summary = "Isolated uv venv for fast offline English commands (falls back to python -m venv).",
            recommended = false,
            probeCmd = "[ -x \"\$HOME/.local/share/vayu/venv/bin/python\" ] && \"\$HOME/.local/share/vayu/venv/bin/python\" -c 'import moonshine_onnx' >/dev/null 2>&1 || python3 -c 'import moonshine_onnx' >/dev/null 2>&1",
            installCmd = "pkg install -y python && VENV=\"\$HOME/.local/share/vayu/venv\" && if command -v uv >/dev/null 2>&1; then uv venv \"\$VENV\" && uv pip install --python \"\$VENV/bin/python\" --prefer-binary useful-moonshine-onnx; else python3 -m venv \"\$VENV\" && \"\$VENV/bin/pip\" install --prefer-binary useful-moonshine-onnx; fi",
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
            id = "uv",
            group = "LLM & Tools",
            title = "uv (Python venv manager)",
            badge = "BINARY",
            size = "~15 MB",
            summary = "Fast isolated Python venvs for OCR/speech models (Termux: pip/cargo fallback).",
            recommended = false,
            probeCmd = "command -v uv >/dev/null 2>&1",
            installCmd = "if pkg install -y uv >/dev/null 2>&1; then echo 'installed uv pkg'; elif command -v pip >/dev/null 2>&1 && pip install --prefer-binary uv; then echo 'installed uv via pip'; else pkg install -y rust build-essential python && cargo install uv; fi",
        ),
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
            title = "Vayu CLI (via mise)",
            badge = "BINARY",
            size = "~12 MB",
            summary = "Installs native bionic aarch64-linux-android release cleanly via mise (no /tmp issues).",
            recommended = true,
            probeCmd = "command -v vayu >/dev/null 2>&1 || [ -x \"\$HOME/.local/share/mise/shims/vayu\" ]",
            installCmd = "if [ -n \"\${TERMUX_VERSION:-}\" ] || [ \"\$(uname -o 2>/dev/null)\" = \"Android\" ]; then (command -v mise >/dev/null 2>&1 || pkg install -y mise) && MISE_USE_VERSIONS_HOST=0 mise use -g 'github:1bharath-yadav/vayu[asset_pattern=vayu-*-aarch64-linux-android.tar.gz,bin=vayu]@latest'; else MISE_USE_VERSIONS_HOST=0 mise use -g 'github:1bharath-yadav/vayu[bin=vayu]@latest'; fi",
        ),
        SetupItem(
            id = "llama-cpp",
            group = "LLM & Tools",
            title = "llama.cpp (Vulkan / VLM + LLM)",
            badge = "BINARY",
            size = "~40 MB",
            summary = "Installs llama-cpp + Vulkan backend when available (`llama-mtmd-cli` for GGUF VLM).",
            recommended = false,
            probeCmd = "command -v llama-mtmd-cli >/dev/null 2>&1 || command -v llama-cli >/dev/null 2>&1 || [ -x \"\$HOME/.local/bin/llama-cli\" ]",
            installCmd = "if pkg install -y llama-cpp >/dev/null 2>&1; then pkg install -y llama-cpp-backend-vulkan >/dev/null 2>&1 || true; echo 'installed llama-cpp pkg'; else pkg install -y git cmake ninja clang vulkan-loader vulkan-headers glslang && { [ -d \"\$HOME/.local/src/llama.cpp\" ] || git clone --depth 1 https://github.com/ggml-org/llama.cpp \"\$HOME/.local/src/llama.cpp\"; } && cmake -B \"\$HOME/.local/src/llama.cpp/build\" -S \"\$HOME/.local/src/llama.cpp\" -G Ninja -DGGML_VULKAN=ON && cmake --build \"\$HOME/.local/src/llama.cpp/build\" --target llama-cli llama-mtmd-cli -j && install -Dm755 \"\$HOME/.local/src/llama.cpp/build/bin/llama-cli\" \"\$HOME/.local/bin/llama-cli\" && { [ -x \"\$HOME/.local/src/llama.cpp/build/bin/llama-mtmd-cli\" ] && install -Dm755 \"\$HOME/.local/src/llama.cpp/build/bin/llama-mtmd-cli\" \"\$HOME/.local/bin/llama-mtmd-cli\" || true; }; fi",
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
        sb.appendLine("INSTALLED=0; SKIPPED=0; FAILED=0")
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
                sb.appendLine("if ${item.installCmd}; then")
                sb.appendLine("  mark_done '${item.id}'")
                sb.appendLine("  INSTALLED=\$((INSTALLED + 1))")
                sb.appendLine("else")
                sb.appendLine("  echo '  ✗ failed: ${item.id}'")
                sb.appendLine("  FAILED=\$((FAILED + 1))")
                sb.appendLine("fi")
            } else {
                sb.appendLine("if ${item.probeCmd}; then")
                sb.appendLine("  echo '  ✓ already installed (skip)'")
                sb.appendLine("  mark_done '${item.id}'")
                sb.appendLine("  SKIPPED=\$((SKIPPED + 1))")
                sb.appendLine("else")
                sb.appendLine("  if ${item.installCmd}; then")
                sb.appendLine("    mark_done '${item.id}'")
                sb.appendLine("    INSTALLED=\$((INSTALLED + 1))")
                sb.appendLine("  else")
                sb.appendLine("    echo '  ✗ failed: ${item.id}'")
                sb.appendLine("    FAILED=\$((FAILED + 1))")
                sb.appendLine("  fi")
                sb.appendLine("fi")
            }
            sb.appendLine()
        }
        sb.appendLine("echo \"Done — installed: \$INSTALLED, skipped: \$SKIPPED, failed: \$FAILED\"")
        return sb.toString()
    }
}
