//! Bench: 10k frames through the real recorder path (AGENT_PLAN P1-3).
//!
//! Each iteration opens a fresh temp Store, starts a session, and feeds 10k
//! generated wire frames through [`Recorder::process_batch`] in the writer's
//! batch size (256). Opening, schema creation and cleanup happen in untimed
//! setup; only the insert path is measured.
//!
//! Acceptance: 10k frames insert in under 1 s.

use std::hint::black_box;
use std::path::{Path, PathBuf};

use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};

use mcpflight::frame::Direction;
use mcpflight::redact::RedactPolicy;
use mcpflight::relay::{RecItem, Recorder};
use mcpflight::store::Store;

/// Frames per measured iteration (the acceptance number).
const FRAMES: usize = 10_000;
/// The writer thread's transaction size (`relay::BATCH_MAX`).
const BATCH: usize = 256;

fn temp_db_path() -> PathBuf {
    std::env::temp_dir().join(format!(
        "mcpflight-bench-store-insert-{}.db",
        std::process::id()
    ))
}

/// Remove the SQLite database and its WAL sidecar files.
fn remove_db(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(name));
    }
}

/// 10k realistic frames: alternating request/response directions, ids reused
/// so pairing actually resolves, strictly increasing timestamps.
fn generated_items() -> Vec<RecItem> {
    (0..FRAMES)
        .map(|i| {
            let id = (i / 2) % 8;
            let (direction, line) = if i % 2 == 0 {
                (
                    Direction::ClientToServer,
                    format!(
                        r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"echo","arguments":{{"i":{i}}}}}}}"#
                    ),
                )
            } else {
                (
                    Direction::ServerToClient,
                    format!(
                        r#"{{"jsonrpc":"2.0","id":{id},"result":{{"content":[{{"type":"text","text":"ok {i}"}}]}}}}"#
                    ),
                )
            };
            RecItem {
                ts_us: 1_000_000 + i as i64 * 10,
                direction,
                line: line.into_bytes(),
            }
        })
        .collect()
}

fn store_insert(c: &mut Criterion) {
    let items = generated_items();
    let path = temp_db_path();

    let mut group = c.benchmark_group("store_insert");
    group.throughput(Throughput::Elements(FRAMES as u64));
    group.bench_function("recorder_10k_frames", |b| {
        b.iter_batched(
            || {
                remove_db(&path);
                let store = Store::open(&path).unwrap();
                let sid = store
                    .create_session("bench-1", "bench", "fake", "stdio", 0)
                    .unwrap();
                Recorder::new(store, sid, RedactPolicy::Off)
            },
            |mut recorder| {
                for batch in items.chunks(BATCH) {
                    recorder.process_batch(batch).unwrap();
                }
                black_box(recorder);
            },
            BatchSize::PerIteration,
        );
    });
    group.finish();

    remove_db(&path);
}

criterion_group!(benches, store_insert);
criterion_main!(benches);
