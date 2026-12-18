//! SQLite session store: one database file per captured session (D-014).
//!
//! Schema follows `docs/design/ARCHITECTURE.md` §2.4. Each `wrap` process
//! owns exactly one store file, so multi-process write contention is avoided
//! by construction; aggregation (`stats`, `tui`) scans the sessions
//! directory and reads many files.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::frame::{Direction, Frame, FrameKind};

/// Convenience error type for store/relay operations.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Current time as microseconds since the Unix epoch.
pub fn now_us() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as i64)
        .unwrap_or(0)
}

/// One row of the `sessions` table.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRow {
    /// Internal row id (always 1 in a per-session file; use `uid` outside).
    pub id: i64,
    /// Globally unique session id: `<server>-<started_us>`.
    pub uid: String,
    /// Human label for the wrapped server.
    pub server_name: String,
    pub started_at_us: i64,
    pub ended_at_us: Option<i64>,
    pub transport: String,
    pub protocol_version: Option<String>,
    pub client_info: Option<String>,
    pub server_info: Option<String>,
    /// Redacted argv of the wrapped server command.
    pub command: String,
    /// Records the recorder had to drop because its channel was full.
    pub dropped_records: i64,
}

/// One row of the `frames` table.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameRow {
    pub rowid: i64,
    pub session_id: i64,
    pub seq: i64,
    pub ts_us: i64,
    pub direction: String,
    pub kind: String,
    pub method: Option<String>,
    pub rpc_id: Option<String>,
    pub request_id: Option<i64>,
    pub latency_us: Option<i64>,
    pub result_type: Option<String>,
    pub is_error: bool,
    pub error_code: Option<i64>,
    pub payload_bytes: i64,
    pub raw: String,
}

/// One row of the `manifests` table (a `tools/list` snapshot).
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestRow {
    pub rowid: i64,
    pub session_id: i64,
    pub ts_us: i64,
    pub hash: String,
    /// Canonical compact JSON of the tools array (sorted keys).
    pub canonical: String,
    pub est_tokens: i64,
}

