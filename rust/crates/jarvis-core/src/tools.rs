//! Local tool definitions and handlers, ported from `backend/src/services/tools.js`.

use regex::Regex;
use serde_json::{json, Value};

use crate::actions::create_pending_action;
use crate::activity::log_activity_meta;
use crate::apps;
use crate::db::PendingAction;
use crate::email;
use crate::files;
use crate::settings::get_full_settings;
use crate::system;
use crate::text::truncate_speech;
use crate::util::truncate_chars;
use crate::Ctx;

const ADDRESS_RE: &str = r"^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$";

fn arg_str(args: &Value, key: &str, max: usize) -> String {
    match args.get(key).and_then(|v| v.as_str()) {
        Some(text) => truncate_chars(text.trim(), max),
        None => String::new(),
    }
}

/// JS `str(args.a || args.b, max)`: the first non-empty string wins.
fn arg_first_str(args: &Value, keys: &[&str], max: usize) -> String {
    for key in keys {
        if let Some(text) = args.get(key).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return truncate_chars(text.trim(), max);
            }
        }
    }
    String::new()
}

fn arg_int(args: &Value, key: &str, fallback: i64, min: i64, max: i64) -> i64 {
    let Some(value) = args.get(key) else { return fallback };
    let number = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Some(0.0)
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        Value::Null => Some(0.0),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    };
    match number {
        Some(n) if n.is_finite() => n.round().clamp(min as f64, max as f64) as i64,
        _ => fallback,
    }
}

fn log(ctx: &Ctx, activity_type: &str, title: &str, detail: &str, status: &str, meta: Value) {
    log_activity_meta(ctx, activity_type, title, detail, status, meta);
}

fn value_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn slim_message(message: &Value, index: usize) -> Value {
    let preview = message.get("preview").cloned().unwrap_or(Value::Null);
    let body = if index < 3 {
        message.get("body").cloned().unwrap_or(Value::Null)
    } else {
        preview.clone()
    };
    json!({
        "uid": message.get("uid").cloned().unwrap_or(Value::Null),
        "messageId": message.get("messageId").cloned().unwrap_or(Value::Null),
        "from": message.get("from").cloned().unwrap_or(Value::Null),
        "to": message.get("to").cloned().unwrap_or(Value::Null),
        "subject": message.get("subject").cloned().unwrap_or(Value::Null),
        "date": message.get("date").cloned().unwrap_or(Value::Null),
        "preview": preview,
        "body": body,
    })
}

fn store_last_email(ctx: &Ctx, latest: &Value) {
    let last = json!({
        "uid": latest.get("uid").cloned().unwrap_or(Value::Null),
        "messageId": latest.get("messageId").cloned().unwrap_or(Value::Null),
        "from": latest.get("from").cloned().unwrap_or(Value::Null),
        "subject": latest.get("subject").cloned().unwrap_or(Value::Null),
        "date": latest.get("date").cloned().unwrap_or(Value::Null),
        "preview": latest.get("preview").cloned().unwrap_or(Value::Null),
    });
    let _ = ctx.db.set_state("lastEmail", &last);
}

fn last_email_state(ctx: &Ctx) -> Value {
    ctx.db.get_state("lastEmail").unwrap_or(Value::Null)
}

/* ── Tool definitions (OpenAI function-calling schema) ────────────────────── */

