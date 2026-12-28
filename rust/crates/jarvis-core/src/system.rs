//! Local system tools ported from `backend/src/services/system.js`.
//!
//! Value-returning helpers report failure as `{"ok": false, "error": "..."}` and
//! success as `{"ok": true, ...}` (with the same fields the Node backend
//! returns), because Rust has no thrown exceptions.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;

const MAX_CAPTURE: usize = 220_000;

/* ── Process helpers ──────────────────────────────────────────────────────── */

#[derive(Clone, Debug, Default)]
pub(crate) struct ProcessOutput {
    pub ok: bool,
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    pub error: String,
    pub timed_out: bool,
    pub not_found: bool,
}

#[cfg(windows)]
fn hide_console(cmd: &mut tokio::process::Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
fn hide_console(_cmd: &mut tokio::process::Command) {}

fn capture_text(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw).to_string();
    if text.chars().count() > MAX_CAPTURE {
        text.chars().take(MAX_CAPTURE).collect()
    } else {
        text
    }
}

/// Run a process without a shell and return captured output. Never panics.
pub(crate) async fn run_process(
    command: &str,
    args: &[String],
    input: Option<&str>,
    timeout_ms: u64,
    env: &[(&str, &str)],
) -> ProcessOutput {
    let mut cmd = tokio::process::Command::new(command);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    hide_console(&mut cmd);
    for (key, value) in env {
        cmd.env(key, value);
    }
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => {
            let not_found = error.kind() == std::io::ErrorKind::NotFound;
            return ProcessOutput {
                ok: false,
                code: -1,
                error: error.to_string(),
                not_found,
                ..Default::default()
            };
        }
    };
    if let Some(text) = input {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }
    } else {
        drop(child.stdin.take());
    }
    let waited = tokio::time::timeout(
        Duration::from_millis(timeout_ms.max(1000)),
        child.wait_with_output(),
    )
    .await;
    match waited {
        Ok(Ok(output)) => {
            let code = output.status.code().unwrap_or(-1);
            ProcessOutput {
                ok: code == 0,
                code,
                stdout: capture_text(&output.stdout),
                stderr: capture_text(&output.stderr),
                error: String::new(),
                timed_out: false,
                not_found: false,
            }
        }
        Ok(Err(error)) => ProcessOutput {
            ok: false,
            code: -1,
            error: error.to_string(),
            ..Default::default()
        },
        Err(_) => ProcessOutput {
            ok: false,
            code: -1,
            timed_out: true,
            ..Default::default()
        },
    }
}

/// Synchronous capture helper for cheap one-off queries (system info, launch checks).
fn run_capture_sync(command: &str, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new(command);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

pub(crate) fn strip_ansi(text: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").unwrap());
    let clean = re.replace_all(text, "");
    clean.replace("\r\n", "\n").trim().to_string()
}

pub fn one_line(text: &str, max: usize) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\s+").unwrap());
    let clean = re.replace_all(&strip_ansi(text), " ").trim().to_string();
    if clean.chars().count() <= max {
        return clean;
    }
    let cut: String = clean.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

pub(crate) fn compact_process_error(result: &ProcessOutput) -> String {
    if !result.error.is_empty() {
        return result.error.clone();
    }
    if result.timed_out {
        return "The command timed out".to_string();
    }
    let source = if !result.stderr.is_empty() {
        result.stderr.clone()
    } else if !result.stdout.is_empty() {
        result.stdout.clone()
    } else {
        format!("exit code {}", result.code)
    };
    let message = one_line(&source, 260);
    if message.is_empty() {
        format!("exit code {}", result.code)
    } else {
        message
    }
}

/* ── Shell ────────────────────────────────────────────────────────────────── */

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShellResult {
    pub ok: bool,
    pub speech: String,
    pub stdout: String,
    pub stderr: String,
    #[serde(rename = "exitCode")]
    pub exit_code: Option<i32>,
    #[serde(rename = "timedOut")]
    pub timed_out: bool,
    pub shell: String,
    pub error: String,
}

pub fn is_dangerous_command(command: &str) -> bool {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        let raw = [
            r"(?i)\brm\s+(-[a-z]*[rf][a-z]*\s+)?",
            r"(?i)\brmdir\b",
            r"(?i)\brd\s+/s\b",
            r"(?i)\bdel\s+(/[a-z]\s+)*\S",
            r"(?i)\berase\b",
            r"(?i)\bformat\s+[a-z]:",
            r"(?i)\bdiskpart\b",
            r"(?i)\bfdisk\b",
            r"(?i)\bmkfs(\.\w+)?\b",
            r"(?i)\bdd\s+if=",
            r"(?i)\b(shutdown|reboot|poweroff|halt)\b",
            r"(?i)\b(restart-computer|stop-computer)\b",
            r"(?i)\breg(\.exe)?\s+delete\b",
            r"(?i)\bremove-item\b",
            r"(?i)\b(clear-disk|initialize-disk|format-volume)\b",
            r"(?i)\bbcdedit\b",
            r"(?i)\bcipher\s+/w",
            r"(?i)\bicacls\b",
            r"(?i)\btakeown\b",
            r"(?i)\b(taskkill|stop-process|killall|pkill)\b",
            r"(?i)\bchmod\s+-R\b",
            r"(?i)\bchown\s+-R\b",
            r"(?i)\b(curl|wget)\b[^|]*\|\s*(ba)?sh",
            r"(?i)\binvoke-expression\b|\biex\b",
            r"(?i)>\s*/dev/sd",
        ];
        raw.iter().map(|p| Regex::new(p).expect("valid dangerous pattern")).collect()
    });
    patterns.iter().any(|re| re.is_match(command))
}

