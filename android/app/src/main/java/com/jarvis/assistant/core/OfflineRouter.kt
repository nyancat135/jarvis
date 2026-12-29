package com.jarvis.assistant.core

import java.util.Locale

/** Commands the built-in offline router understands. */
sealed class Command {
    data class OpenApp(val name: String) : Command()
    data class ListApps(val query: String) : Command()
    data class Remember(val fact: String) : Command()
    object Recall : Command()
    object Time : Command()
    object Date : Command()
    object DateTime : Command()
    object SystemStatus : Command()
    data class SetVolume(val percent: Int) : Command()
    data class VolumeStep(val up: Boolean) : Command()
    object Mute : Command()
    object Unmute : Command()
    data class Flashlight(val on: Boolean) : Command()
    data class OpenUrl(val url: String) : Command()
    data class WebSearch(val query: String) : Command()
    data class DraftEmail(val to: String?, val subject: String?) : Command()
    data class CopyClipboard(val text: String) : Command()
    object ReadClipboard : Command()
    object StopTalking : Command()
    object MediaNext : Command()
    object MediaPrevious : Command()
    object MediaPlay : Command()
    object MediaPause : Command()
    object MediaStop : Command()
    object MediaStatus : Command()
    object Help : Command()
    object Greeting : Command()
    object Thanks : Command()
    object WhoAreYou : Command()
}

/**
 * Turns plain English into a command without any model or network call.
 * Pure Kotlin, so the rules are covered by JVM unit tests.
 */
