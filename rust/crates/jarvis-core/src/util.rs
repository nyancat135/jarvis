use chrono::{SecondsFormat, Utc};
use regex::Regex;
use uuid::Uuid;

/// ISO-8601 timestamp with milliseconds and `Z`, same shape as JavaScript `toISOString()`.
pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Random UUID v4 string.
pub fn uuid_v4() -> String {
    Uuid::new_v4().to_string()
}

/// Truncate to `max` characters (never splits a UTF-8 code point).
pub fn truncate_chars(input: &str, max: usize) -> String {
    input.chars().take(max).collect()
}

/// Remove ANSI escape sequences.
pub fn strip_ansi(input: &str) -> String {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").unwrap());
    re.replace_all(input, "").into_owned()
}

/// Collapse whitespace to single spaces and cut to `max` characters with an ellipsis.
pub fn one_line(input: &str, max: usize) -> String {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\s+").unwrap());
    let clean = re.replace_all(input, " ").trim().to_string();
    if clean.chars().count() <= max {
        return clean;
    }
    let cut: String = clean.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Small helper to read a string field from a JSON object, matching JS `str(value, fallback, max)`.
pub fn json_str(value: Option<&serde_json::Value>, fallback: &str, max: usize) -> String {
    match value.and_then(|v| v.as_str()) {
        Some(s) => truncate_chars(s.trim(), max),
        None => fallback.to_string(),
    }
}

/// JS `bool(value, fallback)` helper.
pub fn json_bool(value: Option<&serde_json::Value>, fallback: bool) -> bool {
    match value.and_then(|v| v.as_bool()) {
        Some(b) => b,
        None => fallback,
    }
}

/// JS `clampInt(value, fallback, min, max)` helper.
pub fn json_clamp_int(value: Option<&serde_json::Value>, fallback: i64, min: i64, max: i64) -> i64 {
    let Some(value) = value else { return fallback };
    let number = match value {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    match number {
        Some(n) if n.is_finite() => n.round().clamp(min as f64, max as f64) as i64,
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_look_like_javascript_iso() {
        let stamp = now_iso();
        assert!(stamp.ends_with('Z'));
        assert_eq!(stamp.len(), 24);
    }

    #[test]
    fn one_line_collapses_and_truncates() {
        assert_eq!(one_line("  hello \n  world  ", 320), "hello world");
        assert_eq!(one_line("abcdefghij", 5), "abcd…");
    }

    #[test]
    fn json_helpers_match_js() {
        let value = serde_json::json!({"a": "  text  ", "b": true, "c": "993"});
        assert_eq!(json_str(value.get("a"), "x", 10), "text");
        assert_eq!(json_str(value.get("missing"), "fallback", 10), "fallback");
        assert!(json_bool(value.get("b"), false));
        assert!(!json_bool(value.get("missing"), false));
        assert_eq!(json_clamp_int(value.get("c"), 1, 1, 65535), 993);
        assert_eq!(json_clamp_int(value.get("missing"), 993, 1, 65535), 993);
    }
}
