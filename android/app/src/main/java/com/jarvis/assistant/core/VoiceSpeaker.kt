package com.jarvis.assistant.core

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger

/**
 * Speaks replies with Fish Audio streaming TTS when a key is saved,
 * and with the phone's built-in TextToSpeech engine otherwise or as a fallback.
 */
class VoiceSpeaker(context: Context, private val settings: SettingsStore) {
    interface Listener {
        fun onSpeakingChanged(speaking: Boolean)
        fun onNotice(message: String)
    }

    private val appContext = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val executor = Executors.newSingleThreadExecutor()
    private val generation = AtomicInteger(0)
    var listener: Listener? = null
    private var player: MediaPlayer? = null
    private var speaking = false
    private var released = false
    private var tts: TextToSpeech? = null
    private var ttsReady = false

    init {
        tts = TextToSpeech(appContext) { status -> onTtsInit(status) }
    }

    private fun onTtsInit(status: Int) {
        val engine = tts
        if (status == TextToSpeech.SUCCESS && engine != null) {
            ttsReady = true
            try {
                engine.language = Locale.US
                engine.setSpeechRate(0.98f)
            } catch (_: Exception) {
                // Keep the default voice when the language pack is missing.
            }
            engine.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
                override fun onStart(utteranceId: String?) { setSpeaking(true) }
                override fun onDone(utteranceId: String?) { setSpeaking(false) }
                @Deprecated("Deprecated in Java")
                override fun onError(utteranceId: String?) { setSpeaking(false) }
                override fun onError(utteranceId: String?, errorCode: Int) { setSpeaking(false) }
                override fun onStop(utteranceId: String?, interrupted: Boolean) { setSpeaking(false) }
            })
        } else {
            ttsReady = false
        }
    }

    fun isSpeakingNow(): Boolean = speaking

    fun speak(rawText: String) {
        val text = sanitize(rawText)
        if (text.isBlank()) return
        val gen = generation.incrementAndGet()
        if (!settings.ttsEnabled) {
            setSpeaking(false)
            return
        }
        setSpeaking(true)
        if (settings.hasFishKey) {
            executor.execute {
                val file = downloadFish(text, gen)
                if (gen != generation.get()) {
                    file?.delete()
                    return@execute
                }
                if (file == null) {
                    speakWithSystem(text, gen)
                } else {
                    main.post {
                        if (gen != generation.get()) {
                            file.delete()
                            return@post
                        }
                        playFile(file, text, gen)
                    }
                }
            }
        } else {
            speakWithSystem(text, gen)
        }
    }

    /** Stops speech at once (barge-in, new command, or leaving the app). */
    fun stop() {
        generation.incrementAndGet()
        main.post {
            try { player?.stop() } catch (_: Exception) { }
            try { player?.release() } catch (_: Exception) { }
            player = null
            try { tts?.stop() } catch (_: Exception) { }
            if (speaking) {
                speaking = false
                listener?.onSpeakingChanged(false)
            }
        }
    }

    fun release() {
        released = true
        generation.incrementAndGet()
        try { executor.shutdownNow() } catch (_: Exception) { }
        main.post {
            try { player?.release() } catch (_: Exception) { }
            player = null
            try { tts?.stop() } catch (_: Exception) { }
            try { tts?.shutdown() } catch (_: Exception) { }
            tts = null
        }
    }

    private fun playFile(file: File, text: String, gen: Int) {
        try {
            try { player?.release() } catch (_: Exception) { }
            val mp = MediaPlayer()
            mp.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                    .build()
            )
            mp.setDataSource(file.absolutePath)
            mp.setOnCompletionListener {
                if (gen == generation.get()) setSpeaking(false)
                try { mp.release() } catch (_: Exception) { }
                file.delete()
                if (player === mp) player = null
            }
            mp.setOnErrorListener { _, _, _ ->
                if (player === mp) player = null
                try { mp.release() } catch (_: Exception) { }
                file.delete()
                if (gen == generation.get()) speakWithSystem(text, gen)
                true
            }
            player = mp
            mp.prepare()
            mp.start()
        } catch (_: Exception) {
            try { player?.release() } catch (_: Exception) { }
            player = null
            file.delete()
            if (gen == generation.get()) speakWithSystem(text, gen)
        }
    }

    private fun speakWithSystem(text: String, gen: Int) {
        main.post {
            if (gen != generation.get() || released) return@post
            val engine = tts
            if (engine != null && ttsReady) {
                setSpeaking(true)
                val params = Bundle().apply {
                    putFloat(TextToSpeech.Engine.KEY_PARAM_VOLUME, 1.0f)
                }
                val ok = try {
                    engine.speak(text, TextToSpeech.QUEUE_FLUSH, params, "jarvis_$gen")
                } catch (_: Exception) {
                    TextToSpeech.ERROR
                }
                if (ok != TextToSpeech.SUCCESS) setSpeaking(false)
            } else {
                setSpeaking(false)
                listener?.onNotice("The phone voice is not ready. Text replies still work.")
            }
        }
    }

    private fun downloadFish(text: String, gen: Int): File? {
        val key = settings.fishApiKey
        if (key.isBlank()) return null
        val payload = JSONObject().apply {
            put("text", text)
            put("format", "mp3")
            put("mp3_bitrate", 128)
            put("latency", "low")
            put("normalize", true)
            if (settings.fishVoiceId.isNotBlank()) put("reference_id", settings.fishVoiceId)
        }
        val conn = try {
            (URL("https://api.fish.audio/v1/tts").openConnection() as HttpURLConnection).apply {
                requestMethod = "POST"
                connectTimeout = 15000
                readTimeout = 120000
                doOutput = true
                setRequestProperty("Authorization", "Bearer $key")
                setRequestProperty("Content-Type", "application/json")
                setRequestProperty("Accept", "audio/mpeg")
                setRequestProperty("model", settings.fishModel)
            }
        } catch (_: Exception) {
            notifyNotice("Could not reach Fish Audio. Using the phone voice.")
            return null
        }
        return try {
            conn.outputStream.use { it.write(payload.toString().toByteArray(Charsets.UTF_8)) }
            val code = conn.responseCode
            if (code !in 200..299) {
                val raw = try {
                    conn.errorStream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: ""
                } catch (_: Exception) {
                    ""
                }
                if (gen == generation.get()) notifyNotice(fishErrorNotice(code, raw))
                null
            } else {
                val out = File(appContext.cacheDir, "jarvis_reply_$gen.mp3")
                conn.inputStream.use { input -> out.outputStream().use { input.copyTo(it) } }
                if (out.length() < 64L) {
                    out.delete()
                    notifyNotice("Fish Audio returned no audio. Using the phone voice.")
                    null
                } else {
                    out
                }
            }
        } catch (_: Exception) {
            if (gen == generation.get()) notifyNotice("Could not reach Fish Audio. Using the phone voice.")
            null
        } finally {
            conn.disconnect()
        }
    }

    private fun fishErrorNotice(code: Int, raw: String): String {
        val body = raw.lowercase(Locale.US)
        return when {
            code == 401 -> "Fish Audio rejected the API key. Using the phone voice."
            code == 402 -> "Fish Audio credit is used up. Using the phone voice."
            code == 403 && body.contains("insufficient_scope") -> "Fish Audio key lacks the tts:write permission. Using the phone voice."
            code == 429 -> "Fish Audio is busy. Using the phone voice."
            else -> "Fish Audio failed ($code). Using the phone voice."
        }
    }

    private fun setSpeaking(value: Boolean) {
        main.post {
            if (released) return@post
            if (speaking == value) return@post
            speaking = value
            listener?.onSpeakingChanged(value)
        }
    }

    private fun notifyNotice(message: String) {
        main.post { if (!released) listener?.onNotice(message) }
    }

    private fun sanitize(text: String): String {
        var clean = text.replace(Regex("[*_`#>]+"), " ").replace(Regex("\\s+"), " ").trim()
        if (clean.length > 900) clean = clean.take(900)
        return clean
    }
}
