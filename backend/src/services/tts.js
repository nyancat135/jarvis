import { randomUUID } from 'node:crypto';
import { Readable, Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { getFullSettings } from '../settings.js';
import { logActivity } from '../activity.js';
import { sanitizeSpokenText, splitSpeechParts, truncateSpeech } from '../text.js';

const FISH_TTS_URL = process.env.FISH_API_URL || 'https://api.fish.audio/v1/tts';
const sessions = new Map();
const SESSION_TTL_MS = 2 * 60 * 1000;
const FINISHED_TTL_MS = 60 * 1000;
// Fish Audio returns response headers only when the first audio is ready.
// s3-pro-free runs at balanced latency and often needs 15–25 s for a short
// sentence (longer text takes longer), so keep this well above that or the
// free model fails with a false fish_timeout. Paid s3-pro answers in < 1 s.
const HEADER_TIMEOUT_MS = Number(process.env.FISH_TIMEOUT_MS) > 0 ? Number(process.env.FISH_TIMEOUT_MS) : 90_000;

export function ttsStatus() {
  const settings = getFullSettings();
  return {
    configured: !!settings.fishApiKey,
    enabled: !!settings.ttsEnabled,
    provider: 'fish-audio',
    streaming: true,
    model: settings.fishModel || 's3-pro-free',
    voiceId: settings.fishVoiceId || '',
    keySource: settings.fishApiKey ? 'configured' : null,
  };
}

function parseFishError(text) {
  try {
    const data = JSON.parse(text);
    return String(data.message || data.detail || data.error || text || '').trim();
  } catch {
    return String(text || '').trim();
  }
}

function fishErrorForStatus(status, detail, { fishCode = '', requiredScope = '' } = {}) {
  if (status === 403 && fishCode === 'insufficient_scope') {
    const scope = requiredScope || 'tts:write';
    return {
      status: 502,
      code: 'fish_scope',
      error: `Fish Audio key is valid but lacks the ${scope} permission. Add ${scope} to the key at fish.audio → API keys, or use a Classic key.`,
    };
  }
  if (status === 401) {
    return { status: 502, code: 'fish_auth', error: 'Fish Audio rejected the API key. Check the key in Settings or .env.' };
  }
  if (status === 402) {
    if (fishCode === 'api_key_spend_limit_exceeded') {
      return {
        status: 502,
        code: 'fish_spend_limit',
        error: 'Fish Audio key reached its spend limit. Raise or reset the limit at fish.audio → API keys.',
      };
    }
    return {
      status: 502,
      code: 'fish_credit',
      error: 'Fish Audio credit is exhausted for this account. On a zero balance, use the free s3-pro-free model.',
    };
  }
  if (status === 403) {
    return {
      status: 502,
      code: 'fish_forbidden',
      error: 'Fish Audio denied this request (403). Check the key permissions at fish.audio → API keys.',
    };
  }
  if (status === 429) {
    const busy = fishCode === 'concurrency_exceeded';
    return {
      status: 502,
      code: 'fish_rate_limit',
      error: busy
        ? 'Fish Audio is busy for this account (concurrency limit). Try again in a moment.'
        : 'Fish Audio is rate limiting requests. Try again in a moment.',
    };
  }
  if (status === 400 || status === 404 || status === 422) {
    return {
      status: 502,
      code: 'fish_request',
      error: `Fish Audio could not synthesize that voice request. ${detail.slice(0, 200)}`.trim(),
    };
  }
  return {
    status: 502,
    code: 'fish_upstream',
    error: `Fish Audio returned an error (${status}). ${detail.slice(0, 160)}`.trim(),
  };
}

function voiceError(result) {
  logActivity({
    type: 'voice',
    title: 'Fish Audio unavailable',
    detail: result.error,
    status: 'error',
    meta: { code: result.code, ...(result.meta || {}) },
  });
  return result;
}

function abortParts(parts) {
  for (const part of parts || []) {
    part.cancelled = true;
    if (part.timer) {
      clearTimeout(part.timer);
      part.timer = null;
    }
    try {
      part.controller?.abort();
    } catch {
      // Ignore.
    }
    try {
      part.stream?.destroy();
    } catch {
      // Ignore.
    }
  }
}

function abortSession(session) {
  if (!session) return;
  session.closed = true;
  abortParts(session.parts);
  sessions.delete(session.id);
}

/**
 * Strip leading ID3v2 tags from an MP3 part. Each Fish Audio response starts
 * with its own tag; later parts must join the previous MP3 frames without it.
 * Bytes pass through as they arrive once the tag is skipped.
 */
function createId3Stripper() {
  let pending = Buffer.alloc(0);
  let dropBytes = 0;
  let done = false;
  return new Transform({
    transform(chunk, _encoding, callback) {
      if (done) {
        callback(null, chunk);
        return;
      }
      let data = chunk;
      const out = [];
      try {
        if (dropBytes > 0) {
          const drop = Math.min(dropBytes, data.length);
          dropBytes -= drop;
          data = data.subarray(drop);
          if (!data.length) {
            callback();
            return;
          }
        }
        if (pending.length) {
          data = Buffer.concat([pending, data]);
          pending = Buffer.alloc(0);
        }
        while (data.length > 0) {
          if (data.length < 3) {
            pending = Buffer.from(data);
            break;
          }
          if (data.subarray(0, 3).toString('latin1') !== 'ID3') {
            done = true;
            out.push(data);
            break;
          }
          if (data.length < 10) {
            pending = Buffer.from(data);
            break;
          }
          const flags = data[5];
          const size = ((data[6] & 0x7f) << 21) | ((data[7] & 0x7f) << 14) | ((data[8] & 0x7f) << 7) | (data[9] & 0x7f);
          const total = 10 + size + (flags & 0x10 ? 10 : 0);
          if (total > 16 * 1024 * 1024) {
            done = true;
            out.push(data);
            break;
          }
          if (data.length >= total) {
            data = data.subarray(total);
            continue;
          }
          dropBytes = total - data.length;
          data = Buffer.alloc(0);
        }
        callback(null, out.length ? Buffer.concat(out) : undefined);
      } catch (error) {
        callback(error);
      }
    },
    flush(callback) {
      if (pending.length && !done) callback(null, pending);
      else callback();
      pending = Buffer.alloc(0);
    },
  });
}

/**
 * Start one Fish Audio request for one text part. Resolves when response
 * headers arrive (or on error); the body stream is read later in order.
 */
async function fetchFishPart(part, settings, model, voiceId) {
  const controller = new AbortController();
  part.controller = controller;
  const timer = setTimeout(() => controller.abort(new Error('Fish Audio header timeout')), HEADER_TIMEOUT_MS);
  part.timer = timer;

  // Important Fish Audio details:
  // - The model goes in the `model` header. Unknown names silently bill as s3-pro.
  // - `reference_id` selects the voice model.
  // - `latency: "low"` minimizes time to first audio on s3-pro; s3-pro-free runs balanced.
  // - s3-pro-free only accepts prosody speed 1, so prosody is omitted.
  const payload = {
    text: part.text,
    format: 'mp3',
    mp3_bitrate: 128,
    latency: 'low',
    normalize: true,
  };
  if (voiceId) payload.reference_id = voiceId;

  try {
    const upstream = await fetch(FISH_TTS_URL, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${settings.fishApiKey}`,
        'Content-Type': 'application/json',
        Accept: 'audio/mpeg',
        model,
      },
      body: JSON.stringify(payload),
      signal: controller.signal,
    });
    clearTimeout(timer);
    part.timer = null;
    if (!upstream.ok) {
      let raw = '';
      try {
        raw = await upstream.text();
      } catch {
        // Ignore body read failure.
      }
      const detail = parseFishError(raw);
      const fishCode = String(upstream.headers.get('x-fish-error-code') || '');
      const requiredScope = String(upstream.headers.get('x-fish-required-scope') || '');
      part.error = {
        ...fishErrorForStatus(upstream.status, detail, { fishCode, requiredScope }),
        detail,
        meta: { fishCode: fishCode || undefined, requiredScope: requiredScope || undefined },
      };
      return;
    }
    if (!upstream.body) {
      part.error = { status: 502, code: 'fish_empty_stream', error: 'Fish Audio returned an empty audio stream.' };
      return;
    }
    part.stream = Readable.fromWeb(upstream.body);
    part.stream.on('error', () => {
      // Errors are handled by the stream pipeline in consumeSpeechSession.
    });
  } catch (error) {
    clearTimeout(timer);
    part.timer = null;
    if (part.cancelled) return;
    const timedOut = error?.name === 'AbortError' || /timeout/i.test(error?.message || '');
    part.error = timedOut
      ? { status: 504, code: 'fish_timeout', error: 'Fish Audio did not respond in time.' }
      : { status: 502, code: 'fish_network', error: 'Could not reach Fish Audio. Check the internet connection.' };
  }
}

/**
 * Start a Fish Audio streaming synthesis session.
 * Long text is split into parts that are all requested at once; the response
 * waits only for the first (short) part, so audio starts sooner and the later
 * parts are already synthesizing while it plays. A single continuous MP3
 * stream is served at /api/tts/stream/:id.
 */
export async function createSpeechSession({ text, messageId = null } = {}) {
  const settings = getFullSettings();
  if (!settings.ttsEnabled) {
    return { ok: false, status: 400, code: 'tts_disabled', error: 'Voice replies are turned off in Settings.' };
  }
  const spoken = truncateSpeech(sanitizeSpokenText(text), 2200);
  if (!spoken) {
    return { ok: false, status: 400, code: 'empty_text', error: 'There is no text to speak.' };
  }
  if (!settings.fishApiKey) {
    return voiceError({
      ok: false,
      status: 503,
      code: 'fish_key_missing',
      error: 'Fish Audio API key is missing. Add FISH_API_KEY to .env, or enter it in Settings, Voice.',
    });
  }

  const model = settings.fishModel || 's3-pro-free';
  const voiceId = settings.fishVoiceId || '';
  const partTexts = splitSpeechParts(spoken);
  const parts = partTexts.map((partText, index) => {
    const part = { index, text: partText, controller: null, timer: null, stream: null, error: null, cancelled: false, done: false };
    part.ready = fetchFishPart(part, settings, model, voiceId);
    return part;
  });

  // Wait only for the first part. The others are already in flight.
  await parts[0].ready;
  if (parts[0].error) {
    const error = parts[0].error;
    abortParts(parts);
    return voiceError({ ok: false, ...error, meta: error.meta });
  }

  const id = randomUUID();
  const session = {
    id,
    parts,
    model,
    messageId,
    used: false,
    closed: false,
    createdAt: Date.now(),
    finishedAt: null,
    failure: null,
    state: 'ready',
    bytes: 0,
  };
  sessions.set(id, session);

  logActivity({
    type: 'voice',
    title: 'Voice stream ready',
    detail: `Fish Audio · ${model} · ${parts.length > 1 ? `${parts.length} parts · ` : ''}streaming MP3`,
    status: 'info',
    meta: { sessionId: id, model, parts: parts.length },
  });

  return {
    ok: true,
    session: {
      id,
      streamUrl: `/api/tts/stream/${id}`,
      format: 'mp3',
      provider: 'fish-audio',
      model,
      partCount: parts.length,
      parts: parts.map((part) => ({ index: part.index, text: part.text })),
    },
  };
}

export function cancelSpeechSession(id) {
  const session = sessions.get(id);
  if (!session) return false;
  abortSession(session);
  return true;
}

/** Playback status for a session, used by the HUD to detect a failed later part. */
export function getSpeechSessionStatus(id) {
  const session = sessions.get(id);
  if (!session) return null;
  return {
    id,
    state: session.closed ? 'aborted' : session.state || 'ready',
    partCount: session.parts.length,
    failedAt: session.failure ? session.failure.index : null,
    error: session.failure ? session.failure.error : null,
  };
}

/**
 * Pipe a prepared session into an HTTP response. One session = one playback.
 * Parts are joined in order into one MP3 stream; ID3 tags of later parts are
 * removed so playback is continuous. Closing the response (barge-in, skip,
 * tab close) aborts every Fish Audio request that belongs to the session.
 */
export async function consumeSpeechSession(id, req, res) {
  const session = sessions.get(id);
  if (!session) {
    res.status(404).json({ error: 'Voice stream not found or expired.', code: 'stream_not_found' });
    return;
  }
  if (session.used) {
    res.status(409).json({ error: 'This voice stream was already played.', code: 'stream_used' });
    return;
  }
  session.used = true;
  session.state = 'streaming';
  res.status(200);
  res.setHeader('Content-Type', 'audio/mpeg');
  res.setHeader('Cache-Control', 'no-store, no-cache, must-revalidate');
  res.setHeader('X-Content-Type-Options', 'nosniff');
  res.setHeader('X-Voice-Provider', 'fish-audio');
  res.setHeader('X-Voice-Model', session.model);
  res.setHeader('X-Voice-Parts', String(session.parts.length));
  res.setHeader('Connection', 'keep-alive');
  if (res.socket) res.socket.setNoDelay(true);
  res.flushHeaders();

  let finished = false;
  const onClose = () => {
    if (!res.writableEnded && !finished) abortSession(session);
  };
  req.on('close', onClose);
  res.on('close', onClose);

  let failure = null;
  try {
    for (const part of session.parts) {
      await part.ready;
      if (session.closed) break;
      if (part.error) {
        failure = { index: part.index, code: part.error.code || 'fish_upstream', error: part.error.error || 'Fish Audio is unavailable.' };
        break;
      }
      if (!part.stream) {
        failure = { index: part.index, code: 'fish_empty_stream', error: 'Fish Audio returned an empty audio stream.' };
        break;
      }
      part.stream.on('data', (chunk) => {
        session.bytes += chunk.length;
      });
      try {
        if (part.index === 0) await pipeline(part.stream, res, { end: false });
        else await pipeline(part.stream, createId3Stripper(), res, { end: false });
        part.done = true;
      } catch {
        if (session.closed) break;
        failure = { index: part.index, code: 'fish_stream', error: 'The Fish Audio stream stopped early.' };
        break;
      }
    }

    if (session.closed) {
      // Barge-in or client disconnect: close the response so no reader hangs.
      if (!res.writableEnded && !res.destroyed) {
        try {
          res.end();
        } catch {
          // Ignore.
        }
      }
      return;
    }
    if (failure) {
      session.failure = failure;
      session.state = 'failed';
      logActivity({
        type: 'voice',
        title: 'Fish Audio unavailable',
        detail: `${failure.error} Part ${failure.index + 1} of ${session.parts.length} was not spoken.`,
        status: 'error',
        meta: { code: failure.code, sessionId: id, part: failure.index },
      });
    } else {
      session.state = 'done';
    }
    finished = true;
    if (!res.writableEnded) res.end();
  } finally {
    req.off('close', onClose);
    res.off('close', onClose);
    if (!session.finishedAt) session.finishedAt = Date.now();
  }
}

export function closeAllTtsSessions() {
  for (const session of [...sessions.values()]) abortSession(session);
  sessions.clear();
}

const cleanupTimer = setInterval(() => {
  const now = Date.now();
  for (const session of [...sessions.values()]) {
    if (session.finishedAt && now - session.finishedAt > FINISHED_TTL_MS) sessions.delete(session.id);
    else if (!session.used && now - session.createdAt > SESSION_TTL_MS) abortSession(session);
  }
}, 30_000);
cleanupTimer.unref?.();