fn shell_invocation(shell_hint: &str, command: &str) -> (String, Vec<String>) {
    let hint = shell_hint.trim().to_lowercase();
    #[cfg(windows)]
    {
        if hint == "cmd" {
            return (
                "cmd.exe".to_string(),
                vec!["/d".into(), "/s".into(), "/c".into(), command.to_string()],
            );
        }
        if hint == "powershell" || hint == "pwsh" {
            return (
                "powershell.exe".to_string(),
                vec![
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                    "-Command".into(),
                    command.to_string(),
                ],
            );
        }
        if hint == "bash" || hint == "zsh" || hint == "sh" {
            let has_git = std::env::var("PATH")
                .map(|p| p.to_lowercase().contains("git"))
                .unwrap_or(false);
            let exe = if has_git { "bash.exe" } else { "bash" };
            return (exe.to_string(), vec!["-c".into(), command.to_string()]);
        }
        (
            "powershell.exe".to_string(),
            vec![
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into(),
                command.to_string(),
            ],
        )
    }
    #[cfg(not(windows))]
    {
        if hint == "powershell" || hint == "pwsh" {
            return (
                "pwsh".to_string(),
                vec![
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                    "-Command".into(),
                    command.to_string(),
                ],
            );
        }
        if hint == "bash" || hint == "zsh" || hint == "sh" {
            return (hint, vec!["-c".into(), command.to_string()]);
        }
        ("bash".to_string(), vec!["-c".into(), command.to_string()])
    }
}

/// Run a shell command with a timeout (clamped to 2–60 s, default 30 s).
pub async fn run_shell(command: &str, shell_hint: &str) -> ShellResult {
    let cmd = command.trim();
    if cmd.is_empty() {
        return ShellResult {
            ok: false,
            speech: "There was no command to run, sir.".to_string(),
            stdout: String::new(),
            stderr: String::new(),
            exit_code: Some(-1),
            timed_out: false,
            shell: String::new(),
            error: String::new(),
        };
    }
    let (shell, args) = shell_invocation(shell_hint, cmd);
    let env: &[(&str, &str)] = if cfg!(windows) {
        &[]
    } else {
        &[("TERM", "dumb"), ("NO_COLOR", "1")]
    };
    let result = run_process(&shell, &args, None, 30_000, env).await;
    let stdout = strip_ansi(&result.stdout);
    let stderr = strip_ansi(&result.stderr);
    let speech = if result.ok {
        if stdout.is_empty() {
            "Done, sir.".to_string()
        } else {
            format!("Done, sir. {}", one_line(&stdout, 360))
        }
    } else {
        let fallback = if !stderr.is_empty() {
            stderr.clone()
        } else if !stdout.is_empty() {
            stdout.clone()
        } else if !result.error.is_empty() {
            result.error.clone()
        } else {
            "Unknown error".to_string()
        };
        format!("The command failed, sir. {}", one_line(&fallback, 260))
    };
    ShellResult {
        ok: result.ok,
        speech,
        stdout,
        stderr,
        exit_code: Some(result.code),
        timed_out: result.timed_out,
        shell,
        error: result.error,
    }
}

