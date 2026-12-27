package dev.vayu.bubble

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject
import java.util.concurrent.Executors

/** Dictation, duplex listening loop, 3s debounce flush, and TTS playback. */
internal fun MainActivity.activeStt(): String {
    val raw = prefs().getString(MainActivity.KEY_STT, "android") ?: "android"
    return if (raw == "termux") "android" else raw
}

internal fun MainActivity.activeTts(): String {
    val raw = prefs().getString(MainActivity.KEY_TTS, "android") ?: "android"
    return if (raw == "termux") "android" else raw
}

internal fun MainActivity.showVoiceStrip(text: String, color: Int, pulse: Boolean = false) {
    voiceStrip?.visibility = View.VISIBLE
    voiceStripLabel?.text = text
    voiceWaveView?.start(color, pulse)
}

internal fun MainActivity.hideVoiceStrip() {
    voiceWaveView?.stop()
    voiceStrip?.visibility = View.GONE
}

internal fun MainActivity.stopVoiceMode(notifyDaemon: Boolean) {
    micDictating = false
    voiceLoopActive = false
    cancelPendingVoiceFlush(clearParts = true)
    voiceEngine?.stopListening()
    voiceEngine?.stopSpeaking()
    hideVoiceStrip()
    updateComposerActions()
    if (notifyDaemon) {
        val (endpoint, token) = savePrefs()
        io.execute { DaemonClient.send(endpoint, "stop", token, "voice-stop") }
    }
}

internal fun MainActivity.ensureMicReady(): Boolean {
    if (voiceEngine?.isSttAvailable() != true) {
        Toast.makeText(this, "No Android SpeechRecognizer available on this device", Toast.LENGTH_SHORT).show()
        return false
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M &&
        checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED
    ) {
        requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), MainActivity.REQ_AUDIO)
        return false
    }
    return true
}

/** STT button: live dictation directly into the composer input with waveform strip. */
internal fun MainActivity.handleMicDictate() {
    if (micDictating) {
        stopVoiceMode(notifyDaemon = false)
        return
    }
    if (!ensureMicReady()) return
    if (voiceLoopActive) stopVoiceMode(notifyDaemon = false)
    val lang = prefs().getString(MainActivity.KEY_LANG, "te-IN") ?: "te-IN"
    val baseText = composerInput?.text?.toString()?.trim().orEmpty()
    micDictating = true
    updateComposerActions()
    showVoiceStrip("Listening ($lang)…", UiPalette.green, pulse = false)
    voiceEngine?.startListeningAndroid(
        lang,
        onResult = { heard -> runOnUiThread {
            if (!micDictating) return@runOnUiThread
            val merged = if (baseText.isEmpty()) heard else "$baseText $heard"
            composerInput?.setText(merged)
            composerInput?.setSelection(merged.length)
            micDictating = false
            hideVoiceStrip()
            updateComposerActions()
        }},
        onStatus = { status -> runOnUiThread {
            if (micDictating) voiceStripLabel?.text = status
        }},
        onErrorCode = { code, label -> runOnUiThread {
            if (!micDictating) return@runOnUiThread
            micDictating = false
            hideVoiceStrip()
            updateComposerActions()
            if (code != android.speech.SpeechRecognizer.ERROR_NO_MATCH &&
                code != android.speech.SpeechRecognizer.ERROR_SPEECH_TIMEOUT
            ) {
                Toast.makeText(this, label, Toast.LENGTH_SHORT).show()
            }
        }},
        onPartial = { partial -> runOnUiThread {
            if (!micDictating) return@runOnUiThread
            val merged = if (baseText.isEmpty()) partial else "$baseText $partial"
            composerInput?.setText(merged)
            composerInput?.setSelection(merged.length)
            voiceStripLabel?.text = partial
        }},
        onRms = { db -> voiceWaveView?.setRmsDb(db) },
    )
}

