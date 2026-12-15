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
