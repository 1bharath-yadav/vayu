package dev.vayu.bubble

data class ModelOption(
    val id: String,
    val label: String,
    val meta: String,
    val setupId: String? = null,
    val alwaysAvailable: Boolean = false,
)

data class EngineOption(
    val id: String,
    val label: String,
    val tag: String, // "Built-in" | "Local" | "Cloud" | "LAN" | "Linux"
    val models: List<ModelOption>,
)

data class VisionLayerSpec(
    val id: String,
    val title: String,
    val role: String,
    val setupId: String? = null,
    val alwaysOn: Boolean = false,
    val configurable: Boolean = false,
)

/**
 * Dynamic engine/model view backed by `CatalogStore` (`ops/models.json`) and live
 * Termux/Ollama probes. Never hardcodes downloadable model catalogs.
 */
object InferenceCatalog {
    val languages = listOf("auto", "te-IN", "en-IN", "en-US", "hi-IN")
    val vadSetupId = "silero-vad-v5"
    val vadTitle = "Silero VAD v5"
    val vadRole = "Activity detection · Always on"

    private fun fromCatalog(runtimeId: String, kind: String): List<ModelOption> =
        CatalogStore.modelsFor(runtimeId, kind).map { m ->
            ModelOption(id = m.id, label = m.label, meta = m.size, setupId = m.id)
        }

    private fun ollamaOptions(ollamaTags: Set<String>): List<ModelOption> {
        val live = ollamaTags.map { tag ->
            ModelOption(id = tag, label = tag, meta = "Pulled", alwaysAvailable = true)
        }
        val catalog = CatalogStore.modelsFor("ollama").map { m ->
            ModelOption(id = m.id, label = m.label, meta = m.size, setupId = m.id)
        }
        return (live + catalog).distinctBy { it.label }
    }

    fun sttEngines(ollamaTags: Set<String> = emptySet()): List<EngineOption> = listOf(
        EngineOption("android", "Android", "Built-in", listOf(
            ModelOption("system-speech", "System Speech", "On-device", alwaysAvailable = true),
            ModelOption("google-speech", "Google Speech", "Online", alwaysAvailable = true),
        )),
        EngineOption("sherpa-onnx", "sherpa-onnx", "Local", fromCatalog("sherpa-onnx", "stt")),
        EngineOption("whisper-cpp", "whisper.cpp", "Local", fromCatalog("whisper-cpp", "stt")),
        EngineOption("sarvam", "Sarvam", "Cloud", listOf(
            ModelOption("saaras-v4-codemix", "saaras:v4 (codemix)", "te/hi/en", alwaysAvailable = true),
            ModelOption("saaras-v4-en", "saaras:v4 (translate)", "→ en", alwaysAvailable = true),
        )),
        EngineOption("termux", "Termux:API", "Built-in", listOf(
            ModelOption("termux-stt", "termux-speech-to-text", "OS", setupId = "termux-api"),
        )),
        EngineOption("ollama", "Ollama", "LAN", ollamaOptions(ollamaTags)),
    )

    fun ttsEngines(ollamaTags: Set<String> = emptySet()): List<EngineOption> = listOf(
        EngineOption("android", "Android", "Built-in", listOf(
            ModelOption("system-tts", "System TTS", "On-device", alwaysAvailable = true),
        )),
        EngineOption("sherpa-onnx", "sherpa-onnx", "Local", fromCatalog("sherpa-onnx", "tts")),
        EngineOption("sarvam", "Sarvam", "Cloud", listOf(
            ModelOption("bulbul-v4-flash", "bulbul:v4-flash", "te-IN / en-IN", alwaysAvailable = true),
        )),
        EngineOption("termux", "Termux:API", "Built-in", listOf(
            ModelOption("termux-tts", "termux-tts-speak", "OS", setupId = "termux-api"),
        )),
        EngineOption("ollama", "Ollama", "LAN", ollamaOptions(ollamaTags)),
        EngineOption("openai-http", "OpenAI HTTP", "LAN", listOf(
            ModelOption("openai-speech", "POST /v1/audio/speech", ":8880", alwaysAvailable = true),
        )),
    )

    fun vlmEngines(ollamaTags: Set<String> = emptySet()): List<EngineOption> = listOf(
        EngineOption("llama.cpp", "llama.cpp", "Local", fromCatalog("llama-cpp", "vlm")),
        EngineOption("ollama", "Ollama", "LAN", ollamaOptions(ollamaTags)),
        EngineOption("openvino", "OpenVINO", "Linux", listOf(
            ModelOption("icon_detect_v3+siglip2", "icon_detect_v3 + siglip2", "Iris Xe", alwaysAvailable = true),
        )),
    )

    /** Honest live Observe pipeline matching what `vayu observe` actually runs on Android. */
    val visionLayers: List<VisionLayerSpec> = listOf(
        VisionLayerSpec("fast-ax", "Fast AX (:7880)", "In-process UI tree (<30 ms)", setupId = null),
        VisionLayerSpec("uiautomator", "uiautomator dump", "Self-ADB / rish fallback", setupId = null),
        VisionLayerSpec("tesseract", "Tesseract OCR", "Text bboxes (sparse / WebView)", setupId = "tesseract"),
        VisionLayerSpec("vlm", "VLM Grounding", "llama.cpp / Ollama", setupId = "llama-cpp", configurable = true),
        VisionLayerSpec("raw-grid", "Raw Grid", "dhash + A1..H8", alwaysOn = true),
    )

    fun find(list: List<EngineOption>, id: String): EngineOption =
        list.firstOrNull { it.id == id } ?: list.first()

    /** Return ONLY models actually installed/probed (or built-in/cloud/live-pulled). */
    fun availableModels(engine: EngineOption, installedIds: Set<String>, termuxApiInstalled: Boolean): List<ModelOption> =
        engine.models.filter { m ->
            when {
                m.alwaysAvailable -> true
                m.setupId == "termux-api" -> termuxApiInstalled || installedIds.contains("termux-api")
                m.setupId != null -> installedIds.contains(m.setupId)
                else -> false
            }
        }

    fun formatValue(list: List<EngineOption>, engineId: String, modelId: String?, installedIds: Set<String>, termuxApiInstalled: Boolean): String {
        val eng = find(list, engineId)
        val avail = availableModels(eng, installedIds, termuxApiInstalled)
        val cur = avail.firstOrNull { it.id == modelId || it.label == modelId } ?: avail.firstOrNull()
        return if (cur != null) "${eng.label} · ${cur.label}" else "${eng.label} · Not installed"
    }
}
