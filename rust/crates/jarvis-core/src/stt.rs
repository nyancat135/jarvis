//! Local speech-to-text with Whisper (whisper.cpp via `whisper-rs`).
//!
//! Port of `backend/src/services/stt.js`. The speech model is fetched once
//! from Hugging Face into `models_dir` and works offline after that. No audio
//! leaves the PC. When the `stt` cargo feature is disabled the module still
//! compiles and reports the engine as unavailable.

use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{json, Value};

#[cfg(feature = "stt")]
use crate::util::now_iso;

const DEFAULT_MODEL: &str = "ggml-tiny.en.bin";
const MODEL_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
#[cfg(feature = "stt")]
const SAMPLE_RATE: u32 = 16000;
const MIN_MODEL_BYTES: u64 = 1_000_000;

struct SttInner {
    status: String,
    error: Option<String>,
    loaded_at: Option<String>,
    #[cfg(feature = "stt")]
    ctx: Option<std::sync::Arc<whisper_rs::WhisperContext>>,
}

/// Speech model handle. Safe to share between threads; the model is loaded
/// lazily on the first `ensure` / `transcribe` call.
#[cfg_attr(not(feature = "stt"), allow(dead_code))]
pub struct Stt {
    models_dir: PathBuf,
    engine: String,
    model_path: PathBuf,
    model_url: String,
    inner: Mutex<SttInner>,
    load_lock: tokio::sync::Mutex<()>,
}

fn model_settings(models_dir: &PathBuf) -> (String, String, PathBuf) {
    // `JARVIS_STT_MODEL` can be a whisper.cpp ggml file name (fetched from the
    // ggerganov/whisper.cpp Hugging Face repo) or a full http(s) URL.
    let override_value = std::env::var("JARVIS_STT_MODEL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let (engine, file_name, url) = match override_value {
        Some(ref value) if value.starts_with("http://") || value.starts_with("https://") => {
            let name = value
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or(DEFAULT_MODEL)
                .split('?')
                .next()
                .unwrap_or(DEFAULT_MODEL)
                .to_string();
            (value.clone(), name, value.clone())
        }
        Some(ref value) => (
            value.clone(),
            value.clone(),
            format!("{MODEL_BASE_URL}/{value}"),
        ),
        None => (
            DEFAULT_MODEL.to_string(),
            DEFAULT_MODEL.to_string(),
            format!("{MODEL_BASE_URL}/{DEFAULT_MODEL}"),
        ),
    };
    let model_path = models_dir.join(&file_name);
    (engine, url, model_path)
}

