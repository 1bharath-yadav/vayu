package dev.vayu.bubble

import android.content.Context
import android.content.Intent
import android.media.MediaPlayer
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.speech.tts.TextToSpeech
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.OutputStreamWriter
import java.net.HttpURLConnection
import java.net.URL
import java.util.Locale
import java.util.concurrent.Executors

/** Zero-SDK Android VoiceEngine supporting native TTS/STT and Sarvam AI REST (`bulbul:v4-flash`). */
class VoiceEngine(private val context: Context) : TextToSpeech.OnInitListener {
    private val io = Executors.newSingleThreadExecutor()
    private var tts: TextToSpeech? = null
    private var ttsReady: Boolean = false
    private var recognizer: SpeechRecognizer? = null
    private var mediaPlayer: MediaPlayer? = null

    init {
        runCatching { tts = TextToSpeech(context.applicationContext, this) }
    }

    override fun onInit(status: Int) {
        ttsReady = status == TextToSpeech.SUCCESS
    }

    fun shutdown() {
        io.shutdownNow()
        runCatching { tts?.stop(); tts?.shutdown() }
        runCatching { recognizer?.destroy() }
        runCatching { mediaPlayer?.release() }
        tts = null
        recognizer = null
        mediaPlayer = null
    }

    fun isSttAvailable(): Boolean = runCatching { SpeechRecognizer.isRecognitionAvailable(context) }.getOrDefault(false)

    fun speakAndroid(text: String, langTag: String, onStatus: (String) -> Unit) {
        val engine = tts
        if (engine == null || !ttsReady) {
            onStatus("Android TTS engine not ready on this device.")
            return
        }
        val locale = when (langTag) {
            "auto" -> Locale.getDefault()
            else -> Locale.forLanguageTag(langTag)
        }
        runCatching {
            engine.language = locale
            engine.speak(text, TextToSpeech.QUEUE_FLUSH, null, "vayu-tts")
            onStatus("Speaking via Android TTS ($langTag).")
        }.onFailure { e ->
            onStatus("Android TTS error: ${e.message}")
        }
    }

    fun speakSarvam(text: String, apiKey: String, model: String, langCode: String, onStatus: (String) -> Unit) {
        if (apiKey.isBlank()) {
            onStatus("Enter your Sarvam API key first.")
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
                    return@execute
                }
                val audioB64 = JSONObject(respText).getJSONArray("audios").getString(0)
                val wavBytes = Base64.decode(audioB64, Base64.DEFAULT)
                val tmp = File(context.cacheDir, "vayu_sarvam_tts.wav")
                tmp.writeBytes(wavBytes)
                mediaPlayer?.release()
                mediaPlayer = MediaPlayer().apply {
                    setDataSource(tmp.absolutePath)
                    prepare()
                    start()
                }
                onStatus("Playing Sarvam $model (${wavBytes.size} B WAV).")
            } catch (e: Exception) {
                onStatus("Sarvam TTS failed: ${e.message}")
            }
        }
    }

    fun startListeningAndroid(langTag: String, onResult: (String) -> Unit, onStatus: (String) -> Unit) {
        if (!isSttAvailable()) {
            onStatus("No Android SpeechRecognizer service on this device (install Google Speech / use Sarvam).")
            return
        }
        runCatching { recognizer?.destroy() }
        recognizer = SpeechRecognizer.createSpeechRecognizer(context).apply {
            setRecognitionListener(object : RecognitionListener {
                override fun onReadyForSpeech(params: Bundle?) = onStatus("Listening...")
                override fun onBeginningOfSpeech() {}
                override fun onRmsChanged(rmsdB: Float) {}
                override fun onBufferReceived(buffer: ByteArray?) {}
                override fun onEndOfSpeech() = onStatus("Transcribing...")
                override fun onError(error: Int) = onStatus("Mic/STT error code $error")
                override fun onResults(results: Bundle?) {
                    val list = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    val heard = list?.firstOrNull().orEmpty()
                    if (heard.isNotBlank()) onResult(heard) else onStatus("No speech recognized.")
                }
                override fun onPartialResults(partialResults: Bundle?) {}
                override fun onEvent(eventType: Int, params: Bundle?) {}
            })
        }
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            if (langTag != "auto") putExtra(RecognizerIntent.EXTRA_LANGUAGE, langTag)
        }
        recognizer?.startListening(intent)
    }
}
