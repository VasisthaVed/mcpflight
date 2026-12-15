//! Fake MCP server fixture for tests and demos (task P0-6).
//!
//! Speaks newline-delimited JSON-RPC on stdio, like a real MCP server:
//! `initialize` / `server/discover` handshake, `tools/list` with one `echo`
//! tool, `tools/call` echo, `ping`, and JSON-RPC errors for unknown methods.
//! Malformed input gets a parse error; notifications get no response.
//! Only protocol frames go to stdout; logs go to stderr.

use std::io::{BufRead, BufReader, Write};

use serde_json::{Value, json};

fn send(stdout: &mut impl Write, value: &Value) {
    let line = value.to_string();
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
}

fn result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn handle(request: &Value) -> Option<Value> {
    let method = request.get("method")?.as_str()?;
    let id = request.get("id")?.clone();

    let response = match method {
        "initialize" => result(
            id,
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "fake-server", "version": "0.1.0" }
            }),
        ),
        "server/discover" => result(
            id,
            json!({
                "protocolVersion": "2026-07-28",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "fake-server", "version": "0.1.0" }
            }),
        ),
        "tools/list" => result(
            id,
            json!({
                "tools": [{
                    "name": "echo",
                    "description": "Echo the provided text back.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "text": { "type": "string", "description": "Text to echo" }
                        },
                        "required": ["text"]
                    },
                    "annotations": {
                        "readOnlyHint": true,
                        "destructiveHint": false,
                        "idempotentHint": true,
                        "openWorldHint": false
                    }
                }]
            }),
        ),
        "tools/call" => {
            let params = request.get("params");
            let name = params
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if name == "echo" {
                let text = params
                    .and_then(|p| p.get("arguments"))
                    .and_then(|a| a.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                result(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": text }],
                        "isError": false
                    }),
                )
            } else {
                result(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": format!("unknown tool: {name}") }],
                        "isError": true
                    }),
                )
            }
        }
        "ping" => result(id, json!({})),
        other => error(id, -32601, &format!("method not found: {other}")),
    };
    Some(response)
}

fn main() {
    eprintln!("fake-server: ready on stdio");
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in BufReader::new(stdin.lock()).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(&line) {
            Ok(request) => {
                if let Some(response) = handle(&request) {
                    send(&mut stdout, &response);
                }
            }
            Err(_) => send(&mut stdout, &error(Value::Null, -32700, "parse error")),
        }
    }
}
