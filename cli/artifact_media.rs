//! Media & project built-in artifact manifests (split from `artifact_builtins.rs`).

use crate::artifact_builtins::{concept, field, num_field, preset, select_field};
use std::collections::BTreeMap;
use crate::artifacts::{ArtifactAction, ArtifactField, ArtifactManifest, ArtifactRequires, ArtifactScopes};

pub(crate) fn audio_cleaner() -> ArtifactManifest {
    let sherpa_install = "pkg install -y curl tar bzip2 && mkdir -p \"$HOME/.local/opt/sherpa-onnx\" \"$HOME/.local/bin\" \"$HOME/.local/share/vayu/models\" && ([ -x \"$HOME/.local/opt/sherpa-onnx/bin/sherpa-onnx-offline-denoiser\" ] || (curl -fsSL -o \"${TMPDIR:-$PREFIX/tmp}/sherpa.tar.bz2\" https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.8/sherpa-onnx-v1.13.8-android-aarch64-termux-shared.tar.bz2 && tar -xjf \"${TMPDIR:-$PREFIX/tmp}/sherpa.tar.bz2\" -C \"$HOME/.local/opt/sherpa-onnx\" --strip-components=1 && rm -f \"${TMPDIR:-$PREFIX/tmp}/sherpa.tar.bz2\")) && for b in sherpa-onnx-offline sherpa-onnx-offline-tts sherpa-onnx-vad sherpa-onnx-version sherpa-onnx-offline-denoiser; do printf '#!/bin/sh\\nLD_LIBRARY_PATH=\"$HOME/.local/opt/sherpa-onnx/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}\" exec \"$HOME/.local/opt/sherpa-onnx/bin/%s\" \"$@\"\\n' \"$b\" > \"$HOME/.local/bin/$b\" && chmod +x \"$HOME/.local/bin/$b\"; done && ([ -f \"$HOME/.local/share/vayu/models/gtcrn_simple.onnx\" ] || curl -fsSL -o \"$HOME/.local/share/vayu/models/gtcrn_simple.onnx\" https://github.com/k2-fsa/sherpa-onnx/releases/download/speech-enhancement-models/gtcrn_simple.onnx)";
    ArtifactManifest {
        id: "audio-cleaner".into(),
        name: "Voice & Podcast Cleaner".into(),
        description: "Denoise voice recordings with sherpa-onnx GTCRN (16 kHz, 536 KB model) or ffmpeg fallback.".into(),
        version: "1.2.0".into(),
        category: "Audio".into(),
        source: "builtin".into(),
        origin: "vayu-core".into(),
        platforms: vec!["linux".into(), "windows".into(), "android".into()],
        requires: ArtifactRequires {
            bins: vec!["sherpa-onnx-offline-denoiser".into(), "ffmpeg".into()],
            versions: BTreeMap::from([("sherpa-onnx-offline-denoiser".into(), "1.13.8".into())]),
            install_hint: "Uses prebuilt sherpa-onnx v1.13.8 + 536 KB gtcrn_simple.onnx (auto-resamples WAV to 16 kHz). ffmpeg handles any format.".into(),
            install_cmd: format!("pkg install -y ffmpeg && {sherpa_install}"),
            install_cmds: BTreeMap::from([
                ("sherpa-onnx-offline-denoiser".into(), sherpa_install.into()),
                ("ffmpeg".into(), "pkg install -y ffmpeg".into()),
            ]),
        },
        scopes: ArtifactScopes {
            projects: false,
            roots: vec!["media:pick".into(), "downloads".into()],
            network: "none".into(),
        },
        fields: vec![
            ArtifactField {
                id: "input".into(),
                label: "Audio file".into(),
                kind: "file".into(),
                group: "core".into(),
                accept: "audio/*".into(),
                hint: "/sdcard/Download/voice.wav (WAV for GTCRN; any format for FFmpeg)".into(),
                required: true,
                ..Default::default()
            },
            ArtifactField {
                id: "model".into(),
                label: "GTCRN ONNX model".into(),
                kind: "file".into(),
                group: "advanced".into(),
                default: "~/.local/share/vayu/models/gtcrn_simple.onnx".into(),
                accept: ".onnx".into(),
                hint: "~/.local/share/vayu/models/gtcrn_simple.onnx".into(),
                ..Default::default()
            },
            num_field("threads", "Threads", "", "advanced", "1", 1.0, 8.0),
            field("af", "FFmpeg filter (-af)", "text", "-af", "core", "highpass=f=85,lowpass=f=12000,afftdn=nf=-25,loudnorm=I=-16", "highpass=f=85,afftdn=nf=-25"),
            field("output", "Output path", "text", "", "core", "", "Auto-generated in temp staging if blank"),
        ],
        actions: vec![
            ArtifactAction {
                id: "gtcrn".into(),
                label: "GTCRN (sherpa-onnx)".into(),
                bin: "sherpa-onnx-offline-denoiser".into(),
                args: vec![
                    "--speech-denoiser-gtcrn-model={model}".into(),
                    "--num-threads={threads}".into(),
                    "--input-wav={input}".into(),
                    "--output-wav={output}".into(),
                ],
                progress: "lines".into(),
                output_ext: "wav".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "ffmpeg-voice".into(),
                label: "FFmpeg Fast Clean".into(),
                bin: "ffmpeg".into(),
                args: vec![
                    "-y".into(), "-i".into(), "{input}".into(),
                    "-af".into(), "{af}".into(),
                    "-progress".into(), "pipe:1".into(),
                    "{output}".into(),
                ],
                progress: "ffmpeg".into(),
                output_ext: "m4a".into(),
                ..Default::default()
            },
        ],
        share_accept: vec!["audio/*".into()],
        concepts: vec![
            concept(
                "gtcrn",
                "GTCRN Neural Denoise",
                "Ultra-fast 16 kHz ONNX speech enhancement (~0.12 RTF)",
                &["gtcrn"],
                &["input", "output", "model", "threads"],
                vec![
                    preset("voice-1t", "Standard (1 thread)", "Low-battery mobile voice cleanup", "gtcrn", &[("threads", "1")]),
                    preset("voice-2t", "Fast (2 threads)", "Longer recordings & podcasts", "gtcrn", &[("threads", "2")]),
                ],
            ),
            concept(
                "ffmpeg-clean",
                "FFmpeg Broadcast Clean",
                "Any input format: afftdn noise reduction + loudness",
                &["ffmpeg-voice"],
                &["input", "output", "af"],
                vec![
                    preset("podcast-16", "Podcast (-16 LUFS)", "Standard clean + loudnorm", "ffmpeg-voice", &[("af", "highpass=f=85,lowpass=f=12000,afftdn=nf=-25,loudnorm=I=-16")]),
                    preset("heavy-nf", "Heavy Noise Floor", "Stronger fan/traffic suppression", "ffmpeg-voice", &[("af", "highpass=f=100,afftdn=nf=-20,loudnorm=I=-16")]),
                ],
            ),
        ],
        has_html: false,
    }
}

