import { DatabaseSync } from 'node:sqlite';
import { dbPath } from './config.js';

export const db = new DatabaseSync(dbPath);
db.exec('PRAGMA journal_mode = WAL;');
db.exec('PRAGMA foreign_keys = ON;');

db.exec(`
  CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    meta TEXT,
    created_at TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS memories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT UNIQUE NOT NULL,
    value TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'note',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS activities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    type TEXT NOT NULL,
    title TEXT NOT NULL,
    detail TEXT,
    status TEXT NOT NULL DEFAULT 'ok',
    meta TEXT,
    created_at TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS drafts (
    id TEXT PRIMARY KEY,
    to_addr TEXT NOT NULL,
    subject TEXT NOT NULL,
    body TEXT NOT NULL,
    in_reply_to TEXT,
    references_text TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    recipient_name TEXT,
    created_at TEXT NOT NULL,
    sent_at TEXT
  );
  CREATE TABLE IF NOT EXISTS pending_actions (
    id TEXT PRIMARY KEY,
    type TEXT NOT NULL,
    payload TEXT NOT NULL,
    summary TEXT NOT NULL,
    detail TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    created_at TEXT NOT NULL,
    resolved_at TEXT
  );
  CREATE TABLE IF NOT EXISTS runtime_state (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at TEXT NOT NULL
  );
  CREATE TABLE IF NOT EXISTS apps (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    path TEXT NOT NULL,
    args TEXT NOT NULL DEFAULT '[]',
    source TEXT NOT NULL DEFAULT 'manual',
    kind TEXT NOT NULL DEFAULT 'app',
    launch_type TEXT NOT NULL DEFAULT 'path',
    process_name TEXT,
    icon TEXT,
    installed INTEGER NOT NULL DEFAULT 1,
    launch_count INTEGER NOT NULL DEFAULT 0,
    last_launched_at TEXT,
    updated_at TEXT NOT NULL,
    UNIQUE(name, path)
  );
`);

const now = () => new Date().toISOString();
const parseJson = (value, fallback = null) => {
  if (value === null || value === undefined || value === '') return fallback;
  try {
    return JSON.parse(value);
  } catch {
    return fallback;
  }
};

/* ── Settings key/value store ─────────────────────────────────────────────── */
export function getStoredJson(key) {
  const row = db.prepare('SELECT value FROM settings WHERE key = ?').get(key);
  return row ? parseJson(row.value, {}) : {};
}

export function setStoredJson(key, value) {
  db.prepare(
    `INSERT INTO settings (key, value, updated_at) VALUES (?, ?, ?)
     ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
  ).run(key, JSON.stringify(value), now());
}

/* ── Runtime state (small values such as last email context) ─────────────── */
export function getState(key, fallback = null) {
  const row = db.prepare('SELECT value FROM runtime_state WHERE key = ?').get(key);
  return row ? parseJson(row.value, fallback) : fallback;
}

export function setState(key, value) {
  db.prepare(
    `INSERT INTO runtime_state (key, value, updated_at) VALUES (?, ?, ?)
     ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
  ).run(key, JSON.stringify(value), now());
}

/* ── Messages ─────────────────────────────────────────────────────────────── */
function hydrateMessage(row) {
  if (!row) return null;
  const meta = parseJson(row.meta, {}) || {};
  return {
    id: row.id,
    role: row.role,
    content: row.content,
    steps: Array.isArray(meta.steps) ? meta.steps : [],
    source: meta.source || 'text',
    provider: meta.provider || null,
    created_at: row.created_at,
  };
}

export function addMessage(role, content, meta = {}) {
  const info = db
    .prepare('INSERT INTO messages (role, content, meta, created_at) VALUES (?, ?, ?, ?)')
    .run(role, String(content), JSON.stringify(meta || {}), now());
  const row = db.prepare('SELECT * FROM messages WHERE id = ?').get(Number(info.lastInsertRowid));
  return hydrateMessage(row);
}

export function recentMessages(limit = 24) {
  const rows = db
    .prepare('SELECT * FROM (SELECT * FROM messages ORDER BY id DESC LIMIT ?) ORDER BY id ASC')
    .all(limit);
  return rows.map(hydrateMessage);
}

export function listMessages(limit = 80) {
  const rows = db
    .prepare('SELECT * FROM (SELECT * FROM messages ORDER BY id DESC LIMIT ?) ORDER BY id ASC')
    .all(limit);
  return rows.map(hydrateMessage);
}

export function clearMessages() {
  db.exec('DELETE FROM messages;');
}