pub fn tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "open_app",
                "description": "Launch an installed application or game on the local PC by name (for example Epic Games, Chrome, Discord, VS Code, Spotify, File Explorer, or an Epic/Steam game).",
                "parameters": {
                    "type": "object",
                    "properties": { "app": { "type": "string", "description": "App or game name, e.g. \"Epic Games Launcher\" or \"Chrome\"." } },
                    "required": ["app"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "close_app",
                "description": "Close a running desktop app by name.",
                "parameters": {
                    "type": "object",
                    "properties": { "app": { "type": "string", "description": "App name to close." } },
                    "required": ["app"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "list_apps",
                "description": "List indexed installed apps and games, optionally filtered by name or kind.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Optional text filter." },
                        "kind": { "type": "string", "enum": ["app", "game"], "description": "Optional kind filter." }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "scan_apps",
                "description": "Rescan the PC for installed applications, Start Menu shortcuts, Epic Games, and Steam games.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "list_emails",
                "description": "Read the newest inbox emails or search the inbox. Use this before drafting a reply unless the user already gave a recipient address. Never marks messages read.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "limit": { "type": "integer", "description": "How many messages to fetch (1-10). Use 1 for \"latest email\"." },
                        "from": { "type": "string", "description": "Filter by sender name or email address." },
                        "query": { "type": "string", "description": "Search text across sender, subject, and body." },
                        "unread": { "type": "boolean", "description": "Set true to return only unread messages." }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "summarize_thread",
                "description": "Fetch a set of related emails or a thread about a person/topic so you can summarize it.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Sender name, subject, or topic of the thread." },
                        "limit": { "type": "integer", "description": "Maximum messages to pull (1-8)." }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "draft_email",
                "description": "Compose an email or reply and save it as a draft. By default the HUD asks the user to confirm sending; with auto-send enabled it sends immediately. For a reply, pass the original from address as \"to\", subject \"Re: ...\", and in_reply_to/references from list_emails.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "to": { "type": "string", "description": "Recipient email address." },
                        "subject": { "type": "string", "description": "Subject line." },
                        "body": { "type": "string", "description": "Plain-text message body." },
                        "recipient_name": { "type": "string", "description": "Recipient display name, if known." },
                        "in_reply_to": { "type": "string", "description": "Message-ID of the email being replied to." },
                        "references": { "type": "string", "description": "References header for a reply." }
                    },
                    "required": ["to", "subject", "body"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "set_volume",
                "description": "Change system audio volume: up, down, or toggle mute.",
                "parameters": {
                    "type": "object",
                    "properties": { "action": { "type": "string", "enum": ["up", "down", "mute"] } },
                    "required": ["action"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "media_control",
                "description": "Show what music is playing on the PC and control it. Use status for now-playing questions; use play, pause, next, previous, or stop to control the current player such as Spotify or a browser video. Use this for skip, next song, previous song, pause, play, or stop the music requests. Never claim music is playing or controlled unless the result says so.",
                "parameters": {
                    "type": "object",
                    "properties": { "action": { "type": "string", "enum": ["status", "play", "pause", "next", "previous", "stop", "toggle"], "description": "status shows what is playing; the others control the current media session." } },
                    "required": ["action"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "set_brightness",
                "description": "Raise, lower, or set display brightness.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["up", "down", "set"] },
                        "level": { "type": "integer", "description": "Brightness 0-100 when action is \"set\"." }
                    },
                    "required": ["action"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "lock_screen",
                "description": "Lock the computer workstation.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "take_screenshot",
                "description": "Capture the current screen and save it locally. The HUD activity feed shows a preview.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "read_clipboard",
                "description": "Read the current clipboard text.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "write_clipboard",
                "description": "Replace the clipboard text.",
                "parameters": {
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "open_url",
                "description": "Open an http or https URL in the default browser.",
                "parameters": {
                    "type": "object",
                    "properties": { "url": { "type": "string" } },
                    "required": ["url"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "web_search",
                "description": "Search Google in the user's browser and open the results in a tab. Use this for any request to search the web or Google for something.",
                "parameters": {
                    "type": "object",
                    "properties": { "query": { "type": "string", "description": "What to search for on Google." } },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_files",
                "description": "Search local folders (Home, Desktop, Documents, Downloads, or configured roots) for files or folders by name.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "File or folder name or words in the name." },
                        "limit": { "type": "integer", "description": "Maximum results (default 12)." }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "run_shell",
                "description": "Run a shell command on the PC (PowerShell on Windows, bash/zsh on macOS/Linux, or the requested shell). Destructive commands are held for confirmation when the safety toggle is on.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "Exact command or script to run." },
                        "shell": { "type": "string", "enum": ["powershell", "cmd", "bash", "zsh", "sh"], "description": "Optional shell selection." }
                    },
                    "required": ["command"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "remember",
                "description": "Store a durable user preference, fact, or favorite in local memory for future sessions.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "fact": { "type": "string", "description": "The fact to remember, written as a short statement." },
                        "topic": { "type": "string", "description": "Optional short topic key, e.g. \"favorite browser\"." }
                    },
                    "required": ["fact"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "recall_memory",
                "description": "Read saved memories and user preferences.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "get_system_info",
                "description": "Get current local time, date, hostname, OS, memory, and uptime.",
                "parameters": { "type": "object", "properties": {} }
            }
        }
    ])
}

/* ── Tool context ─────────────────────────────────────────────────────────── */

/// Mutable per-turn context: HUD steps and pending-confirmation / mailto data.
#[derive(Clone, Debug, Default)]
pub struct ToolContext {
    pub steps: Vec<Value>,
    pub last_pending: Option<PendingAction>,
    pub mailto_url: Option<String>,
}

impl ToolContext {
    pub fn new() -> Self {
        Self::default()
    }
}

/* ── Handlers ─────────────────────────────────────────────────────────────── */

async fn handle_list_emails(ctx: &Ctx, args: &Value) -> Value {
    let limit = arg_int(args, "limit", 5, 1, 10) as usize;
    let from = arg_str(args, "from", 120);
    let query = arg_str(args, "query", 160);
    let unread = args
        .get("unread")
        .or_else(|| args.get("unreadOnly"))
        .map(|value| match value {
            Value::Bool(flag) => *flag,
            Value::String(text) => text.eq_ignore_ascii_case("true"),
            _ => false,
        })
        .unwrap_or(false);
    let result = match email::list_messages_opts(ctx, limit, &from, &query, unread).await {
        Ok(value) => value,
        Err(error) => {
            return json!({
                "ok": false,
                "speech": format!("I couldn't read your inbox, sir. {}", system::one_line(&error, 200)),
                "data": { "messages": [], "notConfigured": false }
            });
        }
    };
    let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    if !ok {
        let speech = value_text(result.get("speech"));
        let not_configured = result.get("notConfigured").and_then(|v| v.as_bool()).unwrap_or(false);
        return json!({
            "ok": false,
            "speech": speech,
            "data": { "messages": [], "notConfigured": not_configured }
        });
    }
    let messages: Vec<Value> = result
        .get("messages")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let model_messages: Vec<Value> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| slim_message(message, index))
        .collect();
    if let Some(latest) = model_messages.first() {
        store_last_email(ctx, latest);
    }
    let count = model_messages.len();
    let latest = model_messages.first().cloned().unwrap_or(Value::Null);
    json!({
        "ok": true,
        "speech": value_text(result.get("speech")),
        "data": {
            "messages": model_messages,
            "count": count,
            "latest": latest,
            "lastEmail": last_email_state(ctx)
        }
    })
}

async fn handle_summarize_thread(ctx: &Ctx, args: &Value) -> Value {
    let query = arg_str(args, "query", 160);
    let limit = arg_int(args, "limit", 6, 1, 8) as usize;
    if query.is_empty() {
        return json!({ "ok": false, "speech": "Which thread should I summarize, sir?" });
    }
    let result = match email::list_messages(ctx, limit, "", &query).await {
        Ok(value) => value,
        Err(error) => {
            return json!({
                "ok": false,
                "speech": format!("I couldn't read your inbox, sir. {}", system::one_line(&error, 200)),
                "data": { "messages": [] }
            });
        }
    };
    if !result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return json!({
            "ok": false,
            "speech": value_text(result.get("speech")),
            "data": { "messages": [] }
        });
    }
    let raw_messages: Vec<Value> = result
        .get("messages")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let messages: Vec<Value> = raw_messages
        .iter()
        .enumerate()
        .map(|(index, message)| slim_message(message, index))
        .collect();
    if let Some(latest) = messages.first() {
        store_last_email(ctx, latest);
    }
    let mut sorted = messages.clone();
    sorted.sort_by_key(date_sort_key);
    let count = messages.len();
    let speech = if count > 0 {
        format!(
            "I pulled up {} message{} about {}, sir.",
            count,
            if count == 1 { "" } else { "s" },
            query
        )
    } else {
        format!("I couldn't find a thread about {}, sir.", query)
    };
    json!({
        "ok": true,
        "speech": speech,
        "data": {
            "messages": sorted,
            "count": count,
            "lastEmail": last_email_state(ctx)
        }
    })
}

fn date_sort_key(message: &Value) -> i64 {
    let raw = message
        .get("date")
        .and_then(|v| v.as_str())
        .or_else(|| message.get("date").and_then(|v| v.as_i64()).map(|_| ""))
        .unwrap_or("");
    if raw.is_empty() {
        return message
            .get("date")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
    }
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc2822(raw) {
        return parsed.timestamp();
    }
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(raw) {
        return parsed.timestamp();
    }
    0
}

async fn handle_draft_email(ctx: &Ctx, args: &Value, settings: &crate::settings::FullSettings) -> Value {
    let to = arg_str(args, "to", 180);
    let subject_raw = arg_str(args, "subject", 240);
    let subject = if subject_raw.is_empty() { "Quick note".to_string() } else { subject_raw };
    let body = arg_str(args, "body", 8000);
    let recipient_name = arg_str(args, "recipient_name", 80);
    let in_reply_to = arg_str(args, "in_reply_to", 300);
    let references_raw = arg_str(args, "references", 600);
    let references = if references_raw.is_empty() { in_reply_to.clone() } else { references_raw };

    let valid_address = Regex::new(ADDRESS_RE).map(|re| re.is_match(&to)).unwrap_or(false);
    if !valid_address {
        return json!({
            "ok": false,
            "speech": "That email address doesn't look right, sir. Please give me the full address."
        });
    }
    if body.is_empty() {
        return json!({ "ok": false, "speech": "What would you like the email to say, sir?" });
    }

    let draft = match email::new_draft(ctx, &to, &subject, &body, &in_reply_to, &references, &recipient_name) {
        Ok(draft) => draft,
        Err(error) => {
            return json!({
                "ok": false,
                "speech": format!("I couldn't save that draft, sir. {}", system::one_line(&error.to_string(), 200)),
                "data": { "error": error.to_string() }
            });
        }
    };
    let label = if !recipient_name.is_empty() {
        recipient_name.clone()
    } else {
        to.split('@').next().unwrap_or(&to).to_string()
    };
    let is_reply = !in_reply_to.is_empty();

    if settings.auto_send_emails {
        let sent = email::send_draft(ctx, &draft.id).await;
        let sent_ok = sent.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        let speech = value_text(sent.get("speech"));
        if sent_ok {
            let mailto = sent.get("mailtoUrl").cloned().unwrap_or(Value::Null);
            let mode = sent.get("mode").cloned().unwrap_or(Value::Null);
            return json!({
                "ok": true,
                "speech": speech,
                "mailtoUrl": mailto,
                "data": {
                    "draftId": draft.id,
                    "mode": mode,
                    "autoSent": true,
                    "mailtoUrl": mailto,
                    "to": to,
                    "subject": subject
                }
            });
        }
        return json!({
            "ok": false,
            "speech": speech,
            "data": { "draftId": draft.id, "autoSent": true, "failed": true }
        });
    }

    let summary = format!(
        "{} to {} ({}) — {}",
        if is_reply { "Send reply" } else { "Send email" },
        label,
        to,
        subject
    );
    let pending = create_pending_action(
        ctx,
        "send_email",
        json!({ "draftId": draft.id }),
        &summary,
        &truncate_chars(&body, 700),
    );
    log_activity_meta(
        ctx,
        "email",
        if is_reply { "Reply drafted" } else { "Email drafted" },
        &format!("To {} · {} · awaiting confirmation", to, subject),
        "pending",
        json!({ "draftId": draft.id, "pendingId": pending.id }),
    );
    json!({
        "ok": true,
        "pendingAction": pending,
        "speech": format!(
            "{} {} — ready to send, sir?",
            if is_reply { "Drafted the reply to" } else { "Drafted the email to" },
            label
        ),
        "data": {
            "draftId": draft.id,
            "pendingId": pending.id,
            "to": to,
            "subject": subject,
            "mode": "pending_confirmation"
        }
    })
}

async fn handle_set_volume(ctx: &Ctx, args: &Value) -> Value {
    let requested = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let action = if ["up", "down", "mute"].contains(&requested) { requested } else { "up" };
    let result = system::set_volume(action).await;
    if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        log_activity_meta(
            ctx,
            "system",
            &format!("Volume {}", action),
            "System audio adjusted",
            "ok",
            json!({ "action": action }),
        );
        let speech = match action {
            "up" => "Volume up, sir.",
            "down" => "Volume down, sir.",
            _ => "Toggled mute, sir.",
        };
        return json!({ "ok": true, "speech": speech, "data": { "action": action } });
    }
    let error = value_text(result.get("error"));
    let detail = system::one_line(if error.is_empty() { "Volume control failed" } else { &error }, 220);
    log(ctx, "system", "Volume control failed", &detail, "error", json!({}));
    json!({
        "ok": false,
        "speech": format!("I couldn't change the volume, sir. {}", detail),
        "data": { "error": detail }
    })
}

async fn handle_media_control(ctx: &Ctx, args: &Value) -> Value {
    let requested = args.get("action").and_then(|v| v.as_str()).unwrap_or("status");
    let action = crate::media::normalize_action(if requested.trim().is_empty() { "status" } else { requested });
    let result = crate::media::control(action).await;
    let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let speech = value_text(result.get("speech"));
    let speech = if speech.is_empty() { "I couldn't control the music, sir.".to_string() } else { speech };
    let status = result.get("status").cloned().unwrap_or_else(|| json!({}));
    let title = if ok {
        if action == "status" { "Music status".to_string() } else { format!("Music {}", action) }
    } else {
        "Music control failed".to_string()
    };
    let detail = system::one_line(&speech, 180);
    log_activity_meta(
        ctx,
        "system",
        &title,
        &detail,
        if ok { "ok" } else { "error" },
        json!({ "action": action, "status": status }),
    );
    json!({
        "ok": ok,
        "speech": speech,
        "data": { "action": action, "status": status }
    })
}

async fn handle_set_brightness(ctx: &Ctx, args: &Value) -> Value {
    let requested = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let action = if ["up", "down", "set"].contains(&requested) { requested } else { "up" };
    let level = match args.get("level") {
        None | Some(Value::Null) => None,
        Some(_) => Some(arg_int(args, "level", 50, 0, 100)),
    };
    let result = system::set_brightness(action, level).await;
    if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let level_value = result.get("level").cloned().unwrap_or(Value::Null);
        let level_number = match &level_value {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        };
        let detail = if !level_value.is_null() && level_number.is_some() {
            format!("{}%", value_text(Some(&level_value)))
        } else {
            format!("Turned {}", action)
        };
        log(ctx, "system", "Brightness adjusted", &detail, "ok", json!({}));
        let speech = if action == "set" && level_number.map(|n| n.is_finite()).unwrap_or(false) {
            format!("Brightness set to {} percent, sir.", value_text(Some(&level_value)))
        } else if action == "up" {
            "Brightened the display, sir.".to_string()
        } else {
            "Dimmed the display, sir.".to_string()
        };
        return json!({ "ok": true, "speech": speech, "data": result });
    }
    let error = value_text(result.get("error"));
    let detail = system::one_line(if error.is_empty() { "Brightness control failed" } else { &error }, 220);
    log(ctx, "system", "Brightness control failed", &detail, "error", json!({}));
    json!({
        "ok": false,
        "speech": format!("I couldn't change the brightness, sir. {}", detail),
        "data": { "error": detail }
    })
}

