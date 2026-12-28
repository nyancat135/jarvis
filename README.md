# J.A.R.V.I.S. — Local-First Desktop AI Assistant

A 1-of-1, local-first desktop assistant with an Iron Man–inspired HUD, a real desktop shell (tray icon, global push-to-talk key, start on login), Fish Audio streaming voice, local wake-word / push-to-talk / barge-in listening, and an unrestricted local backend agent that can launch apps and games, work with email, control system settings, and run shell scripts.

Everything runs on your machine. The HUD never sees your API keys; it talks only to the local backend, which holds the Fish Audio key, email credentials, and tool execution. In the desktop app, microphone audio is turned into text on this PC with Whisper — it never goes to a speech service.

There are two editions: the Node/Electron edition described first (Windows, macOS, Linux) and a self-contained **Rust edition for Linux and Windows** in [`rust/`](rust/README.md).

```
.
├── rust/                   Rust edition for Linux + Windows (no Node.js needed; see rust/README.md)
│   ├── crates/jarvis-core          backend: REST/WS, tools, TTS, email, Whisper voice, embedded HUD
│   ├── crates/jarvis-server        headless server binary (browser mode)
│   ├── crates/jarvis-desktop       desktop shell: tray, global push-to-talk, start on login, hidden mic window
│   └── hud/                        compiled HUD embedded into the Rust binaries
├── desktop/                Electron desktop shell (tray, global push-to-talk, start on login)
│   ├── main.js                     app lifecycle, tray, hotkey, login item, hidden voice window
│   ├── preload.js                  window.jarvisDesktop bridge for the HUD
│   ├── lib/                        backend launcher, login item, global shortcut helpers
│   ├── assets/                     tray and window icons
│   └── tools/make-icons.py         regenerates the icons (no dependencies)
├── frontend/               React 18 + Vite 6 HUD (plain CSS, lucide icons, local fonts)
│   └── src/
│       ├── App.jsx                 main state, WebSocket feed, command flow
│       ├── components/             Orb, LogPanel, ActivityPanel, Composer, SettingsPanel
│       └── hooks/                  useHudAudio (Fish stream + analyser), useVoice (browser STT),
│                                   useDesktopVoice (local STT via the backend, works unfocused)
├── backend/                Node.js 24 + Express + ws agent
│   ├── public/                     hidden microphone capture page + audio worklet
│   └── src/
│       ├── server.js               REST API, TTS proxy, static hosting
│       ├── events.js               WebSocket broadcast feed
│       ├── db.js / settings.js     SQLite (node:sqlite) — messages, memory, settings, activity
│       └── services/               system, files, apps, email, tts, stt (Whisper), voice, llm, tools, actions, assistant
├── setup.sh / setup.ps1    one-command setup (macOS/Linux and Windows)
├── .github/workflows/      rust-build.yml — Linux + Windows CI build, tests, artifacts (and release assets on v* tags)
├── .env.example            Fish Audio + optional server / LLM / email / voice variables
└── package.json            root scripts: setup, dev, build, start (desktop), start:web, desktop
```

## Rust edition (Linux + Windows)

[`rust/`](rust/README.md) is a full Rust rewrite of the backend and desktop shell. It embeds the same HUD, serves the same REST/WebSocket API, and has the same tools, Fish Audio streaming TTS, email, memory, and local Whisper voice input, in two native binaries with no Node.js at run time:

- `jarvis-server` — headless server (browser mode at `http://127.0.0.1:8787`)
- `jarvis-desktop` — tray icon, HUD window, global hold-to-talk key, start on login, local voice capture

```bash
cd rust
cargo build --release -p jarvis-server -p jarvis-desktop
./target/release/jarvis-desktop     # or: ./target/release/jarvis-server
```

Build requirements, environment variables, and the few differences from the Electron edition are in [rust/README.md](rust/README.md). The GitHub workflow [`.github/workflows/rust-build.yml`](.github/workflows/rust-build.yml) builds and tests both editions' binaries on Linux and Windows and uploads `jarvis-linux-x64.tar.gz` and `jarvis-windows-x64.zip`; a `v*` tag also attaches them to a GitHub Release.

## Quick start

