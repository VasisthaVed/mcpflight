//! `mcpflight init`: put the wrap shim in front of every stdio server in the
//! host's MCP config files.
//!
//! Supported shapes: JSON with a top-level `mcpServers` object (Claude Code,
//! Claude Desktop, Cursor), JSON with `servers` (VS Code), and Codex TOML
//! (`[mcp_servers.<name>]` tables, edited with toml_edit so formatting and
//! comments survive). Every write is preceded by a timestamped backup next
//! to the original - the JSON rewrite re-serializes the document with sorted
//! keys, so the backup is the verbatim original - and `--dry-run` reports
//! the plan without touching a byte.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::store::{Result, now_us};

/// What init does with one server entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Rewrite the entry through the wrap shim.
    Wrap,
    /// Already goes through mcpflight.
    AlreadyWrapped,
    /// Remote (`url`) server: stdio capture cannot see it (D-010).
    Remote,
    /// Entry has neither `command` nor `url`.
    Malformed,
}

impl Action {
    /// Short human label used in reports.
    pub fn label(self) -> &'static str {
        match self {
            Action::Wrap => "wrap",
            Action::AlreadyWrapped => "already wrapped",
            Action::Remote => "remote (stdio-only in v0)",
            Action::Malformed => "no command",
        }
    }
}

/// Outcome of processing one config file.
#[derive(Debug, Clone)]
pub struct InitReport {
    pub path: PathBuf,
    /// Servers that were (or, in a dry run, would be) wrapped.
    pub wrapped: Vec<String>,
    /// Servers left alone, with the reason.
    pub skipped: Vec<(String, Action)>,
    /// Backup written before the edit (never set for a dry run or no-op).
    pub backup: Option<PathBuf>,
}

/// The user's home directory (`USERPROFILE` on Windows, `HOME` elsewhere).
fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

/// Known host config files that exist on this machine.
pub fn detect_configs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(home) = home() {
        out.push(home.join(".claude.json")); // Claude Code (user scope)
        out.push(home.join(".cursor").join("mcp.json")); // Cursor
        out.push(home.join(".codex").join("config.toml")); // Codex (TOML)
        // VS Code user mcp.json (top-level "servers" shape).
        match std::env::consts::OS {
            "windows" => {
                if let Some(appdata) = std::env::var_os("APPDATA") {
                    out.push(
                        PathBuf::from(&appdata)
                            .join("Code")
                            .join("User")
                            .join("mcp.json"),
                    );
                }
            }
            "macos" => out.push(
                home.join("Library")
                    .join("Application Support")
                    .join("Code")
                    .join("User")
                    .join("mcp.json"),
            ),
            _ => out.push(
                home.join(".config")
                    .join("Code")
                    .join("User")
                    .join("mcp.json"),
            ),
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            // Claude Desktop
            out.push(
                PathBuf::from(appdata)
                    .join("Claude")
                    .join("claude_desktop_config.json"),
            );
        }
    }
    out.retain(|p| p.is_file());
    out
}

/// True when `command` is the mcpflight binary (optionally with `.exe`).
///
/// Splits on both separators: a Windows path must classify the same way when
/// the code runs on Linux or macOS (CI builds every target).
fn is_mcpflight_command(command: &str) -> bool {
    let base = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    stem.eq_ignore_ascii_case("mcpflight")
}

/// Classify one `mcpServers` entry.
pub fn classify(entry: &Value) -> Action {
    let Some(obj) = entry.as_object() else {
        return Action::Malformed;
    };
    match obj.get("command").and_then(Value::as_str) {
        Some(cmd) if is_mcpflight_command(cmd) => Action::AlreadyWrapped,
        Some(_) => Action::Wrap,
        None if obj.contains_key("url") => Action::Remote,
        None => Action::Malformed,
    }
}

/// Plan for every server in a config document, in file order.
pub fn plan_servers(doc: &Value) -> Vec<(String, Action)> {
    plan_servers_keyed(doc, "mcpServers")
}

/// Plan for the servers under one top-level key (`mcpServers` or `servers`).
pub fn plan_servers_keyed(doc: &Value, key: &str) -> Vec<(String, Action)> {
    doc.get(key)
        .and_then(Value::as_object)
        .map(|servers| {
            servers
                .iter()
                .map(|(name, entry)| (name.clone(), classify(entry)))
                .collect()
        })
        .unwrap_or_default()
}

/// Rewrite one server entry through the shim; returns false if it was not a
/// wrappable stdio entry (see `classify`).
pub fn wrap_entry(name: &str, entry: &mut Value, shim: &str) -> bool {
    if classify(entry) != Action::Wrap {
        return false;
    }
    let Some(obj) = entry.as_object_mut() else {
        return false;
    };
    let Some(command) = obj
        .get("command")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return false;
    };
    let old_args = obj
        .get("args")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut args = vec![
        json!("wrap"),
        json!("--server-name"),
        json!(name),
        json!("--"),
        json!(command),
    ];
    args.extend(old_args);
    obj.insert("command".to_string(), json!(shim));
    obj.insert("args".to_string(), Value::Array(args));
    true
}

