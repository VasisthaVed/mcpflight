//! mcpflight library: MCP traffic capture, recording, and analysis.
//!
//! The capture path is a byte-faithful relay: frames are forwarded unchanged
//! and only a copy is parsed and recorded, so observation can never alter
//! the protocol stream. See `docs/design/ARCHITECTURE.md`.

pub mod config;
pub mod export;
pub mod frame;
pub mod http;
pub mod init;
pub mod redact;
pub mod relay;
pub mod replay;
pub mod retention;
pub mod rules;
pub mod stats;
pub mod store;
pub mod tree;
pub mod tui;
pub mod verify;
