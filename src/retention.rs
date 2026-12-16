//! Session store retention (P2-10): size accounting and pruning.
//!
//! `sessions` reports how much disk the store uses; `prune` deletes whole
//! session files, oldest first, under explicit policies. A store whose session
//! has not ended is never deleted, and an unreadable store is treated as
//! active - the safe direction for a capture tool (D-023).

use std::path::{Path, PathBuf};

use crate::store::{Result, Store};

/// One session store file on disk.
#[derive(Debug, Clone)]
pub struct StoreFile {
    pub path: PathBuf,
    /// Session uid, or the file stem when the store could not be read.
    pub uid: String,
    /// Start of the earliest session in the file (0 if unknown).
    pub started_at_us: i64,
    /// True when any session in the file has not ended (or it is unreadable):
    /// the file must not be deleted.
    pub active: bool,
    /// Bytes of the `.db` plus its `-wal`/`-shm` siblings.
    pub size_bytes: u64,
}

/// Bytes used by one store file including SQLite side files.
pub fn store_size(path: &Path) -> u64 {
    let mut total = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    for suffix in ["-wal", "-shm"] {
        let sibling = PathBuf::from(format!("{}{suffix}", path.display()));
        total += std::fs::metadata(sibling).map(|m| m.len()).unwrap_or(0);
    }
    total
}

/// Human-readable byte count (1024-based, matching `parse_size`).
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Scan a sessions directory. Files that cannot be opened are kept but marked
/// active so they are never pruned.
pub fn scan(dir: &Path) -> Vec<StoreFile> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("db") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();
        let size_bytes = store_size(&path);
        let (uid, started_at_us, active) = match Store::open_existing(&path)
            .ok()
            .and_then(|store| store.list_sessions().ok())
        {
            Some(sessions) if !sessions.is_empty() => {
                let uid = sessions[0].uid.clone();
                let started = sessions.iter().map(|s| s.started_at_us).min().unwrap_or(0);
                let active = sessions.iter().any(|s| s.ended_at_us.is_none());
                (uid, started, active)
            }
            _ => (stem, 0, true),
        };
        out.push(StoreFile {
            path,
            uid,
            started_at_us,
            active,
            size_bytes,
        });
    }
    out.sort_by_key(|f| f.started_at_us);
    out
}

/// Parse a duration like `30d`, `12h`, `90m`, `45s` into microseconds.
pub fn parse_duration(text: &str) -> Result<i64> {
    let text = text.trim();
    let (num, unit) = text.split_at(text.len().saturating_sub(1));
    let n: f64 = num
        .parse()
        .map_err(|_| format!("invalid duration '{text}': expected e.g. 30d, 12h, 90m, 45s"))?;
    let per_unit = match unit {
        "s" => 1_000_000.0,
        "m" => 60.0 * 1_000_000.0,
        "h" => 3_600.0 * 1_000_000.0,
        "d" => 86_400.0 * 1_000_000.0,
        _ => return Err(format!("invalid duration unit in '{text}': use s, m, h or d").into()),
    };
    Ok((n * per_unit) as i64)
}

