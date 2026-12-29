# J.A.R.V.I.S. for Android

The Android edition of J.A.R.V.I.S.: an arc-reactor HUD that listens, answers out loud, and controls your phone. It is a native Kotlin app with no UI framework dependencies, so the APK is small and needs no runtime beyond Android itself.

## What it does

- **Voice in, voice out.** Tap the orb or the microphone to talk with the phone's speech recognizer. Replies are spoken through Fish Audio when a key is saved in Settings, and through the phone's text-to-speech engine otherwise.
- **Apps.** Open installed apps by name ("open Spotify", "launch Google Maps") and list what is installed.
- **Phone controls.** Media volume ("set volume to 40", "volume up", "mute"), flashlight ("turn on the flashlight"), clipboard ("copy hello to clipboard", "read clipboard"), and system status (battery, storage, model, Android version).
- **Music.** Control the phone's music player with the normal Android media keys: "skip", "next song", "previous song", "pause", "play", "stop the music". Works with Spotify, YouTube Music and other players that show a media notification.
- **Web and mail.** Open links, run web searches, and start a pre-filled email draft in your mail app.
- **Memory.** "Remember that my locker code is 4821" saves a note on the phone; "what do you remember" reads it back.
- **Two brains.** A built-in offline router handles the commands above with no model and no key. Add an OpenAI-compatible API (OpenAI, OpenRouter, Groq, a local Ollama server) in Settings for open-ended conversation and multi-step tool calls.

## Install

Download `jarvis-android.apk` from the [latest release](https://github.com/nyancat135/jarvis/releases/latest/download/jarvis-android.apk), open it on the phone, and allow installs from that source when Android asks. It needs Android 8.0 or newer.

The APK is signed with the Android debug key, which is fine for personal use and sideloading.

## First run

1. Open J.A.R.V.I.S. The orb sits on standby and the status pill shows `TTS DEVICE · OFFLINE`.
2. Tap **SETTINGS** to add a Fish Audio API key for the streaming voice, choose how J.A.R.V.I.S. addresses you, or connect an OpenAI-compatible model.
3. Tap the microphone, allow microphone access, and say "open camera" or "system status".

Keys are stored only on the phone in the app's private storage. They are never shown again after saving and are not synced or backed up.

## Settings

| Setting | Purpose |
| --- | --- |
| Fish Audio API key | Turns on Fish Audio speech. Without a key the phone voice is used. |
| Voice model ID | Fish Audio voice to speak with. Defaults to the J.A.R.V.I.S. voice `41f0953d7a6b4c078445c7e65d620eeb`. |
| TTS model | Fish Audio model header. Defaults to `s3-pro-free`. |
| Speak replies | Turns spoken answers on or off. |
| How J.A.R.V.I.S. addresses you | Used in replies and the system prompt. Defaults to `sir`. |
| Reasoning engine | Built-in router (offline) or an OpenAI-compatible API. |
| Base URL, model, API key | Connection for the OpenAI-compatible API. OpenRouter and local Ollama both work. |

## Offline commands

| Say | Action |
| --- | --- |
| "open Spotify" | Launch an installed app by name |
| "list apps" | List launchable apps |
| "set volume to 40", "volume up", "mute", "unmute" | Media volume |
| "skip", "next song", "previous song" | Next or previous track on the active music player |
| "pause", "play", "stop the music" | Pause, play or stop the active music player |
| "what's playing" | Says the app cannot see the track name, and that skip, pause or play works |
| "turn on the flashlight" | Torch on or off |
| "search for cats", "open youtube.com" | Web search or open a link |
| "draft an email to a@b.com about hello" | Email draft in the mail app |
| "copy hello to clipboard", "read clipboard" | Clipboard |
| "remember that ...", "what do you remember" | Local notes |
| "system status", "what time is it", "what's the date" | Device and clock info |
| "stop talking" | Stop the voice at once |

## Permissions

- **Internet**: calls the model and Fish Audio when configured.
- **Record audio**: voice input through the phone's speech recognizer.
- **Modify audio settings**: volume and mute control.

The app also declares package queries for launcher apps, speech recognizers, text-to-speech engines, and `mailto:` handlers so it can find them on Android 11 and newer.

## Build from source

Needs JDK 17 and Android SDK Platform 35 with Build Tools 35.0.0.

```bash
cd android
./gradlew testDebugUnitTest assembleDebug
```

The APK is written to `app/build/outputs/apk/debug/app-debug.apk`. The GitHub workflow `.github/workflows/android-build.yml` runs the same tests, builds the APK, and attaches it to every `v*` release as `jarvis-android.apk`.

The project layout:

- `app/src/main/java/com/jarvis/assistant/` holds the activity, custom orb view, settings dialog, and the `core/` package (router, device tools, model client, voice, storage).
- `app/src/test/java/com/jarvis/assistant/OfflineRouterTest.kt` covers the offline command router on the JVM.

## Limits

- Speech recognition uses the phone's configured recognizer service. Most phones use Google's service, which needs a network connection for recognition.
- The debug access token lives in local storage and is read only by the app.
- The phone's do-not-disturb settings can still block audio; the app controls media volume only.
- Android does not share the current track name with J.A.R.V.I.S. Music commands send the normal media keys to the player that is active.