async fn handle_lock_screen(ctx: &Ctx) -> Value {
    let result = system::lock_screen().await;
    if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        log(ctx, "system", "Workstation locked", "Screen lock requested", "ok", json!({}));
        return json!({ "ok": true, "speech": "Locking the screen now, sir." });
    }
    let error = value_text(result.get("error"));
    let detail = system::one_line(if error.is_empty() { "Lock failed" } else { &error }, 220);
    log(ctx, "system", "Lock screen failed", &detail, "error", json!({}));
    json!({
        "ok": false,
        "speech": format!("I couldn't lock the screen, sir. {}", detail),
        "data": { "error": detail }
    })
}

async fn handle_take_screenshot(ctx: &Ctx) -> Value {
    let shot = system::take_screenshot(ctx).await;
    if shot.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let filename = value_text(shot.get("filename"));
        let url = value_text(shot.get("url"));
        log_activity_meta(
            ctx,
            "system",
            "Screenshot captured",
            &filename,
            "ok",
            json!({ "imageUrl": url, "filename": filename }),
        );
        return json!({
            "ok": true,
            "speech": "Captured, sir. The screenshot is in the activity feed.",
            "data": { "url": url, "filename": filename }
        });
    }
    let error = value_text(shot.get("error"));
    let detail = system::one_line(if error.is_empty() { "Screenshot failed" } else { &error }, 220);
    log(ctx, "system", "Screenshot failed", &detail, "error", json!({}));
    json!({
        "ok": false,
        "speech": format!("I couldn't take a screenshot, sir. {}", detail),
        "data": { "error": detail }
    })
}

