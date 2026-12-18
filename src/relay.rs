//! Transparent stdio relay: the capture path (ARCHITECTURE §2.2, D-006/D-014).
//!
//! Two pump threads forward bytes unchanged (stdin→child, child→stdout).
//! A copy of each line goes to a bounded recorder channel; if the recorder
//! falls behind, records are dropped and counted — never backpressure on
//! the agent. A writer thread owns the SQLite store, batches inserts in
//! `BEGIN IMMEDIATE` transactions, pairs requests/responses, captures
//! `tools/list` manifests, and harvests handshake metadata.
//!
//! Shutdown: client stdin EOF → child stdin closes → wait (5s) → terminate.
//! Termination goes through [`crate::tree::ProcessTree`] (Job Object on
//! Windows, process group on Unix), so helpers the server spawned die with it.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use rusqlite::params;
use serde_json::Value;

use crate::config;
use crate::frame::{Direction, Frame, FrameKind};
use crate::redact::{RedactPolicy, redact_line_keyed, scrub_text};
use crate::stats::estimate_tokens;
use crate::store::{Result, Store, canonical_value, hmac_sha256_hex, now_us, sha256_hex};
use crate::tree::ProcessTree;

/// One recorded copy of a forwarded line.
///
/// Carries the raw line bytes, not a parsed frame: parsing happens on the
/// recorder/writer thread so it can never slow the forwarding path.
pub struct RecItem {
    pub ts_us: i64,
    pub direction: Direction,
    /// Raw line as forwarded, including its trailing newline when present.
    pub line: Vec<u8>,
}

/// Options for one `wrap` invocation.
pub struct WrapOptions {
    pub server_name: Option<String>,
    pub policy: RedactPolicy,
    /// Per-install secret for keyed manifest hashes (D-033); `None` falls
    /// back to unkeyed sha256 of the redacted form.
    pub manifest_key: Option<Vec<u8>>,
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
    manifest_key: Option<Vec<u8>>,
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
            manifest_key: None,
        }
    }

    /// Key manifest hashes with the per-install secret (D-033).
    pub fn with_manifest_key(mut self, key: Option<Vec<u8>>) -> Recorder {
        self.manifest_key = key;
        self
    }

    /// Process one batch of recorded items in a single transaction.
    ///
    /// Atomicity (F-16): on any error the SQL rolls back AND the in-memory
    /// recorder state (seq, pending-pairing maps, last manifest hash) is
    /// restored to its pre-batch snapshot - otherwise pairing could point at
    /// rolled-back rowids and poison later batches. The maps are cloned per
    /// batch; their size is bounded by unanswered requests, and batches only
    /// form when traffic flows.
    pub fn process_batch(&mut self, items: &[RecItem]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let snapshot = (
            self.seq,
            self.pending_from_client.clone(),
            self.pending_from_server.clone(),
            self.last_manifest_hash.clone(),
        );
        // Manual BEGIN IMMEDIATE (not rusqlite::Transaction): the recorder
        // state must stay mutable while the connection is in use.
        self.store.conn().execute_batch("BEGIN IMMEDIATE")?;
        for item in items {
            if let Err(e) = self.process_one(item) {
                let _ = self.store.conn().execute_batch("ROLLBACK");
                self.seq = snapshot.0;
                self.pending_from_client = snapshot.1;
                self.pending_from_server = snapshot.2;
                self.last_manifest_hash = snapshot.3;
                return Err(e);
            }
        }
        self.store.conn().execute_batch("COMMIT")?;
        Ok(())
    }

    fn process_one(&mut self, item: &RecItem) -> Result<()> {
        // Parsing lives here, on the recorder side - never on the pump thread.
        let Some(frame) = Frame::parse_bytes(item.direction, &item.line) else {
            return Ok(());
        };
        let stored_raw = redact_line_keyed(&frame.raw, self.policy, self.manifest_key.as_deref());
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

        self.capture_metadata(&frame);
        self.capture_manifest(&frame, item.ts_us);
        Ok(())
    }

    /// Harvest identity metadata from any frame, both protocol eras.
    ///
    /// Legacy (2025-11-25 and earlier) carries `clientInfo` in the handshake
    /// params and `serverInfo`/`protocolVersion` at the top of the handshake
    /// result. The 2026-07-28 stateless era carries them in `_meta` on every
    /// request and result - there is no handshake at all - so this is driven
    /// by field presence, never by method name. First observation wins
    /// (`WHERE ... IS NULL`); later changes stay visible in the frames.
    fn capture_metadata(&self, frame: &Frame) {
        const PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
        const CLIENT_INFO: &str = "io.modelcontextprotocol/clientInfo";
        const SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";
        let Ok(value) = serde_json::from_str::<Value>(&frame.raw) else {
            return;
        };
        if frame.direction == Direction::ClientToServer
            && let Some(params) = value.get("params")
        {
            let meta = params.get("_meta");
            if let Some(ci) = meta
                .and_then(|m| m.get(CLIENT_INFO))
                .or_else(|| params.get("clientInfo"))
            {
                let _ = self.store.conn().execute(
                    "UPDATE sessions SET client_info = ?1 WHERE id = ?2 AND client_info IS NULL",
                    params![
                        redact_line_keyed(
                            &ci.to_string(),
                            self.policy,
                            self.manifest_key.as_deref()
                        ),
                        self.session_id
                    ],
                );
            }
            if let Some(pv) = meta
                .and_then(|m| m.get(PROTOCOL_VERSION))
                .and_then(Value::as_str)
            {
                let _ = self.store.conn().execute(
                    "UPDATE sessions SET protocol_version = ?1 WHERE id = ?2 AND protocol_version IS NULL",
                    params![pv, self.session_id],
                );
            }
        }
        if frame.direction == Direction::ServerToClient
            && let Some(result) = value.get("result")
        {
            if let Some(pv) = result.get("protocolVersion").and_then(Value::as_str) {
                let _ = self.store.conn().execute(
                    "UPDATE sessions SET protocol_version = ?1 WHERE id = ?2 AND protocol_version IS NULL",
                    params![pv, self.session_id],
                );
            }
            if let Some(si) = result
                .get("_meta")
                .and_then(|m| m.get(SERVER_INFO))
                .or_else(|| result.get("serverInfo"))
            {
                let _ = self.store.conn().execute(
                    "UPDATE sessions SET server_info = ?1 WHERE id = ?2 AND server_info IS NULL",
                    params![
                        redact_line_keyed(
                            &si.to_string(),
                            self.policy,
                            self.manifest_key.as_deref()
                        ),
                        self.session_id
                    ],
                );
            }
        }
    }

    /// Close out the session: mark it ended and persist the drop counter.
    /// Called exactly once by the writer thread, which owns the store.
    pub fn finish(&mut self, ended_at_us: i64, dropped_records: i64) -> Result<()> {
        self.store
            .finish_session(self.session_id, ended_at_us, dropped_records)
    }

    fn capture_manifest(&mut self, frame: &Frame, ts_us: i64) {
        let Some((hash, canonical, est)) =
            manifest_snapshot(frame, self.policy, self.manifest_key.as_deref())
        else {
            return;
        };
        if self.last_manifest_hash.as_deref() == Some(hash.as_str()) {
            return;
        }
        let inserted = self.store.conn().execute(
            "INSERT INTO manifests (session_id, ts_us, hash, canonical, est_tokens)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![self.session_id, ts_us, hash, canonical, est],
        );
        if inserted.is_ok() {
            self.last_manifest_hash = Some(hash);
        }
    }
}

