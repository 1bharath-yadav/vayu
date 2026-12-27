package dev.vayu.bubble

import org.json.JSONArray
import org.json.JSONObject

/** Artifact, preset, dependency, and job RPCs over DaemonClient. */
object ArtifactClient {
    private fun parseArtifactEntry(o: JSONObject): ArtifactItem? {
        val m = o.optJSONObject("manifest") ?: return null
        val req = m.optJSONObject("requires") ?: JSONObject()
        val binsObj = o.optJSONObject("bin_status") ?: JSONObject()
        val bins = buildMap {
            binsObj.keys().forEach { k -> put(k, binsObj.optBoolean(k, false)) }
        }
        val reqVersObj = req.optJSONObject("versions") ?: JSONObject()
        val reqVers = buildMap {
            reqVersObj.keys().forEach { k -> put(k, reqVersObj.optString(k, "")) }
        }
        val instCmdsObj = req.optJSONObject("install_cmds") ?: JSONObject()
        val instCmds = buildMap {
            instCmdsObj.keys().forEach { k -> put(k, instCmdsObj.optString(k, "")) }
        }
        val savedArr = o.optJSONArray("saved_presets") ?: JSONArray()
        val savedPresets = buildList {
            for (i in 0 until savedArr.length()) savedArr.optJSONObject(i)?.let(::add)
        }
        return ArtifactItem(
            id = m.optString("id"),
            name = m.optString("name", m.optString("id")),
            description = m.optString("description", ""),
            version = m.optString("version", "1.0.0"),
            category = m.optString("category", "Utility"),
            source = m.optString("source", "local"),
            installHint = req.optString("install_hint", ""),
            installCmd = req.optString("install_cmd", ""),
            hasHtml = m.optBoolean("has_html", false),
            binStatus = bins,
            requiredVersions = reqVers,
            installCmds = instCmds,
            savedPresets = savedPresets,
            manifestJson = m,
        )
    }

    private fun parseJob(o: JSONObject): JobItem {
        val lArr = o.optJSONArray("logs")
        val logs = buildList {
            if (lArr != null) {
                for (i in 0 until lArr.length()) add(lArr.optString(i))
            }
        }
        val outArr = o.optJSONArray("outputs")
        val singleOut = o.optString("output_path", "")
        val outputs = buildList {
            if (outArr != null && outArr.length() > 0) {
                for (i in 0 until outArr.length()) {
                    outArr.optString(i).takeIf { it.isNotBlank() }?.let(::add)
                }
            } else if (singleOut.isNotBlank()) {
                add(singleOut)
            }
        }
        val pct = if (o.isNull("progress_pct")) null else o.optDouble("progress_pct").toFloat()
        val code = if (o.isNull("exit_code")) null else o.optInt("exit_code")
        return JobItem(
            id = o.optString("id"),
            artifactId = o.optString("artifact_id"),
            actionId = o.optString("action_id"),
            label = o.optString("label", o.optString("action_id")),
            status = o.optString("status", "running"),
            progressPct = pct,
            statusLine = o.optString("status_line", ""),
            outputPath = singleOut,
            outputs = outputs,
            exitCode = code,
            logs = logs,
        )
    }

