<h1 align="center">J.A.R.V.I.S.</h1>

<p align="center">A desktop and Android assistant that runs your PC and your phone by voice, with an arc-reactor HUD that listens, answers out loud, and gets things done.</p>

<p align="center">
  <a href="https://github.com/nyancat135/jarvis/releases/latest"><img src="https://img.shields.io/github/v/release/nyancat135/jarvis?style=for-the-badge&labelColor=161616&color=1FA9CB" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/runs%20on-Linux%20%7C%20Windows%20%7C%20macOS%20%7C%20Android-1FA9CB?style=for-the-badge&labelColor=161616" alt="Runs on Linux, Windows, macOS and Android">
  <img src="https://img.shields.io/github/license/nyancat135/jarvis?style=for-the-badge&labelColor=161616&color=1FA9CB" alt="MIT License">
</p>

<p align="center">
  <img src="docs/hero.webp" width="880" alt="The J.A.R.V.I.S. desktop HUD: a command log with a short conversation, an animated arc-reactor orb on standby, and a live activity feed">
</p>

Hold **Ctrl + Shift + Space** in any application and say what you want. J.A.R.V.I.S. answers out loud and does it: opens the game, turns the volume down, checks the mail, drafts the reply, or runs the command.

## Hold a key. Say it. It gets done.

J.A.R.V.I.S. lives in your system tray, starts with your session, and listens from any application, even while its window is hidden. Hold the push-to-talk key in your editor, your game or on the desktop, speak, and let go. Or turn on **Wake** and just say "Jarvis".

- **Apps and games.** Opens installed applications and games by name, even when they are not running yet. Finds them in the Start Menu, the registry, common install folders, Steam libraries and Epic Games, focuses the window after launch, and forgives small typos like "blenders" or "fortnites".
- **Gmail.** Connect your own Google account with the normal Google sign-in. JARVIS checks unread mail, reads, searches and summarizes threads, writes replies and sends them after you confirm. Tokens stay on your PC, encrypted on Windows, refresh by themselves, and never reach the HUD. Other mailboxes work over IMAP/SMTP.
- **Google search.** Ask it to search something and it opens the Google results in a new browser tab (or a new tab in the open browser) and says a short line.
- **System.** Volume, brightness, lock screen, screenshots, clipboard, URLs and file search.
- **Shell and memory.** Runs shell commands, asks for confirmation before anything destructive, and keeps facts between sessions ("remember that my favorite editor is VS Code").

A built-in router handles everyday commands with no model and no key. Connect an OpenAI-compatible API or local Ollama when you want open-ended conversation and multi-step tool calls.

## A voice worth listening to

Replies are spoken through Fish Audio's streaming voice while the arc reactor pulses with the live audio. Add a Fish Audio key in **Settings → Voice & Wake**, or set `FISH_API_KEY` in `.env`, and J.A.R.V.I.S. speaks in the configured voice. With no key it falls back to your browser's voice, so it never has to be silent.

Start talking while J.A.R.V.I.S. is speaking and it stops at once to listen.

## On your phone too

The Android edition is a native Kotlin app with the same HUD, the arc-reactor orb, spoken replies and a command log. Tap the microphone and talk, or type a command.

- **Phone controls.** Open apps by name, set the volume, mute, turn the flashlight on or off, read and write the clipboard, and check system status.
- **On the move.** Open links, search the web, draft an email, and keep notes with "remember that ...".
- **Same two brains.** The offline router works with no key, and an OpenAI-compatible model adds open-ended conversation and multi-step tool calls.
- **Same voice.** Fish Audio speaks replies when a key is saved in Settings; without a key the phone's own text-to-speech engine takes over.

## In your browser, with nothing to install

The web edition runs at <https://jarvis-web-henizn.freebuff.site>. It has the same arc-reactor HUD, command log and spoken replies, and it opens as an app in its own window. Open it in Chrome or Edge on a Windows PC, or Chrome on Android, then use the browser menu to install it. Nothing is downloaded or installed on the PC.

- **Chat and voice.** Type a command, or tap the mic and talk. Spoken replies use the browser voice. Voice input works best in Chrome and Edge, needs an https address, and asks for microphone permission the first time.
- **Google search.** Ask "search for ..." or "open youtube" and the results open in a new tab, with a link card in the app.
- **Built-in brain.** Chat, Google search, the time and simple questions work with no key. For open-ended answers, add `OPENAI_API_KEY` in Freebuff under **Sites, then Secrets**. The key stays on the server and never reaches the page.
- **Desktop app only.** Opening apps like Steam, reading PC files, PC controls and Gmail need the desktop app. The web copy says so in one line when you ask.

Run the web copy locally with `node web/dev-server.mjs` and open <http://localhost:3000>.

## It listens on this PC

In the desktop app, speech recognition runs locally with Whisper. Microphone audio stays on your machine; only the text of your command reaches the assistant. Click the orb to talk, hold the push-to-talk key, or turn on the wake word. Pick your microphone in **Settings → Voice & Wake** if the default device does not hear you. If the microphone is blocked or silent, JARVIS says so on screen with the step to fix it. The speech model downloads once and works offline after that.

## One drawer for the whole setup

