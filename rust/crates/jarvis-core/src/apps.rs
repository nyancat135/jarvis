//! App and game index ported from `backend/src/services/apps.js`.
//!
//! Scans Linux `.desktop` entries, Steam libraries, and Windows Start Menu
//! shortcuts, known install paths, Epic manifests, and Steam libraries.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use regex::Regex;
use serde_json::{json, Value};

use crate::db::{AppEntry, ScannedApp};
use crate::system::{compact_process_error, launch_detached, open_with_default, run_process, ProcessOutput};
use crate::{activity, Ctx};

#[derive(Clone, Debug, Default)]
struct ScanState {
    scanning: bool,
    last_scan: Option<String>,
    count: i64,
    last_error: Option<String>,
}

fn scan_state() -> &'static Mutex<ScanState> {
    static STATE: OnceLock<Mutex<ScanState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(ScanState::default()))
}

fn scan_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn snapshot() -> ScanState {
    let guard = scan_state().lock().unwrap_or_else(|p| p.into_inner());
    guard.clone()
}

/* ── Name normalization, aliases, known processes ─────────────────────────── */

fn suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\.(exe|lnk|url|app)$").unwrap())
}

fn non_alnum_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[^a-z0-9]+").unwrap())
}

fn norm(value: &str) -> String {
    let lowered = value
        .to_lowercase()
        .replace(['\u{2019}', '\''], "")
        .replace('&', " and ");
    let stripped = suffix_re().replace(&lowered, "");
    let cleaned = non_alnum_re().replace_all(&stripped, " ");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn canonical_alias(key: &str) -> Option<&'static str> {
    match key {
        "epic" | "epic games" | "epic launcher" | "epicgames" => Some("epic games launcher"),
        "chrome" | "google chrome" => Some("google chrome"),
        "vscode" | "vs code" | "code" => Some("visual studio code"),
        "explorer" | "file explorer" => Some("file explorer"),
        "edge" | "microsoft edge" => Some("microsoft edge"),
        "steam" | "steam client" => Some("steam"),
        "spotify" => Some("spotify"),
        "discord" => Some("discord"),
        "notepad" => Some("notepad"),
        "calculator" | "calc" => Some("calculator"),
        "blender" | "blender 3d" => Some("blender"),
        "fortnite" | "fortnight" => Some("fortnite"),
        "firefox" | "mozilla firefox" => Some("mozilla firefox"),
        "brave" | "brave browser" => Some("brave browser"),
        "vlc" | "vlc player" | "vlc media player" => Some("vlc media player"),
        "obs" | "obs studio" => Some("obs studio"),
        "telegram" | "telegram desktop" => Some("telegram desktop"),
        "zoom" | "zoom workplace" | "zoom meetings" => Some("zoom workplace"),
        "slack" => Some("slack"),
        "opera" | "opera browser" | "opera gx" => Some("opera"),
        "word" | "microsoft word" => Some("microsoft word"),
        "excel" | "microsoft excel" => Some("microsoft excel"),
        "powerpoint" | "microsoft powerpoint" => Some("microsoft powerpoint"),
        "minecraft" => Some("minecraft"),
        "roblox" => Some("roblox"),
        _ => None,
    }
}

fn known_process(key: &str) -> Option<&'static str> {
    match key {
        "google chrome" | "chrome" => Some("chrome.exe"),
        "microsoft edge" | "edge" => Some("msedge.exe"),
        "discord" => Some("Discord.exe"),
        "visual studio code" | "vscode" | "vs code" => Some("Code.exe"),
        "spotify" => Some("Spotify.exe"),
        "epic games launcher" | "epic" | "epic games" => Some("EpicGamesLauncher.exe"),
        "steam" => Some("steam.exe"),
        "blender" => Some("blender.exe"),
        "fortnite" => Some("FortniteLauncher.exe"),
        "mozilla firefox" | "firefox" => Some("firefox.exe"),
        "brave browser" | "brave" => Some("brave.exe"),
        "vlc media player" | "vlc" => Some("vlc.exe"),
        "obs studio" | "obs" => Some("obs64.exe"),
        "telegram desktop" | "telegram" => Some("Telegram.exe"),
        "zoom workplace" | "zoom" => Some("Zoom.exe"),
        "slack" => Some("slack.exe"),
        "opera" => Some("opera.exe"),
        "microsoft word" | "word" => Some("WINWORD.EXE"),
        "microsoft excel" | "excel" => Some("EXCEL.EXE"),
        "microsoft powerpoint" | "powerpoint" => Some("POWERPNT.EXE"),
        _ => None,
    }
}

#[allow(dead_code)]
fn split_args_string(value: &str) -> Vec<String> {
    let input = value.trim();
    if input.is_empty() {
        return Vec::new();
    }
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                args.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

/* ── Entry helper ─────────────────────────────────────────────────────────── */

struct EntryOpts<'a> {
    args: Vec<String>,
    source: &'a str,
    kind: &'a str,
    launch_type: &'a str,
    process_name: String,
    icon: String,
}

impl Default for EntryOpts<'_> {
    fn default() -> Self {
        EntryOpts {
            args: Vec::new(),
            source: "manual",
            kind: "app",
            launch_type: "path",
            process_name: String::new(),
            icon: String::new(),
        }
    }
}

fn make_entry(name: &str, target: &str, opts: EntryOpts) -> Option<ScannedApp> {
    let clean_name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean_name.is_empty() || target.is_empty() {
        return None;
    }
    Some(ScannedApp {
        name: clean_name,
        path: target.to_string(),
        args: opts.args,
        source: opts.source.to_string(),
        kind: opts.kind.to_string(),
        launch_type: opts.launch_type.to_string(),
        process_name: opts.process_name,
        icon: opts.icon,
    })
}

fn icon_of(desktop_text: &str, key: &str) -> String {
    let pattern = format!(r"(?m)^{key}=(.+)$");
    Regex::new(&pattern)
        .ok()
        .and_then(|re| re.captures(desktop_text))
        .and_then(|caps| caps.get(1).map(|m| m.as_str().trim().to_string()))
        .unwrap_or_default()
}

/* ── Directory walk ───────────────────────────────────────────────────────── */

fn walk(dir: &Path, max_depth: usize, limit: usize, filter: &dyn Fn(&str, &Path) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if dir.as_os_str().is_empty() {
        return found;
    }
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
    queue.push_back((dir.to_path_buf(), 0));
    while let Some((current, depth)) = queue.pop_front() {
        if found.len() >= limit {
            break;
        }
        let entries = match std::fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            if found.len() >= limit {
                break;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let full = current.join(&name);
            let file_type = match entry.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if file_type.is_dir() {
                if depth < max_depth && !name.starts_with('.') && name != "node_modules" {
                    queue.push_back((full, depth + 1));
                }
            } else if filter(&name, &full) {
                found.push(full);
            }
        }
    }
    found
}

/* ── Windows scanner ──────────────────────────────────────────────────────── */

#[derive(Clone, Debug, Default)]
struct ShortcutInfo {
    target: String,
    #[allow(dead_code)]
    arguments: String,
    icon: String,
}

async fn resolve_windows_shortcuts(lnk_paths: &[PathBuf]) -> HashMap<String, ShortcutInfo> {
    let mut map = HashMap::new();
    if lnk_paths.is_empty() {
        return map;
    }
    let script = [
        "$ErrorActionPreference = 'SilentlyContinue'",
        "$paths = [Console]::In.ReadToEnd() | ConvertFrom-Json",
        "$sh = New-Object -ComObject WScript.Shell",
        "$out = foreach ($p in @($paths)) { $s = $sh.CreateShortcut($p); [PSCustomObject]@{ path = $p; target = $s.TargetPath; arguments = $s.Arguments; icon = $s.IconLocation } }",
        "@($out) | ConvertTo-Json -Compress",
    ]
    .join("; ");
    let input = serde_json::to_string(&lnk_paths.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>())
        .unwrap_or_else(|_| "[]".to_string());
    let args: Vec<String> = vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script];
    let res = run_process("powershell.exe", &args, Some(&input), 25_000, &[]).await;
    if !res.ok || res.stdout.trim().is_empty() {
        return map;
    }
    let Ok(parsed) = serde_json::from_str::<Value>(res.stdout.trim()) else {
        return map;
    };
    let list: Vec<Value> = match parsed {
        Value::Array(items) => items,
        Value::Object(_) => vec![parsed],
        _ => Vec::new(),
    };
    for item in &list {
        let path = item.get("path").and_then(|v| v.as_str()).unwrap_or("");
        if path.is_empty() {
            continue;
        }
        map.insert(
            path.to_lowercase(),
            ShortcutInfo {
                target: item.get("target").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                arguments: item.get("arguments").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                icon: item.get("icon").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            },
        );
    }
    map
}