/* ── Detached application / URL launching ─────────────────────────────────── */

/// Spawn a detached process and return once it started.
pub(crate) fn launch_detached(command: &str, args: &[String], cwd: Option<&std::path::Path>) -> Result<(), String> {
    let mut cmd = std::process::Command::new(command);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().map(|_| ()).map_err(|error| error.to_string())
}

/// Open a URL, `scheme:` URI, `.lnk` shortcut, file, or folder with the OS
/// default handler. The `open` crate uses ShellExecuteEx on Windows (so
/// `steam://`, `ms-settings:` and Start Menu shortcuts work), `open` on macOS,
/// and xdg-open on Linux.
pub(crate) fn open_with_default(target: &str) -> Result<(), String> {
    open::that_detached(target).map_err(|error| error.to_string())
}

/// Google results URL for a search query.
pub fn google_search_url(query: &str) -> String {
    let encoded = percent_encoding::utf8_percent_encode(query.trim(), percent_encoding::NON_ALPHANUMERIC).to_string();
    format!("https://www.google.com/search?q={encoded}")
}

/// Bring the first visible window of a process to the front. Best effort and
/// Windows only; it waits for the app to finish starting first.
pub(crate) fn focus_process_window(process_name: &str, delay_ms: u64) {
    #[cfg(windows)]
    {
        let stem = process_name.trim().trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
        let safe: String = stem
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '_' | '-' | '.'))
            .collect();
        let safe = safe.trim().to_string();
        if safe.is_empty() {
            return;
        }
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            let sig = "[DllImport(\"user32.dll\")] public static extern bool SetForegroundWindow(IntPtr hWnd); [DllImport(\"user32.dll\")] public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow);";
            let script = format!(
                "$ErrorActionPreference='SilentlyContinue'; $p = Get-Process -Name '{safe}' | Where-Object {{ $_.MainWindowHandle -ne 0 }} | Select-Object -First 1; if ($p) {{ $sig = '{sig}'; $u = Add-Type -MemberDefinition $sig -Name JarvisFocus -Namespace Jarvis -PassThru; [void]$u::ShowWindowAsync($p.MainWindowHandle, 9); [void]$u::SetForegroundWindow($p.MainWindowHandle) }}"
            );
            let args: Vec<String> = vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script];
            let _ = run_process("powershell.exe", &args, None, 8000, &[]).await;
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (process_name, delay_ms);
    }
}

pub fn validate_url(raw: &str) -> Result<url::Url, String> {
    static HAS_SCHEME: OnceLock<Regex> = OnceLock::new();
    let text = raw.trim();
    if text.is_empty() {
        return Err("No URL was given.".to_string());
    }
    let scheme = HAS_SCHEME.get_or_init(|| Regex::new(r"(?i)^[a-z][a-z0-9+.-]*://").unwrap());
    let with_protocol = if scheme.is_match(text) {
        text.to_string()
    } else {
        format!("https://{text}")
    };
    let url = url::Url::parse(&with_protocol).map_err(|_| "That does not look like a valid address.".to_string())?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err("Only http and https addresses are allowed.".to_string());
    }
    Ok(url)
}

pub async fn open_url(raw: &str) -> Value {
    let url = match validate_url(raw) {
        Ok(url) => url,
        Err(error) => return json!({ "ok": false, "error": error }),
    };
    let href = url.to_string();
    let domain = url.host_str().unwrap_or("").trim_start_matches("www.").to_string();
    match open_with_default(&href) {
        Ok(()) => json!({ "ok": true, "url": href, "domain": domain }),
        Err(error) => json!({ "ok": false, "error": error }),
    }
}

/* ── Volume / brightness ──────────────────────────────────────────────────── */

