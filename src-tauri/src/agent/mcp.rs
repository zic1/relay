//! The tools Relay gives the agent engine, served over MCP (JSON-RPC over HTTP) on 127.0.0.1.
//!
//! One server per engine, with a per-launch bearer token that only Relay and that engine's
//! config know. It speaks just enough of the protocol for a tool server: `initialize`,
//! `tools/list`, `tools/call` and `ping`. Each request is answered with a plain JSON response
//! (no server-sent events, no sessions).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::config::RUN_COMMAND_TOOL;

const MAX_BODY: usize = 1024 * 1024;
const MAX_HEADER_LINES: usize = 100;
/// Matches what the engine asks for; it also accepts older revisions.
const PROTOCOL_VERSION: &str = "2025-11-25";

pub struct ToolOutput {
    pub text: String,
    pub is_error: bool,
}

/// What a tool call does. Implemented by the agent service; blocks until the call is done.
pub trait ToolHandler: Send + Sync {
    fn run_command(
        &self,
        session_id: Option<&str>,
        command: &str,
        cwd: &str,
        reason: Option<&str>,
    ) -> ToolOutput;
}

pub struct McpServer {
    port: u16,
    stop: Arc<AtomicBool>,
}

impl McpServer {
    pub fn start(token: String, handler: Arc<dyn ToolHandler>) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let token = Arc::new(token);
        {
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("relay-mcp".into())
                .spawn(move || {
                    for conn in listener.incoming() {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        let Ok(conn) = conn else { continue };
                        let token = Arc::clone(&token);
                        let handler = Arc::clone(&handler);
                        let _ = std::thread::Builder::new()
                            .name("relay-mcp-conn".into())
                            .spawn(move || serve_connection(conn, &token, handler.as_ref()));
                    }
                })?;
        }
        Ok(Self { port, stop })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the flag.
        let _ = TcpStream::connect_timeout(
            &([127, 0, 0, 1], self.port).into(),
            Duration::from_millis(200),
        );
    }
}

struct Request {
    method: String,
    path: String,
    authorization: Option<String>,
    close: bool,
    body: Vec<u8>,
}

fn read_request(reader: &mut BufReader<TcpStream>) -> Option<Request> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut length = 0usize;
    let mut authorization = None;
    let mut close = false;
    for _ in 0..MAX_HEADER_LINES {
        let mut header = String::new();
        if reader.read_line(&mut header).ok()? == 0 {
            return None;
        }
        let header = header.trim_end();
        if header.is_empty() {
            let mut body = vec![0; length];
            reader.read_exact(&mut body).ok()?;
            return Some(Request {
                method,
                path,
                authorization,
                close,
                body,
            });
        }
        let (name, value) = header.split_once(':')?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => {
                length = value.parse().ok()?;
                if length > MAX_BODY {
                    return None;
                }
            }
            "authorization" => authorization = Some(value.to_string()),
            "connection" => close = value.eq_ignore_ascii_case("close"),
            // Chunked bodies aren't used by the engine; refuse rather than misread them.
            "transfer-encoding" => return None,
            _ => {}
        }
    }
    None
}

