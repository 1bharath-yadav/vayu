package dev.vayu.bubble

import android.annotation.SuppressLint
import android.content.Context
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import org.json.JSONArray
import org.json.JSONObject

/** Sandboxed WebView host for HTML artifacts (loopback HTTP+SSE or inline fallback). */
object ArtifactWebView {
    @SuppressLint("SetJavaScriptEnabled")
    fun build(
        ctx: Context,
        artifact: ArtifactItem,
        rawHtml: String,
        httpUrl: String,
        onRun: (String, JSONObject) -> Unit,
        onPickFile: (reqId: String, accept: String, multi: Boolean) -> Unit,
    ): WebView {
        return WebView(ctx).apply {
            setBackgroundColor(UiPalette.bg)
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = false
            settings.allowFileAccess = false
            settings.allowContentAccess = false
            @Suppress("DEPRECATION")
            settings.allowFileAccessFromFileURLs = false
            @Suppress("DEPRECATION")
            settings.allowUniversalAccessFromFileURLs = false
            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
                    val h = request?.url?.host.orEmpty()
                    return h != "127.0.0.1" && h != "localhost"
                }
            }
            addJavascriptInterface(object {
                @JavascriptInterface
                fun openFile(path: String) {
                    post { VayuFileProvider.openFile(ctx, path) }
                }

                @JavascriptInterface
                fun shareFile(pathsJson: String) {
                    val list = runCatching {
                        val arr = JSONArray(pathsJson)
                        buildList { for (i in 0 until arr.length()) add(arr.optString(i)) }.filter { it.isNotBlank() }
                    }.getOrDefault(emptyList())
                    if (list.isNotEmpty()) post { VayuFileProvider.shareFiles(ctx, list) }
                }

                @JavascriptInterface
                fun pickFile(reqId: String, accept: String, multi: Boolean) {
                    post { onPickFile(reqId, accept, multi) }
                }
            }, "VayuHost")
            if (httpUrl.isNotBlank()) {
                loadUrl(httpUrl)
            } else {
                val network = artifact.manifestJson.optJSONObject("scopes")?.optString("network", "none") ?: "none"
                val connectSrc = if (network == "any") "*" else "'none'"
                val csp = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; media-src data: blob:; connect-src $connectSrc\">"
                val bridgeShim = "<script>window.vayu={invoke:function(a,p){window.VayuArtifactBridge.invoke(String(a),JSON.stringify(p||{}));}};</script>"
                val wrapped = "<!doctype html><html><head><meta charset=\"utf-8\">$csp$bridgeShim</head><body>$rawHtml</body></html>"
                addJavascriptInterface(object {
                    @JavascriptInterface
                    fun invoke(actionId: String, paramsJson: String) {
                        val obj = runCatching { JSONObject(paramsJson) }.getOrDefault(JSONObject())
                        post { onRun(actionId, obj) }
                    }
                }, "VayuArtifactBridge")
                loadDataWithBaseURL("https://vayu.local/", wrapped, "text/html", "UTF-8", null)
            }
        }
    }
}