/* ── Memories ─────────────────────────────────────────────────────────────── */
export function upsertMemory({ key, value, kind = 'note' }) {
  const stamp = now();
  const existing = key ? db.prepare('SELECT * FROM memories WHERE key = ?').get(key) : null;
  if (existing) {
    db.prepare('UPDATE memories SET value = ?, kind = ?, updated_at = ? WHERE id = ?').run(
      value,
      kind || existing.kind,
      stamp,
      existing.id
    );
    return db.prepare('SELECT * FROM memories WHERE id = ?').get(existing.id);
  }
  const finalKey = key || `note-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
  const info = db
    .prepare('INSERT INTO memories (key, value, kind, created_at, updated_at) VALUES (?, ?, ?, ?, ?)')
    .run(finalKey, value, kind || 'note', stamp, stamp);
  return db.prepare('SELECT * FROM memories WHERE id = ?').get(Number(info.lastInsertRowid));
}

export function listMemories(limit = 50) {
  return db.prepare('SELECT * FROM memories ORDER BY updated_at DESC LIMIT ?').all(limit);
}

export function deleteMemory(id) {
  db.prepare('DELETE FROM memories WHERE id = ?').run(id);
}

export function countMemories() {
  return db.prepare('SELECT COUNT(*) AS c FROM memories').get().c;
}

/* ── Activities ───────────────────────────────────────────────────────────── */
function hydrateActivity(row) {
  if (!row) return null;
  return {
    id: row.id,
    type: row.type,
    title: row.title,
    detail: row.detail || '',
    status: row.status,
    meta: parseJson(row.meta, {}) || {},
    created_at: row.created_at,
  };
}

export function addActivity({ type = 'system', title, detail = '', status = 'ok', meta = {} }) {
  const info = db
    .prepare('INSERT INTO activities (type, title, detail, status, meta, created_at) VALUES (?, ?, ?, ?, ?, ?)')
    .run(type, String(title), String(detail || ''), status, JSON.stringify(meta || {}), now());
  // Keep the table compact.
  db.exec(`DELETE FROM activities WHERE id NOT IN (SELECT id FROM activities ORDER BY id DESC LIMIT 250);`);
  return hydrateActivity(db.prepare('SELECT * FROM activities WHERE id = ?').get(Number(info.lastInsertRowid)));
}

export function listActivities(limit = 60) {
  return db.prepare('SELECT * FROM activities ORDER BY id DESC LIMIT ?').all(limit).map(hydrateActivity);
}

export function clearActivities() {
  db.exec('DELETE FROM activities;');
}

/* ── Drafts ───────────────────────────────────────────────────────────────── */
export function createDraft({ id, to, subject, body, inReplyTo = '', references = '', recipientName = '' }) {
  db.prepare(
    `INSERT INTO drafts (id, to_addr, subject, body, in_reply_to, references_text, status, recipient_name, created_at)
     VALUES (?, ?, ?, ?, ?, ?, 'pending', ?, ?)`
  ).run(id, to, subject, body, inReplyTo || '', references || '', recipientName || '', now());
  return getDraft(id);
}

export function getDraft(id) {
  const row = db.prepare('SELECT * FROM drafts WHERE id = ?').get(id);
  if (!row) return null;
  return {
    id: row.id,
    to: row.to_addr,
    subject: row.subject,
    body: row.body,
    inReplyTo: row.in_reply_to || '',
    references: row.references_text || '',
    status: row.status,
    recipientName: row.recipient_name || '',
    created_at: row.created_at,
    sentAt: row.sent_at,
  };
}

export function setDraftStatus(id, status) {
  db.prepare('UPDATE drafts SET status = ?, sent_at = ? WHERE id = ?').run(
    status,
    status === 'sent' ? now() : null,
    id
  );
}

/* ── Pending actions (confirmations) ──────────────────────────────────────── */
function hydratePending(row) {
  if (!row) return null;
  return {
    id: row.id,
    type: row.type,
    payload: parseJson(row.payload, {}) || {},
    summary: row.summary,
    detail: row.detail || '',
    status: row.status,
    created_at: row.created_at,
    resolved_at: row.resolved_at,
  };
}

export function createPending({ id, type, payload, summary, detail = '' }) {
  db.prepare(
    `INSERT INTO pending_actions (id, type, payload, summary, detail, status, created_at)
     VALUES (?, ?, ?, ?, ?, 'pending', ?)`
  ).run(id, type, JSON.stringify(payload || {}), summary, detail, now());
  return getPending(id);
}

export function getPending(id) {
  return hydratePending(db.prepare('SELECT * FROM pending_actions WHERE id = ?').get(id));
}

export function latestPendingAction(type = null) {
  const row = type
    ? db.prepare("SELECT * FROM pending_actions WHERE status = 'pending' AND type = ? ORDER BY created_at DESC LIMIT 1").get(type)
    : db.prepare("SELECT * FROM pending_actions WHERE status = 'pending' ORDER BY created_at DESC LIMIT 1").get();
  return hydratePending(row);
}

export function listPendingActions() {
  return db
    .prepare("SELECT * FROM pending_actions WHERE status = 'pending' ORDER BY created_at DESC LIMIT 10")
    .all()
    .map(hydratePending);
}

export function resolvePending(id, status) {
  db.prepare("UPDATE pending_actions SET status = ?, resolved_at = ? WHERE id = ? AND status = 'pending'").run(
    status,
    now(),
    id
  );
  return getPending(id);
}

/* ── App index ────────────────────────────────────────────────────────────── */
function hydrateApp(row) {
  if (!row) return null;
  return {
    id: row.id,
    name: row.name,
    path: row.path,
    args: parseJson(row.args, []) || [],
    source: row.source,
    kind: row.kind,
    launchType: row.launch_type,
    processName: row.process_name || '',
    icon: row.icon || '',
    installed: !!row.installed,
    launchCount: row.launch_count,
    lastLaunchedAt: row.last_launched_at,
    updatedAt: row.updated_at,
  };
}

export function listApps({ query = '', kind = '' } = {}) {
  const rows = db.prepare('SELECT * FROM apps ORDER BY launch_count DESC, name COLLATE NOCASE ASC').all();
  const q = String(query || '').trim().toLowerCase();
  return rows
    .map(hydrateApp)
    .filter((app) => {
      if (kind && app.kind !== kind) return false;
      if (!q) return true;
      return app.name.toLowerCase().includes(q) || app.path.toLowerCase().includes(q);
    });
}

export function countApps() {
  return db.prepare('SELECT COUNT(*) AS c FROM apps').get().c;
}

export function getAppByRowId(id) {
  return hydrateApp(db.prepare('SELECT * FROM apps WHERE id = ?').get(Number(id)));
}

/**
 * Replace the scanned part of the index while keeping custom entries and
 * launch counters for entries that were seen again.
 */
export function replaceScannedApps(entries, lastScanIso) {
  const previous = new Map();
  for (const row of db.prepare('SELECT id, name, path, launch_count, last_launched_at FROM apps').all()) {
    previous.set(`${row.name.toLowerCase()}::${row.path.toLowerCase()}`, row);
  }
  db.exec('BEGIN');
  try {
    db.prepare("DELETE FROM apps WHERE source != 'custom'").run();
    const insert = db.prepare(
      `INSERT INTO apps (name, path, args, source, kind, launch_type, process_name, icon, installed, launch_count, last_launched_at, updated_at)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?)
       ON CONFLICT(name, path) DO UPDATE SET
         args = excluded.args, source = excluded.source, kind = excluded.kind,
         launch_type = excluded.launch_type, process_name = excluded.process_name,
         icon = excluded.icon, installed = 1, updated_at = excluded.updated_at`
    );
    for (const app of entries) {
      const prev = previous.get(`${app.name.toLowerCase()}::${app.path.toLowerCase()}`);
      insert.run(
        app.name,
        app.path,
        JSON.stringify(app.args || []),
        app.source || 'manual',
        app.kind || 'app',
        app.launchType || 'path',
        app.processName || '',
        app.icon || '',
        prev?.launch_count || 0,
        prev?.last_launched_at || null,
        lastScanIso
      );
    }
    db.prepare("DELETE FROM apps WHERE source != 'custom' AND updated_at != ?").run(lastScanIso);
    db.exec('COMMIT');
  } catch (error) {
    db.exec('ROLLBACK');
    throw error;
  }
}

export function recordAppLaunch(id) {
  db.prepare(
    'UPDATE apps SET launch_count = launch_count + 1, last_launched_at = ?, updated_at = ? WHERE id = ?'
  ).run(now(), now(), Number(id));
}

export function replaceCustomApps(customApps) {
  db.exec('BEGIN');
  try {
    db.prepare("DELETE FROM apps WHERE source = 'custom'").run();
    const insert = db.prepare(
      `INSERT INTO apps (name, path, args, source, kind, launch_type, process_name, icon, installed, updated_at)
       VALUES (?, ?, ?, 'custom', ?, ?, ?, '', 1, ?)
       ON CONFLICT(name, path) DO UPDATE SET
         args = excluded.args, kind = excluded.kind, launch_type = excluded.launch_type, updated_at = excluded.updated_at`
    );
    for (const app of customApps || []) {
      const launchType = app.launchType || (app.path.startsWith('steam://') || app.path.startsWith('com.epicgames') ? 'uri' : 'path');
      insert.run(
        app.name,
        app.path,
        JSON.stringify(app.args || []),
        app.kind || 'app',
        launchType,
        app.processName || '',
        now()
      );
    }
    db.exec('COMMIT');
  } catch (error) {
    db.exec('ROLLBACK');
    throw error;
  }
}

export { now };
