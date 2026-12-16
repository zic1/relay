//! Agent mode (M5): one OpenCode engine per open workspace, sessions on it, and every
//! request the agent makes routed through Relay (ADR-0008).
//!
//! - Commands arrive over MCP and go to `CommandService` with `Origin::Agent`: classified,
//!   gated by the exec policy, approved in the command panel, recorded in `command_runs`.
//! - Edits, sensitive reads, web access and anything unknown arrive as engine permission
//!   requests. Relay checks them (paths must be inside the workspace) and asks the user.
//!   Relay never answers "always", and every answer is recorded in `agent_actions`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use chrono::Utc;
use rusqlite::Connection;
use serde_json::{json, Value};

use super::config::{self, EngineProvider};
use super::engine::{self, Engine, LaunchSpec};
use super::mcp::{McpServer, ToolHandler, ToolOutput};
use super::permissions::{classify, Verdict};
use super::store;
use super::transcript::{self, ToolNames};
use super::types::{
    AgentAction, AgentEvent, AgentEventEnvelope, AgentSession, EngineStatus, EngineStatusEvent,
    PermissionRequest, SessionLog, TranscriptItem, TurnOutcome,
};
use crate::exec::audit;
use crate::exec::service::{CommandService, RequestInput};
use crate::exec::types::{Origin, RunStatus, Stream};
use crate::providers::service::ProviderService;
use crate::providers::store as provider_store;
use crate::providers::types::ModelRef;
use crate::workspace::scope::Scope;
use crate::AppError;

/// How long a command may wait for approval and run before the agent is told it timed out.
const COMMAND_WAIT: Duration = Duration::from_secs(60 * 60);
/// Command output returned to the model is capped (the full output stays in Relay).
const MAX_COMMAND_OUTPUT: usize = 16 * 1024;
const NEW_TITLE: &str = "New session";
/// History pages read per transcript load (200 messages each).
const MAX_HISTORY_PAGES: usize = 25;

pub trait AgentEvents: Send + Sync {
    fn status(&self, event: &EngineStatusEvent);
    fn event(&self, event: &AgentEventEnvelope);
}

struct Host {
    workspace_name: String,
    scope: Arc<Scope>,
    status: EngineStatus,
    engine: Option<Arc<Engine>>,
    /// Fingerprint of the config the engine runs with; a different one means a restart.
    signature: Option<[u8; 32]>,
    /// Sessions working on a request.
    busy: HashSet<String>,
    tool_names: ToolNames,
}

struct PendingPermission {
    workspace_id: String,
    request: PermissionRequest,
}

pub struct AgentService {
    me: Weak<Self>,
    db: Arc<Mutex<Connection>>,
    providers: Arc<ProviderService>,
    commands: Arc<CommandService>,
    events: Arc<dyn AgentEvents>,
    /// `<app data>/agent`: one private engine home per workspace.
    home: PathBuf,
    hosts: Mutex<HashMap<String, Host>>,
    pending: Mutex<HashMap<String, PendingPermission>>,
    /// Held while an engine starts, so two requests don't launch two engines.
    launching: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, AppError> {
    m.lock()
        .map_err(|_| AppError::Internal("agent lock poisoned".into()))
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn title_from(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let mut title: String = line.chars().take(60).collect();
    if line.chars().count() > 60 {
        title.push('…');
    }
    if title.is_empty() {
        NEW_TITLE.into()
    } else {
        title
    }
}

impl AgentService {
    pub fn new(
        db: Arc<Mutex<Connection>>,
        providers: Arc<ProviderService>,
        commands: Arc<CommandService>,
        events: Arc<dyn AgentEvents>,
        home: PathBuf,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            db,
            providers,
            commands,
            events,
            home,
            hosts: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            launching: Mutex::new(()),
        })
    }

    fn db(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        self.db
            .lock()
            .map_err(|_| AppError::Internal("database lock poisoned".into()))
    }

