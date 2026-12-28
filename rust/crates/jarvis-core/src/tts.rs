//! Fish Audio streaming TTS sessions — port of `backend/src/services/tts.js`.
//!
//! Long replies are split into parts that are requested from Fish Audio in
//! parallel. The first part is kept short so audio starts sooner; later parts
//! are joined into one continuous MP3 stream at `GET /api/tts/stream/:id`
//! (their ID3 tags are stripped). Closing the response or cancelling the
//! session aborts every upstream request that belongs to it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::response::{IntoResponse, Response};
use axum::Json;
use bytes::Bytes;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::{mpsc, Notify};
use tokio::task::AbortHandle;

use crate::activity::log_activity_meta;
use crate::settings::get_full_settings;
use crate::text::{sanitize_spoken_text, split_speech_parts, truncate_speech};
use crate::util::uuid_v4;
use crate::Ctx;

const FISH_TTS_URL_DEFAULT: &str = "https://api.fish.audio/v1/tts";
const SESSION_TTL: Duration = Duration::from_secs(2 * 60);
const FINISHED_TTL: Duration = Duration::from_secs(60);
const HEADER_TIMEOUT_DEFAULT_MS: u64 = 90_000;

#[derive(Clone, Debug)]
pub struct TtsError {
    pub status: u16,
    pub code: String,
    pub error: String,
}

#[derive(Clone, Debug)]
struct PartError {
    status: u16,
    code: String,
    error: String,
    meta: Value,
}

#[derive(Clone, Debug)]
struct Failure {
    index: usize,
    code: String,
    error: String,
}

struct PartShared {
    ready: Mutex<Option<Result<(), PartError>>>,
    notify: Notify,
    abort: Mutex<Option<AbortHandle>>,
    cancelled: AtomicBool,
}

impl PartShared {
    fn new() -> Arc<Self> {
        Arc::new(PartShared {
            ready: Mutex::new(None),
            notify: Notify::new(),
            abort: Mutex::new(None),
            cancelled: AtomicBool::new(false),
        })
    }

    fn set_ready(&self, value: Result<(), PartError>) {
        if let Ok(mut guard) = self.ready.lock() {
            *guard = Some(value);
        }
        self.notify.notify_waiters();
    }
}

struct Part {
    index: usize,
    text: String,
    shared: Arc<PartShared>,
    rx: Mutex<Option<mpsc::Receiver<Result<Bytes, std::io::Error>>>>,
}

struct Session {
    id: String,
    parts: Vec<Part>,
    model: String,
    used: AtomicBool,
    closed: AtomicBool,
    state: Mutex<&'static str>,
    created_at: Instant,
    finished_at: Mutex<Option<Instant>>,
    failure: Mutex<Option<Failure>>,
}