object OfflineRouter {
    private val openUrlRegex = Regex(
        "^(?:open|go to|visit|browse(?: to)?|pull up)\\s+((?:https?://|www\\.)[^\\s]+|(?:[a-z0-9-]+\\.)+(?:com|org|net|io|dev|ai|co|app|edu|gov|me|tv|gg|uk|de|fr|ca|au)(?:/[^\\s]*)?)$",
        RegexOption.IGNORE_CASE,
    )
    private val rememberRegex = Regex("^remember(?:\\s+that)?\\s+(.+)$", RegexOption.IGNORE_CASE)
    private val recallRegex = Regex(
        "^(?:what do you remember|show (?:me )?(?:your |my )?memories|list (?:your |my )?memories|recall (?:your )?memories|what have you remembered)$",
        RegexOption.IGNORE_CASE,
    )
    private val emailRegex = Regex(
        "^(?:draft|write|compose|send)\\s+(?:an?\\s+)?email\\s+to\\s+([^\\s]+?)(?:\\s+about\\s+(.+))?$",
        RegexOption.IGNORE_CASE,
    )
    private val emailBlankRegex = Regex("^(?:draft|write|compose)\\s+(?:an?\\s+)?email$", RegexOption.IGNORE_CASE)
    private val dateTimeRegex = Regex("^(?:what(?:'s| is) (?:the )?)?(?:date and time|time and date)$", RegexOption.IGNORE_CASE)
    private val timeRegex = Regex("^(?:what(?:'s| is) (?:the )?time|what time is it|tell me the time|current time)$", RegexOption.IGNORE_CASE)
    private val dateRegex = Regex("^(?:what(?:'s| is) (?:the |today's )?date|what day is it|today's date|what(?:'s| is) today's date)$", RegexOption.IGNORE_CASE)
    private val statusRegex = Regex(
        "^(?:system (?:status|info|report)|status report|diagnostics?|how(?:'s| is) (?:the )?(?:phone|device|system) (?:doing|running)|battery(?: status)?)$",
        RegexOption.IGNORE_CASE,
    )
    private val volumeSetRegex = Regex(
        "^(?:set|change|put|turn)?\\s*(?:the\\s+)?(?:media |music |phone )?volume(?:\\s+to)?\\s+(\\d{1,3})\\s*%?$",
        RegexOption.IGNORE_CASE,
    )
    private val volumeSetShortRegex = Regex("^volume\\s+(\\d{1,3})\\s*%?$", RegexOption.IGNORE_CASE)
    private val volumeStepRegex = Regex("^(?:turn\\s+)?(?:the\\s+)?volume\\s+(up|down)$", RegexOption.IGNORE_CASE)
    private val louderRegex = Regex("^(?:louder|turn it up|volume up|(?:raise|increase)\\s+(?:the\\s+)?volume)$", RegexOption.IGNORE_CASE)
    private val quieterRegex = Regex("^(?:quieter|turn it down|volume down|(?:lower|decrease)\\s+(?:the\\s+)?volume)$", RegexOption.IGNORE_CASE)
    private val muteRegex = Regex("^mute(?:\\s+(?:the\\s+)?(?:volume|sound|audio))?$", RegexOption.IGNORE_CASE)
    private val unmuteRegex = Regex("^unmute(?:\\s+(?:the\\s+)?(?:volume|sound|audio))?$", RegexOption.IGNORE_CASE)
    private val flashlightRegex = Regex("^(?:turn|switch)\\s+(on|off)\\s+(?:the\\s+)?(?:flashlight|torch)$", RegexOption.IGNORE_CASE)
    private val flashlightShortRegex = Regex("^(?:flashlight|torch)\\s+(on|off)$", RegexOption.IGNORE_CASE)
    private val copyRegex = Regex("^(?:copy|put|write)\\s+(.+?)\\s+(?:to|into|onto|on)\\s+(?:my\\s+|the\\s+)?clipboard$", RegexOption.IGNORE_CASE)
    private val copyColonRegex = Regex("^(?:copy|set clipboard to)\\s*:\\s*(.+)$", RegexOption.IGNORE_CASE)
    private val copyAltRegex = Regex("^set\\s+(?:my\\s+|the\\s+)?clipboard\\s+to\\s+(.+)$", RegexOption.IGNORE_CASE)
    private val readClipboardRegex = Regex("^(?:read|show|what(?:'s| is) on)\\s+(?:my\\s+|the\\s+)?clipboard$", RegexOption.IGNORE_CASE)
    private val webSearchRegex = Regex("^(?:search(?: the web)?(?: for)?|google|look up)\\s+(.+)$", RegexOption.IGNORE_CASE)
    private val listAppsRegex = Regex(
        "^(?:(?:list|show)(?:\\s+me)?|what(?:'s| is| are)?|which)?\\s*(?:all\\s+)?(?:my\\s+|the\\s+|installed\\s+)?(?:apps?|applications?|programs?)(?:\\s+(?:are|do i have|have i got|installed|on (?:my|this) (?:phone|device)))*$",
        RegexOption.IGNORE_CASE,
    )
    private val openAppRegex = Regex("^(?:open|launch|start|fire up|bring up|run)\\s+(.+)$", RegexOption.IGNORE_CASE)
    private val greetingRegex = Regex(
        "^(?:(?:hello|hi|hey|yo)(?:\\s+jarvis)?|good (?:morning|afternoon|evening)(?:\\s+jarvis)?|greetings|jarvis)$",
        RegexOption.IGNORE_CASE,
    )
    private val thanksRegex = Regex("^(?:thanks|thank you|thank you jarvis|cheers|appreciate it|nice work|well done)$", RegexOption.IGNORE_CASE)
    private val whoRegex = Regex("^(?:who are you|what are you|introduce yourself)$", RegexOption.IGNORE_CASE)
    private val helpRegex = Regex("^(?:what can you do|help|what are your capabilities|commands|show commands)$", RegexOption.IGNORE_CASE)
    private val stopRegex = Regex("^(?:stop talking|be quiet|silence|shut up)$", RegexOption.IGNORE_CASE)
    private val mediaNextRegex = Regex(
        "^(?:skip(?:\\s+(?:this\\s+)?(?:song|track))?|next(?:\\s+(?:song|track))?|play\\s+next(?:\\s+(?:song|track))?)$",
        RegexOption.IGNORE_CASE,
    )
    private val mediaPreviousRegex = Regex(
        "^(?:(?:previous|prev)(?:\\s+(?:song|track))?|go\\s+back\\s+(?:a\\s+)?(?:song|track)|last\\s+song)$",
        RegexOption.IGNORE_CASE,
    )
    private val mediaPlayRegex = Regex(
        "^(?:play(?:\\s+(?:the\\s+)?music)?|resume(?:\\s+(?:the\\s+)?(?:music|playback))?|continue\\s+music|unpause)$",
        RegexOption.IGNORE_CASE,
    )
    private val mediaPauseRegex = Regex(
        "^pause(?:\\s+(?:the\\s+)?(?:music|song|playback))?$",
        RegexOption.IGNORE_CASE,
    )
    private val mediaStopRegex = Regex(
        "^(?:stop(?:\\s+(?:the\\s+)?(?:music|song|playback))?|music\\s+off|turn\\s+off\\s+(?:the\\s+)?music)$",
        RegexOption.IGNORE_CASE,
    )
    private val mediaStatusRegex = Regex(
        "^(?:what(?:'s|\\s+is)\\s+playing|what\\s+song\\s+is\\s+this|what(?:'s|\\s+is)\\s+this\\s+song|what\\s+music\\s+is\\s+playing|now\\s+playing|current\\s+(?:song|track))$",
        RegexOption.IGNORE_CASE,
    )
    private val prefixRegex = Regex("^(?:please|hey jarvis|jarvis)[,\\s]+", RegexOption.IGNORE_CASE)
    private val trailingPolitenessRegex = Regex("\\s+(?:for me|now)$", RegexOption.IGNORE_CASE)
    private val trailingPleaseRegex = Regex("(?:,\\s*|\\s+)please$", RegexOption.IGNORE_CASE)
    private val appArticleRegex = Regex("^(?:the\\s+)?(?:app|application|program)\\s+(?:called\\s+|named\\s+)?", RegexOption.IGNORE_CASE)

