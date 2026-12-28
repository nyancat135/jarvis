//! Minimal OpenAI-compatible chat client with function calling.
//! Ported from `backend/src/services/llm.js`.
//! Works with Ollama (/v1), OpenAI, OpenRouter, LM Studio, vLLM, and similar.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::settings::LlmConfig;
use crate::util::truncate_chars;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LlmMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Value>,
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Call `{baseUrl}/chat/completions` with optional OpenAI-style tools.
pub async fn call_llm(
    messages: &[Value],
    tools: Option<&Value>,
    config: &LlmConfig,
    timeout_ms: u64,
) -> Result<LlmMessage, String> {
    let base = config.base_url.trim().trim_end_matches('/').to_string();
    if base.is_empty() {
        return Err("The LLM base URL is not set.".to_string());
    }
    if config.model.is_empty() {
        return Err("The LLM model is not set.".to_string());
    }
    let endpoint = format!("{base}/chat/completions");
    let timeout = Duration::from_millis(timeout_ms.max(1_000));

    let mut body = json!({
        "model": config.model,
        "messages": messages,
        "temperature": 0.35,
        "stream": false,
    });
    if let Some(tools) = tools {
        body["tools"] = tools.clone();
    }

    let client = reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|error| format!("Could not reach the language model: {error}"))?;
    let mut request = client
        .post(&endpoint)
        .header("Content-Type", "application/json")
        .json(&body);
    if !config.api_key.is_empty() {
        request = request.bearer_auth(&config.api_key);
    }
    if base.to_lowercase().contains("openrouter.ai") {
        request = request
            .header("HTTP-Referer", "http://localhost")
            .header("X-Title", "JARVIS Local Assistant");
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => {
            if error.is_timeout() {
                return Err("The language model did not respond in time.".to_string());
            }
            let target = if config.provider == "ollama" {
                "the local Ollama server"
            } else {
                "the configured endpoint"
            };
            return Err(format!("Could not reach the language model at {target}."));
        }
    };

    let status = response.status();
    let raw = response.text().await.unwrap_or_default();
    if !status.is_success() {
        let mut detail = raw.clone();
        if let Ok(data) = serde_json::from_str::<Value>(&raw) {
            let error_message = match data.get("error") {
                Some(Value::String(text)) => Some(text.clone()),
                Some(Value::Object(map)) => map
                    .get("message")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                _ => None,
            };
            if let Some(message) = error_message {
                detail = message;
            } else if let Some(Value::String(message)) = data.get("message") {
                detail = message.clone();
            }
        }
        let detail = truncate_chars(&collapse_ws(&detail), 200);
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err("The language model rejected the API key.".to_string());
        }
        if status.as_u16() == 404 {
            return Err(
                "The language model endpoint or model was not found. Check the base URL and model name."
                    .to_string(),
            );
        }
        let text = format!("The language model returned an error ({}). {}", status.as_u16(), detail);
        return Err(text.trim().to_string());
    }

    let data: Value = serde_json::from_str(&raw)
        .map_err(|_| "The language model returned an unreadable response.".to_string())?;
    let message = data
        .get("choices")
        .and_then(|choices| choices.get(0))
        .and_then(|choice| choice.get("message"))
        .cloned()
        .ok_or_else(|| "The language model returned no message.".to_string())?;

    let content = match message.get("content") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .map(|part| match part {
                Value::String(text) => text.clone(),
                other => other
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            })
            .collect::<Vec<_>>()
            .join(""),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let tool_calls = message
        .get("tool_calls")
        .and_then(|value| value.as_array())
        .map(|_| message["tool_calls"].clone());

    Ok(LlmMessage {
        role: "assistant".to_string(),
        content,
        tool_calls,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(base_url: &str, model: &str) -> LlmConfig {
        LlmConfig {
            provider: "openai".into(),
            base_url: base_url.into(),
            model: model.into(),
            api_key: "k".into(),
            configured: true,
        }
    }

    #[tokio::test]
    async fn rejects_missing_base_url_and_model() {
        let err = call_llm(&[], None, &config("  ", "model"), 500)
            .await
            .unwrap_err();
        assert_eq!(err, "The LLM base URL is not set.");
        let err = call_llm(&[], None, &config("http://127.0.0.1:1/v1", ""), 500)
            .await
            .unwrap_err();
        assert_eq!(err, "The LLM model is not set.");
    }

    #[tokio::test]
    async fn unreachable_provider_has_friendly_error() {
        let mut cfg = config("http://127.0.0.1:9/v1", "test-model");
        cfg.provider = "ollama".into();
        let err = call_llm(&[], None, &cfg, 1_500).await.unwrap_err();
        assert_eq!(
            err,
            "Could not reach the language model at the local Ollama server."
        );
        let mut cfg = config("http://127.0.0.1:9/v1", "test-model");
        cfg.provider = "openai".into();
        let err = call_llm(&[], None, &cfg, 1_500).await.unwrap_err();
        assert_eq!(
            err,
            "Could not reach the language model at the configured endpoint."
        );
    }
}
