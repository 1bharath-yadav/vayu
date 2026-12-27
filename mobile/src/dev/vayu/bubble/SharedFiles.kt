package dev.vayu.bubble

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import java.io.File

/**
 * Canonical Android ↔ Termux shared file inbox (`/storage/emulated/0/Download/Vayu/shared/`).
 * Uses Scoped-Storage `MediaStore.Downloads` (`IS_PENDING = 1 → 0`, zero extra permissions on
 * Android 10–16) so native Termux CLI tools (`ffmpeg`, `sherpa-onnx`, `python`) get real POSIX paths.
 */
object SharedFiles {
    const val RELATIVE_DIR = "Download/Vayu/shared"
    private const val BUFFER_BYTES = 64 * 1024

    fun sanitizeName(raw: String, fallback: String): String {
        val cleaned = raw
            .replace(Regex("[^a-zA-Z0-9._-]"), "_")
            .replace(Regex("_+"), "_")
            .trim('_', '.')
        return cleaned.ifBlank { fallback }.take(120)
    }

    private fun resolveDisplayName(ctx: Context, uri: Uri, fallback: String): String {
        var name = fallback
        runCatching {
            ctx.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0)?.takeIf { it.isNotBlank() }?.let { name = it }
            }
        }
        return sanitizeName(name, fallback)
    }

    fun stageUriToShared(ctx: Context, uri: Uri, index: Int = 0): String? {
        val fileName = "${System.currentTimeMillis()}_${index}_${resolveDisplayName(ctx, uri, "shared_${index + 1}.bin")}"
        val resolver = ctx.contentResolver
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            runCatching {
                val values = ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, fileName)
                    put(MediaStore.MediaColumns.RELATIVE_PATH, RELATIVE_DIR)
                    put(MediaStore.MediaColumns.IS_PENDING, 1)
                }
                val destUri = resolver.insert(
                    MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
                    values,
                ) ?: return null
                val copied = resolver.openInputStream(uri)?.use { ins ->
                    resolver.openOutputStream(destUri)?.use { out ->
                        ins.copyTo(out, bufferSize = BUFFER_BYTES)
                        true
                    } ?: false
                } ?: false
                if (!copied) {
                    runCatching { resolver.delete(destUri, null, null) }
                    return null
                }
                values.clear()
                values.put(MediaStore.MediaColumns.IS_PENDING, 0)
                resolver.update(destUri, values, null, null)
                "/storage/emulated/0/$RELATIVE_DIR/$fileName"
            }.getOrNull()
        } else {
            runCatching {
                val dir = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Vayu/shared")
                dir.mkdirs()
                val dest = File(dir, fileName)
                resolver.openInputStream(uri)?.use { ins ->
                    dest.outputStream().use { out -> ins.copyTo(out, bufferSize = BUFFER_BYTES) }
                }
                if (dest.isFile && dest.length() > 0L) dest.absolutePath else null
            }.getOrNull()
        }
    }

    fun stageUrisToShared(ctx: Context, uris: List<Uri>): List<String> =
        uris.mapIndexedNotNull { idx, uri -> stageUriToShared(ctx, uri, idx) }

    @Suppress("DEPRECATION")
    fun extractSharedUris(intent: Intent?): List<Uri> {
        if (intent == null) return emptyList()
        val out = mutableListOf<Uri>()
        when (intent.action) {
            Intent.ACTION_SEND -> {
                val single = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    intent.getParcelableExtra(Intent.EXTRA_STREAM)
                }
                if (single != null) out.add(single)
            }
            Intent.ACTION_SEND_MULTIPLE -> {
                val list = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java)
                } else {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
                }
                if (list != null) out.addAll(list.filterNotNull())
            }
        }
        if (out.isEmpty()) {
            intent.clipData?.let { cd ->
                for (i in 0 until cd.itemCount) cd.getItemAt(i)?.uri?.let(out::add)
            }
        }
        return out
    }

    fun extractSharedText(intent: Intent?): String? {
        if (intent?.action != Intent.ACTION_SEND) return null
        return intent.getStringExtra(Intent.EXTRA_TEXT)?.trim()?.takeIf { it.isNotEmpty() }
    }
}
