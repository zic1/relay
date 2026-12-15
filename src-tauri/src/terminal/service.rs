//! Interactive terminal sessions on real pseudo-terminals (ConPTY on Windows, a Unix PTY
//! elsewhere). Each session is one shell started in an open workspace's root.
//!
//! Invariants (tested below):
//! - Sessions only start from a user action in the WebView, in an open workspace; the shell and
//!   its folder are chosen here. Agents have no handle to this service (ADR-0010).
//! - Output is streamed as numbered events and kept in a bounded scrollback, so a reloaded
//!   WebView can reattach without losing or doubling text.
//! - A session's process is killed when it is closed, when its workspace closes and when Relay
//!   exits. A shell that ends by itself (`exit`, a crash) is reported once with its exit code
//!   and stays listed, with its output, until the user closes it.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::Utc;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;

use super::shell::{self, ShellSpec};
use crate::AppError;

/// Output kept per session for reattaching (the terminal's own scrollback is in xterm.js).
const SCROLLBACK_BYTES: usize = 512 * 1024;
/// Output is batched so a chatty program doesn't flood the WebView with events.
/// Largest single input write (a big paste is split by the WebView).
pub const MAX_INPUT_BYTES: usize = 64 * 1024;
/// Open sessions across all workspaces.
const MAX_SESSIONS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "state")]
pub enum TerminalStatus {
    Running,
    /// The shell ended; `code` is its exit code when the OS reported one.
    Exited {
        code: Option<u32>,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalInfo {
    pub id: String,
    pub workspace_id: String,
    /// The shell's name, e.g. "pwsh".
    pub shell: String,
    /// Absolute folder the shell started in (the workspace root).
    pub cwd: String,
    pub status: TerminalStatus,
    /// Relay runs with administrator/root rights, so this shell does too.
    pub elevated: bool,
    pub cols: u16,
    pub rows: u16,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalOutput {
    pub id: String,
    /// Numbered from 0 per session; `TerminalSnapshot::next_seq` continues the count.
    pub seq: u64,
    pub data: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSnapshot {
    pub info: TerminalInfo,
    /// The most recent output (up to 512 KB), for redrawing after a reload.
    pub scrollback: String,
    /// The seq of the next output event; events below it are already in `scrollback`.
    pub next_seq: u64,
}

pub trait TerminalEvents: Send + Sync {
    fn output(&self, event: &TerminalOutput);
    fn updated(&self, info: &TerminalInfo);
}

struct Buffer {
    scrollback: VecDeque<String>,
    bytes: usize,
    next_seq: u64,
}

impl Buffer {
    fn push(&mut self, data: &str) -> u64 {
        self.scrollback.push_back(data.to_string());
        self.bytes += data.len();
        while self.bytes > SCROLLBACK_BYTES && self.scrollback.len() > 1 {
            if let Some(old) = self.scrollback.pop_front() {
                self.bytes -= old.len();
            }
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        seq
    }
}

struct Session {
    info: TerminalInfo,
    /// Closed (None) once the shell has exited.
    master: Option<Box<dyn MasterPty + Send>>,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    pid: Option<u32>,
    buffer: Arc<Mutex<Buffer>>,
}

pub struct TerminalService {
    sessions: Mutex<HashMap<String, Session>>,
    events: Arc<dyn TerminalEvents>,
    shell: Option<ShellSpec>,
}

fn lock<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, AppError> {
    m.lock()
        .map_err(|_| AppError::Internal("terminal lock poisoned".into()))
}

fn clamp_size(cols: u16, rows: u16) -> (u16, u16) {
    (cols.clamp(2, 1000), rows.clamp(1, 500))
}

/// Splits `bytes` at the last complete UTF-8 character, keeping an incomplete tail for the
/// next read so multi-byte characters are never cut in half.
fn take_utf8(carry: &mut Vec<u8>, bytes: &[u8]) -> String {
    carry.extend_from_slice(bytes);
    let valid = match std::str::from_utf8(carry) {
        Ok(_) => carry.len(),
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        // Invalid bytes (not just incomplete): decode lossily, nothing is carried over.
        Err(_) => carry.len(),
    };
    let text = String::from_utf8_lossy(&carry[..valid]).into_owned();
    carry.drain(..valid);
    text
}

impl TerminalService {
    pub fn new(events: Arc<dyn TerminalEvents>) -> Arc<Self> {
        Self::with_shell(events, shell::default_shell())
    }

    /// Tests pass a fixed shell; the app always uses `default_shell`.
    pub fn with_shell(events: Arc<dyn TerminalEvents>, shell: Option<ShellSpec>) -> Arc<Self> {
        Arc::new(Self {
            sessions: Mutex::new(HashMap::new()),
            events,
            shell,
        })
    }

    pub fn list(&self, workspace_id: &str) -> Result<Vec<TerminalInfo>, AppError> {
        let mut list: Vec<TerminalInfo> = lock(&self.sessions)?
            .values()
            .filter(|s| s.info.workspace_id == workspace_id)
            .map(|s| s.info.clone())
            .collect();
        list.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        Ok(list)
    }

    /// Starts the user's shell in `root`, the canonical root of an open workspace.
    pub fn create(
        self: &Arc<Self>,
        workspace_id: &str,
        root: &Path,
        cols: u16,
        rows: u16,
    ) -> Result<TerminalInfo, AppError> {
        let shell = self.shell.clone().ok_or_else(|| {
            AppError::NotFound("no shell was found on this computer to run a terminal".into())
        })?;
        if lock(&self.sessions)?.len() >= MAX_SESSIONS {
            return Err(AppError::InvalidInput(format!(
                "At most {MAX_SESSIONS} terminals can be open. Close one first."
            )));
        }
        let (cols, rows) = clamp_size(cols, rows);
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| AppError::Internal(format!("could not open a terminal: {e}")))?;

        shell::allow_ctrl_c_for_children();
        let mut cmd = CommandBuilder::new(&shell.program);
        cmd.args(&shell.args);
        cmd.cwd(root);
        for (name, _) in std::env::vars_os() {
            if shell::is_blocked_env(&name.to_string_lossy()) {
                cmd.env_remove(&name);
            }
        }
        for (name, value) in shell::extra_env() {
            cmd.env(name, value);
        }
        let mut child = pair.slave.spawn_command(cmd).map_err(|e| {
            AppError::Internal(format!("could not start {}: {e}", shell.program.display()))
        })?;
        // The slave end belongs to the child now; keeping it open would hide its exit.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| AppError::Internal(format!("terminal output: {e}")))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| AppError::Internal(format!("terminal input: {e}")))?;

        let id = uuid::Uuid::new_v4().to_string();
        let info = TerminalInfo {
            id: id.clone(),
            workspace_id: workspace_id.to_string(),
            shell: shell.label.clone(),
            cwd: root.to_string_lossy().into_owned(),
            status: TerminalStatus::Running,
            elevated: shell::is_elevated(),
            cols,
            rows,
            created_at: Utc::now().to_rfc3339(),
        };
        let buffer = Arc::new(Mutex::new(Buffer {
            scrollback: VecDeque::new(),
            bytes: 0,
            next_seq: 0,
        }));
        let pid = child.process_id();
        let killer = child.clone_killer();
        lock(&self.sessions)?.insert(
            id.clone(),
            Session {
                info: info.clone(),
                master: Some(pair.master),
                writer,
                killer,
                pid,
                buffer: Arc::clone(&buffer),
            },
        );

        // Reader: PTY output → batched, numbered events. Ends when the PTY closes.
        let events = Arc::clone(&self.events);
        let reader_id = id.clone();
        let reader_thread = std::thread::Builder::new()
            .name("relay-terminal-out".into())
            .spawn(move || {
                // Each read is one event: reads are already chunked by the OS (up to 16 KB),
                // and sending at once keeps typing echo immediate.
                let mut chunk = [0u8; 16 * 1024];
                let mut carry = Vec::new();
                let emit = |data: String| {
                    if data.is_empty() {
                        return;
                    }
                    let seq = match buffer.lock() {
                        Ok(mut b) => b.push(&data),
                        Err(_) => return,
                    };
                    events.output(&TerminalOutput {
                        id: reader_id.clone(),
                        seq,
                        data,
                    });
                };
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => emit(take_utf8(&mut carry, &chunk[..n])),
                    }
                }
                emit(String::from_utf8_lossy(&carry).into_owned());
            })
            .map_err(|e| AppError::Internal(format!("terminal reader: {e}")))?;

        // Waiter: reports the exit once all output has been read. It holds the service weakly
        // so dropping the service (tests, shutdown) still kills what is left.
        let service = Arc::downgrade(self);
        let waiter_id = id;
        std::thread::Builder::new()
            .name("relay-terminal-wait".into())
            .spawn(move || {
                let code = child.wait().ok().map(|s| s.exit_code());
                // On Windows the PTY only reports EOF once the pseudoconsole is closed, so
                // close it (by dropping the master) when the shell has exited.
                let master = service
                    .upgrade()
                    .and_then(|s| s.mark_exited(&waiter_id, code));
                drop(master);
                let _ = reader_thread.join();
                if let Some(service) = service.upgrade() {
                    service.notify(&waiter_id);
                }
            })
            .map_err(|e| AppError::Internal(format!("terminal waiter: {e}")))?;

        self.events.updated(&info);
        Ok(info)
    }

    /// Records the exit and hands back the PTY master so the caller can close it outside the
    /// lock.
    fn mark_exited(&self, id: &str, code: Option<u32>) -> Option<Box<dyn MasterPty + Send>> {
        let mut sessions = lock(&self.sessions).ok()?;
        let session = sessions.get_mut(id)?;
        session.info.status = TerminalStatus::Exited { code };
        session.master.take()
    }

    fn notify(&self, id: &str) {
        let info = lock(&self.sessions)
            .ok()
            .and_then(|s| s.get(id).map(|s| s.info.clone()));
        if let Some(info) = info {
            self.events.updated(&info);
        }
    }

    fn with_session<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Session) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let mut sessions = lock(&self.sessions)?;
        let session = sessions
            .get_mut(id)
            .ok_or_else(|| AppError::NotFound(format!("terminal {id}")))?;
        f(session)
    }

