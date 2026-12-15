//! One OpenCode process for one workspace: launch, HTTP calls, event stream, shutdown
//! (ADR-0008). Only this module knows the engine's port and password.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use super::config::EngineConfig;
use super::mcp::McpServer;
use crate::AppError;

/// Variables the child keeps from Relay's own environment. Everything else is dropped, so
/// no stray provider key or engine setting leaks in.
const KEEP_ENV: &[&str] = &[
    // Windows
    "SystemRoot",
    "SYSTEMROOT",
    "windir",
    "ComSpec",
    "PATHEXT",
    "SystemDrive",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "CommonProgramFiles",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "OS",
    "USERNAME",
    "COMPUTERNAME",
    // Unix
    "HOME",
    "USER",
    "LANG",
    "LC_ALL",
    "TMPDIR",
    "SHELL",
    // Both
    "PATH",
    "Path",
];

const ENGINE_FLAGS: &[(&str, &str)] = &[
    ("OPENCODE_DISABLE_PROJECT_CONFIG", "1"),
    ("OPENCODE_DISABLE_AUTOUPDATE", "1"),
    ("OPENCODE_DISABLE_CLAUDE_CODE", "1"),
    ("OPENCODE_DISABLE_CLAUDE_CODE_PROMPT", "1"),
    ("OPENCODE_DISABLE_CLAUDE_CODE_SKILLS", "1"),
    ("OPENCODE_DISABLE_FREE_MODELS", "1"),
];

const START_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_LOG_TAIL: usize = 8 * 1024;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Where the engine binary is: next to Relay's executable when bundled (`externalBin`), or
/// in `src-tauri/binaries` during development.
pub fn locate_binary() -> Option<PathBuf> {
    // Debug builds run the fetched original, not the copy Tauri's build places next to the
    // executable: a running engine locks its file, and the next build has to overwrite that copy.
    if cfg!(debug_assertions) {
        let triple = env!("RELAY_TARGET_TRIPLE");
        let ext = if cfg!(windows) { ".exe" } else { "" };
        let dev = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join(format!("opencode-{triple}{ext}"));
        if dev.is_file() {
            return Some(dev);
        }
    }
    let exe = if cfg!(windows) {
        "opencode.exe"
    } else {
        "opencode"
    };
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    Some(dir.join(exe)).filter(|p| p.is_file())
}

fn base64(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn random_secret() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Called for each event from the engine: `(type, data)`.
pub type EventSink = Arc<dyn Fn(&str, &Value) + Send + Sync>;

pub struct LaunchSpec<'a> {
    pub binary: &'a Path,
    pub workspace_root: &'a Path,
    /// Private directory for this engine's config, data, cache and state.
    pub home: &'a Path,
    pub config: EngineConfig,
    pub mcp: McpServer,
    pub on_event: EventSink,
    /// Called once if the process exits on its own (crash), with the end of its log.
    pub on_exit: Box<dyn FnOnce(String) + Send>,
}

pub struct Engine {
    base: String,
    auth: String,
    pub version: String,
    http: ureq::Agent,
    child: Mutex<Option<Child>>,
    stopping: Arc<AtomicBool>,
    _mcp: McpServer,
}

fn agent(read_timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        // Talk to 127.0.0.1 directly, never through a proxy from the environment.
        .proxy(None)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_per_read(read_timeout)
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .build()
        .new_agent()
}

fn engine_error(what: &str, status: u16, body: &str) -> AppError {
    // The engine's errors are `{ _tag, message }`; show the message only.
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| body.chars().take(300).collect());
    AppError::Internal(format!(
        "The agent engine refused to {what} ({status}): {message}"
    ))
}

impl Engine {
    pub fn launch(spec: LaunchSpec<'_>) -> Result<Arc<Self>, AppError> {
        // An engine left behind by a Relay that was killed (no clean exit) still holds its
        // data directory: stop it first.
        let pid_file = spec.home.join("engine.pid");
        if let Some(pid) = std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|p| p.trim().parse::<u32>().ok())
        {
            kill_stale_engine(pid, spec.binary);
        }
        let config_dir = spec.home.join("config").join("opencode");
        std::fs::create_dir_all(&config_dir)?;
        let text = serde_json::to_string_pretty(&spec.config.json)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        std::fs::write(config_dir.join("opencode.json"), text)?;

