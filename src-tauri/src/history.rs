//! Local-only dictation history in SQLite. Text and metadata; never audio.
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub id: i64,
    pub ts_ms: i64,
    pub text: String,
    pub lang: String,
    pub duration_ms: i64,
    pub app: Option<String>,
}

pub struct History {
    conn: Mutex<Connection>,
}

pub fn db_path() -> Result<PathBuf> {
    Ok(crate::settings::config_dir()?.join("history.sqlite"))
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl History {
    pub fn open() -> Result<History> {
        let p = db_path()?;
        std::fs::create_dir_all(p.parent().unwrap())?;
        let conn = Connection::open(&p).with_context(|| format!("open {}", p.display()))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS entries (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               ts_ms INTEGER NOT NULL,
               text TEXT NOT NULL,
               lang TEXT NOT NULL,
               duration_ms INTEGER NOT NULL DEFAULT 0,
               app TEXT
             );
             CREATE INDEX IF NOT EXISTS entries_ts ON entries(ts_ms);",
        )?;
        Ok(History { conn: Mutex::new(conn) })
    }

    pub fn add(&self, text: &str, lang: &str, duration_ms: i64, app: Option<&str>) -> Result<i64> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO entries (ts_ms, text, lang, duration_ms, app) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![now_ms(), text, lang, duration_ms, app],
        )?;
        Ok(c.last_insert_rowid())
    }

    pub fn list(&self, limit: u32, query: Option<&str>) -> Result<Vec<Entry>> {
        let c = self.conn.lock().unwrap();
        let mut out = Vec::new();
        let map = |r: &rusqlite::Row| -> rusqlite::Result<Entry> {
            Ok(Entry { id: r.get(0)?, ts_ms: r.get(1)?, text: r.get(2)?, lang: r.get(3)?, duration_ms: r.get(4)?, app: r.get(5)? })
        };
        match query.map(str::trim).filter(|q| !q.is_empty()) {
            Some(q) => {
                let mut st = c.prepare("SELECT id, ts_ms, text, lang, duration_ms, app FROM entries WHERE text LIKE ?1 ORDER BY ts_ms DESC LIMIT ?2")?;
                for e in st.query_map(params![format!("%{q}%"), limit], map)? {
                    out.push(e?);
                }
            }
            None => {
                let mut st = c.prepare("SELECT id, ts_ms, text, lang, duration_ms, app FROM entries ORDER BY ts_ms DESC LIMIT ?1")?;
                for e in st.query_map(params![limit], map)? {
                    out.push(e?);
                }
            }
        }
        Ok(out)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.conn.lock().unwrap().execute("DELETE FROM entries WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear(&self) -> Result<()> {
        self.conn.lock().unwrap().execute("DELETE FROM entries", [])?;
        Ok(())
    }

    /// Remove entries older than `days`. 0 = keep forever.
    pub fn prune(&self, days: u32) -> Result<usize> {
        if days == 0 {
            return Ok(0);
        }
        let cutoff = now_ms() - days as i64 * 86_400_000;
        Ok(self.conn.lock().unwrap().execute("DELETE FROM entries WHERE ts_ms < ?1", params![cutoff])?)
    }

    pub fn count(&self) -> Result<i64> {
        Ok(self.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?)
    }
}
