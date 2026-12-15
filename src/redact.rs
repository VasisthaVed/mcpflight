//! Secret redaction for captured payloads.
//!
//! Policy (ARCHITECTURE §2.6): `redacted` is the default. Values under
//! credential-looking keys are replaced wholesale; string values are scanned
//! for token shapes (bearer tokens, `sk-…` keys, JWTs, PEM blocks, AWS key
//! ids, GitHub tokens). Redaction runs before anything touches disk, and
//! the *forwarded* bytes are never touched — redaction only affects the copy
//! that gets recorded.

use serde_json::Value;

/// How aggressively captured payloads are scrubbed before storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedactPolicy {
    /// Store frames exactly as seen (unsafe; explicit opt-in only).
    Off,
    /// Mask credential-looking keys and token-shaped substrings (default).
    Redacted,
    /// Alias/readability: store full payloads. Same behavior as `Off` today;
    /// kept distinct so the CLI grammar matches DESIGN_LANGUAGE §3.
    Full,
}

impl RedactPolicy {
    /// Parse the CLI/config spelling: `off`, `redacted`, `full`.
    pub fn parse(s: &str) -> Option<RedactPolicy> {
        match s {
            "off" => Some(RedactPolicy::Off),
            "redacted" => Some(RedactPolicy::Redacted),
            "full" => Some(RedactPolicy::Full),
            _ => None,
        }
    }

    /// Stable text form.
    pub fn as_str(&self) -> &'static str {
        match self {
            RedactPolicy::Off => "off",
            RedactPolicy::Redacted => "redacted",
            RedactPolicy::Full => "full",
        }
    }

    /// Whether this policy scrubs anything before storage.
    pub fn scrubs(&self) -> bool {
        matches!(self, RedactPolicy::Redacted)
    }
}

const SENSITIVE_KEY_PARTS: [&str; 10] = [
    "token",
    "secret",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "authorization",
    "cookie",
    "private_key",
    "credential",
];

fn is_sensitive_key(key: &str) -> bool {
    let k = key.to_lowercase();
    SENSITIVE_KEY_PARTS.iter().any(|p| k.contains(p))
}

/// Scrub token-shaped substrings from free text. Deliberately conservative:
/// a redactor that misses a novel shape leaks; one that over-redacts only
/// loses debuggability. Deterministic placeholder keeps replay matching
/// stable between record and replay (same input → same placeholder).
pub fn scrub_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &text[i..];
        if let Some(len) = match_token_shape(rest) {
            out.push_str("[REDACTED]");
            i += len;
        } else {
            // Push one full UTF-8 char.
            let ch_len = utf8_len(bytes[i]);
            out.push_str(&text[i..i + ch_len]);
            i += ch_len;
        }
    }
    out
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >> 5 == 0b110 {
        2
    } else if first >> 4 == 0b1110 {
        3
    } else {
        4
    }
}

/// If `s` starts with a token-shaped secret, return its byte length.
fn match_token_shape(s: &str) -> Option<usize> {
    // PEM block header.
    if let Some(end) = s.find("-----END ")
        && s.starts_with("-----BEGIN ")
    {
        return s[end..].find("-----").map(|e| end + e + 5);
    }
    // Bearer tokens: "Bearer <token>".
    if let Some(rest) = s.strip_prefix("Bearer ") {
        let len = rest
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .unwrap_or(rest.len());
        if len >= 8 {
            return Some("Bearer ".len() + len);
        }
    }
    // JWT: three base64url segments separated by dots, starting eyJ.
    if s.starts_with("eyJ") {
        let mut dots = 0;
        let mut len = 0;
        for c in s.chars() {
            if c == '.' {
                dots += 1;
                len += 1;
            } else if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                len += c.len_utf8();
            } else {
                break;
            }
        }
        if dots == 2 && len >= 20 {
            return Some(len);
        }
    }
    // Prefixed API keys: sk-..., sk-ant-..., ghp_/gho_/github_pat_, AKIA...
    for prefix in [
        "sk-ant-",
        "sk-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "AKIA",
        "xoxb-",
        "xoxp-",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            let len = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .map(char::len_utf8)
                .sum::<usize>();
            let min = if prefix == "AKIA" { 16 } else { 8 };
            if len >= min {
                return Some(prefix.len() + len);
            }
        }
    }
    None
}

fn scrub_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                if is_sensitive_key(key) {
                    *v = Value::String("[REDACTED]".to_string());
                } else {
                    scrub_value(v);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub_value(item);
            }
        }
        Value::String(s) => {
            *s = scrub_text(s);
        }
        _ => {}
    }
}

/// Redact one raw JSON-RPC line according to `policy`.
/// Non-JSON input gets text scrubbing only.
pub fn redact_line(raw: &str, policy: RedactPolicy) -> String {
    if !policy.scrubs() {
        return raw.to_string();
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(mut value) => {
            scrub_value(&mut value);
            value.to_string()
        }
        Err(_) => scrub_text(raw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_sensitive_keys() {
        let line = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x","arguments":{"api_key":"abc123","path":"/tmp/ok"}}}"#;
        let out = redact_line(line, RedactPolicy::Redacted);
        assert!(out.contains("[REDACTED]"));
        assert!(!out.contains("abc123"));
        assert!(out.contains("/tmp/ok"));
    }

    #[test]
    fn masks_token_shapes_in_values() {
        let line = r#"{"result":{"content":[{"type":"text","text":"token is sk-1234567890abcdef and bearer ghp_abcdefghijklmnopqrstuvwxyz"}]}}"#;
        let out = redact_line(line, RedactPolicy::Redacted);
        assert!(!out.contains("sk-1234567890abcdef"), "got: {out}");
        assert!(
            !out.contains("ghp_abcdefghijklmnopqrstuvwxyz"),
            "got: {out}"
        );
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn masks_jwt_and_bearer() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.signaturepart";
        let text = format!("Authorization: Bearer {jwt}");
        let out = scrub_text(&text);
        assert!(!out.contains(jwt), "got: {out}");
    }

    #[test]
    fn off_and_full_pass_through_unchanged() {
        let line = r#"{"params":{"token":"abc12345678"}}"#;
        assert_eq!(redact_line(line, RedactPolicy::Off), line);
        assert_eq!(redact_line(line, RedactPolicy::Full), line);
    }

    #[test]
    fn non_json_gets_text_scrub() {
        let out = redact_line("key=sk-1234567890abcdef end", RedactPolicy::Redacted);
        assert!(!out.contains("sk-1234567890abcdef"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn policy_parse_roundtrip() {
        for p in [
            RedactPolicy::Off,
            RedactPolicy::Redacted,
            RedactPolicy::Full,
        ] {
            assert_eq!(RedactPolicy::parse(p.as_str()), Some(p));
        }
        assert_eq!(RedactPolicy::parse("bogus"), None);
    }
}
