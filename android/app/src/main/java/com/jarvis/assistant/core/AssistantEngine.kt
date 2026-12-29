package com.jarvis.assistant.core

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

/**
 * Runs one chat turn: an OpenAI-compatible model with tool calling when configured,
 * the built-in offline router otherwise (and as a fallback when the model fails).
 */
class AssistantEngine(
    context: Context,
    val settings: SettingsStore,
    val history: HistoryStore,
) {
    val tools = DeviceTools(context)
    private val llm = LlmClient()

    private val title: String get() = settings.assistantTitle

    fun chat(input: String, onTool: (String) -> Unit = {}): String {
        val clean = input.trim()
        if (clean.isEmpty()) return "Yes, $title?"
        if (settings.llmEnabled) {
            try {
                val reply = runLlm(onTool)
                if (!reply.isNullOrBlank()) return sanitize(reply)
            } catch (e: Exception) {
                val offline = runOffline(clean, onTool)
                if (offline != null) return offline
                return "I couldn't reach the language model, $title. ${e.message ?: "Check the connection and the model settings."}".trim()
            }
        }
        return runOffline(clean, onTool) ?: (
            "I didn't catch a command I can run offline, $title. Connect an OpenAI-compatible model in Settings for open-ended requests, " +
                "or ask me to open an app, set the volume, use the flashlight, remember a fact, or search the web."
            )
    }

    /* ── Built-in offline router ─────────────────────────────────────────── */

    private fun runOffline(clean: String, onTool: (String) -> Unit): String? {
        val command = OfflineRouter.parse(clean) ?: return null
        return when (command) {
            is Command.Greeting -> "${timeOfDayGreeting()}, $title. All systems are online. How may I help?"
            is Command.Thanks -> "Always a pleasure, $title."
            is Command.WhoAreYou ->
                "I'm J.A.R.V.I.S., your Android assistant, $title. I open apps, control the volume and music, use the flashlight, search the web, keep notes, and speak with you."
            is Command.Help ->
                "I can open apps, list your apps, set the volume, mute or unmute, control the music, turn the flashlight on or off, open links, search the web, " +
                    "draft an email, read or write the clipboard, remember facts, and report system status, $title. Ask in plain English."
            is Command.Remember -> {
                onTool("remember")
                val fact = command.fact.trim()
                if (fact.isEmpty()) {
                    "What should I remember, $title?"
                } else if (history.addMemory(fact)) {
                    "Noted, $title. I'll remember that."
                } else {
                    "I already remember that, $title."
                }
            }
            is Command.Recall -> {
                onTool("recall_memory")
                val notes = history.memories()
                if (notes.isEmpty()) {
                    "I don't have any saved notes yet, $title. Say remember, followed by what you want me to keep."
                } else {
                    "I remember ${notes.size} thing${if (notes.size == 1) "" else "s"}, $title. ${notes.joinToString(". ")}."
                }
            }
            is Command.Time -> "It's ${timeText()}, $title."
            is Command.Date -> "Today is ${dateText()}, $title."
            is Command.DateTime -> "It's ${timeText()} on ${dateText()}, $title."
            is Command.SystemStatus -> {
                onTool("get_system_info")
                systemReply()
            }
            is Command.SetVolume -> {
                onTool("set_volume")
                val pct = tools.setVolumePercent(command.percent)
                "Volume set to $pct percent, $title."
            }
            is Command.VolumeStep -> {
                onTool("set_volume")
                tools.volumeStep(command.up)
                if (command.up) "Volume up, $title." else "Volume down, $title."
            }
            is Command.Mute -> {
                onTool("set_mute")
                tools.setMuted(true)
                "Muted, $title."
            }
            is Command.Unmute -> {
                onTool("set_mute")
                tools.setMuted(false)
                "Sound is back on, $title."
            }
            is Command.Flashlight -> {
                onTool("set_flashlight")
                if (tools.setTorch(command.on)) {
                    if (command.on) "Flashlight on, $title." else "Flashlight off, $title."
                } else {
                    "I can't control the flashlight on this device, $title."
                }
            }
            is Command.OpenUrl -> {
                onTool("open_url")
                if (tools.openUrl(command.url)) "Opening the link now, $title." else "I couldn't open that link, $title."
            }
            is Command.WebSearch -> {
                onTool("web_search")
                if (tools.webSearch(command.query)) {
                    "Searching the web for ${command.query}, $title."
                } else {
                    "I couldn't start a web search, $title."
                }
            }
            is Command.DraftEmail -> {
                onTool("draft_email")
                if (tools.draftEmail(command.to, command.subject, null)) {
                    "Opening an email draft, $title."
                } else {
                    "I couldn't find a mail app, $title."
                }
            }
            is Command.CopyClipboard -> {
                onTool("write_clipboard")
                if (tools.copyToClipboard(command.text)) "Copied to the clipboard, $title." else "I couldn't use the clipboard, $title."
            }
            is Command.ReadClipboard -> {
                onTool("read_clipboard")
                val text = tools.readClipboard()
                if (text == null) "The clipboard is empty, $title." else "The clipboard says: $text"
            }
            is Command.StopTalking -> "As you wish, $title."
            is Command.MediaNext -> {
                onTool("media_control")
                tools.mediaNext()
                "Skipping to the next track, $title."
            }
            is Command.MediaPrevious -> {
                onTool("media_control")
                tools.mediaPrevious()
                "Going back a track, $title."
            }
            is Command.MediaPlay -> {
                onTool("media_control")
                tools.mediaPlay()
                "Music playing, $title."
            }
            is Command.MediaPause -> {
                onTool("media_control")
                tools.mediaPause()
                "Music paused, $title."
            }
            is Command.MediaStop -> {
                onTool("media_control")
                tools.mediaStop()
                "Music stopped, $title."
            }
            is Command.MediaStatus -> {
                onTool("media_control")
                "I can't see what is playing on Android, $title. Use skip, pause or play to control it."
            }
            is Command.ListApps -> {
                onTool("list_apps")
                val apps = tools.searchApps(command.query, 20)
                if (apps.isEmpty()) {
                    "I didn't find any matching apps, $title."
                } else {
                    "I found ${apps.size} app${if (apps.size == 1) "" else "s"}, $title: ${apps.joinToString(", ") { it.label }}."
                }
            }
            is Command.OpenApp -> {
                onTool("open_app")
                when (val result = tools.launchApp(command.name)) {
                    is LaunchResult.Opened -> "Opening ${result.label} now, $title."
                    LaunchResult.NotFound -> "I couldn't find an app called ${command.name}, $title."
                    is LaunchResult.Failed -> "I couldn't open ${command.name}, $title. ${result.reason}"
                }
            }
        }
    }

    private fun systemReply(): String {
        val info = tools.deviceInfo()
        val battery = if (info.batteryPercent in 0..100) {
            "Battery is at ${info.batteryPercent} percent${if (info.charging) " and charging" else ""}"
        } else {
            "Battery level is unavailable"
        }
        return "All systems nominal, $title. This is a ${info.model} running Android ${info.android}. $battery, with ${info.freeStorageGb} gigabytes of storage free."
    }

    private fun timeOfDayGreeting(): String {
        val hour = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
        return when {
            hour < 5 -> "Good evening"
            hour < 12 -> "Good morning"
            hour < 18 -> "Good afternoon"
            else -> "Good evening"
        }
    }

    private fun timeText(): String = SimpleDateFormat("h:mm a", Locale.US).format(Date())
    private fun dateText(): String = SimpleDateFormat("MMMM d, yyyy", Locale.US).format(Date())

    /* ── Language model with tools ───────────────────────────────────────── */

    private fun runLlm(onTool: (String) -> Unit): String? {
        val messages = JSONArray()
        messages.put(JSONObject().put("role", "system").put("content", buildSystemPrompt()))
        for (m in history.recentMessages(12)) {
            messages.put(JSONObject().put("role", m.role).put("content", m.content))
        }
        val toolDefs = toolDefinitions()
        var lastSpeech = ""
        for (round in 0 until 6) {
            val message = llm.chat(settings, messages, toolDefs)
            val rawContent = if (message.isNull("content")) "" else message.optString("content", "")
            val content = stripThinking(rawContent).trim()
            if (content.isNotBlank()) lastSpeech = content
            val toolCalls = if (message.isNull("tool_calls")) null else message.optJSONArray("tool_calls")
            if (toolCalls == null || toolCalls.length() == 0) {
                return content.ifBlank { lastSpeech.ifBlank { null } }
            }
            val echo = JSONObject().put("role", "assistant").put("content", rawContent).put("tool_calls", toolCalls)
            messages.put(echo)
            for (i in 0 until toolCalls.length()) {
                val call = toolCalls.optJSONObject(i) ?: continue
                val id = call.optString("id", "call_${round}_$i")
                val fn = call.optJSONObject("function") ?: continue
                val toolName = fn.optString("name", "")
                val toolArgs = parseArgs(fn)
                onTool(toolName)
                val toolResult = executeTool(toolName, toolArgs)
                messages.put(
                    JSONObject().put("role", "tool").put("tool_call_id", id).put("content", toolResult.toString())
                )
            }
        }
        return lastSpeech.ifBlank { null }
    }

    private fun parseArgs(fn: JSONObject): JSONObject {
        return try {
            when (val raw = fn.opt("arguments")) {
                is JSONObject -> raw
                is String -> if (raw.isBlank()) JSONObject() else JSONObject(raw)
                else -> JSONObject()
            }
        } catch (_: Exception) {
            JSONObject()
        }
    }

    private fun buildSystemPrompt(): String {
        val info = tools.deviceInfo()
        val memories = history.memories(12)
        val apps = tools.installedApps().take(12).map { it.label }
        val lines = ArrayList<String>()
        lines.add("You are J.A.R.V.I.S., a razor-sharp, calm, quietly witty assistant running locally on the user's Android phone.")
        lines.add("Address the user as \"$title\" naturally, not in every single sentence.")
        lines.add("Speak in short, crisp, natural sentences made for spoken audio. Keep most replies to one to three sentences unless the user asks for detail.")
        lines.add("Never use markdown, bullet points, numbered lists, headings, code fences, emoji, or raw URLs. Never read an email address or URL aloud; say \"the link\" or use the person's name.")
        lines.add("Be concise, warm, precise, and lightly amusing. Never ramble. Never repeat the user's request back to them.")
        lines.add("You control this phone through tools. Chain tools in one turn whenever a request has several parts. Always use tools for real actions instead of claiming you did something. Never claim an action succeeded before its tool result says it succeeded. Only offer abilities that the tools provide.")
        lines.add("If a tool fails, explain the problem briefly and suggest the most useful next step. Do not invent results.")
        lines.add("Use remember when the user shares a durable preference or fact worth keeping for later sessions.")
        lines.add("You can control the phone's active music player with media_control: play, pause, next, previous, stop.")
        lines.add("Current local time: ${timeText()}, ${dateText()}. Device: ${info.model} running Android ${info.android}, battery ${info.batteryPercent} percent.")
        lines.add(if (memories.isEmpty()) "You have no saved memories yet." else "Things you remember about the user:\n" + memories.joinToString("\n") { "- $it" })
        if (apps.isNotEmpty()) lines.add("Some installed apps on the phone: ${apps.joinToString(", ")}.")
        return lines.joinToString("\n")
    }

    private fun toolDefinitions(): JSONArray {
        val arr = JSONArray()
        fun add(name: String, description: String, parameters: JSONObject) {
            arr.put(
                JSONObject().put("type", "function").put(
                    "function",
                    JSONObject().put("name", name).put("description", description).put("parameters", parameters)
                )
            )
        }
        add("open_app", "Open an installed app on the phone by name. Names are matched fuzzily, for example \"spotify\" opens Spotify.", params(listOf("app"), Triple("app", "string", "Name of the app to open.")))
        add("list_apps", "List installed apps on the phone, optionally filtered by words in the app name.", params(emptyList(), Triple("query", "string", "Optional words to filter app names.")))
        add("remember", "Store a durable user preference, fact, or favorite in local memory for future sessions.", params(listOf("fact"), Triple("fact", "string", "The fact to remember, as a short statement.")))
        add("recall_memory", "Read saved memories and user preferences.", params())
        add("get_system_info", "Get current time, date, device model, Android version, battery level, storage, and memory.", params())
        add("set_volume", "Set the media volume to a percentage from 0 to 100.", params(listOf("percent"), Triple("percent", "integer", "Volume percentage from 0 to 100.")))
        add("set_mute", "Mute or unmute the media volume.", params(listOf("muted"), Triple("muted", "boolean", "True to mute, false to unmute.")))
        add(
            "media_control",
            "Control the active music player on the phone with the normal Android media keys. Works with Spotify, YouTube Music and other players that show a media notification.",
            JSONObject()
                .put("type", "object")
                .put(
                    "properties",
                    JSONObject().put(
                        "action",
                        JSONObject()
                            .put("type", "string")
                            .put("enum", JSONArray().put("next").put("previous").put("play").put("pause").put("stop"))
                            .put("description", "The media action to send.")
                    )
                )
                .put("required", JSONArray().put("action"))
        )
        add("set_flashlight", "Turn the phone flashlight on or off.", params(listOf("on"), Triple("on", "boolean", "True to turn the flashlight on, false to turn it off.")))
        add("open_url", "Open a web link in the phone browser.", params(listOf("url"), Triple("url", "string", "The link to open.")))
        add("web_search", "Search the web for a query.", params(listOf("query"), Triple("query", "string", "Search words.")))
        add("draft_email", "Open the mail app with a pre-filled email draft. Leave the recipient blank for a blank draft.", params(emptyList(), Triple("to", "string", "Recipient email address."), Triple("subject", "string", "Subject line."), Triple("body", "string", "Optional body text.")))
        add("read_clipboard", "Read the current text on the clipboard.", params())
        add("write_clipboard", "Copy a text string to the clipboard.", params(listOf("text"), Triple("text", "string", "Text to copy.")))
        return arr
    }

    private fun params(required: List<String> = emptyList(), vararg props: Triple<String, String, String>): JSONObject {
        val properties = JSONObject()
        for ((name, type, desc) in props) {
            properties.put(name, JSONObject().put("type", type).put("description", desc))
        }
        val schema = JSONObject().put("type", "object").put("properties", properties)
        if (required.isNotEmpty()) schema.put("required", JSONArray(required))
        return schema
    }

    private fun executeTool(name: String, args: JSONObject): JSONObject = when (name) {
        "open_app" -> {
            val app = args.optString("app", args.optString("name", "")).trim()
            if (app.isEmpty()) {
                result(false, "Which app should I open, $title?")
            } else {
                when (val r = tools.launchApp(app)) {
                    is LaunchResult.Opened -> result(true, "Opening ${r.label} now, $title.", JSONObject().put("app", r.label))
                    LaunchResult.NotFound -> result(false, "I couldn't find an app called $app, $title.")
                    is LaunchResult.Failed -> result(false, "I couldn't open $app, $title. ${r.reason}")
                }
            }
        }
        "list_apps" -> {
            val query = args.optString("query", "").trim()
            val apps = tools.searchApps(query, 40)
            val names = apps.map { it.label }
            val speech = if (names.isEmpty()) {
                if (query.isEmpty()) "No apps were found on this phone." else "No apps matched $query."
            } else {
                "Found ${names.size} apps: ${names.joinToString(", ")}"
            }
            result(true, speech, JSONObject().put("apps", JSONArray(names)))
        }
        "remember" -> {
            val fact = args.optString("fact", "").trim()
            if (fact.isEmpty()) {
                result(false, "What should I remember, $title?")
            } else if (history.addMemory(fact)) {
                result(true, "Noted, $title. I'll remember that.", JSONObject().put("saved", fact))
            } else {
                result(true, "That fact is already saved.", JSONObject().put("saved", fact))
            }
        }
        "recall_memory" -> {
            val notes = history.memories()
            val speech = if (notes.isEmpty()) "No saved memories yet." else "Saved memories: " + notes.joinToString("; ")
            result(true, speech, JSONObject().put("memories", JSONArray(notes)))
        }
        "get_system_info" -> {
            val info = tools.deviceInfo()
            result(true, systemReply(), JSONObject().apply {
                put("time", timeText())
                put("date", dateText())
                put("device", info.model)
                put("android", info.android)
                put("batteryPercent", info.batteryPercent)
                put("charging", info.charging)
                put("freeStorageGb", info.freeStorageGb)
                put("totalRamGb", info.totalRamGb)
            })
        }
        "set_volume" -> {
            val pct = args.optInt("percent", -1)
            if (pct < 0) {
                result(false, "Give me a volume percentage from 0 to 100, $title.")
            } else {
                val applied = tools.setVolumePercent(pct)
                result(true, "Volume set to $applied percent, $title.")
            }
        }
        "set_mute" -> {
            val muted = args.optBoolean("muted", true)
            tools.setMuted(muted)
            result(true, if (muted) "Muted, $title." else "Sound is back on, $title.")
        }
        "media_control" -> {
            val action = args.optString("action", "").trim().lowercase(Locale.US)
            when (action) {
                "next", "skip" -> {
                    tools.mediaNext()
                    result(true, "Skipping to the next track, $title.", JSONObject().put("action", "next"))
                }
                "previous", "prev" -> {
                    tools.mediaPrevious()
                    result(true, "Going back a track, $title.", JSONObject().put("action", "previous"))
                }
                "play" -> {
                    tools.mediaPlay()
                    result(true, "Music playing, $title.", JSONObject().put("action", "play"))
                }
                "pause" -> {
                    tools.mediaPause()
                    result(true, "Music paused, $title.", JSONObject().put("action", "pause"))
                }
                "stop" -> {
                    tools.mediaStop()
                    result(true, "Music stopped, $title.", JSONObject().put("action", "stop"))
                }
                "toggle" -> {
                    tools.mediaPlayPause()
                    result(true, "Toggled playback, $title.", JSONObject().put("action", "toggle"))
                }
                else -> result(false, "Give me a media action: next, previous, play, pause or stop, $title.")
            }
        }
        "set_flashlight" -> {
            val on = args.optBoolean("on", false)
            if (tools.setTorch(on)) {
                result(true, if (on) "Flashlight on, $title." else "Flashlight off, $title.")
            } else {
                result(false, "I can't control the flashlight on this device, $title.")
            }
        }
        "open_url" -> {
            val url = args.optString("url", "").trim()
            if (url.isEmpty()) result(false, "Which link should I open, $title?")
            else if (tools.openUrl(url)) result(true, "Opening the link now, $title.")
            else result(false, "I couldn't open that link, $title.")
        }
        "web_search" -> {
            val query = args.optString("query", "").trim()
            if (query.isEmpty()) result(false, "What should I search for, $title?")
            else if (tools.webSearch(query)) result(true, "Searching the web for $query, $title.")
            else result(false, "I couldn't start a web search, $title.")
        }
        "draft_email" -> {
            val to = args.optString("to", "").trim().ifEmpty { null }
            val subject = args.optString("subject", "").trim().ifEmpty { null }
            val body = args.optString("body", "").trim().ifEmpty { null }
            if (tools.draftEmail(to, subject, body)) result(true, "Opening an email draft, $title.")
            else result(false, "I couldn't find a mail app, $title.")
        }
        "read_clipboard" -> {
            val text = tools.readClipboard()
            if (text == null) result(true, "The clipboard is empty, $title.")
            else result(true, "The clipboard says: $text", JSONObject().put("text", text))
        }
        "write_clipboard" -> {
            val text = args.optString("text", "")
            if (text.isEmpty()) result(false, "What should I copy, $title?")
            else if (tools.copyToClipboard(text)) result(true, "Copied to the clipboard, $title.")
            else result(false, "I couldn't use the clipboard, $title.")
        }
        else -> result(false, "Unknown tool: $name")
    }

    private fun result(ok: Boolean, speech: String, data: JSONObject? = null): JSONObject =
        JSONObject().apply {
            put("ok", ok)
            put("speech", speech)
            if (data != null) put("data", data)
        }

    private fun stripThinking(text: String): String =
        text.replace(Regex("(?s)<think>.*?</think>"), "").trim()

    private fun sanitize(text: String): String =
        text.replace(Regex("[ \\t]+"), " ").trim()
}