#[cfg(any(feature = "stt", test))]
fn friendly_error(raw: &str) -> String {
    let lower = raw.to_lowercase();
    let download_related = [
        "enotfound",
        "eai_again",
        "econnrefused",
        "econnreset",
        "fetch failed",
        "network",
        "etimedout",
        "timed out",
        "dns",
        "error sending request",
        "connect",
        "unable to download",
        "could not locate file",
        "unable to load",
        "not downloaded",
        "404",
        "502",
        "503",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    if download_related {
        "The local voice model is not downloaded yet. Connect to the internet once so J.A.R.V.I.S. can fetch it, then try again.".to_string()
    } else {
        let detail: String = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(180)
            .collect();
        format!("Local speech recognition could not start. {detail}").trim().to_string()
    }
}

/// Linear-interpolation resample for mono float PCM.
pub(crate) fn resample_linear(samples: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if from_rate == to_rate || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = from_rate as f64 / to_rate as f64;
    let length = std::cmp::max(1, (samples.len() as f64 / ratio).floor() as usize);
    let mut out = Vec::with_capacity(length);
    for i in 0..length {
        let pos = i as f64 * ratio;
        let a = pos.floor() as usize;
        let b = std::cmp::min(samples.len().saturating_sub(1), a + 1);
        let frac = (pos - a as f64) as f32;
        let value = if a < samples.len() {
            samples[a] + (samples[b] - samples[a]) * frac
        } else {
            0.0
        };
        out.push(value);
    }
    out
}

impl Stt {
    pub fn new(models_dir: PathBuf) -> Self {
        let (engine, model_url, model_path) = model_settings(&models_dir);

        #[cfg(feature = "stt")]
        let inner = SttInner {
            status: "idle".to_string(),
            error: None,
            loaded_at: None,
            ctx: None,
        };

        #[cfg(not(feature = "stt"))]
        let inner = SttInner {
            status: "unavailable".to_string(),
            error: Some(
                "Local speech recognition is not enabled in this build. Build with the `stt` feature, or type your command."
                    .to_string(),
            ),
            loaded_at: None,
        };

        Stt {
            models_dir,
            engine,
            model_path,
            model_url,
            inner: Mutex::new(inner),
            load_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// Same fields as `sttStatus()` in the Node backend:
    /// `{ status, engine, error, loadedAt, modelDir }`, plus the model file
    /// state used by the setup check.
    pub fn status(&self) -> Value {
        let (downloaded, bytes) = match std::fs::metadata(&self.model_path) {
            Ok(meta) => {
                let len = meta.len();
                (len >= MIN_MODEL_BYTES, len)
            }
            Err(_) => (false, 0),
        };
        let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        json!({
            "status": inner.status,
            "engine": self.engine,
            "error": inner.error,
            "loadedAt": inner.loaded_at,
            "modelDir": self.models_dir.to_string_lossy(),
            "downloaded": downloaded,
            "bytes": bytes,
        })
    }

    /// Delete the downloaded model file so the next `ensure` fetches it again.
    pub fn remove_model_file(&self) {
        let _ = std::fs::remove_file(&self.model_path);
        let _ = std::fs::remove_file(self.model_path.with_extension("download"));
    }

    /// Flip the status to `loading` synchronously so the HUD can show it
    /// before the async model download/load task is polled.
    #[cfg(feature = "stt")]
    pub(crate) fn mark_loading(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.ctx.is_none() {
            inner.status = "loading".to_string();
            inner.error = None;
        }
    }

    #[cfg(not(feature = "stt"))]
    pub(crate) fn mark_loading(&self) {}

    #[cfg(feature = "stt")]
    fn set_error(&self, raw: &str) -> String {
        let message = friendly_error(raw);
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.status = "error".to_string();
        inner.error = Some(message.clone());
        inner.loaded_at = None;
        message
    }

    /// Load the speech model once. Safe to call many times; failures can be retried.
    pub async fn ensure(&self) -> Result<(), String> {
        #[cfg(not(feature = "stt"))]
        {
            let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            return Err(inner
                .error
                .clone()
                .unwrap_or_else(|| "Local speech recognition is not available.".to_string()));
        }

        #[cfg(feature = "stt")]
        {
            {
                let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
                if inner.ctx.is_some() {
                    return Ok(());
                }
            }
            let _guard = self.load_lock.lock().await;
            {
                let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
                if inner.ctx.is_some() {
                    return Ok(());
                }
            }
            {
                let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
                inner.status = "loading".to_string();
                inner.error = None;
            }

            if let Err(error) = self.ensure_model_file().await {
                return Err(self.set_error(&error));
            }

            let path = self.model_path.clone();
            let loaded = tokio::task::spawn_blocking(move || {
                let params = whisper_rs::WhisperContextParameters::default();
                whisper_rs::WhisperContext::new_with_params(&path, params)
                    .map(std::sync::Arc::new)
                    .map_err(|error| format!("{error:?}"))
            })
            .await
            .map_err(|error| self.set_error(&format!("worker task failed: {error}")))?;

            match loaded {
                Ok(ctx) => {
                    let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
                    inner.ctx = Some(ctx);
                    inner.status = "ready".to_string();
                    inner.error = None;
                    inner.loaded_at = Some(now_iso());
                    Ok(())
                }
                Err(error) => Err(self.set_error(&error)),
            }
        }
    }

    #[cfg(feature = "stt")]
    async fn ensure_model_file(&self) -> Result<(), String> {
        if let Ok(meta) = tokio::fs::metadata(&self.model_path).await {
            if meta.len() >= MIN_MODEL_BYTES {
                return Ok(());
            }
        }
        if let Err(error) = tokio::fs::create_dir_all(&self.models_dir).await {
            return Err(format!("unable to create model folder: {error}"));
        }

        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|error| format!("unable to build download client: {error}"))?;
        let response = client
            .get(&self.model_url)
            .send()
            .await
            .map_err(|error| format!("model download failed: {error}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "unable to download {} (HTTP {})",
                self.model_url,
                response.status().as_u16()
            ));
        }

        use futures_util::StreamExt;
        use tokio::io::AsyncWriteExt;

        let temp_path = self.model_path.with_extension("download");
        let mut file = tokio::fs::File::create(&temp_path)
            .await
            .map_err(|error| format!("unable to write model file: {error}"))?;
        let mut written: u64 = 0;
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| {
                let _ = std::fs::remove_file(&temp_path);
                format!("model download interrupted: {error}")
            })?;
            file.write_all(&chunk)
                .await
                .map_err(|error| format!("unable to write model file: {error}"))?;
            written += chunk.len() as u64;
        }
        file.flush().await.map_err(|error| format!("unable to flush model file: {error}"))?;
        drop(file);
        if written < MIN_MODEL_BYTES {
            let _ = tokio::fs::remove_file(&temp_path).await;
            return Err("unable to download the speech model (file too small)".to_string());
        }
        let _ = tokio::fs::remove_file(&self.model_path).await;
        tokio::fs::rename(&temp_path, &self.model_path)
            .await
            .map_err(|error| format!("unable to save model file: {error}"))?;
        Ok(())
    }

    /// Transcribe mono float32 PCM. Returns plain text (may be empty).
    #[cfg_attr(not(feature = "stt"), allow(unused_variables))]
    pub async fn transcribe(&self, samples: Vec<f32>, sample_rate: u32) -> Result<String, String> {
        if samples.len() < 1600 {
            return Ok(String::new());
        }
        self.ensure().await?;

        #[cfg(not(feature = "stt"))]
        {
            unreachable!("ensure() always returns Err without the stt feature");
        }

        #[cfg(feature = "stt")]
        {
            let ctx = {
                let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
                inner
                    .ctx
                    .clone()
                    .ok_or_else(|| "The local speech model is not loaded yet.".to_string())?
            };
            let audio = resample_linear(&samples, sample_rate, SAMPLE_RATE);
            tokio::task::spawn_blocking(move || run_whisper(&ctx, audio))
                .await
                .map_err(|error| format!("Local speech recognition failed. {error}"))?
        }
    }
}