fn fish_tts_url() -> String {
    std::env::var("FISH_API_URL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| FISH_TTS_URL_DEFAULT.to_string())
}

fn header_timeout() -> Duration {
    let ms = std::env::var("FISH_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(HEADER_TIMEOUT_DEFAULT_MS as i64);
    Duration::from_millis(ms as u64)
}

fn parse_fish_error(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(data) => {
            let picked = data
                .get("message")
                .and_then(|v| v.as_str())
                .or_else(|| data.get("detail").and_then(|v| v.as_str()))
                .or_else(|| data.get("error").and_then(|v| v.as_str()))
                .unwrap_or(text);
            picked.trim().to_string()
        }
        Err(_) => text.trim().to_string(),
    }
}

fn fish_error_for_status(status: u16, detail: &str, fish_code: &str, required_scope: &str) -> PartError {
    let detail_short: String = detail.chars().take(200).collect();
    let upstream_short: String = detail.chars().take(160).collect();
    let make = |status: u16, code: &str, error: String| PartError {
        status,
        code: code.to_string(),
        error,
        meta: json!({
            "fishCode": if fish_code.is_empty() { Value::Null } else { json!(fish_code) },
            "requiredScope": if required_scope.is_empty() { Value::Null } else { json!(required_scope) },
        }),
    };
    if status == 403 && fish_code == "insufficient_scope" {
        let scope = if required_scope.is_empty() { "tts:write" } else { required_scope };
        return make(
            502,
            "fish_scope",
            format!(
                "Fish Audio key is valid but lacks the {scope} permission. Add {scope} to the key at fish.audio → API keys, or use a Classic key."
            ),
        );
    }
    if status == 401 {
        return make(502, "fish_auth", "Fish Audio rejected the API key. Check the key in Settings or .env.".into());
    }
    if status == 402 {
        if fish_code == "api_key_spend_limit_exceeded" {
            return make(
                502,
                "fish_spend_limit",
                "Fish Audio key reached its spend limit. Raise or reset the limit at fish.audio → API keys.".into(),
            );
        }
        return make(
            502,
            "fish_credit",
            "Fish Audio credit is exhausted for this account. On a zero balance, use the free s3-pro-free model.".into(),
        );
    }
    if status == 403 {
        return make(
            502,
            "fish_forbidden",
            "Fish Audio denied this request (403). Check the key permissions at fish.audio → API keys.".into(),
        );
    }
    if status == 429 {
        let busy = fish_code == "concurrency_exceeded";
        return make(
            502,
            "fish_rate_limit",
            if busy {
                "Fish Audio is busy for this account (concurrency limit). Try again in a moment.".to_string()
            } else {
                "Fish Audio is rate limiting requests. Try again in a moment.".to_string()
            },
        );
    }
    if matches!(status, 400 | 404 | 422) {
        return make(
            502,
            "fish_request",
            format!("Fish Audio could not synthesize that voice request. {detail_short}").trim().to_string(),
        );
    }
    make(
        502,
        "fish_upstream",
        format!("Fish Audio returned an error ({status}). {upstream_short}").trim().to_string(),
    )
}

/// Strip leading ID3v2 tags from an MP3 part. Each Fish Audio response starts
/// with its own tag; later parts must join the previous MP3 frames without it.
/// Bytes pass through as they arrive once the tag is skipped.
pub(crate) struct Id3Stripper {
    pending: Vec<u8>,
    drop_bytes: usize,
    done: bool,
}

impl Id3Stripper {
    pub fn new() -> Self {
        Id3Stripper {
            pending: Vec::new(),
            drop_bytes: 0,
            done: false,
        }
    }

    pub fn process(&mut self, chunk: &[u8]) -> Vec<u8> {
        if self.done {
            return chunk.to_vec();
        }
        let mut out: Vec<u8> = Vec::new();
        let mut data: Vec<u8> = chunk.to_vec();
        if self.drop_bytes > 0 {
            let drop = self.drop_bytes.min(data.len());
            self.drop_bytes -= drop;
            data.drain(..drop);
            if data.is_empty() {
                return out;
            }
        }
        if !self.pending.is_empty() {
            let mut merged = std::mem::take(&mut self.pending);
            merged.extend_from_slice(&data);
            data = merged;
        }
        loop {
            if data.is_empty() {
                break;
            }
            if data.len() < 3 {
                self.pending = data;
                break;
            }
            if &data[..3] != b"ID3" {
                self.done = true;
                out.extend_from_slice(&data);
                break;
            }
            if data.len() < 10 {
                self.pending = data;
                break;
            }
            let flags = data[5];
            let size = (((data[6] & 0x7f) as usize) << 21)
                | (((data[7] & 0x7f) as usize) << 14)
                | (((data[8] & 0x7f) as usize) << 7)
                | ((data[9] & 0x7f) as usize);
            let total = 10 + size + if flags & 0x10 != 0 { 10 } else { 0 };
            if total > 16 * 1024 * 1024 {
                self.done = true;
                out.extend_from_slice(&data);
                break;
            }
            if data.len() >= total {
                data.drain(..total);
                continue;
            }
            self.drop_bytes = total - data.len();
            break;
        }
        out
    }

    pub fn flush(&mut self) -> Vec<u8> {
        let pending = std::mem::take(&mut self.pending);
        if !self.done {
            pending
        } else {
            Vec::new()
        }
    }
}

impl Default for Id3Stripper {
    fn default() -> Self {
        Self::new()
    }
}

/// Fish Audio streaming session manager.
#[derive(Clone)]
pub struct TtsManager {
    ctx: Ctx,
    sessions: Arc<Mutex<HashMap<String, Arc<Session>>>>,
    client: reqwest::Client,
}

impl TtsManager {
    pub fn new(ctx: &Ctx) -> Arc<Self> {
        let client = reqwest::Client::builder()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Arc::new(TtsManager {
            ctx: ctx.clone(),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            client,
        })
    }

    /// Same keys as `ttsStatus()` in the Node backend.
    pub fn status(&self) -> Value {
        let settings = get_full_settings(&self.ctx.db);
        let configured = !settings.fish_api_key.trim().is_empty();
        json!({
            "configured": configured,
            "enabled": settings.tts_enabled,
            "provider": "fish-audio",
            "streaming": true,
            "model": if settings.fish_model.is_empty() { "s3-pro-free".to_string() } else { settings.fish_model.clone() },
            "voiceId": settings.fish_voice_id,
            "keySource": if configured { json!("configured") } else { Value::Null },
        })
    }

    fn voice_error(&self, error: &TtsError, meta: Value) {
        let mut payload = serde_json::Map::new();
        payload.insert("code".into(), json!(error.code));
        if let Value::Object(extra) = meta {
            for (key, value) in extra {
                if !value.is_null() {
                    payload.insert(key, value);
                }
            }
        }
        log_activity_meta(
            &self.ctx,
            "voice",
            "Fish Audio unavailable",
            &error.error,
            "error",
            Value::Object(payload),
        );
    }

    fn prune(&self) {
        let Ok(mut sessions) = self.sessions.lock() else { return };
        let now = Instant::now();
        let mut remove: Vec<String> = Vec::new();
        for (id, session) in sessions.iter() {
            let finished = session.finished_at.lock().ok().and_then(|g| *g);
            if let Some(at) = finished {
                if now.duration_since(at) > FINISHED_TTL {
                    remove.push(id.clone());
                }
            } else if !session.used.load(Ordering::SeqCst)
                && now.duration_since(session.created_at) > SESSION_TTL
            {
                session.closed.store(true, Ordering::SeqCst);
                abort_parts(session);
                remove.push(id.clone());
            }
        }
        for id in remove {
            sessions.remove(&id);
        }
    }

    fn abort_session(&self, session: &Arc<Session>) {
        session.closed.store(true, Ordering::SeqCst);
        abort_parts(session);
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(&session.id);
        }
    }

    /// Start a Fish Audio streaming synthesis session.
    pub async fn create_speech_session(&self, text: &str, _message_id: Option<&str>) -> Result<Value, TtsError> {
        self.prune();
        let settings = get_full_settings(&self.ctx.db);
        if !settings.tts_enabled {
            return Err(TtsError {
                status: 400,
                code: "tts_disabled".into(),
                error: "Voice replies are turned off in Settings.".into(),
            });
        }
        let spoken = truncate_speech(&sanitize_spoken_text(text), 2200);
        let spoken = spoken.trim().to_string();
        if spoken.is_empty() {
            return Err(TtsError {
                status: 400,
                code: "empty_text".into(),
                error: "There is no text to speak.".into(),
            });
        }
        if settings.fish_api_key.trim().is_empty() {
            let error = TtsError {
                status: 503,
                code: "fish_key_missing".into(),
                error: "Fish Audio API key is missing. Add FISH_API_KEY to .env, or enter it in Settings, Voice.".into(),
            };
            self.voice_error(&error, json!({}));
            return Err(error);
        }

        let model = if settings.fish_model.is_empty() {
            "s3-pro-free".to_string()
        } else {
            settings.fish_model.clone()
        };
        let voice_id = settings.fish_voice_id.clone();
        let part_texts = split_speech_parts(&spoken, 110, 280);
        if part_texts.is_empty() {
            return Err(TtsError {
                status: 400,
                code: "empty_text".into(),
                error: "There is no text to speak.".into(),
            });
        }

        let url = fish_tts_url();
        let timeout = header_timeout();
        let mut parts: Vec<Part> = Vec::with_capacity(part_texts.len());
        for (index, part_text) in part_texts.iter().enumerate() {
            let shared = PartShared::new();
            let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
            let client = self.client.clone();
            let shared_task = shared.clone();
            let api_key = settings.fish_api_key.clone();
            let model_task = model.clone();
            let voice_task = voice_id.clone();
            let url_task = url.clone();
            let text_task = part_text.clone();
            let handle = tokio::spawn(async move {
                fetch_fish_part(
                    client,
                    url_task,
                    api_key,
                    model_task,
                    voice_task,
                    text_task,
                    timeout,
                    shared_task,
                    tx,
                )
                .await;
            });
            if let Ok(mut slot) = shared.abort.lock() {
                *slot = Some(handle.abort_handle());
            }
            parts.push(Part {
                index,
                text: part_text.clone(),
                shared,
                rx: Mutex::new(Some(rx)),
            });
        }

        // Wait only for the first part. The others are already in flight.
        let first_ready = wait_part_ready(&parts[0].shared).await;
        if let Err(part_error) = first_ready {
            abort_all_parts(&parts);
            let error = TtsError {
                status: part_error.status,
                code: part_error.code.clone(),
                error: part_error.error.clone(),
            };
            self.voice_error(&error, part_error.meta.clone());
            return Err(error);
        }

        let id = uuid_v4();
        let session = Arc::new(Session {
            id: id.clone(),
            parts,
            model: model.clone(),
            used: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            state: Mutex::new("ready"),
            created_at: Instant::now(),
            finished_at: Mutex::new(None),
            failure: Mutex::new(None),
        });
        let part_count = session.parts.len();
        let part_list: Vec<Value> = session
            .parts
            .iter()
            .map(|part| json!({ "index": part.index, "text": part.text }))
            .collect();
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.insert(id.clone(), session);
        }

        let detail = if part_count > 1 {
            format!("Fish Audio · {model} · {part_count} parts · streaming MP3")
        } else {
            format!("Fish Audio · {model} · streaming MP3")
        };
        log_activity_meta(
            &self.ctx,
            "voice",
            "Voice stream ready",
            &detail,
            "info",
            json!({ "sessionId": id, "model": model, "parts": part_count }),
        );

        Ok(json!({
            "id": id,
            "streamUrl": format!("/api/tts/stream/{id}"),
            "format": "mp3",
            "provider": "fish-audio",
            "model": model,
            "partCount": part_count,
            "parts": part_list,
        }))
    }

    /// Abort a session and every Fish Audio request that belongs to it.
    pub fn cancel_session(&self, id: &str) -> bool {
        self.prune();
        let session = self
            .sessions
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(id).cloned());
        match session {
            Some(session) => {
                self.abort_session(&session);
                true
            }
            None => false,
        }
    }

    /// Playback status for a session, used by the HUD to detect a failed later part.
    pub async fn session_status(&self, id: &str) -> Option<Value> {
        self.prune();
        let session = self
            .sessions
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(id).cloned())?;
        let closed = session.closed.load(Ordering::SeqCst);
        let state = if closed {
            "aborted".to_string()
        } else {
            session.state.lock().map(|s| s.to_string()).unwrap_or_else(|_| "ready".into())
        };
        let failure = session.failure.lock().ok().and_then(|f| f.clone());
        Some(json!({
            "id": id,
            "state": state,
            "partCount": session.parts.len(),
            "failedAt": failure.as_ref().map(|f| f.index),
            "error": failure.as_ref().map(|f| f.error.clone()),
        }))
    }

    /// Pipe a prepared session into an HTTP response. One session = one playback.
    pub async fn consume_speech_session(self: Arc<Self>, id: String) -> Response {
        self.prune();
        let session = self
            .sessions
            .lock()
            .ok()
            .and_then(|sessions| sessions.get(&id).cloned());
        let Some(session) = session else {
            return (
                axum::http::StatusCode::NOT_FOUND,
                Json(json!({ "error": "Voice stream not found or expired.", "code": "stream_not_found" })),
            )
                .into_response();
        };
        if session.used.swap(true, Ordering::SeqCst) {
            return (
                axum::http::StatusCode::CONFLICT,
                Json(json!({ "error": "This voice stream was already played.", "code": "stream_used" })),
            )
                .into_response();
        }
        if let Ok(mut state) = session.state.lock() {
            *state = "streaming";
        }

        let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(8);
        let manager = self.clone();
        let producer_session = session.clone();
        tokio::spawn(async move {
            manager.produce_stream(producer_session, tx).await;
        });

        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        let body = Body::from_stream(stream);
        let mut response = Response::new(body);
        let headers = response.headers_mut();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("audio/mpeg"),
        );
        headers.insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        );
        headers.insert(
            "X-Content-Type-Options",
            axum::http::HeaderValue::from_static("nosniff"),
        );
        headers.insert("X-Voice-Provider", axum::http::HeaderValue::from_static("fish-audio"));
        if let Ok(value) = axum::http::HeaderValue::from_str(&session.model) {
            headers.insert("X-Voice-Model", value);
        }
        if let Ok(value) = axum::http::HeaderValue::from_str(&session.parts.len().to_string()) {
            headers.insert("X-Voice-Parts", value);
        }
        response
    }

    async fn produce_stream(
        self: Arc<Self>,
        session: Arc<Session>,
        tx: mpsc::Sender<Result<Bytes, std::io::Error>>,
    ) {
        let mut failure: Option<Failure> = None;
        for part in &session.parts {
            if session.closed.load(Ordering::SeqCst) {
                break;
            }
            // Wait for this part's response headers.
            let ready = wait_part_ready_or_closed(&part.shared, &tx).await;
            let ready = match ready {
                Some(value) => value,
                None => {
                    self.abort_session(&session);
                    return;
                }
            };
            if session.closed.load(Ordering::SeqCst) {
                break;
            }
            if let Err(part_error) = ready {
                failure = Some(Failure {
                    index: part.index,
                    code: if part_error.code.is_empty() { "fish_upstream".into() } else { part_error.code },
                    error: if part_error.error.is_empty() {
                        "Fish Audio is unavailable.".into()
                    } else {
                        part_error.error
                    },
                });
                break;
            }
            let receiver = part.rx.lock().ok().and_then(|mut guard| guard.take());
            let Some(mut receiver) = receiver else {
                failure = Some(Failure {
                    index: part.index,
                    code: "fish_empty_stream".into(),
                    error: "Fish Audio returned an empty audio stream.".into(),
                });
                break;
            };
            let mut stripper = if part.index == 0 {
                None
            } else {
                Some(Id3Stripper::new())
            };
            let mut stream_error = false;
            loop {
                let next = tokio::select! {
                    item = receiver.recv() => item,
                    _ = tx.closed() => {
                        self.abort_session(&session);
                        return;
                    }
                };
                let Some(item) = next else { break };
                if session.closed.load(Ordering::SeqCst) {
                    return;
                }
                match item {
                    Ok(chunk) => {
                        let out = match stripper.as_mut() {
                            Some(stripper) => stripper.process(&chunk),
                            None => chunk.to_vec(),
                        };
                        if !out.is_empty() && tx.send(Ok(Bytes::from(out))).await.is_err() {
                            self.abort_session(&session);
                            return;
                        }
                    }
                    Err(_) => {
                        stream_error = true;
                        break;
                    }
                }
            }
            if session.closed.load(Ordering::SeqCst) {
                return;
            }
            if let Some(stripper) = stripper.as_mut() {
                let tail = stripper.flush();
                if !tail.is_empty() && tx.send(Ok(Bytes::from(tail))).await.is_err() {
                    self.abort_session(&session);
                    return;
                }
            }
            if stream_error {
                failure = Some(Failure {
                    index: part.index,
                    code: "fish_stream".into(),
                    error: "The Fish Audio stream stopped early.".into(),
                });
                break;
            }
        }

        if let Ok(mut finished) = session.finished_at.lock() {
            if finished.is_none() {
                *finished = Some(Instant::now());
            }
        }
        if session.closed.load(Ordering::SeqCst) {
            return;
        }
        if let Some(fail) = failure {
            if let Ok(mut slot) = session.failure.lock() {
                *slot = Some(fail.clone());
            }
            if let Ok(mut state) = session.state.lock() {
                *state = "failed";
            }
            log_activity_meta(
                &self.ctx,
                "voice",
                "Fish Audio unavailable",
                &format!(
                    "{} Part {} of {} was not spoken.",
                    fail.error,
                    fail.index + 1,
                    session.parts.len()
                ),
                "error",
                json!({ "code": fail.code, "sessionId": session.id, "part": fail.index }),
            );
        } else if let Ok(mut state) = session.state.lock() {
            *state = "done";
        }
        // Dropping `tx` ends the HTTP response stream.
    }

    /// Abort every session (shutdown).
    pub fn close_all(&self) {
        let sessions: Vec<Arc<Session>> = self
            .sessions
            .lock()
            .map(|map| map.values().cloned().collect())
            .unwrap_or_default();
        for session in sessions {
            self.abort_session(&session);
        }
        if let Ok(mut map) = self.sessions.lock() {
            map.clear();
        }
    }
}

