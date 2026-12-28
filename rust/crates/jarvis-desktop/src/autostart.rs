//! "Start on login" helpers for the Rust desktop shell (Linux and Windows).
//!
//! Mirrors `desktop/lib/login.js`: the preference lives in
//! `<data_dir>/desktop-settings.json` (default on). Linux writes an XDG
//! autostart entry (`~/.config/autostart/jarvis.desktop`); Windows writes a
//! value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Both
//! start the app with `--hidden` so it launches into the tray.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DesktopSettings {
    #[serde(rename = "launchAtLogin")]
    pub launch_at_login: bool,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        DesktopSettings { launch_at_login: true }
    }
}

pub fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join("desktop-settings.json")
}

pub fn read_settings(data_dir: &Path) -> DesktopSettings {
    let Ok(raw) = fs::read_to_string(settings_path(data_dir)) else {
        return DesktopSettings::default();
    };
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(value) => {
            let launch = value
                .get("launchAtLogin")
                .and_then(|item| item.as_bool())
                .unwrap_or(true);
            DesktopSettings { launch_at_login: launch }
        }
        Err(_) => DesktopSettings::default(),
    }
}

pub fn write_settings(data_dir: &Path, settings: &DesktopSettings) -> std::io::Result<()> {
    fs::create_dir_all(data_dir)?;
    let body = serde_json::to_string_pretty(&serde_json::json!({
        "launchAtLogin": settings.launch_at_login,
    }))
    .unwrap_or_else(|_| "{\n  \"launchAtLogin\": true\n}".to_string());
    fs::write(settings_path(data_dir), format!("{body}\n"))
}

/// Apply the OS login item. `--hidden` is always passed so the app starts in the tray.
pub fn apply_login_item(enabled: bool, exe_path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        apply_windows(enabled, exe_path)
    }
    #[cfg(target_os = "linux")]
    {
        apply_linux(enabled, exe_path)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (enabled, exe_path);
        Err("Start on login is only supported on Linux and Windows in this build.".to_string())
    }
}

/* ── Linux (XDG autostart) ────────────────────────────────────────────────── */

#[cfg(target_os = "linux")]
pub fn linux_autostart_file() -> Option<PathBuf> {
    let config_home = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })?;
    Some(config_home.join("autostart").join("jarvis.desktop"))
}

/// Quote one `Exec=` argument the same way `desktop/lib/login.js` does.
#[cfg(target_os = "linux")]
pub fn quote_exec(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        if matches!(ch, '"' | '\\' | '$' | '`') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

#[cfg(target_os = "linux")]
pub fn autostart_contents(exe_path: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName=J.A.R.V.I.S.\nComment=Local desktop AI assistant\nExec={} --hidden\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        quote_exec(&exe_path.to_string_lossy())
    )
}

#[cfg(target_os = "linux")]
fn apply_linux(enabled: bool, exe_path: &Path) -> Result<(), String> {
    let file = linux_autostart_file()
        .ok_or_else(|| "Cannot find the home folder for the autostart file.".to_string())?;
    if !enabled {
        return match fs::remove_file(&file) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Could not remove {}: {error}", file.display())),
        };
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    }
    fs::write(&file, autostart_contents(exe_path)).map_err(|error| format!("Could not write {}: {error}", file.display()))
}

/* ── Windows (registry Run key) ───────────────────────────────────────────── */

#[cfg(target_os = "windows")]
fn apply_windows(enabled: bool, exe_path: &Path) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "J.A.R.V.I.S.";

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(RUN_KEY)
        .map_err(|error| format!("Could not open the Windows startup registry key: {error}"))?;
    if enabled {
        let value = format!("\"{}\" --hidden", exe_path.display());
        key.set_value(VALUE_NAME, &value)
            .map_err(|error| format!("Could not update the Windows startup entry: {error}"))
    } else {
        match key.delete_value(VALUE_NAME) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Could not remove the Windows startup entry: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("jarvis-desktop-test-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn settings_default_on_and_roundtrip() {
        let dir = temp_dir();
        let defaults = read_settings(&dir);
        assert!(defaults.launch_at_login);
        write_settings(&dir, &DesktopSettings { launch_at_login: false }).expect("write settings");
        let loaded = read_settings(&dir);
        assert!(!loaded.launch_at_login);
        let raw = fs::read_to_string(settings_path(&dir)).expect("read settings file");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("json");
        assert_eq!(parsed["launchAtLogin"], serde_json::json!(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_exec_arguments_are_quoted_for_desktop_entry() {
        assert_eq!(quote_exec("/usr/bin/jarvis"), "\"/usr/bin/jarvis\"");
        assert_eq!(quote_exec("/opt/My $App/run"), "\"/opt/My \\$App/run\"");
        assert_eq!(quote_exec("/tmp/a\"b\\c`d"), "\"/tmp/a\\\"b\\\\c\\`d\"");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_autostart_entry_matches_electron_layout() {
        let contents = autostart_contents(Path::new("/usr/local/bin/jarvis-desktop"));
        assert!(contents.starts_with("[Desktop Entry]\n"));
        assert!(contents.contains("Type=Application\n"));
        assert!(contents.contains("Name=J.A.R.V.I.S.\n"));
        assert!(contents.contains("Exec=\"/usr/local/bin/jarvis-desktop\" --hidden\n"));
        assert!(contents.contains("Terminal=false\n"));
        assert!(contents.contains("X-GNOME-Autostart-enabled=true\n"));
    }
}
