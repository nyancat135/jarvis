//! Now-playing info and media transport controls for the desktop app.
//!
//! - Windows: reads the system media session (the same now-playing info as the
//!   Windows media popup: Spotify, browser videos, and other players) through
//!   the WinRT `GlobalSystemMediaTransportControlsSessionManager` API with
//!   PowerShell, and sends the standard Windows media keys for play, pause,
//!   next, previous and stop.
//! - Linux: uses `playerctl` (MPRIS) when it is installed.
//! - Other systems: reports that media control is not supported yet.

use std::time::Duration;

use serde_json::{json, Value};

use crate::system::run_process;

pub fn platform_name() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

fn flag(status: &Value, key: &str) -> bool {
    status.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn text_field(status: &Value, key: &str) -> String {
    status
        .get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// A status object with every field present, used for empty/unsupported replies.
pub fn empty_status(platform: &str, supported: bool, error: Option<String>) -> Value {
    json!({
        "ok": true,
        "supported": supported,
        "active": false,
        "playing": false,
        "paused": false,
        "title": "",
        "artist": "",
        "album": "",
        "source": "",
        "positionMs": 0,
        "durationMs": 0,
        "platform": platform,
        "error": error,
    })
}

/// Clean one metadata field: single line, trimmed, bounded.
fn clean_meta(value: Option<&Value>) -> String {
    let raw = match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let cleaned: String = raw
        .chars()
        .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(160).collect()
}

fn clean_source(value: Option<&Value>) -> String {
    let raw = clean_meta(value);
    if raw.is_empty() {
        return raw;
    }
    // Windows app ids look like "Spotify.exe" or "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic".
    let base = raw.split('!').next().unwrap_or(&raw).trim();
    let base = base.strip_suffix(".exe").unwrap_or(base);
    let base = base.split('_').next().unwrap_or(base);
    base.chars().take(80).collect()
}

fn u64_from(value: Option<&Value>) -> u64 {
    match value {
        Some(Value::Number(n)) => n.as_u64().or_else(|| n.as_i64().map(|v| v.max(0) as u64)).unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).map(|v| v as u64).unwrap_or(0),
        _ => 0,
    }
}

/// Parse the one-line JSON printed by the Windows PowerShell media reader.
pub fn parse_winrt_json(raw: &str, platform: &str) -> Value {
    let line = raw
        .lines()
        .rev()
        .map(|l| l.trim().trim_start_matches('\u{feff}'))
        .find(|l| l.starts_with('{'));
    let Some(line) = line else {
        return empty_status(platform, true, Some("Could not read the Windows media session.".to_string()));
    };
    let parsed: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return empty_status(platform, true, Some("Could not read the Windows media session.".to_string())),
    };
    let active = flag(&parsed, "active");
    if !active {
        let error = parsed
            .get("error")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        return empty_status(platform, true, error);
    }
    let status_code = parsed.get("status").and_then(Value::as_i64).unwrap_or(0);
    let playing = parsed
        .get("playing")
        .and_then(Value::as_bool)
        .unwrap_or(status_code == 4);
    let paused = parsed
        .get("paused")
        .and_then(Value::as_bool)
        .unwrap_or(status_code == 5)
        || !playing;
    let title = clean_meta(parsed.get("title"));
    let artist = clean_meta(parsed.get("artist"));
    let album = clean_meta(parsed.get("album"));
    let source = clean_source(parsed.get("source"));
    let position_ms = u64_from(parsed.get("positionMs"));
    let mut duration_ms = u64_from(parsed.get("durationMs"));
    if duration_ms > 0 && duration_ms < 1000 {
        duration_ms *= 1000;
    }
    json!({
        "ok": true,
        "supported": true,
        "active": true,
        "playing": playing,
        "paused": if playing { false } else { paused },
        "title": title,
        "artist": artist,
        "album": album,
        "source": source,
        "positionMs": position_ms,
        "durationMs": duration_ms,
        "platform": platform,
        "error": Value::Null,
    })
}