    fn set_status(&self, workspace_id: &str, status: EngineStatus) {
        if let Ok(mut hosts) = self.hosts.lock() {
            if let Some(h) = hosts.get_mut(workspace_id) {
                h.status = status.clone();
            }
        }
        self.events.status(&EngineStatusEvent {
            workspace_id: workspace_id.to_string(),
            status,
        });
    }

    fn emit(&self, workspace_id: &str, session_id: &str, event: AgentEvent) {
        self.events.event(&AgentEventEnvelope {
            workspace_id: workspace_id.to_string(),
            session_id: session_id.to_string(),
            event,
        });
    }

    fn log(&self, workspace_id: &str, session_id: &str, kind: &str, detail: String) {
        let action = AgentAction {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: session_id.to_string(),
            kind: kind.to_string(),
            detail: crate::exec::redact::redact_text(&detail),
            at: now(),
        };
        if let Ok(conn) = self.db() {
            let _ = store::insert_action(&conn, &action, workspace_id);
        }
    }

    // ---- Engine lifecycle -------------------------------------------------------------

    /// Registers an open workspace. The engine starts on first use.
    pub fn open_workspace(
        &self,
        workspace_id: &str,
        workspace_name: &str,
        scope: Arc<Scope>,
    ) -> Result<(), AppError> {
        let mut hosts = lock(&self.hosts)?;
        hosts
            .entry(workspace_id.to_string())
            .or_insert_with(|| Host {
                workspace_name: workspace_name.to_string(),
                scope,
                status: if engine::locate_binary().is_some() {
                    EngineStatus::Stopped
                } else {
                    EngineStatus::Missing {
                        message: missing_message(),
                    }
                },
                engine: None,
                signature: None,
                busy: HashSet::new(),
                tool_names: ToolNames::default(),
            });
        Ok(())
    }

    pub fn status(&self, workspace_id: &str) -> Result<EngineStatus, AppError> {
        lock(&self.hosts)?
            .get(workspace_id)
            .map(|h| h.status.clone())
            .ok_or_else(|| AppError::WorkspaceNotOpen(workspace_id.to_string()))
    }

    /// Stops the engine and forgets the workspace (it was closed).
    pub fn close_workspace(&self, workspace_id: &str) {
        let host = self
            .hosts
            .lock()
            .ok()
            .and_then(|mut h| h.remove(workspace_id));
        if let Some(host) = host {
            for session in &host.busy {
                let _ = self.commands.cancel_session(session);
            }
            if let Some(engine) = host.engine {
                engine.stop();
            }
        }
        if let Ok(mut pending) = self.pending.lock() {
            pending.retain(|_, p| p.workspace_id != workspace_id);
        }
    }

    /// Stops every engine (Relay is quitting).
    pub fn shutdown(&self) {
        let ids: Vec<String> = self
            .hosts
            .lock()
            .map(|h| h.keys().cloned().collect())
            .unwrap_or_default();
        for id in ids {
            self.close_workspace(&id);
        }
    }

    /// Builds the engine config from the enabled providers and their agent-capable models.
    fn engine_config(
        &self,
        mcp_url: &str,
        mcp_token: &str,
    ) -> Result<config::EngineConfig, AppError> {
        let (providers, models) = {
            let conn = self.db()?;
            (
                provider_store::list_providers(&conn)?,
                provider_store::list_models(&conn, None)?,
            )
        };
        let mut keys = Vec::new();
        for p in providers.iter().filter(|p| p.enabled) {
            // A provider whose key can't be read is left out rather than failing every agent.
            if let Ok((_, key)) = self.providers.chat_target(&p.id) {
                keys.push((p, key));
            }
        }
        let list: Vec<EngineProvider<'_>> = keys
            .iter()
            .map(|(p, key)| EngineProvider {
                provider: p,
                key: key.as_deref(),
                models: models
                    .iter()
                    .filter(|m| m.provider_id == p.id && m.capabilities.tool_calling)
                    .collect(),
            })
            .collect();
        Ok(config::build(&list, mcp_url, mcp_token))
    }

