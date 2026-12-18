#![no_main]
//! The frame parser eats hostile bytes by design: it must never panic and
//! must never lose bytes it claims to have recorded.
use libfuzzer_sys::fuzz_target;
use mcpflight::frame::{Direction, Frame};

fuzz_target!(|data: &[u8]| {
    if let Some(frame) = Frame::parse_bytes(Direction::ClientToServer, data) {
        let _ = frame.is_error();
        let _ = frame.tool_name();
        assert!(frame.payload_bytes <= data.len());
    }
});
