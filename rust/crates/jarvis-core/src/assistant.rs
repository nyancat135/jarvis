//! Assistant orchestration: offline intent router + LLM tool-calling loop.
//! Ported from `backend/src/services/assistant.js`.

use chrono::Timelike;
use regex::Regex;
use serde_json::{json, Value};

use crate::actions::{cancel_action, confirm_action, get_latest_pending, get_open_pending_actions};
use crate::activity::log_activity_meta;
use crate::db::Message;
use crate::llm::call_llm;
use crate::settings::{get_full_settings, resolve_llm_config, FullSettings, LlmConfig};
use crate::system::{get_system_info, one_line};
use crate::text::{sanitize_spoken_text, strip_thinking_tags, truncate_speech};
use crate::tools::{execute_tool, tool_definitions, tool_result_for_model, ToolContext};
use crate::util::truncate_chars;
use crate::Ctx;

const ADDRESS_RE: &str = r"^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$";

#[derive(Debug, Clone)]
pub struct ChatError {
    pub status: u16,
    pub message: String,
}

fn server_error(error: impl std::fmt::Display) -> ChatError {
    ChatError {
        status: 500,
        message: error.to_string(),
    }
}

/* ── Small regex helpers ──────────────────────────────────────────────────── */

fn is_match(pattern: &str, text: &str) -> bool {
    Regex::new(pattern).map(|re| re.is_match(text)).unwrap_or(false)
}

fn non_empty(text: String) -> Option<String> {
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

fn result_speech(result: &Value) -> String {
    result
        .get("speech")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn value_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// Like JS `value || 'fallback'`: empty strings and zero count as missing.
fn truthy_text(value: Option<&Value>, fallback: &str) -> String {
    let text = value_text(value);
    if text.is_empty() || text == "0" || text == "false" {
        fallback.to_string()
    } else {
        text
    }
}

/// Like JS `value ?? 'fallback'`: only null/missing become the fallback.
fn nullish_text(value: Option<&Value>, fallback: &str) -> String {
    match value {
        None | Some(Value::Null) => fallback.to_string(),
        Some(other) => {
            let text = value_text(Some(other));
            if text.is_empty() {
                fallback.to_string()
            } else {
                text
            }
        }
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        _ => true,
    }
}

fn strip_one_quotes(text: &str) -> String {
    let mut out = text.trim();
    if out.starts_with('"') || out.starts_with('\'') {
        out = &out[1..];
    }
    if out.ends_with('"') || out.ends_with('\'') {
        out = &out[..out.len() - 1];
    }
    out.to_string()
}

/* ── System prompt ────────────────────────────────────────────────────────── */

pub fn build_system_prompt(ctx: &Ctx, settings: &FullSettings) -> String {
    let title = if settings.assistant_title.is_empty() {
        "sir".to_string()
    } else {
        settings.assistant_title.clone()
    };
    let info = get_system_info();
    let info_time = value_text(info.get("time"));
    let info_date = value_text(info.get("date"));
    let info_host = value_text(info.get("hostname"));
    let info_platform = value_text(info.get("platform"));

    let memories: Vec<String> = ctx
        .db
        .list_memories(14)
        .unwrap_or_default()
        .into_iter()
        .map(|m| format!("- {}", m.value))
        .collect();
    let all_apps = ctx.db.list_apps("", "").unwrap_or_default();
    let app_names: Vec<String> = all_apps.iter().take(8).map(|a| a.name.clone()).collect();
    let mut favorite_apps: Vec<_> = all_apps.iter().filter(|a| a.launch_count > 0).collect();
    favorite_apps.sort_by(|a, b| b.launch_count.cmp(&a.launch_count));
    let favorites: Vec<String> = favorite_apps
        .iter()
        .take(5)
        .map(|a| format!("{} ({}x)", a.name, a.launch_count))
        .collect();
    let pending: Vec<String> = get_open_pending_actions(ctx)
        .iter()
        .map(|p| p.summary.clone())
        .collect();
    let email_line = if crate::gmail::is_connected(ctx) {
        let address = crate::gmail::connected_address(ctx);
        if address.is_empty() {
            "Gmail is connected through Google sign-in; list_emails and draft_email use Gmail.".to_string()
        } else {
            format!("Gmail is connected as {address}; list_emails and draft_email use Gmail.")
        }
    } else if !settings.email.address.is_empty() {
        format!("Connected mailbox: {}.", settings.email.address)
    } else {
        "No email account is connected; draft_email falls back to a mailto: link. The user can connect Gmail with Google sign-in under Settings, Email.".to_string()
    };

    let mut lines: Vec<String> = vec![
        "You are J.A.R.V.I.S., a razor-sharp, calm, quietly witty desktop assistant running locally on the user's PC.".to_string(),
        format!("Address the user as \"{title}\" naturally, not in every single sentence."),
        "Speak in short, crisp, natural sentences made for spoken audio. Keep most replies to one to three sentences unless the user asks for detail.".to_string(),
        "Never use markdown, bullet points, numbered lists, headings, code fences, emoji, or raw URLs. Never read an email address or URL aloud; say \"the link\" or use the person's name.".to_string(),
        "Be concise, warm, precise, and lightly amusing. Never ramble. Never repeat the user's request back to them.".to_string(),
        "You control a local backend through tools. Chain tools in one turn whenever a request has several parts. Do not stop after one step if more steps are needed.".to_string(),
        "Always use tools for real actions instead of claiming you did something. Never claim an action succeeded before its tool result says it succeeded.".to_string(),
        "For email replies: call list_emails with from=\"<sender name>\" (limit 1) or use an email already fetched in this turn, then call draft_email with the original sender address as \"to\", subject \"Re: ...\", the requested body, and in_reply_to/references from the message.".to_string(),
        "For unread mail: call list_emails with unread=true. For a summary of the inbox or unread mail: call list_emails (unread=true when asked for unread) and summarize the returned subjects and previews briefly.".to_string(),
        "For web searches: call web_search with the user's search words. It opens a new browser tab with Google results; then give one short spoken line about what you searched for.".to_string(),
        "You can show and control the music playing on the PC with media_control: use status for now-playing questions and play, pause, next, previous, or stop for skip, next song, previous song, pause, play, or stop music requests. The HUD music panel shows the current track. If the result says nothing is playing, say so in one short line and never pretend you controlled it.".to_string(),
        "draft_email saves a draft and the HUD asks the user to confirm sending unless auto-send is enabled. Do not ask the user to confirm before calling draft_email; call it, then tell the user the draft is ready. If the tool reports pending_confirmation, do not say it was sent.".to_string(),
        "If a command needs confirmation, the HUD displays a confirmation prompt. Summarize that it is waiting, and never try to confirm it yourself.".to_string(),
        "If a tool fails, explain the problem briefly and suggest the most useful next step. Do not invent results.".to_string(),
        "Use remember when the user shares a durable preference or fact worth keeping for later sessions.".to_string(),
        format!("Current local time: {info_time}, {info_date}. Host: {info_host} ({info_platform})."),
        email_line,
        format!(
            "Auto-send email mode: {}.",
            if settings.auto_send_emails { "on" } else { "off" }
        ),
        if memories.is_empty() {
            "You have no saved memories yet.".to_string()
        } else {
            format!("Things you remember about the user:\n{}", memories.join("\n"))
        },
    ];
    if !favorites.is_empty() {
        lines.push(format!("Apps the user opens most: {}.", favorites.join(", ")));
    }
    if !app_names.is_empty() {
        lines.push(format!("Some indexed apps/games: {}.", app_names.join(", ")));
    }
    if !pending.is_empty() {
        lines.push(format!(
            "Open confirmations waiting in the HUD: {}.",
            pending.join("; ")
        ));
    }
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

/* ── Confirmation intents ─────────────────────────────────────────────────── */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    Confirm,
    Cancel,
}

#[derive(Clone, Debug)]
pub struct ConfirmIntent {
    pub kind: ConfirmKind,
    pub wants_email: bool,
}

const CONFIRM_EXACT: &[&str] = &[
    "yes", "yeah", "yep", "yup", "yes please", "ok", "okay", "sure", "confirm", "confirmed", "send",
    "send it", "send that", "send the email", "send the reply", "send the draft", "send the message",
    "do it", "go ahead", "proceed", "approve", "approved", "run it", "ship it", "ok send it",
    "okay send it", "yes send it", "yes, send it", "yes send the email", "go ahead and send it",
    "send it now",
];

const CANCEL_EXACT: &[&str] = &[
    "no", "nope", "cancel", "cancel it", "cancel that", "no cancel", "dont send", "don't send",
    "dont send it", "don't send it", "never mind", "nevermind", "dismiss", "abort", "forget it",
    "don't", "do not send",
];

pub fn detect_confirm_intent(text: &str) -> Option<ConfirmIntent> {
    let lowered = text.to_lowercase().replace('’', "'");
    let lowered = Regex::new(r"[.!]+$")
        .map(|re| re.replace(&lowered, "").into_owned())
        .unwrap_or(lowered);
    let clean = lowered.split_whitespace().collect::<Vec<_>>().join(" ");
    let wants_email = |value: &str| {
        value.contains("email")
            || value.contains("reply")
            || value.contains("draft")
            || value.contains("message")
    };
    if CONFIRM_EXACT.contains(&clean.as_str()) {
        return Some(ConfirmIntent {
            kind: ConfirmKind::Confirm,
            wants_email: wants_email(&clean),
        });
    }
    if CANCEL_EXACT.contains(&clean.as_str()) {
        return Some(ConfirmIntent {
            kind: ConfirmKind::Cancel,
            wants_email: false,
        });
    }
    if is_match(
        r"(?i)^(?:yes[,\s]+)?(?:please\s+)?(?:send|confirm|approve|run|do|go ahead with|proceed with)(?:\s+(?:it|that|the (?:email|reply|draft|message|command))){0,2}(?:\s+now)?$",
        &clean,
    ) {
        return Some(ConfirmIntent {
            kind: ConfirmKind::Confirm,
            wants_email: wants_email(&clean),
        });
    }
    if is_match(
        r"(?i)^(?:no[,\s]+)?(?:please\s+)?(?:cancel|dismiss|abort|never\s?mind|forget it|do not send|don'?t send)(?:\s+(?:it|that|the (?:email|reply|draft|message|command)))?$",
        &clean,
    ) {
        return Some(ConfirmIntent {
            kind: ConfirmKind::Cancel,
            wants_email: false,
        });
    }
    None
}

/* ── Command chains ───────────────────────────────────────────────────────── */

const ACTION_VERBS: &[&str] = &[
    "open", "launch", "start", "close", "quit", "check", "read", "show", "get", "list",
    "summarize", "search", "find", "look", "draft", "write", "compose", "prepare", "reply", "send",
    "take", "capture", "set", "turn", "mute", "unmute", "lock", "copy", "put", "run", "execute",
    "remember", "tell", "increase", "decrease", "raise", "lower", "adjust", "rescan", "scan",
    "print", "what",
];

const THEN_VERBS: &[&str] = &[
    "open", "launch", "start", "close", "quit", "check", "read", "show", "get", "list",
    "summarize", "search", "find", "draft", "write", "compose", "reply", "send", "take", "capture",
    "set", "turn", "mute", "unmute", "lock", "copy", "put", "run", "execute", "remember", "tell",
    "rescan", "scan",
];

const SENTENCE_VERBS: &[&str] = &[
    "Open", "Launch", "Close", "Check", "Read", "Show", "Summarize", "Search", "Find", "Draft",
    "Send", "Take", "Set", "Turn", "Mute", "Lock", "Copy", "Run", "Remember", "Rescan", "Scan",
    "What",
];

fn starts_with_word_ci(chars: &[char], index: usize, word: &str) -> bool {
    let target: Vec<char> = word.chars().collect();
    if index + target.len() > chars.len() {
        return false;
    }
    for (offset, expected) in target.iter().enumerate() {
        let actual = chars[index + offset].to_ascii_lowercase();
        if actual != expected.to_ascii_lowercase() {
            return false;
        }
    }
    true
}

fn starts_with_word_cs(chars: &[char], index: usize, word: &str) -> bool {
    let target: Vec<char> = word.chars().collect();
    if index + target.len() > chars.len() {
        return false;
    }
    for (offset, expected) in target.iter().enumerate() {
        if chars[index + offset] != *expected {
            return false;
        }
    }
    true
}

/// Word (letters, digits, underscore) starting at `index`, if any.
fn word_at(chars: &[char], index: usize) -> Option<String> {
    let mut out = String::new();
    let mut cursor = index;
    while cursor < chars.len() && (chars[cursor].is_alphanumeric() || chars[cursor] == '_') {
        out.push(chars[cursor]);
        cursor += 1;
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn skip_ws(chars: &[char], mut index: usize) -> usize {
    while index < chars.len() && chars[index].is_whitespace() {
        index += 1;
    }
    index
}

fn ws_count(chars: &[char], index: usize) -> usize {
    skip_ws(chars, index) - index
}

/// Number of characters to consume when a separator matches at the start of
/// `rest`, mirroring the regex list in `splitCommandChain`.
fn separator_len(rest: &[char]) -> Option<usize> {
    if rest.is_empty() {
        return None;
    }

    // 1. /^;\s*/
    if rest[0] == ';' {
        return Some(skip_ws(rest, 1));
    }

    // 2. /^,\s*and\s+/i
    if rest[0] == ',' {
        let mut cursor = skip_ws(rest, 1);
        if starts_with_word_ci(rest, cursor, "and") {
            cursor += 3;
            let after = skip_ws(rest, cursor);
            if after > cursor {
                return Some(after);
            }
        }
    }

    // 3. /^\s+and\s+then\s+/i
    let leading_ws = ws_count(rest, 0);
    if leading_ws > 0 {
        let mut cursor = leading_ws;
        if starts_with_word_ci(rest, cursor, "and") {
            cursor += 3;
            let after_and = skip_ws(rest, cursor);
            if after_and > cursor && starts_with_word_ci(rest, after_and, "then") {
                let after_then = skip_ws(rest, after_and + 4);
                if after_then > after_and + 4 {
                    return Some(after_then);
                }
            }
        }
    }

    // 4. /^,\s*then\s+/i
    if rest[0] == ',' {
        let mut cursor = skip_ws(rest, 1);
        if starts_with_word_ci(rest, cursor, "then") {
            cursor += 4;
            let after = skip_ws(rest, cursor);
            if after > cursor {
                return Some(after);
            }
        }
    }

    // 5. /^\s+then\s+(?=(?:THEN_VERBS)\b)/i
    if leading_ws > 0 {
        let cursor = leading_ws;
        if starts_with_word_ci(rest, cursor, "then") {
            let after_then = skip_ws(rest, cursor + 4);
            if after_then > cursor + 4 {
                if let Some(word) = word_at(rest, after_then) {
                    if THEN_VERBS.contains(&word.to_lowercase().as_str()) {
                        return Some(after_then);
                    }
                }
            }
        }
    }

    // 6. /^,\s+(?=(?:ACTION_VERBS)\b)/i
    if rest[0] == ',' && rest.get(1).map(|c| c.is_whitespace()).unwrap_or(false) {
        let after = skip_ws(rest, 1);
        if let Some(word) = word_at(rest, after) {
            if ACTION_VERBS.contains(&word.to_lowercase().as_str()) {
                return Some(after);
            }
        }
    }

    // 7. /^\s+and\s+(?=(?:ACTION_VERBS)\b)/i
    if leading_ws > 0 {
        let cursor = leading_ws;
        if starts_with_word_ci(rest, cursor, "and") {
            let after_and = skip_ws(rest, cursor + 3);
            if after_and > cursor + 3 {
                if let Some(word) = word_at(rest, after_and) {
                    if ACTION_VERBS.contains(&word.to_lowercase().as_str()) {
                        return Some(after_and);
                    }
                }
            }
        }
    }

    // 8. /^[.!?]\s+(?=(?:Open|...|What)\b)/ (case-sensitive)
    if matches!(rest[0], '.' | '!' | '?') {
        let after = skip_ws(rest, 1);
        if after > 1 {
            for verb in SENTENCE_VERBS {
                if starts_with_word_cs(rest, after, verb) {
                    return Some(after);
                }
            }
        }
    }

    None
}

fn push_piece(slice: &[char], out: &mut Vec<String>) {
    let mut start = 0usize;
    let mut end = slice.len();
    let is_sep = |c: char| c.is_whitespace() || c == ',' || c == ';';
    while start < end && is_sep(slice[start]) {
        start += 1;
    }
    while end > start && is_sep(slice[end - 1]) {
        end -= 1;
    }
    let piece: String = slice[start..end].iter().collect();
    let piece = piece.trim().to_string();
    if !piece.is_empty() {
        out.push(piece);
    }
}

/// Split "open X and do Y" style commands into separate steps.
pub fn split_command_chain(input: &str) -> Vec<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut quote: Option<char> = None;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            }
            i += 1;
            continue;
        }
        if (ch == '"' || ch == '\'')
            && (i == 0 || chars[i - 1].is_whitespace() || chars[i - 1] == '(')
            && chars.get(i + 1).map(|c| c.is_ascii_alphabetic()).unwrap_or(false)
        {
            quote = Some(ch);
            i += 1;
            continue;
        }
        if let Some(consumed) = separator_len(&chars[i..]) {
            push_piece(&chars[start..i], &mut parts);
            start = i + consumed;
            i = start;
            continue;
        }
        i += 1;
    }
    push_piece(&chars[start..], &mut parts);
    parts
}

