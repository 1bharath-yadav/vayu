# Artifacts: full reference

An artifact is a folder that puts a reusable GUI (form, presets, live progress, batch runner, and optional custom `ui.html`) on top of any command-line tool — replacing separate single-purpose apps with one folder inside Vayu. In the app, **Create** drafts a manifest in Chat, **Import** installs a pasted bundle, **Preview** shows the exact `argv[]` command, **Run** executes it directly, and **Automate** sends the configured action + parameters to Chat for chaining or scheduling. See the [guide](../site/src/content/docs/guides/artifacts.mdx) for a quick overview.

## Files

| File | Required | Limit |
| --- | --- | --- |
| `artifact.json` | Yes | 128 KB |
| `ui.html` | No | 512 KB |
| Other assets (`js`, `css`, `svg`, `png`, `jpg`, `webp`, `gif`, `wasm`, `json`, `woff2`) | No | 512 KB each, 2 MB served |

| Location | Contents |
| --- | --- |
| `~/.local/state/vayu/artifacts/<id>/` | Installed artifacts |
| `~/.local/state/vayu/artifacts/presets/<id>.json` | Presets you saved |
| `~/.local/state/vayu/artifacts/jobs.json` | The last 20 jobs |
| `/storage/emulated/0/Download/Vayu/shared/` | Files shared into Vayu on Android |

## Safety rules

- Actions run a program with a list of arguments, never through a shell.
- Every program an action runs must be listed in `requires.bins`.
- Install commands are part of the manifest (`requires.install_cmd` or `install_cmds`), and only those run when you press **Install**.
- `file`, `folder`, `project` and `output_dir` values containing `..` are refused.
- `package` and `service` values may only contain letters, digits, `-`, `_`, `+` and `.`.
- `extra_flags` is split into separate arguments with quote handling and no shell expansion.
- Served files must stay inside the artifact folder and have an allowed type.

There is no signature check and no sandbox: a job runs with your user's rights. Only install artifacts you trust.

## Manifest

```json
{
  "id": "my-tool",
  "name": "My Tool",
  "description": "One line about what it does.",
  "category": "Media",
  "platforms": ["linux", "windows", "android"],
  "share_accept": ["video/*", "audio/*"],
  "requires": {
    "bins": ["ffmpeg"],
    "versions": { "ffmpeg": "9.1" },
    "install_hint": "Install ffmpeg with your package manager.",
    "install_cmd": "pkg install -y ffmpeg",
    "install_cmds": { "ffmpeg": "pkg install -y ffmpeg" }
  },
  "scopes": { "projects": false, "roots": ["media:pick", "downloads"], "network": "none" },
  "fields": [
    { "id": "input", "label": "Input file", "kind": "file", "group": "core", "required": true },
    { "id": "crf", "label": "Quality", "kind": "number", "flag": "-crf", "group": "core", "min": 0, "max": 51 },
    { "id": "an", "label": "Remove sound", "kind": "toggle", "flag": "-an", "group": "advanced" },
    { "id": "extra_flags", "label": "Extra options", "kind": "extra_flags", "group": "advanced" }
  ],
  "actions": [
    {
      "id": "encode-mp4",
      "label": "Make MP4",
      "bin": "ffmpeg",
      "args": ["-y", "-i", "{input}", "{flags}", "-progress", "pipe:1", "{output}"],
      "progress": "ffmpeg",
      "output_ext": "mp4"
    }
  ],
  "concepts": [
    {
      "id": "transcode",
      "label": "Convert and compress",
      "description": "Format, quality and size",
      "actions": ["encode-mp4"],
      "fields": ["input", "crf", "an", "extra_flags"],
      "presets": [
        { "id": "web-mp4", "label": "Web MP4", "description": "Good balance", "action": "encode-mp4", "values": { "crf": "23" } }
      ]
    }
  ],
  "has_html": false
}
```

A **concept** is a task, with its own fields and actions. A **preset** fills the fields for you.

| Item | Values |
| --- | --- |
| `fields[].kind` | `file`, `folder`, `project`, `text`, `number`, `select`, `toggle`, `extra_flags` |
| `actions[].progress` | `lines` (240 characters per line), `ffmpeg`, `yt-dlp`, `json` (up to 256 KB of output; errors kept separately in `stderr_logs`) |
| Batch names | `{name}`, `{stem}`, `{preset}`, `{index}` (001, 002...), `{ext}` |
| `share_accept` | File types for which Android offers the artifact in its share menu |

