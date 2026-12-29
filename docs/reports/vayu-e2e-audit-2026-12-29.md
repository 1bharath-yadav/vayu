# Vayu Full Test, Device, UI/UX & Feature Audit Report

* **Date:** 2026-12-29
* **Base Commit:** `50f6d2d` (`main`, `v0.5.10`)
* **Feature Branch:** `feat/neutts-and-openai-realtime` (Treehouse slot `1`, `/home/archer/.treehouse/vayu-d8ac1d/1/vayu`)
* **Workstation:** Omarchy Arch Linux (Hyprland `0.57.2`), Intel Core i5-13500H, 16 GB RAM, Iris Xe iGPU, `8.2 GB` free disk (`97%` used)
* **Android Device:** `23122PCD1I` (`garnetp_in`, Android 17), USB ADB (`da4d19d2`) + Termux SSH (`herdr` pane `wP:p1`)

---

## 1. Automated Test Results (Post-Implementation)

| Suite | Command | Passed | Failed | Ignored | Time |
| --- | --- | ---: | ---: | ---: | ---: |
| Workspace (`core`, `perception`, `platform`, `swarm`, `voice`, `cli`) | `cargo test --workspace --no-default-features` | **209** | 0 | 1 | — |
| `vayu-cli` (`live-ws` enabled) | `cargo test -p vayu-cli --features live-ws` | **98** | 0 | 2 | 0.73 s |
| `vayu-live` (excluded crate, incl. mock WS OpenAI round-trip) | `cargo test --manifest-path live/Cargo.toml` | **13** | 0 | 2 | 0.08 s |
| `vayu-ui` (excluded crate) | `cargo test --manifest-path ui/Cargo.toml` | **27** | 0 | 0 | 0.00 s |
| Python benchmark metrics (direct & `-s benchmarks`) | `python3 -m unittest benchmarks/test_benchmark_metrics.py -v` | **6** | 0 | 0 | 0.00 s |

*Fixes vs baseline (`50f6d2d`):*
* `vayu-voice`: `20` -> **`22` passed** (+2 NeuTTS unit tests: shell-free argv builder + non-speakable text short-circuit).
* `vayu-live`: `8` -> **`13` passed** (+5 OpenAI Realtime tests incl. loopback mock WebSocket round-trip, malformed base64 padding rejection, and non-local `ws://` host-boundary rejection).
* `benchmarks/test_benchmark_metrics.py`: added `sys.path.insert(0, ...)` so direct file invocation works without `-s benchmarks`.

### Cross-Platform Compile Verification
| Target | Scope | Result |
| --- | --- | --- |
| `x86_64-pc-windows-gnu` | `-p vayu-voice -p vayu-perception -p vayu-cli --no-default-features` | **0 errors** (3 non-`live-ws` `dead_code` warnings in `cli/reflex.rs`) |
| `aarch64-linux-android` | `-p vayu-voice -p vayu-perception -p vayu-cli --no-default-features` | **0 errors** (3 non-`live-ws` `dead_code` warnings in `cli/reflex.rs`) |

---

## 2. New Features Implemented