async fn handle_read_clipboard(ctx: &Ctx) -> Value {
    let result = system::read_clipboard().await;
    if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let text = value_text(result.get("text"));
        let length = text.chars().count();
        log(ctx, "clipboard", "Clipboard read", &format!("{} characters", length), "ok", json!({}));
        let clipped = truncate_chars(&text, 4000);
        let speech = if clipped.trim().is_empty() {
            "Your clipboard is empty, sir.".to_string()
        } else {
            format!(
                "Your clipboard says: {}",
                truncate_speech(&system::one_line(&clipped, 330), 330)
            )
        };
        return json!({
            "ok": true,
            "speech": speech,
            "data": { "text": clipped, "length": length }
        });
    }
    let error = value_text(result.get("error"));
    let detail = system::one_line(if error.is_empty() { "Clipboard read failed" } else { &error }, 200);
    log(ctx, "clipboard", "Clipboard read failed", &detail, "error", json!({}));
    json!({
        "ok": false,
        "speech": format!("I couldn't read the clipboard, sir. {}", detail),
        "data": { "error": detail }
    })
}

async fn handle_write_clipboard(ctx: &Ctx, args: &Value) -> Value {
    let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if text.trim().is_empty() {
        return json!({ "ok": false, "speech": "What should I copy to the clipboard, sir?" });
    }
    let result = system::write_clipboard(&text).await;
    let length = text.chars().count();
    if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        log(ctx, "clipboard", "Copied to clipboard", &format!("{} characters", length), "ok", json!({}));
        return json!({
            "ok": true,
            "speech": "Copied to your clipboard, sir.",
            "data": { "length": length }
        });
    }
    let error = value_text(result.get("error"));
    let detail = system::one_line(if error.is_empty() { "Clipboard write failed" } else { &error }, 200);
    log(ctx, "clipboard", "Clipboard write failed", &detail, "error", json!({}));
    json!({
        "ok": false,
        "speech": format!("I couldn't write to the clipboard, sir. {}", detail),
        "data": { "error": detail }
    })
}

