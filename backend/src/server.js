import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import express from 'express';
import {
  EXTRA_ORIGINS,
  HOST,
  PORT,
  backendRoot,
  projectRoot,
  screenshotsDir,
} from './config.js';
import {
  clearMessages,
  countApps,
  countMemories,
  deleteMemory,
  listActivities,
  listApps,
  listMemories,
  listMessages,
  upsertMemory,
} from './db.js';
import { attachWebSocket, broadcast, clientCount, closeWebSockets } from './events.js';
import {
  getFullSettings,
  getRedactedSettings,
  resolveLlmConfig,
  updateSettings,
} from './settings.js';
import {
  closeApp,
  getScanInfo,
  initializeAppIndex,
  launchApp,
  rescanApps,
} from './services/apps.js';
import { testEmailConnection, emailStatus } from './services/email.js';
import { processMessage } from './services/assistant.js';
import {
  closeAllTtsSessions,
  consumeSpeechSession,
  createSpeechSession,
  cancelSpeechSession,
  getSpeechSessionStatus,
  ttsStatus,
} from './services/tts.js';
import {
  attachVoiceSocket,
  cancelListening,
  closeVoice,
  notifySettingsChanged,
  setPlaybackActive,
  setPttActive,
  toggleSingle,
  voiceHealth,
} from './services/voice.js';
import {
  cancelAction,
  confirmAction,
  getOpenPendingActions,
} from './services/actions.js';
import { executeTool, toolNames } from './services/tools.js';
import { logActivity } from './activity.js';

const app = express();
app.disable('x-powered-by');
app.set('trust proxy', false);

/* ── Local-only origin protection ─────────────────────────────────────────── */
function originAllowed(origin, req) {
  if (!origin) return true;
  try {
    const url = new URL(origin);
    if (['localhost', '127.0.0.1', '::1', '[::1]'].includes(url.hostname)) return true;
    const host = req.headers.host;
    const forwardedHost = req.headers['x-forwarded-host'];
    if (host && url.host === host) return true;
    if (forwardedHost && url.host === String(forwardedHost).split(',')[0].trim()) return true;
    if (req.headers['sec-fetch-site'] === 'same-origin') return true;
    // Hosted Freebuff previews are private to the project owner (signed in).
    if (/\.(freebuff\.site|agent37\.app|style\.dev)$/i.test(url.hostname)) return true;
    return EXTRA_ORIGINS.includes(origin);
  } catch {
    return false;
  }
}

app.use((req, res, next) => {
  const origin = req.headers.origin;
  if (origin && !originAllowed(origin, req)) {
    res.status(403).json({ error: 'This origin is not allowed to control the local assistant.' });
    return;
  }
  if (origin) {
    res.setHeader('Access-Control-Allow-Origin', origin);
    res.setHeader('Vary', 'Origin');
    res.setHeader('Access-Control-Allow-Headers', 'Content-Type');
    res.setHeader('Access-Control-Allow-Methods', 'GET,POST,PUT,DELETE,OPTIONS');
  }
  if (req.method === 'OPTIONS') {
    res.sendStatus(204);
    return;
  }
  next();
});

app.use(express.json({ limit: '1mb' }));

/* ── Health & bootstrap ───────────────────────────────────────────────────── */
function healthPayload() {
  const settings = getFullSettings();
  const redacted = getRedactedSettings();
  const llm = resolveLlmConfig(settings);
  const tts = ttsStatus();
  const scan = getScanInfo();
  return {
    ok: true,
    status: 'online',
    name: 'J.A.R.V.I.S.',
    version: '1.0.0',
    platform: process.platform,
    hostname: os.hostname(),
    timestamp: new Date().toISOString(),
    uptimeSeconds: Math.round(process.uptime()),
    backend: { host: HOST, port: PORT, local: true, clients: clientCount() },
    tts: {
      configured: tts.configured,
      enabled: tts.enabled,
      provider: tts.provider,
      model: tts.model,
      streaming: true,
      keySource: tts.keySource,
    },
    voice: voiceHealth(),
    llm: {
      provider: llm.provider,
      model: llm.model || 'built-in',
      configured: llm.configured,
      keySet: !!llm.apiKey,
    },
    email: emailStatus(),
    apps: {
      indexed: countApps(),
      lastScan: scan.lastScan,
      scanning: scan.scanning,
      lastError: scan.lastError,
    },
    memory: { count: countMemories() },
    settingsReady: true,
    redactedEmail: redacted.emailConfigured,
  };
}

app.get('/api/health', (req, res) => {
  res.json(healthPayload());
});

app.get('/api/bootstrap', (req, res) => {
  res.json({
    health: healthPayload(),
    settings: getRedactedSettings(),
    messages: listMessages(80),
    activities: listActivities(60),
    pendingActions: getOpenPendingActions(),
  });
});