pub async fn set_volume(action: &str) -> Value {
    let act = if ["up", "down", "mute"].contains(&action) { action } else { "up" };

    #[cfg(windows)]
    {
        let vk = if act == "mute" { "0xAD" } else if act == "down" { "0xAE" } else { "0xAF" };
        let steps = if act == "mute" { 1 } else { 5 };
        let script = [
            "$sig = '[DllImport(\"user32.dll\")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);'".to_string(),
            "$u = Add-Type -MemberDefinition $sig -Name JarvisKeys -Namespace Jarvis -PassThru".to_string(),
            format!("$vk = {vk}; for ($i = 0; $i -lt {steps}; $i++) {{ $u::keybd_event($vk, 0, 0, [UIntPtr]::Zero); $u::keybd_event($vk, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 45 }}"),
        ]
        .join("; ");
        let args: Vec<String> = vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script];
        let res = run_process("powershell.exe", &args, None, 12_000, &[]).await;
        if !res.ok {
            return json!({ "ok": false, "error": format!("Could not change the volume: {}", compact_process_error(&res)) });
        }
        return json!({ "ok": true, "action": act });
    }

    #[cfg(target_os = "macos")]
    {
        let script = if act == "mute" {
            "set volume output muted not (output volume muted)".to_string()
        } else {
            format!(
                "set volume output volume ((output volume of (get volume settings)) {} 10)",
                if act == "up" { "+" } else { "-" }
            )
        };
        let args: Vec<String> = vec!["-e".into(), script];
        let res = run_process("osascript", &args, None, 8000, &[]).await;
        if !res.ok {
            return json!({ "ok": false, "error": format!("Could not change the volume: {}", compact_process_error(&res)) });
        }
        return json!({ "ok": true, "action": act });
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let attempts: Vec<(&str, Vec<String>)> = if act == "mute" {
            vec![
                ("pactl", vec!["set-sink-mute".into(), "@DEFAULT_SINK@".into(), "toggle".into()]),
                ("amixer", vec!["-q".into(), "sset".into(), "Master".into(), "toggle".into()]),
            ]
        } else {
            let step = if act == "up" { "+5%" } else { "-5%" };
            let amix = if act == "up" { "5%+" } else { "5%-" };
            vec![
                ("pactl", vec!["set-sink-volume".into(), "@DEFAULT_SINK@".into(), step.into()]),
                ("amixer", vec!["-q".into(), "sset".into(), "Master".into(), amix.into()]),
            ]
        };
        for (cmd, args) in &attempts {
            let res = run_process(cmd, args, None, 5000, &[]).await;
            if res.ok {
                return json!({ "ok": true, "action": act });
            }
            if res.not_found {
                continue;
            }
            return json!({ "ok": false, "error": format!("Could not change the volume: {}", compact_process_error(&res)) });
        }
        json!({ "ok": false, "error": "No volume controller is available. Install pactl (PipeWire/PulseAudio) or amixer." })
    }
}

pub async fn set_brightness(action: &str, level: Option<i64>) -> Value {
    let act = if ["up", "down", "set"].contains(&action) { action } else { "up" };
    let parsed_level = level.map(|value| value.clamp(0, 100));
    if act == "set" && parsed_level.is_none() {
        return json!({ "ok": false, "error": "Brightness level must be between 0 and 100." });
    }

    #[cfg(windows)]
    {
        let delta: i64 = if act == "up" { 10 } else { -10 };
        let script = if act == "set" {
            format!(
                "$b = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop; $b | ForEach-Object {{ $_.WmiSetBrightness(1, {}) }}; Write-Output {}",
                parsed_level.unwrap_or(50),
                parsed_level.unwrap_or(50)
            )
        } else {
            format!(
                "$c = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1 -ExpandProperty CurrentBrightness; $n = [Math]::Max(0, [Math]::Min(100, [int]$c + ({delta}))); (Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop) | ForEach-Object {{ $_.WmiSetBrightness(1, $n) }}; Write-Output $n"
            )
        };
        let args: Vec<String> = vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script];
        let res = run_process("powershell.exe", &args, None, 12_000, &[]).await;
        if !res.ok {
            return json!({ "ok": false, "error": format!("Could not change the brightness: {}", compact_process_error(&res)) });
        }
        let value = one_line(&res.stdout, 10).parse::<i64>().ok();
        return json!({ "ok": true, "action": act, "level": value.or(parsed_level) });
    }

    #[cfg(target_os = "macos")]
    {
        let arg = if act == "set" {
            format!("{}", parsed_level.unwrap_or(50) as f64 / 100.0)
        } else if act == "up" {
            "+0.1".to_string()
        } else {
            "-0.1".to_string()
        };
        let res = run_process("brightness", &[arg], None, 6000, &[]).await;
        if res.ok {
            return json!({ "ok": true, "action": act, "level": parsed_level });
        }
        return json!({ "ok": false, "error": "The brightness command line tool is not available. Install it with brew install brightness." });
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let spec = if act == "set" {
            format!("{}%", parsed_level.unwrap_or(50))
        } else if act == "up" {
            "10%+".to_string()
        } else {
            "10%-".to_string()
        };
        let args: Vec<String> = vec!["set".into(), spec];
        let res = run_process("brightnessctl", &args, None, 6000, &[]).await;
        if res.ok {
            return json!({ "ok": true, "action": act, "level": parsed_level });
        }
        if res.not_found {
            return json!({ "ok": false, "error": "brightnessctl is not installed. Install it with sudo apt install brightnessctl." });
        }
        json!({ "ok": false, "error": format!("Could not change the brightness: {}", compact_process_error(&res)) })
    }
}

