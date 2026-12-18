#![no_main]
//! Redaction invariants on arbitrary text: idempotent, and valid JSON in
//! stays valid JSON out.
use libfuzzer_sys::fuzz_target;
use mcpflight::redact::{RedactPolicy, redact_line};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let once = redact_line(text, RedactPolicy::Redacted);
    let twice = redact_line(&once, RedactPolicy::Redacted);
    assert_eq!(once, twice, "redaction must be idempotent");
    if serde_json::from_str::<serde_json::Value>(text).is_ok() {
        assert!(
            serde_json::from_str::<serde_json::Value>(&once).is_ok(),
            "valid JSON in must stay valid JSON out: {once}"
        );
    }
});
