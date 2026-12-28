//! Global push-to-talk hotkeys (hold to talk) for the Rust desktop shell.
//!
//! Mirrors the parsing rules of `desktop/lib/shortcut.js` and uses `rdev` to
//! watch global key press/release events, so holding the hotkey records in any
//! application while the HUD is hidden or unfocused. If the native hook cannot
//! start (for example a Wayland session without XWayland), the mode reports
//! `unavailable` instead of crashing the app.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, RwLock};
use std::thread;
use std::time::Duration;

use jarvis_core::voice::VoiceService;
use rdev::{Event, EventType, Key};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeySpec {
    pub key: String,
    pub mods: Mods,
}

/// Parse strings such as `Ctrl+Shift+Space`, `Alt+F9` or `CommandOrControl+K`.
pub fn parse_hotkey(text: &str) -> HotkeySpec {
    let raw = if text.trim().is_empty() { "Ctrl+Shift+Space" } else { text };
    let mut mods = Mods::default();
    let mut key = String::from("space");
    for part in raw.split('+').map(|piece| piece.trim()).filter(|piece| !piece.is_empty()) {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => mods.ctrl = true,
            "shift" => mods.shift = true,
            "alt" | "option" => mods.alt = true,
            "meta" | "cmd" | "command" | "win" | "windows" | "super" => mods.meta = true,
            other => key = canonical_key(other),
        }
    }
    HotkeySpec { key, mods }
}

/// Normalize key names to one canonical lowercase token (same aliases as shortcut.js).
pub fn canonical_key(lower: &str) -> String {
    let mapped = match lower {
        "spacebar" => "space",
        "return" => "enter",
        "esc" => "escape",
        "del" => "delete",
        "up" | "arrowup" => "up",
        "down" | "arrowdown" => "down",
        "left" | "arrowleft" => "left",
        "right" | "arrowright" => "right",
        "`" => "backquote",
        "-" => "minus",
        "=" => "equal",
        "[" => "bracketleft",
        "]" => "bracketright",
        "\\" => "backslash",
        ";" => "semicolon",
        "'" => "quote",
        "," => "comma",
        "." => "period",
        "/" => "slash",
        " " => "space",
        other => other,
    };
    mapped.to_string()
}

/// Map an rdev key to the canonical token used by `parse_hotkey`.
pub fn rdev_key_token(key: &Key) -> Option<&'static str> {
    Some(match key {
        Key::Space => "space",
        Key::Return => "enter",
        Key::Tab => "tab",
        Key::Escape => "escape",
        Key::Backspace => "backspace",
        Key::Delete => "delete",
        Key::Insert => "insert",
        Key::Home => "home",
        Key::End => "end",
        Key::PageUp => "pageup",
        Key::PageDown => "pagedown",
        Key::UpArrow => "up",
        Key::DownArrow => "down",
        Key::LeftArrow => "left",
        Key::RightArrow => "right",
        Key::F1 => "f1",
        Key::F2 => "f2",
        Key::F3 => "f3",
        Key::F4 => "f4",
        Key::F5 => "f5",
        Key::F6 => "f6",
        Key::F7 => "f7",
        Key::F8 => "f8",
        Key::F9 => "f9",
        Key::F10 => "f10",
        Key::F11 => "f11",
        Key::F12 => "f12",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::Kp0 => "numpad0",
        Key::Kp1 => "numpad1",
        Key::Kp2 => "numpad2",
        Key::Kp3 => "numpad3",
        Key::Kp4 => "numpad4",
        Key::Kp5 => "numpad5",
        Key::Kp6 => "numpad6",
        Key::Kp7 => "numpad7",
        Key::Kp8 => "numpad8",
        Key::Kp9 => "numpad9",
        Key::BackQuote => "backquote",
        Key::Minus => "minus",
        Key::Equal => "equal",
        Key::LeftBracket => "bracketleft",
        Key::RightBracket => "bracketright",
        Key::SemiColon => "semicolon",
        Key::Quote => "quote",
        Key::BackSlash => "backslash",
        Key::Comma => "comma",
        Key::Dot => "period",
        Key::Slash => "slash",
        Key::KeyA => "a",
        Key::KeyB => "b",
        Key::KeyC => "c",
        Key::KeyD => "d",
        Key::KeyE => "e",
        Key::KeyF => "f",
        Key::KeyG => "g",
        Key::KeyH => "h",
        Key::KeyI => "i",
        Key::KeyJ => "j",
        Key::KeyK => "k",
        Key::KeyL => "l",
        Key::KeyM => "m",
        Key::KeyN => "n",
        Key::KeyO => "o",
        Key::KeyP => "p",
        Key::KeyQ => "q",
        Key::KeyR => "r",
        Key::KeyS => "s",
        Key::KeyT => "t",
        Key::KeyU => "u",
        Key::KeyV => "v",
        Key::KeyW => "w",
        Key::KeyX => "x",
        Key::KeyY => "y",
        Key::KeyZ => "z",
        _ => return None,
    })
}