    /// The config's fingerprint, without the per-launch MCP address and token.
    fn signature(&self) -> Result<[u8; 32], AppError> {
        use sha2::{Digest, Sha256};
        let cfg = self.engine_config("", "")?;
        let mut h = Sha256::new();
        h.update(cfg.json.to_string().as_bytes());
        for (k, v) in &cfg.env {
            h.update(k.as_bytes());
            h.update([0]);
            h.update(v.as_bytes());
            h.update([0]);
        }
        Ok(h.finalize().into())
    }

    /// Starts the engine if it isn't running, or restarts it when providers, models or keys
    /// changed since it started and no session is working.
    pub fn ensure_engine(&self, workspace_id: &str) -> Result<Arc<Engine>, AppError> {
        let _launch = lock(&self.launching)?;
        let signature = self.signature()?;
        let (scope, running) = {
            let hosts = lock(&self.hosts)?;
            let host = hosts
                .get(workspace_id)
                .ok_or_else(|| AppError::WorkspaceNotOpen(workspace_id.to_string()))?;
            let running = host
                .engine
                .clone()
                .map(|e| (e, host.signature == Some(signature), host.busy.is_empty()));
            (Arc::clone(&host.scope), running)
        };
        match running {
            Some((engine, true, _)) | Some((engine, false, false)) => return Ok(engine),
            Some((engine, false, true)) => {
                // Restart quietly with the new providers; sessions are kept on disk.
                engine.stop();
                if let Some(h) = lock(&self.hosts)?.get_mut(workspace_id) {
                    h.engine = None;
                }
            }
            None => {}
        }

        let Some(binary) = engine::locate_binary() else {
            let status = EngineStatus::Missing {
                message: missing_message(),
            };
            self.set_status(workspace_id, status);
            return Err(AppError::NotFound(missing_message()));
        };
        self.set_status(workspace_id, EngineStatus::Starting);

        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let handler: Arc<dyn ToolHandler> = Arc::new(McpTools {
            service: self.me.clone(),
            workspace_id: workspace_id.to_string(),
        });
        let started = McpServer::start(token.clone(), handler)
            .map_err(AppError::from)
            .and_then(|mcp| {
                let config = self.engine_config(&mcp.url(), &token)?;
                let home = self.home.join(workspace_id);
                let me = self.me.clone();
                let ws = workspace_id.to_string();
                let on_event: engine::EventSink = Arc::new(move |kind: &str, data: &Value| {
                    if let Some(svc) = me.upgrade() {
                        svc.on_engine_event(&ws, kind, data);
                    }
                });
                let me = self.me.clone();
                let ws = workspace_id.to_string();
                let on_exit = Box::new(move |error: String| {
                    if let Some(svc) = me.upgrade() {
                        svc.on_engine_exit(&ws, error);
                    }
                });
                Engine::launch(LaunchSpec {
                    binary: &binary,
                    workspace_root: scope.root(),
                    home: &home,
                    config,
                    mcp,
                    on_event,
                    on_exit,
                })
            });

        match started {
            Ok(engine) => {
                {
                    let mut hosts = lock(&self.hosts)?;
                    let Some(host) = hosts.get_mut(workspace_id) else {
                        // The workspace closed while the engine started.
                        engine.stop();
                        return Err(AppError::WorkspaceNotOpen(workspace_id.to_string()));
                    };
                    host.engine = Some(Arc::clone(&engine));
                    host.signature = Some(signature);
                }
                self.set_status(
                    workspace_id,
                    EngineStatus::Ready {
                        version: engine.version.clone(),
                    },
                );
                Ok(engine)
            }
            Err(e) => {
                self.set_status(
                    workspace_id,
                    EngineStatus::Crashed {
                        error: e.to_string(),
                    },
                );
                Err(e)
            }
        }
    }