/* ── Email helpers ────────────────────────────────────────────────────────── */

fn sender_name_value(message: &Value) -> String {
    if let Some(name) = message
        .get("from")
        .and_then(|from| from.get("name"))
        .and_then(|name| name.as_str())
    {
        if !name.is_empty() {
            return name.to_string();
        }
    }
    let address = message
        .get("from")
        .and_then(|from| from.get("address"))
        .and_then(|address| address.as_str())
        .unwrap_or("");
    if address.is_empty() {
        "someone".to_string()
    } else {
        address.split('@').next().unwrap_or("").to_string()
    }
}

fn email_gist(message: &Value) -> String {
    let preview = message
        .get("preview")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    let raw = match preview {
        Some(text) => text,
        None => message.get("body").and_then(|v| v.as_str()).unwrap_or(""),
    };

    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = Regex::new(r"(?i)^(?:hi|hello|hey|dear)\b[^,.!?]{0,36}[,.!?]\s*")
        .map(|re| re.replace(&collapsed, "").into_owned())
        .unwrap_or(collapsed);
    let text = text.trim().to_string();
    if text.is_empty() {
        return String::new();
    }
    // First sentence: up to the first . ! ? that is followed by whitespace or end.
    let chars: Vec<char> = text.chars().collect();
    let mut first_end = None;
    for (index, ch) in chars.iter().enumerate() {
        if matches!(ch, '.' | '!' | '?') {
            let next_is_space = chars
                .get(index + 1)
                .map(|c| c.is_whitespace())
                .unwrap_or(true);
            if next_is_space {
                first_end = Some(index + 1);
                break;
            }
        }
    }
    let first: String = match first_end {
        Some(end) => chars[..end].iter().collect(),
        None => text.clone(),
    };
    truncate_speech(&first, 155)
}

fn clean_subject(subject: &str) -> String {
    let cleaned = Regex::new(r"(?i)^\s*(?:(?:re|fwd?|aw|sv):\s*)+")
        .map(|re| re.replace(subject, "").trim().to_string())
        .unwrap_or_else(|_| subject.trim().to_string());
    if cleaned.is_empty() {
        "your message".to_string()
    } else {
        cleaned
    }
}

pub fn email_speech(messages: &[Value], from: &str, query: &str, lead: &str) -> String {
    if messages.is_empty() {
        if !from.is_empty() {
            return format!("I couldn't find an email from {}, sir.", from);
        }
        if !query.is_empty() {
            return format!("I couldn't find an email about {}, sir.", query);
        }
        return "Your inbox is empty, sir.".to_string();
    }
    if messages.len() == 1 {
        let message = &messages[0];
        let gist = email_gist(message);
        let subject = clean_subject(message.get("subject").and_then(|v| v.as_str()).unwrap_or(""));
        let base = format!(
            "{}Your latest email from {} is about {}.",
            lead,
            sender_name_value(message),
            subject
        );
        let full = if gist.is_empty() {
            base
        } else {
            format!("{} {}", base, gist)
        };
        return full.trim().to_string();
    }
    let intro = if !from.is_empty() {
        format!("I found {} emails from {}, sir.", messages.len(), from)
    } else if !query.is_empty() {
        format!("I found {} emails about {}, sir.", messages.len(), query)
    } else {
        format!("You have {} recent emails, sir.", messages.len())
    };
    let lines: Vec<String> = messages
        .iter()
        .take(3)
        .map(|message| {
            let gist = email_gist(message);
            let subject = clean_subject(message.get("subject").and_then(|v| v.as_str()).unwrap_or(""));
            let base = format!("{} wrote about {}.", sender_name_value(message), subject);
            if gist.is_empty() {
                base
            } else {
                format!("{} {}", base, gist)
            }
        })
        .collect();
    let more = if messages.len() > 3 {
        format!(" There are {} more.", messages.len() - 3)
    } else {
        String::new()
    };
    truncate_speech(&format!("{} {}{}", intro, lines.join(" "), more), 560)
}

