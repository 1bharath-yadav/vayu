//! Built-in Inference Artifacts: one dedicated, shareable artifact per inference runtime
//! (`sherpa-onnx-studio`, `ollama-studio`, `whisper-cpp-studio`), keeping all runtime- and
//! model-specific flags, verified voice lists, presets, and model import out of Settings.
//! Settings simply points to an artifact (+ concept) and exposes a one-click jump.

use std::collections::BTreeMap;

use crate::artifacts::{
    ArtifactAction, ArtifactConcept, ArtifactField, ArtifactManifest, ArtifactPreset,
    ArtifactRequires, ArtifactScopes,
};

/// Exact 54 speaker IDs extracted from `kokoro-int8-multi-lang-v1_0/model.int8.onnx` (`id2speaker`).
const KOKORO_V1_VOICES: &[&str] = &[
    "0:af_alloy", "1:af_aoede", "2:af_bella", "3:af_heart", "4:af_jessica", "5:af_kore",
    "6:af_nicole", "7:af_nova", "8:af_river", "9:af_sarah", "10:af_sky", "11:am_adam",
    "12:am_echo", "13:am_eric", "14:am_fenrir", "15:am_liam", "16:am_michael", "17:am_onyx",
    "18:am_puck", "19:am_santa", "20:bf_alice", "21:bf_emma", "22:bf_isabella", "23:bf_lily",
    "24:bm_daniel", "25:bm_fable", "26:bm_george", "27:bm_lewis", "28:ef_dora", "29:em_alex",
    "30:ff_siwis", "31:hf_alpha", "32:hf_beta", "33:hm_omega", "34:hm_psi", "35:if_sara",
    "36:im_nicola", "37:jf_alpha", "38:jf_gongitsune", "39:jf_nezumi", "40:jf_tebukuro",
    "41:jm_kumo", "42:pf_dora", "43:pm_alex", "44:pm_santa", "45:zf_xiaobei", "46:zf_xiaoni",
    "47:zf_xiaoxiao", "48:zf_xiaoyi", "49:zm_yunjian", "50:zm_yunxi", "51:zm_yunxia",
    "52:zm_yunyang", "53:em_santa",
];

const SHERPA_IMPORT_SCRIPT: &str = r#"import os, shutil, sys, tarfile
src = os.path.expanduser(sys.argv[1].strip())
dest_root = os.path.expanduser(sys.argv[2].strip() or "~/.local/share/vayu/models")
if not src or not os.path.exists(src):
    sys.exit(f"Source not found: {src}")
os.makedirs(dest_root, exist_ok=True)
low = src.lower()
if os.path.isfile(src) and any(low.endswith(ext) for ext in (".tar.bz2", ".tar.gz", ".tgz", ".tar.xz", ".tar")):
    with tarfile.open(src, "r:*") as tf:
        for m in tf.getmembers():
            if m.name.startswith("/") or ".." in m.name.split("/"):
                sys.exit(f"Refusing unsafe archive member: {m.name}")
        tf.extractall(dest_root)
    print(f"Extracted archive into {dest_root}")
elif os.path.isfile(src) and low.endswith(".onnx"):
    out = os.path.join(dest_root, os.path.basename(src))
    shutil.copy2(src, out)
    print(f"Copied ONNX model to {out}")
elif os.path.isdir(src):
    out = os.path.join(dest_root, os.path.basename(src.rstrip(os.sep)))
    if os.path.abspath(src) != os.path.abspath(out):
        shutil.copytree(src, out, dirs_exist_ok=True)
    files = sorted(os.listdir(out))[:20]
    print(f"Imported model folder to {out}: {', '.join(files)}")
else:
    sys.exit("Unsupported format. Use .tar.bz2, .tar.gz, .tar.xz, .onnx, or a model folder.")
"#;

const OLLAMA_IMPORT_SCRIPT: &str = r#"import os, subprocess, sys, tempfile
src = os.path.expanduser(sys.argv[1].strip())
tag = sys.argv[2].strip()
system_msg = sys.argv[3].strip() if len(sys.argv) > 3 else ""
if not src or not os.path.exists(src):
    sys.exit(f"Source not found: {src}")
if not tag:
    sys.exit("Target Ollama model name is required (e.g. my-model:latest)")
low = src.lower()
if os.path.basename(src) == "Modelfile" or low.endswith(".modelfile"):
    rc = subprocess.call(["ollama", "create", tag, "-f", src])
    sys.exit(rc)
if not (low.endswith(".gguf") or os.path.isdir(src)):
    sys.exit("Unsupported format. Use a .gguf file, a safetensors directory, or a Modelfile.")
lines = [f"FROM {os.path.abspath(src)}"]
if system_msg:
    escaped = system_msg.replace('"""', '')
    lines.append(f'SYSTEM """{escaped}"""')
with tempfile.NamedTemporaryFile("w", suffix=".Modelfile", delete=False) as tf:
    tf.write("\n".join(lines) + "\n")
    mf = tf.name
try:
    rc = subprocess.call(["ollama", "create", tag, "-f", mf])
finally:
    os.unlink(mf)
sys.exit(rc)
"#;