        let password = random_secret();
        let mut cmd = Command::new(spec.binary);
        cmd.args(["serve", "--hostname", "127.0.0.1", "--port", "0"])
            .current_dir(spec.workspace_root)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in std::env::vars_os() {
            if KEEP_ENV.iter().any(|keep| k.to_string_lossy() == *keep) {
                cmd.env(k, v);
            }
        }
        for (k, sub) in [
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_STATE_HOME", "state"),
        ] {
            cmd.env(k, spec.home.join(sub));
        }
        cmd.envs(ENGINE_FLAGS.iter().copied());
        cmd.env("OPENCODE_PASSWORD", &password);
        cmd.envs(
            spec.config
                .env
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str())),
        );
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| AppError::Internal(format!("Couldn't start the agent engine: {e}")))?;
        let _ = std::fs::write(&pid_file, child.id().to_string());

        // The engine prints "server listening on http://127.0.0.1:<port>" once it is ready.
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::Internal("no engine stdout".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| AppError::Internal("no engine stderr".into()))?;
        let log_tail = Arc::new(Mutex::new(String::new()));
        let (ready_tx, ready_rx) = mpsc::channel::<String>();
        spawn_log_reader(stdout, Arc::clone(&log_tail), Some(ready_tx));
        spawn_log_reader(stderr, Arc::clone(&log_tail), None);

        let base = match ready_rx.recv_timeout(START_TIMEOUT) {
            Ok(url) => url,
            Err(_) => {
                kill_tree(&mut child);
                let tail = log_tail.lock().map(|t| t.clone()).unwrap_or_default();
                return Err(AppError::Internal(format!(
                    "The agent engine didn't start in time.{}",
                    last_lines(&tail)
                )));
            }
        };

        let mut engine = Self {
            base,
            auth: format!(
                "Basic {}",
                base64(format!("opencode:{password}").as_bytes())
            ),
            version: String::new(),
            http: agent(Some(Duration::from_secs(120))),
            child: Mutex::new(Some(child)),
            stopping: Arc::new(AtomicBool::new(false)),
            _mcp: spec.mcp,
        };
        // Dropping `engine` on error stops the process.
        let info = engine.get("/api/info")?;
        engine.version = info
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let engine = Arc::new(engine);

        engine.spawn_event_stream(spec.on_event);
        engine.spawn_exit_watch(log_tail, spec.on_exit);
        Ok(engine)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn read_body(resp: ureq::http::Response<ureq::Body>, what: &str) -> Result<Value, AppError> {
        let status = resp.status().as_u16();
        let body = resp
            .into_body()
            .into_with_config()
            .limit(32 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| AppError::Internal(format!("agent engine: {e}")))?;
        if !(200..300).contains(&status) {
            return Err(engine_error(what, status, &body));
        }
        if body.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&body)
            .map_err(|e| AppError::Internal(format!("agent engine sent invalid JSON: {e}")))
    }

    pub fn get(&self, path: &str) -> Result<Value, AppError> {
        let resp = self
            .http
            .get(&self.url(path))
            .header("Authorization", &self.auth)
            .call()
            .map_err(|e| AppError::Internal(format!("The agent engine isn't answering: {e}")))?;
        Self::read_body(resp, "answer")
    }

    pub fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, AppError> {
        let url = self.url(path);
        let result = match (method, body) {
            ("DELETE", _) => self
                .http
                .delete(&url)
                .header("Authorization", &self.auth)
                .call(),
            (_, Some(b)) => self
                .http
                .post(&url)
                .header("Authorization", &self.auth)
                .header("Content-Type", "application/json")
                .send(b.to_string()),
            (_, None) => self
                .http
                .post(&url)
                .header("Authorization", &self.auth)
                .send_empty(),
        };
        let resp = result
            .map_err(|e| AppError::Internal(format!("The agent engine isn't answering: {e}")))?;
        Self::read_body(resp, "do that")
    }

    fn spawn_event_stream(self: &Arc<Self>, on_event: EventSink) {
        let this = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("relay-agent-events".into())
            .spawn(move || {
                // The engine sends a heartbeat comment regularly, so a silent minute means trouble.
                let stream_agent = agent(Some(Duration::from_secs(60)));
                while !this.stopping.load(Ordering::SeqCst) {
                    let resp = stream_agent
                        .get(&this.url("/api/event"))
                        .header("Authorization", &this.auth)
                        .header("Accept", "text/event-stream")
                        .call();
                    if let Ok(resp) = resp {
                        if resp.status().is_success() {
                            let reader =
                                resp.into_body().into_with_config().limit(u64::MAX).reader();
                            read_sse(BufReader::new(reader), &this.stopping, on_event.as_ref());
                        }
                    }
                    if this.stopping.load(Ordering::SeqCst) {
                        break;
                    }
                    // Reconnect. Events sent in between are lost; the UI reloads history when a
                    // request ends, so the transcript still ends up complete.
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
    }

    fn spawn_exit_watch(
        self: &Arc<Self>,
        log_tail: Arc<Mutex<String>>,
        on_exit: Box<dyn FnOnce(String) + Send>,
    ) {
        let this = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("relay-agent-watch".into())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_millis(500));
                if this.stopping.load(Ordering::SeqCst) {
                    return;
                }
                let exited = match this.child.lock() {
                    Ok(mut guard) => match guard.as_mut().map(Child::try_wait) {
                        Some(Ok(Some(status))) => Some(status.to_string()),
                        Some(Err(e)) => Some(e.to_string()),
                        _ => None,
                    },
                    Err(_) => Some("lock poisoned".into()),
                };
                if let Some(status) = exited {
                    this.stopping.store(true, Ordering::SeqCst);
                    let tail = log_tail.lock().map(|t| t.clone()).unwrap_or_default();
                    on_exit(format!(
                        "The agent engine stopped unexpectedly ({status}).{}",
                        last_lines(&tail)
                    ));
                    return;
                }
            });
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                kill_tree(&mut child);
                let _ = child.wait();
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn last_lines(tail: &str) -> String {
    let lines: Vec<&str> = tail
        .lines()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .take(3)
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let text: Vec<&str> = lines.into_iter().rev().collect();
    // The engine's log never contains keys (checked against 2.5.1), but scrub anyway.
    format!(
        " Last output: {}",
        crate::exec::redact::redact_text(&text.join(" | "))
    )
}

fn spawn_log_reader<R: Read + Send + 'static>(
    pipe: R,
    tail: Arc<Mutex<String>>,
    ready: Option<mpsc::Sender<String>>,
) {
    let _ = std::thread::Builder::new()
        .name("relay-agent-log".into())
        .spawn(move || {
            let mut ready = ready;
            for line in BufReader::new(pipe).lines() {
                let Ok(line) = line else { break };
                if let Some(tx) = &ready {
                    if let Some(url) = line.strip_prefix("server listening on ") {
                        let url = url.trim().trim_end_matches('/').to_string();
                        if url.starts_with("http://127.0.0.1:") {
                            let _ = tx.send(url);
                            ready = None;
                        }
                    }
                }
                if let Ok(mut t) = tail.lock() {
                    t.push_str(&line);
                    t.push('\n');
                    if t.len() > MAX_LOG_TAIL {
                        let cut = t.len() - MAX_LOG_TAIL;
                        let cut = (cut..t.len())
                            .find(|i| t.is_char_boundary(*i))
                            .unwrap_or(t.len());
                        t.drain(..cut);
                    }
                }
            }
        });
}