/// Timestamped backup path next to `path` (never overwrites: micros suffix).
fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    path.with_file_name(format!("{name}.mcpflight-bak-{}", now_us()))
}

fn print_plan(report: &InitReport) {
    eprintln!("{}", report.path.display());
    for name in &report.wrapped {
        eprintln!("  wrap:            {name}");
    }
    for (name, action) in &report.skipped {
        eprintln!("  {:<16} {name}", format!("{}:", action.label()));
    }
}

/// Wrap every stdio server in the given JSON configs.
///
/// With `dry_run` nothing is written. Without `yes`, the plan is printed and
/// the user must confirm on stdin (`y`/`yes`); a non-interactive stdin with no
/// input counts as "no".
pub fn run_init(paths: &[PathBuf], dry_run: bool, yes: bool) -> Result<Vec<InitReport>> {
    let shim = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "mcpflight".to_string());
    run_init_with_shim(paths, dry_run, yes, &shim)
}

/// `run_init` with an explicit shim command (tests use a stable name).
pub fn run_init_with_shim(
    paths: &[PathBuf],
    dry_run: bool,
    yes: bool,
    shim: &str,
) -> Result<Vec<InitReport>> {
    let mut reports = Vec::new();
    for path in paths {
        let ext = path.extension().and_then(|e| e.to_str());
        let report = match ext {
            Some("json") => init_json(path, shim, dry_run, yes)?,
            Some("toml") => init_toml(path, shim, dry_run, yes)?,
            _ => {
                eprintln!(
                    "mcpflight init: {}: unsupported config format (JSON mcpServers/servers and Codex TOML are supported)",
                    path.display()
                );
                continue;
            }
        };
        reports.push(report);
    }
    Ok(reports)
}

/// Shared dry-run/confirm gate: true when the edit may be applied now.
fn approved(report: &InitReport, dry_run: bool, yes: bool) -> Result<bool> {
    if report.wrapped.is_empty() {
        return Ok(false);
    }
    if dry_run {
        print_plan(report);
        return Ok(true);
    }
    if yes {
        Ok(true)
    } else {
        print_plan(report);
        eprint!("apply? [y/N] ");
        std::io::stderr().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        let answer = answer.trim().to_lowercase();
        if answer == "y" || answer == "yes" {
            Ok(true)
        } else {
            eprintln!(
                "skipped {} (pass --yes to apply non-interactively)",
                report.path.display()
            );
            Ok(false)
        }
    }
}

/// Which top-level key holds servers in a JSON config: Claude/Cursor use
/// `mcpServers`, VS Code uses `servers`.
fn servers_key(doc: &Value) -> Option<&'static str> {
    if doc.get("mcpServers").is_some_and(Value::is_object) {
        Some("mcpServers")
    } else if doc.get("servers").is_some_and(Value::is_object) {
        Some("servers")
    } else {
        None
    }
}

fn init_json(path: &Path, shim: &str, dry_run: bool, yes: bool) -> Result<InitReport> {
    let raw = std::fs::read_to_string(path)?;
    let mut doc: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("{}: not valid JSON: {e}", path.display()))?;

    let mut report = InitReport {
        path: path.to_path_buf(),
        wrapped: Vec::new(),
        skipped: Vec::new(),
        backup: None,
    };
    let Some(key) = servers_key(&doc) else {
        eprintln!(
            "mcpflight init: {}: no mcpServers/servers object found",
            path.display()
        );
        return Ok(report);
    };
    let plan = plan_servers_keyed(&doc, key);
    for (name, action) in plan {
        match action {
            Action::Wrap => report.wrapped.push(name),
            _ => report.skipped.push((name, action)),
        }
    }
    if !approved(&report, dry_run, yes)? || dry_run {
        return Ok(report);
    }

    let backup = backup_path(path);
    std::fs::copy(path, &backup)?;
    let Some(servers) = doc.get_mut(key).and_then(Value::as_object_mut) else {
        return Ok(report);
    };
    let mut wrapped = Vec::new();
    for name in &report.wrapped {
        if let Some(entry) = servers.get_mut(name)
            && wrap_entry(name, entry, shim)
        {
            wrapped.push(name.clone());
        }
    }
    let mut text = serde_json::to_string_pretty(&doc)?;
    text.push('\n');
    std::fs::write(path, text)?;
    report.wrapped = wrapped;
    report.backup = Some(backup);
    Ok(report)
}

