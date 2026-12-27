package dev.vayu.bubble

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import android.widget.Toast
import java.io.File
import java.io.FileNotFoundException

/**
 * Minimal zero-dependency read-only ContentProvider so output files from Artifacts
 * open cleanly in Android's video/audio/image/document apps via `FLAG_GRANT_READ_URI_PERMISSION`.
 */
class VayuFileProvider : ContentProvider() {
    override fun onCreate(): Boolean = true

    override fun getType(uri: Uri): String = mimeForPath(resolveSafe(uri)?.path.orEmpty())

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor? {
        val file = resolveSafe(uri) ?: return null
        val cols = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        val cursor = MatrixCursor(cols, 1)
        val row = cols.map { col ->
            when (col) {
                OpenableColumns.DISPLAY_NAME -> file.name
                OpenableColumns.SIZE -> file.length()
                else -> null
            }
        }
        cursor.addRow(row)
        return cursor
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode.contains('w', ignoreCase = true)) {
            throw SecurityException("VayuFileProvider is read-only")
        }
        val file = resolveSafe(uri) ?: throw FileNotFoundException("Not accessible: $uri")
        if (!file.isFile) throw FileNotFoundException("File not found: ${file.name}")
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int = 0

    private fun resolveSafe(uri: Uri): File? {
        val raw = uri.getQueryParameter("path")?.takeIf { it.isNotBlank() } ?: return null
        val canon = runCatching { File(raw).canonicalPath }.getOrNull() ?: return null
        val ctx = context ?: return null
        val allowedRoots = listOfNotNull(
            "/storage/emulated/0",
            "/sdcard",
            runCatching { ctx.cacheDir.canonicalPath }.getOrNull(),
            runCatching { ctx.filesDir.canonicalPath }.getOrNull(),
        )
        return if (allowedRoots.any { root -> canon == root || canon.startsWith("$root/") }) {
            File(canon)
        } else {
            null
        }
    }

    companion object {
        const val AUTHORITY = "dev.vayu.bubble.files"

        fun uriForPath(path: String): Uri =
            Uri.Builder()
                .scheme("content")
                .authority(AUTHORITY)
                .appendPath("file")
                .appendQueryParameter("path", path)
                .build()

        fun mimeForPath(path: String): String {
            val ext = path.substringAfterLast('.', "").lowercase()
            val mapped = when (ext) {
                "mp4", "m4v", "webm", "mkv", "mov", "avi" -> "video/$ext"
                "mp3" -> "audio/mpeg"
                "m4a", "aac" -> "audio/mp4"
                "wav" -> "audio/wav"
                "flac" -> "audio/flac"
                "ogg", "opus" -> "audio/ogg"
                "gif" -> "image/gif"
                "png" -> "image/png"
                "jpg", "jpeg" -> "image/jpeg"
                "webp" -> "image/webp"
                "pdf" -> "application/pdf"
                "txt", "log", "json", "md" -> "text/plain"
                else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)
            }
            return mapped ?: "*/*"
        }

        fun readerHint(path: String): String = when {
            mimeForPath(path).startsWith("video/") -> "Video"
            mimeForPath(path).startsWith("audio/") -> "Audio"
            mimeForPath(path).startsWith("image/") -> "Image"
            else -> "File"
        }

        fun openFile(ctx: Context, path: String) {
            val file = File(path)
            if (!file.exists()) {
                Toast.makeText(ctx, "File lives in Termux temp — pick an output folder to open directly", Toast.LENGTH_LONG).show()
                return
            }
            val uri = uriForPath(file.absolutePath)
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, mimeForPath(path))
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            runCatching { ctx.startActivity(Intent.createChooser(intent, "Open ${readerHint(path)}")) }
                .onFailure { Toast.makeText(ctx, "No app available to open ${file.name}", Toast.LENGTH_SHORT).show() }
        }

        fun shareFiles(ctx: Context, paths: List<String>) {
            val existing = paths.map(::File).filter { it.exists() }
            if (existing.isEmpty()) {
                Toast.makeText(ctx, "No accessible output files in shared storage", Toast.LENGTH_SHORT).show()
                return
            }
            val intent = if (existing.size == 1) {
                Intent(Intent.ACTION_SEND).apply {
                    type = mimeForPath(existing[0].absolutePath)
                    putExtra(Intent.EXTRA_STREAM, uriForPath(existing[0].absolutePath))
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
            } else {
                val uris = ArrayList<Uri>(existing.map { uriForPath(it.absolutePath) })
                val commonMime = existing.map { mimeForPath(it.absolutePath).substringBefore('/') }
                    .distinct()
                    .singleOrNull()
                    ?.let { "$it/*" } ?: "*/*"
                Intent(Intent.ACTION_SEND_MULTIPLE).apply {
                    type = commonMime
                    putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
            }
            runCatching { ctx.startActivity(Intent.createChooser(intent, "Share output")) }
        }
    }
}