    fn on_engine_exit(&self, workspace_id: &str, error: String) {
        let busy: Vec<String> = match self.hosts.lock() {
            Ok(mut hosts) => match hosts.get_mut(workspace_id) {
                Some(h) => {
                    h.engine = None;
                    h.signature = None;
                    h.busy.drain().collect()
                }
                None => return,
            },
            Err(_) => return,
        };
        for session in busy {
            let _ = self.commands.cancel_session(&session);
            self.emit(
                workspace_id,
                &session,
                AgentEvent::TurnFinished {
                    outcome: TurnOutcome::Failed,
                    error: Some(error.clone()),
                },
            );
        }
        if let Ok(mut pending) = self.pending.lock() {
            pending.retain(|_, p| p.workspace_id != workspace_id);
        }
        self.set_status(workspace_id, EngineStatus::Crashed { error });
    }

    // ---- Engine events ----------------------------------------------------------------

    fn on_engine_event(&self, workspace_id: &str, kind: &str, data: &Value) {
        match kind {
            "permission.asked" => self.on_permission_asked(workspace_id, data),
            "permission.replied" => {
                let id = data
                    .get("requestID")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let session = data
                    .get("sessionID")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if let Ok(mut p) = self.pending.lock() {
                    p.remove(id);
                }
                let approved = data
                    .get("reply")
                    .and_then(Value::as_str)
                    .is_some_and(|r| r != "reject");
                self.emit(
                    workspace_id,
                    session,
                    AgentEvent::PermissionResolved {
                        request_id: id.to_string(),
                        approved,
                    },
                );
            }
            "session.step.ended" | "session.step.failed" => self.record_usage(data),
            _ => {
                let Some(session) = data.get("sessionID").and_then(Value::as_str) else {
                    return;
                };
                let mapped = match self.hosts.lock() {
                    Ok(mut hosts) => {
                        let Some(host) = hosts.get_mut(workspace_id) else {
                            return;
                        };
                        let ev = transcript::map_event(kind, data, &mut host.tool_names);
                        match &ev {
                            Some(AgentEvent::TurnStarted) => {
                                host.busy.insert(session.to_string());
                            }
                            Some(AgentEvent::TurnFinished { .. }) => {
                                host.busy.remove(session);
                            }
                            _ => {}
                        }
                        ev
                    }
                    Err(_) => return,
                };
                if let Some(ev) = mapped {
                    if matches!(ev, AgentEvent::TurnFinished { .. }) {
                        if let Ok(conn) = self.db() {
                            let _ = store::touch(&conn, session, &now());
                        }
                        self.drop_pending_for(session);
                    }
                    self.emit(workspace_id, session, ev);
                }
            }
        }
    }

    /// Counts one model step's tokens for Settings → Usage, against the session's model.
    fn record_usage(&self, data: &Value) {
        let Some(session) = data.get("sessionID").and_then(Value::as_str) else {
            return;
        };
        let Some(tokens) = transcript::step_tokens(data) else {
            return;
        };
        let Ok(conn) = self.db() else { return };
        let Ok(s) = store::get_session(&conn, session) else {
            return;
        };
        let cost = data.get("cost").and_then(Value::as_f64);
        let _ = crate::settings::usage::record(
            &conn,
            crate::settings::usage::Source::Agent,
            &s.model,
            tokens,
            cost,
            &now(),
        );
    }

    fn drop_pending_for(&self, session_id: &str) {
        if let Ok(mut p) = self.pending.lock() {
            p.retain(|_, v| v.request.session_id() != session_id);
        }
    }

