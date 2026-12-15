//! Watches an open workspace and emits debounced change notifications.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{new_debouncer, DebounceEventResult, Debouncer, RecommendedCache};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use super::scope::Scope;
use crate::AppError;

pub const FS_CHANGED_EVENT: &str = "workspace-fs-changed";
/// The repository's index, HEAD or refs changed (`git add`, commit, checkout...).
pub const GIT_CHANGED_EVENT: &str = "workspace-git-changed";

pub type WorkspaceWatcher = Debouncer<RecommendedWatcher, RecommendedCache>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FsChanged {
    workspace_id: String,
    /// Workspace paths that were created, modified, removed or renamed.
    paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GitChanged {
    workspace_id: String,
}

/// Paths inside `.git` that change what Review shows (not objects, logs or lock files).
fn is_git_state(rel: &str) -> bool {
    let Some(inner) = rel.strip_prefix(".git/") else {
        return false;
    };
    inner == "index" || inner == "HEAD" || inner == "MERGE_HEAD" || inner.starts_with("refs/")
}

pub fn start(
    app: AppHandle,
    workspace_id: String,
    scope: Arc<Scope>,
) -> Result<WorkspaceWatcher, AppError> {
    let root = scope.root().to_path_buf();
    let mut debouncer = new_debouncer(
        Duration::from_millis(250),
        None,
        move |result: DebounceEventResult| {
            let Ok(events) = result else { return };
            let git_changed = events
                .iter()
                .flat_map(|e| e.paths.iter())
                .filter_map(|p| scope.to_relative(p))
                .any(|rel| is_git_state(&rel));
            if git_changed {
                let _ = app.emit(
                    GIT_CHANGED_EVENT,
                    GitChanged {
                        workspace_id: workspace_id.clone(),
                    },
                );
            }
            let paths: BTreeSet<String> = events
                .iter()
                .flat_map(|e| e.paths.iter())
                .filter_map(|p| scope.to_relative(p))
                .filter(|rel| !rel.is_empty())
                .filter(|rel| !rel.split('/').any(|s| s.eq_ignore_ascii_case(".git")))
                .filter(|rel| !rel.ends_with(".tmp") || !rel.contains(".relay-"))
                .collect();
            if paths.is_empty() {
                return;
            }
            let _ = app.emit(
                FS_CHANGED_EVENT,
                FsChanged {
                    workspace_id: workspace_id.clone(),
                    paths: paths.into_iter().collect(),
                },
            );
        },
    )
    .map_err(|e| AppError::Internal(format!("could not start file watcher: {e}")))?;
    debouncer
        .watch(&root, RecursiveMode::Recursive)
        .map_err(|e| AppError::Internal(format!("could not watch workspace: {e}")))?;
    Ok(debouncer)
}
