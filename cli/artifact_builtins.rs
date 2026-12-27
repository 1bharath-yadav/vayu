//! Built-in Vayu Artifacts with full concept menus, presets, and typed CLI flags.
//! Every install script is verified on Termux/Linux and lives strictly inside its artifact.

use std::collections::BTreeMap;

use crate::artifacts::{
    ArtifactAction, ArtifactConcept, ArtifactField, ArtifactManifest, ArtifactPreset,
    ArtifactRequires, ArtifactScopes,
};

fn field(
    id: &str,
    label: &str,
    kind: &str,
    flag: &str,
    group: &str,
    default: &str,
    hint: &str,
) -> ArtifactField {
    ArtifactField {
        id: id.into(),
        label: label.into(),
        kind: kind.into(),
        flag: flag.into(),
        group: group.into(),
        default: default.into(),
        hint: hint.into(),
        ..Default::default()
    }
}

fn select_field(
    id: &str,
    label: &str,
    flag: &str,
    group: &str,
    default: &str,
    options: &[&str],
) -> ArtifactField {
    ArtifactField {
        id: id.into(),
        label: label.into(),
        kind: "select".into(),
        flag: flag.into(),
        group: group.into(),
        default: default.into(),
        options: options.iter().map(|s| (*s).into()).collect(),
        ..Default::default()
    }
}

fn num_field(
    id: &str,
    label: &str,
    flag: &str,
    group: &str,
    default: &str,
    min: f64,
    max: f64,
) -> ArtifactField {
    ArtifactField {
        id: id.into(),
        label: label.into(),
        kind: "number".into(),
        flag: flag.into(),
        group: group.into(),
        default: default.into(),
        min: Some(min),
        max: Some(max),
        ..Default::default()
    }
}

fn preset(id: &str, label: &str, description: &str, action: &str, vals: &[(&str, &str)]) -> ArtifactPreset {
    ArtifactPreset {
        id: id.into(),
        label: label.into(),
        description: description.into(),
        action: action.into(),
        values: vals.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
    }
}

fn concept(
    id: &str,
    label: &str,
    description: &str,
    actions: &[&str],
    fields: &[&str],
    presets: Vec<ArtifactPreset>,
) -> ArtifactConcept {
    ArtifactConcept {
        id: id.into(),
        label: label.into(),
        description: description.into(),
        actions: actions.iter().map(|s| (*s).into()).collect(),
        fields: fields.iter().map(|s| (*s).into()).collect(),
        presets,
    }
}

fn ffmpeg_action(id: &str, label: &str, output_ext: &str) -> ArtifactAction {
    ArtifactAction {
        id: id.into(),
        label: label.into(),
        bin: "ffmpeg".into(),
        args: vec![
            "-y".into(),
            "-i".into(), "{input}".into(),
            "{flags}".into(),
            "-progress".into(), "pipe:1".into(),
            "{output}".into(),
        ],
        progress: "ffmpeg".into(),
        output_ext: output_ext.into(),
        ..Default::default()
    }
}

pub fn builtin_artifacts() -> Vec<ArtifactManifest> {
    let mut list = vec![
        termux_home(),
        ffmpeg_studio(),
        audio_cleaner(),
        yt_dlp_grab(),
        pocket_projects(),
    ];
    list.extend(crate::artifact_inferences::inference_artifacts());
    list
}

pub fn builtin_artifact_html(id: &str) -> Option<String> {
    match id.trim() {
        "termux-home" => Some(include_str!("assets/termux_home.html").to_string()),
        _ => None,
    }
}

const TERMUX_HOME_PROBE: &str = r#"import json, os, platform, shutil, socket, subprocess, glob
def run(cmd, t=2):
    try:
        return subprocess.check_output(cmd, stderr=subprocess.DEVNULL, timeout=t, text=True).strip()
    except Exception:
        return ""
home = os.environ.get("HOME", "/")
prefix = os.environ.get("PREFIX", "")
mem_t = mem_a = 0
try:
    for line in open("/proc/meminfo"):
        if line.startswith("MemTotal:"): mem_t = int(line.split()[1]) * 1024
        elif line.startswith("MemAvailable:"): mem_a = int(line.split()[1]) * 1024
except Exception:
    pass
