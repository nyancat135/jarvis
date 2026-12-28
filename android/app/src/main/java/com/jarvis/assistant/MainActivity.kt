package com.jarvis.assistant

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import com.jarvis.assistant.core.AssistantEngine
import com.jarvis.assistant.core.HistoryStore
import com.jarvis.assistant.core.SettingsStore
import com.jarvis.assistant.core.VoiceSpeaker
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors

class MainActivity : Activity(), VoiceSpeaker.Listener {
    private lateinit var settings: SettingsStore
    private lateinit var history: HistoryStore
    private lateinit var engine: AssistantEngine
    private lateinit var speaker: VoiceSpeaker
    private val executor = Executors.newSingleThreadExecutor()

    private lateinit var orb: OrbView
    private lateinit var pill: TextView
    private lateinit var caption: TextView
    private lateinit var logScroll: ScrollView
    private lateinit var logContainer: LinearLayout
    private lateinit var input: EditText
    private lateinit var micButton: ImageView

    private var recognizer: SpeechRecognizer? = null
    private var listening = false
    private var pendingMicRequest = false
    private var lastReply = ""

    private val density by lazy { resources.displayMetrics.density }
    private fun dp(v: Int): Int = (v * density + 0.5f).toInt()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        settings = SettingsStore(this)
        history = HistoryStore(this)
        engine = AssistantEngine(this, settings, history)
        speaker = VoiceSpeaker(this, settings)
        speaker.listener = this
        window.statusBarColor = Palette.PANEL.toInt()
        window.navigationBarColor = Palette.BG.toInt()
        setContentView(buildUi())
        renderHistory()
        if (settings.hasFishKey) {
            caption.text = "TTS: FISH AUDIO · ${settings.fishModel.uppercase(Locale.US)}"
            caption.postDelayed({ if (orb.state == OrbView.State.IDLE) caption.text = "ONLINE" }, 2600)
        } else {
            caption.text = "ONLINE"
        }
        updatePill()
    }

    /* ── UI ──────────────────────────────────────────────────────────────── */

    private fun rounded(color: Int, radiusDp: Int, strokeColor: Int? = null, strokeDp: Int = 1): GradientDrawable =
        GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(radiusDp).toFloat()
            setColor(color)
            if (strokeColor != null) setStroke(dp(strokeDp), strokeColor)
        }

    private fun mono(sizeSp: Float, color: Int, spacing: Float = 0.12f): TextView = TextView(this).apply {
        textSize = sizeSp
        letterSpacing = spacing
        typeface = Typeface.MONOSPACE
        setTextColor(color)
    }

    private fun buildUi(): View {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                intArrayOf(0xFF06131F.toInt(), Palette.BG.toInt(), Palette.BG.toInt())
            )
            setPadding(dp(16), 0, dp(16), 0)
            fitsSystemWindows = true
        }

        // Header.
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(12), 0, dp(4))
        }
        val titles = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        titles.addView(mono(19f, Palette.CYAN, 0.24f).apply { text = "J.A.R.V.I.S." })
        titles.addView(mono(8.5f, Palette.DIM, 0.26f).apply {
            text = "MARK VII · ANDROID EDITION"
            setPadding(0, dp(2), 0, 0)
        })
        header.addView(titles, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val settingsButton = TextView(this).apply {
            text = "SETTINGS"
            textSize = 9.5f
            letterSpacing = 0.16f
            typeface = Typeface.MONOSPACE
            setTextColor(Palette.CYAN_SOFT)
            background = rounded(0xFF0A1B27.toInt(), 10, 0xFF2A566C.toInt())
            setPadding(dp(11), dp(7), dp(11), dp(7))
            isClickable = true
            setOnClickListener { SettingsDialog.show(this@MainActivity, settings); updatePill() }
        }
        header.addView(settingsButton)
        root.addView(header)

        // Status pill.
        pill = mono(9.5f, Palette.CYAN_DEEP, 0.14f).apply {
            background = rounded(0xFF07151F.toInt(), 8, 0xFF17384A.toInt())
            setPadding(dp(9), dp(4), dp(9), dp(4))
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { topMargin = dp(6) }
        }
        root.addView(pill)

        // Orb.
        orb = OrbView(this)
        val orbHolder = FrameLayout(this)
        orbHolder.addView(orb, FrameLayout.LayoutParams(dp(158), dp(158), Gravity.CENTER))
        orbHolder.layoutParams = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(170)
        ).apply { topMargin = dp(2) }
        root.addView(orbHolder)

        // Caption.
        caption = mono(9.5f, Palette.CYAN_DEEP, 0.2f).apply {
            gravity = Gravity.CENTER
            setTextColor(Palette.MUTED)
        }
        root.addView(caption, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(4) })

        // Command log.
        logContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(4), 0, dp(4))
        }
        logScroll = ScrollView(this).apply {
            isFillViewport = true
            isVerticalScrollBarEnabled = false
            addView(logContainer, ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ))
        }
        root.addView(logScroll, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f
        ))

        // Quick chips.
        val chips = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
        }
        val chipRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(6), 0, dp(4))
        }
        val quick = listOf(
            "What can you do?",
            "System status",
            "List apps",
            "Flashlight on",
            "Search for NASA"
        )
        for ((index, label) in quick.withIndex()) {
            val chip = TextView(this).apply {
                text = label
                textSize = 12f
                setTextColor(Palette.TEXT)
                background = rounded(0xFF0A1620.toInt(), 16, 0xFF214A5F.toInt())
                setPadding(dp(13), dp(7), dp(13), dp(7))
                isClickable = true
                setOnClickListener { sendCommand(label) }
            }
            chipRow.addView(chip, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { if (index > 0) marginStart = dp(8) })
        }
        chips.addView(chipRow)
        root.addView(chips)

        // Composer.
        val composer = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(4), 0, dp(12))
        }
        input = EditText(this).apply {
            hint = "Ask J.A.R.V.I.S. or type a command"
            setHintTextColor(Palette.DIM)
            setTextColor(Palette.TEXT)
            textSize = 14f
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            isSingleLine = true
            imeOptions = EditorInfo.IME_ACTION_SEND
            background = rounded(0xFF08131C.toInt(), 22, 0xFF1E465A.toInt())
            setPadding(dp(16), dp(11), dp(16), dp(11))
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_SEND) {
                    sendCommand(text.toString())
                    true
                } else {
                    false
                }
            }
        }
        composer.addView(input, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))

        micButton = ImageView(this).apply {
            setImageResource(R.drawable.ic_mic)
            setColorFilter(Palette.CYAN)
            background = rounded(0xFF0A1B27.toInt(), 22, 0xFF2A566C.toInt())
            setPadding(dp(11), dp(11), dp(11), dp(11))
            isClickable = true
            contentDescription = "Voice input"
            setOnClickListener { toggleListening() }
        }
        composer.addView(micButton, LinearLayout.LayoutParams(dp(44), dp(44)).apply { marginStart = dp(8) })

        val send = ImageView(this).apply {
            setImageResource(R.drawable.ic_send)
            setColorFilter(Palette.INK)
            background = rounded(Palette.CYAN, 22)
            setPadding(dp(11), dp(11), dp(11), dp(11))
            isClickable = true
            contentDescription = "Send"
            setOnClickListener { sendCommand(input.text.toString()) }
        }
        composer.addView(send, LinearLayout.LayoutParams(dp(44), dp(44)).apply { marginStart = dp(8) })

        root.addView(composer)
        return root
    }

    private fun renderHistory() {
        val messages = history.recentMessages(60)
        if (messages.isEmpty()) {
            val greeting = "Good ${timeOfDay()}, ${settings.assistantTitle}. J.A.R.V.I.S. online. Tap the microphone or type a command."
            lastReply = greeting
            addBubble("assistant", greeting, save = true)
        } else {
            for (m in messages) addBubble(m.role, m.content, save = false)
            history.recentMessages(60).lastOrNull { it.role == "assistant" }?.let { lastReply = it.content }
        }
    }

    private fun timeOfDay(): String {
        val hour = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
        return when {
            hour < 5 -> "evening"
            hour < 12 -> "morning"
            hour < 18 -> "afternoon"
            else -> "evening"
        }
    }

    private fun addBubble(role: String, text: String, save: Boolean) {
        if (save) history.addMessage(role, text)
        val user = role == "user"
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val stamp = SimpleDateFormat("h:mm a", Locale.US).format(Date())
        val who = mono(8.5f, if (user) Palette.AMBER else Palette.CYAN_DEEP, 0.18f).apply {
            this.text = if (user) "YOU · $stamp" else "J.A.R.V.I.S. · $stamp"
        }
        val body = TextView(this).apply {
            this.text = text
            textSize = 14.5f
            setTextColor(if (user) 0xFFFFE2BC.toInt() else Palette.TEXT)
            setLineSpacing(0f, 1.18f)
            setTextIsSelectable(true)
        }
        column.addView(who)
        column.addView(body, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(3) })
        val bubble = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(14).toFloat()
            setColor(if (user) 0xFF1A1610.toInt() else 0xFF0A1823.toInt())
            setStroke(dp(1), if (user) 0xFF4A3618.toInt() else 0xFF1C4054.toInt())
        }
        column.background = bubble
        column.setPadding(dp(12), dp(9), dp(12), dp(10))
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply {
            gravity = if (user) Gravity.END else Gravity.START
            topMargin = dp(8)
            marginStart = if (user) dp(42) else 0
            marginEnd = if (user) 0 else dp(42)
        }
        logContainer.addView(column, lp)
        logScroll.post { logScroll.fullScroll(View.FOCUS_DOWN) }
    }

    private fun addNotice(text: String) {
        val view = TextView(this).apply {
            this.text = "! $text"
            textSize = 11.5f
            typeface = Typeface.MONOSPACE
            setTextColor(Palette.AMBER)
            setPadding(0, dp(8), 0, 0)
        }
        logContainer.addView(view, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ))
        logScroll.post { logScroll.fullScroll(View.FOCUS_DOWN) }
    }

    private fun setPhase(state: OrbView.State, text: String) {
        orb.state = state
        caption.text = text
        orb.contentDescription = when (state) {
            OrbView.State.IDLE -> "Idle, tap to replay the last answer"
            OrbView.State.LISTENING -> "Listening, tap to stop"
            OrbView.State.THINKING -> "Thinking"
            OrbView.State.SPEAKING -> "Speaking, tap to stop"
        }
        orb.setOnClickListener {
            when (orb.state) {
                OrbView.State.IDLE -> if (lastReply.isNotBlank() && settings.ttsEnabled) replayLast()
                OrbView.State.SPEAKING -> {
                    speaker.stop()
                    setPhase(OrbView.State.IDLE, "ONLINE")
                }
                OrbView.State.LISTENING -> stopListening()
                OrbView.State.THINKING -> { }
            }
        }
    }

    private fun replayLast() {
        val text = lastReply
        if (text.isBlank()) return
        speaker.stop()
        setPhase(OrbView.State.THINKING, "SPEAKING")
        orb.postDelayed({
            if (orb.state == OrbView.State.THINKING && !isFinishing) {
                addBubble("assistant", text, save = false)
                speaker.speak(text)
                if (!speaker.isSpeakingNow()) setPhase(OrbView.State.IDLE, "ONLINE")
            }
        }, 250)
    }

    private fun updatePill() {
        val tts = when {
            !settings.ttsEnabled -> "TTS OFF"
            settings.hasFishKey -> "TTS FISH"
            else -> "TTS DEVICE"
        }
        val brain = if (settings.llmEnabled) "MODEL" else "OFFLINE"
        pill.text = "● $tts · $brain"
    }

    /* ── Commands ────────────────────────────────────────────────────────── */

    private fun sendCommand(text: String) {
        val clean = text.trim()
        if (clean.isEmpty()) return
        if (listening) stopListening()
        speaker.stop()
        input.setText("")
        hideKeyboard()
        addBubble("user", clean, save = true)
        setPhase(OrbView.State.THINKING, "PROCESSING…")
        executor.execute {
            val reply = try {
                engine.chat(clean) { tool ->
                    runOnUiThread { caption.text = "TOOL · " + tool.uppercase(Locale.US) }
                }
            } catch (e: Exception) {
                "Something went wrong, ${settings.assistantTitle}. ${e.message ?: "Please try again."}".trim()
            }
            runOnUiThread {
                if (isFinishing || isDestroyed) return@runOnUiThread
                lastReply = reply
                addBubble("assistant", reply, save = true)
                speaker.speak(reply)
                if (!speaker.isSpeakingNow()) setPhase(OrbView.State.IDLE, "ONLINE")
                updatePill()
            }
        }
    }

    private fun hideKeyboard() {
        val imm = getSystemService(INPUT_METHOD_SERVICE) as? InputMethodManager
        imm?.hideSoftInputFromWindow(input.windowToken, 0)
    }

    /* ── Voice input ─────────────────────────────────────────────────────── */

    private fun toggleListening() {
        if (listening) {
            stopListening()
            return
        }
        if (!SpeechRecognizer.isRecognitionAvailable(this)) {
            Toast.makeText(this, "Speech recognition is not available on this phone", Toast.LENGTH_LONG).show()
            return
        }
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            pendingMicRequest = true
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), REQ_MIC)
            return
        }
        startListening()
    }

    private fun startListening() {
        speaker.stop()
        hideKeyboard()
        if (recognizer == null) recognizer = SpeechRecognizer.createSpeechRecognizer(this)
        recognizer?.setRecognitionListener(object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) { caption.text = "LISTENING…" }
            override fun onBeginningOfSpeech() { }
            override fun onRmsChanged(rmsdB: Float) {
                orb.level = ((rmsdB + 2f) / 12f).coerceIn(0f, 1f)
            }
            override fun onBufferReceived(buffer: ByteArray?) { }
            override fun onEndOfSpeech() { caption.text = "PROCESSING…" }
            override fun onError(error: Int) {
                val wasListening = listening
                listening = false
                orb.level = 0f
                if (orb.state == OrbView.State.LISTENING) setPhase(OrbView.State.IDLE, "ONLINE")
                if (wasListening) {
                    val message = when (error) {
                        SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> "I didn't catch that, ${settings.assistantTitle}."
                        SpeechRecognizer.ERROR_AUDIO -> "I couldn't hear the microphone."
                        SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT -> "Speech recognition needs a network connection."
                        SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> "Microphone permission is needed for voice input."
                        SpeechRecognizer.ERROR_RECOGNIZER_BUSY -> "The speech recognizer is busy. Try again."
                        else -> "Voice input stopped. Try again."
                    }
                    Toast.makeText(this@MainActivity, message, Toast.LENGTH_SHORT).show()
                }
            }
            override fun onResults(results: Bundle?) {
                listening = false
                orb.level = 0f
                val list = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                val text = list?.firstOrNull()?.trim().orEmpty()
                if (text.isNotEmpty()) {
                    sendCommand(text)
                } else {
                    setPhase(OrbView.State.IDLE, "ONLINE")
                }
            }
            override fun onPartialResults(partialResults: Bundle?) { }
            override fun onEvent(eventType: Int, params: Bundle?) { }
        })
        try {
            val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
                putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                putExtra(RecognizerIntent.EXTRA_LANGUAGE, Locale.getDefault().toLanguageTag())
                putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, false)
                putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1)
                putExtra(RecognizerIntent.EXTRA_CALLING_PACKAGE, packageName)
            }
            listening = true
            micButton.setColorFilter(Palette.AMBER)
            setPhase(OrbView.State.LISTENING, "LISTENING…")
            recognizer?.startListening(intent)
        } catch (e: Exception) {
            listening = false
            micButton.setColorFilter(Palette.CYAN)
            setPhase(OrbView.State.IDLE, "ONLINE")
            Toast.makeText(this, "Voice input is not available: ${e.message ?: "unknown error"}", Toast.LENGTH_SHORT).show()
        }
    }

    private fun stopListening() {
        listening = false
        orb.level = 0f
        micButton.setColorFilter(Palette.CYAN)
        try { recognizer?.stopListening() } catch (_: Exception) { }
        try { recognizer?.cancel() } catch (_: Exception) { }
        if (orb.state == OrbView.State.LISTENING) setPhase(OrbView.State.IDLE, "ONLINE")
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_MIC) {
            val granted = grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED
            if (granted && pendingMicRequest) {
                pendingMicRequest = false
                startListening()
            } else {
                pendingMicRequest = false
                if (!granted) Toast.makeText(this, "Microphone permission is needed for voice input", Toast.LENGTH_LONG).show()
            }
        }
    }

    /* ── Speaker callbacks ───────────────────────────────────────────────── */

    override fun onSpeakingChanged(speaking: Boolean) {
        if (speaking) {
            if (!listening) setPhase(OrbView.State.SPEAKING, "SPEAKING")
        } else if (orb.state == OrbView.State.SPEAKING) {
            setPhase(OrbView.State.IDLE, "ONLINE")
        }
    }

    override fun onNotice(message: String) {
        addNotice(message)
    }

    /* ── Lifecycle ───────────────────────────────────────────────────────── */

    override fun onPause() {
        super.onPause()
        if (listening) stopListening()
    }

    override fun onDestroy() {
        super.onDestroy()
        try { recognizer?.destroy() } catch (_: Exception) { }
        recognizer = null
        speaker.listener = null
        speaker.release()
        executor.shutdownNow()
    }

    companion object {
        private const val REQ_MIC = 41
    }
}