/// Current on-disk schema version, stored in `PRAGMA user_version` (D-034).
///
/// Version 1 is the v0.1.0 layout. Files written before versioning existed
/// carry `user_version = 0` and are the same layout without the marker:
/// readers treat 0 as 1, and the writer stamps 1 on open. Bump this only
/// together with a migration in `migrate_to_current` and a golden fixture
/// of the previous version's DDL in the tests.
pub const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 5000;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS sessions (
    id               INTEGER PRIMARY KEY,
    uid              TEXT NOT NULL UNIQUE,
    server_name      TEXT NOT NULL,
    started_at_us    INTEGER NOT NULL,
    ended_at_us      INTEGER,
    transport        TEXT NOT NULL,
    protocol_version TEXT,
    client_info      TEXT,
    server_info      TEXT,
    command          TEXT NOT NULL,
    dropped_records  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS frames (
    id            INTEGER PRIMARY KEY,
    session_id    INTEGER NOT NULL REFERENCES sessions(id),
    seq           INTEGER NOT NULL,
    ts_us         INTEGER NOT NULL,
    direction     TEXT NOT NULL CHECK (direction IN ('c2s', 's2c')),
    kind          TEXT NOT NULL,
    method        TEXT,
    rpc_id        TEXT,
    request_id    INTEGER REFERENCES frames(id),
    latency_us    INTEGER,
    result_type   TEXT,
    is_error      INTEGER NOT NULL DEFAULT 0,
    error_code    INTEGER,
    payload_bytes INTEGER NOT NULL,
    raw           TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS frames_session_seq ON frames(session_id, seq);
CREATE INDEX IF NOT EXISTS frames_request     ON frames(request_id);

CREATE TABLE IF NOT EXISTS manifests (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    ts_us       INTEGER NOT NULL,
    hash        TEXT NOT NULL,
    canonical   TEXT NOT NULL,
    est_tokens  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS manifests_session ON manifests(session_id, ts_us);
";

/// A SQLite store bound to one session file.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Open (creating if needed) the store at `path` and ensure the schema.
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        Ok(Store { conn })
    }

    /// Open an existing store read-only (readers must never mutate a session
    /// file; WAL databases need the writer's `-shm` file, which is present
    /// while a session is live and checkpoints away on close).
    ///
    /// A store written by a newer schema than this binary understands is
    /// refused rather than misread (D-034).
    pub fn open_existing(path: &Path) -> Result<Store> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let stored = schema_version(&conn)?;
        if stored > SCHEMA_VERSION {
            return Err(format!(
                "store schema v{stored} is newer than this binary understands (v{SCHEMA_VERSION}); upgrade mcpflight to read {}",
                path.display()
            )
            .into());
        }
        Ok(Store { conn })
    }

    /// The `user_version` marker of this store (0 = pre-versioning v0.1 file).
    pub fn schema_version(&self) -> Result<i64> {
        Ok(schema_version(&self.conn)?)
    }

    /// Borrow the raw connection (for batched recorder transactions).
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Borrow the raw connection mutably.
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Begin a session row; returns its internal id.
    pub fn create_session(
        &self,
        uid: &str,
        server_name: &str,
        command: &str,
        transport: &str,
        started_at_us: i64,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO sessions (uid, server_name, started_at_us, transport, command)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![uid, server_name, started_at_us, transport, command],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Mark a session ended.
    pub fn end_session(&self, session_id: i64, ended_at_us: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET ended_at_us = ?1 WHERE id = ?2",
            params![ended_at_us, session_id],
        )?;
        Ok(())
    }

    /// Mark a session ended and persist its dropped-record count.
    pub fn finish_session(
        &self,
        session_id: i64,
        ended_at_us: i64,
        dropped_records: i64,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET ended_at_us = ?1, dropped_records = ?2 WHERE id = ?3",
            params![ended_at_us, dropped_records, session_id],
        )?;
        Ok(())
    }

    /// Update protocol metadata captured from handshake frames. Only
    /// non-`None` fields are written.
    pub fn update_session_info(
        &self,
        session_id: i64,
        protocol_version: Option<&str>,
        client_info: Option<&str>,
        server_info: Option<&str>,
    ) -> Result<()> {
        if let Some(v) = protocol_version {
            self.conn.execute(
                "UPDATE sessions SET protocol_version = ?1 WHERE id = ?2 AND protocol_version IS NULL",
                params![v, session_id],
            )?;
        }
        if let Some(v) = client_info {
            self.conn.execute(
                "UPDATE sessions SET client_info = ?1 WHERE id = ?2 AND client_info IS NULL",
                params![v, session_id],
            )?;
        }
        if let Some(v) = server_info {
            self.conn.execute(
                "UPDATE sessions SET server_info = ?1 WHERE id = ?2 AND server_info IS NULL",
                params![v, session_id],
            )?;
        }
        Ok(())
    }

    /// Insert one frame; returns its rowid.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_frame(
        &self,
        session_id: i64,
        seq: i64,
        ts_us: i64,
        frame: &Frame,
        stored_raw: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO frames (session_id, seq, ts_us, direction, kind, method, rpc_id,
                                 result_type, is_error, error_code, payload_bytes, raw)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                session_id,
                seq,
                ts_us,
                frame.direction.as_str(),
                kind_str(frame.kind),
                frame.method,
                frame.rpc_id.as_ref().map(|id| id.as_text()),
                frame.result_type,
                frame.is_error() as i64,
                frame.error_code,
                frame.payload_bytes as i64,
                stored_raw,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Link a response/error frame to its request and record latency.
    pub fn set_pairing(
        &self,
        response_rowid: i64,
        request_rowid: i64,
        latency_us: i64,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE frames SET request_id = ?1, latency_us = ?2 WHERE id = ?3",
            params![request_rowid, latency_us, response_rowid],
        )?;
        Ok(())
    }

    /// Record a tool-manifest snapshot. Returns the new rowid.
    pub fn insert_manifest(
        &self,
        session_id: i64,
        ts_us: i64,
        hash: &str,
        canonical: &str,
        est_tokens: i64,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO manifests (session_id, ts_us, hash, canonical, est_tokens)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, ts_us, hash, canonical, est_tokens],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Hash of the most recent manifest for a session, if any.
    pub fn last_manifest_hash(&self, session_id: i64) -> Result<Option<String>> {
        let hash = self
            .conn
            .query_row(
                "SELECT hash FROM manifests WHERE session_id = ?1 ORDER BY id DESC LIMIT 1",
                params![session_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(hash)
    }

    /// Run a read-only SQL query (the `mcpflight query` escape hatch, P2-11).
    ///
    /// Read-only is enforced in layers, because each one alone is bypassable:
    /// the store is opened read-only (SQLite refuses writes to *this* file),
    /// `query_only` refuses writes to anything else, and a deny-by-default
    /// authorizer stops the statements that escape both - `ATTACH`,
    /// `VACUUM INTO`, and `PRAGMA query_only = 0` (SQLite's own docs are
    /// explicit that the pragma alone is not a boundary).
    ///
    /// Returns column names and up to `limit` rows as JSON values (blobs
    /// decode lossily).
    pub fn run_query(
        &mut self,
        sql: &str,
        limit: usize,
    ) -> Result<(Vec<String>, Vec<Vec<serde_json::Value>>)> {
        use rusqlite::hooks::{AuthAction, Authorization};

        self.conn.pragma_update(None, "query_only", true)?;
        self.conn
            .authorizer(Some(|ctx: rusqlite::hooks::AuthContext<'_>| {
                match ctx.action {
                    // Reads, SELECTs, scalar functions and recursive CTEs are
                    // all a query legitimately needs.
                    AuthAction::Select
                    | AuthAction::Read { .. }
                    | AuthAction::Function { .. }
                    | AuthAction::Recursive => Authorization::Allow,
                    // Everything else - ATTACH, PRAGMA, writes, DDL - denied.
                    _ => Authorization::Deny,
                }
            }))?;

        let mut stmt = self.conn.prepare(sql)?;
        let columns: Vec<String> = stmt.column_names().map(str::to_string).collect();
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            if out.len() >= limit {
                break;
            }
            let mut values = Vec::with_capacity(columns.len());
            for i in 0..columns.len() {
                let v: rusqlite::types::Value = row.get(i)?;
                values.push(match v {
                    rusqlite::types::Value::Null => serde_json::Value::Null,
                    rusqlite::types::Value::Integer(n) => serde_json::json!(n),
                    rusqlite::types::Value::Real(f) => serde_json::Number::from_f64(f)
                        .map_or(serde_json::Value::Null, serde_json::Value::Number),
                    rusqlite::types::Value::Text(s) => serde_json::Value::String(s),
                    rusqlite::types::Value::Blob(b) => {
                        serde_json::Value::String(String::from_utf8_lossy(&b).into_owned())
                    }
                });
            }
            out.push(values);
        }
        Ok((columns, out))
    }

    /// All session rows in this file (normally exactly one).
    pub fn list_sessions(&self) -> Result<Vec<SessionRow>> {
        let sql = format!(
            "SELECT id, uid, server_name, started_at_us, ended_at_us, transport,
                    protocol_version, client_info, server_info, command, {}
             FROM sessions ORDER BY started_at_us",
            dropped_records_expr(&self.conn)
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_session)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Find a session by uid in this file.
    pub fn session_by_uid(&self, uid: &str) -> Result<Option<SessionRow>> {
        let sql = format!(
            "SELECT id, uid, server_name, started_at_us, ended_at_us, transport,
                    protocol_version, client_info, server_info, command, {}
             FROM sessions WHERE uid = ?1",
            dropped_records_expr(&self.conn)
        );
        let row = self
            .conn
            .query_row(&sql, params![uid], row_to_session)
            .optional()?;
        Ok(row)
    }

    /// Load all frames of a session in wire order.
    pub fn load_frames(&self, session_id: i64) -> Result<Vec<FrameRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, seq, ts_us, direction, kind, method, rpc_id,
                    request_id, latency_us, result_type, is_error, error_code,
                    payload_bytes, raw
             FROM frames WHERE session_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![session_id], row_to_frame)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Load frames committed after `after_rowid` (live tail), in insert order.
    ///
    /// Row ids are monotonic within one store file, which is all a tail of a
    /// single session needs (one session per file, D-014).
    pub fn load_frames_after(&self, session_id: i64, after_rowid: i64) -> Result<Vec<FrameRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, seq, ts_us, direction, kind, method, rpc_id,
                    request_id, latency_us, result_type, is_error, error_code,
                    payload_bytes, raw
             FROM frames WHERE session_id = ?1 AND id > ?2 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![session_id, after_rowid], row_to_frame)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Load all manifests of a session in capture order.
    pub fn load_manifests(&self, session_id: i64) -> Result<Vec<ManifestRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, session_id, ts_us, hash, canonical, est_tokens
             FROM manifests WHERE session_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            Ok(ManifestRow {
                rowid: row.get(0)?,
                session_id: row.get(1)?,
                ts_us: row.get(2)?,
                hash: row.get(3)?,
                canonical: row.get(4)?,
                est_tokens: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Number of frames stored for a session.
    pub fn count_frames(&self, session_id: i64) -> Result<i64> {
        let n = self.conn.query_row(
            "SELECT COUNT(*) FROM frames WHERE session_id = ?1",
            params![session_id],
            |row| row.get::<_, i64>(0),
        )?;
        Ok(n)
    }
}

/// Bring a database written by an older build up to the current schema.
/// New files already have every column (the `CREATE TABLE IF NOT EXISTS`
/// above is a no-op for them); old files get the additive columns here.
///
/// Version policy (D-034): a marker newer than this binary is refused with a
/// clear message; an older marker runs the additive steps and is re-stamped.
/// Each future bump of `SCHEMA_VERSION` adds its step here plus a golden
/// fixture of the previous version in the tests.
fn migrate(conn: &Connection) -> Result<()> {
    let stored: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if stored > SCHEMA_VERSION {
        return Err(format!(
            "store schema v{stored} is newer than this binary understands (v{SCHEMA_VERSION}); upgrade mcpflight before writing"
        )
        .into());
    }
    if !has_column(conn, "sessions", "dropped_records")? {
        conn.execute_batch(
            "ALTER TABLE sessions ADD COLUMN dropped_records INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    // v0 (no marker, v0.1 layout) -> v1: layout already identical; the
    // additive steps above are the whole migration. Stamp the marker.
    if stored < SCHEMA_VERSION {
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    Ok(())
}

/// Read the stored `PRAGMA user_version` (0 when the file predates markers).
fn schema_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
}

/// Whether `table` has a column named `column` (`table` is always an
/// internal constant, never user input).
fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

/// SELECT expression for `dropped_records`. Readers open old files
/// read-only (D-023) and cannot run the migration, so a missing column
/// reads as zero instead of failing the query.
fn dropped_records_expr(conn: &Connection) -> &'static str {
    if has_column(conn, "sessions", "dropped_records").unwrap_or(false) {
        "dropped_records"
    } else {
        "0 AS dropped_records"
    }
}

fn row_to_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRow> {
    Ok(SessionRow {
        id: row.get(0)?,
        uid: row.get(1)?,
        server_name: row.get(2)?,
        started_at_us: row.get(3)?,
        ended_at_us: row.get(4)?,
        transport: row.get(5)?,
        protocol_version: row.get(6)?,
        client_info: row.get(7)?,
        server_info: row.get(8)?,
        command: row.get(9)?,
        dropped_records: row.get(10)?,
    })
}

/// One `frames` row from a query selecting the canonical column order used by
/// `load_frames` / `load_frames_after`.
fn row_to_frame(row: &rusqlite::Row<'_>) -> rusqlite::Result<FrameRow> {
    Ok(FrameRow {
        rowid: row.get(0)?,
        session_id: row.get(1)?,
        seq: row.get(2)?,
        ts_us: row.get(3)?,
        direction: row.get(4)?,
        kind: row.get(5)?,
        method: row.get(6)?,
        rpc_id: row.get(7)?,
        request_id: row.get(8)?,
        latency_us: row.get(9)?,
        result_type: row.get(10)?,
        is_error: row.get::<_, i64>(11)? != 0,
        error_code: row.get(12)?,
        payload_bytes: row.get(13)?,
        raw: row.get(14)?,
    })
}

/// Stable text form of a frame kind, as stored in the database.
pub fn kind_str(kind: FrameKind) -> &'static str {
    match kind {
        FrameKind::Request => "request",
        FrameKind::Notification => "notification",
        FrameKind::Response => "response",
        FrameKind::Error => "error",
        FrameKind::Invalid => "invalid",
    }
}

/// Reconstruct a [`Direction`] from its stored text form.
pub fn direction_from_str(s: &str) -> Direction {
    if s == "s2c" {
        Direction::ServerToClient
    } else {
        Direction::ClientToServer
    }
}

/// Canonical compact JSON: parses and re-serializes with object keys sorted
/// recursively, so equal values produce equal strings regardless of input key
/// order or whitespace - independent of serde_json's map implementation
/// (which is insertion-ordered in this build). Used for manifest hashes and
/// replay argument matching.
pub fn canonical_json(raw_or_value: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(raw_or_value).ok()?;
    Some(canonical_value(&value))
}

/// Canonical compact JSON of an already-parsed value (see `canonical_json`).
pub fn canonical_value(value: &serde_json::Value) -> String {
    sort_value(value.clone()).to_string()
}

/// Recursively rebuild a JSON value with object keys in lexicographic order.
fn sort_value(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k, sort_value(v)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sort_value).collect()),
        other => other,
    }
}