    fn running(session: &Session) -> Result<(), AppError> {
        match session.info.status {
            TerminalStatus::Running => Ok(()),
            TerminalStatus::Exited { .. } => Err(AppError::Conflict(
                "This terminal has ended. Open a new one.".into(),
            )),
        }
    }

    /// Sends keystrokes or pasted text, including control characters such as Ctrl+C (\x03).
    pub fn write(&self, id: &str, data: &str) -> Result<(), AppError> {
        if data.len() > MAX_INPUT_BYTES {
            return Err(AppError::InvalidInput(
                "input is too large to send at once".into(),
            ));
        }
        self.with_session(id, |s| {
            Self::running(s)?;
            s.writer
                .write_all(data.as_bytes())
                .and_then(|_| s.writer.flush())
                .map_err(|e| AppError::Io(format!("could not write to the terminal: {e}")))
        })
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), AppError> {
        let (cols, rows) = clamp_size(cols, rows);
        self.with_session(id, |s| {
            Self::running(s)?;
            if s.info.cols == cols && s.info.rows == rows {
                return Ok(());
            }
            let master = s.master.as_ref().ok_or_else(|| {
                AppError::Conflict("This terminal has ended. Open a new one.".into())
            })?;
            master
                .resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .map_err(|e| AppError::Internal(format!("could not resize the terminal: {e}")))?;
            s.info.cols = cols;
            s.info.rows = rows;
            Ok(())
        })
    }

