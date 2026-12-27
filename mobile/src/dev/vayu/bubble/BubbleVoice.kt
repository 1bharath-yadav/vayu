package dev.vayu.bubble

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.graphics.PixelFormat
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.Settings
import android.speech.SpeechRecognizer
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowManager
import android.view.animation.OvershootInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit
import kotlin.math.abs

/** Duplex voice/live listening loop, 3s flush, prompt dispatch, and TTS playback for BubbleService. */

internal fun BubbleService.cancelPendingVoice() {
    pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
    pendingVoiceFlush = null
    pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
    pendingReopenListen = null
    pendingVoiceParts.clear()
}

internal fun BubbleService.startDuplex() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M &&
        checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED
    ) {
        orbView?.setState("error")
        updateCard(user = "", reply = "Grant mic permission in Vayu app.")
        return
    }
    val p = prefs()
    val liveEndpoint = p.getString(MainActivity.KEY_ENDPOINT, endpoint)?.ifBlank { endpoint } ?: endpoint
    val liveToken = p.getString(MainActivity.KEY_TOKEN, token) ?: token
    LocalBridgeServer.ensureStarted(this)
    duplexActive = true
    toggleBtn?.text = "Stop"
    orbView?.setState("thinking")
    executor?.execute {
        val cfg = DaemonClient.fetchLiveConfig(liveEndpoint, liveToken)
        val gemStatus = cfg?.keys?.optString("GEMINI_API_KEY", "unset").orEmpty()
        val ovStatus = cfg?.keys?.optString("VAYU_LIVE_API_KEY", "unset").orEmpty()
        val hasKey = gemStatus != "unset" && gemStatus.isNotBlank() || ovStatus != "unset" && ovStatus.isNotBlank()
        if (cfg != null && cfg.featureLiveWs && (hasKey || cfg.running)) {
            val (ok, msg) = DaemonClient.liveStart(liveEndpoint, liveToken)
            mainHandler.post {
                if (!duplexActive) return@post
                if (ok) {
                    liveModeActive = true
                    orbView?.setState("listening")
                    updateCard(user = "", reply = msg, waveColor = UiPalette.green, pulse = true)
                } else {
                    duplexActive = false
                    liveModeActive = false
                    toggleBtn?.text = "Start"
                    orbView?.setState("error")
                    updateCard(user = "", reply = msg, waveColor = null)
                }
            }
            return@execute
        }
        mainHandler.post {
            if (!duplexActive) return@post
            if (voiceEngine?.isSttAvailable() != true) {
                duplexActive = false
                toggleBtn?.text = "Start"
                orbView?.setState("error")
                updateCard(user = "", reply = "SpeechRecognizer unavailable.")
                return@post
            }
            liveModeActive = false
            lastSpeechActivityMs = System.currentTimeMillis()
            duplexRetryMs = 500L
            startDuplexListen()
        }
    }
}

internal fun BubbleService.stopDuplex(notifyDaemon: Boolean) {
    val wasLive = liveModeActive
    duplexActive = false
    liveModeActive = false
    cancelPendingVoice()
    voiceEngine?.stopListening()
    voiceEngine?.stopSpeaking()
    orbView?.setState("standby")
    waveView?.stop()
    waveRow?.visibility = View.GONE
    toggleBtn?.text = "Start"
    userText?.text = ""
    userText?.visibility = View.GONE
    replyText?.text = ""
    replyText?.visibility = View.GONE
    animateHide(cardView)
    if (notifyDaemon) {
        val p = prefs()
        val liveEndpoint = p.getString(MainActivity.KEY_ENDPOINT, endpoint)?.ifBlank { endpoint } ?: endpoint
        val liveToken = p.getString(MainActivity.KEY_TOKEN, token) ?: token
        executor?.execute {
            if (wasLive) {
                DaemonClient.liveStop(liveEndpoint, liveToken)
            }
            DaemonClient.send(liveEndpoint, "stop", liveToken, "bubble-stop", agent = activeAgent())
        }
    }
}

internal fun BubbleService.scheduleDuplexReopen(delayMs: Long) {
    pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
    if (!duplexActive) return
    if (System.currentTimeMillis() - lastSpeechActivityMs >= VoiceEngine.IDLE_AUTO_STOP_MS) {
        stopDuplex(notifyDaemon = true)
        return
    }
    val reopen = Runnable {
        if (duplexActive && pendingVoiceFlush == null) startDuplexListen()
    }
    pendingReopenListen = reopen
    mainHandler.postDelayed(reopen, delayMs)
}

