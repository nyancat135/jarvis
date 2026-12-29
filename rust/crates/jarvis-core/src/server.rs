//! HTTP + WebSocket server for the Rust edition. Mirrors `backend/src/server.js`,
//! `events.js`, and serves the embedded HUD from `rust/hud/`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use include_dir::{include_dir, Dir};
use serde_json::{json, Value};
use tokio::sync::oneshot;
use url::Url;

use crate::activity::log_activity;
use crate::apps::{get_scan_info, initialize_app_index, launch_app, close_app, rescan_apps};
use crate::assistant::process_message;
use crate::email::{email_status, test_email_connection};
use crate::local_tts::LocalTts;
use crate::settings::{
    get_full_settings, get_redacted_settings, resolve_llm_config, update_settings,
};
use crate::text::strip_thinking_tags;
use crate::tools::{execute_tool, tool_names, ToolContext};
use crate::tts::TtsManager;
use crate::util::now_iso;
use crate::voice::VoiceService;
use crate::{Ctx, Config};

/// The built HUD (frontend dist + voice-capture pages) embedded into the binary.
static HUD: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../../hud");

/// Shared services for one running assistant instance.
pub struct AppServices {
    ctx: Ctx,
    tts: Arc<TtsManager>,
    local_tts: Arc<LocalTts>,
    voice: Arc<VoiceService>,
    started: Instant,
    clients: AtomicUsize,
}

impl AppServices {
    pub fn new(ctx: Ctx) -> Arc<AppServices> {
        let tts = TtsManager::new(&ctx);
        let local_tts = Arc::new(LocalTts::new());
        let voice = VoiceService::new(&ctx);
        Arc::new(AppServices {
            ctx,
            tts,
            local_tts,
            voice,
            started: Instant::now(),
            clients: AtomicUsize::new(0),
        })
    }

    pub fn ctx(&self) -> &Ctx {
        &self.ctx
    }

    pub fn voice(&self) -> Arc<VoiceService> {
        self.voice.clone()
    }

    pub fn tts(&self) -> Arc<TtsManager> {
        self.tts.clone()
    }

    pub fn local_tts(&self) -> Arc<LocalTts> {
        self.local_tts.clone()
    }

    fn client_count(&self) -> usize {
        self.clients.load(Ordering::SeqCst)
    }

    /// Same keys as `healthPayload()` in the Node backend.
    pub fn health_payload(self: &Arc<Self>) -> Value {
        let ctx = &self.ctx;
        let db = &ctx.db;
        let full = get_full_settings(db);
        let redacted = get_redacted_settings(db);
        let llm = resolve_llm_config(&full);
        let tts = self.tts.status();
        let scan = get_scan_info();
        let platform = if cfg!(windows) {
            "win32"
        } else if cfg!(target_os = "macos") {
            "darwin"
        } else {
            "linux"
        };
        json!({
            "ok": true,
            "status": "online",
            "name": "J.A.R.V.I.S.",
            "version": env!("CARGO_PKG_VERSION"),
            "platform": platform,
            "hostname": hostname(),
            "timestamp": now_iso(),
            "uptimeSeconds": self.started.elapsed().as_secs(),
            "backend": {
                "host": ctx.config.host,
                "port": ctx.config.port,
                "local": true,
                "clients": self.client_count(),
            },
            "tts": {
                "configured": tts["configured"],
                "enabled": tts["enabled"],
                "provider": tts["provider"],
                "model": tts["model"],
                "streaming": true,
                "keySource": tts["keySource"],
            },
            "localTts": self.local_tts.status(),
            "voice": self.voice.status(),
            "llm": {
                "provider": llm.provider,
                "model": if llm.model.is_empty() { "built-in".to_string() } else { llm.model.clone() },
                "configured": llm.configured,
                "keySet": !llm.api_key.is_empty(),
            },
            "email": email_status(ctx),
            "gmailOAuth": true,
            "gmail": crate::gmail::status(ctx),
            "apps": {
                "indexed": db.count_apps(),
                "lastScan": scan["lastScan"],
                "scanning": scan["scanning"],
                "lastError": scan["lastError"],
            },
            "memory": { "count": db.count_memories() },
            "settingsReady": true,
            "redactedEmail": redacted["emailConfigured"],
        })
    }