    fun listArtifacts(endpoint: String, token: String): List<ArtifactItem> {
        val raw = DaemonClient.rpcLine(endpoint, "list_artifacts", token, "art-list") ?: return emptyList()
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return emptyList()
            val arr = root.optJSONObject("result")?.optJSONArray("artifacts") ?: return emptyList()
            buildList {
                for (i in 0 until arr.length()) {
                    arr.optJSONObject(i)?.let { parseArtifactEntry(it) }?.let { add(it) }
                }
            }
        }.getOrDefault(emptyList())
    }

    fun fetchArtifactHtml(endpoint: String, token: String, id: String): String? {
        val raw = DaemonClient.rpcLine(endpoint, "get_artifact", token, "art-get", JSONObject().put("id", id)) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val res = root.optJSONObject("result") ?: return null
            if (res.isNull("html")) null else res.optString("html")
        }.getOrNull()
    }

    fun fetchArtifactHtmlBundle(endpoint: String, token: String, id: String): Pair<String?, String>? {
        val raw = DaemonClient.rpcLine(endpoint, "get_artifact", token, "art-html-b", JSONObject().put("id", id)) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val res = root.optJSONObject("result") ?: return null
            val html = if (res.isNull("html")) null else res.optString("html")
            val url = if (res.isNull("http_url")) "" else res.optString("http_url")
            html to url
        }.getOrNull()
    }

    fun fetchArtifactDeps(endpoint: String, token: String, id: String): Pair<Map<String, Boolean>, Map<String, String>>? {
        val raw = DaemonClient.rpcLine(endpoint, "get_artifact", token, "art-deps", JSONObject().put("id", id)) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            val res = root.optJSONObject("result") ?: return null
            val sObj = res.optJSONObject("bin_status") ?: JSONObject()
            val vObj = res.optJSONObject("bin_versions") ?: JSONObject()
            val status = buildMap { sObj.keys().forEach { k -> put(k, sObj.optBoolean(k, false)) } }
            val versions = buildMap { vObj.keys().forEach { k -> put(k, vObj.optString(k, "")) } }
            status to versions
        }.getOrNull()
    }

    fun installArtifact(endpoint: String, token: String, manifestJson: String, html: String?): Pair<ArtifactItem?, String> {
        val params = JSONObject().put("manifest", manifestJson).put("source", "local")
        if (!html.isNullOrBlank()) params.put("html", html)
        val raw = DaemonClient.rpcLine(endpoint, "install_artifact", token, "art-inst", params)
            ?: return null to "Daemon offline"
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) {
                return null to (root.optJSONObject("error")?.optString("message") ?: "Install failed")
            }
            val item = root.optJSONObject("result")?.let { parseArtifactEntry(it) }
            item to ""
        }.getOrElse { null to (it.message ?: "Parse error") }
    }

    fun deleteArtifact(endpoint: String, token: String, id: String): Boolean {
        val raw = DaemonClient.rpcLine(endpoint, "delete_artifact", token, "art-del", JSONObject().put("id", id)) ?: return false
        return runCatching { JSONObject(raw.first).optBoolean("ok", false) }.getOrDefault(false)
    }

    fun saveArtifactPreset(
        endpoint: String,
        token: String,
        artifactId: String,
        conceptId: String,
        label: String,
        description: String,
        action: String,
        values: JSONObject,
    ): Pair<List<JSONObject>?, String> {
        val p = JSONObject()
            .put("artifact_id", artifactId)
            .put("concept_id", conceptId)
            .put("label", label)
            .put("description", description)
            .put("action", action)
            .put("values", values)
        val raw = DaemonClient.rpcLine(endpoint, "save_artifact_preset", token, "art-psave", p)
            ?: return null to "Daemon offline"
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) {
                null to (root.optJSONObject("error")?.optString("message") ?: "Save failed")
            } else {
                val arr = root.optJSONObject("result")?.optJSONArray("saved_presets") ?: JSONArray()
                buildList { for (i in 0 until arr.length()) arr.optJSONObject(i)?.let(::add) } to ""
            }
        }.getOrElse { null to (it.message ?: "Error") }
    }

    fun deleteArtifactPreset(
        endpoint: String,
        token: String,
        artifactId: String,
        conceptId: String,
        presetId: String,
    ): Boolean {
        val p = JSONObject()
            .put("artifact_id", artifactId)
            .put("concept_id", conceptId)
            .put("preset_id", presetId)
        val raw = DaemonClient.rpcLine(endpoint, "delete_artifact_preset", token, "art-pdel", p) ?: return false
        return runCatching { JSONObject(raw.first).optBoolean("ok", false) }.getOrDefault(false)
    }

    fun previewArtifactJob(
        endpoint: String,
        token: String,
        artifactId: String,
        actionId: String,
        paramsObj: JSONObject,
        conceptId: String = "",
        inputs: List<String> = emptyList(),
        outputDir: String = "",
        renameTemplate: String = "",
        presetId: String = "",
    ): Pair<String, String> {
        val p = JSONObject()
            .put("artifact_id", artifactId)
            .put("action_id", actionId)
            .put("params", paramsObj)
        if (conceptId.isNotBlank()) p.put("concept_id", conceptId)
        if (inputs.isNotEmpty()) p.put("inputs", JSONArray(inputs))
        if (outputDir.isNotBlank()) p.put("output_dir", outputDir)
        if (renameTemplate.isNotBlank()) p.put("rename_template", renameTemplate)
        if (presetId.isNotBlank()) p.put("preset_id", presetId)
        val raw = DaemonClient.rpcLine(endpoint, "preview_artifact_job", token, "art-prev", p)
            ?: return "" to "Daemon offline"
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) {
                "" to (root.optJSONObject("error")?.optString("message") ?: "Preview failed")
            } else {
                (root.optJSONObject("result")?.optString("preview").orEmpty()) to ""
            }
        }.getOrElse { "" to (it.message ?: "Error") }
    }

    fun runArtifactJob(
        endpoint: String,
        token: String,
        artifactId: String,
        actionId: String,
        paramsObj: JSONObject,
        conceptId: String = "",
        inputs: List<String> = emptyList(),
        outputDir: String = "",
        renameTemplate: String = "",
        presetId: String = "",
    ): Pair<JobItem?, String> {
        val p = JSONObject()
            .put("artifact_id", artifactId)
            .put("action_id", actionId)
            .put("params", paramsObj)
        if (conceptId.isNotBlank()) p.put("concept_id", conceptId)
        if (inputs.isNotEmpty()) p.put("inputs", JSONArray(inputs))
        if (outputDir.isNotBlank()) p.put("output_dir", outputDir)
        if (renameTemplate.isNotBlank()) p.put("rename_template", renameTemplate)
        if (presetId.isNotBlank()) p.put("preset_id", presetId)
        val raw = DaemonClient.rpcLine(endpoint, "run_artifact_job", token, "art-run", p)
            ?: return null to "Daemon offline"
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) {
                val e = root.optJSONObject("error")
                null to (e?.optString("message").orEmpty() + e?.optString("help").orEmpty().let { if (it.isNotBlank()) "\n$it" else "" })
            } else {
                val j = root.optJSONObject("result")?.optJSONObject("job") ?: return null to "Missing job"
                parseJob(j) to ""
            }
        }.getOrElse { null to (it.message ?: "Error") }
    }

    fun installArtifactDep(endpoint: String, token: String, artifactId: String, bin: String?): Pair<JobItem?, String> {
        val p = JSONObject().put("artifact_id", artifactId)
        if (!bin.isNullOrBlank()) p.put("bin", bin)
        val raw = DaemonClient.rpcLine(endpoint, "install_artifact_dep", token, "art-dep", p)
            ?: return null to "Daemon offline"
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) {
                val e = root.optJSONObject("error")
                null to (e?.optString("message").orEmpty().ifBlank { "Install failed" })
            } else {
                val j = root.optJSONObject("result")?.optJSONObject("job") ?: return null to "Missing job"
                parseJob(j) to ""
            }
        }.getOrElse { null to (it.message ?: "Error") }
    }

    fun listJobs(endpoint: String, token: String): List<JobItem> {
        val raw = DaemonClient.rpcLine(endpoint, "list_jobs", token, "job-list") ?: return emptyList()
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return emptyList()
            val arr = root.optJSONObject("result")?.optJSONArray("jobs") ?: return emptyList()
            buildList {
                for (i in 0 until arr.length()) arr.optJSONObject(i)?.let { add(parseJob(it)) }
            }
        }.getOrDefault(emptyList())
    }

    fun getJob(endpoint: String, token: String, jobId: String): JobItem? {
        val raw = DaemonClient.rpcLine(endpoint, "get_job", token, "job-get", JSONObject().put("id", jobId)) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            root.optJSONObject("result")?.optJSONObject("job")?.let { parseJob(it) }
        }.getOrNull()
    }

    fun cancelJob(endpoint: String, token: String, jobId: String): JobItem? {
        val raw = DaemonClient.rpcLine(endpoint, "cancel_job", token, "job-can", JSONObject().put("id", jobId)) ?: return null
        return runCatching {
            val root = JSONObject(raw.first)
            if (!root.optBoolean("ok", false)) return null
            root.optJSONObject("result")?.optJSONObject("job")?.let { parseJob(it) }
        }.getOrNull()
    }
}