const YTDLP_FORMATS_SCRIPT: &str = r#"import json, shutil, subprocess, sys
url = sys.argv[1].strip() if len(sys.argv) > 1 else ""
if not url:
    sys.exit("missing url")
rts = [r for r in ("deno", "node", "bun", "qjs") if shutil.which(r)]
cmd = ["yt-dlp", "-J", "--no-playlist", "--no-warnings"]
for r in rts:
    cmd += ["--js-runtimes", r]
cmd.append(url)
proc = subprocess.run(cmd, capture_output=True, text=True)
if proc.returncode != 0:
    sys.exit((proc.stderr or proc.stdout or "yt-dlp failed").strip()[-320:])
d = json.loads(proc.stdout)
def codec_tag(c):
    s = (c or "").lower()
    if s.startswith("avc1") or s == "h264": return "h264"
    if s.startswith("vp09") or s.startswith("vp9"): return "vp9"
    if s.startswith("av01"): return "av1"
    if s.startswith("mp4a"): return "aac"
    if "opus" in s: return "opus"
    return s.split(".")[0] if s and s != "none" else ""
def fmt_mb(b):
    return f"{b / (1024 * 1024):.1f} MB" if b and b > 0 else ""
vmap, amap = {}, {}
for f in (d.get("formats") or []):
    fid = str(f.get("format_id") or "")
    ext = str(f.get("ext") or "")
    if not fid or ext in ("mhtml", ""): continue
    vc, ac = f.get("vcodec") or "none", f.get("acodec") or "none"
    if vc == "none" and ac == "none": continue
    sz = int(f.get("filesize") or f.get("filesize_approx") or 0)
    if vc != "none":
        h = int(f.get("height") or 0)
        if h <= 0: continue
        ct = codec_tag(vc)
        has_a = ac != "none"
        key = (h, ext, ct)
        score = (1 if has_a else 0, sz, float(f.get("tbr") or 0))
        if key not in vmap or score > vmap[key][0]:
            sel = fid if has_a else f"{fid}+ba/b"
            parts = [f"{h}p", ext]
            if ct: parts.append(ct)
            if fmt_mb(sz): parts.append(fmt_mb(sz))
            vmap[key] = (score, {"id": fid, "selector": sel, "label": " · ".join(parts), "height": h, "ext": ext, "bytes": sz, "muxed": has_a})
    elif not fid.endswith("-drc"):
        abr = int(round(f.get("abr") or f.get("tbr") or 0))
        ct = codec_tag(ac)
        key = (ext, max(1, abr // 16))
        score = (abr, sz)
        if key not in amap or score > amap[key][0]:
            parts = [ext]
            if abr > 0: parts.append(f"{abr}k")
            if ct and ct != ext: parts.append(ct)
            if fmt_mb(sz): parts.append(fmt_mb(sz))
            amap[key] = (score, {"id": fid, "selector": fid, "label": " · ".join(parts), "abr": abr, "ext": ext, "bytes": sz})
vids = [v[1] for v in sorted(vmap.values(), key=lambda x: (-x[1]["height"], 0 if x[1]["ext"] == "mp4" else 1, -x[1]["bytes"]))]
auds = [a[1] for a in sorted(amap.values(), key=lambda x: (-x[1]["abr"], -x[1]["bytes"]))]
print(json.dumps({
    "title": str(d.get("title") or "")[:90],
    "duration": int(d.get("duration") or 0),
    "js_runtime": rts[0] if rts else "",
    "video": vids[:20],
    "audio": auds[:12],
}))"#;

pub(crate) fn yt_dlp_grab() -> ArtifactManifest {
    ArtifactManifest {
        id: "yt-dlp-grab".into(),
        name: "Media Grabber (yt-dlp)".into(),
        description: "Download video or audio streams offline via yt-dlp + ffmpeg with live progress.".into(),
        version: "1.2.0".into(),
        category: "Media".into(),
        source: "builtin".into(),
        origin: "vayu-core".into(),
        platforms: vec!["linux".into(), "windows".into(), "android".into()],
        requires: ArtifactRequires {
            bins: vec!["yt-dlp".into(), "ffmpeg".into(), "python3".into()],
            install_hint: "Install yt-dlp (via uv), ffmpeg, and python3 in Termux.".into(),
            install_cmd: "pkg install -y ffmpeg uv && uv tool install --upgrade yt-dlp || (pkg install -y ffmpeg python && pip install -U yt-dlp)".into(),
            install_cmds: BTreeMap::from([
                ("yt-dlp".into(), "pkg install -y uv && uv tool install --upgrade yt-dlp || (pkg install -y python && pip install -U yt-dlp)".into()),
                ("ffmpeg".into(), "pkg install -y ffmpeg".into()),
                ("python3".into(), "pkg install -y python".into()),
            ]),
            ..Default::default()
        },
        scopes: ArtifactScopes {
            projects: false,
            roots: vec!["downloads".into()],
            network: "any".into(),
        },
        fields: vec![
            ArtifactField {
                id: "url".into(),
                label: "Media URL".into(),
                kind: "text".into(),
                group: "core".into(),
                hint: "https://...".into(),
                required: true,
                ..Default::default()
            },
            field("format", "Format (-f)", "text", "-f", "core", "bv*+ba/b", "bv*+ba/b or format id (e.g. 137+ba/b or 251)"),
            field("write_subs", "Write English subs", "toggle", "--write-subs", "advanced", "", ""),
            select_field("js_runtime", "JS runtime", "--js-runtimes", "advanced", "", &["node", "bun", "deno", "quickjs"]),
            field("output", "Output template", "text", "", "advanced", "", "Auto-generated in temp staging if blank"),
            field("extra_flags", "Extra yt-dlp flags", "extra_flags", "", "advanced", "", "--sub-langs en --embed-thumbnail"),
        ],
        actions: vec![
            ArtifactAction {
                id: "download".into(),
                label: "Download Video".into(),
                bin: "yt-dlp".into(),
                args: vec![
                    "--newline".into(),
                    "--merge-output-format".into(), "mp4".into(),
                    "{flags}".into(),
                    "-o".into(), "{output}".into(),
                    "{url}".into(),
                ],
                progress: "yt-dlp".into(),
                output_ext: "mp4".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "download-audio".into(),
                label: "Download Audio".into(),
                bin: "yt-dlp".into(),
                args: vec![
                    "--newline".into(),
                    "-x".into(),
                    "--audio-format".into(), "m4a".into(),
                    "{flags}".into(),
                    "-o".into(), "{output}".into(),
                    "{url}".into(),
                ],
                progress: "yt-dlp".into(),
                output_ext: "m4a".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "list-formats".into(),
                label: "List Formats".into(),
                bin: "python3".into(),
                args: vec!["-c".into(), YTDLP_FORMATS_SCRIPT.into(), "{url}".into()],
                progress: "json".into(),
                ..Default::default()
            },
        ],
        share_accept: vec!["text/plain".into()],
        concepts: vec![
            concept(
                "video",
                "Video Download",
                "Fetch real video/audio formats or use quick presets",
                &["download"],
                &["url", "format", "write_subs", "js_runtime", "output", "extra_flags"],
                vec![
                    preset("best", "Best Available", "Best video + audio merged to MP4", "download", &[("format", "bv*+ba/b")]),
                    preset("cap-1080", "Cap 1080p", "Best video <=1080p + audio", "download", &[("format", "bv*[height<=1080]+ba/b[height<=1080]/b")]),
                    preset("cap-720", "Cap 720p", "Data-saving mobile download", "download", &[("format", "bv*[height<=720]+ba/b[height<=720]/b")]),
                ],
            ),
            concept(
                "audio-subs",
                "Audio & Subtitles",
                "Audio-only M4A extract or video with subtitles",
                &["download-audio", "download"],
                &["url", "format", "write_subs", "js_runtime", "output", "extra_flags"],
                vec![
                    preset("audio-only", "Best Audio Only", "Extracts playable M4A audio", "download-audio", &[("format", "ba/b")]),
                    preset("with-subs", "Video + Subtitles", "Saves .vtt subtitles alongside MP4", "download", &[("format", "bv*+ba/b"), ("write_subs", "true")]),
                ],
            ),
        ],
        has_html: false,
    }
}

pub(crate) fn pocket_projects() -> ArtifactManifest {
    ArtifactManifest {
        id: "pocket-projects".into(),
        name: "Pocket Project Runner".into(),
        description: "Run git status, Cargo/Node/Python tests, and build tasks inside any project folder.".into(),
        version: "1.1.0".into(),
        category: "DevStack".into(),
        source: "builtin".into(),
        origin: "vayu-core".into(),
        platforms: vec!["linux".into(), "windows".into(), "android".into()],
        requires: ArtifactRequires {
            bins: vec!["git".into(), "cargo".into()],
            install_hint: "Install git / rust in Termux.".into(),
            install_cmd: "pkg install -y git rust".into(),
            install_cmds: BTreeMap::from([
                ("git".into(), "pkg install -y git".into()),
                ("cargo".into(), "pkg install -y rust".into()),
            ]),
            ..Default::default()
        },
        scopes: ArtifactScopes {
            projects: true,
            roots: vec!["~/projects".into(), "~/vayu".into()],
            network: "none".into(),
        },
        fields: vec![ArtifactField {
            id: "cwd".into(),
            label: "Project folder".into(),
            kind: "project".into(),
            group: "core".into(),
            hint: "~/projects/my-app".into(),
            required: true,
            ..Default::default()
        }],
        actions: vec![
            ArtifactAction {
                id: "git-status".into(),
                label: "Git Status".into(),
                bin: "git".into(),
                args: vec!["-C".into(), "{cwd}".into(), "status".into(), "-sb".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "git-log".into(),
                label: "Recent Commits".into(),
                bin: "git".into(),
                args: vec!["-C".into(), "{cwd}".into(), "log".into(), "--oneline".into(), "-n".into(), "10".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "git-diff".into(),
                label: "Diff Stat".into(),
                bin: "git".into(),
                args: vec!["-C".into(), "{cwd}".into(), "diff".into(), "--stat".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "cargo-check".into(),
                label: "Cargo Check".into(),
                bin: "cargo".into(),
                args: vec!["check".into(), "--manifest-path".into(), "{cwd}/Cargo.toml".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "cargo-test".into(),
                label: "Cargo Test".into(),
                bin: "cargo".into(),
                args: vec!["test".into(), "--manifest-path".into(), "{cwd}/Cargo.toml".into()],
                progress: "lines".into(),
                ..Default::default()
            },
        ],
        share_accept: vec![],
        concepts: vec![
            concept(
                "git",
                "Git Inspect",
                "Status, short history, and diff stat",
                &["git-status", "git-log", "git-diff"],
                &["cwd"],
                vec![
                    preset("status", "Status (-sb)", "Branch & dirty files", "git-status", &[]),
                    preset("log", "Last 10 Commits", "Compact commit list", "git-log", &[]),
                    preset("diff", "Diff Stat", "Changed lines per file", "git-diff", &[]),
                ],
            ),
            concept(
                "cargo",
                "Rust / Cargo",
                "Type-check or test workspace",
                &["cargo-check", "cargo-test"],
                &["cwd"],
                vec![
                    preset("check", "Cargo Check", "Fast compile check", "cargo-check", &[]),
                    preset("test", "Cargo Test", "Run unit tests", "cargo-test", &[]),
                ],
            ),
        ],
        has_html: false,
    }
}
