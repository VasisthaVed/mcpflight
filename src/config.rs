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

/// Create (or tighten) a directory only the current user can access.
///
/// On Unix the directory is created with mode `0700` and an existing
/// directory with group/other bits is chmod'ed to `0700`: the session stores
/// and the key file inside are only as private as this directory. On
/// non-Unix platforms the per-user profile ACL already restricts access, so
/// this is a plain recursive create.
pub fn ensure_private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        if std::fs::metadata(dir)?.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)?;
    }
    Ok(())
}

/// Write a file only the current user can read (mode `0600` on Unix), also
/// tightening an existing file that was created with a wider mode.
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(())
}

/// Create the sessions directory if missing.
pub fn ensure_sessions_dir() -> std::io::Result<PathBuf> {
    let dir = sessions_dir();
    ensure_private_dir(&dir)?;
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
            // Best effort: a key file created before permissions were enforced
            // may still be group/other readable.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = std::fs::metadata(path)
                    && meta.permissions().mode() & 0o077 != 0
                {
                    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
                }
            }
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
        ensure_private_dir(parent)?;
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| std::io::Error::other(format!("OS randomness unavailable: {e}")))?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    write_private(path, (hex + "\n").as_bytes())?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "mcpflight-config-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn key_is_created_loaded_and_never_rotated() {
        let dir = temp_dir("key");
        let path = dir.join("key");
        let first = load_or_create_key_at(&path).unwrap();
        assert_eq!(first.len(), 32);
        let again = load_or_create_key_at(&path).unwrap();
        assert_eq!(first, again, "an existing key is reused, never rotated");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_key_is_an_error_not_a_silent_rotation() {
        let dir = temp_dir("bad-key");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key");
        std::fs::write(&path, "zznothex\n").unwrap();
        assert!(load_or_create_key_at(&path).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "zznothex\n",
            "a malformed key is never overwritten"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn key_and_its_directory_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let dir = temp_dir("perms");
        let path = dir.join("nested").join("key");
        load_or_create_key_at(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        // An existing wider file is tightened on the next load.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        load_or_create_key_at(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
