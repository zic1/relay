//! Agent sessions and the record of what was decided in them (migration 6). The transcript
//! itself lives in the engine's own data directory; Relay keeps what it needs to list
//! sessions and to account for every decision.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::types::{AgentAction, AgentChangeFile, AgentChangeSet, AgentSession, FileChange};
use crate::providers::types::ModelRef;
use crate::AppError;

const COLUMNS: &str = "id, workspace_id, title, provider_id, model_id, created_at, updated_at";

fn from_row(row: &Row<'_>) -> rusqlite::Result<AgentSession> {
    Ok(AgentSession {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        title: row.get(2)?,
        model: ModelRef {
            provider_id: row.get(3)?,
            model_id: row.get(4)?,
        },
        busy: false,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

pub fn insert_session(conn: &Connection, s: &AgentSession) -> Result<(), AppError> {
    conn.execute(
        &format!("INSERT INTO agent_sessions ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"),
        params![
            s.id,
            s.workspace_id,
            s.title,
            s.model.provider_id,
            s.model.model_id,
            s.created_at,
            s.updated_at
        ],
    )?;
    Ok(())
}

pub fn list_sessions(conn: &Connection, workspace_id: &str) -> Result<Vec<AgentSession>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM agent_sessions WHERE workspace_id = ?1 ORDER BY updated_at DESC"
    ))?;
    let rows = stmt.query_map([workspace_id], from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_session(conn: &Connection, id: &str) -> Result<AgentSession, AppError> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM agent_sessions WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("agent session {id}")))
}

pub fn touch(conn: &Connection, id: &str, now: &str) -> Result<(), AppError> {
    conn.execute(
        "UPDATE agent_sessions SET updated_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    Ok(())
}

pub fn set_title(conn: &Connection, id: &str, title: &str) -> Result<(), AppError> {
    conn.execute(
        "UPDATE agent_sessions SET title = ?2 WHERE id = ?1",
        params![id, title],
    )?;
    Ok(())
}

pub fn set_model(conn: &Connection, id: &str, model: &ModelRef) -> Result<(), AppError> {
    conn.execute(
        "UPDATE agent_sessions SET provider_id = ?2, model_id = ?3 WHERE id = ?1",
        params![id, model.provider_id, model.model_id],
    )?;
    Ok(())
}

/// Removes the session from the list. Its action record is kept (it is the audit trail).
pub fn delete_session(conn: &Connection, id: &str) -> Result<(), AppError> {
    conn.execute("DELETE FROM agent_sessions WHERE id = ?1", [id])?;
    Ok(())
}

pub fn insert_action(
    conn: &Connection,
    a: &AgentAction,
    workspace_id: &str,
) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO agent_actions (id, session_id, workspace_id, kind, detail, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![a.id, a.session_id, workspace_id, a.kind, a.detail, a.at],
    )?;
    Ok(())
}

