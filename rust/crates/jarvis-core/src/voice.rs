//! Local voice input: VAD, push-to-talk, tap-to-talk, wake word and the
//! `/voice` capture-worker WebSocket.
//!
//! Port of `backend/src/services/voice.js` with the same protocol and event
//! shapes, so the existing HUD (`useDesktopVoice.js`) and the hidden capture
//! page (`voice-capture.js`) work unchanged.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use regex::Regex;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::activity::log_activity_meta;
use crate::settings::get_full_settings;
use crate::stt::{resample_linear, Stt};
use crate::util::now_iso;
use crate::Ctx;

const SAMPLE_RATE: u32 = 16000;
const FRAME_MS: u32 = 64; // capture page sends 1024 samples per chunk at 16 kHz
const PRE_ROLL_MS: u32 = 350;
const MIN_SPEECH_MS: u32 = 220;
const SINGLE_NO_SPEECH_MS: u64 = 10_000;
const WAKE_FOLLOWUP_MS: u64 = 10_000;
const MAX_PTT_MS: u64 = 30_000;
const MAX_SINGLE_MS: u64 = 15_000;
const MAX_WAKE_MS: u64 = 12_000;

const VOICE_UNAVAILABLE_ERROR: &str =
    "Voice capture is not connected. Start the J.A.R.V.I.S. desktop app, or type your command.";
const STT_UNAVAILABLE_FALLBACK: &str = "Local speech recognition is not available.";

/* ── Wake word helpers (also exported for tests) ──────────────────────────── */

