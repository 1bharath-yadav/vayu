//! Zero-TLS-crate voice utilities: Unicode/Indic TTS filtering, Sarvam curl client, and Phonon HTTP.

pub mod adapters;
pub mod filter;
pub mod providers;
pub mod sarvam;

pub use adapters::{
    VoiceAdapterInfo, find_silero_vad_model, find_whisper_model_in, probe_voice_adapters,
    transcribe_with_whisper_cli,
};

pub use filter::{is_speakable_text, strip_markdown_for_tts, tokenize_unicode};
pub use providers::{
    VoiceProviderStatus, is_hex_available, phonon_synthesize_pcm, probe_providers, probe_tcp,
};
pub use sarvam::{
    build_stt_curl_args, build_tts_curl_args, decode_base64, resolve_sarvam_api_key,
    stt_transcribe_file, tts_synthesize,
};