pub fn is_modifier_key(key: &Key) -> bool {
    matches!(
        key,
        Key::ControlLeft | Key::ControlRight | Key::ShiftLeft | Key::ShiftRight | Key::Alt | Key::AltGr | Key::MetaLeft | Key::MetaRight
    )
}

fn apply_modifier(mods: &mut Mods, key: &Key, down: bool) {
    match key {
        Key::ControlLeft | Key::ControlRight => mods.ctrl = down,
        Key::ShiftLeft | Key::ShiftRight => mods.shift = down,
        Key::Alt | Key::AltGr => mods.alt = down,
        Key::MetaLeft | Key::MetaRight => mods.meta = down,
        _ => {}
    }
}

/// True when `key` pressed with the held `mods` matches the hotkey exactly.
pub fn matches_keydown(spec: &HotkeySpec, mods: Mods, key: &Key) -> bool {
    if is_modifier_key(key) {
        return false;
    }
    match rdev_key_token(key) {
        Some(token) => token == spec.key && mods == spec.mods,
        None => false,
    }
}

/// Releasing the trigger key or one of the required modifiers ends push-to-talk.
pub fn is_trigger_release(spec: &HotkeySpec, key: &Key) -> bool {
    if let Some(token) = rdev_key_token(key) {
        if token == spec.key {
            return true;
        }
    }
    match key {
        Key::ControlLeft | Key::ControlRight => spec.mods.ctrl,
        Key::ShiftLeft | Key::ShiftRight => spec.mods.shift,
        Key::Alt | Key::AltGr => spec.mods.alt,
        Key::MetaLeft | Key::MetaRight => spec.mods.meta,
        _ => false,
    }
}

#[derive(Clone)]
pub struct HotkeyHandle {
    spec: Arc<RwLock<HotkeySpec>>,
    active: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

impl HotkeyHandle {
    /// Swap the hotkey while the listener is running.
    pub fn set_hotkey(&self, hotkey: &str) {
        match self.spec.write() {
            Ok(mut guard) => *guard = parse_hotkey(hotkey),
            Err(poisoned) => *poisoned.into_inner() = parse_hotkey(hotkey),
        }
    }

