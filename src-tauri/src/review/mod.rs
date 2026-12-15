//! Change review (M8, ADR-0011): the Git working tree file by file and hunk by hunk, and the
//! edits agents made, grouped by the prompt that led to them.

pub mod diff;
pub mod git;

use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;

use crate::workspace::fs_ops;
use crate::workspace::scope::Scope;
use crate::AppError;

/// Discards kept for undo, across workspaces.
const MAX_BACKUPS: usize = 30;

/// What `review_discard` did.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DiscardResult {
    /// The file was put back to its staged version; `undo` restores what was there.
    #[serde(rename_all = "camelCase")]
    Restored { undo_id: String },
    /// An untracked file went to the Recycle Bin / Trash.
    Trashed,
}

struct Backup {
    id: String,
    workspace_id: String,
    path: String,
    /// The file before the discard (`None`: it didn't exist).
    before: Option<Vec<u8>>,
    /// The file right after it, so undo only runs if nothing changed it since.
    after: Option<Vec<u8>>,
}

/// Holds the undo backups of discards. Git work itself is stateless (`git` module).
#[derive(Default)]
pub struct ReviewService {
    backups: Mutex<VecDeque<Backup>>,
}

fn read_bytes(scope: &Scope, path: &str) -> Result<Option<Vec<u8>>, AppError> {
    let abs = scope.resolve(path)?;
    match std::fs::read(&abs) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

impl ReviewService {
    pub fn new() -> Self {
        Self::default()
    }

    /// Discards unstaged changes to a file, or one hunk of them. Tracked files keep a backup
    /// for undo; an untracked file (whole file only) goes to the trash.
    pub fn discard(
        &self,
        workspace_id: &str,
        scope: &Scope,
        path: &str,
        hunk_id: Option<&str>,
    ) -> Result<DiscardResult, AppError> {
        if git::is_untracked(scope, path)? {
            if hunk_id.is_some() {
                return Err(AppError::InvalidInput(
                    "This file isn't tracked by Git yet; discard the whole file instead.".into(),
                ));
            }
            fs_ops::delete_to_trash(scope, path)?;
            return Ok(DiscardResult::Trashed);
        }
        let before = read_bytes(scope, path)?;
        git::discard_tracked(scope, path, hunk_id)?;
        let after = read_bytes(scope, path)?;
        let id = uuid::Uuid::new_v4().to_string();
        let mut backups = self
            .backups
            .lock()
            .map_err(|_| AppError::Internal("review state poisoned".into()))?;
        backups.push_back(Backup {
            id: id.clone(),
            workspace_id: workspace_id.to_string(),
            path: path.to_string(),
            before,
            after,
        });
        while backups.len() > MAX_BACKUPS {
            backups.pop_front();
        }
        Ok(DiscardResult::Restored { undo_id: id })
    }

    /// Puts back what a discard removed, if the file is still exactly as the discard left it.
    pub fn undo_discard(
        &self,
        workspace_id: &str,
        scope: &Scope,
        undo_id: &str,
    ) -> Result<String, AppError> {
        let mut backups = self
            .backups
            .lock()
            .map_err(|_| AppError::Internal("review state poisoned".into()))?;
        let pos = backups
            .iter()
            .position(|b| b.id == undo_id && b.workspace_id == workspace_id)
            .ok_or_else(|| AppError::NotFound("There's nothing to undo any more.".into()))?;
        let b = &backups[pos];
        if read_bytes(scope, &b.path)? != b.after {
            return Err(AppError::Conflict(format!(
                "{} changed after the discard, so Relay won't overwrite it.",
                b.path
            )));
        }
        match &b.before {
            Some(bytes) => fs_ops::write_bytes(scope, &b.path, bytes)?,
            None => fs_ops::delete_to_trash(scope, &b.path)?,
        }
        let path = b.path.clone();
        backups.remove(pos);
        Ok(path)
    }

    /// Forgets a closed workspace's backups.
    pub fn close_workspace(&self, workspace_id: &str) {
        if let Ok(mut b) = self.backups.lock() {
            b.retain(|b| b.workspace_id != workspace_id);
        }
    }
}

#[cfg(test)]
mod tests;