du = shutil.disk_usage(home if os.path.isdir(home) else "/")
up = ""
try:
    sec = int(float(open("/proc/uptime").read().split()[0]))
    h, r = divmod(sec, 3600); m = r // 60
    up = f"{h}h {m}m" if h else f"{m}m"
except Exception:
    pass
load = ""
try: load = " ".join(open("/proc/loadavg").read().split()[:3])
except Exception: pass
ips = []
for line in run(["ip", "-o", "addr", "show"]).splitlines():
    toks = line.split()
    for i, tk in enumerate(toks):
        if tk in ("inet", "inet6") and i + 1 < len(toks):
            ip = toks[i + 1].split("/")[0]
            if not ip.startswith(("127.", "::1", "fe80:")) and ip not in ips:
                ips.append(ip)
if not ips:
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.connect(("1.1.1.1", 80))
        ip = s.getsockname()[0]; s.close()
        if ip and not ip.startswith("127."): ips.append(ip)
    except Exception: pass
def port_open(p):
    try:
        with socket.create_connection(("127.0.0.1", p), timeout=0.25): return True
    except Exception: return False
ports = [{"name": n, "port": p, "open": port_open(p)} for n, p in [("Vayu", 7878), ("Artifact UI", 7881), ("Fast AX", 7880), ("Self-ADB", 5555), ("Ollama", 11434)]]
def bin_ver(b, flag="--version"):
    if not shutil.which(b): return (False, "")
    if b in ("sherpa-onnx-offline", "sherpa-onnx-offline-denoiser"):
        v = run(["sherpa-onnx-version"]) if shutil.which("sherpa-onnx-version") else ""
        return (True, v.splitlines()[0][:48] if v else "installed")
    if b in ("termux-wake-lock", "rish", "sv"): return (True, "installed")
    out = run([b, flag])
    return (True, out.splitlines()[0][:48] if out else "installed")
def mod_ok(rel):
    p = os.path.join(home, ".local/share/vayu/models", rel)
    return (os.path.exists(p), f"{round(os.path.getsize(p)/1024)} KB" if os.path.exists(p) else "")
def item(name, ok, info="", pkg=""): return {"name": name, "ok": bool(ok), "info": info, "pkg": pkg}
stack = [
    {"group": "AI & Voice", "items": [
        item("vayu", *bin_ver("vayu")),
        item("sherpa-onnx", *bin_ver("sherpa-onnx-offline")),
        item("GTCRN Denoiser", *bin_ver("sherpa-onnx-offline-denoiser")),
        item("gtcrn_simple.onnx", *mod_ok("gtcrn_simple.onnx")),
        item("silero_vad.onnx", *mod_ok("silero_vad.onnx")),
        item("llama-mtmd-cli", *bin_ver("llama-mtmd-cli"), "llama-cpp"),
        item("tesseract", *bin_ver("tesseract"), "tesseract"),
        item("ollama", *bin_ver("ollama"), "ollama"),
    ]},
    {"group": "Agents", "items": [
        item("codex", *bin_ver("codex"), "codex"),
        item("claude", *bin_ver("claude")),
        item("opencode", *bin_ver("opencode")),
        item("omp", *bin_ver("omp")),
        item("agy", *bin_ver("agy")),
    ]},
    {"group": "Media & CLI", "items": [
        item("ffmpeg", *bin_ver("ffmpeg", "-version"), "ffmpeg"),
        item("yt-dlp", *bin_ver("yt-dlp")),
        item("python3", *bin_ver("python3"), "python"),
        item("uv", *bin_ver("uv")),
        item("git", *bin_ver("git"), "git"),
        item("cargo", *bin_ver("cargo"), "rust"),
        item("node", *bin_ver("node"), "nodejs-lts"),
    ]},
    {"group": "Control", "items": [
        item("adb", *bin_ver("adb", "version"), "android-tools"),
        item("rish (Shizuku)", *bin_ver("rish")),
        item("sv (runit)", *bin_ver("sv"), "runit"),
        item("termux-wake-lock", *bin_ver("termux-wake-lock")),
    ]},
]
manual = set(run(["apt-mark", "showmanual"], 4).splitlines()) if shutil.which("apt-mark") else set()
pkgs = []
if shutil.which("dpkg-query"):
    for ln in run(["dpkg-query", "-W", "-f=${Package}\t${Version}\t${Installed-Size}\n"], 5).splitlines():
        pts = ln.split("\t")
        if len(pts) >= 2 and pts[0]:
            kb = int(pts[2]) if len(pts) > 2 and pts[2].isdigit() else 0
            pkgs.append({"name": pts[0], "version": pts[1], "kb": kb, "explicit": pts[0] in manual})