/// Canonical snapshot of a `tools/list` response: the redacted compact JSON of
/// the tools array, its hash (the manifest dedup key) and its token estimate.
/// Returns `None` for frames that are not server responses carrying tools.
///
/// The stored canonical form and the token estimate are redacted; the hash is
/// taken over the *unredacted* canonical form, keyed with the per-install
/// secret when one exists (D-033). So a change confined to a redacted field
/// still moves the dedup/drift key, and the stored hash stays a secret no
/// dictionary can attack. Without a key the hash falls back to the redacted
/// form (unkeyed sha256).
fn manifest_snapshot(
    frame: &Frame,
    policy: RedactPolicy,
    key: Option<&[u8]>,
) -> Option<(String, String, i64)> {
    if frame.direction != Direction::ServerToClient || frame.kind != FrameKind::Response {
        return None;
    }
    let value: Value = serde_json::from_str(&frame.raw).ok()?;
    let tools = value.get("result")?.get("tools")?.as_array()?;
    // Canonical forms: compact JSON with recursively sorted keys.
    let unredacted = canonical_value(&Value::Array(tools.clone()));
    let canonical = redact_line_keyed(&unredacted, policy, key);
    let hash = match key {
        Some(key) => hmac_sha256_hex(key, &unredacted),
        None => sha256_hex(&canonical),
    };
    let est_tokens = estimate_tokens(&canonical) as i64;
    Some((hash, canonical, est_tokens))
}

/// How the writer stopped: channel closed after a normal EOF, or the
/// shutdown flag fired (Ctrl-C).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriterExit {
    Eof,
    Interrupted,
}

/// How often the writer wakes up to check the shutdown flag while idle.
const WRITER_POLL: Duration = Duration::from_millis(50);
/// Maximum frames committed in one transaction.
const BATCH_MAX: usize = 256;