    fn on_permission_asked(&self, workspace_id: &str, data: &Value) {
        let Some(scope) = self
            .hosts
            .lock()
            .ok()
            .and_then(|h| h.get(workspace_id).map(|h| Arc::clone(&h.scope)))
        else {
            return;
        };
        let session = data
            .get("sessionID")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let id = data
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match classify(data, &scope) {
            Verdict::Ask(request) => {
                if let Ok(mut p) = self.pending.lock() {
                    p.insert(
                        id,
                        PendingPermission {
                            workspace_id: workspace_id.to_string(),
                            request: request.clone(),
                        },
                    );
                }
                self.emit(
                    workspace_id,
                    &session,
                    AgentEvent::PermissionRequested { request },
                );
            }
            Verdict::Reject { reason, detail } => {
                self.log(workspace_id, &session, "permission-refused", detail);
                if let Some(engine) = self.engine_of(workspace_id) {
                    let _ = engine.send(
                        "POST",
                        &format!("/api/session/{session}/permission/{id}/reply"),
                        Some(&json!({ "decision": "reject", "message": reason })),
                    );
                }
            }
        }
    }

    fn engine_of(&self, workspace_id: &str) -> Option<Arc<Engine>> {
        self.hosts.lock().ok()?.get(workspace_id)?.engine.clone()
    }

    /// The running engine for a session's workspace, checking the session is Relay's.
    fn session_engine(&self, session_id: &str) -> Result<(AgentSession, Arc<Engine>), AppError> {
        let session = store::get_session(&*self.db()?, session_id)?;
        let engine = self.ensure_engine(&session.workspace_id)?;
        Ok((session, engine))
    }

    // ---- Sessions ---------------------------------------------------------------------

    fn check_model(&self, model: &ModelRef) -> Result<(), AppError> {
        let m = provider_store::get_model(&*self.db()?, &model.provider_id, &model.model_id)?;
        if !m.capabilities.tool_calling {
            return Err(AppError::InvalidInput(format!(
                "{} can't call tools, so it can't work as an agent. Pick a model with tool calling.",
                m.display_name
            )));
        }
        Ok(())
    }

    fn engine_model(model: &ModelRef) -> Value {
        json!({ "providerID": config::engine_provider_id(&model.provider_id), "id": model.model_id })
    }

    pub fn list(&self, workspace_id: &str) -> Result<Vec<AgentSession>, AppError> {
        let busy = lock(&self.hosts)?
            .get(workspace_id)
            .map(|h| h.busy.clone())
            .unwrap_or_default();
        let mut sessions = store::list_sessions(&*self.db()?, workspace_id)?;
        for s in &mut sessions {
            s.busy = busy.contains(&s.id);
        }
        Ok(sessions)
    }