async fn handle_open_url(ctx: &Ctx, args: &Value) -> Value {
    let url = args.get("url").cloned().unwrap_or(Value::Null);
    let url_str = match &url {
        Value::String(s) => s.clone(),
        _ => String::new(),
    };
    let result = system::open_url(&url_str).await;
    if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        let domain = value_text(result.get("domain"));
        log_activity_meta(
            ctx,
            "system",
            "Opened link",
            &domain,
            "ok",
            json!({ "domain": domain }),
        );
        return json!({ "ok": true, "speech": "Opening it now, sir.", "data": result });
    }
    let error = value_text(result.get("error"));
    let detail = system::one_line(if error.is_empty() { "Could not open the link" } else { &error }, 200);
    log(ctx, "system", "Could not open link", &detail, "error", json!({}));
    json!({
        "ok": false,
        "speech": format!("I couldn't open that link, sir. {}", detail),
        "data": { "error": detail }
    })
}

async fn handle_web_search(ctx: &Ctx, args: &Value) -> Value {
    let query = arg_first_str(args, &["query", "q", "text"], 300);
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.is_empty() {
        return json!({ "ok": false, "speech": "What should I search for on Google, sir?" });
    }
    let url = system::google_search_url(&query);
    let opened = system::open_url(&url).await;
    if opened.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        log_activity_meta(
            ctx,
            "system",
            "Google search",
            &truncate_chars(&query, 160),
            "ok",
            json!({ "query": query, "url": url }),
        );
        return json!({
            "ok": true,
            "speech": format!("Searching Google for {query}, sir."),
            "data": { "query": query, "url": url }
        });
    }
    let error = value_text(opened.get("error"));
    let detail = system::one_line(if error.is_empty() { "Could not open the browser" } else { &error }, 200);
    log(ctx, "system", "Google search failed", &detail, "error", json!({ "query": query }));
    json!({
        "ok": false,
        "speech": format!("I couldn't open the browser for that search, sir. {}", detail),
        "data": { "error": detail, "query": query }
    })
}

async fn handle_search_files(ctx: &Ctx, args: &Value, settings: &crate::settings::FullSettings) -> Value {
    let query = arg_str(args, "query", 120);
    let limit = arg_int(args, "limit", 12, 1, 30) as usize;
    if query.is_empty() {
        return json!({ "ok": false, "speech": "What file should I look for, sir?" });
    }
    let result = files::search_files(&query, &settings.search_roots, limit, 5, 4500);
    let results: Vec<Value> = result.get("results").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let count = results.len();
    let searched = result.get("searched").and_then(|v| v.as_u64()).unwrap_or(0);
    let elapsed_ms = result.get("elapsedMs").and_then(|v| v.as_u64()).unwrap_or(0);
    log_activity_meta(
        ctx,
        "files",
        &if count > 0 {
            format!("Found {} match{}", count, if count == 1 { "" } else { "es" })
        } else {
            "No files found".to_string()
        },
        &format!("\"{}\" · searched {} entries in {} ms", query, searched, elapsed_ms),
        if count > 0 { "ok" } else { "info" },
        json!({ "query": query, "count": count }),
    );
    let speech = if count > 0 {
        format!("Found {} match{} for {}, sir.", count, if count == 1 { "" } else { "es" }, query)
    } else {
        format!("I couldn't find anything called {}, sir.", query)
    };
    json!({
        "ok": true,
        "speech": speech,
        "data": {
            "query": query,
            "results": results,
            "truncated": result.get("truncated").cloned().unwrap_or(Value::Bool(false)),
            "searched": searched
        }
    })
}

