use std::env;

use serde_json::{json, Map, Value};

use crate::db::Db;
use crate::events::Events;
use crate::util::{json_bool, json_clamp_int, json_str, now_iso, truncate_chars};

const STORE_KEY: &str = "app_settings";

#[derive(Clone, Debug)]
pub struct EmailConfig {
    pub name: String,
    pub address: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_secure: bool,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_secure: bool,
    pub username: String,
    pub password: String,
}

/// Full settings including secrets. Never hand this to the browser.
#[derive(Clone, Debug)]
pub struct FullSettings {
    pub tts_enabled: bool,
    pub fish_voice_id: String,
    pub fish_model: String,
    pub fish_api_key: String,
    pub wake_word: String,
    pub wake_enabled: bool,
    pub ptt_hotkey: String,
    pub assistant_title: String,
    pub llm_provider: String,
    pub llm_base_url: String,
    pub llm_model: String,
    pub llm_api_key: String,
    pub confirm_destructive: bool,
    pub auto_send_emails: bool,
    pub email: EmailConfig,
    pub custom_apps: Vec<Value>,
    pub search_roots: Vec<String>,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub mic_device_id: String,
}

#[derive(Clone, Debug)]
pub struct LlmConfig {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub configured: bool,
}

fn env_str(name: &str, fallback: &str, max: usize) -> String {
    match env::var(name) {
        Ok(value) => truncate_chars(value.trim(), max),
        Err(_) => fallback.to_string(),
    }
}

fn env_email_defaults() -> EmailConfig {
    EmailConfig {
        name: env_str("EMAIL_NAME", "", 80),
        address: env_str("EMAIL_ADDRESS", "", 160),
        imap_host: env_str("EMAIL_IMAP_HOST", "", 160),
        imap_port: env::var("EMAIL_IMAP_PORT")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .map(|n| n.clamp(1, 65535) as u16)
            .unwrap_or(993),
        imap_secure: env::var("EMAIL_IMAP_SECURE").map(|v| v != "false").unwrap_or(true),
        smtp_host: env_str("EMAIL_SMTP_HOST", "", 160),
        smtp_port: env::var("EMAIL_SMTP_PORT")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .map(|n| n.clamp(1, 65535) as u16)
            .unwrap_or(465),
        smtp_secure: env::var("EMAIL_SMTP_SECURE").map(|v| v != "false").unwrap_or(true),
        username: env_str("EMAIL_USERNAME", "", 160),
        password: env_str("EMAIL_PASSWORD", "", 400),
    }
}

fn defaults() -> FullSettings {
    let email = env_email_defaults();
    FullSettings {
        tts_enabled: env::var("TTS_ENABLED").map(|v| v != "false").unwrap_or(true),
        fish_voice_id: env_str("FISH_VOICE_ID", "41f0953d7a6b4c078445c7e65d620eeb", 120),
        fish_model: env_str("FISH_MODEL", "s3-pro-free", 60),
        fish_api_key: String::new(),
        wake_word: "Jarvis".to_string(),
        wake_enabled: false,
        ptt_hotkey: "Ctrl+Shift+Space".to_string(),
        assistant_title: "sir".to_string(),
        llm_provider: env_str("LLM_PROVIDER", "offline", 20),
        llm_base_url: env_str("LLM_BASE_URL", "", 300),
        llm_model: env_str("LLM_MODEL", "", 120),
        llm_api_key: String::new(),
        confirm_destructive: true,
        auto_send_emails: false,
        email,
        custom_apps: Vec::new(),
        search_roots: Vec::new(),
        google_client_id: env_str("GOOGLE_CLIENT_ID", "", 400),
        google_client_secret: env_str("GOOGLE_CLIENT_SECRET", "", 400),
        mic_device_id: String::new(),
    }
}

fn stored(db: &Db) -> Value {
    match db.get_stored_json(STORE_KEY) {
        Value::Object(map) => Value::Object(map),
        _ => json!({}),
    }
}

fn str_or(value: Option<&Value>, fallback: &str, max: usize) -> String {
    json_str(value, fallback, max)
}

