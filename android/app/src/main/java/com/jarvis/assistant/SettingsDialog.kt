package com.jarvis.assistant

import android.app.Activity
import android.app.AlertDialog
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.InputType
import android.view.View
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import com.jarvis.assistant.core.SettingsStore

/** Settings sheet: Fish Audio voice, assistant title, and the reasoning engine. */
object SettingsDialog {
    fun show(activity: Activity, settings: SettingsStore) {
        val density = activity.resources.displayMetrics.density
        fun dp(v: Int) = (v * density + 0.5f).toInt()

        val box = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(6), dp(20), dp(6))
        }

        fun heading(text: String) {
            box.addView(TextView(activity).apply {
                this.text = text
                textSize = 10f
                letterSpacing = 0.18f
                typeface = Typeface.MONOSPACE
                setTextColor(Palette.CYAN_DEEP)
                setPadding(0, dp(14), 0, dp(2))
            })
        }

        fun label(text: String) {
            box.addView(TextView(activity).apply {
                this.text = text
                textSize = 11f
                typeface = Typeface.MONOSPACE
                setTextColor(Palette.MUTED)
                setPadding(0, dp(8), 0, dp(4))
            })
        }

        fun inputBackground(): GradientDrawable = GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            cornerRadius = dp(10).toFloat()
            setColor(0xFF0A141E.toInt())
            setStroke(dp(1), 0xFF23475A.toInt())
        }

        fun field(hint: String, value: String, password: Boolean = false): EditText {
            val edit = EditText(activity).apply {
                this.hint = hint
                setText(value)
                inputType = if (password) {
                    InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
                } else {
                    InputType.TYPE_CLASS_TEXT
                }
                isSingleLine = true
                textSize = 14f
                setTextColor(Palette.TEXT)
                setHintTextColor(Palette.DIM)
                background = inputBackground()
                setPadding(dp(12), dp(10), dp(12), dp(10))
            }
            box.addView(edit, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            return edit
        }

        heading("FISH AUDIO VOICE")
        label("FISH AUDIO API KEY")
        val fishKeyField = field(
            if (settings.hasFishKey) "•••••••• (configured, leave blank to keep)" else "Paste your Fish Audio API key",
            "",
            password = true
        )
        label("VOICE MODEL ID")
        val voiceField = field(SettingsStore.DEFAULT_VOICE_ID, settings.fishVoiceId)
        label("TTS MODEL")
        val modelField = field(SettingsStore.DEFAULT_FISH_MODEL, settings.fishModel)
        val speakSwitch = Switch(activity).apply {
            text = "Speak replies"
            textSize = 14f
            setTextColor(Palette.TEXT)
            isChecked = settings.ttsEnabled
            setPadding(0, dp(10), 0, dp(4))
        }
        box.addView(speakSwitch)

        heading("ASSISTANT")
        label("HOW JARVIS ADDRESSES YOU")
        val titleField = field("sir", settings.assistantTitle)
        label("REASONING ENGINE")
        val radios = RadioGroup(activity)
        val rbOffline = RadioButton(activity).apply {
            id = View.generateViewId()
            text = "Built-in router (no model, no key)"
            textSize = 14f
            setTextColor(Palette.TEXT)
        }
        val rbOpenAi = RadioButton(activity).apply {
            id = View.generateViewId()
            text = "OpenAI-compatible API (OpenAI, OpenRouter, Ollama…)"
            textSize = 14f
            setTextColor(Palette.TEXT)
        }
        radios.addView(rbOffline)
        radios.addView(rbOpenAi)
        if (settings.llmProvider == "openai") radios.check(rbOpenAi.id) else radios.check(rbOffline.id)
        box.addView(radios)
        label("BASE URL")
        val baseField = field("https://api.openai.com/v1 (or local Ollama http://…/v1)", settings.llmBaseUrl)
        label("MODEL")
        val llmModelField = field("gpt-4o-mini", settings.llmModel)
        label("API KEY")
        val llmKeyField = field(
            if (settings.hasLlmKey) "•••••••• (configured)" else "Paste API key (not needed for local Ollama)",
            "",
            password = true
        )
        box.addView(TextView(activity).apply {
            text = "Everything is stored on this phone only. Keys are never shown again after saving."
            textSize = 11f
            setTextColor(Palette.DIM)
            setLineSpacing(0f, 1.15f)
            setPadding(0, dp(12), 0, dp(4))
        })

        val scroll = ScrollView(activity).apply { addView(box) }
        val dialog = AlertDialog.Builder(activity)
            .setTitle("J.A.R.V.I.S. Settings")
            .setView(scroll)
            .setPositiveButton("Save", null)
            .setNegativeButton("Cancel", null)
            .create()
        dialog.show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE)?.setOnClickListener {
            val fishKey = fishKeyField.text.toString().trim()
            if (fishKey.isNotEmpty()) settings.fishApiKey = fishKey
            settings.fishVoiceId = voiceField.text.toString()
            settings.fishModel = modelField.text.toString()
            settings.ttsEnabled = speakSwitch.isChecked
            settings.assistantTitle = titleField.text.toString()
            settings.llmProvider = if (radios.checkedRadioButtonId == rbOpenAi.id) "openai" else "offline"
            settings.llmBaseUrl = baseField.text.toString()
            settings.llmModel = llmModelField.text.toString()
            val llmKey = llmKeyField.text.toString().trim()
            if (llmKey.isNotEmpty()) settings.llmApiKey = llmKey
            Toast.makeText(activity, "Settings saved", Toast.LENGTH_SHORT).show()
            dialog.dismiss()
        }
    }
}