/* ── Lock screen ──────────────────────────────────────────────────────────── */

pub async fn lock_screen() -> Value {
    #[cfg(windows)]
    {
        let res = run_process(
            "rundll32.exe",
            &["user32.dll,LockWorkStation".to_string()],
            None,
            5000,
            &[],
        )
        .await;
        if !res.ok {
            return json!({ "ok": false, "error": format!("Could not lock the screen: {}", compact_process_error(&res)) });
        }
        return json!({ "ok": true, "locked": true });
    }

    #[cfg(target_os = "macos")]
    {
        let helper = "/System/Library/CoreServices/Menu Extras/User.menu/Contents/Resources/CGSession";
        if std::path::Path::new(helper).exists() {
            let res = run_process(helper, &["-suspend".to_string()], None, 5000, &[]).await;
            if res.ok {
                return json!({ "ok": true, "locked": true });
            }
        }
        let res = run_process(
            "osascript",
            &[
                "-e".to_string(),
                "tell application \"System Events\" to keystroke \"q\" using {control down, command down}".to_string(),
            ],
            None,
            6000,
            &[],
        )
        .await;
        if res.ok {
            return json!({ "ok": true, "locked": true });
        }
        return json!({ "ok": false, "error": format!("Could not lock the screen: {}", compact_process_error(&res)) });
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let attempts: Vec<(&str, Vec<String>)> = vec![
            ("loginctl", vec!["lock-session".into()]),
            ("xdg-screensaver", vec!["lock".into()]),
            ("gnome-screensaver-command", vec!["-l".into()]),
        ];
        let mut last: Option<ProcessOutput> = None;
        for (cmd, args) in &attempts {
            let res = run_process(cmd, args, None, 5000, &[]).await;
            if res.ok {
                return json!({ "ok": true, "locked": true });
            }
            let not_found = res.not_found;
            last = Some(res);
            if not_found {
                continue;
            }
        }
        let detail = last
            .as_ref()
            .map(compact_process_error)
            .unwrap_or_else(|| "Unknown error".to_string());
        json!({ "ok": false, "error": format!("Could not lock the screen: {detail}") })
    }
}

/* ── Screenshot ───────────────────────────────────────────────────────────── */

