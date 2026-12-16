//! The approval state machine. Every command, whether typed by the user or requested by an
//! agent, goes through `request` → (`approve` | `reject`) → run → finished.
//!
//! Commands the user types run immediately, like in a terminal, and are not recorded. Agent
//! commands follow the approval policy and are recorded in the audit log.
//!
//! Invariants (tested below):
//! - An agent command runs only if the policy allows it (read-only, auto mode) or it was
//!   approved while pending. Only agent commands can be pending.
//! - Blocked commands never run, whoever asks, and can never be approved.
//! - Approval only references a request id; the argv executed is the one Rust parsed and
//!   classified, never something re-supplied by the caller.
//! - Destructive commands additionally need `confirm` (a native OS dialog in the app).
//! - Every agent request, decision and result is written to the audit log, redacted.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::Utc;
use rusqlite::Connection;

use super::audit;
use super::classify::{classify, Risk};
use super::parse::{parse, ParsedCommand};
use super::policy::{self, Gate};
use super::redact::{redact_args, redact_text};
use super::runner::{self, Outcome, RunSpec};
use super::types::{
    CommandDetail, CommandRun, Decision, Origin, OutputChunk, OutputEvent, RunStatus, Stream,
};
use crate::workspace::scope::Scope;
use crate::AppError;

/// Stored output is capped; the oldest output is dropped first.
const MAX_STORED_OUTPUT: usize = 512 * 1024;

/// Receives lifecycle and output notifications (Tauri events in the app, a recorder in tests).
pub trait ExecEvents: Send + Sync {
    fn updated(&self, run: &CommandRun);
    fn output(&self, event: &OutputEvent);
}

pub struct RequestInput<'a> {
    pub workspace_id: &'a str,
    pub workspace_name: &'a str,
    pub scope: &'a Scope,
    pub command_line: &'a str,
    /// Workspace-relative working directory ("" = root).
    pub cwd: &'a str,
    pub timeout_secs: Option<u64>,
    pub origin: Origin,
    /// The agent session asking (agent requests only).
    pub session_id: Option<&'a str>,
}

struct Pending {
    run: CommandRun,
    parsed: ParsedCommand,
    cwd_abs: PathBuf,
    root: PathBuf,
}

#[derive(Default)]
struct OutputBuffer {
    chunks: Vec<OutputChunk>,
    bytes: usize,
    truncated: bool,
}

impl OutputBuffer {
    fn push(&mut self, stream: Stream, text: &str) {
        self.bytes += text.len();
        match self.chunks.last_mut() {
            Some(last) if last.stream == stream && last.text.len() < 16 * 1024 => {
                last.text.push_str(text)
            }
            _ => self.chunks.push(OutputChunk {
                stream,
                text: text.to_string(),
            }),
        }
        while self.bytes > MAX_STORED_OUTPUT && self.chunks.len() > 1 {
            let removed = self.chunks.remove(0);
            self.bytes -= removed.text.len();
            self.truncated = true;
        }
    }
}

struct Active {
    run: CommandRun,
    cancel: Arc<AtomicBool>,
    output: Arc<Mutex<OutputBuffer>>,
}

#[derive(Default)]
struct Inner {
    pending: HashMap<String, Pending>,
    active: HashMap<String, Active>,
}

pub struct CommandService {
    db: Arc<Mutex<Connection>>,
    events: Arc<dyn ExecEvents>,
    inner: Mutex<Inner>,
    /// Bumped and notified whenever a run reaches a final state (see `wait_finished`).
    finished: (Mutex<u64>, Condvar),
}