/// Classify one Codex `[mcp_servers.<name>]` table.
fn toml_classify(table: &dyn toml_edit::TableLike) -> Action {
    match table.get("command").and_then(toml_edit::Item::as_str) {
        Some(cmd) if is_mcpflight_command(cmd) => Action::AlreadyWrapped,
        Some(_) => Action::Wrap,
        None if table.get("url").is_some() => Action::Remote,
        None => Action::Malformed,
    }
}

/// Plan for every server in a Codex TOML document.
pub fn toml_plan(doc: &toml_edit::DocumentMut) -> Vec<(String, Action)> {
    let Some(servers) = doc.get("mcp_servers").and_then(|i| i.as_table_like()) else {
        return Vec::new();
    };
    servers
        .iter()
        .filter_map(|(name, item)| {
            item.as_table_like()
                .map(|table| (name.to_string(), toml_classify(table)))
        })
        .collect()
}

/// Rewrite one Codex server table through the shim (formatting preserved by
/// toml_edit round-tripping); false when not a wrappable stdio entry.
pub fn toml_wrap_entry(doc: &mut toml_edit::DocumentMut, name: &str, shim: &str) -> bool {
    let Some(servers) = doc
        .get_mut("mcp_servers")
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return false;
    };
    let Some(table) = servers
        .get_mut(name)
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return false;
    };
    if toml_classify(table) != Action::Wrap {
        return false;
    }
    let Some(old_command) = table
        .get("command")
        .and_then(toml_edit::Item::as_str)
        .map(str::to_string)
    else {
        return false;
    };
    // Only string args can be forwarded verbatim; anything else is left alone.
    let mut old_args: Vec<String> = Vec::new();
    if let Some(args_item) = table.get("args") {
        let Some(arr) = args_item.as_array() else {
            return false;
        };
        for v in arr.iter() {
            match v.as_str() {
                Some(s) => old_args.push(s.to_string()),
                None => return false,
            }
        }
    }
    let mut new_args = toml_edit::Array::new();
    for a in ["wrap", "--server-name", name, "--", old_command.as_str()] {
        new_args.push(a);
    }
    for a in &old_args {
        new_args.push(a.as_str());
    }
    table.insert("command", toml_edit::value(shim));
    table.insert("args", toml_edit::Item::Value(new_args.into()));
    true
}

