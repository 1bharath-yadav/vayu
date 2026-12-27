package dev.vayu.bubble

import android.content.Context
import android.content.Intent
import android.media.MediaPlayer
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.OutputStreamWriter
import java.net.HttpURLConnection
import java.net.URL
import java.util.Locale
import java.util.concurrent.Executors

/** Zero-SDK Android VoiceEngine supporting native TTS/STT (with RMS + partials + duplex callbacks) and Sarvam AI REST. */
class VoiceEngine(private val context: Context) : TextToSpeech.OnInitListener {
    private val io = Executors.newSingleThreadExecutor()
    private var tts: TextToSpeech? = null
    private var ttsReady: Boolean = false
    private var recognizer: SpeechRecognizer? = null
    private var mediaPlayer: MediaPlayer? = null
    private var onTtsDone: (() -> Unit)? = null
    private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())

    init {
        runCatching {
            tts = TextToSpeech(context.applicationContext, this).apply {
                setOnUtteranceProgressListener(object : UtteranceProgressListener() {
                    override fun onStart(utteranceId: String?) {}
                    override fun onDone(utteranceId: String?) {
                        val cb = onTtsDone
                        onTtsDone = null
                        cb?.invoke()
                    }
                    @Deprecated("Deprecated in Java")
                    override fun onError(utteranceId: String?) {
                        val cb = onTtsDone
                        onTtsDone = null
                        cb?.invoke()
                    }
                    override fun onError(utteranceId: String?, errorCode: Int) {
                        val cb = onTtsDone
                        onTtsDone = null
                        cb?.invoke()
                    }
                })
            }
        }
    }

    override fun onInit(status: Int) {
        ttsReady = status == TextToSpeech.SUCCESS
    }

    fun shutdown() {
        io.shutdownNow()
        onTtsDone = null
        runCatching { tts?.stop(); tts?.shutdown() }
        stopListening()
        stopSpeaking()
        tts = null
    }

    fun stopListening() {
        val rec = recognizer
        recognizer = null
        if (rec != null) {
            mainHandler.post {
                runCatching {
                    rec.setRecognitionListener(null)
                    rec.cancel()
                    rec.destroy()
                }
            }
        }
    }

    fun stopSpeaking() {
        onTtsDone = null
        runCatching { tts?.stop() }
        runCatching {
            mediaPlayer?.setOnCompletionListener(null)
            mediaPlayer?.setOnErrorListener(null)
            mediaPlayer?.stop()
            mediaPlayer?.release()
        }
        mediaPlayer = null
    }

    fun isSttAvailable(): Boolean = runCatching { SpeechRecognizer.isRecognitionAvailable(context) }.getOrDefault(false)

    fun speakAndroid(
        text: String,
        langTag: String,
        onStatus: (String) -> Unit,
        onDone: (() -> Unit)? = null,
    ) {
        val engine = tts
        if (engine == null || !ttsReady) {
            onStatus("Android TTS engine not ready on this device.")
            onDone?.invoke()
            return
        }
        val preferred = if (langTag == "auto") Locale.getDefault() else Locale.forLanguageTag(langTag)
        val locale = runCatching {
            val avail = engine.isLanguageAvailable(preferred)
            if (avail >= TextToSpeech.LANG_AVAILABLE) preferred else Locale.getDefault()
        }.getOrDefault(Locale.getDefault())
        onTtsDone = onDone
        runCatching {
            engine.language = locale
            val res = engine.speak(text, TextToSpeech.QUEUE_FLUSH, null, "vayu-tts-${System.nanoTime()}")
            if (res == TextToSpeech.SUCCESS) {
                onStatus("Speaking (${locale.toLanguageTag()})…")
            } else {
                onTtsDone = null
                onStatus("Android TTS failed to queue speech.")
                onDone?.invoke()
            }
        }.onFailure { e ->
            onTtsDone = null
            onStatus("Android TTS error: ${e.message}")
            onDone?.invoke()
        }
    }

    fun speakSarvam(
        text: String,
        apiKey: String,
        model: String,
        langCode: String,
        onStatus: (String) -> Unit,
        onDone: (() -> Unit)? = null,
    ) {
        if (apiKey.isBlank()) {
            onStatus("Enter your Sarvam API key first.")
            onDone?.invoke()
            return
        }
        io.execute {
            try {
                val url = URL("https://api.sarvam.ai/text-to-speech")
                val conn = (url.openConnection() as HttpURLConnection).apply {
                    requestMethod = "POST"
                    connectTimeout = 8000
                    readTimeout = 15000
                    doOutput = true
                    setRequestProperty("Content-Type", "application/json")
                    setRequestProperty("api-subscription-key", apiKey.trim())
                }
                val body = JSONObject().apply {
                    put("inputs", JSONArray().put(text))
                    put("target_language_code", if (langCode == "auto") "te-IN" else langCode)
                    put("model", model.ifBlank { "bulbul:v4-flash" })
                }
                OutputStreamWriter(conn.outputStream, Charsets.UTF_8).use {
                    it.write(body.toString())
                    it.flush()
                }
                val code = conn.responseCode
                val respText = (if (code in 200..299) conn.inputStream else conn.errorStream)
                    ?.bufferedReader()?.readText().orEmpty()
                if (code !in 200..299) {
                    onStatus("Sarvam HTTP $code: ${respText.take(120)}")
                    onDone?.invoke()
                    return@execute
                }
                val audioB64 = JSONObject(respText).getJSONArray("audios").getString(0)
                val wavBytes = Base64.decode(audioB64, Base64.DEFAULT)
                playAudioBytes(wavBytes, "wav", "Speaking (Sarvam $model)…", onStatus, onDone)
            } catch (e: Exception) {
                onStatus("Sarvam TTS failed: ${e.message}")
                onDone?.invoke()
            }
        }
    }

    private fun playAudioBytes(
        bytes: ByteArray,
        ext: String,
        label: String,
        onStatus: (String) -> Unit,
        onDone: (() -> Unit)?,
    ) {
        val tmp = File(context.cacheDir, "vayu_tts_out.$ext")
        tmp.writeBytes(bytes)
        stopSpeaking()
        mediaPlayer = MediaPlayer().apply {
            setDataSource(tmp.absolutePath)
            setOnCompletionListener { mp ->
                mp.release()
                if (mediaPlayer === mp) mediaPlayer = null
                onDone?.invoke()
            }
            setOnErrorListener { mp, _, _ ->
                mp.release()
                if (mediaPlayer === mp) mediaPlayer = null
                onDone?.invoke()
                true
            }
            prepare()
            start()
        }
        onStatus(label)
    }

    fun speakOpenAiHttp(
        text: String,
        host: String,
        port: Int = 8880,
        model: String = "tts-1",
        onStatus: (String) -> Unit,
        onDone: (() -> Unit)? = null,
    ) {
        io.execute {
            try {
                val url = URL("http://${host.ifBlank { "127.0.0.1" }}:$port/v1/audio/speech")
                val conn = (url.openConnection() as HttpURLConnection).apply {
                    requestMethod = "POST"
                    connectTimeout = 4000
                    readTimeout = 20000
                    doOutput = true
                    setRequestProperty("Content-Type", "application/json")
                }
                val body = JSONObject().apply {
                    put("model", model.ifBlank { "tts-1" })
                    put("input", text)
                    put("response_format", "wav")
                }
                OutputStreamWriter(conn.outputStream, Charsets.UTF_8).use {
                    it.write(body.toString())
                    it.flush()
                }
                val code = conn.responseCode
                if (code !in 200..299) {
                    val err = conn.errorStream?.bufferedReader()?.readText().orEmpty().take(120)
                    onStatus("OpenAI HTTP $code: $err")
                    onDone?.invoke()
                    return@execute
                }
                val bytes = conn.inputStream.readBytes()
                val ext = if (conn.contentType?.contains("mpeg") == true) "mp3" else "wav"
                playAudioBytes(bytes, ext, "Speaking (HTTP :$port)…", onStatus, onDone)
            } catch (e: Exception) {
                onStatus("OpenAI HTTP :$port unreachable: ${e.message}")
                onDone?.invoke()
            }
        }
    }

    /**
     * Single shared TTS dispatcher used by BOTH MainActivity and BubbleService.
     * Never silently substitutes Android TTS when another engine was explicitly chosen.
     */
    fun speakConfigured(
        text: String,
        provider: String,
        model: String?,
        langTag: String,
        sarvamKey: String,
        daemonHost: String,
        onStatus: (String) -> Unit,
        onDone: (() -> Unit)? = null,
    ) {
        when (provider.lowercase()) {
            "android", "termux" -> speakAndroid(text, langTag, onStatus, onDone)
            "sarvam" -> {
                if (sarvamKey.isBlank()) {
                    onStatus("Sarvam API key missing — add it in Voice settings.")
                    onDone?.invoke()
                } else {
                    speakSarvam(text, sarvamKey, "bulbul:v4-flash", langTag, onStatus, onDone)
                }
            }
            "openai-http" -> speakOpenAiHttp(text, daemonHost, 8880, model ?: "tts-1", onStatus, onDone)
            else -> {
                onStatus("$provider TTS isn't playable in-app yet — pick Android, Sarvam, or OpenAI HTTP (:8880).")
                onDone?.invoke()
            }
        }
    }

    fun startListeningAndroid(
        langTag: String,
        onResult: (String) -> Unit,
        onStatus: (String) -> Unit,
        onErrorCode: ((Int, String) -> Unit)? = null,
        onPartial: ((String) -> Unit)? = null,
        onRms: ((Float) -> Unit)? = null,
        retriesLeft: Int = 1,
    ) {
        if (!isSttAvailable()) {
            val msg = "No Android SpeechRecognizer service on this device."
            onErrorCode?.invoke(-1, msg)
            onStatus(msg)
            return
        }
        val old = recognizer
        recognizer = null
        runCatching {
            old?.setRecognitionListener(null)
            old?.cancel()
            old?.destroy()
        }
        var settled = false
        val rec = SpeechRecognizer.createSpeechRecognizer(context)
        recognizer = rec
        rec.setRecognitionListener(object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) = onStatus("Listening…")
            override fun onBeginningOfSpeech() {}
            override fun onRmsChanged(rmsdB: Float) { onRms?.invoke(rmsdB) }
            override fun onBufferReceived(buffer: ByteArray?) {}
            override fun onEndOfSpeech() = onStatus("Transcribing…")
            override fun onError(error: Int) {
                if (settled || recognizer !== rec) return
                settled = true
                if ((error == 11 || error == SpeechRecognizer.ERROR_RECOGNIZER_BUSY) && retriesLeft > 0) {
                    mainHandler.postDelayed({
                        if (recognizer === rec) {
                            startListeningAndroid(langTag, onResult, onStatus, onErrorCode, onPartial, onRms, retriesLeft - 1)
                        }
                    }, 260L)
                    return
                }
                val label = sttErrorLabel(error)
                if (onErrorCode != null) onErrorCode(error, label) else onStatus(label)
            }
            override fun onResults(results: Bundle?) {
                if (settled || recognizer !== rec) return
                settled = true
                val list = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                val heard = list?.firstOrNull()?.trim().orEmpty()
                if (heard.isNotBlank()) {
                    onResult(heard)
                } else if (onErrorCode != null) {
                    onErrorCode(SpeechRecognizer.ERROR_NO_MATCH, sttErrorLabel(SpeechRecognizer.ERROR_NO_MATCH))
                } else {
                    onStatus(sttErrorLabel(SpeechRecognizer.ERROR_NO_MATCH))
                }
            }
            override fun onPartialResults(partialResults: Bundle?) {
                if (settled || recognizer !== rec) return
                val text = partialResults
                    ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull()
                    ?.trim()
                    .orEmpty()
                if (text.isNotEmpty()) onPartial?.invoke(text)
            }
            override fun onEvent(eventType: Int, params: Bundle?) {}
        })
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
            putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 3)
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_MINIMUM_LENGTH_MILLIS, 400L)
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, 1500L)
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_POSSIBLY_COMPLETE_SILENCE_LENGTH_MILLIS, 1200L)
            if (langTag != "auto") {
                putExtra(RecognizerIntent.EXTRA_LANGUAGE, langTag)
                putExtra(RecognizerIntent.EXTRA_LANGUAGE_PREFERENCE, langTag)
            }
        }
        runCatching { rec.startListening(intent) }.onFailure { e ->
            settled = true
            val msg = e.message ?: "Failed to start mic"
            if (onErrorCode != null) onErrorCode(SpeechRecognizer.ERROR_AUDIO, msg) else onStatus(msg)
        }
    }

    companion object {
        const val IDLE_AUTO_STOP_MS = 15L * 60L * 1000L

        /** Only missing recognizer or revoked permission should kill continuous duplex listening. */
        fun isFatalSttError(code: Int): Boolean =
            code == -1 || code == SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS

        fun sttErrorLabel(code: Int): String = when (code) {
            SpeechRecognizer.ERROR_NO_MATCH -> "No speech detected"
            SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> "Speech timeout"
            SpeechRecognizer.ERROR_RECOGNIZER_BUSY -> "Mic busy — retrying"
            SpeechRecognizer.ERROR_AUDIO -> "Audio capture error"
            SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT -> "Network error"
            SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> "Mic permission denied"
            SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE, SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED -> "Language pack unavailable"
            11 -> "Speech service disconnected — try again"
            else -> "Mic error ($code)"
        }
    }
}
