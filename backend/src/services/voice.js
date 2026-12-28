import { WebSocketServer } from 'ws';
import { getFullSettings } from '../settings.js';
import { broadcast } from '../events.js';
import { logActivity } from '../activity.js';
import { ensureStt, sttStatus, transcribe } from './stt.js';

/**
 * Local voice input for the desktop app.
 *
 * A hidden capture window in the Electron shell streams 16 kHz mono PCM to
 * /voice. This service does voice activity detection, wakes on the wake word,
 * runs local speech-to-text (Whisper tiny.en), and emits `voice_command`
 * events. The HUD turns a `voice_command` into a normal chat request, so chat,
 * confirmation, Fish Audio streaming, browser fallback, and barge-in all use
 * the same path as typing. Everything works while the HUD is hidden or its
 * window is not focused.
 */

const SAMPLE_RATE = 16000;
const envNum = (name, fallback) => {
  const n = Number(process.env[name]);
  return Number.isFinite(n) && n > 0 ? n : fallback;
};

const FRAME_MS = 64; // capture page sends 1024 samples per chunk at 16 kHz
const MIN_THRESHOLD = envNum('JARVIS_VAD_THRESHOLD', 0.012);
// Pauses inside a normal sentence can reach a second; wait a little longer so
// tap-to-talk and wake mode do not cut the user off mid-sentence.
const SILENCE_MS = envNum('JARVIS_VAD_SILENCE_MS', 1300);
const PRE_ROLL_MS = 350;
const MIN_SPEECH_MS = 220;
const SINGLE_NO_SPEECH_MS = 10000;
const WAKE_FOLLOWUP_MS = 10000;
const MAX_PTT_MS = 30000;
const MAX_SINGLE_MS = 15000;
const MAX_WAKE_MS = 12000;

const PRE_ROLL_FRAMES = Math.ceil(PRE_ROLL_MS / FRAME_MS);
const SILENCE_SAMPLES = Math.round((SILENCE_MS * SAMPLE_RATE) / 1000);
const MIN_SPEECH_SAMPLES = Math.round((MIN_SPEECH_MS * SAMPLE_RATE) / 1000);
const MAX_PTT_SAMPLES = Math.round((MAX_PTT_MS * SAMPLE_RATE) / 1000);
const MAX_SINGLE_SAMPLES = Math.round((MAX_SINGLE_MS * SAMPLE_RATE) / 1000);
const MAX_WAKE_SAMPLES = Math.round((MAX_WAKE_MS * SAMPLE_RATE) / 1000);

/* ── Wake word helpers (also exported for tests) ──────────────────────────── */
function escapeRegExp(value) {
  return String(value).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function wakePattern(wakeWord) {
  const word = String(wakeWord || 'Jarvis').trim() || 'Jarvis';
  // Whisper tiny sometimes spells the default wake word differently.
  if (/^jarvis$/i.test(word)) return '(?:jarvis|jervis|jarvys|javis)';
  return word.split(/\s+/).map(escapeRegExp).join('\\s+');
}

export function findWakeWord(text, wakeWord = 'Jarvis') {
  try {
    const re = new RegExp(`(?:^|[\\s,.;:!?-])(?:(?:hey|ok|okay)[\\s,]+)?${wakePattern(wakeWord)}\\b`, 'i');
    return re.exec(String(text || ''));
  } catch {
    return null;
  }
}

export function stripWakeWord(text, wakeWord = 'Jarvis') {
  let out = String(text || '').trim();
  const pattern = wakePattern(wakeWord);
  try {
    const leading = new RegExp(`^\\s*(?:(?:hey|ok|okay)[,.\\s]+)?${pattern}\\b[\\s,.:;!?-]*`, 'i');
    if (leading.test(out)) return out.replace(leading, '').trim();
    const anywhere = new RegExp(`(?:^|[\\s,.;:!?-])(?:(?:hey|ok|okay)\\s+)?${pattern}\\b[\\s,.:;!?-]*`, 'i');
    if (anywhere.test(out)) out = out.replace(anywhere, ' ').trim();
  } catch {
    // Ignore malformed wake words.
  }
  return out.replace(/^[\s,.:;!?-]+/, '').trim();
}

export function cleanCommand(text) {
  const clean = String(text || '').replace(/\s+/g, ' ').trim().replace(/^[\s,.:;!?-]+/, '');
  return /[\p{L}\p{N}]/u.test(clean) ? clean : '';
}

function normalizeTranscript(text) {
  return String(text || '').replace(/\[[^\]]*\]/g, ' ').replace(/\s+/g, ' ').trim();
}

