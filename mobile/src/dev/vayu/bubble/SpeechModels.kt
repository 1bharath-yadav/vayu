package dev.vayu.bubble

data class SpeechModelSpec(
    val id: String,
    val title: String,
    val kind: String,
    val size: String,
    val languages: String,
    val backend: String,
    val command: String,
    val note: String,
)

/** Pure display metadata for voice providers & selectable speech models; installs live in `SetupCatalog`. */
object SpeechCatalog {
    val sttProviders = listOf("android", "sarvam", "termux", "hex")
    val ttsProviders = listOf("android", "sarvam", "termux", "phonon")
    val languages = listOf("auto", "te-IN", "en-IN", "en-US", "hi-IN")

    val models: List<SpeechModelSpec> = listOf(
        SpeechModelSpec(
            id = "android-native",
            title = "Android Native Speech + TTS",
            kind = "STT + TTS",
            size = "Built-in",
            languages = "te-IN, en-IN, en-US, hi-IN",
            backend = "OS System / Google Speech",
            command = "",
            note = "Zero downloads; supports offline language packs in Android Settings.",
        ),
        SpeechModelSpec(
            id = "sarvam-cloud",
            title = "Sarvam AI (saaras:v4 + bulbul:v4-flash)",
            kind = "STT + TTS",
            size = "Cloud",
            languages = "Telugu + English codemix, Indic",
            backend = "HTTPS REST (<250ms TTFB)",
            command = "",
            note = "Best Telugu + English codemix quality with zero mobile RAM use.",
        ),
        SpeechModelSpec(
            id = "silero-vad-v5",
            title = "Silero VAD v5",
            kind = "VAD",
            size = "~2 MB",
            languages = "Language-agnostic",
            backend = "ONNX / LiteRT CPU",
            command = "",
            note = "Wakes STT only during speech to save battery.",
        ),
        SpeechModelSpec(
            id = "moonshine-tiny",
            title = "Moonshine Tiny (English)",
            kind = "STT",
            size = "~27 MB",
            languages = "English (ultra-low latency)",
            backend = "Binary wheel / ONNX",
            command = "",
            note = "Fast offline English voice commands on low-RAM devices.",
        ),
        SpeechModelSpec(
            id = "sherpa-onnx",
            title = "sherpa-onnx (Parakeet / Whisper / Piper)",
            kind = "STT + TTS",
            size = "~18 MB",
            languages = "English, Telugu, multilingual",
            backend = "Prebuilt wheel (zero compile)",
            command = "",
            note = "Best zero-compile offline speech toolkit on Android/Termux.",
        ),
        SpeechModelSpec(
            id = "whisper-cpp",
            title = "whisper.cpp (tiny / small q5_1)",
            kind = "STT",
            size = "~75 MB",
            languages = "Telugu, Hindi, English",
            backend = "Pkg / Vulkan / NEON",
            command = "",
            note = "Strong offline multilingual STT for devices with >= 4 GB RAM.",
        ),
    )
}