/// Full settings, including secrets.
pub fn get_full_settings(db: &Db) -> FullSettings {
    let base = defaults();
    let s = stored(db);
    let env_email = env_email_defaults();
    let s_email = s.get("email").and_then(|v| v.as_object()).cloned().unwrap_or_default();

    let email_field = |key: &str, base_value: &str, max: usize| -> String {
        match s_email.get(key).and_then(|v| v.as_str()) {
            Some(text) => truncate_chars(text.trim(), max),
            None => base_value.to_string(),
        }
    };
    let email = EmailConfig {
        name: email_field("name", &base.email.name, 180),
        address: email_field("address", &base.email.address, 180),
        imap_host: email_field("imapHost", &base.email.imap_host, 180),
        imap_port: json_clamp_int(s_email.get("imapPort"), base.email.imap_port as i64, 1, 65535) as u16,
        imap_secure: json_bool(s_email.get("imapSecure"), base.email.imap_secure),
        smtp_host: email_field("smtpHost", &base.email.smtp_host, 180),
        smtp_port: json_clamp_int(s_email.get("smtpPort"), base.email.smtp_port as i64, 1, 65535) as u16,
        smtp_secure: json_bool(s_email.get("smtpSecure"), base.email.smtp_secure),
        username: email_field("username", &base.email.username, 180),
        password: match s_email.get("password").and_then(|v| v.as_str()) {
            Some(text) if !text.trim().is_empty() => truncate_chars(text.trim(), 400),
            _ => env_email.password,
        },
    };

    let stored_key = |key: &str| -> String {
        s.get(key)
            .and_then(|v| v.as_str())
            .map(|t| truncate_chars(t.trim(), 400))
            .unwrap_or_default()
    };
    let fish_api_key = {
        let from_store = stored_key("fishApiKey");
        if !from_store.is_empty() {
            from_store
        } else {
            env_str("FISH_API_KEY", "", 400)
        }
    };
    let llm_api_key = {
        let from_store = stored_key("llmApiKey");
        if !from_store.is_empty() {
            from_store
        } else {
            env_str("LLM_API_KEY", "", 400)
        }
    };

    let custom_apps = s
        .get("customApps")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let search_roots = s
        .get("searchRoots")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|t| truncate_chars(t.trim(), 400)))
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default();

    FullSettings {
        tts_enabled: json_bool(s.get("ttsEnabled"), base.tts_enabled),
        fish_voice_id: str_or(s.get("fishVoiceId"), &base.fish_voice_id, 120),
        fish_model: {
            let value = str_or(s.get("fishModel"), &base.fish_model, 60);
            if value.is_empty() { base.fish_model.clone() } else { value }
        },
        fish_api_key,
        wake_word: {
            let value = str_or(s.get("wakeWord"), &base.wake_word, 40);
            if value.is_empty() { "Jarvis".to_string() } else { value }
        },
        wake_enabled: json_bool(s.get("wakeEnabled"), base.wake_enabled),
        ptt_hotkey: {
            let value = str_or(s.get("pttHotkey"), &base.ptt_hotkey, 60);
            if value.is_empty() { "Ctrl+Shift+Space".to_string() } else { value }
        },
        assistant_title: {
            let value = str_or(s.get("assistantTitle"), &base.assistant_title, 30);
            if value.is_empty() { "sir".to_string() } else { value }
        },
        llm_provider: str_or(s.get("llmProvider"), &base.llm_provider, 20),
        llm_base_url: str_or(s.get("llmBaseUrl"), &base.llm_base_url, 300),
        llm_model: str_or(s.get("llmModel"), &base.llm_model, 120),
        llm_api_key,
        confirm_destructive: json_bool(s.get("confirmDestructive"), base.confirm_destructive),
        auto_send_emails: json_bool(s.get("autoSendEmails"), base.auto_send_emails),
        email,
        custom_apps,
        search_roots,
        google_client_id: {
            let from_store = stored_key("googleClientId");
            if !from_store.is_empty() {
                from_store
            } else {
                base.google_client_id.clone()
            }
        },
        google_client_secret: {
            let from_store = stored_key("googleClientSecret");
            if !from_store.is_empty() {
                from_store
            } else {
                base.google_client_secret.clone()
            }
        },
        mic_device_id: str_or(s.get("micDeviceId"), "", 200),
    }
}