    fun parse(input: String): Command? {
        val raw = input.trim()
        if (raw.isEmpty()) return null
        var text = raw.replace('’', '\'')
            .replace(Regex("[.!?]+$"), "")
            .replace(Regex("\\s+"), " ")
            .trim()
        text = text.replace(prefixRegex, "").trim()
        if (text.isEmpty()) {
            return if (greetingRegex.matches(raw.replace('’', '\'').lowercase(Locale.US).trim())) Command.Greeting else null
        }
        text = text.replace(trailingPleaseRegex, "").trim()
        if (text.isEmpty()) return null
        val lower = text.lowercase(Locale.US)

        if (greetingRegex.matches(lower)) return Command.Greeting
        if (thanksRegex.matches(lower)) return Command.Thanks
        if (whoRegex.matches(lower)) return Command.WhoAreYou
        if (helpRegex.matches(lower)) return Command.Help
        if (stopRegex.matches(lower)) return Command.StopTalking

        if (mediaNextRegex.matches(lower)) return Command.MediaNext
        if (mediaPreviousRegex.matches(lower)) return Command.MediaPrevious
        if (mediaPauseRegex.matches(lower)) return Command.MediaPause
        if (mediaPlayRegex.matches(lower)) return Command.MediaPlay
        if (mediaStopRegex.matches(lower)) return Command.MediaStop
        if (mediaStatusRegex.matches(lower)) return Command.MediaStatus

        openUrlRegex.matchEntire(text)?.let { return Command.OpenUrl(it.groupValues[1]) }

        if (dateTimeRegex.matches(lower)) return Command.DateTime
        if (timeRegex.matches(lower)) return Command.Time
        if (dateRegex.matches(lower)) return Command.Date
        if (statusRegex.matches(lower)) return Command.SystemStatus

        emailRegex.matchEntire(text)?.let { match ->
            val to = match.groupValues[1].trim().trimEnd(',').ifEmpty { null }
            val subject = match.groupValues[2].trim().ifEmpty { null }
            return Command.DraftEmail(to, subject)
        }
        if (emailBlankRegex.matches(lower)) return Command.DraftEmail(null, null)

        if (recallRegex.matches(lower)) return Command.Recall
        rememberRegex.matchEntire(text)?.let { return Command.Remember(it.groupValues[1].trim()) }

        flashlightRegex.matchEntire(lower)?.let { return Command.Flashlight(it.groupValues[1].equals("on", true)) }
        flashlightShortRegex.matchEntire(lower)?.let { return Command.Flashlight(it.groupValues[1].equals("on", true)) }

        if (muteRegex.matches(lower)) return Command.Mute
        if (unmuteRegex.matches(lower)) return Command.Unmute
        volumeStepRegex.matchEntire(lower)?.let { return Command.VolumeStep(it.groupValues[1] == "up") }
        if (louderRegex.matches(lower)) return Command.VolumeStep(true)
        if (quieterRegex.matches(lower)) return Command.VolumeStep(false)
        volumeSetRegex.matchEntire(lower)?.let { return Command.SetVolume(it.groupValues[1].toInt().coerceIn(0, 100)) }
        volumeSetShortRegex.matchEntire(lower)?.let { return Command.SetVolume(it.groupValues[1].toInt().coerceIn(0, 100)) }

        if (readClipboardRegex.matches(lower)) return Command.ReadClipboard
        copyRegex.matchEntire(text)?.let { return Command.CopyClipboard(it.groupValues[1].trim()) }
        copyColonRegex.matchEntire(text)?.let { return Command.CopyClipboard(it.groupValues[1].trim()) }
        copyAltRegex.matchEntire(text)?.let { return Command.CopyClipboard(it.groupValues[1].trim()) }

        webSearchRegex.matchEntire(text)?.let { return Command.WebSearch(it.groupValues[1].trim()) }

        if (listAppsRegex.matches(lower)) return Command.ListApps("")

        openAppRegex.matchEntire(text)?.let { match ->
            var name = match.groupValues[1].trim()
            name = name.replace(trailingPolitenessRegex, "").trim()
            name = name.replace(appArticleRegex, "").trim()
            name = name.trim('"', '\'', '“', '”')
            if (name.isNotEmpty()) return Command.OpenApp(name)
        }
        return null
    }
}