/* ── State ────────────────────────────────────────────────────────────────── */
function newSeg() {
  return { speechStarted: false, preRoll: [], chunks: [], samples: 0, speechSamples: 0, silenceSamples: 0 };
}

let wss = null;
let captureSocket = null;
let workerConnected = false;
let workerMicError = null;
let captureWanted = false;
let sampleRate = SAMPLE_RATE;
let playbackActive = false;

let pttActive = false;
let pttChunks = [];
let pttSamples = 0;
let pttTimer = null;

let singleActive = false;
let singleTimer = null;

let seg = newSeg();
let noiseFloor = 0.004;
let wakeBusy = false;
let wakeAwaiting = false;
let wakeWaitTimer = null;
let wakeArmedCache = false;
let voiceState = 'idle';
let voiceMode = null;

let sttQueue = Promise.resolve();
const lastAnnounced = new Map();

try {
  wakeArmedCache = !!getFullSettings().wakeEnabled;
} catch {
  wakeArmedCache = false;
}

function enqueue(task) {
  const run = sttQueue.then(task, task);
  sttQueue = run.catch(() => {});
  return run;
}

function voiceHealth() {
  return {
    workerConnected,
    captureOn: captureWanted,
    pttActive,
    singleActive,
    wakeAwaiting,
    wakeArmed: wakeArmedCache,
    playbackActive,
    micError: workerMicError,
    state: voiceState,
    mode: voiceMode,
    stt: sttStatus(),
  };
}

function statusPayload() {
  return { type: 'voice_status', at: new Date().toISOString(), ...voiceHealth() };
}

function broadcastStatus() {
  broadcast(statusPayload());
}

function setVoiceState(state, mode = null) {
  if (voiceState === state && voiceMode === mode) return;
  voiceState = state;
  voiceMode = mode;
  broadcast({ type: 'voice_state', state, mode, at: new Date().toISOString() });
}

function announceErrorOnce(code, message, windowMs = 5000) {
  const now = Date.now();
  if (now - (lastAnnounced.get(code) || 0) < windowMs) return;
  lastAnnounced.set(code, now);
  broadcast({ type: 'voice_error', code, message, at: new Date().toISOString() });
}

function emitCommand(text, mode) {
  const labels = { ptt: 'Push-to-talk', single: 'Voice tap', wake: 'Wake word', 'wake-followup': 'Wake word' };
  logActivity({
    type: 'voice',
    title: 'Voice command captured',
    detail: `${labels[mode] || 'Voice'} · ${text.slice(0, 180)}`,
    status: 'ok',
    meta: { mode },
  });
  broadcast({ type: 'voice_command', text, mode, at: new Date().toISOString() });
}

/* ── Speech model preload ─────────────────────────────────────────────────── */
function primeStt() {
  const status = sttStatus().status;
  if (status === 'ready' || status === 'loading') return Promise.resolve();
  const pending = ensureStt();
  broadcastStatus();
  return pending.then(
    () => {
      broadcastStatus();
    },
    (error) => {
      const current = sttStatus();
      announceErrorOnce(
        'stt_unavailable',
        current.error || error?.message || 'Local speech recognition is not available.',
        60000
      );
      broadcastStatus();
    }
  );
}

function prepareStt() {
  const current = sttStatus();
  if (current.status === 'error') {
    const message = current.error || 'Local speech recognition is not available.';
    primeStt().catch(() => {});
    return { ok: false, code: 'stt_unavailable', error: message };
  }
  if (current.status === 'idle') primeStt().catch(() => {});
  return null;
}