fn respond(stream: &mut TcpStream, status: &str, body: Option<&Value>) -> std::io::Result<()> {
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let content_type = if body.is_empty() {
        ""
    } else {
        "Content-Type: application/json\r\n"
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\n{content_type}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

/// Constant-time comparison, so the token can't be guessed byte by byte from timings.
fn token_matches(header: Option<&str>, token: &str) -> bool {
    let Some(given) = header.and_then(|h| h.strip_prefix("Bearer ")) else {
        return false;
    };
    let (a, b) = (given.as_bytes(), token.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn serve_connection(stream: TcpStream, token: &str, handler: &dyn ToolHandler) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    while let Some(req) = read_request(&mut reader) {
        let ok = if !token_matches(req.authorization.as_deref(), token) {
            respond(&mut writer, "401 Unauthorized", None)
        } else if req.path != "/mcp" {
            respond(&mut writer, "404 Not Found", None)
        } else if req.method != "POST" {
            // No server-initiated messages: the optional event stream isn't offered.
            respond(&mut writer, "405 Method Not Allowed", None)
        } else {
            match serde_json::from_slice::<Value>(&req.body) {
                Ok(msg) => match handle(&msg, handler) {
                    Some(reply) => respond(&mut writer, "200 OK", Some(&reply)),
                    None => respond(&mut writer, "202 Accepted", None),
                },
                Err(_) => respond(
                    &mut writer,
                    "400 Bad Request",
                    Some(&rpc_error(Value::Null, -32700, "Parse error")),
                ),
            }
        };
        if ok.is_err() || req.close {
            break;
        }
    }
    let _ = writer.shutdown(Shutdown::Both);
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn tool_definitions() -> Value {
    json!([{
        "name": RUN_COMMAND_TOOL,
        "title": "Run a command",
        "description": "Run one program in the workspace, for example `npm test`, `cargo build` or `git status`. \
    The user sees the exact command and approves it in Relay before it runs (commands that only read may run \
    without asking, if the user allows that). This is not a shell: pass a single program and its arguments. \
    Pipes, redirection, `&&`, `;`, environment assignments and shell programs are not supported. Run steps one \
    at a time, or use a script from the project. Returns the exit code and the output.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "command": { "type": "string", "description": "The program and its arguments, e.g. `npm run lint`." },
                "cwd": { "type": "string", "description": "Working directory relative to the workspace root. Defaults to the root." },
                "reason": { "type": "string", "description": "One sentence on why, shown to the user next to the command." }
            },
            "required": ["command"],
            "additionalProperties": false
        }
    }])
}

/// Handles one JSON-RPC message. `None` for notifications (no reply expected).
fn handle(msg: &Value, handler: &dyn ToolHandler) -> Option<Value> {
    let id = msg.get("id").cloned()?;
    let method = msg
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(match method {
        "initialize" => rpc_result(
            id,
            json!({
                "protocolVersion": msg.pointer("/params/protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION),
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "relay", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Relay runs commands for you after the user approves them. Use run_command for every command."
            }),
        ),
        "ping" => rpc_result(id, json!({})),
        "tools/list" => rpc_result(id, json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if name != RUN_COMMAND_TOOL {
                return Some(rpc_error(id, -32602, &format!("Unknown tool: {name}")));
            }
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            let Some(command) = args
                .get("command")
                .and_then(Value::as_str)
                .filter(|c| !c.trim().is_empty())
            else {
                return Some(rpc_result(id, tool_result("`command` is required.", true)));
            };
            let cwd = args.get("cwd").and_then(Value::as_str).unwrap_or("");
            let reason = args.get("reason").and_then(Value::as_str);
            let session = params
                .pointer("/_meta/ai.opencode~1sessionID")
                .and_then(Value::as_str);
            let out = handler.run_command(session, command, cwd, reason);
            rpc_result(id, tool_result(&out.text, out.is_error))
        }
        _ => rpc_error(id, -32601, "Method not found"),
    })
}

fn tool_result(text: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<(Option<String>, String, String)>>);

    impl ToolHandler for Recorder {
        fn run_command(
            &self,
            session_id: Option<&str>,
            command: &str,
            cwd: &str,
            _reason: Option<&str>,
        ) -> ToolOutput {
            self.0.lock().unwrap().push((
                session_id.map(str::to_string),
                command.to_string(),
                cwd.to_string(),
            ));
            ToolOutput {
                text: format!("ran {command}"),
                is_error: false,
            }
        }
    }

    fn post(port: u16, token: &str, body: &str) -> (String, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            s,
            "POST /mcp HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let (head, body) = out.split_once("\r\n\r\n").unwrap();
        (head.lines().next().unwrap().to_string(), body.to_string())
    }

    #[test]
    fn serves_tools_and_rejects_bad_tokens() {
        let rec = Arc::new(Recorder::default());
        let server = McpServer::start("secret-token".into(), rec.clone()).unwrap();
        let port = server.port;

        let (status, _) = post(
            port,
            "wrong",
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        );
        assert!(status.contains("401"), "{status}");
        assert!(rec.0.lock().unwrap().is_empty());

        let (status, body) = post(
            port,
            "secret-token",
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
        );
        assert!(status.contains("200"));
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["protocolVersion"], "2025-11-25");

        let (status, _) = post(
            port,
            "secret-token",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert!(status.contains("202"));

        let (_, body) = post(
            port,
            "secret-token",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        );
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["tools"][0]["name"], "run_command");

        let call = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"run_command","arguments":{"command":"git status","cwd":"src"},"_meta":{"ai.opencode/sessionID":"ses_1"}}}"#;
        let (_, body) = post(port, "secret-token", call);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["content"][0]["text"], "ran git status");
        assert_eq!(v["result"]["isError"], false);
        assert_eq!(
            rec.0.lock().unwrap()[0],
            (Some("ses_1".into()), "git status".into(), "src".into())
        );

        let (_, body) = post(
            port,
            "secret-token",
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"other","arguments":{}}}"#,
        );
        assert!(body.contains("Unknown tool"));
    }

    #[test]
    fn token_comparison() {
        assert!(token_matches(Some("Bearer abc"), "abc"));
        assert!(!token_matches(Some("Bearer abd"), "abc"));
        assert!(!token_matches(Some("abc"), "abc"));
        assert!(!token_matches(None, "abc"));
    }
}