pkgs.sort(key=lambda x: (not x["explicit"], x["name"]))
svcs = []
svc_dir = os.path.join(prefix, "var/service") if prefix else ""
if svc_dir and os.path.isdir(svc_dir) and shutil.which("sv"):
    for p in sorted(glob.glob(os.path.join(svc_dir, "*"))):
        nm = os.path.basename(p)
        raw = run(["sv", "status", nm])
        st = "run" if raw.startswith("run:") else "down"
        svcs.append({"name": nm, "state": st, "raw": raw})
backup_dir = "/storage/emulated/0/Download/Vayu/backups"
backups = []
if os.path.isdir(backup_dir):
    for p in sorted(glob.glob(os.path.join(backup_dir, "*.tar*")), key=lambda x: os.path.getmtime(x), reverse=True):
        if os.path.isfile(p):
            st = os.stat(p)
            backups.append({"name": os.path.basename(p), "path": p, "bytes": st.st_size, "mtime": int(st.st_mtime)})
print(json.dumps({
    "backups": backups,
    "system": {
        "host": socket.gethostname(),
        "kernel": run(["uname", "-r"]) or platform.release(),
        "arch": platform.machine(),
        "cpus": os.cpu_count() or 1,
        "uptime": up,
        "load": load,
        "prefix": prefix,
        "android": run(["getprop", "ro.build.version.release"]),
        "has_pkg": bool(shutil.which("pkg")),
        "has_wake": bool(shutil.which("termux-wake-lock")),
    },
    "memory": {"used": max(0, mem_t - mem_a), "total": mem_t},
    "disk": {"used": du.used, "total": du.total},
    "ips": ips,
    "ports": ports,
    "stack": stack,
    "packages": pkgs,
    "services": svcs,
}))"#;

const TERMUX_BACKUP_SCRIPT: &str = r#"import datetime, os, subprocess, sys
scope = sys.argv[1] if len(sys.argv) > 1 else "light"
if scope not in ("light", "home", "full"):
    sys.exit("invalid scope")
base = "/data/data/com.termux/files"
if not os.path.isdir(base):
    base = os.path.dirname(os.environ.get("HOME", "/tmp"))
out_dir = "/storage/emulated/0/Download/Vayu/backups"
os.makedirs(out_dir, exist_ok=True)
ts = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
out = os.path.join(out_dir, f"termux-{scope}-{ts}.tar.gz")
cmd = ["tar", "--warning=no-file-changed", "--ignore-failed-read"]
if scope == "light":
    cmd += ["--exclude=./home/.cache", "--exclude=./home/storage", "--exclude=./home/vayu/target", "--exclude=./home/.local/opt", "--exclude=./home/.local/share/vayu/models"]
    targets = ["./home"]
elif scope == "home":
    cmd += ["--exclude=./home/storage"]
    targets = ["./home"]
else:
    cmd += ["--exclude=./home/storage"]
    targets = ["./home", "./usr"]
cmd += ["-zcf", out, "-C", base] + targets
print(f"Creating {scope} backup -> {out}")
rc = subprocess.call(cmd)
if rc not in (0, 1):
    sys.exit(rc)
sz = os.path.getsize(out) if os.path.isfile(out) else 0
print(f"Done: {os.path.basename(out)} ({sz / (1024*1024):.1f} MB)")"#;

