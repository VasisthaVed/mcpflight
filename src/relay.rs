//! Transparent stdio relay: the capture path (ARCHITECTURE §2.2, D-006/D-014).
//!
//! Two pump threads forward bytes unchanged (stdin→child, child→stdout).
//! A copy of each line goes to a bounded recorder channel; if the recorder
//! falls behind, records are dropped and counted — never backpressure on
//! the agent. A writer thread owns the SQLite store, batches inserts in
//! `BEGIN IMMEDIATE` transactions, pairs requests/responses, captures
//! `tools/list` manifests, and harvests handshake metadata.
//!
//! Shutdown: client stdin EOF → child stdin closes → wait (5s) → kill.
//! Known limitation: `Child::kill` signals the direct child only; whole-tree
//! Job Object termination is the P1-1 spike follow-up (see research 06 Q6).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use rusqlite::params;
use serde_json::Value;

use crate::config;
use crate::frame::{Direction, Frame, FrameKind};
use crate::redact::{RedactPolicy, redact_line, scrub_text};
use crate::stats::estimate_tokens;
use crate::store::{Result, Store, now_us, sha256_hex};

/// One recorded copy of a forwarded line.
pub struct RecItem {
    pub ts_us: i64,
    pub direction: Direction,
    pub frame: Frame,
}

/// Options for one `wrap` invocation.
pub struct WrapOptions {
    pub server_name: Option<String>,
    pub policy: RedactPolicy,
}

/// Guess a display name for the wrapped server from its command line.
/// Launchers (`npx`, `uvx`, `node`, `python`, `cargo`, …) are skipped in
/// favor of a later token that looks like the actual server.
pub fn guess_server_name(command: &[String]) -> String {
    let launchers = [
        "npx", "uvx", "node", "nodejs", "python", "python3", "cargo", "deno", "bun", "pnpm", "yarn",
    ];
    let mut candidate: Option<String> = None;
    for token in command {
        let base = basename(token);
        if launchers.contains(&base.to_lowercase().as_str()) {
            continue;
        }
        if token.starts_with('-') {
            continue;
        }
        candidate = Some(base.clone());
        // Prefer a token that mentions a server/package once found.
        if base.contains("server") || base.contains('@') || base.contains('/') {
            break;
        }
    }
    sanitize_name(&candidate.unwrap_or_else(|| "server".to_string()))
}

fn basename(token: &str) -> String {
    let trimmed = token.trim_matches('"');
    let base = trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_string();
    let base = base.strip_suffix(".exe").unwrap_or(&base).to_string();
    let base = base.strip_suffix(".cmd").unwrap_or(&base).to_string();
    base.strip_suffix(".js").unwrap_or(&base).to_string()
}

/// Make a name safe for session ids / file names.
pub fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('-').trim_matches('.');
    if cleaned.is_empty() {
        "server".to_string()
    } else {
        cleaned.to_string()
    }
}

/// Batching recorder: owns the store between pump threads and SQLite.
pub struct Recorder {
    store: Store,
    session_id: i64,
    policy: RedactPolicy,
    seq: i64,
    pending_from_client: HashMap<String, (i64, i64)>,
    pending_from_server: HashMap<String, (i64, i64)>,
    last_manifest_hash: Option<String>,
}

impl Recorder {
    pub fn new(store: Store, session_id: i64, policy: RedactPolicy) -> Recorder {
        Recorder {
            store,
            session_id,
            policy,
            seq: 0,
            pending_from_client: HashMap::new(),
            pending_from_server: HashMap::new(),
            last_manifest_hash: None,
        }
    }

    /// Process one batch of recorded items in a single transaction.
    pub fn process_batch(&mut self, items: &[RecItem]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        // Manual BEGIN IMMEDIATE (not rusqlite::Transaction): the recorder
        // state must stay mutable while the connection is in use.
        self.store.conn().execute_batch("BEGIN IMMEDIATE")?;
        for item in items {
            if let Err(e) = self.process_one(item) {
                let _ = self.store.conn().execute_batch("ROLLBACK");
                return Err(e);
            }
        }
        self.store.conn().execute_batch("COMMIT")?;
        Ok(())
    }

