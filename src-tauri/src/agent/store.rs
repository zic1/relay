//! Agent sessions and the record of what was decided in them (migration 6). The transcript
//! itself lives in the engine's own data directory; Relay keeps what it needs to list
//! sessions and to account for every decision.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::types::{AgentAction, AgentSession};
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
}