    /// Build the Axum router with every HTTP and WebSocket route.
    pub fn router(self: &Arc<Self>) -> Router {
        let state = self.clone();
        Router::new()
            .route("/api/health", get(health))
            .route("/api/bootstrap", get(bootstrap))
            .route("/api/settings", get(get_settings).put(put_settings))
            .route("/api/history", get(history).delete(clear_history))
            .route("/api/memory", get(get_memory).post(add_memory))
            .route("/api/memory/{id}", axum::routing::delete(delete_memory))
            .route("/api/activity", get(activity))
            .route("/api/chat", post(chat))
            .route("/api/tts/speak", post(tts_speak))
            .route("/api/tts/stream/{id}", get(tts_stream))
            .route("/api/tts/session/{id}", get(tts_session).delete(tts_cancel))
            .route("/api/tts/local-speak", post(local_tts_speak))
            .route("/api/tts/local-stop", post(local_tts_stop))
            .route("/api/voice/status", get(voice_status))
            .route("/api/voice/ptt", post(voice_ptt))
            .route("/api/voice/toggle", post(voice_toggle))
            .route("/api/voice/cancel", post(voice_cancel))
            .route("/api/voice/playback", post(voice_playback))
            .route("/api/actions/pending", get(actions_pending))
            .route("/api/actions/{id}/confirm", post(action_confirm))
            .route("/api/actions/{id}/cancel", post(action_cancel))
            .route("/api/apps", get(get_apps))
            .route("/api/apps/scan", post(apps_scan))
            .route("/api/apps/open", post(apps_open))
            .route("/api/apps/close", post(apps_close))
            .route("/api/email/test", post(email_test))
            .route("/api/gmail/status", get(gmail_status))
            .route("/api/gmail/connect", post(gmail_connect))
            .route("/api/gmail/disconnect", post(gmail_disconnect))
            .route("/api/setup/check", post(setup_check))
            .route("/api/setup/fix", post(setup_fix))
            .route("/api/tools", get(get_tools))
            .route("/api/tools/{name}", post(tool_call))
            .route("/api/media", get(media_status))
            .route("/api/media/control", post(media_control))
            .route("/api/screenshots/{*path}", get(screenshot_file))
            .route("/ws", get(ws_feed))
            .route("/voice", get(ws_voice))
            .fallback(fallback)
            .layer(middleware::from_fn_with_state(state.clone(), origin_middleware))
            .with_state(state)
    }

    /// Bind `addr` and serve until `shutdown` fires (or the task is dropped).
    pub async fn run(
        self: &Arc<Self>,
        addr: SocketAddr,
        shutdown: oneshot::Receiver<()>,
    ) -> anyhow::Result<()> {
        let listener = tokio::net::TcpListener::bind(addr).await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::AddrInUse {
                anyhow::anyhow!("port {} is already in use. Set PORT to a free port.", addr.port())
            } else {
                anyhow::anyhow!("cannot listen on {addr}: {error}")
            }
        })?;
        let local = listener.local_addr().unwrap_or(addr);
        println!("[jarvis] backend online at http://{local}");
        println!(
            "[jarvis] local tools: {} · TTS: Fish Audio streaming · database: local SQLite",
            tool_names().len()
        );
        log_activity(
            &self.ctx,
            "system",
            "JARVIS core online",
            &format!("Local backend listening on {local}"),
            "ok",
        );
        {
            let ctx = self.ctx.clone();
            tokio::spawn(async move {
                initialize_app_index(&ctx).await;
                println!("[jarvis] app index ready: {} entries", ctx.db.count_apps());
            });
        }

        let app = self.router();
        let result = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown.await;
            })
            .await;
        self.voice.close();
        self.tts.close_all();
        result.map_err(|error| anyhow::anyhow!("server error: {error}"))
    }
}

fn hostname() -> String {
    for key in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    std::fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".to_string())
}

/* ── Origin protection ───────────────────────────────────────────────────── */

fn origin_allowed(
    origin: &str,
    host: Option<&str>,
    forwarded_host: Option<&str>,
    sec_fetch_site: Option<&str>,
    extra_origins: &[String],
) -> bool {
    let Ok(url) = Url::parse(origin) else {
        return false;
    };
    let hostname = url.host_str().unwrap_or("").to_lowercase();
    let local = matches!(hostname.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]");
    if local {
        return true;
    }
    let origin_host = url.host().map(|h| h.to_string()).unwrap_or_default();
    let origin_authority = match url.port() {
        Some(port) => format!("{origin_host}:{port}"),
        None => origin_host,
    };
    if let Some(host) = host {
        if origin_authority.eq_ignore_ascii_case(host.trim()) {
            return true;
        }
    }
    if let Some(forwarded) = forwarded_host {
        let first = forwarded.split(',').next().unwrap_or("").trim();
        if !first.is_empty() && origin_authority.eq_ignore_ascii_case(first) {
            return true;
        }
    }
    if sec_fetch_site == Some("same-origin") {
        return true;
    }
    if hostname.ends_with(".freebuff.site")
        || hostname.ends_with(".agent37.app")
        || hostname.ends_with(".style.dev")
    {
        return true;
    }
    extra_origins.iter().any(|item| item == origin)
}