pub fn get_email_config(db: &Db) -> EmailConfig {
    get_full_settings(db).email
}

pub fn is_email_configured(email: &EmailConfig) -> bool {
    !email.address.is_empty()
        && !email.username.is_empty()
        && !email.password.is_empty()
        && !email.imap_host.is_empty()
        && !email.smtp_host.is_empty()
}

fn key_source(stored_value: Option<&Value>, env_name: &str) -> Option<&'static str> {
    if let Some(text) = stored_value.and_then(|v| v.as_str()) {
        if !text.trim().is_empty() {
            return Some("settings");
        }
    }
    match env::var(env_name) {
        Ok(value) if !value.trim().is_empty() => Some("env"),
        _ => None,
    }
}

/// Safe settings for the frontend. Secrets are replaced by `*Set` flags.
pub fn get_redacted_settings(db: &Db) -> Value {
    let s = get_full_settings(db);
    let st = stored(db);
    let email_stored = st.get("email").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let env_email = env_email_defaults();

    let email_password_source = if email_stored
        .get("password")
        .and_then(|v| v.as_str())
        .map(|t| !t.trim().is_empty())
        .unwrap_or(false)
    {
        Some("settings")
    } else if !env_email.password.is_empty() {
        Some("env")
    } else {
        None
    };

    let fish_source = key_source(st.get("fishApiKey"), "FISH_API_KEY");
    let llm_source = key_source(st.get("llmApiKey"), "LLM_API_KEY");
    let google_secret_source = key_source(st.get("googleClientSecret"), "GOOGLE_CLIENT_SECRET");
    let gmail = crate::gmail::status_db(db);
    let gmail_connected = gmail["connected"].as_bool().unwrap_or(false);

    json!({
        "ttsEnabled": s.tts_enabled,
        "fishVoiceId": s.fish_voice_id,
        "fishModel": s.fish_model,
        "fishApiKeySet": !s.fish_api_key.is_empty(),
        "fishApiKeySource": fish_source,
        "wakeWord": s.wake_word,
        "wakeEnabled": s.wake_enabled,
        "pttHotkey": s.ptt_hotkey,
        "assistantTitle": s.assistant_title,
        "llmProvider": s.llm_provider,
        "llmBaseUrl": s.llm_base_url,
        "llmModel": s.llm_model,
        "llmApiKeySet": !s.llm_api_key.is_empty(),
        "llmApiKeySource": llm_source,
        "confirmDestructive": s.confirm_destructive,
        "autoSendEmails": s.auto_send_emails,
        "email": {
            "name": s.email.name,
            "address": s.email.address,
            "imapHost": s.email.imap_host,
            "imapPort": s.email.imap_port,
            "imapSecure": s.email.imap_secure,
            "smtpHost": s.email.smtp_host,
            "smtpPort": s.email.smtp_port,
            "smtpSecure": s.email.smtp_secure,
            "username": s.email.username,
            "passwordSet": !s.email.password.is_empty(),
            "passwordSource": email_password_source,
        },
        "emailConfigured": is_email_configured(&s.email) || gmail_connected,
        "customApps": s.custom_apps,
        "searchRoots": s.search_roots,
        "googleClientId": s.google_client_id,
        "googleClientSecretSet": !s.google_client_secret.is_empty(),
        "googleClientSecretSource": google_secret_source,
        "micDeviceId": s.mic_device_id,
        "gmail": gmail,
    })
}

fn normalize_custom_apps(input: Option<&Value>) -> Vec<Value> {
    let Some(items) = input.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let id = {
            let given = str_or(item.get("id"), "", 60);
            if given.is_empty() {
                format!(
                    "app-{}-{}",
                    chrono::Utc::now().timestamp_millis(),
                    &uuid::Uuid::new_v4().simple().to_string()[..4]
                )
            } else {
                given
            }
        };
        let name = str_or(item.get("name"), "", 80);
        let path = str_or(item.get("path"), "", 600);
        let args = str_or(item.get("args"), "", 400);
        let kind = if item.get("kind").and_then(|v| v.as_str()) == Some("game") { "game" } else { "app" };
        if name.is_empty() || path.is_empty() {
            continue;
        }
        out.push(json!({ "id": id, "name": name, "path": path, "args": args, "kind": kind }));
        if out.len() >= 80 {
            break;
        }
    }
    out
}