pub fn list_actions(conn: &Connection, session_id: &str) -> Result<Vec<AgentAction>, AppError> {
    let mut stmt =
        conn.prepare("SELECT id, session_id, kind, detail, at FROM agent_actions WHERE session_id = ?1 ORDER BY at, rowid")?;
    let rows = stmt.query_map([session_id], |r| {
        Ok(AgentAction {
            id: r.get(0)?,
            session_id: r.get(1)?,
            kind: r.get(2)?,
            detail: r.get(3)?,
            at: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Longest prompt kept with a turn.
const MAX_PROMPT_CHARS: usize = 2_000;
/// Longest diff kept for one file edit.
const MAX_PATCH_BYTES: usize = 1024 * 1024;
/// Change sets listed for review, newest first.
const MAX_CHANGE_SETS: usize = 200;

pub fn insert_turn(
    conn: &Connection,
    id: &str,
    session_id: &str,
    workspace_id: &str,
    prompt: &str,
    at: &str,
) -> Result<(), AppError> {
    let prompt: String = prompt.chars().take(MAX_PROMPT_CHARS).collect();
    conn.execute(
        "INSERT INTO agent_turns (id, session_id, workspace_id, prompt, at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, session_id, workspace_id, prompt, at],
    )?;
    Ok(())
}

pub fn latest_turn(conn: &Connection, session_id: &str) -> Result<Option<String>, AppError> {
    Ok(conn
        .query_row(
            "SELECT id FROM agent_turns WHERE session_id = ?1 ORDER BY at DESC, rowid DESC LIMIT 1",
            [session_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// Records an edit the user approved, under the session's current turn.
pub fn insert_change(
    conn: &Connection,
    session_id: &str,
    workspace_id: &str,
    change: &FileChange,
    at: &str,
) -> Result<(), AppError> {
    let turn = latest_turn(conn, session_id)?;
    let patch = if change.patch.len() > MAX_PATCH_BYTES {
        ""
    } else {
        change.patch.as_str()
    };
    conn.execute(
        "INSERT INTO agent_changes (id, turn_id, session_id, workspace_id, path, status, patch, additions, deletions, at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            uuid::Uuid::new_v4().to_string(),
            turn,
            session_id,
            workspace_id,
            change.path,
            change.status,
            patch,
            change.additions,
            change.deletions,
            at
        ],
    )?;
    Ok(())
}

/// The workspace's approved agent edits grouped by turn, newest turn first.
pub fn list_change_sets(
    conn: &Connection,
    workspace_id: &str,
) -> Result<Vec<AgentChangeSet>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.turn_id, c.session_id, c.path, c.status, c.additions, c.deletions, c.at,
                t.prompt, t.at, s.title
         FROM agent_changes c
         LEFT JOIN agent_turns t ON t.id = c.turn_id
         LEFT JOIN agent_sessions s ON s.id = c.session_id
         WHERE c.workspace_id = ?1
         ORDER BY COALESCE(t.at, c.at) DESC, c.at, c.rowid",
    )?;
    let rows = stmt.query_map([workspace_id], |r| {
        Ok((
            AgentChangeFile {
                id: r.get(0)?,
                path: r.get(3)?,
                status: r.get(4)?,
                additions: r.get(5)?,
                deletions: r.get(6)?,
                at: r.get(7)?,
            },
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?,
            r.get::<_, Option<String>>(10)?,
        ))
    })?;
    let mut sets: Vec<AgentChangeSet> = Vec::new();
    for row in rows {
        let (file, turn_id, session_id, prompt, turn_at, title) = row?;
        let same = sets
            .last()
            .is_some_and(|s| s.session_id == session_id && s.turn_id == turn_id);
        if !same {
            if sets.len() >= MAX_CHANGE_SETS {
                break;
            }
            sets.push(AgentChangeSet {
                turn_id,
                session_id,
                session_title: title,
                prompt,
                at: turn_at.unwrap_or_else(|| file.at.clone()),
                files: Vec::new(),
            });
        }
        if let Some(set) = sets.last_mut() {
            set.files.push(file);
        }
    }
    Ok(sets)
}

/// One recorded edit's path and diff, if it belongs to the workspace.
pub fn get_change(
    conn: &Connection,
    workspace_id: &str,
    id: &str,
) -> Result<(String, String), AppError> {
    conn.query_row(
        "SELECT path, patch FROM agent_changes WHERE id = ?1 AND workspace_id = ?2",
        params![id, workspace_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound("This agent change isn't recorded.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_and_actions_round_trip() {
        let conn = crate::db::open_in_memory().unwrap();
        let s = AgentSession {
            id: "ses_1".into(),
            workspace_id: "ws".into(),
            title: "New session".into(),
            model: ModelRef {
                provider_id: "p".into(),
                model_id: "m".into(),
            },
            busy: false,
            created_at: "2026-12-15T10:00:00Z".into(),
            updated_at: "2026-12-15T10:00:00Z".into(),
        };
        insert_session(&conn, &s).unwrap();
        set_title(&conn, "ses_1", "Fix the tests").unwrap();
        set_model(
            &conn,
            "ses_1",
            &ModelRef {
                provider_id: "p".into(),
                model_id: "m2".into(),
            },
        )
        .unwrap();
        let got = get_session(&conn, "ses_1").unwrap();
        assert_eq!(got.title, "Fix the tests");
        assert_eq!(got.model.model_id, "m2");
        assert_eq!(list_sessions(&conn, "ws").unwrap().len(), 1);

        let a = AgentAction {
            id: "a1".into(),
            session_id: "ses_1".into(),
            kind: "permission-granted".into(),
            detail: "Edit src/a.rs".into(),
            at: "2026-12-15T10:01:00Z".into(),
        };
        insert_action(&conn, &a, "ws").unwrap();
        delete_session(&conn, "ses_1").unwrap();
        assert!(get_session(&conn, "ses_1").is_err());
        // The record outlives the session.
        assert_eq!(
            list_actions(&conn, "ses_1").unwrap()[0].detail,
            "Edit src/a.rs"
        );
    }

    fn change(path: &str, patch: &str) -> FileChange {
        FileChange {
            path: path.into(),
            status: "modified".into(),
            patch: patch.into(),
            additions: 1,
            deletions: 1,
        }
    }

    #[test]
    fn approved_edits_are_grouped_by_turn_newest_first() {
        let conn = crate::db::open_in_memory().unwrap();
        // An edit from before turns were recorded still shows, in its own group.
        insert_change(
            &conn,
            "ses_1",
            "ws",
            &change("old.rs", "@@ -1 +1 @@\n-a\n+b\n"),
            "2026-12-15T09:00:00Z",
        )
        .unwrap();
        insert_turn(
            &conn,
            "t1",
            "ses_1",
            "ws",
            "Fix the tests",
            "2026-12-15T10:00:00Z",
        )
        .unwrap();
        insert_change(
            &conn,
            "ses_1",
            "ws",
            &change("a.rs", "@@ -1 +1 @@\n-a\n+b\n"),
            "2026-12-15T10:01:00Z",
        )
        .unwrap();
        insert_change(
            &conn,
            "ses_1",
            "ws",
            &change("b.rs", "p"),
            "2026-12-15T10:02:00Z",
        )
        .unwrap();
        insert_turn(
            &conn,
            "t2",
            "ses_1",
            "ws",
            &"x".repeat(5_000),
            "2026-12-15T11:00:00Z",
        )
        .unwrap();
        insert_change(
            &conn,
            "ses_1",
            "ws",
            &change("c.rs", "p"),
            "2026-12-15T11:01:00Z",
        )
        .unwrap();
        // Another workspace's edits never show.
        insert_change(
            &conn,
            "ses_9",
            "other",
            &change("z.rs", "p"),
            "2026-12-15T12:00:00Z",
        )
        .unwrap();

        let sets = list_change_sets(&conn, "ws").unwrap();
        let shape: Vec<(Option<&str>, Vec<&str>)> = sets
            .iter()
            .map(|s| {
                (
                    s.turn_id.as_deref(),
                    s.files.iter().map(|f| f.path.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            vec![
                (Some("t2"), vec!["c.rs"]),
                (Some("t1"), vec!["a.rs", "b.rs"]),
                (None, vec!["old.rs"]),
            ]
        );
        assert_eq!(sets[1].prompt.as_deref(), Some("Fix the tests"));
        assert_eq!(
            sets[0].prompt.as_ref().map(|p| p.chars().count()),
            Some(2_000)
        );
        assert_eq!(sets[2].session_title, None, "the session row doesn't exist");

        let id = &sets[1].files[0].id;
        let (path, patch) = get_change(&conn, "ws", id).unwrap();
        assert_eq!((path.as_str(), patch.starts_with("@@")), ("a.rs", true));
        assert!(
            get_change(&conn, "other", id).is_err(),
            "scoped to the workspace"
        );
    }
}
