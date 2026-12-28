/**
 * Minimal OpenAI-compatible chat client with function calling.
 * Works with Ollama (/v1), OpenAI, OpenRouter, LM Studio, vLLM, and similar.
 */
export async function callLlm(messages, tools, llmConfig, { timeoutMs = 90_000 } = {}) {
  const base = String(llmConfig.baseUrl || '').replace(/\/+$/, '');
  if (!base) throw new Error('The LLM base URL is not set.');
  if (!llmConfig.model) throw new Error('The LLM model is not set.');
  const endpoint = `${base}/chat/completions`;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(new Error('LLM timeout')), timeoutMs);
  const headers = { 'Content-Type': 'application/json' };
  if (llmConfig.apiKey) headers.Authorization = `Bearer ${llmConfig.apiKey}`;
  if (/openrouter\.ai/i.test(base)) {
    headers['HTTP-Referer'] = 'http://localhost';
    headers['X-Title'] = 'JARVIS Local Assistant';
  }

  const body = {
    model: llmConfig.model,
    messages,
    tools,
    temperature: 0.35,
    stream: false,
  };

  let response;
  try {
    response = await fetch(endpoint, {
      method: 'POST',
      headers,
      body: JSON.stringify(body),
      signal: controller.signal,
    });
  } catch (error) {
    clearTimeout(timer);
    const aborted = error?.name === 'AbortError';
    throw new Error(
      aborted
        ? 'The language model did not respond in time.'
        : `Could not reach the language model at ${llmConfig.provider === 'ollama' ? 'the local Ollama server' : 'the configured endpoint'}.`
    );
  }
  clearTimeout(timer);

  let raw = '';
  try {
    raw = await response.text();
  } catch {
    // Ignore body read error.
  }
  if (!response.ok) {
    let detail = raw;
    try {
      const data = JSON.parse(raw);
      detail = data.error?.message || data.error || data.message || raw;
    } catch {
      // Keep raw text.
    }
    detail = String(detail || '').replace(/\s+/g, ' ').slice(0, 200);
    if (response.status === 401 || response.status === 403) {
      throw new Error('The language model rejected the API key.');
    }
    if (response.status === 404) {
      throw new Error('The language model endpoint or model was not found. Check the base URL and model name.');
    }
    throw new Error(`The language model returned an error (${response.status}). ${detail}`.trim());
  }

  let data;
  try {
    data = JSON.parse(raw);
  } catch {
    throw new Error('The language model returned an unreadable response.');
  }
  const message = data.choices?.[0]?.message;
  if (!message) throw new Error('The language model returned no message.');
  let content = message.content ?? '';
  if (Array.isArray(content)) {
    content = content.map((part) => (typeof part === 'string' ? part : part?.text || '')).join('');
  }
  return {
    role: 'assistant',
    content: String(content || ''),
    tool_calls: Array.isArray(message.tool_calls) ? message.tool_calls : undefined,
  };
}
