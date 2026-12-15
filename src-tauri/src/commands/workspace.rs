//! Workspace and file commands.
//!
//! Approval model: a folder becomes a workspace only when the user picks it in the
//! native dialog (`workspace_pick`). The WebView can never pass an absolute path.
//! File commands take a workspace id plus a workspace-relative path and are checked
//! by `Scope`. All are `async` so they run off the main thread.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::state::{AppState, OpenWorkspace};
use crate::workspace::fs_ops::{self, FileContent, FileEntry};
use crate::workspace::registry::{self, Workspace};
use crate::workspace::{scope::Scope, watcher};
use crate::AppError;

fn activate(app: &AppHandle, state: &AppState, ws: &Workspace) -> Result<(), AppError> {
    let mut open = state.open_workspaces()?;
    if open.contains_key(&ws.id) {
        return Ok(());
    }
    let scope = Arc::new(Scope::new(&PathBuf::from(&ws.root_path))?);
    let watcher = watcher::start(app.clone(), ws.id.clone(), Arc::clone(&scope))?;
    open.insert(
        ws.id.clone(),
        OpenWorkspace::new(Arc::clone(&scope), watcher),
    );
    state.agent.open_workspace(&ws.id, &ws.name, scope)?;
    Ok(())
}

/// Shows the native folder picker. Returns `None` if the user cancels.
#[tauri::command(async)]
pub fn workspace_pick(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<Workspace>, AppError> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Open folder as workspace")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::InvalidPath(e.to_string()))?;
    let root = dunce::canonicalize(&path)?;
    let ws = registry::upsert(&*state.db()?, &root)?;
    activate(&app, &state, &ws)?;
    Ok(Some(ws))
}

/// Reopens a previously approved workspace by id.
#[tauri::command(async)]
pub fn workspace_open(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Workspace, AppError> {
    let ws = {
        let db = state.db()?;
        let ws = registry::get(&db, &id)?;
        if !ws.available {
            return Err(AppError::NotFound(format!(
                "folder no longer exists: {}",
                ws.root_path
            )));
        }
        registry::touch(&db, &id)?;
        registry::get(&db, &id)?
    };
    activate(&app, &state, &ws)?;
    Ok(ws)
}

/// Stops watching and revokes file access for this run. The approval is kept.
#[tauri::command(async)]
pub fn workspace_close(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.open_workspaces()?.remove(&id);
    state.agent.close_workspace(&id);
    state.terminals.close_workspace(&id);
    state.review.close_workspace(&id);
    state.commands.close_workspace(&id)?;
    Ok(())
}

#[tauri::command(async)]
pub fn workspace_list_recent(state: State<'_, AppState>) -> Result<Vec<Workspace>, AppError> {
    registry::list_recent(&*state.db()?)
}

/// Removes the approval (and closes it). Files on disk are untouched.
#[tauri::command(async)]
pub fn workspace_forget(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.open_workspaces()?.remove(&id);
    state.agent.close_workspace(&id);
    state.terminals.close_workspace(&id);
    state.review.close_workspace(&id);
    state.commands.close_workspace(&id)?;
    registry::forget(&*state.db()?, &id)
}

#[tauri::command(async)]
pub fn fs_list_dir(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> Result<Vec<FileEntry>, AppError> {
    fs_ops::list_dir(&*state.scope(&workspace_id)?, &path)
}

#[tauri::command(async)]
pub fn fs_read_file(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> Result<FileContent, AppError> {
    fs_ops::read_file(&*state.scope(&workspace_id)?, &path)
}

#[tauri::command(async)]
pub fn fs_write_file(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
    text: String,
    expected_sha256: Option<String>,
) -> Result<FileContent, AppError> {
    fs_ops::write_file(
        &*state.scope(&workspace_id)?,
        &path,
        &text,
        expected_sha256.as_deref(),
    )
}

#[tauri::command(async)]
pub fn fs_create_dir(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> Result<(), AppError> {
    fs_ops::create_dir(&*state.scope(&workspace_id)?, &path)
}

#[tauri::command(async)]
pub fn fs_rename(
    state: State<'_, AppState>,
    workspace_id: String,
    from: String,
    to: String,
) -> Result<(), AppError> {
    fs_ops::rename(&*state.scope(&workspace_id)?, &from, &to)
}

#[tauri::command(async)]
pub fn fs_delete(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> Result<(), AppError> {
    fs_ops::delete_to_trash(&*state.scope(&workspace_id)?, &path)
}
