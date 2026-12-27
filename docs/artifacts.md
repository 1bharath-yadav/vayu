# Building Vayu Artifacts

Vayu Artifacts wrap real local CLI stacks (Termux / Linux / Windows) inside a shareable bundle:
- **Required:** `artifact.json` (manifest, Concepts, Presets, parameterized `argv[]` actions, verified install scripts, optional `share_accept`).
- **Optional:** `ui.html` (+ optional multi-asset `.js`/`.css`/`.svg`/`.png`/`.wasm`/`.json` files) served identically to Android System WebView **and** Chrome via the daemon's tokenized loopback HTTP+SSE server (`127.0.0.1:7881`).

Built-in store path: `~/.local/state/vayu/artifacts/<id>/`  
Saved custom presets: `~/.local/state/vayu/artifacts/presets/<id>.json`  
Persisted job history: `~/.local/state/vayu/artifacts/jobs.json` (last 20 jobs)  
Shared file inbox (Android ↔ Termux): `/storage/emulated/0/Download/Vayu/shared/`

---

## 1. Bundle Limits & Security Rules

- `artifact.json` max size: **128 KB**; `ui.html` & each asset max **512 KB** (served max 2 MB).
- **Actions run via parameterized `argv[]` ONLY** — never `/bin/sh -c`.
- **Every binary an action runs must appear in `requires.bins`.**
- **All install scripts live inside the artifact itself** (`requires.install_cmd`, `requires.install_cmds`). Clicking **Install** in **Deps** executes only the declared script inside the daemon (`install_artifact_dep`).
- `file` / `folder` / `project` fields and `output_dir` reject `..` path traversal.
- `package` / `service` fields accept only `[A-Za-z0-9-_+.]`.
- `extra_flags` fields use `split_args_safe()` (quote-aware argv tokenizer, zero shell expansion).
- Multi-asset serving (`GET /a/<id>/<asset>`) enforces canonical directory containment + MIME allowlist (`html`, `js`, `mjs`, `css`, `json`, `svg`, `png`, `jpg`, `webp`, `gif`, `wasm`, `woff2`) + `X-Content-Type-Options: nosniff`.
- Import sheet surfaces an explicit trust reminder before installing third-party bundles.

---

## 2. Manifest Schema (`artifact.json`)

```json
{
  "id": "my-tool",
  "name": "My Tool",
  "description": "Concise one-line description.",
  "category": "Media",
  "platforms": ["linux", "windows", "android"],
  "share_accept": ["video/*", "audio/*"],
  "requires": {
    "bins": ["ffmpeg"],
    "versions": { "ffmpeg": "9.1" },
    "install_hint": "Install ffmpeg via Termux pkg.",
    "install_cmd": "pkg install -y ffmpeg",
    "install_cmds": { "ffmpeg": "pkg install -y ffmpeg" }
  },
  "scopes": { "projects": false, "roots": ["media:pick", "downloads"], "network": "none" },
  "fields": [
    { "id": "input", "label": "Input file", "kind": "file", "group": "core", "required": true },
    { "id": "crf", "label": "Quality CRF", "kind": "number", "flag": "-crf", "group": "core", "min": 0, "max": 51 },
    { "id": "an", "label": "Mute (-an)", "kind": "toggle", "flag": "-an", "group": "advanced" },
    { "id": "extra_flags", "label": "Extra flags", "kind": "extra_flags", "group": "advanced" }
  ],
  "actions": [
    {
      "id": "encode-mp4",
      "label": "Render MP4",
      "bin": "ffmpeg",
      "args": ["-y", "-i", "{input}", "{flags}", "-progress", "pipe:1", "{output}"],
      "progress": "ffmpeg",
      "output_ext": "mp4"
    }
  ],
  "concepts": [
    {
      "id": "transcode",
      "label": "Transcode & Compress",
      "description": "Codecs, CRF, presets, bitrate caps",
      "actions": ["encode-mp4"],
      "fields": ["input", "crf", "an", "extra_flags"],
      "presets": [
        { "id": "web-mp4", "label": "Web MP4", "description": "Balanced H.264", "action": "encode-mp4", "values": { "crf": "23" } }
      ]
    }
  ],
  "has_html": false
}
```