    pub fn snapshot(&self, id: &str) -> Result<TerminalSnapshot, AppError> {
        self.with_session(id, |s| {
            let buffer = lock(&s.buffer)?;
            Ok(TerminalSnapshot {
                info: s.info.clone(),
                scrollback: buffer.scrollback.iter().map(String::as_str).collect(),
                next_seq: buffer.next_seq,
            })
        })
    }

    /// Ends the session's shell and everything it started, then forgets it.
    pub fn close(&self, id: &str) -> Result<(), AppError> {
        let session = lock(&self.sessions)?
            .remove(id)
            .ok_or_else(|| AppError::NotFound(format!("terminal {id}")))?;
        Self::kill(session);
        Ok(())
    }

    /// Closes every session of a workspace (it is being closed or forgotten).
    pub fn close_workspace(&self, workspace_id: &str) {
        let sessions: Vec<Session> = match lock(&self.sessions) {
            Ok(mut map) => {
                let ids: Vec<String> = map
                    .iter()
                    .filter(|(_, s)| s.info.workspace_id == workspace_id)
                    .map(|(id, _)| id.clone())
                    .collect();
                ids.iter().filter_map(|id| map.remove(id)).collect()
            }
            Err(_) => return,
        };
        sessions.into_iter().for_each(Self::kill);
    }

