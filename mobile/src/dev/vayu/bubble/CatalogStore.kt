package dev.vayu.bubble

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

data class RuntimeEntry(
    val id: String,
    val group: String,
    val title: String,
    val badge: String,
    val size: String,
    val kind: String,
    val probeBin: String,
    val installCmd: String,
)

data class ModelEntry(
    val id: String,
    val runtime: String,
    val kind: String, // "stt" | "tts" | "vad" | "vlm" | "ocr"
    val label: String,
    val size: String,
    val match: String,
    val installCmd: String,
)

/**
 * Zero-backend auto-updating model catalog.
 * Fetches `ops/models.json` from jsDelivr (ETag + 24h TTL, GitHub raw fallback) and caches locally.
 * Runtime install state comes from Termux `RUN_COMMAND` probes, not hardcoded assumptions.
 */
object CatalogStore {
    private const val PRIMARY_URL = "https://cdn.jsdelivr.net/gh/1bharath-yadav/vayu@main/ops/models.json"
    private const val FALLBACK_URL = "https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/models.json"
    private const val TTL_MS = 24L * 60L * 60L * 1000L
    private const val PREF_ETAG = "catalog_etag"
    private const val PREF_CHECKED = "catalog_checked_ms"
    private const val CACHE_FILE = "models-catalog.json"

    @Volatile var runtimes: List<RuntimeEntry> = emptyList()
        private set
    @Volatile var models: List<ModelEntry> = emptyList()
        private set
    @Volatile var updatedAt: String = ""
        private set
    @Volatile var lastSource: String = "empty"
        private set

    fun loadCached(context: Context) {
        val f = File(context.filesDir, CACHE_FILE)
        if (f.isFile && runCatching { parse(f.readText(), "cache") }.getOrDefault(false)) {
            return
        }
        runCatching {
            val bundled = context.assets.open("models.json").bufferedReader().use { it.readText() }
            parse(bundled, "bundled")
        }
    }

    /** Refresh catalog from CDN (respects ETag + 24h TTL unless `force = true`). Returns true if updated. */
    fun refresh(context: Context, force: Boolean = false): Boolean {
        val prefs = context.getSharedPreferences(MainActivity.PREFS, Context.MODE_PRIVATE)
        val last = prefs.getLong(PREF_CHECKED, 0L)
        if (!force && runtimes.isNotEmpty() && System.currentTimeMillis() - last < TTL_MS) {
            return false
        }
        val etag = if (force) "" else prefs.getString(PREF_ETAG, "").orEmpty()
        for (url in listOf(PRIMARY_URL, FALLBACK_URL)) {
            val res = runCatching { fetchUrl(url, etag) }.getOrNull() ?: continue
            if (res.code == 304) {
                prefs.edit().putLong(PREF_CHECKED, System.currentTimeMillis()).apply()
                lastSource = "cdn (304)"
                return false
            }
            if (res.code == 200 && res.body.isNotBlank()) {
                if (parse(res.body, if (url == PRIMARY_URL) "cdn" else "github")) {
                    File(context.filesDir, CACHE_FILE).writeText(res.body)
                    prefs.edit()
                        .putLong(PREF_CHECKED, System.currentTimeMillis())
                        .putString(PREF_ETAG, res.etag)
                        .apply()
                    return true
                }
            }
        }
        return false
    }

    private data class HttpRes(val code: Int, val body: String, val etag: String)

    private fun fetchUrl(urlStr: String, etag: String): HttpRes {
        val conn = (URL(urlStr).openConnection() as HttpURLConnection).apply {
            connectTimeout = 5000
            readTimeout = 8000
            requestMethod = "GET"
            if (etag.isNotBlank()) setRequestProperty("If-None-Match", etag)
        }
        return try {
            val code = conn.responseCode
            val body = if (code == 200) conn.inputStream.bufferedReader().use { it.readText() } else ""
            HttpRes(code, body, conn.getHeaderField("ETag").orEmpty())
        } finally {
            conn.disconnect()
        }
    }

    private fun parse(raw: String, source: String): Boolean = runCatching {
        val obj = JSONObject(raw)
        val rList = mutableListOf<RuntimeEntry>()
        val rArr = obj.optJSONArray("runtimes") ?: JSONArray()
        for (i in 0 until rArr.length()) {
            val r = rArr.getJSONObject(i)
            rList.add(
                RuntimeEntry(
                    id = r.getString("id"),
                    group = r.optString("group", "Inferences"),
                    title = r.optString("title", r.getString("id")),
                    badge = r.optString("badge", "BIN"),
                    size = r.optString("size", ""),
                    kind = r.optString("kind", ""),
                    probeBin = r.optString("probe_bin", r.getString("id")),
                    installCmd = r.optString("install_cmd", ""),
                )
            )
        }
        val mList = mutableListOf<ModelEntry>()
        val mArr = obj.optJSONArray("models") ?: JSONArray()
        for (i in 0 until mArr.length()) {
            val m = mArr.getJSONObject(i)
            mList.add(
                ModelEntry(
                    id = m.getString("id"),
                    runtime = m.getString("runtime"),
                    kind = m.optString("kind", ""),
                    label = m.optString("label", m.getString("id")),
                    size = m.optString("size", ""),
                    match = m.optString("match", m.getString("id")),
                    installCmd = m.optString("install_cmd", ""),
                )
            )
        }
        runtimes = rList
        models = mList
        updatedAt = obj.optString("updated_at", "")
        lastSource = source
        true
    }.getOrDefault(false)

    fun runtimeById(id: String): RuntimeEntry? = runtimes.firstOrNull { it.id == id }
    fun modelById(id: String): ModelEntry? = models.firstOrNull { it.id == id }

    fun modelsFor(runtimeId: String, kind: String? = null): List<ModelEntry> =
        models.filter { it.runtime == runtimeId && (kind == null || it.kind == kind) }

    fun modelsByKind(kind: String): List<ModelEntry> = models.filter { it.kind == kind }
}