**Requirements:** Node.js **22.13 or newer** (uses the built-in `node:sqlite`; no native build tools needed). Windows, macOS, and Linux desktop are supported — system tools work best on Windows, with cross-platform fallbacks elsewhere. The desktop app needs a graphical session (Electron); Linux needs the usual Electron runtime libraries (GTK 3, NSS, libgbm).

### Windows (PowerShell)

```powershell
.\setup.ps1
npm start
```

### macOS / Linux

```bash
chmod +x setup.sh
./setup.sh
npm start
```

`npm start` builds the HUD and opens the **J.A.R.V.I.S. desktop app**: a normal window plus a tray icon. The first launch downloads the Electron runtime (about 100 MB) if it is not installed yet. The first voice command downloads the local speech model (about 42 MB, once).

`./setup.sh --start` (or `.\setup.ps1 -Start`) installs, builds, and launches the desktop app in one step.

### Manual setup

```bash
npm run setup     # installs root + backend + frontend dependencies
cp .env.example .env
npm start         # builds the HUD, starts the backend, opens the desktop app
```

### Browser mode

```bash
npm run start:web # builds the HUD and starts the backend on 127.0.0.1:8787
```

Then open **http://127.0.0.1:8787**. Browser mode has no tray icon, no global hotkey, and uses the browser's speech recognition instead of the local model. It is handy for headless servers and for trying the HUD without Electron.

### Development with hot reload

```bash
npm run dev       # backend :8787 + Vite HUD :5173 (proxies /api and /ws)
```

Open **http://localhost:5173** in Chrome or Edge. To run the desktop shell against this dev setup, start the backend with `npm run dev --prefix backend` and then `npm run desktop` (Electron reuses the backend already running on port 8787; the Vite HUD is not used by Electron).

## Desktop app

Electron opens the HUD in its own window, starts the backend on `http://127.0.0.1:8787` (or reuses one that is already running), and stops the backend it started when you quit.