async fn handle_run_shell(ctx: &Ctx, args: &Value, settings: &crate::settings::FullSettings) -> Value {
    let command = arg_str(args, "command", 4000);
    let shell = arg_str(args, "shell", 20).to_lowercase();
    if command.is_empty() {
        return json!({ "ok": false, "speech": "There was no command to run, sir." });
    }
    if settings.confirm_destructive && system::is_dangerous_command(&command) {
        let pending = create_pending_action(
            ctx,
            "run_shell",
            json!({ "command": command, "shell": shell }),
            &format!("Run shell command: {}", system::one_line(&command, 100)),
            &truncate_chars(&command, 600),
        );
        log_activity_meta(
            ctx,
            "safety",
            "Command needs confirmation",
            &system::one_line(&command, 110),
            "pending",
            json!({ "pendingId": pending.id }),
        );
        return json!({
            "ok": false,
            "pendingAction": pending,
            "speech": "That command can delete or change system data. Confirm it, and I'll run it, sir.",
            "data": { "pendingConfirmation": true, "actionId": pending.id }
        });
    }
    let result = system::run_shell(&command, &shell).await;
    log(ctx, "shell", if result.ok { "Shell command run" } else { "Shell command failed" }, &system::one_line(&command, 110), if result.ok { "ok" } else { "error" }, json!({}));
    json!({
        "ok": result.ok,
        "speech": result.speech,
        "data": {
            "stdout": truncate_chars(&result.stdout, 5000),
            "stderr": truncate_chars(&result.stderr, 2000),
            "exitCode": result.exit_code,
            "timedOut": result.timed_out,
            "shell": result.shell
        }
    })
}

fn slugify(text: &str) -> String {
    let lowered = text.to_lowercase();
    let mut out = String::new();
    let mut last_dash = false;
    for ch in lowered.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn handle_remember(ctx: &Ctx, args: &Value) -> Value {
    let fact = arg_first_str(args, &["fact", "value"], 800);
    if fact.is_empty() {
        return json!({ "ok": false, "speech": "What should I remember, sir?" });
    }
    let topic = arg_str(args, "topic", 60);
    let slug = slugify(&fact);
    let slug = if slug.is_empty() { "note".to_string() } else { truncate_chars(&slug, 42) };
    let key = if !topic.is_empty() {
        format!("topic:{}", slugify(&topic))
    } else {
        format!("note:{}", slug)
    };
    let kind = if !topic.is_empty() { "preference" } else { "note" };
    let memory = match ctx.db.upsert_memory(Some(&key), &fact, kind) {
        Ok(memory) => memory,
        Err(error) => {
            let detail = system::one_line(&error.to_string(), 220);
            log(ctx, "error", "remember failed", &detail, "error", json!({}));
            return json!({
                "ok": false,
                "speech": format!("That action failed, sir. {}", detail),
                "data": { "error": detail }
            });
        }
    };
    log_activity_meta(
        ctx,
        "memory",
        "Memory saved",
        &truncate_speech(&fact, 110),
        "ok",
        json!({ "memoryId": memory.id, "key": memory.key }),
    );
    json!({
        "ok": true,
        "speech": "Noted, sir. I'll remember that.",
        "data": { "id": memory.id, "key": memory.key, "value": memory.value }
    })
}

fn handle_recall_memory(ctx: &Ctx) -> Value {
    let memories = ctx.db.list_memories(25).unwrap_or_default();
    let count = memories.len();
    log(
        ctx,
        "memory",
        "Memory reviewed",
        &format!("{} saved note{}", count, if count == 1 { "" } else { "s" }),
        "info",
        json!({}),
    );
    if memories.is_empty() {
        return json!({
            "ok": true,
            "speech": "I don't have any saved notes yet, sir. Say remember, followed by what you want me to keep.",
            "data": { "memories": [] }
        });
    }
    let top: Vec<String> = memories.iter().take(4).map(|m| m.value.clone()).collect();
    let speech = truncate_speech(
        &format!(
            "I remember {} thing{}, sir. {}.",
            count,
            if count == 1 { "" } else { "s" },
            top.join(". ")
        ),
        420,
    );
    let listed: Vec<Value> = memories
        .iter()
        .map(|m| json!({ "id": m.id, "key": m.key, "value": m.value, "kind": m.kind }))
        .collect();
    json!({ "ok": true, "speech": speech, "data": { "memories": listed } })
}

fn handle_get_system_info(ctx: &Ctx) -> Value {
    let info = system::get_system_info();
    let hostname = value_text(info.get("hostname"));
    let platform = value_text(info.get("platform"));
    let time = value_text(info.get("time"));
    log(ctx, "system", "System report", &format!("{} · {}", hostname, platform), "info", json!({}));
    json!({
        "ok": true,
        "speech": format!("It is {} on {}, sir.", time, hostname),
        "data": info
    })
}

async fn run_handler(
    ctx: &Ctx,
    name: &str,
    args: &Value,
    settings: &crate::settings::FullSettings,
) -> Option<Value> {
    let value = match name {
        "open_app" => {
            let app = arg_first_str(args, &["app", "name"], 120);
            if app.is_empty() {
                json!({ "ok": false, "speech": "Which app should I open, sir?" })
            } else {
                apps::launch_app(ctx, &app).await
            }
        }
        "close_app" => {
            let app = arg_first_str(args, &["app", "name"], 120);
            if app.is_empty() {
                json!({ "ok": false, "speech": "Which app should I close, sir?" })
            } else {
                apps::close_app(ctx, &app).await
            }
        }
        "list_apps" => {
            let kind = match args.get("kind").and_then(|v| v.as_str()) {
                Some("game") => "game",
                Some("app") => "app",
                _ => "",
            };
            let query = arg_str(args, "query", 80);
            let result = apps::list_apps_for_speech(ctx, &query, kind);
            json!({
                "ok": true,
                "speech": result.get("speech").cloned().unwrap_or(Value::Null),
                "data": {
                    "total": result.get("total").cloned().unwrap_or(json!(0)),
                    "apps": result.get("apps").cloned().unwrap_or(json!([]))
                }
            })
        }
        "scan_apps" => {
            let info = apps::rescan_apps(ctx, false).await;
            let ok = info.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            let count = info.get("count").and_then(|v| v.as_i64()).unwrap_or(0);
            let speech = if ok {
                format!("Rescanned, sir. I found {} app{} and games.", count, if count == 1 { "" } else { "s" })
            } else {
                let error = value_text(info.get("error"));
                format!(
                    "The scan ran into a problem, sir. {}",
                    if error.is_empty() { "Unknown error" } else { &error }
                )
            };
            json!({ "ok": ok, "speech": speech, "data": info })
        }
        "list_emails" => handle_list_emails(ctx, args).await,
        "summarize_thread" => handle_summarize_thread(ctx, args).await,
        "draft_email" => handle_draft_email(ctx, args, settings).await,
        "set_volume" => handle_set_volume(ctx, args).await,
        "media_control" => handle_media_control(ctx, args).await,
        "set_brightness" => handle_set_brightness(ctx, args).await,
        "lock_screen" => handle_lock_screen(ctx).await,
        "take_screenshot" => handle_take_screenshot(ctx).await,
        "read_clipboard" => handle_read_clipboard(ctx).await,
        "write_clipboard" => handle_write_clipboard(ctx, args).await,
        "open_url" => handle_open_url(ctx, args).await,
        "web_search" => handle_web_search(ctx, args).await,
        "search_files" => handle_search_files(ctx, args, settings).await,
        "run_shell" => handle_run_shell(ctx, args, settings).await,
        "remember" => handle_remember(ctx, args),
        "recall_memory" => handle_recall_memory(ctx),
        "get_system_info" => handle_get_system_info(ctx),
        _ => return None,
    };
    Some(value)
}

/// All handler names in the same order as the Node backend.
pub fn tool_names() -> Vec<&'static str> {
    vec![
        "open_app",
        "close_app",
        "list_apps",
        "scan_apps",
        "list_emails",
        "summarize_thread",
        "draft_email",
        "set_volume",
        "media_control",
        "set_brightness",
        "lock_screen",
        "take_screenshot",
        "read_clipboard",
        "write_clipboard",
        "open_url",
        "web_search",
        "search_files",
        "run_shell",
        "remember",
        "recall_memory",
        "get_system_info",
    ]
}

