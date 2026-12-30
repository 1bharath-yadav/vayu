# Live Agent Mode, Pipeline Hardening & Context Engineering

Date: 2026-12-30  
Status: Implemented & Verified

## 1. Evidence from Recent Session History (`s-1798608340450`, `s-1798609120666`, `audit.jsonl`, `journalctl`)

| Observed Failure | Source Evidence | Root Cause | Fix |
| --- | --- | --- | --- |
| Claimed clicked/saved/closed when action missed or tab stayed open | `s-1798608340450`: clicked Save 7×; `s-1798609120666`: `"The tab has been closed"` / `"The tab is still open"` | Core prompt lacked explicit post-action visual verification requirement | Add verify-before-claiming-done rule + `zoom_region` + icon center rule for unlabeled icons (`⋮`, `×`, arrows) |
| Clicked text instead of `⋮` three-dots icon | `s-1798609120666`: `"You click the three dots text. I want to click on three dots icon."` | Prompt didn't distinguish OCR text targets from unlabeled icons | Explicitly route unlabeled icons to `zoom_region` + `click` |
| Closed wrong window (`vayu-ui` focused instead of Chrome) | `s-1798609120666`: `"The Vayu UI window is now focused."` | No active-window check before `Ctrl+W`/`Ctrl+T`/`Ctrl+L` | Add active-window verification rule before window shortcuts |
| Switched language to Spanish/German on short noise | `s-1798608340450`: `"¿Y en la nada?"` → Spanish reply | No language anchor in `DEFAULT_PROMPT_MD` | Anchor default replies to English unless user explicitly asks for Telugu or another language |
| Spurious `WARN live empty TurnComplete user=Scroll down.` | `journalctl` 11:13:04 & 11:13:15; `audit.jsonl` showed `scroll` succeeded | `live_runner` didn't mark `turn_had_reflex = true` when reflex executed the command | Track `turn_had_reflex` and suppress recovery nudge after reflex actions |

## 2. Gemini Neon Architecture: Dual-Loop Live Agent Mode (`provider = "agent"`)

Instead of forcing a single slow coding agent onto the audio thread, reuse Vayu's existing STT/TTS & streaming agent infrastructure as a decoupled dual-loop adapter:

1. **Fast Loop (`cli/live_agent.rs`):**
   - Receives `16 kHz` s16 LE PCM audio from `LiveAudioDuplex` (supports `half_duplex` and `full_duplex` with echo-aware threshold bump during active TTS).
   - Runs adaptive energy-based VAD utterance segmentation (6-frame noise-floor calibration, `onset=max(floor*2.2, 0.032)`, `continue=max(floor*1.45, 0.022)`, min `220 ms`, hangover `650 ms`, max `10 s`).
   - Speech onset > `120 ms` during playback triggers barge-in cascade: `LiveEvent::Interrupted` (flushes audio ring) + sets `cancel_flag` (stops TTS queue & cancels active agent subprocess).
   - Transcribes via configured `[voice].stt_provider` (`sherpa-onnx` default, `neutts`, `ollama`, `sarvam`, `whisper-cli`).
   - Checks `should_skip_llm` (reflex bypass) before spawning any agent turn.

2. **Slow Loop (`cli/agent.rs` reuse):**
   - Calls `run_agent_prompt_cold_events` (bypasses warm pool so live overrides take effect without leaking into chat) with `cancel: Some(&cancel_flag)` and streaming `EventSink` (`AgentEvent::Chunk`).
   - Applies per-agent live overrides from `cfg.live.agent_profiles[agent]` onto a cloned `Config`:
     - `model`: overrides `cfg.agents.<agent>.model`
     - `effort`: overrides `effort` (`codex`, `claude`, `opencode`, `agy`) or `thinking` (`omp`)
     - `fast = true`: sets `service_tier = "fast"` + `reasoning_summary = "none"` + `effort = "low"` on `codex`, and `effort/thinking = "low"` on `agy`/`claude`/`omp` (only where unset/inheriting).
     - `extra_args`: appends extra flags for live voice turns.
   - Asymmetric context window: compact spoken-mode instruction + rolling **last 4 spoken turns** + short window list (non-Android). Never dumps raw diffs or stack traces to TTS.

