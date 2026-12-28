//! Email reading (IMAP) and sending (SMTP) — port of `backend/src/services/email.js`.
//!
//! IMAP uses `async-imap` over a tokio-rustls stream (pure Rust TLS, so no
//! OpenSSL is needed on Linux or Windows). SMTP uses `lettre` with rustls.
//! When no mailbox is configured, `send_draft` returns a `mailto:` link just
//! like the Node backend.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use async_imap::types::Fetch;
use async_imap::{Client, Session};
use chrono::{DateTime, SecondsFormat, Utc};
use futures_util::StreamExt;
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use mailparse::{addrparse, dateparse, parse_mail, MailAddr, MailHeaderMap};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use regex::Regex;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::RootCertStore;
use tokio_rustls::TlsConnector;

use crate::activity::log_activity;
use crate::db::Draft;
use crate::settings::{get_email_config, is_email_configured, EmailConfig};
use crate::util::{now_iso, truncate_chars, uuid_v4};
use crate::Ctx;

const MAX_BODY: usize = 6000;
const MAILBOX: &str = "INBOX";

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

/* ── Text helpers ────────────────────────────────────────────────────────── */

pub(crate) fn strip_html(html: &str) -> String {
    static SCRIPT: OnceLock<Regex> = OnceLock::new();
    static STYLE: OnceLock<Regex> = OnceLock::new();
    static BR: OnceLock<Regex> = OnceLock::new();
    static P: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    let mut text = re(&SCRIPT, r"(?is)<script[^>]*>.*?</script>").replace_all(html, " ").into_owned();
    text = re(&STYLE, r"(?is)<style[^>]*>.*?</style>").replace_all(&text, " ").into_owned();
    text = re(&BR, r"(?i)<br\s*/?>").replace_all(&text, "\n").into_owned();
    text = re(&P, r"(?i)</p>").replace_all(&text, "\n").into_owned();
    text = re(&TAG, r"<[^>]+>").replace_all(&text, " ").into_owned();
    text = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    text
}

pub fn clean_text(value: &str) -> String {
    static TRAILING_SPACE: OnceLock<Regex> = OnceLock::new();
    static MANY_NEWLINES: OnceLock<Regex> = OnceLock::new();
    static MANY_SPACES: OnceLock<Regex> = OnceLock::new();
    let mut text = value.replace("\r\n", "\n");
    text = re(&TRAILING_SPACE, r"[ \t]+\n").replace_all(&text, "\n").into_owned();
    text = re(&MANY_NEWLINES, r"\n{3,}").replace_all(&text, "\n\n").into_owned();
    text = re(&MANY_SPACES, r"[ \t]{2,}").replace_all(&text, " ").into_owned();
    text.trim().to_string()
}

/// Remove quoted replies and forwarded-message boilerplate.
pub fn strip_quoted_reply(text: &str) -> String {
    static ON_WROTE: OnceLock<Regex> = OnceLock::new();
    static ORIGINAL: OnceLock<Regex> = OnceLock::new();
    static FROM_LINE: OnceLock<Regex> = OnceLock::new();
    static UNDERSCORES: OnceLock<Regex> = OnceLock::new();
    let mut kept: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let trimmed = line.trim();
        if re(&ON_WROTE, r"(?i)^On .+ wrote:$").is_match(trimmed) {
            break;
        }
        if re(&ORIGINAL, r"(?i)^-{2,}\s*Original Message\s*-{2,}$").is_match(trimmed) {
            break;
        }
        if re(&FROM_LINE, r"(?i)^From:\s.+").is_match(trimmed) && kept.len() > 2 {
            break;
        }
        if re(&UNDERSCORES, r"^_{5,}$").is_match(trimmed) {
            break;
        }
        if trimmed.starts_with('>') {
            continue;
        }
        kept.push(line);
    }
    let result = clean_text(&kept.join("\n"));
    if result.is_empty() {
        clean_text(text)
    } else {
        result
    }
}

fn friendly_email_error(error: &str) -> String {
    static COLLAPSE: OnceLock<Regex> = OnceLock::new();
    static AUTH: OnceLock<Regex> = OnceLock::new();
    static CERT: OnceLock<Regex> = OnceLock::new();
    static NET: OnceLock<Regex> = OnceLock::new();
    let raw_input = if error.trim().is_empty() { "Unknown email error" } else { error };
    let raw = re(&COLLAPSE, r"\s+").replace_all(raw_input, " ").trim().to_string();
    if re(&AUTH, r"(?i)auth|login|credential|password|invalid user").is_match(&raw) {
        return "The mail server rejected the login. Check the address, password, or app password.".into();
    }
    if re(&CERT, r"(?i)self.signed|certificate").is_match(&raw) {
        return "The mail server has a certificate problem.".into();
    }
    if re(&NET, r"(?i)timeout|timed out|ETIMEDOUT|ECONNREFUSED|ENOTFOUND|EAI_AGAIN").is_match(&raw) {
        return "The mail server did not respond. Check the server name, port, and internet connection.".into();
    }
    truncate_chars(&raw, 240)
}