/// Parse one line of `playerctl metadata --format "{{status}}\t{{artist}}\t{{title}}\t{{album}}\t{{position}}\t{{mpris:length}}"`.
pub fn parse_playerctl_output(raw: &str, platform: &str) -> Value {
    let line = raw.lines().rev().map(|l| l.trim()).find(|l| !l.is_empty());
    let Some(line) = line else {
        return empty_status(platform, true, None);
    };
    if line.to_lowercase().contains("no players found") {
        return empty_status(platform, true, None);
    }
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() == 1 {
        // Tolerate the short pipe-separated fallback format: status|artist|title.
        let pipe: Vec<&str> = line.split('|').collect();
        if pipe.len() >= 2 {
            let status = pipe[0].trim().to_lowercase();
            let artist = pipe.get(1).map(|s| s.trim()).unwrap_or("");
            let title = pipe.get(2).map(|s| s.trim()).unwrap_or("");
            let active = matches!(status.as_str(), "playing" | "paused");
            return json!({
                "ok": true,
                "supported": true,
                "active": active,
                "playing": status == "playing",
                "paused": active && status != "playing",
                "title": title,
                "artist": artist,
                "album": "",
                "source": "playerctl",
                "positionMs": 0,
                "durationMs": 0,
                "platform": platform,
                "error": Value::Null,
            });
        }
        return empty_status(platform, true, None);
    }
    let status = parts.first().unwrap_or(&"").trim().to_lowercase();
    let artist = parts.get(1).map(|s| s.trim().to_string()).unwrap_or_default();
    let title = parts.get(2).map(|s| s.trim().to_string()).unwrap_or_default();
    let album = parts.get(3).map(|s| s.trim().to_string()).unwrap_or_default();
    let position_us: u64 = parts
        .get(4)
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v as u64)
        .unwrap_or(0);
    let length_us: u64 = parts
        .get(5)
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v as u64)
        .unwrap_or(0);
    let playing = status == "playing";
    let paused = status == "paused";
    let active = playing || paused;
    json!({
        "ok": true,
        "supported": true,
        "active": active,
        "playing": playing,
        "paused": paused,
        "title": title.chars().take(160).collect::<String>(),
        "artist": artist.chars().take(160).collect::<String>(),
        "album": album.chars().take(160).collect::<String>(),
        "source": "playerctl",
        "positionMs": position_us / 1000,
        "durationMs": length_us / 1000,
        "platform": platform,
        "error": Value::Null,
    })
}

/// "{title} by {artist}" or a sensible fallback when metadata is missing.
fn title_line(status: &Value) -> String {
    let title = text_field(status, "title");
    let artist = text_field(status, "artist");
    let source = text_field(status, "source");
    let name = if title.is_empty() {
        if source.is_empty() {
            "an untitled track".to_string()
        } else {
            source
        }
    } else {
        title
    };
    if artist.is_empty() {
        name
    } else {
        format!("{name} by {artist}")
    }
}

/// Short spoken reply for a now-playing question.
pub fn reply_for_status(status: &Value) -> String {
    if !flag(status, "supported") {
        return "I can't read the music on this system yet, sir. The desktop app needs playerctl on Linux.".to_string();
    }
    if !flag(status, "active") {
        return "Nothing is playing right now, sir.".to_string();
    }
    let line = title_line(status);
    if flag(status, "playing") {
        format!("Now playing: {line}, sir.")
    } else {
        format!("{line} is paused, sir.")
    }
}