    fn process_one(&mut self, item: &RecItem) -> Result<()> {
        let frame = &item.frame;
        let stored_raw = redact_line(&frame.raw, self.policy);
        let seq = self.seq;
        self.seq += 1;

        self.store.conn().execute(
            "INSERT INTO frames (session_id, seq, ts_us, direction, kind, method, rpc_id,
                                 result_type, is_error, error_code, payload_bytes, raw)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                self.session_id,
                seq,
                item.ts_us,
                frame.direction.as_str(),
                crate::store::kind_str(frame.kind),
                frame.method,
                frame.rpc_id.as_ref().map(|id| id.as_text()),
                frame.result_type,
                frame.is_error() as i64,
                frame.error_code,
                frame.payload_bytes as i64,
                stored_raw,
            ],
        )?;
        let rowid = self.store.conn().last_insert_rowid();

        // Pairing: requests register pending; responses/errors resolve them.
        match frame.kind {
            FrameKind::Request => {
                if let Some(id) = &frame.rpc_id {
                    let key = id.as_text();
                    match frame.direction {
                        Direction::ClientToServer => {
                            self.pending_from_client.insert(key, (rowid, item.ts_us));
                        }
                        Direction::ServerToClient => {
                            self.pending_from_server.insert(key, (rowid, item.ts_us));
                        }
                    }
                }
            }
            FrameKind::Response | FrameKind::Error => {
                if let Some(id) = &frame.rpc_id {
                    let key = id.as_text();
                    let pending = match frame.direction {
                        Direction::ServerToClient => self.pending_from_client.remove(&key),
                        Direction::ClientToServer => self.pending_from_server.remove(&key),
                    };
                    if let Some((req_rowid, req_ts)) = pending {
                        self.store.conn().execute(
                            "UPDATE frames SET request_id = ?1, latency_us = ?2 WHERE id = ?3",
                            params![req_rowid, (item.ts_us - req_ts).max(0), rowid],
                        )?;
                    }
                }
            }
            _ => {}
        }

        self.capture_metadata(item);
        self.capture_manifest(item);
        Ok(())
    }

    fn capture_metadata(&self, item: &RecItem) {
        let frame = &item.frame;
        let Ok(value) = serde_json::from_str::<Value>(&frame.raw) else {
            return;
        };
        // Client info from the handshake request (both protocol eras).
        if frame.direction == Direction::ClientToServer
            && matches!(
                frame.method.as_deref(),
                Some("initialize") | Some("server/discover")
            )
            && let Some(ci) = value.get("params").and_then(|p| p.get("clientInfo"))
        {
            let _ = self.store.conn().execute(
                "UPDATE sessions SET client_info = ?1 WHERE id = ?2 AND client_info IS NULL",
                params![redact_line(&ci.to_string(), self.policy), self.session_id],
            );
        }
        // Server info + protocol version from the handshake response.
        if frame.direction == Direction::ServerToClient
            && let Some(result) = value.get("result")
        {
            if let Some(pv) = result.get("protocolVersion").and_then(Value::as_str) {
                let _ = self.store.conn().execute(
                    "UPDATE sessions SET protocol_version = ?1 WHERE id = ?2 AND protocol_version IS NULL",
                    params![pv, self.session_id],
                );
            }
            if let Some(si) = result.get("serverInfo") {
                let _ = self.store.conn().execute(
                    "UPDATE sessions SET server_info = ?1 WHERE id = ?2 AND server_info IS NULL",
                    params![redact_line(&si.to_string(), self.policy), self.session_id],
                );
            }
        }
    }

    fn capture_manifest(&mut self, item: &RecItem) {
        let frame = &item.frame;
        if frame.direction != Direction::ServerToClient || frame.kind != FrameKind::Response {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(&frame.raw) else {
            return;
        };
        let Some(tools) = value
            .get("result")
            .and_then(|r| r.get("tools"))
            .and_then(Value::as_array)
        else {
            return;
        };
        // Canonical form: compact JSON (serde_json default map sorts keys).
        let canonical = redact_line(&Value::Array(tools.clone()).to_string(), self.policy);
        let hash = sha256_hex(&canonical);
        if self.last_manifest_hash.as_deref() == Some(hash.as_str()) {
            return;
        }
        let est = estimate_tokens(&canonical) as i64;
        let inserted = self.store.conn().execute(
            "INSERT INTO manifests (session_id, ts_us, hash, canonical, est_tokens)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![self.session_id, item.ts_us, hash, canonical, est],
        );
        if inserted.is_ok() {
            self.last_manifest_hash = Some(hash.to_string());
        }
    }

    /// Record the last manifest hash after a batch (keeps `&self` helpers
    /// simple while still deduplicating consecutive identical manifests).
    pub fn note_manifest_hash(&mut self, hash: &str) {
        self.last_manifest_hash = Some(hash.to_string());
    }

    pub fn last_manifest_hash(&self) -> Option<&str> {
        self.last_manifest_hash.as_deref()
    }
}