    pub fn create(&self, workspace_id: &str, model: ModelRef) -> Result<AgentSession, AppError> {
        self.check_model(&model)?;
        let engine = self.ensure_engine(workspace_id)?;
        let root = lock(&self.hosts)?
            .get(workspace_id)
            .map(|h| h.scope.root().to_string_lossy().into_owned())
            .ok_or_else(|| AppError::WorkspaceNotOpen(workspace_id.to_string()))?;
        let created = engine.send(
            "POST",
            "/api/session",
            Some(&json!({
                "title": NEW_TITLE,
                "location": { "directory": root },
                "model": Self::engine_model(&model),
                "permissions": config::permission_rules(),
            })),
        )?;
        let id = created
            .pointer("/data/id")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                AppError::Internal("the agent engine didn't return a session id".into())
            })?
            .to_string();
        let at = now();
        let session = AgentSession {
            id,
            workspace_id: workspace_id.to_string(),
            title: NEW_TITLE.into(),
            model,
            busy: false,
            created_at: at.clone(),
            updated_at: at,
        };
        store::insert_session(&*self.db()?, &session)?;
        Ok(session)
    }

    pub fn prompt(&self, session_id: &str, text: &str) -> Result<(), AppError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AppError::InvalidInput(
                "Write what the agent should do.".into(),
            ));
        }
        let (mut session, engine) = self.session_engine(session_id)?;
        self.check_model(&session.model)?;
        engine.send(
            "POST",
            &format!("/api/session/{session_id}/prompt"),
            Some(&json!({ "text": text })),
        )?;
        let conn = self.db()?;
        let at = now();
        store::touch(&conn, session_id, &at)?;
        // A new turn: edits approved from now on are grouped under this prompt for review.
        store::insert_turn(
            &conn,
            &uuid::Uuid::new_v4().to_string(),
            session_id,
            &session.workspace_id,
            text,
            &at,
        )?;
        if session.title == NEW_TITLE {
            session.title = title_from(text);
            store::set_title(&conn, session_id, &session.title)?;
            drop(conn);
            let mut updated = store::get_session(&*self.db()?, session_id)?;
            updated.busy = true;
            self.emit(
                &session.workspace_id,
                session_id,
                AgentEvent::SessionUpdated { session: updated },
            );
        }
        Ok(())
    }

    pub fn set_model(&self, session_id: &str, model: ModelRef) -> Result<AgentSession, AppError> {
        self.check_model(&model)?;
        let (session, engine) = self.session_engine(session_id)?;
        engine.send(
            "POST",
            &format!("/api/session/{session_id}/model"),
            Some(&json!({ "model": Self::engine_model(&model) })),
        )?;
        store::set_model(&*self.db()?, session_id, &model)?;
        self.log(
            &session.workspace_id,
            session_id,
            "model-changed",
            format!("{} / {}", model.provider_id, model.model_id),
        );
        let mut s = store::get_session(&*self.db()?, session_id)?;
        s.busy = self.is_busy(&s.workspace_id, session_id);
        Ok(s)
    }

    fn is_busy(&self, workspace_id: &str, session_id: &str) -> bool {
        self.hosts
            .lock()
            .ok()
            .and_then(|h| h.get(workspace_id).map(|h| h.busy.contains(session_id)))
            .unwrap_or(false)
    }

    /// Stops the agent: interrupts the request, rejects its pending commands and stops
    /// running ones, and refuses its open permission requests.
    pub fn stop(&self, session_id: &str) -> Result<(), AppError> {
        let session = store::get_session(&*self.db()?, session_id)?;
        self.commands.cancel_session(session_id)?;
        if let Some(engine) = self.engine_of(&session.workspace_id) {
            engine.send(
                "POST",
                &format!("/api/session/{session_id}/interrupt?resume=false"),
                None,
            )?;
        }
        self.drop_pending_for(session_id);
        self.log(
            &session.workspace_id,
            session_id,
            "stopped",
            "Stopped by the user".into(),
        );
        Ok(())
    }

    pub fn delete(&self, session_id: &str) -> Result<(), AppError> {
        let session = store::get_session(&*self.db()?, session_id)?;
        if self.is_busy(&session.workspace_id, session_id) {
            self.stop(session_id)?;
        }
        if let Some(engine) = self.engine_of(&session.workspace_id) {
            // The engine may already have lost it; the list entry goes either way.
            let _ = engine.send("DELETE", &format!("/api/session/{session_id}"), None);
        }
        self.log(
            &session.workspace_id,
            session_id,
            "deleted",
            format!("Session \"{}\" deleted", session.title),
        );
        store::delete_session(&*self.db()?, session_id)
    }

    pub fn transcript(&self, session_id: &str) -> Result<Vec<TranscriptItem>, AppError> {
        let (_, engine) = self.session_engine(session_id)?;
        // Oldest first, 200 per page (the engine's maximum), following the cursor.
        let mut items = Vec::new();
        let mut path = format!("/api/session/{session_id}/message?order=asc&limit=200");
        for _ in 0..MAX_HISTORY_PAGES {
            let page = engine.get(&path)?;
            let data = page
                .get("data")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let count = data.len();
            items.extend(data);
            match page.pointer("/cursor/next").and_then(Value::as_str) {
                Some(next) if count > 0 => {
                    path = format!(
                        "/api/session/{session_id}/message?limit=200&cursor={}",
                        crate::providers::url::encode_query(next)
                    );
                }
                _ => break,
            }
        }
        Ok(transcript::transcript(&items))
    }

    pub fn log_for(&self, session_id: &str) -> Result<SessionLog, AppError> {
        let conn = self.db()?;
        Ok(SessionLog {
            actions: store::list_actions(&conn, session_id)?,
            commands: audit::list_for_session(&conn, session_id)?,
        })
    }

    pub fn pending_permissions(
        &self,
        workspace_id: &str,
    ) -> Result<Vec<PermissionRequest>, AppError> {
        Ok(lock(&self.pending)?
            .values()
            .filter(|p| p.workspace_id == workspace_id)
            .map(|p| p.request.clone())
            .collect())
    }

    /// The user's answer to a permission request. Only ever "once" or "reject".
    pub fn reply(
        &self,
        request_id: &str,
        approve: bool,
        message: Option<&str>,
    ) -> Result<(), AppError> {
        let pending = lock(&self.pending)?.remove(request_id).ok_or_else(|| {
            AppError::NotFound("This request was already answered or the agent stopped.".into())
        })?;
        let session = pending.request.session_id().to_string();
        let engine = self
            .engine_of(&pending.workspace_id)
            .ok_or_else(|| AppError::Internal("The agent engine isn't running.".into()))?;
        let mut body = json!({ "decision": if approve { "once" } else { "reject" } });
        if let Some(m) = message.map(str::trim).filter(|m| !m.is_empty() && !approve) {
            body["message"] = json!(m);
        }
        engine.send(
            "POST",
            &format!("/api/session/{session}/permission/{request_id}/reply"),
            Some(&body),
        )?;
        let kind = if approve {
            "permission-granted"
        } else {
            "permission-denied"
        };
        self.log(
            &pending.workspace_id,
            &session,
            kind,
            pending.request.describe(),
        );
        if let (true, PermissionRequest::Edit { files, .. }) = (approve, &pending.request) {
            // Kept for change review; failing to record must not undo the user's decision.
            if let Ok(conn) = self.db() {
                let at = now();
                for f in files {
                    let _ = store::insert_change(&conn, &session, &pending.workspace_id, f, &at);
                }
            }
        }
        Ok(())
    }

    // ---- Commands from the agent ------------------------------------------------------

    fn run_command(
        &self,
        workspace_id: &str,
        session_id: Option<&str>,
        command: &str,
        cwd: &str,
        reason: Option<&str>,
    ) -> ToolOutput {
        let fail = |text: String| ToolOutput {
            text,
            is_error: true,
        };
        // Every call must come from a session of this workspace that Relay created.
        let Some(session_id) = session_id else {
            return fail("Relay couldn't tell which session asked.".into());
        };
        let owned = self
            .db()
            .ok()
            .and_then(|c| store::get_session(&c, session_id).ok())
            .is_some_and(|s| s.workspace_id == workspace_id);
        if !owned {
            return fail("This session isn't one Relay started in this workspace.".into());
        }
        let Some((scope, name)) = self.hosts.lock().ok().and_then(|h| {
            h.get(workspace_id)
                .map(|h| (Arc::clone(&h.scope), h.workspace_name.clone()))
        }) else {
            return fail("The workspace was closed.".into());
        };
        if let Some(reason) = reason.filter(|r| !r.trim().is_empty()) {
            self.log(
                workspace_id,
                session_id,
                "command-reason",
                format!("{command} — {}", reason.trim()),
            );
        }
        let run = match self.commands.request(RequestInput {
            workspace_id,
            workspace_name: &name,
            scope: &scope,
            command_line: command,
            cwd,
            timeout_secs: None,
            origin: Origin::Agent,
            session_id: Some(session_id),
        }) {
            Ok(run) => run,
            Err(e) => return fail(format!("Relay can't run this: {e}")),
        };
        let detail = match self.commands.wait_finished(&run.id, COMMAND_WAIT) {
            Ok(d) => d,
            Err(e) => return fail(format!("Relay lost track of the command: {e}")),
        };
        format_command_result(
            &detail.run.status,
            detail.run.exit_code,
            detail.run.error.as_deref(),
            &detail.run.reasons,
            &detail.output,
        )
    }
}