<table>
  <tr>
    <td align="center" width="50%">
      <a href="docs/settings-voice.webp"><img src="docs/settings-voice.webp" width="410" alt="J.A.R.V.I.S. Settings on the Voice and Wake tab: Fish Audio key configured, voice model s3-pro-free, wake word Jarvis and push-to-talk hotkey Ctrl+Shift+Space"></a>
      <br><sub>Voice &amp; Wake: Fish Audio key, voice model, wake word and push-to-talk key.</sub>
    </td>
    <td align="center" width="50%">
      <a href="docs/settings-email.webp"><img src="docs/settings-email.webp" width="410" alt="J.A.R.V.I.S. Settings on the Email tab: the Gmail preset selected, with IMAP and SMTP server fields"></a>
      <br><sub>Email: Gmail and Outlook presets, or any IMAP/SMTP mailbox.</sub>
    </td>
  </tr>
</table>

- **Assistant.** Pick the built-in router, Ollama or an OpenAI-compatible model, choose how J.A.R.V.I.S. addresses you, and set when it asks for confirmation.
- **Setup check.** One button tests the microphone, microphone permission, the local Whisper model, WebView2, the Fish Audio key and the Gmail connection. It names what is broken and offers a fix button for each problem.
- **System.** Start on login, rescan apps, add folders to search, and add custom app shortcuts.

## Works with

- **Fish Audio** for the streaming voice ([get a key](https://fish.audio/go-api/)).
- **OpenAI-compatible LLMs** such as OpenAI, OpenRouter, Groq, LM Studio or vLLM, and local **Ollama**. Everyday commands need no model at all.
- **Mailboxes**: Gmail with Google sign-in (no app password), or any mailbox with IMAP + SMTP.
- **Google search**: opens `google.com/search` in your default browser.
- **Installed apps and games**: Start Menu and registry entries, Steam libraries, Epic Games, `/Applications` and `.desktop` entries, plus your own shortcuts.

## Connect Gmail (one time, in your browser)

JARVIS uses your own free Google Cloud project, so your mail goes straight between Google and this PC. No password or app password is typed into JARVIS.

1. Open <https://console.cloud.google.com/>, create a project (any name) and select it.
2. Open **APIs & Services → Library**, search for **Gmail API** and click **Enable**.
3. Open **Google Auth Platform → Audience** (or **OAuth consent screen**), choose **External**, and add your own Gmail address under **Test users**.
4. Open **Google Auth Platform → Clients** (or **Credentials**), click **Create client**, choose **Desktop app**, then copy the **Client ID** and **Client secret**.
5. In JARVIS open **Settings → Email**, paste both values and click **Connect Gmail**. Pick your account in the browser tab that opens. If Google says the app is not verified, click **Advanced → Go to (your app name) (unsafe)**. This is normal for a personal project.

JARVIS then shows your Gmail address as connected. To connect again later or on another PC, repeat step 5 with the same Client ID and secret.

## Install

The quickest way is the native app: desktop builds for Linux and Windows, and an APK for Android. The desktop archive comes with `jarvis-desktop` (HUD window, tray icon, push-to-talk key, start on login, local voice) and `jarvis-server` (headless browser mode), and needs no Node.js.

**Linux (x64)**

```bash
curl -LO https://github.com/nyancat135/jarvis/releases/latest/download/jarvis-linux-x64.tar.gz
tar -xzf jarvis-linux-x64.tar.gz
./jarvis-desktop
```

**Windows (x64)**, in PowerShell:

```powershell
Invoke-WebRequest https://github.com/nyancat135/jarvis/releases/latest/download/jarvis-windows-x64.zip -OutFile jarvis-windows-x64.zip
Expand-Archive jarvis-windows-x64.zip -DestinationPath jarvis
.\jarvis\jarvis-desktop.exe
```

On Linux the app needs GTK 3, WebKitGTK 4.1 and an AppIndicator host; on Ubuntu 24.04, run `sudo apt install libgtk-3-0t64 libwebkitgtk-4.1-0 libayatana-appindicator3-1 libxtst6`. On Windows it uses the WebView2 runtime that ships with Windows 11 and current Windows 10.

**Android (8.0 or newer)**

Download [jarvis-android.apk](https://github.com/nyancat135/jarvis/releases/latest/download/jarvis-android.apk) on your phone and open it. Allow installs from this source when Android asks. The APK is signed with the Android debug key, which is fine for sideloading.

Then open **Settings** on the desktop app (the gear icon, then **Voice & Wake**) or tap **SETTINGS** on Android, and paste a Fish Audio key to give it a voice. Everything else works without keys.

<details>
<summary>More ways to run it</summary>

**Browser mode with the same download.** Run `./jarvis-server` (or `.\jarvis\jarvis-server.exe`) and open <http://127.0.0.1:8787>. For local voice input in a browser, also open <http://127.0.0.1:8787/voice-capture.html> in a second tab.

**Electron app (Windows, macOS, Linux).** Needs Node.js 22.13 or newer.

```bash
git clone https://github.com/nyancat135/jarvis.git
cd jarvis
npm run setup
npm start
```

**Rust app from source.** Needs Rust stable, CMake, a C++ compiler and libclang; Linux also needs the build packages listed in [rust/README.md](rust/README.md).

```bash
git clone https://github.com/nyancat135/jarvis.git
cd jarvis/rust
cargo build --release -p jarvis-server -p jarvis-desktop
```

Build options, environment variables and the differences between the editions are in [rust/README.md](rust/README.md).

**Android app from source.** Needs JDK 17 and Android SDK Platform 35 with Build Tools 35.0.0.

```bash
git clone https://github.com/nyancat135/jarvis.git
cd jarvis/android
./gradlew testDebugUnitTest assembleDebug
```

The APK is written to `android/app/build/outputs/apk/debug/app-debug.apk`. Permissions, settings and commands are listed in [android/README.md](android/README.md).

</details>

## License

MIT. See [LICENSE](LICENSE).