/// Update the recorder's manifest-dedup state from a server response.
/// Returns the canonical manifest JSON when a new manifest was stored.
fn manifest_of(item: &RecItem) -> Option<(String, String)> {
    let frame = &item.frame;
    if frame.direction != Direction::ServerToClient || frame.kind != FrameKind::Response {
        return None;
    }
    let value: Value = serde_json::from_str(&frame.raw).ok()?;
    let tools = value.get("result")?.get("tools")?.as_array()?;
    let canonical = Value::Array(tools.clone()).to_string();
    Some((sha256_hex(&canonical), canonical))
}

/// Writer thread body: drain the channel into the recorder, in batches.
fn writer_loop(rx: Receiver<RecItem>, mut recorder: Recorder) {
    while let Ok(first) = rx.recv() {
        let mut batch = vec![first];
        while batch.len() < 256 {
            match rx.try_recv() {
                Ok(item) => batch.push(item),
                Err(_) => break,
            }
        }
        // Dedup manifests before insert (capture_manifest checks too).
        let new_hashes: Vec<Option<String>> = batch
            .iter()
            .filter_map(manifest_of)
            .map(|(h, _)| Some(h))
            .collect();
        if let Err(e) = recorder.process_batch(&batch) {
            // Never silent (threat-model T7): a failed batch is logged to
            // stderr; the forwarded stream is unaffected either way.
            eprintln!(
                "mcpflight recorder: batch of {} frames failed: {e}",
                batch.len()
            );
        }
        for h in new_hashes.into_iter().flatten() {
            recorder.note_manifest_hash(&h);
        }
    }
}

