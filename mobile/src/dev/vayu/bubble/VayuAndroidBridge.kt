package dev.vayu.bubble

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import org.json.JSONObject
import java.lang.ref.WeakReference

/**
 * Stateless Android OS driver bridge for Rune `libvayu_ui.so`.
 *
 * - Holds only `applicationContext` and a `WeakReference<Activity>` (never passed to Rust).
 * - Uses standard static JNI methods so `rune::android_main!` retains sole `JNI_OnLoad` ownership.
 */
object VayuAndroidBridge {
    private val mainHandler = Handler(Looper.getMainLooper())
    @Volatile private var appContext: Context? = null
    @Volatile private var activityRef: WeakReference<Activity>? = null
    @Volatile private var voiceEngine: VoiceEngine? = null
    @Volatile private var loaded = false
    @Volatile private var listenActive = false
    private var listenSessionToken = 0L
    private var listenTarget = ""
    private var listenLang = "en-US"
    private var listenRetryMs = 350L
    private var pendingListenRunnable: Runnable? = null
    private const val KEY_BUBBLE_ENABLED = "bubble_enabled"

    @JvmStatic
    external fun nativeInit(filesDir: String, cacheDir: String, abi: String)

    @JvmStatic
    external fun nativeOnSystemEvent(kind: String, payloadJson: String)

    @JvmStatic
    external fun nativeSetActivityActive(active: Boolean)

    @JvmStatic
    external fun nativeDecodeQr(width: Int, height: Int, luma: ByteArray): String?

    @JvmStatic
    fun init(ctx: Context) {
        val app = ctx.applicationContext
        appContext = app
        LocalBridgeServer.ensureStarted(app)
        if (ctx is Activity) {
            activityRef = WeakReference(ctx)
        }
        if (!loaded) {
            loaded = runCatching {
                System.loadLibrary("vayu_ui")
                val abi = Build.SUPPORTED_ABIS.firstOrNull().orEmpty()
                nativeInit(app.filesDir.absolutePath, app.cacheDir.absolutePath, abi)
                true
            }.getOrDefault(false)
        }
        if (loaded) {
            runCatching { nativeSetActivityActive(activityRef?.get() != null) }
        }
    }

    @JvmStatic
    fun setActivity(activity: Activity) {
        activityRef = WeakReference(activity)
        if (loaded) runCatching { nativeSetActivityActive(true) }
    }

    @JvmStatic
    fun clearActivity(activity: Activity) {
        if (activityRef?.get() === activity) {
            LiveCameraStreamer.stop()
            activityRef = null
            if (loaded) runCatching { nativeSetActivityActive(false) }
        }
    }

    private fun stopContinuousListen() {
        listenSessionToken += 1
        listenActive = false
        pendingListenRunnable?.let { mainHandler.removeCallbacks(it) }
        pendingListenRunnable = null
        runCatching { voiceEngine?.stopListening() }
    }

    private fun scheduleContinuousReopen(ctx: Context, token: Long, target: String, lang: String, delayMs: Long) {
        pendingListenRunnable?.let { mainHandler.removeCallbacks(it) }
        val r = Runnable {
            if (listenActive && listenSessionToken == token) {
                startContinuousListen(ctx, token, target, lang)
            }
        }
        pendingListenRunnable = r
        mainHandler.postDelayed(r, delayMs)
    }

