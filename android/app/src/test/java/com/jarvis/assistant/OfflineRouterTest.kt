package com.jarvis.assistant

import com.jarvis.assistant.core.Command
import com.jarvis.assistant.core.OfflineRouter
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class OfflineRouterTest {

    @Test
    fun opensAppsByName() {
        assertEquals(Command.OpenApp("spotify"), OfflineRouter.parse("open spotify"))
        assertEquals(Command.OpenApp("Google Maps"), OfflineRouter.parse("launch Google Maps"))
        assertEquals(Command.OpenApp("WhatsApp"), OfflineRouter.parse("Jarvis, open WhatsApp please."))
        assertEquals(Command.OpenApp("Spotify"), OfflineRouter.parse("open the app Spotify"))
    }

    @Test
    fun opensUrlsBeforeAppRule() {
        assertEquals(Command.OpenUrl("https://youtube.com/watch?v=abc"), OfflineRouter.parse("open https://youtube.com/watch?v=abc"))
        assertEquals(Command.OpenUrl("www.example.com/page"), OfflineRouter.parse("go to www.example.com/page"))
    }

    @Test
    fun remembersAndRecalls() {
        assertEquals(Command.Remember("my wifi password is blue42"), OfflineRouter.parse("remember that my wifi password is blue42"))
        assertEquals(Command.Remember("I like tea"), OfflineRouter.parse("remember I like tea"))
        assertEquals(Command.Recall, OfflineRouter.parse("what do you remember"))
        assertEquals(Command.Recall, OfflineRouter.parse("show my memories"))
    }

    @Test
    fun controlsVolume() {
        assertEquals(Command.SetVolume(40), OfflineRouter.parse("set volume to 40"))
        assertEquals(Command.SetVolume(40), OfflineRouter.parse("set the volume to 40%"))
        assertEquals(Command.SetVolume(40), OfflineRouter.parse("volume 40"))
        assertEquals(Command.SetVolume(100), OfflineRouter.parse("set volume to 999"))
        assertEquals(Command.VolumeStep(true), OfflineRouter.parse("turn the volume up"))
        assertEquals(Command.VolumeStep(false), OfflineRouter.parse("volume down"))
        assertEquals(Command.Mute, OfflineRouter.parse("mute"))
        assertEquals(Command.Unmute, OfflineRouter.parse("unmute please"))
    }

    @Test
    fun controlsFlashlight() {
        assertEquals(Command.Flashlight(true), OfflineRouter.parse("turn on the flashlight"))
        assertEquals(Command.Flashlight(false), OfflineRouter.parse("turn off the torch"))
        assertEquals(Command.Flashlight(true), OfflineRouter.parse("flashlight on"))
    }

    @Test
    fun searchesTheWeb() {
        assertEquals(Command.WebSearch("cats"), OfflineRouter.parse("search for cats"))
        assertEquals(Command.WebSearch("best pizza near me"), OfflineRouter.parse("google best pizza near me"))
        assertEquals(Command.WebSearch("kotlin coroutines"), OfflineRouter.parse("look up kotlin coroutines"))
    }

    @Test
    fun draftsEmail() {
        assertEquals(Command.DraftEmail("a@b.com", null), OfflineRouter.parse("draft an email to a@b.com"))
        assertEquals(Command.DraftEmail("a@b.com", "hi"), OfflineRouter.parse("draft an email to a@b.com about hi"))
        assertEquals(Command.DraftEmail(null, null), OfflineRouter.parse("compose an email"))
    }

    @Test
    fun handlesClipboard() {
        assertEquals(Command.CopyClipboard("hello"), OfflineRouter.parse("copy hello to clipboard"))
        assertEquals(Command.CopyClipboard("my secret"), OfflineRouter.parse("copy: my secret"))
        assertEquals(Command.ReadClipboard, OfflineRouter.parse("read clipboard"))
        assertEquals(Command.ReadClipboard, OfflineRouter.parse("what's on my clipboard"))
    }

    @Test
    fun listsApps() {
        assertEquals(Command.ListApps(""), OfflineRouter.parse("list apps"))
        assertEquals(Command.ListApps(""), OfflineRouter.parse("what apps do I have"))
    }

    @Test
    fun reportsTimeDateAndStatus() {
        assertEquals(Command.Time, OfflineRouter.parse("what time is it"))
        assertEquals(Command.Date, OfflineRouter.parse("what's the date"))
        assertEquals(Command.DateTime, OfflineRouter.parse("what's the date and time"))
        assertEquals(Command.SystemStatus, OfflineRouter.parse("system status"))
        assertEquals(Command.SystemStatus, OfflineRouter.parse("battery"))
    }

    @Test
    fun controlsMusic() {
        assertEquals(Command.MediaNext, OfflineRouter.parse("skip"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("skip song"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("skip track"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("skip this song"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("skip this track"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("next song"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("next track"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("next"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("play next"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("play next song"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("play next track"))
        assertEquals(Command.MediaNext, OfflineRouter.parse("Jarvis, skip this song please."))

        assertEquals(Command.MediaPrevious, OfflineRouter.parse("previous"))
        assertEquals(Command.MediaPrevious, OfflineRouter.parse("previous song"))
        assertEquals(Command.MediaPrevious, OfflineRouter.parse("previous track"))
        assertEquals(Command.MediaPrevious, OfflineRouter.parse("prev"))
        assertEquals(Command.MediaPrevious, OfflineRouter.parse("prev song"))
        assertEquals(Command.MediaPrevious, OfflineRouter.parse("prev track"))
        assertEquals(Command.MediaPrevious, OfflineRouter.parse("go back a song"))
        assertEquals(Command.MediaPrevious, OfflineRouter.parse("go back a track"))
        assertEquals(Command.MediaPrevious, OfflineRouter.parse("last song"))

        assertEquals(Command.MediaPause, OfflineRouter.parse("pause"))
        assertEquals(Command.MediaPause, OfflineRouter.parse("pause music"))
        assertEquals(Command.MediaPause, OfflineRouter.parse("pause the music"))
        assertEquals(Command.MediaPause, OfflineRouter.parse("pause song"))
        assertEquals(Command.MediaPause, OfflineRouter.parse("pause the song"))
        assertEquals(Command.MediaPause, OfflineRouter.parse("pause playback"))

        assertEquals(Command.MediaPlay, OfflineRouter.parse("play"))
        assertEquals(Command.MediaPlay, OfflineRouter.parse("play music"))
        assertEquals(Command.MediaPlay, OfflineRouter.parse("play the music"))
        assertEquals(Command.MediaPlay, OfflineRouter.parse("resume"))
        assertEquals(Command.MediaPlay, OfflineRouter.parse("resume music"))
        assertEquals(Command.MediaPlay, OfflineRouter.parse("resume the music"))
        assertEquals(Command.MediaPlay, OfflineRouter.parse("resume playback"))
        assertEquals(Command.MediaPlay, OfflineRouter.parse("continue music"))
        assertEquals(Command.MediaPlay, OfflineRouter.parse("unpause please"))

        assertEquals(Command.MediaStop, OfflineRouter.parse("stop"))
        assertEquals(Command.MediaStop, OfflineRouter.parse("stop music"))
        assertEquals(Command.MediaStop, OfflineRouter.parse("stop the music"))
        assertEquals(Command.MediaStop, OfflineRouter.parse("stop the song"))
        assertEquals(Command.MediaStop, OfflineRouter.parse("stop playback"))
        assertEquals(Command.MediaStop, OfflineRouter.parse("music off"))
        assertEquals(Command.MediaStop, OfflineRouter.parse("turn off music"))
        assertEquals(Command.MediaStop, OfflineRouter.parse("turn off the music"))

        assertEquals(Command.MediaStatus, OfflineRouter.parse("what's playing"))
        assertEquals(Command.MediaStatus, OfflineRouter.parse("what is playing"))
        assertEquals(Command.MediaStatus, OfflineRouter.parse("what song is this"))
        assertEquals(Command.MediaStatus, OfflineRouter.parse("what's this song"))
        assertEquals(Command.MediaStatus, OfflineRouter.parse("what music is playing"))
        assertEquals(Command.MediaStatus, OfflineRouter.parse("now playing"))
        assertEquals(Command.MediaStatus, OfflineRouter.parse("current song"))
        assertEquals(Command.MediaStatus, OfflineRouter.parse("current track"))
    }

    @Test
    fun mediaPhrasesDoNotBreakOtherCommands() {
        assertEquals(Command.StopTalking, OfflineRouter.parse("stop talking"))
        assertEquals(Command.OpenApp("spotify"), OfflineRouter.parse("open spotify"))
        assertEquals(Command.SetVolume(40), OfflineRouter.parse("set volume to 40"))
        assertEquals(Command.Mute, OfflineRouter.parse("mute"))
        assertNull(OfflineRouter.parse("play something on youtube"))
        assertNull(OfflineRouter.parse("play a game of chess with me"))
    }

    @Test
    fun smallTalk() {
        assertEquals(Command.Greeting, OfflineRouter.parse("hello"))
        assertEquals(Command.Greeting, OfflineRouter.parse("hey Jarvis"))
        assertEquals(Command.Greeting, OfflineRouter.parse("Jarvis"))
        assertEquals(Command.Thanks, OfflineRouter.parse("thank you"))
        assertEquals(Command.WhoAreYou, OfflineRouter.parse("who are you"))
        assertEquals(Command.Help, OfflineRouter.parse("what can you do?"))
        assertEquals(Command.StopTalking, OfflineRouter.parse("stop talking"))
    }

    @Test
    fun unknownInputFallsThroughToTheModel() {
        assertNull(OfflineRouter.parse("write me a haiku about rust"))
        assertNull(OfflineRouter.parse(""))
        assertNull(OfflineRouter.parse("   "))
        assertTrue(OfflineRouter.parse("search for cats") is Command.WebSearch)
    }
}