/// Stricter origin rule for the microphone stream socket.
fn voice_origin_allowed(origin: Option<&str>, host: Option<&str>) -> bool {
    let Some(origin) = origin else { return true };
    if origin == "null" || origin.starts_with("file://") {
        return true;
    }
    let Ok(url) = Url::parse(origin) else {
        return false;
    };
    let hostname = url.host_str().unwrap_or("").to_lowercase();
    if matches!(hostname.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]") {
        return true;
    }
    if let Some(host) = host {
        let origin_host = url.host().map(|h| h.to_string()).unwrap_or_default();
        let authority = match url.port() {
            Some(port) => format!("{origin_host}:{port}"),
            None => origin_host,
        };
        if authority.eq_ignore_ascii_case(host.trim()) {
            return true;
        }
    }
    false
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

async fn origin_middleware(
    State(state): State<Arc<AppServices>>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers().clone();
    let origin = header_str(&headers, "origin").map(str::to_string);
    if let Some(origin) = &origin {
        let allowed = origin_allowed(
            origin,
            header_str(&headers, "host"),
            header_str(&headers, "x-forwarded-host"),
            header_str(&headers, "sec-fetch-site"),
            &state.ctx.config.extra_origins,
        );
        if !allowed {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "This origin is not allowed to control the local assistant." })),
            )
                .into_response();
        }
    }
    if request.method() == Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        if let Some(origin) = &origin {
            add_cors_headers(response.headers_mut(), origin);
        }
        return response;
    }
    let mut response = next.run(request).await;
    if let Some(origin) = &origin {
        add_cors_headers(response.headers_mut(), origin);
    }
    response
}