/// Parse a size like `500MB`, `2GB`, `1.5GB`, `800KB`, or plain bytes.
pub fn parse_size(text: &str) -> Result<u64> {
    let lower = text.trim().to_lowercase();
    let (num, mult) = if let Some(n) = lower.strip_suffix("gb") {
        (n, 1024u64 * 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix("mb") {
        (n, 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix("kb") {
        (n, 1024)
    } else if let Some(n) = lower.strip_suffix('b') {
        (n, 1)
    } else {
        (lower.as_str(), 1)
    };
    let value: f64 = num
        .trim()
        .parse()
        .map_err(|_| format!("invalid size '{text}': expected e.g. 500MB, 2GB, 800KB"))?;
    if value < 0.0 {
        return Err(format!("invalid size '{text}': must not be negative").into());
    }
    Ok((value * mult as f64) as u64)
}

/// Indices into `files` to delete, oldest first. Never includes an active
/// store. `older_than_us` deletes by age; `max_bytes` deletes the oldest until
/// the remaining active stores fit; both together are the union.
pub fn plan_prune(
    files: &[StoreFile],
    now_us: i64,
    older_than_us: Option<i64>,
    max_bytes: Option<u64>,
) -> Vec<usize> {
    let mut candidates: Vec<usize> = (0..files.len()).filter(|&i| !files[i].active).collect();
    candidates.sort_by_key(|&i| files[i].started_at_us);

    let mut doomed: Vec<usize> = Vec::new();
    if let Some(age) = older_than_us {
        doomed.extend(
            candidates
                .iter()
                .copied()
                .filter(|&i| now_us.saturating_sub(files[i].started_at_us) > age),
        );
    }
    if let Some(cap) = max_bytes {
        let mut remaining: u64 = candidates
            .iter()
            .filter(|i| !doomed.contains(i))
            .map(|&i| files[i].size_bytes)
            .sum();
        for &i in &candidates {
            if remaining <= cap {
                break;
            }
            if !doomed.contains(&i) {
                doomed.push(i);
                remaining = remaining.saturating_sub(files[i].size_bytes);
            }
        }
    }
    doomed.sort_by_key(|&i| files[i].started_at_us);
    doomed
}

/// Delete one store file and its SQLite side files; returns the bytes freed.
pub fn delete_store(path: &Path) -> std::io::Result<u64> {
    let freed = store_size(path);
    std::fs::remove_file(path)?;
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::now_us;

    fn file(uid: &str, started: i64, active: bool, size: u64) -> StoreFile {
        StoreFile {
            path: PathBuf::from(format!("{uid}.db")),
            uid: uid.into(),
            started_at_us: started,
            active,
            size_bytes: size,
        }
    }

    #[test]
    fn parses_durations_and_sizes() {
        assert_eq!(parse_duration("45s").unwrap(), 45_000_000);
        assert_eq!(parse_duration("90m").unwrap(), 90 * 60 * 1_000_000);
        assert_eq!(parse_duration("12h").unwrap(), 12 * 3_600_000_000);
        assert_eq!(parse_duration("30d").unwrap(), 30 * 86_400_000_000);
        assert!(parse_duration("30").is_err());
        assert!(parse_duration("1w").is_err());
        assert!(parse_duration("xd").is_err());

        assert_eq!(parse_size("500MB").unwrap(), 500 * 1024 * 1024);
        assert_eq!(parse_size("2GB").unwrap(), 2 * 1024 * 1024 * 1024);
        assert_eq!(parse_size("1.5KB").unwrap(), 1536);
        assert_eq!(parse_size("123").unwrap(), 123);
        assert!(parse_size("-5MB").is_err());
        assert!(parse_size("abcMB").is_err());
    }

    #[test]
    fn human_bytes_roundtrips_units() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(2048), "2.0 KB");
        assert_eq!(human_bytes(3 * 1024 * 1024), "3.0 MB");
    }

    #[test]
    fn plan_prune_respects_age_size_and_active() {
        let now = 1_000_000_000_000_000;
        let day = 86_400_000_000;
        let files = vec![
            file("old", now - 10 * day, false, 100),
            file("mid", now - 5 * day, false, 100),
            file("new", now - day, false, 100),
            file("running", now - 20 * day, true, 100),
        ];

        // Age: only finished stores older than 7 days; the running one never.
        let doomed = plan_prune(&files, now, Some(7 * day), None);
        assert_eq!(doomed, vec![0]);

        // Size cap 150: delete oldest finished until <=150 remains.
        let doomed = plan_prune(&files, now, None, Some(150));
        assert_eq!(doomed, vec![0, 1]);

        // Nothing to do when everything fits.
        assert!(plan_prune(&files, now, Some(365 * day), Some(10_000)).is_empty());

        // Union of both policies, oldest first, never active.
        let doomed = plan_prune(&files, now, Some(7 * day), Some(150));
        assert_eq!(doomed, vec![0, 1]);
    }

    #[test]
    fn scan_and_delete_a_real_store_dir() {
        let dir = std::env::temp_dir().join(format!("mcpflight-prune-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (uid, started, end) in [
            ("keep-1", 1000, Some(2000)),
            ("old-1", 500, Some(900)),
            ("live-1", 800, None),
        ] {
            let path = dir.join(format!("{uid}.db"));
            let _ = std::fs::remove_file(&path);
            let store = Store::open(&path).unwrap();
            store
                .create_session(uid, "srv", "cmd", "stdio", started)
                .unwrap();
            if let Some(end) = end {
                store.end_session(1, end).unwrap();
            }
        }
        let files = scan(&dir);
        assert_eq!(files.len(), 3);
        let live = files.iter().find(|f| f.uid == "live-1").unwrap();
        assert!(live.active);
        assert!(live.size_bytes > 0);

        let doomed = plan_prune(&files, now_us(), Some(0), None);
        let uids: Vec<&str> = doomed.iter().map(|&i| files[i].uid.as_str()).collect();
        assert!(uids.contains(&"old-1") && uids.contains(&"keep-1"));
        assert!(!uids.contains(&"live-1"));

        let freed = delete_store(&files[doomed[0]].path).unwrap();
        assert!(freed > 0);
        assert_eq!(scan(&dir).len(), 2);
        for f in scan(&dir) {
            let _ = std::fs::remove_file(&f.path);
            let _ = std::fs::remove_file(format!("{}-wal", f.path.display()));
            let _ = std::fs::remove_file(format!("{}-shm", f.path.display()));
        }
    }
}
