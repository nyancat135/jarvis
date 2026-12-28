//! Setup check: tests the microphone, local Whisper model, microphone
//! permission, WebView2 runtime, Fish Audio key and Gmail connection.
//! Each check names what is broken and lists one-click fixes.
//!
//! `build_checks` is pure so the rules can be tested without a microphone,
//! a browser, Windows or a Google account. The HTTP layer gathers the live
//! status snapshots and the frontend adds the result of its microphone probe.

use std::path::Path;

use serde_json::{json, Value};

use crate::util::now_iso;

pub const WEBVIEW2_DOWNLOAD_URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn flag(value: &Value, key: &str, fallback: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn fix(id: &str, label: &str, kind: &str) -> Value {
    json!({ "id": id, "label": label, "kind": kind })
}

fn check(
    id: &str,
    label: &str,
    status: &str,
    summary: impl Into<String>,
    detail: impl Into<String>,
    fixes: Vec<Value>,
) -> Value {
    json!({
        "id": id,
        "label": label,
        "status": status,
        "summary": summary.into(),
        "detail": detail.into(),
        "fixes": fixes,
    })
}

fn format_mb(bytes: u64) -> String {
    if bytes == 0 {
        "0 MB".to_string()
    } else {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    }
}

fn device_detail(devices: &[Value], selected: &str) -> String {
    let extra = devices.iter().filter(|device| text(device, "id") != "default").count();
    let mut parts = Vec::new();
    if !selected.is_empty() && selected != "default" {
        let label = devices
            .iter()
            .find(|device| text(device, "id") == selected)
            .map(|device| text(device, "label"))
            .filter(|label| !label.is_empty());
        match label {
            Some(label) => parts.push(format!("Selected microphone: {label}.")),
            None => parts.push("The saved microphone is not listed right now; the system default is used.".to_string()),
        }
    } else {
        parts.push("Using the system default microphone.".to_string());
    }
    if extra > 0 {
        parts.push(format!("{extra} microphone(s) available."));
    }
    parts.join(" ")
}

fn microphone_check(voice: &Value, probe: Option<&Value>) -> Value {
    let worker_connected = flag(voice, "workerConnected", false);
    let mic_error = text(voice, "micError").to_string();
    let devices = voice
        .get("micDevices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let selected = text(voice, "micDeviceId").to_string();
    let outcome = probe.map(|value| text(value, "outcome")).unwrap_or("");
    let probe_message = probe.map(|value| text(value, "message")).unwrap_or("");
    let level = probe
        .and_then(|value| value.get("level"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 100.0) as i64;

    let reconnect = || fix("reconnect_mic", "Reconnect microphone", "app");
    let test_again = || fix("test_mic", "Test microphone again", "app");
    let open_settings = || fix("open_mic_settings", "Open microphone privacy settings", "server");
    let choose_mic = || fix("open_voice_tab", "Choose a microphone", "app");

    match outcome {
        "denied" => {
            return check(
                "microphone",
                "Microphone",
                "fail",
                "Microphone access is blocked.",
                "J.A.R.V.I.S. cannot open the microphone. Allow microphone access for J.A.R.V.I.S. in Windows Settings, Privacy and security, Microphone, then run the check again.",
                vec![open_settings(), test_again()],
            );
        }
        "not_found" => {
            return check(
                "microphone",
                "Microphone",
                "fail",
                "No microphone was found.",
                "Connect a microphone or headset, check that it is turned on, then run the check again.",
                vec![test_again()],
            );
        }
        "busy" => {
            return check(
                "microphone",
                "Microphone",
                "fail",
                "The microphone is busy.",
                "Another app is using the microphone. Close that app, then run the check again.",
                vec![test_again()],
            );
        }
        "unsupported" => {
            return check(
                "microphone",
                "Microphone",
                "fail",
                "This window cannot test the microphone.",
                if probe_message.is_empty() {
                    "Open J.A.R.V.I.S. in its desktop app, or in Chrome or Edge."
                } else {
                    probe_message
                },
                vec![test_again()],
            );
        }
        "error" => {
            return check(
                "microphone",
                "Microphone",
                "fail",
                "The microphone test failed.",
                if probe_message.is_empty() { "The microphone did not answer." } else { probe_message },
                vec![test_again(), open_settings()],
            );
        }
        _ => {}
    }

    if outcome == "heard" {
        if !worker_connected {
            return check(
                "microphone",
                "Microphone",
                "fail",
                "The microphone works here, but the voice capture window is not connected.",
                format!(
                    "Heard sound (level {level}%). Push-to-talk and the wake word need the capture window. Start the J.A.R.V.I.S. desktop app, then reconnect the microphone."
                ),
                vec![reconnect()],
            );
        }
        if !mic_error.is_empty() {
            return check(
                "microphone",
                "Microphone",
                "warn",
                "The microphone works, but the capture window reported a problem.",
                format!("Heard sound (level {level}%). Last capture error: {mic_error}"),
                vec![reconnect(), test_again()],
            );
        }
        return check(
            "microphone",
            "Microphone",
            "ok",
            "Microphone works.",
            format!("Heard sound (level {level}%). {}", device_detail(&devices, &selected)),
            vec![],
        );
    }

    if outcome == "silent" {
        if !worker_connected {
            return check(
                "microphone",
                "Microphone",
                "fail",
                "The microphone capture window is not connected.",
                "No sound was heard during the test, and the capture window is not connected. Start the J.A.R.V.I.S. desktop app, then reconnect the microphone.",
                vec![reconnect(), test_again()],
            );
        }
        if !mic_error.is_empty() {
            return check(
                "microphone",
                "Microphone",
                "fail",
                "The microphone did not work.",
                mic_error,
                vec![open_settings(), reconnect(), test_again()],
            );
        }
        return check(
            "microphone",
            "Microphone",
            "warn",
            "No sound reached the microphone.",
            format!(
                "The microphone stayed silent during the test (level {level}%). Speak while the check runs, and check that the microphone is not muted. {}",
                device_detail(&devices, &selected)
            ),
            vec![test_again(), choose_mic()],
        );
    }

    // No live probe (API call without the app window): report what the voice
    // capture window knows.
    if !mic_error.is_empty() {
        return check(
            "microphone",
            "Microphone",
            "fail",
            "The microphone capture window reported a problem.",
            mic_error,
            vec![open_settings(), reconnect(), test_again()],
        );
    }
    if !worker_connected {
        return check(
            "microphone",
            "Microphone",
            "fail",
            "The microphone capture window is not connected.",
            "Start the J.A.R.V.I.S. desktop app, or open /voice-capture.html in a browser tab, so voice input can use the microphone.",
            vec![reconnect()],
        );
    }
    if !selected.is_empty() && selected != "default" && !devices.iter().any(|device| text(device, "id") == selected) {
        return check(
            "microphone",
            "Microphone",
            "warn",
            "The selected microphone is not connected.",
            "J.A.R.V.I.S. falls back to the system default microphone. Pick a new device in Settings, Voice & Wake.",
            vec![choose_mic(), test_again()],
        );
    }
    check(
        "microphone",
        "Microphone",
        "ok",
        "The microphone capture window is connected.",
        device_detail(&devices, &selected),
        vec![test_again()],
    )
}

fn permission_check(probe: Option<&Value>) -> Value {
    let open_settings = || fix("open_mic_settings", "Open microphone privacy settings", "server");
    let test_again = || fix("test_mic", "Check permission again", "app");
    let Some(probe) = probe else {
        return check(
            "mic_permission",
            "Microphone permission",
            "unknown",
            "Microphone permission was not tested.",
            "Run the setup check from the J.A.R.V.I.S. app window so it can ask for the microphone.",
            vec![fix("test_mic", "Test microphone permission", "app")],
        );
    };
    let outcome = text(probe, "outcome");
    let permission = text(probe, "permission");
    let message = text(probe, "message");
    if outcome == "denied" || permission == "denied" {
        return check(
            "mic_permission",
            "Microphone permission",
            "fail",
            "Microphone permission is denied.",
            "Allow microphone access for J.A.R.V.I.S. in Windows Settings, Privacy and security, Microphone, then run the check again.",
            vec![open_settings(), test_again()],
        );
    }
    if permission == "granted" || matches!(outcome, "heard" | "silent" | "not_found" | "busy") {
        let detail = if outcome == "not_found" {
            "Permission is allowed, but no microphone is attached. See the Microphone row."
        } else {
            "J.A.R.V.I.S. is allowed to use the microphone."
        };
        return check(
            "mic_permission",
            "Microphone permission",
            "ok",
            "Microphone permission is allowed.",
            detail,
            vec![],
        );
    }
    if outcome == "unsupported" || outcome == "error" {
        return check(
            "mic_permission",
            "Microphone permission",
            "warn",
            "Microphone permission could not be checked.",
            if message.is_empty() { "The app window could not ask for the microphone." } else { message },
            vec![test_again(), open_settings()],
        );
    }
    check(
        "mic_permission",
        "Microphone permission",
        "warn",
        "Microphone permission has not been confirmed yet.",
        "Run the check and allow the microphone prompt to test access.",
        vec![test_again()],
    )
}

fn whisper_check(voice: &Value) -> Value {
    let stt = voice.get("stt").cloned().unwrap_or(Value::Null);
    let status = text(&stt, "status");
    let error = text(&stt, "error");
    let engine = text(&stt, "engine");
    let downloaded = flag(&stt, "downloaded", false);
    let bytes = stt.get("bytes").and_then(Value::as_u64).unwrap_or(0);
    let model = if engine.starts_with("http://") || engine.starts_with("https://") {
        "The configured model".to_string()
    } else if engine.is_empty() {
        "The Whisper model".to_string()
    } else {
        engine.to_string()
    };
    let open_folder = || fix("open_models_folder", "Open models folder", "server");
    match status {
        "ready" => check(
            "whisper",
            "Local Whisper model",
            "ok",
            "The local Whisper model is ready.",
            format!("{model} is loaded. Speech recognition runs on this PC."),
            vec![],
        ),
        "loading" => check(
            "whisper",
            "Local Whisper model",
            "warn",
            "The local Whisper model is loading.",
            "J.A.R.V.I.S. is downloading or loading the speech model. Run the check again in a moment.",
            vec![open_folder()],
        ),
        "error" => check(
            "whisper",
            "Local Whisper model",
            "fail",
            "The local Whisper model is not ready.",
            if error.is_empty() {
                "The speech model could not be loaded.".to_string()
            } else {
                error.to_string()
            },
            vec![fix("download_whisper", "Download voice model again", "server"), open_folder()],
        ),
        "unavailable" => check(
            "whisper",
            "Local Whisper model",
            "fail",
            "Local speech recognition is not available in this build.",
            if error.is_empty() {
                "Build with the stt feature to use local voice input.".to_string()
            } else {
                error.to_string()
            },
            vec![],
        ),
        _ => {
            if downloaded {
                check(
                    "whisper",
                    "Local Whisper model",
                    "ok",
                    "The local Whisper model is downloaded.",
                    format!("{model} is saved on this PC ({}). It loads when voice input starts.", format_mb(bytes)),
                    vec![],
                )
            } else {
                check(
                    "whisper",
                    "Local Whisper model",
                    "fail",
                    "The local Whisper model is not downloaded yet.",
                    "J.A.R.V.I.S. needs the speech model (about 42 MB) for voice input. It downloads once, then works offline.",
                    vec![fix("download_whisper", "Download voice model (42 MB)", "server")],
                )
            }
        }
    }
}

fn webview2_check(platform: &str, desktop: bool, version: Option<&str>) -> Value {
    if platform != "win32" {
        return check(
            "webview2",
            "WebView2 runtime",
            "ok",
            "WebView2 is not needed on this system.",
            "WebView2 is a Windows component. Linux and macOS use their own web view.",
            vec![],
        );
    }
    if let Some(version) = version.filter(|value| !value.trim().is_empty()) {
        return check(
            "webview2",
            "WebView2 runtime",
            "ok",
            "WebView2 Runtime is installed.",
            format!("Version {}.", version.trim()),
            vec![],
        );
    }
    if desktop {
        return check(
            "webview2",
            "WebView2 runtime",
            "ok",
            "J.A.R.V.I.S. is running inside WebView2.",
            "The desktop window is using the WebView2 runtime right now.",
            vec![],
        );
    }
    check(
        "webview2",
        "WebView2 runtime",
        "fail",
        "WebView2 Runtime is missing.",
        "The J.A.R.V.I.S. desktop window on Windows needs WebView2. Install it once from Microsoft, then start jarvis-desktop.exe again.",
        vec![fix("open_webview2_download", "Get WebView2 Runtime", "server")],
    )
}

fn fish_check(tts: &Value) -> Value {
    let configured = flag(tts, "configured", false);
    let enabled = flag(tts, "enabled", true);
    let model = {
        let model = text(tts, "model");
        if model.is_empty() { "s3-pro-free".to_string() } else { model.to_string() }
    };
    if configured && enabled {
        return check(
            "fish_audio",
            "Fish Audio key",
            "ok",
            "Fish Audio key is saved.",
            format!("Replies are spoken with Fish Audio model {model}."),
            vec![fix("test_fish", "Test Fish Audio key", "server")],
        );
    }
    if configured {
        return check(
            "fish_audio",
            "Fish Audio key",
            "warn",
            "Fish Audio key is saved, but voice replies are turned off.",
            "Turn on Fish Audio replies to use the saved key.",
            vec![fix("enable_tts", "Turn on Fish Audio replies", "server"), fix("open_voice_tab", "Open Voice settings", "app")],
        );
    }
    check(
        "fish_audio",
        "Fish Audio key",
        "fail",
        "Fish Audio key is missing.",
        "J.A.R.V.I.S. uses the browser voice until you add a key in Settings, Voice & Wake, or set FISH_API_KEY in .env.",
        vec![fix("open_voice_tab", "Add Fish Audio key", "app")],
    )
}

fn gmail_check(gmail: &Value) -> Value {
    let connected = flag(gmail, "connected", false);
    let needs_reauth = flag(gmail, "needsReauth", false);
    let client_id_set = flag(gmail, "clientIdSet", false);
    let address = text(gmail, "address");
    let email_tab = || fix("open_email_tab", "Open Gmail settings", "app");
    if connected {
        let suffix = if address.is_empty() {
            String::new()
        } else {
            format!(" as {address}")
        };
        return check(
            "gmail",
            "Gmail connection",
            "ok",
            format!("Gmail is connected{suffix}."),
            "J.A.R.V.I.S. can read, search, summarize and send mail after you confirm.",
            vec![],
        );
    }
    if needs_reauth {
        return check(
            "gmail",
            "Gmail connection",
            "fail",
            "Gmail needs sign-in again.",
            "Google no longer accepts the saved sign-in. Connect Gmail again to renew it.",
            if client_id_set {
                vec![fix("gmail_connect", "Sign in to Gmail again", "server"), email_tab()]
            } else {
                vec![fix("open_email_tab", "Open Gmail setup", "app")]
            },
        );
    }
    if client_id_set {
        return check(
            "gmail",
            "Gmail connection",
            "warn",
            "Gmail is not connected yet.",
            "The Google OAuth client is saved. Click Connect Gmail and sign in once in your browser.",
            vec![fix("gmail_connect", "Connect Gmail", "server"), email_tab()],
        );
    }
    check(
        "gmail",
        "Gmail connection",
        "fail",
        "Gmail setup is not finished.",
        "Add your Google OAuth client ID and secret in Settings, Email, then click Connect Gmail. The steps are shown there.",
        vec![fix("open_email_tab", "Open Gmail setup", "app")],
    )
}

/// Build the six setup checks in display order.
pub fn build_checks(
    platform: &str,
    desktop: bool,
    webview2_version: Option<&str>,
    voice: &Value,
    tts: &Value,
    gmail: &Value,
    probe: Option<&Value>,
) -> Vec<Value> {
    vec![
        microphone_check(voice, probe),
        whisper_check(voice),
        permission_check(probe),
        webview2_check(platform, desktop, webview2_version),
        fish_check(tts),
        gmail_check(gmail),
    ]
}

/// Wrap checks in the API report shape with totals.
pub fn report(checks: Vec<Value>) -> Value {
    let total = checks.len();
    let count = |status: &str| checks.iter().filter(|item| text(item, "status") == status).count();
    let ok = count("ok");
    let warn = count("warn");
    let fail = count("fail");
    let unknown = count("unknown");
    let issues = total.saturating_sub(ok);
    json!({
        "ok": true,
        "checkedAt": now_iso(),
        "summary": {
            "total": total,
            "ok": ok,
            "warn": warn,
            "fail": fail,
            "unknown": unknown,
            "issues": issues,
            "allOk": issues == 0,
        },
        "checks": checks,
    })
}

/// Open a local folder in the system file manager.
pub fn open_path_external(path: &Path) -> Result<(), String> {
    open::that_detached(path).map_err(|error| error.to_string())
}

/// Open a web page in the default browser.
pub fn open_url_external(url: &str) -> Result<(), String> {
    open::that_detached(url).map_err(|error| error.to_string())
}

/// Open the operating system microphone privacy page when the platform has one.
pub fn open_microphone_privacy_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        if open::that_detached("ms-settings:privacy-microphone").is_ok() {
            return Ok(());
        }
        let status = std::process::Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:privacy-microphone"])
            .status();
        return match status {
            Ok(status) if status.success() => Ok(()),
            _ => Err("Could not open Windows microphone settings. Open Settings, Privacy and security, Microphone by hand.".to_string()),
        };
    }
    #[cfg(target_os = "macos")]
    {
        return open::that_detached("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
            .map_err(|error| error.to_string());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Err("On Linux, allow the microphone in your browser prompt or system sound settings, then run the check again.".to_string())
    }
}

/// Installed WebView2 Runtime version on Windows, if present.
pub fn webview2_installed_version() -> Option<String> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
        use winreg::RegKey;
        const CLIENT: &str = r"{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
        let roots = [
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\EdgeUpdate\Clients"),
            (HKEY_CURRENT_USER, r"Software\Microsoft\EdgeUpdate\Clients"),
        ];
        for (root, base) in roots {
            let path = format!(r"{base}\{CLIENT}");
            if let Ok(key) = RegKey::predef(root).open_subkey_with_flags(&path, KEY_READ) {
                if let Ok(version) = key.get_value::<String, _>("pv") {
                    let version = version.trim().to_string();
                    if !version.is_empty() && version != "0.0.0.0" {
                        return Some(version);
                    }
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(checks: &'a [Value], id: &str) -> &'a Value {
        checks
            .iter()
            .find(|item| item["id"] == id)
            .unwrap_or_else(|| panic!("missing check {id}"))
    }

    fn fix_ids(check: &Value) -> Vec<String> {
        check["fixes"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item["id"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn voice_ok() -> Value {
        json!({
            "workerConnected": true,
            "micError": null,
            "micDevices": [
                { "id": "default", "label": "System default microphone" },
                { "id": "mic-usb", "label": "USB Microphone" }
            ],
            "micDeviceId": "",
            "stt": {
                "status": "ready",
                "engine": "ggml-tiny.en.bin",
                "error": null,
                "downloaded": true,
                "bytes": 77704715u64
            }
        })
    }

    fn tts_ok() -> Value {
        json!({ "configured": true, "enabled": true, "model": "s3-pro-free" })
    }

    fn gmail_ok() -> Value {
        json!({
            "clientIdSet": true,
            "clientSecretSet": true,
            "connected": true,
            "address": "user@example.com",
            "needsReauth": false
        })
    }

    fn probe_heard() -> Value {
        json!({ "outcome": "heard", "permission": "granted", "level": 34, "message": "Heard sound." })
    }

    #[test]
    fn all_checks_pass_when_everything_is_ready() {
        let voice = voice_ok();
        let tts = tts_ok();
        let gmail = gmail_ok();
        let probe = probe_heard();
        let checks = build_checks("linux", false, None, &voice, &tts, &gmail, Some(&probe));
        let ids: Vec<&str> = checks.iter().map(|item| item["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["microphone", "whisper", "mic_permission", "webview2", "fish_audio", "gmail"]);
        for item in &checks {
            assert_eq!(item["status"], "ok", "{item}");
        }
        let report = report(checks);
        assert_eq!(report["summary"]["allOk"], true);
        assert_eq!(report["summary"]["issues"], 0);
        assert_eq!(report["summary"]["ok"], 6);
    }

    #[test]
    fn broken_setup_names_every_problem_and_fix() {
        let voice = json!({
            "workerConnected": false,
            "micError": null,
            "micDevices": [],
            "micDeviceId": "",
            "stt": {
                "status": "error",
                "engine": "ggml-tiny.en.bin",
                "error": "The local voice model is not downloaded yet.",
                "downloaded": false,
                "bytes": 0
            }
        });
        let tts = json!({ "configured": false, "enabled": true, "model": "s3-pro-free" });
        let gmail = json!({
            "clientIdSet": false,
            "clientSecretSet": false,
            "connected": false,
            "address": "",
            "needsReauth": false
        });
        let probe = json!({ "outcome": "denied", "permission": "denied", "level": 0, "message": "blocked" });
        let checks = build_checks("win32", false, None, &voice, &tts, &gmail, Some(&probe));

        let mic = find(&checks, "microphone");
        assert_eq!(mic["status"], "fail");
        assert_eq!(fix_ids(mic), vec!["open_mic_settings", "test_mic"]);

        let whisper = find(&checks, "whisper");
        assert_eq!(whisper["status"], "fail");
        assert_eq!(whisper["detail"], "The local voice model is not downloaded yet.");
        assert!(fix_ids(whisper).contains(&"download_whisper".to_string()));

        let permission = find(&checks, "mic_permission");
        assert_eq!(permission["status"], "fail");
        assert!(fix_ids(permission).contains(&"open_mic_settings".to_string()));

        let webview = find(&checks, "webview2");
        assert_eq!(webview["status"], "fail");
        assert_eq!(fix_ids(webview), vec!["open_webview2_download"]);

        let fish = find(&checks, "fish_audio");
        assert_eq!(fish["status"], "fail");
        assert_eq!(fix_ids(fish), vec!["open_voice_tab"]);

        let gmail_check = find(&checks, "gmail");
        assert_eq!(gmail_check["status"], "fail");
        assert_eq!(fix_ids(gmail_check), vec!["open_email_tab"]);

        let report = report(checks);
        assert_eq!(report["summary"]["allOk"], false);
        assert_eq!(report["summary"]["fail"], 6);
        assert_eq!(report["summary"]["issues"], 6);
    }

    #[test]
    fn missing_model_file_offers_download() {
        let mut voice = voice_ok();
        voice["stt"] = json!({
            "status": "idle",
            "engine": "ggml-tiny.en.bin",
            "error": null,
            "downloaded": false,
            "bytes": 0
        });
        let checks = build_checks("linux", false, None, &voice, &tts_ok(), &gmail_ok(), Some(&probe_heard()));
        let whisper = find(&checks, "whisper");
        assert_eq!(whisper["status"], "fail");
        assert_eq!(fix_ids(whisper), vec!["download_whisper"]);
        assert!(whisper["detail"].as_str().unwrap().contains("42 MB"));
    }

    #[test]
    fn downloaded_model_that_is_idle_is_ok() {
        let mut voice = voice_ok();
        voice["stt"] = json!({
            "status": "idle",
            "engine": "ggml-tiny.en.bin",
            "error": null,
            "downloaded": true,
            "bytes": 42000000u64
        });
        let checks = build_checks("linux", false, None, &voice, &tts_ok(), &gmail_ok(), Some(&probe_heard()));
        let whisper = find(&checks, "whisper");
        assert_eq!(whisper["status"], "ok");
        assert!(whisper["detail"].as_str().unwrap().contains("40.1 MB"));
    }

    #[test]
    fn api_status_without_probe_reports_mic_and_permission() {
        let voice = json!({
            "workerConnected": true,
            "micError": null,
            "micDevices": [{ "id": "default", "label": "System default microphone" }],
            "micDeviceId": "",
            "stt": { "status": "idle", "engine": "ggml-tiny.en.bin", "error": null, "downloaded": false, "bytes": 0 }
        });
        let checks = build_checks("linux", false, None, &voice, &tts_ok(), &gmail_ok(), None);
        let mic = find(&checks, "microphone");
        assert_eq!(mic["status"], "ok");
        assert_eq!(fix_ids(mic), vec!["test_mic"]);
        let permission = find(&checks, "mic_permission");
        assert_eq!(permission["status"], "unknown");
        let report = report(checks);
        assert_eq!(report["summary"]["allOk"], false);
        assert_eq!(report["summary"]["issues"], 2);
    }

    #[test]
    fn windows_webview2_accepts_registry_version_or_desktop_window() {
        let voice = voice_ok();
        let tts = tts_ok();
        let gmail = gmail_ok();
        let probe = probe_heard();
        let with_version = build_checks("win32", false, Some("131.0.2903.86"), &voice, &tts, &gmail, Some(&probe));
        let webview = find(&with_version, "webview2");
        assert_eq!(webview["status"], "ok");
        assert!(webview["detail"].as_str().unwrap().contains("131.0.2903.86"));

        let desktop = build_checks("win32", true, None, &voice, &tts, &gmail, Some(&probe));
        assert_eq!(find(&desktop, "webview2")["status"], "ok");

        let linux = build_checks("linux", false, None, &voice, &tts, &gmail, Some(&probe));
        assert_eq!(find(&linux, "webview2")["status"], "ok");
        assert_eq!(find(&linux, "webview2")["summary"], "WebView2 is not needed on this system.");
    }

    #[test]
    fn fish_key_saved_but_voice_off_offers_enable() {
        let voice = voice_ok();
        let tts = json!({ "configured": true, "enabled": false, "model": "s3-pro" });
        let gmail = gmail_ok();
        let probe = probe_heard();
        let checks = build_checks("linux", false, None, &voice, &tts, &gmail, Some(&probe));
        let fish = find(&checks, "fish_audio");
        assert_eq!(fish["status"], "warn");
        assert_eq!(fix_ids(fish), vec!["enable_tts", "open_voice_tab"]);
    }

    #[test]
    fn gmail_states_offer_the_right_actions() {
        let voice = voice_ok();
        let tts = tts_ok();
        let probe = probe_heard();

        let ready = json!({ "clientIdSet": true, "clientSecretSet": true, "connected": false, "address": "", "needsReauth": false });
        let checks = build_checks("linux", false, None, &voice, &tts, &ready, Some(&probe));
        let gmail = find(&checks, "gmail");
        assert_eq!(gmail["status"], "warn");
        assert_eq!(fix_ids(gmail), vec!["gmail_connect", "open_email_tab"]);

        let expired = json!({ "clientIdSet": true, "clientSecretSet": true, "connected": false, "address": "user@example.com", "needsReauth": true });
        let checks = build_checks("linux", false, None, &voice, &tts, &expired, Some(&probe));
        let gmail = find(&checks, "gmail");
        assert_eq!(gmail["status"], "fail");
        assert_eq!(gmail["summary"], "Gmail needs sign-in again.");
        assert_eq!(fix_ids(gmail), vec!["gmail_connect", "open_email_tab"]);

        let expired_without_client = json!({ "clientIdSet": false, "clientSecretSet": false, "connected": false, "address": "", "needsReauth": true });
        let checks = build_checks("linux", false, None, &voice, &tts, &expired_without_client, Some(&probe));
        assert_eq!(fix_ids(find(&checks, "gmail")), vec!["open_email_tab"]);
    }

    #[test]
    fn microphone_probe_outcomes_change_the_result() {
        let tts = tts_ok();
        let gmail = gmail_ok();

        // HUD hears sound, but the hidden capture window is not connected.
        let mut voice = voice_ok();
        voice["workerConnected"] = json!(false);
        let probe = probe_heard();
        let checks = build_checks("linux", false, None, &voice, &tts, &gmail, Some(&probe));
        let mic = find(&checks, "microphone");
        assert_eq!(mic["status"], "fail");
        assert_eq!(fix_ids(mic), vec!["reconnect_mic"]);

        // Silent microphone in a connected capture window.
        let voice = voice_ok();
        let silent = json!({ "outcome": "silent", "permission": "granted", "level": 0, "message": "" });
        let checks = build_checks("linux", false, None, &voice, &tts, &gmail, Some(&silent));
        let mic = find(&checks, "microphone");
        assert_eq!(mic["status"], "warn");
        assert_eq!(fix_ids(mic), vec!["test_mic", "open_voice_tab"]);
        assert_eq!(find(&checks, "mic_permission")["status"], "ok");

        // A stale capture error next to a working probe is a warning.
        let mut voice = voice_ok();
        voice["micError"] = json!("Microphone access was denied.");
        let checks = build_checks("linux", false, None, &voice, &tts, &gmail, Some(&probe_heard()));
        let mic = find(&checks, "microphone");
        assert_eq!(mic["status"], "warn");
        assert!(fix_ids(mic).contains(&"reconnect_mic".to_string()));

        // No device attached, permission still granted.
        let voice = voice_ok();
        let missing = json!({ "outcome": "not_found", "permission": "granted", "level": 0, "message": "" });
        let checks = build_checks("linux", false, None, &voice, &tts, &gmail, Some(&missing));
        assert_eq!(find(&checks, "microphone")["status"], "fail");
        assert_eq!(find(&checks, "mic_permission")["status"], "ok");
    }
}
