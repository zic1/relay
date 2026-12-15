//! Change review (ADR-0011). The WebView sends a workspace id, workspace paths and hunk ids;
//! Rust opens the repository, recomputes the diff and applies only what still matches.

use tauri::State;

use crate::agent::store as agent_store;
use crate::agent::types::AgentChangeSet;
use crate::review::diff::{parse_unified, FileDiff};
use crate::review::git::{self, RepoStatus};
use crate::review::DiscardResult;
use crate::state::AppState;
use crate::AppError;

#[tauri::command(async)]
pub fn review_status(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<RepoStatus, AppError> {
    git::status(&*state.scope(&workspace_id)?)
}

/// One file's diff: `staged` is the index against HEAD, otherwise the working tree against
/// the index.
#[tauri::command(async)]
pub fn review_diff(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
    staged: bool,
) -> Result<FileDiff, AppError> {
    git::diff(&*state.scope(&workspace_id)?, &path, staged)
}

/// Accepts a change into the index: the whole file, or the hunk with this id.
#[tauri::command(async)]
pub fn review_stage(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
    hunk_id: Option<String>,
) -> Result<(), AppError> {
    git::stage(&*state.scope(&workspace_id)?, &path, hunk_id.as_deref())
}

#[tauri::command(async)]
pub fn review_unstage(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
    hunk_id: Option<String>,
) -> Result<(), AppError> {
    git::unstage(&*state.scope(&workspace_id)?, &path, hunk_id.as_deref())
}

/// Rejects an unstaged change: the file (or hunk) goes back to its staged version, with a
/// backup for undo; an untracked file goes to the trash.
#[tauri::command(async)]
pub fn review_discard(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
    hunk_id: Option<String>,
) -> Result<DiscardResult, AppError> {
    let scope = state.scope(&workspace_id)?;
    state
        .review
        .discard(&workspace_id, &scope, &path, hunk_id.as_deref())
}

/// Returns the restored path.
#[tauri::command(async)]
pub fn review_undo_discard(
    state: State<'_, AppState>,
    workspace_id: String,
    undo_id: String,
) -> Result<String, AppError> {
    let scope = state.scope(&workspace_id)?;
    state.review.undo_discard(&workspace_id, &scope, &undo_id)
}

#[tauri::command(async)]
pub fn review_agent_changes(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<Vec<AgentChangeSet>, AppError> {
    state.scope(&workspace_id)?;
    agent_store::list_change_sets(&*state.db()?, &workspace_id)
}

/// The diff of one recorded agent edit, as the user approved it.
#[tauri::command(async)]
pub fn review_agent_diff(
    state: State<'_, AppState>,
    workspace_id: String,
    change_id: String,
) -> Result<FileDiff, AppError> {
    state.scope(&workspace_id)?;
    let (path, patch) = agent_store::get_change(&*state.db()?, &workspace_id, &change_id)?;
    let mut diff = parse_unified(&path, &patch);
    if patch.is_empty() {
        diff.too_large = true;
    }
    Ok(diff)
}