/* ── Capture worker connection ────────────────────────────────────────────── */
function voiceOriginAllowed(origin, req) {
  if (!origin || origin === 'null' || origin.startsWith('file://')) return true;
  try {
    const url = new URL(origin);
    if (['localhost', '127.0.0.1', '::1', '[::1]'].includes(url.hostname)) return true;
    const host = req.headers.host;
    if (host && url.host === host) return true;
    return false;
  } catch {
    return false;
  }
}

function needsCapture() {
  return workerConnected && (pttActive || singleActive || wakeArmedCache);
}

function sendCapture(on) {
  if (!captureSocket || captureSocket.readyState !== 1) return;
  try {
    captureSocket.send(JSON.stringify({ type: 'capture', on }));
  } catch {
    // The close handler resets state.
  }
}

function syncCapture() {
  const want = needsCapture();
  if (want === captureWanted) return;
  captureWanted = want;
  sendCapture(want);
  broadcastStatus();
}

function handleWorkerMessage(raw) {
  let msg;
  try {
    msg = JSON.parse(String(raw));
  } catch {
    return;
  }
  if (msg.type === 'hello') {
    const rate = Number(msg.sampleRate);
    sampleRate = rate >= 8000 && rate <= 96000 ? rate : SAMPLE_RATE;
    return;
  }
  if (msg.type === 'capture-started') {
    workerMicError = null;
    broadcastStatus();
    return;
  }
  if (msg.type === 'error') {
    const message = String(msg.message || 'Microphone capture failed.');
    clearPttTimer();
    pttActive = false;
    pttChunks = [];
    pttSamples = 0;
    clearSingleTimer();
    singleActive = false;
    seg = newSeg();
    resetWakeAwaiting({ silent: true });
    // Do not resend `capture: true` right away; wait for the next explicit
    // action (push-to-talk press, orb tap, or wake toggle) so a denied
    // microphone does not cause a retry loop.
    captureWanted = false;
    workerMicError = message;
    setVoiceState('idle');
    announceErrorOnce('mic_error', message, 1000);
    broadcastStatus();
  }
}

function handleWorkerGone() {
  captureSocket = null;
  workerConnected = false;
  workerMicError = null;
  captureWanted = false;
  clearPttTimer();
  pttActive = false;
  pttChunks = [];
  pttSamples = 0;
  clearSingleTimer();
  singleActive = false;
  wakeBusy = false;
  resetWakeAwaiting({ silent: true });
  seg = newSeg();
  setVoiceState('idle');
  broadcastStatus();
}

function handleCaptureConnection(ws) {
  if (captureSocket && captureSocket !== ws) {
    try {
      captureSocket.close(4000, 'replaced');
    } catch {
      // Ignore.
    }
  }
  captureSocket = ws;
  workerConnected = true;
  workerMicError = null;
  captureWanted = false;
  sampleRate = SAMPLE_RATE;
  seg = newSeg();
  ws.on('message', (data, isBinary) => {
    if (captureSocket !== ws) return;
    if (isBinary) {
      if (captureWanted) handleAudioChunk(Buffer.isBuffer(data) ? data : Buffer.from(data));
      return;
    }
    handleWorkerMessage(data);
  });
  ws.on('close', () => {
    if (captureSocket === ws) handleWorkerGone();
  });
  ws.on('error', () => {
    // 'close' fires next and resets state.
  });
  try {
    ws.send(JSON.stringify({ type: 'state', wakeArmed: wakeArmedCache }));
  } catch {
    // Ignore.
  }
  syncCapture();
  primeStt().catch(() => {});
  broadcastStatus();
}

