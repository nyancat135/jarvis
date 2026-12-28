'use strict';

/**
 * Starts the local J.A.R.V.I.S. backend for the desktop shell.
 * Reuses a backend that is already running on the same port (for example one
 * started with `npm run dev`), otherwise spawns backend/src/server.js and
 * waits until /api/health answers.
 */

const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');

async function probeHealth(baseUrl, timeoutMs = 900) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(`${baseUrl}/api/health`, { signal: controller.signal });
    if (!res.ok) return null;
    const data = await res.json();
    return data && data.name === 'J.A.R.V.I.S.' ? data : null;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

function waitForHealth(baseUrl, { timeoutMs = 25000, isStopped = () => false } = {}) {
  return new Promise((resolve) => {
    const started = Date.now();
    const tick = async () => {
      if (isStopped()) {
        resolve({ ok: false, error: 'The local backend stopped while starting.' });
        return;
      }
      const health = await probeHealth(baseUrl, 800);
      if (health) {
        resolve({ ok: true, health });
        return;
      }
      if (Date.now() - started > timeoutMs) {
        resolve({ ok: false, error: 'The local backend did not answer in time.' });
        return;
      }
      setTimeout(tick, 350);
    };
    tick();
  });
}

function trySpawn(cmd, args, options) {
  return new Promise((resolve) => {
    let child;
    try {
      child = spawn(cmd, args, options);
    } catch (error) {
      resolve({ error });
      return;
    }
    let settled = false;
    const finish = (result) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      child.removeListener('spawn', onSpawn);
      child.removeListener('error', onError);
      resolve(result);
    };
    const timer = setTimeout(() => finish({ child }), 2500);
    const onSpawn = () => finish({ child });
    const onError = (error) => finish({ error });
    child.once('spawn', onSpawn);
    child.once('error', onError);
  });
}

async function ensureBackend({ baseUrl, port, projectRoot, logDir, log = () => {} }) {
  const existing = await probeHealth(baseUrl);
  if (existing) {
    log(`reusing the backend already running at ${baseUrl}`);
    return { started: false, reused: true, stop: () => {} };
  }

  const entry = path.join(projectRoot, 'backend', 'src', 'server.js');
  if (!fs.existsSync(entry)) {
    return { started: false, reused: false, error: `Backend entry not found: ${entry}`, stop: () => {} };
  }

  fs.mkdirSync(logDir, { recursive: true });
  const logFile = path.join(logDir, 'backend.log');
  const baseEnv = { ...process.env, PORT: String(port), HOST: '127.0.0.1' };

  // Prefer the system Node (the app requires Node 22.13+ anyway). Electron's
  // built-in Node is the fallback when `node` is not on PATH.
  const candidates = [];
  if (process.env.JARVIS_NODE) candidates.push({ cmd: process.env.JARVIS_NODE, env: baseEnv });
  candidates.push({ cmd: 'node', env: baseEnv });
  candidates.push({ cmd: process.execPath, env: { ...baseEnv, ELECTRON_RUN_AS_NODE: '1' } });

  let lastError = 'The local backend could not start.';
  for (const candidate of candidates) {
    let logFd;
    try {
      logFd = fs.openSync(logFile, 'a');
    } catch (error) {
      return { started: false, reused: false, error: `Cannot write the backend log: ${error.message}`, logFile, stop: () => {} };
    }
    const attempt = await trySpawn(candidate.cmd, [entry], {
      cwd: projectRoot,
      env: candidate.env,
      stdio: ['ignore', logFd, logFd],
      windowsHide: true,
    });
    try {
      fs.closeSync(logFd);
    } catch {
      // The child keeps its own copy.
    }
    if (attempt.error || !attempt.child) {
      lastError = attempt.error?.message || lastError;
      continue;
    }
    const child = attempt.child;
    let exited = false;
    let exitCode = null;
    child.on('exit', (code) => {
      exited = true;
      exitCode = code;
      log(`backend process exited (code ${code})`);
    });
    const health = await waitForHealth(baseUrl, { timeoutMs: 25000, isStopped: () => exited });
    if (health.ok) {
      log(`backend ready at ${baseUrl} (pid ${child.pid})`);
      return {
        started: true,
        reused: false,
        child,
        pid: child.pid,
        logFile,
        stop: () => {
          if (exited) return;
          try {
            child.kill();
          } catch {
            // Ignore.
          }
        },
      };
    }
    lastError = `${health.error}${exitCode !== null ? ` (exit code ${exitCode})` : ''}`;
    try {
      if (!exited) child.kill();
    } catch {
      // Ignore.
    }
    if (health.error !== 'The local backend stopped while starting.') break;
  }

  let tail = '';
  try {
    const raw = fs.readFileSync(logFile, 'utf8');
    tail = raw.trim().split('\n').slice(-4).join('\n');
  } catch {
    // Ignore.
  }
  return {
    started: false,
    reused: false,
    error: `${lastError}${tail ? `\n\n${tail}` : ''}`,
    logFile,
    stop: () => {},
  };
}

module.exports = { probeHealth, waitForHealth, ensureBackend };
