# J.A.R.V.I.S. — Rust edition (Linux + Windows)

This folder is a self-contained Rust rewrite of the J.A.R.V.I.S. backend and
desktop shell. It serves the same React HUD (embedded at compile time), the same
REST and WebSocket API, and the same local tools as the Node/Electron edition, so
the HUD works unchanged. It builds two native binaries for **Linux** and
**Windows** and needs no Node.js at build or run time.

| Binary | What it is |
|---|---|
| `jarvis-server` | Headless backend: HTTP API, `/ws` event feed, `/voice` microphone socket, Fish Audio TTS streaming, tools, email, SQLite. It also serves the HUD so browser mode works (`http://127.0.0.1:8787`). |
| `jarvis-desktop` | Native desktop app: tray icon and menu, HUD in a system webview, global hold-to-talk key, start on login, and a hidden microphone window for local voice input. It starts the backend in the same process on a free local port. |

## Features (same behaviour as the Electron edition)

- **HUD** — embedded build of `frontend/` (React): command log, activity feed, settings, app index, memory, confirmations.
- **Voice input, fully local** — Whisper (`ggml-tiny.en.bin`, about 78 MB) runs with `whisper-rs` on the CPU. The model downloads once into `<data dir>/models` and works offline after that. Push-to-talk, tap-to-talk (orb or mic button), wake word ("Jarvis" + variants, 10 s follow-up), VAD end-of-speech, barge-in, and pause-while-speaking all match the Node backend. Audio is captured by the hidden webview page (`/voice-capture.html`, mono PCM) and never leaves the PC. Both webviews run with autoplay and background throttling disabled so the capture stream never starts suspended. A microphone picker in Settings stores `micDeviceId`; the capture page uses an AudioWorklet with a ScriptProcessor fallback, notices a blocked or lost microphone, and reports clear messages (`mic_denied`, `mic_not_found`, `mic_disconnected`, `mic_silent`).
- **Desktop shell** — tray icon (Show HUD, push-to-talk info, Start on login, Quit), closing the window hides it to the tray, `--hidden` flag starts in the tray, start on login is on by default (Windows `HKCU\...\Run`, Linux `~/.config/autostart/jarvis.desktop`), and the HUD talks to the shell through the same `window.jarvisDesktop` bridge.
- **Global hold-to-talk** — hold the configured hotkey (default `Ctrl + Shift + Space`) in any app. Uses the `rdev` global keyboard listener; changing the hotkey in Settings applies at once. On Linux/Wayland sessions where global key capture is blocked, the tray shows the hotkey as unavailable.
- **Fish Audio streaming TTS** — same multi-part parallel synthesis, MP3 merging, session status, barge-in cancel, error codes, and browser-voice fallback as the Node edition.
- **Assistant** — offline intent router plus OpenAI-compatible LLM providers with function calling; 20 local tools (apps, files, shell with confirmation, volume, brightness, lock, screenshot, clipboard, URL, memory, email, `web_search`); Gmail over the Gmail API with drafts and confirmations, plus IMAP/SMTP fallback; SQLite storage.
- **Gmail sign-in** — bring your own Google OAuth "Desktop app" client (Client ID and secret in Settings → Email, or `GOOGLE_CLIENT_ID` / `GOOGLE_CLIENT_SECRET`). Connect opens the normal Google page, receives the code on `http://127.0.0.1:<port>/oauth2callback` with PKCE S256, and asks for `gmail.readonly`, `gmail.send` and `openid email` with offline access. Tokens live in `<data dir>/secrets/gmail-oauth.bin`, sealed with Windows DPAPI (`CryptProtectData`) on Windows and mode 0600 on Unix, refresh automatically, and never appear in API replies, health, logs or settings. A revoked token flips the status to `needsReauth`. When Gmail is connected it takes priority over IMAP/SMTP; disconnect revokes the token at Google and deletes the file.
- **Apps and games** — the app index scans Start Menu shortcuts, the Windows registry (`App Paths`, uninstall entries), common install folders (`Program Files`, `LocalAppData`), Steam library folders and Epic Games manifests, `.desktop` entries on Linux and `/Applications` on macOS. `open_app` resolves fuzzy names ("blenders" → Blender, "fortnites" → Fortnite), starts closed apps, and tries to bring the new window to the front on Windows.
- **Google search** — the `web_search` tool and router intent open `https://www.google.com/search?q=...` with the default browser (`open` crate, detached) so a new tab appears in the running browser, then speak one short line.
- **Same security model** — localhost bind, origin checks on HTTP and WebSockets (the `/voice` socket only accepts local or same-host origins), secrets stay in the backend and are redacted from the HUD, shell and email sending respect the confirmation toggles.

### Differences from the Electron edition