fn format_command_result(
    status: &RunStatus,
    exit_code: Option<i32>,
    error: Option<&str>,
    reasons: &[String],
    output: &[crate::exec::types::OutputChunk],
) -> ToolOutput {
    let mut text = String::new();
    for chunk in output {
        if chunk.stream == Stream::Stderr || chunk.stream == Stream::Stdout {
            text.push_str(&chunk.text);
        }
    }
    if text.len() > MAX_COMMAND_OUTPUT {
        let cut = text.len() - MAX_COMMAND_OUTPUT;
        let cut = (cut..text.len())
            .find(|i| text.is_char_boundary(*i))
            .unwrap_or(text.len());
        text = format!("… (earlier output omitted)\n{}", &text[cut..]);
    }
    let (head, is_error) = match status {
        RunStatus::Succeeded => ("Exit code 0.".to_string(), false),
        RunStatus::Failed => (format!("Exit code {}.", exit_code.map_or("unknown".into(), |c| c.to_string())), true),
        RunStatus::Rejected => ("The user rejected this command. Don't run it again unless they ask; consider another approach or ask them.".into(), true),
        RunStatus::Blocked => (format!("Relay blocks this command: {}", reasons.join(" ")), true),
        RunStatus::Cancelled => ("The command was stopped.".into(), true),
        RunStatus::TimedOut => ("The command timed out and was stopped.".into(), true),
        RunStatus::Error => (format!("The command couldn't start: {}", error.unwrap_or("unknown error")), true),
        RunStatus::Interrupted => ("Relay closed before the command finished.".into(), true),
        RunStatus::AwaitingApproval | RunStatus::Running => ("The command is still waiting or running after an hour; Relay stopped waiting.".into(), true),
    };
    let text = if text.trim().is_empty() {
        head
    } else {
        format!("{head}\n{text}")
    };
    ToolOutput { text, is_error }
}