/** Starts one listen cycle inside the continuous duplex Speech loop (auto-sends after 3s silence). */
internal fun MainActivity.scheduleDuplexReopen(delayMs: Long) {
    pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
    if (!voiceLoopActive) return
    if (System.currentTimeMillis() - lastSpeechActivityMs >= VoiceEngine.IDLE_AUTO_STOP_MS) {
        stopVoiceMode(notifyDaemon = true)
        return
    }
    val reopen = Runnable {
        if (voiceLoopActive && pendingVoiceFlush == null) startDuplexListen()
    }
    pendingReopenListen = reopen
    mainHandler.postDelayed(reopen, delayMs)
}

internal fun MainActivity.startDuplexListen() {
    if (!voiceLoopActive) return
    if (System.currentTimeMillis() - lastSpeechActivityMs >= VoiceEngine.IDLE_AUTO_STOP_MS) {
        stopVoiceMode(notifyDaemon = true)
        return
    }
    pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
    pendingReopenListen = null
    val lang = prefs().getString(MainActivity.KEY_LANG, "te-IN") ?: "te-IN"
    if (pendingVoiceParts.isEmpty()) {
        showVoiceStrip("Listening ($lang)…", UiPalette.green, pulse = false)
    }
    voiceEngine?.startListeningAndroid(
        lang,
        onResult = { heard -> runOnUiThread {
            if (!voiceLoopActive) return@runOnUiThread
            lastSpeechActivityMs = System.currentTimeMillis()
            duplexRetryMs = 500L
            val lower = heard.trim().lowercase()
            if (lower in setOf("stop", "cancel", "abort", "exit")) {
                stopVoiceMode(notifyDaemon = true)
                return@runOnUiThread
            }
            queueVoiceTranscript(heard)
            val reopen = Runnable {
                if (voiceLoopActive && pendingVoiceFlush != null) startDuplexListen()
            }
            pendingReopenListen = reopen
            mainHandler.postDelayed(reopen, 450L)
        }},
        onStatus = { status -> runOnUiThread {
            if (voiceLoopActive && pendingVoiceParts.isEmpty()) {
                if (status == "Listening…") duplexRetryMs = 500L
                voiceStripLabel?.text = status
            }
        }},
        onErrorCode = { code, label -> runOnUiThread {
            if (!voiceLoopActive) return@runOnUiThread
            if (VoiceEngine.isFatalSttError(code)) {
                stopVoiceMode(notifyDaemon = false)
                Toast.makeText(this, label, Toast.LENGTH_SHORT).show()
                return@runOnUiThread
            }
            // Never auto-stop on transient silence/client/server/busy errors; retry until Stop or 15 min idle.
            if (pendingVoiceFlush == null) {
                val wait = duplexRetryMs
                duplexRetryMs = (duplexRetryMs * 3L / 2L).coerceAtMost(2000L)
                if (code != android.speech.SpeechRecognizer.ERROR_NO_MATCH &&
                    code != android.speech.SpeechRecognizer.ERROR_SPEECH_TIMEOUT
                ) {
                    voiceStripLabel?.text = "Listening ($lang)…"
                }
                scheduleDuplexReopen(wait)
            }
        }},
        onPartial = { partial -> runOnUiThread {
            if (!voiceLoopActive) return@runOnUiThread
            lastSpeechActivityMs = System.currentTimeMillis()
            duplexRetryMs = 500L
            val combined = (pendingVoiceParts + partial).joinToString(" ")
            voiceStripLabel?.text = combined
            // User is still speaking -> reset the 3s auto-send timer so we never cut them off
            if (pendingVoiceFlush != null) scheduleDuplexFlush()
        }},
        onRms = { db -> voiceWaveView?.setRmsDb(db) },
    )
}

internal fun MainActivity.handlePrimaryAction() {
    if (liveRunning) {
        stopLiveFromUi()
        return
    }
    if (voiceLoopActive) {
        stopVoiceMode(notifyDaemon = true)
        return
    }
    val raw = composerInput?.text?.toString()?.trim().orEmpty()
    val hasFile = attachedFile != null
    if (raw.isNotEmpty() || hasFile) {
        if (micDictating) stopVoiceMode(notifyDaemon = false)
        composerInput?.setText("")
        updateComposerActions()
        handleUserPrompt(if (raw.isNotEmpty()) raw else "Review the attached file.")
        return
    }
    // Primary speech/waveform button represents Live mode when connected to a live-ws daemon.
    if (lastSnapshot.online && liveFeatureWs) {
        if (!ensureMicReady()) return
        if (micDictating) stopVoiceMode(notifyDaemon = false)
        startLiveFromUi()
        return
    }
    if (!ensureMicReady()) return
    if (micDictating) stopVoiceMode(notifyDaemon = false)
    lastSpeechActivityMs = System.currentTimeMillis()
    duplexRetryMs = 500L
    voiceLoopActive = true
    updateComposerActions()
    startDuplexListen()
}