/// Writer thread body: drain the channel into the recorder, in batches.
///
/// It polls the shutdown flag between batches (`recv_timeout`, not `recv`), so
/// a Ctrl-C drains what is queued, commits it, marks the session ended, and
/// persists the drop counter before the process exits (ARCHITECTURE §2.5).
pub(crate) fn writer_loop(
    rx: Receiver<RecItem>,
    mut recorder: Recorder,
    shutdown: Arc<AtomicBool>,
    dropped: Arc<AtomicUsize>,
) -> WriterExit {
    loop {
        if shutdown.load(Ordering::SeqCst) {
            drain_remaining(&rx, &mut recorder, &dropped);
            finish(&mut recorder, &dropped);
            return WriterExit::Interrupted;
        }
        match rx.recv_timeout(WRITER_POLL) {
            Ok(first) => {
                let mut batch = vec![first];
                while batch.len() < BATCH_MAX {
                    match rx.try_recv() {
                        Ok(item) => batch.push(item),
                        Err(_) => break,
                    }
                }
                commit_batch(&mut recorder, &batch, &dropped);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                finish(&mut recorder, &dropped);
                return WriterExit::Eof;
            }
        }
    }
}

/// Commit everything currently queued (interrupt path). New items can still
/// arrive from pumps that have not observed the flag; they are past the point
/// where the session is closed and are simply not recorded.
fn drain_remaining(rx: &Receiver<RecItem>, recorder: &mut Recorder, dropped: &AtomicUsize) {
    let mut batch = Vec::with_capacity(BATCH_MAX);
    while let Ok(item) = rx.try_recv() {
        batch.push(item);
        if batch.len() == BATCH_MAX {
            commit_batch(recorder, &batch, dropped);
            batch.clear();
        }
    }
    if !batch.is_empty() {
        commit_batch(recorder, &batch, dropped);
    }
}

fn commit_batch(recorder: &mut Recorder, batch: &[RecItem], dropped: &AtomicUsize) {
    if let Err(e) = recorder.process_batch(batch) {
        // Never silent (threat-model T7): a failed batch is logged to stderr
        // AND counted in the persisted dropped counter (F-16); the forwarded
        // stream is unaffected either way.
        dropped.fetch_add(batch.len(), Ordering::Relaxed);
        eprintln!(
            "mcpflight recorder: batch of {} frames failed: {e}",
            batch.len()
        );
    }
}

/// Record the session end and the final drop count. Failures are reported,
/// never swallowed (the exit code still reflects the child/interrupt).
fn finish(recorder: &mut Recorder, dropped: &AtomicUsize) {
    let count = dropped.load(Ordering::Relaxed) as i64;
    if let Err(e) = recorder.finish(now_us(), count) {
        eprintln!("mcpflight recorder: failed to write session end: {e}");
    }
}

/// Longest line the recorder buffers for one frame. Longer lines are still
/// forwarded byte-for-byte, but the recorded copy is truncated and marked:
/// a hostile server must not be able to OOM the wrapper (the relay is the
/// product, the recorder is a side channel).
pub const MAX_RECORDED_LINE: usize = 16 * 1024 * 1024;