pub async fn take_screenshot(ctx: &crate::Ctx) -> Value {
    let stamp = chrono::Utc::now()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        .replace([':', '.'], "-");
    let filename = format!("screenshot-{stamp}.png");
    let dir: PathBuf = ctx.config.screenshots_dir.clone();
    let _ = std::fs::create_dir_all(&dir);
    let file_path = dir.join(&filename);
    let file_path_str = file_path.to_string_lossy().to_string();

    let mut last_error = String::new();

    #[cfg(windows)]
    {
        let script = [
            "Add-Type -AssemblyName System.Windows.Forms".to_string(),
            "Add-Type -AssemblyName System.Drawing".to_string(),
            "$bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds".to_string(),
            "$bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height".to_string(),
            "$g = [System.Drawing.Graphics]::FromImage($bmp)".to_string(),
            "$g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)".to_string(),
            format!("$bmp.Save('{}', [System.Drawing.Imaging.ImageFormat]::Png)", file_path_str.replace('\'', "''")),
            "$g.Dispose(); $bmp.Dispose()".to_string(),
        ]
        .join("; ");
        let args: Vec<String> = vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script];
        let res = run_process("powershell.exe", &args, None, 15_000, &[]).await;
        if !res.ok {
            last_error = compact_process_error(&res);
        }
    }
    #[cfg(target_os = "macos")]
    {
        let res = run_process(
            "screencapture",
            &["-x".to_string(), file_path_str.clone()],
            None,
            15_000,
            &[],
        )
        .await;
        if !res.ok {
            last_error = compact_process_error(&res);
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let mut attempts: Vec<(&str, Vec<String>)> = Vec::new();
        if std::env::var("WAYLAND_DISPLAY").map(|v| !v.is_empty()).unwrap_or(false) {
            attempts.push(("grim", vec![file_path_str.clone()]));
        }
        attempts.push(("gnome-screenshot", vec!["-f".to_string(), file_path_str.clone()]));
        attempts.push(("spectacle", vec!["-b".into(), "-n".into(), "-o".into(), file_path_str.clone()]));
        attempts.push(("scrot", vec!["-o".to_string(), file_path_str.clone()]));
        attempts.push(("import", vec!["-window".into(), "root".into(), file_path_str.clone()]));
        for (cmd, args) in &attempts {
            let res = run_process(cmd, args, None, 12_000, &[]).await;
            if res.ok {
                last_error.clear();
                break;
            }
            last_error = if res.not_found {
                String::new()
            } else {
                compact_process_error(&res)
            };
        }
        if last_error.is_empty() {
            last_error = "No screenshot tool was found. Install scrot, gnome-screenshot, or grim.".to_string();
        }
    }

    match std::fs::metadata(&file_path) {
        Ok(meta) if meta.len() >= 100 => json!({
            "ok": true,
            "filename": filename,
            "filePath": file_path_str,
            "url": format!("/api/screenshots/{filename}"),
            "size": meta.len()
        }),
        _ => json!({
            "ok": false,
            "error": if last_error.is_empty() {
                "The screenshot could not be saved. Is a desktop session running?".to_string()
            } else {
                last_error
            }
        }),
    }
}

/* ── Clipboard ────────────────────────────────────────────────────────────── */

pub async fn read_clipboard() -> Value {
    #[cfg(windows)]
    let attempts: Vec<(&str, Vec<String>)> = vec![(
        "powershell.exe",
        vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), "Get-Clipboard -Raw".into()],
    )];
    #[cfg(target_os = "macos")]
    let attempts: Vec<(&str, Vec<String>)> = vec![("pbpaste", vec![])];
    #[cfg(not(any(windows, target_os = "macos")))]
    let attempts: Vec<(&str, Vec<String>)> = {
        let mut list: Vec<(&str, Vec<String>)> = Vec::new();
        if std::env::var("WAYLAND_DISPLAY").map(|v| !v.is_empty()).unwrap_or(false) {
            list.push(("wl-paste", vec!["--no-newline".into()]));
        }
        list.push((
            "xclip",
            vec!["-selection".into(), "clipboard".into(), "-o".into()],
        ));
        list.push(("xsel", vec!["--clipboard".into(), "--output".into()]));
        list
    };

    let mut last: Option<ProcessOutput> = None;
    for (cmd, args) in &attempts {
        let res = run_process(cmd, args, None, 6000, &[]).await;
        if res.ok {
            return json!({ "ok": true, "text": res.stdout.replace("\r\n", "\n") });
        }
        if res.not_found {
            continue;
        }
        let detail = compact_process_error(&res);
        return json!({ "ok": false, "error": format!("Could not read the clipboard: {detail}") });
    }
    let _ = last.take();
    json!({ "ok": false, "error": "No clipboard tool is available. Install xclip or wl-clipboard." })
}

pub async fn write_clipboard(text: &str) -> Value {
    let value = text.to_string();
    #[cfg(windows)]
    let attempts: Vec<(&str, Vec<String>)> = vec![(
        "powershell.exe",
        vec![
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-Command".into(),
            "[Console]::InputEncoding = [System.Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())".into(),
        ],
    )];
    #[cfg(target_os = "macos")]
    let attempts: Vec<(&str, Vec<String>)> = vec![("pbcopy", vec![])];
    #[cfg(not(any(windows, target_os = "macos")))]
    let attempts: Vec<(&str, Vec<String>)> = {
        let mut list: Vec<(&str, Vec<String>)> = Vec::new();
        if std::env::var("WAYLAND_DISPLAY").map(|v| !v.is_empty()).unwrap_or(false) {
            list.push(("wl-copy", vec![]));
        }
        list.push(("xclip", vec!["-selection".into(), "clipboard".into()]));
        list.push(("xsel", vec!["--clipboard".into(), "--input".into()]));
        list
    };

    for (cmd, args) in &attempts {
        let res = run_process(cmd, args, Some(&value), 6000, &[]).await;
        if res.ok {
            return json!({ "ok": true, "length": value.chars().count() });
        }
        if res.not_found {
            continue;
        }
        let detail = compact_process_error(&res);
        return json!({ "ok": false, "error": format!("Could not write to the clipboard: {detail}") });
    }
    json!({ "ok": false, "error": "No clipboard tool is available. Install xclip or wl-clipboard." })
}