fn escape_regex(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if ".*+?^${}()|[]\\".contains(ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn wake_pattern(wake_word: &str) -> String {
    let trimmed = wake_word.trim();
    let word = if trimmed.is_empty() { "Jarvis" } else { trimmed };
    // Whisper tiny sometimes spells the default wake word differently.
    if word.eq_ignore_ascii_case("jarvis") {
        return "(?:jarvis|jervis|jarvys|javis)".to_string();
    }
    word.split_whitespace()
        .map(escape_regex)
        .collect::<Vec<_>>()
        .join(r"\s+")
}

/// Find the wake word in a transcript. Returns the matched text when present.
pub fn find_wake_word(text: &str, wake_word: &str) -> Option<String> {
    let pattern = wake_pattern(wake_word);
    let expression = format!(
        r"(?i)(?:^|[\s,.;:!?-])(?:(?:hey|ok|okay)[\s,]+)?{pattern}\b"
    );
    Regex::new(&expression)
        .ok()
        .and_then(|re| re.find(text).map(|m| m.as_str().to_string()))
}

/// Remove the wake word (and an optional "hey/ok/okay" prefix) from a transcript.
pub fn strip_wake_word(text: &str, wake_word: &str) -> String {
    let mut out = text.trim().to_string();
    let pattern = wake_pattern(wake_word);
    let leading = format!(
        r"(?i)^\s*(?:(?:hey|ok|okay)[,.\s]+)?{pattern}\b[\s,.:;!?-]*"
    );
    if let Ok(re) = Regex::new(&leading) {
        if re.is_match(&out) {
            return re.replace(&out, "").trim().to_string();
        }
    }
    let anywhere = format!(
        r"(?i)(?:^|[\s,.;:!?-])(?:(?:hey|ok|okay)\s+)?{pattern}\b[\s,.:;!?-]*"
    );
    if let Ok(re) = Regex::new(&anywhere) {
        if re.is_match(&out) {
            out = re.replacen(&out, 1, " ").trim().to_string();
        }
    }
    out.trim_start_matches(|c: char| c.is_whitespace() || ",.:;!?-".contains(c))
        .trim()
        .to_string()
}

/// Collapse whitespace, drop leading punctuation and require a letter or number.
pub fn clean_command(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = collapsed
        .trim_start_matches(|c: char| c.is_whitespace() || ",.:;!?-".contains(c))
        .trim();
    if clean.chars().any(|c| c.is_alphanumeric()) {
        clean.to_string()
    } else {
        String::new()
    }
}

/// Remove bracketed annotations such as `[BLANK_AUDIO]` that Whisper adds.
fn normalize_transcript(text: &str) -> String {
    let stripped = match Regex::new(r"\[[^\]]*\]") {
        Ok(re) => re.replace_all(text, " ").into_owned(),
        Err(_) => text.to_string(),
    };
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn env_num(name: &str, fallback: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(fallback)
}

/// Valid sample rate from a worker message, if present.
fn sample_rate_of(msg: &Value) -> Option<u32> {
    let rate = msg
        .get("sampleRate")
        .and_then(|value| {
            value.as_f64().or_else(|| value.as_str().and_then(|text| text.trim().parse::<f64>().ok()))
        })
        .map(|value| value.round() as i64)
        .unwrap_or(0);
    if (8000..=96000).contains(&rate) {
        Some(rate as u32)
    } else {
        None
    }
}

fn rms_of(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|value| value * value).sum();
    (sum / samples.len() as f32).sqrt()
}

fn concat_chunks(chunks: &[Vec<f32>], total: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(total);
    for chunk in chunks {
        out.extend_from_slice(chunk);
    }
    out
}

/* ── State ────────────────────────────────────────────────────────────────── */

struct Seg {
    speech_started: bool,
    pre_roll: VecDeque<Vec<f32>>,
    chunks: Vec<Vec<f32>>,
    samples: usize,
    speech_samples: usize,
    silence_samples: usize,
}

impl Seg {
    fn new() -> Self {
        Seg {
            speech_started: false,
            pre_roll: VecDeque::new(),
            chunks: Vec::new(),
            samples: 0,
            speech_samples: 0,
            silence_samples: 0,
        }
    }
}

enum Outbound {
    Text(String),
    Close(u16, String),
}

enum ChunkAction {
    None,
    FinishPtt,
    FinishSingle(Vec<f32>),
    Wake(Vec<f32>),
}

struct Inner {
    worker_id: u64,
    worker_tx: Option<mpsc::UnboundedSender<Outbound>>,
    worker_connected: bool,
    worker_mic_error: Option<String>,
    capture_wanted: bool,
    sample_rate: u32,

    playback_active: bool,
    ptt_active: bool,
    ptt_chunks: Vec<Vec<f32>>,
    ptt_samples: usize,
    ptt_timer_gen: u64,
    single_active: bool,
    single_timer_gen: u64,

    seg: Seg,
    noise_floor: f32,
    wake_busy: bool,
    wake_awaiting: bool,
    wake_timer_gen: u64,
    wake_armed_cache: bool,
    mic_device_id: String,
    mic_devices: Vec<Value>,
    voice_state: String,
    voice_mode: Option<String>,
    last_announced: HashMap<String, Instant>,
}

impl Inner {
    fn new(wake_armed: bool, mic_device_id: String) -> Self {
        Inner {
            worker_id: 0,
            worker_tx: None,
            worker_connected: false,
            worker_mic_error: None,
            capture_wanted: false,
            sample_rate: SAMPLE_RATE,
            playback_active: false,
            ptt_active: false,
            ptt_chunks: Vec::new(),
            ptt_samples: 0,
            ptt_timer_gen: 0,
            single_active: false,
            single_timer_gen: 0,
            seg: Seg::new(),
            noise_floor: 0.004,
            wake_busy: false,
            wake_awaiting: false,
            wake_timer_gen: 0,
            wake_armed_cache: wake_armed,
            mic_device_id,
            mic_devices: Vec::new(),
            voice_state: "idle".to_string(),
            voice_mode: None,
            last_announced: HashMap::new(),
        }
    }

    fn needs_capture(&self) -> bool {
        self.worker_connected && (self.ptt_active || self.single_active || self.wake_armed_cache)
    }
}

/// Local voice service shared by the HTTP server routes and the `/voice` socket.
pub struct VoiceService {
    ctx: Ctx,
    stt: Stt,
    stopped: AtomicBool,
    min_threshold: f32,
    silence_samples: usize,
    pre_roll_frames: usize,
    min_speech_samples: usize,
    max_ptt_samples: usize,
    max_single_samples: usize,
    max_wake_samples: usize,
    inner: Mutex<Inner>,
    stt_gate: tokio::sync::Mutex<()>,
    self_ref: OnceLock<Weak<VoiceService>>,
}

impl VoiceService {
    pub fn new(ctx: &Ctx) -> Arc<Self> {
        let startup_settings = get_full_settings(&ctx.db);
        let wake_armed = startup_settings.wake_enabled;
        let mic_device_id = startup_settings.mic_device_id;
        let min_threshold = env_num("JARVIS_VAD_THRESHOLD", 0.012) as f32;
        let silence_ms = env_num("JARVIS_VAD_SILENCE_MS", 1300.0);
        let pre_roll_frames = PRE_ROLL_MS.div_ceil(FRAME_MS) as usize;
        let silence_samples = (silence_ms * SAMPLE_RATE as f64 / 1000.0).round() as usize;
        let min_speech_samples = (MIN_SPEECH_MS as f64 * SAMPLE_RATE as f64 / 1000.0).round() as usize;
        let max_ptt_samples = (MAX_PTT_MS as f64 * SAMPLE_RATE as f64 / 1000.0).round() as usize;
        let max_single_samples = (MAX_SINGLE_MS as f64 * SAMPLE_RATE as f64 / 1000.0).round() as usize;
        let max_wake_samples = (MAX_WAKE_MS as f64 * SAMPLE_RATE as f64 / 1000.0).round() as usize;

        let service = Arc::new(VoiceService {
            ctx: ctx.clone(),
            stt: Stt::new(ctx.config.models_dir.clone()),
            stopped: AtomicBool::new(false),
            min_threshold,
            silence_samples,
            pre_roll_frames,
            min_speech_samples,
            max_ptt_samples,
            max_single_samples,
            max_wake_samples,
            inner: Mutex::new(Inner::new(wake_armed, mic_device_id)),
            stt_gate: tokio::sync::Mutex::new(()),
            self_ref: OnceLock::new(),
        });
        let _ = service.self_ref.set(Arc::downgrade(&service));
        service
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn weak_arc(&self) -> Option<Arc<VoiceService>> {
        self.self_ref.get().and_then(|weak| weak.upgrade())
    }

    /* ── Health & events ──────────────────────────────────────────────────── */

    fn health(&self) -> Value {
        let stt = self.stt.status();
        let inner = self.lock();
        json!({
            "workerConnected": inner.worker_connected,
            "captureOn": inner.capture_wanted,
            "pttActive": inner.ptt_active,
            "singleActive": inner.single_active,
            "wakeAwaiting": inner.wake_awaiting,
            "wakeArmed": inner.wake_armed_cache,
            "playbackActive": inner.playback_active,
            "micError": inner.worker_mic_error,
            "micDevices": inner.mic_devices,
            "micDeviceId": inner.mic_device_id,
            "state": inner.voice_state,
            "mode": inner.voice_mode,
            "stt": stt,
        })
    }

    fn ok_health(&self) -> Value {
        match self.health() {
            Value::Object(mut map) => {
                map.insert("ok".to_string(), json!(true));
                Value::Object(map)
            }
            other => other,
        }
    }

    fn broadcast_status(&self) {
        let mut payload = self.health();
        if let Value::Object(ref mut map) = payload {
            map.insert("type".to_string(), json!("voice_status"));
            map.insert("at".to_string(), json!(now_iso()));
        }
        self.ctx.events.broadcast(payload);
    }

    fn set_voice_state(&self, state: &str, mode: Option<&str>) {
        let changed = {
            let mut inner = self.lock();
            let next_mode = mode.map(|m| m.to_string());
            if inner.voice_state == state && inner.voice_mode == next_mode {
                false
            } else {
                inner.voice_state = state.to_string();
                inner.voice_mode = next_mode;
                true
            }
        };
        if changed {
            self.ctx.events.broadcast(json!({
                "type": "voice_state",
                "state": state,
                "mode": mode,
                "at": now_iso(),
            }));
        }
    }

    fn announce_error_once(&self, code: &str, message: &str, window_ms: u64) {
        let now = Instant::now();
        let allowed = {
            let mut inner = self.lock();
            let recent = inner
                .last_announced
                .get(code)
                .map(|previous| now.duration_since(*previous).as_millis() < window_ms as u128)
                .unwrap_or(false);
            if recent {
                false
            } else {
                inner.last_announced.insert(code.to_string(), now);
                true
            }
        };
        if allowed {
            self.ctx.events.broadcast(json!({
                "type": "voice_error",
                "code": code,
                "message": message,
                "at": now_iso(),
            }));
        }
    }

    fn emit_command(&self, text: &str, mode: &str) {
        let label = match mode {
            "ptt" => "Push-to-talk",
            "single" => "Voice tap",
            "wake" | "wake-followup" => "Wake word",
            _ => "Voice",
        };
        let snippet: String = text.chars().take(180).collect();
        log_activity_meta(
            &self.ctx,
            "voice",
            "Voice command captured",
            &format!("{label} · {snippet}"),
            "ok",
            json!({ "mode": mode }),
        );
        self.ctx
            .events
            .broadcast(json!({ "type": "voice_command", "text": text, "mode": mode, "at": now_iso() }));
    }

    /* ── Speech model preload ─────────────────────────────────────────────── */

    fn prime_stt(&self) {
        let status = self.stt.status();
        let state = status["status"].as_str().unwrap_or("");
        if state == "ready" || state == "loading" {
            return;
        }
        let Some(service) = self.weak_arc() else { return };
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        self.stt.mark_loading();
        handle.spawn(async move {
            service.broadcast_status();
            match service.stt.ensure().await {
                Ok(()) => {
                    service.broadcast_status();
                }
                Err(error) => {
                    let current = service.stt.status();
                    let message = current["error"]
                        .as_str()
                        .filter(|text| !text.is_empty())
                        .map(|text| text.to_string())
                        .unwrap_or_else(|| {
                            if error.is_empty() {
                                STT_UNAVAILABLE_FALLBACK.to_string()
                            } else {
                                error
                            }
                        });
                    service.announce_error_once("stt_unavailable", &message, 60_000);
                    service.broadcast_status();
                }
            }
        });
    }

    fn prepare_stt(&self) -> Option<Value> {
        let current = self.stt.status();
        let state = current["status"].as_str().unwrap_or("");
        if state == "error" || state == "unavailable" {
            let message = current["error"]
                .as_str()
                .filter(|text| !text.is_empty())
                .unwrap_or(STT_UNAVAILABLE_FALLBACK)
                .to_string();
            self.prime_stt();
            return Some(json!({ "ok": false, "code": "stt_unavailable", "error": message }));
        }
        if state == "idle" {
            self.prime_stt();
        }
        None
    }

    /* ── Capture worker connection ────────────────────────────────────────── */

    fn sync_capture(&self) {
        let (changed, want, tx) = {
            let mut inner = self.lock();
            let want = inner.needs_capture();
            if want == inner.capture_wanted {
                (false, want, None)
            } else {
                inner.capture_wanted = want;
                (true, want, inner.worker_tx.clone())
            }
        };
        if !changed {
            return;
        }
        if let Some(tx) = tx {
            let _ = tx.send(Outbound::Text(json!({ "type": "capture", "on": want }).to_string()));
        }
        self.broadcast_status();
    }

    fn attach_worker(&self, tx: mpsc::UnboundedSender<Outbound>) -> u64 {
        let (old_tx, id, wake_armed, mic_device_id) = {
            let mut inner = self.lock();
            let old_tx = inner.worker_tx.replace(tx.clone());
            let id = inner.worker_id.wrapping_add(1);
            inner.worker_id = id;
            inner.worker_connected = true;
            inner.worker_mic_error = None;
            inner.capture_wanted = false;
            inner.sample_rate = SAMPLE_RATE;
            inner.seg = Seg::new();
            inner.mic_devices.clear();
            (old_tx, id, inner.wake_armed_cache, inner.mic_device_id.clone())
        };
        if let Some(old) = old_tx {
            let _ = old.send(Outbound::Close(4000, "replaced".to_string()));
        }
        let _ = tx.send(Outbound::Text(
            json!({ "type": "state", "wakeArmed": wake_armed, "micDeviceId": mic_device_id }).to_string(),
        ));
        self.sync_capture();
        self.prime_stt();
        self.broadcast_status();
        id
    }

    fn handle_worker_gone(&self, id: u64) {
        {
            let mut inner = self.lock();
            if inner.worker_id != id {
                return;
            }
            inner.worker_id = 0;
            inner.worker_tx = None;
            inner.worker_connected = false;
            inner.worker_mic_error = None;
            inner.capture_wanted = false;
            inner.mic_devices.clear();
            inner.ptt_timer_gen = inner.ptt_timer_gen.wrapping_add(1);
            inner.ptt_active = false;
            inner.ptt_chunks.clear();
            inner.ptt_samples = 0;
            inner.single_timer_gen = inner.single_timer_gen.wrapping_add(1);
            inner.single_active = false;
            inner.wake_busy = false;
            inner.wake_awaiting = false;
            inner.wake_timer_gen = inner.wake_timer_gen.wrapping_add(1);
            inner.seg = Seg::new();
        }
        self.set_voice_state("idle", None);
        self.broadcast_status();
    }

    fn handle_worker_text(&self, raw: &str) {
        let Ok(msg) = serde_json::from_str::<Value>(raw) else { return };
        match msg.get("type").and_then(|value| value.as_str()) {
            Some("hello") => {
                if let Some(rate) = sample_rate_of(&msg) {
                    self.lock().sample_rate = rate;
                }
            }
            Some("capture-started") => {
                {
                    let mut inner = self.lock();
                    inner.worker_mic_error = None;
                    // The browser's AudioContext can run at 44.1/48 kHz. Use the
                    // rate the worker reports so audio is resampled correctly.
                    if let Some(rate) = sample_rate_of(&msg) {
                        inner.sample_rate = rate;
                    }
                }
                self.broadcast_status();
            }
            Some("devices") => {
                let list: Vec<Value> = msg
                    .get("devices")
                    .and_then(|value| value.as_array())
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                let id = item
                                    .get("id")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string();
                                if id.is_empty() {
                                    return None;
                                }
                                let label = item
                                    .get("label")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string();
                                Some(json!({
                                    "id": id,
                                    "label": if label.is_empty() { id.clone() } else { label }
                                }))
                            })
                            .take(24)
                            .collect()
                    })
                    .unwrap_or_default();
                self.lock().mic_devices = list;
                self.broadcast_status();
            }
            Some("notice") => {
                let code = msg
                    .get("code")
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                    .unwrap_or("voice_notice");
                let message = msg
                    .get("message")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !message.is_empty() {
                    self.announce_error_once(code, &message, 4000);
                }
            }
            Some("error") => {
                let message = msg
                    .get("message")
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                    .unwrap_or("Microphone capture failed.")
                    .to_string();
                {
                    let mut inner = self.lock();
                    inner.ptt_timer_gen = inner.ptt_timer_gen.wrapping_add(1);
                    inner.ptt_active = false;
                    inner.ptt_chunks.clear();
                    inner.ptt_samples = 0;
                    inner.single_timer_gen = inner.single_timer_gen.wrapping_add(1);
                    inner.single_active = false;
                    inner.seg = Seg::new();
                    inner.wake_awaiting = false;
                    inner.wake_timer_gen = inner.wake_timer_gen.wrapping_add(1);
                    // Do not resend `capture: true` right away; wait for the next explicit
                    // action so a denied microphone does not cause a retry loop.
                    inner.capture_wanted = false;
                    inner.worker_mic_error = Some(message.clone());
                }
                self.set_voice_state("idle", None);
                self.announce_error_once("mic_error", &message, 1000);
                self.broadcast_status();
            }
            _ => {}
        }
    }

    /* ── Audio & voice activity detection ─────────────────────────────────── */

    fn handle_audio_chunk(&self, buffer: &[u8]) {
        if buffer.len() < 2 {
            return;
        }
        let count = buffer.len() / 2;
        let mut samples: Vec<f32> = Vec::with_capacity(count);
        for index in 0..count {
            let value = i16::from_le_bytes([buffer[index * 2], buffer[index * 2 + 1]]);
            samples.push(value as f32 / 32768.0);
        }
        let rate = self.lock().sample_rate;
        if rate != SAMPLE_RATE {
            samples = resample_linear(&samples, rate, SAMPLE_RATE);
        }

        let mut action = ChunkAction::None;
        let mut rearm_single_ms: Option<u64> = None;
        {
            let mut inner = self.lock();

            if inner.ptt_active {
                let length = samples.len();
                inner.ptt_chunks.push(samples);
                inner.ptt_samples += length;
                if inner.ptt_samples >= self.max_ptt_samples {
                    action = ChunkAction::FinishPtt;
                }
            } else {
                if !inner.single_active && !inner.wake_armed_cache {
                    return;
                }
                if !inner.single_active && (inner.playback_active || inner.wake_busy) {
                    if inner.seg.speech_started || !inner.seg.pre_roll.is_empty() {
                        inner.seg = Seg::new();
                    }
                    return;
                }

                let rms = rms_of(&samples);
                let sample_len = samples.len();

                if !inner.seg.speech_started {
                    inner.noise_floor = inner.noise_floor * 0.97 + rms * 0.03;
                    if rms < self.min_threshold.max(inner.noise_floor * 3.2) {
                        inner.seg.pre_roll.push_back(samples);
                        while inner.seg.pre_roll.len() > self.pre_roll_frames {
                            inner.seg.pre_roll.pop_front();
                        }
                        return;
                    }
                    inner.seg.speech_started = true;
                    let pre_roll: Vec<Vec<f32>> = inner.seg.pre_roll.drain(..).collect();
                    inner.seg.chunks = pre_roll;
                    inner.seg.chunks.push(samples);
                    inner.seg.samples = inner.seg.chunks.iter().map(|chunk| chunk.len()).sum();
                    inner.seg.speech_samples = sample_len;
                    inner.seg.silence_samples = 0;
                    if inner.single_active {
                        inner.single_timer_gen = inner.single_timer_gen.wrapping_add(1);
                    }
                } else {
                    inner.seg.chunks.push(samples);
                    inner.seg.samples += sample_len;
                    let threshold = self.min_threshold.max(inner.noise_floor * 3.2);
                    if rms >= threshold {
                        inner.seg.silence_samples = 0;
                        inner.seg.speech_samples += sample_len;
                    } else {
                        inner.seg.silence_samples += sample_len;
                    }
                }

                let single = inner.single_active;
                let hard_max = if single {
                    self.max_single_samples
                } else {
                    self.max_wake_samples
                };
                if inner.seg.silence_samples >= self.silence_samples || inner.seg.samples >= hard_max {
                    let collected = concat_chunks(&inner.seg.chunks, inner.seg.samples);
                    let speech_samples = inner.seg.speech_samples;
                    inner.seg = Seg::new();
                    if speech_samples < self.min_speech_samples {
                        if inner.single_active {
                            rearm_single_ms = Some(8000);
                        }
                    } else if single {
                        action = ChunkAction::FinishSingle(collected);
                    } else {
                        action = ChunkAction::Wake(collected);
                    }
                }
            }
        }

        if let Some(ms) = rearm_single_ms {
            self.arm_single_timer(ms);
        }
        match action {
            ChunkAction::None => {}
            ChunkAction::FinishPtt => self.finish_ptt(),
            ChunkAction::FinishSingle(collected) => self.finish_single(collected),
            ChunkAction::Wake(collected) => self.handle_wake_segment(collected),
        }
    }

    /* ── Timers ───────────────────────────────────────────────────────────── */

    fn clear_ptt_timer(&self) {
        let mut inner = self.lock();
        inner.ptt_timer_gen = inner.ptt_timer_gen.wrapping_add(1);
    }

    fn clear_single_timer(&self) {
        let mut inner = self.lock();
        inner.single_timer_gen = inner.single_timer_gen.wrapping_add(1);
    }

    fn arm_ptt_timer(&self) {
        let generation = {
            let mut inner = self.lock();
            inner.ptt_timer_gen = inner.ptt_timer_gen.wrapping_add(1);
            inner.ptt_timer_gen
        };
        let Some(service) = self.weak_arc() else { return };
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(MAX_PTT_MS)).await;
            let fire = {
                let inner = service.lock();
                inner.ptt_timer_gen == generation
                    && inner.ptt_active
                    && !service.stopped.load(Ordering::SeqCst)
            };
            if fire {
                service.finish_ptt();
            }
        });
    }

    fn arm_single_timer(&self, ms: u64) {
        let generation = {
            let mut inner = self.lock();
            inner.single_timer_gen = inner.single_timer_gen.wrapping_add(1);
            inner.single_timer_gen
        };
        let Some(service) = self.weak_arc() else { return };
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            let fire = {
                let inner = service.lock();
                inner.single_timer_gen == generation
                    && inner.single_active
                    && !service.stopped.load(Ordering::SeqCst)
            };
            if !fire {
                return;
            }
            let speech_started = service.lock().seg.speech_started;
            if speech_started {
                service.arm_single_timer(MAX_SINGLE_MS);
                return;
            }
            {
                let mut inner = service.lock();
                inner.single_active = false;
                inner.seg = Seg::new();
            }
            service.set_voice_state("idle", None);
            service.sync_capture();
            service.announce_error_once("no_speech", "I didn't hear anything, sir.", 1000);
            service.broadcast_status();
        });
    }

    fn arm_wake_timer(&self) {
        let generation = {
            let mut inner = self.lock();
            inner.wake_timer_gen = inner.wake_timer_gen.wrapping_add(1);
            inner.wake_timer_gen
        };
        let Some(service) = self.weak_arc() else { return };
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(WAKE_FOLLOWUP_MS)).await;
            {
                let mut inner = service.lock();
                if inner.wake_timer_gen != generation
                    || !inner.wake_awaiting
                    || service.stopped.load(Ordering::SeqCst)
                {
                    return;
                }
                inner.wake_awaiting = false;
                if !inner.ptt_active && !inner.single_active {
                    inner.seg = Seg::new();
                }
            }
            service.set_voice_state("idle", None);
            service.broadcast_status();
        });
    }

    fn reset_wake_awaiting(&self, silent: bool) {
        let was_awaiting = {
            let mut inner = self.lock();
            let was = inner.wake_awaiting;
            inner.wake_awaiting = false;
            inner.wake_timer_gen = inner.wake_timer_gen.wrapping_add(1);
            was
        };
        if was_awaiting && !silent {
            self.set_voice_state("idle", None);
        }
    }

    fn cancel_single_internal(&self) {
        let mut inner = self.lock();
        inner.single_timer_gen = inner.single_timer_gen.wrapping_add(1);
        inner.single_active = false;
        if !inner.ptt_active {
            inner.seg = Seg::new();
        }
    }

    /* ── Push-to-talk (global hotkey, held) ───────────────────────────────── */

    pub fn set_ptt(&self, active: bool) -> Value {
        let on = active;
        if on {
            if self.lock().ptt_active {
                return self.ok_health();
            }
            if !self.lock().worker_connected {
                return json!({
                    "ok": false,
                    "code": "voice_unavailable",
                    "error": VOICE_UNAVAILABLE_ERROR,
                });
            }
            if let Some(not_ready) = self.prepare_stt() {
                return not_ready;
            }
            self.cancel_single_internal();
            self.reset_wake_awaiting(true);
            {
                let mut inner = self.lock();
                inner.seg = Seg::new();
                inner.ptt_active = true;
                inner.ptt_chunks.clear();
                inner.ptt_samples = 0;
            }
            self.arm_ptt_timer();
            self.set_voice_state("listening", Some("ptt"));
            self.sync_capture();
            self.broadcast_status();
            return self.ok_health();
        }
        let was_active = self.lock().ptt_active;
        if was_active {
            self.finish_ptt();
        } else {
            self.sync_capture();
        }
        self.ok_health()
    }

    fn finish_ptt(&self) {
        self.clear_ptt_timer();
        let collected = {
            let mut inner = self.lock();
            if !inner.ptt_active {
                return;
            }
            inner.ptt_active = false;
            let collected = if inner.ptt_chunks.is_empty() {
                Vec::new()
            } else {
                concat_chunks(&inner.ptt_chunks, inner.ptt_samples)
            };
            inner.ptt_chunks.clear();
            inner.ptt_samples = 0;
            collected
        };
        self.sync_capture();
        if collected.len() < (0.2 * SAMPLE_RATE as f64).round() as usize {
            self.set_voice_state("idle", None);
            self.broadcast_status();
            return;
        }
        self.spawn_transcribe_command(collected, "ptt");
    }

    fn spawn_transcribe_command(&self, collected: Vec<f32>, mode: &'static str) {
        let Some(service) = self.weak_arc() else {
            self.set_voice_state("idle", None);
            self.broadcast_status();
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            self.set_voice_state("idle", None);
            self.broadcast_status();
            return;
        };
        handle.spawn(async move {
            let result = {
                let _gate = service.stt_gate.lock().await;
                service.stt.transcribe(collected, SAMPLE_RATE).await
            };
            match result {
                Ok(raw) => {
                    let text = clean_command(&normalize_transcript(&raw));
                    service.set_voice_state("idle", None);
                    if !text.is_empty() {
                        service.emit_command(&text, mode);
                    } else {
                        service.announce_error_once("no_speech", "I didn't catch that, sir.", 1200);
                    }
                }
                Err(error) => {
                    service.set_voice_state("idle", None);
                    let message = if error.is_empty() {
                        "Local speech recognition failed.".to_string()
                    } else {
                        error
                    };
                    service.announce_error_once("stt_unavailable", &message, 5000);
                }
            }
            service.sync_capture();
            service.broadcast_status();
        });
    }

    /* ── Tap-to-talk (orb click, one utterance) ───────────────────────────── */

    pub fn toggle_single(&self) -> Value {
        if self.lock().single_active {
            self.cancel_single_internal();
            self.set_voice_state("idle", None);
            self.sync_capture();
            self.broadcast_status();
            let mut payload = self.ok_health();
            if let Value::Object(ref mut map) = payload {
                map.insert("cancelled".to_string(), json!(true));
            }
            return payload;
        }
        if self.lock().ptt_active {
            return json!({
                "ok": false,
                "code": "ptt_active",
                "error": "Push-to-talk is held down. Release the hotkey first.",
            });
        }
        if !self.lock().worker_connected {
            return json!({
                "ok": false,
                "code": "voice_unavailable",
                "error": VOICE_UNAVAILABLE_ERROR,
            });
        }
        if let Some(not_ready) = self.prepare_stt() {
            return not_ready;
        }
        self.reset_wake_awaiting(true);
        {
            let mut inner = self.lock();
            inner.seg = Seg::new();
            inner.single_active = true;
        }
        self.set_voice_state("listening", Some("single"));
        self.sync_capture();
        self.arm_single_timer(SINGLE_NO_SPEECH_MS);
        self.broadcast_status();
        self.ok_health()
    }

    fn finish_single(&self, collected: Vec<f32>) {
        self.clear_single_timer();
        {
            let mut inner = self.lock();
            inner.single_active = false;
        }
        self.sync_capture();
        self.spawn_transcribe_command(collected, "single");
    }

    /* ── Cancel (HUD stop button, barge-in cleanup) ───────────────────────── */

    pub fn cancel(&self) -> Value {
        let was_active = {
            let inner = self.lock();
            inner.ptt_active || inner.single_active || inner.wake_awaiting
        };
        {
            let mut inner = self.lock();
            inner.ptt_timer_gen = inner.ptt_timer_gen.wrapping_add(1);
            inner.ptt_active = false;
            inner.ptt_chunks.clear();
            inner.ptt_samples = 0;
            inner.single_timer_gen = inner.single_timer_gen.wrapping_add(1);
            inner.single_active = false;
            inner.wake_awaiting = false;
            inner.wake_timer_gen = inner.wake_timer_gen.wrapping_add(1);
            inner.seg = Seg::new();
        }
        self.set_voice_state("idle", None);
        self.sync_capture();
        self.broadcast_status();
        let mut payload = self.ok_health();
        if let Value::Object(ref mut map) = payload {
            map.insert("wasActive".to_string(), json!(was_active));
        }
        payload
    }

    /* ── Wake word (hands-free local listening) ───────────────────────────── */

    fn handle_wake_segment(&self, samples: Vec<f32>) {
        {
            let mut inner = self.lock();
            if inner.wake_busy {
                return;
            }
            inner.wake_busy = true;
        }
        let Some(service) = self.weak_arc() else {
            self.lock().wake_busy = false;
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            self.lock().wake_busy = false;
            return;
        };
        handle.spawn(async move {
            let result = {
                let _gate = service.stt_gate.lock().await;
                service.stt.transcribe(samples, SAMPLE_RATE).await
            };
            let raw_text = match result {
                Ok(raw) => raw,
                Err(error) => {
                    service.lock().wake_busy = false;
                    let message = if error.is_empty() {
                        "Local speech recognition failed.".to_string()
                    } else {
                        error
                    };
                    service.announce_error_once("stt_unavailable", &message, 5000);
                    let awaiting = service.lock().wake_awaiting;
                    if awaiting {
                        {
                            let mut inner = service.lock();
                            inner.wake_awaiting = false;
                            inner.wake_timer_gen = inner.wake_timer_gen.wrapping_add(1);
                        }
                        service.set_voice_state("idle", None);
                    }
                    service.broadcast_status();
                    return;
                }
            };
            service.lock().wake_busy = false;
            let text = clean_command(&normalize_transcript(&raw_text));
            if text.is_empty() {
                let awaiting = service.lock().wake_awaiting;
                if awaiting {
                    service.arm_wake_timer();
                }
                service.broadcast_status();
                return;
            }
            let settings = get_full_settings(&service.ctx.db);
            let wake_word = if settings.wake_word.trim().is_empty() {
                "Jarvis".to_string()
            } else {
                settings.wake_word.clone()
            };
            let matched = find_wake_word(&text, &wake_word).is_some();
            let was_awaiting = service.lock().wake_awaiting;
            if !matched && !was_awaiting {
                service.broadcast_status();
                return;
            }
            let command = clean_command(&strip_wake_word(&text, &wake_word));
            if command.is_empty() {
                service.lock().wake_awaiting = true;
                service.arm_wake_timer();
                service.set_voice_state("listening", Some("wake"));
                service.broadcast_status();
                return;
            }
            service.reset_wake_awaiting(true);
            service.set_voice_state("idle", None);
            let mode = if matched { "wake" } else { "wake-followup" };
            service.emit_command(&command, mode);
            service.sync_capture();
            service.broadcast_status();
        });
    }

    /* ── Playback flag from the HUD ───────────────────────────────────────── */

    pub fn set_playback(&self, active: bool) {
        let next = active;
        let changed = {
            let mut inner = self.lock();
            if inner.playback_active == next {
                false
            } else {
                inner.playback_active = next;
                if !inner.ptt_active && !inner.single_active {
                    inner.seg = Seg::new();
                }
                true
            }
        };
        if changed {
            self.broadcast_status();
        }
    }

    /* ── Settings changes ─────────────────────────────────────────────────── */

    pub fn notify_settings_changed(&self) {
        let settings = get_full_settings(&self.ctx.db);
        let armed = settings.wake_enabled;
        let mic_id = settings.mic_device_id.clone();
        let (changed, connected, mic_changed, tx, armed_now) = {
            let mut inner = self.lock();
            let changed = armed != inner.wake_armed_cache;
            inner.wake_armed_cache = armed;
            let mic_changed = mic_id != inner.mic_device_id;
            inner.mic_device_id = mic_id.clone();
            (
                changed,
                inner.worker_connected,
                mic_changed,
                inner.worker_tx.clone(),
                inner.wake_armed_cache,
            )
        };
        if !armed {
            self.reset_wake_awaiting(false);
            let mut inner = self.lock();
            if !inner.ptt_active && !inner.single_active {
                inner.seg = Seg::new();
            }
        } else if connected {
            self.prime_stt();
        }
        if mic_changed && connected {
            if let Some(tx) = tx {
                let _ = tx.send(Outbound::Text(
                    json!({ "type": "state", "wakeArmed": armed_now, "micDeviceId": mic_id }).to_string(),
                ));
            }
        }
        if changed || connected {
            self.sync_capture();
        }
        self.broadcast_status();
    }

    /// Public health snapshot (`voiceHealth()` in the Node backend).
    pub fn status(&self) -> Value {
        self.health()
    }

    /// Speech model snapshot for the setup check.
    pub fn stt_status(&self) -> Value {
        self.stt.status()
    }

    /// Start (or retry) loading the local speech model from the setup check.
    /// `force` deletes the cached model first so a broken download is replaced.
    pub async fn ensure_stt(&self, force: bool) -> Value {
        if force {
            self.stt.remove_model_file();
        }
        self.stt.mark_loading();
        self.broadcast_status();
        let result = self.stt.ensure().await;
        self.broadcast_status();
        match result {
            Ok(()) => json!({ "ok": true, "status": self.stt.status() }),
            Err(error) => json!({ "ok": false, "error": error, "status": self.stt.status() }),
        }
    }

    /// Stop timers, close the capture socket and reset voice state on shutdown.
    pub fn close(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let tx = {
            let mut inner = self.lock();
            inner.ptt_timer_gen = inner.ptt_timer_gen.wrapping_add(1);
            inner.single_timer_gen = inner.single_timer_gen.wrapping_add(1);
            inner.wake_timer_gen = inner.wake_timer_gen.wrapping_add(1);
            inner.ptt_active = false;
            inner.single_active = false;
            inner.wake_awaiting = false;
            inner.wake_busy = false;
            inner.ptt_chunks.clear();
            inner.ptt_samples = 0;
            let tx = inner.worker_tx.take();
            inner.worker_connected = false;
            inner.capture_wanted = false;
            tx
        };
        if let Some(tx) = tx {
            let _ = tx.send(Outbound::Close(1001, "shutdown".to_string()));
        }
    }

    /* ── /voice WebSocket (hidden capture worker) ─────────────────────────── */

    pub async fn handle_socket(self: Arc<Self>, socket: WebSocket) {
        let (mut sink, mut stream) = socket.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<Outbound>();
        let worker_id = self.attach_worker(tx);

        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    let Some(outbound) = outbound else { break };
                    match outbound {
                        Outbound::Text(text) => {
                            if sink.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                        Outbound::Close(code, reason) => {
                            let _ = sink
                                .send(Message::Close(Some(CloseFrame { code, reason: reason.into() })))
                                .await;
                            break;
                        }
                    }
                }
                incoming = stream.next() => {
                    match incoming {
                        Some(Ok(Message::Binary(bytes))) => self.handle_audio_chunk(&bytes),
                        Some(Ok(Message::Text(text))) => self.handle_worker_text(text.as_str()),
                        Some(Ok(Message::Ping(payload))) => {
                            let _ = sink.send(Message::Pong(payload)).await;
                        }
                        Some(Ok(Message::Close(_))) | None => break,
                        Some(Ok(_)) => {}
                        Some(Err(_)) => break,
                    }
                }
            }
        }
        self.handle_worker_gone(worker_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn temp_service() -> (Arc<VoiceService>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("jarvis-voice-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = Config {
            data_dir: dir.clone(),
            screenshots_dir: dir.join("screenshots"),
            models_dir: dir.join("models"),
            db_path: dir.join("jarvis.sqlite"),
            port: 8787,
            host: "127.0.0.1".to_string(),
            extra_origins: Vec::new(),
            is_windows: cfg!(windows),
            is_mac: cfg!(target_os = "macos"),
            is_linux: cfg!(target_os = "linux"),
        };
        let ctx = crate::Ctx::new(config).unwrap();
        (VoiceService::new(&ctx), dir)
    }

    fn tone_chunk(amplitude: f32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(2048);
        for index in 0..1024 {
            let sample = (2.0 * std::f32::consts::PI * 440.0 * index as f32 / 16000.0).sin() * amplitude;
            let value = (sample * 32767.0) as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn silence_chunk() -> Vec<u8> {
        vec![0u8; 2048]
    }

    #[test]
    fn finds_and_strips_wake_word_variants() {
        assert!(find_wake_word("Jarvis, what time is it?", "Jarvis").is_some());
        assert!(find_wake_word("Hey Jervis what time is it", "Jarvis").is_some());
        assert!(find_wake_word("javis open firefox", "Jarvis").is_some());
        assert!(find_wake_word("hello there", "Jarvis").is_none());
        assert!(find_wake_word("Ok, computer do it", "computer").is_some());

        assert_eq!(strip_wake_word("Jarvis, what time is it?", "Jarvis"), "what time is it?");
        assert_eq!(strip_wake_word("Hey Jarvis open notepad", "Jarvis"), "open notepad");
        assert_eq!(strip_wake_word("okay jarvis.", "Jarvis"), "");
        assert_eq!(strip_wake_word("computer open firefox", "computer"), "open firefox");
        assert_eq!(strip_wake_word("what time is it?", "Jarvis"), "what time is it?");
    }

    #[test]
    fn cleans_and_normalizes_transcripts() {
        assert_eq!(clean_command("  , what time is it? "), "what time is it?");
        assert_eq!(clean_command(" ... "), "");
        assert_eq!(clean_command("what  time   is it"), "what time is it");
        assert_eq!(normalize_transcript("[BLANK_AUDIO]"), "");
        assert_eq!(normalize_transcript("Jarvis [noise] open it"), "Jarvis open it");
        assert_eq!(clean_command(&normalize_transcript("[BLANK_AUDIO]")), "");
    }

    #[test]
    fn set_ptt_and_toggle_require_worker() {
        let (service, dir) = temp_service();
        let result = service.set_ptt(true);
        assert_eq!(result["ok"], false);
        assert_eq!(result["code"], "voice_unavailable");
        let result = service.toggle_single();
        assert_eq!(result["ok"], false);
        assert_eq!(result["code"], "voice_unavailable");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(not(feature = "stt"))]
    #[test]
    fn set_ptt_reports_stt_unavailable_without_stt_feature() {
        let (service, dir) = temp_service();
        service.lock().worker_connected = true;
        let result = service.toggle_single();
        assert_eq!(result["ok"], false);
        assert_eq!(result["code"], "stt_unavailable");
        assert!(result["error"].as_str().unwrap().contains("not enabled"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn playback_pauses_wake_detection() {
        let (service, dir) = temp_service();
        {
            let mut inner = service.lock();
            inner.worker_connected = true;
            inner.wake_armed_cache = true;
            inner.playback_active = true;
        }
        service.handle_audio_chunk(&tone_chunk(0.3));
        {
            let inner = service.lock();
            assert!(!inner.seg.speech_started);
            assert!(inner.seg.chunks.is_empty());
            assert!(inner.seg.pre_roll.is_empty());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mic_error_resets_state_and_reports_once() {
        let (service, dir) = temp_service();
        let mut rx = service.ctx.events.subscribe();
        {
            let mut inner = service.lock();
            inner.worker_connected = true;
            inner.capture_wanted = true;
            inner.ptt_active = true;
            inner.voice_state = "listening".to_string();
            inner.voice_mode = Some("ptt".to_string());
        }
        service.handle_worker_text(
            r#"{"type":"error","code":"mic_denied","message":"Microphone access was denied."}"#,
        );
        {
            let inner = service.lock();
            assert!(!inner.ptt_active);
            assert!(!inner.capture_wanted);
            assert_eq!(inner.worker_mic_error.as_deref(), Some("Microphone access was denied."));
            assert_eq!(inner.voice_state, "idle");
        }
        let mut saw_error = false;
        let mut saw_idle = false;
        while let Ok(message) = rx.try_recv() {
            if let Ok(value) = serde_json::from_str::<Value>(&message) {
                if value["type"] == "voice_error" && value["code"] == "mic_error" {
                    saw_error = true;
                }
                if value["type"] == "voice_state" && value["state"] == "idle" {
                    saw_idle = true;
                }
            }
        }
        assert!(saw_error);
        assert!(saw_idle);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ptt_transcript_command_builder() {
        // A one-phrase wake command is stripped into a plain command.
        let command = clean_command(&strip_wake_word("Jarvis, what time is it?", "Jarvis"));
        assert_eq!(command, "what time is it?");
        let bare = clean_command(&strip_wake_word("Jarvis.", "Jarvis"));
        assert!(bare.is_empty());
    }

    #[cfg(not(feature = "stt"))]
    #[tokio::test]
    async fn single_mode_finalizes_utterance_after_silence() {
        let (service, dir) = temp_service();
        let mut rx = service.ctx.events.subscribe();
        {
            let mut inner = service.lock();
            inner.worker_connected = true;
            inner.single_active = true;
        }
        service.set_voice_state("listening", Some("single"));
        // Drain the listening broadcast.
        while rx.try_recv().is_ok() {}

        for _ in 0..4 {
            service.handle_audio_chunk(&tone_chunk(0.2));
        }
        {
            let inner = service.lock();
            assert!(inner.seg.speech_started);
            assert_eq!(inner.seg.speech_samples, 4 * 1024);
            assert!(inner.single_active);
        }
        let silence_chunks = (service.silence_samples + 1023) / 1024;
        for _ in 0..silence_chunks {
            service.handle_audio_chunk(&silence_chunk());
        }
        assert!(!service.lock().single_active, "single mode should finish after silence");

        // The transcription task (no STT feature) sets the voice state back to idle.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        let mut saw_idle = false;
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(100), rx.recv()).await {
                Ok(Ok(message)) => {
                    if let Ok(value) = serde_json::from_str::<Value>(&message) {
                        if value["type"] == "voice_state" && value["state"] == "idle" {
                            saw_idle = true;
                            break;
                        }
                    }
                }
                _ => {
                    if service.lock().voice_state == "idle" {
                        saw_idle = true;
                        break;
                    }
                }
            }
        }
        assert!(saw_idle, "voice_state idle was not broadcast");
        assert_eq!(service.lock().voice_state, "idle");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(not(feature = "stt"))]
    #[tokio::test]
    async fn ptt_stops_at_max_duration() {
        let (service, dir) = temp_service();
        {
            let mut inner = service.lock();
            inner.worker_connected = true;
            inner.ptt_active = true;
            inner.voice_state = "listening".to_string();
            inner.voice_mode = Some("ptt".to_string());
        }
        let chunks = (service.max_ptt_samples + 1023) / 1024;
        for _ in 0..chunks {
            service.handle_audio_chunk(&tone_chunk(0.2));
        }
        let inner = service.lock();
        assert!(!inner.ptt_active, "push-to-talk must stop at the 30 s limit");
        assert_eq!(inner.ptt_samples, 0);
        drop(inner);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(not(feature = "stt"))]
    #[tokio::test]
    async fn short_speech_does_not_emit_command() {
        let (service, dir) = temp_service();
        {
            let mut inner = service.lock();
            inner.worker_connected = true;
            inner.single_active = true;
        }
        // One tiny tone frame (< 220 ms of speech) followed by silence: segment is dropped,
        // single mode stays active and re-arms its timer.
        service.handle_audio_chunk(&tone_chunk(0.2));
        let silence_chunks = (service.silence_samples + 1023) / 1024;
        for _ in 0..silence_chunks {
            service.handle_audio_chunk(&silence_chunk());
        }
        let inner = service.lock();
        assert!(inner.single_active);
        assert!(!inner.seg.speech_started);
        assert_eq!(inner.seg.samples, 0);
        drop(inner);
        let _ = std::fs::remove_dir_all(dir);
    }
}