- The hotkey is hold-only (`rdev`); there is no toggle-mode shortcut fallback or desktop notification. If the global listener cannot start, the tray reports it.
- The Whisper model is the ggml `whisper-tiny.en.bin` file from `ggerganov/whisper.cpp` instead of the ONNX `onnx-community/whisper-tiny.en` bundle used by the Node backend.
- There is no single-instance lock: start `jarvis-desktop` once.
- Default data folder is the platform data folder (`~/.local/share/jarvis` on Linux, `%APPDATA%\jarvis` on Windows) instead of `backend/data`. Set `JARVIS_DATA_DIR` to share a database with the Node edition.
- Fonts in the embedded HUD are trimmed to the Latin subsets to keep the repository small; non-Latin text falls back to system fonts.
- On Linux the tray icon uses AppIndicator (install `libayatana-appindicator3-1`; GNOME needs the AppIndicator shell extension). The hidden microphone webview may need to be shown briefly on some WebKitGTK setups — if wake word/tap-to-talk reports no microphone on Linux, check this first.

## Build

Requirements: Rust stable (1.85+), CMake, a C++ compiler, and libclang (for `whisper-rs` bindings).

**Linux (Ubuntu 24.04 / Debian 13):**

```bash
sudo apt-get install -y build-essential pkg-config cmake clang libclang-dev llvm-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev \
  libx11-dev libxtst-dev libxi-dev libxkbcommon-dev
cd rust
cargo build --release -p jarvis-server -p jarvis-desktop
```

**Windows (MSVC toolchain):**

Install Visual Studio Build Tools (C++ workload), CMake and LLVM (for `libclang.dll`).
If LLVM is not on the default path, set `LIBCLANG_PATH=C:\Program Files\LLVM\bin`.

```powershell
cd rust
cargo build --release -p jarvis-server -p jarvis-desktop
```

The binaries are `rust/target/release/jarvis-server` and `jarvis-desktop`
(`.exe` on Windows). `cargo build --release -p jarvis-desktop` also builds the server code into the desktop binary; `jarvis-server` is for browser mode and servers.

## Run

```bash
# Browser mode (headless server + HUD): http://127.0.0.1:8787
./target/release/jarvis-server

# Desktop app (tray, hotkey, start on login, local voice)
./target/release/jarvis-desktop

# Start hidden in the tray
./target/release/jarvis-desktop --hidden
```

For voice input in browser mode (no desktop shell) you still need a microphone capture page open at `/voice-capture.html`; the desktop app opens it for you in a hidden window.

### Environment

Same variables as the Node edition: `FISH_API_KEY`, `FISH_VOICE_ID`, `FISH_MODEL`, `LLM_PROVIDER`, `LLM_BASE_URL`, `LLM_MODEL`, `LLM_API_KEY`, `EMAIL_*`, `PORT`, `HOST`, `JARVIS_DATA_DIR`, `ALLOWED_ORIGINS`, `TTS_ENABLED`, `FISH_TIMEOUT_MS`, `JARVIS_VAD_THRESHOLD`, `JARVIS_VAD_SILENCE_MS`. A `.env` in the working folder (or up to three parent folders) is loaded automatically; existing environment variables win.

Rust-only variables: `JARVIS_STT_MODEL` — a ggml model file name from
`ggerganov/whisper.cpp` (default `ggml-tiny.en.bin`) or a full `https://` URL to a
ggml model. `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` — fallback for the Gmail OAuth client when the fields in Settings are empty. For tests, `JARVIS_GOOGLE_AUTH_URL`, `JARVIS_GOOGLE_TOKEN_URL`, `JARVIS_GOOGLE_REVOKE_URL` and `JARVIS_GMAIL_API_BASE` point the OAuth and Gmail calls at a mock server.

## Tests

```bash
cd rust
cargo test -p jarvis-core --lib                            # includes Whisper voice tests (needs libclang + cmake)
cargo test -p jarvis-core --no-default-features --lib      # backend logic without Whisper
```

The voice tests include a small synthetic-audio state-machine suite and (ignored by default) a live Whisper transcription test that uses the cached model.

## HUD assets (`rust/hud/`)

`rust/hud/` holds the compiled HUD embedded into both binaries (`index.html`,
`assets/`, and the `voice-capture` pages). Refresh it after frontend changes:

```bash
npm run build
cp frontend/dist/index.html rust/hud/index.html
rm -f rust/hud/assets/index-*.css rust/hud/assets/index-*.js   # old hashed assets
# copy the new CSS/JS, remove non-Latin @font-face blocks from the CSS (keep the 9
# Latin rules for Rajdhani, JetBrains Mono and Orbitron) and copy only the font
# files those rules reference; see rust/hud/README.md
```

`voice-capture.js` exists twice, in `backend/public/` and `rust/hud/`, and both copies must stay identical.

## CI and releases

`.github/workflows/rust-build.yml` builds both binaries on Linux (`ubuntu-24.04`)
and Windows (`windows-latest`), runs the core test suite on Linux, and uploads
`jarvis-linux-x64.tar.gz` and `jarvis-windows-x64.zip` as workflow artifacts.
Pushing a `v*` tag also attaches both archives to a GitHub Release.
