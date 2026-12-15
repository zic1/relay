//! The list of workspaces the user has approved by picking them in the native
//! folder dialog. Only these roots can ever be opened.

use std::path::Path;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::AppError;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub is_git_repo: bool,
    /// The folder still exists on disk.
    pub available: bool,
    pub last_opened_at: String,
}

fn from_row(id: String, name: String, root_path: String, last_opened_at: String) -> Workspace {
    let root = Path::new(&root_path);
    Workspace {
        is_git_repo: root.join(".git").exists(),
        available: root.is_dir(),
        id,
        name,
        root_path,
        last_opened_at,
    }
}

/// Inserts the canonical root, or refreshes `last_opened_at` if it is already approved.
pub fn upsert(conn: &Connection, canonical_root: &Path) -> Result<Workspace, AppError> {
    let root_path = canonical_root.to_string_lossy().into_owned();
    let name = canonical_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root_path.clone());
    let now = Utc::now().to_rfc3339();
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE root_path = ?1",
            [&root_path],
            |r| r.get(0),
        )
        .optional()?;
    let id = match existing {
        Some(id) => {
            conn.execute(
                "UPDATE workspaces SET last_opened_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            id
        }
        None => {
            let id = uuid::Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO workspaces (id, name, root_path, last_opened_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, name, root_path, now],
            )?;
            id
        }
    };
    get(conn, &id)
}

pub fn get(conn: &Connection, id: &str) -> Result<Workspace, AppError> {
    conn.query_row(
        "SELECT id, name, root_path, last_opened_at FROM workspaces WHERE id = ?1",
        [id],
        |r| Ok(from_row(r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("workspace {id}")))
}

pub fn touch(conn: &Connection, id: &str) -> Result<(), AppError> {
    conn.execute(
        "UPDATE workspaces SET last_opened_at = ?1 WHERE id = ?2",
        params![Utc::now().to_rfc3339(), id],
    )?;
    Ok(())
}

pub fn list_recent(conn: &Connection) -> Result<Vec<Workspace>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, root_path, last_opened_at FROM workspaces ORDER BY last_opened_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(from_row(r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Removes the approval. Does not touch any files.
pub fn forget(conn: &Connection, id: &str) -> Result<(), AppError> {
    conn.execute("DELETE FROM workspaces WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_is_idempotent_per_root() {
        let conn = crate::db::open_in_memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let a = upsert(&conn, &root).unwrap();
        let b = upsert(&conn, &root).unwrap();
        assert_eq!(a.id, b.id);
        assert!(a.available);
        assert_eq!(list_recent(&conn).unwrap().len(), 1);
        forget(&conn, &a.id).unwrap();
        assert!(matches!(get(&conn, &a.id), Err(AppError::NotFound(_))));
    }
}