fn find_discord_exe() -> String {
    let Some(local) = std::env::var("LOCALAPPDATA").ok() else {
        return String::new();
    };
    let root = PathBuf::from(local).join("Discord");
    let Ok(entries) = std::fs::read_dir(&root) else {
        return String::new();
    };
    let mut candidates: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| e.file_name().to_string_lossy().starts_with("app-"))
        .map(|e| e.path().join("Discord.exe"))
        .filter(|p| p.is_file())
        .collect();
    candidates.sort();
    candidates.reverse();
    candidates
        .first()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

/* ── Known apps, registry, and install folder fallbacks (Windows) ─────────── */

/// Windows install folders for Steam (registry first, then the default paths).
fn steam_install_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
        use winreg::RegKey;
        for (root, path, value) in [
            (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
        ] {
            if let Ok(key) = RegKey::predef(root).open_subkey_with_flags(path, KEY_READ) {
                if let Ok(found) = key.get_value::<String, _>(value) {
                    let dir = PathBuf::from(found.replace('/', "\\"));
                    if dir.exists() && !dirs.contains(&dir) {
                        dirs.push(dir);
                    }
                }
            }
        }
    }
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
    for dir in [PathBuf::from(&pf86).join("Steam"), PathBuf::from(&pf).join("Steam")] {
        if dir.exists() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn find_blender_paths(pf: &str, pf86: &str) -> Vec<String> {
    let mut out = Vec::new();
    for base in [pf, pf86] {
        let root = PathBuf::from(base).join("Blender Foundation");
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        dirs.reverse();
        for dir in dirs {
            let exe = dir.join("blender.exe");
            if exe.is_file() {
                out.push(exe.to_string_lossy().to_string());
            }
        }
    }
    out
}

/// Friendly app name for an executable stem found in the registry.
#[cfg_attr(not(windows), allow(dead_code))]
fn friendly_exe_name(stem: &str) -> String {
    let lower = stem.to_lowercase();
    match lower.as_str() {
        "winword" => "Microsoft Word".to_string(),
        "excel" => "Microsoft Excel".to_string(),
        "powerpnt" => "Microsoft PowerPoint".to_string(),
        "outlook" => "Microsoft Outlook".to_string(),
        "onenote" => "Microsoft OneNote".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "firefox" => "Mozilla Firefox".to_string(),
        "brave" => "Brave Browser".to_string(),
        "opera" => "Opera".to_string(),
        "vlc" => "VLC media player".to_string(),
        "obs64" => "OBS Studio".to_string(),
        "code" => "Visual Studio Code".to_string(),
        "blender" => "Blender".to_string(),
        "steam" => "Steam".to_string(),
        "spotify" => "Spotify".to_string(),
        "discord" => "Discord".to_string(),
        "telegram" => "Telegram Desktop".to_string(),
        "zoom" => "Zoom Workplace".to_string(),
        "slack" => "Slack".to_string(),
        "epicgameslauncher" => "Epic Games Launcher".to_string(),
        "notepad++" => "Notepad++".to_string(),
        "qbittorrent" => "qBittorrent".to_string(),
        "gimp-3.0" | "gimp-2.10" | "gimp" => "GIMP".to_string(),
        _ => {
            let cleaned: String = lower
                .chars()
                .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { ' ' })
                .collect();
            let words: Vec<String> = cleaned
                .split_whitespace()
                .map(|word| {
                    let mut chars = word.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                        None => String::new(),
                    }
                })
                .filter(|word| !word.is_empty())
                .collect();
            if words.is_empty() {
                stem.to_string()
            } else {
                words.join(" ")
            }
        }
    }
}

