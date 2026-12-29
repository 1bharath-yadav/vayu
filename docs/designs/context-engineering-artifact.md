# Context Engineering Artifact & Shared Markdown Rendering

*   **Author:** 1bharath-yadav
*   **Status:** Implemented
*   **Date:** 2026-12-29

--------------------------------------------------------------------------------

## Overview

Vayu stores context across separate locations: CLI agent configs (`codex`, `claude`, `opencode`, `omp`, `agy`), persistent Dots including `firstmate` (`cli/dots.rs`), append-only Dot memory (`memory.jsonl` and `summary.md` in `cli/dot_memory.rs`), managed Skills (`skills.json` and `SKILL.md` in `cli/skills.rs`), session summaries and pinned notes (`cli/sessions.rs`), project instructions, and Live-only context (`live-agent-studio`). Previously, no single artifact showed the full effective prompt budget, and HTML artifacts displayed Markdown (`summary.md`, Live preview) inside raw `<pre>` tags.

This design adds the built-in `context-engineering` artifact on the existing tokenized loopback server (`127.0.0.1:7881`) plus a shared offline, HTML-escaping JavaScript Markdown renderer injected into every HTML artifact.

## Goals

*   Consolidate agents, `firstmate` and specialist Dots, memory, skills, session notes, project instructions, and Live context into one built-in artifact with per-layer estimated token counts (`ceil(chars / 4)`).
*   Prevent secret exposure via strict allowlist field projection and `vayu_core::scrub::scrub_memory_text()` redaction before returning JSON.
*   Provide one zero-dependency, offline-safe, XSS-safe Markdown renderer (`cli/assets/vayu_markdown.js`) shared across `context-engineering`, `memory-studio`, and `live-agent-studio`.
*   Add zero new Cargo dependencies and work identically on Linux, Windows, and Android/Termux.

## Non-Goals

*   Replacing existing storage formats (`profile.toml`, `memory.jsonl`, `skills.json`, `SKILL.md`, `config.toml`).
*   Exposing raw API keys, bearer tokens, or environment secrets.
*   Fetching external Markdown libraries or CDNs at runtime.
*   Replacing `memory-studio` or `live-agent-studio` edit endpoints (linked directly from `context-engineering`).

## Architecture (Option 1 — Author Selected)

*   `cli/context_snapshot.rs`: builds the redacted read-only snapshot served at `GET /api/context/snapshot?dot=<id>&session=<id>&agent=<id>`. Enforces `64 KiB` per-`SKILL.md` cap and `120` active memory cap.
*   `cli/assets/vayu_markdown.js`: embedded into `cli/artifact_http.rs` and injected inside `inject_bridge` into every `/a/<id>` response. Exposes `window.vayu.renderMarkdown(md)` and `window.vayu.bindMarkdownCopy(root)` with scoped `.vayu-md` CSS. Supports headings, fenced code blocks with copy buttons, unordered/ordered lists, blockquotes, horizontal rules, scrollable pipe tables, inline bold/italic/code, and scheme-filtered links (`http://`, `https://`, `mailto:`). Escapes HTML before applying Markdown rules.
*   `cli/assets/context_engineering.html`: 6-tab mobile-first UI (`Prompt & Budget`, `Agents`, `Dots & Firstmate`, `Memory`, `Skills`, `Session & Live`) with links to `memory-studio` and `live-agent-studio`.
*   `cli/assets/memory_studio.html`: renders `summary.md` via `window.vayu.renderMarkdown` with a `Raw`/`Formatted` toggle.
*   `cli/assets/live_agent_studio.html`: adds a `Formatted`/`Raw` toggle to the Live context preview using `window.vayu.renderMarkdown`.

## Alternatives Considered

### Alternative A: Native Rune UI view reusing `ui/chat_render.rs`

*   **Pros**: Single pure-Rust renderer, zero WebView overhead.
*   **Cons**: Leaves existing HTML artifacts (`memory-studio`, `live-agent-studio`) unformatted `<pre>` and requires full native rebuilds for UI tweaks.
*   **Reason for Rejection**: Rejected by author (chose Option 1: unified HTML artifact on `:7881` with shared injected JS Markdown renderer).

### Alternative B: Dual renderers (HTML artifact + expanded `ui/chat_render.rs`)

*   **Pros**: Upgrades both native Rune chat and HTML artifacts at once.
*   **Cons**: Broader change surface and ongoing drift risk between two separate Markdown parsers.
*   **Reason for Rejection**: Rejected by author in favor of keeping the change scoped to the shared `:7881` HTML artifact renderer (upgrading `ui/chat_render.rs` remains a future improvement).

## Detailed Implementation

*   [Create] `cli/assets/vayu_markdown.js` — offline XSS-safe Markdown renderer + scoped `.vayu-md` styles.
*   [Create] `cli/context_snapshot.rs` — redacted snapshot builder + unit tests (`redacts_secrets_and_never_exposes_auth_token_or_keys`, `clip_utf8_respects_char_boundaries_and_scrubs_secrets`).
*   [Create] `cli/assets/context_engineering.html` — 6-tab mobile-safe artifact UI.
*   [Modify] `cli/main.rs` — register `mod context_snapshot;`.
*   [Modify] `cli/artifact_builtins.rs` — register `context-engineering` manifest and HTML asset.
*   [Modify] `cli/artifact_http.rs` — inject `vayu_markdown.js` in `inject_bridge`, serve `GET /api/context/snapshot`, and assert `renderMarkdown` in unit tests.
*   [Modify] `cli/assets/memory_studio.html` — upgrade `summary.md` preview to `.vayu-md` with Raw/Formatted toggle.
*   [Modify] `cli/assets/live_agent_studio.html` — add Formatted/Raw Markdown preview toggle.

## Open Follow-Up

*   `agy-gemini-app_mcp` returned `[MCP_AUTH_REQUIRED]` during drafting; once signed in, optionally run a Gemini Neon review on `docs/designs/context-engineering-artifact.md`.
*   Future improvement: expand `ui/chat_render.rs` with tables, inline styling, and clickable links to match `vayu_markdown.js`.

--------------------------------------------------------------------------------

*Drafted with EGM*
