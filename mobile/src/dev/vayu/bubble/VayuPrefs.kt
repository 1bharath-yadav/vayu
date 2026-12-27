package dev.vayu.bubble

/** Shared preference keys used by Rune OS drivers (`BubbleService`, `VayuAndroidBridge`, receivers). */
object VayuPrefs {
    const val PREFS = "vayu_bubble_prefs"
    const val KEY_ENDPOINT = "endpoint"
    const val KEY_TOKEN = "token"
    const val KEY_RUNTIME = "selected_runtime"
    const val KEY_TTS = "tts_provider"
    const val KEY_TTS_MODEL = "tts_model"
    const val KEY_LANG = "voice_lang"
    const val KEY_SARVAM_KEY = "sarvam_key"
    const val KEY_SETUP_INSTALLED = "setup_installed_ids"
    const val KEY_ACTIVE_PROJECT = "active_project_id"
}