fn add_cors_headers(headers: &mut HeaderMap, origin: &str) {
    if let Ok(value) = header::HeaderValue::from_str(origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(header::VARY, header::HeaderValue::from_static("Origin"));
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        header::HeaderValue::from_static("Content-Type"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        header::HeaderValue::from_static("GET,POST,PUT,DELETE,OPTIONS"),
    );
}

/* ── Error helpers ───────────────────────────────────────────────────────── */

struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        ApiError {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }

    fn internal(error: impl std::fmt::Display) -> Self {
        eprintln!("[server] request failed: {error}");
        ApiError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "The local backend ran into an unexpected error.".to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

fn ok_json(value: Value) -> Response {
    Json(value).into_response()
}

/* ── Health & bootstrap ──────────────────────────────────────────────────── */

async fn health(State(state): State<Arc<AppServices>>) -> Response {
    ok_json(state.health_payload())
}

async fn bootstrap(State(state): State<Arc<AppServices>>) -> Response {
    let ctx = &state.ctx;
    ok_json(json!({
        "health": state.health_payload(),
        "settings": get_redacted_settings(&ctx.db),
        "messages": ctx.db.list_messages(80).unwrap_or_default(),
        "activities": ctx.db.list_activities(60).unwrap_or_default(),
        "pendingActions": ctx.db.list_pending_actions().unwrap_or_default(),
    }))
}

/* ── Settings ────────────────────────────────────────────────────────────── */

async fn get_settings(State(state): State<Arc<AppServices>>) -> Response {
    ok_json(get_redacted_settings(&state.ctx.db))
}

async fn put_settings(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    if !body.is_object() {
        return ApiError::bad_request("Settings payload must be an object.").into_response();
    }
    let ctx = &state.ctx;
    let updated = update_settings(&ctx.db, &ctx.events, &body);
    state.voice.notify_settings_changed();
    log_activity(
        ctx,
        "system",
        "Settings updated",
        "Configuration saved locally",
        "info",
    );
    ok_json(updated)
}

/* ── Conversation history & memory ───────────────────────────────────────── */

async fn history(State(state): State<Arc<AppServices>>) -> Response {
    match state.ctx.db.list_messages(80) {
        Ok(messages) => ok_json(json!({ "messages": messages })),
        Err(error) => ApiError::internal(error).into_response(),
    }
}

async fn clear_history(State(state): State<Arc<AppServices>>) -> Response {
    let ctx = &state.ctx;
    if let Err(error) = ctx.db.clear_messages() {
        return ApiError::internal(error).into_response();
    }
    ctx.events.broadcast(json!({ "type": "history_cleared" }));
    log_activity(
        ctx,
        "system",
        "Command log cleared",
        "Conversation history removed",
        "info",
    );
    ok_json(json!({ "ok": true }))
}

async fn get_memory(State(state): State<Arc<AppServices>>) -> Response {
    match state.ctx.db.list_memories(100) {
        Ok(memories) => ok_json(json!({ "memories": memories })),
        Err(error) => ApiError::internal(error).into_response(),
    }
}

fn coerce_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn char_slice(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

async fn add_memory(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let raw = if body.get("value").map(|v| !v.is_null() && v.as_str() != Some("")).unwrap_or(false) {
        coerce_string(body.get("value"))
    } else {
        coerce_string(body.get("fact"))
    };
    let value = char_slice(raw.trim(), 800);
    if value.is_empty() {
        return ApiError::bad_request("Memory value is required.").into_response();
    }
    let key = match body.get("key").and_then(|v| v.as_str()).map(str::trim).filter(|k| !k.is_empty()) {
        Some(key) => char_slice(key, 80),
        None => {
            let mut slug = String::new();
            let mut last_dash = false;
            for ch in value.to_lowercase().chars() {
                if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
                    slug.push(ch);
                    last_dash = false;
                } else if !last_dash {
                    slug.push('-');
                    last_dash = true;
                }
            }
            format!("note:{}", char_slice(&slug, 42))
        }
    };
    let kind = body
        .get("kind")
        .and_then(|v| v.as_str())
        .filter(|k| !k.is_empty())
        .map(|k| char_slice(k, 30))
        .unwrap_or_else(|| "note".to_string());
    match state.ctx.db.upsert_memory(Some(&key), &value, &kind) {
        Ok(memory) => (StatusCode::CREATED, Json(json!({ "memory": memory }))).into_response(),
        Err(error) => ApiError::internal(error).into_response(),
    }
}

async fn delete_memory(State(state): State<Arc<AppServices>>, Path(id): Path<String>) -> Response {
    if let Ok(id) = id.trim().parse::<i64>() {
        if let Err(error) = state.ctx.db.delete_memory(id) {
            return ApiError::internal(error).into_response();
        }
    }
    ok_json(json!({ "ok": true }))
}

/* ── Activity feed ───────────────────────────────────────────────────────── */

async fn activity(
    State(state): State<Arc<AppServices>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let limit = query
        .get("limit")
        .map(|value| js_number(value))
        .filter(|value| *value != 0.0 && value.is_finite())
        .map(|value| value.round().clamp(1.0, 100.0) as i64)
        .unwrap_or(60);
    match state.ctx.db.list_activities(limit) {
        Ok(activities) => ok_json(json!({ "activities": activities })),
        Err(error) => ApiError::internal(error).into_response(),
    }
}

fn js_number(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    trimmed.parse::<f64>().unwrap_or(f64::NAN)
}

/* ── Chat ────────────────────────────────────────────────────────────────── */

async fn chat(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let message = body.get("message").map(|v| coerce_string(Some(v))).unwrap_or_default();
    let source = body
        .get("source")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("text");
    match process_message(&state.ctx, &message, source).await {
        Ok(result) => ok_json(result),
        Err(error) if error.status == 400 => ApiError {
            status: StatusCode::BAD_REQUEST,
            message: error.message,
        }
        .into_response(),
        Err(error) => ApiError::internal(error.message).into_response(),
    }
}

/* ── Fish Audio streaming TTS ────────────────────────────────────────────── */

async fn tts_speak(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let text = body.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let message_id = body.get("messageId").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    match state.tts.create_speech_session(text, message_id).await {
        Ok(session) => ok_json(session),
        Err(error) => {
            let status = StatusCode::from_u16(error.status).unwrap_or(StatusCode::BAD_GATEWAY);
            (status, Json(json!({ "error": error.error, "code": error.code }))).into_response()
        }
    }
}

async fn tts_stream(State(state): State<Arc<AppServices>>, Path(id): Path<String>) -> Response {
    state.tts.clone().consume_speech_session(id).await
}

async fn tts_session(State(state): State<Arc<AppServices>>, Path(id): Path<String>) -> Response {
    match state.tts.session_status(&id).await {
        Some(status) => ok_json(status),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Voice session not found or expired.", "code": "session_not_found" })),
        )
            .into_response(),
    }
}

async fn tts_cancel(State(state): State<Arc<AppServices>>, Path(id): Path<String>) -> Response {
    state.tts.cancel_session(&id);
    StatusCode::NO_CONTENT.into_response()
}

/* ── Local system voice output (Windows SAPI fallback) ───────────────────── */

async fn local_tts_speak(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let text = body.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let lang = body.get("lang").and_then(|v| v.as_str()).unwrap_or("en-US").to_string();
    let tts = state.local_tts.clone();
    if !LocalTts::available() {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({
                "ok": false,
                "error": "The system voice is only available in the Windows desktop app.",
                "code": "unsupported"
            })),
        )
            .into_response();
    }
    match tokio::task::spawn_blocking(move || tts.speak(&text, &lang)).await {
        Ok(Ok(value)) => ok_json(value),
        Ok(Err(error)) => {
            let status = StatusCode::from_u16(error.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            (status, Json(json!({ "ok": false, "error": error.error, "code": error.code }))).into_response()
        }
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": "The system voice task failed.", "code": "local_tts_failed" })),
        )
            .into_response(),
    }
}

