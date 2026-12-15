//! Spawns an approved command directly (no shell), streams its output, and enforces the
//! timeout and cancellation by killing the whole process tree.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::classify::program_stem;
use super::redact::redact_text;
use super::types::Stream;

/// How a finished process ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Exited(Option<i32>),
    Cancelled,
    TimedOut,
    /// It never started.
    SpawnFailed(String),
}

pub struct RunSpec<'a> {
    pub program: &'a str,
    pub args: &'a [String],
    pub cwd: &'a Path,
    pub root: &'a Path,
    pub timeout: Duration,
}

/// Lines longer than this are emitted in pieces, so a progress bar can't grow without bound.
const MAX_PENDING_BYTES: usize = 8 * 1024;
/// After the process ends, how long to wait for its pipes to close (orphaned grandchildren
/// can keep them open).
const PIPE_DRAIN_GRACE: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(25);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Finds the executable without consulting the current directory first (a planted `git.exe`
/// in the workspace must not shadow the real one). Paths with a separator resolve against `cwd`
/// and must stay inside `root`.
pub fn resolve_program(program: &str, cwd: &Path, root: &Path) -> Result<PathBuf, String> {
    let candidates_for = |base: PathBuf| -> Vec<PathBuf> {
        let mut out = vec![base.clone()];
        if cfg!(windows) && base.extension().is_none() {
            let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
            for ext in pathext.split(';').filter(|e| !e.is_empty()) {
                let mut name = base.clone().into_os_string();
                name.push(ext.to_ascii_lowercase());
                out.push(PathBuf::from(name));
            }
        }
        out
    };

    let resolved = if program.contains('/') || program.contains('\\') {
        candidates_for(cwd.join(program))
            .into_iter()
            .find(|p| p.is_file())
            .ok_or_else(|| format!("`{program}` wasn't found"))?
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .flat_map(|dir| candidates_for(dir.join(program)))
            .find(|p| p.is_file())
            .ok_or_else(|| format!("`{program}` wasn't found on PATH. Is it installed?"))?
    };

    let real = dunce::canonicalize(&resolved).map_err(|e| e.to_string())?;
    if (program.contains('/') || program.contains('\\')) && !real.starts_with(root) {
        return Err(format!("`{program}` resolves outside the workspace"));
    }
    // A shim on PATH named like a normal tool could still be a shell.
    let stem = program_stem(&real.to_string_lossy());
    if ["cmd", "powershell", "pwsh", "bash", "sh", "zsh", "wsl"].contains(&stem.as_str()) {
        return Err(format!(
            "`{program}` resolves to a shell ({}), which Relay doesn't run",
            real.display()
        ));
    }
    Ok(real)
}

/// Splits a byte stream into redacted text pieces at line boundaries.
struct LineSplitter {
    pending: Vec<u8>,
}

impl LineSplitter {
    fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }
    fn push(&mut self, bytes: &[u8]) -> Option<String> {
        self.pending.extend_from_slice(bytes);
        let cut = match self.pending.iter().rposition(|b| *b == b'\n') {
            Some(i) => i + 1,
            None if self.pending.len() >= MAX_PENDING_BYTES => self.pending.len(),
            None => return None,
        };
        let piece: Vec<u8> = self.pending.drain(..cut).collect();
        Some(clean(&piece))
    }
    fn finish(&mut self) -> Option<String> {
        (!self.pending.is_empty()).then(|| clean(&std::mem::take(&mut self.pending)))
    }
}

/// Lossy UTF-8, ANSI escape sequences removed, `\r\n` normalised, secrets redacted.
fn clean(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    // CSI: parameters then one final byte in @..~
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    // OSC: until BEL or ESC \
                    chars.next();
                    while let Some(n) = chars.next() {
                        if n == '\u{7}' || (n == '\u{1b}' && chars.peek() == Some(&'\\')) {
                            if n == '\u{1b}' {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                _ => {
                    chars.next();
                }
            }
            continue;
        }
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                continue;
            }
            out.push('\n');
            continue;
        }
        out.push(c);
    }
    redact_text(&out)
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
    #[cfg(unix)]
    {
        // The child leads its own process group (see `run`), so this reaches grandchildren too.
        let _ = Command::new("kill")
            .args(["-KILL", &format!("-{}", child.id())])
            .status();
    }
    let _ = child.kill();
}

fn spawn_reader<R: Read + Send + 'static>(
    mut pipe: R,
    stream: Stream,
    on_output: Arc<dyn Fn(Stream, String) + Send + Sync>,
    done: mpsc::Sender<()>,
) {
    std::thread::spawn(move || {
        let mut splitter = LineSplitter::new();
        let mut buf = [0u8; 4096];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Some(text) = splitter.push(&buf[..n]) {
                        on_output(stream, text);
                    }
                }
            }
        }
        if let Some(text) = splitter.finish() {
            on_output(stream, text);
        }
        let _ = done.send(());
    });
}

