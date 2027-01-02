//! Ollama & whisper.cpp inference artifact manifests (split from `artifact_inferences.rs`).

use crate::artifact_inferences::{
    OLLAMA_IMPORT_SCRIPT, OLLAMA_STT_SCRIPT, OLLAMA_TTS_SCRIPT, WHISPER_IMPORT_SCRIPT, concept,
    field, num_field, preset, select_field, select_vec_field,
};
use crate::artifacts::{ArtifactAction, ArtifactField, ArtifactManifest, ArtifactPreset, ArtifactRequires, ArtifactScopes};
use std::collections::BTreeMap;

pub(super) fn ollama_studio() -> ArtifactManifest {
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

pub(super) fn whisper_cpp_studio() -> ArtifactManifest {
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
            bins: vec!["whisper-cli".into(), "python3".into(), "model:ggml-tiny.bin".into()],
            versions: BTreeMap::new(),
            install_hint: "Supported model format: GGML .bin (ggml-tiny.bin, ggml-base.bin, ggml-small.bin, ggml-large-v3-turbo.bin).".into(),
            install_cmd: "echo 'Install whisper.cpp via your package manager or Setup'".into(),
            install_cmds: BTreeMap::from([(
                "model:ggml-tiny.bin".into(),
                "mkdir -p \"$HOME/.local/share/vayu/models\" && curl -fsSL -o \"$HOME/.local/share/vayu/models/ggml-tiny.bin\" https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin".into(),
            )]),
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