async fn local_tts_stop(State(state): State<Arc<AppServices>>) -> Response {
    let stopped = state.local_tts.stop();
    ok_json(json!({ "ok": true, "stopped": stopped }))
}

/* ── Local voice input ───────────────────────────────────────────────────── */

async fn voice_status(State(state): State<Arc<AppServices>>) -> Response {
    ok_json(state.voice.status())
}

async fn voice_ptt(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let active = body.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
    ok_json(state.voice.set_ptt(active))
}

async fn voice_toggle(State(state): State<Arc<AppServices>>) -> Response {
    ok_json(state.voice.toggle_single())
}

async fn voice_cancel(State(state): State<Arc<AppServices>>) -> Response {
    ok_json(state.voice.cancel())
}

async fn voice_playback(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let active = body.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
    state.voice.set_playback(active);
    ok_json(json!({ "ok": true }))
}

/* ── Confirmation actions ────────────────────────────────────────────────── */

async fn actions_pending(State(state): State<Arc<AppServices>>) -> Response {
    ok_json(json!({ "actions": state.ctx.db.list_pending_actions().unwrap_or_default() }))
}

async fn action_confirm(State(state): State<Arc<AppServices>>, Path(id): Path<String>) -> Response {
    let mut result = crate::actions::confirm_action(&state.ctx, &id).await;
    if let Some(object) = result.as_object_mut() {
        object.insert(
            "pendingActions".into(),
            json!(state.ctx.db.list_pending_actions().unwrap_or_default()),
        );
        ok_json(result)
    } else {
        ApiError::internal("unexpected confirmation result").into_response()
    }
}

async fn action_cancel(State(state): State<Arc<AppServices>>, Path(id): Path<String>) -> Response {
    let mut result = crate::actions::cancel_action(&state.ctx, &id).await;
    if let Some(object) = result.as_object_mut() {
        object.insert(
            "pendingActions".into(),
            json!(state.ctx.db.list_pending_actions().unwrap_or_default()),
        );
        ok_json(result)
    } else {
        ApiError::internal("unexpected cancellation result").into_response()
    }
}

/* ── App index ───────────────────────────────────────────────────────────── */

async fn get_apps(
    State(state): State<Arc<AppServices>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let q = query.get("q").map(String::as_str).unwrap_or("");
    let kind = query.get("kind").map(String::as_str).unwrap_or("");
    match state.ctx.db.list_apps(q, kind) {
        Ok(apps) => {
            let count = apps.len();
            ok_json(json!({ "apps": apps, "count": count, "scan": get_scan_info() }))
        }
        Err(error) => ApiError::internal(error).into_response(),
    }
}

async fn apps_scan(State(state): State<Arc<AppServices>>) -> Response {
    let mut result = rescan_apps(&state.ctx, false).await;
    if let Some(object) = result.as_object_mut() {
        object.insert("apps".into(), json!(state.ctx.db.list_apps("", "").unwrap_or_default()));
        ok_json(result)
    } else {
        ok_json(json!({ "apps": state.ctx.db.list_apps("", "").unwrap_or_default(), "result": result }))
    }
}

fn app_name_from_body(body: &Value) -> String {
    for key in ["name", "app"] {
        if let Some(value) = body.get(key) {
            if !value.is_null() {
                return coerce_string(Some(value));
            }
        }
    }
    String::new()
}

async fn apps_open(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let name = app_name_from_body(&body);
    let mut result = launch_app(&state.ctx, &name).await;
    let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    if let Some(object) = result.as_object_mut() {
        object.insert(
            "pendingActions".into(),
            json!(state.ctx.db.list_pending_actions().unwrap_or_default()),
        );
    }
    let status = if ok { StatusCode::OK } else { StatusCode::NOT_FOUND };
    (status, Json(result)).into_response()
}

async fn apps_close(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let name = app_name_from_body(&body);
    let result = close_app(&state.ctx, &name).await;
    let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let status = if ok { StatusCode::OK } else { StatusCode::BAD_REQUEST };
    (status, Json(result)).into_response()
}