    private fun startContinuousListen(ctx: Context, token: Long, target: String, lang: String) {
        if (!listenActive || listenSessionToken != token) return
        val ve = voiceEngine ?: VoiceEngine(ctx).also { voiceEngine = it }
        ve.startListeningAndroid(
            lang,
            onResult = { text -> mainHandler.post {
                if (!listenActive || listenSessionToken != token) return@post
                listenRetryMs = 350L
                val keep = target != "voice_test"
                emitEvent(
                    "voice_transcript",
                    JSONObject()
                        .put("target", target)
                        .put("ok", true)
                        .put("text", text)
                        .put("keep_listening", keep)
                        .toString(),
                )
                if (keep) {
                    val delay = if (target == "composer") 250L else 450L
                    scheduleContinuousReopen(ctx, token, target, lang, delay)
                } else {
                    stopContinuousListen()
                }
            }},
            onStatus = { status -> mainHandler.post {
                if (listenActive && listenSessionToken == token && status == "Listening…") {
                    listenRetryMs = 350L
                }
            }},
            onErrorCode = { code, msg -> mainHandler.post {
                if (!listenActive || listenSessionToken != token) return@post
                if (VoiceEngine.isFatalSttError(code)) {
                    stopContinuousListen()
                    emitEvent(
                        "voice_transcript",
                        JSONObject().put("target", target).put("ok", false).put("err", msg).put("keep_listening", false).toString(),
                    )
                    return@post
                }
                // Keep mic/speech listening continuously across silence, timeouts, and transient errors until Stop.
                val isSilence = code == android.speech.SpeechRecognizer.ERROR_NO_MATCH
                    || code == android.speech.SpeechRecognizer.ERROR_SPEECH_TIMEOUT
                val delay = if (isSilence) {
                    listenRetryMs = 350L
                    350L
                } else {
                    val cur = listenRetryMs
                    listenRetryMs = (listenRetryMs * 3L / 2L).coerceAtMost(1500L)
                    cur
                }
                scheduleContinuousReopen(ctx, token, target, lang, delay)
            }},
            onPartial = {},
            onRms = { db ->
                emitEvent("voice_rms", JSONObject().put("db", db.toDouble()).toString())
            },
        )
    }

    @JvmStatic
    fun emitEvent(kind: String, payloadJson: String) {
        if (!loaded) return
        runCatching { nativeOnSystemEvent(kind, payloadJson) }
    }

    private fun canDrawOverlays(ctx: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.M || Settings.canDrawOverlays(ctx)

    private fun persistPrefs(ctx: Context, ep: String?, tok: String?, runtime: String?) {
        val sp = ctx.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
        val ed = sp.edit()
        if (!ep.isNullOrBlank()) ed.putString(VayuPrefs.KEY_ENDPOINT, ep)
        if (!tok.isNullOrEmpty()) ed.putString(VayuPrefs.KEY_TOKEN, tok)
        if (!runtime.isNullOrBlank()) ed.putString(VayuPrefs.KEY_RUNTIME, runtime)
        ed.apply()
    }

    private fun startBubbleWithPrefs(ctx: Context, ep: String?, tok: String?, runtime: String?): Boolean {
        persistPrefs(ctx, ep, tok, runtime)
        val sp = ctx.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
        val finalEp = ep?.takeIf { it.isNotBlank() } ?: sp.getString(VayuPrefs.KEY_ENDPOINT, "") ?: ""
        val finalTok = tok?.takeIf { it.isNotEmpty() } ?: sp.getString(VayuPrefs.KEY_TOKEN, "") ?: ""
        val finalRt = runtime?.takeIf { it.isNotBlank() } ?: sp.getString(VayuPrefs.KEY_RUNTIME, "codex") ?: "codex"
        if (!canDrawOverlays(ctx)) {
            emitEvent("bubble_state", JSONObject().put("active", false).put("can_draw", false).put("needs_perm", true).toString())
            emitEvent("toast", "Enable Display over other apps for Vayu HUD")
            mainHandler.post {
                runCatching {
                    ctx.startActivity(
                        Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:${ctx.packageName}")).apply {
                            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        },
                    )
                }
            }
            return false
        }
        mainHandler.post {
            runCatching {
                val intent = Intent(ctx, BubbleService::class.java).apply {
                    if (finalEp.isNotBlank()) putExtra(BubbleService.EXTRA_ENDPOINT, finalEp)
                    putExtra(BubbleService.EXTRA_TOKEN, finalTok)
                    putExtra(BubbleService.EXTRA_RUNTIME, finalRt)
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    ctx.startForegroundService(intent)
                } else {
                    ctx.startService(intent)
                }
            }
        }
        return true
    }

