//! Newline-delimited JSON-RPC 2.0 frame parsing for the MCP stdio transport.
//!
//! Parsing is permissive by design: unknown fields and methods are preserved
//! in `raw`, because a capture tool must never reject traffic it does not
//! understand. See `docs/design/ARCHITECTURE.md` §2.3 (pairing) and D-011.

use serde_json::Value;

/// Direction a frame traveled on the wire, relative to the proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// MCP client (agent/host) → MCP server.
    ClientToServer,
    /// MCP server → MCP client (agent/host).
    ServerToClient,
}

impl Direction {
    /// Stable text form stored in the session database.
    pub fn as_str(&self) -> &'static str {
        match self {
            Direction::ClientToServer => "c2s",
            Direction::ServerToClient => "s2c",
        }
    }
}

/// Classification of a single JSON-RPC frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    /// Has both `method` and `id`.
    Request,
    /// Has `method` but no `id` (fire-and-forget).
    Notification,
    /// Has `id` and `result`, no `method`.
    Response,
    /// Has `id` and `error`, no `method`.
    Error,
    /// Not valid JSON-RPC (unparseable, or missing required members).
    Invalid,
}

/// Semantic role of a JSON-RPC method.
///
/// Analysis must not hardcode one MCP spec revision: both eras are relayed
/// untouched (D-011) and extensions add methods we have never heard of. The
/// classification is table-first with prefix fallbacks, and anything unknown
/// is [`MethodClass::Other`] - preserved and analyzed generically, never
/// rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodClass {
    /// Handshake / identity: `initialize`, `notifications/initialized`,
    /// `server/discover`, `ping`.
    Lifecycle,
    /// Capability enumeration: any `*/list` endpoint.
    Discovery,
    /// A tool/prompt/resource invocation: `tools/call`, `prompts/get`,
    /// `resources/read`.
    Invoke,
    /// A long-lived change-notification stream: `subscriptions/listen`.
    Listen,
    /// Task-extension traffic: `tasks/get`, `tasks/update`, `tasks/cancel`.
    Task,
    /// Fire-and-forget `notifications/*`.
    Notify,
    /// Unknown or extension method.
    Other,
}

impl MethodClass {
    /// Classify a method name. Order matters: the exact table wins over the
    /// prefix rules, and `notifications/*` is checked before the `*/list`
    /// suffix so `notifications/resources/list_changed` stays a notification.
    pub fn of(method: &str) -> MethodClass {
        match method {
            "initialize" | "notifications/initialized" | "server/discover" | "ping" => {
                MethodClass::Lifecycle
            }
            "tools/call" | "prompts/get" | "resources/read" => MethodClass::Invoke,
            "subscriptions/listen" => MethodClass::Listen,
            m if m.starts_with("tasks/") => MethodClass::Task,
            m if m.starts_with("notifications/") => MethodClass::Notify,
            m if m.ends_with("/list") => MethodClass::Discovery,
            _ => MethodClass::Other,
        }
    }
}

/// Classification of `result.resultType` (2026-07-28).
///
/// A missing field means `complete`: servers from earlier revisions omit it
/// and clients MUST treat it as complete. The value space is open-ended
/// (extensions define their own, e.g. the tasks extension's `task`), so an
/// unknown value is [`ResultTypeClass::Unrecognized`] - treated as invalid by
/// the spec, but never rejected at parse time: capture preserves everything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultTypeClass {
    /// Ordinary final result (also the default when the field is absent).
    Complete,
    /// MRTR interim result: the client must answer `inputRequests` and retry.
    InputRequired,
    /// Tasks extension: the operation continues as a pollable task.
    Task,
    /// Extension-defined or invalid value.
    Unrecognized(String),
}

impl ResultTypeClass {
    pub fn of(result_type: Option<&str>) -> Self {
        match result_type {
            None | Some("complete") => Self::Complete,
            Some("input_required") => Self::InputRequired,
            Some("task") => Self::Task,
            Some(other) => Self::Unrecognized(other.to_string()),
        }
    }
}

/// JSON-RPC request identifier. IDs are sender-scoped: a response pairs with
/// the most recent unanswered request carrying the same ID in the opposite
/// direction (see ARCHITECTURE §2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RpcId {
    /// Numeric id, e.g. `1`.
    Number(i64),
    /// String id, e.g. `"abc"`.
    Str(String),
    /// Explicit `null` id.
    Null,
}