/// Installed programs registered under `App Paths` in the registry. Many
/// installers register here even when no Start Menu shortcut exists.
fn registry_app_paths() -> Vec<ScannedApp> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
        use winreg::RegKey;
        let mut entries = Vec::new();
        let skip_re = Regex::new(r"(?i)unins|update|setup|helper|crash|report|elevat|repair|service|agent|notification|squirrel").unwrap();
        let roots = [
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
            (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths"),
            (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
        ];
        let mut seen_targets: HashSet<String> = HashSet::new();
        for (root, path) in roots {
            let Ok(key) = RegKey::predef(root).open_subkey_with_flags(path, KEY_READ) else { continue };
            let Ok(names) = key.enum_keys() else { continue };
            for sub_name in names.flatten().take(300) {
                let stem = sub_name
                    .trim_end_matches(".exe")
                    .trim_end_matches(".EXE")
                    .to_string();
                if stem.is_empty() || skip_re.is_match(&stem) {
                    continue;
                }
                let Ok(sub) = key.open_subkey_with_flags(&sub_name, KEY_READ) else { continue };
                let target = match sub.get_value::<String, _>("") {
                    Ok(value) => value,
                    Err(_) => continue,
                };
                let target = target.trim().trim_matches('"').to_string();
                let lower = target.to_lowercase();
                if !lower.ends_with(".exe") || !Path::new(&target).is_file() {
                    continue;
                }
                if lower.contains("\\windows\\system32\\") || lower.contains("\\windows\\syswow64\\") {
                    continue;
                }
                let exe_name = Path::new(&target)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !seen_targets.insert(exe_name.to_lowercase()) {
                    continue;
                }
                if let Some(entry) = make_entry(
                    &friendly_exe_name(&stem),
                    &target,
                    EntryOpts {
                        source: "registry",
                        process_name: exe_name,
                        ..Default::default()
                    },
                ) {
                    entries.push(entry);
                }
            }
        }
        entries
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Shallow scan of Program Files and LocalAppData\Programs for portable-style
/// installs that have no shortcut and no registry entry. Conservative: an exe
/// must share its name with the folder it sits in.
fn scan_program_dirs_win() -> Vec<ScannedApp> {
    #[cfg(windows)]
    {
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
        let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let mut roots = vec![PathBuf::from(pf), PathBuf::from(pf86)];
        if !local.is_empty() {
            roots.push(PathBuf::from(local).join("Programs"));
        }
        let skip_dir_re = Regex::new(
            r"(?i)^(windows|windowsapps|common files|internet explorer|dotnet|microsoft office|microsoft visual|microsoft\.net|reference assemblies|uninstall|temp|package cache|nodejs|python|git|cmake|llvm|java|jdk|docker|nvidia|intel|amd|realtek|windows defender|windows nt|windows mail|windows media|windows portable|msbuild|microsoft sdks|windows kits|modifiablewindowsapps|epic games|steam|google|mozilla|brave|discord|microsoft edge|obs-studio|videolan|notepad\+\+|blender foundation|programs?)$",
        )
        .unwrap();
        let skip_exe_re = Regex::new(
            r"(?i)unins|update|setup|install|helper|crash|report|elevat|repair|service|agent|vcredist|dxsetup|redist|launcher|crashpad|werfault",
        )
        .unwrap();
        let exe_filter = |name: &str, _: &Path| name.to_lowercase().ends_with(".exe") && !skip_exe_re.is_match(name);
        let mut entries = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for root in &roots {
            let Ok(read_dir) = std::fs::read_dir(root) else { continue };
            let mut dirs: Vec<PathBuf> = read_dir
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            for dir in dirs.into_iter().take(100) {
                if entries.len() >= 40 {
                    break;
                }
                let folder = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if folder.is_empty() || skip_dir_re.is_match(&folder) {
                    continue;
                }
                let folder_tokens = tokens_of(&folder);
                let Some(first) = folder_tokens.first().cloned() else { continue };
                if first.len() < 3 {
                    continue;
                }
                let folder_norm = norm(&folder);
                let exes = walk(&dir, 2, 10, &exe_filter);
                for exe in exes {
                    let Some(stem) = exe.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
                    let stem_norm = norm(&stem);
                    let stem_tokens = tokens_of(&stem);
                    let matches = stem_norm == folder_norm
                        || stem_tokens.iter().any(|token| {
                            token == &first
                                || (first.len() >= 4 && token.starts_with(&first))
                                || (token.len() >= 4 && first.starts_with(token.as_str()) && token.len() >= 4)
                        });
                    if !matches {
                        continue;
                    }
                    let key = folder_norm.clone();
                    if !seen.insert(key) {
                        break;
                    }
                    let process = exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    if let Some(entry) = make_entry(
                        &folder,
                        &exe.to_string_lossy(),
                        EntryOpts {
                            source: "installed",
                            process_name: process,
                            ..Default::default()
                        },
                    ) {
                        entries.push(entry);
                    }
                    break;
                }
            }
        }
        entries
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn known_windows_apps() -> Vec<ScannedApp> {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| {
        dirs::home_dir()
            .unwrap_or_default()
            .join("AppData")
            .join("Local")
            .to_string_lossy()
            .to_string()
    });
    let roaming = std::env::var("APPDATA").unwrap_or_else(|_| {
        dirs::home_dir()
            .unwrap_or_default()
            .join("AppData")
            .join("Roaming")
            .to_string_lossy()
            .to_string()
    });
    let join = |base: &str, parts: &[&str]| -> String {
        let mut path = PathBuf::from(base);
        for part in parts {
            path.push(part);
        }
        path.to_string_lossy().to_string()
    };
    struct Spec {
        name: String,
        paths: Vec<String>,
        process: String,
    }
    let mut specs: Vec<Spec> = Vec::new();
    let mut add = |name: &str, paths: Vec<String>, process: &str| {
        specs.push(Spec {
            name: name.to_string(),
            paths,
            process: process.to_string(),
        });
    };
    add(
        "Google Chrome",
        vec![
            join(&pf, &["Google", "Chrome", "Application", "chrome.exe"]),
            join(&pf86, &["Google", "Chrome", "Application", "chrome.exe"]),
            join(&local, &["Google", "Chrome", "Application", "chrome.exe"]),
        ],
        "chrome.exe",
    );
    add(
        "Microsoft Edge",
        vec![
            join(&pf86, &["Microsoft", "Edge", "Application", "msedge.exe"]),
            join(&pf, &["Microsoft", "Edge", "Application", "msedge.exe"]),
        ],
        "msedge.exe",
    );
    add("Discord", vec![find_discord_exe()], "Discord.exe");
    add(
        "Visual Studio Code",
        vec![
            join(&local, &["Programs", "Microsoft VS Code", "Code.exe"]),
            join(&pf, &["Microsoft VS Code", "Code.exe"]),
        ],
        "Code.exe",
    );
    add(
        "Spotify",
        vec![
            join(&roaming, &["Spotify", "Spotify.exe"]),
            join(&local, &["Microsoft", "WindowsApps", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0", "Spotify.exe"]),
        ],
        "Spotify.exe",
    );
    add(
        "Epic Games Launcher",
        vec![
            join(&pf86, &["Epic Games", "Launcher", "Portal", "Binaries", "Win32", "EpicGamesLauncher.exe"]),
            join(&pf, &["Epic Games", "Launcher", "Portal", "Binaries", "Win64", "EpicGamesLauncher.exe"]),
        ],
        "EpicGamesLauncher.exe",
    );
    let steam_exes: Vec<String> = steam_install_dirs()
        .iter()
        .map(|dir| dir.join("steam.exe").to_string_lossy().to_string())
        .collect();
    add("Steam", steam_exes, "steam.exe");
    add(
        "Mozilla Firefox",
        vec![
            join(&pf, &["Mozilla Firefox", "firefox.exe"]),
            join(&pf86, &["Mozilla Firefox", "firefox.exe"]),
        ],
        "firefox.exe",
    );
    add(
        "Brave Browser",
        vec![
            join(&pf, &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"]),
            join(&local, &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"]),
        ],
        "brave.exe",
    );
    add(
        "VLC media player",
        vec![
            join(&pf, &["VideoLAN", "VLC", "vlc.exe"]),
            join(&pf86, &["VideoLAN", "VLC", "vlc.exe"]),
        ],
        "vlc.exe",
    );
    add(
        "OBS Studio",
        vec![
            join(&pf, &["obs-studio", "bin", "64bit", "obs64.exe"]),
            join(&local, &["Programs", "obs-studio", "bin", "64bit", "obs64.exe"]),
        ],
        "obs64.exe",
    );
    add(
        "Telegram Desktop",
        vec![
            join(&roaming, &["Telegram Desktop", "Telegram.exe"]),
            join(&local, &["Programs", "Telegram Desktop", "Telegram.exe"]),
        ],
        "Telegram.exe",
    );
    add(
        "Zoom Workplace",
        vec![
            join(&roaming, &["Zoom", "bin", "Zoom.exe"]),
            join(&local, &["Programs", "Zoom", "bin", "Zoom.exe"]),
        ],
        "Zoom.exe",
    );
    add(
        "Slack",
        vec![
            join(&local, &["slack", "slack.exe"]),
            join(&local, &["Programs", "Slack", "slack.exe"]),
        ],
        "slack.exe",
    );
    add(
        "Opera",
        vec![
            join(&local, &["Programs", "Opera", "opera.exe"]),
            join(&local, &["Opera", "opera.exe"]),
        ],
        "opera.exe",
    );
    let blender_paths = find_blender_paths(&pf, &pf86);
    if !blender_paths.is_empty() {
        add("Blender", blender_paths, "blender.exe");
    }
    let fortnite_paths = vec![
        join(&pf86, &["Epic Games", "Fortnite", "FortniteGame", "Binaries", "Win64", "FortniteLauncher.exe"]),
        join(&pf, &["Epic Games", "Fortnite", "FortniteGame", "Binaries", "Win64", "FortniteLauncher.exe"]),
        join(&pf86, &["Epic Games", "Fortnite", "FortniteGame", "Binaries", "Win64", "FortniteClient-Win64-Shipping.exe"]),
        join(&pf, &["Epic Games", "Fortnite", "FortniteGame", "Binaries", "Win64", "FortniteClient-Win64-Shipping.exe"]),
    ];
    if fortnite_paths.iter().any(|p| Path::new(p).is_file()) {
        add("Fortnite", fortnite_paths, "FortniteLauncher.exe");
    }
    let mut entries = Vec::new();
    for spec in specs {
        let found = spec
            .paths
            .iter()
            .find(|p| !p.is_empty() && Path::new(p).is_file());
        if let Some(path) = found {
            let process = Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| spec.process.clone());
            if let Some(entry) = make_entry(
                &spec.name,
                path,
                EntryOpts {
                    source: "known",
                    process_name: process,
                    ..Default::default()
                },
            ) {
                entries.push(entry);
            }
        }
    }
    for (name, target, process) in [
        ("File Explorer", "explorer.exe", "explorer.exe"),
        ("Calculator", "calc.exe", "CalculatorApp.exe"),
        ("Notepad", "notepad.exe", "notepad.exe"),
    ] {
        if let Some(entry) = make_entry(
            name,
            target,
            EntryOpts {
                source: "known",
                launch_type: "command",
                process_name: process.to_string(),
                ..Default::default()
            },
        ) {
            entries.push(entry);
        }
    }
    entries
}

fn parse_epic_manifests(manifests_dir: &Path) -> Vec<ScannedApp> {
    let mut entries = Vec::new();
    let Ok(read_dir) = std::fs::read_dir(manifests_dir) else {
        return entries;
    };
    let mut files: Vec<PathBuf> = read_dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|e| e.to_string_lossy().to_lowercase() == "item").unwrap_or(false))
        .collect();
    files.sort();
    for file in files.into_iter().take(200) {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let Ok(data) = serde_json::from_str::<Value>(&text) else { continue };
        let name = data
            .get("DisplayName")
            .and_then(|v| v.as_str())
            .or_else(|| data.get("AppName").and_then(|v| v.as_str()))
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            continue;
        }
        let exe_rel = data
            .get("LaunchExecutable")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim_start_matches(['/', '\\']);
        let install_location = data.get("InstallLocation").and_then(|v| v.as_str()).unwrap_or("");
        let exe_path = if !exe_rel.is_empty() && !install_location.is_empty() {
            PathBuf::from(install_location).join(exe_rel)
        } else {
            PathBuf::new()
        };
        if !exe_path.as_os_str().is_empty() && exe_path.is_file() {
            let process = exe_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if let Some(entry) = make_entry(
                name,
                &exe_path.to_string_lossy(),
                EntryOpts {
                    source: "epic",
                    kind: "game",
                    process_name: process,
                    ..Default::default()
                },
            ) {
                entries.push(entry);
            }
        } else {
            let id = data
                .get("CatalogItemId")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| data.get("AppName").and_then(|v| v.as_str()))
                .unwrap_or("");
            if !id.is_empty() {
                if let Some(entry) = make_entry(
                    name,
                    &format!("com.epicgames.launcher://apps/{id}?action=launch&silent=true"),
                    EntryOpts {
                        source: "epic",
                        kind: "game",
                        launch_type: "uri",
                        ..Default::default()
                    },
                ) {
                    entries.push(entry);
                }
            }
        }
    }
    entries
}

fn parse_steam_libraries(steam_dir: &Path) -> Vec<ScannedApp> {
    let mut entries = Vec::new();
    if !steam_dir.exists() {
        return entries;
    }
    let mut library_dirs: Vec<PathBuf> = vec![steam_dir.to_path_buf()];
    let vdf_re = Regex::new(r#""path"\s+"([^"]+)""#).unwrap();
    for vdf in [
        steam_dir.join("steamapps").join("libraryfolders.vdf"),
        steam_dir.join("config").join("libraryfolders.vdf"),
    ] {
        if let Ok(text) = std::fs::read_to_string(&vdf) {
            for caps in vdf_re.captures_iter(&text) {
                let raw = caps
                    .get(1)
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_default()
                    .replace("\\\\", "\\")
                    .replace("\\/", "/");
                if !raw.is_empty() && Path::new(&raw).exists() && !library_dirs.iter().any(|p| p == Path::new(&raw)) {
                    library_dirs.push(PathBuf::from(raw));
                }
            }
        }
    }
    let manifest_re = Regex::new(r"(?i)^appmanifest_\d+\.acf$").unwrap();
    let appid_re = Regex::new(r#""appid"\s+"(\d+)""#).unwrap();
    let name_re = Regex::new(r#""name"\s+"([^"]+)""#).unwrap();
    let digits_re = Regex::new(r"\d+").unwrap();
    let skip_re = Regex::new(r"(?i)steamworks|proton|steam linux runtime|steamvr|redistributable|steam controller").unwrap();
    let mut seen: HashSet<String> = HashSet::new();
    for lib in &library_dirs {
        let is_steamapps = lib
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase() == "steamapps")
            .unwrap_or(false);
        let steamapps = if is_steamapps { lib.clone() } else { lib.join("steamapps") };
        let Ok(read_dir) = std::fs::read_dir(&steamapps) else { continue };
        for file in read_dir.flatten() {
            let file_name = file.file_name().to_string_lossy().to_string();
            if !manifest_re.is_match(&file_name) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(file.path()) else { continue };
            let appid = appid_re
                .captures(&text)
                .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
                .or_else(|| digits_re.find(&file_name).map(|m| m.as_str().to_string()))
                .unwrap_or_default();
            let name = name_re
                .captures(&text)
                .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
                .unwrap_or_default();
            if appid.is_empty() || name.is_empty() || skip_re.is_match(&name) || seen.contains(&appid) {
                continue;
            }
            seen.insert(appid.clone());
            if let Some(entry) = make_entry(
                &name,
                &format!("steam://rungameid/{appid}"),
                EntryOpts {
                    source: "steam",
                    kind: "game",
                    launch_type: "uri",
                    ..Default::default()
                },
            ) {
                entries.push(entry);
            }
        }
    }
    entries
}

async fn scan_windows() -> Vec<ScannedApp> {
    let mut entries = Vec::new();
    let mut start_menus: Vec<PathBuf> = Vec::new();
    if let Ok(program_data) = std::env::var("ProgramData") {
        start_menus.push(PathBuf::from(program_data).join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
    }
    if let Ok(app_data) = std::env::var("APPDATA") {
        start_menus.push(PathBuf::from(app_data).join("Microsoft").join("Windows").join("Start Menu").join("Programs"));
    }
    let shortcut_filter = |name: &str, _: &Path| {
        let lower = name.to_lowercase();
        lower.ends_with(".lnk") || lower.ends_with(".url")
    };
    let mut shortcuts: Vec<PathBuf> = Vec::new();
    for menu in &start_menus {
        shortcuts.extend(walk(menu, 5, 400, &shortcut_filter));
    }
    let exclude_re = Regex::new(r"(?i)uninstall|help|website|readme|documentation|release notes").unwrap();
    let mut filtered: Vec<PathBuf> = shortcuts
        .into_iter()
        .filter(|p| {
            let base = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            !exclude_re.is_match(&base)
        })
        .collect();
    filtered.sort();
    filtered.truncate(600);
    let resolved = resolve_windows_shortcuts(&filtered).await;
    let ext_re = Regex::new(r"(?i)\.(lnk|url)$").unwrap();
    let shortcut_suffix_re = Regex::new(r"(?i)\s*-\s*Shortcut$").unwrap();
    for lnk in &filtered {
        let base = lnk.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let name = shortcut_suffix_re.replace(&ext_re.replace(&base, ""), "").to_string();
        let info = resolved.get(&lnk.to_string_lossy().to_lowercase());
        let target = info.map(|i| i.target.clone()).unwrap_or_default();
        let target_exe = if target.to_lowercase().ends_with(".exe") { target } else { String::new() };
        let process_name = if target_exe.is_empty() {
            String::new()
        } else {
            Path::new(&target_exe)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        };
        if let Some(entry) = make_entry(
            &name,
            &lnk.to_string_lossy(),
            EntryOpts {
                source: "start_menu",
                process_name,
                icon: info.map(|i| i.icon.clone()).unwrap_or_default(),
                ..Default::default()
            },
        ) {
            entries.push(entry);
        }
    }
    entries.extend(known_windows_apps());
    entries.extend(registry_app_paths());
    entries.extend(scan_program_dirs_win());
    if let Ok(program_data) = std::env::var("ProgramData") {
        entries.extend(parse_epic_manifests(
            &PathBuf::from(program_data)
                .join("Epic")
                .join("EpicGamesLauncher")
                .join("Data")
                .join("Manifests"),
        ));
    }
    for steam in steam_install_dirs() {
        entries.extend(parse_steam_libraries(&steam));
    }
    entries
}

/* ── Linux scanner ────────────────────────────────────────────────────────── */

fn parse_desktop_exec(exec_line: &str) -> String {
    static FIELD_CODES: OnceLock<Regex> = OnceLock::new();
    static ENV_WRAPPER: OnceLock<Regex> = OnceLock::new();
    let codes = FIELD_CODES.get_or_init(|| Regex::new(r"%[fFuUdDnNickvm]").unwrap());
    let env_re = ENV_WRAPPER.get_or_init(|| Regex::new(r"^env\s+(?:[A-Za-z_][A-Za-z0-9_]*=\S*\s+)+").unwrap());
    let without_codes = codes.replace_all(exec_line, "").trim().to_string();
    env_re.replace(&without_codes, "").trim().to_string()
}

fn scan_linux() -> Vec<ScannedApp> {
    let mut entries = Vec::new();
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let dirs = vec![
        home.join(".local").join("share").join("applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        home.join(".local").join("share").join("flatpak").join("exports").join("share").join("applications"),
    ];
    let type_re = Regex::new(r"(?m)^Type=Application$").unwrap();
    let skip_re = Regex::new(r"(?m)^(NoDisplay|Hidden|Terminal)=true$").unwrap();
    let name_re = Regex::new(r"(?m)^Name=(.+)$").unwrap();
    let exec_re = Regex::new(r"(?m)^Exec=(.+)$").unwrap();
    let first_re = Regex::new(r#"^"([^"]+)"|^(\S+)"#).unwrap();
    let home_str = home.to_string_lossy().to_string();
    for dir in &dirs {
        let Ok(read_dir) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> = read_dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|e| e == "desktop").unwrap_or(false))
            .collect();
        files.sort();
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            if !type_re.is_match(&text) || skip_re.is_match(&text) {
                continue;
            }
            let name = name_re
                .captures(&text)
                .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
                .unwrap_or_default();
            let exec_raw = exec_re
                .captures(&text)
                .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
                .unwrap_or_default();
            let exec = parse_desktop_exec(&exec_raw);
            if name.is_empty() || exec.is_empty() {
                continue;
            }
            let bin = first_re
                .captures(&exec)
                .and_then(|c| c.get(1).or_else(|| c.get(2)).map(|m| m.as_str().to_string()))
                .unwrap_or_default();
            let bin = bin.rsplit('/').next().unwrap_or("").to_string();
            let source = if dir.to_string_lossy().starts_with(&home_str) { "applications" } else { "system" };
            if let Some(entry) = make_entry(
                &name,
                &exec,
                EntryOpts {
                    source,
                    launch_type: "command",
                    process_name: bin,
                    icon: icon_of(&text, "Icon"),
                    ..Default::default()
                },
            ) {
                entries.push(entry);
            }
        }
    }
    for steam in [
        home.join(".local").join("share").join("Steam"),
        home.join(".steam").join("steam"),
        home.join(".steam").join("root"),
    ] {
        if steam.exists() {
            entries.extend(parse_steam_libraries(&steam));
        }
    }
    entries
}

/* ── macOS scanner (kept for completeness; the Rust edition targets Linux/Windows) ── */

fn scan_mac() -> Vec<ScannedApp> {
    let mut entries = Vec::new();
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    for dir in [PathBuf::from("/Applications"), home.join("Applications")] {
        let Ok(read_dir) = std::fs::read_dir(&dir) else { continue };
        for item in read_dir.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if !item.file_type().map(|t| t.is_dir()).unwrap_or(false) || !name.ends_with(".app") {
                continue;
            }
            let clean = name.trim_end_matches(".app").to_string();
            if let Some(entry) = make_entry(
                &clean,
                &item.path().to_string_lossy(),
                EntryOpts {
                    source: "applications",
                    launch_type: "app",
                    ..Default::default()
                },
            ) {
                entries.push(entry);
            }
        }
    }
    let steam = home.join("Library").join("Application Support").join("Steam");
    if steam.exists() {
        entries.extend(parse_steam_libraries(&steam));
    }
    entries
}

/* ── Dedupe ───────────────────────────────────────────────────────────────── */

fn source_score(source: &str) -> i32 {
    match source {
        "known" => 100,
        "custom" => 95,
        "registry" => 90,
        "applications" => 85,
        "epic" => 75,
        "steam" => 75,
        "system" => 70,
        "start_menu" => 65,
        "installed" => 55,
        _ => 50,
    }
}

fn is_shortcut_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.ends_with(".lnk") || lower.ends_with(".url")
}

fn dedupe_apps(entries: Vec<ScannedApp>) -> Vec<ScannedApp> {
    let mut order: Vec<ScannedApp> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for entry in entries {
        let key = norm(&entry.name);
        if key.is_empty() {
            continue;
        }
        match index.get(&key) {
            None => {
                index.insert(key, order.len());
                order.push(entry);
            }
            Some(&position) => {
                let existing = &order[position];
                let new_score = source_score(&entry.source);
                let old_score = source_score(&existing.source);
                let new_direct = entry.launch_type == "path" && !is_shortcut_path(&entry.path);
                let old_direct = existing.launch_type == "path" && !is_shortcut_path(&existing.path);
                if new_score > old_score || (new_score == old_score && new_direct && !old_direct) {
                    order[position] = entry;
                }
            }
        }
    }
    let direct_exe_names: HashSet<String> = order
        .iter()
        .filter(|e| e.launch_type == "path" && e.path.to_lowercase().ends_with(".exe") && e.source != "start_menu")
        .filter_map(|e| {
            Path::new(&e.path)
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
        })
        .collect();
    order
        .into_iter()
        .filter(|entry| {
            if entry.source != "start_menu" || entry.process_name.is_empty() {
                return true;
            }
            !direct_exe_names.contains(&entry.process_name.to_lowercase())
        })
        .collect()
}

/* ── Public scanner API ───────────────────────────────────────────────────── */

/// Return scan state: `{lastScan, scanning, count, lastError}`.
pub fn get_scan_info() -> Value {
    let state = snapshot();
    json!({
        "lastScan": state.last_scan,
        "scanning": state.scanning,
        "count": state.count,
        "lastError": state.last_error
    })
}

/// Scan once at startup if the index is empty or older than 12 hours.
pub async fn initialize_app_index(ctx: &Ctx) {
    {
        let mut state = scan_state().lock().unwrap_or_else(|p| p.into_inner());
        if state.last_scan.is_none() {
            if let Some(Value::String(saved)) = ctx.db.get_state("apps_last_scan") {
                if !saved.trim().is_empty() {
                    state.last_scan = Some(saved);
                }
            }
        }
        state.count = ctx.db.count_apps();
    }
    let last = snapshot()
        .last_scan
        .and_then(|stamp| chrono::DateTime::parse_from_rfc3339(&stamp).ok())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0);
    let stale = chrono::Utc::now().timestamp_millis() - last > 12 * 60 * 60 * 1000;
    if ctx.db.count_apps() == 0 || stale {
        rescan_apps(ctx, true).await;
    }
}

/// Scan installed apps and games, store them in the index and return
/// `{ok, scanning, lastScan, count, lastError}` (plus `error` on failure).
pub async fn rescan_apps(ctx: &Ctx, silent: bool) -> Value {
    let _guard = scan_lock().lock().await;
    {
        let mut state = scan_state().lock().unwrap_or_else(|p| p.into_inner());
        state.scanning = true;
        state.last_error = None;
    }
    let raw = if cfg!(windows) {
        scan_windows().await
    } else if cfg!(target_os = "macos") {
        scan_mac()
    } else {
        scan_linux()
    };
    let entries = dedupe_apps(raw);
    let iso = crate::util::now_iso();
    let stored = ctx
        .db
        .replace_scanned_apps(&entries, &iso)
        .and_then(|_| ctx.db.set_state("apps_last_scan", &json!(iso)));
    match stored {
        Ok(()) => {
            let count = ctx.db.count_apps();
            {
                let mut state = scan_state().lock().unwrap_or_else(|p| p.into_inner());
                state.scanning = false;
                state.last_scan = Some(iso.clone());
                state.count = count;
                state.last_error = None;
            }
            if !silent {
                activity::log_activity(
                    ctx,
                    "app",
                    "App index updated",
                    &format!("{count} apps and games indexed on this PC"),
                    "ok",
                );
            }
            json!({
                "ok": true,
                "scanning": false,
                "lastScan": iso,
                "count": count,
                "lastError": Value::Null
            })
        }
        Err(error) => {
            let message = error.to_string();
            let count = ctx.db.count_apps();
            {
                let mut state = scan_state().lock().unwrap_or_else(|p| p.into_inner());
                state.scanning = false;
                state.last_error = Some(message.clone());
                state.count = count;
            }
            activity::log_activity(ctx, "app", "App scan failed", &message, "error");
            let last_scan = snapshot().last_scan;
            json!({
                "ok": false,
                "scanning": false,
                "lastScan": last_scan,
                "count": count,
                "lastError": message,
                "error": message
            })
        }
    }
}

/* ── App matching and launching ───────────────────────────────────────────── */

/// Singularize a simple English plural so "blenders" matches "Blender".
fn singular(token: &str) -> String {
    let len = token.len();
    if len > 4 && token.ends_with("ies") {
        format!("{}y", &token[..len - 3])
    } else if len > 4
        && token.ends_with("es")
        && (token.ends_with("ses") || token.ends_with("xes") || token.ends_with("zes") || token.ends_with("ches") || token.ends_with("shes"))
    {
        token[..len - 2].to_string()
    } else if len > 3 && token.ends_with('s') && !token.ends_with("ss") {
        token[..len - 1].to_string()
    } else {
        token.to_string()
    }
}

fn tokens_of(value: &str) -> Vec<String> {
    norm(value)
        .split_whitespace()
        .map(singular)
        .filter(|token| !token.is_empty())
        .collect()
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        current[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            current[j] = (prev[j] + 1)
                .min(current[j - 1] + 1)
                .min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut current);
    }
    prev[b.len()]
}