/// Apply a partial settings object, persist it and broadcast `settings_changed`.
/// Returns the redacted settings.
pub fn update_settings(db: &Db, events: &Events, partial: &Value) -> Value {
    let mut next: Map<String, Value> = match stored(db) {
        Value::Object(map) => map,
        _ => Map::new(),
    };

    if let Some(text) = partial.get("fishApiKey").and_then(|v| v.as_str()) {
        if !text.trim().is_empty() {
            next.insert("fishApiKey".into(), json!(text.trim()));
        }
    }
    if partial.get("clearFishApiKey").and_then(|v| v.as_bool()) == Some(true) {
        next.remove("fishApiKey");
    }
    if partial.get("fishVoiceId").is_some_and(|v| v.is_string()) {
        next.insert("fishVoiceId".into(), json!(str_or(partial.get("fishVoiceId"), "", 120)));
    }
    if partial.get("fishModel").is_some_and(|v| v.is_string()) {
        let value = str_or(partial.get("fishModel"), "s3-pro-free", 60);
        next.insert("fishModel".into(), json!(if value.is_empty() { "s3-pro-free".to_string() } else { value }));
    }
    if let Some(value) = partial.get("ttsEnabled").and_then(|v| v.as_bool()) {
        next.insert("ttsEnabled".into(), json!(value));
    }

    if partial.get("wakeWord").is_some_and(|v| v.is_string()) {
        let value = str_or(partial.get("wakeWord"), "Jarvis", 40);
        next.insert("wakeWord".into(), json!(if value.is_empty() { "Jarvis".to_string() } else { value }));
    }
    if let Some(value) = partial.get("wakeEnabled").and_then(|v| v.as_bool()) {
        next.insert("wakeEnabled".into(), json!(value));
    }
    if partial.get("pttHotkey").is_some_and(|v| v.is_string()) {
        let value = str_or(partial.get("pttHotkey"), "Ctrl+Shift+Space", 60);
        next.insert("pttHotkey".into(), json!(if value.is_empty() { "Ctrl+Shift+Space".to_string() } else { value }));
    }
    if partial.get("assistantTitle").is_some_and(|v| v.is_string()) {
        let value = str_or(partial.get("assistantTitle"), "sir", 30);
        next.insert("assistantTitle".into(), json!(if value.is_empty() { "sir".to_string() } else { value }));
    }

    if let Some(provider) = partial.get("llmProvider").and_then(|v| v.as_str()) {
        if ["offline", "ollama", "openai"].contains(&provider) {
            next.insert("llmProvider".into(), json!(provider));
        }
    }
    if partial.get("llmBaseUrl").is_some_and(|v| v.is_string()) {
        next.insert("llmBaseUrl".into(), json!(str_or(partial.get("llmBaseUrl"), "", 300)));
    }
    if partial.get("llmModel").is_some_and(|v| v.is_string()) {
        next.insert("llmModel".into(), json!(str_or(partial.get("llmModel"), "", 120)));
    }
    if let Some(text) = partial.get("llmApiKey").and_then(|v| v.as_str()) {
        if !text.trim().is_empty() {
            next.insert("llmApiKey".into(), json!(text.trim()));
        }
    }
    if partial.get("clearLlmApiKey").and_then(|v| v.as_bool()) == Some(true) {
        next.remove("llmApiKey");
    }

    if partial.get("googleClientId").is_some_and(|v| v.is_string()) {
        next.insert("googleClientId".into(), json!(str_or(partial.get("googleClientId"), "", 400)));
    }
    if let Some(text) = partial.get("googleClientSecret").and_then(|v| v.as_str()) {
        if !text.trim().is_empty() {
            next.insert("googleClientSecret".into(), json!(truncate_chars(text.trim(), 400)));
        }
    }
    if partial.get("clearGoogleClientSecret").and_then(|v| v.as_bool()) == Some(true) {
        next.remove("googleClientSecret");
    }
    if partial.get("micDeviceId").is_some_and(|v| v.is_string()) {
        next.insert("micDeviceId".into(), json!(str_or(partial.get("micDeviceId"), "", 200)));
    }

    if let Some(value) = partial.get("confirmDestructive").and_then(|v| v.as_bool()) {
        next.insert("confirmDestructive".into(), json!(value));
    }
    if let Some(value) = partial.get("autoSendEmails").and_then(|v| v.as_bool()) {
        next.insert("autoSendEmails".into(), json!(value));
    }

    if let Some(incoming) = partial.get("email").and_then(|v| v.as_object()) {
        let mut email: Map<String, Value> = next
            .get("email")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        for field in ["name", "address", "imapHost", "smtpHost", "username"] {
            if incoming.get(field).is_some_and(|v| v.is_string()) {
                email.insert(field.into(), json!(str_or(incoming.get(field), "", 180)));
            }
        }
        if let Some(port) = incoming.get("imapPort") {
            email.insert("imapPort".into(), json!(json_clamp_int(Some(port), 993, 1, 65535)));
        }
        if let Some(port) = incoming.get("smtpPort") {
            email.insert("smtpPort".into(), json!(json_clamp_int(Some(port), 465, 1, 65535)));
        }
        if let Some(value) = incoming.get("imapSecure").and_then(|v| v.as_bool()) {
            email.insert("imapSecure".into(), json!(value));
        }
        if let Some(value) = incoming.get("smtpSecure").and_then(|v| v.as_bool()) {
            email.insert("smtpSecure".into(), json!(value));
        }
        if let Some(text) = incoming.get("password").and_then(|v| v.as_str()) {
            if !text.trim().is_empty() {
                email.insert("password".into(), json!(text.trim()));
            }
        }
        if incoming.get("clearPassword").and_then(|v| v.as_bool()) == Some(true) {
            email.remove("password");
        }
        next.insert("email".into(), Value::Object(email));
    }

    if let Some(custom) = partial.get("customApps") {
        let normalized = normalize_custom_apps(Some(custom));
        let _ = db.replace_custom_apps(&normalized);
        next.insert("customApps".into(), Value::Array(normalized));
    }
    if let Some(roots) = partial.get("searchRoots") {
        let list: Vec<String> = roots
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .map(|t| truncate_chars(t.trim(), 400))
                    .filter(|t| !t.is_empty())
                    .take(20)
                    .collect()
            })
            .unwrap_or_default();
        next.insert("searchRoots".into(), json!(list));
    }

    let _ = db.set_stored_json(STORE_KEY, &Value::Object(next));
    let redacted = get_redacted_settings(db);
    events.broadcast(json!({ "type": "settings_changed", "at": now_iso() }));
    redacted
}