/// SHA-256 hex digest of a string (manifest identity / trace ids).
pub fn sha256_hex(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// HMAC-SHA256 hex digest (RFC 2104) - keyed manifest identity (D-033).
///
/// Keying the hash of a manifest means a change confined to a redacted field
/// still moves the drift/dedup key, while the stored value stays a secret no
/// dictionary can attack.
pub fn hmac_sha256_hex(key: &[u8], text: &str) -> String {
    use sha2::{Digest, Sha256};
    const BLOCK: usize = 64;
    let mut k = [0u8; BLOCK];
    if key.len() > BLOCK {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(text.as_bytes());
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner);
    outer
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Format epoch microseconds as `YYYY-MM-DD HH:MM:SS.mmm` (UTC).
/// Civil-from-days algorithm (Howard Hinnant), no date crate needed.
pub fn format_ts_us(ts_us: i64) -> String {
    let secs = ts_us.div_euclid(1_000_000);
    let micros = ts_us.rem_euclid(1_000_000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let (hh, mm, ss) = (tod / 3600, (tod % 3600) / 60, tod % 60);

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!(
        "{year:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}.{:03}",
        micros / 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ts_format_epoch_and_known_dates() {
        assert_eq!(format_ts_us(0), "1970-01-01 00:00:00.000");
        assert_eq!(format_ts_us(86_400_000_000), "1970-01-02 00:00:00.000");
        // 2026-12-14T00:00:00Z = 1797206400 s
        assert_eq!(
            format_ts_us(1_797_206_400_000_000),
            "2026-12-14 00:00:00.000"
        );
    }

    #[test]
    fn canonical_json_sorts_keys() {
        let a = canonical_json(r#"{"b":1,"a":{"y":2,"x":3}}"#).unwrap();
        let b = canonical_json(r#"{"a":{"x":3,"y":2},"b":1}"#).unwrap();
        assert_eq!(a, b);
        assert_eq!(a, r#"{"a":{"x":3,"y":2},"b":1}"#);
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn hmac_matches_rfc4231_vectors() {
        // RFC 4231 test case 1: key = 0x0b * 20, data = "Hi There".
        assert_eq!(
            hmac_sha256_hex(&[0x0bu8; 20], "Hi There"),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // RFC 4231 test case 2: key = "Jefe".
        assert_eq!(
            hmac_sha256_hex(b"Jefe", "what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // Keys longer than the block size are hashed first (cases 6/7 shape).
        let long = [0xaau8; 131];
        assert_eq!(hmac_sha256_hex(&long, "x").len(), 64);
    }

    #[test]
    fn canonical_value_sorts_keys_recursively() {
        let v: serde_json::Value = serde_json::from_str(r#"{"b":1,"a":{"d":2,"c":3}}"#).unwrap();
        assert_eq!(canonical_value(&v), r#"{"a":{"c":3,"d":2},"b":1}"#);
    }

    #[test]
    fn store_roundtrip_in_temp_file() {
        let dir = std::env::temp_dir().join(format!("mcpflight-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("roundtrip.db");
        let _ = std::fs::remove_file(&path);

        let mut store = Store::open(&path).unwrap();
        let sid = store
            .create_session("echo-123", "echo", "fake-server", "stdio", 1000)
            .unwrap();
        let frame = Frame::parse(
            Direction::ClientToServer,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        )
        .unwrap();
        let rid = store
            .insert_frame(sid, 0, 1100, &frame, &frame.raw)
            .unwrap();
        let tx = store.conn_mut().transaction().unwrap();
        tx.execute(
            "UPDATE frames SET request_id = ?1 WHERE id = ?1",
            params![rid],
        )
        .unwrap();
        tx.commit().unwrap();
        store.end_session(sid, 2000).unwrap();

        let sessions = store.list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].uid, "echo-123");
        assert_eq!(sessions[0].ended_at_us, Some(2000));
        assert_eq!(sessions[0].dropped_records, 0);

        let frames = store.load_frames(sid).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].method.as_deref(), Some("tools/list"));
        assert_eq!(store.count_frames(sid).unwrap(), 1);

        // Live tail: only frames committed after the cursor come back.
        let frame2 = Frame::parse(
            Direction::ServerToClient,
            r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#,
        )
        .unwrap();
        let rid2 = store
            .insert_frame(sid, 1, 1200, &frame2, &frame2.raw)
            .unwrap();
        let tail = store.load_frames_after(sid, rid).unwrap();
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].rowid, rid2);
        assert!(store.load_frames_after(sid, rid2).unwrap().is_empty());

        drop(store);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(dir.join("roundtrip.db-wal"));
        let _ = std::fs::remove_file(dir.join("roundtrip.db-shm"));
    }

    #[test]
    fn migrates_old_sessions_table_and_persists_dropped_records() {
        let dir =
            std::env::temp_dir().join(format!("mcpflight-test-{}-migrate", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.db");
        let _ = std::fs::remove_file(&path);

        // A sessions table written by the previous schema (no dropped_records).
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE sessions (
                    id               INTEGER PRIMARY KEY,
                    uid              TEXT NOT NULL UNIQUE,
                    server_name      TEXT NOT NULL,
                    started_at_us    INTEGER NOT NULL,
                    ended_at_us      INTEGER,
                    transport        TEXT NOT NULL,
                    protocol_version TEXT,
                    client_info      TEXT,
                    server_info      TEXT,
                    command          TEXT NOT NULL
                );
                INSERT INTO sessions (uid, server_name, started_at_us, transport, command)
                VALUES ('old-1', 'old', 1, 'stdio', 'fake');",
            )
            .unwrap();
        }

        // Readers open old files read-only and must not fail on the missing
        // column (they report zero).
        let reader = Store::open_existing(&path).unwrap();
        assert_eq!(
            reader
                .session_by_uid("old-1")
                .unwrap()
                .unwrap()
                .dropped_records,
            0
        );
        drop(reader);

        // The writer migrates in place and can persist the counter.
        let store = Store::open(&path).unwrap();
        let row = store.session_by_uid("old-1").unwrap().unwrap();
        assert_eq!(row.dropped_records, 0);
        store.finish_session(row.id, 2, 7).unwrap();
        let row = store.session_by_uid("old-1").unwrap().unwrap();
        assert_eq!(row.ended_at_us, Some(2));
        assert_eq!(row.dropped_records, 7);
        drop(store);

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(dir.join("old.db-wal"));
        let _ = std::fs::remove_file(dir.join("old.db-shm"));
    }

    /// The exact DDL shipped in v0.1.0 (before `user_version` markers, D-034).
    /// Golden fixture: this string must never be "updated" to match SCHEMA -
    /// it represents files already on users' disks.
    const V01_DDL: &str = "
        CREATE TABLE sessions (
            id               INTEGER PRIMARY KEY,
            uid              TEXT NOT NULL UNIQUE,
            server_name      TEXT NOT NULL,
            started_at_us    INTEGER NOT NULL,
            ended_at_us      INTEGER,
            transport        TEXT NOT NULL,
            protocol_version TEXT,
            client_info      TEXT,
            server_info      TEXT,
            command          TEXT NOT NULL,
            dropped_records  INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE frames (
            id            INTEGER PRIMARY KEY,
            session_id    INTEGER NOT NULL REFERENCES sessions(id),
            seq           INTEGER NOT NULL,
            ts_us         INTEGER NOT NULL,
            direction     TEXT NOT NULL CHECK (direction IN ('c2s', 's2c')),
            kind          TEXT NOT NULL,
            method        TEXT,
            rpc_id        TEXT,
            request_id    INTEGER REFERENCES frames(id),
            latency_us    INTEGER,
            result_type   TEXT,
            is_error      INTEGER NOT NULL DEFAULT 0,
            error_code    INTEGER,
            payload_bytes INTEGER NOT NULL,
            raw           TEXT NOT NULL
        );
        CREATE INDEX frames_session_seq ON frames(session_id, seq);
        CREATE INDEX frames_request     ON frames(request_id);
        CREATE TABLE manifests (
            id          INTEGER PRIMARY KEY,
            session_id  INTEGER NOT NULL REFERENCES sessions(id),
            ts_us       INTEGER NOT NULL,
            hash        TEXT NOT NULL,
            canonical   TEXT NOT NULL,
            est_tokens  INTEGER NOT NULL
        );
        CREATE INDEX manifests_session ON manifests(session_id, ts_us);
        INSERT INTO sessions (id, uid, server_name, started_at_us, ended_at_us,
                              transport, command, dropped_records)
        VALUES (1, 'v01-1', 'echo', 1000, 2000, 'stdio', 'fake-server', 3);
        INSERT INTO frames (session_id, seq, ts_us, direction, kind, method,
                            rpc_id, payload_bytes, raw)
        VALUES (1, 0, 1100, 'c2s', 'request', 'tools/list', '1', 51,
                '{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}');
        INSERT INTO manifests (session_id, ts_us, hash, canonical, est_tokens)
        VALUES (1, 1100, 'abc123', '[{\"name\":\"echo\"}]', 9);
    ";

    #[test]
    fn v01_store_opens_stamps_and_refuses_newer_schema() {
        let dir = std::env::temp_dir().join(format!("mcpflight-test-{}-v01", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("v01.db");
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }

        // Build the golden v0.1 file exactly as v0.1.0 wrote it (no marker).
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(V01_DDL).unwrap();
            let marker: i64 = conn
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(marker, 0, "fixture must start unmarked");
        }

        // Read-only open reads the data and does not stamp (readers never write).
        let reader = Store::open_existing(&path).unwrap();
        assert_eq!(reader.schema_version().unwrap(), 0);
        let session = reader.session_by_uid("v01-1").unwrap().unwrap();
        assert_eq!(session.dropped_records, 3);
        let frames = reader.load_frames(1).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].method.as_deref(), Some("tools/list"));
        assert_eq!(reader.load_manifests(1).unwrap().len(), 1);
        drop(reader);

        // Writer open stamps SCHEMA_VERSION and preserves every row.
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(store.load_frames(1).unwrap().len(), 1);
        drop(store);

        // A file claiming a newer schema is refused on BOTH open paths.
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
                .unwrap();
        }
        assert!(Store::open_existing(&path).is_err());
        match Store::open(&path) {
            Ok(_) => panic!("newer schema must be refused on the writer path too"),
            Err(e) => assert!(
                format!("{e}").contains("newer"),
                "refusal must be clear: {e}"
            ),
        }

        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn run_query_reads_and_refuses_writes_on_read_only_store() {
        let dir = std::env::temp_dir().join(format!("mcpflight-test-{}-query", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("q.db");
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
        {
            let store = Store::open(&path).unwrap();
            let sid = store
                .create_session("q-1", "echo", "fake", "stdio", 1000)
                .unwrap();
            let frame = Frame::parse(
                Direction::ClientToServer,
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
            )
            .unwrap();
            store
                .insert_frame(sid, 0, 1100, &frame, &frame.raw)
                .unwrap();
        }

        let mut reader = Store::open_existing(&path).unwrap();
        let (columns, rows) = reader
            .run_query(
                "SELECT method, COUNT(*) AS n FROM frames GROUP BY method",
                10,
            )
            .unwrap();
        assert_eq!(columns, vec!["method", "n"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][0], serde_json::json!("tools/list"));
        assert_eq!(rows[0][1], serde_json::json!(1));

        // The read-only connection refuses writes at the SQLite level.
        assert!(reader.run_query("DELETE FROM frames", 10).is_err());

        // ... and the authorizer refuses what a read-only handle alone still
        // allows: ATTACH, VACUUM INTO and turning query_only back off.
        let outside =
            std::env::temp_dir().join(format!("mcpflight-query-escape-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&outside);
        let attach = format!("ATTACH DATABASE '{}' AS outside", outside.display());
        assert!(
            reader.run_query(&attach, 10).is_err(),
            "ATTACH must be denied"
        );
        assert!(!outside.exists(), "a denied ATTACH creates no file");
        let vacuum = format!("VACUUM INTO '{}'", outside.display());
        assert!(
            reader.run_query(&vacuum, 10).is_err(),
            "VACUUM INTO must be denied"
        );
        assert!(
            !outside.exists() || std::fs::metadata(&outside).map(|m| m.len()).unwrap_or(1) == 0,
            "a denied VACUUM INTO writes no data"
        );
        assert!(
            reader.run_query("PRAGMA query_only = 0", 10).is_err(),
            "the pragma must not be switched off by the SQL"
        );
        assert!(
            reader
                .run_query("INSERT INTO frames (session_id) VALUES (1)", 10)
                .is_err()
        );
        let _ = std::fs::remove_file(&outside);

        drop(reader);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }
}