/* ── Email helpers ───────────────────────────────────────────────────────── */

async fn gmail_status(State(state): State<Arc<AppServices>>) -> Response {
    ok_json(crate::gmail::status(&state.ctx))
}

async fn gmail_connect(State(state): State<Arc<AppServices>>) -> Response {
    let result = crate::gmail::connect(&state.ctx).await;
    let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    if !ok {
        let message = result
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Gmail sign-in failed, sir.")
            .to_string();
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": message, "speech": message })),
        )
            .into_response();
    }
    ok_json(result)
}

async fn gmail_disconnect(State(state): State<Arc<AppServices>>) -> Response {
    ok_json(crate::gmail::disconnect(&state.ctx).await)
}

/* ── Setup check ─────────────────────────────────────────────────────────── */

fn platform_name() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

async fn setup_check(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let desktop = body.get("desktop").and_then(Value::as_bool).unwrap_or(false);
    let probe = body.get("microphone").filter(|value| value.is_object());
    let version = crate::setup::webview2_installed_version();
    let voice = state.voice.status();
    let tts = state.tts.status();
    let gmail = crate::gmail::status(&state.ctx);
    let checks = crate::setup::build_checks(
        platform_name(),
        desktop,
        version.as_deref(),
        &voice,
        &tts,
        &gmail,
        probe,
    );
    ok_json(crate::setup::report(checks))
}

fn fix_result(result: Result<(), String>, success: &str) -> Value {
    match result {
        Ok(()) => json!({ "ok": true, "message": success }),
        Err(error) => json!({ "ok": false, "error": error, "message": error }),
    }
}

async fn setup_fix(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let action = body.get("action").and_then(Value::as_str).unwrap_or("").trim();
    let result: Value = match action {
        "download_whisper" => {
            let status = state.voice.stt_status();
            let force = status.get("status").and_then(Value::as_str) == Some("error");
            let mut outcome = state.voice.ensure_stt(force).await;
            if let Some(object) = outcome.as_object_mut() {
                if object.get("ok").and_then(Value::as_bool) == Some(true) {
                    object.insert("message".into(), json!("The local voice model is ready."));
                } else {
                    let message = object
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("The voice model could not be downloaded.")
                        .to_string();
                    object.insert("message".into(), json!(message));
                }
            }
            outcome
        }
        "open_models_folder" => {
            let dir = state.ctx.config.models_dir.clone();
            let _ = std::fs::create_dir_all(&dir);
            fix_result(crate::setup::open_path_external(&dir), "Opened the voice model folder.")
        }
        "open_webview2_download" => fix_result(
            crate::setup::open_url_external(crate::setup::WEBVIEW2_DOWNLOAD_URL),
            "Opened the WebView2 download page in your browser.",
        ),
        "open_mic_settings" => {
            let message = if cfg!(windows) {
                "Opened Windows microphone privacy settings."
            } else {
                "Opened microphone privacy settings."
            };
            fix_result(crate::setup::open_microphone_privacy_settings(), message)
        }
        "enable_tts" => {
            update_settings(&state.ctx.db, &state.ctx.events, &json!({ "ttsEnabled": true }));
            state.voice.notify_settings_changed();
            log_activity(
                &state.ctx,
                "system",
                "Settings updated",
                "Fish Audio replies turned on from the setup check",
                "info",
            );
            json!({ "ok": true, "message": "Fish Audio replies are on." })
        }
        "test_fish" => match state.tts.create_speech_session("All systems nominal, sir.", None).await {
            Ok(session) => {
                if let Some(id) = session.get("id").and_then(Value::as_str) {
                    state.tts.cancel_session(id);
                }
                json!({ "ok": true, "message": "Fish Audio accepted the key and returned audio." })
            }
            Err(error) => json!({ "ok": false, "error": error.error, "message": error.error, "code": error.code }),
        },
        "gmail_connect" => {
            let outcome = crate::gmail::connect(&state.ctx).await;
            if outcome.get("ok").and_then(Value::as_bool) == Some(true) {
                outcome
            } else {
                let message = outcome
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Gmail sign-in failed.")
                    .to_string();
                json!({ "ok": false, "error": message, "message": message })
            }
        }
        _ => return ApiError::bad_request(format!("Unknown setup fix: {action}")).into_response(),
    };
    ok_json(result)
}

async fn email_test(State(state): State<Arc<AppServices>>, Json(body): Json<Value>) -> Response {
    let overrides = match body.get("email") {
        Some(value) if value.is_object() => value.clone(),
        _ => body.clone(),
    };
    match test_email_connection(&state.ctx, &overrides).await {
        Ok(result) => ok_json(result),
        Err(error) => ApiError::internal(error).into_response(),
    }
}