/// Compare two normalized singular tokens, allowing common speech variations.
fn tokens_match(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if short.len() >= 4 && long.starts_with(short) {
        let rest = &long[short.len()..];
        if rest.chars().all(|ch| ch.is_ascii_digit()) || rest.len() <= 2 {
            return true;
        }
    }
    if short.len() >= 4 && long.ends_with(short) {
        return true;
    }
    short.len() >= 5 && edit_distance(a, b) <= 1
}

fn score_target(app_name: &str, target: &str) -> i32 {
    let n = norm(app_name);
    let key = norm(target);
    if n.is_empty() || key.is_empty() {
        return 0;
    }
    if n == key {
        return 100;
    }
    if n.starts_with(&key) {
        return 75;
    }
    if n.contains(&key) {
        return 55;
    }
    let q = tokens_of(target);
    let n_tokens = tokens_of(app_name);
    if q.is_empty() || n_tokens.is_empty() {
        return 0;
    }
    let matched = q
        .iter()
        .filter(|qt| n_tokens.iter().any(|nt| tokens_match(qt, nt)))
        .count();
    if matched == q.len() {
        return if q.len() == 1 {
            68
        } else {
            48 + matched as i32
        };
    }
    if q.len() == 1 && matched == 1 {
        return 60;
    }
    0
}