    /// `hold` when the global keyboard listener is active, otherwise `unavailable`.
    pub fn mode(&self) -> String {
        if self.running.load(Ordering::SeqCst) && !self.stop.load(Ordering::SeqCst) {
            "hold".to_string()
        } else {
            "unavailable".to_string()
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    /// End an active hold without waiting for the key release.
    pub fn release(&self, voice: &VoiceService) {
        if self.active.swap(false, Ordering::SeqCst) {
            voice.set_ptt(false);
        }
    }

    /// Stop reacting to keys and release push-to-talk if it was held.
    pub fn stop(&self, voice: &VoiceService) {
        self.stop.store(true, Ordering::SeqCst);
        self.running.store(false, Ordering::SeqCst);
        self.release(voice);
    }
}

/// Start the global keyboard listener thread for hold-to-talk.
/// `rt` is the backend Tokio runtime handle: `VoiceService::set_ptt` spawns
/// timers, so it must run inside a Tokio runtime context.
pub fn start_listener(voice: Arc<VoiceService>, rt: tokio::runtime::Handle, initial_hotkey: &str) -> HotkeyHandle {
    let handle = HotkeyHandle {
        spec: Arc::new(RwLock::new(parse_hotkey(initial_hotkey))),
        active: Arc::new(AtomicBool::new(false)),
        stop: Arc::new(AtomicBool::new(false)),
        running: Arc::new(AtomicBool::new(false)),
    };
    let spec = handle.spec.clone();
    let active = handle.active.clone();
    let stop = handle.stop.clone();
    let running = handle.running.clone();
    let (tx, rx) = mpsc::channel::<String>();

    let spawned = thread::Builder::new()
        .name("jarvis-hotkey".to_string())
        .spawn(move || {
            let mut mods = Mods::default();
            let callback = move |event: Event| {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                let spec_now = match spec.read() {
                    Ok(guard) => guard.clone(),
                    Err(poisoned) => poisoned.into_inner().clone(),
                };
                match event.event_type {
                    EventType::KeyPress(key) => {
                        if is_modifier_key(&key) {
                            apply_modifier(&mut mods, &key, true);
                            return;
                        }
                        if active.load(Ordering::SeqCst) {
                            return;
                        }
                        if matches_keydown(&spec_now, mods, &key) && !active.swap(true, Ordering::SeqCst) {
                            let _runtime = rt.enter();
                            let _ = voice.set_ptt(true);
                        }
                    }
                    EventType::KeyRelease(key) => {
                        if active.load(Ordering::SeqCst)
                            && is_trigger_release(&spec_now, &key)
                            && active.swap(false, Ordering::SeqCst)
                        {
                            let _runtime = rt.enter();
                            let _ = voice.set_ptt(false);
                        }
                        if is_modifier_key(&key) {
                            apply_modifier(&mut mods, &key, false);
                        }
                    }
                    _ => {}
                }
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || rdev::listen(callback)));
            let reason = match result {
                Ok(Ok(())) => "keyboard listener stopped".to_string(),
                Ok(Err(error)) => format!("global keyboard hook failed: {error:?}"),
                Err(_) => "global keyboard hook panicked".to_string(),
            };
            running.store(false, Ordering::SeqCst);
            let _ = tx.send(reason);
        });

    if spawned.is_err() {
        eprintln!("[desktop] push-to-talk unavailable: could not start the hotkey thread");
        return handle;
    }
    // rdev::listen returns only on failure; if it stays quiet for a moment, the hook is live.
    match rx.recv_timeout(Duration::from_millis(700)) {
        Ok(reason) => {
            eprintln!("[desktop] push-to-talk unavailable: {reason}");
        }
        Err(_) => {
            handle.running.store(true, Ordering::SeqCst);
            eprintln!("[desktop] global hold-to-talk hook started");
        }
    }
    handle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_and_common_hotkeys() {
        let default_spec = parse_hotkey("");
        assert_eq!(default_spec.key, "space");
        assert!(default_spec.mods.ctrl && default_spec.mods.shift && !default_spec.mods.alt && !default_spec.mods.meta);

        let alt_f9 = parse_hotkey("Alt+F9");
        assert_eq!(alt_f9.key, "f9");
        assert!(alt_f9.mods.alt && !alt_f9.mods.ctrl && !alt_f9.mods.shift && !alt_f9.mods.meta);

        let cmd = parse_hotkey("CommandOrControl+Shift+K");
        assert_eq!(cmd.key, "k");
        assert_eq!(
            cmd.mods,
            Mods { ctrl: true, shift: true, alt: false, meta: false }
        );

        let meta = parse_hotkey("Win+Spacebar");
        assert_eq!(meta.key, "space");
        assert!(meta.mods.meta);
    }

    #[test]
    fn normalizes_key_aliases_like_shortcut_js() {
        assert_eq!(canonical_key("esc"), "escape");
        assert_eq!(canonical_key("return"), "enter");
        assert_eq!(canonical_key("arrowup"), "up");
        assert_eq!(canonical_key("`"), "backquote");
        assert_eq!(canonical_key("/"), "slash");
        assert_eq!(canonical_key("spacebar"), "space");
        assert_eq!(canonical_key("z"), "z");
    }

    #[test]
    fn matches_exact_modifiers_and_trigger_keys() {
        let spec = parse_hotkey("Ctrl+Shift+Space");
        let ctrl_shift = Mods { ctrl: true, shift: true, alt: false, meta: false };
        assert!(matches_keydown(&spec, ctrl_shift, &Key::Space));
        assert!(!matches_keydown(&spec, ctrl_shift, &Key::Tab));
        assert!(!matches_keydown(&spec, Mods { ctrl: true, ..Default::default() }, &Key::Space));
        assert!(!matches_keydown(&spec, Mods { ctrl: true, shift: true, alt: true, meta: false }, &Key::Space));
        // Modifier keys themselves never start push-to-talk.
        assert!(!matches_keydown(&spec, Mods::default(), &Key::ShiftLeft));
    }

    #[test]
    fn release_of_trigger_or_required_modifier_ends_hold() {
        let spec = parse_hotkey("Ctrl+Shift+Space");
        assert!(is_trigger_release(&spec, &Key::Space));
        assert!(is_trigger_release(&spec, &Key::ControlLeft));
        assert!(is_trigger_release(&spec, &Key::ShiftRight));
        assert!(!is_trigger_release(&spec, &Key::Alt));
        assert!(!is_trigger_release(&spec, &Key::KeyA));

        let alt_f9 = parse_hotkey("Alt+F9");
        assert!(is_trigger_release(&alt_f9, &Key::F9));
        assert!(is_trigger_release(&alt_f9, &Key::Alt));
        assert!(is_trigger_release(&alt_f9, &Key::AltGr));
        assert!(!is_trigger_release(&alt_f9, &Key::ControlLeft));
    }

    #[test]
    fn maps_rdev_keys_to_canonical_tokens() {
        assert_eq!(rdev_key_token(&Key::Space), Some("space"));
        assert_eq!(rdev_key_token(&Key::Return), Some("enter"));
        assert_eq!(rdev_key_token(&Key::F9), Some("f9"));
        assert_eq!(rdev_key_token(&Key::KeyA), Some("a"));
        assert_eq!(rdev_key_token(&Key::Num0), Some("0"));
        assert_eq!(rdev_key_token(&Key::Kp7), Some("numpad7"));
        assert_eq!(rdev_key_token(&Key::BackQuote), Some("backquote"));
        assert_eq!(rdev_key_token(&Key::SemiColon), Some("semicolon"));
    }
}