/// Short spoken reply for a media control command, based on the state before
/// and after the key was sent.
pub fn reply_for_action(action: &str, before: &Value, after: &Value) -> String {
    let supported = flag(after, "supported") || flag(before, "supported");
    if !supported {
        return "I can't read the music on this system yet, sir. The desktop app needs playerctl on Linux.".to_string();
    }
    let active_before = flag(before, "active");
    let active_after = flag(after, "active");
    let playing_before = flag(before, "playing") && active_before;
    let playing_after = flag(after, "playing") && active_after;
    match action {
        "status" => reply_for_status(if flag(after, "supported") { after } else { before }),
        "pause" => {
            if !active_before && !active_after {
                "Nothing is playing right now, sir.".to_string()
            } else if active_before && !playing_before {
                "The music is already paused, sir.".to_string()
            } else {
                "Music paused, sir.".to_string()
            }
        }
        "play" => {
            if !active_before && !active_after {
                "Nothing is playing right now, sir.".to_string()
            } else if playing_before {
                "The music is already playing, sir.".to_string()
            } else if active_before || active_after {
                "Music playing again, sir.".to_string()
            } else {
                "Nothing is playing right now, sir.".to_string()
            }
        }
        "next" => {
            if !active_before && !active_after {
                "Nothing is playing right now, sir.".to_string()
            } else {
                "Skipping to the next track, sir.".to_string()
            }
        }
        "previous" => {
            if !active_before && !active_after {
                "Nothing is playing right now, sir.".to_string()
            } else {
                "Going back a track, sir.".to_string()
            }
        }
        "stop" => {
            if !active_before && !active_after {
                "Nothing is playing right now, sir.".to_string()
            } else {
                "Music stopped, sir.".to_string()
            }
        }
        "toggle" => {
            if !active_before && !playing_after {
                "Nothing is playing right now, sir.".to_string()
            } else if playing_before {
                "Music paused, sir.".to_string()
            } else {
                "Music playing again, sir.".to_string()
            }
        }
        _ => "I couldn't control the music, sir.".to_string(),
    }
}

/* ── Windows: WinRT media session + media keys ───────────────────────────── */

#[cfg(windows)]
fn winrt_status_script() -> &'static str {
    r#"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'
try {
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  $null = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime]
  $asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
  function Await-WinRt($op, $type) {
    $task = $asTask.MakeGenericMethod($type).Invoke($null, @($op))
    $task.Wait(4000) | Out-Null
    if (-not $task.IsCompleted) { throw 'The media session did not answer in time.' }
    return $task.Result
  }
  $mgr = Await-WinRt ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager])
  if ($null -eq $mgr) { Write-Output '{"active":false}'; exit 0 }
  $session = $mgr.GetCurrentSession()
  if ($null -eq $session) { Write-Output '{"active":false}'; exit 0 }
  $props = Await-WinRt ($session.TryGetMediaPropertiesAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties])
  $info = $session.GetPlaybackInfo()
  $tl = $session.GetTimelineProperties()
  $status = 0
  try { $status = [int]$info.PlaybackStatus } catch {}
  $pos = 0
  $dur = 0
  try { $pos = [int64]$tl.Position.TotalMilliseconds } catch {}
  try { $dur = [int64]($tl.EndTime.Subtract($tl.StartTime)).TotalMilliseconds } catch {}
  if ($dur -le 0) { try { $dur = [int64]$tl.EndTime.TotalMilliseconds } catch {} }
  $obj = [ordered]@{
    active = $true
    playing = ($status -eq 4)
    paused = ($status -eq 5)
    status = $status
    title = [string]$props.Title
    artist = [string]$props.Artist
    album = [string]$props.AlbumTitle
    source = [string]$session.SourceAppUserModelId
    positionMs = [int64]$pos
    durationMs = [int64]$dur
  }
  Write-Output ($obj | ConvertTo-Json -Compress -Depth 3)
} catch {
  $safe = [string]$_.Exception.Message
  $safe = $safe -replace '\\', '\\' -replace '"', '\"' -replace "\r?\n", ' '
  Write-Output ('{"active":false,"error":"' + $safe + '"}')
}"#
}

#[cfg(windows)]
async fn windows_status() -> Value {
    let args: Vec<String> = vec![
        "-NoProfile".to_string(),
        "-NonInteractive".to_string(),
        "-Command".to_string(),
        winrt_status_script().to_string(),
    ];
    let res = run_process("powershell.exe", &args, None, 9000, &[]).await;
    if res.not_found {
        return empty_status(platform_name(), true, Some("PowerShell was not found.".to_string()));
    }
    if !res.ok {
        // A non-zero exit can still print JSON in the catch block; prefer parsed output.
        let parsed = parse_winrt_json(&res.stdout, platform_name());
        if flag(&parsed, "active") {
            return parsed;
        }
        let err = crate::system::one_line(&res.stdout, 160);
        let err = if err.is_empty() {
            crate::system::one_line(&crate::system::compact_process_error(&res), 160)
        } else {
            err
        };
        return empty_status(platform_name(), true, Some(err));
    }
    parse_winrt_json(&res.stdout, platform_name())
}

