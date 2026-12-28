use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::util::now_iso;

/// Thread-safe SQLite wrapper. Mirrors `backend/src/db.js` (same schema, same JSON shapes).
pub struct Db {
    conn: Mutex<Connection>,
    data_dir: PathBuf,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub steps: Vec<Value>,
    pub source: String,
    pub provider: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Memory {
    pub id: i64,
    pub key: String,
    pub value: String,
    pub kind: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Activity {
    pub id: i64,
    #[serde(rename = "type")]
    pub activity_type: String,
    pub title: String,
    pub detail: String,
    pub status: String,
    pub meta: Value,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Draft {
    pub id: String,
    pub to: String,
    pub subject: String,
    pub body: String,
    #[serde(rename = "inReplyTo")]
    pub in_reply_to: String,
    pub references: String,
    pub status: String,
    #[serde(rename = "recipientName")]
    pub recipient_name: String,
    pub created_at: String,
    #[serde(rename = "sentAt")]
    pub sent_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingAction {
    pub id: String,
    #[serde(rename = "type")]
    pub action_type: String,
    pub payload: Value,
    pub summary: String,
    pub detail: String,
    pub status: String,
    pub created_at: String,
    pub resolved_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub args: Vec<String>,
    pub source: String,
    pub kind: String,
    #[serde(rename = "launchType")]
    pub launch_type: String,
    #[serde(rename = "processName")]
    pub process_name: String,
    pub icon: String,
    pub installed: bool,
    #[serde(rename = "launchCount")]
    pub launch_count: i64,
    #[serde(rename = "lastLaunchedAt")]
    pub last_launched_at: Option<String>,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
}

/// Input for `replace_scanned_apps`.
#[derive(Clone, Debug, Default)]
pub struct ScannedApp {
    pub name: String,
    pub path: String,
    pub args: Vec<String>,
    pub source: String,
    pub kind: String,
    pub launch_type: String,
    pub process_name: String,
    pub icon: String,
}

fn parse_json(value: Option<String>, fallback: Value) -> Value {
    match value {
        Some(raw) if !raw.is_empty() => serde_json::from_str(&raw).unwrap_or(fallback),
        _ => fallback,
    }
}

fn row_to_message(row: &Row<'_>) -> rusqlite::Result<Message> {
    let meta_raw: Option<String> = row.get("meta")?;
    let meta = parse_json(meta_raw, json!({}));
    let steps = meta
        .get("steps")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let source = meta
        .get("source")
        .and_then(|v| v.as_str())
        .unwrap_or("text")
        .to_string();
    let provider = meta
        .get("provider")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Ok(Message {
        id: row.get("id")?,
        role: row.get("role")?,
        content: row.get("content")?,
        steps,
        source,
        provider,
        created_at: row.get("created_at")?,
    })
}

fn row_to_memory(row: &Row<'_>) -> rusqlite::Result<Memory> {
    Ok(Memory {
        id: row.get("id")?,
        key: row.get("key")?,
        value: row.get("value")?,
        kind: row.get("kind")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn row_to_activity(row: &Row<'_>) -> rusqlite::Result<Activity> {
    let meta_raw: Option<String> = row.get("meta")?;
    let detail: Option<String> = row.get("detail")?;
    Ok(Activity {
        id: row.get("id")?,
        activity_type: row.get("type")?,
        title: row.get("title")?,
        detail: detail.unwrap_or_default(),
        status: row.get("status")?,
        meta: parse_json(meta_raw, json!({})),
        created_at: row.get("created_at")?,
    })
}

fn row_to_draft(row: &Row<'_>) -> rusqlite::Result<Draft> {
    Ok(Draft {
        id: row.get("id")?,
        to: row.get("to_addr")?,
        subject: row.get("subject")?,
        body: row.get("body")?,
        in_reply_to: row.get::<_, Option<String>>("in_reply_to")?.unwrap_or_default(),
        references: row
            .get::<_, Option<String>>("references_text")?
            .unwrap_or_default(),
        status: row.get("status")?,
        recipient_name: row
            .get::<_, Option<String>>("recipient_name")?
            .unwrap_or_default(),
        created_at: row.get("created_at")?,
        sent_at: row.get("sent_at")?,
    })
}

fn row_to_pending(row: &Row<'_>) -> rusqlite::Result<PendingAction> {
    let payload_raw: Option<String> = row.get("payload")?;
    let detail: Option<String> = row.get("detail")?;
    Ok(PendingAction {
        id: row.get("id")?,
        action_type: row.get("type")?,
        payload: parse_json(payload_raw, json!({})),
        summary: row.get("summary")?,
        detail: detail.unwrap_or_default(),
        status: row.get("status")?,
        created_at: row.get("created_at")?,
        resolved_at: row.get("resolved_at")?,
    })
}

fn row_to_app(row: &Row<'_>) -> rusqlite::Result<AppEntry> {
    let args_raw: Option<String> = row.get("args")?;
    let args = match parse_json(args_raw, json!([])) {
        Value::Array(items) => items
            .into_iter()
            .map(|v| match v {
                Value::String(s) => s,
                other => other.to_string(),
            })
            .collect(),
        Value::String(s) => s.split_whitespace().map(|p| p.to_string()).collect(),
        _ => Vec::new(),
    };
    let installed: i64 = row.get("installed")?;
    Ok(AppEntry {
        id: row.get("id")?,
        name: row.get("name")?,
        path: row.get("path")?,
        args,
        source: row.get("source")?,
        kind: row.get("kind")?,
        launch_type: row.get("launch_type")?,
        process_name: row.get::<_, Option<String>>("process_name")?.unwrap_or_default(),
        icon: row.get::<_, Option<String>>("icon")?.unwrap_or_default(),
        installed: installed != 0,
        launch_count: row.get("launch_count")?,
        last_launched_at: row.get("last_launched_at")?,
        updated_at: row.get("updated_at")?,
    })
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create data folder {}", parent.display()))?;
        }
        let conn = Connection::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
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
            "#,
        )
        .context("cannot create database tables")?;
        let data_dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        Ok(Db {
            conn: Mutex::new(conn),
            data_dir,
        })
    }

    /// Folder that holds the database (the app data folder).
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /* ── Settings key/value store ─────────────────────────────────────────── */

    pub fn get_stored_json(&self, key: &str) -> Value {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key = ?", params![key], |row| row.get(0))
            .optional()
            .ok()
            .flatten();
        parse_json(raw, json!({}))
    }

    pub fn set_stored_json(&self, key: &str, value: &Value) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value.to_string(), now_iso()],
        )?;
        Ok(())
    }

    /* ── Runtime state ────────────────────────────────────────────────────── */

    pub fn get_state(&self, key: &str) -> Option<Value> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row("SELECT value FROM runtime_state WHERE key = ?", params![key], |row| row.get(0))
            .optional()
            .ok()
            .flatten();
        raw.and_then(|text| serde_json::from_str(&text).ok())
    }