/* ── Music / media ───────────────────────────────────────────────────────── */

async fn media_status() -> Response {
    ok_json(crate::media::status().await)
}

async fn media_control(Json(body): Json<Value>) -> Response {
    let action = body.get("action").and_then(|v| v.as_str()).unwrap_or("status");
    ok_json(crate::media::control(action).await)
}

/* ── Generic REST access to every local tool ─────────────────────────────── */

async fn get_tools() -> Response {
    ok_json(json!({ "tools": tool_names() }))
}

async fn tool_call(
    State(state): State<Arc<AppServices>>,
    Path(name): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    if !tool_names().contains(&name.as_str()) {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": format!("Unknown tool: {name}") }))).into_response();
    }
    let mut tctx = ToolContext::new();
    let mut result = execute_tool(&state.ctx, &name, &body, &mut tctx).await;
    if !result.is_object() {
        result = json!({ "ok": true, "result": result });
    }
    if let Some(object) = result.as_object_mut() {
        object.insert(
            "pendingAction".into(),
            serde_json::to_value(tctx.last_pending.clone()).unwrap_or(Value::Null),
        );
        object.insert(
            "pendingActions".into(),
            json!(state.ctx.db.list_pending_actions().unwrap_or_default()),
        );
        object.insert("steps".into(), json!(tctx.steps));
    }
    ok_json(result)
}

/* ── Screenshot previews ─────────────────────────────────────────────────── */

async fn screenshot_file(
    State(state): State<Arc<AppServices>>,
    Path(path): Path<String>,
) -> Response {
    let relative = std::path::Path::new(path.trim_start_matches('/'));
    if relative.components().any(|component| {
        !matches!(component, std::path::Component::Normal(_))
    }) {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "Not found." }))).into_response();
    }
    let full = state.ctx.config.screenshots_dir.join(relative);
    match tokio::fs::read(&full).await {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&full).first_or_octet_stream();
            let mut response = Response::new(Body::from(bytes));
            if let Ok(value) = header::HeaderValue::from_str(mime.as_ref()) {
                response.headers_mut().insert(header::CONTENT_TYPE, value);
            }
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("public, max-age=3600"),
            );
            response
        }
        Err(_) => (StatusCode::NOT_FOUND, Json(json!({ "error": "Screenshot not found." }))).into_response(),
    }
}

/* ── WebSocket: HUD event feed (/ws) ─────────────────────────────────────── */

async fn ws_feed(
    State(state): State<Arc<AppServices>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if let Some(origin) = header_str(&headers, "origin") {
        let allowed = origin_allowed(
            origin,
            header_str(&headers, "host"),
            header_str(&headers, "x-forwarded-host"),
            header_str(&headers, "sec-fetch-site"),
            &state.ctx.config.extra_origins,
        );
        if !allowed {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "This origin is not allowed to control the local assistant." })),
            )
                .into_response();
        }
    }
    ws.on_upgrade(move |socket| feed_socket(state, socket))
}