fn pump<R: BufRead, W: Write>(
    mut input: R,
    mut output: W,
    direction: Direction,
    tx: &SyncSender<RecItem>,
    dropped: &AtomicUsize,
) {
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                // Forward first, unchanged — recording can never stall this.
                if output.write_all(line.as_bytes()).is_err() {
                    break;
                }
                let _ = output.flush();
                if let Some(frame) = Frame::parse(direction, &line) {
                    let item = RecItem {
                        ts_us: now_us(),
                        direction,
                        frame,
                    };
                    if tx.try_send(item).is_err() {
                        dropped.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
    }
}

/// Run one wrapped server session end-to-end. Returns the child exit code.
pub fn wrap(opts: &WrapOptions, command: &[String]) -> Result<i32> {
    if command.is_empty() {
        return Err("wrap: empty server command".into());
    }
    let sessions = config::ensure_sessions_dir()?;
    let started = now_us();
    let server_name = opts
        .server_name
        .clone()
        .map(|n| sanitize_name(&n))
        .unwrap_or_else(|| guess_server_name(command));
    let uid = format!("{server_name}-{started}");
    let db_path = sessions.join(format!("{uid}.db"));

    let command_display = if opts.policy.scrubs() {
        scrub_text(&command.join(" "))
    } else {
        command.join(" ")
    };

    let store = Store::open(&db_path)?;
    let session_id =
        store.create_session(&uid, &server_name, &command_display, "stdio", started)?;

    let mut child: Child = Command::new(&command[0])
        .args(&command[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let mut child_stdin = child.stdin.take().expect("child stdin piped");
    let child_stdout = child.stdout.take().expect("child stdout piped");

    let (tx, rx) = sync_channel::<RecItem>(4096);
    let dropped = Arc::new(AtomicUsize::new(0));

    let recorder = Recorder::new(store, session_id, opts.policy);
    let writer = std::thread::spawn(move || writer_loop(rx, recorder));

    // Client → server pump (our stdin → child stdin).
    let tx_c2s = tx.clone();
    let dropped_c2s = dropped.clone();
    let c2s = std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let reader = BufReader::new(stdin.lock());
        pump(
            reader,
            &mut child_stdin,
            Direction::ClientToServer,
            &tx_c2s,
            &dropped_c2s,
        );
        // Dropping child_stdin here signals EOF to the server (half-close).
    });

    // Server → client pump (child stdout → our stdout).
    let tx_s2c = tx.clone();
    let dropped_s2c = dropped.clone();
    let s2c = std::thread::spawn(move || {
        let reader = BufReader::new(child_stdout);
        let stdout = std::io::stdout();
        let mut handle = stdout.lock();
        pump(
            reader,
            &mut handle,
            Direction::ServerToClient,
            &tx_s2c,
            &dropped_s2c,
        );
    });

    let _ = c2s.join();

    // Wait for the child, then kill on timeout.
    let mut status = child.try_wait()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while status.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        status = child.try_wait()?;
    }
    if status.is_none() {
        let _ = child.kill();
        status = Some(child.wait()?);
    }

    let _ = s2c.join();
    drop(tx);
    let _ = writer.join();

    // Session end is recorded by reopening the store (writer owned the
    // original handle and has finished).
    if let Ok(store) = Store::open_existing(&db_path) {
        let _ = store.end_session(session_id, now_us());
    }

    eprintln!(
        "mcpflight wrap: session {uid} recorded (dropped={})",
        dropped.load(Ordering::Relaxed)
    );
    Ok(status.map(|s| s.code().unwrap_or(1)).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_names() {
        assert_eq!(
            guess_server_name(&[
                "npx".into(),
                "-y".into(),
                "@modelcontextprotocol/server-filesystem".into()
            ]),
            "server-filesystem"
        );
        assert_eq!(
            guess_server_name(&["uvx".into(), "mcp-server-github".into()]),
            "mcp-server-github"
        );
        assert_eq!(
            guess_server_name(&["C:\\tools\\my-server.exe".into()]),
            "my-server"
        );
        assert_eq!(guess_server_name(&[]), "server");
    }

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize_name("my server!"), "my-server");
        assert_eq!(sanitize_name("!!!"), "server");
        assert_eq!(sanitize_name("@scope/pkg"), "scope-pkg");
    }

    #[test]
    fn pump_forwards_verbatim_and_counts_drops_when_recorder_full() {
        use std::io::Cursor;
        let (tx, rx) = sync_channel::<RecItem>(1);
        // Fill the single channel slot so every pump try_send must drop.
        let filler = Frame::parse(
            Direction::ClientToServer,
            r#"{"jsonrpc":"2.0","id":0,"method":"ping"}"#,
        )
        .unwrap();
        tx.send(RecItem {
            ts_us: 0,
            direction: Direction::ClientToServer,
            frame: filler,
        })
        .unwrap();

        let input = Cursor::new(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
        );
        let mut sink: Vec<u8> = Vec::new();
        let dropped = AtomicUsize::new(0);
        pump(input, &mut sink, Direction::ClientToServer, &tx, &dropped);

        // Forwarding is byte-identical even though recording dropped both.
        assert_eq!(
            String::from_utf8(sink).unwrap(),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n"
        );
        assert_eq!(dropped.load(Ordering::Relaxed), 2);
        assert_eq!(rx.recv().unwrap().frame.method.as_deref(), Some("ping"));
    }

    #[test]
    fn recorder_pairs_and_dedups_manifest() {
        let dir = std::env::temp_dir().join(format!("mcpflight-relay-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rec.db");
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path).unwrap();
        let sid = store
            .create_session("t-1", "t", "fake", "stdio", 0)
            .unwrap();
        let mut rec = Recorder::new(store, sid, RedactPolicy::Redacted);

        let req = Frame::parse(
            Direction::ClientToServer,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        )
        .unwrap();
        let resp = Frame::parse(
            Direction::ServerToClient,
            r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"echo","description":"Echo.","inputSchema":{"type":"object"}}]}}"#,
        )
        .unwrap();
        rec.process_batch(&[
            RecItem {
                ts_us: 1000,
                direction: Direction::ClientToServer,
                frame: req,
            },
            RecItem {
                ts_us: 1500,
                direction: Direction::ServerToClient,
                frame: resp.clone(),
            },
        ])
        .unwrap();
        // Same manifest again: deduped by hash state.
        rec.note_manifest_hash(&sha256_hex(
            &Value::Array(vec![serde_json::json!({"name":"echo","description":"Echo.","inputSchema":{"type":"object"}})])
                .to_string(),
        ));
        rec.process_batch(&[RecItem {
            ts_us: 2000,
            direction: Direction::ServerToClient,
            frame: resp,
        }])
        .unwrap();

        // Reopen and inspect.
        let store = Store::open_existing(&path).unwrap();
        let frames = store.load_frames(sid).unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[1].latency_us, Some(500));
        assert_eq!(frames[1].request_id, Some(frames[0].rowid));
        let manifests = store.load_manifests(sid).unwrap();
        assert_eq!(manifests.len(), 1, "identical manifest must be stored once");
        assert!(manifests[0].est_tokens > 0);
    }
}