3. **Streaming Speculative TTS (`drain_complete_sentences` + `vayu_voice::strip_markdown_for_tts`):**
   - Flushes first chunk early (code-safe boundary, min 6 words) to cut Time-To-First-Audio.
   - Synthesizes via configured `[tts].provider` (`sherpa-onnx`, `neutts`, `ollama`, `sarvam`), resamples to `24 kHz` s16 LE PCM, emits `LiveEvent::AudioOut`, checks `cancel_flag` before each chunk.

## 3. Post-Test Fixes & Verified Evidence (2026-12-30)

- **Root cause of 18–50 s Live delay:** Laptop mic ambient room noise measured `min=0.0121`, `median=0.0196`, `max=0.0379` RMS. Fixed thresholds (`0.025`/`0.015`, `max=15 s`) latched `VadBuffer` open on silence. Replaced with adaptive 6-frame noise-floor calibration (`onset=max(floor*2.2, 0.032)`, `continue=max(floor*1.45, 0.022)`, `hangover=650 ms`, `max=10 s`) and raised `LOCAL_SPEECH_LEVEL_THRESHOLD` to `0.52`.
- **Codex flag fixes:** `cli/agent.rs` treats `--dangerously-bypass-approvals-and-sandbox` and `--approve-for-me` as mutually exclusive, and maps `--effort minimal` → `"low"` (matching `cli/live_agent.rs`; `gpt-6-luna` rejects `minimal` with HTTP 400). `daemon_config.rs` allows `"none"` for `agent_profiles.*.effort`, and `ui/settings_live.rs` offers `inherit | none | low | medium | high` for `codex`.
- **Auto-save settings & Live UI cleanup:** removed the redundant `Enable Live session` switch from `ui/settings_live.rs`, removed Save buttons across `Live`, `Agents`, `Swarm`, `Shortcuts`, `Voice Routing`, and `Dot` profiles (keeping API keys, `Device` `Save & connect`, and modal/creation forms) with immediate save on toggles/segments/dropdowns, 450 ms debounced input flush, and no routine `"Saved..."` toast spam.
- **Ready chime added:** pure-Rust 140 ms C5→G5 chime (`ready_chime_pcm24k`) plays when Live + mic capture become active.
- **Settings → Live restructured:** conditional provider cards (`Gemini Live` | `Ollama` | `OpenAI` | `Agent`), hiding `Thinking level` and `Vision & Overlay` when `provider == "agent"`, plus `live_edits_dirty` guard and `agent: <name>` dock/toast labels.
- **Verified checks (current state, 2026-12-30 12:40):**
  - `vayu-live`: `15 passed, 0 failed` (2 ignored network tests)
  - `vayu-core`: `21 passed, 0 failed`
  - `vayu-cli` live tests (built in directly, no `--features live-ws`): `109 passed, 0 failed` (2 ignored)
  - `vayu-ui`: `30 passed, 0 failed`
  - Windows cross-check (`x86_64-pc-windows-gnu`): passed
  - Sarvam round-trip: TTS `1006 ms`, STT `446 ms`
  - Live `codex` turn (`vayu ask --agent codex`): `4507 ms`, reply `ok` (zero flag conflict/error)
  - Live `agy` turn (`vayu ask --agent agy`): `7837 ms`, reply `ok`
  - `vayu.service` active with `provider=agent`, `agent=codex`, `stt=sarvam`, `tts=sarvam`; Live Agent starts in `44 ms` (`audio_connected: true`).
  - Offscreen UI snapshots verified for `Live`, `Agents`, and `Shortcuts` (no `Save` buttons, no `Enable Live session` switch).
  - Independent Goldfish review (`code-reviewer`) completed; critical and medium findings resolved.