fn missing_message() -> String {
    "The agent engine (OpenCode) isn't installed. Run `npm run fetch:opencode`, then reopen the workspace.".into()
}

struct McpTools {
    service: Weak<AgentService>,
    workspace_id: String,
}

impl ToolHandler for McpTools {
    fn run_command(
        &self,
        session_id: Option<&str>,
        command: &str,
        cwd: &str,
        reason: Option<&str>,
    ) -> ToolOutput {
        match self.service.upgrade() {
            Some(svc) => svc.run_command(&self.workspace_id, session_id, command, cwd, reason),
            None => ToolOutput {
                text: "Relay is closing.".into(),
                is_error: true,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::types::OutputChunk;

    #[test]
    fn titles_come_from_the_first_line() {
        assert_eq!(
            title_from("\n  Fix the failing test\nmore"),
            "Fix the failing test"
        );
        assert_eq!(title_from("   "), NEW_TITLE);
        assert!(title_from(&"x".repeat(80)).ends_with('…'));
    }

    #[test]
    fn command_results_tell_the_model_what_happened() {
        let out = vec![OutputChunk {
            stream: Stream::Stdout,
            text: "ok\n".into(),
        }];
        let r = format_command_result(&RunStatus::Succeeded, Some(0), None, &[], &out);
        assert!(!r.is_error);
        assert_eq!(r.text, "Exit code 0.\nok\n");
        let r = format_command_result(&RunStatus::Rejected, None, None, &[], &[]);
        assert!(r.is_error && r.text.contains("rejected"));
        let big = vec![OutputChunk {
            stream: Stream::Stdout,
            text: "é".repeat(MAX_COMMAND_OUTPUT),
        }];
        let r = format_command_result(&RunStatus::Failed, Some(1), None, &[], &big);
        assert!(r
            .text
            .starts_with("Exit code 1.\n… (earlier output omitted)"));
    }
}
