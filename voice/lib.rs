//! Zero-TLS-crate cross-platform voice utilities: Unicode/Indic TTS filtering,
//! `sherpa-onnx` / `whisper-cli` adapter probes, Sarvam curl client, and OpenAI-compatible HTTP TTS.

pub mod adapters;
pub mod filter;
pub mod neutts;
pub mod ollama;
pub mod providers;
pub mod sarvam;

pub use adapters::{
    VoiceAdapterInfo, find_sherpa_tts_dir_in, find_sherpa_whisper_dir_in, find_silero_vad_model,
    find_whisper_model_in, parse_voice_sid, probe_voice_adapters, silero_vad_filter_wav,
    synthesize_with_sherpa_onnx,
    synthesize_with_sherpa_onnx_voice, transcribe_with_sherpa_onnx,
    transcribe_with_sherpa_onnx_model, transcribe_with_whisper_cli,
};

pub use filter::{is_speakable_text, strip_markdown_for_tts, tokenize_unicode};
pub use neutts::{
    DEFAULT_NEUTTS_MODEL, NeuTtsPaths, NeuTtsRuntime, build_neutts_cli_args,
    discover_neutts_paths, is_neutts_available, neutts_speak_wav, probe_neutts_runtime,
};
pub use ollama::{
    DEFAULT_OLLAMA_URL, OllamaVoiceModel, is_ollama_reachable, ollama_speak_wav, ollama_transcribe,
    probe_ollama_voice_models,
};
pub use providers::{
    VoiceProviderStatus, is_sherpa_available, openai_speech_pcm, probe_providers, probe_tcp,
};
pub use sarvam::{
    build_stt_curl_args, build_tts_curl_args, decode_base64, resolve_sarvam_api_key,
    stt_transcribe_file, tts_synthesize,
};