    /// Relay is exiting.
    pub fn shutdown(&self) {
        let sessions: Vec<Session> = match lock(&self.sessions) {
            Ok(mut map) => map.drain().map(|(_, s)| s).collect(),
            Err(_) => return,
        };
        sessions.into_iter().for_each(Self::kill);
    }

    fn kill(mut session: Session) {
        if session.info.status != TerminalStatus::Running {
            return;
        }
        // Programs started from the shell (dev servers, watchers) go too.
        if let Some(pid) = session.pid {
            kill_tree(pid);
        }
        let _ = session.killer.kill();
        drop(session.writer);
        drop(session.master);
    }
}

impl Drop for TerminalService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(unix)]
    {
        // The shell leads its own session and process group (setsid in portable-pty).
        let _ = std::process::Command::new("kill")
            .args(["-HUP", &format!("-{pid}")])
            .status();
    }
}

/// The workspace root shown to the user (without Windows' `\\?\` prefix).
pub fn display_root(root: &Path) -> PathBuf {
    dunce::simplified(root).to_path_buf()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::*;

    #[derive(Default)]
    struct Recorder {
        output: Mutex<Vec<TerminalOutput>>,
        updates: Mutex<Vec<TerminalInfo>>,
        tx: Mutex<Option<mpsc::Sender<TerminalInfo>>>,
    }

    impl TerminalEvents for Recorder {
        fn output(&self, event: &TerminalOutput) {
            self.output.lock().unwrap().push(event.clone());
        }
        fn updated(&self, info: &TerminalInfo) {
            self.updates.lock().unwrap().push(info.clone());
            if let Some(tx) = &*self.tx.lock().unwrap() {
                let _ = tx.send(info.clone());
            }
        }
    }

    /// A fast, predictable shell for tests: cmd.exe on Windows, sh elsewhere.
    fn test_shell() -> ShellSpec {
        #[cfg(windows)]
        {
            let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
            ShellSpec {
                program: root.join(r"System32\cmd.exe"),
                args: vec!["/Q".into()],
                label: "cmd".into(),
            }
        }
        #[cfg(not(windows))]
        {
            ShellSpec {
                program: "/bin/sh".into(),
                args: vec![],
                label: "sh".into(),
            }
        }
    }

    struct Setup {
        service: Arc<TerminalService>,
        events: Arc<Recorder>,
        exits: mpsc::Receiver<TerminalInfo>,
        dir: tempfile::TempDir,
    }

    fn setup() -> Setup {
        let (tx, exits) = mpsc::channel();
        let events = Arc::new(Recorder {
            tx: Mutex::new(Some(tx)),
            ..Default::default()
        });
        let service = TerminalService::with_shell(events.clone(), Some(test_shell()));
        let dir = tempfile::tempdir().unwrap();
        Setup {
            service,
            events,
            exits,
            dir,
        }
    }

    fn root(s: &Setup) -> PathBuf {
        dunce::canonicalize(s.dir.path()).unwrap()
    }

    fn text_of(events: &Recorder, id: &str) -> String {
        events
            .output
            .lock()
            .unwrap()
            .iter()
            .filter(|o| o.id == id)
            .map(|o| o.data.as_str())
            .collect()
    }

    /// Waits until the session's output contains `needle`.
    fn wait_for(events: &Recorder, id: &str, needle: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let text = text_of(events, id);
            if text.contains(needle) {
                return text;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {needle:?}; got {text:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A command whose output only contains `{tag}-…` once the shell has evaluated it, so a
    /// match can't come from the echoed command line.
    fn marker(tag: &str) -> (String, String) {
        if cfg!(windows) {
            (format!("echo {tag}-%OS%\r"), format!("{tag}-Windows_NT"))
        } else {
            (format!("echo {tag}-$((40+2))\r"), format!("{tag}-42"))
        }
    }

    /// Starts a session the way xterm.js would: ConPTY asks for the cursor position (DSR)
    /// before it shows anything, and a terminal answers it.
    fn start(s: &Setup, workspace: &str, cols: u16, rows: u16) -> TerminalInfo {
        let t = s.service.create(workspace, &root(s), cols, rows).unwrap();
        if cfg!(windows) {
            wait_for(&s.events, &t.id, "\x1b[6n");
            s.service.write(&t.id, "\x1b[1;1R").unwrap();
        }
        t
    }

    fn wait_exit(s: &Setup, id: &str) -> TerminalInfo {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let info = s.exits.recv_timeout(remaining).expect("exit event");
            if info.id == id && info.status != TerminalStatus::Running {
                return info;
            }
        }
    }

    #[test]
    fn runs_commands_interactively_and_streams_output() {
        let s = setup();
        let t = start(&s, "w1", 100, 30);
        assert_eq!(t.status, TerminalStatus::Running);
        assert_eq!((t.cols, t.rows), (100, 30));
        let (cmd, expect) = marker("relay-one");
        s.service.write(&t.id, &cmd).unwrap();
        wait_for(&s.events, &t.id, &expect);
        // The same shell keeps running: a second command in the same session.
        let (cmd, expect) = marker("relay-two");
        s.service.write(&t.id, &cmd).unwrap();
        wait_for(&s.events, &t.id, &expect);
        let seqs: Vec<u64> = s
            .events
            .output
            .lock()
            .unwrap()
            .iter()
            .filter(|o| o.id == t.id)
            .map(|o| o.seq)
            .collect();
        assert!(
            seqs.iter().enumerate().all(|(i, &n)| n == i as u64),
            "{seqs:?}"
        );
        s.service.close(&t.id).unwrap();
    }

    #[test]
    fn starts_in_the_workspace_root() {
        let s = setup();
        let root = root(&s);
        let t = start(&s, "w1", 200, 30);
        assert_eq!(Path::new(&t.cwd), root);
        #[cfg(windows)]
        s.service.write(&t.id, "cd\r").unwrap();
        #[cfg(not(windows))]
        s.service.write(&t.id, "pwd\r").unwrap();
        let name = root.file_name().unwrap().to_string_lossy().into_owned();
        wait_for(&s.events, &t.id, &name);
        s.service.close(&t.id).unwrap();
    }

    #[test]
    fn files_written_by_the_shell_land_in_the_workspace() {
        let s = setup();
        let t = start(&s, "w1", 120, 30);
        s.service
            .write(&t.id, "echo from-terminal> made-here.txt\r")
            .unwrap();
        let path = s.dir.path().join("made-here.txt");
        let deadline = Instant::now() + Duration::from_secs(20);
        while !path.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("from-terminal"), "{text:?}");
        s.service.close(&t.id).unwrap();
    }

    #[test]
    fn ctrl_c_interrupts_a_running_program() {
        let s = setup();
        let t = start(&s, "w1", 120, 30);
        #[cfg(windows)]
        s.service.write(&t.id, "ping -n 60 127.0.0.1\r").unwrap();
        #[cfg(not(windows))]
        s.service.write(&t.id, "sleep 60\r").unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let started = Instant::now();
        s.service.write(&t.id, "\x03").unwrap();
        // The shell is usable again well before the program would have finished.
        let (cmd, expect) = marker("after-interrupt");
        s.service.write(&t.id, &cmd).unwrap();
        wait_for(&s.events, &t.id, &expect);
        assert!(started.elapsed() < Duration::from_secs(20));
        assert_eq!(
            s.service.snapshot(&t.id).unwrap().info.status,
            TerminalStatus::Running,
            "Ctrl+C stops the program, not the shell"
        );
        s.service.close(&t.id).unwrap();
    }

    #[test]
    fn exit_is_reported_with_its_code_and_input_is_refused_after() {
        let s = setup();
        let t = start(&s, "w1", 80, 24);
        s.service.write(&t.id, "exit 3\r").unwrap();
        let ended = wait_exit(&s, &t.id);
        assert_eq!(ended.status, TerminalStatus::Exited { code: Some(3) });
        assert!(matches!(
            s.service.write(&t.id, "echo x\r").unwrap_err(),
            AppError::Conflict(_)
        ));
        assert!(s.service.resize(&t.id, 90, 30).is_err());
        // Still listed (so its last output can be read) until closed.
        assert_eq!(s.service.list("w1").unwrap().len(), 1);
        s.service.close(&t.id).unwrap();
        assert!(s.service.list("w1").unwrap().is_empty());
        assert!(matches!(
            s.service.close(&t.id).unwrap_err(),
            AppError::NotFound(_)
        ));
    }

    #[test]
    fn sessions_are_separate_and_closing_one_leaves_the_other() {
        let s = setup();
        let a = start(&s, "w1", 80, 24);
        let b = start(&s, "w1", 80, 24);
        if cfg!(windows) {
            s.service.write(&a.id, "set RELAY_X=alpha\r").unwrap();
        } else {
            s.service
                .write(&a.id, "RELAY_X=alpha; export RELAY_X\r")
                .unwrap();
        }
        let show = if cfg!(windows) {
            "echo [%RELAY_X%]\r"
        } else {
            "echo [$RELAY_X]\r"
        };
        s.service.write(&a.id, show).unwrap();
        wait_for(&s.events, &a.id, "[alpha]");
        s.service.write(&b.id, show).unwrap();
        let (cmd, expect) = marker("b-done");
        s.service.write(&b.id, &cmd).unwrap();
        wait_for(&s.events, &b.id, &expect);
        assert!(
            !text_of(&s.events, &b.id).contains("[alpha]"),
            "state isn't shared"
        );
        assert!(
            !text_of(&s.events, &a.id).contains("b-done"),
            "output isn't mixed"
        );
        s.service.close(&a.id).unwrap();
        let (cmd, expect) = marker("still-here");
        s.service.write(&b.id, &cmd).unwrap();
        wait_for(&s.events, &b.id, &expect);
        s.service.close(&b.id).unwrap();
    }

    #[test]
    fn closing_a_workspace_ends_only_its_terminals() {
        let s = setup();
        let one = start(&s, "w1", 80, 24);
        let other = start(&s, "w2", 80, 24);
        assert_eq!(s.service.list("w1").unwrap().len(), 1);
        assert_eq!(s.service.list("w2").unwrap().len(), 1);
        s.service.close_workspace("w1");
        assert!(s.service.list("w1").unwrap().is_empty());
        assert!(s.service.write(&one.id, "echo x\r").is_err());
        let (cmd, expect) = marker("w2-alive");
        s.service.write(&other.id, &cmd).unwrap();
        wait_for(&s.events, &other.id, &expect);
        s.service.shutdown();
        assert!(s.service.list("w2").unwrap().is_empty());
    }

    #[test]
    fn snapshot_reattaches_without_gaps() {
        let s = setup();
        let t = start(&s, "w1", 80, 24);
        let (cmd, expect) = marker("snap");
        s.service.write(&t.id, &cmd).unwrap();
        wait_for(&s.events, &t.id, &expect);
        let snap = s.service.snapshot(&t.id).unwrap();
        assert!(snap.scrollback.contains(&expect));
        let emitted: Vec<TerminalOutput> = s
            .events
            .output
            .lock()
            .unwrap()
            .iter()
            .filter(|o| o.id == t.id)
            .cloned()
            .collect();
        // Everything emitted so far is in the snapshot, and the count continues from it.
        assert_eq!(snap.next_seq as usize, emitted.len());
        let joined: String = emitted.iter().map(|o| o.data.as_str()).collect();
        assert_eq!(snap.scrollback, joined);
        s.service.close(&t.id).unwrap();
    }

    #[test]
    fn resize_and_limits() {
        let s = setup();
        let t = start(&s, "w1", 0, 0);
        assert_eq!((t.cols, t.rows), (2, 1), "sizes are clamped");
        s.service.resize(&t.id, 132, 40).unwrap();
        assert_eq!(s.service.snapshot(&t.id).unwrap().info.cols, 132);
        let big = "x".repeat(MAX_INPUT_BYTES + 1);
        assert!(s.service.write(&t.id, &big).is_err());
        assert!(s.service.write("nope", "x").is_err());
        s.service.close(&t.id).unwrap();
    }

    #[test]
    fn no_shell_is_a_clear_error() {
        let service = TerminalService::with_shell(Arc::new(Recorder::default()), None);
        let err = service.create("w1", Path::new("."), 80, 24).unwrap_err();
        assert!(err.to_string().contains("no shell"));
    }

    #[test]
    fn utf8_is_never_split() {
        let mut carry = Vec::new();
        let bytes = "héllo ✓".as_bytes();
        let (a, b) = bytes.split_at(2); // inside "é"
        let first = take_utf8(&mut carry, a);
        let second = take_utf8(&mut carry, b);
        assert_eq!(first, "h");
        assert_eq!(format!("{first}{second}"), "héllo ✓");
        assert!(carry.is_empty());
    }
}
