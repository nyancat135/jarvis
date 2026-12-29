//! Local system voice output (Windows SAPI through PowerShell).
//!
//! This is the last fallback for the desktop HUD: when Fish Audio is not
//! configured and the embedded WebView has no usable browser speech voice,
//! the reply is spoken through the installed Windows speech voice on the
//! default audio device.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::text::{sanitize_spoken_text, truncate_speech};

const MAX_LOCAL_TTS_CHARS: usize = 6000;

#[derive(Debug)]
pub struct LocalTtsError {
    pub status: u16,
    pub code: &'static str,
    pub error: String,
}

impl LocalTtsError {
    fn new(status: u16, code: &'static str, error: impl Into<String>) -> Self {
        LocalTtsError {
            status,
            code,
            error: error.into(),
        }
    }
}

/// Pick a safe two-part language tag such as `en-US` or `en-GB`.
pub fn normalize_lang(input: &str) -> String {
    let raw = input.trim().to_ascii_lowercase().replace('_', "-");
    let mut parts = raw.split('-');
    let first = parts.next().unwrap_or("");
    let second = parts.next().unwrap_or("");
    let valid = |part: &str, len: usize| part.len() == len && part.chars().all(|c| c.is_ascii_alphabetic());
    if valid(first, 2) && valid(second, 2) {
        format!("{}-{}", first.to_ascii_lowercase(), second.to_ascii_uppercase())
    } else {
        "en-US".to_string()
    }
}

/// PowerShell script that speaks the stdin text on the default audio device.
/// The language is inserted only after `normalize_lang` validation.
pub fn speech_script(lang: &str) -> String {
    let want = normalize_lang(lang);
    format!(
        r#"$ErrorActionPreference = 'Stop'
try {{
  [Console]::InputEncoding = New-Object System.Text.UTF8Encoding($false)
  Add-Type -AssemblyName System.Speech
  $s = New-Object System.Speech.Synthesis.SpeechSynthesizer
  $voices = @($s.GetInstalledVoices() | Where-Object {{ $_.Enabled }})
  if ($voices.Count -eq 0) {{
    [Console]::Error.WriteLine('No Windows speech voice is installed. Open Windows Settings, Time and language, Speech, and add an English voice.')
    exit 3
  }}
  $want = '{want}'
  $pick = $voices | Where-Object {{ $_.VoiceInfo.Culture.Name -eq $want }} | Select-Object -First 1
  if (-not $pick) {{ $pick = $voices | Where-Object {{ $_.VoiceInfo.Culture.Name -like 'en-*' }} | Select-Object -First 1 }}
  if (-not $pick) {{ $pick = $voices | Select-Object -First 1 }}
  $s.SelectVoice($pick.VoiceInfo.Name)
  $s.SetOutputToDefaultAudioDevice()
  $s.Rate = 1
  $s.Volume = 100
  $text = [Console]::In.ReadToEnd()
  if ($text -and $text.Trim().Length -gt 0) {{ $s.Speak($text) }}
  $s.Dispose()
}} catch {{
  [Console]::Error.WriteLine($_.Exception.Message)
  exit 4
}}"#
    )
}

#[derive(Default)]
struct Inner {
    running: Mutex<Option<Running>>,
    generation: AtomicU64,
    speaking: AtomicBool,
    last_error: Mutex<Option<String>>,
}

struct Running {
    #[cfg(windows)]
    child: std::process::Child,
    generation: u64,
}

/// Shared handle for the single local speech process.
#[derive(Clone, Default)]
pub struct LocalTts {
    inner: Arc<Inner>,
}

impl LocalTts {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn available() -> bool {
        cfg!(windows)
    }

    pub fn is_speaking(&self) -> bool {
        self.inner.speaking.load(Ordering::SeqCst)
    }

    pub fn last_error(&self) -> Option<String> {
        self.inner.last_error.lock().ok().and_then(|guard| guard.clone())
    }

    pub fn status(&self) -> Value {
        json!({
            "available": Self::available(),
            "speaking": self.is_speaking(),
            "engine": "sapi",
            "error": self.last_error(),
        })
    }

    /// Speak `text` on the default audio device. Returns once the voice process
    /// has started; `is_speaking` stays true until the voice finishes or
    /// `stop` is called.
    pub fn speak(&self, text: &str, lang: &str) -> Result<Value, LocalTtsError> {
        let clean = truncate_speech(&sanitize_spoken_text(text), MAX_LOCAL_TTS_CHARS);
        if clean.trim().is_empty() {
            return Err(LocalTtsError::new(400, "empty_text", "There is no text to speak."));
        }
        let normalized = normalize_lang(lang);
        if !cfg!(windows) {
            return Err(LocalTtsError::new(
                501,
                "unsupported",
                "The system voice is only available in the Windows desktop app.",
            ));
        }
        #[cfg(windows)]
        {
            self.play_windows(&clean, &normalized)?;
            Ok(json!({
                "ok": true,
                "provider": "local",
                "lang": normalized,
            }))
        }
        #[cfg(not(windows))]
        {
            let _ = normalized;
            Err(LocalTtsError::new(
                501,
                "unsupported",
                "The system voice is only available in the Windows desktop app.",
            ))
        }
    }