internal fun MainActivity.speakIfConfigured(text: String, onDone: (() -> Unit)? = null) {
    val p = prefs()
    val tts = activeTts()
    val model = p.getString(MainActivity.KEY_TTS_MODEL, null)
    val lang = p.getString(MainActivity.KEY_LANG, "te-IN") ?: "te-IN"
    val sarvamKey = p.getString(MainActivity.KEY_SARVAM_KEY, "") ?: ""
    val daemonHost = DaemonClient.parseHostPort(
        p.getString(MainActivity.KEY_ENDPOINT, DaemonClient.DEFAULT_ENDPOINT) ?: DaemonClient.DEFAULT_ENDPOINT,
    )?.first ?: "127.0.0.1"
    val statusCb: (String) -> Unit = { m -> runOnUiThread { if (voiceLoopActive) voiceStripLabel?.text = m } }
    val doneCb: () -> Unit = { runOnUiThread { onDone?.invoke() } }
    if (voiceLoopActive) showVoiceStrip("Speaking…", UiPalette.accent, pulse = true)
    voiceEngine?.speakConfigured(
        text = text.take(450),
        provider = tts,
        model = model,
        langTag = lang,
        sarvamKey = sarvamKey,
        daemonHost = daemonHost,
        onStatus = statusCb,
        onDone = doneCb,
    )
}

internal fun MainActivity.cancelPendingVoiceFlush(clearParts: Boolean) {
    pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
    pendingVoiceFlush = null
    pendingCountdownTick?.let { mainHandler.removeCallbacks(it) }
    pendingCountdownTick = null
    pendingReopenListen?.let { mainHandler.removeCallbacks(it) }
    pendingReopenListen = null
    if (clearParts) {
        pendingVoiceParts.clear()
        pendingVoiceBubbleIdx = -1
        pendingCountdownSec = 0
    }
}

internal fun MainActivity.scheduleDuplexFlush() {
    pendingVoiceFlush?.let { mainHandler.removeCallbacks(it) }
    pendingCountdownTick?.let { mainHandler.removeCallbacks(it) }
    pendingCountdownSec = (MainActivity.TRANSCRIPT_WAIT_MS / 1000L).toInt().coerceAtLeast(1)
    val preview = pendingVoiceParts.joinToString(" ")
    showVoiceStrip("Sending in ${pendingCountdownSec}s · $preview", UiPalette.mint, pulse = true)

    val tick = object : Runnable {
        override fun run() {
            if (pendingVoiceFlush == null || !voiceLoopActive) return
            pendingCountdownSec -= 1
            if (pendingCountdownSec > 0) {
                voiceStripLabel?.text = "Sending in ${pendingCountdownSec}s · ${pendingVoiceParts.joinToString(" ")}"
                mainHandler.postDelayed(this, 1000L)
            }
        }
    }
    pendingCountdownTick = tick
    mainHandler.postDelayed(tick, 1000L)

    val flush = Runnable {
        val parts = pendingVoiceParts.toList()
        cancelPendingVoiceFlush(clearParts = true)
        voiceEngine?.stopListening()
        val fullPrompt = parts.joinToString(" ").trim()
        if (fullPrompt.isNotEmpty()) dispatchPromptNow(fullPrompt, fromVoice = true)
    }
    pendingVoiceFlush = flush
    mainHandler.postDelayed(flush, MainActivity.TRANSCRIPT_WAIT_MS)
}

internal fun MainActivity.queueVoiceTranscript(chunk: String) {
    val text = chunk.trim()
    if (text.isEmpty()) return
    pendingVoiceParts.add(text)
    scheduleDuplexFlush()
}

