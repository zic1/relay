//! Command execution IPC. The WebView can *request* a command and *decide* on a pending
//! request by id; it can never supply the argv to execute at approval time, start a process
//! directly, or approve a blocked command. Destructive commands also need a native dialog.

use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::exec::audit;
use crate::exec::classify::{classify, Classification};
use crate::exec::parse::parse;
use crate::exec::policy::{self, ExecPolicy};
use crate::exec::service::{ExecEvents, RequestInput};
use crate::exec::types::{CommandDetail, CommandRun, Origin, OutputEvent};
use crate::state::AppState;
use crate::workspace::registry;
use crate::AppError;

pub const EVENT_UPDATED: &str = "command-updated";
pub const EVENT_OUTPUT: &str = "command-output";

/// Forwards service events to the WebView.
pub struct TauriEvents(pub AppHandle);

impl ExecEvents for TauriEvents {
    fn updated(&self, run: &CommandRun) {
        let _ = self.0.emit(EVENT_UPDATED, run);
    }
    fn output(&self, event: &OutputEvent) {
        let _ = self.0.emit(EVENT_OUTPUT, event);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandPreview {
    pub program: String,
    pub args: Vec<String>,
    #[serde(flatten)]
    pub classification: Classification,
}

/// Classifies without recording or running anything (live feedback while typing).
#[tauri::command(async)]
pub fn command_preview(state: State<'_, AppState>, workspace_id: String, command: String, cwd: String) -> Result<CommandPreview, AppError> {
    let scope = state.scope(&workspace_id)?;
    let parsed = parse(&command)?;
    let cwd_abs = scope.resolve(&cwd)?;
    let classification = classify(&parsed, &cwd_abs, scope.root());
    Ok(CommandPreview {
        program: parsed.program.clone(),
        args: crate::exec::redact::redact_args(&parsed.args),
        classification,
    })
}

#[tauri::command(async)]
pub fn command_request(
    state: State<'_, AppState>,
    workspace_id: String,
    command: String,
    cwd: String,
    timeout_secs: Option<u64>,
) -> Result<CommandRun, AppError> {
    let scope = state.scope(&workspace_id)?;
    let name = registry::get(&*state.db()?, &workspace_id)?.name;
    state.commands.request(RequestInput {
        workspace_id: &workspace_id,
        workspace_name: &name,
        scope: &scope,
        command_line: &command,
        cwd: &cwd,
        timeout_secs,
        // Requests over IPC always come from the user's own UI.
        origin: Origin::User,
    })
}

#[tauri::command(async)]
pub fn command_approve(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<CommandRun, AppError> {
    let detail = state.commands.detail(&id)?;
    // The workspace must still be open; closing it revokes pending approvals anyway.
    state.scope(&detail.run.workspace_id)?;
    Arc::clone(&state.commands).approve(&id, |run| confirm_destructive(&app, run))
}

/// Native, modal confirmation for destructive commands. The WebView can't click this.
fn confirm_destructive(app: &AppHandle, run: &CommandRun) -> bool {
    let cwd = if run.cwd.is_empty() { "(workspace root)".to_string() } else { run.cwd.clone() };
    let message = format!(
        "This command can permanently delete or overwrite data:\n\n{}\n\nWorkspace: {}\nFolder: {}\n\n{}\n\nRun it?",
        run.command, run.workspace_name, cwd, run.summary
    );
    app.dialog()
        .message(message)
        .title("Relay: confirm destructive command")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom("Run command".into(), "Don't run".into()))
        .blocking_show()
}

#[tauri::command(async)]
pub fn command_reject(state: State<'_, AppState>, id: String) -> Result<CommandRun, AppError> {
    state.commands.reject(&id)
}

#[tauri::command(async)]
pub fn command_cancel(state: State<'_, AppState>, id: String) -> Result<CommandRun, AppError> {
    state.commands.cancel(&id)
}

/// Pending and running commands (e.g. after the WebView reloads).
#[tauri::command(async)]
pub fn command_live(state: State<'_, AppState>) -> Result<Vec<CommandRun>, AppError> {
    state.commands.live()
}

#[tauri::command(async)]
pub fn command_get(state: State<'_, AppState>, id: String) -> Result<CommandDetail, AppError> {
    state.commands.detail(&id)
}

#[tauri::command(async)]
pub fn command_history(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    before: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<CommandRun>, AppError> {
    audit::list(&*state.db()?, workspace_id.as_deref(), before.as_deref(), limit.unwrap_or(100))
}

#[tauri::command(async)]
pub fn exec_policy_get(state: State<'_, AppState>) -> Result<ExecPolicy, AppError> {
    policy::load(&*state.db()?)
}

#[tauri::command(async)]
pub fn exec_policy_set(state: State<'_, AppState>, policy: ExecPolicy) -> Result<ExecPolicy, AppError> {
    policy::save(&*state.db()?, &policy)
}