/* ── Audio & voice activity detection ─────────────────────────────────────── */
function resampleLinear(samples, fromRate, toRate) {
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

function rmsOf(samples) {
  let sum = 0;
  for (let i = 0; i < samples.length; i += 1) {
    const value = samples[i];
    sum += value * value;
  }
  return Math.sqrt(sum / Math.max(1, samples.length));
}

function concatChunks(chunks, total) {
  const out = new Float32Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}

function handleAudioChunk(buffer) {
  if (!buffer || buffer.length < 2) return;
  const count = Math.floor(buffer.length / 2);
  let samples = new Float32Array(count);
  for (let i = 0; i < count; i += 1) samples[i] = buffer.readInt16LE(i * 2) / 32768;
  if (sampleRate !== SAMPLE_RATE) samples = resampleLinear(samples, sampleRate, SAMPLE_RATE);

  if (pttActive) {
    pttChunks.push(samples);
    pttSamples += samples.length;
    if (pttSamples >= MAX_PTT_SAMPLES) finishPtt();
    return;
  }
  if (!singleActive && !wakeArmedCache) return;
  if (!singleActive && (playbackActive || wakeBusy)) {
    if (seg.speechStarted || seg.preRoll.length) seg = newSeg();
    return;
  }

  const rms = rmsOf(samples);
  const threshold = Math.max(MIN_THRESHOLD, noiseFloor * 3.2);

  if (!seg.speechStarted) {
    noiseFloor = noiseFloor * 0.97 + rms * 0.03;
    if (rms < Math.max(MIN_THRESHOLD, noiseFloor * 3.2)) {
      seg.preRoll.push(samples);
      while (seg.preRoll.length > PRE_ROLL_FRAMES) seg.preRoll.shift();
      return;
    }
    seg.speechStarted = true;
    seg.chunks = seg.preRoll.concat([samples]);
    seg.samples = seg.chunks.reduce((sum, chunk) => sum + chunk.length, 0);
    seg.speechSamples = samples.length;
    seg.silenceSamples = 0;
    seg.preRoll = [];
    if (singleActive) clearSingleTimer();
  } else {
    seg.chunks.push(samples);
    seg.samples += samples.length;
    if (rms >= threshold) {
      seg.silenceSamples = 0;
      seg.speechSamples += samples.length;
    } else {
      seg.silenceSamples += samples.length;
    }
  }

  const single = singleActive;
  const hardMax = single ? MAX_SINGLE_SAMPLES : MAX_WAKE_SAMPLES;
  if (seg.silenceSamples >= SILENCE_SAMPLES || seg.samples >= hardMax) {
    const collected = concatChunks(seg.chunks, seg.samples);
    const speechSamples = seg.speechSamples;
    seg = newSeg();
    if (speechSamples < MIN_SPEECH_SAMPLES) {
      if (singleActive) armSingleTimer(8000);
      return;
    }
    if (single) finishSingle(collected);
    else handleWakeSegment(collected);
  }
}

/* ── Push-to-talk (global hotkey, held) ───────────────────────────────────── */
function clearPttTimer() {
  if (pttTimer) {
    clearTimeout(pttTimer);
    pttTimer = null;
  }
}

export function setPttActive(active) {
  const on = !!active;
  if (on) {
    if (pttActive) return { ok: true, ...voiceHealth() };
    if (!workerConnected) {
      return {
        ok: false,
        code: 'voice_unavailable',
        error: 'Voice capture is not connected. Start the J.A.R.V.I.S. desktop app, or type your command.',
      };
    }
    const notReady = prepareStt();
    if (notReady) return notReady;
    cancelSingleInternal();
    resetWakeAwaiting({ silent: true });
    seg = newSeg();
    pttActive = true;
    pttChunks = [];
    pttSamples = 0;
    clearPttTimer();
    pttTimer = setTimeout(() => finishPtt(), MAX_PTT_MS);
    pttTimer.unref?.();
    setVoiceState('listening', 'ptt');
    syncCapture();
    broadcastStatus();
    return { ok: true, ...voiceHealth() };
  }
  if (pttActive) finishPtt();
  else syncCapture();
  return { ok: true, ...voiceHealth() };
}

function finishPtt() {
  clearPttTimer();
  if (!pttActive) return;
  pttActive = false;
  const collected = pttChunks.length ? concatChunks(pttChunks, pttSamples) : new Float32Array(0);
  pttChunks = [];
  pttSamples = 0;
  syncCapture();
  if (collected.length < Math.round(0.2 * SAMPLE_RATE)) {
    setVoiceState('idle');
    broadcastStatus();
    return;
  }
  enqueue(async () => {
    try {
      const raw = await transcribe(collected, { sampleRate: SAMPLE_RATE });
      const text = cleanCommand(normalizeTranscript(raw));
      setVoiceState('idle');
      if (text) emitCommand(text, 'ptt');
      else announceErrorOnce('no_speech', "I didn't catch that, sir.", 1200);
    } catch (error) {
      setVoiceState('idle');
      announceErrorOnce('stt_unavailable', error?.message || 'Local speech recognition failed.', 5000);
    } finally {
      syncCapture();
      broadcastStatus();
    }
  });
}

/* ── Tap-to-talk (orb click, one utterance) ───────────────────────────────── */
function clearSingleTimer() {
  if (singleTimer) {
    clearTimeout(singleTimer);
    singleTimer = null;
  }
}

function armSingleTimer(ms) {
  clearSingleTimer();
  singleTimer = setTimeout(() => {
    singleTimer = null;
    if (!singleActive) return;
    if (seg.speechStarted) {
      armSingleTimer(MAX_SINGLE_MS);
      return;
    }
    singleActive = false;
    seg = newSeg();
    setVoiceState('idle');
    syncCapture();
    announceErrorOnce('no_speech', "I didn't hear anything, sir.", 1000);
    broadcastStatus();
  }, ms);
  singleTimer.unref?.();
}

function cancelSingleInternal() {
  clearSingleTimer();
  singleActive = false;
  if (!pttActive) seg = newSeg();
}

export function toggleSingle() {
  if (singleActive) {
    cancelSingleInternal();
    setVoiceState('idle');
    syncCapture();
    broadcastStatus();
    return { ok: true, cancelled: true, ...voiceHealth() };
  }
  if (pttActive) {
    return { ok: false, code: 'ptt_active', error: 'Push-to-talk is held down. Release the hotkey first.' };
  }
  if (!workerConnected) {
    return {
      ok: false,
      code: 'voice_unavailable',
      error: 'Voice capture is not connected. Start the J.A.R.V.I.S. desktop app, or type your command.',
    };
  }
  const notReady = prepareStt();
  if (notReady) return notReady;
  resetWakeAwaiting({ silent: true });
  seg = newSeg();
  singleActive = true;
  setVoiceState('listening', 'single');
  syncCapture();
  armSingleTimer(SINGLE_NO_SPEECH_MS);
  broadcastStatus();
  return { ok: true, ...voiceHealth() };
}

function finishSingle(collected) {
  clearSingleTimer();
  singleActive = false;
  syncCapture();
  enqueue(async () => {
    try {
      const raw = await transcribe(collected, { sampleRate: SAMPLE_RATE });
      const text = cleanCommand(normalizeTranscript(raw));
      setVoiceState('idle');
      if (text) emitCommand(text, 'single');
      else announceErrorOnce('no_speech', "I didn't catch that, sir.", 1200);
    } catch (error) {
      setVoiceState('idle');
      announceErrorOnce('stt_unavailable', error?.message || 'Local speech recognition failed.', 5000);
    } finally {
      syncCapture();
      broadcastStatus();
    }
  });
}

/* ── Cancel (HUD stop button, barge-in cleanup) ───────────────────────────── */
export function cancelListening() {
  const wasActive = pttActive || singleActive || wakeAwaiting;
  clearPttTimer();
  pttActive = false;
  pttChunks = [];
  pttSamples = 0;
  cancelSingleInternal();
  resetWakeAwaiting({ silent: true });
  seg = newSeg();
  setVoiceState('idle');
  syncCapture();
  broadcastStatus();
  return { ok: true, wasActive, ...voiceHealth() };
}

/* ── Wake word (hands-free local listening) ───────────────────────────────── */
function clearWakeTimer() {
  if (wakeWaitTimer) {
    clearTimeout(wakeWaitTimer);
    wakeWaitTimer = null;
  }
}

function armWakeTimer() {
  clearWakeTimer();
  wakeWaitTimer = setTimeout(() => {
    wakeWaitTimer = null;
    if (!wakeAwaiting) return;
    wakeAwaiting = false;
    if (!pttActive && !singleActive) seg = newSeg();
    setVoiceState('idle');
    broadcastStatus();
  }, WAKE_FOLLOWUP_MS);
  wakeWaitTimer.unref?.();
}

function resetWakeAwaiting({ silent = false } = {}) {
  const wasAwaiting = wakeAwaiting;
  wakeAwaiting = false;
  clearWakeTimer();
  if (wasAwaiting && !silent) setVoiceState('idle');
}

function handleWakeSegment(samples) {
  if (wakeBusy) return;
  wakeBusy = true;
  enqueue(async () => {
    let text = '';
    try {
      const raw = await transcribe(samples, { sampleRate: SAMPLE_RATE });
      text = cleanCommand(normalizeTranscript(raw));
    } catch (error) {
      wakeBusy = false;
      announceErrorOnce('stt_unavailable', error?.message || 'Local speech recognition failed.', 5000);
      if (wakeAwaiting) {
        wakeAwaiting = false;
        clearWakeTimer();
        setVoiceState('idle');
      }
      broadcastStatus();
      return;
    }
    wakeBusy = false;
    if (!text) {
      if (wakeAwaiting) armWakeTimer();
      broadcastStatus();
      return;
    }
    const settings = getFullSettings();
    const wakeWord = settings.wakeWord || 'Jarvis';
    const matched = findWakeWord(text, wakeWord);
    const wasAwaiting = wakeAwaiting;
    if (!matched && !wasAwaiting) {
      broadcastStatus();
      return;
    }
    const command = cleanCommand(stripWakeWord(text, wakeWord));
    if (!command) {
      wakeAwaiting = true;
      armWakeTimer();
      setVoiceState('listening', 'wake');
      broadcastStatus();
      return;
    }
    resetWakeAwaiting({ silent: true });
    setVoiceState('idle');
    emitCommand(command, matched ? 'wake' : 'wake-followup');
    syncCapture();
    broadcastStatus();
  });
}

/* ── Playback flag from the HUD (pause wake detection while Jarvis speaks) ── */
export function setPlaybackActive(active) {
  const next = !!active;
  if (playbackActive === next) return;
  playbackActive = next;
  if (!pttActive && !singleActive) seg = newSeg();
  broadcastStatus();
}

/* ── Settings changes (wake word armed/disarmed, hotkey text) ─────────────── */
export function notifySettingsChanged() {
  let armed = false;
  try {
    armed = !!getFullSettings().wakeEnabled;
  } catch {
    armed = false;
  }
  const changed = armed !== wakeArmedCache;
  wakeArmedCache = armed;
  if (!armed) {
    resetWakeAwaiting({ silent: false });
    if (!pttActive && !singleActive) seg = newSeg();
  } else if (workerConnected) {
    primeStt().catch(() => {});
  }
  if (changed || workerConnected) syncCapture();
  broadcastStatus();
}

/* ── HTTP routes and WebSocket upgrade ────────────────────────────────────── */
export function voiceHealthExport() {
  return voiceHealth();
}

export function attachVoiceSocket(server) {
  wss = new WebSocketServer({ noServer: true, maxPayload: 2 * 1024 * 1024 });
  server.on('upgrade', (req, socket, head) => {
    let pathname = '';
    try {
      pathname = new URL(req.url, 'http://localhost').pathname;
    } catch {
      socket.destroy();
      return;
    }
    if (pathname !== '/voice') return;
    if (!voiceOriginAllowed(req.headers.origin, req)) {
      socket.write('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    wss.handleUpgrade(req, socket, head, (ws) => wss.emit('connection', ws, req));
  });
  wss.on('connection', handleCaptureConnection);
}

export function closeVoice() {
  clearPttTimer();
  clearSingleTimer();
  clearWakeTimer();
  pttActive = false;
  singleActive = false;
  wakeAwaiting = false;
  wakeBusy = false;
  if (captureSocket) {
    try {
      captureSocket.close(1001, 'shutdown');
    } catch {
      // Ignore.
    }
  }
  captureSocket = null;
  workerConnected = false;
  captureWanted = false;
  if (wss) {
    try {
      wss.close();
    } catch {
      // Ignore.
    }
    wss = null;
  }
}

export { voiceHealth, FRAME_MS as _frameMs };