/// Commands the user types run immediately (they are the user's own action). Agent commands
/// follow the approval policy. Blocked commands never run, whoever asks.
/// The user's rules apply to agent commands only.
fn gate_for(
    origin: Origin,
    risk: Risk,
    policy: &policy::ExecPolicy,
    rule: Option<policy::RuleAction>,
) -> Gate {
    match (origin, risk) {
        (_, Risk::Blocked) => Gate::Deny,
        (Origin::User, _) => Gate::RunNow,
        (Origin::Agent, risk) => policy::gate(risk, policy, rule),
    }
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn lock<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, AppError> {
    m.lock()
        .map_err(|_| AppError::Internal("command service lock poisoned".into()))
}

impl CommandService {
    pub fn new(db: Arc<Mutex<Connection>>, events: Arc<dyn ExecEvents>) -> Arc<Self> {
        Arc::new(Self {
            db,
            events,
            inner: Mutex::new(Inner::default()),
            finished: (Mutex::new(0), Condvar::new()),
        })
    }

    /// Records the request and applies the policy. Returns the run in its first state:
    /// awaiting approval, blocked, or (auto-approved read-only) running.
    pub fn request(self: &Arc<Self>, input: RequestInput<'_>) -> Result<CommandRun, AppError> {
        let parsed = parse(input.command_line)?;
        let cwd_abs = input.scope.resolve(input.cwd)?;
        if !cwd_abs.is_dir() {
            return Err(AppError::InvalidPath(format!(
                "working directory is not a folder: {}",
                input.cwd
            )));
        }
        let root = input.scope.root().to_path_buf();
        let policy = policy::load(&*lock(&self.db)?)?;
        let mut classification = classify(&parsed, &cwd_abs, &root);
        let rule = match input.origin {
            Origin::Agent => policy::matching_rule(&policy, &parsed).cloned(),
            Origin::User => None,
        };
        if let Some(rule) = &rule {
            classification.reasons.push(match rule.action {
                policy::RuleAction::Block => {
                    format!("Your rule \"{}\" blocks this for agents.", rule.pattern)
                }
                policy::RuleAction::Ask => {
                    format!("Your rule \"{}\" always asks first.", rule.pattern)
                }
            });
        }
        let timeout_secs =
            policy::clamp_timeout(input.timeout_secs.unwrap_or(policy.default_timeout_secs));

        let safe_args = redact_args(&parsed.args);
        let display = ParsedCommand {
            program: redact_text(&parsed.program),
            args: safe_args.clone(),
        }
        .display();
        let mut run = CommandRun {
            id: uuid::Uuid::new_v4().to_string(),
            workspace_id: input.workspace_id.to_string(),
            workspace_name: input.workspace_name.to_string(),
            origin: input.origin,
            session_id: input.session_id.map(str::to_string),
            command: display,
            program: redact_text(&parsed.program),
            args: safe_args,
            cwd: input.scope.to_relative(&cwd_abs).unwrap_or_default(),
            risk: classification.risk,
            summary: classification.summary,
            reasons: classification.reasons,
            decision: Decision::Pending,
            status: RunStatus::AwaitingApproval,
            exit_code: None,
            error: None,
            timeout_secs,
            requested_at: now(),
            decided_at: None,
            started_at: None,
            finished_at: None,
            output_truncated: false,
        };

        match gate_for(run.origin, run.risk, &policy, rule.map(|r| r.action)) {
            Gate::Deny => {
                let t = now();
                run.decision = Decision::Denied;
                run.status = RunStatus::Blocked;
                run.decided_at = Some(t.clone());
                run.finished_at = Some(t);
                self.audit_insert(&run)?;
                self.events.updated(&run);
                self.notify_finished();
                Ok(run)
            }
            Gate::Ask => {
                self.audit_insert(&run)?;
                lock(&self.inner)?.pending.insert(
                    run.id.clone(),
                    Pending {
                        run: run.clone(),
                        parsed,
                        cwd_abs,
                        root,
                    },
                );
                self.events.updated(&run);
                Ok(run)
            }
            Gate::RunNow => {
                run.decision = Decision::AutoApproved;
                run.decided_at = Some(now());
                self.audit_insert(&run)?;
                self.start(Pending {
                    run,
                    parsed,
                    cwd_abs,
                    root,
                })
            }
        }
    }

    /// Approves a pending request and starts it. For destructive commands `confirm` must also
    /// return true (the app shows a native dialog the WebView cannot answer).
    pub fn approve(
        self: &Arc<Self>,
        id: &str,
        confirm: impl FnOnce(&CommandRun) -> bool,
    ) -> Result<CommandRun, AppError> {
        let mut pending = self.take_pending(id)?;
        if pending.run.risk == Risk::Blocked {
            // Unreachable by construction; refuse loudly if it ever happens.
            return Err(AppError::Internal(
                "blocked commands cannot be approved".into(),
            ));
        }
        if pending.run.risk == Risk::Destructive && !confirm(&pending.run) {
            pending.run.error = Some("Not confirmed in the system dialog.".into());
            return self.finish_rejected(pending.run);
        }
        pending.run.decision = Decision::Approved;
        pending.run.decided_at = Some(now());
        self.start(pending)
    }

    pub fn reject(&self, id: &str) -> Result<CommandRun, AppError> {
        let pending = self.take_pending(id)?;
        self.finish_rejected(pending.run)
    }

    /// Rejects a pending request or stops a running one.
    pub fn cancel(&self, id: &str) -> Result<CommandRun, AppError> {
        {
            let inner = lock(&self.inner)?;
            if let Some(active) = inner.active.get(id) {
                active.cancel.store(true, Ordering::SeqCst);
                return Ok(active.run.clone());
            }
        }
        self.reject(id)
    }

    /// Called when a workspace is closed or forgotten: nothing keeps running in it.
    pub fn close_workspace(&self, workspace_id: &str) -> Result<(), AppError> {
        let pending_ids: Vec<String> = {
            let inner = lock(&self.inner)?;
            for active in inner
                .active
                .values()
                .filter(|a| a.run.workspace_id == workspace_id)
            {
                active.cancel.store(true, Ordering::SeqCst);
            }
            inner
                .pending
                .values()
                .filter(|p| p.run.workspace_id == workspace_id)
                .map(|p| p.run.id.clone())
                .collect()
        };
        for id in pending_ids {
            let _ = self.reject(&id);
        }
        Ok(())
    }

    /// Rejects an agent session's pending requests and stops its running commands (the user
    /// stopped the agent, or the session was deleted).
    pub fn cancel_session(&self, session_id: &str) -> Result<(), AppError> {
        let pending_ids: Vec<String> = {
            let inner = lock(&self.inner)?;
            for active in inner
                .active
                .values()
                .filter(|a| a.run.session_id.as_deref() == Some(session_id))
            {
                active.cancel.store(true, Ordering::SeqCst);
            }
            inner
                .pending
                .values()
                .filter(|p| p.run.session_id.as_deref() == Some(session_id))
                .map(|p| p.run.id.clone())
                .collect()
        };
        for id in pending_ids {
            let _ = self.reject(&id);
        }
        Ok(())
    }

    /// Blocks until the run is decided and finished (rejected, blocked, or done running), or
    /// until `timeout`. Returns the final detail, or the current one on timeout.
    pub fn wait_finished(&self, id: &str, timeout: Duration) -> Result<CommandDetail, AppError> {
        let deadline = Instant::now() + timeout;
        let (lock_gen, cv) = &self.finished;
        loop {
            let generation = *lock(lock_gen)?;
            let detail = self.detail(id)?;
            if detail.run.status.is_finished() {
                return Ok(detail);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(detail);
            }
            let guard = lock(lock_gen)?;
            if *guard == generation {
                // Bounded wait: also covers a notification that raced the check above.
                let wait = (deadline - now).min(Duration::from_millis(500));
                let _ = cv.wait_timeout(guard, wait);
            }
        }
    }

    fn notify_finished(&self) {
        let (gen, cv) = &self.finished;
        if let Ok(mut g) = gen.lock() {
            *g += 1;
        }
        cv.notify_all();
    }

    /// Requests awaiting approval and commands still running, oldest first.
    pub fn live(&self) -> Result<Vec<CommandRun>, AppError> {
        let inner = lock(&self.inner)?;
        let mut runs: Vec<CommandRun> = inner
            .pending
            .values()
            .map(|p| p.run.clone())
            .chain(inner.active.values().map(|a| a.run.clone()))
            .collect();
        runs.sort_by(|a, b| a.requested_at.cmp(&b.requested_at));
        Ok(runs)
    }

    pub fn detail(&self, id: &str) -> Result<CommandDetail, AppError> {
        {
            let inner = lock(&self.inner)?;
            if let Some(active) = inner.active.get(id) {
                let output = lock(&active.output)?.chunks.clone();
                return Ok(CommandDetail {
                    run: active.run.clone(),
                    output,
                });
            }
            if let Some(p) = inner.pending.get(id) {
                return Ok(CommandDetail {
                    run: p.run.clone(),
                    output: Vec::new(),
                });
            }
        }
        let (run, output) = audit::get(&*lock(&self.db)?, id)?;
        Ok(CommandDetail { run, output })
    }

    /// Only agent commands are recorded: what you type yourself is like a terminal, with no history.
    fn audit_insert(&self, run: &CommandRun) -> Result<(), AppError> {
        if run.origin == Origin::Agent {
            audit::insert(&*lock(&self.db)?, run)?;
        }
        Ok(())
    }

    fn audit_update(&self, run: &CommandRun) -> Result<(), AppError> {
        if run.origin == Origin::Agent {
            audit::update(&*lock(&self.db)?, run)?;
        }
        Ok(())
    }

    fn take_pending(&self, id: &str) -> Result<Pending, AppError> {
        let mut inner = lock(&self.inner)?;
        if let Some(p) = inner.pending.remove(id) {
            return Ok(p);
        }
        if inner.active.contains_key(id) {
            return Err(AppError::Conflict(
                "this command has already been approved".into(),
            ));
        }
        drop(inner);
        match audit::get(&*lock(&self.db)?, id) {
            Ok((run, _)) => Err(AppError::Conflict(format!(
                "this command is no longer awaiting approval ({})",
                run.status.as_str()
            ))),
            Err(_) => Err(AppError::NotFound(format!("command {id}"))),
        }
    }

    fn finish_rejected(&self, mut run: CommandRun) -> Result<CommandRun, AppError> {
        let t = now();
        run.decision = Decision::Rejected;
        run.status = RunStatus::Rejected;
        run.decided_at = Some(t.clone());
        run.finished_at = Some(t);
        self.audit_update(&run)?;
        self.events.updated(&run);
        self.notify_finished();
        Ok(run)
    }

    fn start(self: &Arc<Self>, pending: Pending) -> Result<CommandRun, AppError> {
        let Pending {
            mut run,
            parsed,
            cwd_abs,
            root,
        } = pending;
        run.status = RunStatus::Running;
        run.started_at = Some(now());
        self.audit_update(&run)?;

        let cancel = Arc::new(AtomicBool::new(false));
        let output = Arc::new(Mutex::new(OutputBuffer::default()));
        lock(&self.inner)?.active.insert(
            run.id.clone(),
            Active {
                run: run.clone(),
                cancel: Arc::clone(&cancel),
                output: Arc::clone(&output),
            },
        );
        self.events.updated(&run);

        let this = Arc::clone(self);
        let started = run.clone();
        std::thread::Builder::new()
            .name(format!("relay-cmd-{}", &run.id[..8]))
            .spawn(move || this.execute(started, parsed, cwd_abs, root, cancel, output))
            .map_err(|e| AppError::Internal(format!("couldn't start a worker thread: {e}")))?;
        Ok(run)
    }

    fn execute(
        self: Arc<Self>,
        mut run: CommandRun,
        parsed: ParsedCommand,
        cwd_abs: PathBuf,
        root: PathBuf,
        cancel: Arc<AtomicBool>,
        output: Arc<Mutex<OutputBuffer>>,
    ) {
        let id = run.id.clone();
        let sink = {
            let output = Arc::clone(&output);
            let events = Arc::clone(&self.events);
            let id = id.clone();
            Arc::new(move |stream: Stream, text: String| {
                if let Ok(mut buf) = output.lock() {
                    buf.push(stream, &text);
                }
                events.output(&OutputEvent {
                    id: id.clone(),
                    stream,
                    text,
                });
            }) as Arc<dyn Fn(Stream, String) + Send + Sync>
        };
        let spec = RunSpec {
            program: &parsed.program,
            args: &parsed.args,
            cwd: &cwd_abs,
            root: &root,
            timeout: Duration::from_secs(run.timeout_secs),
        };
        let outcome = runner::run(&spec, &cancel, || {}, Arc::clone(&sink));

        let note = match &outcome {
            Outcome::Exited(Some(0)) => {
                run.status = RunStatus::Succeeded;
                run.exit_code = Some(0);
                None
            }
            Outcome::Exited(code) => {
                run.status = RunStatus::Failed;
                run.exit_code = *code;
                Some(match code {
                    Some(c) => format!("Exited with code {c}."),
                    None => "Ended by a signal.".to_string(),
                })
            }
            Outcome::Cancelled => {
                run.status = RunStatus::Cancelled;
                Some("Cancelled. The process and its children were stopped.".to_string())
            }
            Outcome::TimedOut => {
                run.status = RunStatus::TimedOut;
                Some(format!(
                    "Timed out after {} s. The process and its children were stopped.",
                    run.timeout_secs
                ))
            }
            Outcome::SpawnFailed(msg) => {
                run.status = RunStatus::Error;
                run.error = Some(redact_text(msg));
                run.error.clone()
            }
        };
        if let Some(note) = note {
            sink(Stream::System, format!("{note}\n"));
        }
        run.finished_at = Some(now());

        let (chunks, truncated) = match output.lock() {
            Ok(buf) => (buf.chunks.clone(), buf.truncated),
            Err(_) => (Vec::new(), false),
        };
        run.output_truncated = truncated;
        if run.origin == Origin::Agent {
            if let Ok(db) = self.db.lock() {
                let _ = audit::update(&db, &run);
                let _ = audit::save_output(&db, &id, &chunks);
            }
        }
        if let Ok(mut inner) = self.inner.lock() {
            inner.active.remove(&id);
        }
        self.events.updated(&run);
        self.notify_finished();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::policy::{ExecPolicy, ReadOnlyMode};
    use std::time::Instant;

    #[derive(Default)]
    struct Recorder {
        updates: Mutex<Vec<CommandRun>>,
        output: Mutex<Vec<OutputEvent>>,
    }

    impl ExecEvents for Recorder {
        fn updated(&self, run: &CommandRun) {
            self.updates.lock().unwrap().push(run.clone());
        }
        fn output(&self, event: &OutputEvent) {
            self.output.lock().unwrap().push(event.clone());
        }
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        scope: Scope,
        svc: Arc<CommandService>,
        events: Arc<Recorder>,
        db: Arc<Mutex<Connection>>,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub").join("keep.txt"), b"keep").unwrap();
        let scope = Scope::new(dir.path()).unwrap();
        let db = Arc::new(Mutex::new(crate::db::open_in_memory().unwrap()));
        let events = Arc::new(Recorder::default());
        let svc = CommandService::new(Arc::clone(&db), events.clone());
        Fixture {
            _dir: dir,
            scope,
            svc,
            events,
            db,
        }
    }

    impl Fixture {
        /// An agent request (the approval tests are about these).
        fn request(&self, line: &str) -> Result<CommandRun, AppError> {
            self.request_with(line, "", None)
        }
        fn request_with(
            &self,
            line: &str,
            cwd: &str,
            timeout: Option<u64>,
        ) -> Result<CommandRun, AppError> {
            self.request_as(Origin::Agent, line, cwd, timeout)
        }
        /// A command typed by the user.
        fn user(&self, line: &str) -> Result<CommandRun, AppError> {
            self.request_as(Origin::User, line, "", None)
        }
        fn request_as(
            &self,
            origin: Origin,
            line: &str,
            cwd: &str,
            timeout: Option<u64>,
        ) -> Result<CommandRun, AppError> {
            self.svc.request(RequestInput {
                workspace_id: "ws1",
                workspace_name: "test",
                scope: &self.scope,
                command_line: line,
                cwd,
                timeout_secs: timeout,
                origin,
                session_id: (origin == Origin::Agent).then_some("session-1"),
            })
        }
        fn set_policy(&self, read_only: ReadOnlyMode) {
            policy::save(
                &self.db.lock().unwrap(),
                &ExecPolicy {
                    read_only,
                    default_timeout_secs: 60,
                    rules: vec![],
                },
            )
            .unwrap();
        }
        fn wait(&self, id: &str) -> CommandDetail {
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                match self.svc.detail(id) {
                    Ok(d) if d.run.status.is_finished() => return d,
                    Ok(_) => {}
                    // Finished user commands aren't stored: rebuild from the events.
                    Err(_) => {
                        let last = self
                            .events
                            .updates
                            .lock()
                            .unwrap()
                            .iter()
                            .rev()
                            .find(|r| r.id == id)
                            .cloned();
                        if let Some(run) = last.filter(|r| r.status.is_finished()) {
                            let output = self
                                .events
                                .output
                                .lock()
                                .unwrap()
                                .iter()
                                .filter(|e| e.id == id)
                                .map(|e| OutputChunk {
                                    stream: e.stream,
                                    text: e.text.clone(),
                                })
                                .collect();
                            return CommandDetail { run, output };
                        }
                    }
                }
                assert!(Instant::now() < deadline, "command {id} did not finish");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        fn stored(&self, id: &str) -> CommandRun {
            audit::get(&self.db.lock().unwrap(), id).unwrap().0
        }
        fn text(d: &CommandDetail) -> String {
            d.output.iter().map(|c| c.text.as_str()).collect()
        }
    }

    /// A harmless command that runs for a long time.
    fn long_running() -> &'static str {
        if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        }
    }

    const NEVER: fn(&CommandRun) -> bool = |_| panic!("confirm should not be asked");

    #[test]
    fn write_commands_wait_for_approval_and_never_run_on_their_own() {
        let f = fixture();
        let run = f.request("cargo build").unwrap();
        assert_eq!(run.status, RunStatus::AwaitingApproval);
        assert_eq!(run.decision, Decision::Pending);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            f.svc.detail(&run.id).unwrap().run.status,
            RunStatus::AwaitingApproval
        );
        assert_eq!(f.stored(&run.id).status, RunStatus::AwaitingApproval);
        assert_eq!(f.svc.live().unwrap().len(), 1);
    }

    #[test]
    fn rules_make_agent_commands_stricter_and_leave_the_user_alone() {
        let f = fixture();
        policy::save(
            &f.db.lock().unwrap(),
            &ExecPolicy {
                read_only: ReadOnlyMode::Auto,
                default_timeout_secs: 60,
                rules: vec![
                    policy::CommandRule {
                        pattern: "cargo --version".into(),
                        action: policy::RuleAction::Ask,
                    },
                    policy::CommandRule {
                        pattern: "cargo build".into(),
                        action: policy::RuleAction::Block,
                    },
                ],
            },
        )
        .unwrap();
        // Read-only, normally automatic here, but the rule asks first.
        let asked = f.request("cargo --version").unwrap();
        assert_eq!(asked.status, RunStatus::AwaitingApproval);
        assert!(
            asked.reasons.iter().any(|r| r.contains("always asks")),
            "{:?}",
            asked.reasons
        );
        // Blocked for agents: recorded, never runnable.
        let blocked = f.request("cargo build --release").unwrap();
        assert_eq!(blocked.status, RunStatus::Blocked);
        assert!(f.svc.approve(&blocked.id, |_| true).is_err());
        // The user's own commands don't follow agent rules.
        let typed = f.user("cargo --version").unwrap();
        assert_ne!(typed.status, RunStatus::AwaitingApproval);
    }

    #[test]
    fn read_only_follows_policy() {
        let f = fixture();
        let ask = f.request("cargo --version").unwrap();
        assert_eq!(ask.risk, Risk::Read);
        assert_eq!(ask.status, RunStatus::AwaitingApproval);

        f.set_policy(ReadOnlyMode::Auto);
        let auto = f.request("cargo --version").unwrap();
        assert_eq!(auto.decision, Decision::AutoApproved);
        let done = f.wait(&auto.id);
        assert_eq!(done.run.status, RunStatus::Succeeded, "{:?}", done);
        assert!(Fixture::text(&done).contains("cargo"), "{:?}", done.output);

        // Auto mode never extends to other classes.
        let write = f.request("cargo build").unwrap();
        assert_eq!(write.status, RunStatus::AwaitingApproval);
    }

    #[test]
    fn approved_command_captures_output_and_exit_code() {
        let f = fixture();
        let run = f.request("cargo --version").unwrap();
        f.svc.approve(&run.id, NEVER).unwrap();
        let done = f.wait(&run.id);
        assert_eq!(done.run.status, RunStatus::Succeeded);
        assert_eq!(done.run.exit_code, Some(0));
        assert_eq!(done.run.decision, Decision::Approved);
        assert!(done
            .output
            .iter()
            .any(|c| c.stream == Stream::Stdout && c.text.starts_with("cargo ")));
        // Persisted with output.
        let (stored, output) = audit::get(&f.db.lock().unwrap(), &run.id).unwrap();
        assert_eq!(stored.status, RunStatus::Succeeded);
        assert!(
            stored.started_at.is_some()
                && stored.finished_at.is_some()
                && stored.decided_at.is_some()
        );
        assert_eq!(output, done.output);
        // Streamed live too.
        assert!(f
            .events
            .output
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.id == run.id));
    }

    #[test]
    fn failed_command_records_exit_code_and_stderr() {
        let f = fixture();
        let run = f.request("cargo --relay-no-such-flag").unwrap();
        f.svc.approve(&run.id, NEVER).unwrap();
        let done = f.wait(&run.id);
        assert_eq!(done.run.status, RunStatus::Failed);
        assert!(matches!(done.run.exit_code, Some(c) if c != 0));
        assert!(done.output.iter().any(|c| c.stream == Stream::Stderr));
        assert!(done
            .output
            .iter()
            .any(|c| c.stream == Stream::System && c.text.contains("Exited with code")));
    }

    #[test]
    fn missing_program_is_an_error_not_a_crash() {
        let f = fixture();
        let run = f.request("relay-no-such-program-xyz").unwrap();
        f.svc.approve(&run.id, NEVER).unwrap();
        let done = f.wait(&run.id);
        assert_eq!(done.run.status, RunStatus::Error);
        assert!(done
            .run
            .error
            .as_deref()
            .unwrap_or("")
            .contains("wasn't found"));
    }

    #[test]
    fn rejected_command_never_runs() {
        let f = fixture();
        let run = f.request("cargo --version").unwrap();
        let rejected = f.svc.reject(&run.id).unwrap();
        assert_eq!(rejected.status, RunStatus::Rejected);
        assert_eq!(rejected.decision, Decision::Rejected);
        assert!(
            f.svc.approve(&run.id, NEVER).is_err(),
            "approve after reject must fail"
        );
        let stored = f.stored(&run.id);
        assert_eq!(stored.status, RunStatus::Rejected);
        assert!(stored.started_at.is_none());
        assert!(f.events.output.lock().unwrap().is_empty());
    }

    #[test]
    fn approval_is_single_use() {
        let f = fixture();
        let run = f.request("cargo --version").unwrap();
        f.svc.approve(&run.id, NEVER).unwrap();
        assert!(matches!(
            f.svc.approve(&run.id, NEVER),
            Err(AppError::Conflict(_))
        ));
        f.wait(&run.id);
        assert!(matches!(
            f.svc.approve(&run.id, NEVER),
            Err(AppError::Conflict(_))
        ));
        assert!(matches!(
            f.svc.approve("no-such-id", NEVER),
            Err(AppError::NotFound(_))
        ));
    }

    #[test]
    fn blocked_commands_are_recorded_and_cannot_be_approved() {
        let f = fixture();
        for line in [
            "cmd /c dir",
            "cargo build --manifest-path ../other/Cargo.toml",
            "sudo cargo build",
        ] {
            let run = f.request(line).unwrap();
            assert_eq!(run.status, RunStatus::Blocked, "{line}");
            assert_eq!(run.decision, Decision::Denied);
            assert!(!run.reasons.is_empty());
            assert!(f.svc.approve(&run.id, |_| true).is_err(), "{line}");
            assert_eq!(f.stored(&run.id).status, RunStatus::Blocked);
        }
        assert!(f.svc.live().unwrap().is_empty());
    }

    #[test]
    fn shell_syntax_is_refused_before_anything_is_recorded() {
        let f = fixture();
        assert!(matches!(
            f.request("cargo build && rm -rf ."),
            Err(AppError::InvalidCommand(_))
        ));
        assert!(audit::list(&f.db.lock().unwrap(), None, None, 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn destructive_commands_need_the_second_confirmation() {
        let f = fixture();
        let target = f.scope.root().join("sub");
        let line = if cfg!(windows) {
            "cargo clean"
        } else {
            "rm -r sub"
        };
        let run = f.request(line).unwrap();
        assert_eq!(run.risk, Risk::Destructive);

        let mut asked = false;
        let declined = f
            .svc
            .approve(&run.id, |_| {
                asked = true;
                false
            })
            .unwrap();
        assert!(asked, "destructive approval must ask for confirmation");
        assert_eq!(declined.status, RunStatus::Rejected);
        assert!(
            target.join("keep.txt").exists(),
            "declined destructive command must not run"
        );

        // Confirmed: it runs (inside the temp workspace only).
        let again = f.request(line).unwrap();
        f.svc.approve(&again.id, |_| true).unwrap();
        let done = f.wait(&again.id);
        assert_ne!(done.run.status, RunStatus::Rejected);
        assert_eq!(done.run.decision, Decision::Approved);
    }

    #[test]
    fn timeout_kills_the_process() {
        let f = fixture();
        let run = f.request_with(long_running(), "", Some(1)).unwrap();
        let started = Instant::now();
        f.svc.approve(&run.id, NEVER).unwrap();
        let done = f.wait(&run.id);
        assert_eq!(done.run.status, RunStatus::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "took {:?}",
            started.elapsed()
        );
        assert!(Fixture::text(&done).contains("Timed out after 1 s"));
        assert_eq!(f.stored(&run.id).status, RunStatus::TimedOut);
    }

    #[test]
    fn cancel_stops_a_running_command() {
        let f = fixture();
        let run = f.request(long_running()).unwrap();
        f.svc.approve(&run.id, NEVER).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let started = Instant::now();
        f.svc.cancel(&run.id).unwrap();
        let done = f.wait(&run.id);
        assert_eq!(done.run.status, RunStatus::Cancelled);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn cancel_on_pending_rejects() {
        let f = fixture();
        let run = f.request("cargo build").unwrap();
        assert_eq!(f.svc.cancel(&run.id).unwrap().status, RunStatus::Rejected);
    }

    #[test]
    fn closing_the_workspace_rejects_and_stops_its_commands() {
        let f = fixture();
        let pending = f.request("cargo build").unwrap();
        let running = f.request(long_running()).unwrap();
        f.svc.approve(&running.id, NEVER).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        f.svc.close_workspace("ws1").unwrap();
        assert_eq!(
            f.svc.detail(&pending.id).unwrap().run.status,
            RunStatus::Rejected
        );
        assert_eq!(f.wait(&running.id).run.status, RunStatus::Cancelled);
    }

    #[test]
    fn working_directory_is_confined_to_the_workspace() {
        let f = fixture();
        assert!(f.request_with("cargo --version", "sub", None).is_ok());
        assert!(matches!(
            f.request_with("cargo --version", "..", None),
            Err(AppError::InvalidPath(_))
        ));
        assert!(f
            .request_with("cargo --version", "C:/Windows", None)
            .is_err());
        assert!(f
            .request_with("cargo --version", "sub/keep.txt", None)
            .is_err());
        assert!(f.request_with("cargo --version", "missing", None).is_err());
        let run = f.request_with("cargo --version", "sub", None).unwrap();
        assert_eq!(run.cwd, "sub");
    }

    #[test]
    fn secrets_never_reach_the_audit_log() {
        let f = fixture();
        let secret = "sk-ant-api03-SECRETSECRETSECRETSECRET";
        let run = f
            .request(&format!("cargo --token {secret} --relay-no-such-flag"))
            .unwrap();
        assert!(!run.command.contains("SECRETSECRET"), "{}", run.command);
        f.svc.approve(&run.id, NEVER).unwrap();
        let done = f.wait(&run.id);
        let db = f.db.lock().unwrap();
        let row: String = db
            .query_row(
                "SELECT command || args_json || coalesce(output_json, '') || coalesce(error, '') FROM command_runs WHERE id = ?1",
                [&run.id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!row.contains("SECRETSECRET"), "secret stored: {row}");
        assert!(!Fixture::text(&done).contains("SECRETSECRET"));
    }

    #[test]
    fn output_buffer_is_capped() {
        let mut buf = OutputBuffer::default();
        let line = "x".repeat(1000) + "\n";
        for i in 0..2000 {
            buf.push(
                if i % 2 == 0 {
                    Stream::Stdout
                } else {
                    Stream::Stderr
                },
                &line,
            );
        }
        assert!(buf.bytes <= MAX_STORED_OUTPUT);
        assert!(buf.truncated);
    }

    #[test]
    fn user_commands_run_immediately_without_approval() {
        let f = fixture();
        let run = f.user("cargo --relay-no-such-flag").unwrap();
        assert_eq!(run.decision, Decision::AutoApproved);
        assert_eq!(run.status, RunStatus::Running);
        assert!(f.svc.approve(&run.id, NEVER).is_err(), "nothing to approve");
        let done = f.wait(&run.id);
        assert_eq!(done.run.status, RunStatus::Failed);
        assert!(done.output.iter().any(|c| c.stream == Stream::Stderr));
    }

    #[test]
    fn user_destructive_commands_skip_confirmation() {
        let f = fixture();
        let line = if cfg!(windows) {
            "cargo clean"
        } else {
            "rm -r sub"
        };
        let run = f.user(line).unwrap();
        assert_eq!(run.risk, Risk::Destructive);
        assert_eq!(run.status, RunStatus::Running);
        assert_ne!(f.wait(&run.id).run.status, RunStatus::Rejected);
    }

    #[test]
    fn user_commands_are_not_recorded() {
        let f = fixture();
        let ran = f.user("cargo --version").unwrap();
        f.wait(&ran.id);
        let blocked = f.user("cmd /c dir").unwrap();
        assert_eq!(
            blocked.status,
            RunStatus::Blocked,
            "blocked commands stay blocked for users too"
        );
        let db = f.db.lock().unwrap();
        assert!(audit::list(&db, None, None, 10).unwrap().is_empty());
        assert!(audit::get(&db, &ran.id).is_err());
    }

    #[test]
    fn agent_commands_are_recorded() {
        let f = fixture();
        let run = f.request("cargo build").unwrap();
        assert_eq!(f.stored(&run.id).origin, Origin::Agent);
    }

    #[test]
    fn agent_commands_carry_their_session_and_can_be_listed_by_it() {
        let f = fixture();
        let run = f.request("cargo build").unwrap();
        assert_eq!(f.stored(&run.id).session_id.as_deref(), Some("session-1"));
        let listed = audit::list_for_session(&f.db.lock().unwrap(), "session-1").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, run.id);
    }

    #[test]
    fn cancelling_a_session_rejects_its_pending_commands_and_wakes_waiters() {
        let f = fixture();
        let run = f.request("cargo build").unwrap();
        assert_eq!(run.status, RunStatus::AwaitingApproval);
        let svc = Arc::clone(&f.svc);
        let id = run.id.clone();
        let waiter =
            std::thread::spawn(move || svc.wait_finished(&id, Duration::from_secs(10)).unwrap());
        std::thread::sleep(Duration::from_millis(50));
        f.svc.cancel_session("other-session").unwrap();
        assert_eq!(f.stored(&run.id).status, RunStatus::AwaitingApproval);
        f.svc.cancel_session("session-1").unwrap();
        let detail = waiter.join().unwrap();
        assert_eq!(detail.run.status, RunStatus::Rejected);
    }

    #[test]
    fn waiting_times_out_with_the_current_state() {
        let f = fixture();
        let run = f.request("cargo build").unwrap();
        let detail = f
            .svc
            .wait_finished(&run.id, Duration::from_millis(50))
            .unwrap();
        assert_eq!(detail.run.status, RunStatus::AwaitingApproval);
    }

    #[test]
    fn interrupted_runs_are_marked_at_startup() {
        let f = fixture();
        let run = f.request("cargo build").unwrap();
        let db = f.db.lock().unwrap();
        assert_eq!(audit::mark_interrupted(&db).unwrap(), 1);
        let (stored, _) = audit::get(&db, &run.id).unwrap();
        assert_eq!(stored.status, RunStatus::Interrupted);
        assert_eq!(stored.decision, Decision::Rejected);
    }
}