fn init_toml(path: &Path, shim: &str, dry_run: bool, yes: bool) -> Result<InitReport> {
    let raw = std::fs::read_to_string(path)?;
    let mut doc: toml_edit::DocumentMut = raw
        .parse()
        .map_err(|e| format!("{}: not valid TOML: {e}", path.display()))?;

    let mut report = InitReport {
        path: path.to_path_buf(),
        wrapped: Vec::new(),
        skipped: Vec::new(),
        backup: None,
    };
    for (name, action) in toml_plan(&doc) {
        match action {
            Action::Wrap => report.wrapped.push(name),
            _ => report.skipped.push((name, action)),
        }
    }
    if !approved(&report, dry_run, yes)? || dry_run {
        return Ok(report);
    }

    let backup = backup_path(path);
    std::fs::copy(path, &backup)?;
    let mut wrapped = Vec::new();
    for name in &report.wrapped {
        if toml_wrap_entry(&mut doc, name, shim) {
            wrapped.push(name.clone());
        }
    }
    std::fs::write(path, doc.to_string())?;
    report.wrapped = wrapped;
    report.backup = Some(backup);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        serde_json::from_str(
            r#"{
              "theme": "dark",
              "mcpServers": {
                "filesystem": {
                  "command": "npx",
                  "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:\\work"],
                  "env": {"FS_TOKEN": "x"}
                },
                "already": {"command": "mcpflight", "args": ["wrap", "--", "old"]},
                "remote": {"url": "https://example.com/mcp"},
                "broken": {"args": []}
              }
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn classify_covers_all_entry_shapes() {
        let doc = fixture();
        let servers = doc.get("mcpServers").unwrap().as_object().unwrap();
        assert_eq!(classify(&servers["filesystem"]), Action::Wrap);
        assert_eq!(classify(&servers["already"]), Action::AlreadyWrapped);
        assert_eq!(classify(&servers["remote"]), Action::Remote);
        assert_eq!(classify(&servers["broken"]), Action::Malformed);
        // mcpflight.exe from a Windows path is still recognized.
        assert!(is_mcpflight_command(r"C:\bin\mcpflight.exe"));
        assert!(!is_mcpflight_command("npx"));
    }

    #[test]
    fn wrap_entry_preserves_command_args_env_and_other_fields() {
        let mut entry = fixture()["mcpServers"]["filesystem"].clone();
        assert!(wrap_entry("filesystem", &mut entry, "mcpflight"));
        let obj = entry.as_object().unwrap();
        assert_eq!(obj["command"], json!("mcpflight"));
        let args: Vec<&str> = obj["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(
            args,
            vec![
                "wrap",
                "--server-name",
                "filesystem",
                "--",
                "npx",
                "-y",
                "@modelcontextprotocol/server-filesystem",
                "C:\\work"
            ]
        );
        assert_eq!(obj["env"]["FS_TOKEN"], json!("x"));
        // A second pass is a no-op.
        assert!(!wrap_entry("filesystem", &mut entry, "mcpflight"));
    }

    fn temp_config(tag: &str, body: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mcpflight-init-test-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(&path, body).unwrap();
        path
    }

    #[test]
    fn dry_run_changes_nothing() {
        let original = serde_json::to_string_pretty(&fixture()).unwrap();
        let path = temp_config("dry", &original);
        let reports = run_init(std::slice::from_ref(&path), true, true).unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].wrapped, vec!["filesystem"]);
        assert!(reports[0].backup.is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        // No backup file created.
        let dir = path.parent().unwrap();
        let baks = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("mcpflight-bak"))
            .count();
        assert_eq!(baks, 0);
    }

    #[test]
    fn apply_wraps_stdio_backs_up_and_is_idempotent() {
        let original = serde_json::to_string_pretty(&fixture()).unwrap();
        let path = temp_config("apply", &original);

        let reports =
            run_init_with_shim(std::slice::from_ref(&path), false, true, "mcpflight").unwrap();
        let report = &reports[0];
        assert_eq!(report.wrapped, vec!["filesystem"]);
        assert!(report.backup.is_some());
        assert_eq!(
            std::fs::read_to_string(report.backup.as_ref().unwrap()).unwrap(),
            original
        );

        let edited: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // The rewrite re-serializes with sorted keys; the backup keeps the
        // original bytes verbatim (asserted above).
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.find("\"mcpServers\"").unwrap() < text.find("\"theme\"").unwrap());
        assert_eq!(
            edited["mcpServers"]["filesystem"]["command"],
            json!("mcpflight")
        );
        assert_eq!(
            edited["mcpServers"]["remote"]["url"],
            json!("https://example.com/mcp")
        );
        assert_eq!(
            edited["mcpServers"]["already"]["command"],
            json!("mcpflight")
        );

        // Second run finds nothing to wrap and writes no new backup.
        let again =
            run_init_with_shim(std::slice::from_ref(&path), false, true, "mcpflight").unwrap();
        assert!(again[0].wrapped.is_empty());
        assert!(again[0].backup.is_none());
    }

    #[test]
    fn wraps_vscode_servers_shape() {
        let original = r#"{"servers":{"fs":{"type":"stdio","command":"npx","args":["-y","srv"]},"web":{"type":"http","url":"https://example.com"}}}"#;
        let path = temp_config("vscode", original);
        let reports =
            run_init_with_shim(std::slice::from_ref(&path), false, true, "mcpflight").unwrap();
        assert_eq!(reports[0].wrapped, vec!["fs"]);
        let edited: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(edited["servers"]["fs"]["command"], json!("mcpflight"));
        assert_eq!(
            edited["servers"]["fs"]["type"],
            json!("stdio"),
            "other fields preserved"
        );
        assert_eq!(
            edited["servers"]["fs"]["args"],
            json!(["wrap", "--server-name", "fs", "--", "npx", "-y", "srv"])
        );
        assert_eq!(
            edited["servers"]["web"]["url"],
            json!("https://example.com")
        );
    }

    #[test]
    fn wraps_codex_toml_preserving_comments() {
        let original = "\
# my codex config\n\
model = \"gpt-5\"\n\
\n\
[mcp_servers.filesystem]\n\
command = \"npx\"\n\
args = [\"-y\", \"@modelcontextprotocol/server-filesystem\"]\n\
\n\
[mcp_servers.remote]\n\
url = \"https://example.com/mcp\"\n";
        let dir =
            std::env::temp_dir().join(format!("mcpflight-init-test-{}-toml", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, original).unwrap();

        let reports =
            run_init_with_shim(std::slice::from_ref(&path), false, true, "mcpflight").unwrap();
        assert_eq!(reports[0].wrapped, vec!["filesystem"]);
        assert!(reports[0].backup.is_some());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("# my codex config"),
            "comments survive: {text}"
        );
        assert!(
            text.contains("command = \"mcpflight\""),
            "shim installed: {text}"
        );
        assert!(
            text.contains("\"--server-name\", \"filesystem\""),
            "wrap args present: {text}"
        );
        assert!(
            text.contains("url = \"https://example.com/mcp\""),
            "remote untouched"
        );

        // Idempotent second run.
        let again =
            run_init_with_shim(std::slice::from_ref(&path), false, true, "mcpflight").unwrap();
        assert!(again[0].wrapped.is_empty());
        assert!(again[0].backup.is_none());
    }
}