async fn feed_socket(state: Arc<AppServices>, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let state_for_close = state.clone();
    state.clients.fetch_add(1, Ordering::SeqCst);

    let hello = json!({ "type": "hello", "at": now_iso() }).to_string();
    if sink.send(Message::Text(hello.into())).await.is_err() {
        state.clients.fetch_sub(1, Ordering::SeqCst);
        return;
    }

    let mut events = state.ctx.events.subscribe();
    loop {
        tokio::select! {
            event = events.recv() => {
                match event {
                    Ok(payload) => {
                        if sink.send(Message::Text(payload.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(value) = serde_json::from_str::<Value>(&text) {
                            if value.get("type").and_then(|v| v.as_str()) == Some("ping") {
                                let pong = json!({ "type": "pong", "at": now_iso() }).to_string();
                                if sink.send(Message::Text(pong.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
    state_for_close.clients.fetch_sub(1, Ordering::SeqCst);
}

/* ── WebSocket: hidden microphone capture worker (/voice) ────────────────── */

async fn ws_voice(
    State(state): State<Arc<AppServices>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let origin = header_str(&headers, "origin");
    let host = header_str(&headers, "host");
    if !voice_origin_allowed(origin, host) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "This origin is not allowed to stream microphone audio." })),
        )
            .into_response();
    }
    let voice = state.voice();
    ws.max_message_size(2 * 1024 * 1024)
        .on_upgrade(move |socket| async move {
            voice.handle_socket(socket).await;
        })
}

/* ── Static HUD (embedded) and fallbacks ─────────────────────────────────── */

fn serve_embedded(path: &str) -> Option<Response> {
    let relative = path.trim_start_matches('/');
    if relative
        .split('/')
        .any(|segment| segment == ".." || segment.contains('\\'))
    {
        return None;
    }
    let (file, cache) = if relative.is_empty() {
        (HUD.get_file("index.html")?, "no-cache")
    } else {
        match HUD.get_file(relative) {
            Some(file) => (file, "public, max-age=3600"),
            None => {
                if relative.starts_with("api/") || relative.starts_with("assets/") {
                    return None;
                }
                // Single-page app fallback.
                (HUD.get_file("index.html")?, "no-cache")
            }
        }
    };
    let mime = mime_guess::from_path(file.path()).first_or_octet_stream();
    let mut response = Response::new(Body::from(file.contents().to_vec()));
    if let Ok(value) = header::HeaderValue::from_str(mime.as_ref()) {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, header::HeaderValue::from_static(cache));
    Some(response)
}

async fn fallback(State(_state): State<Arc<AppServices>>, method: Method, uri: axum::http::Uri) -> Response {
    let path = uri.path();
    if path.starts_with("/api") || path.starts_with("/ws") || path == "/voice" {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "API route not found." }))).into_response();
    }
    if method != Method::GET && method != Method::HEAD {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "Not found." }))).into_response();
    }
    match serve_embedded(path) {
        Some(response) => response,
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "Not found." }))).into_response(),
    }
}

/* ── Small re-exports for binaries ───────────────────────────────────────── */

/// Parse a `host:port` string the way the Node server binds (`PORT`/`HOST`).
pub fn resolve_bind_addr(config: &Config) -> anyhow::Result<SocketAddr> {
    use std::net::ToSocketAddrs;
    if let Some(addr) = config.socket_addr() {
        return Ok(addr);
    }
    (config.host.as_str(), config.port)
        .to_socket_addrs()
        .map_err(|error| anyhow::anyhow!("bad bind address {}: {error}", config.bind_addr()))?
        .next()
        .ok_or_else(|| anyhow::anyhow!("bad bind address {}", config.bind_addr()))
}

/// Clean helper kept here so tests can check the embedded HUD is present.
pub fn hud_contains(path: &str) -> bool {
    let relative = path.trim_start_matches('/');
    if relative.is_empty() {
        return HUD.get_file("index.html").is_some();
    }
    HUD.get_file(relative).is_some()
}

/// Keep the strip_thinking_tags import used by future chat formatting helpers.
#[allow(dead_code)]
fn _clean_model_text(text: &str) -> String {
    strip_thinking_tags(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_rules_match_node_backend() {
        let extra = vec!["https://my.example".to_string()];
        assert!(origin_allowed("http://localhost:5173", None, None, None, &extra));
        assert!(origin_allowed("http://127.0.0.1:8787", None, None, None, &extra));
        assert!(origin_allowed("https://pv-abc.freebuff.site", None, None, None, &extra));
        assert!(origin_allowed("https://my.example", None, None, None, &extra));
        assert!(origin_allowed("https://evil.example", Some("127.0.0.1:8787"), None, Some("same-origin"), &extra));
        assert!(!origin_allowed("https://evil.example", Some("127.0.0.1:8787"), None, Some("cross-site"), &extra));
        assert!(!origin_allowed("not a url", None, None, None, &extra));
        assert!(origin_allowed("http://192.168.1.5:3000", Some("192.168.1.5:3000"), None, None, &extra));
    }

    #[test]
    fn voice_origin_rules_are_strict() {
        assert!(voice_origin_allowed(None, None));
        assert!(voice_origin_allowed(Some("null"), None));
        assert!(voice_origin_allowed(Some("http://127.0.0.1:8787"), None));
        assert!(voice_origin_allowed(Some("http://localhost:9999"), None));
        assert!(voice_origin_allowed(Some("http://127.0.0.1:8787"), Some("127.0.0.1:8787")));
        // Same-host origins are allowed (for example the desktop capture page), other remote hosts are not.
        assert!(voice_origin_allowed(Some("https://pv-abc.freebuff.site"), Some("pv-abc.freebuff.site")));
        assert!(!voice_origin_allowed(Some("https://evil.example"), Some("127.0.0.1:8787")));
    }

    #[test]
    fn embedded_hud_is_present() {
        assert!(hud_contains("/"));
        assert!(hud_contains("/voice-capture.html"));
        assert!(hud_contains("/voice-capture.js"));
        assert!(hud_contains("/voice-worklet.js"));
    }
}