## Service methods

Over the background service: `list_artifacts`, `get_artifact`, `install_artifact`, `delete_artifact`, `preview_artifact_job`, `run_artifact_job`, `install_artifact_dep`, `save_artifact_preset`, `delete_artifact_preset`, `artifact_storage`, `clean_artifact_storage`, `list_jobs`, `get_job`, `cancel_job`.

## Web server for `ui.html`

Listens on `127.0.0.1:7881` only. A new random token is made each time the service starts, sent as `?t=<token>` or the `X-Vayu-Token` header. Requests from other origins are refused, bodies are limited to 64 KB, and pages have a content security policy that allows WebAssembly.

| Route | Purpose |
| --- | --- |
| `GET /a/<id>` | The artifact's page |
| `GET /a/<id>/<asset>` | One of its files |
| `GET /api/list` | All artifacts |
| `GET /api/artifact/<id>` | Manifest, needed tools, versions, presets |
| `POST /api/invoke` | Run one job or a batch |
| `GET /api/job/<id>` | Job status and output |
| `GET /api/job/<id>/events` | Live updates (server-sent events) |
| `POST /api/cancel/<id>` | Stop a job |
| `POST /api/presets/save`, `/api/presets/delete` | Manage presets |
| `POST /api/install-dep` | Run the artifact's install command |
| `GET /api/storage`, `POST /api/storage/clean` | Disk use and cleanup |

## JavaScript available to `ui.html`

```js
await window.vayu.artifact()
await window.vayu.invoke(actionId, params, { concept_id, inputs, output_dir, rename_template, preset_id })
await window.vayu.preview(actionId, params, options)
await window.vayu.job(jobId)
const events = window.vayu.streamJob(jobId, ({ job }) => { /* update the page */ })
await window.vayu.cancel(jobId)
await window.vayu.installDep(programOrNull)
await window.vayu.savePreset(conceptId, label, action, values, description)
await window.vayu.deletePreset(conceptId, presetId)
await window.vayu.storage()
await window.vayu.cleanStorage(includeShared)

// Android only; do nothing in a desktop browser
const paths = await window.vayu.pickFile('video/*', true)
window.vayu.openFile(path)
window.vayu.shareFile([path1, path2])
```

## Artifacts by type

### Device Sync & Sharing
- **`lan-sync`** *(Discover, `artifacts/lan-sync/`)* — replaces standalone apps like KDE Connect and LocalSend with clipboard sync, file transfers, device ring, notifications, and remote media controls over Wi-Fi or hotspot (`TCP/UDP 47777`, 6-digit PIN pairing, `share_accept: ["*/*"]`).

### Media & Downloads
- **`ffmpeg-studio`** — 6 tasks with 4 presets each; accepts shared video and audio.
- **`audio-cleaner`** — noise removal with `sherpa-onnx` and FFmpeg.
- **`yt-dlp-grab`** — download video or M4A audio with a format picker; accepts shared links.

### Speech & Local AI Setup
- **`sherpa-onnx-studio`** — speech to text, text to speech (54 Kokoro voices, Piper), voice detection, and model import.
- **`ollama-studio`** — Ollama speech input and output, model inspection, and import.
- **`whisper-cpp-studio`** — transcribe `flac`, `mp3`, `ogg`, and `wav`; import models.

### Agent Memory & Context
- **`context-engineering`** — edit, toggle, and manage live context packs.
- **`memory-studio`** — browse, search, pin, add, forget, and rebuild persistent Dot memory.
- **`live-agent-studio`** — configure live voice agent profiles and prompts.

### Dev & System Control
- **`termux-home`** — kernel, memory, storage, addresses, ports, services, package list, backup/restore, and cleanup.
- **`pocket-projects`** — Git status/history, `cargo check`, and `cargo test`.

## Not built yet

- A built-in web view on desktop. The likely design is the same local server inside a small `wry` window, with Chrome as a fallback.
- Signature checks for imported artifacts.
- Restricting which folders a job may touch.
- Long-running service jobs: after a restart, a job that was running is marked failed.
- Uploading an artifact as a `.zip`.
- One-click tool installs on stock Windows.