/// Spoken summary for a list of unread messages.
fn unread_email_speech(messages: &[Value]) -> String {
    if messages.is_empty() {
        return "You have no unread emails, sir.".to_string();
    }
    let summary = email_speech(messages, "", "", "");
    if messages.len() == 1 {
        summary
    } else {
        summary.replacen("recent emails", "unread emails", 1)
    }
}

fn find_body_delimiter(text: &str) -> Option<(usize, usize)> {
    let patterns = [
        r"(?i)^\s*(?:saying|that says|reading|telling (?:him|her|them)(?: that)?)\s+",
        r"(?i)\s+(?:saying|that says|reading|telling (?:him|her|them)(?: that)?)\s+",
        r"(?i),\s*(?:saying|that says|reading|telling (?:him|her|them)(?: that)?)\s+",
        r"(?i)\s+with(?: the)? (?:message|body)\s*[:,]?\s+",
        r"\s*:\s+",
    ];
    for pattern in patterns {
        if let Ok(re) = Regex::new(pattern) {
            if let Some(found) = re.find(text) {
                return Some((found.start(), found.end() - found.start()));
            }
        }
    }
    None
}

fn subject_from_body(body: &str) -> String {
    let words: Vec<&str> = body.split_whitespace().take(6).collect();
    let joined = words.join(" ");
    if joined.is_empty() {
        return "Quick note".to_string();
    }
    let mut chars = joined.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Quick note".to_string(),
    }
}

fn time_of_day_greeting() -> &'static str {
    let hour = chrono::Local::now().hour();
    if hour < 5 {
        "Good evening"
    } else if hour < 12 {
        "Good morning"
    } else if hour < 18 {
        "Good afternoon"
    } else {
        "Good evening"
    }
}

/* ── Offline router steps ─────────────────────────────────────────────────── */

async fn step_remember(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    let re = Regex::new(r"(?i)^(?:please\s+)?remember(?:\s+that)?\s+(.+)$").ok()?;
    let caps = re.captures(text)?;
    let fact = caps.get(1)?.as_str().trim();
    let result = execute_tool(ctx, "remember", &json!({ "fact": fact }), tctx).await;
    non_empty(result_speech(&result))
}

async fn step_memory_query(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    if is_match(
        r"(?i)^(?:what do you remember|show (?:me )?(?:your |my )?memories|list (?:your |my )?memories|recall (?:your )?memories|what have you remembered)$",
        text,
    ) {
        let result = execute_tool(ctx, "recall_memory", &json!({}), tctx).await;
        return non_empty(result_speech(&result));
    }
    None
}

