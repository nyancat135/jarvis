package com.jarvis.assistant.core

import android.content.Context

/**
 * Local settings stored in private SharedPreferences.
 * Secret keys are write-only from the UI: they are never shown again after saving.
 */
class SettingsStore(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences("jarvis_settings", Context.MODE_PRIVATE)

    var fishApiKey: String
        get() = prefs.getString(KEY_FISH_KEY, "") ?: ""
        set(value) = prefs.edit().putString(KEY_FISH_KEY, value.trim()).apply()

    var fishVoiceId: String
        get() = prefs.getString(KEY_FISH_VOICE, DEFAULT_VOICE_ID) ?: DEFAULT_VOICE_ID
        set(value) = prefs.edit().putString(KEY_FISH_VOICE, value.trim().ifEmpty { DEFAULT_VOICE_ID }).apply()

    var fishModel: String
        get() = prefs.getString(KEY_FISH_MODEL, DEFAULT_FISH_MODEL) ?: DEFAULT_FISH_MODEL
        set(value) = prefs.edit().putString(KEY_FISH_MODEL, value.trim().ifEmpty { DEFAULT_FISH_MODEL }).apply()

    var ttsEnabled: Boolean
        get() = prefs.getBoolean(KEY_TTS_ENABLED, true)
        set(value) = prefs.edit().putBoolean(KEY_TTS_ENABLED, value).apply()

    var assistantTitle: String
        get() = prefs.getString(KEY_TITLE, "sir")?.ifBlank { "sir" } ?: "sir"
        set(value) = prefs.edit().putString(KEY_TITLE, value.trim().ifEmpty { "sir" }).apply()

    var llmProvider: String
        get() = if (prefs.getString(KEY_LLM_PROVIDER, "offline") == "openai") "openai" else "offline"
        set(value) = prefs.edit().putString(KEY_LLM_PROVIDER, if (value == "openai") "openai" else "offline").apply()

    var llmBaseUrl: String
        get() = prefs.getString(KEY_LLM_BASE, "") ?: ""
        set(value) = prefs.edit().putString(KEY_LLM_BASE, value.trim()).apply()

    var llmModel: String
        get() = prefs.getString(KEY_LLM_MODEL, "") ?: ""
        set(value) = prefs.edit().putString(KEY_LLM_MODEL, value.trim()).apply()

    var llmApiKey: String
        get() = prefs.getString(KEY_LLM_KEY, "") ?: ""
        set(value) = prefs.edit().putString(KEY_LLM_KEY, value.trim()).apply()

    val hasFishKey: Boolean get() = fishApiKey.isNotBlank()
    val hasLlmKey: Boolean get() = llmApiKey.isNotBlank()
    val llmEnabled: Boolean
        get() = llmProvider == "openai" && llmBaseUrl.isNotBlank() && llmModel.isNotBlank()

    companion object {
        const val DEFAULT_VOICE_ID = "41f0953d7a6b4c078445c7e65d620eeb"
        const val DEFAULT_FISH_MODEL = "s3-pro-free"
        private const val KEY_FISH_KEY = "fishApiKey"
        private const val KEY_FISH_VOICE = "fishVoiceId"
        private const val KEY_FISH_MODEL = "fishModel"
        private const val KEY_TTS_ENABLED = "ttsEnabled"
        private const val KEY_TITLE = "assistantTitle"
        private const val KEY_LLM_PROVIDER = "llmProvider"
        private const val KEY_LLM_BASE = "llmBaseUrl"
        private const val KEY_LLM_MODEL = "llmModel"
        private const val KEY_LLM_KEY = "llmApiKey"
    }
}