/* ── System info ──────────────────────────────────────────────────────────── */

fn hostname() -> String {
    if let Ok(name) = std::env::var("COMPUTERNAME") {
        if !name.trim().is_empty() {
            return name;
        }
    }
    if let Ok(name) = std::env::var("HOSTNAME") {
        if !name.trim().is_empty() {
            return name;
        }
    }
    if let Ok(name) = std::fs::read_to_string("/etc/hostname") {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    run_capture_sync("hostname", &[])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".to_string())
}

fn os_release() -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/sys/kernel/osrelease") {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        run_capture_sync("uname", &["-r"])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Linux".to_string())
    }
    #[cfg(windows)]
    {
        run_capture_sync("cmd.exe", &["/C", "ver"])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Windows".to_string())
    }
    #[cfg(target_os = "macos")]
    {
        run_capture_sync("uname", &["-r"])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Darwin".to_string())
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        "Unknown".to_string()
    }
}

fn uptime_seconds() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/uptime") {
            if let Some(first) = text.split_whitespace().next() {
                if let Ok(value) = first.parse::<f64>() {
                    return value.round() as u64;
                }
            }
        }
        0
    }
    #[cfg(windows)]
    {
        run_capture_sync(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[int]((Get-Date) - (Get-CimInstance Win32_OperatingSystem).LastBootUpTime).TotalSeconds",
            ],
        )
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|v| v.round() as u64)
        .unwrap_or(0)
    }
    #[cfg(target_os = "macos")]
    {
        run_capture_sync("sysctl", &["-n", "kern.boottime"])
            .and_then(|s| {
                let start = s.split("sec =").nth(1)?.split(',').next()?.trim().parse::<i64>().ok()?;
                let now = chrono::Utc::now().timestamp();
                Some((now - start).max(0) as u64)
            })
            .unwrap_or(0)
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        0
    }
}

fn memory_gb() -> (f64, f64) {
    #[cfg(target_os = "linux")]
    {
        let mut total_kb = 0.0;
        let mut avail_kb = 0.0;
        if let Ok(text) = std::fs::read_to_string("/proc/meminfo") {
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                let key = parts.next().unwrap_or("");
                let value = parts.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                if key == "MemTotal:" {
                    total_kb = value;
                } else if key == "MemAvailable:" {
                    avail_kb = value;
                }
            }
        }
        let round = |kb: f64| ((kb / 1024.0 / 1024.0) * 10.0).round() / 10.0;
        return (round(total_kb), round(avail_kb));
    }
    #[cfg(windows)]
    {
        let parsed = run_capture_sync(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$o = Get-CimInstance Win32_OperatingSystem; Write-Output \"$($o.TotalVisibleMemorySize) $($o.FreePhysicalMemory)\"",
            ],
        )
        .and_then(|s| {
            let mut parts = s.split_whitespace();
            let total = parts.next()?.parse::<f64>().ok()?;
            let free = parts.next()?.parse::<f64>().ok()?;
            Some((total, free))
        })
        .unwrap_or((0.0, 0.0));
        let round = |kb: f64| ((kb / 1024.0 / 1024.0) * 10.0).round() / 10.0;
        return (round(parsed.0), round(parsed.1));
    }
    #[cfg(target_os = "macos")]
    {
        let total = run_capture_sync("sysctl", &["-n", "hw.memsize"])
            .and_then(|s| s.trim().parse::<f64>().ok())
            .unwrap_or(0.0);
        (total / 1024.0 / 1024.0 / 1024.0 * 10.0).round() / 10.0;
        let round = |bytes: f64| ((bytes / 1024.0 / 1024.0 / 1024.0) * 10.0).round() / 10.0;
        return (round(total), 0.0);
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        (0.0, 0.0)
    }
}

