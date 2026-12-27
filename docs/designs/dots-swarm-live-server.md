# Vayu Unified Architecture: Live Companion, Persistent Dots, Bounded Swarm & Tailscale Server

*   **Author:** 1bharath-yadav
*   **Status:** Approved — Ready for implementation (or egm-review)
*   **Date:** 2026-12-27

--------------------------------------------------------------------------------

## Overview

Vayu currently runs three overlapping capabilities on one device: turn-based CLI agent dispatch (`codex`, `claude`, `omp`, `opencode`, `agy`), a Gemini Live voice-and-screen loop (`live-ws`), and a process-based swarm helper (`swarm/`). The controls and responsibilities are blurred: on desktop the Mic button only fills the text box instead of sending to an agent, while on Android the Speech button falls back from Live mode into a local STT loop. Persistent role agents ("Dots") do not exist yet, and cross-device access over a central server or Tailscale is not designed.

This design separates Vayu into **four clear layers** connected over one daemon contract and an AXI-compliant CLI (`vayu`):

1.  **Vayu Live Companion (Local Edge):** Always-ready onscreen voice-and-vision copilot bound exclusively to the **Speech / Waveform** button. Runs locally on Linux, Windows, and Android for sub-second visual Q&A, overlay marks, and local clicks. Delegates any work taking more than a few seconds asynchronously.
2.  **Direct Agent Route (Mic / STT):** Bound exclusively to the **Mic** button. Transcribes speech locally or via Sarvam and dispatches the text straight to the selected CLI agent or active Dot, with an optional cancel window and spoken reply.
3.  **Dots (Persistent Isolated Agents — Mandatory `firstmate` + Specialists):** Long-lived named agents stored under `~/.local/state/vayu/dots/<dot_id>/` (or server equivalent). Every install **always** ships one default coordinator Dot named **`firstmate`** (matching `SwarmConfig.role = "firstmate"`). Users add optional **specialist Dots** (`code-steward`, `researcher`, `ops`, etc.). Each Dot owns its own `profile.toml`, append-only `memory.jsonl`, `summary.md`, `workspace/`, allowed skills list, and optional schedule/event triggers.
4.  **Swarm (Two-Plane Execution & Messaging):** When `firstmate` and specialist Dots form a Swarm to run parallel tasks (multi-file refactors, audits, research batching), Vayu splits **where processes run** from **how agents talk**:
    *   **Execution plane (`herdr` / `tmux` + `git worktree`):** Hosts interactive CLI agent PTYs so workers survive disconnects and humans can attach to watch or intervene.
    *   **Message plane (Vayu daemon JSON-RPC + typed `result.json`):** Carries structured task assignments, `seq`-numbered completion events, and `confirm_request` locks without scraping ANSI terminal scrollback.

All layers share one **Rust server control plane** reachable privately from desktop and mobile clients via **Tailscale Serve** (localhost-bound HTTPS/WebSocket proxy with Tailscale identity headers) or local Unix socket.

## The Problem

1.  **Ambiguous voice controls:**
    *   In `ui/composer.rs`, clicking **Mic** (`trigger_dictation`) puts text into the draft box and waits for a manual Enter press (`speech_send` exists in `ui/state_events.rs` but is never triggered by the button).
    *   In `mobile/.../VoiceController.kt`, **Mic** dictates into the box while **Speech / Waveform** (`handlePrimaryAction`) silently falls back from Live WebSocket mode to a local duplex STT loop when `liveFeatureWs` is false. Users cannot tell which model will answer or which tools are active.
2.  **No isolated persistent agents (Dots):** `cli/sessions.rs` has `ProjectRecord` (shared `cwd`, `instructions`, `default_agent`) and per-session summary/notes, but no isolated per-role memory store, per-role skill allowlist, separate workspace, or background trigger loop.
3.  **Unbounded multi-agent temptation:** Running a swarm for every request multiplies token cost (4×–15×) and latency while causing state conflicts. Vayu needs explicit escalation rules: single agent / Dot by default, bounded Swarm only when work splits cleanly into parallel units or needs an independent verifier.
4.  **Single-device daemon assumption:** Today `vayu.sock` lives on one machine and TCP mode allows only a narrow bubble allowlist (`platform/android.rs`). There is no Tailscale Serve topology or identity-verified remote gateway for running Dots and Swarms 24/7 on a server while keeping screen/pointer actions on local edge devices.
5.  **Cross-platform risk:** Adding opaque cloud memory, a second Python server runtime, or C-backed dependencies (such as bundled SQLite FTS5 before measurements justify it) adds cross-compilation failures on Android Termux and Windows while weakening memory inspectability.

## Goals

*   **Deterministic voice routing:**
    *   **Mic (STT) button** always transcribes and dispatches directly to the active CLI agent or Dot (with a short cancel window and clear target badge).
    *   **Speech / Waveform button** exclusively starts or stops the Live multimodal companion session, failing explicitly with a structured error if `live-ws` or an API key is missing.