fn abort_parts(session: &Session) {
    for part in &session.parts {
        part.shared.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = part.shared.abort.lock() {
            if let Some(handle) = slot.take() {
                handle.abort();
            }
        }
    }
}

fn abort_all_parts(parts: &[Part]) {
    for part in parts {
        part.shared.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = part.shared.abort.lock() {
            if let Some(handle) = slot.take() {
                handle.abort();
            }
        }
    }
}

async fn wait_part_ready(shared: &PartShared) -> Result<(), PartError> {
    loop {
        if let Ok(guard) = shared.ready.lock() {
            if let Some(value) = guard.clone() {
                return value;
            }
        }
        shared.notify.notified().await;
    }
}

/// Wait for a part header. Returns `None` when the client went away.
async fn wait_part_ready_or_closed(
    shared: &PartShared,
    tx: &mpsc::Sender<Result<Bytes, std::io::Error>>,
) -> Option<Result<(), PartError>> {
    loop {
        if let Ok(guard) = shared.ready.lock() {
            if let Some(value) = guard.clone() {
                return Some(value);
            }
        }
        tokio::select! {
            _ = shared.notify.notified() => {}
            _ = tx.closed() => return None,
        }
    }
}

/// Start one Fish Audio request for one text part.
#[allow(clippy::too_many_arguments)]
async fn fetch_fish_part(
    client: reqwest::Client,
    url: String,
    api_key: String,
    model: String,
    voice_id: String,
    text: String,
    header_timeout: Duration,
    shared: Arc<PartShared>,
    tx: mpsc::Sender<Result<Bytes, std::io::Error>>,
) {
    // Fish Audio details:
    // - The model goes in the `model` header.
    // - `reference_id` selects the voice model.
    // - `latency: "low"` minimizes time to first audio on s3-pro.
    // - s3-pro-free only accepts prosody speed 1, so prosody is omitted.
    let mut payload = json!({
        "text": text,
        "format": "mp3",
        "mp3_bitrate": 128,
        "latency": "low",
        "normalize": true,
    });
    if !voice_id.is_empty() {
        payload["reference_id"] = json!(voice_id);
    }

    let request = client
        .post(&url)
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {api_key}"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(reqwest::header::ACCEPT, "audio/mpeg")
        .header("model", model)
        .json(&payload)
        .send();

    let response = match tokio::time::timeout(header_timeout, request).await {
        Err(_) => {
            if shared.cancelled.load(Ordering::SeqCst) {
                return;
            }
            shared.set_ready(Err(PartError {
                status: 504,
                code: "fish_timeout".into(),
                error: "Fish Audio did not respond in time.".into(),
                meta: json!({}),
            }));
            return;
        }
        Ok(Err(_)) => {
            if shared.cancelled.load(Ordering::SeqCst) {
                return;
            }
            shared.set_ready(Err(PartError {
                status: 502,
                code: "fish_network".into(),
                error: "Could not reach Fish Audio. Check the internet connection.".into(),
                meta: json!({}),
            }));
            return;
        }
        Ok(Ok(response)) => response,
    };

    if shared.cancelled.load(Ordering::SeqCst) {
        return;
    }

    let status = response.status();
    if !status.is_success() {
        let fish_code = response
            .headers()
            .get("x-fish-error-code")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let required_scope = response
            .headers()
            .get("x-fish-required-scope")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let raw = response.text().await.unwrap_or_default();
        let detail = parse_fish_error(&raw);
        let error = fish_error_for_status(status.as_u16(), &detail, &fish_code, &required_scope);
        shared.set_ready(Err(error));
        return;
    }

    shared.set_ready(Ok(()));

    let mut stream = response.bytes_stream();
    while let Some(item) = stream.next().await {
        if shared.cancelled.load(Ordering::SeqCst) {
            return;
        }
        match item {
            Ok(bytes) => {
                if tx.send(Ok(bytes)).await.is_err() {
                    return;
                }
            }
            Err(error) => {
                let _ = tx
                    .send(Err(std::io::Error::new(std::io::ErrorKind::Other, error.to_string())))
                    .await;
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::db::Db;
    use crate::events::Events;
    use std::path::PathBuf;

    fn test_ctx() -> Ctx {
        let dir: PathBuf = std::env::temp_dir().join(format!("jarvis-tts-test-{}", uuid_v4()));
        let _ = std::fs::create_dir_all(&dir);
        let config = Config {
            data_dir: dir.clone(),
            screenshots_dir: dir.join("screenshots"),
            models_dir: dir.join("models"),
            db_path: dir.join("jarvis.sqlite"),
            port: 0,
            host: "127.0.0.1".into(),
            extra_origins: Vec::new(),
            is_windows: cfg!(windows),
            is_mac: cfg!(target_os = "macos"),
            is_linux: cfg!(target_os = "linux"),
        };
        let db = Db::open(&config.db_path).expect("open db");
        Ctx {
            config: Arc::new(config),
            db: Arc::new(db),
            events: Events::new(),
        }
    }

    #[test]
    fn maps_fish_errors_like_node() {
        let auth = fish_error_for_status(401, "bad key", "", "");
        assert_eq!((auth.status, auth.code.as_str()), (502, "fish_auth"));
        assert!(auth.error.contains("rejected the API key"));

        let scope = fish_error_for_status(403, "no scope", "insufficient_scope", "");
        assert_eq!(scope.code, "fish_scope");
        assert!(scope.error.contains("tts:write"));

        let spend = fish_error_for_status(402, "limit", "api_key_spend_limit_exceeded", "");
        assert_eq!(spend.code, "fish_spend_limit");
        let credit = fish_error_for_status(402, "zero", "", "");
        assert_eq!(credit.code, "fish_credit");

        let forbidden = fish_error_for_status(403, "no", "", "");
        assert_eq!(forbidden.code, "fish_forbidden");
        let busy = fish_error_for_status(429, "busy", "concurrency_exceeded", "");
        assert_eq!(busy.code, "fish_rate_limit");
        assert!(busy.error.contains("concurrency limit"));
        let rate = fish_error_for_status(429, "slow", "", "");
        assert!(rate.error.contains("rate limiting"));
        let request = fish_error_for_status(422, "bad text", "", "");
        assert_eq!(request.code, "fish_request");
        assert!(request.error.contains("bad text"));
        let upstream = fish_error_for_status(500, "oops", "", "");
        assert_eq!(upstream.code, "fish_upstream");
        assert!(upstream.error.contains("500"));
    }

    #[test]
    fn parses_fish_error_bodies() {
        assert_eq!(parse_fish_error(r#"{"message":"Invalid API key"}"#), "Invalid API key");
        assert_eq!(parse_fish_error(r#"{"detail":"Nope"}"#), "Nope");
        assert_eq!(parse_fish_error(r#"{"error":"Boom"}"#), "Boom");
        assert_eq!(parse_fish_error("plain failure"), "plain failure");
        assert_eq!(parse_fish_error(""), "");
    }

    #[test]
    fn id3_stripper_removes_leading_tags_and_passes_rest() {
        // Minimal ID3v2.3 tag: "ID3", version, flags=0, synchsafe size=5.
        let mut mp3 = Vec::new();
        mp3.extend_from_slice(b"ID3");
        // version 2.3, revision 0, flags 0, synchsafe size 6
        mp3.extend_from_slice(&[3, 0, 0, 0, 0, 0, 6]);
        mp3.extend_from_slice(b"TITLEx");
        mp3.extend_from_slice(b"\xff\xfbFRAMES");

        // Whole tag in one chunk.
        let mut s = Id3Stripper::new();
        let out = s.process(&mp3);
        assert_eq!(out, b"\xff\xfbFRAMES");
        // Further chunks pass through untouched.
        assert_eq!(s.process(b"more"), b"more");

        // Tag split across chunks, including a pending prefix.
        let mut s = Id3Stripper::new();
        let mut out = Vec::new();
        for chunk in [&mp3[..2], &mp3[2..7], &mp3[7..20], &mp3[20..]] {
            out.extend(s.process(chunk));
        }
        out.extend(s.flush());
        assert_eq!(out, b"\xff\xfbFRAMES");

        // Data without an ID3 tag passes through immediately.
        let mut s = Id3Stripper::new();
        assert_eq!(s.process(b"\xff\xfbABC"), b"\xff\xfbABC");
        assert_eq!(s.process(b"DEF"), b"DEF");
    }

    #[tokio::test]
    async fn reports_disabled_and_empty_text_without_network() {
        let ctx = test_ctx();
        let tts = TtsManager::new(&ctx);
        ctx.db
            .set_stored_json("app_settings", &json!({ "ttsEnabled": false }))
            .unwrap();
        let err = tts.create_speech_session("Hello there.", None).await.err().unwrap();
        assert_eq!(err.status, 400);
        assert_eq!(err.code, "tts_disabled");

        ctx.db
            .set_stored_json("app_settings", &json!({ "ttsEnabled": true }))
            .unwrap();
        let err = tts.create_speech_session("   ", None).await.err().unwrap();
        assert_eq!(err.status, 400);
        assert_eq!(err.code, "empty_text");
    }

    #[test]
    fn status_has_node_shape() {
        let ctx = test_ctx();
        let tts = TtsManager::new(&ctx);
        let status = tts.status();
        assert_eq!(status["provider"], "fish-audio");
        assert_eq!(status["streaming"], true);
        assert!(status.get("configured").is_some());
        assert!(status.get("enabled").is_some());
        assert!(status.get("model").is_some());
        assert!(status.get("voiceId").is_some());
    }

    #[tokio::test]
    async fn unknown_sessions_return_none_false_and_404() {
        let ctx = test_ctx();
        let tts = TtsManager::new(&ctx);
        assert!(tts.session_status("missing").await.is_none());
        assert!(!tts.cancel_session("missing"));
        let response = tts.consume_speech_session("missing".into()).await;
        assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
    }

    /// Live Fish Audio check. Run with `--ignored` and FISH_API_KEY set.
    #[tokio::test]
    #[ignore = "needs FISH_API_KEY and internet"]
    async fn live_fish_streams_mp3_and_rejects_replay() {
        if std::env::var("FISH_API_KEY").map(|v| v.trim().is_empty()).unwrap_or(true) {
            eprintln!("skipped: FISH_API_KEY is not set");
            return;
        }
        let ctx = test_ctx();
        let tts = TtsManager::new(&ctx);
        let session = tts
            .create_speech_session("Good evening, sir. All systems are online.", None)
            .await
            .expect("Fish session");
        let id = session["id"].as_str().unwrap().to_string();
        assert_eq!(session["partCount"], json!(1));
        assert!(session["streamUrl"].as_str().unwrap().ends_with(&id));

        let response = tts.clone().consume_speech_session(id.clone()).await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert_eq!(
            response.headers().get("content-type").unwrap().to_str().unwrap(),
            "audio/mpeg"
        );
        let bytes = axum::body::to_bytes(response.into_body(), 20 * 1024 * 1024)
            .await
            .expect("audio body");
        assert!(bytes.len() > 1000, "expected MP3 bytes, got {}", bytes.len());
        let status = tts.session_status(&id).await.expect("session status");
        assert_eq!(status["state"], "done");
        assert_eq!(status["failedAt"], Value::Null);

        // One session = one playback.
        let replay = tts.clone().consume_speech_session(id.clone()).await;
        assert_eq!(replay.status(), axum::http::StatusCode::CONFLICT);
    }
}
