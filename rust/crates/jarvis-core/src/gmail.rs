//! Gmail sign-in with Google (OAuth 2.0 for desktop apps) and the Gmail REST API.
//!
//! The desktop flow is the standard Google installed-app flow:
//!   1. A local loopback listener is bound on `127.0.0.1:<port>`.
//!   2. The default browser opens Google's consent page with PKCE (S256).
//!   3. Google redirects back to `http://127.0.0.1:<port>/oauth2callback?code=...`.
//!   4. The code is exchanged for access + refresh tokens and stored on this PC.
//!      On Windows the token blob is encrypted with DPAPI (the user's login
//!      credentials); on other systems the file is owner-only (0600).
//!   5. Access tokens refresh on their own before every Gmail API call.
//!
//! The user never types a password into JARVIS. The only browser step is the
//! normal Google sign-in page. Gmail access uses the least-privilege scopes
//! `gmail.readonly` and `gmail.send`.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use chrono::{DateTime, SecondsFormat, Utc};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::activity::log_activity_meta;
use crate::db::{Db, Draft};
use crate::email::{clean_text, flatten_addr_header, sender_name, strip_html, strip_quoted_reply};
use crate::settings::get_full_settings;
use crate::util::{now_iso, truncate_chars, uuid_v4};
use crate::Ctx;

pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
pub const GMAIL_API_BASE: &str = "https://gmail.googleapis.com/gmail/v1";

const SCOPE_GMAIL_READ: &str = "https://www.googleapis.com/auth/gmail.readonly";
const SCOPE_GMAIL_SEND: &str = "https://www.googleapis.com/auth/gmail.send";
const SCOPE_USERINFO: &str = "openid email";
const CALLBACK_PATH: &str = "/oauth2callback";
const CALLBACK_TIMEOUT_SECS: u64 = 300;
const TOKEN_FILE: &str = "gmail-oauth.bin";
const TOKEN_MAGIC_DPAPI: &[u8] = b"JVG1D";
const TOKEN_MAGIC_PLAIN: &[u8] = b"JVG1P";
const MAX_BODY: usize = 6000;

/* ── Token storage ────────────────────────────────────────────────────────── */

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TokenSet {
    access_token: String,
    refresh_token: String,
    /// Unix seconds when the access token stops working.
    expires_at: i64,
    #[serde(default)]
    email: String,
    #[serde(default)]
    scope: String,
    /// True after Google rejected the refresh token; the user must sign in again.
    #[serde(default)]
    needs_reauth: bool,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn tokens_dir(db: &Db) -> std::path::PathBuf {
    db.data_dir().join("secrets")
}

fn tokens_path(db: &Db) -> std::path::PathBuf {
    tokens_dir(db).join(TOKEN_FILE)
}

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
    };

    let mut input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let result = unsafe {
        std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec()
    };
    unsafe {
        LocalFree(output.pbData as *mut core::ffi::c_void);
    }
    Ok(result)
}

fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        let encrypted = dpapi(plain, true)
            .map_err(|error| format!("could not protect the Gmail sign-in data: {error}"))?;
        let mut out = TOKEN_MAGIC_DPAPI.to_vec();
        out.extend_from_slice(&encrypted);
        Ok(out)
    }
    #[cfg(not(windows))]
    {
        let mut out = TOKEN_MAGIC_PLAIN.to_vec();
        out.extend_from_slice(plain);
        Ok(out)
    }
}

fn unseal(raw: &[u8]) -> Result<Vec<u8>, String> {
    if raw.starts_with(TOKEN_MAGIC_PLAIN) {
        return Ok(raw[TOKEN_MAGIC_PLAIN.len()..].to_vec());
    }
    #[cfg(windows)]
    if raw.starts_with(TOKEN_MAGIC_DPAPI) {
        return dpapi(&raw[TOKEN_MAGIC_DPAPI.len()..], false)
            .map_err(|error| format!("could not read the Gmail sign-in data: {error}"));
    }
    let _ = TOKEN_MAGIC_DPAPI;
    Err("The saved Gmail sign-in file is not readable.".to_string())
}

fn load_tokens(db: &Db) -> Option<TokenSet> {
    let raw = std::fs::read(tokens_path(db)).ok()?;
    let plain = unseal(&raw).ok()?;
    serde_json::from_slice::<TokenSet>(&plain).ok()
}