const OLLAMA_STT_SCRIPT: &str = r#"import os, subprocess, sys
base_url, model, inp, lang, fmt, temp = [a.strip() for a in sys.argv[1:7]]
if not inp or not os.path.isfile(inp):
    sys.exit(f"Audio file not found: {inp}")
cmd = [
    "curl", "-sS", "--max-time", "120",
    "-F", f"model={model}",
    "-F", f"file=@{inp}",
    "-F", f"response_format={fmt or 'json'}",
    "-F", f"temperature={temp or '0'}",
]
if lang:
    cmd += ["-F", f"language={lang}"]
cmd.append(f"{base_url.rstrip('/')}/v1/audio/transcriptions")
sys.exit(subprocess.call(cmd))
"#;

const OLLAMA_TTS_SCRIPT: &str = r#"import json, struct, sys, urllib.error, urllib.request
base_url, model, text, voice, fmt, out_path = [a.strip() for a in sys.argv[1:7]]
if not text:
    sys.exit("Text to speak is required")
if not out_path:
    sys.exit("Output path is required")
fmt = fmt or "wav"
payload = json.dumps({
    "model": model,
    "input": text[:4096],
    "voice": voice or "default",
    "response_format": fmt,
}).encode("utf-8")
req = urllib.request.Request(
    f"{base_url.rstrip('/')}/v1/audio/speech",
    data=payload,
    headers={"Content-Type": "application/json"},
    method="POST",
)
try:
    with urllib.request.urlopen(req, timeout=120) as resp:
        raw = bytearray(resp.read())
except urllib.error.HTTPError as e:
    sys.exit(f"HTTP {e.code}: {e.read().decode('utf-8', 'replace')[:240]}")
if fmt == "wav" and len(raw) >= 44 and raw[:4] == b"RIFF" and raw[8:12] == b"WAVE":
    struct.pack_into("<I", raw, 4, len(raw) - 8)
    pos = 12
    while pos + 8 <= len(raw):
        sz = struct.unpack_from("<I", raw, pos + 4)[0]
        if raw[pos:pos + 4] == b"data":
            struct.pack_into("<I", raw, pos + 4, len(raw) - (pos + 8))
            break
        nxt = pos + 8 + sz
        if nxt <= pos or nxt > len(raw):
            break
        pos = nxt + (sz & 1)
with open(out_path, "wb") as f:
    f.write(raw)
print(f"Saved {len(raw)} bytes ({fmt}, voice={voice or 'default'}) -> {out_path}")
"#;

const WHISPER_IMPORT_SCRIPT: &str = r#"import os, shutil, sys
src = os.path.expanduser(sys.argv[1].strip())
dest_root = os.path.expanduser(sys.argv[2].strip() or "~/.local/share/vayu/models")
if not src or not os.path.isfile(src):
    sys.exit(f"GGML .bin file not found: {src}")
if not src.lower().endswith(".bin"):
    sys.exit("Unsupported format. whisper.cpp requires a GGML .bin file (e.g. ggml-tiny.bin).")
os.makedirs(dest_root, exist_ok=True)
name = os.path.basename(src)
out = os.path.join(dest_root, name)
shutil.copy2(src, out)
if not name.lower().startswith("ggml-"):
    print(f"Warning: '{name}' does not start with 'ggml-'; rename it for auto-discovery.")
print(f"Imported GGML model to {out}")
"#;