    /** Auto-starts the floating HUD orb when overlay permission is granted and user kept it enabled. */
    @JvmStatic
    fun maybeAutoStartBubble(ctx: Context) {
        val sp = ctx.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
        val enabled = sp.getBoolean(KEY_BUBBLE_ENABLED, true)
        val canDraw = canDrawOverlays(ctx)
        if (enabled && canDraw && !BubbleService.isRunning) {
            startBubbleWithPrefs(ctx, null, null, null)
        } else {
            emitEvent("bubble_state", JSONObject().put("active", BubbleService.isRunning).put("can_draw", canDraw).toString())
        }
    }

    /** Forwards incoming `vayu://` deep links (`pair`, `session`) to Rust once per Intent. */
    @JvmStatic
    fun forwardDeepLink(activity: Activity) {
        val intent = activity.intent ?: return
        if (intent.action != Intent.ACTION_VIEW) return
        val data = intent.dataString?.trim().orEmpty()
        if (data.startsWith("vayu://")) {
            intent.data = null
            emitEvent("open_url", data)
        }
    }

    /** Static dispatch target invoked from `ui/android_jni.rs` (never holds raw Activity refs). */
    @JvmStatic
    fun handleCommand(cmd: String, payloadJson: String): Boolean {
        val ctx = appContext ?: return false
        val p = runCatching { JSONObject(payloadJson.ifBlank { "{}" }) }.getOrDefault(JSONObject())
        return when (cmd) {
            "open_external" -> {
                val url = p.optString("url").trim()
                if (url.isEmpty()) return false
                mainHandler.post {
                    runCatching {
                        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
                            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        }
                        ctx.startActivity(intent)
                    }
                }
                true
            }
            "copy_text" -> {
                val text = p.optString("text")
                mainHandler.post {
                    val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                    cm?.setPrimaryClip(ClipData.newPlainText("Vayu", text))
                }
                true
            }
            "bubble_start" -> {
                ctx.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
                    .edit().putBoolean(KEY_BUBBLE_ENABLED, true).apply()
                startBubbleWithPrefs(
                    ctx,
                    p.optString("endpoint").takeIf { it.isNotBlank() },
                    p.optString("token").takeIf { it.isNotEmpty() },
                    p.optString("runtime").takeIf { it.isNotBlank() },
                )
            }
            "bubble_stop" -> {
                ctx.getSharedPreferences(VayuPrefs.PREFS, Context.MODE_PRIVATE)
                    .edit().putBoolean(KEY_BUBBLE_ENABLED, false).apply()
                mainHandler.post { runCatching { ctx.stopService(Intent(ctx, BubbleService::class.java)) } }
                emitEvent("bubble_state", JSONObject().put("active", false).put("can_draw", canDrawOverlays(ctx)).toString())
                true
            }
            "bubble_status" -> {
                emitEvent("bubble_state", JSONObject().put("active", BubbleService.isRunning).put("can_draw", canDrawOverlays(ctx)).toString())
                true
            }
            "sync_prefs" -> {
                persistPrefs(
                    ctx,
                    p.optString("endpoint").takeIf { it.isNotBlank() },
                    p.optString("token").takeIf { it.isNotEmpty() },
                    p.optString("runtime").takeIf { it.isNotBlank() },
                )
                true
            }
            "bubble_sync" -> {
                val ep = p.optString("endpoint").takeIf { it.isNotBlank() }
                val tok = p.optString("token").takeIf { it.isNotEmpty() }
                val rt = p.optString("runtime").takeIf { it.isNotBlank() }
                persistPrefs(ctx, ep, tok, rt)
                val voice = p.optString("voice").takeIf { it.isNotBlank() }
                val workers = if (p.has("workers")) p.optInt("workers") else null
                BubbleService.instance?.syncFromApp(ep, tok, voice, workers)
                true
            }
            "open_html_artifact" -> {
                mainHandler.post {
                    runCatching {
                        val intent = Intent(ctx, WebViewActivity::class.java).apply {
                            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                            putExtra(WebViewActivity.EXTRA_ARTIFACT_ID, p.optString("artifact_id"))
                            putExtra(WebViewActivity.EXTRA_HTTP_URL, p.optString("http_url"))
                            putExtra(WebViewActivity.EXTRA_TITLE, p.optString("title", "Artifact"))
                        }
                        ctx.startActivity(intent)
                    }
                }
                true
            }
            "open_ax_settings" -> {
                mainHandler.post {
                    runCatching {
                        ctx.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                }
                true
            }
            "open_dev_options" -> {
                mainHandler.post {
                    runCatching {
                        ctx.startActivity(Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                }
                true
            }
            "scan_qr" -> {
                mainHandler.post {
                    runCatching {
                        ctx.startActivity(Intent(ctx, QrScannerActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                }
                true
            }
            "termux_run" -> {
                val act = activityRef?.get()
                val id = p.optString("id", "cmd")
                val script = p.optString("script")
                val label = p.optString("label", id)
                if (script.isBlank()) return false
                if (TermuxBridge.isTermuxInstalled(ctx) && !TermuxBridge.hasRunCommandPermission(ctx)) {
                    if (act != null) {
                        mainHandler.post { runCatching { act.requestPermissions(arrayOf(TermuxBridge.PERM_RUN_COMMAND), 2205) } }
                    }
                    emitEvent("toast", "Allow 'Run commands in Termux', then tap again")
                    return true
                }
                mainHandler.post { runCatching { TermuxBridge.installDirect(act ?: ctx, script, label, id) } }
                true
            }
            "request_permissions" -> {
                val act = activityRef?.get() ?: return false
                val only = p.optString("only", "")
                val needed = mutableListOf<String>()
                if (ctx.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    needed.add(android.Manifest.permission.RECORD_AUDIO)
                }
                if (only != "mic") {
                    if (Build.VERSION.SDK_INT >= 33 &&
                        ctx.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED
                    ) {
                        needed.add(android.Manifest.permission.POST_NOTIFICATIONS)
                    }
                    if (TermuxBridge.isTermuxInstalled(ctx) && !TermuxBridge.hasRunCommandPermission(ctx)) {
                        needed.add(TermuxBridge.PERM_RUN_COMMAND)
                    }
                }
                if (needed.isNotEmpty()) {
                    mainHandler.post {
                        runCatching { act.requestPermissions(needed.toTypedArray(), 2202) }
                    }
                }
                true
            }
            "voice_listen" -> {
                val target = p.optString("target", "mic_send")
                val lang = p.optString("lang", "en-US")
                if (ctx.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    val act = activityRef?.get()
                    if (act != null) {
                        mainHandler.post {
                            runCatching { act.requestPermissions(arrayOf(android.Manifest.permission.RECORD_AUDIO), 2203) }
                        }
                    }
                    emitEvent("voice_transcript", JSONObject().put("target", target).put("ok", false).put("err", "Grant microphone permission and tap mic again").toString())
                    return true
                }
                mainHandler.post {
                    pendingListenRunnable?.let { mainHandler.removeCallbacks(it) }
                    pendingListenRunnable = null
                    val token = ++listenSessionToken
                    listenActive = true
                    listenTarget = target
                    listenLang = lang
                    listenRetryMs = 350L
                    startContinuousListen(ctx, token, target, lang)
                }
                true
            }
            "voice_stop" -> {
                mainHandler.post { stopContinuousListen() }
                true
            }
            "live_camera_start" -> {
                val facing = p.optString("facing", "front")
                LiveCameraStreamer.start(ctx, activityRef?.get(), facing)
            }
            "live_camera_stop" -> {
                LiveCameraStreamer.stop()
                true
            }
            "voice_speak" -> {
                val text = p.optString("text")
                val provider = p.optString("tts_provider", "android")
                val lang = p.optString("lang", "en-US")
                if (text.isBlank()) return false
                mainHandler.post {
                    val resumeSpeech = listenActive && listenTarget == "speech_send"
                    val resumeToken = listenSessionToken
                    if (resumeSpeech) {
                        pendingListenRunnable?.let { mainHandler.removeCallbacks(it) }
                        pendingListenRunnable = null
                        runCatching { voiceEngine?.stopListening() }
                    }
                    val ve = voiceEngine ?: VoiceEngine(ctx).also { voiceEngine = it }
                    ve.speakConfigured(text, provider, null, lang, "", "127.0.0.1", {}, {
                        if (resumeSpeech) {
                            mainHandler.post {
                                if (listenActive && listenSessionToken == resumeToken && listenTarget == "speech_send") {
                                    startContinuousListen(ctx, resumeToken, listenTarget, listenLang)
                                }
                            }
                        }
                    })
                }
                true
            }
            "self_adb_start" -> {
                val needed = mutableListOf<String>()
                if (Build.VERSION.SDK_INT >= 33 &&
                    ctx.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED
                ) {
                    needed.add(android.Manifest.permission.POST_NOTIFICATIONS)
                }
                if (TermuxBridge.isTermuxInstalled(ctx) && !TermuxBridge.hasRunCommandPermission(ctx)) {
                    needed.add(TermuxBridge.PERM_RUN_COMMAND)
                }
                if (needed.isNotEmpty()) {
                    val act = activityRef?.get()
                    if (act != null) {
                        mainHandler.post {
                            runCatching { act.requestPermissions(needed.toTypedArray(), 2204) }
                        }
                    }
                    val detail = if (needed.contains(TermuxBridge.PERM_RUN_COMMAND)) {
                        "Allow Notifications & Termux commands, then tap Start"
                    } else {
                        "Allow notifications, then tap Start again"
                    }
                    emitEvent("adb_pair_state", JSONObject().put("state", 0).put("detail", detail).toString())
                    emitEvent("toast", detail)
                    return true
                }
                val openDev = p.optBoolean("open_dev", false)
                mainHandler.post {
                    runCatching {
                        val svc = Intent(ctx, AdbPairService::class.java)
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                            ctx.startForegroundService(svc)
                        } else {
                            ctx.startService(svc)
                        }
                        if (openDev) {
                            SelfAdbHelper.openDevOptions(ctx)
                        }
                    }
                }
                true
            }
            "self_adb_stop" -> {
                mainHandler.post {
                    runCatching {
                        ctx.startService(Intent(ctx, AdbPairService::class.java).setAction(AdbPairService.ACTION_STOP))
                    }
                }
                true
            }
            "self_adb_pair_prompt" -> {
                mainHandler.post { runCatching { SelfAdbPairManager.openDevOptionsWithPrompt(ctx) } }
                true
            }
            "ambient_cue" -> {
                val cue = p.optString("cue", "listen")
                mainHandler.post {
                    runCatching {
                        val tg = android.media.ToneGenerator(android.media.AudioManager.STREAM_NOTIFICATION, 28)
                        val tone = when (cue) {
                            "listen" -> android.media.ToneGenerator.TONE_PROP_BEEP
                            "done" -> android.media.ToneGenerator.TONE_PROP_ACK
                            "error" -> android.media.ToneGenerator.TONE_SUP_ERROR
                            else -> android.media.ToneGenerator.TONE_PROP_BEEP2
                        }
                        tg.startTone(tone, 90)
                        mainHandler.postDelayed({ runCatching { tg.release() } }, 180L)
                    }
                }
                true
            }
            else -> false
        }
    }
}