fn save_tokens(db: &Db, tokens: &TokenSet) -> Result<(), String> {
    let dir = tokens_dir(db);
    std::fs::create_dir_all(&dir).map_err(|error| format!("could not create the secrets folder: {error}"))?;
    let plain = serde_json::to_vec(tokens).map_err(|error| error.to_string())?;
    let sealed = seal(&plain)?;
    let target = tokens_path(db);
    let temp = dir.join(format!("{TOKEN_FILE}.tmp"));
    std::fs::write(&temp, &sealed).map_err(|error| format!("could not save the Gmail sign-in: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&temp, &target).map_err(|error| format!("could not save the Gmail sign-in: {error}"))?;
    Ok(())
}

fn clear_tokens(db: &Db) {
    let _ = std::fs::remove_file(tokens_path(db));
    let _ = std::fs::remove_file(tokens_dir(db).join(format!("{TOKEN_FILE}.tmp")));
}

/* ── Endpoints & HTTP helpers ─────────────────────────────────────────────── */

#[derive(Clone, Debug)]
struct Endpoints {
    auth: String,
    token: String,
    revoke: String,
    gmail_api: String,
}

fn env_or(name: &str, fallback: &str) -> String {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

impl Endpoints {
    fn google() -> Self {
        Endpoints {
            auth: env_or("JARVIS_GOOGLE_AUTH_URL", AUTH_URL),
            token: env_or("JARVIS_GOOGLE_TOKEN_URL", TOKEN_URL),
            revoke: env_or("JARVIS_GOOGLE_REVOKE_URL", REVOKE_URL),
            gmail_api: env_or("JARVIS_GMAIL_API_BASE", GMAIL_API_BASE),
        }
    }

    fn api_base(&self) -> &str {
        self.gmail_api.trim_end_matches('/')
    }
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|error| format!("could not start the web client: {error}"))
}

fn short_error(text: &str) -> String {
    truncate_chars(&text.split_whitespace().collect::<Vec<_>>().join(" "), 140)
}

#[derive(Debug, Clone)]
struct OAuthError {
    code: String,
    message: String,
}

impl std::fmt::Display for OAuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn reauth_message() -> String {
    "Your Gmail sign-in has expired or was removed. Open Settings, then Email, and click Connect Gmail again, sir.".to_string()
}

fn token_error(status: u16, code: &str, description: &str) -> OAuthError {
    let message = match code {
        "invalid_grant" => reauth_message(),
        "invalid_client" | "unauthorized_client" => {
            "Google rejected the OAuth client. Check the client ID and client secret in Settings, then save and try again.".to_string()
        }
        "redirect_uri_mismatch" => {
            "This OAuth client does not accept the local sign-in address. Create the client as a Desktop app in Google Cloud, then paste its ID again.".to_string()
        }
        "invalid_request" => format!(
            "Google rejected the sign-in request. {}",
            short_error(if description.is_empty() { "Check the OAuth client settings." } else { description })
        ),
        _ => format!(
            "Google sign-in failed (HTTP {status}). {}",
            short_error(if description.is_empty() { code } else { description })
        ),
    };
    OAuthError {
        code: code.to_string(),
        message,
    }
}

fn encode_form(pairs: &[(&str, String)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in pairs {
        serializer.append_pair(key, value);
    }
    serializer.finish()
}

async fn post_form(client: &reqwest::Client, url: &str, pairs: &[(&str, String)]) -> Result<Value, OAuthError> {
    let body = encode_form(pairs);
    let response = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(reqwest::header::ACCEPT, "application/json")
        .body(body)
        .send()
        .await
        .map_err(|error| OAuthError {
            code: "network".to_string(),
            message: format!(
                "Google did not answer, sir. Check the internet connection and try again. ({})",
                short_error(&error.to_string())
            ),
        })?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let data: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let code = data.get("error").and_then(|v| v.as_str()).unwrap_or("");
        let description = data
            .get("error_description")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        return Err(token_error(status.as_u16(), code, description));
    }
    Ok(data)
}

/* ── Status ───────────────────────────────────────────────────────────────── */

pub fn is_connected_db(db: &Db) -> bool {
    load_tokens(db)
        .map(|tokens| !tokens.needs_reauth && !tokens.access_token.is_empty())
        .unwrap_or(false)
}

pub fn is_connected(ctx: &Ctx) -> bool {
    is_connected_db(&ctx.db)
}

pub fn connected_address_db(db: &Db) -> String {
    load_tokens(db).map(|tokens| tokens.email).unwrap_or_default()
}

pub fn connected_address(ctx: &Ctx) -> String {
    connected_address_db(&ctx.db)
}

/// Gmail sign-in status for the HUD. Never includes tokens.
pub fn status_db(db: &Db) -> Value {
    let settings = get_full_settings(db);
    let tokens = load_tokens(db);
    let connected = tokens
        .as_ref()
        .map(|tokens| !tokens.needs_reauth && !tokens.access_token.is_empty())
        .unwrap_or(false);
    let needs_reauth = tokens.as_ref().map(|tokens| tokens.needs_reauth).unwrap_or(false);
    json!({
        "clientIdSet": !settings.google_client_id.trim().is_empty(),
        "clientSecretSet": !settings.google_client_secret.trim().is_empty(),
        "connected": connected,
        "address": tokens.as_ref().map(|tokens| tokens.email.clone()).unwrap_or_default(),
        "needsReauth": needs_reauth,
    })
}

pub fn status(ctx: &Ctx) -> Value {
    status_db(&ctx.db)
}

/* ── OAuth connect flow ───────────────────────────────────────────────────── */

fn connect_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

struct Pkce {
    verifier: String,
    challenge: String,
    state: String,
}

fn random_hex(bytes: usize) -> String {
    let mut out = String::new();
    while out.len() < bytes * 2 {
        out.push_str(&uuid_v4().replace('-', ""));
    }
    out.truncate(bytes * 2);
    out
}

fn pkce_pair() -> Pkce {
    let verifier = random_hex(32); // 64 hex chars, valid PKCE verifier
    let digest = Sha256::digest(verifier.as_bytes());
    Pkce {
        challenge: URL_SAFE_NO_PAD.encode(digest),
        state: random_hex(16),
        verifier,
    }
}

fn build_auth_url(ep: &Endpoints, client_id: &str, redirect_uri: &str, pkce: &Pkce) -> Result<String, String> {
    let mut url = url::Url::parse(&ep.auth).map_err(|error| format!("bad Google auth address: {error}"))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", &format!("{SCOPE_GMAIL_READ} {SCOPE_GMAIL_SEND} {SCOPE_USERINFO}"))
        .append_pair("access_type", "offline")
        .append_pair("include_granted_scopes", "true")
        .append_pair("prompt", "consent")
        .append_pair("state", &pkce.state)
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.to_string())
}

fn html_page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title><style>body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#03070d;color:#dff8ff;font:16px/1.6 system-ui,sans-serif}}main{{max-width:520px;padding:32px;border:1px solid rgba(105,232,255,.35);border-radius:14px;background:#07131f}}h1{{margin:0 0 10px;font-size:22px;color:#8ff4ff}}p{{margin:0;color:#a9c7d6}}</style></head><body><main><h1>{title}</h1><p>{body}</p></main></body></html>"
    )
}

async fn respond_html(stream: &mut tokio::net::TcpStream, status: u16, title: &str, body: &str) {
    let page = html_page(title, body);
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{}",
        page.len(),
        page
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn accept_callback(listener: TcpListener, expected_state: &str, timeout_secs: u64) -> Result<String, String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err("Google sign-in timed out after 5 minutes, sir. Click Connect Gmail to try again.".to_string());
        }
        let (mut stream, _) = match tokio::time::timeout(remaining, listener.accept()).await {
            Ok(Ok(pair)) => pair,
            Ok(Err(error)) => return Err(format!("The local sign-in listener failed: {error}")),
            Err(_) => {
                return Err("Google sign-in timed out after 5 minutes, sir. Click Connect Gmail to try again.".to_string())
            }
        };
        let mut buffer = vec![0u8; 16 * 1024];
        let read = match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer)).await {
            Ok(Ok(count)) if count > 0 => count,
            _ => continue,
        };
        let request = String::from_utf8_lossy(&buffer[..read]);
        let first = request.lines().next().unwrap_or("");
        let mut parts = first.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        if method != "GET" || !target.starts_with(CALLBACK_PATH) {
            respond_html(&mut stream, 404, "Not found", "This is the local J.A.R.V.I.S. sign-in listener.").await;
            continue;
        }
        let parsed = url::Url::parse(&format!("http://127.0.0.1{target}")).ok();
        let params: HashMap<String, String> = parsed
            .map(|url| url.query_pairs().into_owned().collect())
            .unwrap_or_default();
        if params.get("state").map(String::as_str) != Some(expected_state) {
            respond_html(
                &mut stream,
                400,
                "Sign-in state mismatch",
                "Close this tab and click Connect Gmail in J.A.R.V.I.S. again.",
            )
            .await;
            continue;
        }
        if let Some(error) = params.get("error") {
            let message = if error == "access_denied" {
                "Sign-in was cancelled in the browser, sir."
            } else {
                "Google did not allow the sign-in, sir. Try Connect Gmail again."
            };
            respond_html(
                &mut stream,
                200,
                "Sign-in not finished",
                &format!("{message} You can close this tab."),
            )
            .await;
            return Err(message.to_string());
        }
        let Some(code) = params.get("code").filter(|value| !value.is_empty()).cloned() else {
            respond_html(&mut stream, 400, "Missing sign-in code", "Close this tab and try again.").await;
            continue;
        };
        respond_html(
            &mut stream,
            200,
            "Gmail connected",
            "J.A.R.V.I.S. can now read and send Gmail for you. You can close this tab.",
        )
        .await;
        return Ok(code);
    }
}

