package dev.vayu.bubble

data class SwarmWorker(
    val id: String,
    val agent: String,
    val status: String,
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

data class RuntimeSpec(
    val id: String,
    val title: String,
    val androidMode: String,
    val remoteBridge: String,
    val installCmd: String,
    val launchCmd: String,
    val note: String,
)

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