internal fun BubbleService.startDuplexListen() {
    if (!duplexActive) return
    if (System.currentTimeMillis() - lastSpeechActivityMs >= VoiceEngine.IDLE_AUTO_STOP_MS) {
        stopDuplex(notifyDaemon = true)
        return
    }
    pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
    pendingReopenListen = null
    orbView?.setState("listening")
    if (pendingVoiceParts.isEmpty()) {
        // Orb alone communicates listening state; keep text pill hidden until words arrive.
        updateCard(user = "", reply = "", waveColor = null)
    }
    val lang = activeLang()
    voiceEngine?.startListeningAndroid(
        lang,
        onResult = { heard -> mainHandler.post {
            if (!duplexActive) return@post
            lastSpeechActivityMs = System.currentTimeMillis()
            duplexRetryMs = 500L
            consecutiveErrors = 0
            val lower = heard.trim().lowercase()
            if (lower in setOf("stop", "cancel", "abort", "exit")) {
                stopDuplex(notifyDaemon = true)
                return@post
            }
            pendingVoiceParts.add(heard.trim())
            scheduleFlush()
            val reopen = Runnable {
                if (duplexActive && pendingVoiceFlush != null) startDuplexListen()
            }
            pendingReopenListen = reopen
            mainHandler.postDelayed(reopen, 450L)
        }},
        onStatus = { status -> mainHandler.post {
            if (duplexActive && status == "Listening…") {
                duplexRetryMs = 500L
                consecutiveErrors = 0
            }
        }},
        onErrorCode = { code, label -> mainHandler.post {
            if (!duplexActive) return@post
            if (VoiceEngine.isFatalSttError(code)) {
                orbView?.setState("error")
                updateCard(reply = label)
                duplexActive = false
                toggleBtn?.text = "Start"
                return@post
            }
            // Never auto-stop on transient silence/client/server/busy errors; retry until Stop or 15 min idle.
            if (pendingVoiceFlush == null) {
                val isSilence = code == SpeechRecognizer.ERROR_NO_MATCH || code == SpeechRecognizer.ERROR_SPEECH_TIMEOUT
                if (!isSilence) {
                    consecutiveErrors += 1
                    if (consecutiveErrors >= 3) {
                        orbView?.setState("error")
                        updateCard(reply = label)
                    }
                } else {
                    consecutiveErrors = 0
                }
                val wait = duplexRetryMs
                duplexRetryMs = (duplexRetryMs * 3L / 2L).coerceAtMost(2000L)
                scheduleDuplexReopen(wait)
            }
        }},
        onPartial = { partial -> mainHandler.post {
            if (!duplexActive) return@post
            lastSpeechActivityMs = System.currentTimeMillis()
            duplexRetryMs = 500L
            consecutiveErrors = 0
            val combined = (pendingVoiceParts + partial).joinToString(" ")
            updateCard(user = combined, waveColor = UiPalette.green, pulse = false)
            if (pendingVoiceFlush != null) scheduleFlush()
        }},
        onRms = { db ->
            orbView?.setRmsDb(db)
            waveView?.setRmsDb(db)
        },
    )
}

internal fun BubbleService.scheduleFlush() {
    pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
    val combined = pendingVoiceParts.joinToString(" ")
    orbView?.setState("waiting")
    updateCard(user = combined, reply = "", waveColor = UiPalette.mint, pulse = true)
    val flush = Runnable {
        val prompt = pendingVoiceParts.joinToString(" ").trim()
        cancelPendingVoice()
        voiceEngine?.stopListening()
        if (prompt.isNotEmpty()) dispatchPrompt(prompt)
    }
    pendingVoiceFlush = flush
    mainHandler.postDelayed(flush, BubbleService.TRANSCRIPT_WAIT_MS)
}

internal fun BubbleService.dispatchPrompt(prompt: String) {
    val p = prefs()
    val liveEndpoint = p.getString(MainActivity.KEY_ENDPOINT, endpoint)?.ifBlank { endpoint } ?: endpoint
    val liveToken = p.getString(MainActivity.KEY_TOKEN, token) ?: token
    val liveProjectId = p.getString(MainActivity.KEY_ACTIVE_PROJECT, "").orEmpty()
    val agent = activeAgent()
    orbView?.setState("thinking")
    updateCard(user = prompt, reply = "", waveColor = UiPalette.mint, pulse = true)
    executor?.execute {
        val res = DaemonClient.sendPrompt(liveEndpoint, prompt, agent, liveToken, projectId = liveProjectId)
        mainHandler.post {
            if (res.snapshot.online) lastSnapshot = res.snapshot
            if (res.ok) {
                orbView?.setState("speaking")
                updateCard(user = prompt, reply = res.reply.take(280), waveColor = UiPalette.accent, pulse = true)
                speakReply(res.reply) {
                    mainHandler.postDelayed({
                        if (duplexActive) {
                            lastSpeechActivityMs = System.currentTimeMillis()
                            startDuplexListen()
                        } else {
                            orbView?.setState("standby")
                            updateCard(user = "", reply = "", waveColor = null)
                        }
                    }, 350L)
                }
            } else {
                orbView?.setState("error")
                updateCard(user = prompt, reply = res.reply.take(220), waveColor = null)
                if (duplexActive) {
                    mainHandler.postDelayed({ if (duplexActive) startDuplexListen() }, 1500L)
                }
            }
        }
    }
}

internal fun BubbleService.speakReply(text: String, onDone: () -> Unit) {
    val p = prefs()
    val tts = activeTts()
    val model = p.getString(MainActivity.KEY_TTS_MODEL, null)
    val lang = activeLang()
    val liveEndpoint = p.getString(MainActivity.KEY_ENDPOINT, endpoint)?.ifBlank { endpoint } ?: endpoint
    val daemonHost = DaemonClient.parseHostPort(liveEndpoint)?.first ?: "127.0.0.1"
    voiceEngine?.speakConfigured(
        text = text.take(400),
        provider = tts,
        model = model,
        langTag = lang,
        sarvamKey = activeSarvamKey(),
        daemonHost = daemonHost,
        onStatus = { msg -> mainHandler.post {
            if (msg.contains("missing") || msg.contains("isn't playable") || msg.contains("unreachable") || msg.contains("failed")) {
                updateCard(reply = msg, waveColor = null)
            }
        }},
        onDone = onDone,
    )
}