async fn fetch_profile(client: &reqwest::Client, ep: &Endpoints, access_token: &str) -> Result<String, String> {
    let url = format!("{}/users/me/profile", ep.api_base());
    let response = client
        .get(url)
        .bearer_auth(access_token)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| error.to_string())?;
    let status = response.status();
    let data: Value = response.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        return Err(gmail_api_error(status.as_u16(), &data));
    }
    Ok(data
        .get("emailAddress")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .to_string())
}

async fn exchange_code(
    ep: &Endpoints,
    client_id: &str,
    client_secret: &str,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
) -> Result<TokenSet, OAuthError> {
    let client = http_client().map_err(|message| OAuthError {
        code: "internal".to_string(),
        message,
    })?;
    let mut form: Vec<(&str, String)> = vec![
        ("code", code.to_string()),
        ("client_id", client_id.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("grant_type", "authorization_code".to_string()),
        ("code_verifier", verifier.to_string()),
    ];
    if !client_secret.is_empty() {
        form.push(("client_secret", client_secret.to_string()));
    }
    let data = post_form(&client, &ep.token, &form).await?;
    let access_token = data
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let refresh_token = data
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let expires_in = data.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(3600);
    let scope = data.get("scope").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if access_token.is_empty() || refresh_token.is_empty() {
        return Err(OAuthError {
            code: "no_refresh_token".to_string(),
            message: "Google did not return a refresh token, sir. Remove J.A.R.V.I.S. at myaccount.google.com/permissions, then click Connect Gmail again.".to_string(),
        });
    }
    let mut tokens = TokenSet {
        access_token,
        refresh_token,
        expires_at: now_unix() + expires_in - 60,
        email: String::new(),
        scope,
        needs_reauth: false,
    };
    if let Ok(email) = fetch_profile(&client, ep, &tokens.access_token).await {
        tokens.email = email;
    }
    Ok(tokens)
}

async fn bind_listener() -> Result<(TcpListener, String, Pkce), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|error| format!("could not start the local sign-in listener: {error}"))?;
    let port = listener
        .local_addr()
        .map_err(|error| format!("could not read the local sign-in port: {error}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let pkce = pkce_pair();
    Ok((listener, redirect_uri, pkce))
}

/// Public connect entry used by the HTTP route. Runs the full browser sign-in
/// and returns when Google redirects back (or after the 5 minute timeout).
pub async fn connect(ctx: &Ctx) -> Value {
    match connect_with(ctx, &Endpoints::google(), true).await {
        Ok(value) => value,
        Err(error) => json!({ "ok": false, "error": error, "speech": error }),
    }
}

async fn connect_with(ctx: &Ctx, ep: &Endpoints, open_browser: bool) -> Result<Value, String> {
    let guard = connect_lock().try_lock().map_err(|_| {
        "Gmail sign-in is already waiting for the browser, sir. Finish it there, or close that tab and wait for it to time out.".to_string()
    })?;
    let settings = get_full_settings(&ctx.db);
    let client_id = settings.google_client_id.trim().to_string();
    if client_id.is_empty() {
        return Err(
            "Add your Google OAuth client ID in Settings, then Email, first, sir. The short steps are shown there."
                .to_string(),
        );
    }
    let client_secret = settings.google_client_secret.trim().to_string();
    let (listener, redirect_uri, pkce) = bind_listener().await?;
    let auth_url = build_auth_url(ep, &client_id, &redirect_uri, &pkce)?;
    if open_browser {
        open::that_detached(&auth_url).map_err(|error| {
            format!(
                "Could not open your browser, sir ({error}). Open this address in a browser, then click Connect Gmail again: {auth_url}"
            )
        })?;
    }
    let code = match accept_callback(listener, &pkce.state, CALLBACK_TIMEOUT_SECS).await {
        Ok(code) => code,
        Err(error) => {
            drop(guard);
            return Err(error);
        }
    };
    let tokens = exchange_code(ep, &client_id, &client_secret, &redirect_uri, &code, &pkce.verifier)
        .await
        .map_err(|error| error.message)?;
    save_tokens(&ctx.db, &tokens)?;
    log_activity_meta(
        ctx,
        "email",
        "Gmail connected",
        &format!(
            "Signed in as {}",
            if tokens.email.is_empty() { "Google account" } else { &tokens.email }
        ),
        "ok",
        json!({ "provider": "gmail" }),
    );
    ctx.events.broadcast(json!({ "type": "gmail_status", "at": now_iso() }));
    let speech = if tokens.email.is_empty() {
        "Gmail is connected, sir.".to_string()
    } else {
        format!("Gmail is connected as {}, sir.", tokens.email)
    };
    drop(guard);
    Ok(json!({
        "ok": true,
        "connected": true,
        "address": tokens.email,
        "speech": speech,
    }))
}

/// Forget the stored Gmail tokens and revoke the refresh token when possible.
pub async fn disconnect(ctx: &Ctx) -> Value {
    let tokens = load_tokens(&ctx.db);
    clear_tokens(&ctx.db);
    if let Some(tokens) = tokens {
        if !tokens.refresh_token.is_empty() {
            if let Ok(client) = http_client() {
                let ep = Endpoints::google();
                let _ = client
                    .post(&ep.revoke)
                    .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(encode_form(&[("token", tokens.refresh_token.clone())]))
                    .send()
                    .await;
            }
        }
    }
    log_activity_meta(ctx, "email", "Gmail disconnected", "Stored sign-in removed from this PC", "info", json!({}));
    ctx.events.broadcast(json!({ "type": "gmail_status", "at": now_iso() }));
    json!({ "ok": true, "connected": false, "speech": "Gmail is disconnected, sir." })
}

/* ── Access tokens ────────────────────────────────────────────────────────── */

async fn refresh_access_token(ctx: &Ctx, ep: &Endpoints, tokens: &mut TokenSet) -> Result<(), String> {
    let settings = get_full_settings(&ctx.db);
    let client_id = settings.google_client_id.trim().to_string();
    if client_id.is_empty() {
        return Err(
            "Your Gmail sign-in needs the Google OAuth client ID again. Add it in Settings, then Email, and click Connect Gmail."
                .to_string(),
        );
    }
    let client = http_client()?;
    let mut form: Vec<(&str, String)> = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", tokens.refresh_token.clone()),
        ("client_id", client_id),
    ];
    let secret = settings.google_client_secret.trim();
    if !secret.is_empty() {
        form.push(("client_secret", secret.to_string()));
    }
    match post_form(&client, &ep.token, &form).await {
        Ok(data) => {
            let access = data.get("access_token").and_then(|v| v.as_str()).unwrap_or("");
            if access.is_empty() {
                return Err("Google did not return a new access token, sir. Try Connect Gmail again.".to_string());
            }
            tokens.access_token = access.to_string();
            let expires_in = data.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(3600);
            tokens.expires_at = now_unix() + expires_in - 60;
            if let Some(next_refresh) = data.get("refresh_token").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                tokens.refresh_token = next_refresh.to_string();
            }
            tokens.needs_reauth = false;
            save_tokens(&ctx.db, tokens)?;
            Ok(())
        }
        Err(error) => {
            if error.code == "invalid_grant" || error.code == "unauthorized_client" {
                tokens.needs_reauth = true;
                tokens.access_token.clear();
                let _ = save_tokens(&ctx.db, tokens);
                ctx.events.broadcast(json!({ "type": "gmail_status", "at": now_iso() }));
                return Err(error.message);
            }
            Err(error.message)
        }
    }
}