impl RpcId {
    /// Canonical text encoding stored in the database: numbers bare (`1`),
    /// strings JSON-quoted (`"abc"`), null as `null`.
    pub fn as_text(&self) -> String {
        match self {
            RpcId::Number(n) => n.to_string(),
            RpcId::Str(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()),
            RpcId::Null => "null".to_string(),
        }
    }

    fn from_value(value: &Value) -> RpcId {
        match value {
            Value::Number(n) => n
                .as_i64()
                .map_or_else(|| RpcId::Str(n.to_string()), RpcId::Number),
            Value::String(s) => RpcId::Str(s.clone()),
            _ => RpcId::Null,
        }
    }
}

/// One captured frame. `raw` is the captured line with the trailing newline
/// stripped: exact wire bytes when the capture policy is `off`/`full`, and the
/// redacted, re-serialized copy under the default `redacted` policy. The
/// *forwarded* stream is always byte-faithful; this is the recorded copy.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// Traveling direction relative to the proxy.
    pub direction: Direction,
    /// Frame classification.
    pub kind: FrameKind,
    /// JSON-RPC method name (`tools/call`, `tools/list`, ...), if any.
    pub method: Option<String>,
    /// Request identifier, if the frame carries one.
    pub rpc_id: Option<RpcId>,
    /// Exact frame text as received (newline stripped).
    pub raw: String,
    /// Length of `raw` in bytes.
    pub payload_bytes: usize,
    /// `result.resultType` when present (MRTR `input_required`, ...).
    pub result_type: Option<String>,
    /// JSON-RPC error code when `kind == Error`.
    pub error_code: Option<i64>,
    /// True when a tool result carries `isError: true`.
    pub tool_is_error: bool,
}

impl Frame {
    /// Parse one line. Returns `None` for empty/whitespace-only lines, which
    /// carry no frame. Malformed JSON yields a [`FrameKind::Invalid`] frame
    /// rather than an error: capture must record everything, even garbage.
    pub fn parse(direction: Direction, line: &str) -> Option<Frame> {
        let raw = line.trim_end_matches(['\r', '\n']);
        if raw.trim().is_empty() {
            return None;
        }
        let payload_bytes = raw.len();
        let base = Frame {
            direction,
            kind: FrameKind::Invalid,
            method: None,
            rpc_id: None,
            raw: raw.to_string(),
            payload_bytes,
            result_type: None,
            error_code: None,
            tool_is_error: false,
        };
        match serde_json::from_str(raw) {
            Ok(value) => Some(base.with_parsed(&value)),
            // Unparseable input is still captured, as an Invalid frame:
            // a recorder must never drop evidence of garbage on the wire.
            Err(_) => Some(base),
        }
    }

    /// Parse one line from raw wire bytes.
    ///
    /// Valid UTF-8 delegates to [`Frame::parse`]. Invalid UTF-8 is still
    /// recorded, never dropped: it yields an [`FrameKind::Invalid`] frame whose
    /// `raw` is the lossy UTF-8 rendering and whose `payload_bytes` is the
    /// original byte length (the lossy rendering's length would misreport what
    /// was actually on the wire). Empty or whitespace-only input returns `None`,
    /// matching [`Frame::parse`].
    pub fn parse_bytes(direction: Direction, bytes: &[u8]) -> Option<Frame> {
        match std::str::from_utf8(bytes) {
            Ok(line) => Frame::parse(direction, line),
            Err(_) => {
                // Strip the line terminator the same way `parse` does, then
                // record the rest lossily with its true byte count.
                let mut end = bytes.len();
                while end > 0 && matches!(bytes[end - 1], b'\r' | b'\n') {
                    end -= 1;
                }
                let raw_bytes = &bytes[..end];
                let raw = String::from_utf8_lossy(raw_bytes);
                if raw.trim().is_empty() {
                    return None;
                }
                Some(Frame {
                    direction,
                    kind: FrameKind::Invalid,
                    method: None,
                    rpc_id: None,
                    raw: raw.into_owned(),
                    payload_bytes: raw_bytes.len(),
                    result_type: None,
                    error_code: None,
                    tool_is_error: false,
                })
            }
        }
    }

    fn with_parsed(mut self, value: &Value) -> Frame {
        self.method = value
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string);
        self.rpc_id = value.get("id").map(RpcId::from_value);