    #[cfg(windows)]
    fn play_windows(&self, text: &str, lang: &str) -> Result<(), LocalTtsError> {
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};

        self.stop();
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = speech_script(lang);
        let mut child = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script.as_str(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|error| {
                LocalTtsError::new(
                    500,
                    "local_tts_failed",
                    format!("Could not start the Windows speech voice: {error}"),
                )
            })?;

        if let Some(mut stdin) = child.stdin.take() {
            if let Err(error) = stdin.write_all(text.as_bytes()) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(LocalTtsError::new(
                    500,
                    "local_tts_failed",
                    format!("Could not send text to the Windows speech voice: {error}"),
                ));
            }
        }

        let gen = self.inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut guard) = self.inner.last_error.lock() {
            *guard = None;
        }
        let stderr = child.stderr.take();
        if let Ok(mut guard) = self.inner.running.lock() {
            *guard = Some(Running { child, generation: gen });
        }
        self.inner.speaking.store(true, Ordering::SeqCst);

        let inner = self.inner.clone();
        std::thread::spawn(move || {
            use std::io::Read;
            let mut stderr = stderr;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(35));
                let exited = {
                    let mut guard = match inner.running.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    match guard.as_mut() {
                        Some(run) if run.generation == gen => match run.child.try_wait() {
                            Ok(Some(status)) => Some(status.success()),
                            Ok(None) => None,
                            Err(_) => Some(false),
                        },
                        _ => return,
                    }
                };
                let Some(ok) = exited else { continue };
                let mut err_text = String::new();
                if let Some(handle) = stderr.as_mut() {
                    let _ = handle.read_to_string(&mut err_text);
                }
                let mut guard = match inner.running.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                if guard.as_ref().map(|run| run.generation) == Some(gen) {
                    *guard = None;
                    drop(guard);
                    if ok {
                        if let Ok(mut slot) = inner.last_error.lock() {
                            *slot = None;
                        }
                    } else {
                        let message = err_text
                            .lines()
                            .rev()
                            .map(str::trim)
                            .find(|line| !line.is_empty())
                            .unwrap_or("The Windows system voice stopped before it could speak.")
                            .to_string();
                        if let Ok(mut slot) = inner.last_error.lock() {
                            *slot = Some(message);
                        }
                    }
                    inner.speaking.store(false, Ordering::SeqCst);
                }
                return;
            }
        });
        Ok(())
    }

    /// Stop the current voice process immediately. Returns true if one was
    /// running.
    pub fn stop(&self) -> bool {
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        let running = match self.inner.running.lock() {
            Ok(mut guard) => guard.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        self.inner.speaking.store(false, Ordering::SeqCst);
        let Some(mut running) = running else {
            return false;
        };
        #[cfg(windows)]
        {
            let _ = running.child.kill();
            let _ = running.child.wait();
        }
        #[cfg(not(windows))]
        {
            let _ = running.generation;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_lang_accepts_en_us_and_en_gb() {
        assert_eq!(normalize_lang("en-US"), "en-US");
        assert_eq!(normalize_lang("en_GB"), "en-GB");
        assert_eq!(normalize_lang(" en-gb "), "en-GB");
    }

    #[test]
    fn normalize_lang_rejects_injection() {
        assert_eq!(normalize_lang("en-US'; Remove-Item C:\\"), "en-US");
        assert_eq!(normalize_lang(""), "en-US");
        assert_eq!(normalize_lang("english"), "en-US");
    }

    #[test]
    fn speech_script_selects_requested_language_and_default_device() {
        let script = speech_script("en-GB");
        assert!(script.contains("$want = 'en-GB'"));
        assert!(script.contains("System.Speech.Synthesis.SpeechSynthesizer"));
        assert!(script.contains("SetOutputToDefaultAudioDevice"));
        assert!(script.contains("GetInstalledVoices"));
        assert!(script.contains("en-*"));
    }

    #[test]
    fn empty_text_is_rejected() {
        let tts = LocalTts::new();
        let error = tts.speak("   ", "en-US").unwrap_err();
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "empty_text");
    }

    #[test]
    fn stop_without_speech_is_safe() {
        let tts = LocalTts::new();
        assert!(!tts.stop());
        assert!(!tts.is_speaking());
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_reports_unsupported() {
        let tts = LocalTts::new();
        let error = tts.speak("Hello sir", "en-US").unwrap_err();
        assert_eq!(error.status, 501);
        assert_eq!(error.code, "unsupported");
        assert_eq!(tts.status()["available"], false);
    }
}