/// Execute one tool call, record a compact step for the HUD, and keep the
/// pending-confirmation / mailto context on `tctx`.
pub async fn execute_tool(
    ctx: &Ctx,
    name: &str,
    raw_args: &Value,
    tctx: &mut ToolContext,
) -> Value {
    if !tool_names().contains(&name) {
        return json!({
            "ok": false,
            "speech": format!("I don't have a tool called {}, sir.", name),
            "data": {}
        });
    }
    let settings = get_full_settings(&ctx.db);
    let args = if raw_args.is_object() { raw_args.clone() } else { json!({}) };
    let result = match run_handler(ctx, name, &args, &settings).await {
        Some(value) if value.is_object() => value,
        _ => json!({
            "ok": false,
            "speech": "That action did not return a result, sir.",
            "data": {}
        }),
    };

    let pending_value = result.get("pendingAction").filter(|v| !v.is_null()).cloned();
    if let Some(value) = pending_value {
        if let Ok(pending) = serde_json::from_value::<PendingAction>(value) {
            tctx.last_pending = Some(pending);
        }
    }
    if let Some(url) = result.get("mailtoUrl").and_then(|v| v.as_str()) {
        if !url.is_empty() {
            tctx.mailto_url = Some(url.to_string());
        }
    }

    let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let pending = result
        .get("pendingAction")
        .map(|v| !v.is_null())
        .unwrap_or(false);
    let speech = result.get("speech").and_then(|v| v.as_str()).unwrap_or("");
    tctx.steps.push(json!({
        "tool": name,
        "ok": ok,
        "pending": pending,
        "summary": truncate_speech(speech, 170)
    }));
    result
}

