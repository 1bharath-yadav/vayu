package dev.vayu.bubble

import android.app.ActivityManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build

object DeviceGpuProbe {
    fun probe(context: Context): GpuCapabilities {
        val pm = context.packageManager
        val am = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
        val memInfo = ActivityManager.MemoryInfo()
        am.getMemoryInfo(memInfo)

        val totalMb = memInfo.totalMem / (1024L * 1024L)
        val availMb = memInfo.availMem / (1024L * 1024L)
        val glEs = am.deviceConfigurationInfo.glEsVersion ?: "unknown"

        val hasVulkan = pm.hasSystemFeature(PackageManager.FEATURE_VULKAN_HARDWARE_VERSION)
        val vulkanLevel = pm.systemAvailableFeatures
            .firstOrNull { it.name == PackageManager.FEATURE_VULKAN_HARDWARE_LEVEL }
            ?.version ?: -1
        val rawVulkanVer = pm.systemAvailableFeatures
            .firstOrNull { it.name == PackageManager.FEATURE_VULKAN_HARDWARE_VERSION }
            ?.version ?: 0
        val vulkanVer = if (rawVulkanVer > 0) {
            val major = (rawVulkanVer ushr 22) and 0x3FF
            val minor = (rawVulkanVer ushr 12) and 0x3FF
            val patch = rawVulkanVer and 0xFFF
            "$major.$minor.$patch"
        } else {
            "none"
        }

        val abi = Build.SUPPORTED_ABIS.firstOrNull() ?: "unknown"
        val soc = if (Build.VERSION.SDK_INT >= 31) {
            "${Build.SOC_MANUFACTURER} ${Build.SOC_MODEL}".trim()
        } else {
            Build.HARDWARE ?: "unknown"
        }
        val socLower = soc.lowercase()

        val (backend, reason) = when {
            socLower.contains("qualcomm") || socLower.contains("snapdragon") || socLower.contains("qcom") ->
                "QNN Hexagon + LiteRT OpenCL" to "Snapdragon detected; QNN gives fastest decode (NPU) and LiteRT/llama.cpp OpenCL works cleanly on Adreno."
            socLower.contains("tensor") ->
                "LiteRT-LM (GPU/TPU delegate)" to "Google Tensor pairs best with LiteRT CompiledModel (OpenCL GPU + NPU fallback)."
            abi == "x86_64" ->
                "Remote Host GPU + Vulkan" to "x86_64 Waydroid/emulator detected; prefer desktop Vayu/OpenVINO/Iris Xe RPC, or Vulkan for local tests."
            hasVulkan && vulkanLevel >= 1 && totalMb >= 6000 ->
                "llama.cpp GGML-Vulkan / LiteRT GPU" to "Vulkan level $vulkanLevel ($vulkanVer) with ${totalMb} MB RAM supports local Q4/Q5 GGUF or LiteRT OpenCL."
            totalMb >= 4000 ->
                "LiteRT OpenCL / XNNPACK CPU" to "OpenCL or ARM NEON CPU fallback avoids older mobile Vulkan driver crashes."
            else ->
                "Remote RPC Bridge (Recommended)" to "Low RAM (${totalMb} MB); offload LLM & heavy perception to desktop Vayu daemon."
        }

        return GpuCapabilities(
            abi = abi,
            sdkInt = Build.VERSION.SDK_INT,
            cpuCores = Runtime.getRuntime().availableProcessors(),
            totalRamMb = totalMb,
            availRamMb = availMb,
            glEsVersion = glEs,
            vulkanSupported = hasVulkan,
            vulkanLevel = vulkanLevel,
            vulkanVersion = vulkanVer,
            socHint = soc.ifBlank { Build.HARDWARE ?: "unknown" },
            recommendedBackend = backend,
            recommendationReason = reason,
        )
    }
}