/* ── Settings ─────────────────────────────────────────────────────────────── */
app.get('/api/settings', (req, res) => {
  res.json(getRedactedSettings());
});

app.put('/api/settings', (req, res) => {
  if (!req.body || typeof req.body !== 'object') {
    res.status(400).json({ error: 'Settings payload must be an object.' });
    return;
  }
  const updated = updateSettings(req.body);
  notifySettingsChanged();
  logActivity({ type: 'system', title: 'Settings updated', detail: 'Configuration saved locally', status: 'info' });
  res.json(updated);
});

/* ── Conversation history & memory ───────────────────────────────────────── */
app.get('/api/history', (req, res) => {
  res.json({ messages: listMessages(80) });
});

app.delete('/api/history', (req, res) => {
  clearMessages();
  broadcast({ type: 'history_cleared' });
  logActivity({ type: 'system', title: 'Command log cleared', detail: 'Conversation history removed', status: 'info' });
  res.json({ ok: true });
});

app.get('/api/memory', (req, res) => {
  res.json({ memories: listMemories(100) });
});

app.post('/api/memory', (req, res) => {
  const value = String(req.body?.value || req.body?.fact || '').trim().slice(0, 800);
  if (!value) {
    res.status(400).json({ error: 'Memory value is required.' });
    return;
  }
  const key = req.body?.key
    ? String(req.body.key).trim().slice(0, 80)
    : `note:${value.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 42)}`;
  const memory = upsertMemory({ key, value, kind: String(req.body?.kind || 'note').slice(0, 30) });
  res.status(201).json({ memory });
});

app.delete('/api/memory/:id', (req, res) => {
  deleteMemory(Number(req.params.id));
  res.json({ ok: true });
});

/* ── Activity feed ────────────────────────────────────────────────────────── */
app.get('/api/activity', (req, res) => {
  const limit = Math.min(100, Math.max(1, Number(req.query.limit) || 60));
  res.json({ activities: listActivities(limit) });
});

/* ── Chat ─────────────────────────────────────────────────────────────────── */
app.post('/api/chat', async (req, res, next) => {
  try {
    const result = await processMessage(req.body?.message, { source: req.body?.source || 'text' });
    res.json(result);
  } catch (error) {
    if (error.status === 400) {
      res.status(400).json({ error: error.message });
      return;
    }
    next(error);
  }
});

/* ── Fish Audio streaming TTS ─────────────────────────────────────────────── */
app.post('/api/tts/speak', async (req, res, next) => {
  try {
    const result = await createSpeechSession({
      text: req.body?.text,
      messageId: req.body?.messageId || null,
    });
    if (!result.ok) {
      res.status(result.status || 502).json({ error: result.error, code: result.code || 'tts_error' });
      return;
    }
    res.json(result.session);
  } catch (error) {
    next(error);
  }
});

app.get('/api/tts/stream/:id', async (req, res, next) => {
  try {
    await consumeSpeechSession(req.params.id, req, res);
  } catch (error) {
    if (!res.headersSent) next(error);
    else res.destroy();
  }
});

app.get('/api/tts/session/:id', (req, res) => {
  const status = getSpeechSessionStatus(req.params.id);
  if (!status) {
    res.status(404).json({ error: 'Voice session not found or expired.', code: 'session_not_found' });
    return;
  }
  res.json(status);
});

app.delete('/api/tts/session/:id', (req, res) => {
  cancelSpeechSession(req.params.id);
  res.status(204).end();
});

/* ── Local voice input (desktop app capture worker) ──────────────────────── */
const voicePublicDir = path.join(backendRoot, 'public');
for (const file of ['voice-capture.html', 'voice-capture.js', 'voice-worklet.js']) {
  app.get(`/${file}`, (req, res, next) => {
    res.sendFile(path.join(voicePublicDir, file), (error) => {
      if (error) next(error);
    });
  });
}

app.get('/api/voice/status', (req, res) => {
  res.json(voiceHealth());
});

app.post('/api/voice/ptt', (req, res) => {
  res.json(setPttActive(!!req.body?.active));
});

app.post('/api/voice/toggle', (req, res) => {
  res.json(toggleSingle());
});

app.post('/api/voice/cancel', (req, res) => {
  res.json(cancelListening());
});

app.post('/api/voice/playback', (req, res) => {
  setPlaybackActive(!!req.body?.active);
  res.json({ ok: true });
});

/* ── Confirmation actions ─────────────────────────────────────────────────── */
app.get('/api/actions/pending', (req, res) => {
  res.json({ actions: getOpenPendingActions() });
});

app.post('/api/actions/:id/confirm', async (req, res, next) => {
  try {
    const result = await confirmAction(req.params.id);
    res.json({
      ...result,
      pendingActions: getOpenPendingActions(),
    });
  } catch (error) {
    next(error);
  }
});