### A. NeuTTS Local CPU-Only TTS Provider (`voice/neutts.rs`)
* **Research basis:** Neuphonic NeuTTS (`v2.1.0`, Dec 2026) — latest **NeuTTS Mini 1** (~37M params, 80 MB download, 9 languages, AVX2 CPU-only, zero PyTorch/GPU) plus C++20 GGML CLI (`neutts`).
* **Implementation:**
  * [voice/neutts.rs](file:///home/archer/.treehouse/vayu-d8ac1d/1/vayu/voice/neutts.rs): supports both native C++20 GGML `neutts` binary (`build_neutts_cli_args`, cross-platform `discover_neutts_paths()` using `vayu_core::env::model_roots()`) and Python `NeuTTSMini` (env-passed `VAYU_NEUTTS_TEXT`/`VAYU_NEUTTS_OUT`/`VAYU_NEUTTS_VOICE`, zero shell interpolation).
  * [voice/adapters.rs](file:///home/archer/.treehouse/vayu-d8ac1d/1/vayu/voice/adapters.rs): added `neutts` to `probe_voice_adapters()` (7 adapters total).
  * Wired through `voice/lib.rs`, `cli/voice_io.rs`, `cli/cli_cmd_ops.rs`, `cli/live_ollama_audio.rs`, and `ui/settings_voice.rs` (`NeuTTS (local CPU)` + model presets).
  * Zero CUDA / `nvidia-*` / `triton` / PyTorch wheels installed.
* **Runtime blocker:** NeuTTS HF model weights are gated (requires accepting license + `HF_TOKEN`) and neither the `neutts` binary nor Python package is installed yet, so `vayu voice status` accurately reports `neutts: false`.

### B. OpenAI GPT Realtime GA WebSocket Adapter (`live/openai.rs`)
* **Research basis:** GA OpenAI Realtime WebSocket API (`wss://api.openai.com/v1/realtime?model=gpt-realtime-2.1`, models `gpt-realtime-2.1`, `gpt-realtime-2.1-mini`, `gpt-realtime-1.5`), `Authorization: Bearer` (no deprecated `OpenAI-Beta` header), `session.type = "realtime"`, nested `session.audio.input`/`output` (`audio/pcm`, 24 kHz, `server_vad`, voice `marin`), `response.output_audio.delta` (+ legacy fallback), `response.function_call_arguments.done` -> `conversation.item.create` (`function_call_output`) + `response.create`, barge-in `response.cancel`.
* **Implementation:**
  * [live/openai.rs](file:///home/archer/.treehouse/vayu-d8ac1d/1/vayu/live/openai.rs): reuses already-locked `tokio-tungstenite 0.29` + `rustls`/`webpki-roots` + `futures-util 0.3` (zero new TLS crates) and `crate::ollama::{encode_base64, normalize_tool_schema}`. Handles bare `ws://host:port` URLs by inserting `/` before `?model=` for `http::Uri`.
  * Wired through `core/config_env.rs` (`resolve_openai_api_key`), `core/config.rs`, `live/lib.rs`, `cli/live_runner.rs` (`LiveSession::OpenAi`, `LiveTx::OpenAi`, provider-aware `api_key_set`), `cli/daemon_config.rs`, `ui/settings_live.rs`, `ui/call_mode.rs`, `ui/select.rs`, and `ui/rpc_handlers.rs`.
  * Verified via unit tests + loopback mock WebSocket server.
* **Runtime blocker:** `OPENAI_API_KEY` is unset on this workstation, so live OpenAI API calls cannot run until the user supplies a key.

### C. Bugs Fixed During Audit
1. **`cli/live_runner.rs` wedged `live_running` state:** missing `OPENAI_API_KEY`/`GEMINI_API_KEY` or unsupported provider previously returned `Err` *after* setting `st.live_running = true`. Moved provider + API key validation before flipping `st.live_running`. Verified live: `live_start` on `openai` returns clean `invalid_args` and leaves `running: false`.
2. **`cli/sys_rpc.rs` `check_readiness` false-negative on `sherpa-onnx`:** checked nonexistent binary name `"sherpa-onnx"` instead of `sherpa-onnx-offline` / `sherpa-onnx-offline-tts` / venv `sherpa_onnx`. Fixed; desktop `check_readiness` improved from `8/9` to **`9/9 passed`**.
3. **`live/openai.rs` bare authority URL bug:** `build_realtime_url("ws://127.0.0.1:PORT", model)` produced `ws://127.0.0.1:PORT?model=...`, rejected by `http::Uri`. Fixed by inserting `/`.
4. **`voice/neutts.rs` cross-platform model discovery:** replaced `HOME`-only lookup with `vayu_core::env::model_roots()` for Linux/Windows/Android parity.
5. **`ui/settings_voice.rs` stale Sarvam fallback IDs:** updated `saarika:v2.5` -> `saaras:v4` and `bulbul:v2` -> `bulbul:v4-flash`.
6. **`ui/models.rs` Settings search keywords:** added `neutts` to Voice and `ollama`, `openai`, `realtime`, `gpt` to Live. Stale string grep (`saarika`, `bulbul:v2`, `OpenAI (soon)`) returned **0 matches** across the repo.
7. **Fresh-context Goldfish review fixes (0 P0, 2 P1, 4 P2 addressed):**
   * `voice/neutts.rs` (`[P1]`): reuse `vayu_core::env::vayu_venv_python()` so unrelated `VIRTUAL_ENV` or Windows `Scripts/python.exe` never break NeuTTS discovery.
   * `live/openai.rs` (`[P1]`): replaced `starts_with("ws://127.0.0.1")` prefix check with parsed `req.uri().host()` equality (`127.0.0.1` | `localhost` | `[::1]`), rejecting non-local `ws://` URLs so `OPENAI_API_KEY` cannot leak over cleartext.
   * `live/openai.rs` (`[P2]`): reject malformed base64 padding (`AA=A`, non-final `=`); emit `SetupComplete` only on `session.updated`; track `pending_calls` so parallel tool calls emit `response.create` only after the last sibling output.
   * `ui/settings_voice.rs` (`[P2]`): trimmed NeuTTS fallback presets to `neutts-mini-1` so UI never shows unimplemented model overrides.
8. **`benchmarks/bench.py` authenticated TCP probe:** loads local bearer token from `VAYU_AUTH_TOKEN` or `~/.config/vayu/config.toml` and reports real error codes instead of falsely printing `"daemon offline"`. Unlocked live sub-millisecond `daemon.ping`/`state`/`get_history` benchmarks (`0.60 ms` p50).
9. **`voice/adapters.rs` honest Sherpa model check:** `sherpa-onnx` now checks both runtime binary/venv **and** downloaded model directory presence (matching `whisper-cli`), fixing the Android phone false-positive where `available: true` appeared despite `models_dir_found: false`.

---

## 3. Live Functionality, UI/UX, Artifacts & Security Matrix (Desktop `0.5.10`)

Installed freshly built release binaries: `~/.local/bin/vayu` (`--features live-ws`) and `~/.local/bin/vayu-ui`; restarted `vayu.service` (active).

| Check | Result | Evidence |
| --- | --- | --- |
| Unix socket bearer auth enforcement | **PASS** | Unauthenticated requests rejected (`unauthorized`); authenticated requests succeed |
| `ping`, `state`, `get_system_info`, `get_app_config`, `overlay_status`, `route_status`, `server_status`, `server_nodes`, `export_config` | **PASS** | All returned `ok: true` (`platform: linux-hyprland`, `auth_mode: bearer`, `token_ready: true`) |
| `check_readiness` | **PASS (9/9)** | `grim`, `ydotool`, `wtype`, `tesseract`, `pw-record`, `sherpa-onnx`, `ollama`, `socket` all `ok: true` |
| `get_live_config` / `set_live_config` | **PASS** | Rejects `bogus` cleanly; accepts `openai`, `ollama`, `gemini` |
| `live_start("openai")` without key | **PASS** | Returns `invalid_args: missing OPENAI_API_KEY`; `live_running` remains `false` |
| `live_start("ollama")` + `live_stop` | **PASS** | `running: true`, `audio_connected: true`, stops cleanly (`ok: true`) |
| `get_agent_config`, `get_swarm_config`, `get_history`, `list_dots`, `dot_mem_ls("firstmate")` | **PASS** | All returned `ok: true` (`firstmate` built-in dot present) |
| `list_artifacts` & `get_artifact("context-engineering")` | **PASS** | 11 artifacts listed; `context-engineering` HTML (15,557 B) scanned for secrets (0 leaks; `sk-` matched benign `sk-md-${i}` template ID) |
| `vayu safety check` | **PASS** | `--cmd "rm -rf /"` -> `ask`; `--app "1password"` -> `deny`; `--app "kitty" --title "terminal" --cmd "ls /tmp"` -> `allow` |
| `vayu voice status` / `vayu voice filter` | **PASS** | 7 adapters listed (`sherpa-onnx`, `silero-vad`, `ollama`, `sarvam` available in shell; `neutts` false); markdown/URL stripped cleanly |
| `vayu observe --dhash --json` / `vayu windows --json` / `vayu hud status` | **PASS** | `grim-ppm`, 89 OCR elements + dhash; 4 Hyprland windows; HUD state clean |
| `vayu-ui` `0.5.10` launch & visual screenshot | **PASS** | Window registered on Hyprland (`vayu-ui`), screenshot inspected (`Chat`, `Swarm`, `Artifacts`, `Settings`, `Server` tabs, pinned/grouped chats, `Omp · Default`, `vayu 0.5.10 · Linux`), 0 stderr/panics |
| Settings roundtrip & clamping (`app_config` / `live_config`) | **PASS** | `action_speed` set/read/restore OK; invalid `gate.mode`, `duplex_mode`, `thinking_level`, empty `model` rejected; `max_frame_edge: 99999` clamped to `4096`, `jpeg_quality: 1` clamped to `30` |
| Overlay `draw` / `overlay_status` / `clear_overlay` | **PASS** | `draw` -> `active_count: 1`, `clear_overlay` -> `active_count: 0` |
| Dots CRUD & memory lifecycle | **PASS** | `create_dot` -> `dot_mem_add` -> `dot_mem_ls` (1 item) -> `dot_mem_forget` -> `delete_dot` all `ok: true` (`dot_mem_rebuild` on `firstmate` `ok: true`) |
| All 11 artifacts integrity & binary probes | **PASS (11/11)** | 4 HTML studios (`context-engineering` 15,557 B, `live-agent-studio` 17,563 B, `memory-studio` 10,197 B, `lan-sync` 28,821 B) + 7 action-based studios; every declared binary dependency resolved `true` |
| Artifact HTTP+SSE server (`127.0.0.1:7881`) security | **PASS (5/5)** | Unauthenticated `/a/*` and `/api/*` return `403 invalid token`; `Host: evil.com` returns `403 Forbidden`; `Sec-Fetch-Site: cross-site` returns `403 Forbidden` |
| AUR `/usr/bin/vayu` (`0.5.9`) vs `~/.local/bin/vayu` (`0.5.10`) | **PASS** | Both interoperate with `0.5.10` daemon & enforce identical safety gates (`rm -rf`, `1password`); AUR lists 6 adapters (no `neutts`), `0.5.10` lists 7 |

*Environment mismatch noted:* `SARVAM_API_KEY` is set in the interactive shell env (`vayu voice status` -> `sarvam_key_set: true`), but **unset** inside `vayu.service` (`get_live_config.keys.SARVAM_API_KEY: "unset"`). Add it to `~/.config/vayu/env` if daemon-side Sarvam is needed.

---

## 4. Connected Android Phone Matrix (`23122PCD1I` / `garnet`, Android 17)

| Check | Result | Evidence |
| --- | --- | --- |
| `dev.vayu.bubble` APK (`da4d19d2`) | **PASS** | `0.5.9` (`versionCode=16`), foreground `BubbleService` running (`foregroundId=7878`), `POST_NOTIFICATIONS` & `RECORD_AUDIO` granted |
| Termux `vayu` CLI (`herdr` `wP:p1`) | **PASS** | `0.5.9` via `mise`, daemon running (`platform: android`), `feature_live_ws: true`, `GEMINI_API_KEY: env_file` |
| Phone bearer auth & RPCs | **PASS** | Unauthenticated rejected; authenticated `ping`, `state`, `get_live_config`, `list_artifacts`, `get_artifact("context-engineering")`, `get_history` all `ok: true` |
| Phone `vayu safety check` / `voice filter` | **PASS** | `--cmd "rm -rf /"` -> `ask`; `--app "1password"` -> `deny`; `--title "Sign in"` -> `deny`; `voice filter` strips markdown/URLs |
| Phone artifacts, readiness, server & screenshot | **PASS** | 10 platform-gated artifacts (incl. `termux-home`), readiness 3/3 (`platform_capture`, `ollama`, `gemini_key`), `server_status` bearer+online, screenshot inspected (floating Vayu bubble visible on KISS launcher) |
| Phone `vayu voice status` | **GAP** | `sherpa_available: true` only checks binary presence — **`models_dir_found: false`**, no downloaded STT/TTS models (`whisper-cli` binary exists with no `ggml-*.bin`; `sarvam_key_set: false`) |
| Phone `vayu swarm ls` | **GAP** | `15/15` tmux workers present, all reported `stalled: true, status: working` (blocks new spawns: `"max capacity — 15/15"`) |
| Version skew | **NOTE** | Phone runs `0.5.9` (`dev.vayu.bubble` + Termux `mise`); desktop runs `0.5.10` (`~/.local/bin/vayu`) |

---

## 5. Benchmarks (`benchmarks/bench.py --tier all --runs 5`, baseline `50f6d2d`)

| Benchmark | p50 (ms) | p95 (ms) | Old Baseline | Notes |
| --- | ---: | ---: | ---: | --- |
| `cli.version` | **1.14** | 1.23 | 1.63 ms | 5/5 ok |
| `cli.status` | **2.20** | 2.59 | 3.62 ms | 3/3 ok |
| `cli.config_show` | **2.14** | 2.23 | 2.43 ms | 5/5 ok |
| `cli.voice_filter` | **2.03** | 2.09 | 2.76 ms | 5/5 ok |
| `cli.safety_check` | **2.10** | 2.17 | 2.85 ms | 5/5 ok |
| `observe.default` | **967.05** | 984.54 | 2,627.60 ms | `tesseract-tsv`, `grim-ppm` (**2.7x faster**) |
| `observe.raw_dhash` | **31.62** | 35.99 | 78.65 ms | `grim-ppm` (**2.5x faster**) |
| `observe.no_ax_ocr` | **949.78** | 982.25 | 2,602.34 ms | `tesseract-tsv` |
| `voice.status` | **2.30** | 2.53 | 3.37 ms | 3/3 ok |
| `voice.sherpa_tts` | **2,935.54** | 3,001.21 | — | Kokoro int8, 90,156 B WAV |
| `voice.sherpa_stt` | **1,226.72** | 1,259.02 | — | Parakeet TDT 0.6B int8 |
| `daemon.ping` (post-fix `0.5.10`) | **0.60** | 0.69 | — | 5/5 ok (authenticated TCP `127.0.0.1:7878`) |
| `daemon.state` (post-fix `0.5.10`) | **0.60** | 0.61 | — | 5/5 ok (`turns=10`) |
| `daemon.get_history` (post-fix `0.5.10`) | **0.60** | 1.32 | — | 5/5 ok (`turns=10`) |

### Fresh `0.5.10` Spot Run (`benchmarks/bench.py --tier all --runs 3`)
* `cli.version` **1.30 ms**, `cli.status` **2.56 ms**, `cli.config_show` **2.05 ms**, `cli.voice_filter` **2.03 ms**, `cli.safety_check` **2.00 ms**, `voice.status` **2.39 ms**, `observe.raw_dhash` **35.50 ms**, `observe.default` **1,022.72 ms**, `observe.no_ax_ocr` **998.73 ms**, `voice.sherpa_tts` **2,889.72 ms** (91,124 B), `voice.sherpa_stt` **1,278.92 ms** (all 100% ok).

---

## 6. Competitor Benchmark (Google AI Mode — Gemini Neon)

| Pattern (BUADive / Pipecat / LiveKit / Open Interpreter / Claude) | Vayu Status |
| --- | --- |
| Prefix-stable context packing + monotonic `turn_id` fencing | **SHIPPED** (`turn_id` + static system prompt + compact tool defs) |
| Two-tier fast reflex vs. async `delegate_task` router | **SHIPPED** (`match_reflex_for_platform` + non-blocking `delegate_task`) |
| Origin-isolated WebView CSP + typed bridge | **SHIPPED** (`127.0.0.1:7881`, OS CSPRNG token, `ct_eq`, Host/Origin/CSRF guards, CSP) |
| Lock-free SPSC ring buffer + 2-frame local VAD barge-in cancel | **NEXT WIN** (wire `response.cancel` in `OpenAiTx` + local VAD flush) |
| Sentence-boundary speculative TTS chunking (≥6–8 words) | **NEXT WIN** (stream first sentence straight into Sherpa/NeuTTS for ~250–400 ms TTFA) |

---

## 7. AUR `vayu-bin` & Disk Observations

* **AUR `vayu-bin`:** `0.5.9-1` at `/usr/bin/vayu` (`34.91 MiB` installed). User override `~/.local/bin/vayu` (`0.5.10`) takes precedence via systemd drop-in `~/.config/systemd/user/vayu.service.d/override.conf`.
* **Disk usage:** `/home` is at **`97%` (`8.2 GB` free)**. `packaging/vayu-bin/` holds **`795 MB`** of older `.pkg.tar.zst` archives (left untouched).
* **Open external blockers (require user action):**
  1. Set `OPENAI_API_KEY` (env or `~/.config/vayu/env`) to test live OpenAI GPT Realtime calls.
  2. Accept Hugging Face license + install `neutts` binary or Python package (`HF_TOKEN`) to test live NeuTTS synthesis.
  3. Add `SARVAM_API_KEY` to `~/.config/vayu/env` if daemon-side Sarvam voice is desired.
  4. Download speech models on Android Termux (`~/.local/share/vayu/models/`) and prune stale tmux swarm worker records (`15/15 stalled`).
