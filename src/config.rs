//! Filesystem layout: where sessions, stores, and config live on disk.
//!
//! Layout under the mcpflight home directory (D-014):
//! ```text
//! ~/.mcpflight/
//!   sessions/<uid>.db          one SQLite store per captured session
//!   config.toml                optional user config (Phase 1+)
//! ```
//! `MCPFLIGHT_HOME` overrides the root; otherwise `$USERPROFILE/.mcpflight`
//! on Windows and `$HOME/.mcpflight` elsewhere.

use std::path::PathBuf;

/// Root mcpflight directory (`MCPFLIGHT_HOME` or `~/.mcpflight`).
pub fn home_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("MCPFLIGHT_HOME")
        && !v.is_empty()
    {
        return PathBuf::from(v);
    }
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(".mcpflight")
}

/// Directory holding one `<uid>.db` store file per session (the registry).
pub fn sessions_dir() -> PathBuf {
    home_dir().join("sessions")
}

/// Create the sessions directory if missing.
pub fn ensure_sessions_dir() -> std::io::Result<PathBuf> {
    let dir = sessions_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Path of the per-install secret that keys manifest hashes (D-033).
pub fn key_path() -> PathBuf {
    home_dir().join("key")
}

/// Load the per-install manifest key, creating it on first use.
///
/// 32 random bytes stored as lowercase hex. Manifest hashes are HMACs under
/// this key, so they detect changes in redacted fields without storing a
/// dictionary-attackable plain hash of secrets. An existing but malformed key
/// file is an error, not a silent rotation: rotating would break drift
/// comparisons across sessions.
pub fn load_or_create_key() -> std::io::Result<Vec<u8>> {
    load_or_create_key_at(&key_path())
}

/// Load the per-install manifest key if one exists (never creates it).
pub fn load_key() -> Option<Vec<u8>> {
    std::fs::read_to_string(key_path())
        .ok()
        .and_then(|text| hex_decode(text.trim()))
}

/// `load_or_create_key` for an explicit path (tests use a temp file).
pub fn load_or_create_key_at(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Some(key) = hex_decode(text.trim()) {
            return Ok(key);
        }
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{} is not valid hex key material; delete it to rotate (drift history across sessions is lost)",
                path.display()
            ),
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| std::io::Error::other(format!("OS randomness unavailable: {e}")))?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    std::fs::write(path, hex + "\n")?;
    Ok(bytes.to_vec())
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}
