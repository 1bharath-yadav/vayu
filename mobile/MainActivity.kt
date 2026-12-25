package dev.vayu.bubble

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.text.InputType
import android.view.Gravity
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView

class MainActivity : Activity() {
    private lateinit var statusView: TextView
    private lateinit var hostPortInput: EditText
    private lateinit var tokenInput: EditText

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val savedHostPort = prefs.getString(KEY_HOST_PORT, DEFAULT_HOST_PORT) ?: DEFAULT_HOST_PORT
        val savedToken = prefs.getString(KEY_TOKEN, "") ?: ""

        setContentView(buildContentView(savedHostPort, savedToken))
        updateStatusLabel()

        if (Settings.canDrawOverlays(this)) {
            val parsed = parseHostPort(savedHostPort)
            if (parsed != null) {
                startBubbleService(parsed.first, parsed.second, savedToken)
                statusView.text = "Bubble running (${parsed.first}:${parsed.second})"
                statusView.setTextColor(Color.parseColor("#22C55E"))
            }
        }
    }

    override fun onResume() {
        super.onResume()
        updateStatusLabel()
    }

    private fun buildContentView(savedHostPort: String, savedToken: String): LinearLayout {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(Color.parseColor("#090E1A"))
            setPadding(dp(24), dp(24), dp(24), dp(24))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        }

        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = roundedRect("#0F172A", 18f, "#1E293B", 1)
            setPadding(dp(22), dp(22), dp(22), dp(22))
            layoutParams = LinearLayout.LayoutParams(
                minOf(dp(380), resources.displayMetrics.widthPixels - dp(48)),
                ViewGroup.LayoutParams.WRAP_CONTENT,
            )
        }

        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(14))
        }

        val badge = TextView(this).apply {
            text = "V"
            textSize = 18f
            typeface = Typeface.DEFAULT_BOLD
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(Color.parseColor("#0F172A"))
                setStroke(dp(2), Color.parseColor("#38BDF8"))
            }
            layoutParams = LinearLayout.LayoutParams(dp(40), dp(40))
        }

        val titleCol = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), 0, 0, 0)
        }
        titleCol.addView(TextView(this).apply {
            text = "Vayu Bubble"
            textSize = 19f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.parseColor("#F8FAFC"))
        })
        titleCol.addView(TextView(this).apply {
            text = "Floating daemon overlay"
            textSize = 12f
            setTextColor(Color.parseColor("#94A3B8"))
        })

        header.addView(badge)
        header.addView(titleCol)
        card.addView(header)

        statusView = TextView(this).apply {
            textSize = 13f
            setTextColor(Color.parseColor("#38BDF8"))
            setPadding(0, 0, 0, dp(16))
        }
        card.addView(statusView)

        card.addView(fieldLabel("Daemon host:port"))
        hostPortInput = makeInput(
            initial = savedHostPort,
            hint = DEFAULT_HOST_PORT,
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI,
        )
        card.addView(hostPortInput)

        card.addView(fieldLabel("Bearer token (optional)").apply {
            setPadding(0, dp(12), 0, dp(6))
        })
        tokenInput = makeInput(
            initial = savedToken,
            hint = "Optional token",
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD,
        )
        card.addView(tokenInput)

        val btnRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(18), 0, 0)
        }

        val startBtn = Button(this).apply {
            text = "Start Bubble"
            isAllCaps = false
            textSize = 14f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(Color.WHITE)
            background = roundedRect("#0284C7", 12f, "#38BDF8", 1)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(0, dp(44), 1f).apply {
                marginEnd = dp(8)
            }
            setOnClickListener { onStartClicked() }
        }

        val stopBtn = Button(this).apply {
            text = "Stop Bubble"
            isAllCaps = false
            textSize = 14f
            setTextColor(Color.parseColor("#E2E8F0"))
            background = roundedRect("#1E293B", 12f, "#334155", 1)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(0, dp(44), 1f).apply {
                marginStart = dp(8)
            }
            setOnClickListener { onStopClicked() }
        }

        btnRow.addView(startBtn)
        btnRow.addView(stopBtn)
        card.addView(btnRow)
        root.addView(card)
        return root
    }

    private fun onStartClicked() {
        val rawHostPort = hostPortInput.text.toString().trim()
        val token = tokenInput.text.toString().trim()
        val parsed = parseHostPort(rawHostPort)
        if (parsed == null) {
            statusView.text = "Use host:port (e.g. $DEFAULT_HOST_PORT)"
            statusView.setTextColor(Color.parseColor("#F59E0B"))
            return
        }

        getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
            .putString(KEY_HOST_PORT, "${parsed.first}:${parsed.second}")
            .putString(KEY_TOKEN, token)
            .apply()

        if (!Settings.canDrawOverlays(this)) {
            statusView.text = "Grant overlay permission, then tap Start Bubble"
            statusView.setTextColor(Color.parseColor("#F59E0B"))
            val permIntent = Intent(
                Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                Uri.parse("package:$packageName"),
            )
            startActivity(permIntent)
            return
        }

        startBubbleService(parsed.first, parsed.second, token)
        finish()
    }

    private fun onStopClicked() {
        stopService(Intent(this, BubbleService::class.java))
        statusView.text = "Bubble stopped"
        statusView.setTextColor(Color.parseColor("#94A3B8"))
    }

    private fun startBubbleService(host: String, port: Int, token: String) {
        val intent = Intent(this, BubbleService::class.java).apply {
            putExtra(EXTRA_HOST, host)
            putExtra(EXTRA_PORT, port)
            putExtra(EXTRA_TOKEN, token)
        }
        startForegroundService(intent)
    }

    private fun updateStatusLabel() {
        if (Settings.canDrawOverlays(this)) {
            statusView.text = "Overlay permission granted"
            statusView.setTextColor(Color.parseColor("#22C55E"))
        } else {
            statusView.text = "Overlay permission required"
            statusView.setTextColor(Color.parseColor("#F59E0B"))
        }
    }

    private fun fieldLabel(text: String): TextView = TextView(this).apply {
        this.text = text
        textSize = 12f
        setTextColor(Color.parseColor("#94A3B8"))
        setPadding(0, 0, 0, dp(6))
    }

    private fun makeInput(initial: String, hint: String, inputType: Int): EditText =
        EditText(this).apply {
            setText(initial)
            this.hint = hint
            setHintTextColor(Color.parseColor("#64748B"))
            setTextColor(Color.parseColor("#F8FAFC"))
            textSize = 14f
            this.inputType = inputType
            isSingleLine = true
            background = roundedRect("#020617", 10f, "#334155", 1)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                dp(44),
            )
        }

    private fun roundedRect(fill: String, radiusDp: Float, stroke: String, strokeDp: Int): GradientDrawable =
        GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = radiusDp * resources.displayMetrics.density
            setColor(Color.parseColor(fill))
            setStroke(dp(strokeDp), Color.parseColor(stroke))
        }

    private fun dp(value: Int): Int =
        (value * resources.displayMetrics.density + 0.5f).toInt()

    companion object {
        const val PREFS_NAME = "vayu_bubble"
        const val KEY_HOST_PORT = "host_port"
        const val KEY_TOKEN = "token"
        const val DEFAULT_HOST_PORT = "127.0.0.1:7878"
        const val EXTRA_HOST = "host"
        const val EXTRA_PORT = "port"
        const val EXTRA_TOKEN = "token"

        fun parseHostPort(raw: String): Pair<String, Int>? {
            val s = raw.trim()
            if (s.isEmpty()) return null
            val host: String
            val portStr: String
            if (s.startsWith("[")) {
                val close = s.indexOf(']')
                if (close <= 1 || close + 1 >= s.length || s[close + 1] != ':') return null
                host = s.substring(1, close)
                portStr = s.substring(close + 2)
            } else {
                val sep = s.lastIndexOf(':')
                if (sep <= 0 || sep + 1 >= s.length) return null
                host = s.substring(0, sep).trim()
                portStr = s.substring(sep + 1).trim()
            }
            val port = portStr.toIntOrNull() ?: return null
            if (host.isEmpty() || port !in 1..65535) return null
            return host to port
        }
    }
}
