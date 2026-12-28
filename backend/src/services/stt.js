import fs from 'node:fs';
import path from 'node:path';
import { modelsDir } from '../config.js';

/**
 * Local speech-to-text with Transformers.js (ONNX) and Whisper tiny.en.
 * Runs fully offline after the first model download (about 42 MB), which is
 * stored in backend/data/models. No audio leaves the PC.
 */

const MODEL_ID = process.env.JARVIS_STT_MODEL || 'onnx-community/whisper-tiny.en';
const DTYPE = process.env.JARVIS_STT_DTYPE || 'q8';
const SAMPLE_RATE = 16000;

let transcriber = null;
let loading = null;
let state = { status: 'idle', engine: MODEL_ID, error: null, loadedAt: null };

export function sttStatus() {
  return { ...state, modelDir: modelsDir };
}

function friendlyError(error) {
  const raw = String(error?.message || error || '').replace(/\s+/g, ' ').trim();
  if (/ENOTFOUND|EAI_AGAIN|ECONNREFUSED|fetch failed|network|ETIMEDOUT|Could not locate file|unable to (?:download|load)|404/i.test(raw)) {
    return 'The local voice model is not downloaded yet. Connect to the internet once so J.A.R.V.I.S. can fetch it, then try again.';
  }
  return `Local speech recognition could not start. ${raw.slice(0, 180)}`.trim();
}

/** Load the speech model once. Safe to call many times; failures can be retried. */
export function ensureStt() {
  if (transcriber) return Promise.resolve(transcriber);
  if (loading) return loading;
  state = { ...state, status: 'loading', error: null };
  loading = (async () => {
    try {
      fs.mkdirSync(modelsDir, { recursive: true });
      const { pipeline, env } = await import('@huggingface/transformers');
      env.cacheDir = modelsDir;
      const pipe = await pipeline('automatic-speech-recognition', MODEL_ID, {
        dtype: DTYPE,
        device: 'cpu',
      });
      transcriber = pipe;
      state = { status: 'ready', engine: MODEL_ID, error: null, loadedAt: new Date().toISOString() };
      return pipe;
    } catch (error) {
      state = { status: 'error', engine: MODEL_ID, error: friendlyError(error), loadedAt: null };
      throw new Error(state.error);
    } finally {
      loading = null;
    }
  })();
  return loading;
}

function resample(samples, fromRate, toRate) {
  if (fromRate === toRate) return samples;
  const ratio = fromRate / toRate;
  const length = Math.max(1, Math.floor(samples.length / ratio));
  const out = new Float32Array(length);
  for (let i = 0; i < length; i += 1) {
    const pos = i * ratio;
    const a = Math.floor(pos);
    const b = Math.min(samples.length - 1, a + 1);
    out[i] = samples[a] + (samples[b] - samples[a]) * (pos - a);
  }
  return out;
}

/** Transcribe mono float32 PCM. Returns plain text (may be empty). */
export async function transcribe(samples, { sampleRate = SAMPLE_RATE } = {}) {
  if (!samples || samples.length < 1600) return '';
  const pipe = await ensureStt();
  const audio = resample(samples, sampleRate, SAMPLE_RATE);
  // Whisper tiny.en is English-only; passing language/task throws for that model.
  const output = await pipe(audio);
  return String(output?.text || '').replace(/\s+/g, ' ').trim();
}