    pub fn set_state(&self, key: &str, value: &Value) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO runtime_state (key, value, updated_at) VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value.to_string(), now_iso()],
        )?;
        Ok(())
    }

    /* ── Messages ─────────────────────────────────────────────────────────── */

    pub fn add_message(&self, role: &str, content: &str, meta: Value) -> Result<Message> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO messages (role, content, meta, created_at) VALUES (?, ?, ?, ?)",
            params![role, content, meta.to_string(), now_iso()],
        )?;
        let id = conn.last_insert_rowid();
        let message = conn.query_row("SELECT * FROM messages WHERE id = ?", params![id], row_to_message)?;
        Ok(message)
    }

    pub fn recent_messages(&self, limit: i64) -> Result<Vec<Message>> {
        self.list_messages(limit)
    }

    pub fn list_messages(&self, limit: i64) -> Result<Vec<Message>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT * FROM (SELECT * FROM messages ORDER BY id DESC LIMIT ?) ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![limit], row_to_message)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn clear_messages(&self) -> Result<()> {
        let conn = self.lock();
        conn.execute_batch("DELETE FROM messages;")?;
        Ok(())
    }

    /* ── Memories ─────────────────────────────────────────────────────────── */

    pub fn upsert_memory(&self, key: Option<&str>, value: &str, kind: &str) -> Result<Memory> {
        let conn = self.lock();
        let stamp = now_iso();
        let clean_key = key.map(|k| k.trim()).filter(|k| !k.is_empty());
        let existing_id: Option<i64> = match clean_key {
            Some(k) => conn
                .query_row("SELECT id FROM memories WHERE key = ?", params![k], |row| row.get(0))
                .optional()?,
            None => None,
        };
        if let Some(id) = existing_id {
            let existing_kind: String = conn.query_row("SELECT kind FROM memories WHERE id = ?", params![id], |r| r.get(0))?;
            let next_kind = if kind.is_empty() { existing_kind } else { kind.to_string() };
            conn.execute(
                "UPDATE memories SET value = ?, kind = ?, updated_at = ? WHERE id = ?",
                params![value, next_kind, stamp, id],
            )?;
            let memory = conn.query_row("SELECT * FROM memories WHERE id = ?", params![id], row_to_memory)?;
            return Ok(memory);
        }
        let final_key = match clean_key {
            Some(k) => k.to_string(),
            None => format!(
                "note-{}-{}",
                chrono::Utc::now().timestamp_millis().to_string(),
                &uuid::Uuid::new_v4().simple().to_string()[..4]
            ),
        };
        let final_kind = if kind.is_empty() { "note" } else { kind };
        conn.execute(
            "INSERT INTO memories (key, value, kind, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
            params![final_key, value, final_kind, stamp, stamp],
        )?;
        let id = conn.last_insert_rowid();
        let memory = conn.query_row("SELECT * FROM memories WHERE id = ?", params![id], row_to_memory)?;
        Ok(memory)
    }

    pub fn list_memories(&self, limit: i64) -> Result<Vec<Memory>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM memories ORDER BY updated_at DESC LIMIT ?")?;
        let rows = stmt.query_map(params![limit], row_to_memory)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_memory(&self, id: i64) -> Result<()> {
        let conn = self.lock();
        conn.execute("DELETE FROM memories WHERE id = ?", params![id])?;
        Ok(())
    }

    pub fn count_memories(&self) -> i64 {
        let conn = self.lock();
        conn.query_row("SELECT COUNT(*) FROM memories", [], |row| row.get(0)).unwrap_or(0)
    }

    /* ── Activities ───────────────────────────────────────────────────────── */

    pub fn add_activity(
        &self,
        activity_type: &str,
        title: &str,
        detail: &str,
        status: &str,
        meta: Value,
    ) -> Result<Activity> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO activities (type, title, detail, status, meta, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            params![activity_type, title, detail, status, meta.to_string(), now_iso()],
        )?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "DELETE FROM activities WHERE id NOT IN (SELECT id FROM activities ORDER BY id DESC LIMIT 250);",
            [],
        )?;
        let activity = conn.query_row("SELECT * FROM activities WHERE id = ?", params![id], row_to_activity)?;
        Ok(activity)
    }

    pub fn list_activities(&self, limit: i64) -> Result<Vec<Activity>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM activities ORDER BY id DESC LIMIT ?")?;
        let rows = stmt.query_map(params![limit], row_to_activity)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn clear_activities(&self) -> Result<()> {
        let conn = self.lock();
        conn.execute_batch("DELETE FROM activities;")?;
        Ok(())
    }

    /* ── Drafts ───────────────────────────────────────────────────────────── */

    pub fn create_draft(
        &self,
        id: &str,
        to: &str,
        subject: &str,
        body: &str,
        in_reply_to: &str,
        references: &str,
        recipient_name: &str,
    ) -> Result<Draft> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO drafts (id, to_addr, subject, body, in_reply_to, references_text, status, recipient_name, created_at)
             VALUES (?, ?, ?, ?, ?, ?, 'pending', ?, ?)",
            params![id, to, subject, body, in_reply_to, references, recipient_name, now_iso()],
        )?;
        let draft = conn.query_row("SELECT * FROM drafts WHERE id = ?", params![id], row_to_draft)?;
        Ok(draft)
    }

    pub fn get_draft(&self, id: &str) -> Result<Option<Draft>> {
        let conn = self.lock();
        let draft = conn.query_row("SELECT * FROM drafts WHERE id = ?", params![id], row_to_draft).optional()?;
        Ok(draft)
    }

    pub fn set_draft_status(&self, id: &str, status: &str) -> Result<()> {
        let conn = self.lock();
        let sent_at = if status == "sent" { Some(now_iso()) } else { None };
        conn.execute(
            "UPDATE drafts SET status = ?, sent_at = ? WHERE id = ?",
            params![status, sent_at, id],
        )?;
        Ok(())
    }

    /* ── Pending actions ──────────────────────────────────────────────────── */

    pub fn create_pending(
        &self,
        id: &str,
        action_type: &str,
        payload: &Value,
        summary: &str,
        detail: &str,
    ) -> Result<PendingAction> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO pending_actions (id, type, payload, summary, detail, status, created_at)
             VALUES (?, ?, ?, ?, ?, 'pending', ?)",
            params![id, action_type, payload.to_string(), summary, detail, now_iso()],
        )?;
        let action = conn.query_row("SELECT * FROM pending_actions WHERE id = ?", params![id], row_to_pending)?;
        Ok(action)
    }

    pub fn get_pending(&self, id: &str) -> Result<Option<PendingAction>> {
        let conn = self.lock();
        let action = conn
            .query_row("SELECT * FROM pending_actions WHERE id = ?", params![id], row_to_pending)
            .optional()?;
        Ok(action)
    }

    pub fn latest_pending_action(&self, action_type: Option<&str>) -> Result<Option<PendingAction>> {
        let conn = self.lock();
        let action = match action_type {
            Some(kind) => conn
                .query_row(
                    "SELECT * FROM pending_actions WHERE status = 'pending' AND type = ? ORDER BY created_at DESC LIMIT 1",
                    params![kind],
                    row_to_pending,
                )
                .optional()?,
            None => conn
                .query_row(
                    "SELECT * FROM pending_actions WHERE status = 'pending' ORDER BY created_at DESC LIMIT 1",
                    [],
                    row_to_pending,
                )
                .optional()?,
        };
        Ok(action)
    }

    pub fn list_pending_actions(&self) -> Result<Vec<PendingAction>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM pending_actions WHERE status = 'pending' ORDER BY created_at DESC LIMIT 10")?;
        let rows = stmt.query_map([], row_to_pending)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn resolve_pending(&self, id: &str, status: &str) -> Result<Option<PendingAction>> {
        let conn = self.lock();
        conn.execute(
            "UPDATE pending_actions SET status = ?, resolved_at = ? WHERE id = ? AND status = 'pending'",
            params![status, now_iso(), id],
        )?;
        drop(conn);
        self.get_pending(id)
    }

    /* ── App index ────────────────────────────────────────────────────────── */

    pub fn list_apps(&self, query: &str, kind: &str) -> Result<Vec<AppEntry>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM apps ORDER BY launch_count DESC, name COLLATE NOCASE ASC")?;
        let rows = stmt.query_map([], row_to_app)?;
        let q = query.trim().to_lowercase();
        let mut out = Vec::new();
        for row in rows {
            let app = row?;
            if !kind.is_empty() && app.kind != kind {
                continue;
            }
            if !q.is_empty()
                && !app.name.to_lowercase().contains(&q)
                && !app.path.to_lowercase().contains(&q)
            {
                continue;
            }
            out.push(app);
        }
        Ok(out)
    }

    pub fn count_apps(&self) -> i64 {
        let conn = self.lock();
        conn.query_row("SELECT COUNT(*) FROM apps", [], |row| row.get(0)).unwrap_or(0)
    }

    pub fn get_app_by_row_id(&self, id: i64) -> Result<Option<AppEntry>> {
        let conn = self.lock();
        let app = conn
            .query_row("SELECT * FROM apps WHERE id = ?", params![id], row_to_app)
            .optional()?;
        Ok(app)
    }

    /// Replace the scanned part of the index while keeping custom entries and
    /// launch counters for entries that were seen again.
    pub fn replace_scanned_apps(&self, entries: &[ScannedApp], last_scan_iso: &str) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut previous: std::collections::HashMap<String, (i64, Option<String>)> = std::collections::HashMap::new();
        {
            let mut stmt = tx.prepare("SELECT name, path, launch_count, last_launched_at FROM apps")?;
            let rows = stmt.query_map([], |row| {
                let name: String = row.get(0)?;
                let path: String = row.get(1)?;
                let count: i64 = row.get(2)?;
                let last: Option<String> = row.get(3)?;
                Ok((name, path, count, last))
            })?;
            for row in rows {
                let (name, path, count, last) = row?;
                previous.insert(format!("{}::{}", name.to_lowercase(), path.to_lowercase()), (count, last));
            }
        }
        tx.execute("DELETE FROM apps WHERE source != 'custom'", [])?;
        for app in entries {
            let prev = previous.get(&format!("{}::{}", app.name.to_lowercase(), app.path.to_lowercase()));
            let launch_count = prev.map(|(c, _)| *c).unwrap_or(0);
            let last_launched = prev.and_then(|(_, l)| l.clone());
            let source = if app.source.is_empty() { "manual" } else { app.source.as_str() };
            let kind = if app.kind.is_empty() { "app" } else { app.kind.as_str() };
            let launch_type = if app.launch_type.is_empty() { "path" } else { app.launch_type.as_str() };
            tx.execute(
                "INSERT INTO apps (name, path, args, source, kind, launch_type, process_name, icon, installed, launch_count, last_launched_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?)
                 ON CONFLICT(name, path) DO UPDATE SET
                   args = excluded.args, source = excluded.source, kind = excluded.kind,
                   launch_type = excluded.launch_type, process_name = excluded.process_name,
                   icon = excluded.icon, installed = 1, updated_at = excluded.updated_at",
                params![
                    app.name,
                    app.path,
                    serde_json::to_string(&app.args).unwrap_or_else(|_| "[]".into()),
                    source,
                    kind,
                    launch_type,
                    app.process_name,
                    app.icon,
                    launch_count,
                    last_launched,
                    last_scan_iso
                ],
            )?;
        }
        tx.execute(
            "DELETE FROM apps WHERE source != 'custom' AND updated_at != ?",
            params![last_scan_iso],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn record_app_launch(&self, id: i64) -> Result<()> {
        let conn = self.lock();
        let stamp = now_iso();
        conn.execute(
            "UPDATE apps SET launch_count = launch_count + 1, last_launched_at = ?, updated_at = ? WHERE id = ?",
            params![stamp, stamp, id],
        )?;
        Ok(())
    }

    /// Replace custom entries from settings-level `customApps` objects
    /// (`{id, name, path, args: string, kind}`).
    pub fn replace_custom_apps(&self, custom_apps: &[Value]) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM apps WHERE source = 'custom'", [])?;
        for app in custom_apps {
            let name = app.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            let path = app.get("path").and_then(|v| v.as_str()).unwrap_or("").trim();
            if name.is_empty() || path.is_empty() {
                continue;
            }
            let kind = if app.get("kind").and_then(|v| v.as_str()) == Some("game") { "game" } else { "app" };
            let launch_type = if path.starts_with("steam://") || path.starts_with("com.epicgames") { "uri" } else { "path" };
            let args: Vec<String> = match app.get("args") {
                Some(Value::Array(values)) => values
                    .iter()
                    .map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string()))
                    .collect(),
                Some(Value::String(s)) => s.split_whitespace().map(|p| p.to_string()).collect(),
                _ => Vec::new(),
            };
            let process_name = app.get("processName").and_then(|v| v.as_str()).unwrap_or("");
            tx.execute(
                "INSERT INTO apps (name, path, args, source, kind, launch_type, process_name, icon, installed, updated_at)
                 VALUES (?, ?, ?, 'custom', ?, ?, ?, '', 1, ?)
                 ON CONFLICT(name, path) DO UPDATE SET
                   args = excluded.args, kind = excluded.kind, launch_type = excluded.launch_type, updated_at = excluded.updated_at",
                params![
                    name,
                    path,
                    serde_json::to_string(&args).unwrap_or_else(|_| "[]".into()),
                    kind,
                    launch_type,
                    process_name,
                    now_iso()
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        let path = std::env::temp_dir().join(format!("jarvis-db-test-{}.sqlite", uuid::Uuid::new_v4()));
        Db::open(&path).expect("open temp db")
    }

    #[test]
    fn settings_and_state_roundtrip() {
        let db = temp_db();
        db.set_stored_json("app_settings", &json!({"wakeEnabled": true})).unwrap();
        assert_eq!(db.get_stored_json("app_settings")["wakeEnabled"], json!(true));
        db.set_state("last_email", &json!({"id": "x"})).unwrap();
        assert_eq!(db.get_state("last_email").unwrap()["id"], json!("x"));
        assert!(db.get_state("missing").is_none());
    }

    #[test]
    fn messages_memories_and_activities() {
        let db = temp_db();
        let msg = db.add_message("user", "hello", json!({"source": "voice", "steps": [{"tool": "x"}]})).unwrap();
        assert_eq!(msg.role, "user");
        assert_eq!(msg.source, "voice");
        assert_eq!(msg.steps.len(), 1);
        assert_eq!(db.list_messages(10).unwrap().len(), 1);
        db.clear_messages().unwrap();
        assert!(db.list_messages(10).unwrap().is_empty());

        let memory = db.upsert_memory(Some("favorite"), "VS Code", "note").unwrap();
        assert_eq!(memory.key, "favorite");
        let updated = db.upsert_memory(Some("favorite"), "Neovim", "note").unwrap();
        assert_eq!(updated.id, memory.id);
        assert_eq!(updated.value, "Neovim");
        assert_eq!(db.count_memories(), 1);
        db.delete_memory(memory.id).unwrap();
        assert_eq!(db.count_memories(), 0);

        let activity = db.add_activity("system", "Online", "detail", "ok", json!({})).unwrap();
        assert_eq!(activity.activity_type, "system");
        assert_eq!(activity.detail, "detail");
        assert_eq!(db.list_activities(10).unwrap().len(), 1);
    }

    #[test]
    fn drafts_and_pending_actions() {
        let db = temp_db();
        let draft = db
            .create_draft("d1", "a@b.c", "Subject", "Body", "", "", "Ann")
            .unwrap();
        assert_eq!(draft.to, "a@b.c");
        assert_eq!(draft.recipient_name, "Ann");
        db.set_draft_status("d1", "sent").unwrap();
        assert_eq!(db.get_draft("d1").unwrap().unwrap().status, "sent");
        assert!(db.get_draft("d1").unwrap().unwrap().sent_at.is_some());

        let action = db
            .create_pending("act-1", "run_shell", &json!({"command": "echo hi"}), "Run shell", "echo hi")
            .unwrap();
        assert_eq!(action.status, "pending");
        assert_eq!(db.list_pending_actions().unwrap().len(), 1);
        let resolved = db.resolve_pending("act-1", "confirmed").unwrap().unwrap();
        assert_eq!(resolved.status, "confirmed");
        assert!(db.latest_pending_action(Some("run_shell")).unwrap().is_none());
    }

    #[test]
    fn app_index_roundtrip() {
        let db = temp_db();
        let entries = vec![ScannedApp {
            name: "Firefox".into(),
            path: "/usr/share/applications/firefox.desktop".into(),
            args: vec![],
            source: "desktop".into(),
            kind: "app".into(),
            launch_type: "gtk-launch".into(),
            process_name: "firefox".into(),
            icon: "firefox".into(),
        }];
        db.replace_scanned_apps(&entries, "2026-01-01T00:00:00.000Z").unwrap();
        let apps = db.list_apps("fire", "").unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].launch_type, "gtk-launch");
        db.record_app_launch(apps[0].id).unwrap();
        let again = db.list_apps("", "").unwrap();
        assert_eq!(again[0].launch_count, 1);
        db.replace_custom_apps(&[json!({"name": "Game", "path": "steam://rungameid/1", "args": "", "kind": "game"})])
            .unwrap();
        let custom = db.list_apps("game", "").unwrap();
        assert_eq!(custom.len(), 1);
        assert_eq!(custom[0].launch_type, "uri");
        assert_eq!(custom[0].source, "custom");
    }
}