pub fn resolve_llm_config(settings: &FullSettings) -> LlmConfig {
    let provider = if settings.llm_provider.is_empty() {
        "offline".to_string()
    } else {
        settings.llm_provider.clone()
    };
    if provider == "offline" {
        return LlmConfig {
            provider,
            base_url: String::new(),
            model: String::new(),
            api_key: String::new(),
            configured: true,
        };
    }
    if provider == "ollama" {
        let base_url = if settings.llm_base_url.is_empty() {
            "http://127.0.0.1:11434/v1".to_string()
        } else {
            settings.llm_base_url.clone()
        };
        let model = if settings.llm_model.is_empty() {
            "llama3.1".to_string()
        } else {
            settings.llm_model.clone()
        };
        return LlmConfig {
            provider,
            base_url,
            model,
            api_key: settings.llm_api_key.clone(),
            configured: true,
        };
    }
    let configured = !settings.llm_base_url.is_empty() && !settings.llm_model.is_empty() && !settings.llm_api_key.is_empty();
    LlmConfig {
        provider: "openai".to_string(),
        base_url: settings.llm_base_url.clone(),
        model: settings.llm_model.clone(),
        api_key: settings.llm_api_key.clone(),
        configured,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        let path = std::env::temp_dir().join(format!("jarvis-settings-test-{}.sqlite", uuid::Uuid::new_v4()));
        Db::open(&path).expect("open temp db")
    }

    #[test]
    fn defaults_match_node_backend() {
        let db = temp_db();
        let redacted = get_redacted_settings(&db);
        assert_eq!(redacted["wakeWord"], "Jarvis");
        assert_eq!(redacted["pttHotkey"], "Ctrl+Shift+Space");
        assert_eq!(redacted["llmProvider"], "offline");
        assert_eq!(redacted["email"]["imapPort"], 993);
        assert_eq!(redacted["email"]["smtpPort"], 465);
        assert_eq!(redacted["emailConfigured"], false);
        assert!(redacted.get("fishApiKey").is_none());
    }

    #[test]
    fn update_settings_persists_and_redacts() {
        let db = temp_db();
        let events = Events::new();
        let updated = update_settings(
            &db,
            &events,
            &json!({
                "wakeEnabled": true,
                "pttHotkey": "Alt+F9",
                "fishApiKey": "secret-key",
                "assistantTitle": "boss",
                "email": { "address": "me@example.com", "password": "pw" },
                "customApps": [{"name": "Game", "path": "steam://rungameid/1", "args": "x", "kind": "game"}],
                "searchRoots": ["/tmp", "  "]
            }),
        );
        assert_eq!(updated["wakeEnabled"], true);
        assert_eq!(updated["pttHotkey"], "Alt+F9");
        assert_eq!(updated["fishApiKeySet"], true);
        assert_eq!(updated["fishApiKeySource"], "settings");
        assert!(updated.get("fishApiKey").is_none());
        assert_eq!(updated["email"]["address"], "me@example.com");
        assert_eq!(updated["email"]["passwordSet"], true);
        assert_eq!(updated["customApps"][0]["kind"], "game");
        assert_eq!(updated["searchRoots"], json!(["/tmp"]));
        assert_eq!(updated["gmail"]["connected"], false);

        // Google OAuth client fields and the mic picker roundtrip, secret redacted.
        let google = update_settings(
            &db,
            &events,
            &json!({
                "googleClientId": "123.apps.googleusercontent.com",
                "googleClientSecret": "GOCSPX-secret",
                "micDeviceId": "mic-123"
            }),
        );
        assert_eq!(google["googleClientId"], "123.apps.googleusercontent.com");
        assert_eq!(google["googleClientSecretSet"], true);
        assert_eq!(google["micDeviceId"], "mic-123");
        assert!(google.get("googleClientSecret").is_none());
        assert!(!google.to_string().contains("GOCSPX-secret"), "secret leaked into redacted settings");
        let cleared = update_settings(&db, &events, &json!({"clearGoogleClientSecret": true}));
        assert_eq!(cleared["googleClientSecretSet"], false);

        // Clearing a secret via clearFlag.
        let cleared = update_settings(&db, &events, &json!({"clearFishApiKey": true}));
        assert_eq!(cleared["fishApiKeySource"], if std::env::var("FISH_API_KEY").map(|v| !v.trim().is_empty()).unwrap_or(false) { json!("env") } else { Value::Null });

        // Partial email update keeps the stored password.
        let email_update = update_settings(&db, &events, &json!({"email": {"username": "u2"}}));
        assert_eq!(email_update["email"]["passwordSet"], true);
        assert_eq!(email_update["email"]["username"], "u2");
    }

    #[test]
    fn llm_config_matches_js() {
        let mut settings = defaults();
        assert!(resolve_llm_config(&settings).configured);
        settings.llm_provider = "ollama".into();
        let config = resolve_llm_config(&settings);
        assert_eq!(config.base_url, "http://127.0.0.1:11434/v1");
        assert_eq!(config.model, "llama3.1");
        settings.llm_provider = "openai".into();
        assert!(!resolve_llm_config(&settings).configured);
        settings.llm_base_url = "https://api.example.com/v1".into();
        settings.llm_model = "gpt".into();
        settings.llm_api_key = "k".into();
        assert!(resolve_llm_config(&settings).configured);
    }
}