/// Find the best indexed app for a spoken name. Matches exact names, aliases,
/// plurals ("blenders" -> Blender), small typos and partial names.
pub fn find_app(ctx: &Ctx, query: &str) -> Option<AppEntry> {
    let raw = query.trim();
    let key = norm(raw);
    if key.chars().count() < 2 {
        return None;
    }
    let apps = ctx.db.list_apps("", "").unwrap_or_default();
    if apps.is_empty() {
        return None;
    }
    let singular_key = tokens_of(raw).join(" ");
    let canonical = canonical_alias(&key).or_else(|| canonical_alias(&singular_key));
    let mut targets: Vec<String> = vec![key, singular_key];
    if let Some(alias) = canonical {
        targets.push(alias.to_string());
    }
    let mut best: Option<AppEntry> = None;
    let mut best_score = 0;
    for app in apps {
        let mut score = targets
            .iter()
            .map(|target| score_target(&app.name, target))
            .max()
            .unwrap_or(0);
        if raw.eq_ignore_ascii_case("epic games") && app.name.to_lowercase().contains("launcher") {
            score += 20;
        }
        if score > best_score {
            best = Some(app);
            best_score = score;
        }
    }
    if best_score >= 45 {
        best
    } else {
        None
    }
}

fn launch_resolved(app: &AppEntry) -> Result<(), String> {
    let args: Vec<String> = app.args.clone();
    let path = Path::new(&app.path);
    let cwd: Option<PathBuf> = if app.launch_type == "path" && path.is_absolute() {
        path.parent().filter(|p| p.exists()).map(|p| p.to_path_buf())
    } else {
        None
    };
    #[cfg(windows)]
    {
        if app.launch_type == "command" {
            return launch_detached(&app.path, &args, cwd.as_deref());
        }
        // URLs schemes (steam://, com.epicgames.launcher://), Start Menu
        // shortcuts (.lnk/.url) and packaged apps go through ShellExecuteEx.
        if app.launch_type == "uri" || app.launch_type == "app" {
            return open_with_default(&app.path);
        }
        let lower = app.path.to_lowercase();
        if lower.ends_with(".lnk") || lower.ends_with(".url") {
            return open_with_default(&app.path);
        }
        return launch_detached(&app.path, &args, cwd.as_deref());
    }

    #[cfg(target_os = "macos")]
    {
        if app.launch_type == "app" {
            return launch_detached("open", &["-a".to_string(), app.path.clone()], None);
        }
        if app.launch_type == "uri" {
            return open_with_default(&app.path);
        }
        if app.launch_type == "command" {
            return launch_detached("/bin/sh", &["-c".to_string(), app.path.clone()], None);
        }
        if app.path.to_lowercase().ends_with(".app") {
            return launch_detached("open", &["-a".to_string(), app.path.clone()], None);
        }
        return launch_detached(&app.path, &args, cwd.as_deref());
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if app.launch_type == "uri" {
            return open_with_default(&app.path);
        }
        if app.launch_type == "command" {
            return launch_detached("/bin/sh", &["-c".to_string(), app.path.clone()], None);
        }
        if app.path.to_lowercase().ends_with(".desktop") {
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            return launch_detached("gtk-launch", &[stem], None);
        }
        if app.launch_type == "path" && path.exists() && path.is_dir() {
            return open_with_default(&app.path);
        }
        launch_detached(&app.path, &args, cwd.as_deref())
    }
}