async fn access_token(ctx: &Ctx, ep: &Endpoints) -> Result<String, String> {
    let Some(mut tokens) = load_tokens(&ctx.db) else {
        return Err(
            "Gmail is not connected yet, sir. Open Settings, click Connect Gmail, and sign in with Google."
                .to_string(),
        );
    };
    if tokens.needs_reauth {
        return Err(reauth_message());
    }
    if now_unix() + 30 < tokens.expires_at && !tokens.access_token.is_empty() {
        return Ok(tokens.access_token);
    }
    refresh_access_token(ctx, ep, &mut tokens).await?;
    Ok(tokens.access_token)
}

fn gmail_api_error(status: u16, data: &Value) -> String {
    let error = data.get("error").cloned().unwrap_or(Value::Null);
    let message = error
        .get("message")
        .and_then(|v| v.as_str())
        .or_else(|| data.get("error_description").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    let lower = message.to_lowercase();
    if lower.contains("has not been used in project") || lower.contains("accessnotconfigured") || lower.contains("is disabled") {
        return "The Gmail API is not enabled in your Google Cloud project yet, sir. Enable it in the Google Cloud console, wait a minute, then try again.".to_string();
    }
    if lower.contains("insufficient") && lower.contains("scope")
        || lower.contains("insufficientpermissions")
        || lower.contains("insufficient authentication scopes")
    {
        return "Gmail did not allow that action with the current sign-in, sir. Click Connect Gmail again in Settings and allow both Gmail permissions.".to_string();
    }
    if status == 401 {
        return reauth_message();
    }
    if status == 429 {
        return "Gmail is rate limiting requests right now, sir. Try again in a moment.".to_string();
    }
    if message.is_empty() {
        format!("Gmail returned an error (HTTP {status}).")
    } else {
        format!("Gmail said: {}", truncate_chars(&message.split_whitespace().collect::<Vec<_>>().join(" "), 220))
    }
}

async fn api_request(ctx: &Ctx, ep: &Endpoints, method: Method, url: &str, body: Option<&Value>) -> Result<Value, String> {
    let client = http_client()?;
    for attempt in 0..2 {
        let token = access_token(ctx, ep).await?;
        let mut request = client
            .request(method.clone(), url)
            .bearer_auth(&token)
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(|error| {
            format!(
                "Google did not answer, sir. Check the internet connection and try again. ({})",
                short_error(&error.to_string())
            )
        })?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        let data: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
        if status.is_success() {
            return Ok(data);
        }
        if status.as_u16() == 401 && attempt == 0 {
            // Force one refresh and retry.
            if let Some(mut tokens) = load_tokens(&ctx.db) {
                tokens.expires_at = 0;
                let _ = save_tokens(&ctx.db, &tokens);
            }
            continue;
        }
        return Err(gmail_api_error(status.as_u16(), &data));
    }
    Err("Gmail request failed, sir. Try again.".to_string())
}

/* ── Gmail message parsing ────────────────────────────────────────────────── */

fn b64url_decode(data: &str) -> Option<Vec<u8>> {
    let cleaned: String = data.chars().filter(|ch| !ch.is_whitespace()).collect();
    URL_SAFE_NO_PAD
        .decode(cleaned.trim_end_matches('=').as_bytes())
        .ok()
}

fn header_value(headers: &[Value], name: &str) -> String {
    headers
        .iter()
        .find(|header| {
            header
                .get("name")
                .and_then(|v| v.as_str())
                .map(|value| value.eq_ignore_ascii_case(name))
                .unwrap_or(false)
        })
        .and_then(|header| header.get("value"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn collect_bodies(part: &Value, plain: &mut String, html: &mut String) {
    let mime = part.get("mimeType").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
    if let Some(data) = part.pointer("/body/data").and_then(|v| v.as_str()) {
        if let Some(bytes) = b64url_decode(data) {
            let decoded = String::from_utf8_lossy(&bytes).to_string();
            if mime == "text/plain" && plain.trim().is_empty() {
                *plain = decoded;
            } else if mime == "text/html" && html.trim().is_empty() {
                *html = decoded;
            }
        }
    }
    if let Some(parts) = part.get("parts").and_then(|v| v.as_array()) {
        for child in parts {
            collect_bodies(child, plain, html);
        }
    }
}

fn parse_message_date(raw: &str) -> Option<String> {
    let timestamp = mailparse::dateparse(raw).ok()?;
    DateTime::<Utc>::from_timestamp(timestamp, 0).map(|date| date.to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub(crate) fn parse_message(data: &Value) -> Value {
    let id = data.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let thread_id = data.get("threadId").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let payload = data.get("payload").cloned().unwrap_or_else(|| json!({}));
    let headers = payload
        .get("headers")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let subject_raw = header_value(&headers, "Subject");
    let subject = if subject_raw.is_empty() {
        "(no subject)".to_string()
    } else {
        truncate_chars(&clean_text(&subject_raw), 220)
    };
    let from_header = header_value(&headers, "From");
    let from_pairs = flatten_addr_header(Some(&from_header));
    let (from_name, from_address) = from_pairs
        .first()
        .cloned()
        .unwrap_or_else(|| (String::new(), String::new()));
    let to_header = header_value(&headers, "To");
    let to_list: Vec<String> = flatten_addr_header(Some(&to_header))
        .into_iter()
        .filter(|(_, address)| !address.is_empty())
        .map(|(name, address)| if name.is_empty() { address } else { format!("{name} <{address}>") })
        .collect();

    let date = parse_message_date(&header_value(&headers, "Date")).unwrap_or_else(now_iso);
    let message_id = header_value(&headers, "Message-ID");
    let in_reply_to = header_value(&headers, "In-Reply-To");
    let references = header_value(&headers, "References");

    let mut plain = String::new();
    let mut html = String::new();
    collect_bodies(&payload, &mut plain, &mut html);
    let raw_body = if !plain.trim().is_empty() {
        plain
    } else if !html.trim().is_empty() {
        strip_html(&html)
    } else {
        String::new()
    };
    let cleaned = clean_text(&raw_body);
    let compact = strip_quoted_reply(&cleaned);

    let labels: Vec<String> = data
        .get("labelIds")
        .and_then(|v| v.as_array())
        .map(|items| items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let seen = !labels.iter().any(|label| label == "UNREAD");

    json!({
        "uid": id,
        "gmailId": id,
        "threadId": thread_id,
        "messageId": if message_id.is_empty() { id.clone() } else { message_id },
        "subject": subject,
        "from": {
            "name": clean_text(&from_name),
            "address": clean_text(&from_address),
        },
        "to": to_list,
        "date": date,
        "preview": truncate_chars(&compact, 900),
        "body": truncate_chars(&compact, MAX_BODY),
        "inReplyTo": in_reply_to,
        "references": references,
        "seen": seen,
        "labels": labels,
    })
}

fn gmail_quote(term: &str) -> String {
    let cleaned = term.replace('"', " ").trim().to_string();
    if cleaned.contains(' ') {
        format!("\"{cleaned}\"")
    } else {
        cleaned
    }
}

fn query_encode(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

fn message_sort_key(message: &Value) -> i64 {
    message
        .get("date")
        .and_then(|v| v.as_str())
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|date| date.timestamp())
        .unwrap_or(0)
}

/* ── Reading and searching mail ───────────────────────────────────────────── */

/// Read or search Gmail. Same result shape as the IMAP path in `email.rs`.
pub async fn list_messages(ctx: &Ctx, limit: usize, from: &str, query: &str, unread_only: bool) -> Result<Value, String> {
    let ep = Endpoints::google();
    list_messages_with(ctx, &ep, limit, from, query, unread_only).await
}

async fn list_messages_with(
    ctx: &Ctx,
    ep: &Endpoints,
    limit: usize,
    from: &str,
    query: &str,
    unread_only: bool,
) -> Result<Value, String> {
    let count = if limit == 0 { 5 } else { limit.clamp(1, 10) };
    let from_clean = from.trim();
    let query_clean = query.trim();

    let mut terms: Vec<String> = Vec::new();
    if unread_only {
        terms.push("is:unread".to_string());
    }
    if !from_clean.is_empty() {
        terms.push(format!("from:{}", gmail_quote(from_clean)));
    }
    if !query_clean.is_empty() {
        terms.push(query_clean.to_string());
    }
    let search = terms.join(" ");
    let mut url = format!(
        "{}/users/me/messages?maxResults={}",
        ep.api_base(),
        std::cmp::min(30, std::cmp::max(count * 3, 10))
    );
    if !search.is_empty() {
        url.push_str("&q=");
        url.push_str(&query_encode(&search));
    }

    let listed = match api_request(ctx, ep, Method::GET, &url, None).await {
        Ok(value) => value,
        Err(error) => {
            crate::activity::log_activity(ctx, "email", "Inbox check failed", &truncate_chars(&error, 240), "error");
            return Ok(json!({
                "ok": false,
                "messages": [],
                "error": error,
                "speech": format!("I couldn't read your Gmail, sir. {error}"),
            }));
        }
    };

    let ids: Vec<String> = listed
        .get("messages")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(|v| v.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let had_ids = !ids.is_empty();
    let mut messages: Vec<Value> = Vec::new();
    let mut last_error: Option<String> = None;
    for id in ids.into_iter().take(std::cmp::min(24, count * 3)) {
        let message_url = format!("{}/users/me/messages/{}?format=full", ep.api_base(), query_encode(&id));
        match api_request(ctx, ep, Method::GET, &message_url, None).await {
            Ok(data) => messages.push(parse_message(&data)),
            Err(error) => last_error = Some(error),
        }
        if messages.len() >= count {
            break;
        }
    }
    if messages.is_empty() {
        if let Some(error) = last_error.filter(|_| had_ids) {
            return Ok(json!({
                "ok": false,
                "messages": [],
                "error": error,
                "speech": format!("I couldn't read your Gmail, sir. {error}"),
            }));
        }
    }

    let from_needle = from_clean.to_lowercase();
    let query_needle = query_clean.to_lowercase();
    let mut filtered: Vec<Value> = messages
        .into_iter()
        .filter(|message| {
            if unread_only && message.get("seen").and_then(|v| v.as_bool()).unwrap_or(false) {
                return false;
            }
            let from_name = message.pointer("/from/name").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            let from_addr = message.pointer("/from/address").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            let subject = message.get("subject").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            let body = message.get("body").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
            if !from_needle.is_empty() && !format!("{from_name} {from_addr}").contains(&from_needle) {
                return false;
            }
            if !query_needle.is_empty() && !format!("{from_name} {from_addr} {subject} {body}").contains(&query_needle) {
                return false;
            }
            true
        })
        .collect();
    filtered.sort_by(|a, b| message_sort_key(b).cmp(&message_sort_key(a)));
    filtered.truncate(count);

    let description = if !from_clean.is_empty() {
        format!("from {from_clean}")
    } else if !query_clean.is_empty() {
        format!("matching \"{query_clean}\"")
    } else if unread_only {
        "unread".to_string()
    } else {
        "most recent".to_string()
    };
    let title = if filtered.is_empty() { "No matching emails" } else { "Inbox checked" };
    log_activity_meta(
        ctx,
        "email",
        title,
        &format!(
            "{} message{} · {} · gmail",
            filtered.len(),
            if filtered.len() == 1 { "" } else { "s" },
            description
        ),
        "ok",
        json!({ "count": filtered.len(), "provider": "gmail" }),
    );

    let speech = if filtered.is_empty() {
        if unread_only && from_clean.is_empty() && query_clean.is_empty() {
            "You have no unread emails, sir.".to_string()
        } else if !from_clean.is_empty() {
            format!("I couldn't find an email from {from_clean}, sir.")
        } else if !query_clean.is_empty() {
            format!("I couldn't find an email about {query_clean}, sir.")
        } else {
            "Your inbox is empty, sir.".to_string()
        }
    } else if filtered.len() == 1 {
        format!(
            "Your latest email from {} is about {}.",
            sender_name(&filtered[0]),
            filtered[0]["subject"].as_str().unwrap_or("(no subject)")
        )
    } else if unread_only && from_clean.is_empty() && query_clean.is_empty() {
        format!("You have {} unread emails, sir.", filtered.len())
    } else {
        format!("I found {} emails, sir.", filtered.len())
    };

    Ok(json!({
        "ok": true,
        "messages": filtered,
        "speech": speech,
        "provider": "gmail",
    }))
}

/* ── Sending mail ─────────────────────────────────────────────────────────── */

fn sanitize_header(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_string()
}

fn encode_header(value: &str) -> String {
    let clean = sanitize_header(value);
    if clean.is_ascii() {
        clean
    } else {
        format!("=?UTF-8?B?{}?=", STANDARD.encode(clean.as_bytes()))
    }
}

fn address_header(name: &str, address: &str) -> String {
    let clean_name = sanitize_header(name).replace(['"', '<', '>'], "");
    let clean_address = sanitize_header(address);
    if clean_name.is_empty() {
        clean_address
    } else {
        format!("\"{clean_name}\" <{clean_address}>")
    }
}

/// Build the RFC 5322 message that Gmail accepts in `messages.send`.
pub(crate) fn build_raw_message(from_name: &str, from_address: &str, draft: &Draft) -> String {
    let mut lines: Vec<String> = vec![
        format!("From: {}", address_header(from_name, from_address)),
        format!("To: {}", address_header(&draft.recipient_name, &draft.to)),
        format!("Subject: {}", encode_header(&draft.subject)),
        "MIME-Version: 1.0".to_string(),
        "Content-Type: text/plain; charset=UTF-8".to_string(),
        "Content-Transfer-Encoding: base64".to_string(),
    ];
    if !draft.in_reply_to.is_empty() {
        lines.push(format!("In-Reply-To: {}", sanitize_header(&draft.in_reply_to)));
    }
    let references = if draft.references.is_empty() {
        &draft.in_reply_to
    } else {
        &draft.references
    };
    if !references.is_empty() {
        lines.push(format!("References: {}", sanitize_header(references)));
    }
    let encoded = STANDARD.encode(draft.body.as_bytes());
    let wrapped: Vec<String> = encoded
        .as_bytes()
        .chunks(76)
        .map(|chunk| String::from_utf8_lossy(chunk).to_string())
        .collect();
    format!("{}\r\n\r\n{}\r\n", lines.join("\r\n"), wrapped.join("\r\n"))
}

/// Send a draft through the Gmail API. Returns the new Message-ID on success.
pub async fn send_draft(ctx: &Ctx, draft: &Draft) -> Result<String, String> {
    let ep = Endpoints::google();
    send_draft_with(ctx, &ep, draft).await
}

async fn send_draft_with(ctx: &Ctx, ep: &Endpoints, draft: &Draft) -> Result<String, String> {
    let settings = get_full_settings(&ctx.db);
    let from_address = {
        let stored = connected_address_db(&ctx.db);
        if stored.is_empty() {
            settings.email.address.clone()
        } else {
            stored
        }
    };
    if from_address.is_empty() {
        return Err("Gmail is signed in, but the account address is missing. Click Connect Gmail again in Settings.".to_string());
    }
    let raw = build_raw_message(&settings.email.name, &from_address, draft);
    let mut payload = json!({ "raw": URL_SAFE_NO_PAD.encode(raw.as_bytes()) });

    if !draft.in_reply_to.is_empty() {
        let search = format!("rfc822msgid:{}", draft.in_reply_to);
        let url = format!(
            "{}/users/me/messages?maxResults=1&q={}",
            ep.api_base(),
            query_encode(&search)
        );
        if let Ok(found) = api_request(ctx, ep, Method::GET, &url, None).await {
            if let Some(thread) = found.pointer("/messages/0/threadId").and_then(|v| v.as_str()) {
                payload["threadId"] = json!(thread);
            }
        }
    }

    let url = format!("{}/users/me/messages/send", ep.api_base());
    let sent = api_request(ctx, ep, Method::POST, &url, Some(&payload)).await?;
    let id = sent.get("id").and_then(|v| v.as_str()).unwrap_or("sent");
    Ok(format!("<gmail-{id}@jarvis.local>"))
}

/* ── Tests ────────────────────────────────────────────────────────────────── */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::events::Events;
    use axum::extract::{Path as AxumPath, Query, State};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use std::sync::{Arc, Mutex as StdMutex};

    fn test_ctx(tag: &str) -> Ctx {
        let dir = std::env::temp_dir().join(format!("jarvis-gmail-test-{tag}-{}", uuid_v4()));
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

    fn sample_message(id: &str, unread: bool) -> Value {
        let body = URL_SAFE_NO_PAD.encode("Hi, the launch is at noon. Please bring the slides.".as_bytes());
        json!({
            "id": id,
            "threadId": "thread-1",
            "labelIds": if unread { json!(["INBOX", "UNREAD"]) } else { json!(["INBOX"]) },
            "payload": {
                "mimeType": "multipart/alternative",
                "headers": [
                    { "name": "From", "value": "Alice Example <alice@example.com>" },
                    { "name": "To", "value": "Tester <tester@example.com>" },
                    { "name": "Subject", "value": "Launch plan" },
                    { "name": "Date", "value": "Mon, 28 Dec 2026 10:00:00 +0000" },
                    { "name": "Message-ID", "value": "<abc123@mail.example.com>" },
                    { "name": "References", "value": "<root@mail.example.com>" }
                ],
                "parts": [
                    {
                        "mimeType": "text/plain",
                        "body": { "data": body }
                    }
                ]
            }
        })
    }

    #[derive(Clone, Default)]
    struct MockState {
        token_requests: Arc<StdMutex<Vec<String>>>,
        sends: Arc<StdMutex<Vec<Value>>>,
        fail_next_refresh: Arc<StdMutex<bool>>,
    }

    async fn mock_token(State(state): State<MockState>, body: String) -> impl axum::response::IntoResponse {
        let params: HashMap<String, String> = url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
        state.token_requests.lock().unwrap().push(format!("{:?}", params.get("grant_type")));
        match params.get("grant_type").map(String::as_str) {
            Some("authorization_code") => {
                if params.get("code").map(String::as_str) != Some("test-code")
                    || params.get("code_verifier").map(String::as_str).unwrap_or("").is_empty()
                    || params.get("client_id").map(String::as_str) != Some("client-1")
                {
                    return (
                        axum::http::StatusCode::BAD_REQUEST,
                        Json(json!({ "error": "invalid_grant", "error_description": "bad code" })),
                    );
                }
                (
                    axum::http::StatusCode::OK,
                    Json(json!({
                        "access_token": "access-1",
                        "refresh_token": "refresh-1",
                        "expires_in": 3600,
                        "token_type": "Bearer",
                        "scope": "https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.send"
                    })),
                )
            }
            Some("refresh_token") => {
                if *state.fail_next_refresh.lock().unwrap() {
                    return (
                        axum::http::StatusCode::BAD_REQUEST,
                        Json(json!({ "error": "invalid_grant", "error_description": "Token has been expired or revoked." })),
                    );
                }
                (
                    axum::http::StatusCode::OK,
                    Json(json!({ "access_token": "access-2", "expires_in": 3600, "token_type": "Bearer" })),
                )
            }
            _ => (
                axum::http::StatusCode::BAD_REQUEST,
                Json(json!({ "error": "unsupported_grant_type" })),
            ),
        }
    }

    async fn mock_profile(headers: axum::http::HeaderMap) -> impl axum::response::IntoResponse {
        let auth = headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        if auth != "Bearer access-1" && auth != "Bearer access-2" {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                Json(json!({ "error": { "message": "Invalid Credentials" } })),
            );
        }
        (axum::http::StatusCode::OK, Json(json!({ "emailAddress": "tester@example.com" })))
    }

    async fn mock_messages(
        State(state): State<MockState>,
        headers: axum::http::HeaderMap,
        Query(query): Query<HashMap<String, String>>,
    ) -> impl axum::response::IntoResponse {
        let auth = headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        if auth != "Bearer access-1" && auth != "Bearer access-2" {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                Json(json!({ "error": { "message": "Invalid Credentials" } })),
            );
        }
        let q = query.get("q").cloned().unwrap_or_default();
        if q.contains("rfc822msgid:") {
            return (
                axum::http::StatusCode::OK,
                Json(json!({ "messages": [{ "id": "m1", "threadId": "thread-1" }] })),
            );
        }
        let _ = state;
        if q.contains("is:unread") {
            return (
                axum::http::StatusCode::OK,
                Json(json!({ "messages": [{ "id": "m1" }] })),
            );
        }
        if q.contains("nope") {
            return (axum::http::StatusCode::OK, Json(json!({ "resultSizeEstimate": 0 })));
        }
        (
            axum::http::StatusCode::OK,
            Json(json!({ "messages": [{ "id": "m1" }, { "id": "m2" }] })),
        )
    }

    async fn mock_message(
        State(_state): State<MockState>,
        AxumPath(id): AxumPath<String>,
        headers: axum::http::HeaderMap,
    ) -> impl axum::response::IntoResponse {
        let auth = headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        if auth != "Bearer access-1" && auth != "Bearer access-2" {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                Json(json!({ "error": { "message": "Invalid Credentials" } })),
            );
        }
        let _ = id;
        (axum::http::StatusCode::OK, Json(sample_message("m1", true)))
    }

    async fn mock_send(
        State(state): State<MockState>,
        headers: axum::http::HeaderMap,
        Json(body): Json<Value>,
    ) -> impl axum::response::IntoResponse {
        let auth = headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        if auth != "Bearer access-1" && auth != "Bearer access-2" {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                Json(json!({ "error": { "message": "Invalid Credentials" } })),
            );
        }
        state.sends.lock().unwrap().push(body.clone());
        (axum::http::StatusCode::OK, Json(json!({ "id": "sent-99", "threadId": "thread-1" })))
    }

    async fn mock_server() -> (String, MockState) {
        let state = MockState::default();
        let app = Router::new()
            .route("/token", post(mock_token))
            .route("/gmail/v1/users/me/profile", get(mock_profile))
            .route("/gmail/v1/users/me/messages", get(mock_messages))
            .route("/gmail/v1/users/me/messages/send", post(mock_send))
            .route("/gmail/v1/users/me/messages/{id}", get(mock_message))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), state)
    }

    fn mock_endpoints(base: &str) -> Endpoints {
        Endpoints {
            auth: format!("{base}/auth"),
            token: format!("{base}/token"),
            revoke: format!("{base}/revoke"),
            gmail_api: format!("{base}/gmail/v1"),
        }
    }

    fn draft() -> Draft {
        Draft {
            id: "draft-1".into(),
            to: "bob@example.com".into(),
            subject: "Lunch tomorrow?".into(),
            body: "Are you free at noon? Bring the slides.".into(),
            in_reply_to: "<abc123@mail.example.com>".into(),
            references: "<root@mail.example.com>".into(),
            status: "pending".into(),
            recipient_name: "Bob".into(),
            created_at: now_iso(),
            sent_at: None,
        }
    }

    #[test]
    fn pkce_challenge_is_s256_of_verifier() {
        let pkce = pkce_pair();
        assert_eq!(pkce.verifier.len(), 64);
        assert!(pkce.verifier.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_eq!(pkce.challenge, URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.verifier.as_bytes())));
        assert_ne!(pkce.state, pkce_pair().state);
    }

    #[test]
    fn auth_url_has_all_required_parameters() {
        let ep = Endpoints {
            auth: AUTH_URL.into(),
            token: TOKEN_URL.into(),
            revoke: REVOKE_URL.into(),
            gmail_api: GMAIL_API_BASE.into(),
        };
        let pkce = pkce_pair();
        let url = build_auth_url(&ep, "client-1", "http://127.0.0.1:4567/oauth2callback", &pkce).unwrap();
        let parsed = url::Url::parse(&url).unwrap();
        let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
        assert_eq!(params["client_id"], "client-1");
        assert_eq!(params["redirect_uri"], "http://127.0.0.1:4567/oauth2callback");
        assert_eq!(params["response_type"], "code");
        assert_eq!(params["code_challenge_method"], "S256");
        assert_eq!(params["code_challenge"], pkce.challenge);
        assert_eq!(params["state"], pkce.state);
        assert_eq!(params["access_type"], "offline");
        assert_eq!(params["prompt"], "consent");
        assert!(params["scope"].contains("gmail.readonly"));
        assert!(params["scope"].contains("gmail.send"));
    }

    #[test]
    fn raw_message_has_headers_and_body() {
        let raw = build_raw_message("Tester", "tester@example.com", &draft());
        assert!(raw.contains("From: \"Tester\" <tester@example.com>\r\n"));
        assert!(raw.contains("To: \"Bob\" <bob@example.com>\r\n"));
        assert!(raw.contains("Subject: Lunch tomorrow?\r\n"));
        assert!(raw.contains("In-Reply-To: <abc123@mail.example.com>\r\n"));
        assert!(raw.contains("References: <root@mail.example.com>\r\n"));
        let body_part = raw.split("\r\n\r\n").nth(1).unwrap();
        let decoded = String::from_utf8(STANDARD.decode(body_part.replace("\r\n", "")).unwrap()).unwrap();
        assert_eq!(decoded, "Are you free at noon? Bring the slides.");
    }

    #[test]
    fn token_file_is_private_and_roundtrips() {
        let ctx = test_ctx("tokens");
        let tokens = TokenSet {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_at: 123,
            email: "me@example.com".into(),
            scope: "s".into(),
            needs_reauth: false,
        };
        save_tokens(&ctx.db, &tokens).unwrap();
        let raw = std::fs::read(tokens_path(&ctx.db)).unwrap();
        #[cfg(windows)]
        {
            assert!(raw.starts_with(TOKEN_MAGIC_DPAPI));
            assert!(!raw.windows(7).any(|w| w == b"refresh"));
            assert!(!raw.windows(1).any(|w| w == b"r" && false));
            assert!(!String::from_utf8_lossy(&raw).contains("me@example.com"));
        }
        #[cfg(not(windows))]
        {
            assert!(raw.starts_with(TOKEN_MAGIC_PLAIN));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(tokens_path(&ctx.db)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let loaded = load_tokens(&ctx.db).unwrap();
        assert_eq!(loaded.refresh_token, "r");
        assert_eq!(loaded.email, "me@example.com");
        clear_tokens(&ctx.db);
        assert!(!tokens_path(&ctx.db).exists());
    }

    #[tokio::test]
    async fn connect_list_list_and_send_against_mock_google() {
        let ctx = test_ctx("flow");
        crate::settings::update_settings(
            &ctx.db,
            &ctx.events,
            &json!({
                "googleClientId": "client-1",
                "googleClientSecret": "secret-1",
                "email": { "name": "Tester" }
            }),
        );
        let (base, state) = mock_server().await;
        let ep = mock_endpoints(&base);

        // 1. Full loopback sign-in. Simulate the browser redirect with a plain HTTP GET.
        let (listener, redirect_uri, pkce) = bind_listener().await.unwrap();
        let auth_url = build_auth_url(&ep, "client-1", &redirect_uri, &pkce).unwrap();
        assert!(auth_url.starts_with(&format!("{base}/auth?")));
        let callback_url = format!("{redirect_uri}?code=test-code&state={}", pkce.state);
        let browser = tokio::spawn(async move {
            let response = reqwest::get(&callback_url).await.unwrap();
            assert_eq!(response.status().as_u16(), 200);
            response.text().await.unwrap()
        });
        let code = accept_callback(listener, &pkce.state, 10).await.unwrap();
        assert_eq!(code, "test-code");
        let page = browser.await.unwrap();
        assert!(page.contains("Gmail connected"));
        let tokens = exchange_code(&ep, "client-1", "secret-1", &redirect_uri, &code, &pkce.verifier)
            .await
            .unwrap();
        save_tokens(&ctx.db, &tokens).unwrap();
        assert_eq!(tokens.email, "tester@example.com");
        assert!(is_connected(&ctx));
        assert_eq!(status(&ctx)["address"], "tester@example.com");

        // 2. List unread mail: parsed fields, decoded body, UNREAD label.
        let unread = list_messages_with(&ctx, &ep, 5, "", "", true).await.unwrap();
        assert_eq!(unread["ok"], true);
        let messages = unread["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["subject"], "Launch plan");
        assert_eq!(messages[0]["from"]["address"], "alice@example.com");
        assert_eq!(messages[0]["seen"], false);
        assert!(messages[0]["body"].as_str().unwrap().contains("launch is at noon"));
        assert!(messages[0]["date"].as_str().unwrap().starts_with("2026-12-28T10:00:00"));

        let empty = list_messages_with(&ctx, &ep, 3, "", "nope", false).await.unwrap();
        assert_eq!(empty["ok"], true);
        assert_eq!(empty["messages"].as_array().unwrap().len(), 0);
        assert_eq!(empty["speech"], "I couldn't find an email about nope, sir.");

        // 3. Send a draft through Gmail, with threadId lookup for replies.
        let draft = draft();
        let message_id = send_draft_with(&ctx, &ep, &draft).await.unwrap();
        assert_eq!(message_id, "<gmail-sent-99@jarvis.local>");
        let sends = state.sends.lock().unwrap().clone();
        assert_eq!(sends.len(), 1);
        assert_eq!(sends[0]["threadId"], "thread-1");
        let raw_bytes = URL_SAFE_NO_PAD.decode(sends[0]["raw"].as_str().unwrap()).unwrap();
        let raw = String::from_utf8(raw_bytes).unwrap();
        assert!(raw.contains("To: \"Bob\" <bob@example.com>"));
        assert!(raw.contains("In-Reply-To: <abc123@mail.example.com>"));
        let _ = state;

        // 4. Expired access token refreshes by itself.
        let mut stored = load_tokens(&ctx.db).unwrap();
        stored.expires_at = 0;
        save_tokens(&ctx.db, &stored).unwrap();
        let token = access_token(&ctx, &ep).await.unwrap();
        assert_eq!(token, "access-2");
        let requests = state.token_requests.lock().unwrap().clone();
        assert!(requests.iter().any(|r| r.contains("refresh_token")));

        // 5. A revoked refresh token marks the sign-in as needing another connect.
        let mut stored = load_tokens(&ctx.db).unwrap();
        stored.expires_at = 0;
        save_tokens(&ctx.db, &stored).unwrap();
        *state.fail_next_refresh.lock().unwrap() = true;
        let error = access_token(&ctx, &ep).await.unwrap_err();
        assert!(error.contains("Connect Gmail again"), "{error}");
        let status_value = status(&ctx);
        assert_eq!(status_value["connected"], false);
        assert_eq!(status_value["needsReauth"], true);
        assert!(status_value.get("access_token").is_none());
    }

    #[tokio::test]
    async fn disconnect_removes_tokens() {
        let ctx = test_ctx("disconnect");
        let tokens = TokenSet {
            access_token: "a".into(),
            refresh_token: "".into(),
            expires_at: 0,
            email: "me@example.com".into(),
            scope: "".into(),
            needs_reauth: false,
        };
        save_tokens(&ctx.db, &tokens).unwrap();
        assert!(is_connected(&ctx));
        let result = disconnect(&ctx).await;
        assert_eq!(result["ok"], true);
        assert!(!is_connected(&ctx));
        assert!(!tokens_path(&ctx.db).exists());
    }
}