#[cfg(feature = "stt")]
fn run_whisper(
    ctx: &std::sync::Arc<whisper_rs::WhisperContext>,
    audio: Vec<f32>,
) -> Result<String, String> {
    use whisper_rs::{FullParams, SamplingStrategy};

    let mut state = ctx
        .create_state()
        .map_err(|error| format!("Local speech recognition could not start. {error:?}"))?;

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8) as i32;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 5 });
    params.set_n_threads(threads);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_no_context(true);
    params.set_no_timestamps(true);
    // `ggml-tiny.en.bin` is English-only; do not force a language/task here.
    state
        .full(params, &audio)
        .map_err(|error| format!("Local speech recognition failed. {error:?}"))?;

    let segments = state.full_n_segments();
    let mut pieces: Vec<String> = Vec::new();
    for index in 0..segments {
        if let Some(segment) = state.get_segment(index) {
            if let Ok(text) = segment.to_str_lossy() {
                let piece = text.trim().to_string();
                if !piece.is_empty() {
                    pieces.push(piece);
                }
            }
        }
    }
    Ok(pieces.join(" ").split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("jarvis-stt-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn status_shape_matches_node_backend() {
        let stt = Stt::new(temp_dir());
        let status = stt.status();
        assert!(status.get("status").is_some());
        assert!(status.get("engine").is_some());
        assert!(status.get("error").is_some());
        assert!(status.get("loadedAt").is_some());
        assert!(status.get("modelDir").is_some());
        #[cfg(not(feature = "stt"))]
        {
            assert_eq!(status["status"], "unavailable");
            assert!(status["error"].as_str().unwrap().contains("not enabled"));
        }
        #[cfg(feature = "stt")]
        {
            assert_eq!(status["status"], "idle");
            assert_eq!(status["engine"], "ggml-tiny.en.bin");
        }
    }

    #[test]
    fn friendly_errors_map_network_failures() {
        let message = friendly_error("error sending request: dns error");
        assert!(message.contains("not downloaded yet"), "{message}");
        let other = friendly_error("some internal failure");
        assert!(other.starts_with("Local speech recognition could not start."), "{other}");
    }

    #[test]
    fn resamples_linearly() {
        let input: Vec<f32> = (0..48000).map(|i| (i as f32 / 48000.0).sin()).collect();
        let out = resample_linear(&input, 48000, 16000);
        assert_eq!(out.len(), 16000);
        let same = resample_linear(&input[..100], 16000, 16000);
        assert_eq!(same.len(), 100);
    }

    #[tokio::test]
    async fn short_audio_returns_empty_without_loading_model() {
        let stt = Stt::new(temp_dir());
        let out = stt.transcribe(vec![0.0; 100], 16000).await.unwrap();
        assert_eq!(out, "");
    }

    #[cfg(not(feature = "stt"))]
    #[tokio::test]
    async fn missing_feature_reports_unavailable() {
        let stt = Stt::new(temp_dir());
        let error = stt.ensure().await.unwrap_err();
        assert!(error.contains("not enabled"), "{error}");
        let error = stt.transcribe(vec![0.0; 4000], 16000).await.unwrap_err();
        assert!(error.contains("not enabled"), "{error}");
    }

    /// Manual smoke test with a real model:
    /// `JARVIS_TEST_WAV=/tmp/stt-test/jfk.wav JARVIS_TEST_MODELS_DIR=/tmp/stt-test/models \
    ///   cargo test -p jarvis-core --features stt live_transcription_smoke -- --ignored --nocapture`
    #[cfg(feature = "stt")]
    #[tokio::test]
    #[ignore = "needs JARVIS_TEST_WAV and a Whisper model"]
    async fn live_transcription_smoke() {
        let raw_pcm = std::env::var("JARVIS_TEST_PCM").ok();
        let wav_path = match std::env::var("JARVIS_TEST_WAV").ok().or_else(|| raw_pcm.clone()) {
            Some(path) => path,
            None => return,
        };
        let models_dir = std::env::var("JARVIS_TEST_MODELS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| temp_dir());
        let bytes = std::fs::read(&wav_path).expect("read test audio");
        let samples: Vec<f32> = if raw_pcm.is_some() {
            // Raw 16 kHz mono signed 16-bit little-endian PCM.
            bytes
                .chunks_exact(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0)
                .collect()
        } else {
            let find_chunk = |name: &[u8; 4]| -> usize {
                bytes
                    .windows(4)
                    .position(|window| window == name)
                    .unwrap_or_else(|| panic!("missing wav chunk"))
            };
            let fmt_pos = find_chunk(b"fmt ");
            let channels = u16::from_le_bytes([bytes[fmt_pos + 10], bytes[fmt_pos + 11]]) as usize;
            let rate = u32::from_le_bytes([
                bytes[fmt_pos + 12],
                bytes[fmt_pos + 13],
                bytes[fmt_pos + 14],
                bytes[fmt_pos + 15],
            ]);
            let data_pos = find_chunk(b"data");
            let data_len = u32::from_le_bytes([
                bytes[data_pos + 4],
                bytes[data_pos + 5],
                bytes[data_pos + 6],
                bytes[data_pos + 7],
            ]) as usize;
            let payload = &bytes[data_pos + 8..(data_pos + 8 + data_len).min(bytes.len())];
            let frames: Vec<f32> = payload
                .chunks_exact(2 * channels)
                .map(|frame| {
                    let sum: f32 = frame
                        .chunks_exact(2)
                        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0)
                        .sum();
                    sum / channels as f32
                })
                .collect();
            resample_linear(&frames, rate, 16000)
        };
        let stt = Stt::new(models_dir);
        stt.ensure().await.expect("load model");
        let text = stt.transcribe(samples, 16000).await.expect("transcribe");
        println!("TRANSCRIPT: {text}");
        assert!(!text.is_empty(), "expected a transcript");
    }
}