app.post('/api/actions/:id/cancel', async (req, res, next) => {
  try {
    const result = await cancelAction(req.params.id);
    res.json({
      ...result,
      pendingActions: getOpenPendingActions(),
    });
  } catch (error) {
    next(error);
  }
});

/* ── App index ────────────────────────────────────────────────────────────── */
app.get('/api/apps', (req, res) => {
  const apps = listApps({ query: req.query.q || '', kind: req.query.kind || '' });
  res.json({ apps, count: apps.length, scan: getScanInfo() });
});

app.post('/api/apps/scan', async (req, res) => {
  const result = await rescanApps();
  res.json({ ...result, apps: listApps() });
});

app.post('/api/apps/open', async (req, res) => {
  const result = await launchApp(String(req.body?.name || req.body?.app || ''));
  res.status(result.ok ? 200 : 404).json({ ...result, pendingActions: getOpenPendingActions() });
});

app.post('/api/apps/close', async (req, res) => {
  const result = await closeApp(String(req.body?.name || req.body?.app || ''));
  res.status(result.ok ? 200 : 400).json(result);
});

/* ── Email helpers ────────────────────────────────────────────────────────── */
app.post('/api/email/test', async (req, res, next) => {
  try {
    const overrides = req.body?.email && typeof req.body.email === 'object' ? req.body.email : req.body || {};
    const result = await testEmailConnection(overrides);
    res.json(result);
  } catch (error) {
    next(error);
  }
});

/* ── Generic REST access to every local tool ──────────────────────────────── */
app.get('/api/tools', (req, res) => {
  res.json({ tools: toolNames() });
});

app.post('/api/tools/:name', async (req, res, next) => {
  const name = req.params.name;
  if (!toolNames().includes(name)) {
    res.status(404).json({ error: `Unknown tool: ${name}` });
    return;
  }
  try {
    const ctx = { settings: getFullSettings(), steps: [], lastPending: null, mailtoUrl: null };
    const result = await executeTool(name, req.body || {}, ctx);
    res.json({
      ...result,
      pendingAction: ctx.lastPending || null,
      pendingActions: getOpenPendingActions(),
      steps: ctx.steps,
    });
  } catch (error) {
    next(error);
  }
});

/* ── Screenshot previews ──────────────────────────────────────────────────── */
app.use('/api/screenshots', express.static(screenshotsDir, { fallthrough: false, maxAge: '1h', index: false }));

/* ── API 404 ──────────────────────────────────────────────────────────────── */
app.use('/api', (req, res) => {
  res.status(404).json({ error: 'API route not found.' });
});

/* ── Frontend static build (production and preview) ───────────────────────── */
const frontendDist = path.join(projectRoot, 'frontend', 'dist');
if (fs.existsSync(path.join(frontendDist, 'index.html'))) {
  app.use(express.static(frontendDist, { index: false, maxAge: '1h' }));
  app.get('*', (req, res, next) => {
    if (req.path.startsWith('/api') || req.path.startsWith('/ws')) {
      next();
      return;
    }
    res.sendFile(path.join(frontendDist, 'index.html'));
  });
} else {
  app.get('/', (req, res) => {
    res
      .status(200)
      .type('text/plain')
      .send('J.A.R.V.I.S. backend is online. Run "npm run dev" and open http://localhost:5173, or build the frontend and restart.');
  });
}

/* ── Error handler ────────────────────────────────────────────────────────── */
app.use((error, req, res, next) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  const status = error.status || error.statusCode || 500;
  console.error('[server] request failed:', error.message);
  res.status(status).json({ error: status === 500 ? 'The local backend ran into an unexpected error.' : error.message });
});

/* ── Start ────────────────────────────────────────────────────────────────── */
const server = http.createServer(app);
attachWebSocket(server);
attachVoiceSocket(server);

server.listen(PORT, HOST, () => {
  console.log(`[jarvis] backend online at http://${HOST}:${PORT}`);
  console.log(`[jarvis] local tools: ${toolNames().length} · TTS: Fish Audio streaming · database: local SQLite`);
  logActivity({ type: 'system', title: 'JARVIS core online', detail: `Local backend listening on ${HOST}:${PORT}`, status: 'ok' });
  initializeAppIndex()
    .then(() => console.log(`[jarvis] app index ready: ${countApps()} entries`))
    .catch((error) => console.warn('[jarvis] app scan failed:', error.message));
});

server.on('error', (error) => {
  if (error.code === 'EADDRINUSE') {
    console.error(`[jarvis] port ${PORT} is already in use. Set PORT to a free port.`);
  } else {
    console.error('[jarvis] server error:', error.message);
  }
  process.exitCode = 1;
});

function shutdown() {
  closeVoice();
  closeAllTtsSessions();
  closeWebSockets();
  server.close(() => process.exit(0));
  setTimeout(() => process.exit(0), 1500).unref();
}
process.on('SIGINT', shutdown);
process.on('SIGTERM', shutdown);
