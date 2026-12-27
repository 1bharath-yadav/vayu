package dev.vayu.bubble

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.view.Gravity
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Standalone thin Activity hosting `ArtifactWebView` for HTML artifacts so custom JS bridges
 * (`pickFile`/`openFile` via SAF) and local session tokens work cleanly without overlapping Rune's `SurfaceView`.
 */
class WebViewActivity : Activity() {
    companion object {
        const val EXTRA_ARTIFACT_ID = "artifact_id"
        const val EXTRA_HTTP_URL = "http_url"
        const val EXTRA_TITLE = "title"
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val title = intent?.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { "Artifact" }
        val url = intent?.getStringExtra(EXTRA_HTTP_URL).orEmpty()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(0xFF141413.toInt())
        }
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(36, 28, 36, 24)
            addView(TextView(this@WebViewActivity).apply {
                text = "←  $title"
                textSize = 16f
                setTextColor(0xFFFAF9F5.toInt())
                setOnClickListener { finish() }
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        root.addView(bar)
        val wv = android.webkit.WebView(this).apply {
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            if (url.isNotBlank()) loadUrl(url)
        }
        root.addView(wv, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        setContentView(root)
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        setIntent(intent)
    }
}