#[cfg(windows)]
async fn send_windows_media_key(vk: u8) -> bool {
    let script = [
        "$sig = '[DllImport(\"user32.dll\")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);'".to_string(),
        "$u = Add-Type -MemberDefinition $sig -Name JarvisMediaKeys -Namespace Jarvis -PassThru".to_string(),
        format!("$vk = {vk}; $u::keybd_event($vk, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40; $u::keybd_event($vk, 0, 2, [UIntPtr]::Zero)"),
    ]
    .join("; ");
    let args: Vec<String> = vec![
        "-NoProfile".to_string(),
        "-NonInteractive".to_string(),
        "-Command".to_string(),
        script,
    ];
    run_process("powershell.exe", &args, None, 8000, &[]).await.ok
}

/* ── Linux: playerctl (MPRIS) ────────────────────────────────────────────── */

#[cfg(not(windows))]
async fn linux_status() -> Value {
    let platform = platform_name();
    let args: Vec<String> = vec![
        "metadata".to_string(),
        "--format".to_string(),
        "{{status}}\t{{artist}}\t{{title}}\t{{album}}\t{{position}}\t{{mpris:length}}".to_string(),
    ];
    let res = run_process("playerctl", &args, None, 4000, &[]).await;
    if res.not_found {
        return empty_status(
            platform,
            false,
            Some("Install playerctl to read and control music on Linux.".to_string()),
        );
    }
    if !res.ok {
        let combined = format!("{} {}", res.stdout, res.stderr).to_lowercase();
        if combined.contains("no player") || combined.contains("no players") || combined.is_empty() || res.timed_out {
            return empty_status(platform, true, None);
        }
        // One short try with the simpler format for older playerctl versions.
        let simple: Vec<String> = vec![
            "metadata".to_string(),
            "--format".to_string(),
            "{{status}}|{{artist}}|{{title}}".to_string(),
        ];
        let fallback = run_process("playerctl", &simple, None, 3000, &[]).await;
        if fallback.ok {
            return parse_playerctl_output(&fallback.stdout, platform);
        }
        return empty_status(platform, true, Some(crate::system::one_line(&res.stderr, 160)).filter(|s| !s.is_empty()));
    }
    parse_playerctl_output(&res.stdout, platform)
}

#[cfg(not(windows))]
async fn send_linux_media_key(action: &str) -> bool {
    let sub = match action {
        "play" => "play",
        "pause" => "pause",
        "next" => "next",
        "previous" => "previous",
        "stop" => "stop",
        "toggle" => "play-pause",
        _ => return false,
    };
    let args: Vec<String> = vec![sub.to_string()];
    let res = run_process("playerctl", &args, None, 4000, &[]).await;
    res.ok
}

/* ── Public API ──────────────────────────────────────────────────────────── */

/// Current now-playing information.
pub async fn status() -> Value {
    #[cfg(windows)]
    {
        windows_status().await
    }
    #[cfg(not(windows))]
    {
        linux_status().await
    }
}

async fn send_key(action: &str) -> bool {
    #[cfg(windows)]
    {
        // VK_MEDIA_NEXT_TRACK 0xB0, PREV 0xB1, STOP 0xB2, PLAY_PAUSE 0xB3.
        match action {
            "next" => send_windows_media_key(0xB0).await,
            "previous" => send_windows_media_key(0xB1).await,
            "stop" => send_windows_media_key(0xB2).await,
            "toggle" => send_windows_media_key(0xB3).await,
            // pause and play both use the standard play/pause media key.
            "pause" | "play" => send_windows_media_key(0xB3).await,
            _ => false,
        }
    }
    #[cfg(not(windows))]
    {
        send_linux_media_key(action).await
    }
}

fn should_send(action: &str, before: &Value) -> bool {
    let active = flag(before, "active");
    let playing = flag(before, "playing") && active;
    match action {
        "pause" => active && playing,
        "play" => active && !playing,
        "next" | "previous" | "stop" | "toggle" => active,
        _ => false,
    }
}

/// Normalize a requested action name.
pub fn normalize_action(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "play" | "resume" => "play",
        "pause" => "pause",
        "next" | "skip" | "skip_next" => "next",
        "previous" | "prev" | "back" | "skip_previous" => "previous",
        "stop" => "stop",
        "toggle" | "play_pause" | "playpause" => "toggle",
        _ => "status",
    }
}