        self.kind = match (&self.method, &self.rpc_id, value.get("error")) {
            (Some(_), Some(_), _) => FrameKind::Request,
            (Some(_), None, _) => FrameKind::Notification,
            (None, _, Some(_)) => FrameKind::Error,
            (None, Some(_), None) => FrameKind::Response,
            (None, None, None) => FrameKind::Invalid,
        };

        self.result_type = value
            .get("result")
            .and_then(|r| r.get("resultType"))
            .and_then(Value::as_str)
            .map(str::to_string);
        self.error_code = value
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(Value::as_i64);
        self.tool_is_error = value
            .get("result")
            .and_then(|r| r.get("isError"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self
    }

    /// True for JSON-RPC errors and tool-level errors (`isError: true`).
    pub fn is_error(&self) -> bool {
        self.kind == FrameKind::Error || self.tool_is_error
    }

    /// Tool name for `tools/call` requests, from `params.name`.
    ///
    /// Re-parses `raw` on demand; frames are small and this keeps `Frame`
    /// free of a retained `Value`.
    pub fn tool_name(&self) -> Option<String> {
        if self.method.as_deref() != Some("tools/call") {
            return None;
        }
        let value: Value = serde_json::from_str(&self.raw).ok()?;
        value
            .get("params")
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn parse_c2s(line: &str) -> Frame {
        Frame::parse(Direction::ClientToServer, line).expect("frame expected")
    }

    #[test]
    fn parses_request() {
        let f = parse_c2s(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#);
        assert_eq!(f.kind, FrameKind::Request);
        assert_eq!(f.method.as_deref(), Some("tools/list"));
        assert_eq!(f.rpc_id, Some(RpcId::Number(1)));
        assert_eq!(f.direction.as_str(), "c2s");
    }

    #[test]
    fn parses_notification_without_id() {
        let f = parse_c2s(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        assert_eq!(f.kind, FrameKind::Notification);
        assert_eq!(f.rpc_id, None);
    }

    #[test]
    fn parses_response_and_result_type() {
        let f = Frame::parse(
            Direction::ServerToClient,
            r#"{"jsonrpc":"2.0","id":7,"result":{"resultType":"input_required","content":[]}}"#,
        )
        .expect("frame expected");
        assert_eq!(f.kind, FrameKind::Response);
        assert_eq!(f.result_type.as_deref(), Some("input_required"));
    }

    #[test]
    fn parses_error_with_code() {
        let f = Frame::parse(
            Direction::ServerToClient,
            r#"{"jsonrpc":"2.0","id":"abc","error":{"code":-32601,"message":"not found"}}"#,
        )
        .expect("frame expected");
        assert_eq!(f.kind, FrameKind::Error);
        assert_eq!(f.error_code, Some(-32601));
        assert!(f.is_error());
        assert_eq!(
            f.rpc_id.as_ref().map(RpcId::as_text).as_deref(),
            Some("\"abc\"")
        );
    }

    #[test]
    fn parses_tool_error_result() {
        let f = parse_c2s(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"}}}"#,
        );
        assert_eq!(f.tool_name().as_deref(), Some("echo"));
        assert!(!f.is_error());

        let r = Frame::parse(
            Direction::ServerToClient,
            r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"boom"}],"isError":true}}"#,
        )
        .expect("frame expected");
        assert!(r.is_error());
        assert_eq!(r.kind, FrameKind::Response);
    }

    #[test]
    fn invalid_json_is_recorded_not_rejected() {
        let f = parse_c2s("not json at all");
        assert_eq!(f.kind, FrameKind::Invalid);
        assert_eq!(f.raw, "not json at all");
        assert_eq!(f.payload_bytes, 15);
    }

    #[test]
    fn empty_lines_are_skipped() {
        assert!(Frame::parse(Direction::ClientToServer, "").is_none());
        assert!(Frame::parse(Direction::ClientToServer, "   \r\n").is_none());
    }

    #[test]
    fn non_utf8_bytes_are_recorded_not_rejected() {
        // Invalid UTF-8 must still become a frame: capture never drops garbage.
        let bytes: &[u8] = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":\"\xff\xfe\"}\r\n";
        let f = Frame::parse_bytes(Direction::ServerToClient, bytes).expect("frame expected");
        assert_eq!(f.kind, FrameKind::Invalid);
        assert_eq!(f.direction, Direction::ServerToClient);
        // Original byte length minus the CRLF terminator - not the length of
        // the lossy rendering (replacement chars are 3 bytes each).
        assert_eq!(f.payload_bytes, bytes.len() - 2);
        assert!(
            f.raw.contains('\u{FFFD}'),
            "raw must be the lossy rendering: {:?}",
            f.raw
        );
    }

