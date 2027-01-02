# Platform details

Setup instructions for users are in the guides: [Linux](../site/src/content/docs/guides/linux-hyprland.mdx), [Windows](../site/src/content/docs/guides/windows.mdx), [Android](../site/src/content/docs/guides/android-termux.mdx). This page holds the detail behind them.

## What works

| Command or feature | Linux (Hyprland) | Linux (Wayland, X11) | Windows | Android, no screen access | Android, with screen access |
| --- | :---: | :---: | :---: | :---: | :---: |
| `status`, `config`, `safety rules`, `audit`, `setup` | Yes | Yes | Yes | Yes | Yes |
| `ask` | Yes | Yes | Yes | Yes (no `omp`) | Yes (no `omp`) |
| `observe --raw/--save/--cell/--dhash` | Yes | Yes | Yes | No | Yes (`screencap`) |
| `observe --ascii` | Tesseract | Tesseract | Accessibility + Tesseract | Accessibility | Accessibility + Tesseract |
| `observe --deep` | OpenVINO or `llama.cpp` | `llama.cpp` | `llama.cpp` | No | `llama.cpp` |
| `act click`, `dblclick`, `drag`, `scroll` | `ydotool` | `ydotool`, `xdotool` | Windows input | No | `input` (right click is a long press) |
| `act type`, `press`, `combo` | `wtype`, `ydotool` | `xdotool` | Windows input | No | `input` |
| `act paste` | `wl-copy` | `xclip` | Partly | Copy only | Termux:API |
| `act run` | Yes | Yes | Yes | No | Yes |
| `act click-text` | Text recognition | Text recognition | Accessibility + text | Accessibility | Accessibility + text |
| `windows`, `workspace`, `window` | Yes | `wmctrl` | List, focus, close | No | No |
| `swarm` | Yes | Yes | No | `tmux` | `tmux` |
| `voice` | Yes | Yes | Yes | Yes | Yes |
| `live`, `hud`, `pair`, `daemon status` (command line) | Yes | Yes | No | Yes | Yes |
| Background service | Socket, optional TCP | Socket, optional TCP | TCP only | Socket, optional TCP | Socket, optional TCP |
| App | `vayu-ui` | `vayu-ui` | Not in the release | APK | APK |

## Installers

| | Linux | Windows | Termux |
| --- | --- | --- | --- |
| Script | `ops/install-linux.sh` | `ops/install-windows.ps1` | `ops/install-termux.sh` |
| Sources | tarball (default), `.deb`, `mise` | zip (default), `mise` | tarball (default), `mise` |
| Checksum required | Yes | Yes | Yes |
| Service | `systemd --user` | Optional sign-in startup | `runit` |

`ops/install.sh` detects the system and runs the right one. Options are listed in [Install](../site/src/content/docs/start/install.mdx).

## Android screen access

In order of preference: Wireless debugging (`127.0.0.1:5555`), Shizuku (`rish`, with `RISH_APPLICATION_ID=com.termux`), root (`su -c`), then plain `sh` when already inside `adb shell`.

Setting up Shizuku:

1. Install and start [Shizuku](https://shizuku.rikka.app/guide/setup/).
2. In Shizuku, choose **Use Shizuku in terminal apps** and copy `rish` and `rish_shizuku.dex` into Termux (for example `$PREFIX/bin`, then `chmod +x`).
3. `pkg install -y tesseract`
4. Check with `rish -c "wm size"`, then `vayu observe --ascii`.

## Port 7878 on a phone

Only one thing can hold it. Either the service runs in Termux, or `adb reverse` forwards it to your computer. To free it, on the computer: `adb reverse --remove tcp:7878`. Or start the Termux service on another port with `VAYU_TCP_PORT` when installing, and change the address in the app.

## Speech and vision tools

| Tool | Linux | Windows | Android | Notes |
| --- | :---: | :---: | :---: | --- |
| `sherpa-onnx` | Yes | Yes | Yes | Default for speech, voice detection and noise removal |
| `ollama` | Yes | Yes | Over the network | Finds audio and speech models by their reported abilities |
| `sarvam` | Yes | Yes | Yes | Cloud; strong for Telugu mixed with English; no memory cost on the phone |
| `silero-vad` | Yes | Yes | Yes | Voice detection |
| `moonshine` | Yes | Yes | Yes | Small English speech to text |
| `whisper-cli` | Optional | Optional | Optional | Speech to text only |
| `tesseract` | Yes | Yes | Yes | Text recognition |
| `rapidocr` | Yes | Yes | Experimental | Better on interface text than Tesseract |
| `llama.cpp` vision | Yes | Yes | Yes | For `observe --deep`; needs a model and its `mmproj` |
| OpenVINO icon models | Yes | No | No | Linux only |

Check what is ready with `vayu setup --models` and `vayu voice status`.

### Why some things are not the default

- **Ollama audio:** needs a running server and several gigabytes of models, and has no Telugu speech output.
- **Liquid LFM audio models:** capable, but 1.5 to 2.5 GB is heavy for a phone or a laptop with shared graphics memory, and they do not cover Telugu.
- **`hex`:** Linux only and large, so it was removed to keep speech the same on all platforms.

## Measured on a phone

64-bit ARM, 7.1 GB RAM, CPU only.

| Test | Size | Result |
| --- | --- | --- |
| Tesseract, full 1220×2712 screen | about 3 MB | 1.32 s |
| `sherpa-onnx` 1.13.8 speech output (Piper, int8) | 16 MB + 20 MB voice | 2.08 s to produce 3.73 s of audio |
| `sherpa-onnx` 1.13.8 speech input (Whisper tiny, int8) | 111 MB | 2.55 to 2.74 s, including 1.2 to 1.4 s loading |
| Silero voice detection | 2.1 MB | under 1 s |
| Noise removal (GTCRN) | 536 KB | about 8 times faster than real time |
| SmolVLM2 500M vision model | about 520 MB | 19 to 29 s; reads text but cannot give positions |

Keep `sherpa-onnx` at 1.13.8 in Termux: version 2 and later dropped the bundled pronunciation data.

## `uv` in Termux

`uv` is not in Termux's default package list everywhere, and its usual install script is built for ordinary Linux. The app's setup screen tries `pkg`, then `pip`, then `cargo`, and keeps Python packages in `~/.local/share/vayu/venv`.

## Known gaps

- No built-in web view on desktop; HTML artifacts open in your browser.
- No multi-agent support on Windows.
- One-click tool installs in artifacts do not work on stock Windows.
- `omp` does not run on Android.
- Android does not allow listing or switching windows.
- Linux does not use AT-SPI.
- The `light` backup on Android does not yet skip `~/.cargo`, `~/.rustup` and `~/.local`, so it is 200 to 240 MB on a development phone.
- Artifacts are not signed or sandboxed. See [artifacts.md](artifacts.md).