/// Display name of a message sender (or the local part of the address).
pub fn sender_name(message: &Value) -> String {
    let name = message.pointer("/from/name").and_then(|v| v.as_str()).unwrap_or("");
    if !name.is_empty() {
        return name.to_string();
    }
    let address = message.pointer("/from/address").and_then(|v| v.as_str()).unwrap_or("");
    if address.is_empty() {
        "someone".to_string()
    } else {
        address.split('@').next().unwrap_or("someone").to_string()
    }
}

fn sender_name_parts(name: &str, address: &str) -> String {
    if !name.is_empty() {
        name.to_string()
    } else if !address.is_empty() {
        address.split('@').next().unwrap_or("someone").to_string()
    } else {
        "someone".to_string()
    }
}

/* ── Status ──────────────────────────────────────────────────────────────── */

/// Same keys as `emailStatus()` in the Node backend, plus Gmail sign-in state.
pub fn email_status(ctx: &Ctx) -> Value {
    let email = get_email_config(&ctx.db);
    let gmail = crate::gmail::status_db(&ctx.db);
    let gmail_connected = gmail["connected"].as_bool().unwrap_or(false);
    let imap_configured = is_email_configured(&email);
    let gmail_address = gmail["address"].as_str().unwrap_or("").to_string();
    json!({
        "configured": gmail_connected || imap_configured,
        "provider": if gmail_connected { "gmail" } else if imap_configured { "imap" } else { "none" },
        "address": if gmail_connected { gmail_address.clone() } else { email.address.clone() },
        "imapHost": email.imap_host,
        "gmailConnected": gmail_connected,
        "gmailAddress": gmail_address,
        "gmailNeedsReauth": gmail["needsReauth"].as_bool().unwrap_or(false),
    })
}

/* ── IMAP transport ──────────────────────────────────────────────────────── */

/// One concrete stream type so `Client`/`Session` have a single type parameter.
enum ImapStream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl fmt::Debug for ImapStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImapStream::Plain(_) => f.write_str("ImapStream::Plain"),
            ImapStream::Tls(_) => f.write_str("ImapStream::Tls"),
        }
    }
}