async fn email_messages_from(result: &Value) -> Vec<Value> {
    result
        .pointer("/data/messages")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

async fn step_email(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    // 1. Summarize inbox (all mail or unread only).
    if let Some(caps) = Regex::new(
        r"(?i)^summarize\s+(?:my\s+|the\s+|all\s+)?(?:(unread|new|recent)\s+)?(?:inbox|emails|mail)$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        let qualifier = caps.get(1).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
        let unread = qualifier == "unread";
        let result = execute_tool(
            ctx,
            "list_emails",
            &json!({ "limit": 5, "unread": unread }),
            tctx,
        )
        .await;
        if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            let messages = email_messages_from(&result).await;
            return non_empty(if unread {
                unread_email_speech(&messages)
            } else {
                email_speech(&messages, "", "", "")
            });
        }
        return non_empty(result_speech(&result));
    }

    // 2. Summarize a thread or a specific email.
    if let Some(caps) = Regex::new(
        r"(?i)^summarize\s+(?:the\s+)?(?:thread|conversation|emails?)\s+(?:from|about|with|regarding)\s+(.+)$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        let query = caps.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        let result = execute_tool(
            ctx,
            "summarize_thread",
            &json!({ "query": query, "limit": 6 }),
            tctx,
        )
        .await;
        if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            let messages = email_messages_from(&result).await;
            return non_empty(email_speech(&messages, "", &query, ""));
        }
        return non_empty(result_speech(&result));
    }
    if is_match(
        r"(?i)^summarize\s+(?:this|that|the)\s+(?:thread|conversation|email)$",
        text,
    ) {
        let last = ctx.db.get_state("lastEmail").filter(|v| !v.is_null());
        let query = match &last {
            Some(value) => clean_subject(value.get("subject").and_then(|v| v.as_str()).unwrap_or("")),
            None => String::new(),
        };
        if query.is_empty() {
            return Some("Check an email first, sir, and I will summarize it.".to_string());
        }
        let result = execute_tool(
            ctx,
            "summarize_thread",
            &json!({ "query": query, "limit": 6 }),
            tctx,
        )
        .await;
        if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            let messages = email_messages_from(&result).await;
            return non_empty(email_speech(&messages, "", &query, ""));
        }
        return non_empty(result_speech(&result));
    }

    // 3. Draft a reply.
    if let Some(caps) = Regex::new(
        r"(?i)^(?:draft|write|compose|prepare)\s+(?:a\s+|an\s+)?(?:quick\s+)?reply\b(.*)$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        let mut rest = caps.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        let mut target_text = String::new();
        let mut body = String::new();
        if Regex::new(r"(?i)^to\s+").map(|re| re.is_match(&rest)).unwrap_or(false) {
            rest = Regex::new(r"(?i)^to\s+")
                .map(|re| re.replace(&rest, "").trim().to_string())
                .unwrap_or(rest);
            if let Some((start, len)) = find_body_delimiter(&rest) {
                target_text = rest[..start].trim().to_string();
                body = rest[start + len..].trim().to_string();
            } else if let Some(comma) = Regex::new(r"^([^,]+),\s*(.+)$").ok().and_then(|re| re.captures(&rest)) {
                target_text = comma.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
                body = comma.get(2).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
            } else {
                target_text = rest.clone();
            }
            target_text = Regex::new(r"\s*,$")
                .map(|re| re.replace(&target_text, "").into_owned())
                .unwrap_or(target_text);
            target_text = Regex::new(r"(?i)^(?:the\s+)?(?:email|message)\s+(?:from\s+)?")
                .map(|re| re.replace(&target_text, "").into_owned())
                .unwrap_or(target_text);
            target_text = Regex::new(r"(?i)^from\s+")
                .map(|re| re.replace(&target_text, "").into_owned())
                .unwrap_or(target_text);
            target_text = target_text.trim().to_string();
        } else if let Some((start, len)) = find_body_delimiter(&rest) {
            body = rest[start + len..].trim().to_string();
        } else {
            body = rest
                .trim_start_matches(|c: char| matches!(c, ',' | ':' | '-' | ' ' | '\t' | '\n' | '\r'))
                .trim()
                .to_string();
        }

        let state_last = ctx.db.get_state("lastEmail").filter(|v| !v.is_null());
        let target: Value = if !target_text.is_empty() {
            let is_address = Regex::new(ADDRESS_RE)
                .map(|re| re.is_match(&target_text))
                .unwrap_or(false);
            if is_address {
                json!({ "from": { "name": "", "address": target_text }, "subject": "", "messageId": "" })
            } else {
                let matches_known = state_last
                    .as_ref()
                    .map(|known| {
                        let name = known
                            .get("from")
                            .and_then(|f| f.get("name"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let address = known
                            .get("from")
                            .and_then(|f| f.get("address"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        format!("{} {}", name, address)
                            .to_lowercase()
                            .contains(&target_text.to_lowercase())
                    })
                    .unwrap_or(false);
                if matches_known {
                    state_last.clone().unwrap_or(Value::Null)
                } else {
                    let lookup = execute_tool(
                        ctx,
                        "list_emails",
                        &json!({ "limit": 1, "from": target_text }),
                        tctx,
                    )
                    .await;
                    let found = lookup.get("ok").and_then(|v| v.as_bool()).unwrap_or(false)
                        && lookup.pointer("/data/messages/0").is_some();
                    if found {
                        lookup.pointer("/data/messages/0").cloned().unwrap_or(Value::Null)
                    } else {
                        return Some(format!("I couldn't find an email from {}, sir.", target_text));
                    }
                }
            }
        } else {
            state_last.unwrap_or(Value::Null)
        };

        let target_address = target
            .get("from")
            .and_then(|f| f.get("address"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if target.is_null() || target_address.is_empty() {
            return Some(
                "Who should I reply to, sir? Check their email first, or give me their address."
                    .to_string(),
            );
        }
        if body.is_empty() {
            return Some("What would you like the reply to say, sir?".to_string());
        }
        let target_subject = target.get("subject").and_then(|v| v.as_str()).unwrap_or("");
        let subject = if !target_subject.is_empty() {
            format!("Re: {}", clean_subject(target_subject))
        } else {
            "Re: your message".to_string()
        };
        let recipient_name = target
            .get("from")
            .and_then(|f| f.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let message_id = target
            .get("messageId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let result = execute_tool(
            ctx,
            "draft_email",
            &json!({
                "to": target_address,
                "subject": subject,
                "body": body,
                "recipient_name": recipient_name,
                "in_reply_to": message_id,
                "references": message_id
            }),
            tctx,
        )
        .await;
        return non_empty(result_speech(&result));
    }

    // 4. Compose a new email to an explicit address.
    if let Some(caps) = Regex::new(
        r"(?i)^(?:send|draft|write|compose|prepare)\s+(?:an?\s+)?(?:new\s+)?(?:email|mail)\s+to\s+(.+)$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        let rest = caps.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        let address_re = Regex::new(r"(?i)^<?([^\s@<>]+@[^\s@<>]+\.[^\s@<>]+)>?[\s,;]*(.*)$").unwrap();
        let Some(address_caps) = address_re.captures(&rest) else {
            return Some(
                "Give me the recipient's full email address, sir, and I'll draft it.".to_string(),
            );
        };
        let to = address_caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
        let after = address_caps.get(2).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        if after.is_empty() {
            return Some("What should the email say, sir?".to_string());
        }
        let delim = find_body_delimiter(&after).or_else(|| {
            Regex::new(r"^,\s*")
                .ok()
                .and_then(|re| re.find(&after))
                .map(|m| (m.start(), m.end() - m.start()))
        });
        let (subject_part, body) = match delim {
            Some((start, len)) => (
                after[..start].trim().to_string(),
                after[start + len..].trim().to_string(),
            ),
            None => (String::new(), after.clone()),
        };
        if body.is_empty() {
            return Some("What should the email say, sir?".to_string());
        }
        let subject_part = Regex::new(r"(?i)^(?:about|regarding|with subject|subject)\s+")
            .map(|re| re.replace(&subject_part, "").into_owned())
            .unwrap_or(subject_part);
        let subject_part = subject_part
            .trim_end_matches(|c: char| c == ',' || c == '.' || c.is_whitespace())
            .trim()
            .to_string();
        let subject = if subject_part.is_empty() {
            subject_from_body(&body)
        } else {
            subject_part
        };
        let result = execute_tool(
            ctx,
            "draft_email",
            &json!({ "to": to, "subject": subject, "body": body, "recipient_name": "" }),
            tctx,
        )
        .await;
        return non_empty(result_speech(&result));
    }

    // 5. Read or search the inbox.
    let mut qualifier = String::new();
    let mut filter_kind = String::new();
    let mut filter_value = String::new();
    let mut matched = false;
    if let Some(caps) = Regex::new(
        r"(?i)^(?:check|read|show|get|open|look at|fetch|pull up|see)\s+(?:my\s+|the\s+)?(?:(latest|new|recent|last|unread)\s+)?(?:emails?|mail|inbox|messages?)(?:\s+(from|about)\s+(.+))?$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        qualifier = caps.get(1).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
        filter_kind = caps.get(2).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
        filter_value = caps.get(3).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        matched = true;
    } else if is_match(r"(?i)^(?:any\s+)?(?:new|latest|recent)\s+(?:emails?|mail)$", text) {
        qualifier = "new".to_string();
        matched = true;
    }
    if !matched {
        if let Some(caps) = Regex::new(
            r"(?i)^(?:do\s+i\s+have|have\s+i\s+got|did\s+i\s+get)\s+(?:any\s+)?(unread|new|recent)\s+(?:emails?|mail|messages?)$",
        )
        .ok()
        .and_then(|re| re.captures(text))
        {
            qualifier = caps.get(1).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
            matched = true;
        } else if is_match(r"(?i)^(?:any\s+)?unread\s+(?:emails?|mail|messages?|inbox)$", text) {
            qualifier = "unread".to_string();
            matched = true;
        }
    }
    if matched {
        let unread = qualifier == "unread";
        let limit = if qualifier == "latest" || qualifier == "last" {
            1
        } else if unread {
            5
        } else {
            3
        };
        let mut args = json!({ "limit": limit });
        let mut from = String::new();
        let mut query = String::new();
        if unread {
            args["unread"] = json!(true);
        }
        if filter_kind == "from" && !filter_value.is_empty() {
            from = filter_value.clone();
            args["from"] = json!(filter_value);
        }
        if filter_kind == "about" && !filter_value.is_empty() {
            query = filter_value.clone();
            args["query"] = json!(filter_value);
        }
        let result = execute_tool(ctx, "list_emails", &args, tctx).await;
        if !result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
            return non_empty(result_speech(&result));
        }
        let messages = email_messages_from(&result).await;
        if unread && from.is_empty() && query.is_empty() {
            return non_empty(unread_email_speech(&messages));
        }
        return non_empty(email_speech(&messages, &from, &query, ""));
    }
    None
}

fn match_action_text(text: &str, patterns: &[&str]) -> Option<(String, bool)> {
    // Returns (group 1 or empty, has_group).
    for pattern in patterns {
        if let Ok(re) = Regex::new(pattern) {
            if let Some(caps) = re.captures(text) {
                return Some((
                    caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_default(),
                    caps.get(1).is_some(),
                ));
            }
        }
    }
    None
}

async fn step_volume_brightness(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    // Volume
    if let Some((group, has_group)) = match_action_text(
        text,
        &[
            r"(?i)^(?:turn|put|take|set)?\s*(?:the\s+)?(?:volume|sound(?:\s+volume)?)\s+(up|down)$",
            r"(?i)^(?:increase|raise|lower|decrease|turn up|turn down|bump)\s+(?:the\s+)?(?:volume|sound)$",
        ],
    ) {
        let action = if has_group && !group.is_empty() {
            group.to_lowercase()
        } else if is_match(r"(?i)increase|raise|turn up|bump", text) {
            "up".to_string()
        } else {
            "down".to_string()
        };
        let result = execute_tool(ctx, "set_volume", &json!({ "action": action }), tctx).await;
        return non_empty(result_speech(&result));
    }
    if is_match(
        r"(?i)^(?:turn it up|louder|volume up|sound up|a little louder|turn up the volume)$",
        text,
    ) {
        let result = execute_tool(ctx, "set_volume", &json!({ "action": "up" }), tctx).await;
        return non_empty(result_speech(&result));
    }
    if is_match(
        r"(?i)^(?:turn it down|quieter|volume down|sound down|a little quieter|turn down the volume)$",
        text,
    ) {
        let result = execute_tool(ctx, "set_volume", &json!({ "action": "down" }), tctx).await;
        return non_empty(result_speech(&result));
    }
    if is_match(
        r"(?i)^(?:mute|mute (?:the )?(?:sound|volume|audio|pc|computer)|toggle mute|unmute|unmute (?:the )?(?:sound|volume|audio))$",
        text,
    ) {
        let result = execute_tool(ctx, "set_volume", &json!({ "action": "mute" }), tctx).await;
        return non_empty(result_speech(&result));
    }

    // Brightness
    if let Some(caps) = Regex::new(
        r"(?i)^(?:set\s+)?(?:the\s+)?(?:screen\s+|display\s+)?brightness\s+(?:to\s+)?(\d{1,3})\s*%?$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        let level: i64 = caps.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(50);
        let result = execute_tool(
            ctx,
            "set_brightness",
            &json!({ "action": "set", "level": level }),
            tctx,
        )
        .await;
        return non_empty(result_speech(&result));
    }
    if let Some((group, has_group)) = match_action_text(
        text,
        &[
            r"(?i)^(?:(?:turn|put|set)\s+)?(?:the\s+)?(?:screen\s+|display\s+)?brightness\s+(up|down)$",
            r"(?i)^(?:(?:turn|make)\s+)?(?:the\s+)?(?:screen|display)\s+(brighter|dimmer)$",
            r"(?i)^(increase|raise|lower|decrease|turn up|turn down)\s+(?:the\s+)?(?:screen\s+|display\s+)?brightness$",
        ],
    ) {
        let probe = if has_group && !group.is_empty() { group.as_str() } else { text };
        let action = if is_match(r"(?i)up|brighter|increase|raise", probe) {
            "up"
        } else {
            "down"
        };
        let result = execute_tool(ctx, "set_brightness", &json!({ "action": action }), tctx).await;
        return non_empty(result_speech(&result));
    }
    if is_match(r"(?i)^(?:brighter|dimmer)$", text) {
        let action = if is_match(r"(?i)brighter", text) { "up" } else { "down" };
        let result = execute_tool(ctx, "set_brightness", &json!({ "action": action }), tctx).await;
        return non_empty(result_speech(&result));
    }
    None
}

/// Map a plain-English music command to a media action, or None when the
/// sentence is not about music.
fn media_action_for_text(text: &str) -> Option<&'static str> {
    let normalized = text.replace('\u{2019}', "'").to_lowercase();
    let mut key = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    key = key
        .trim_matches(|c: char| c == '.' || c == '!' || c == '?' || c == ',' || c == ';')
        .trim()
        .to_string();
    for prefix in ["hey jarvis, ", "hey jarvis ", "jarvis, ", "jarvis ", "please "] {
        if let Some(rest) = key.strip_prefix(prefix) {
            key = rest.trim().to_string();
        }
    }
    for suffix in [" please", " now"] {
        if let Some(rest) = key.strip_suffix(suffix) {
            key = rest.trim().to_string();
        }
    }
    match key.as_str() {
        "what's playing" | "what is playing" | "what song is this" | "what's this song"
        | "what music is playing" | "what are you playing" | "now playing" | "current song"
        | "current track" | "what track is this" | "what's the song" | "what is this song"
        | "what's playing right now" | "what is playing right now" => Some("status"),
        "skip" | "skip song" | "skip track" | "skip this" | "skip this song" | "skip this track"
        | "skip to the next song" | "skip to the next track" | "next" | "next song"
        | "next track" | "play next" | "play next song" | "play next track" => Some("next"),
        "previous" | "previous song" | "previous track" | "prev" | "prev song" | "prev track"
        | "go back a song" | "go back a track" | "last song" | "play previous song"
        | "play previous track" | "go to previous song" => Some("previous"),
        "pause" | "pause music" | "pause the music" | "pause song" | "pause the song"
        | "pause playback" | "pause the song please" => Some("pause"),
        "play" | "play music" | "play the music" | "resume" | "resume music" | "resume the music"
        | "resume playback" | "continue music" | "play the song" | "play song" | "unpause"
        | "continue the music" => Some("play"),
        "stop" | "stop music" | "stop the music" | "stop the song" | "stop playback"
        | "turn off music" | "turn off the music" | "music off" | "shut off music"
        | "shut the music off" | "shut off the music" => Some("stop"),
        _ => None,
    }
}

async fn step_media(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    let action = media_action_for_text(text)?;
    let result = execute_tool(ctx, "media_control", &json!({ "action": action }), tctx).await;
    non_empty(result_speech(&result))
}

async fn step_system(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    // Lock screen
    if is_match(
        r"(?i)^(?:lock|secure)\s+(?:the\s+|my\s+)?(?:screen|pc|computer|workstation|system|it)$",
        text,
    ) || is_match(r"(?i)^(?:lock it|lock)$", text)
    {
        let result = execute_tool(ctx, "lock_screen", &json!({}), tctx).await;
        return non_empty(result_speech(&result));
    }

    // Screenshot
    if is_match(
        r"(?i)^(?:take|capture|grab|snap)\s+(?:a\s+)?(?:screenshot|screen\s?shot|screen capture|snapshot)(?:\s+of\s+(?:the\s+|my\s+)?screen)?$",
        text,
    ) || is_match(r"(?i)^(?:screenshot|capture screen)$", text)
    {
        let result = execute_tool(ctx, "take_screenshot", &json!({}), tctx).await;
        return non_empty(result_speech(&result));
    }

    // Clipboard
    if is_match(
        r"(?i)^(?:what(?:'s| is)\s+(?:on|in)\s+(?:my\s+|the\s+)?clipboard|read\s+(?:my\s+|the\s+)?clipboard|show\s+(?:my\s+|the\s+)?clipboard)$",
        text,
    ) {
        let result = execute_tool(ctx, "read_clipboard", &json!({}), tctx).await;
        return non_empty(result_speech(&result));
    }
    let clipboard_caps = Regex::new(
        r#"(?i)^(?:copy|put|write)\s+(.+?)\s+(?:to|into|onto|on)\s+(?:my\s+|the\s+)?clipboard$"#,
    )
    .ok()
    .and_then(|re| re.captures(text))
    .or_else(|| {
        Regex::new(r"(?i)^set\s+(?:my\s+|the\s+)?clipboard\s+to\s+(.+)$")
            .ok()
            .and_then(|re| re.captures(text))
    })
    .or_else(|| {
        Regex::new(r"(?i)^copy\s*:\s*(.+)$")
            .ok()
            .and_then(|re| re.captures(text))
    });
    if let Some(caps) = clipboard_caps {
        let value = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let text_to_copy = strip_one_quotes(value);
        let result = execute_tool(
            ctx,
            "write_clipboard",
            &json!({ "text": text_to_copy }),
            tctx,
        )
        .await;
        return non_empty(result_speech(&result));
    }

    // Open URL
    if let Some(caps) = Regex::new(
        r"(?i)^(?:open|go to|visit|browse(?: to)?|pull up)\s+((?:https?://|www\.)[^\s]+|(?:[a-z0-9-]+\.)+(?:com|org|net|io|dev|ai|co|app|edu|gov|me|tv|gg|uk|de|fr|ca|au)(?:/[^\s]*)?)$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        let url = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let result = execute_tool(ctx, "open_url", &json!({ "url": url }), tctx).await;
        return non_empty(result_speech(&result));
    }

    // Date/time
    if is_match(
        r"(?i)^(?:what(?:'s| is)\s+(?:the\s+)?(?:time|date|date and time|time and date)|what time is it|what day is it|tell me the time|current time|today(?:'s)? date|date and time|time and date)$",
        text,
    ) {
        let info = get_system_info();
        let time = value_text(info.get("time"));
        let date = value_text(info.get("date"));
        if is_match(r"(?i)date and time|time and date", text) {
            return Some(format!("It's {} on {}, sir.", time, date));
        }
        if is_match(r"(?i)time", text) && !is_match(r"(?i)date|day", text) {
            return Some(format!("It's {}, sir.", time));
        }
        return Some(format!("Today is {}, sir.", date));
    }

    // System status
    if is_match(
        r"(?i)^(?:system (?:status|info|report)|status report|diagnostics?|how(?:'s| is) (?:the )?(?:system|pc|computer) (?:doing|running))$",
        text,
    ) {
        let result = execute_tool(ctx, "get_system_info", &json!({}), tctx).await;
        let data = result.get("data").cloned().unwrap_or_else(|| json!({}));
        let time = truthy_text(data.get("time"), "now");
        let cpu = truthy_text(data.get("cpuCount"), "several");
        let free = nullish_text(data.get("freeMemoryGb"), "?");
        return Some(format!(
            "All systems nominal, sir. It's {}, with {} CPU cores and about {} gigabytes of memory free.",
            time, cpu, free
        ));
    }

    None
}

async fn step_shell(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    let mut command = String::new();
    let mut shell = String::new();
    if let Some(caps) = Regex::new(
        r"(?i)^(?:run|execute)\s+(?:a\s+)?(?:(powershell|pwsh|cmd|bash|zsh|sh)\s+)?(?:shell\s+command|terminal command|command|script)\s*(?:[:\-]\s*|\s+)?(.+)$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        shell = caps.get(1).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
        command = strip_one_quotes(caps.get(2).map(|m| m.as_str()).unwrap_or(""));
    } else if let Some(caps) = Regex::new(
        r"(?i)^(?:run|execute)\s+(?:(powershell|pwsh|cmd|bash|zsh|sh)\s+)?(.+)$",
    )
    .ok()
    .and_then(|re| re.captures(text))
    {
        let candidate = caps.get(2).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        let first_word = candidate.split_whitespace().next().unwrap_or("").to_string();
        let known_command = Regex::new(
            r"(?i)^(?:ipconfig|whoami|hostname|systeminfo|date|echo|ls|dir|pwd|ping|curl|node|python3?|git|npm|npx|Get-[A-Za-z]+|[A-Za-z0-9_.-]+\.exe)$",
        )
        .map(|re| re.is_match(&first_word))
        .unwrap_or(false);
        if let Some(shell_group) = caps.get(1) {
            shell = shell_group.as_str().to_lowercase();
            command = candidate;
        } else if known_command
            && !is_match(r"^run\s+(?:[A-Z][a-z]+\s*)+$", text)
            && !is_match(r"(?i)^(?:chrome|discord|spotify|steam|notepad|edge|code)$", &first_word)
        {
            command = candidate;
        } else {
            return None;
        }
    }
    if command.is_empty() {
        return None;
    }
    let result = execute_tool(
        ctx,
        "run_shell",
        &json!({ "command": command, "shell": shell }),
        tctx,
    )
    .await;
    if result.get("pendingAction").map(|v| !v.is_null()).unwrap_or(false) {
        return non_empty(result_speech(&result));
    }
    if !result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return non_empty(result_speech(&result));
    }
    let stdout = result
        .pointer("/data/stdout")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if stdout.is_empty() {
        return Some("Done, sir.".to_string());
    }
    Some(one_line(&stdout, 340))
}

/// Pull the search words out of a spoken Google search request. Returns None
/// for local searches (files, PC, email), which other steps handle.
fn parse_web_search(text: &str) -> Option<String> {
    let trim_query = |raw: &str| -> Option<String> {
        let mut query = raw
            .trim()
            .trim_matches(|c: char| matches!(c, '?' | '!' | '.' | ',' | ';') || c.is_whitespace())
            .to_string();
        let lower = query.to_lowercase();
        for tail in [" on google", " on the web", " on the internet", " in google", " online"] {
            if lower.ends_with(tail) {
                let cut = query.len() - tail.len();
                query = query[..cut].trim().to_string();
                break;
            }
        }
        let query = strip_one_quotes(&query);
        let query = query.trim().to_string();
        if query.is_empty() || query.eq_ignore_ascii_case("for") {
            None
        } else {
            Some(query)
        }
    };

    let explicit = [
        r"(?i)^(?:search|google)\s+(?:for\s+)?(.+?)\s+on\s+(?:google|the\s+web|the\s+internet|online)$",
        r"(?i)^(?:do\s+a\s+)?google\s+search\s+(?:for\s+)?(.+)$",
        r"(?i)^(?:search\s+(?:the\s+)?(?:web|internet|google)|google|search\s+google)\s+(?:for\s+)?(.+)$",
        r"(?i)^(?:look\s+up|lookup)\s+(.+?)\s+on\s+(?:google|the\s+web|the\s+internet|online)$",
    ];
    for pattern in explicit {
        if let Some(caps) = Regex::new(pattern).ok().and_then(|re| re.captures(text)) {
            let raw = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            return trim_query(raw);
        }
    }

    // Bare "search ..." / "google ...". Keep local searches away from the web.
    let caps = Regex::new(r"(?i)^(?:search|google)\s+(?:for\s+)?(.+)$")
        .ok()
        .and_then(|re| re.captures(text))?;
    let raw = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let lower = raw.to_lowercase();
    let local = Regex::new(
        r"(?i)^(?:my\s+|the\s+|for\s+)?(?:pc|computer|files?|folders?|director(?:y|ies)|documents?|downloads?|desktop|emails?|mail|inbox|messages?|contacts?)\b",
    )
    .map(|re| re.is_match(&lower))
    .unwrap_or(false);
    if local {
        return None;
    }
    trim_query(raw)
}

async fn step_web_search(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    let query = parse_web_search(text)?;
    let result = execute_tool(ctx, "web_search", &json!({ "query": query }), tctx).await;
    non_empty(result_speech(&result))
}

async fn step_files(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    let caps = Regex::new(
        r"(?i)^(?:search(?:\s+(?:my\s+)?(?:pc|computer|files?))?\s+for|find(?:\s+(?:me\s+)?(?:a\s+|the\s+)?(?:file|folder|directory))?|locate|look\s+for)\s+(?:a\s+|the\s+)?(?:file|folder|directory)?\s*(?:named|called|for)?\s*(.+)$",
    )
    .ok()?
    .captures(text)?;
    let raw = caps.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
    if is_match(r"(?i)email|mail|inbox", &raw)
        && is_match(r"(?i)^find\b", text)
        && !is_match(r"(?i)file|folder|directory", text)
    {
        return None;
    }
    let query = strip_one_quotes(&raw);
    let query = Regex::new(r"[?.!]+$")
        .map(|re| re.replace(&query, "").into_owned())
        .unwrap_or(query);
    let query = query.trim().to_string();
    if query.is_empty() {
        return Some("What file should I look for, sir?".to_string());
    }
    let result = execute_tool(ctx, "search_files", &json!({ "query": query }), tctx).await;
    if !result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        return non_empty(result_speech(&result));
    }
    let results: Vec<Value> = result
        .pointer("/data/results")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if results.is_empty() {
        return Some(format!("I couldn't find anything called {}, sir.", query));
    }
    let names: Vec<String> = results
        .iter()
        .take(3)
        .map(|item| {
            let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let is_dir = item.get("isDir").and_then(|v| v.as_bool()).unwrap_or(false);
            let folder = item.get("folder").and_then(|v| v.as_str()).unwrap_or("");
            format!("{}{} in {}", name, if is_dir { ", a folder" } else { "" }, folder)
        })
        .collect();
    Some(format!(
        "I found {} match{}, sir. {}.",
        results.len(),
        if results.len() == 1 { "" } else { "es" },
        names.join("; ")
    ))
}

async fn step_apps(text: &str, ctx: &Ctx, tctx: &mut ToolContext) -> Option<String> {
    // Rescan index
    if is_match(
        r"(?i)^(?:re)?scan\s+(?:my\s+|the\s+)?(?:apps?|applications?|games?|pc|computer|programs?)$",
        text,
    ) || is_match(r"(?i)^refresh\s+(?:the\s+)?app index$", text)
    {
        let result = execute_tool(ctx, "scan_apps", &json!({}), tctx).await;
        return non_empty(result_speech(&result));
    }

    // List apps/games
    if is_match(
        r"(?i)^(?:list|show|what(?:'s| is| are)?|which)?\s*(?:all\s+)?(?:my\s+|the\s+|installed\s+)?(?:apps?|applications?|programs?|games?)(?:\s+(?:are|do i have|have i got|installed|on (?:my|this) (?:pc|computer)))*\s*\??$",
        text,
    ) {
        let kind = if is_match(r"(?i)\b(?:games?|titles?)\b", text)
            && !is_match(r"(?i)\b(?:apps?|applications?|programs?)\b", text)
        {
            "game"
        } else {
            ""
        };
        let result = execute_tool(ctx, "list_apps", &json!({ "kind": kind }), tctx).await;
        return non_empty(result_speech(&result));
    }

    // Close app
    if let Some(caps) = Regex::new(r"(?i)^(?:close|quit|exit|kill|stop)\s+(.+)$")
        .ok()
        .and_then(|re| re.captures(text))
    {
        let raw = caps.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        let mut name = Regex::new(r"(?i)\s+(?:for me|please|now)$")
            .map(|re| re.replace(&raw, "").trim().to_string())
            .unwrap_or(raw);
        name = Regex::new(r"(?i)^(?:the\s+)?(?:app|game|application|program)\s+(?:called\s+|named\s+)?")
            .map(|re| re.replace(&name, "").trim().to_string())
            .unwrap_or(name)
            .trim()
            .to_string();
        if is_match(r"(?i)^(?:talking|speaking|your voice|the voice|it)$", &name) {
            return Some("As you wish, sir.".to_string());
        }
        let result = execute_tool(ctx, "close_app", &json!({ "app": name }), tctx).await;
        return non_empty(result_speech(&result));
    }

    // Open/launch app
    if let Some(caps) = Regex::new(r"(?i)^(?:open|launch|start|fire up|bring up|run)\s+(.+)$")
        .ok()
        .and_then(|re| re.captures(text))
    {
        let raw = caps.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        let mut name = Regex::new(r"(?i)\s+(?:for me|please|now)$")
            .map(|re| re.replace(&raw, "").trim().to_string())
            .unwrap_or(raw);
        name = strip_one_quotes(&name);
        name = Regex::new(r"(?i)^(?:the\s+)?(?:app|application|program|game)\s+(?:called\s+|named\s+)?")
            .map(|re| re.replace(&name, "").trim().to_string())
            .unwrap_or(name)
            .trim()
            .to_string();
        if name.is_empty() {
            return Some("Which app should I open, sir?".to_string());
        }
        let result = execute_tool(ctx, "open_app", &json!({ "app": name }), tctx).await;
        return non_empty(result_speech(&result));
    }

    None
}

fn step_social(text: &str, is_single: bool) -> Option<String> {
    if !is_single {
        return None;
    }
    if is_match(
        r"(?i)^(?:hello|hi|hey|yo|good (?:morning|afternoon|evening)|greetings|jarvis)$",
        text,
    ) {
        return Some(format!(
            "{}, sir. All systems are online. How may I help?",
            time_of_day_greeting()
        ));
    }
    if is_match(
        r"(?i)^(?:thanks|thank you|thank you jarvis|cheers|appreciate it|nice work|well done)$",
        text,
    ) {
        return Some("Always a pleasure, sir.".to_string());
    }
    if is_match(r"(?i)^(?:who are you|what are you|introduce yourself)$", text) {
        return Some(
            "I'm J.A.R.V.I.S., your local assistant, sir. I launch apps and games, manage your inbox, control this PC, and keep track of what matters to you."
                .to_string(),
        );
    }
    if is_match(
        r"(?i)^(?:what can you do|help|what are your capabilities|commands|show commands)$",
        text,
    ) {
        return Some(
            "I can open or close apps and games, read Gmail and draft or send email, search Google in your browser, take screenshots, adjust volume and brightness, lock the PC, use the clipboard, search files, run shell commands, and remember preferences. Just ask in plain English, sir."
                .to_string(),
        );
    }
    if is_match(r"(?i)^(?:stop talking|be quiet|silence|shut up)$", text) {
        return Some("As you wish, sir.".to_string());
    }
    None
}

async fn handle_offline_step(
    step: &str,
    ctx: &Ctx,
    tctx: &mut ToolContext,
    is_single: bool,
) -> Option<String> {
    let stripped = step.trim();
    let text = Regex::new(r"[.!?]+$")
        .map(|re| re.replace(stripped, "").trim().to_string())
        .unwrap_or_else(|_| stripped.to_string());
    if text.is_empty() {
        return None;
    }
    if let Some(social) = step_social(&text, is_single) {
        return Some(social);
    }
    if let Some(out) = step_remember(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_memory_query(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_email(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_web_search(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_system(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_volume_brightness(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_media(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_shell(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_files(&text, ctx, tctx).await {
        return Some(out);
    }
    if let Some(out) = step_apps(&text, ctx, tctx).await {
        return Some(out);
    }
    None
}

struct TurnOutcome {
    content: String,
    provider: String,
}

/// Fast path for a single everyday command. Returns `None` when the message
/// needs the language model, so it can skip the model round trip.
async fn try_offline_turn(
    ctx: &Ctx,
    clean: &str,
    tctx: &mut ToolContext,
) -> Option<TurnOutcome> {
    let steps = split_command_chain(clean);
    if steps.len() != 1 {
        return None;
    }
    let spoken = handle_offline_step(&steps[0], ctx, tctx, true).await?;
    if spoken.is_empty() {
        return None;
    }
    Some(TurnOutcome {
        content: sanitize_spoken_text(&spoken),
        provider: "offline".to_string(),
    })
}

async fn run_offline_turn(
    ctx: &Ctx,
    clean: &str,
    tctx: &mut ToolContext,
    note: &str,
) -> TurnOutcome {
    if let Some(mut outcome) = try_offline_turn(ctx, clean, tctx).await {
        if !note.is_empty() {
            outcome.provider = "offline-fallback".to_string();
        }
        return outcome;
    }
    let steps = split_command_chain(clean);
    if steps.len() > 1 {
        let mut outputs: Vec<String> = Vec::new();
        for step in steps.iter() {
            if let Some(spoken) = handle_offline_step(step, ctx, tctx, false).await {
                if !spoken.is_empty() {
                    outputs.push(spoken);
                }
            }
        }
        if !outputs.is_empty() {
            let joined = outputs.join(" ");
            return TurnOutcome {
                content: sanitize_spoken_text(&joined),
                provider: if note.is_empty() { "offline" } else { "offline-fallback" }.to_string(),
            };
        }
    }
    TurnOutcome {
        content: "I didn't catch an offline command I can run, sir. Connect a local model or API in Settings for open-ended requests, or ask me to open an app, check email, take a screenshot, or control the system."
            .to_string(),
        provider: "offline".to_string(),
    }
}

/* ── LLM tool-calling loop ────────────────────────────────────────────────── */

async fn run_llm_turn(
    clean: &str,
    history: &[Message],
    settings: &FullSettings,
    ctx: &Ctx,
    tctx: &mut ToolContext,
    llm: &LlmConfig,
) -> Result<TurnOutcome, String> {
    let system = build_system_prompt(ctx, settings);
    let mut messages: Vec<Value> = vec![json!({ "role": "system", "content": system })];
    let start = history.len().saturating_sub(14);
    for message in &history[start..] {
        let role = if message.role == "assistant" { "assistant" } else { "user" };
        messages.push(json!({ "role": role, "content": message.content }));
    }
    messages.push(json!({ "role": "user", "content": clean }));
    let tools = tool_definitions();

    for round in 0..8 {
        let reply = call_llm(&messages, Some(&tools), llm, 90_000).await?;
        let calls: Vec<Value> = reply
            .tool_calls
            .as_ref()
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default();
        if calls.is_empty() {
            let text = sanitize_spoken_text(&strip_thinking_tags(&reply.content));
            return Ok(TurnOutcome {
                content: if text.is_empty() { "Done, sir.".to_string() } else { text },
                provider: llm.provider.clone(),
            });
        }
        let normalized: Vec<Value> = calls
            .iter()
            .enumerate()
            .map(|(index, call)| {
                let mut object = call.as_object().cloned().unwrap_or_default();
                let id = object
                    .get("id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("call_{round}_{index}"));
                object.insert("id".to_string(), json!(id));
                let kind = object
                    .get("type")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "function".to_string());
                object.insert("type".to_string(), json!(kind));
                Value::Object(object)
            })
            .collect();
        messages.push(json!({
            "role": "assistant",
            "content": reply.content,
            "tool_calls": normalized
        }));
        for call in &normalized {
            let name = call
                .pointer("/function/name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let raw_args = call.pointer("/function/arguments").cloned().unwrap_or(Value::Null);
            let args = match raw_args.clone() {
                Value::String(text) if !text.trim().is_empty() => {
                    serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({}))
                }
                Value::Object(_) => raw_args,
                _ => json!({}),
            };
            let result = execute_tool(ctx, &name, &args, tctx).await;
            messages.push(json!({
                "role": "tool",
                "tool_call_id": call.get("id").cloned().unwrap_or(Value::Null),
                "name": name,
                "content": tool_result_for_model(&result)
            }));
        }
    }

    let summaries: Vec<String> = tctx
        .steps
        .iter()
        .filter_map(|step| {
            step.get("summary")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        })
        .collect();
    let tail: Vec<String> = summaries.iter().rev().take(4).rev().cloned().collect();
    let summary_text = if tail.is_empty() {
        "I completed the steps, sir.".to_string()
    } else {
        tail.join(" ")
    };
    let content = sanitize_spoken_text(&summary_text);
    Ok(TurnOutcome {
        content,
        provider: llm.provider.clone(),
    })
}

/* ── Main entry point ─────────────────────────────────────────────────────── */

fn broadcast_message(ctx: &Ctx, message: &Message) {
    ctx.events.broadcast(json!({ "type": "message", "message": message }));
}

fn latest_pending_json(ctx: &Ctx) -> Value {
    match get_latest_pending(ctx, None) {
        Some(action) => serde_json::to_value(action).unwrap_or(Value::Null),
        None => Value::Null,
    }
}

fn pending_actions_json(ctx: &Ctx) -> Value {
    serde_json::to_value(get_open_pending_actions(ctx)).unwrap_or_else(|_| json!([]))
}

fn steps_from_message(message: &Value) -> Value {
    message
        .get("steps")
        .and_then(|v| v.as_array())
        .cloned()
        .map(Value::Array)
        .unwrap_or_else(|| json!([]))
}

fn truthy_or_null(value: Option<&Value>) -> Value {
    match value {
        Some(v) if is_truthy(v) => v.clone(),
        _ => Value::Null,
    }
}

/// Handle one user message: confirmations first, then LLM (with offline
/// fallback) or the built-in offline router when no LLM is configured.
pub async fn process_message(ctx: &Ctx, raw_text: &str, source: &str) -> Result<Value, ChatError> {
    let collapsed = raw_text.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = truncate_chars(&collapsed, 4000);
    if clean.is_empty() {
        return Err(ChatError {
            status: 400,
            message: "Message is empty.".to_string(),
        });
    }

    let settings = get_full_settings(&ctx.db);
    let history = ctx.db.recent_messages(16).unwrap_or_default();
    let user_message = ctx
        .db
        .add_message("user", &clean, json!({ "source": source }))
        .map_err(server_error)?;
    broadcast_message(ctx, &user_message);

    // A confirmation or cancellation applies to the current pending action before anything else.
    let intent = detect_confirm_intent(&clean);
    let pending_before = get_latest_pending(ctx, None);
    if let (Some(intent), Some(pending_before_action)) = (&intent, &pending_before) {
        let target = if intent.kind == ConfirmKind::Confirm && intent.wants_email {
            get_latest_pending(ctx, Some("send_email")).unwrap_or_else(|| pending_before_action.clone())
        } else {
            pending_before_action.clone()
        };
        if intent.kind == ConfirmKind::Confirm {
            let result = confirm_action(ctx, &target.id).await;
            let ok = result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            let message_value = result.get("message").filter(|v| v.is_object()).cloned();
            if ok {
                if let Some(message) = message_value {
                    let steps = steps_from_message(&message);
                    return Ok(json!({
                        "userMessage": user_message,
                        "message": message,
                        "pendingAction": latest_pending_json(ctx),
                        "pendingActions": pending_actions_json(ctx),
                        "provider": "confirmation",
                        "mailtoUrl": truthy_or_null(result.get("mailtoUrl")),
                        "steps": steps
                    }));
                }
            } else {
                let speech = result
                    .get("speech")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let content = sanitize_spoken_text(&speech);
                let steps = json!([{
                    "tool": "confirm_action",
                    "ok": false,
                    "pending": true,
                    "summary": truncate_speech(&speech, 170)
                }]);
                let message = ctx
                    .db
                    .add_message(
                        "assistant",
                        &content,
                        json!({ "steps": steps.clone(), "provider": "confirmation" }),
                    )
                    .map_err(server_error)?;
                broadcast_message(ctx, &message);
                return Ok(json!({
                    "userMessage": user_message,
                    "message": message,
                    "pendingAction": latest_pending_json(ctx),
                    "pendingActions": pending_actions_json(ctx),
                    "provider": "confirmation",
                    "steps": steps
                }));
            }
        } else {
            let result = cancel_action(ctx, &target.id).await;
            let message = result.get("message").cloned().unwrap_or(Value::Null);
            let steps = steps_from_message(&message);
            return Ok(json!({
                "userMessage": user_message,
                "message": message,
                "pendingAction": latest_pending_json(ctx),
                "pendingActions": pending_actions_json(ctx),
                "provider": "confirmation",
                "steps": steps
            }));
        }
    }

    if let Some(intent) = &intent {
        if pending_before.is_none() {
            let content = if intent.kind == ConfirmKind::Confirm {
                "There's nothing waiting for confirmation, sir."
            } else {
                "There's nothing to cancel, sir."
            };
            let message = ctx
                .db
                .add_message(
                    "assistant",
                    content,
                    json!({ "steps": [], "provider": "confirmation" }),
                )
                .map_err(server_error)?;
            broadcast_message(ctx, &message);
            return Ok(json!({
                "userMessage": user_message,
                "message": message,
                "pendingAction": Value::Null,
                "pendingActions": pending_actions_json(ctx),
                "provider": "confirmation",
                "steps": []
            }));
        }
    }

    let mut tctx = ToolContext::new();
    let llm = resolve_llm_config(&settings);
    let mut warning: Option<String> = None;
    let turn: TurnOutcome;

    if llm.provider != "offline" && llm.configured {
        // Everyday commands skip the model, so they answer at once.
        if let Some(outcome) = try_offline_turn(ctx, &clean, &mut tctx).await {
            turn = outcome;
        } else {
            match run_llm_turn(&clean, &history, &settings, ctx, &mut tctx, &llm).await {
                Ok(outcome) => turn = outcome,
                Err(error) => {
                    let warn = one_line(
                        if error.is_empty() { "Language model failed" } else { &error },
                        200,
                    );
                    warning = Some(warn.clone());
                    log_activity_meta(
                        ctx,
                        "assistant",
                        "Model fallback",
                        &format!("{} Using the built-in router.", warn),
                        "error",
                        json!({}),
                    );
                    let mut outcome = run_offline_turn(ctx, &clean, &mut tctx, &warn).await;
                    outcome.provider = "offline-fallback".to_string();
                    turn = outcome;
                }
            }
        }
    } else {
        if llm.provider != "offline" && !llm.configured {
            warning = Some(
                "The selected language model is not fully configured. Using the built-in router."
                    .to_string(),
            );
        }
        turn = run_offline_turn(ctx, &clean, &mut tctx, "").await;
    }

    let content = sanitize_spoken_text(&turn.content);
    let content = if content.is_empty() { "Done, sir.".to_string() } else { content };
    let steps = Value::Array(tctx.steps.clone());
    let message = ctx
        .db
        .add_message(
            "assistant",
            &content,
            json!({ "steps": steps.clone(), "provider": turn.provider }),
        )
        .map_err(server_error)?;
    broadcast_message(ctx, &message);

    Ok(json!({
        "userMessage": user_message,
        "message": message,
        "pendingAction": latest_pending_json(ctx),
        "pendingActions": pending_actions_json(ctx),
        "provider": turn.provider,
        "warning": warning,
        "mailtoUrl": tctx.mailto_url.clone().map(Value::String).unwrap_or(Value::Null),
        "steps": steps
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::update_settings;

    fn test_ctx(tag: &str) -> Ctx {
        let dir = std::env::temp_dir().join(format!(
            "jarvis-assistant-test-{tag}-{}",
            uuid::Uuid::new_v4()
        ));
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
    fn split_command_chain_handles_separators_and_quotes() {
        assert_eq!(
            split_command_chain("open calculator and what time is it"),
            vec!["open calculator", "what time is it"]
        );
        assert_eq!(
            split_command_chain("open notepad, and close it"),
            vec!["open notepad", "close it"]
        );
        assert_eq!(
            split_command_chain("check email then take a screenshot"),
            vec!["check email", "take a screenshot"]
        );
        assert_eq!(
            split_command_chain("open spotify, play music"),
            vec!["open spotify, play music"]
        );
        assert_eq!(
            split_command_chain("What time is it? Open Calculator."),
            vec!["What time is it", "Open Calculator."]
        );
        assert_eq!(
            split_command_chain("remember \"red, and blue\""),
            vec!["remember \"red, and blue\""]
        );
        assert_eq!(
            split_command_chain("search my pc for report.pdf"),
            vec!["search my pc for report.pdf"]
        );
        assert!(split_command_chain("   ").is_empty());
        assert_eq!(split_command_chain("set volume to 50; lock the screen"), vec!["set volume to 50", "lock the screen"]);
    }

    #[test]
    fn confirm_intent_matches_js_sets_and_patterns() {
        let yes = detect_confirm_intent("Yes, send it.").unwrap();
        assert_eq!(yes.kind, ConfirmKind::Confirm);
        assert!(!yes.wants_email);
        let send_email = detect_confirm_intent("yes send the email").unwrap();
        assert_eq!(send_email.kind, ConfirmKind::Confirm);
        assert!(send_email.wants_email);
        let send = detect_confirm_intent("send").unwrap();
        assert_eq!(send.kind, ConfirmKind::Confirm);
        assert!(!send.wants_email);
        assert_eq!(detect_confirm_intent("go ahead").unwrap().kind, ConfirmKind::Confirm);
        assert_eq!(detect_confirm_intent("Don't send it").unwrap().kind, ConfirmKind::Cancel);
        assert_eq!(detect_confirm_intent("cancel").unwrap().kind, ConfirmKind::Cancel);
        assert!(detect_confirm_intent("what time is it").is_none());
    }

    #[test]
    fn email_speech_builds_single_and_multi_message_summaries() {
        let single = json!({
            "from": {"name": "Alice", "address": "alice@example.com"},
            "subject": "Re: Lunch plans",
            "preview": "Hi Jarvis, are we still on for lunch tomorrow? Let me know."
        });
        let speech = email_speech(&[single.clone()], "", "", "");
        assert!(speech.contains("Alice"), "{speech}");
        assert!(speech.contains("Lunch plans"), "{speech}");
        assert!(speech.contains("are we still on for lunch tomorrow"), "{speech}");
        let empty = email_speech(&[], "Bob", "", "");
        assert_eq!(empty, "I couldn't find an email from Bob, sir.");
        let two = json!([
            {"from": {"name": "Alice", "address": "alice@example.com"}, "subject": "Lunch", "preview": "See you at noon."},
            {"from": {"name": "Bob", "address": "bob@example.com"}, "subject": "Report", "preview": "The report is ready."}
        ]);
        let multi = email_speech(two.as_array().unwrap(), "", "", "");
        assert!(multi.starts_with("You have 2 recent emails, sir."), "{multi}");
        assert!(multi.contains("Alice wrote about Lunch."), "{multi}");
        assert!(multi.contains("Bob wrote about Report."), "{multi}");
    }

    #[test]
    fn web_search_requests_are_parsed_and_local_searches_are_left_alone() {
        assert_eq!(parse_web_search("search the web for latest ai news").as_deref(), Some("latest ai news"));
        assert_eq!(parse_web_search("google best pizza near me").as_deref(), Some("best pizza near me"));
        assert_eq!(parse_web_search("search for cats on google").as_deref(), Some("cats"));
        assert_eq!(parse_web_search("look up rust tutorials on the web").as_deref(), Some("rust tutorials"));
        assert_eq!(parse_web_search("google search for \"weather tomorrow\"?").as_deref(), Some("weather tomorrow"));
        assert_eq!(parse_web_search("search for rust async book online").as_deref(), Some("rust async book"));
        assert_eq!(parse_web_search("search for").as_deref(), None);
        assert_eq!(parse_web_search("search my files for budget"), None);
        assert_eq!(parse_web_search("search my pc for report.pdf"), None);
        assert_eq!(parse_web_search("search for emails from bob"), None);
        assert_eq!(parse_web_search("search my emails for invoice"), None);
        assert_eq!(parse_web_search("open google chrome"), None);
        assert_eq!(parse_web_search("what time is it"), None);
        assert_eq!(unread_email_speech(&[]), "You have no unread emails, sir.");
        let two = json!([
            {"from": {"name": "Alice", "address": "alice@example.com"}, "subject": "Lunch", "preview": "See you at noon."},
            {"from": {"name": "Bob", "address": "bob@example.com"}, "subject": "Report", "preview": "The report is ready."}
        ]);
        let speech = unread_email_speech(two.as_array().unwrap());
        assert!(speech.starts_with("You have 2 unread emails, sir."), "{speech}");
    }

    #[test]
    fn greeting_and_system_prompt_are_stable() {
        let ctx = test_ctx("prompt");
        let settings = get_full_settings(&ctx.db);
        let prompt = build_system_prompt(&ctx, &settings);
        assert!(prompt.contains("You are J.A.R.V.I.S."));
        assert!(prompt.contains("Address the user as \"sir\""));
        assert!(prompt.contains("Host:"));
        assert!(prompt.contains("You have no saved memories yet."));
    }

    #[tokio::test]
    async fn empty_message_is_bad_request() {
        let ctx = test_ctx("empty");
        let err = process_message(&ctx, "   ", "text").await.unwrap_err();
        assert_eq!(err.status, 400);
        assert_eq!(err.message, "Message is empty.");
    }

    #[tokio::test]
    async fn offline_time_social_and_memory_flow() {
        let ctx = test_ctx("offline");

        let time = process_message(&ctx, "what time is it?", "text").await.unwrap();
        assert_eq!(time["provider"], "offline");
        assert_eq!(time["pendingAction"], Value::Null);
        assert_eq!(time["warning"], Value::Null);
        assert_eq!(time["mailtoUrl"], Value::Null);
        let reply = time["message"]["content"].as_str().unwrap_or("");
        assert!(reply.starts_with("It's ") && reply.ends_with(", sir."), "{reply}");
        assert_eq!(time["steps"], json!([]));
        assert_eq!(time["userMessage"]["role"], "user");
        assert_eq!(time["message"]["role"], "assistant");
        assert_eq!(time["userMessage"]["source"], "text");

        let who = process_message(&ctx, "who are you?", "voice").await.unwrap();
        assert!(who["message"]["content"].as_str().unwrap_or("").starts_with("I'm J.A.R.V.I.S."));
        assert_eq!(who["userMessage"]["source"], "voice");
        assert_eq!(who["userMessage"]["content"], "who are you?");
        assert_eq!(who["message"]["provider"], "offline");

        let can = process_message(&ctx, "what can you do", "text").await.unwrap();
        assert!(can["message"]["content"]
            .as_str()
            .unwrap_or("")
            .contains("I can open or close apps and games"));

        let hello = process_message(&ctx, "hello", "text").await.unwrap();
        assert!(hello["message"]["content"].as_str().unwrap_or("").ends_with("How may I help?"));

        let remember = process_message(&ctx, "remember my favorite editor is VS Code", "text").await.unwrap();
        assert_eq!(remember["message"]["content"], "Noted, sir. I'll remember that.");
        let memories = ctx.db.list_memories(10).unwrap();
        assert_eq!(memories.len(), 1);
        assert_eq!(memories[0].value, "my favorite editor is VS Code");
        assert_eq!(remember["steps"][0]["tool"], "remember");

        let recall = process_message(&ctx, "what do you remember", "text").await.unwrap();
        assert!(recall["message"]["content"]
            .as_str()
            .unwrap_or("")
            .contains("VS Code"));

        let unknown = process_message(&ctx, "please make me a sandwich", "text").await.unwrap();
        assert!(unknown["message"]["content"]
            .as_str()
            .unwrap_or("")
            .starts_with("I didn't catch an offline command"));
    }

    #[tokio::test]
    async fn confirmation_without_pending_is_explained() {
        let ctx = test_ctx("confirm");
        let yes = process_message(&ctx, "yes", "text").await.unwrap();
        assert_eq!(yes["provider"], "confirmation");
        assert_eq!(yes["message"]["content"], "There's nothing waiting for confirmation, sir.");
        assert_eq!(yes["pendingAction"], Value::Null);
        assert_eq!(yes["pendingActions"], json!([]));
        assert_eq!(yes["steps"], json!([]));

        let no = process_message(&ctx, "cancel", "text").await.unwrap();
        assert_eq!(no["provider"], "confirmation");
        assert_eq!(no["message"]["content"], "There's nothing to cancel, sir.");
    }

    #[tokio::test]
    async fn confirmation_applies_to_pending_draft() {
        let ctx = test_ctx("pending");
        // Disable auto-send (default) and create a draft through the offline email flow.
        update_settings(&ctx.db, &ctx.events, &json!({"autoSendEmails": false}));
        let draft = process_message(
            &ctx,
            "draft an email to alice@example.com about lunch Are you free at noon?",
            "text",
        )
        .await
        .unwrap();
        assert_eq!(draft["provider"], "offline");
        assert!(draft["pendingAction"]["id"].as_str().unwrap_or("").starts_with("act-"));
        assert!(draft["message"]["content"].as_str().unwrap_or("").contains("ready to send"));

        // Cancelling resolves the pending action.
        let cancel = process_message(&ctx, "cancel", "text").await.unwrap();
        assert_eq!(cancel["provider"], "confirmation");
        assert_eq!(cancel["message"]["content"], "Cancelled, sir.");
        assert_eq!(cancel["pendingAction"], Value::Null);
        assert_eq!(cancel["pendingActions"], json!([]));
    }

    #[tokio::test]
    async fn multi_step_chain_runs_both_steps() {
        let ctx = test_ctx("chain");
        let result = process_message(&ctx, "what time is it and lock the screen", "text").await.unwrap();
        let content = result["message"]["content"].as_str().unwrap_or("");
        assert!(content.contains("It's "), "{content}");
        // In the headless sandbox locking the screen fails with a spoken error,
        // but the second step must still have run.
        assert!(content.contains("screen") || content.contains("Locking"), "{content}");
    }

    #[tokio::test]
    async fn unconfigured_llm_falls_back_with_warning() {
        let ctx = test_ctx("llm-warning");
        update_settings(
            &ctx.db,
            &ctx.events,
            &json!({"llmProvider": "openai", "llmBaseUrl": "", "llmModel": "", "llmApiKey": ""}),
        );
        let result = process_message(&ctx, "what time is it", "text").await.unwrap();
        assert_eq!(result["provider"], "offline");
        assert_eq!(
            result["warning"],
            "The selected language model is not fully configured. Using the built-in router."
        );
        assert!(result["message"]["content"].as_str().unwrap_or("").starts_with("It's "));
    }

    #[tokio::test]
    async fn unreachable_llm_uses_offline_fallback() {
        let ctx = test_ctx("llm-down");
        update_settings(
            &ctx.db,
            &ctx.events,
            &json!({
                "llmProvider": "ollama",
                "llmBaseUrl": "http://127.0.0.1:9/v1",
                "llmModel": "test-model"
            }),
        );
        // An open-ended request still reaches the model, fails, and falls back.
        let result = process_message(&ctx, "please make me a sandwich", "text").await.unwrap();
        assert_eq!(result["provider"], "offline-fallback");
        assert_eq!(
            result["warning"],
            "Could not reach the language model at the local Ollama server."
        );
        assert!(result["message"]["content"]
            .as_str()
            .unwrap_or("")
            .starts_with("I didn't catch an offline command"));
        let activities = ctx.db.list_activities(10).unwrap();
        assert!(activities.iter().any(|a| a.title == "Model fallback"
            && a.detail.contains("Using the built-in router.")));
    }

    #[tokio::test]
    async fn everyday_command_skips_the_model() {
        let ctx = test_ctx("llm-fast");
        update_settings(
            &ctx.db,
            &ctx.events,
            &json!({
                "llmProvider": "ollama",
                "llmBaseUrl": "http://127.0.0.1:9/v1",
                "llmModel": "test-model"
            }),
        );
        let result = process_message(&ctx, "what time is it", "text").await.unwrap();
        assert_eq!(result["provider"], "offline");
        assert!(result["warning"].is_null());
        assert!(result["message"]["content"].as_str().unwrap_or("").starts_with("It's "));
        let activities = ctx.db.list_activities(10).unwrap();
        assert!(!activities.iter().any(|a| a.title == "Model fallback"));
    }

    #[test]
    fn maps_music_commands() {
        assert_eq!(media_action_for_text("what's playing"), Some("status"));
        assert_eq!(media_action_for_text("What is playing?"), Some("status"));
        assert_eq!(media_action_for_text("skip"), Some("next"));
        assert_eq!(media_action_for_text("skip this song please"), Some("next"));
        assert_eq!(media_action_for_text("next track"), Some("next"));
        assert_eq!(media_action_for_text("previous song"), Some("previous"));
        assert_eq!(media_action_for_text("go back a track"), Some("previous"));
        assert_eq!(media_action_for_text("pause the music"), Some("pause"));
        assert_eq!(media_action_for_text("pause"), Some("pause"));
        assert_eq!(media_action_for_text("resume"), Some("play"));
        assert_eq!(media_action_for_text("play"), Some("play"));
        assert_eq!(media_action_for_text("stop the music"), Some("stop"));
        assert_eq!(media_action_for_text("stop"), Some("stop"));
        assert_eq!(media_action_for_text("jarvis, pause the music"), Some("pause"));
        assert_eq!(media_action_for_text("open spotify"), None);
        assert_eq!(media_action_for_text("play chess"), None);
        assert_eq!(media_action_for_text("what time is it"), None);
    }
}
