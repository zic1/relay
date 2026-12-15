//! Agent mode over IPC. The WebView can start sessions, send prompts and answer the
//! permission requests Relay shows; it can't widen what the agent may do. Commands the
//! agent asks for are approved through the command panel (`command_approve`).

use tauri::{AppHandle, Emitter, State};

use crate::agent::service::AgentEvents;
use crate::agent::types::{
    AgentEventEnvelope, AgentSession, EngineStatus, EngineStatusEvent, PermissionRequest,
    SessionLog, TranscriptItem,
};
use crate::providers::types::ModelRef;
use crate::state::AppState;
use crate::AppError;

pub const EVENT_STATUS: &str = "agent-status";
pub const EVENT_AGENT: &str = "agent-event";

pub struct TauriAgentEvents(pub AppHandle);

impl AgentEvents for TauriAgentEvents {
    fn status(&self, event: &EngineStatusEvent) {
        let _ = self.0.emit(EVENT_STATUS, event);
    }
    fn event(&self, event: &AgentEventEnvelope) {
        let _ = self.0.emit(EVENT_AGENT, event);
    }
}

/// Makes sure the workspace is open in this run (file access is granted) before agent work.
fn check_open(state: &AppState, workspace_id: &str) -> Result<(), AppError> {
    state.scope(workspace_id).map(|_| ())
}

#[tauri::command(async)]
pub fn agent_status(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<EngineStatus, AppError> {
    check_open(&state, &workspace_id)?;
    state.agent.status(&workspace_id)
}

/// Starts the engine (or restarts it with changed providers). Returns once it is ready.
#[tauri::command(async)]
pub fn agent_start(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<EngineStatus, AppError> {
    check_open(&state, &workspace_id)?;
    state.agent.ensure_engine(&workspace_id)?;
    state.agent.status(&workspace_id)
}

#[tauri::command(async)]
pub fn agent_session_list(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<Vec<AgentSession>, AppError> {
    check_open(&state, &workspace_id)?;
    state.agent.list(&workspace_id)
}

#[tauri::command(async)]
pub fn agent_session_create(
    state: State<'_, AppState>,
    workspace_id: String,
    model: ModelRef,
) -> Result<AgentSession, AppError> {
    check_open(&state, &workspace_id)?;
    state.agent.create(&workspace_id, model)
}

#[tauri::command(async)]
pub fn agent_session_set_model(
    state: State<'_, AppState>,
    session_id: String,
    model: ModelRef,
) -> Result<AgentSession, AppError> {
    state.agent.set_model(&session_id, model)
}

#[tauri::command(async)]
pub fn agent_session_delete(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), AppError> {
    state.agent.delete(&session_id)
}

#[tauri::command(async)]
pub fn agent_transcript(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<TranscriptItem>, AppError> {
    state.agent.transcript(&session_id)
}

#[tauri::command(async)]
pub fn agent_session_log(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SessionLog, AppError> {
    state.agent.log_for(&session_id)
}

#[tauri::command(async)]
pub fn agent_prompt(
    state: State<'_, AppState>,
    session_id: String,
    text: String,
) -> Result<(), AppError> {
    state.agent.prompt(&session_id, &text)
}

#[tauri::command(async)]
pub fn agent_stop(state: State<'_, AppState>, session_id: String) -> Result<(), AppError> {
    state.agent.stop(&session_id)
}

#[tauri::command(async)]
pub fn agent_permissions_pending(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<Vec<PermissionRequest>, AppError> {
    check_open(&state, &workspace_id)?;
    state.agent.pending_permissions(&workspace_id)
}

#[tauri::command(async)]
pub fn agent_permission_reply(
    state: State<'_, AppState>,
    request_id: String,
    approve: bool,
    message: Option<String>,
) -> Result<(), AppError> {
    state.agent.reply(&request_id, approve, message.as_deref())
}