/// Reads server-sent events (`data:` lines, blank line ends an event) until the stream ends.
pub fn read_sse<R: BufRead>(
    mut reader: R,
    stop: &AtomicBool,
    on_event: &(dyn Fn(&str, &Value) + Send + Sync),
) {
    let mut data = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            if !data.is_empty() {
                if let Ok(ev) = serde_json::from_str::<Value>(&data) {
                    let kind = ev
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let payload = ev.get("data").cloned().unwrap_or(Value::Null);
                    on_event(&kind, &payload);
                }
                data.clear();
            }
        } else if let Some(rest) = l.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        }
        // Comments (": heartbeat") and other fields are ignored.
    }
}

/// Stops a process from an earlier run, but only if it is still this engine binary (the PID
/// may have been reused by something else since).
fn kill_stale_engine(pid: u32, binary: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let Some(name) = binary
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
        else {
            return;
        };
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let Ok(out) = out else { return };
        let listed = String::from_utf8_lossy(&out.stdout).to_lowercase();
        if listed.starts_with(&format!("\"{name}\"")) {
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, binary);
    }
}

fn kill_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    let _ = child.kill();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("opencode:pw", "b3BlbmNvZGU6cHc="),
        ] {
            assert_eq!(base64(input.as_bytes()), expected);
        }
    }

    #[test]
    fn parses_server_sent_events() {
        let text = "data: {\"type\":\"server.connected\",\"data\":{}}\n\n: heartbeat\n\ndata: {\"type\":\"session.text.delta\",\"data\":{\"delta\":\"hi\"}}\r\n\r\n";
        let seen = Mutex::new(Vec::new());
        read_sse(text.as_bytes(), &AtomicBool::new(false), &|kind, data| {
            seen.lock().unwrap().push((kind.to_string(), data.clone()))
        });
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].0, "session.text.delta");
        assert_eq!(seen[1].1["delta"], "hi");
    }
}