    #[test]
    fn final_line_without_trailing_newline_parses() {
        let bytes = br#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#;
        let f = Frame::parse_bytes(Direction::ClientToServer, bytes).expect("frame expected");
        assert_eq!(f.kind, FrameKind::Request);
        assert_eq!(f.method.as_deref(), Some("ping"));
        assert_eq!(f.payload_bytes, bytes.len());
    }

    #[test]
    fn parse_bytes_skips_empty_and_whitespace_lines() {
        assert!(Frame::parse_bytes(Direction::ClientToServer, b"").is_none());
        assert!(Frame::parse_bytes(Direction::ClientToServer, b"\r\n").is_none());
        assert!(Frame::parse_bytes(Direction::ClientToServer, b"   ").is_none());
    }

    #[test]
    fn object_without_method_or_id_is_invalid() {
        let f = parse_c2s(r#"{"hello":"world"}"#);
        assert_eq!(f.kind, FrameKind::Invalid);
    }

    #[test]
    fn method_classes_cover_both_eras_and_extensions() {
        // Exact table: legacy lifecycle and modern discovery.
        assert_eq!(MethodClass::of("initialize"), MethodClass::Lifecycle);
        assert_eq!(MethodClass::of("server/discover"), MethodClass::Lifecycle);
        assert_eq!(MethodClass::of("tools/call"), MethodClass::Invoke);
        assert_eq!(MethodClass::of("resources/read"), MethodClass::Invoke);
        assert_eq!(MethodClass::of("subscriptions/listen"), MethodClass::Listen);
        // Prefix and suffix rules.
        assert_eq!(MethodClass::of("tools/list"), MethodClass::Discovery);
        assert_eq!(MethodClass::of("prompts/list"), MethodClass::Discovery);
        assert_eq!(MethodClass::of("tasks/get"), MethodClass::Task);
        assert_eq!(
            MethodClass::of("notifications/progress"),
            MethodClass::Notify
        );
        // A notification about a list is a notification, not a discovery.
        assert_eq!(
            MethodClass::of("notifications/tools/list_changed"),
            MethodClass::Notify
        );
        // Unknown extension methods are preserved, never rejected.
        assert_eq!(MethodClass::of("x-vendor/do_thing"), MethodClass::Other);
    }

    #[test]
    fn result_type_class_defaults_to_complete_and_flags_unknown() {
        assert_eq!(ResultTypeClass::of(None), ResultTypeClass::Complete);
        assert_eq!(
            ResultTypeClass::of(Some("complete")),
            ResultTypeClass::Complete
        );
        assert_eq!(
            ResultTypeClass::of(Some("input_required")),
            ResultTypeClass::InputRequired
        );
        assert_eq!(ResultTypeClass::of(Some("task")), ResultTypeClass::Task);
        assert_eq!(
            ResultTypeClass::of(Some("x-vendor/fancy")),
            ResultTypeClass::Unrecognized("x-vendor/fancy".into())
        );
    }

    proptest! {
        /// Hostile bytes must never panic the capture path - it records
        /// everything, including garbage.
        #[test]
        fn parse_never_panics_on_arbitrary_bytes(
            bytes in proptest::collection::vec(any::<u8>(), 0..4096),
            from_client in any::<bool>(),
        ) {
            let direction = if from_client { Direction::ClientToServer } else { Direction::ServerToClient };
            if let Some(frame) = Frame::parse_bytes(direction, &bytes) {
                let _ = frame.is_error();
                let _ = frame.tool_name();
                prop_assert!(frame.payload_bytes <= bytes.len());
            }
        }

        /// Any JSON-RPC request shape is classified as a request and keeps
        /// its method and id.
        #[test]
        fn request_roundtrip_classification(
            method in "[a-z][a-z0-9/_-]{0,30}",
            id in 0i64..1_000_000,
        ) {
            let line = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}"}}"#);
            let frame = Frame::parse(Direction::ClientToServer, &line).unwrap();
            prop_assert_eq!(frame.kind, FrameKind::Request);
            prop_assert_eq!(frame.method.as_deref(), Some(method.as_str()));
            prop_assert_eq!(frame.rpc_id, Some(RpcId::Number(id)));
        }
    }
}