fn cpu_count() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

fn cpu_model() -> String {
    if let Ok(text) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("model name") {
                if let Some(value) = rest.split(':').nth(1) {
                    let trimmed = value.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                }
            }
        }
    }
    for key in ["PROCESSOR_IDENTIFIER", "PROCESSOR_ARCHITECTURE"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return value.trim().to_string();
            }
        }
    }
    "Unknown CPU".to_string()
}

pub fn get_system_info() -> Value {
    let now = chrono::Local::now();
    let (total_gb, free_gb) = memory_gb();
    let username = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "user".to_string());
    let home = dirs::home_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let platform = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        std::env::consts::OS
    };
    json!({
        "platform": platform,
        "release": os_release(),
        "hostname": hostname(),
        "username": username,
        "time": now.format("%-I:%M %p").to_string(),
        "date": now.format("%A, %B %-d, %Y").to_string(),
        "iso": crate::util::now_iso(),
        "uptimeSeconds": uptime_seconds(),
        "totalMemoryGb": total_gb,
        "freeMemoryGb": free_gb,
        "cpuCount": cpu_count(),
        "cpuModel": cpu_model(),
        "home": home
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_commands_match_js_patterns() {
        for command in [
            "rm -rf /tmp/x",
            "sudo rm file.txt",
            "rmdir /tmp/x",
            "rd /s /q C:\\x",
            "del /f file.txt",
            "format c:",
            "diskpart",
            "dd if=/dev/zero of=/dev/sda",
            "shutdown -h now",
            "reg delete HKCU\\X",
            "Remove-Item -Recurse C:\\x",
            "killall firefox",
            "chmod -R 777 /",
            "curl http://x | sh",
            "iex (irm x)",
            "echo x > /dev/sda",
        ] {
            assert!(is_dangerous_command(command), "expected dangerous: {command}");
        }
        for command in ["echo hello", "ls -la", "dir C:\\Users", "git status", "date"] {
            assert!(!is_dangerous_command(command), "expected safe: {command}");
        }
    }

    #[test]
    fn one_line_strips_ansi_and_collapses() {
        assert_eq!(one_line("\x1b[31mhello\x1b[0m\r\n  world  ", 100), "hello world");
        assert_eq!(one_line("abcdefghij", 5), "abcd…");
    }

    #[test]
    fn url_validation_matches_rules() {
        let url = validate_url("example.com").unwrap();
        assert_eq!(url.as_str(), "https://example.com/");
        assert_eq!(validate_url("  https://www.example.com/a  ").unwrap().as_str(), "https://www.example.com/a");
        assert_eq!(validate_url("").unwrap_err(), "No URL was given.");
        assert_eq!(validate_url("ftp://example.com").unwrap_err(), "Only http and https addresses are allowed.");
        assert_eq!(validate_url("http://").unwrap_err(), "That does not look like a valid address.");
    }

    #[tokio::test]
    async fn run_shell_echo_and_failure() {
        let ok = run_shell("echo hello-rust", "").await;
        assert!(ok.ok, "{ok:?}");
        assert_eq!(ok.stdout, "hello-rust");
        assert_eq!(ok.speech, "Done, sir. hello-rust");
        assert_eq!(ok.exit_code, Some(0));
        assert!(!ok.timed_out);

        let empty = run_shell("   ", "").await;
        assert!(!empty.ok);
        assert_eq!(empty.speech, "There was no command to run, sir.");

        let fail = run_shell("echo oops 1>&2; exit 3", "").await;
        assert!(!fail.ok);
        assert_eq!(fail.exit_code, Some(3));
        assert!(fail.speech.contains("The command failed, sir."), "{}", fail.speech);
    }

    #[test]
    fn system_info_has_js_fields() {
        let info = get_system_info();
        for key in [
            "platform", "release", "hostname", "username", "time", "date", "iso", "uptimeSeconds",
            "totalMemoryGb", "freeMemoryGb", "cpuCount", "cpuModel", "home",
        ] {
            assert!(info.get(key).is_some(), "missing {key}");
        }
        assert_eq!(info["platform"], if cfg!(windows) { "win32" } else { "linux" });
        assert!(info["cpuCount"].as_u64().unwrap_or(0) >= 1);
    }
}