- **Dynamic `share_accept`**: any installed artifact (built-in or custom) declaring MIME globs (e.g. `video/*`, `audio/*`, `text/plain`) appears dynamically in the Android Share chooser (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`).
- **Supported `fields[].kind`**: `file`, `folder`, `project`, `text`, `number`, `select`, `toggle`, `extra_flags`.
- **Supported `actions[].progress`**: `lines` (240 chars/line), `ffmpeg`, `yt-dlp`, `json` (**untruncated stdout up to 256 KB**; `stderr` is cleanly separated into `stderr_logs[]`!).
- **Batch rename tokens**: `{name}`, `{stem}`, `{preset}`, `{index}` (`001`..), `{ext}`.

---

## 3. Backend APIs

### A. Daemon TCP / Unix RPC (`cli/daemon.rs`, allowlisted in `platform/android.rs`)
- `list_artifacts`, `get_artifact` (includes `http_url`, `saved_presets`, `bin_versions`), `install_artifact` (accepts optional `assets` map), `delete_artifact`
- `preview_artifact_job`, `run_artifact_job` (supports `inputs[]`, `output_dir`, `rename_template`, `preset_id`, `concept_id`)
- `install_artifact_dep` (strictly runs artifact's own declared script)
- `save_artifact_preset`, `delete_artifact_preset`
- `artifact_storage`, `clean_artifact_storage`
- `list_jobs` (persists to `jobs.json`), `get_job`, `cancel_job`

### B. Loopback HTTP + SSE Server (`cli/artifact_http.rs`, `127.0.0.1:7881`)
- Random **128-bit hex token** per daemon boot (`?t=<token>` or `X-Vayu-Token`, constant-time check).
- Strict loopback `Origin` guard + 64 KB body cap + CSP (`wasm-unsafe-eval` enabled for WASM tools).

| Route | Purpose |
|---|---|
| `GET /a/<id>?t=<token>` | Serves `ui.html` with CSP + `window.vayu` bridge |
| `GET /a/<id>/<asset>?t=<token>` | Serves validated multi-asset static file |
| `GET /api/list?t=<token>` | Lists artifacts |
| `GET /api/artifact/<id>?t=<token>` | Manifest, deps, versions, saved presets, `http_url` |
| `POST /api/invoke?t=<token>` | Single or **batch** (`inputs[]`, `output_dir`, `rename_template`, `preview`) |
| `GET /api/job/<id>?t=<token>` | Job snapshot (`logs[]`, `stderr_logs[]`, `outputs[]`) |
| `GET /api/job/<id>/events?t=<token>` | **SSE live stream** (`text/event-stream`, 150 ms diff push + keepalive) |
| `POST /api/cancel/<id>?t=<token>` | Cancel running job |
| `POST /api/presets/save?t=<token>` | Save custom preset |
| `POST /api/presets/delete?t=<token>` | Delete custom preset |
| `POST /api/install-dep?t=<token>` | Run artifact's declared install script |
| `GET /api/storage?t=<token>` | Temp jobs + `Download/Vayu/shared/` byte totals |
| `POST /api/storage/clean?t=<token>` | Free temp jobs (and optionally shared inbox) |

### C. `window.vayu` JS Bridge (WebView + Chrome)
```js
await window.vayu.artifact()
await window.vayu.invoke(actionId, params, { concept_id, inputs, output_dir, rename_template, preset_id })
await window.vayu.preview(actionId, params, opts)
await window.vayu.job(jobId)
const es = window.vayu.streamJob(jobId, ({ job }) => { ... }) // SSE live updates
await window.vayu.cancel(jobId)
await window.vayu.installDep(binOrNull)
await window.vayu.savePreset(conceptId, label, action, values, description)
await window.vayu.deletePreset(conceptId, presetId)
await window.vayu.storage()
await window.vayu.cleanStorage(includeShared)
// Native Android host bridge (no-op / fallback in Chrome):
const paths = await window.vayu.pickFile('video/*', true)
window.vayu.openFile(path)
window.vayu.shareFile([path1, path2])
```

---

## 4. Built-in Artifacts
- **`termux-home`** (HTML + Native): real `uname -r` kernel, RAM/storage meters, IPs, local ports, AI/CLI stack, explicit vs all packages filter, `runit` services (`sv`), SSE live logs, **Backup & Restore** (`light`/`home`/`full` → `Download/Vayu/backups/`, Wiki copy-only restore cmd, share/delete), and **Artifact Storage cleanup** card.
- **`ffmpeg-studio`** (6 concepts × 4 presets, `share_accept: video/*, audio/*`)
- **`audio-cleaner`** (2 concepts, GTCRN `sherpa-onnx` + FFmpeg, `share_accept: audio/*`)
- **`yt-dlp-grab`** (2 concepts, `bv*+ba/b` default, `download-audio` M4A extract, `list-formats` live video/audio stream picker with auto JS runtime detection, `share_accept: text/plain`)
- **`pocket-projects`** (2 concepts: git inspect + cargo check/test)
- **Inference Artifacts** (category `Inference` — Settings → Voice & Audio simply points to these; every artifact includes an **`import-model`** concept listing its exact supported formats):
  - **`sherpa-onnx-studio`** (6 concepts: `parakeet-stt`, `whisper-stt`, `kokoro-tts` with all **54** real v1.0 voices, `piper-tts`, `silero-vad`, **`import-model`** for `.tar.bz2`/`.tar.gz`/`.tar.xz`/`.onnx`/model dir)
  - **`ollama-studio`** (4 concepts: `stt`, `tts` with live `/api/show` voices e.g. all **39** `lfm3-omni:latest` voices; `gemma4:e2b` is STT-only, `inspect`, **`import-model`** for `.gguf`/`safetensors` dir/`Modelfile`)
  - **`whisper-cpp-studio`** (2 concepts: `transcribe` on `flac`/`mp3`/`ogg`/`wav`, **`import-model`** for GGML `.bin`)

---

## 5. Desktop (Linux / Windows) WebView Research Only *(Not Implemented)*
Per Gemini Neon (`udm=50`) comparison for future desktop parity:

| Dimension | `wry` (Embedded OS WebView) | System Chrome (`--app=` / Tab) |
|---|---|---|
| Native bridge (`pickFile`/`openFile`) | First-class (`with_ipc_handler` + `rfd` + `open`) matching Android `VayuHost` 1:1 | Relies on `<input type="file">` (hides real paths) |
| Lifecycle | Closing window cleanly stops runtime | Hard to detect single-tab close |
| Linux (Wayland/Hyprland/Intel iGPU) | Uses `webkit2gtk` (may need `WEBKIT_DISABLE_DMABUF_RENDERER=1` on Intel iGPU) | Rock-solid Wayland/WebGPU/WASM |
| Binary size | +2–4 MB dynamic link | 0 MB added |

**Recommended path when tackling desktop:** Keep the same `127.0.0.1:7881` server + add a thin `wry` shell (with Chrome fallback flag) forwarding `window.ipc.postMessage` to `rfd` / `open`.

---

## 6. Remaining Deliberate Gaps
- **Desktop (Linux/Windows) WebView / Rune Runner UI**: researched only (above).
- **Cryptographic artifact signing**: import UI shows a trust warning; full signature verification is deferred.
- **OS-level filesystem sandboxing of `scopes.roots`**: `..` traversal is blocked everywhere, but `JobStore` runs with the daemon user's permissions.
- **Long-lived `service: true` daemon jobs**: `jobs.json` persists the last 20 job snapshots across restarts, marking any interrupted `running` job as `failed`.
- **Windows dep install (`sh -c`)**: returns `unsupported` on stock Windows without POSIX `sh`.
- **ZIP archive direct upload**: multi-asset install works via `assets` JSON map over RPC/HTTP; binary `.zip` unpacking is deferred to avoid pulling the `zip` crate into Termux release builds.