impl AsyncRead for ImapStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match &mut *self {
            ImapStream::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            ImapStream::Tls(stream) => Pin::new(stream.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ImapStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match &mut *self {
            ImapStream::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            ImapStream::Tls(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        match &mut *self {
            ImapStream::Plain(stream) => Pin::new(stream).poll_flush(cx),
            ImapStream::Tls(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        match &mut *self {
            ImapStream::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            ImapStream::Tls(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
        }
    }
}

type ImapClient = Client<ImapStream>;
type ImapSession = Session<ImapStream>;

fn tls_config() -> Arc<tokio_rustls::rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<tokio_rustls::rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            #[allow(deprecated)]
            let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
            let config = tokio_rustls::rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("valid TLS protocol versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

async fn with_timeout<F: Future>(secs: u64, fut: F, what: &str) -> Result<F::Output, String> {
    match timeout(Duration::from_secs(secs), fut).await {
        Ok(value) => Ok(value),
        Err(_) => Err(format!("{what} timed out")),
    }
}

fn account_user(email: &EmailConfig) -> String {
    if email.username.is_empty() {
        email.address.clone()
    } else {
        email.username.clone()
    }
}

async fn login_imap(email: &EmailConfig) -> Result<ImapSession, String> {
    let host = email.imap_host.trim().to_string();
    if host.is_empty() {
        return Err("IMAP host is not set.".into());
    }
    let port = if email.imap_port == 0 { 993 } else { email.imap_port };
    let tcp = with_timeout(12, TcpStream::connect((host.as_str(), port)), "connect")
        .await?
        .map_err(|error| friendly_email_error(&format!("connect {host}:{port}: {error}")))?;
    let _ = tcp.set_nodelay(true);
    let stream = if email.imap_secure {
        let server_name = ServerName::try_from(host.clone())
            .map_err(|_| format!("Invalid IMAP host name: {host}"))?;
        let connector = TlsConnector::from(tls_config());
        let tls = with_timeout(12, connector.connect(server_name, tcp), "TLS handshake")
            .await?
            .map_err(|error| friendly_email_error(&error.to_string()))?;
        ImapStream::Tls(Box::new(tls))
    } else {
        ImapStream::Plain(tcp)
    };
    let client = ImapClient::new(stream);
    let login = client.login(account_user(email), email.password.clone());
    let session = with_timeout(15, login, "login")
        .await?
        .map_err(|(error, _)| friendly_email_error(&error.to_string()))?;
    Ok(session)
}

async fn list_messages_with_session(
    email: &EmailConfig,
    limit: usize,
    from: &str,
    query: &str,
    unread_only: bool,
) -> Result<Vec<Value>, String> {
    let mut session = login_imap(email).await?;
    let mailbox = with_timeout(25, session.select(MAILBOX), "select mailbox")
        .await?
        .map_err(|error| friendly_email_error(&error.to_string()))?;
    let exists = mailbox.exists;
    let result = fetch_from_client(&mut session, exists, limit, from, query, unread_only).await;
    let _ = timeout(Duration::from_secs(5), session.logout()).await;
    result
}

fn imap_quote(term: &str) -> String {
    let cleaned = term.replace('\\', "\\\\").replace('"', "\\\"").replace(['\r', '\n'], " ");
    format!("\"{cleaned}\"")
}

/* ── Message parsing ─────────────────────────────────────────────────────── */

pub(crate) fn flatten_addr_header(header: Option<&str>) -> Vec<(String, String)> {
    let Some(value) = header else { return Vec::new() };
    if value.trim().is_empty() {
        return Vec::new();
    }
    match addrparse(value) {
        Ok(list) => {
            let mut out = Vec::new();
            for item in list.iter() {
                match item {
                    MailAddr::Single(info) => {
                        out.push((info.display_name.clone().unwrap_or_default(), info.addr.clone()));
                    }
                    MailAddr::Group(group) => {
                        for info in &group.addrs {
                            out.push((info.display_name.clone().unwrap_or_default(), info.addr.clone()));
                        }
                    }
                }
            }
            out
        }
        Err(_) => Vec::new(),
    }
}

fn parse_fetch(fetch: &Fetch) -> Value {
    let uid = fetch.uid.unwrap_or(fetch.message as u32);
    let raw = fetch.body().unwrap_or(&[]);
    let parsed = parse_mail(raw).ok();

    let header = |name: &str| -> Option<String> {
        parsed
            .as_ref()
            .and_then(|p| p.headers.get_first_value(name))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };

    let subject = header("Subject").unwrap_or_else(|| "(no subject)".to_string());
    let subject = truncate_chars(&clean_text(&subject), 220);
    let message_id = header("Message-ID").unwrap_or_default();
    let in_reply_to = header("In-Reply-To").unwrap_or_default();
    let references = header("References").unwrap_or_default();

    let from_pairs = flatten_addr_header(header("From").as_deref());
    let (from_name, from_address) = from_pairs
        .first()
        .cloned()
        .unwrap_or_else(|| (String::new(), String::new()));
    let from = json!({
        "name": clean_text(&from_name),
        "address": clean_text(&from_address),
    });

    let to_list: Vec<String> = flatten_addr_header(header("To").as_deref())
        .into_iter()
        .filter(|(_, address)| !address.is_empty())
        .map(|(name, address)| {
            if name.is_empty() {
                address
            } else {
                format!("{name} <{address}>")
            }
        })
        .collect();

    let date = header("Date")
        .and_then(|value| dateparse(&value).ok())
        .and_then(|timestamp| DateTime::<Utc>::from_timestamp(timestamp, 0))
        .map(|dt| dt.to_rfc3339_opts(SecondsFormat::Millis, true))
        .unwrap_or_else(now_iso);

    let (mime, raw_body) = match parsed.as_ref() {
        Some(parsed) => (
            parsed.ctype.mimetype.clone(),
            parsed.get_body().unwrap_or_default(),
        ),
        None => (String::new(), String::new()),
    };
    let looks_html = mime == "text/html"
        || (raw_body.contains('<') && (raw_body.contains("</") || raw_body.contains("<br")));
    let text_body = if looks_html {
        strip_html(&raw_body)
    } else {
        raw_body
    };
    let text_body = clean_text(&text_body);
    let compact_body = strip_quoted_reply(&text_body);

    let seen = fetch.flags().any(|flag| matches!(flag, async_imap::types::Flag::Seen));

    json!({
        "uid": uid,
        "messageId": message_id,
        "subject": subject,
        "from": from,
        "to": to_list,
        "date": date,
        "preview": truncate_chars(&compact_body, 900),
        "body": truncate_chars(&compact_body, MAX_BODY),
        "inReplyTo": in_reply_to,
        "references": references,
        "seen": seen,
    })
}

async fn fetch_from_client(
    session: &mut ImapSession,
    total: u32,
    limit: usize,
    from: &str,
    query: &str,
    unread_only: bool,
) -> Result<Vec<Value>, String> {
    let fetch_limit = if unread_only {
        std::cmp::min(60, std::cmp::max(limit * 8, limit + 12))
    } else {
        std::cmp::min(30, std::cmp::max(std::cmp::max(limit * 3, limit + 4), 12))
    };
    let mut uids: Option<Vec<u32>> = None;

    let search: Option<Vec<u32>> = if !from.is_empty() {
        // Narrow by sender on the server, then filter by text locally.
        match with_timeout(25, session.uid_search(format!("FROM {}", imap_quote(from))), "search").await {
            Ok(Ok(found)) => {
                let mut list: Vec<u32> = found.into_iter().collect();
                list.sort_unstable();
                Some(list)
            }
            _ => None,
        }
    } else if !query.is_empty() {
        let q = imap_quote(query);
        let raw = format!("(OR (FROM {q}) (OR (SUBJECT {q}) (BODY {q})))");
        match with_timeout(25, session.uid_search(raw), "search").await {
            Ok(Ok(found)) => {
                let mut list: Vec<u32> = found.into_iter().collect();
                list.sort_unstable();
                Some(list)
            }
            _ => None,
        }
    } else if unread_only {
        match with_timeout(25, session.uid_search("UNSEEN"), "search").await {
            Ok(Ok(found)) => {
                let mut list: Vec<u32> = found.into_iter().collect();
                list.sort_unstable();
                Some(list)
            }
            _ => None,
        }
    } else {
        None
    };
    if let Some(found) = search {
        uids = Some(found);
    }

    let mut messages: Vec<Value> = Vec::new();
    let fetch_query = "(UID FLAGS BODY.PEEK[])";
    let non_empty_uids = uids.as_ref().filter(|list| !list.is_empty());
    if let Some(list) = non_empty_uids {
        let mut sorted = list.clone();
        sorted.sort_unstable();
        let start = sorted.len().saturating_sub(fetch_limit);
        let newest = &sorted[start..];
        let set = newest.iter().map(|uid| uid.to_string()).collect::<Vec<_>>().join(",");
        let stream = with_timeout(25, session.uid_fetch(set, fetch_query), "fetch")
            .await?
            .map_err(|error| friendly_email_error(&error.to_string()))?;
        futures_util::pin_mut!(stream);
        while let Some(item) = stream.next().await {
            let fetch = item.map_err(|error| friendly_email_error(&error.to_string()))?;
            messages.push(parse_fetch(&fetch));
        }
    } else if uids.is_none() || !from.is_empty() || !query.is_empty() {
        if let Some(list) = uids.as_ref() {
            if list.is_empty() && from.is_empty() && query.is_empty() {
                return Ok(Vec::new());
            }
        }
        if total > 0 {
            let fallback_count = if !query.is_empty() || !from.is_empty() || unread_only {
                std::cmp::min(60, total)
            } else {
                fetch_limit as u32
            };
            let start = std::cmp::max(1, total as i64 - fallback_count as i64 + 1);
            let range = format!("{start}:*");
            let stream = with_timeout(25, session.fetch(range, fetch_query), "fetch")
                .await?
                .map_err(|error| friendly_email_error(&error.to_string()))?;
            futures_util::pin_mut!(stream);
            while let Some(item) = stream.next().await {
                let fetch = item.map_err(|error| friendly_email_error(&error.to_string()))?;
                messages.push(parse_fetch(&fetch));
            }
        }
    }

    let from_needle = from.trim().to_lowercase();
    let query_needle = query.trim().to_lowercase();
    let mut filtered: Vec<Value> = messages
        .into_iter()
        .filter(|message| {
            if unread_only && message["seen"].as_bool().unwrap_or(false) {
                return false;
            }
            let from_name = message["from"]["name"].as_str().unwrap_or("").to_lowercase();
            let from_addr = message["from"]["address"].as_str().unwrap_or("").to_lowercase();
            let subject = message["subject"].as_str().unwrap_or("").to_lowercase();
            let body = message["body"].as_str().unwrap_or("").to_lowercase();
            if !from_needle.is_empty() {
                let full = format!("{from_name} {from_addr}");
                let ok = full.contains(&from_needle)
                    || (from_addr.is_empty() && format!("{subject} {body}").contains(&from_needle));
                if !ok {
                    return false;
                }
            }
            if !query_needle.is_empty() {
                let full = format!("{from_name} {from_addr} {subject} {body}");
                if !full.contains(&query_needle) {
                    return false;
                }
            }
            true
        })
        .collect();
    filtered.sort_by(|a, b| {
        let da = a["date"].as_str().unwrap_or("");
        let db = b["date"].as_str().unwrap_or("");
        db.cmp(da)
    });
    filtered.truncate(limit);
    Ok(filtered)
}

/* ── Public inbox API ────────────────────────────────────────────────────── */

/// Read or search inbox messages. Never marks messages as read.
/// Returns `{ ok, messages, speech, error?, notConfigured? }` and logs an activity.
pub async fn list_messages(ctx: &Ctx, limit: usize, from: &str, query: &str) -> Result<Value, String> {
    list_messages_opts(ctx, limit, from, query, false).await
}

/// Same as `list_messages`, with an optional unread-only filter. Gmail wins
/// when it is signed in; otherwise IMAP is used.
pub async fn list_messages_opts(
    ctx: &Ctx,
    limit: usize,
    from: &str,
    query: &str,
    unread_only: bool,
) -> Result<Value, String> {
    if crate::gmail::is_connected(ctx) {
        return crate::gmail::list_messages(ctx, limit, from, query, unread_only).await;
    }
    let email = get_email_config(&ctx.db);
    let count = if limit == 0 { 5 } else { limit.clamp(1, 10) };
    if !is_email_configured(&email) {
        let speech = "Email is not connected yet, sir. Add your inbox in Settings, and I will read it for you.";
        log_activity(ctx, "email", "Inbox unavailable", "No email account is connected", "error");
        return Ok(json!({
            "ok": false,
            "notConfigured": true,
            "messages": [],
            "speech": speech,
        }));
    }
    let from_clean = from.trim();
    let query_clean = query.trim();
    let result = list_messages_with_session(&email, count, from_clean, query_clean, unread_only).await;
    match result {
        Ok(messages) => {
            let description = if !from_clean.is_empty() {
                format!("from {from_clean}")
            } else if !query_clean.is_empty() {
                format!("matching \"{query_clean}\"")
            } else if unread_only {
                "unread".to_string()
            } else {
                "most recent".to_string()
            };
            let title = if messages.is_empty() { "No matching emails" } else { "Inbox checked" };
            let detail = format!(
                "{} message{} · {}",
                messages.len(),
                if messages.len() == 1 { "" } else { "s" },
                description
            );
            crate::activity::log_activity_meta(
                ctx,
                "email",
                title,
                &detail,
                "ok",
                json!({ "count": messages.len() }),
            );
            let speech = if messages.is_empty() {
                if unread_only && from_clean.is_empty() && query_clean.is_empty() {
                    "You have no unread emails, sir.".to_string()
                } else if !from_clean.is_empty() {
                    format!("I couldn't find an email from {from_clean}, sir.")
                } else if !query_clean.is_empty() {
                    format!("I couldn't find an email about {query_clean}, sir.")
                } else {
                    "Your inbox is empty, sir.".to_string()
                }
            } else if messages.len() == 1 {
                format!(
                    "Your latest email from {} is about {}.",
                    sender_name(&messages[0]),
                    messages[0]["subject"].as_str().unwrap_or("(no subject)")
                )
            } else if unread_only && from_clean.is_empty() && query_clean.is_empty() {
                format!("You have {} unread emails, sir.", messages.len())
            } else {
                format!("I found {} emails, sir.", messages.len())
            };
            Ok(json!({ "ok": true, "messages": messages, "speech": speech }))
        }
        Err(error) => {
            let detail = friendly_email_error(&error);
            log_activity(ctx, "email", "Inbox check failed", &detail, "error");
            Ok(json!({
                "ok": false,
                "messages": [],
                "error": detail,
                "speech": format!("I couldn't read your inbox, sir. {detail}"),
            }))
        }
    }
}

fn override_email(stored: &EmailConfig, overrides: &Value) -> EmailConfig {
    let mut email = stored.clone();
    let text_field = |key: &str| -> Option<String> {
        overrides
            .get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    if let Some(value) = text_field("name") {
        email.name = value;
    }
    if let Some(value) = text_field("address") {
        email.address = value;
    }
    if let Some(value) = text_field("imapHost") {
        email.imap_host = value;
    }
    if let Some(value) = text_field("smtpHost") {
        email.smtp_host = value;
    }
    if let Some(value) = text_field("username") {
        email.username = value;
    }
    let port_field = |key: &str| -> Option<u16> {
        let value = overrides.get(key)?;
        let number = match value {
            Value::Number(n) => n.as_i64(),
            Value::String(s) if !s.trim().is_empty() => s.trim().parse::<i64>().ok(),
            _ => None,
        }?;
        Some(number.clamp(1, 65535) as u16)
    };
    if let Some(port) = port_field("imapPort") {
        email.imap_port = port;
    }
    if let Some(port) = port_field("smtpPort") {
        email.smtp_port = port;
    }
    if let Some(value) = overrides.get("imapSecure").and_then(|v| v.as_bool()) {
        email.imap_secure = value;
    }
    if let Some(value) = overrides.get("smtpSecure").and_then(|v| v.as_bool()) {
        email.smtp_secure = value;
    }
    if let Some(password) = overrides.get("password").and_then(|v| v.as_str()) {
        if !password.trim().is_empty() {
            email.password = password.trim().to_string();
        }
    }
    if overrides.get("clearPassword").and_then(|v| v.as_bool()) == Some(true) {
        email.password.clear();
    }
    email
}

fn build_smtp_transport(email: &EmailConfig) -> Result<AsyncSmtpTransport<Tokio1Executor>, String> {
    let host = email.smtp_host.trim().to_string();
    if host.is_empty() {
        return Err("SMTP host is not set.".into());
    }
    let port = if email.smtp_port == 0 { 465 } else { email.smtp_port };
    let params = TlsParameters::new_rustls(host.clone()).map_err(|error| friendly_email_error(&error.to_string()))?;
    let tls = if email.smtp_secure {
        Tls::Wrapper(params)
    } else {
        Tls::Opportunistic(params)
    };
    let credentials = Credentials::new(account_user(email), email.password.clone());
    Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
        .port(port)
        .tls(tls)
        .credentials(credentials)
        .timeout(Some(Duration::from_secs(25)))
        .build())
}

/// Test IMAP and SMTP logins with optional overrides of the stored email config.
/// Returns `{ ok, message, imap: { ok, message }, smtp: { ok, message } }`.
pub async fn test_email_connection(ctx: &Ctx, overrides: &Value) -> Result<Value, String> {
    let stored = get_email_config(&ctx.db);
    let email = override_email(&stored, overrides);
    if email.address.is_empty()
        || email.username.is_empty()
        || email.password.is_empty()
        || email.imap_host.is_empty()
        || email.smtp_host.is_empty()
    {
        return Ok(json!({
            "ok": false,
            "message": "Fill in the address, username, password, IMAP host, and SMTP host first.",
        }));
    }

    let imap_result: Value = {
        let connect = async {
            let mut session = login_imap(&email).await?;
            let mailbox = with_timeout(25, session.select(MAILBOX), "select mailbox")
                .await?
                .map_err(|error| friendly_email_error(&error.to_string()))?;
            let _ = mailbox;
            let _ = timeout(Duration::from_secs(5), session.logout()).await;
            Ok::<(), String>(())
        };
        match connect.await {
            Ok(()) => json!({ "ok": true, "message": "IMAP connected" }),
            Err(error) => json!({ "ok": false, "message": friendly_email_error(&error) }),
        }
    };

    let smtp_result: Value = match build_smtp_transport(&email) {
        Ok(transport) => match timeout(Duration::from_secs(25), transport.test_connection()).await {
            Ok(Ok(_)) => json!({ "ok": true, "message": "SMTP connected" }),
            Ok(Err(error)) => json!({ "ok": false, "message": friendly_email_error(&error.to_string()) }),
            Err(_) => json!({ "ok": false, "message": friendly_email_error("timeout") }),
        },
        Err(error) => json!({ "ok": false, "message": friendly_email_error(&error) }),
    };

    let imap_ok = imap_result["ok"] == json!(true);
    let smtp_ok = smtp_result["ok"] == json!(true);
    let imap_message = imap_result["message"].as_str().unwrap_or("").to_string();
    let smtp_message = smtp_result["message"].as_str().unwrap_or("").to_string();
    let ok = imap_ok && smtp_ok;
    let message = if ok {
        "Inbox and outgoing mail both connected.".to_string()
    } else if imap_ok {
        format!("Inbox connected, but outgoing mail failed: {smtp_message}")
    } else if smtp_ok {
        format!("Outgoing mail connected, but inbox failed: {imap_message}")
    } else {
        format!("Connection failed. Inbox: {imap_message} Outgoing: {smtp_message}")
    };
    Ok(json!({
        "ok": ok,
        "message": message,
        "imap": imap_result,
        "smtp": smtp_result,
    }))
}

/* ── Drafts and sending ──────────────────────────────────────────────────── */

fn base36(mut value: u128) -> String {
    if value == 0 {
        return "0".to_string();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while value > 0 {
        out.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_else(|_| "0".into())
}

fn random_suffix(len: usize) -> String {
    const DIGITS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let uuid = uuid_v4();
    let hex = uuid.replace('-', "");
    let mut out = String::new();
    for byte in hex.bytes().take(len * 2) {
        let value = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            _ => 0,
        };
        out.push(DIGITS[(value as usize) % DIGITS.len()] as char);
        if out.len() == len {
            break;
        }
    }
    out
}

/// Create a pending draft in the database.
pub fn new_draft(
    ctx: &Ctx,
    to: &str,
    subject: &str,
    body: &str,
    in_reply_to: &str,
    references: &str,
    recipient_name: &str,
) -> anyhow::Result<Draft> {
    let id = format!(
        "draft-{}-{}",
        base36(Utc::now().timestamp_millis() as u128),
        random_suffix(6)
    );
    let clean_subject = subject.trim();
    let subject = if clean_subject.is_empty() { "Quick note" } else { clean_subject };
    ctx.db
        .create_draft(&id, to.trim(), subject, body.trim(), in_reply_to, references, recipient_name)
}

fn recipient_label(draft: &Draft) -> String {
    if !draft.recipient_name.is_empty() {
        let cleaned: String = draft
            .recipient_name
            .chars()
            .filter(|c| !matches!(c, '<' | '>' | '"'))
            .collect();
        let cleaned = cleaned.trim().to_string();
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    draft.to.split('@').next().unwrap_or(&draft.to).to_string()
}

const MAILTO_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// Build a `mailto:` link for a draft (same encoding shape as the JS backend).
pub fn build_mailto_url(draft: &Draft) -> String {
    let address = draft
        .to
        .split('@')
        .map(|part| utf8_percent_encode(part, MAILTO_ENCODE_SET).to_string())
        .collect::<Vec<_>>()
        .join("@");
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("subject", &draft.subject)
        .append_pair("body", &draft.body)
        .finish();
    format!("mailto:{address}?{query}")
}

fn draft_json_with_status(draft: &Draft, status: &str) -> Value {
    let mut value = serde_json::to_value(draft).unwrap_or_else(|_| json!({}));
    value["status"] = json!(status);
    value
}

fn parse_mailbox(address: &str, name: &str) -> Result<Mailbox, String> {
    let parsed = address
        .trim()
        .parse::<Address>()
        .map_err(|error| format!("invalid email address {address}: {error}"))?;
    let cleaned = name.replace('"', "");
    let name = cleaned.trim();
    let name = if name.is_empty() { None } else { Some(name.to_string()) };
    Ok(Mailbox::new(name, parsed))
}

async fn send_smtp(email: &EmailConfig, draft: &Draft) -> Result<String, String> {
    let transport = build_smtp_transport(email)?;
    let from_name = email.name.replace('"', "");
    let from = parse_mailbox(&email.address, &from_name)?;
    let to = parse_mailbox(&draft.to, &draft.recipient_name)?;
    let message_id = format!("<{}@jarvis.local>", uuid_v4());

    let mut builder = Message::builder()
        .from(from)
        .to(to)
        .subject(draft.subject.clone())
        .message_id(Some(message_id.clone()));
    if !draft.in_reply_to.is_empty() {
        let references = if draft.references.is_empty() {
            draft.in_reply_to.clone()
        } else {
            draft.references.clone()
        };
        builder = builder
            .in_reply_to(draft.in_reply_to.clone())
            .references(references);
    }
    let message = builder
        .body(draft.body.clone())
        .map_err(|error| friendly_email_error(&error.to_string()))?;
    let response = timeout(Duration::from_secs(30), transport.send(message))
        .await
        .map_err(|_| friendly_email_error("timeout"))?
        .map_err(|error| friendly_email_error(&error.to_string()))?;
    let _ = response;
    Ok(message_id)
}

/// Send an existing draft by SMTP. If no mailbox is configured, return a
/// `mailto:` link so the browser can open the default mail client.
pub async fn send_draft(ctx: &Ctx, draft_id: &str) -> Value {
    let draft = match ctx.db.get_draft(draft_id) {
        Ok(Some(draft)) => draft,
        _ => {
            return json!({
                "ok": false,
                "speech": "I couldn't find that draft, sir.",
                "error": "Draft not found",
            });
        }
    };
    if draft.status == "sent" {
        return json!({
            "ok": true,
            "mode": "smtp",
            "speech": format!("That email was already sent to {}, sir.", recipient_label(&draft)),
            "draft": draft,
        });
    }
    let email = get_email_config(&ctx.db);
    let label = recipient_label(&draft);
    if crate::gmail::is_connected(ctx) {
        return match crate::gmail::send_draft(ctx, &draft).await {
            Ok(message_id) => {
                let _ = ctx.db.set_draft_status(&draft.id, "sent");
                crate::activity::log_activity_meta(
                    ctx,
                    "email",
                    "Email sent",
                    &format!("To {} · {} · gmail", draft.to, draft.subject),
                    "ok",
                    json!({ "draftId": draft.id, "mode": "gmail", "messageId": message_id }),
                );
                json!({
                    "ok": true,
                    "mode": "gmail",
                    "messageId": message_id,
                    "draft": draft_json_with_status(&draft, "sent"),
                    "speech": format!("Sent to {label}, sir."),
                })
            }
            Err(error) => {
                crate::activity::log_activity_meta(
                    ctx,
                    "email",
                    "Email send failed",
                    &format!("To {} · {error}", draft.to),
                    "error",
                    json!({ "draftId": draft.id, "mode": "gmail" }),
                );
                json!({
                    "ok": false,
                    "speech": format!("I couldn't send the email to {label}, sir. {error}"),
                    "error": error,
                    "draft": draft,
                })
            }
        };
    }
    if !is_email_configured(&email) {
        let mailto_url = build_mailto_url(&draft);
        let _ = ctx.db.set_draft_status(&draft.id, "mailto");
        crate::activity::log_activity_meta(
            ctx,
            "email",
            "Prepared in mail app",
            &format!("To {} · {} · no mailbox connected, using mailto:", draft.to, draft.subject),
            "ok",
            json!({ "draftId": draft.id, "mode": "mailto" }),
        );
        return json!({
            "ok": true,
            "mode": "mailto",
            "mailtoUrl": mailto_url,
            "draft": draft_json_with_status(&draft, "mailto"),
            "speech": "No mailbox is connected, sir. I've prepared it in your default mail client.",
        });
    }
    match send_smtp(&email, &draft).await {
        Ok(message_id) => {
            let _ = ctx.db.set_draft_status(&draft.id, "sent");
            crate::activity::log_activity_meta(
                ctx,
                "email",
                "Email sent",
                &format!("To {} · {}", draft.to, draft.subject),
                "ok",
                json!({ "draftId": draft.id, "mode": "smtp", "messageId": message_id }),
            );
            json!({
                "ok": true,
                "mode": "smtp",
                "messageId": message_id,
                "draft": draft_json_with_status(&draft, "sent"),
                "speech": format!("Sent to {label}, sir."),
            })
        }
        Err(error) => {
            let detail = friendly_email_error(&error);
            crate::activity::log_activity_meta(
                ctx,
                "email",
                "Email send failed",
                &format!("To {} · {detail}", draft.to),
                "error",
                json!({ "draftId": draft.id }),
            );
            json!({
                "ok": false,
                "speech": format!("I couldn't send the email to {label}, sir. {detail}"),
                "error": detail,
                "draft": draft,
            })
        }
    }
}

#[allow(dead_code)]
fn _sender_name_parts(name: &str, address: &str) -> String {
    sender_name_parts(name, address)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::db::Db;
    use crate::events::Events;
    use std::path::PathBuf;

    fn test_ctx() -> Ctx {
        let dir: PathBuf = std::env::temp_dir().join(format!("jarvis-email-test-{}", uuid_v4()));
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
    fn strips_html_and_cleans_text() {
        let html = "<html><head><style>p{color:red}</style><script>alert(1)</script></head><body><p>Hello &amp; welcome</p><p>Second<br/>line</p></body></html>";
        let text = clean_text(&strip_html(html));
        assert!(!text.contains("alert"), "{text}");
        assert!(!text.contains("color"), "{text}");
        assert!(text.contains("Hello & welcome"), "{text}");
        assert!(text.contains("Second\nline"), "{text}");
        assert_eq!(clean_text("a  \nb\n\n\n\nc   d"), "a\nb\n\nc d");
    }

    #[test]
    fn strips_quoted_replies() {
        let body = "Sounds good, see you then.\n\nOn Mon, Jan 1, 2026 at 10:00 AM Alice <alice@example.com> wrote:\n> Are we still on?\n> Yes";
        assert_eq!(strip_quoted_reply(body), "Sounds good, see you then.");
        let body2 = "Thanks!\n> quoted line\n> another\n-- Original Message --\nold";
        assert_eq!(strip_quoted_reply(body2), "Thanks!");
        let body3 = "Hi\n\nThere\nFrom: Bob\nSent: Monday\nold stuff after two lines";
        assert_eq!(strip_quoted_reply(body3), "Hi\n\nThere");
        let only_quotes = "> quoted\n> only";
        assert_eq!(strip_quoted_reply(only_quotes), "> quoted\n> only");
        assert_eq!(strip_quoted_reply("Line\n_____\nrest"), "Line");
    }

    #[test]
    fn friendly_errors_match_js() {
        assert!(friendly_email_error("LOGIN failed: invalid credentials").contains("rejected the login"));
        assert!(friendly_email_error("self signed certificate").contains("certificate problem"));
        assert!(friendly_email_error("connection timed out").contains("did not respond"));
        assert_eq!(friendly_email_error("weird   thing\nhappened"), "weird thing happened");
    }

    #[test]
    fn sender_name_falls_back_to_address() {
        assert_eq!(sender_name(&json!({"from": {"name": "Alice", "address": "a@b.c"}})), "Alice");
        assert_eq!(sender_name(&json!({"from": {"name": "", "address": "bob@example.com"}})), "bob");
        assert_eq!(sender_name(&json!({"from": {}})), "someone");
        assert_eq!(sender_name_parts("", "carol@x.io"), "carol");
    }

    #[test]
    fn builds_mailto_url_like_js() {
        let draft = Draft {
            id: "d1".into(),
            to: "bob@example.com".into(),
            subject: "Hello there".into(),
            body: "Line one & two".into(),
            in_reply_to: String::new(),
            references: String::new(),
            status: "pending".into(),
            recipient_name: String::new(),
            created_at: now_iso(),
            sent_at: None,
        };
        let url = build_mailto_url(&draft);
        assert!(url.starts_with("mailto:bob@example.com?"), "{url}");
        assert!(url.contains("subject=Hello+there"), "{url}");
        assert!(url.contains("body=Line+one+%26+two"), "{url}");
    }

    #[test]
    fn base36_and_suffix_have_expected_shape() {
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
        assert_eq!(random_suffix(6).len(), 6);
    }

    #[tokio::test]
    async fn reports_unconfigured_email() {
        let ctx = test_ctx();
        // Make sure stored settings do not configure email.
        ctx.db.set_stored_json("app_settings", &json!({})).unwrap();
        let env_configured = !std::env::var("EMAIL_ADDRESS").unwrap_or_default().trim().is_empty()
            && !std::env::var("EMAIL_PASSWORD").unwrap_or_default().trim().is_empty();
        if !env_configured {
            let status = email_status(&ctx);
            assert_eq!(status["configured"], false);
            assert_eq!(status["address"], "");

            let result = list_messages(&ctx, 5, "", "").await.unwrap();
            assert_eq!(result["ok"], false);
            assert_eq!(result["notConfigured"], true);
            assert_eq!(result["messages"], json!([]));
            assert!(result["speech"].as_str().unwrap().contains("not connected"));

            let test = test_email_connection(&ctx, &json!({})).await.unwrap();
            assert_eq!(test["ok"], false);
            assert!(test["message"].as_str().unwrap().contains("Fill in"));

            let missing = send_draft(&ctx, "missing-draft").await;
            assert_eq!(missing["ok"], false);
            assert_eq!(missing["error"], "Draft not found");

            let draft = new_draft(&ctx, " bob@example.com ", "", " Hello Bob ", "", "", "").unwrap();
            assert!(draft.id.starts_with("draft-"));
            assert_eq!(draft.to, "bob@example.com");
            assert_eq!(draft.subject, "Quick note");
            assert_eq!(draft.body, "Hello Bob");

            let sent = send_draft(&ctx, &draft.id).await;
            assert_eq!(sent["ok"], true);
            assert_eq!(sent["mode"], "mailto");
            assert!(sent["mailtoUrl"].as_str().unwrap().starts_with("mailto:bob@example.com?"));
            assert_eq!(sent["draft"]["status"], "mailto");
            assert!(sent["speech"].as_str().unwrap().contains("default mail client"));
            assert_eq!(
                ctx.db.get_draft(&draft.id).unwrap().unwrap().status,
                "mailto"
            );
        }
    }

    #[test]
    fn override_email_merges_fields_and_password() {
        let stored = EmailConfig {
            name: "Me".into(),
            address: "me@example.com".into(),
            imap_host: "imap.example.com".into(),
            imap_port: 993,
            imap_secure: true,
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            smtp_secure: true,
            username: "me".into(),
            password: "secret".into(),
        };
        let merged = override_email(
            &stored,
            &json!({"address": "other@example.com", "imapPort": "1993", "imapSecure": false, "password": "", "smtpHost": ""}),
        );
        assert_eq!(merged.address, "other@example.com");
        assert_eq!(merged.imap_port, 1993);
        assert_eq!(merged.imap_secure, false);
        assert_eq!(merged.password, "secret");
        assert_eq!(merged.smtp_host, "smtp.example.com");
        let changed = override_email(&stored, &json!({"password": "newpass"}));
        assert_eq!(changed.password, "newpass");
        let cleared = override_email(&stored, &json!({"clearPassword": true, "password": "newpass"}));
        assert_eq!(cleared.password, "");
    }
}