/// Launch the best matching app. Returns `{ok, app?, speech, error?, notFound?}`.
pub async fn launch_app(ctx: &Ctx, query: &str) -> Value {
    let mut app = find_app(ctx, query);
    if app.is_none() {
        rescan_apps(ctx, true).await;
        app = find_app(ctx, query);
    }
    let label = if query.trim().is_empty() { "that app".to_string() } else { query.trim().to_string() };
    let Some(mut app) = app else {
        let detail = format!("No indexed app or game matches \"{label}\"");
        activity::log_activity(ctx, "app", &format!("Could not open {label}"), &detail, "error");
        return json!({
            "ok": false,
            "notFound": true,
            "speech": format!("I couldn't find {label} in the app index, sir. You can add it under Settings, Shortcuts."),
            "error": detail
        });
    };
    let mut result = launch_resolved(&app);
    if let Err(error) = &result {
        let missing = error.contains("No such file")
            || error.contains("os error 2")
            || error.contains("ENOENT")
            || error.contains("cannot find the file");
        if missing {
            // The index can be stale after an app update or move: rescan once and retry.
            rescan_apps(ctx, true).await;
            if let Some(retry) = find_app(ctx, query) {
                if (retry.id != app.id || retry.path != app.path) && launch_resolved(&retry).is_ok() {
                    app = retry;
                    result = Ok(());
                }
            }
        }
    }
    match result {
        Ok(()) => {
            if !app.process_name.is_empty() && app.process_name.to_lowercase() != "explorer.exe" {
                crate::system::focus_process_window(&app.process_name, 1800);
            }
            let _ = ctx.db.record_app_launch(app.id);
            let is_game = app.kind == "game";
            activity::log_activity_meta(
                ctx,
                "app",
                &format!("{} {}", if is_game { "Launched" } else { "Opened" }, app.name),
                &format!("{} · {}", if is_game { "Game" } else { "Application" }, app.source.replace('_', " ")),
                "ok",
                json!({ "appId": app.id, "name": app.name }),
            );
            json!({
                "ok": true,
                "app": { "id": app.id, "name": app.name, "kind": app.kind, "source": app.source },
                "speech": if is_game {
                    format!("Launching {} now, sir.", app.name)
                } else {
                    format!("Opening {} now, sir.", app.name)
                }
            })
        }
        Err(error) => {
            let friendly = if error.contains("No such file") || error.contains("os error 2") || error.contains("ENOENT") {
                "The indexed executable is no longer in place.".to_string()
            } else {
                error
            };
            activity::log_activity(ctx, "app", &format!("Could not open {}", app.name), &friendly, "error");
            json!({
                "ok": false,
                "app": { "id": app.id, "name": app.name },
                "speech": format!("I couldn't open {}, sir. {}", app.name, friendly),
                "error": friendly
            })
        }
    }
}

