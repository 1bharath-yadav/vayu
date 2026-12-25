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

object SpeechCatalog {
    val sttProviders = listOf("android", "sarvam", "hex")
    val ttsProviders = listOf("android", "sarvam", "phonon")
    val languages = listOf("auto", "te-IN", "en-IN", "en-US", "hi-IN")

    val models: List<SpeechModelSpec> = listOf(
        SpeechModelSpec(
            id = "android-native",
            title = "Android Native SpeechRecognizer + TTS",
            kind = "STT + TTS (built-in)",
            size = "0 MB",
            languages = "te-IN, en-IN, en-US, hi-IN",
            backend = "OS System / Google Speech",
            command = "Already built in — tap Test Mic or Test Voice above",
            note = "Works out of the box with zero downloads. Supports offline packs installed in Android Settings > Languages.",
        ),
        SpeechModelSpec(
            id = "sarvam-cloud",
            title = "Sarvam AI (saaras:v4 + bulbul:v4-flash)",
            kind = "STT + TTS (cloud)",
            size = "0 MB local",
            languages = "Telugu + English codemix, Hindi, 10+ Indic",
            backend = "HTTPS REST (<250ms TTFB)",
            command = "curl -X POST https://api.sarvam.ai/text-to-speech -H 'api-subscription-key: KEY'",
            note = "Best Telugu + English codemix quality on mobile with zero RAM usage. Set your API key above to test live.",
        ),
        SpeechModelSpec(
            id = "silero-vad-v5",
            title = "Silero VAD v5",
            kind = "VAD (on-device)",
            size = "~2 MB",
            languages = "Language-agnostic",
            backend = "ONNX Runtime / LiteRT CPU",
            command = "curl -L -o silero_vad.onnx https://github.com/snakers4/silero-vad/raw/master/src/silero_vad/data/silero_vad.onnx",
            note = "Tiny voice-activity gate that saves battery by waking STT only during real speech.",
        ),
        SpeechModelSpec(
            id = "moonshine-tiny",
            title = "Moonshine Tiny / Base",
            kind = "STT (on-device)",
            size = "27–62 MB",
            languages = "English (ultra-low latency)",
            backend = "ONNX / LiteRT OpenCL",
            command = "pip install useful-moonshine-onnx && python -m moonshine_onnx.download tiny",
            note = "Fastest offline English command STT for low-RAM Android phones.",
        ),
        SpeechModelSpec(
            id = "whisper-cpp",
            title = "whisper.cpp (tiny / small q5_1)",
            kind = "STT (on-device)",
            size = "32–190 MB",
            languages = "Multilingual (Telugu, Hindi, English)",
            backend = "GGML-Vulkan / ARM NEON",
            command = "pkg install git cmake clang && git clone https://github.com/ggml-org/whisper.cpp && cmake -B whisper.cpp/build -S whisper.cpp -DGGML_VULKAN=ON",
            note = "Best fully offline Telugu + multilingual STT option on Android devices with >= 4 GB RAM.",
        ),
        SpeechModelSpec(
            id = "parakeet-tdt",
            title = "NVIDIA Parakeet TDT 0.6B (int8)",
            kind = "STT (on-device)",
            size = "~620 MB",
            languages = "English / European",
            backend = "ONNX / sherpa-onnx",
            command = "curl -LO https://github.com/k2-fsa/sherpa-onnx/releases/latest",
            note = "Desktop-grade accuracy via sherpa-onnx on flagship Snapdragon/Tensor devices (8 GB+ RAM).",
        ),
        SpeechModelSpec(
            id = "piper-kokoro",
            title = "Piper / Phonon Local TTS",
            kind = "TTS (local / host)",
            size = "20–85 MB",
            languages = "English + community voices",
            backend = "Desktop RPC (:8880) or ONNX",
            command = "vayu voice status",
            note = "Use desktop Phonon TTS via Vayu daemon or pair with Sarvam AI for natural Telugu voices.",
        ),
    )
}