fn pump<R: BufRead, W: Write>(
    mut input: R,
    mut output: W,
    direction: Direction,
    tx: &SyncSender<RecItem>,
    dropped: &AtomicUsize,
    record_cap: usize,
) {
    let mut line: Vec<u8> = Vec::new();
    loop {
        line.clear();
        let mut truncated = false;
        let mut eof = false;
        // Read one line in chunks: every chunk is forwarded immediately, but
        // at most `record_cap` bytes are kept for the recorder.
        loop {
            let available = match input.fill_buf() {
                Ok([]) => {
                    eof = true;
                    break;
                }
                Ok(buf) => buf,
                Err(_) => return,
            };
            let (take, newline) = match available.iter().position(|b| *b == b'\n') {
                Some(i) => (i + 1, true),
                None => (available.len(), false),
            };
            if output.write_all(&available[..take]).is_err() {
                return;
            }
            let room = record_cap.saturating_sub(line.len());
            line.extend_from_slice(&available[..take.min(room)]);
            if take > room {
                truncated = true;
            }
            input.consume(take);
            if newline {
                break;
            }
        }
        if line.is_empty() && eof {
            break;
        }
        let _ = output.flush();
        if truncated {
            line.extend_from_slice(b"[TRUNCATED]");
        }
        let item = RecItem {
            ts_us: now_us(),
            direction,
            line: line.clone(),
        };
        if tx.try_send(item).is_err() {
            dropped.fetch_add(1, Ordering::Relaxed);
        }
        if eof {
            break;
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

    let mut server = Command::new(&command[0]);
    server
        .args(&command[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let (mut child, tree) = ProcessTree::spawn(&mut server)?;
    let mut child_stdin = child.stdin.take().expect("child stdin piped");
    let child_stdout = child.stdout.take().expect("child stdout piped");

    let (tx, rx) = sync_channel::<RecItem>(4096);
    let dropped = Arc::new(AtomicUsize::new(0));
    let shutdown = Arc::new(AtomicBool::new(false));

    // Ctrl-C only sets a flag: the writer then drains and commits before the
    // process exits (ARCHITECTURE §2.5). One handler per process; a second
    // install fails and the already-installed handler owns the flag.
    {
        let flag = shutdown.clone();
        if ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst)).is_err() {
            // Already installed earlier in this process - nothing to do.
        }
    }

    let recorder =
        Recorder::new(store, session_id, opts.policy).with_manifest_key(opts.manifest_key.clone());
    let writer_shutdown = shutdown.clone();
    let writer_dropped = dropped.clone();
    let writer =
        std::thread::spawn(move || writer_loop(rx, recorder, writer_shutdown, writer_dropped));

    // Client → server pump (our stdin → child stdin).
    let tx_c2s = tx.clone();
    let dropped_c2s = dropped.clone();
    let client_eof = Arc::new(AtomicBool::new(false));
    let client_eof_c2s = client_eof.clone();
    let c2s = std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let reader = BufReader::new(stdin.lock());
        pump(
            reader,
            &mut child_stdin,
            Direction::ClientToServer,
            &tx_c2s,
            &dropped_c2s,
            MAX_RECORDED_LINE,
        );
        // Dropping child_stdin here signals EOF to the server (half-close).
        client_eof_c2s.store(true, Ordering::SeqCst);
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
            MAX_RECORDED_LINE,
        );
    });

    // Wait for the child. Never join the stdin pump first: it can block on
    // stdin forever while the server is already gone. Client EOF starts the
    // existing 5 s grace; Ctrl-C stops immediately.
    let mut interrupted = false;
    let mut status = child.try_wait()?;
    let mut grace_deadline: Option<Instant> = None;
    while status.is_none() {
        if shutdown.load(Ordering::SeqCst) {
            interrupted = true;
            break;
        }
        if client_eof.load(Ordering::SeqCst) {
            let deadline =
                *grace_deadline.get_or_insert_with(|| Instant::now() + Duration::from_secs(5));
            if Instant::now() >= deadline {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
        status = child.try_wait()?;
    }
    if status.is_none() {
        // Whole process tree: a server that spawned helpers must not leave
        // them running after wrap exits (F-08).
        status = Some(tree.terminate(&mut child)?);
    } else {
        // The child already exited, but helpers it spawned may still hold
        // its stdout pipe open; without tree cleanup the s2c join below
        // blocks forever waiting for an EOF that never comes (F-17).
        // terminate() on an exited child returns the cached status and
        // reaps the rest of the tree.
        if let Err(e) = tree.terminate(&mut child) {
            eprintln!("mcpflight wrap: tree cleanup after child exit failed: {e}");
        }
    }

    // The server (and its tree) is gone, so its stdout pump reaches EOF.
    let _ = s2c.join();
    // Join the stdin pump only when it already finished (normal EOF). On an
    // interrupt, or when the server died with stdin still open, it may block
    // reading stdin forever: detach it and let process exit reap it.
    if client_eof.load(Ordering::SeqCst) {
        let _ = c2s.join();
    } else {
        // The detached pump still owns a sender, so the channel will never
        // disconnect. Ask the writer to wind down instead; `interrupted`
        // above already captured whether a real Ctrl-C caused this.
        shutdown.store(true, Ordering::SeqCst);
    }
    drop(tx);
    let _ = writer.join();

    let dropped_count = dropped.load(Ordering::Relaxed);
    if interrupted {
        eprintln!("mcpflight wrap: session {uid} recorded (dropped={dropped_count}, interrupted)");
    } else {
        eprintln!("mcpflight wrap: session {uid} recorded (dropped={dropped_count})");
    }
    Ok(if interrupted {
        130
    } else {
        status.map(|s| s.code().unwrap_or(1)).unwrap_or(1)
    })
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
    fn pump_forwards_whole_line_but_caps_the_recorded_copy() {
        use std::io::Cursor;
        let (tx, rx) = sync_channel::<RecItem>(4);
        let big = format!("{{\"data\":\"{}\"}}\n", "x".repeat(1000));
        let mut sink: Vec<u8> = Vec::new();
        let dropped = AtomicUsize::new(0);
        pump(
            Cursor::new(big.as_bytes()),
            &mut sink,
            Direction::ServerToClient,
            &tx,
            &dropped,
            64,
        );
        assert_eq!(sink.len(), big.len(), "forwarding is never truncated");
        let item = rx.recv().unwrap();
        assert!(item.line.len() <= 64 + "[TRUNCATED]".len());
        assert!(item.line.ends_with(b"[TRUNCATED]"), "the cut is marked");
        assert_eq!(dropped.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn pump_forwards_verbatim_and_counts_drops_when_recorder_full() {
        use std::io::Cursor;
        let (tx, rx) = sync_channel::<RecItem>(1);
        // Fill the single channel slot so every pump try_send must drop.
        let filler_line = br#"{"jsonrpc":"2.0","id":0,"method":"ping"}"#.to_vec();
        tx.send(RecItem {
            ts_us: 0,
            direction: Direction::ClientToServer,
            line: filler_line.clone(),
        })
        .unwrap();

        let input = Cursor::new(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
        );
        let mut sink: Vec<u8> = Vec::new();
        let dropped = AtomicUsize::new(0);
        pump(
            input,
            &mut sink,
            Direction::ClientToServer,
            &tx,
            &dropped,
            MAX_RECORDED_LINE,
        );

        // Forwarding is byte-identical even though recording dropped both.
        assert_eq!(
            String::from_utf8(sink).unwrap(),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n"
        );
        assert_eq!(dropped.load(Ordering::Relaxed), 2);
        assert_eq!(rx.recv().unwrap().line, filler_line);
    }

    #[test]
    fn pump_forwards_and_records_non_utf8_bytes() {
        use std::io::Cursor;
        let (tx, rx) = sync_channel::<RecItem>(4);
        // Invalid UTF-8 inside an otherwise JSON-shaped line: read_line would
        // error here and truncate the stream; read_until must not.
        let wire: &[u8] = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":\"\xff\xfe\"}\n";
        let mut sink: Vec<u8> = Vec::new();
        let dropped = AtomicUsize::new(0);
        pump(
            Cursor::new(wire),
            &mut sink,
            Direction::ServerToClient,
            &tx,
            &dropped,
            MAX_RECORDED_LINE,
        );

        // Byte-identical forwarding, nothing dropped.
        assert_eq!(sink, wire);
        assert_eq!(dropped.load(Ordering::Relaxed), 0);
        // Recorded as a raw line and parsed later as an Invalid frame.
        let item = rx.recv().unwrap();
        assert_eq!(item.line, wire);
        let frame = Frame::parse_bytes(item.direction, &item.line).expect("garbage is recorded");
        assert_eq!(frame.kind, FrameKind::Invalid);
        assert_eq!(frame.payload_bytes, wire.len() - 1, "newline excluded");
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

        let req_line = br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.to_vec();
        let resp_line = br#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"echo","description":"Echo.","inputSchema":{"type":"object"}}]}}"#.to_vec();
        rec.process_batch(&[
            RecItem {
                ts_us: 1000,
                direction: Direction::ClientToServer,
                line: req_line,
            },
            RecItem {
                ts_us: 1500,
                direction: Direction::ServerToClient,
                line: resp_line.clone(),
            },
        ])
        .unwrap();
        // Same manifest again: deduped against the hash capture_manifest stored.
        rec.process_batch(&[RecItem {
            ts_us: 2000,
            direction: Direction::ServerToClient,
            line: resp_line,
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

    #[test]
    fn failed_batch_restores_recorder_state_and_counts_drops() {
        // F-16 regression: a batch that fails mid-transaction must roll back
        // BOTH the SQL and the in-memory recorder state (seq, pairing maps),
        // and its frames must land in the dropped counter.
        let dir = std::env::temp_dir().join(format!(
            "mcpflight-relay-test-{}-rollback",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rec.db");
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path).unwrap();
        let sid = store
            .create_session("t-rollback", "t", "fake", "stdio", 0)
            .unwrap();
        let mut rec = Recorder::new(store, sid, RedactPolicy::Redacted);

        let req = |ts_us| RecItem {
            ts_us,
            direction: Direction::ClientToServer,
            line: br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.to_vec(),
        };
        let resp = |ts_us| RecItem {
            ts_us,
            direction: Direction::ServerToClient,
            line: br#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#.to_vec(),
        };

        // Break inserts, then commit a batch into the broken store.
        rec.store
            .conn()
            .execute_batch("ALTER TABLE frames RENAME TO frames_gone")
            .unwrap();
        let dropped = AtomicUsize::new(0);
        commit_batch(&mut rec, &[req(1000), resp(1500)], &dropped);
        assert_eq!(
            dropped.load(Ordering::Relaxed),
            2,
            "failed batch frames must be counted as dropped"
        );

        // Repair and retry the same batch: pairing and seq must be intact.
        rec.store
            .conn()
            .execute_batch("ALTER TABLE frames_gone RENAME TO frames")
            .unwrap();
        commit_batch(&mut rec, &[req(1000), resp(1500)], &dropped);
        assert_eq!(dropped.load(Ordering::Relaxed), 2, "no additional drops");
        drop(rec);

        let store = Store::open_existing(&path).unwrap();
        let frames = store.load_frames(sid).unwrap();
        assert_eq!(frames.len(), 2, "retry must store both frames exactly once");
        assert_eq!(
            frames[0].seq, 0,
            "seq must not have advanced on the failed batch"
        );
        assert_eq!(frames[1].seq, 1);
        assert_eq!(
            frames[1].request_id,
            Some(frames[0].rowid),
            "response must pair to the retried request row"
        );
        assert_eq!(frames[1].latency_us, Some(500));
    }

    #[test]
    fn dedups_manifest_across_batches_after_redaction() {
        let dir = std::env::temp_dir().join(format!(
            "mcpflight-relay-test-{}-manifest-dedup",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rec.db");
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path).unwrap();
        let sid = store
            .create_session("t-2", "t", "fake", "stdio", 0)
            .unwrap();
        let rec = Recorder::new(store, sid, RedactPolicy::Redacted);

        // A tools/list response whose description contains a redactable token
        // shape: the stored hash is the hash of the redacted canonical form.
        let resp_line = br#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"echo","description":"uses sk-1234567890abcdef","inputSchema":{"type":"object"}}]}}"#.to_vec();
        let item = |ts_us| RecItem {
            ts_us,
            direction: Direction::ServerToClient,
            line: resp_line.clone(),
        };

        // Drive the real writer loop (where the buggy post-batch bookkeeping
        // lived) and put each response in its own batch. The committed row is
        // the signal that the previous batch finished - no sleeps.
        let (tx, rx) = sync_channel(8);
        let shutdown = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicUsize::new(0));
        let writer = std::thread::spawn(move || writer_loop(rx, rec, shutdown, dropped));
        let reader = Store::open_existing(&path).unwrap();
        tx.send(item(1000)).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while reader.load_manifests(sid).unwrap().is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "writer did not store the first manifest"
            );
            std::thread::yield_now();
        }
        tx.send(item(2000)).unwrap();
        drop(tx);
        writer.join().unwrap();

        let manifests = reader.load_manifests(sid).unwrap();
        assert_eq!(
            manifests.len(),
            1,
            "same redacted manifest across batches must be stored once"
        );
        assert!(!manifests[0].canonical.contains("sk-1234567890abcdef"));
        assert!(manifests[0].canonical.contains("[REDACTED]"));
    }

    #[test]
    fn manifest_hash_is_keyed_over_the_unredacted_form() {
        // Two tools/list responses differing only in the value of a redacted
        // field. Keyed (P3-5): the placeholder is value-derived, so both the
        // stored canonical form and the hash reveal *that* the secret changed
        // (never the secret itself). Unkeyed: both collapse to [REDACTED].
        let raw1 = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"t","description":"d","inputSchema":{"type":"object"},"token":"aaaa1111"}]}}"#;
        let raw2 = raw1.replace("aaaa1111", "bbbb2222");
        let f1 = Frame::parse(Direction::ServerToClient, raw1).unwrap();
        let f2 = Frame::parse(Direction::ServerToClient, &raw2).unwrap();
        let key = b"test-key";

        let (h1k, c1k, _) = manifest_snapshot(&f1, RedactPolicy::Redacted, Some(key)).unwrap();
        let (h2k, c2k, _) = manifest_snapshot(&f2, RedactPolicy::Redacted, Some(key)).unwrap();
        assert!(
            !c1k.contains("aaaa1111"),
            "stored canonical never holds the secret"
        );
        assert_ne!(
            c1k, c2k,
            "keyed placeholders are value-derived: a changed secret changes the stored form"
        );
        assert_ne!(h1k, h2k, "keyed hash must see through redaction");

        // Same secret twice dedupes to the identical keyed identity.
        let (h1k_again, c1k_again, _) =
            manifest_snapshot(&f1, RedactPolicy::Redacted, Some(key)).unwrap();
        assert_eq!((h1k.clone(), c1k.clone()), (h1k_again, c1k_again));

        let (h1u, c1u, _) = manifest_snapshot(&f1, RedactPolicy::Redacted, None).unwrap();
        let (h2u, c2u, _) = manifest_snapshot(&f2, RedactPolicy::Redacted, None).unwrap();
        assert_eq!(c1u, c2u, "unkeyed canonical is the plain placeholder");
        assert_eq!(h1u, h2u, "unkeyed fallback hashes the redacted form");
        assert_ne!(h1k, h1u, "keyed and unkeyed identities differ");
    }

    /// Temp store + session for writer-loop tests.
    fn writer_fixture(tag: &str, uid: &str) -> (std::path::PathBuf, Store, i64) {
        let dir =
            std::env::temp_dir().join(format!("mcpflight-relay-test-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rec.db");
        let _ = std::fs::remove_file(&path);
        let store = Store::open(&path).unwrap();
        let sid = store.create_session(uid, "t", "fake", "stdio", 0).unwrap();
        (path, store, sid)
    }

    fn request(ts_us: i64) -> RecItem {
        RecItem {
            ts_us,
            direction: Direction::ClientToServer,
            line: br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.to_vec(),
        }
    }

    fn response(ts_us: i64) -> RecItem {
        RecItem {
            ts_us,
            direction: Direction::ServerToClient,
            line: br#"{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}"#.to_vec(),
        }
    }

    #[test]
    fn writer_on_eof_marks_session_ended_and_persists_drops() {
        let (path, store, sid) = writer_fixture("writer-eof", "t-eof");
        let recorder = Recorder::new(store, sid, RedactPolicy::Off);
        let (tx, rx) = sync_channel(8);
        tx.send(request(1000)).unwrap();
        tx.send(response(1500)).unwrap();
        drop(tx);

        let shutdown = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicUsize::new(2));
        let exit = writer_loop(rx, recorder, shutdown, dropped);
        assert_eq!(exit, WriterExit::Eof);

        let reader = Store::open_existing(&path).unwrap();
        assert_eq!(reader.load_frames(sid).unwrap().len(), 2);
        let row = reader.session_by_uid("t-eof").unwrap().unwrap();
        assert!(row.ended_at_us.is_some(), "session must be marked ended");
        assert_eq!(row.dropped_records, 2, "drop counter must be persisted");
    }

    #[test]
    fn writer_on_flag_drains_queued_frames_before_finishing() {
        let (path, store, sid) = writer_fixture("writer-interrupt", "t-int");
        let recorder = Recorder::new(store, sid, RedactPolicy::Off);
        let (tx, rx) = sync_channel(8);
        // Queue frames, then interrupt: the writer must commit them all.
        tx.send(request(1000)).unwrap();
        tx.send(response(1500)).unwrap();
        tx.send(request(2000)).unwrap();

        let shutdown = Arc::new(AtomicBool::new(true));
        let dropped = Arc::new(AtomicUsize::new(5));
        let exit = writer_loop(rx, recorder, shutdown, dropped);
        assert_eq!(exit, WriterExit::Interrupted);

        let reader = Store::open_existing(&path).unwrap();
        assert_eq!(
            reader.load_frames(sid).unwrap().len(),
            3,
            "queued frames must be drained and committed"
        );
        let row = reader.session_by_uid("t-int").unwrap().unwrap();
        assert!(row.ended_at_us.is_some(), "session must be marked ended");
        assert_eq!(row.dropped_records, 5);
    }

    /// Property-based pairing invariants (P1-4 / F-11): whatever the wire
    /// order, a reply only ever pairs with an opposite-direction request that
    /// arrived no later, latency is the exact non-negative delta, and no
    /// request is answered twice. Ids come from a tiny range so overwrites and
    /// unmatched replies happen constantly; timestamps are non-decreasing with
    /// repeats allowed.
    mod pairing_invariants {
        use std::collections::HashMap;
        use std::path::{Path, PathBuf};
        use std::sync::atomic::{AtomicUsize, Ordering};

        use proptest::prelude::*;

        use crate::frame::Direction;
        use crate::redact::RedactPolicy;
        use crate::relay::{RecItem, Recorder};
        use crate::store::{FrameRow, Store};

        /// A temp store path whose SQLite files are removed on drop.
        struct TempDb {
            path: PathBuf,
        }

        impl TempDb {
            fn new(tag: &str) -> TempDb {
                static NEXT: AtomicUsize = AtomicUsize::new(0);
                let n = NEXT.fetch_add(1, Ordering::Relaxed);
                let db = TempDb {
                    path: std::env::temp_dir().join(format!(
                        "mcpflight-prop-{}-{tag}-{n}.db",
                        std::process::id()
                    )),
                };
                db.remove_files();
                db
            }

            fn remove_files(&self) {
                for suffix in ["", "-wal", "-shm"] {
                    let _ = std::fs::remove_file(with_suffix(&self.path, suffix));
                }
            }
        }

        impl Drop for TempDb {
            fn drop(&mut self) {
                self.remove_files();
            }
        }

        fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
            let mut name = path.as_os_str().to_os_string();
            name.push(suffix);
            PathBuf::from(name)
        }

        #[derive(Debug, Clone, Copy)]
        enum Dir {
            C2S,
            S2C,
        }

        impl Dir {
            fn direction(self) -> Direction {
                match self {
                    Dir::C2S => Direction::ClientToServer,
                    Dir::S2C => Direction::ServerToClient,
                }
            }
        }

        #[derive(Debug, Clone, Copy)]
        enum Id {
            Num(i64),
            Str(i64),
            Null,
        }

        impl Id {
            /// JSON encoding of the id, as it appears on the wire.
            fn json(self) -> String {
                match self {
                    Id::Num(n) => n.to_string(),
                    Id::Str(n) => format!("\"s{n}\""),
                    Id::Null => "null".to_string(),
                }
            }
        }

        #[derive(Debug, Clone, Copy)]
        enum Wire {
            Request { id: Id, dir: Dir },
            Reply { id: Id, dir: Dir, error: bool },
            Notification { dir: Dir },
        }

        impl Wire {
            fn dir(self) -> Dir {
                match self {
                    Wire::Request { dir, .. }
                    | Wire::Reply { dir, .. }
                    | Wire::Notification { dir } => dir,
                }
            }

            fn line(self) -> String {
                match self {
                    Wire::Request { id, .. } => format!(
                        r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"echo"}}}}"#,
                        id.json()
                    ),
                    Wire::Reply {
                        id,
                        error: false,
                        ..
                    } => format!(
                        r#"{{"jsonrpc":"2.0","id":{},"result":{{"content":[]}}}}"#,
                        id.json()
                    ),
                    Wire::Reply {
                        id, error: true, ..
                    } => format!(
                        r#"{{"jsonrpc":"2.0","id":{},"error":{{"code":-32000,"message":"boom"}}}}"#,
                        id.json()
                    ),
                    Wire::Notification { .. } => {
                        r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":1}}"#
                            .to_string()
                    }
                }
            }
        }

        fn dir_strategy() -> impl Strategy<Value = Dir> {
            any::<bool>().prop_map(|to_server| if to_server { Dir::C2S } else { Dir::S2C })
        }

        fn id_strategy() -> impl Strategy<Value = Id> {
            prop_oneof![
                4 => (0i64..3).prop_map(Id::Num),
                2 => (0i64..3).prop_map(Id::Str),
                1 => Just(Id::Null),
            ]
        }

        fn wire_strategy() -> impl Strategy<Value = Wire> {
            prop_oneof![
                5 => (id_strategy(), dir_strategy())
                    .prop_map(|(id, dir)| Wire::Request { id, dir }),
                4 => (id_strategy(), dir_strategy(), any::<bool>())
                    .prop_map(|(id, dir, error)| Wire::Reply { id, dir, error }),
                2 => dir_strategy().prop_map(|dir| Wire::Notification { dir }),
            ]
        }

        proptest! {
            #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

            #[test]
            fn pairing_invariants(
                events in prop::collection::vec((0i64..3, wire_strategy()), 0..60usize)
            ) {
                let db = TempDb::new("pairing");
                let store = Store::open(&db.path).unwrap();
                let sid = store
                    .create_session("prop-1", "prop", "fake", "stdio", 0)
                    .unwrap();
                let mut recorder = Recorder::new(store, sid, RedactPolicy::Off);

                let mut ts_us = 1_000_000i64;
                let mut items = Vec::with_capacity(events.len());
                for (delta, wire) in events {
                    ts_us += delta;
                    items.push(RecItem {
                        ts_us,
                        direction: wire.dir().direction(),
                        line: wire.line().into_bytes(),
                    });
                }
                // Several batches: pending state must survive batch boundaries.
                for batch in items.chunks(16) {
                    recorder.process_batch(batch).unwrap();
                }
                drop(recorder);

                let reader = Store::open_existing(&db.path).unwrap();
                let frames = reader.load_frames(sid).unwrap();
                prop_assert_eq!(frames.len(), items.len(), "every wire event is stored");

                let by_rowid: HashMap<i64, FrameRow> =
                    frames.iter().cloned().map(|f| (f.rowid, f)).collect();
                let mut answered: HashMap<i64, i64> = HashMap::new();
                for frame in &frames {
                    if frame.kind != "response" && frame.kind != "error" {
                        prop_assert_eq!(frame.request_id, None, "only replies carry request_id");
                        prop_assert_eq!(frame.latency_us, None, "only replies carry latency");
                        continue;
                    }
                    let Some(req_id) = frame.request_id else {
                        prop_assert_eq!(frame.latency_us, None, "unpaired reply has no latency");
                        continue;
                    };
                    prop_assert!(
                        by_rowid.contains_key(&req_id),
                        "request_id {} must reference an existing row",
                        req_id
                    );
                    let req = &by_rowid[&req_id];
                    prop_assert!(
                        req.direction != frame.direction,
                        "reply {} paired across directions with request {} ({})",
                        frame.rowid,
                        req.rowid,
                        req.direction
                    );
                    prop_assert!(
                        req.ts_us <= frame.ts_us,
                        "request {} ts {} is after reply {} ts {}",
                        req.rowid,
                        req.ts_us,
                        frame.rowid,
                        frame.ts_us
                    );
                    let expected = frame.ts_us - req.ts_us;
                    prop_assert!(expected >= 0);
                    prop_assert_eq!(frame.latency_us, Some(expected), "latency is the exact delta");
                    prop_assert!(
                        answered.insert(req_id, frame.rowid).is_none(),
                        "request {} answered twice",
                        req_id
                    );
                }
            }
        }
    }
}