*   **Isolated, inspectable Dots:** Define a per-Dot directory layout (`profile.toml`, append-only `memory.jsonl`, `summary.md`, `workspace/`) with explicit skill/tool allowlists and line-level edit/delete/pin controls from CLI, desktop, and mobile.
*   **Mandatory `firstmate` Dot + specialist Dots:** Provision `firstmate` automatically as the default coordinator Dot (`default_target` for `Mic / STT` and async `delegate_task`), with specialist Dots created alongside it without duplicating `firstmate`.
*   **Two-plane Swarm (no pane-scraping IPC):** Reuse `herdr` (protocol 22) / `tmux` + `git worktree` strictly as the **PTY execution plane**, while routing all Dot-to-Dot and worker-to-`firstmate` messages over Vayu's typed daemon RPC + `result.json` files (falling back to pane `send`/`peek` only when a CLI lacks structured output hooks).
*   **Bounded Swarm escalation:** Reuse `swarm/` and `cli/jobs.rs` behind hard limits (`max_workers`, `max_rounds`, `max_tokens`, `max_wall_time_sec`, scratch-only output) so Swarms never mutate long-term Dot memory directly.
*   **Edge + Server Tailscale topology:** Keep low-latency capture, voice I/O, and input actuation on local edge devices; run Dots, Swarms, and durable state on a localhost-bound Rust daemon exposed privately via `tailscale serve`.
*   **Shared safety & approval gate:** Any destructive or remote-originated action pauses on a single `confirm_request` / `confirm_resolved` lock broadcast across desktop, HUD, and mobile.
*   **AXI-compliant CLI surface:** Design new `vayu dot`, `vayu server`, and `vayu route` commands with TOON stdout defaults, minimal list schemas, pre-computed counts, definitive empty states, idempotent mutations, structured stdout errors, and zero interactive prompts.
*   **Offline and degraded edge behavior:** When desktop or Android cannot reach the Tailscale server, local Live Companion and local CLI agents remain usable; server-hosted Dots show an offline status and fail fast with a structured error (or queue explicitly when requested) rather than hanging.
*   **Swarm budget and scratch isolation:** Every Swarm run enforces `max_workers`, `max_rounds`, `max_tokens`, and `max_wall_time` caps, writes strictly inside `~/.local/state/vayu/scratch/<run_id>/`, and returns one schema-validated JSON summary to the calling Dot.

## Non-Goals

*   Building a second control-plane server in Python or Node (keep one Rust `vayu` daemon across Linux, Windows, and Termux).
*   Replacing existing offline `sherpa-onnx`, `ollama`, or `sarvam` speech engines.
*   Running unconstrained, decentralized multi-agent swarms without a Planner/Verifier cap.
*   Storing Dot memory in opaque vector-only blobs that cannot be read, diffed, or partially deleted.
*   Exposing `vayu` directly to the public internet via Tailscale Funnel or unauthenticated `0.0.0.0` ports.
*   Shipping a full A2A HTTP/SSE server, remote MCP server, and bundled SQLite FTS5 in v1 before the core local/Tailscale RPC contract and plain `memory.jsonl` retrieval are proven.

## Open Questions