/// Runs to completion. Blocks the calling thread; call it from a worker thread.
pub fn run(
    spec: &RunSpec<'_>,
    cancel: &AtomicBool,
    on_start: impl FnOnce(),
    on_output: Arc<dyn Fn(Stream, String) + Send + Sync>,
) -> Outcome {
    let program = match resolve_program(spec.program, spec.cwd, spec.root) {
        Ok(p) => p,
        Err(e) => return Outcome::SpawnFailed(e),
    };
    let mut cmd = Command::new(&program);
    cmd.args(spec.args.iter().map(OsString::from))
        .current_dir(spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let msg = if e.kind() == std::io::ErrorKind::InvalidInput {
                format!(
                    "Couldn't pass these arguments safely to {}: {e}",
                    program.display()
                )
            } else {
                format!("Couldn't start {}: {e}", program.display())
            };
            return Outcome::SpawnFailed(msg);
        }
    };
    on_start();

    let (done_tx, done_rx) = mpsc::channel();
    let mut readers = 0;
    if let Some(out) = child.stdout.take() {
        spawn_reader(out, Stream::Stdout, Arc::clone(&on_output), done_tx.clone());
        readers += 1;
    }
    if let Some(err) = child.stderr.take() {
        spawn_reader(err, Stream::Stderr, Arc::clone(&on_output), done_tx.clone());
        readers += 1;
    }
    drop(done_tx);

    let started = Instant::now();
    let outcome = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Outcome::Exited(status.code()),
            Ok(None) => {}
            Err(e) => {
                kill_tree(&mut child);
                break Outcome::SpawnFailed(format!("lost track of the process: {e}"));
            }
        }
        if cancel.load(Ordering::SeqCst) {
            kill_tree(&mut child);
            let _ = child.wait();
            break Outcome::Cancelled;
        }
        if started.elapsed() >= spec.timeout {
            kill_tree(&mut child);
            let _ = child.wait();
            break Outcome::TimedOut;
        }
        std::thread::sleep(POLL);
    };

    // Let readers flush what's left, but don't hang on pipes held open by orphans.
    let deadline = Instant::now() + PIPE_DRAIN_GRACE;
    for _ in 0..readers {
        let left = deadline.saturating_duration_since(Instant::now());
        if done_rx.recv_timeout(left).is_err() {
            break;
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitter_emits_whole_lines() {
        let mut s = LineSplitter::new();
        assert_eq!(s.push(b"hel"), None);
        assert_eq!(s.push(b"lo\nwor").as_deref(), Some("hello\n"));
        assert_eq!(s.finish().as_deref(), Some("wor"));
        assert_eq!(s.finish(), None);
    }

    #[test]
    fn splitter_caps_long_lines() {
        let mut s = LineSplitter::new();
        let big = vec![b'x'; MAX_PENDING_BYTES + 10];
        assert_eq!(s.push(&big).map(|t| t.len()), Some(MAX_PENDING_BYTES + 10));
    }

    #[test]
    fn clean_strips_ansi_and_redacts() {
        assert_eq!(clean(b"\x1b[32mok\x1b[0m\r\n"), "ok\n");
        assert_eq!(clean(b"\x1b]0;title\x07done"), "done");
        assert_eq!(clean(b"API_TOKEN=abc\n"), "API_TOKEN=[REDACTED]\n");
        assert_eq!(clean(b"50%\r100%\n"), "50%\n100%\n");
        assert_eq!(clean(&[0xff, b'a']), "\u{fffd}a");
    }

    #[test]
    fn resolves_from_path_not_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        // A planted "cargo" in the workspace must not win over PATH.
        std::fs::write(
            root.join(if cfg!(windows) { "cargo.exe" } else { "cargo" }),
            b"fake",
        )
        .unwrap();
        let resolved =
            resolve_program("cargo", &root, &root).expect("cargo is on PATH while testing");
        assert!(!resolved.starts_with(&root), "{}", resolved.display());
    }

    #[test]
    fn missing_program_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let err = resolve_program("relay-definitely-not-a-program", &root, &root).unwrap_err();
        assert!(err.contains("wasn't found"), "{err}");
    }

    #[test]
    fn workspace_relative_program_must_stay_inside() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join("bin")).unwrap();
        let name = if cfg!(windows) { "tool.exe" } else { "tool" };
        std::fs::write(root.join("bin").join(name), b"x").unwrap();
        assert!(resolve_program("./bin/tool", &root, &root).is_ok());
        let inner = root.join("bin");
        assert!(resolve_program("../bin/tool", &inner, &root).is_ok());
    }
}
