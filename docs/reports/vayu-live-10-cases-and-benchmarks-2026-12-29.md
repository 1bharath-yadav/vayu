# Vayu Live Voice, Camera, Chat & 10 Real-World UI/UX Benchmarks

* **Date:** 2026-12-29
* **Branch:** `main` (base merge `b39cc14` + barge-in, speculative TTS chunking, Hyprland 0.57.2 Lua dispatch fix, `wl-copy` fd-detach fix)
* **Workstation:** Omarchy Arch Linux (Hyprland `0.57.2`), Intel Core i5-13500H, 16 GB RAM, Iris Xe iGPU
* **Android Device:** `23122PCD1I` (`garnet`, Android 17), USB ADB (`da4d19d2`) + Termux SSH (`herdr` `wP:p1`)
* **Excluded per request:** Sarvam AI and OpenAI GPT Realtime live API calls (unit/mock tests only)

---

## 1. Personal Omarchy Skill & Local Live Context (Laptop-Only)

* Updated personal skill [~/.agents/skills/omarchy-automation/SKILL.md](file:///home/archer/.agents/skills/omarchy-automation/SKILL.md) to replace deprecated `oa`/`passist` commands with verified `vayu` + native `omarchy` routes (including corrected positional args for `vayu act draw|handwrite|math`).
* Saved laptop-only live speech context pack at `~/.local/state/vayu/live-context/manifest.json` and `~/.local/state/vayu/live-context/skills/omarchy-personal.md` (`platforms: ["linux"]`, `enabled: true`) — strictly outside the git repository so other platforms/users never receive personal Omarchy routes.

---

## 2. Engineering Changes Shipped on `main`

1. **Merged `feat/neutts-and-openai-realtime` into `main`** (`b39cc14`, fast-forward): NeuTTS CPU-only adapter, OpenAI GPT Realtime GA WS adapter, `check_readiness` Sherpa fix, `bench.py` bearer auth, honest Sherpa model check, stale Sarvam ID fixes.
2. **`response.cancel` barge-in (`live/openai.rs` + `cli/live_runner.rs`):**
   * Added `OpenAiTx::cancel_response()` + `LiveTx::cancel_response()` (called on `ReflexAction::Stop` and `send_activity_start`).
   * Fixed Goldfish `[P1]` race: `set.remove(call_id) && set.is_empty()` ensures late tool completions for cancelled calls emit `function_call_output` without triggering a spurious `response.create`.
3. **Speculative sentence-boundary TTS chunking (`live/ollama.rs`):**
   * Added `split_tts_sentences(text, 6)` splitting at `.`, `?`, `!`, `\n`, `।` once ≥6 words are reached, merging tiny (<3 word) trailing stubs, and checking `turn_gen` between every chunk for instant barge-in cancellation.
   * Fixed Goldfish `[P2]`: requires whitespace/EOF after `.`, `?`, `!`, `।` so decimals (`1.5`) and filenames (`ollama.rs`) never split mid-token.
4. **Hyprland `0.57.2` Lua window/workspace dispatch fix (`platform/hyprland.rs` + `platform/linux.rs`):**
   * Real-world UI testing caught a `[P0]` break on Hyprland `0.57.2`: legacy `dispatch focuswindow address:...` and `dispatch workspace 9` failed with Lua syntax errors.
   * Added Lua-first + legacy-fallback helpers (`focus_window`, `close_window`, `move_window_to_workspace`, `switch_workspace`) with `lua_quote()` escaping (verified live against Omarchy's `hl.dsp.*` API).
5. **Wayland `wl-copy` paste deadlock fix (`cli/extras.rs`):**
   * Real-world Chrome URL paste caught a 20 s hang in `run_clip_write`: background `wl-copy` inherited caller stdout/stderr pipes. Added `.stdout(Stdio::null()).stderr(Stdio::null())`. Post-fix paste completed in **`138.7 ms`** with clipboard restored.

---

## 3. Response-Type Benchmarks (Desktop `0.5.10`)

| Response Type | Backend / Path | Latency | Output / Evidence |
| --- | --- | ---: | --- |
| **Normal chat (cold CLI)** | `vayu ask --agent omp` | **10,368 ms** | `PONG` (exit 0) |
| **Normal chat (warm pool #1)** | Daemon `prompt` RPC (`codex`) | **5,316 ms** | `ok: true` |
| **Normal chat (warm pool #2)** | Daemon `prompt` RPC (`codex`) | **1,821 ms** | `ok: true` (**5.7x faster** than cold CLI) |
| **Gemini Live WebSocket** | `gemini-4-live` handshake + tool call | **1,250 ms** | `TOOL_CALL: point_at` + `TURN_COMPLETE` |
| **Android Gemini Live start** | Termux `vayu 0.5.9` `live_start` | **1,234.5 ms** | `audio_connected: true`, `running: true` |
| **Live voice (Ollama TTS WAV -> VAD -> STT -> VLM -> TTS)** | `qwen3-vl:4b-instruct` (512px) + Parakeet + Kokoro | **38,553 ms** total | VAD end `5,636 ms` -> STT **`970 ms`** -> VLM **`28,745 ms`** (cold) -> TTS **`3,202 ms`** (`86,182 B`) |
| **Camera capture** | `ffmpeg` v4l2 `/dev/video33` | **394.7 ms** | `7,403 B` JPEG (`/dev/video0..2` are IPU6 raw nodes) |
| **Screen dHash (raw)** | `vayu observe --dhash --raw` | **39.3 ms** | `grim-ppm`, `1920x1080` |
| **Screen OCR grounding** | `vayu observe --ascii --limit 20` | **236.3 ms** | Fast OCR + ASCII grid |
| **Daemon TCP RPC** | `daemon.ping` / `state` / `get_history` | **0.60 ms** p50 | 100% ok (authenticated `127.0.0.1:7878`) |

---

## 4. 10 Real-World Live UI/UX Cases

| # | Case | Result | Time | Evidence |
| ---: | --- | --- | ---: | --- |
| 1 | List & locate Chrome YouTube window | **PASS** | `10.1 ms` | Found `google-chrome` (`0x556fe7066a00`, YouTube movie tab) |
| 2 | Fast screen dHash + OCR grounding | **PASS** | `39.3 ms` / `236.3 ms` | `grim-ppm` hash + ASCII grid returned |
| 3 | YouTube metadata & download (`yt-dlp`) | **PASS** | `3,980 ms` / `4,652 ms` | `"Me at the zoo \| 19s"` -> downloaded `115 KB` `.mp4` (cleaned up) |
| 4 | Focus Chrome window (Hyprland `0.57.2`) | **PASS** *(after fix)* | `2.9–3.1 ms` | Caught & fixed Lua `hl.dsp.focus` bug; `focused: ok: true` |
| 5 | Click-through HUD overlay draw + clear | **PASS** | `2.1–2.5 ms` | Box + arrow (`active_count: 2`) -> clear (`active_count: 0`) |
| 6 | Workspace switch `1 -> 9 -> 1` | **PASS** *(after fix)* | `2.6–3.1 ms` | Caught & fixed Lua `hl.dsp.focus({workspace})` bug; verified active ws `9` then `1` |
| 7 | Chrome new tab + paste `excalidraw.com` + Enter | **PASS** *(after fix)* | `12.3 ms` / `138.7 ms` / `13.1 ms` | Caught & fixed `wl-copy` fd hang; `clipboard_restored: true` |
| 8 | Excalidraw live `rect` + handwrite `"Vayu"` | **PASS** | `1,405.2 ms` / `1,285.3 ms` | Drawn on `excalidraw.com` in Chrome; visually confirmed in screenshot (closed tab + restored focus) |
| 9 | Android Vayu app + live Gemini session | **PASS** | `1,234.5 ms` | Launched `dev.vayu.bubble/dev.rune.RuneActivity` (screenshot verified); `live_start` (`audio_connected: true`) -> `live_stop` |
| 10 | Send Telugu `"బాగున్నావా"` to self on WhatsApp | **PASS** | ~4.4 s | Verified header `Personal notes` / `Bharath (You)`, pasted via Termux clipboard, tapped Send, visually confirmed green bubble `బాగున్నావా` with checkmarks. Also verified `vayu voice filter` (Telugu intact) & `safety check` (`action: ask`) |

---

## 5. Honest Remaining Gaps & Next Steps

* **Android phone TTS/STT models:** Termux `vayu` is `0.5.9` with `models_dir_found: false` — Android live speech used cloud `gemini-4-live` (`1,234.5 ms` connect); local on-phone TTS/STT reaction requires downloading Sherpa models onto Termux and upgrading to `0.5.10`.
* **Local Ollama VLM cold latency:** `28.7 s` on Iris Xe CPU/iGPU (`qwen3-vl:4b-instruct`, 512px) — cloud `gemini-4-live` (`1.25 s` WS + tool) is ~20x faster for real-time voice interaction.
* **Excluded providers (per request):** Live Sarvam and OpenAI GPT Realtime API calls were not run (unit/mock tests pass).
* **Disk hygiene:** `/home` is ~97% full (`8.2 GB` free; `packaging/vayu-bin/` holds `795 MB` of older packages).