/// Serialize a tool result for the next LLM turn (bounded size).
pub fn tool_result_for_model(result: &Value) -> String {
    let mut payload = json!({
        "ok": result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false),
        "spoken_summary": result.get("speech").and_then(|v| v.as_str()).unwrap_or(""),
        "data": result.get("data").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!({}))
    });
    if let Some(pending) = result.get("pendingAction").filter(|v| v.is_object()) {
        payload["pending_confirmation"] = json!({
            "action_id": pending.get("id").cloned().unwrap_or(Value::Null),
            "summary": pending.get("summary").cloned().unwrap_or(Value::Null),
            "note": "The HUD now asks the user to confirm. Do not claim it has run yet."
        });
    }
    if let Some(url) = result.get("mailtoUrl").and_then(|v| v.as_str()) {
        if !url.is_empty() {
            payload["mailto_url"] = json!(url);
        }
    }
    let text = payload.to_string();
    truncate_chars(&text, 15000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx(tag: &str) -> Ctx {
        let dir = std::env::temp_dir().join(format!("jarvis-tools-test-{tag}-{}", uuid::Uuid::new_v4()));
        let config = crate::Config {
            data_dir: dir.clone(),
            screenshots_dir: dir.join("screenshots"),
            models_dir: dir.join("models"),
            db_path: dir.join("jarvis.sqlite"),
            port: 8787,
            host: "127.0.0.1".into(),
            extra_origins: vec![],
            is_windows: cfg!(windows),
            is_mac: cfg!(target_os = "macos"),
            is_linux: cfg!(target_os = "linux"),
        };
        Ctx::new(config).expect("ctx")
    }

    #[test]
    fn definitions_and_names_match_node_backend() {
        let names = tool_names();
        assert_eq!(names.len(), 21);
        let defs = tool_definitions();
        let array = defs.as_array().expect("definitions array");
        assert_eq!(array.len(), 21);
        assert!(names.contains(&"web_search"));
        assert!(names.contains(&"media_control"));
        let defined: Vec<String> = array
            .iter()
            .map(|d| d["function"]["name"].as_str().unwrap_or("").to_string())
            .collect();
        for name in &names {
            assert!(defined.contains(&name.to_string()), "missing definition {name}");
        }
    }

    #[tokio::test]
    async fn execute_tool_records_steps_and_pending() {
        let ctx = test_ctx("steps");
        let mut tctx = ToolContext::new();

        let result = execute_tool(&ctx, "remember", &json!({"fact": "I like tea", "topic": "drink"}), &mut tctx).await;
        assert_eq!(result["ok"], true);
        assert_eq!(result["speech"], "Noted, sir. I'll remember that.");
        assert_eq!(result["data"]["key"], "topic:drink");
        assert_eq!(tctx.steps.len(), 1);
        assert_eq!(tctx.steps[0]["tool"], "remember");
        assert_eq!(tctx.steps[0]["ok"], true);
        assert_eq!(tctx.steps[0]["pending"], false);

        let recall = execute_tool(&ctx, "recall_memory", &json!({}), &mut tctx).await;
        assert_eq!(recall["ok"], true);
        assert!(recall["speech"].as_str().unwrap_or("").contains("I like tea"));
        assert_eq!(recall["data"]["memories"].as_array().unwrap().len(), 1);

        let info = execute_tool(&ctx, "get_system_info", &json!({}), &mut tctx).await;
        assert_eq!(info["ok"], true);
        assert!(info["data"]["hostname"].is_string());
        assert_eq!(tctx.steps.len(), 3);

        let unknown = execute_tool(&ctx, "make_coffee", &json!({}), &mut tctx).await;
        assert_eq!(unknown["ok"], false);
        assert!(unknown["speech"].as_str().unwrap_or("").contains("make_coffee"));

        // Dangerous shell with confirmation on → pending action kept on the context.
        let mut tctx2 = ToolContext::new();
        let pending = execute_tool(&ctx, "run_shell", &json!({"command": "rm -rf /tmp/jarvis-tools-test"}), &mut tctx2).await;
        assert_eq!(pending["ok"], false);
        assert_eq!(pending["data"]["pendingConfirmation"], true);
        assert!(tctx2.last_pending.is_some());
        assert_eq!(tctx2.steps[0]["pending"], true);
        assert!(tool_result_for_model(&pending).contains("pending_confirmation"));
    }

    #[tokio::test]
    async fn draft_email_without_mailbox_creates_pending_confirmation() {
        let ctx = test_ctx("draft");
        let mut tctx = ToolContext::new();
        let invalid = execute_tool(&ctx, "draft_email", &json!({"to": "not-an-address", "subject": "Hi", "body": "Hello"}), &mut tctx).await;
        assert_eq!(invalid["ok"], false);
        assert!(invalid["speech"].as_str().unwrap_or("").contains("doesn't look right"));

        let drafted = execute_tool(
            &ctx,
            "draft_email",
            &json!({"to": "alice@example.com", "subject": "Lunch", "body": "Are you free at noon?"}),
            &mut tctx,
        )
        .await;
        assert_eq!(drafted["ok"], true);
        assert_eq!(drafted["data"]["mode"], "pending_confirmation");
        assert!(drafted["pendingAction"]["id"].as_str().unwrap_or("").starts_with("act-"));
        assert!(tctx.last_pending.is_some());
        assert!(drafted["speech"].as_str().unwrap_or("").contains("ready to send"));
    }

    #[tokio::test]
    async fn draft_email_auto_send_without_mailbox_returns_mailto() {
        let ctx = test_ctx("autosend");
        crate::settings::update_settings(&ctx.db, &ctx.events, &json!({"autoSendEmails": true}));
        let mut tctx = ToolContext::new();
        let sent = execute_tool(
            &ctx,
            "draft_email",
            &json!({"to": "alice@example.com", "subject": "Lunch", "body": "Are you free at noon?"}),
            &mut tctx,
        )
        .await;
        assert_eq!(sent["ok"], true);
        assert_eq!(sent["data"]["autoSent"], true);
        assert_eq!(sent["data"]["mode"], "mailto");
        assert!(sent["mailtoUrl"].as_str().unwrap_or("").starts_with("mailto:alice@example.com"));
        assert!(tctx.mailto_url.is_some());
        assert!(tool_result_for_model(&sent).contains("mailto_url"));
    }

    #[tokio::test]
    async fn search_files_with_no_results_talks_plainly() {
        let ctx = test_ctx("files");
        let mut tctx = ToolContext::new();
        let empty_query = execute_tool(&ctx, "search_files", &json!({"query": "   "}), &mut tctx).await;
        assert_eq!(empty_query["ok"], false);
        assert_eq!(empty_query["speech"], "What file should I look for, sir?");
    }
}
