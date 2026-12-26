# Vayu Mobile (Android)

Zero-Gradle Kotlin companion app (`dev.vayu.bubble`) with a ChatGPT-style dark UI, draggable floating overlay bubble, live desktop daemon bridge, selectable agent runtimes & speech models, GPU inference probe, and a unified **binary-first idempotent `Setup` tab** that runs selected components in Termux.

*Note: The `depth <= 3` repo rule is relaxed for `mobile/` only (`mobile/src/dev/vayu/bubble/*.kt`, `mobile/res/`).*

## UX Architecture (5 Tabs)

| Tab | Purpose |
| --- | --- |
| **Chat** | Minimal ChatGPT-style stream, quick chips, and floating rounded composer pill. |
| **Voice** | **Choose only:** STT/TTS providers (`android`, `sarvam`, `termux`, `sherpa-onnx`, `openai-http`), language, Sarvam key, live tests, and toggleable speech models. |
| **Agents** | **Choose only:** active default agent + queue runtimes (`omp`, `claude`, `codex`, `opencode`) for `Setup`. |
| **Device** | **Choose only:** desktop daemon bridge, bubble start/stop, GPU/Vulkan probe, compute preference, and CLI/LLM tool toggles. |
| **Setup** | **One idempotent Termux runner:** live queue counts, `Pending Only` filter, manual `Mark done` toggle, script preview, and sticky bottom **`Run in Termux`** button. Always prefers prebuilt binaries / wheels / `pkg install` over source builds; re-running skips anything already installed. |

## Build & Install (Waydroid / ADB)

```bash
bash mobile/build.sh --install
adb reverse tcp:7878 tcp:7878
vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt
```

### Termux Native Binary (via `mise`, no `glibc-runner` or `/tmp` issues)

Releases ship a native Android Bionic build (`vayu-<ver>-aarch64-linux-android.tar.gz`) linked against Android API 26 (`r27c` NDK). The **Setup** tab installs it directly via `mise`:

```bash
pkg install -y mise
rm -rf ~/.cache/mise/github-1bharath-yadav-vayu ~/.cache/mise/github/*vayu*
MISE_USE_VERSIONS_HOST=0 mise use -g 'github:1bharath-yadav/vayu[asset_pattern=vayu-*-aarch64-linux-android.tar.gz,bin=vayu]@latest'
```

- `codex` installs via `pkg install -y codex` first (falls back to `@aryanxispe/codex-termux`).
- `claude` installs via `curl -fsSL https://raw.githubusercontent.com/gtbuchanan/claude-code-termux/main/install.sh | bash`.
- `omp` is desktop-only (unsupported on native `android-arm64`); use `codex` or `claude` in Termux.

See [../docs/platforms.md](../docs/platforms.md) for the full feature matrix, Shizuku (`rish`) / root setup for `vayu observe` & `vayu act`, and avoiding port `7878` collisions with `adb reverse`.

## Termux & Termux:API Fallbacks

1. Enable external commands once inside Termux:
   ```bash
   echo 'allow-external-apps=true' >> ~/.termux/termux.properties && termux-reload-settings
   ```
2. Grant `Run commands in Termux environment` under Android App Settings → Vayu → Permissions.
3. Prevent Android 12+ `Signal 9` phantom process kills:
   ```bash
   adb shell settings put global max_phantom_processes 2147483647
   ```
4. When native Android `SpeechRecognizer` / `TextToSpeech` is absent or restricted, select **`termux`** in the **Voice** tab (uses `termux-speech-to-text` / `termux-tts-speak` via `Termux:API`). Desktop `vayu act paste` also automatically falls back across `wl-copy` → `xclip` → `termux-clipboard-set`.

## Signing & Launcher Icon

- Uses the 12-lobe scalloped **`ChakraCore.qml`** emblem rasterized across `mdpi..xxxhdpi` (`mobile/ic_chakra.svg`).
- Signed with v1+v2+v3 using the persistent release keystore (`~/.config/vayu/vayu-release.keystore` locally; `VAYU_ANDROID_KEYSTORE_B64` / `VAYU_KEYSTORE_PASS` / `VAYU_KEY_ALIAS` in GitHub Actions secrets so CI APKs match local signatures).