fn field(id: &str, label: &str, kind: &str, flag: &str, group: &str, default: &str, hint: &str) -> ArtifactField {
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

fn select_field(id: &str, label: &str, flag: &str, group: &str, default: &str, options: &[&str]) -> ArtifactField {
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

fn select_vec_field(id: &str, label: &str, flag: &str, group: &str, default: &str, options: Vec<String>) -> ArtifactField {
    ArtifactField {
        id: id.into(),
        label: label.into(),
        kind: "select".into(),
        flag: flag.into(),
        group: group.into(),
        default: default.into(),
        options,
        ..Default::default()
    }
}

fn num_field(id: &str, label: &str, flag: &str, group: &str, default: &str, min: f64, max: f64) -> ArtifactField {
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

pub fn inference_artifacts() -> Vec<ArtifactManifest> {
    vec![
        sherpa_onnx_studio(),
        ollama_studio(),
        whisper_cpp_studio(),
    ]
}

fn sherpa_onnx_studio() -> ArtifactManifest {
    let sherpa_install = "mkdir -p \"$HOME/.local/share/vayu/models\" && echo 'Install sherpa-onnx via Setup or GitHub release v1.13.8'";
    ArtifactManifest {
        id: "sherpa-onnx-studio".into(),
        name: "Sherpa ONNX".into(),
        description: "ONNX STT, TTS & VAD (Parakeet, Whisper, Kokoro 54 voices, Piper, Silero) + local .onnx/.tar.bz2 import.".into(),
        version: "1.13.8".into(),
        category: "Inference".into(),
        source: "builtin".into(),
        origin: "vayu-core".into(),
        platforms: vec!["linux".into(), "windows".into(), "android".into()],
        requires: ArtifactRequires {
            bins: vec!["sherpa-onnx-offline".into(), "sherpa-onnx-offline-tts".into(), "sherpa-onnx-vad".into(), "python3".into()],
            versions: BTreeMap::from([("sherpa-onnx-offline".into(), "1.13.8".into())]),
            install_hint: "Install sherpa-onnx v1.13.8. Formats: .tar.bz2/.tar.gz archive, .onnx file, or model dir with tokens.txt.".into(),
            install_cmd: sherpa_install.into(),
            install_cmds: BTreeMap::from([
                ("sherpa-onnx-offline".into(), sherpa_install.into()),
                ("sherpa-onnx-offline-tts".into(), sherpa_install.into()),
                ("sherpa-onnx-vad".into(), sherpa_install.into()),
            ]),
        },
        scopes: ArtifactScopes { projects: false, roots: vec!["media:pick".into(), "downloads".into()], network: "none".into() },
        fields: vec![
            ArtifactField { id: "input".into(), label: "Input WAV".into(), kind: "file".into(), group: "core".into(), accept: "audio/*".into(), hint: "16 kHz mono WAV".into(), required: true, ..Default::default() },
            field("text", "Text to speak", "text", "", "core", "Vayu voice ready.", "Prompt text for TTS"),
            field("output", "Output WAV", "text", "", "core", "", "Auto-named in output folder if blank"),
            // Model import
            ArtifactField { id: "model_src".into(), label: "Model file / archive / dir".into(), kind: "file".into(), group: "core".into(), accept: ".onnx,.tar.bz2,.tar.gz,.tgz,.tar.xz".into(), hint: ".tar.bz2 / .tar.gz / .onnx / folder with tokens.txt".into(), ..Default::default() },
            field("models_dest", "Models directory", "folder", "", "advanced", "~/.local/share/vayu/models", "~/.local/share/vayu/models"),
            // Parakeet / Transducer
            field("encoder", "Encoder ONNX", "file", "", "advanced", "~/.local/share/vayu/models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/encoder.int8.onnx", "encoder.int8.onnx"),
            field("decoder", "Decoder ONNX", "file", "", "advanced", "~/.local/share/vayu/models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/decoder.int8.onnx", "decoder.int8.onnx"),
            field("joiner", "Joiner ONNX", "file", "", "advanced", "~/.local/share/vayu/models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/joiner.int8.onnx", "joiner.int8.onnx"),
            field("tokens", "Tokens file", "file", "", "advanced", "~/.local/share/vayu/models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/tokens.txt", "tokens.txt"),
            select_field("decoding_method", "Decoding method", "", "core", "greedy_search", &["greedy_search", "modified_beam_search"]),
            num_field("blank_penalty", "Blank penalty", "--blank-penalty", "advanced", "0", 0.0, 5.0),
            field("hotwords_file", "Hotwords file", "file", "--hotwords-file", "advanced", "", "One phrase per line"),
            // Whisper
            field("whisper_encoder", "Whisper encoder", "file", "", "advanced", "~/.local/share/vayu/models/sherpa-onnx-whisper-tiny/tiny-encoder.int8.onnx", "tiny-encoder.int8.onnx"),
            field("whisper_decoder", "Whisper decoder", "file", "", "advanced", "~/.local/share/vayu/models/sherpa-onnx-whisper-tiny/tiny-decoder.int8.onnx", "tiny-decoder.int8.onnx"),
            field("whisper_tokens", "Whisper tokens", "file", "", "advanced", "~/.local/share/vayu/models/sherpa-onnx-whisper-tiny/tiny-tokens.txt", "tiny-tokens.txt"),
            select_field("whisper_language", "Language", "--whisper-language", "core", "", &["", "en", "te", "hi", "ta", "kn", "es", "fr"]),
            select_field("whisper_task", "Task", "--whisper-task", "core", "transcribe", &["transcribe", "translate"]),
            num_field("tail_paddings", "Tail paddings", "--whisper-tail-paddings", "advanced", "50", -1.0, 2000.0),
            // Kokoro (54 verified v1.0 voices) & Piper/VITS
            field("kokoro_model", "Kokoro model", "file", "", "advanced", "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/model.int8.onnx", "model.int8.onnx"),
            field("kokoro_voices", "Kokoro voices.bin", "file", "", "advanced", "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/voices.bin", "voices.bin (54 speakers)"),
            field("kokoro_tokens", "Kokoro tokens.txt", "file", "", "advanced", "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/tokens.txt", "tokens.txt"),
            field("kokoro_data_dir", "espeak-ng-data dir", "folder", "", "advanced", "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/espeak-ng-data", "espeak-ng-data"),
            select_field("kokoro_lexicon", "Kokoro lexicon", "", "advanced", "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/lexicon-us-en.txt", &[
                "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/lexicon-us-en.txt",
                "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/lexicon-gb-en.txt",
                "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/lexicon-zh.txt",
            ]),
            select_field("sid", "Kokoro Voice (54 speakers)", "", "core", "3:af_heart", KOKORO_V1_VOICES),
            num_field("kokoro_length_scale", "Pace (--kokoro-length-scale)", "--kokoro-length-scale", "advanced", "1.0", 0.5, 2.0),
            field("vits_model", "Piper/VITS model", "file", "", "advanced", "~/.local/share/vayu/models/vits-piper-en_US-ryan-medium/en_US-ryan-medium.onnx", "*.onnx"),
            field("vits_tokens", "VITS tokens.txt", "file", "", "advanced", "~/.local/share/vayu/models/vits-piper-en_US-ryan-medium/tokens.txt", "tokens.txt"),
            field("vits_data_dir", "VITS espeak-ng-data", "folder", "", "advanced", "~/.local/share/vayu/models/vits-piper-en_US-ryan-medium/espeak-ng-data", "espeak-ng-data"),
            num_field("vits_sid", "Speaker ID (--sid)", "", "core", "0", 0.0, 200.0),
            num_field("length_scale", "Length scale (pace)", "--vits-length-scale", "advanced", "1.0", 0.5, 2.0),
            num_field("noise_scale", "Noise scale", "--vits-noise-scale", "advanced", "0.667", 0.0, 1.5),
            num_field("noise_scale_w", "Noise scale W", "--vits-noise-scale-w", "advanced", "0.8", 0.0, 1.5),
            // Silero VAD
            field("vad_model", "Silero VAD model", "file", "", "advanced", "~/.local/share/vayu/models/silero_vad.onnx", "silero_vad.onnx"),
            num_field("vad_threshold", "Speech threshold", "", "core", "0.5", 0.05, 0.95),
            num_field("vad_min_silence", "Min silence (s)", "", "core", "0.5", 0.1, 3.0),
            num_field("vad_min_speech", "Min speech (s)", "", "advanced", "0.25", 0.05, 2.0),
            num_field("vad_max_speech", "Max speech (s)", "", "advanced", "20", 1.0, 60.0),
            select_field("vad_window", "Window size", "", "advanced", "512", &["512", "1024", "1536"]),
            // Shared runtime
            num_field("num_threads", "Threads", "", "core", "2", 1.0, 16.0),
            select_field("provider", "ONNX provider", "", "core", "cpu", &["cpu", "cuda", "coreml"]),
            field("extra_flags", "Extra flags", "extra_flags", "", "advanced", "", "Any extra sherpa-onnx flag"),
        ],
        actions: vec![
            ArtifactAction {
                id: "run-parakeet".into(),
                label: "Transcribe (Parakeet)".into(),
                bin: "sherpa-onnx-offline".into(),
                args: vec![
                    "--encoder={encoder}".into(), "--decoder={decoder}".into(), "--joiner={joiner}".into(),
                    "--tokens={tokens}".into(), "--model-type=nemo_transducer".into(),
                    "--provider={provider}".into(), "--num-threads={num_threads}".into(),
                    "--decoding-method={decoding_method}".into(), "{flags}".into(), "{input}".into(),
                ],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "run-whisper".into(),
                label: "Transcribe (Whisper)".into(),
                bin: "sherpa-onnx-offline".into(),
                args: vec![
                    "--whisper-encoder={whisper_encoder}".into(), "--whisper-decoder={whisper_decoder}".into(),
                    "--tokens={whisper_tokens}".into(), "--provider={provider}".into(),
                    "--num-threads={num_threads}".into(), "{flags}".into(), "{input}".into(),
                ],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "run-kokoro".into(),
                label: "Synthesize (Kokoro)".into(),
                bin: "sherpa-onnx-offline-tts".into(),
                args: vec![
                    "--kokoro-model={kokoro_model}".into(), "--kokoro-voices={kokoro_voices}".into(),
                    "--kokoro-tokens={kokoro_tokens}".into(), "--kokoro-data-dir={kokoro_data_dir}".into(),
                    "--kokoro-lexicon={kokoro_lexicon}".into(), "--sid={sid}".into(),
                    "--provider={provider}".into(), "--num-threads={num_threads}".into(),
                    "{flags}".into(), "--output-filename={output}".into(), "{text}".into(),
                ],
                progress: "lines".into(),
                output_ext: "wav".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "run-piper".into(),
                label: "Synthesize (Piper/VITS)".into(),
                bin: "sherpa-onnx-offline-tts".into(),
                args: vec![
                    "--vits-model={vits_model}".into(), "--vits-tokens={vits_tokens}".into(),
                    "--vits-data-dir={vits_data_dir}".into(), "--sid={vits_sid}".into(),
                    "--provider={provider}".into(), "--num-threads={num_threads}".into(),
                    "{flags}".into(), "--output-filename={output}".into(), "{text}".into(),
                ],
                progress: "lines".into(),
                output_ext: "wav".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "run-vad".into(),
                label: "Detect Speech (Silero)".into(),
                bin: "sherpa-onnx-vad".into(),
                args: vec![
                    "--silero-vad-model={vad_model}".into(), "--silero-vad-threshold={vad_threshold}".into(),
                    "--silero-vad-min-silence-duration={vad_min_silence}".into(),
                    "--silero-vad-min-speech-duration={vad_min_speech}".into(),
                    "--silero-vad-max-speech-duration={vad_max_speech}".into(),
                    "--silero-vad-window-size={vad_window}".into(),
                    "--num-threads={num_threads}".into(), "{input}".into(),
                ],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "sherpa-import".into(),
                label: "Import ONNX Model".into(),
                bin: "python3".into(),
                args: vec!["-c".into(), SHERPA_IMPORT_SCRIPT.into(), "{model_src}".into(), "{models_dest}".into()],
                progress: "lines".into(),
                ..Default::default()
            },
        ],
        share_accept: vec!["audio/*".into()],
        concepts: vec![
            concept(
                "parakeet-stt", "Parakeet TDT STT", "NeMo Transducer 0.6B v3 · threads, provider, decoding, hotwords",
                &["run-parakeet"],
                &["input", "num_threads", "provider", "decoding_method", "blank_penalty", "hotwords_file", "encoder", "decoder", "joiner", "tokens", "extra_flags"],
                vec![
                    preset("fast-cpu", "Fast CPU", "2 threads, greedy search", "run-parakeet", &[("num_threads", "2"), ("provider", "cpu"), ("decoding_method", "greedy_search")]),
                    preset("balanced-4t", "Balanced 4T", "4 threads, greedy search", "run-parakeet", &[("num_threads", "4"), ("provider", "cpu"), ("decoding_method", "greedy_search")]),
                    preset("beam-search", "Beam Search", "Modified beam search + hotwords", "run-parakeet", &[("num_threads", "4"), ("decoding_method", "modified_beam_search")]),
                ],
            ),
            concept(
                "whisper-stt", "Whisper int8 STT", "Multilingual Whisper · language, task, tail paddings, threads",
                &["run-whisper"],
                &["input", "whisper_language", "whisper_task", "tail_paddings", "num_threads", "provider", "whisper_encoder", "whisper_decoder", "whisper_tokens", "extra_flags"],
                vec![
                    preset("auto", "Auto Detect", "Auto language, 300 tail pad", "run-whisper", &[("whisper_language", ""), ("whisper_task", "transcribe"), ("tail_paddings", "300")]),
                    preset("en-fast", "English Fast", "Forced EN, 50 tail pad", "run-whisper", &[("whisper_language", "en"), ("whisper_task", "transcribe"), ("tail_paddings", "50")]),
                    preset("te-transcribe", "Telugu", "Forced Telugu (te)", "run-whisper", &[("whisper_language", "te"), ("whisper_task", "transcribe"), ("tail_paddings", "300")]),
                    preset("translate-en", "Translate → EN", "Translate any speech to English", "run-whisper", &[("whisper_language", ""), ("whisper_task", "translate"), ("tail_paddings", "300")]),
                ],
            ),
            concept(
                "kokoro-tts", "Kokoro-82M TTS", "54 real v1.0 voices (US/UK EN, Hindi, ES, FR, IT, JA, PT, ZH) + pace & lexicon",
                &["run-kokoro"],
                &["text", "output", "sid", "kokoro_length_scale", "num_threads", "provider", "kokoro_lexicon", "kokoro_model", "kokoro_voices", "kokoro_tokens", "kokoro_data_dir", "extra_flags"],
                vec![
                    preset("af-heart", "Heart (US F)", "Warm American English (sid 3)", "run-kokoro", &[("sid", "3:af_heart"), ("kokoro_length_scale", "1.0")]),
                    preset("af-bella", "Bella (US F)", "Expressive US female (sid 2)", "run-kokoro", &[("sid", "2:af_bella"), ("kokoro_length_scale", "1.0")]),
                    preset("am-michael", "Michael (US M)", "Deep US male (sid 16)", "run-kokoro", &[("sid", "16:am_michael"), ("kokoro_length_scale", "1.0")]),
                    preset("bf-emma", "Emma (UK F)", "British English female (sid 21)", "run-kokoro", &[("sid", "21:bf_emma"), ("kokoro_lexicon", "~/.local/share/vayu/models/kokoro-int8-multi-lang-v1_0/lexicon-gb-en.txt")]),
                    preset("hf-alpha", "Hindi Alpha (F)", "Hindi speaker (sid 31)", "run-kokoro", &[("sid", "31:hf_alpha"), ("kokoro_length_scale", "1.0")]),
                    preset("hm-omega", "Hindi Omega (M)", "Hindi male speaker (sid 33)", "run-kokoro", &[("sid", "33:hm_omega"), ("kokoro_length_scale", "1.0")]),
                ],
            ),
            concept(
                "piper-tts", "Piper / VITS TTS", "Lightweight VITS TTS · speaker, pace, noise scales",
                &["run-piper"],
                &["text", "output", "vits_sid", "length_scale", "noise_scale", "noise_scale_w", "num_threads", "provider", "vits_model", "vits_tokens", "vits_data_dir", "extra_flags"],
                vec![
                    preset("default", "Piper Default", "Natural 1.0x pace", "run-piper", &[("length_scale", "1.0"), ("noise_scale", "0.667"), ("noise_scale_w", "0.8")]),
                    preset("clear-slow", "Clear Slow", "Slightly slower articulation", "run-piper", &[("length_scale", "1.12"), ("noise_scale", "0.5"), ("noise_scale_w", "0.7")]),
                ],
            ),
            concept(
                "silero-vad", "Silero VAD v5", "Neural speech activity gate · thresholds, windows, timing",
                &["run-vad"],
                &["input", "vad_threshold", "vad_min_silence", "vad_min_speech", "vad_max_speech", "vad_window", "num_threads", "vad_model"],
                vec![
                    preset("balanced", "Balanced", "0.5 threshold, 0.5s silence", "run-vad", &[("vad_threshold", "0.5"), ("vad_min_silence", "0.5"), ("vad_min_speech", "0.25")]),
                    preset("sensitive", "Sensitive", "Catches quiet speech", "run-vad", &[("vad_threshold", "0.35"), ("vad_min_silence", "0.7"), ("vad_min_speech", "0.15")]),
                    preset("strict", "Strict Noise Gate", "Ignores background hum", "run-vad", &[("vad_threshold", "0.65"), ("vad_min_silence", "0.4"), ("vad_min_speech", "0.3")]),
                ],
            ),
            concept(
                "import-model", "Import Model", "Supported formats: .tar.bz2 / .tar.gz / .tar.xz archives, .onnx files, or model dirs (tokens.txt)",
                &["sherpa-import"],
                &["model_src", "models_dest"],
                vec![preset("default", "Import to Vayu models", "Safely extract or copy into ~/.local/share/vayu/models", "sherpa-import", &[("models_dest", "~/.local/share/vayu/models")])],
            ),
        ],
        ..Default::default()
    }
}

fn ollama_studio() -> ArtifactManifest {
    let live = vayu_voice::ollama::probe_ollama_voice_models(vayu_voice::ollama::DEFAULT_OLLAMA_URL);
    let mut stt_models: Vec<String> = live.iter().filter(|m| m.can_stt).map(|m| m.name.clone()).collect();
    if stt_models.is_empty() {
        stt_models = vec!["lfm3-omni:latest".into(), "gemma4:e2b".into()];
    }
    let mut tts_models: Vec<String> = live.iter().filter(|m| m.can_tts).map(|m| m.name.clone()).collect();
    if tts_models.is_empty() {
        tts_models = vec!["lfm3-omni:latest".into()];
    }
    // Pull ALL real voices reported by POST /api/show (e.g. all 39 voices for lfm3-omni:latest).
    let mut voices: Vec<String> = Vec::new();
    for m in live.iter().filter(|m| m.can_tts) {
        for v in &m.voices {
            if !voices.contains(v) {
                voices.push(v.clone());
            }
        }
    }
    if voices.is_empty() {
        voices.push("default".into());
    }
    let def_stt = stt_models[0].clone();
    let def_tts = tts_models[0].clone();
    let def_voice = voices[0].clone();
    let voice_count = voices.len();
    let stt_presets: Vec<ArtifactPreset> = stt_models
        .iter()
        .map(|m| {
            let id = m.replace([':', '.'], "-");
            let desc = if m.contains("gemma") { "STT only (audio capability; no speech/voices)" } else { "Audio transcription" };
            preset(&id, m, desc, "ollama-stt", &[("model", m), ("stt_format", "json"), ("temperature", "0")])
        })
        .collect();
    let mut tts_presets: Vec<ArtifactPreset> = Vec::new();
    for (pid, label, desc, v) in [
        ("default", "Default", "Model default voice (24 kHz mono WAV)", "default"),
        ("female-en-us", "Female EN-US", "American English female", "female-american-english"),
        ("male-en-us", "Male EN-US", "American English male", "male-american-english"),
        ("female-en-gb", "Female EN-GB", "British English female", "female-british-english"),
    ] {
        if voices.iter().any(|x| x == v) || (pid == "default" && tts_presets.is_empty()) {
            tts_presets.push(preset(pid, label, desc, "ollama-tts", &[("tts_model", &def_tts), ("voice", v), ("tts_format", "wav")]));
        }
    }
    let inspect_presets: Vec<ArtifactPreset> = stt_models
        .iter()
        .map(|m| {
            let id = format!("show-{}", m.replace([':', '.'], "-"));
            let desc = if live.iter().any(|x| x.name == *m && x.can_tts) {
                format!("Audio + speech ({} voices)", live.iter().find(|x| x.name == *m).map(|x| x.voices.len()).unwrap_or(0))
            } else {
                "Inspect /api/show capabilities".into()
            };
            preset(&id, m, &desc, "ollama-show", &[("model", m)])
        })
        .collect();

    ArtifactManifest {
        id: "ollama-studio".into(),
        name: "Ollama Inference".into(),
        description: format!("Live Ollama STT/TTS ({voice_count} voices from /api/show), capability probe & GGUF/safetensors/Modelfile import."),
        version: "0.40".into(),
        category: "Inference".into(),
        source: "builtin".into(),
        origin: "vayu-core".into(),
        platforms: vec!["linux".into(), "windows".into()],
        requires: ArtifactRequires {
            bins: vec!["curl".into(), "ollama".into(), "python3".into()],
            versions: BTreeMap::new(),
            install_hint: "Formats: .gguf, safetensors directory, or Modelfile. Note: gemma4:e2b is STT-only (no speech capability).".into(),
            install_cmd: "curl -fsSL https://ollama.com/install.sh | sh".into(),
            install_cmds: BTreeMap::from([("ollama".into(), "curl -fsSL https://ollama.com/install.sh | sh".into())]),
        },
        scopes: ArtifactScopes { projects: false, roots: vec!["media:pick".into(), "downloads".into()], network: "loopback".into() },
        fields: vec![
            field("base_url", "Ollama URL", "text", "", "advanced", "http://127.0.0.1:11434", "http://127.0.0.1:11434"),
            select_vec_field("model", "Audio / STT Model", "", "core", &def_stt, stt_models),
            select_vec_field("tts_model", "Speech / TTS Model", "", "core", &def_tts, tts_models),
            ArtifactField { id: "input".into(), label: "Audio WAV".into(), kind: "file".into(), group: "core".into(), accept: "audio/*".into(), required: true, ..Default::default() },
            field("text", "Text to speak", "text", "", "core", "Vayu voice ready.", "Up to 4,096 chars"),
            select_vec_field("voice", &format!("Voice ({voice_count} live from /api/show)"), "", "core", &def_voice, voices),
            select_field("tts_format", "Format", "", "advanced", "wav", &["wav", "pcm"]),
            select_field("stt_format", "Response format", "", "advanced", "json", &["json", "text", "verbose_json"]),
            select_field("language", "Language (ISO-639-1)", "", "core", "", &["", "en", "te", "hi", "ta", "es", "fr"]),
            num_field("temperature", "Temperature", "", "advanced", "0", 0.0, 1.0),
            field("output", "Output WAV", "text", "", "core", "", "Auto-named in output folder if blank"),
            // Import model
            ArtifactField { id: "model_src".into(), label: "GGUF / safetensors dir / Modelfile".into(), kind: "file".into(), group: "core".into(), accept: ".gguf".into(), hint: "/path/to/model.gguf, safetensors folder, or Modelfile".into(), ..Default::default() },
            field("import_tag", "Target Ollama tag", "text", "", "core", "", "e.g. my-voice:latest"),
            field("system_prompt", "Optional SYSTEM prompt", "text", "", "advanced", "", "Written into generated Modelfile"),
        ],
        actions: vec![
            ArtifactAction {
                id: "ollama-stt".into(),
                label: "Transcribe via Ollama".into(),
                bin: "python3".into(),
                args: vec![
                    "-c".into(), OLLAMA_STT_SCRIPT.into(),
                    "{base_url}".into(), "{model}".into(), "{input}".into(),
                    "{language}".into(), "{stt_format}".into(), "{temperature}".into(),
                ],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "ollama-tts".into(),
                label: "Synthesize via Ollama".into(),
                bin: "python3".into(),
                args: vec![
                    "-c".into(), OLLAMA_TTS_SCRIPT.into(),
                    "{base_url}".into(), "{tts_model}".into(), "{text}".into(),
                    "{voice}".into(), "{tts_format}".into(), "{output}".into(),
                ],
                progress: "lines".into(),
                output_ext: "wav".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "ollama-show".into(),
                label: "Inspect /api/show".into(),
                bin: "curl".into(),
                args: vec![
                    "-sS".into(), "-H".into(), "Content-Type: application/json".into(),
                    "-d".into(), "{\"model\":\"{model}\",\"verbose\":false}".into(),
                    "{base_url}/api/show".into(),
                ],
                progress: "json".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "ollama-import".into(),
                label: "Import into Ollama".into(),
                bin: "python3".into(),
                args: vec!["-c".into(), OLLAMA_IMPORT_SCRIPT.into(), "{model_src}".into(), "{import_tag}".into(), "{system_prompt}".into()],
                progress: "lines".into(),
                ..Default::default()
            },
        ],
        share_accept: vec!["audio/*".into()],
        concepts: vec![
            concept(
                "stt", "Audio Transcription (STT)", "Live models with \"audio\" capability (e.g. lfm3-omni, gemma4:e2b STT-only)",
                &["ollama-stt"],
                &["input", "model", "language", "stt_format", "temperature", "base_url"],
                stt_presets,
            ),
            concept(
                "tts", "Speech Synthesis (TTS)", &format!("Live \"speech\" models · {voice_count} real voices from /api/show (gemma4 has no TTS)"),
                &["ollama-tts"],
                &["text", "output", "tts_model", "voice", "tts_format", "base_url"],
                tts_presets,
            ),
            concept(
                "inspect", "Inspect Capabilities", "Query POST /api/show for audio, speech, vision, thinking & voices[]",
                &["ollama-show"],
                &["model", "base_url"],
                inspect_presets,
            ),
            concept(
                "import-model", "Import Model", "Supported formats: .gguf (single/split), safetensors directory, or Modelfile (ollama create)",
                &["ollama-import"],
                &["model_src", "import_tag", "system_prompt"],
                vec![preset("gguf", "Import GGUF", "Wrap .gguf in temp Modelfile and run ollama create", "ollama-import", &[])],
            ),
        ],
        ..Default::default()
    }
}

fn whisper_cpp_studio() -> ArtifactManifest {
    ArtifactManifest {
        id: "whisper-cpp-studio".into(),
        name: "whisper.cpp".into(),
        description: "GGML whisper-cli STT (flac, mp3, ogg, wav) + local ggml-*.bin model import.".into(),
        version: "1.7".into(),
        category: "Inference".into(),
        source: "builtin".into(),
        origin: "vayu-core".into(),
        platforms: vec!["linux".into(), "windows".into(), "android".into()],
        requires: ArtifactRequires {
            bins: vec!["whisper-cli".into(), "python3".into()],
            versions: BTreeMap::new(),
            install_hint: "Supported model format: GGML .bin (ggml-tiny.bin, ggml-base.bin, ggml-small.bin, ggml-large-v3-turbo.bin).".into(),
            install_cmd: "echo 'Install whisper.cpp via your package manager or Setup'".into(),
            install_cmds: BTreeMap::new(),
        },
        scopes: ArtifactScopes { projects: false, roots: vec!["media:pick".into(), "downloads".into()], network: "none".into() },
        fields: vec![
            ArtifactField { id: "input".into(), label: "Input audio".into(), kind: "file".into(), group: "core".into(), accept: "audio/*".into(), hint: "flac, mp3, ogg, wav".into(), required: true, ..Default::default() },
            field("model", "GGML model (.bin)", "file", "", "core", "~/.local/share/vayu/models/ggml-tiny.bin", "ggml-*.bin"),
            num_field("threads", "Threads (-t)", "-t", "core", "4", 1.0, 16.0),
            select_field("language", "Language (-l)", "-l", "core", "auto", &["auto", "en", "te", "hi", "ta", "es", "fr"]),
            ArtifactField { id: "translate".into(), label: "Translate to English (-tr)".into(), kind: "toggle".into(), flag: "-tr".into(), group: "core".into(), ..Default::default() },
            num_field("beam_size", "Beam size (-bs)", "-bs", "advanced", "5", 1.0, 10.0),
            num_field("temperature", "Temperature (-tp)", "-tp", "advanced", "0.0", 0.0, 1.0),
            ArtifactField { id: "extra_flags".into(), label: "Extra flags".into(), kind: "extra_flags".into(), group: "advanced".into(), ..Default::default() },
            ArtifactField { id: "model_src".into(), label: "GGML .bin file".into(), kind: "file".into(), group: "core".into(), accept: ".bin".into(), hint: "e.g. ~/Downloads/ggml-small.bin".into(), ..Default::default() },
            field("models_dest", "Models directory", "folder", "", "advanced", "~/.local/share/vayu/models", "~/.local/share/vayu/models"),
        ],
        actions: vec![
            ArtifactAction {
                id: "transcribe".into(),
                label: "Transcribe (whisper-cli)".into(),
                bin: "whisper-cli".into(),
                args: vec!["-m".into(), "{model}".into(), "-f".into(), "{input}".into(), "-nt".into(), "-np".into(), "{flags}".into()],
                progress: "lines".into(),
                ..Default::default()
            },
            ArtifactAction {
                id: "whisper-import".into(),
                label: "Import GGML Model".into(),
                bin: "python3".into(),
                args: vec!["-c".into(), WHISPER_IMPORT_SCRIPT.into(), "{model_src}".into(), "{models_dest}".into()],
                progress: "lines".into(),
                ..Default::default()
            },
        ],
        share_accept: vec!["audio/*".into()],
        concepts: vec![
            concept(
                "transcribe", "Transcribe Audio", "Run whisper-cli on flac/mp3/ogg/wav with full GGML decoding flags",
                &["transcribe"],
                &["input", "model", "threads", "language", "translate", "beam_size", "temperature", "extra_flags"],
                vec![
                    preset("fast-auto", "Auto Detect", "4 threads, auto language", "transcribe", &[("threads", "4"), ("language", "auto"), ("beam_size", "1")]),
                    preset("beam-en", "English Beam 5", "Higher accuracy English", "transcribe", &[("threads", "4"), ("language", "en"), ("beam_size", "5")]),
                    preset("translate", "Translate → EN", "Multilingual to English", "transcribe", &[("threads", "4"), ("language", "auto"), ("translate", "true")]),
                ],
            ),
            concept(
                "import-model", "Import Model", "Supported format: GGML .bin (ggml-tiny.bin, ggml-base.bin, ggml-small.bin, ggml-large-v3-turbo.bin)",
                &["whisper-import"],
                &["model_src", "models_dest"],
                vec![preset("default", "Import to Vayu models", "Copy ggml-*.bin into ~/.local/share/vayu/models", "whisper-import", &[("models_dest", "~/.local/share/vayu/models")])],
            ),
        ],
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inference_artifacts_declare_bins_voices_and_import_model() {
        let arts = inference_artifacts();
        assert_eq!(arts.len(), 3);
        assert_eq!(KOKORO_V1_VOICES.len(), 54);
        for a in arts {
            assert_eq!(a.category, "Inference");
            assert!(
                a.concepts.iter().any(|c| c.id == "import-model"),
                "artifact '{}' missing import-model concept",
                a.id
            );
            for act in &a.actions {
                assert!(
                    a.requires.bins.contains(&act.bin),
                    "artifact '{}' action '{}' uses undeclared bin '{}'",
                    a.id, act.id, act.bin
                );
            }
            for c in &a.concepts {
                for aid in &c.actions {
                    assert!(a.actions.iter().any(|x| &x.id == aid), "{}/{} missing action {aid}", a.id, c.id);
                }
                for fid in &c.fields {
                    assert!(a.fields.iter().any(|x| &x.id == fid), "{}/{} missing field {fid}", a.id, c.id);
                }
            }
        }
    }
}