/// Close a running app by process name. Returns `{ok, speech, error?}`.
pub async fn close_app(ctx: &Ctx, query: &str) -> Value {
    let app = find_app(ctx, query);
    let label = app
        .as_ref()
        .map(|a| a.name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| query.trim().to_string());
    let key = norm(query);
    let guessed = known_process(&key)
        .or_else(|| canonical_alias(&key).and_then(known_process))
        .unwrap_or("");
    let process_name = app
        .as_ref()
        .map(|a| a.process_name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| guessed.to_string());
    if let Some(found) = &app {
        if cfg!(windows) && found.name.to_lowercase().contains("file explorer") {
            return json!({
                "ok": false,
                "speech": "File Explorer is part of the Windows shell, sir. I'd rather leave it running."
            });
        }
    }
    if app.is_none() && guessed.is_empty() {
        activity::log_activity(ctx, "app", &format!("Could not close {label}"), "App not in index", "error");
        return json!({ "ok": false, "speech": format!("I couldn't find {label} in the app index, sir.") });
    }
    if process_name.is_empty() {
        activity::log_activity(
            ctx,
            "app",
            &format!("Could not close {label}"),
            "No process name is known for this shortcut",
            "error",
        );
        return json!({ "ok": false, "speech": format!("I can't safely identify the process for {label}, sir.") });
    }

    let safe_unix = Regex::new(r"^[A-Za-z0-9_. +-]+$").unwrap();
    let safe_win = Regex::new(r"^[A-Za-z0-9_. -]+$").unwrap();
    let result: Result<ProcessOutput, String> = {
        #[cfg(windows)]
        {
            let image = if process_name.to_lowercase().ends_with(".exe") {
                process_name.clone()
            } else {
                format!("{process_name}.exe")
            };
            if !safe_win.is_match(&image) {
                Err("Unsafe process name".to_string())
            } else {
                let args: Vec<String> = vec!["/IM".into(), image, "/F".into()];
                Ok(run_process("taskkill.exe", &args, None, 8000, &[]).await)
            }
        }
        #[cfg(not(windows))]
        {
            let _ = &safe_win;
            if !safe_unix.is_match(&process_name) {
                Err("Unsafe process name".to_string())
            } else {
                let args: Vec<String> = vec!["-x".into(), process_name.clone()];
                Ok(run_process("pkill", &args, None, 5000, &[]).await)
            }
        }
    };
    match result {
        Ok(res) if res.ok => {
            activity::log_activity(ctx, "app", &format!("Closed {label}"), "Process ended", "ok");
            json!({ "ok": true, "speech": format!("Closed {label}, sir.") })
        }
        Ok(res) => {
            let text = format!("{} {} {}", res.stderr, res.stdout, res.error).to_lowercase();
            let not_running_re = Regex::new(r"not found|no process|not running|no matching|could not be found").unwrap();
            let not_running = not_running_re.is_match(&text) || res.code == 1;
            let detail = if not_running {
                "No matching process is running".to_string()
            } else {
                compact_process_error(&res)
            };
            activity::log_activity(ctx, "app", &format!("Could not close {label}"), &detail, "error");
            json!({
                "ok": false,
                "speech": if not_running {
                    format!("{label} doesn't appear to be running, sir.")
                } else {
                    format!("I couldn't close {label}, sir. {detail}")
                }
            })
        }
        Err(error) => {
            activity::log_activity(ctx, "app", &format!("Could not close {label}"), &error, "error");
            json!({ "ok": false, "speech": format!("I couldn't close {label}, sir. {error}") })
        }
    }
}

