//! Secret redaction for captured payloads.
//!
//! Policy (ARCHITECTURE §2.6): `redacted` is the default. Values under
//! credential-looking keys are masked while container structure is preserved;
//! string values are scanned for token shapes (bearer tokens, `sk-…` keys,
//! JWTs, PEM blocks, AWS key ids, GitHub tokens). Redaction runs before
//! anything touches disk, and the *forwarded* bytes are never touched —
//! redaction only affects the copy that gets recorded.
//!
//! Two heuristics keep the redactor from destroying useful data:
//! - Prefixed key shapes only match at a token boundary (the preceding byte is
//!   not an ASCII alphanumeric, `_` or `-`), and short ambiguous prefixes
//!   (`sk-`) additionally need a digit or uppercase letter in the body.
//! - A key is credential-looking when any 1- or 2-segment window of its
//!   normalized form is on the denylist. Normalization splits camelCase,
//!   lowercases and maps `-`/`.` to `_`, so `accessToken`, `password_hash` and
//!   `authorization_header` match while `max_tokens` and `tokenizer` do not.
//!   Window matching accepts mild over-redaction (`cookie_consent` matches
//!   `cookie`): over-redaction is the safe direction.
//! - Under a sensitive key, containers keep their shape. Schema-structural
//!   strings survive but are still scrubbed for token shapes; every other
//!   string leaf is masked.

use serde_json::Value;

use crate::store::hmac_sha256_hex;

/// The replacement text for one redacted secret.
///
/// Unkeyed (legacy/default): the plain `[REDACTED]` placeholder. Keyed
/// (P3-5): `[REDACTED:<8 hex>]` from HMAC-SHA256 under the per-install key -
/// deterministic per secret value, so replay can re-redact the incoming
/// request and distinguish "same secret" from "different secret" (two
/// different tokens get different placeholders) without storing attackable
/// hashes of low-entropy secrets.
fn placeholder(secret: &str, key: Option<&[u8]>) -> String {
    match key {
        Some(k) => format!("[REDACTED:{}]", &hmac_sha256_hex(k, secret)[..8]),
        None => "[REDACTED]".to_string(),
    }
}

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

const SENSITIVE_KEY_PARTS: [&str; 14] = [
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
    // Multi-segment entries the window match needs (a single segment such as
    // `key` or `access` is far too broad to be sensitive on its own).
    "credentials",
    "access_token",
    "refresh_token",
    "client_secret",
];

/// Keys that describe a schema's shape rather than carry data. Under a
/// sensitive key their string values survive redaction (a tool parameter named
/// `token` must keep `{"type":"string","description":…}`); everything else in
/// the container is treated as a value.
const SCHEMA_STRUCTURAL_KEYS: [&str; 8] = [
    "type",
    "description",
    "title",
    "format",
    "pattern",
    "required",
    "$ref",
    "$schema",
];

fn is_schema_structural_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    SCHEMA_STRUCTURAL_KEYS.contains(&k.as_str())
}