*   All Step 2 open questions are resolved and incorporated into the Technical Plan below:
    *   **Transport:** Native Vayu JSON-RPC + WebSocket/SSE behind `tailscale serve`, adopting A2A v1.0 task lifecycle states internally.
    *   **Dot Memory:** Canonical append-only `memory.jsonl` with supersession/tombstones and secret scrubbing; `summary.md` is a rebuildable view, and SQLite FTS5 is deferred behind `--features fts`.
    *   **Mic STT Safety:** Immediate RPC dispatch with a 1.5–2.0 s daemon-side grace buffer and a visible `[Cancel]` chip.
    *   **Projects vs. Dots:** Separate primitives linked via many-to-many binding (`projects: []` in a Dot's `profile.toml`).
*   **All open questions resolved:**
    *   **Android Background Approvals (formerly Q5):** v1 uses foreground/reconnect-only delivery via `resume_from_seq` (fail-closed `Deny` on timeout); v1.5 adds a job-scoped Foreground Service active only while a Dot/Swarm job runs; v2 optionally adds self-hosted `ntfy` / UnifiedPush wake hooks over Tailscale.
    *   **Loopback Spoofing (formerly Q6):** Always require a paired 32-byte bearer token (`0600` file generated by `vayu server init`) on every TCP/HTTP/WS upgrade alongside Tailscale identity checks. Optional Linux `unix:/run/vayu/vayu.sock` (`0600`) target for `tailscale serve` eliminates loopback TCP entirely (note: requires root/sudo when configuring the `tailscale serve` Unix target).

## Critical User Journeys (CUJs)

### CUJ 1: Direct Agent Command via Mic (STT)

*   **Given:** A user selects Dot `code-steward` (or CLI agent `codex`) in the desktop or Android app and configures local `sherpa-onnx` or `ollama` STT.
*   **When:** The user taps the **Mic** button and speaks "Check why the latest build failed in vayu."
*   **Then:** Audio is transcribed, a target indicator shows `→ code-steward`, the prompt is dispatched directly (no manual Enter tap), and the reply streams into chat (with optional TTS playback when voice-triggered).

### CUJ 2: Live Onscreen Companion via Speech / Waveform

*   **Given:** `live-ws` is compiled in and `GEMINI_API_KEY` (or configured live key) is set.
*   **When:** The user taps the **Speech / Waveform** button and asks "Point at the broken button, then fix the failing test in the background."
*   **Then:** Vayu opens the Live multimodal session, draws the pointer/highlight locally on the screen overlay (`< 500 ms`), and calls `delegate_task` asynchronously to hand the multi-step test fix to `code-steward` without blocking voice playback. If `live-ws` or the API key is missing, the button surfaces an explicit error instead of falling back to STT.

### CUJ 3: Server-Side Dot Escalating to a Bounded Swarm over Tailscale

*   **Given:** A central `vayu` server runs on a home host bound to `127.0.0.1:7878` and exposed privately via `tailscale serve --bg http://127.0.0.1:7878`, with desktop and Android connected over MagicDNS.
*   **When:** From Android on cellular/Wi-Fi, the user asks Dot `code-steward` to "Audit 8 modules for unused imports and summarize fixes."
*   **Then:** `code-steward` spawns a bounded Planner → Workers → Verifier swarm inside a scratch directory, collects structured JSON results, writes one concise note to its own `memory.jsonl`, and broadcasts completion to both mobile and desktop.

### CUJ 4: Cross-Device Approval Gate & Remote Desktop Actuation

*   **Given:** Server-side Dot `ops` needs to click a button or write a file on the user's Linux laptop while the user is away from the desk.
*   **When:** The tool call hits `SafetyPolicy::evaluate()` and returns `Confirm`.
*   **Then:** Execution pauses and broadcasts `confirm_request` to the desktop HUD, desktop main window, and Android notification/app. Whichever client responds first resolves the lock (`confirm_resolved`) and dismisses the prompt on all other devices.

--------------------------------------------------------------------------------

## Technical Plan (Architecture)

### 1. System Topology (Edge Node Reverse-RPC + Tailscale Server)

Instead of opening inbound ports on laptops or phones (which fails behind NAT, sleep, or `tailscale set --shields-up`), every edge device opens an **outbound** WebSocket connection to the central Rust `vayu` daemon through `tailscale serve --bg http://127.0.0.1:7878`.

```text
+-------------------------------------------------------------------------+
| LOCAL EDGE DEVICES (Linux Desktop / Windows / Android)                  |
|                                                                         |
|  [Mic / STT Button] --------> Direct dispatch (1.5-2.0s grace + Cancel) |
|  [Speech / Waveform Button] -> Local Live Companion (fail-loud if off)  |
|  [Edge Node Client]                                                     |
|    - Connects outbound WSS via Tailscale MagicDNS                       |
|    - Sends node.register (node_id, platform, actuators[])               |
|    - Executes routed reverse-RPC tool calls after local SafetyPolicy    |
|    - Heartbeat Ping/Pong (15-20s) + resume_from_seq replay              |
+------------------------------------+------------------------------------+
                                     | Outbound WSS (Tailscale Serve TLS)
                                     | Rejects Tailscale-Funnel-Request
                                     v
+-------------------------------------------------------------------------+
| CENTRAL SERVER CONTROL PLANE (Rust `vayu daemon`, bound 127.0.0.1:7878) |
|                                                                         |
|  [Gateway & Auth Guard]                                                 |
|    - Loopback-only Tailscale-User-Login + Tailscale-App-Capabilities    |
|    - Bearer token fallback for local/non-Tailscale dev                  |
|    - Monotonic seq: u64 ring buffer for event replay                    |
|                                                                         |
|  [Task & Confirmation Broker]                                           |
|    - A2A v1.0 states: submitted|working|input_required|auth_required|   |
|      completed|failed|canceled                                          |
|    - First-writer-wins confirm_id (expires_at, fail-closed Deny)        |
|                                                                         |
|  [Persistent Dots Pool]             [Bounded Swarm Engine]              |
|    ~/.local/state/vayu/dots/<id>/     ~/.local/state/vayu/scratch/<run>/|
|    - profile.toml (projects[])        - Planner -> Workers -> Verifier  |
|    - memory.jsonl (canonical log)     - Wraps codex/claude/omp/agy      |
|    - summary.md (rebuildable view)    - Hard token/worker/time caps     |
|    - workspace/ (isolated files)      - Returns validated JSON summary  |
+-------------------------------------------------------------------------+
```

### 2. Voice Routing Split (Deterministic Contract)

| Trigger | Desktop (`ui/composer.rs`) | Android (`VoiceController.kt`) | Backend Target | Failure Behavior |
| --- | --- | --- | --- | --- |
| **Mic button (STT)** | Records audio, transcribes via configured STT (`sherpa-onnx` / `ollama` / `sarvam`), calls `prompt` with `grace_ms: 1800` and `source: "mic_stt"`. Shows `Sending to <target> [Cancel]` chip. | Same direct dispatch via `speech_send` path with `[Cancel]` chip. Optional TTS playback on reply when voice-initiated. | Active Dot (if selected) or active CLI agent. | Structured error toast + transcript retained in composer box so nothing is lost. |
| **Speech / Waveform button** | Exclusively starts/stops `live_start` / `live_stop` (Gemini Live / Realtime multimodal loop + local screen overlay + async `delegate_task`). | Exclusively starts/stops `live_start` / `live_stop`. Removes silent fallback to local `voiceLoopActive` duplex loop. | Local Edge Live Companion; delegates tasks `> ~5 s` to Dot or Swarm. | Fails loud with structured error (`live_unavailable` / `missing_api_key`) and points to `Settings → Live Providers`. |

### 3. Wire Protocol, Event Replay & Reverse-RPC

Reuse Vayu's existing JSON-line RPC (`core/protocol.rs`) and add a thin WebSocket framing layer (`cli/daemon_ws.rs` when implemented) behind `tailscale serve --bg`:

*   **Event Envelope (Server → Clients):** Every broadcast carries a monotonic `seq: u64` and `ts_ms: u64` stored in a bounded in-memory ring buffer (e.g., last 512 events). Clients reconnect with `resume_from_seq` and receive missed events immediately, or fall back to full `state` snapshot if evicted.
*   **Heartbeat:** Server and clients send WebSocket Ping/Pong every `15–20 s` to survive `tailscale serve` idle drops and mobile cellular NAT timeouts.
*   **Edge Node Reverse-RPC (`node.register` / `node.call` / `node.result`):**
    *   Client registers `{ node_id, platform, actuators: ["click", "type", "screenshot", "local_fs"] }` on connect.
    *   When a server-side Dot invokes an actuator targeting `arch-laptop`, the broker sends `node.call { call_id, tool, args, deadline_ms }`.
    *   The edge node evaluates its **local** `SafetyPolicy` independently (never trusting server bypasses), executes or prompts for confirmation, and replies with `node.result`.
*   **First-Writer-Wins `confirm_request`:**
    *   Extends existing `HudEvent::ConfirmRequest` / `ConfirmResolved` with `confirm_id` (UUIDv7), `expires_at_ms` (default `60_000 ms`, fail-closed to `Deny`), and `resolved_by_device`.
    *   First valid reply atomically transitions the broker state; later replies return idempotent `ok: true` with the winning decision and `already_resolved: true`.
*   **Tailscale Auth, Paired Token & Funnel Guard:**
    *   Reject any HTTP upgrade carrying `Tailscale-Funnel-Request` (hard-enforcing the private-tailnet boundary in code).
    *   Always require a constant-time `Authorization: Bearer <token>` check on every TCP/HTTP/WS upgrade (32-byte token generated by `vayu server init` into a `0600` file), even on `127.0.0.1`/`::1`, alongside loopback-only `Tailscale-User-Login` and `Tailscale-App-Capabilities` (`vayu/admin`, `vayu/actuate`, `vayu/read`). Local `0600` Unix socket CLI calls bypass the bearer check because OS file permissions already enforce ownership.
    *   Optional Linux production target: `tailscale serve` proxying directly to `unix:/run/vayu/vayu.sock` (`0600`), removing loopback TCP exposure (configuring a Unix socket target in `tailscale serve` requires root/sudo even with `--operator`).
*   **Android Doze Handling:**
    *   v1 delivers pending `confirm_request` cards on foreground/reconnect via `resume_from_seq` and fails closed to `Deny` at `expires_at_ms`.
    *   No permanent background poller (HyperOS/MIUI OEM battery managers kill idle services and drain battery).
    *   v1.5 adds a job-scoped Foreground Service started only while a user-initiated Dot or Swarm job is running and torn down on completion; v2 may add self-hosted `ntfy` / UnifiedPush wake hooks over Tailscale.
*   **Grace Buffer Cancellation (`mic_stt`):**
    *   `prompt` accepts optional `grace_ms` (clamped `0..=5000`, default `1800` for Mic STT, `0` for typed Send).
    *   While in grace state, the broker holds the job in `submitted` (A2A state) without spawning a CLI subprocess. Calling `abort` / `cancel_grace` transitions to `canceled` with zero token spend.

### 4. Dots Storage Layout, Memory Schema & Compaction

Keep Dots strictly separate from `ProjectRecord` (`cli/sessions.rs`), linked via many-to-many `projects: []` entries in `profile.toml`.

```text
~/.local/state/vayu/dots/<dot_id>/
  profile.toml     # name, role, default_agent, model, projects[], allowed_skills[], allowed_actuators[], schedule
  memory.jsonl     # Canonical append-only fact log (never overwritten in place)
  summary.md       # Rebuildable materialized digest (generated from memory.jsonl)
  workspace/       # Isolated scratch files & per-Dot artifacts
```

*   **Canonical `memory.jsonl` Record Schema:**
    *   Fields: `id` (sortable `m_<ulid/uuidv7>`), `ts` (RFC3339 UTC), `kind` (`fact | pref | decision | note`), `text` (secret-scrubbed), `pinned` (`bool`), `supersedes` (`Option<String>`), `deleted` (`bool`), `source` (`mic | chat | swarm | compaction | manual`).
    *   Edits append a new record setting `supersedes` to the old `id`; deletes append a record with `deleted: true`. Readers collapse active state by applying latest record per lineage, so cross-device sync is conflict-free.
*   **Three-Layer Secret Scrubber (Pre-Append):**
    1.  **Hard source denylist:** Block `.env*`, `*credentials*`, `*.pem`, `*.key`, `id_rsa`, shell history files, and password-manager/auth window titles from entering the memory pipeline.
    2.  **Structural & URL redaction:** Scrub prefix patterns (`sk-*`, `ghp_*`, `AIza*`, `Bearer *`), key-value assignments (`password|passwd|secret|api_?key|access_?token|auth` followed by `:` or `=`), and URL query parameters (`token`, `key`, `secret`, `sig`, `auth`, `pass`, `code`).
    3.  **High-entropy guard:** Flag unbroken 24+ character tokens with Shannon entropy `> 4.5` bits/char (excluding UUIDs, git SHAs, and plain filesystem paths) with `needs_review: true` (or redact to `[REDACTED_HIGH_ENTROPY]` in strict mode) so ambiguous identifiers are not silently corrupted or leaked.
*   **Retrieval & Compaction:** v1 uses pure-Rust linear scan + keyword/BM25 scoring over active entries (`< 1 ms` for thousands of lines, zero C dependencies on Termux/Windows). Nightly compaction writes `summary.md` preserving all `pinned: true` entries. SQLite FTS5 remains an optional future feature (`--features fts`) rebuilt strictly from `memory.jsonl`.
*   **Cross-Dot Isolation:** Dots never write into another Dot's folder. Shared read-only user preferences live in `~/.local/state/vayu/user_core.md`; cross-Dot questions route through the broker with explicit target Dot IDs and read-only scope.

### 5. `firstmate`, Specialist Dots & Two-Plane Swarm Escalation

Every Vayu instance always provisions a built-in coordinator Dot named **`firstmate`** (`~/.local/state/vayu/dots/firstmate/`), keeping parity with `SwarmConfig.role = "firstmate"`. Specialist Dots (`code-steward`, `researcher`, `ops`, etc.) are peers with isolated memory, skills, and project bindings that `firstmate` routes to or coordinates inside a Swarm.

**Why `herdr` / `tmux` alone is inefficient for agent-to-agent communication:**

| Dimension | `tmux` / `herdr` pane text IPC | Vayu Daemon RPC + `result.json` + `herdr`/`tmux` PTY |
| --- | --- | --- |
| **Token cost** | High — ANSI escapes, spinners, and wrapped scrollback leak into prompts on every `peek`. | Low — workers write compact JSON summaries (`status`, `artifacts`, `diff_stat`, `error`). |
| **Wake latency** | Polling (`sleep` + `peek` burns turns). | Event-driven (`fast_wake` + `wait_no_turns` push on `seq` event bus). |
| **Crash survival & human attach** | Strong — PTY survives restarts, attachable anytime. | Same — keeps `herdr` / `tmux` + `git worktree` strictly as the **execution plane**. |
| **Cross-device & safety** | Single-host only; no typed `confirm_request` or Tailscale identity. | Works across Linux, Windows, and Android via outbound Edge Node reverse-RPC. |

Reuse `swarm/` and `cli/jobs.rs` without creating a second execution engine. Map job states to **A2A v1.0 lifecycle states**:

`submitted` → `working` → (`input_required` | `auth_required`) → (`completed` | `failed` | `canceled`)

*   **Escalation Rule:** Default path is `Vayu / Mic → firstmate` (or a user-selected specialist Dot). Spawn a Swarm only when explicitly requested or when `firstmate` / a Dot emits a structured `spawn_swarm` request with `>= 2` independent subtasks.
*   **Topology:** `firstmate` (or calling Dot) plans bounded slices → parallel Specialist Dots / CLI Workers (`codex` / `claude` / `omp` / `opencode` / `agy`) running inside isolated `herdr` / `tmux` panes + `git worktree` → optional Verifier checks tests/diffs.
*   **Message Flow (Control Plane):** Workers report completion by writing `~/.local/state/vayu/scratch/<run_id>/<worker_id>.result.json` (or calling `vayu swarm report`), which emits a typed `seq`-numbered event that wakes `firstmate` immediately. `herdr`/`tmux` pane `send`/`peek` is reserved strictly as a fallback for interactive TUIs without completion hooks and for human inspection.
*   **Hard Limits:** Enforced from `SwarmConfig`: `max_workers` (default `3`), `max_rounds` (default `2`), `max_tokens`, and `max_wall_time_sec` (default `600`).
*   **Scratch Isolation:** Workers write only inside `~/.local/state/vayu/scratch/<run_id>/` and return one schema-validated JSON summary. Only `firstmate` or the owning specialist Dot decides whether to append a distilled fact to its own `memory.jsonl`.

### 6. AXI CLI Surface (`vayu dot`, `vayu server`, `vayu route`)

Follows TOON stdout defaults, minimal list schemas, pre-computed counts, definitive empty states, idempotent mutations, structured stdout errors (no raw stack traces), and zero interactive prompts:

*   **`vayu dot ls [--fields ...]`** → shows `count: N total` + table `{id,name,agent,mem_count,projects}` (or `"dots: 0 dots configured"` + hint `Run 'vayu dot create --id "<id>" --agent <agent>'`).
*   **`vayu dot create --id <id> --agent <agent> [--project <pid>]... [--skill <sid>]...`** → idempotent if matching config exists; exit 0.
*   **`vayu dot mem ls <id> [--query "..."] [--pinned] [--limit 20]`** → truncated preview (`500 chars`) with total count and `--full` escape hatch.
*   **`vayu dot mem add <id> --text "..." [--kind fact] [--pin]`** → runs secret scrubber, prints `redacted: true|false` and new record `id`.
*   **`vayu dot mem forget <id> <mem_id>`** → appends tombstone; idempotent if already deleted.
*   **`vayu dot bind <id> --project <pid>` / `unbind`** → updates many-to-many `projects[]`.
*   **`vayu server status | nodes | serve-hint`** → reports bind address, `tailscale_serve` state, connected Edge Nodes (`node_id,platform,actuators,last_ping_ms`), and current `seq`.
*   **`vayu route status`** → prints current `mic_stt -> <target> (grace_ms)` and `speech_live -> <provider/model>` bindings.

--------------------------------------------------------------------------------

## Alternatives Considered

### Alternative A: Separate Python / Node Control Plane (e.g., LangGraph / OpenAI Agents SDK)

*   **Pros**: Built-in graph checkpoint helpers and existing ecosystem templates for stateful multi-agent workflows.
*   **Cons**: Introduces a second runtime, duplicate config/auth/safety code, and heavier deployment on Arch Linux, Windows, and Android Termux. Duplicates job execution (`cli/jobs.rs`), voice/live state (`cli/live_runner.rs`), and swarm management (`swarm/`).
*   **Reason for Rejection**: Rejected by author: Vayu already runs a single Rust daemon across all three platforms; adding a second control-plane runtime increases operational complexity and cross-platform failure points.

### Alternative B: Full A2A Protocol v1.0 Server in v1

*   **Pros**: Standard interoperability (`/.well-known/agent-card.json`, JWS signing, `SendStreamingMessage`, `TaskArtifactUpdateEvent`) for third-party external agents.
*   **Cons**: Heavy upfront protocol, schema, and signing overhead when every client in v1 is a first-party Vayu app (CLI, Rune desktop, Android).
*   **Reason for Rejection**: Rejected by author: Keep v1 on native Vayu JSON-RPC + WebSocket behind `tailscale serve` while adopting A2A v1.0 lifecycle state names (`submitted`, `working`, `input_required`, `auth_required`, `completed`, `failed`, `canceled`) so a future adapter stays thin.

### Alternative C: SQLite FTS5 (`rusqlite` bundled) as Mandatory v1 Dot Memory Store

*   **Pros**: Built-in full-text ranking and fast indexed queries once a Dot stores hundreds of thousands of records.
*   **Cons**: Bundles C SQLite compilation into Android Termux and Windows builds, adds binary storage that cannot be read or edited cleanly with `git`/text tools, and risks divergence if `summary.md` or DB rows become primary state instead of an append-only log.
*   **Reason for Rejection**: Rejected by author: Linear scanning across a few thousand JSONL lines is sub-millisecond in Rust with zero C build dependencies. Keep `memory.jsonl` as the canonical log, treat `summary.md` as a rebuildable view, and defer SQLite FTS5 behind an optional `--features fts` cache.

### Alternative D: Inbound Server-to-Edge Calls Over Tailscale

*   **Pros**: Conceptually direct HTTP/RPC calls from server-hosted Dots to laptop or phone endpoints.
*   **Cons**: Fails whenever an edge device sleeps, roams across cellular NAT, or enables `tailscale set --shields-up`, and forces every client to run a listening server and manage firewall/TLS rules.
*   **Reason for Rejection**: Rejected by author: Use outbound Edge Node reverse-RPC (`node.register` / `node.call` / `node.result`) over the existing WebSocket connection so edge devices need zero inbound ports and keep local `SafetyPolicy` enforcement.

### Alternative E: Three-Second Pre-Send Silence Wait for Mic STT

*   **Pros**: Lets the user finish speaking or notice a bad transcript before any RPC fires.
*   **Cons**: Adds noticeable latency on every voice command, making direct agent speech feel unresponsive.
*   **Reason for Rejection**: Rejected by author: Dispatch immediately on end-of-speech with a 1.5–2.0 s daemon-side grace buffer and a visible `[Cancel]` chip, preserving responsiveness while blocking subprocess/token spend on accidental triggers.

### Alternative F: Always-On Background Polling Service on Android for Approvals

*   **Pros**: Could fetch `confirm_request` cards even when the app is backgrounded.
*   **Cons**: Android Doze throttles background timers, OEM battery managers (HyperOS/MIUI) kill idle foreground services, and a permanent poller drains battery for rare approval events.
*   **Reason for Rejection**: Rejected by author: Use foreground/reconnect-only `resume_from_seq` replay in v1 (fail-closed `Deny` on timeout), add a job-scoped Foreground Service only while a job runs in v1.5, and leave self-hosted `ntfy`/UnifiedPush as a v2 option.

### Alternative H: Pure `tmux` / `herdr` Scrollback Scraping as the Swarm Message Bus

*   **Pros**: Uses one mechanism for both running processes and reading outputs; zero extra IPC structs.
*   **Cons**: Wastes tokens on ANSI/spinner noise, forces polling turns instead of event-driven wakeup, breaks on terminal wrapping, and cannot carry typed schemas, `confirm_request` locks, or cross-device Tailscale routing.
*   **Reason for Rejection**: Rejected in favor of a two-plane split: keep `herdr` (protocol 22) / `tmux` + `git worktree` as the crash-safe, attachable PTY execution plane, and pass inter-Dot / worker messages over Vayu's typed daemon RPC + `result.json` files (using pane `peek`/`send` only as fallback).

### Alternative G: Flag-Gated Loopback Auth (`multi_user = true`)

*   **Pros**: Slightly less setup for single-user local development.
*   **Cons**: Default-off security flag; easily forgotten on shared VPS hosts and leaves `127.0.0.1:7878` open to local scripts or browser SSRF spoofing `Tailscale-User-Login`.
*   **Reason for Rejection**: Rejected by author: Always require a paired 32-byte bearer token on TCP/HTTP/WS upgrades (generated automatically by `vayu server init`), with `0600` Unix socket proxying as an optional Linux alternative.

--------------------------------------------------------------------------------

## Non-Functional Requirements

*   **Security & Privacy:** Loopback-only Tailscale header trust, mandatory paired bearer token on all TCP upgrades, explicit rejection of `Tailscale-Funnel-Request`, three-layer secret scrubber plus hard denylist before appending to `memory.jsonl`, local `SafetyPolicy` evaluation on edge nodes for every reverse-RPC `node.call`, and fail-closed `Deny` on expired `confirm_request` locks.
*   **Performance & Latency:** Mic STT direct dispatch starts subprocess execution after the configurable grace window (`0..=5000 ms`, default `1800 ms`); Live Companion stays strictly on-device (`< 500 ms` local actions); pure-Rust `memory.jsonl` scan stays `< 1 ms` for typical Dot sizes; `15–20 s` WS Ping/Pong prevents idle Tailscale/NAT drops.
*   **Rollout & Rollback:** Keep Dots, Edge Node reverse-RPC, and WebSocket framing additive alongside existing `vayu.sock`, `sessions`, and `projects` files. No breaking migration of `ProjectRecord` or `config.toml`; reverting simply stops using `vayu server` / `vayu dot` while existing CLI and desktop workflows remain intact.

--------------------------------------------------------------------------------

## Detailed Implementation Plan

All new Rust files stay flat inside their crate directory (`depth <= 3` from repo root) and below the repository's `< 700` line ceiling. No Python/Node server runtime and no mandatory C dependencies (`rusqlite` stays deferred behind a future `--features fts` flag).

### Target Files to Create/Modify

#### Slice 1 — Core Contracts, Config & Secret Scrubber (`core/`)

1.  **`core/protocol.rs`** *(Modify)* — Add A2A v1.0 task lifecycle enum (`TaskState`: `submitted`, `working`, `input_required`, `auth_required`, `completed`, `failed`, `canceled`); add `confirm_id`, `expires_at_ms`, and `resolved_by_device` fields to `HudEvent::ConfirmRequest` / `HudEvent::ConfirmResolved` (with serde defaults for backward compatibility); define `EventEnvelope { seq: u64, ts_ms: u64, event }`, `NodeRegistration`, `NodeCall`, and `NodeResult` schemas.
2.  **`core/config.rs`** *(Modify)* — Add `ServerConfig` (`bind_addr`, `unix_socket_path`, `allowed_tailscale_users`, `allowed_tailscale_caps`, `confirm_ttl_sec = 60`, `event_ring_size = 512`, `ws_ping_sec = 18`) and `RouteConfig` (`mic_target = "firstmate"`, `mic_grace_ms = 1800`, `mic_speak_reply = true`, `live_strict_fail_loud = true`) to `Config` with TOML roundtrip tests.
3.  **`core/config_env.rs`** *(Modify)* — Add `server_token_path()` (`~/.config/vayu/server.token`, mode `0600`), `ensure_server_token()` (generates 32 random bytes hex-encoded once), and `dots_dir()` / `scratch_dir()` path helpers.
4.  **`core/scrub.rs`** *(Create)* — Pure-Rust three-layer secret filter before any `memory.jsonl` write: (1) hard source denylist (`.env*`, `*credentials*`, `*.pem`, `*.key`, `id_rsa`, shell history, auth/password-manager window titles), (2) prefix/KV/URL-query redaction (`sk-*`, `ghp_*`, `AIza*`, `Bearer *`, `password|secret|api_key|access_token|auth`, query keys `token|key|secret|sig|auth|pass|code`), and (3) Shannon entropy guard (`> 4.5` bits/char for `24+` char non-UUID/SHA/path tokens) returning `{ scrubbed_text, redacted: bool, needs_review: bool }`. Register `pub mod scrub;` in `core/lib.rs`.
5.  **`core/lib.rs`** *(Modify)* — Export `scrub` and the new protocol enums/structs.

#### Slice 2 — Dots Store, Mandatory `firstmate` & Memory Log (`cli/`)

6.  **`cli/dots.rs`** *(Create)* — Dot profile model (`DotProfile`: `id`, `name`, `role`, `default_agent`, `model`, `effort`, `projects: Vec<String>`, `allowed_skills: Vec<String>`, `allowed_actuators: Vec<String>`, `schedule`), `ensure_firstmate_dot()` (auto-provisions `~/.local/state/vayu/dots/firstmate/` idempotently matching `SwarmConfig.role`), CRUD (`create`, `list`, `get`, `update`, `bind_project`, `unbind_project`), and validation rejecting path traversal or deleting `firstmate`.
7.  **`cli/dot_memory.rs`** *(Create)* — Canonical append-only `memory.jsonl` manager implementing the supersession schema (`id`, `ts`, `kind`, `text`, `pinned`, `supersedes`, `deleted`, `source`, `needs_review`), pre-append calls to `core::scrub`, active-state lineage collapse, pure-Rust keyword/BM25 ranking search (`< 1 ms` linear scan), idempotent `forget` tombstones, and `rebuild_summary()` writing `summary.md` (preserving all `pinned: true` entries).
8.  **`cli/dot_tests.rs`** *(Create)* — Unit tests covering `firstmate` auto-provisioning, project many-to-many bind/unbind, supersession/tombstone collapse, 3-layer secret redaction, denylist rejection, high-entropy flagging, and `summary.md` rebuild invariance.
9.  **`cli/agent.rs`** *(Modify)* — Inject optional `VAYU_DOT_ID`, `VAYU_DOT_WORKSPACE`, and concise distilled context (read-only `~/.local/state/vayu/user_core.md` + `summary.md` + top matching active `memory.jsonl` entries) when spawning a CLI agent on behalf of a Dot.
10. **`cli/jobs.rs`** *(Modify)* — Attach `TaskState` (A2A v1.0 lifecycle state) and optional `dot_id` / `grace_until_ms` fields to jobs so grace-buffer cancellation transitions `submitted → canceled` without spawning a subprocess.

#### Slice 3 — Two-Plane Swarm Reporting & Broker (`swarm/` + `cli/`)

11. **`swarm/lib.rs`** *(Modify)* — Add scratch run path helper (`scratch/<run_id>/`) and schema contract for worker completion (`WorkerResult`: `run_id`, `worker_id`, `dot_id`, `status`, `summary`, `artifacts`, `diff_stat`, `error`). Keep `herdr` protocol 22 and `tmux` + `git worktree` strictly as the PTY execution plane.
12. **`cli/daemon_broker.rs`** *(Create)* — In-memory event ring buffer (`seq: u64`, capacity `512`, `events_since(seq)` + eviction flag), connected Edge Node registry (`node_id`, `platform`, `actuators[]`, `last_ping_ms`, outbound response channels), and atomic first-writer-wins `ConfirmBroker` (`confirm_id`, `expires_at_ms`, default `Deny`, `already_resolved` idempotent replies).
13. **`cli/daemon_ws.rs`** *(Create)* — Optional WebSocket/HTTP upgrade layer for Tailscale Serve: rejects any request carrying `Tailscale-Funnel-Request`; requires constant-time `Authorization: Bearer <token>` on all TCP upgrades; validates loopback-only `Tailscale-User-Login` / `Tailscale-App-Capabilities`; runs `15–20 s` Ping/Pong heartbeats; handles `resume_from_seq`, `node.register`, `node.call`, and `node.result`. (Gated cleanly so offline/minimal builds remain unaffected if desired.)
14. **`cli/daemon.rs`** *(Modify)* — Hold `broker: DaemonBroker` on `DaemonState`; auto-call `dots::ensure_firstmate_dot()` at daemon boot; pass `seq` envelope on every broadcast event.
15. **`cli/daemon_rpc_core.rs`** *(Modify)* — Add `list_dots`, `create_dot`, `get_dot`, `bind_dot_project`, `unbind_dot_project`, `dot_mem_ls`, `dot_mem_add`, `dot_mem_forget`, `dot_mem_rebuild`, and `route_status` RPC methods.
16. **`cli/daemon_rpc_sys.rs`** *(Modify)* — Add `server_status`, `server_nodes`, `resume_events`, `cancel_grace`, and `swarm_report` (writes validated `<worker_id>.result.json` into `scratch/<run_id>/`, updates job `TaskState`, and wakes `firstmate` on the `seq` event bus). Upgrade `confirm_reply` to route through `ConfirmBroker`.
17. **`cli/daemon_server.rs`** *(Modify)* — Support `grace_ms` (`0..=5000`) inside `handle_prompt_rpc` holding the job in `submitted` before spawning the CLI process; emit `confirm_request` / `confirm_resolved` with `confirm_id` and `resolved_by_device`; honor `dot_id` scoping for workspace, skills allowlist, and memory injection.
18. **`cli/daemon_runtime.rs`** *(Modify)* — Bind WebSocket/HTTP gateway strictly to `server.bind_addr` (default `127.0.0.1:7878`) or configured `0600` Unix socket target; enforce paired bearer token on all TCP connections while keeping local `0600` Unix socket CLI calls frictionless.

#### Slice 4 — AXI CLI Surface (`cli/`)

19. **`cli/cli_args.rs`** *(Modify)* — Add `Commands::Dot` (`ls`, `create`, `show`, `bind`, `unbind`, `mem { ls, add, forget, rebuild }`), `Commands::Server` (`init`, `status`, `nodes`, `serve-hint`), `Commands::Route` (`status`, `set`), and `SwarmCmd::Report` (`--run-id`, `--worker-id`, `--status`, `--summary`, `--error`).
20. **`cli/dot_cmd.rs`** *(Create)* — AXI-compliant TOON handlers for `vayu dot`, `vayu server`, and `vayu route`: minimal default list schemas, `count: N total`, `500`-char body truncation with `--full`, definitive empty states, idempotent mutations (`exit 0`), structured stdout errors with exact recovery hints, and zero interactive prompts.
21. **`cli/cli_cmd_ops.rs`** *(Modify)* — Route new subcommands into `dot_cmd` and `SwarmCmd::Report` into daemon `swarm_report` RPC.
22. **`cli/main.rs`** *(Modify)* — Register `mod dots;`, `mod dot_memory;`, `mod dot_cmd;`, `mod daemon_broker;`, `mod daemon_ws;`.

#### Slice 5 — Desktop Rune UI (`ui/`)

23. **`ui/models.rs`** *(Modify)* — Add `DotItem`, `PendingGrace { job_id, target, text, until }`, and `active_dot_id: String` (default `"firstmate"`).
24. **`ui/rpc.rs` & `ui/rpc_handlers.rs`** *(Modify)* — Add `RpcCmd` / `UiEvent` variants for Dots CRUD, `CancelGrace`, `ServerStatus`, `RouteStatus`, and `grace_ms` on `SendPrompt`; send `confirm_id` on `ConfirmReply`; expose structured `LiveError` when `live-ws` or API key is absent.
25. **`ui/state.rs` & `ui/state_events.rs`** *(Modify)* — Store `dots`, `active_dot_id`, `pending_grace`, and `server_nodes`; route `VoiceTranscript { target: "mic_send" }` straight to `SendPrompt` with `grace_ms: 1800`; surface `Sending to <target>… [Cancel]` countdown; remove silent fallback from `LiveStart`.
26. **`ui/composer.rs` & `ui/composer_popovers.rs`** *(Modify)* — Update **Mic** button to dispatch directly to the active Dot (`firstmate` default) or selected CLI agent (`target: "mic_send"`), show target badge (`→ firstmate`) + `[Cancel]` chip during the grace window, and keep **Speech / Waveform** exclusively wired to `LiveStart` / `LiveStop` (showing an inline settings link if unavailable). Add Dot selection section inside the existing selector popover.
27. **`ui/settings_panes.rs`** *(Modify)* — Add compact server/Tailscale status card under Settings → Device showing `server.bind_addr`, `tailscale_serve` hint (`tailscale serve --bg http://127.0.0.1:7878`), paired token presence (never revealing the token value), and connected Edge Nodes list.

#### Slice 6 — Android Companion (`mobile/`)

28. **`mobile/src/dev/vayu/bubble/DaemonClient.kt`** *(Modify)* — Add Dot RPC wrappers, `grace_ms` parameter on `prompt`, `cancel_grace`, `confirm_reply` with `confirm_id` + `device_id`, `resume_from_seq` event sync, and paired bearer header support over Tailscale HTTPS.
29. **`mobile/src/dev/vayu/bubble/VoiceController.kt`** *(Modify)* — Route **Mic** (`handleMicDictate`) to direct dispatch with `1.8 s` grace buffer + `[Cancel]` chip (`target` = active Dot, default `firstmate`). Change **Speech / Waveform** (`handlePrimaryAction`) to invoke `startLiveFromUi()` exclusively and show an explicit error toast/card if `liveFeatureWs` or API key is missing (remove the silent fallback to `voiceLoopActive`).
30. **`mobile/src/dev/vayu/bubble/BubbleVoice.kt`** *(Modify)* — Mirror the deterministic Mic → `firstmate`/Dot vs. Speech → Live contract in the floating bubble.
31. **`mobile/src/dev/vayu/bubble/ChatController.kt` & `ComposerSheets.kt`** *(Modify)* — Display `Sending to <target>… [Cancel]` chip while `pendingGrace` is active, show Dot indicator/picker (`firstmate` + specialists) in the `+` menu alongside Project/Camera/Photos/Files/Live/Skills, and handle `confirm_resolved` dismissal idempotently.
32. **`mobile/src/dev/vayu/bubble/LiveSettingsView.kt`** *(Modify)* — Add read-only remote server Tailscale URL + token pairing status fields (storing token strictly in app-private `SharedPreferences`, never logged).

#### Slice 7 — Documentation, Packaging & Verification

33. **`docs/designs/dots-swarm-live-server.md`** *(Create on Step 6)* — Finalized copy of this design draft registered in `docs/designs/` (if an index file exists).
34. **Tests & End-to-End Verification:**
    *   `cargo test --workspace --offline` and `cargo test -p vayu-cli --features live-ws --offline` covering `scrub`, `dots`, `dot_memory`, `ConfirmBroker` first-writer-wins race, `EventEnvelope` ring-buffer replay/eviction, `Tailscale-Funnel-Request` rejection, loopback token enforcement, and `grace_ms` cancellation with zero subprocess spawns.
    *   `cargo test --manifest-path ui/Cargo.toml --offline` + `--snap` renders for `firstmate` selector, grace `[Cancel]` chip, and Live fail-loud state in both `black` and `white` themes.
    *   `./mobile/build.sh --install` verifying zero new Kotlin warnings and manual phone test of Mic → `firstmate` direct dispatch vs. Speech → Live fail-loud behavior.
    *   CLI AXI checks: `vayu dot ls`, `vayu dot mem add/ls/forget`, `vayu server status`, `vayu route status` confirming TOON stdout, `exit 0` idempotency, structured stdout errors, and `0` interactive prompts.
    *   Global `wc -l` check verifying every created/modified source file stays under `700` lines.

### Implementation Order

1.  **Slice 1 (`core/`)** → compile + unit tests.
2.  **Slice 2 (`cli/dots*` + `agent` + `jobs`)** → unit tests (`firstmate`, scrubber, lineage collapse).
3.  **Slice 3 (`swarm/` + `daemon_broker` + `daemon_ws` + RPCs)** → integration tests (replay, confirm race, Funnel reject, grace cancel).
4.  **Slice 4 (`cli_args` + `dot_cmd`)** → AXI stdout/exit-code smoke tests.
5.  **Slice 5 (`ui/`)** → tests + release build + `--snap` checks.
6.  **Slice 6 (`mobile/`)** → APK build + ADB install + smoke test.
7.  **Slice 7 (`packaging` + Termux sync)** → `vayu-bin` bump, push, clean `git pull --ff-only` in Termux.
