//! Interactive terminals (ADR-0010). Only the WebView calls these, on a user action; the agent
//! engine has no route here. The shell and the folder are chosen in Rust: the WebView names a
//! workspace, never a program or a path.

use tauri::{AppHandle, Emitter, State};

use crate::state::AppState;
use crate::terminal::service::{
    display_root, TerminalEvents, TerminalInfo, TerminalOutput, TerminalSnapshot,
};
use crate::AppError;

pub const EVENT_OUTPUT: &str = "terminal-output";
pub const EVENT_UPDATED: &str = "terminal-updated";

pub struct TauriTerminalEvents(pub AppHandle);

impl TerminalEvents for TauriTerminalEvents {
    fn output(&self, event: &TerminalOutput) {
        let _ = self.0.emit(EVENT_OUTPUT, event);
    }
    fn updated(&self, info: &TerminalInfo) {
        let _ = self.0.emit(EVENT_UPDATED, info);
    }
}

/// Starts the user's shell in the root of an open workspace.
#[tauri::command(async)]
pub fn terminal_create(
    state: State<'_, AppState>,
    workspace_id: String,
    cols: u16,
    rows: u16,
) -> Result<TerminalInfo, AppError> {
    let scope = state.scope(&workspace_id)?;
    let root = display_root(scope.root());
    state.terminals.create(&workspace_id, &root, cols, rows)
}

#[tauri::command(async)]
pub fn terminal_list(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<Vec<TerminalInfo>, AppError> {
    state.terminals.list(&workspace_id)
}

#[tauri::command(async)]
pub fn terminal_snapshot(
    state: State<'_, AppState>,
    id: String,
) -> Result<TerminalSnapshot, AppError> {
    state.terminals.snapshot(&id)
}

/// Keystrokes and pasted text, typed by the user in the terminal.
#[tauri::command(async)]
pub fn terminal_write(
    state: State<'_, AppState>,
    id: String,
    data: String,
) -> Result<(), AppError> {
    state.terminals.write(&id, &data)
}

#[tauri::command(async)]
pub fn terminal_resize(
    state: State<'_, AppState>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), AppError> {
    state.terminals.resize(&id, cols, rows)
}

/// Ends the shell and every program it started.
#[tauri::command(async)]
pub fn terminal_close(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.terminals.close(&id)
}
