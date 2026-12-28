# Agent Bridge Gap Analysis & Architecture

Comparison between **native stdio adapters + `ConfirmBroker`** (chosen path for Vayu), **OpenCode Server** (`opencode serve` HTTP/SSE + SQLite DB), and **Full ACP v1/v2 Spec**.

*Verdict:* Native stdio adapters (`codex app-server`, `omp`/`agy`/`opencode` JSON-RPC, Claude `stream-json` + `--permission-prompt-tool stdio`) routed through Vayu's `ConfirmBroker` deliver full streaming, live mid-chat permissions, and swarm-friendly execution with **zero extra Node/TS bridge processes**.

## 18-Gap Comparison Matrix

| # | Gap | Native Stdio Bridge + `ConfirmBroker` | OpenCode Server (`opencode serve`) | Full ACP v1 / v2 Spec | Vayu Target / Status |
| :-: | --- | --- | --- | --- | --- |
| **1** | **Session lifecycle** | Ephemeral per-process; ad-hoc resume flags | SQLite `session` + `part` tables; `fork`, `summarize` | `session/list`, `session/load`, `session/fork` (v2) | Vayu `sessions/*.json` + `session_id` tracking |
| **2** | **Mid-turn steering** | Single-flight pipe; blocks or drops input | `POST /session/:id/prompt_async` between tool steps | Codex `turn/steer`; ACP v1 cancel → re-prompt | Wire `daemon::steer` queue + Codex `turn/steer` |
| **3** | **Structured elicitation** | Binary `allow` / `deny` only | `question.asked` / `POST /question/:id/reply` (multi-choice + free-text) | v1 lacks text inputs; needs MCP `elicitation/create` or v2 `_meta` | Built (`kind: "question"` + `options` card in chat UI & HUD; Codex `requestUserInput`) |
| **4** | **Client-delegated tools** | Agent runs `fs` & `bash` directly on CLI host | Server-local tools + remote MCP | `fs/read_text_file`, `fs/write_text_file`, `terminal/*` | Skip (daemon runs on host) |
| **5** | **Live diffs & undo** | Raw `Edit`/`Write` args only; no rollback | Git snapshots + `FileDiff` + `/revert` & `/unrevert` | `tool_call_update` `diff` blocks; no undo RPC | Phase 2 |
| **6** | **Granular tool cancel** | Whole-turn cancel (`session/cancel` / `SIGINT`) | Abort single tool/subagent while turn continues | `session/cancel` turn-scoped; `terminal/kill` process-scoped | Turn-level cancel |
| **7** | **Reconnect & replay** | Stateless pipe loses in-flight state on reload | SSE `/event` + SQLite message state | `session/load` replay; no SSE `Last-Event-ID` | Built (`event_ring` + `resume_from_seq` in `cli/daemon_broker.rs`) |
| **8** | **Approval concurrency** | Deadlock risk if keyed only by `session_id` | SQLite `(sessionID, permissionID)` + `permission.replied` SSE | 1:1 JSON-RPC request ID per client | Built (`ConfirmBroker` first-writer-wins + TTL); key by unique `req_id` |
| **9** | **`allow_always` scoping** | Split-brain across agent stores; lost on restart | Persistent wildcard glob rules (`bash: "git *"`, `edit: "src/**"`) | Agent-owned in v1 | Built (`cli/agent_permissions.rs`, `<state_dir>/permission_rules.json`, RPC `list_`/`delete_permission_rule`) |
| **10** | **Live mode switching** | Fragmented (`--permission-mode`, sandbox flags) | Per-message `agent: "plan" \| "build"` with tool matrices | `session/set_mode` (`availableModes`) | Pass mode dynamically per turn/spawn (`plan`/`build`/`full`) |
| **11** | **Dynamic model/effort** | Restart or per-wire hacks | Per-message `{ model, variant }` hot-swap | v2 `session/set_config_option` | Codex `turn/start` override; Claude/ACP restart when changed |
| **12** | **Commands & skills** | Static prompt injection unless scanned | `GET /command` + `.opencode/` + `~/.agents/skills/` | `available_commands_update` | Vayu skills + slash registry |
| **13** | **Multimodal inputs** | 3 incompatible encodings | Normalized `FilePartInput` (`image/*`, `pdf`, `audio/*`) | Capability-negotiated `ContentBlock` | Staging exists; normalize per adapter |
| **14** | **MCP forwarding** | Startup-only, different flags per CLI | Dynamic `POST /mcp`, OAuth, `mcp.tools.changed` SSE | `mcpServers` on `session/new` (+ v2 `mcp/*`) | Skip live proxy tunneling |
| **15** | **Subagent trees** | Child steps hidden or flat | First-class `session.parentID` tree | Flat `tool_call` (`kind: "task"`) | Vayu uses `swarm` (`herdr`/`tmux`) |
| **16** | **Crash / orphan cleanup** | `child.kill()` leaves background shells alive | PGID supervision + SQLite recovery | Client owns subprocess lifecycle | Built (`configure_process_group`, `kill_child_group`, `drain_stderr_bg` in `cli/agent_stream.rs`) |
| **17** | **Backpressure / truncation** | Huge tool output risks RAM/UI choke | ~2000-line / 50 KB cap, spools full output to disk | Unbounded NDJSON frames | Truncate inline tool titles/outputs in `AgentEvent` |
| **18** | **Sandboxing / trust** | CLIs inherit bridge UID/env | Per-agent tool rules + path traversal guards | Capability flags only | Built (`SafetyPolicy` + OpenCode single-auth bearer TCP) |

## Priority Order (80/20)
1. **Tier 1 (Core reliability & live UI):** Inbound permission routing (`ConfirmBroker` + `allow_once` / `allow_always` / `reject`), persistent `allow_always` glob rule store, structured choice/question prompt card, `killpg` process-group cleanup + async `stderr` drain, and full-permission swarm defaults.
2. **Tier 2 (Quality of life):** `codex` `turn/steer` mid-turn steering, live `plan`/`build`/`full` mode switching, tool output truncation, `claude` persistent `stream-json` adapter.
3. **Skip:** Client-delegated `fs/*`/`terminal/*`, nested ACP subagent trees (covered by `swarm`), live MCP tunneling.