/// Run one media command and return `{ ok, action, supported, speech, status }`.
pub async fn control(raw_action: &str) -> Value {
    let action = normalize_action(raw_action);
    let before = status().await;
    if action == "status" {
        return json!({
            "ok": true,
            "action": "status",
            "supported": flag(&before, "supported"),
            "speech": reply_for_status(&before),
            "status": before,
        });
    }
    if !flag(&before, "supported") {
        return json!({
            "ok": true,
            "action": action,
            "supported": false,
            "speech": reply_for_status(&before),
            "status": before,
        });
    }
    let send = should_send(action, &before);
    let mut key_ok = true;
    if send {
        key_ok = send_key(action).await;
    }
    let after = if send && key_ok {
        // Give the media session a moment to report the new state.
        tokio::time::sleep(Duration::from_millis(350)).await;
        status().await
    } else {
        before.clone()
    };
    let speech = if key_ok {
        reply_for_action(action, &before, &after)
    } else {
        "I couldn't control the music, sir.".to_string()
    };
    json!({
        "ok": key_ok,
        "action": action,
        "supported": true,
        "speech": speech,
        "status": after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing_status(title: &str, artist: &str) -> Value {
        json!({
            "ok": true,
            "supported": true,
            "active": true,
            "playing": true,
            "paused": false,
            "title": title,
            "artist": artist,
            "album": "",
            "source": "Spotify",
            "positionMs": 12000,
            "durationMs": 210000,
            "platform": "win32",
            "error": null,
        })
    }

    fn paused_status(title: &str, artist: &str) -> Value {
        let mut status = playing_status(title, artist);
        status["playing"] = json!(false);
        status["paused"] = json!(true);
        status
    }

    #[test]
    fn empty_status_serializes_all_fields() {
        let status = empty_status("linux", false, Some("missing playerctl".to_string()));
        assert_eq!(status["ok"], true);
        assert_eq!(status["supported"], false);
        assert_eq!(status["active"], false);
        assert_eq!(status["playing"], false);
        assert_eq!(status["paused"], false);
        assert_eq!(status["title"], "");
        assert_eq!(status["positionMs"], 0);
        assert_eq!(status["platform"], "linux");
        assert_eq!(status["error"], "missing playerctl");
        let silent = empty_status("win32", true, None);
        assert_eq!(silent["error"], Value::Null);
    }

    #[test]
    fn status_replies() {
        let none = empty_status("win32", true, None);
        assert_eq!(reply_for_status(&none), "Nothing is playing right now, sir.");
        let unsupported = empty_status("linux", false, None);
        assert_eq!(
            reply_for_status(&unsupported),
            "I can't read the music on this system yet, sir. The desktop app needs playerctl on Linux."
        );
        let playing = playing_status("Blue in Green", "Miles Davis");
        assert_eq!(
            reply_for_status(&playing),
            "Now playing: Blue in Green by Miles Davis, sir."
        );
        let no_artist = playing_status("Interstellar Theme", "");
        assert_eq!(reply_for_status(&no_artist), "Now playing: Interstellar Theme, sir.");
        let paused = paused_status("Interlude", "Test Artist");
        assert_eq!(reply_for_status(&paused), "Interlude by Test Artist is paused, sir.");
        let untitled = playing_status("", "");
        assert_eq!(reply_for_status(&untitled), "Now playing: Spotify, sir.");
    }

    #[test]
    fn action_replies() {
        let none = empty_status("win32", true, None);
        let playing = playing_status("Song", "Artist");
        let paused = paused_status("Song", "Artist");

        assert_eq!(
            reply_for_action("pause", &playing, &paused),
            "Music paused, sir."
        );
        assert_eq!(
            reply_for_action("pause", &paused, &paused),
            "The music is already paused, sir."
        );
        assert_eq!(
            reply_for_action("pause", &none, &none),
            "Nothing is playing right now, sir."
        );
        assert_eq!(
            reply_for_action("play", &paused, &playing),
            "Music playing again, sir."
        );
        assert_eq!(
            reply_for_action("play", &playing, &playing),
            "The music is already playing, sir."
        );
        assert_eq!(
            reply_for_action("play", &none, &none),
            "Nothing is playing right now, sir."
        );
        assert_eq!(
            reply_for_action("next", &playing, &playing_status("Next", "Artist")),
            "Skipping to the next track, sir."
        );
        assert_eq!(
            reply_for_action("previous", &playing, &playing),
            "Going back a track, sir."
        );
        assert_eq!(
            reply_for_action("stop", &playing, &paused),
            "Music stopped, sir."
        );
        assert_eq!(
            reply_for_action("next", &none, &none),
            "Nothing is playing right now, sir."
        );
        assert_eq!(
            reply_for_action("pause", &playing_status("A", "B"), &playing_status("A", "B")),
            "Music paused, sir."
        );
        let unsupported = empty_status("linux", false, None);
        assert!(reply_for_action("pause", &unsupported, &unsupported).contains("playerctl"));
    }

    #[test]
    fn normalizes_actions() {
        assert_eq!(normalize_action("Skip"), "next");
        assert_eq!(normalize_action("previous"), "previous");
        assert_eq!(normalize_action("resume"), "play");
        assert_eq!(normalize_action("play-pause"), "status");
        assert_eq!(normalize_action("toggle"), "toggle");
        assert_eq!(normalize_action("what is playing"), "status");
        assert_eq!(normalize_action(" STOP "), "stop");
    }

    #[test]
    fn parses_winrt_json_output() {
        let raw = "noise\r\n{\"active\":true,\"playing\":true,\"paused\":false,\"status\":4,\"title\":\"Blinding Lights\",\"artist\":\"The Weeknd\",\"album\":\"After Hours\",\"source\":\"Spotify.exe\",\"positionMs\":42000,\"durationMs\":200040}\r\n";
        let status = parse_winrt_json(raw, "win32");
        assert_eq!(status["active"], true);
        assert_eq!(status["playing"], true);
        assert_eq!(status["title"], "Blinding Lights");
        assert_eq!(status["artist"], "The Weeknd");
        assert_eq!(status["source"], "Spotify");
        assert_eq!(status["positionMs"], 42000);
        assert_eq!(status["durationMs"], 200040);
        assert_eq!(status["error"], Value::Null);

        let paused = parse_winrt_json("{\"active\":true,\"status\":5,\"title\":\"Song\"}", "win32");
        assert_eq!(paused["playing"], false);
        assert_eq!(paused["paused"], true);

        let inactive = parse_winrt_json("{\"active\":false}", "win32");
        assert_eq!(inactive["active"], false);
        assert_eq!(inactive["supported"], true);

        let broken = parse_winrt_json("Not JSON at all", "win32");
        assert_eq!(broken["ok"], true);
        assert_eq!(broken["active"], false);
        assert!(broken["error"].as_str().unwrap_or("").contains("media session"));
    }

    #[test]
    fn parses_playerctl_output() {
        let raw = "Playing\tDaft Punk\tAerodynamic\tDiscovery\t1200000\t240000000\n";
        let status = parse_playerctl_output(raw, "linux");
        assert_eq!(status["active"], true);
        assert_eq!(status["playing"], true);
        assert_eq!(status["title"], "Aerodynamic");
        assert_eq!(status["artist"], "Daft Punk");
        assert_eq!(status["album"], "Discovery");
        assert_eq!(status["positionMs"], 1200);
        assert_eq!(status["durationMs"], 240000);

        let paused = parse_playerctl_output("Paused\tArtist\tTitle\tAlbum\t0\t1000000", "linux");
        assert_eq!(paused["active"], true);
        assert_eq!(paused["playing"], false);
        assert_eq!(paused["paused"], true);

        let stopped = parse_playerctl_output("Stopped\t\t\t\t0\t0", "linux");
        assert_eq!(stopped["active"], false);

        let empty = parse_playerctl_output("", "linux");
        assert_eq!(empty["active"], false);
        assert_eq!(empty["supported"], true);

        let short = parse_playerctl_output("Playing|Artist|Title", "linux");
        assert_eq!(short["active"], true);
        assert_eq!(short["title"], "Title");
    }
}
