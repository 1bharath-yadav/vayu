package dev.vayu.bubble

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.webkit.WebChromeClient
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Standalone thin Activity hosting an in-app `WebView` for HTML artifacts
 * (`live-agent-studio`, `memory-studio`, `termux-home`, custom dashboards).
 */
class WebViewActivity : Activity() {
    companion object {
        const val EXTRA_ARTIFACT_ID = "artifact_id"
        const val EXTRA_HTTP_URL = "http_url"
        const val EXTRA_TITLE = "title"
    }

    private var webView: WebView? = null
    private var titleView: TextView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val title = intent?.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { "Artifact" }
        val url = intent?.getStringExtra(EXTRA_HTTP_URL).orEmpty()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(0xFF151515.toInt())
        }
        val tv = TextView(this@WebViewActivity).apply {
            text = "←  $title"
            textSize = 16f
            setTextColor(0xFFECECEC.toInt())
            setOnClickListener { finish() }
        }
        titleView = tv
        val resId = resources.getIdentifier("status_bar_height", "dimen", "android")
        val fallbackTop = if (resId > 0) resources.getDimensionPixelSize(resId) else 0
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(36, fallbackTop + 20, 36, 20)
            addView(tv, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        root.addView(bar)
        val wv = WebView(this).apply {
            setBackgroundColor(0xFF151515.toInt())
            isHorizontalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_NEVER
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.allowFileAccess = false
            settings.useWideViewPort = false
            settings.loadWithOverviewMode = false
            settings.setSupportZoom(false)
            settings.builtInZoomControls = false
            settings.displayZoomControls = false
            webViewClient = WebViewClient()
            webChromeClient = WebChromeClient()
            if (url.isNotBlank()) loadUrl(url)
        }
        webView = wv
        root.addView(wv, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        root.setOnApplyWindowInsetsListener { v, insets ->
            val top = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                insets.getInsets(WindowInsets.Type.statusBars() or WindowInsets.Type.displayCutout()).top
            } else {
                @Suppress("DEPRECATION")
                insets.systemWindowInsetTop
            }
            val bottom = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                insets.getInsets(WindowInsets.Type.navigationBars() or WindowInsets.Type.ime()).bottom
            } else {
                @Suppress("DEPRECATION")
                insets.systemWindowInsetBottom
            }
            bar.setPadding(36, maxOf(top, fallbackTop) + 20, 36, 20)
            v.setPadding(0, 0, 0, bottom)
            insets
        }
        setContentView(root)
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        setIntent(intent)
        val title = intent?.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { "Artifact" }
        val url = intent?.getStringExtra(EXTRA_HTTP_URL).orEmpty()
        titleView?.text = "←  $title"
        if (url.isNotBlank()) webView?.loadUrl(url)
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        val wv = webView
        if (wv != null && wv.canGoBack()) {
            wv.goBack()
        } else {
            super.onBackPressed()
        }
    }

    override fun onDestroy() {
        webView?.destroy()
        webView = null
        super.onDestroy()
    }
}