- **Tray icon** — click it to show the HUD. The tray menu has *Show J.A.R.V.I.S. HUD*, the push-to-talk hotkey, *Start on login*, and *Quit J.A.R.V.I.S.*. Closing the window hides it to the tray; J.A.R.V.I.S. keeps listening and speaking. Use *Quit* in the tray menu to stop it.
- **Global push-to-talk** — hold the configured hotkey (default **Ctrl + Shift + Space**) in any application, speak, then release. A native keyboard hook (`uiohook-napi`) sees key down and key up, so hold-to-talk works while the HUD is minimized, hidden in the tray, or behind other windows. On macOS, allow J.A.R.V.I.S. in *System Settings → Privacy & Security → Accessibility* (and *Input Monitoring* on some versions) the first time. If the native hook cannot load (for example some Linux/Wayland setups), the app falls back to an OS shortcut in toggle mode: press once to start listening, press again to send. The tray menu shows which mode is active.
- **Start on login** — on by default. Toggle it in *Settings → System → Desktop app* or in the tray menu. J.A.R.V.I.S. then launches hidden in the tray when you sign in. Windows and macOS use the OS login item; Linux writes `~/.config/autostart/jarvis.desktop`. The preference is saved in the Electron user-data folder (`desktop-settings.json`).
- **Local voice input** — the shell keeps a hidden window with a microphone worker. It streams 16 kHz PCM to the backend, which detects speech and runs Whisper (`whisper-tiny.en`, via Transformers.js/ONNX on the CPU). The model is downloaded once into `backend/data/models` and works offline after that. Hold-to-talk, tap-to-talk (the orb or mic button), and the wake word all use this local path, so they keep working when the HUD window is not focused or is hidden. Tap-to-talk and wake mode stop listening after about 1.3 s of silence (or 15 s at most); push-to-talk records until you release the key (30 s at most).
- **Barge-in** — press push-to-talk or tap the orb while Jarvis speaks to cut him off. Wake-word recognition pauses while Jarvis is speaking so his own voice cannot trigger it; it resumes when playback ends.
- **Microphone permission** — the app asks the OS for microphone access the first time it records. On macOS, allow it in *System Settings → Privacy & Security → Microphone* if you denied the prompt. Without a microphone the HUD still works by text.
- **Logs** — the backend log is written to `backend.log` in the Electron user-data folder (for example `%APPDATA%\jarvis-local-assistant\` on Windows or `~/.config/jarvis-local-assistant/` on Linux).

## Fish Audio voice

Add your key in either place:

1. **`.env`** (recommended for a permanent setup):
   ```dotenv
   FISH_API_KEY=your_fish_audio_key
   FISH_VOICE_ID=41f0953d7a6b4c078445c7e65d620eeb
   FISH_MODEL=s3-pro-free
   ```
2. **HUD → Settings → Voice & Wake** → paste the key → *Save configuration*. It is stored locally in `backend/data/jarvis.sqlite`. The settings field is write-only; the key is never returned to the browser.

Get a key at <https://fish.audio/go-api/>. If you ever shared a key in chat or a screenshot, rotate it and use the new one.

**Key permissions:** a Fish Audio *Classic* key can call TTS directly. A *Scoped* key must include the `tts:write` scope. Without it, Fish Audio returns `403 insufficient_scope`; the backend reports `code: "fish_scope"` and the HUD falls back to the browser voice.

**How streaming works:** `POST /api/chat` returns text immediately; the HUD then calls `POST /api/tts/speak`, which opens a streaming request to Fish Audio (`POST https://api.fish.audio/v1/tts` with `model` header and `reference_id`) from the backend. Audio is forwarded as an MP3 stream at `GET /api/tts/stream/:id` and played through an `<audio>` element. A Web Audio `AnalyserNode` reads the live stream so the orb pulses in sync with the voice, and chunks are prefetched for low-latency, gapless playback.

**Start delay and long replies:** Fish Audio sends response headers only when the first audio chunk is ready. The free `s3-pro-free` model runs at *balanced* latency and usually takes 15–25 s before the first sound, whatever the text length, so the HUD shows *Processing* for that time. To keep long replies from waiting on the whole clip, the backend splits the cleaned text at sentence or clause boundaries: the first part stays short (about 110 characters or less) and every part is requested from Fish Audio at the same time. Playback starts when the first part arrives, the later parts are joined into the same MP3 stream (their ID3 tags are removed) and are usually already synthesized by the time the first part finishes. If the first part fails, `POST /api/tts/speak` returns the Fish error and the HUD uses the browser voice for the whole reply as before. If a later part fails, the stream ends after the last good part, `GET /api/tts/session/:id` reports `failedAt`, and the HUD speaks the rest of the reply with the browser voice. The backend waits up to 90 s for each part's headers (`FISH_TIMEOUT_MS` overrides this). Paid `s3-pro` starts in under a second; set the model in Settings or `FISH_MODEL`.

**Fallback:** if the key is missing, Fish Audio errors, or playback is interrupted, the backend returns a clean error (`503` with `code: "fish_key_missing"` when unconfigured) and the HUD automatically speaks with the browser's `speechSynthesis` voice. For a multi-part reply, a failure in a later part makes the HUD speak the remaining parts with the browser voice. A *Test voice* button in Settings shows the result. Barge-in calls `DELETE /api/tts/session/:id` and stops the audio immediately, aborting all Fish Audio requests of that reply.

## Voice interaction (STT)

Voice input has two modes. The **desktop app** uses local speech recognition in the backend, so it works from any application and while the HUD is hidden. **Browser mode** keeps the browser's Web Speech API. The HUD chooses the right one automatically.

**Desktop app (local Whisper):**

- **Global push-to-talk** — hold the hotkey (default **Ctrl + Shift + Space**, configurable in Settings) in any app, speak, and release. The tray menu shows whether hold mode or toggle mode is active.
- **Tap-to-talk** — click the orb or microphone button and speak; recording ends after about 1.3 s of silence (or when you click again to cancel).
- **Wake word** — toggle **Wake** in the top bar, then say the wake word (default **"Jarvis"**) followed by a command, or say the wake word alone and then the command within 10 s. Wake detection runs locally and keeps working when the window is minimized or hidden. It pauses while Jarvis speaks so he does not hear himself; use push-to-talk or the orb to interrupt.
- **Barge-in** — pressing push-to-talk or tapping the orb while Jarvis speaks stops playback at once and records the new command.
- **First run** — the Whisper model (about 42 MB) downloads into `backend/data/models` the first time the desktop voice worker connects. Until it finishes, the status shows *Loading the local speech model…* in Settings → Voice & Wake. Later launches load it from disk in about a second.

**Browser mode (Web Speech API):**

- **Continuous wake word** — toggle **Wake** in the top bar. Say the wake word followed by a command. The tab must stay open and usually focused; Chrome and Edge have the best `SpeechRecognition` support.
- **Push-to-talk** — hold **Ctrl + Shift + Space** while the HUD tab has focus, or hold the microphone button, then release to send. Live partial words appear in the composer.
- **Instant barge-in** — start push-to-talk, click the mic/orb, or say the wake word while J.A.R.V.I.S. is talking; playback stops at once and the new command is processed.

If speech input is unavailable in either mode, the HUD still works fully by text.

## What the assistant can do

The assistant has an offline intent router, so basic commands work **without any LLM key**. For open-ended reasoning and multi-step planning, configure an OpenAI-compatible LLM (OpenAI, OpenRouter, Groq, LM Studio, vLLM) or local **Ollama** in Settings → Assistant or `.env`. The LLM receives a J.A.R.V.I.S. system prompt and the full tool schema, then chains tool calls in a loop.

**Personality:** razor-sharp, calm, witty, concise; replies are clean spoken sentences with no markdown, bullets, or raw URLs. Actions are confirmed smoothly ("Opening Epic Games now, sir." / "Drafted the email—ready to send?").

**Memory:** preferences, favorite apps, and facts ("remember my favorite editor is VS Code") are stored in SQLite and recalled across sessions. Recent conversation messages are also persisted. Clear history from the Command Log panel; manage memory notes via `/api/memory`.

### Local tools (19)

| Area | Tools |
| --- | --- |
| Apps & games | `open_app`, `close_app`, `list_apps`, `scan_apps` |
| Email | `list_emails`, `summarize_thread`, `draft_email` (draft/reply/send) |
| System | `set_volume`, `set_brightness`, `lock_screen`, `take_screenshot`, `read_clipboard`, `write_clipboard`, `open_url` |
| Files & shell | `search_files`, `run_shell` |
| Memory & context | `remember`, `recall_memory`, `get_system_info` |

Tools are also callable directly: `GET /api/tools` lists them and `POST /api/tools/:name` runs one with a JSON body.

### App & game launcher

The backend scans and indexes installed applications on first start and on demand (rescan button in the Activity panel or Settings → System):

- **Windows:** Start Menu shortcuts, registry App Paths, and known install locations for Epic Games Launcher and Epic manifests, Steam libraries (`libraryfolders.vdf` + installed games), Chrome, Discord, VS Code, Spotify, File Explorer, and more.
- **macOS:** `/Applications`, `~/Applications`, and Steam libraries.
- **Linux:** `.desktop` entries and Steam libraries.

`open_app` resolves names fuzzily ("open epic" → Epic Games Launcher) and launches through the correct OS mechanism; `close_app` terminates the matching process (with safety confirmation rules below). Add or override names and executable paths in **Settings → System → Custom apps & shortcuts** (`name` → `C:\path\to\app.exe`, `steam://rungameid/…`, etc.).

### Email

Connect any IMAP/SMTP mailbox (presets for **Gmail**, **Outlook**, and **Custom** in Settings → Email):

- **Gmail:** `imap.gmail.com:993` (SSL) and `smtp.gmail.com:465` (SSL) with a Google **App Password** (enable 2-Step Verification first).
- **Outlook / Microsoft 365:** `outlook.office365.com:993` and `smtp.office365.com:587` (STARTTLS). Microsoft has restricted password sign-in for many personal accounts; use an app password if your account permits it, otherwise use a mailbox that supports IMAP/SMTP, or the `mailto:` fallback.
- Test the connection with **Test connection** in Settings.

Read, search ("check my latest email from Alex", "search inbox for invoice"), summarize threads, draft replies, and send. Without a connected mailbox or when SMTP is unavailable, sending falls back to opening a pre-filled `mailto:` draft in your default mail client. Credentials can live in `.env` (`EMAIL_*`) or in local settings; passwords are never sent back to the browser.

### Safety and confirmation

- **Confirm destructive actions** toggle (Settings → Assistant, default **on**): dangerous shell commands (`rm -rf`, `format`, `del /s`, shutdown, registry edits, piping scripts to a shell, etc.), `close_app`, and outbound email sends are held as pending actions. A confirmation bar appears in the HUD (with *Send email* / *Dismiss*), and chat replies like "send it", "yes, do it", or "cancel" resolve the pending item.
- Turn the toggle **off** for frictionless workflows — commands and emails run immediately. Drafting still works the same; only the confirmation gate is removed.
- **Auto-send emails** (separate toggle) skips the email confirmation even when destructive confirmations are on.
- Tool calling is intentionally unrestricted: `run_shell` executes arbitrary shell/PowerShell/terminal commands under your user account. The backend listens on `127.0.0.1` by default, checks browser `Origin` headers, and rejects unknown origins. Do not expose the backend port to untrusted networks without adding your own authentication. Use at your own risk.

### System controls

Volume, mute, brightness, lock screen, screenshots, clipboard read/write, URL opening, file search, and shell scripts use native commands per OS (Windows PowerShell/Core Audio, macOS AppleScript, Linux `pactl`/`amixer`, `xdotool`, `scrot`/`grim`, `xclip`/`wl-copy`, etc.). Missing OS tools return a helpful spoken error instead of crashing. Screenshots are saved under `backend/data/screenshots/`.

## HUD overview

- **Center orb:** canvas-drawn arc reactor that shifts between standby, listening, thinking, and speaking states and reacts to the live audio spectrum. The state pill shows what J.A.R.V.I.S. is doing.
- **Command log (left, collapsible):** greeting, full conversation with timestamps, user commands, and assistant replies. Clear it with the trash icon.
- **Activity feed (right, collapsible):** live WebSocket events — apps launched/closed, emails drafted or sent, shell commands, TTS status, memory writes — plus counters for indexed apps, mailbox, voice engine, and memory notes. Click any stat card to open Settings; the refresh icon rescans apps.
- **Settings drawer:** four tabs — *Voice & Wake* (Fish key, voice model, TTS model, wake word, PTT hotkey, speak-replies toggle, test voice, and in the desktop app the local voice model status), *Assistant* (LLM provider/base URL/model/key, confirmation and auto-send toggles), *Email* (presets, identity, IMAP/SMTP, test connection), *System* (desktop start-on-login toggle, app scan, custom apps & shortcuts, extra scan folders).
- **Top bar:** connection state, voice-ready chip, wake toggle, panel toggles, settings, clock. **Bottom telemetry:** host, session timer, LLM state, app/memory counts, version.

## REST & WebSocket API

Base URL: `http://127.0.0.1:8787`. All routes return JSON unless noted.

| Method & path | Purpose |
| --- | --- |
| `GET /api/health` | backend, TTS, LLM, apps, mailbox status |
| `GET /api/bootstrap` | settings (redacted), history, recent activity, pending actions, health |
| `PUT /api/settings` | save settings (keys are write-only; blank keeps existing) |
| `GET /api/history`, `DELETE /api/history` | conversation history |
| `GET/POST /api/memory`, `DELETE /api/memory/:id` | list, add, delete memory notes |
| `GET /api/activity` | recent activity feed |
| `POST /api/chat` | `{ message, source }` → assistant reply, speech text, tool trace, messages, pending actions |
| `POST /api/tts/speak` | `{ text, messageId? }` → creates a Fish Audio stream session with `partCount` and the spoken `parts` (or `502`/`503` with `fish_auth`, `fish_scope`, `fish_credit`, `fish_key_missing`, … on failure) |
| `GET /api/tts/stream/:id` | continuous MP3 audio stream (chunked; all parts joined) |
| `GET /api/tts/session/:id` | playback status: `state` (`done`/`failed`/`streaming`), `partCount`, `failedAt`, `error` |
| `DELETE /api/tts/session/:id` | barge-in: abort every upstream Fish request of the session and drop it |
| `GET /api/voice/status` | local voice state: capture worker, wake armed, push-to-talk, Whisper model status |
| `POST /api/voice/ptt` | `{ active }` — push-to-talk press/release from the desktop global hotkey |
| `POST /api/voice/toggle` | start or cancel tap-to-talk (orb or mic button) |
| `POST /api/voice/cancel` | stop listening and discard the current recording |
| `POST /api/voice/playback` | `{ active }` — tells voice input that Jarvis is speaking (pauses wake detection) |
| `GET /api/actions/pending` | open confirmations |
| `POST /api/actions/:id/confirm`, `/cancel` | resolve a pending action |
| `GET /api/apps`, `POST /api/apps/scan`, `/open`, `/close` | app index and launch/terminate |
| `POST /api/email/test` | test IMAP + SMTP with current settings |
| `GET /api/tools`, `POST /api/tools/:name` | tool schema list and direct tool execution |
| `WS /ws` | push feed: activity, messages, pending actions, status, `voice_status`, `voice_state`, `voice_command`, `voice_error` |
| `WS /voice` | microphone PCM stream from the hidden desktop capture worker (16 kHz mono, 16-bit) |

## Environment variables

| Variable | Default | Notes |
| --- | --- | --- |
| `FISH_API_KEY` | — | Fish Audio key; can also be saved in Settings |
| `FISH_VOICE_ID` | `41f0953d7a6b4c078445c7e65d620eeb` | Fish `reference_id` |
| `FISH_MODEL` | `s3-pro-free` | Fish model header |
| `FISH_TIMEOUT_MS` | `90000` | how long to wait for Fish Audio response headers before `fish_timeout` |
| `TTS_ENABLED` | `true` | set `false` to force browser voice |
| `JARVIS_STT_MODEL` | `onnx-community/whisper-tiny.en` | local speech-to-text model (Hugging Face model ID, English) |
| `JARVIS_STT_DTYPE` | `q8` | ONNX weight type for the local speech model |
| `JARVIS_VAD_THRESHOLD` | `0.012` | microphone level (RMS) that counts as speech for tap-to-talk and wake word |
| `JARVIS_VAD_SILENCE_MS` | `1300` | pause that ends an utterance in tap-to-talk and wake mode |
| `PORT` / `HOST` | `8787` / `127.0.0.1` | backend bind address; the desktop app starts its backend on this port |
| `ALLOWED_ORIGINS` | — | extra comma-separated browser origins allowed to call the API |
| `LLM_PROVIDER` | `offline` | `offline`, `ollama`, or `openai` (OpenAI-compatible) |
| `LLM_BASE_URL` | Ollama default when provider is `ollama` | e.g. `https://api.openai.com/v1` |
| `LLM_MODEL`, `LLM_API_KEY` | — | model name and key for the chosen provider |
| `EMAIL_NAME`, `EMAIL_ADDRESS`, `EMAIL_USERNAME`, `EMAIL_PASSWORD` | — | sender identity and login (username defaults to address) |
| `EMAIL_IMAP_HOST/PORT/SECURE`, `EMAIL_SMTP_HOST/PORT/SECURE` | — / `993`,`465` / `true` | mail servers |
| `JARVIS_DATA_DIR` | `backend/data` | SQLite database, screenshots, local state, downloaded speech models |

`.env` is git-ignored; `.env.example` documents every key with empty secrets.

## Troubleshooting

- **"Fish Audio API key is missing"** — add `FISH_API_KEY` to `.env` and restart, or paste it in Settings → Voice & Wake → Save. Until then, browser voice is used automatically.
- **"Fish Audio key is valid but lacks the tts:write permission"** — the scoped key has no TTS access. Edit the key at fish.audio → API keys and add the `tts:write` scope (or create a Classic key). Then update `FISH_API_KEY` or paste the new key in Settings. Until then, browser voice is used.
- **No sound / robotic voice** — the HUD fell back to browser speech. Check the Activity feed for the Fish error (`fish_auth`, `fish_scope`, `fish_credit`, `fish_rate_limit`, `fish_timeout`, `fish_network`, `fish_stream`), press *Test voice* in Settings, and confirm the key and voice ID.
- **Wake word never triggers (desktop app)** — check that Settings → Voice & Wake shows *Local speech recognition ready* and that the **Wake** button shows ON. The first run must download the model once (internet needed). Wake detection pauses while Jarvis speaks; use push-to-talk or the orb to interrupt. Lower `JARVIS_VAD_THRESHOLD` if your microphone is quiet, or raise `JARVIS_VAD_SILENCE_MS` if long sentences get cut off.
- **Wake word never triggers (browser mode)** — use Chrome or Edge, allow microphone access, keep the tab focused or open in its own window, and check that speech recognition is available in your browser/locale. Push-to-talk (Ctrl+Shift+Space) works whenever the page has focus.
- **Push-to-talk key does nothing** — open the tray menu. If it says *press … to start or stop*, the native keyboard hook could not load (common on Linux Wayland): press once to start listening and press again to send. On macOS, allow J.A.R.V.I.S. under *System Settings → Privacy & Security → Accessibility* (and *Input Monitoring* if listed). Check that another app is not already using the same hotkey, or set a different one in Settings → Voice & Wake.
- **"The local voice model is not downloaded yet" or voice input shows an STT error** — connect to the internet once and press push-to-talk (or re-arm the wake word) so J.A.R.V.I.S. can fetch `whisper-tiny.en` into `backend/data/models`. After that, speech recognition works offline. A different model can be set with `JARVIS_STT_MODEL`.
- **Microphone denied or missing** — allow microphone access for J.A.R.V.I.S. in the OS privacy settings (macOS: *Privacy & Security → Microphone*; Windows: *Settings → Privacy → Microphone*). If the mic is busy, close other apps that record audio, then press push-to-talk to retry. Errors also appear as a toast in the HUD and in the activity feed.
- **Desktop app does not open (Linux)** — Electron needs a graphical session and its runtime libraries (`libgtk-3`, `libnss3`, `libgbm`, `libxshmfence`). On a headless machine use browser mode: `npm run start:web`.
- **Closing the window does not quit** — by design, the window hides to the tray so voice input and wake word keep working. Use *Quit J.A.R.V.I.S.* in the tray menu (or the OS application menu on macOS) to stop it.
- **Desktop app shows "backend did not start"** — read `backend.log` in the Electron user-data folder; common causes are a port already used by another program (set `PORT`) or Node.js older than 22.13. An already running J.A.R.V.I.S. backend on the same port is reused automatically.
- **"No microphone access" (browser mode)** — browser permissions block mic on non-secure origins; use `http://localhost:5173`, `http://127.0.0.1:8787`, or HTTPS.
- **Apps index is empty** — add custom apps in Settings → System, or rescan on a desktop OS with installed Start Menu entries / `.desktop` files. Headless servers have no desktop apps to index.
- **Email test fails** — Gmail requires an App Password; Outlook may block password IMAP. Verify host/port/SSL settings, or leave email unlinked and use the `mailto:` fallback.
- **`database is locked`** — another backend instance is running against the same `backend/data` directory. Stop it and start one server.
- **Port already in use** — set `PORT=8790` (and `JARVIS_BACKEND_URL=http://127.0.0.1:8790` for `npm run dev`) or stop the other process.

## Privacy & security notes

- Keys entered in Settings are stored unencrypted in the local SQLite file (`backend/data/jarvis.sqlite`). Protect your user account and disk; prefer `.env` with restricted file permissions if you want keys out of the database.
- Email passwords, LLM keys, and Fish keys are never returned to the browser; settings responses contain only `*Set` booleans and sources.
- The backend refuses browser requests from unexpected origins and binds to localhost by default. `run_shell` and other tools are powerful by design — keep *Confirm destructive actions* on unless you trust every command you send.
- In the desktop app, microphone audio is transcribed on this PC with Whisper (ONNX on the CPU); no speech data leaves the machine. In browser mode, voice input uses the browser's Web Speech API, and Chrome or Edge may send audio to the browser vendor's speech service for recognition.
- The desktop app can start on login (on by default) and runs in the system tray. Turn *Start on login* off in Settings → System → Desktop app or the tray menu. The Electron shell downloads the speech model once from Hugging Face when voice input is first used.
- Nothing leaves your machine except requests to services you configure: Fish Audio (TTS), your chosen LLM provider, your mail servers, and (only on the first voice use) Hugging Face for the Whisper model files.