/// List indexed apps for a voice reply and the HUD tool result.
/// Returns `{apps, total, speech}` (the JS function's object result).
pub fn list_apps_for_speech(ctx: &Ctx, query: &str, kind: &str) -> Value {
    let apps = ctx.db.list_apps(query, kind).unwrap_or_default();
    activity::log_activity(
        ctx,
        "app",
        "App index viewed",
        &format!(
            "{} {} matched{}",
            apps.len(),
            if kind == "game" { "games" } else { "apps and games" },
            if query.is_empty() { String::new() } else { format!(" \"{query}\"") }
        ),
        "info",
    );
    let speech = if apps.is_empty() {
        if !query.is_empty() {
            format!("I didn't find any indexed app matching {query}, sir.")
        } else {
            "My app index is empty, sir. Open Settings, Shortcuts, and rescan the PC.".to_string()
        }
    } else {
        let names: Vec<String> = apps.iter().take(6).map(|a| a.name.clone()).collect();
        let more = if apps.len() > names.len() { ", and more." } else { "." };
        format!(
            "I have {} {} indexed, sir. {}{}",
            apps.len(),
            if kind == "game" { "games" } else { "apps and games" },
            names.join(", "),
            more
        )
    };
    let listed: Vec<Value> = apps
        .iter()
        .take(40)
        .map(|a| serde_json::to_value(a).unwrap_or(Value::Null))
        .collect();
    json!({ "apps": listed, "total": apps.len(), "speech": speech })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx(tag: &str) -> Ctx {
        let dir = std::env::temp_dir().join(format!("jarvis-apps-test-{tag}-{}", uuid::Uuid::new_v4()));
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

    fn entry(name: &str, path: &str, source: &str, launch_type: &str, process_name: &str) -> ScannedApp {
        ScannedApp {
            name: name.into(),
            path: path.into(),
            args: vec![],
            source: source.into(),
            kind: "app".into(),
            launch_type: launch_type.into(),
            process_name: process_name.into(),
            icon: String::new(),
        }
    }

    #[test]
    fn norm_and_aliases_match_js() {
        assert_eq!(norm("Epic Games Launcher.exe"), "epic games launcher");
        assert_eq!(norm("  Epic Games Launcher.exe "), "epic games launcher exe");
        assert_eq!(norm("Google Chrome.lnk"), "google chrome");
        assert_eq!(norm("Counter-Strike 2 & More"), "counter strike 2 and more");
        assert_eq!(norm("!!!"), "");
        assert_eq!(canonical_alias("vscode"), Some("visual studio code"));
        assert_eq!(canonical_alias("calc"), Some("calculator"));
        assert_eq!(canonical_alias("unknown"), None);
        assert_eq!(known_process("chrome"), Some("chrome.exe"));
        assert_eq!(known_process("discord"), Some("Discord.exe"));
    }

    #[test]
    fn split_args_string_handles_quotes() {
        assert_eq!(split_args_string(""), Vec::<String>::new());
        assert_eq!(split_args_string("--flag value"), vec!["--flag", "value"]);
        assert_eq!(
            split_args_string("--name \"My App\" 'single quoted' plain"),
            vec!["--name", "My App", "single quoted", "plain"]
        );
        assert_eq!(split_args_string("\"unterminated arg"), vec!["unterminated arg"]);
    }

    #[test]
    fn parse_desktop_exec_strips_field_codes_and_env() {
        assert_eq!(parse_desktop_exec("firefox %u"), "firefox");
        assert_eq!(
            parse_desktop_exec("env BAMF_DESKTOP_FILE_HINT=/var/lib/snapd/desktop/applications/x.desktop /snap/bin/code --unity-launch %F"),
            "/snap/bin/code --unity-launch"
        );
        assert_eq!(parse_desktop_exec("\"/opt/My App/bin/app\" --flag %U"), "\"/opt/My App/bin/app\" --flag");
        assert_eq!(parse_desktop_exec("   "), "");
    }

    #[test]
    fn dedupe_prefers_known_and_direct_binaries() {
        let entries = vec![
            entry("Google Chrome", "/home/u/.local/share/applications/chrome.desktop", "start_menu", "path", "chrome"),
            entry("Chrome", "/usr/bin/google-chrome", "system", "command", "google-chrome"),
            entry("Google Chrome", "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", "known", "path", "chrome.exe"),
            entry("Steam", "steam://rungameid/123", "steam", "uri", ""),
            entry("Steam", "steam://rungameid/456", "steam", "uri", ""),
        ];
        let result = dedupe_apps(entries);
        let chrome = result.iter().find(|e| norm(&e.name) == "google chrome").unwrap();
        assert_eq!(chrome.source, "known");
        assert_eq!(result.iter().filter(|e| norm(&e.name) == "steam").count(), 1);
    }

    #[test]
    fn steam_manifests_parse_game_names() {
        let dir = std::env::temp_dir().join(format!("jarvis-steam-test-{}", uuid::Uuid::new_v4()));
        let steamapps = dir.join("steamapps");
        std::fs::create_dir_all(&steamapps).unwrap();
        std::fs::write(
            steamapps.join("appmanifest_440.acf"),
            "\"AppState\" { \"appid\" \"440\" \"name\" \"Team Fortress 2\" \"StateFlags\" \"4\" }",
        )
        .unwrap();
        std::fs::write(
            steamapps.join("appmanifest_999.acf"),
            "\"AppState\" { \"appid\" \"999\" \"name\" \"Proton 9.0\" }",
        )
        .unwrap();
        let entries = parse_steam_libraries(&dir);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "Team Fortress 2");
        assert_eq!(entries[0].path, "steam://rungameid/440");
        assert_eq!(entries[0].launch_type, "uri");
        assert_eq!(entries[0].kind, "game");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_app_uses_aliases_and_scoring() {
        let ctx = test_ctx("find");
        let entries = vec![
            entry("Google Chrome", "/usr/bin/google-chrome", "system", "command", "google-chrome"),
            entry("Epic Games Launcher", "/usr/bin/epic", "system", "command", "epic"),
            entry("Epic Adventure", "/usr/bin/adventure", "steam", "uri", ""),
            entry("Visual Studio Code", "/usr/bin/code", "system", "command", "code"),
        ];
        ctx.db.replace_scanned_apps(&entries, "2026-01-01T00:00:00.000Z").unwrap();
        assert_eq!(find_app(&ctx, "chrome").unwrap().name, "Google Chrome");
        assert_eq!(find_app(&ctx, "vs code").unwrap().name, "Visual Studio Code");
        assert_eq!(find_app(&ctx, "visual studio").unwrap().name, "Visual Studio Code");
        assert_eq!(find_app(&ctx, "epic games").unwrap().name, "Epic Games Launcher");
        assert_eq!(find_app(&ctx, "epic launcher").unwrap().name, "Epic Games Launcher");
        assert!(find_app(&ctx, "nonexistent app").is_none());
        assert!(find_app(&ctx, "  ").is_none());
    }

    #[test]
    fn find_app_handles_plurals_typos_and_new_aliases() {
        let ctx = test_ctx("fuzzy");
        let entries = vec![
            entry("Blender", "C:\\Program Files\\Blender Foundation\\Blender 4.2\\blender.exe", "known", "path", "blender.exe"),
            entry("Fortnite", "C:\\Program Files\\Epic Games\\Fortnite\\FortniteLauncher.exe", "known", "path", "FortniteLauncher.exe"),
            entry("Steam", "C:\\Program Files (x86)\\Steam\\steam.exe", "known", "path", "steam.exe"),
            entry("OBS Studio", "C:\\Program Files\\obs-studio\\bin\\64bit\\obs64.exe", "known", "path", "obs64.exe"),
            entry("VLC media player", "C:\\Program Files\\VideoLAN\\VLC\\vlc.exe", "known", "path", "vlc.exe"),
            entry("Team Fortress 2", "steam://rungameid/440", "steam", "uri", ""),
        ];
        ctx.db.replace_scanned_apps(&entries, "2026-01-01T00:00:00.000Z").unwrap();
        assert_eq!(find_app(&ctx, "blenders").unwrap().name, "Blender");
        assert_eq!(find_app(&ctx, "Blender").unwrap().name, "Blender");
        assert_eq!(find_app(&ctx, "blendr").unwrap().name, "Blender");
        assert_eq!(find_app(&ctx, "fortnites").unwrap().name, "Fortnite");
        assert_eq!(find_app(&ctx, "steam").unwrap().name, "Steam");
        assert_eq!(find_app(&ctx, "obs").unwrap().name, "OBS Studio");
        assert_eq!(find_app(&ctx, "vlc").unwrap().name, "VLC media player");
        assert_eq!(find_app(&ctx, "team fortress").unwrap().name, "Team Fortress 2");
        assert!(find_app(&ctx, "photoshop").is_none());
        assert_eq!(norm("Assassin's Creed"), "assassins creed");
        assert_eq!(singular("blenders"), "blender");
        assert_eq!(singular("fortnites"), "fortnite");
        assert_eq!(singular("stories"), "story");
        assert_eq!(singular("class"), "class");
        assert!(tokens_match("blender", "blenders"));
        assert!(tokens_match("fortnite", "fortnite"));
        assert!(!tokens_match("fortnite", "forza"));
    }

    #[test]
    fn list_apps_for_speech_and_scan_info_shapes() {
        let ctx = test_ctx("speech");
        let mut game = entry("Hollow Knight", "steam://rungameid/367520", "steam", "uri", "");
        game.kind = "game".into();
        let entries = vec![
            entry("Firefox", "/usr/bin/firefox", "system", "command", "firefox"),
            game,
        ];
        ctx.db.replace_scanned_apps(&entries, "2026-01-01T00:00:00.000Z").unwrap();
        let all = list_apps_for_speech(&ctx, "", "");
        assert_eq!(all["total"], 2);
        assert_eq!(all["apps"].as_array().unwrap().len(), 2);
        assert!(all["speech"].as_str().unwrap().contains("I have 2 apps and games indexed"));
        let games = list_apps_for_speech(&ctx, "", "game");
        assert_eq!(games["total"], 1);
        assert!(games["speech"].as_str().unwrap().contains("1 games"));
        let none = list_apps_for_speech(&ctx, "zzz", "app");
        assert!(none["speech"].as_str().unwrap().contains("I didn't find any indexed app matching zzz, sir."));

        let info = get_scan_info();
        for key in ["lastScan", "scanning", "count", "lastError"] {
            assert!(info.get(key).is_some(), "missing {key}");
        }
    }

    #[tokio::test]
    async fn launch_unknown_app_reports_not_found_without_rescan_side_effects() {
        let ctx = test_ctx("launch");
        let result = launch_app(&ctx, "definitely-not-installed-xyz").await;
        assert_eq!(result["ok"], false);
        assert_eq!(result["notFound"], true);
        assert!(result["speech"].as_str().unwrap().contains("I couldn't find definitely-not-installed-xyz"));
        let activities = ctx.db.list_activities(10).unwrap();
        assert!(activities.iter().any(|a| a.title == "Could not open definitely-not-installed-xyz"));
    }

    #[tokio::test]
    async fn close_unknown_app_reports_not_found() {
        let ctx = test_ctx("close");
        let result = close_app(&ctx, "definitely-not-installed-xyz").await;
        assert_eq!(result["ok"], false);
        assert!(result["speech"].as_str().unwrap().contains("I couldn't find definitely-not-installed-xyz"));
        let guessed = close_app(&ctx, "chrome").await;
        assert_eq!(guessed["ok"], false); // no Chrome running in the test sandbox; speech is the not-running message
    }
}
