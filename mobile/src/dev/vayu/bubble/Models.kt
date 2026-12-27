package dev.vayu.bubble

data class SwarmWorker(
    val id: String,
    val agent: String,
    val status: String,
    val task: String = "",
    val stalled: Boolean = false,
)

data class SwarmLinkEvent(
    val from: String,
    val to: String,
    val seq: Long,
)

data class SwarmSnapshot(
    val online: Boolean,
    val workers: List<SwarmWorker>,
    val links: List<SwarmLinkEvent>,
    val linkSeq: Long,
)

data class DaemonSnapshot(
    val online: Boolean,
    val voice: String,
    val phase: String,
    val text: String,
    val platform: String,
    val hudHidden: Boolean,
    val latencyMs: Long,
    val workers: List<SwarmWorker>,
    val error: String = "",
) {
    companion object {
        fun offline(reason: String = "Offline"): DaemonSnapshot = DaemonSnapshot(
            online = false,
            voice = "OFFLINE",
            phase = "disconnected",
            text = reason,
            platform = "-",
            hudHidden = false,
            latencyMs = -1L,
            workers = emptyList(),
            error = reason,
        )
    }
}

data class GpuCapabilities(
    val abi: String,
    val sdkInt: Int,
    val cpuCores: Int,
    val totalRamMb: Long,
    val availRamMb: Long,
    val glEsVersion: String,
    val vulkanSupported: Boolean,
    val vulkanLevel: Int,
    val vulkanVersion: String,
    val socHint: String,
    val recommendedBackend: String,
    val recommendationReason: String,
)

data class ArtifactItem(
    val id: String,
    val name: String,
    val description: String,
    val version: String,
    val category: String,
    val source: String,
    val installHint: String,
    val installCmd: String,
    val hasHtml: Boolean,
    val binStatus: Map<String, Boolean>,
    val requiredVersions: Map<String, String> = emptyMap(),
    val installCmds: Map<String, String> = emptyMap(),
    val savedPresets: List<org.json.JSONObject> = emptyList(),
    val manifestJson: org.json.JSONObject,
)

data class JobItem(
    val id: String,
    val artifactId: String,
    val actionId: String,
    val label: String,
    val status: String, // "running" | "done" | "failed" | "cancelled"
    val progressPct: Float?,
    val statusLine: String,
    val outputPath: String,
    val outputs: List<String> = emptyList(),
    val exitCode: Int?,
    val logs: List<String>,
)