fn termux_home() -> ArtifactManifest {
    ArtifactManifest {
        id: "termux-home".into(),
        name: "Termux Home".into(),
        description: "Live Termux dashboard: resources, IPs, AI/CLI stack, explicit packages, runit services, and maintenance.".into(),
        version: "1.0.0".into(),
        category: "DevStack".into(),
        source: "builtin".into(),
        origin: "vayu-core".into(),
        platforms: vec!["android".into()],
        requires: ArtifactRequires {
            bins: vec!["python3".into(), "pkg".into(), "sv".into(), "termux-wake-lock".into(), "termux-wake-unlock".into()],
            install_hint: "Preinstalled on Termux (install runit for services).".into(),
            install_cmd: "pkg install -y python runit".into(),
            install_cmds: BTreeMap::from([
                ("python3".into(), "pkg install -y python".into()),
                ("sv".into(), "pkg install -y runit".into()),
            ]),
            ..Default::default()
        },
        scopes: ArtifactScopes {
            projects: false,
            roots: vec!["~".into()],
            network: "loopback".into(),
        },
        fields: vec![
            field("package", "Package name", "text", "", "core", "", "ripgrep"),
            select_field("op", "Service action", "", "core", "status", &["status", "start", "stop", "restart"]),
            field("service", "Service name", "text", "", "core", "vayu", "vayu"),
            select_field("scope", "Backup scope", "", "core", "light", &["light", "home", "full"]),
            field("backup_name", "Backup file", "text", "", "core", "", "termux-light-20261227.tar.gz"),
        ],
        actions: vec![
            ArtifactAction {
                id: "snapshot".into(),
                label: "Probe Snapshot".into(),
                bin: "python3".into(),
                args: vec!["-c".into(), TERMUX_HOME_PROBE.into()],
                progress: "json".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "pkg-update".into(),
                label: "Update Index".into(),
                bin: "pkg".into(),
                args: vec!["update".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "pkg-upgrade".into(),
                label: "Upgrade All".into(),
                bin: "pkg".into(),
                args: vec!["upgrade".into(), "-y".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "pkg-install".into(),
                label: "Install Package".into(),
                bin: "pkg".into(),
                args: vec!["install".into(), "-y".into(), "{package}".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "pkg-uninstall".into(),
                label: "Remove Package".into(),
                bin: "pkg".into(),
                args: vec!["uninstall".into(), "-y".into(), "{package}".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "cache-clean".into(),
                label: "Clean Cache".into(),
                bin: "pkg".into(),
                args: vec!["autoclean".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "sv-control".into(),
                label: "Service Control".into(),
                bin: "sv".into(),
                args: vec!["{op}".into(), "{service}".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "wake-lock".into(),
                label: "Acquire Wakelock".into(),
                bin: "termux-wake-lock".into(),
                args: vec![],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "wake-unlock".into(),
                label: "Release Wakelock".into(),
                bin: "termux-wake-unlock".into(),
                args: vec![],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "backup".into(),
                label: "Create Backup".into(),
                bin: "python3".into(),
                args: vec![
                    "-c".into(),
                    TERMUX_BACKUP_SCRIPT.into(),
                    "{scope}".into(),
                ],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "backup-delete".into(),
                label: "Delete Backup".into(),
                bin: "python3".into(),
                args: vec![
                    "-c".into(),
                    "import os,sys; n=os.path.basename(sys.argv[1]); p=os.path.join('/storage/emulated/0/Download/Vayu/backups', n); assert n and n.endswith(('.tar.gz','.tar.xz','.tar')) and os.path.isfile(p), 'Backup not found'; os.remove(p); print('Deleted', n)".into(),
                    "{backup_name}".into(),
                ],
                progress: "lines".into(),
                ..Default::default()
            },
        ],
        concepts: vec![],
        share_accept: vec![],
        has_html: true,
    }
}

fn ffmpeg_studio() -> ArtifactManifest {
    ArtifactManifest {
        id: "ffmpeg-studio".into(),
        name: "FFmpeg Media Studio".into(),
        description: "Full FFmpeg concepts, presets, stream flags, filters, and custom args — all local.".into(),
        version: "2.0.0".into(),
        category: "Media".into(),
        source: "builtin".into(),
        origin: "vayu-core".into(),
        platforms: vec!["linux".into(), "windows".into(), "android".into()],
        requires: ArtifactRequires {
            bins: vec!["ffmpeg".into()],
            install_hint: "Install ffmpeg via Termux pkg.".into(),
            install_cmd: "pkg install -y ffmpeg".into(),
            install_cmds: BTreeMap::from([("ffmpeg".into(), "pkg install -y ffmpeg".into())]),
            ..Default::default()
        },
        scopes: ArtifactScopes {
            projects: false,
            roots: vec!["media:pick".into(), "downloads".into()],
            network: "none".into(),
        },
        fields: vec![
            ArtifactField {
                id: "input".into(),
                label: "Input file".into(),
                kind: "file".into(),
                group: "core".into(),
                accept: "video/*,audio/*".into(),
                hint: "/sdcard/Download/clip.mp4".into(),
                required: true,
                ..Default::default()
            },
            field("output", "Output path", "text", "", "core", "", "Auto-generated in temp staging if blank"),
            // Timing
            field("ss", "Start (-ss)", "text", "-ss", "core", "", "00:00:05 or 5"),
            field("to", "End (-to)", "text", "-to", "core", "", "00:00:20"),
            field("t", "Duration (-t)", "text", "-t", "advanced", "", "15"),
            // Video
            select_field("c_v", "Video codec (-c:v)", "-c:v", "core", "", &["libx264", "libx265", "libvpx-vp9", "copy"]),
            num_field("crf", "Quality CRF (-crf)", "-crf", "core", "", 0.0, 51.0),
            select_field("preset", "Encoder preset (-preset)", "-preset", "core", "", &["ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "veryslow"]),
            field("b_v", "Video bitrate (-b:v)", "text", "-b:v", "advanced", "", "2M"),
            field("maxrate", "Max bitrate (-maxrate)", "text", "-maxrate", "advanced", "", "4M"),
            field("bufsize", "Buffer size (-bufsize)", "text", "-bufsize", "advanced", "", "8M"),
            field("r", "Frame rate (-r)", "text", "-r", "advanced", "", "30"),
            select_field("pix_fmt", "Pixel format (-pix_fmt)", "-pix_fmt", "advanced", "", &["yuv420p", "yuv422p", "yuv444p", "rgb24"]),
            field("vf", "Video filter (-vf)", "text", "-vf", "core", "", "scale=-2:720,fps=30"),
            field("frames_v", "Frame count (-frames:v)", "number", "-frames:v", "core", "", "1"),
            // Audio
            select_field("c_a", "Audio codec (-c:a)", "-c:a", "core", "", &["aac", "libmp3lame", "libopus", "flac", "pcm_s16le", "copy"]),
            select_field("b_a", "Audio bitrate (-b:a)", "-b:a", "core", "", &["64k", "96k", "128k", "192k", "256k", "320k"]),
            select_field("ar", "Sample rate (-ar)", "-ar", "advanced", "", &["8000", "16000", "24000", "44100", "48000"]),
            select_field("ac", "Channels (-ac)", "-ac", "advanced", "", &["1", "2"]),
            field("af", "Audio filter (-af)", "text", "-af", "core", "", "highpass=f=85,afftdn=nf=-25"),
            // Streams & container
            field("map", "Stream map (-map)", "text", "-map", "advanced", "", "0:v:0"),
            select_field("movflags", "Mux flags (-movflags)", "-movflags", "advanced", "", &["+faststart", "frag_keyframe+empty_moov"]),
            field("vn", "Strip video (-vn)", "toggle", "-vn", "core", "", ""),
            field("an", "Strip audio (-an)", "toggle", "-an", "advanced", "", ""),
            field("sn", "Strip subtitles (-sn)", "toggle", "-sn", "advanced", "", ""),
            num_field("threads", "Threads (-threads)", "-threads", "advanced", "", 0.0, 16.0),
            field("extra_flags", "Extra FFmpeg flags", "extra_flags", "", "advanced", "", "-metadata title=\"Clip\" -shortest"),
        ],
        actions: vec![
            ffmpeg_action("encode-mp4", "Render MP4", "mp4"),
            ffmpeg_action("encode-mkv", "Render MKV", "mkv"),
            ffmpeg_action("encode-m4a", "Export M4A", "m4a"),
            ffmpeg_action("encode-mp3", "Export MP3", "mp3"),
            ffmpeg_action("encode-flac", "Export FLAC", "flac"),
            ffmpeg_action("encode-wav", "Export WAV", "wav"),
            ffmpeg_action("make-gif", "Make GIF", "gif"),
            ffmpeg_action("extract-thumb", "Thumbnail PNG", "png"),
            ffmpeg_action("extract-frames", "Frames Pattern", "png"),
        ],
        share_accept: vec!["video/*".into(), "audio/*".into()],
        concepts: vec![
            concept(
                "transcode",
                "Transcode & Compress",
                "Re-encode codecs, CRF quality, presets, bitrate caps, pixel formats",
                &["encode-mp4", "encode-mkv"],
                &["input", "output", "c_v", "crf", "preset", "vf", "c_a", "b_a", "b_v", "maxrate", "bufsize", "r", "pix_fmt", "movflags", "threads", "extra_flags"],
                vec![
                    preset("h264-balanced", "H.264 Balanced", "CRF 23, faststart web MP4", "encode-mp4", &[("c_v", "libx264"), ("crf", "23"), ("preset", "medium"), ("pix_fmt", "yuv420p"), ("c_a", "aac"), ("b_a", "128k"), ("movflags", "+faststart")]),
                    preset("tiny-share", "Tiny Share 720p", "Smaller file for messaging apps", "encode-mp4", &[("c_v", "libx264"), ("crf", "28"), ("preset", "fast"), ("vf", "scale=-2:720"), ("pix_fmt", "yuv420p"), ("c_a", "aac"), ("b_a", "96k"), ("movflags", "+faststart")]),
                    preset("hevc-archive", "HEVC / H.265", "High compression archive (MKV)", "encode-mkv", &[("c_v", "libx265"), ("crf", "26"), ("preset", "medium"), ("c_a", "aac"), ("b_a", "128k")]),
                    preset("stream-copy", "Remux (No Re-encode)", "Instant lossless container copy", "encode-mp4", &[("c_v", "copy"), ("c_a", "copy"), ("movflags", "+faststart")]),
                ],
            ),
            concept(
                "trim",
                "Trim, Cut & Remux",
                "Seek (-ss/-to/-t), instant stream-copy cuts, mute, strip subs",
                &["encode-mp4", "encode-mkv"],
                &["input", "output", "ss", "to", "t", "c_v", "crf", "preset", "c_a", "b_a", "an", "sn", "movflags", "extra_flags"],
                vec![
                    preset("fast-cut", "Fast Cut (Copy)", "Instant keyframe cut, zero re-encode", "encode-mp4", &[("ss", "00:00:05"), ("t", "15"), ("c_v", "copy"), ("c_a", "copy")]),
                    preset("accurate-cut", "Frame-Accurate Cut", "Re-encodes exact start/end range", "encode-mp4", &[("ss", "00:00:05"), ("to", "00:00:20"), ("c_v", "libx264"), ("crf", "23"), ("preset", "fast"), ("c_a", "aac"), ("b_a", "128k")]),
                    preset("mute-video", "Mute Video", "Copy video and strip audio track", "encode-mp4", &[("c_v", "copy"), ("an", "true")]),
                    preset("web-faststart", "Web Faststart", "Move moov atom to front for streaming", "encode-mp4", &[("c_v", "copy"), ("c_a", "copy"), ("movflags", "+faststart")]),
                ],
            ),
            concept(
                "transform",
                "Resize, Crop & Filter",
                "Scale, rotate (transpose), aspect crops, frame rate, custom -vf",
                &["encode-mp4"],
                &["input", "output", "vf", "c_v", "crf", "preset", "r", "pix_fmt", "c_a", "b_a", "extra_flags"],
                vec![
                    preset("scale-1080p", "Scale 1080p", "Keep aspect ratio at 1080 height", "encode-mp4", &[("vf", "scale=-2:1080"), ("c_v", "libx264"), ("crf", "23"), ("preset", "fast"), ("c_a", "copy")]),
                    preset("scale-720p", "Scale 720p", "Compact 720p landscape/portrait", "encode-mp4", &[("vf", "scale=-2:720"), ("c_v", "libx264"), ("crf", "24"), ("preset", "fast"), ("c_a", "copy")]),
                    preset("rotate-90", "Rotate 90° CW", "transpose=1 clockwise rotation", "encode-mp4", &[("vf", "transpose=1"), ("c_v", "libx264"), ("crf", "23"), ("preset", "fast"), ("c_a", "copy")]),
                    preset("crop-vertical", "Crop 9:16 Vertical", "Center crop for Reels/Shorts", "encode-mp4", &[("vf", "crop=ih*9/16:ih"), ("c_v", "libx264"), ("crf", "23"), ("preset", "fast"), ("c_a", "copy")]),
                ],
            ),
            concept(
                "audio",
                "Extract & Convert Audio",
                "Export M4A, MP3, FLAC, or 16 kHz mono WAV for STT",
                &["encode-m4a", "encode-mp3", "encode-flac", "encode-wav"],
                &["input", "output", "vn", "c_a", "b_a", "ar", "ac", "ss", "to", "extra_flags"],
                vec![
                    preset("m4a-128k", "M4A 128k AAC", "Clean everyday audio extract", "encode-m4a", &[("vn", "true"), ("c_a", "aac"), ("b_a", "128k")]),
                    preset("mp3-192k", "MP3 192k", "Universal compatibility", "encode-mp3", &[("vn", "true"), ("c_a", "libmp3lame"), ("b_a", "192k")]),
                    preset("flac-lossless", "FLAC Lossless", "Zero-loss archive", "encode-flac", &[("vn", "true"), ("c_a", "flac")]),
                    preset("stt-wav-16k", "STT WAV (16 kHz Mono)", "Ready for sherpa-onnx / Whisper", "encode-wav", &[("vn", "true"), ("c_a", "pcm_s16le"), ("ar", "16000"), ("ac", "1")]),
                ],
            ),
            concept(
                "audio-fx",
                "Audio Filters & Loudness",
                "afftdn denoising, loudnorm, highpass/lowpass, speed (atempo), EQ",
                &["encode-m4a", "encode-mp3", "encode-wav"],
                &["input", "output", "vn", "af", "c_a", "b_a", "ar", "ac", "extra_flags"],
                vec![
                    preset("voice-clean", "Voice Denoise", "highpass + lowpass + afftdn", "encode-m4a", &[("vn", "true"), ("af", "highpass=f=85,lowpass=f=12000,afftdn=nf=-25"), ("c_a", "aac"), ("b_a", "128k")]),
                    preset("podcast-norm", "Podcast Loudnorm", "Normalize to -16 LUFS broadcast", "encode-m4a", &[("vn", "true"), ("af", "highpass=f=85,afftdn=nf=-25,loudnorm=I=-16:TP=-1.5:LRA=11"), ("c_a", "aac"), ("b_a", "128k")]),
                    preset("speed-125", "Speed 1.25×", "Faster playback preserving pitch", "encode-m4a", &[("vn", "true"), ("af", "atempo=1.25"), ("c_a", "aac"), ("b_a", "128k")]),
                    preset("heavy-clean", "Heavy Hum + Comp", "Strong noise floor + compressor", "encode-m4a", &[("vn", "true"), ("af", "highpass=f=100,afftdn=nf=-20,acompressor=threshold=-20dB:ratio=3"), ("c_a", "aac"), ("b_a", "128k")]),
                ],
            ),
            concept(
                "frames",
                "GIF, Frames & Stream Map",
                "Animated GIF, single thumbnails, frame bursts, explicit -map",
                &["make-gif", "extract-thumb", "extract-frames", "encode-mp4"],
                &["input", "output", "ss", "t", "vf", "frames_v", "map", "c_v", "an", "sn", "extra_flags"],
                vec![
                    preset("hq-gif", "GIF 12 fps (480w)", "5-second smooth preview GIF", "make-gif", &[("vf", "fps=12,scale=480:-1:flags=lanczos"), ("t", "5")]),
                    preset("thumb-2s", "Thumbnail @ 2s", "Single crisp PNG frame", "extract-thumb", &[("ss", "00:00:02"), ("frames_v", "1")]),
                    preset("frames-1fps", "Frames 1 fps", "Set output to frame_%03d.png", "extract-frames", &[("vf", "fps=1")]),
                    preset("map-video-only", "Map Video Stream 0:v:0", "Explicit stream copy without audio", "encode-mp4", &[("map", "0:v:0"), ("c_v", "copy"), ("an", "true")]),
                ],
            ),
        ],
        has_html: false,
    }
}

fn audio_cleaner() -> ArtifactManifest {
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

fn yt_dlp_grab() -> ArtifactManifest {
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

fn pocket_projects() -> ArtifactManifest {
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