/// Normalize a payload key for matching: split camelCase boundaries,
/// lowercase, and map `-`/`.` to `_`.
fn normalize_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    let mut out = String::with_capacity(key.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if c.is_uppercase() {
            let prev = i.checked_sub(1).map(|j| chars[j]);
            let next = chars.get(i + 1);
            // Start a new segment after lower/digit, or at the end of an
            // acronym run ("APIKey" -> "api_key").
            let starts_segment = match prev {
                Some(p) => {
                    p.is_lowercase()
                        || p.is_ascii_digit()
                        || (p.is_uppercase() && next.is_some_and(|n| n.is_lowercase()))
                }
                None => false,
            };
            if starts_segment && !out.ends_with('_') {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else if c == '-' || c == '.' || c == '_' {
            out.push('_');
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// Whether a key names a credential. Segment-aware: normalize (`-`/`.` -> `_`,
/// camelCase split, lowercase), split on `_`, and match denylist entries
/// against every 1- or 2-segment window. So `accessToken`, `x-api-key`,
/// `password_hash` and `authorization_header` match, while `max_tokens` and
/// `tokenizer` do not. `cookie_consent` matches `cookie` - accepted
/// over-redaction.
fn is_sensitive_key(key: &str) -> bool {
    let normalized = normalize_key(key);
    let segments: Vec<&str> = normalized.split('_').filter(|s| !s.is_empty()).collect();
    if segments
        .iter()
        .any(|segment| SENSITIVE_KEY_PARTS.contains(segment))
    {
        return true;
    }
    segments.windows(2).any(|window| {
        let joined = format!("{}_{}", window[0], window[1]);
        SENSITIVE_KEY_PARTS.contains(&joined.as_str())
    })
}

/// Scrub token-shaped substrings from free text. Deliberately conservative:
/// a redactor that misses a novel shape leaks; one that over-redacts only
/// loses debuggability. Deterministic placeholder keeps replay matching
/// stable between record and replay (same input → same placeholder).
pub fn scrub_text(text: &str) -> String {
    scrub_text_keyed(text, None)
}

/// `scrub_text` with an optional per-install key for value-derived
/// placeholders (see `placeholder`).
pub fn scrub_text_keyed(text: &str, key: Option<&[u8]>) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &text[i..];
        // A prefixed key is only a key at a token boundary: `risk-assessment`
        // must not be read as `…sk-assessment`.
        let at_boundary = i == 0 || !is_word_byte(bytes[i - 1]);
        if let Some(len) = match_token_shape(rest, at_boundary) {
            out.push_str(&placeholder(&rest[..len], key));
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

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Prefixed credential shapes: `(prefix, minimum body length, require the body
/// to contain a digit or uppercase letter)`.
///
/// The credential check is only applied to the ambiguous `sk-` family. GitHub
/// and AWS/Slack prefixes are long and distinctive enough on their own, and a
/// GitHub token body can legitimately be all lowercase.
const PREFIXED_KEY_SHAPES: [(&str, usize, bool); 11] = [
    ("sk-ant-", 8, true),
    ("sk-", 8, true),
    ("ghp_", 8, false),
    ("gho_", 8, false),
    ("ghu_", 8, false),
    ("ghs_", 8, false),
    ("ghr_", 8, false),
    ("github_pat_", 8, false),
    ("AKIA", 16, false),
    ("xoxb-", 8, false),
    ("xoxp-", 8, false),
];

/// If `s` starts with a token-shaped secret, return its byte length.
/// `at_boundary` is false when the previous byte was a word byte, which
/// disables the prefixed-key shapes (but not PEM/bearer/JWT).
fn match_token_shape(s: &str, at_boundary: bool) -> Option<usize> {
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
    if at_boundary {
        for (prefix, min_len, needs_credential) in PREFIXED_KEY_SHAPES {
            if let Some(rest) = s.strip_prefix(prefix) {
                let len = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                    .map(char::len_utf8)
                    .sum::<usize>();
                let body = &rest[..len];
                let looks_like_credential = !needs_credential
                    || body
                        .bytes()
                        .any(|b: u8| b.is_ascii_digit() || b.is_ascii_uppercase());
                if len >= min_len && looks_like_credential {
                    return Some(prefix.len() + len);
                }
            }
        }
    }
    None
}

fn scrub_value(value: &mut Value, key: Option<&[u8]>) {
    match value {
        Value::Object(map) => {
            for (key_name, v) in map.iter_mut() {
                if is_sensitive_key(key_name) {
                    redact_sensitive(v, key);
                } else {
                    scrub_value(v, key);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub_value(item, key);
            }
        }
        Value::String(s) => {
            *s = scrub_text_keyed(s, key);
        }
        _ => {}
    }
}

/// Redact a value that lives under a credential-looking key.
///
/// Scalars are replaced with the placeholder. Containers keep their shape:
/// schema-structural strings survive, every other string leaf is masked, and
/// nested sensitive keys keep applying their own rules. This is what keeps a
/// tool parameter named `token` from losing its whole JSON schema while still
/// hiding a `default` value.
fn redact_sensitive(value: &mut Value, key: Option<&[u8]>) {
    match value {
        Value::String(s) => {
            let secret = std::mem::take(s);
            *s = placeholder(&secret, key);
        }
        Value::Number(_) | Value::Bool(_) => {
            *value = Value::String(placeholder(&value.to_string(), key));
        }
        Value::Array(items) => {
            for item in items {
                redact_sensitive(item, key);
            }
        }
        Value::Object(map) => {
            for (key_name, v) in map.iter_mut() {
                if is_sensitive_key(key_name) {
                    redact_sensitive(v, key);
                } else if is_schema_structural_key(key_name) {
                    // Keep the keyword but never its raw text: scrub_value runs
                    // scrub_text over every string inside, so a description that
                    // embeds a token shape is still redacted.
                    scrub_value(v, key);
                } else {
                    redact_sensitive(v, key);
                }
            }
        }
        Value::Null => {}
    }
}

/// Redact one raw JSON-RPC line according to `policy`.
/// Non-JSON input gets text scrubbing only.
pub fn redact_line(raw: &str, policy: RedactPolicy) -> String {
    redact_line_keyed(raw, policy, None)
}

/// `redact_line` with an optional per-install key for value-derived
/// placeholders (P3-5). Replay re-redacts incoming requests with the same
/// key so placeholder equality distinguishes same-secret from
/// different-secret calls.
pub fn redact_line_keyed(raw: &str, policy: RedactPolicy, key: Option<&[u8]>) -> String {
    if !policy.scrubs() {
        return raw.to_string();
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(mut value) => {
            scrub_value(&mut value, key);
            value.to_string()
        }
        Err(_) => scrub_text_keyed(raw, key),
    }
}

/// Redact an already-parsed value (replay-side incoming params, P3-5).
pub fn redact_value(value: &Value, key: Option<&[u8]>) -> Value {
    let mut out = value.clone();
    scrub_value(&mut out, key);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn masks_sensitive_keys() {
        let line = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x","arguments":{"api_key":"abc123","path":"/tmp/ok"}}}"#;
        let out = redact_line(line, RedactPolicy::Redacted);
        assert!(out.contains("[REDACTED]"));
        assert!(!out.contains("abc123"));
        assert!(out.contains("/tmp/ok"));
    }

    #[test]
    fn keyed_placeholders_are_deterministic_per_secret() {
        let key: &[u8] = b"redact-test-key";
        let line = |secret: &str| {
            redact_line_keyed(
                &format!(r#"{{"arguments":{{"token":"{secret}"}}}}"#),
                RedactPolicy::Redacted,
                Some(key),
            )
        };
        let a1 = line("s3cr3t-value");
        let a2 = line("s3cr3t-value");
        let b = line("other-value");
        assert_eq!(a1, a2, "same secret + same key = same placeholder");
        assert_ne!(a1, b, "different secrets get different placeholders");
        assert!(a1.contains("[REDACTED:"), "keyed form: {a1}");
        assert!(!a1.contains("s3cr3t-value"));
        // A different key yields a different placeholder for the same secret.
        let other_key = redact_line_keyed(
            r#"{"arguments":{"token":"s3cr3t-value"}}"#,
            RedactPolicy::Redacted,
            Some(b"another-key"),
        );
        assert_ne!(a1, other_key);
        // Unkeyed stays the plain legacy placeholder.
        let plain = redact_line(
            r#"{"arguments":{"token":"s3cr3t-value"}}"#,
            RedactPolicy::Redacted,
        );
        assert!(plain.contains("[REDACTED]") && !plain.contains("[REDACTED:"));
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
    fn hyphenated_words_are_not_prefixed_keys() {
        let text = "risk-assessment and disk-encryption";
        assert_eq!(scrub_text(text), text);
    }

    #[test]
    fn prefixed_key_still_masked_at_boundary() {
        let out = scrub_text("key=sk-1234567890abcdef end");
        assert!(!out.contains("sk-1234567890abcdef"), "got: {out}");
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn sensitive_key_keeps_schema_shape() {
        let line = r#"{"arguments":{"token":{"type":"string","description":"auth token","default":"hunter2"}}}"#;
        let out = redact_line(line, RedactPolicy::Redacted);
        assert!(out.contains(r#""type":"string""#), "got: {out}");
        assert!(out.contains("auth token"), "got: {out}");
        assert!(!out.contains("hunter2"), "got: {out}");
    }

    #[test]
    fn segment_aware_sensitive_keys() {
        for key in [
            "access_token",
            "x-api-key",
            "client_secret",
            "password_hash",
            "authorization_header",
            "token_expiry",
            "accessToken",
            "apiKey",
            "clientSecret",
            "authorizationHeader",
        ] {
            let line = format!(r#"{{"arguments":{{"{key}":"value123"}}}}"#);
            let out = redact_line(&line, RedactPolicy::Redacted);
            assert!(!out.contains("value123"), "{key} should be redacted: {out}");
        }
        for key in ["max_tokens", "tokenizer"] {
            let line = format!(r#"{{"arguments":{{"{key}":"value123"}}}}"#);
            let out = redact_line(&line, RedactPolicy::Redacted);
            assert!(
                out.contains("value123"),
                "{key} should not be redacted: {out}"
            );
        }
    }

    #[test]
    fn preserved_schema_strings_are_still_scrubbed() {
        let line =
            r#"{"arguments":{"token":{"type":"string","description":"key sk-1234567890abcdef"}}}"#;
        let out = redact_line(line, RedactPolicy::Redacted);
        assert!(out.contains(r#""type":"string""#), "got: {out}");
        assert!(!out.contains("sk-1234567890abcdef"), "got: {out}");
        assert!(out.contains("[REDACTED]"), "got: {out}");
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

    proptest! {
        /// Redacting twice changes nothing: the placeholder itself must not
        /// look like a secret.
        #[test]
        fn redaction_is_idempotent(text in "\\PC{0,300}") {
            let once = redact_line(&text, RedactPolicy::Redacted);
            let twice = redact_line(&once, RedactPolicy::Redacted);
            prop_assert_eq!(once, twice);
        }

        /// Redaction rewrites values, never the JSON structure.
        #[test]
        fn redaction_keeps_json_valid(
            key in prop::sample::select(vec![
                "authorization", "api_key", "password", "token", "cookie", "client_secret",
            ]),
            secret in "[A-Za-z0-9]{8,64}",
        ) {
            let line = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "params": { "name": "echo", "arguments": { key: secret } }
            })
            .to_string();
            let out = redact_line(&line, RedactPolicy::Redacted);
            prop_assert!(
                serde_json::from_str::<Value>(&out).is_ok(),
                "output must stay valid JSON: {}",
                out
            );
        }

        /// GitHub-token-shaped strings never survive redaction.
        #[test]
        fn github_token_shape_never_survives(body in "[A-Za-z0-9]{36}") {
            let token = format!("ghp_{body}");
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"echo","arguments":{{"text":"{token}"}}}}}}"#
            );
            let out = redact_line(&line, RedactPolicy::Redacted);
            prop_assert!(!out.contains(&token), "secret survived: {}", out);
        }

        /// `sk-` keys (with a digit or uppercase in the body, as the shape
        /// rule requires) never survive.
        #[test]
        fn sk_key_shape_never_survives(body in "[A-Za-z0-9]{24,48}") {
            let token = format!("sk-A{body}");
            let out = redact_line(
                &format!(r#"{{"text":"{token}"}}"#),
                RedactPolicy::Redacted,
            );
            prop_assert!(!out.contains(&token), "secret survived: {}", out);
        }
    }
}
