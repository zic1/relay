//! Persistent command history (`command_runs`). Rows are inserted when a request is made and
//! updated as it moves through its lifecycle; they are never deleted by Relay.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::types::{risk_from_str, CommandRun, Decision, OutputChunk, RunStatus};
use crate::AppError;

const COLUMNS: &str = "id, workspace_id, workspace_name, origin, command, program, args_json, cwd, risk, summary, \
    reasons_json, decision, status, exit_code, error, timeout_secs, requested_at, decided_at, started_at, \
    finished_at, output_truncated, session_id";

fn to_json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "[]".into())
}

pub fn insert(conn: &Connection, run: &CommandRun) -> Result<(), AppError> {
    conn.execute(
        &format!("INSERT INTO command_runs ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)"),
        params![
            run.id,
            run.workspace_id,
            run.workspace_name,
            run.origin.as_str(),
            run.command,
            run.program,
            to_json(&run.args),
            run.cwd,
            run.risk.as_str(),
            run.summary,
            to_json(&run.reasons),
            run.decision.as_str(),
            run.status.as_str(),
            run.exit_code,
            run.error,
            run.timeout_secs as i64,
            run.requested_at,
            run.decided_at,
            run.started_at,
            run.finished_at,
            run.output_truncated,
            run.session_id,
        ],
    )?;
    Ok(())
}

/// Writes the mutable lifecycle fields (decision, status, result, timestamps).
pub fn update(conn: &Connection, run: &CommandRun) -> Result<(), AppError> {
    conn.execute(
        "UPDATE command_runs SET decision = ?2, status = ?3, exit_code = ?4, error = ?5, decided_at = ?6,
            started_at = ?7, finished_at = ?8, output_truncated = ?9 WHERE id = ?1",
        params![
            run.id,
            run.decision.as_str(),
            run.status.as_str(),
            run.exit_code,
            run.error,
            run.decided_at,
            run.started_at,
            run.finished_at,
            run.output_truncated,
        ],
    )?;
    Ok(())
}

pub fn save_output(conn: &Connection, id: &str, output: &[OutputChunk]) -> Result<(), AppError> {
    conn.execute(
        "UPDATE command_runs SET output_json = ?2 WHERE id = ?1",
        params![id, to_json(&output)],
    )?;
    Ok(())
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<CommandRun> {
    let args: String = r.get("args_json")?;
    let reasons: String = r.get("reasons_json")?;
    let origin: String = r.get("origin")?;
    Ok(CommandRun {
        id: r.get("id")?,
        workspace_id: r.get("workspace_id")?,
        workspace_name: r.get("workspace_name")?,
        origin: if origin == "agent" {
            super::types::Origin::Agent
        } else {
            super::types::Origin::User
        },
        session_id: r.get("session_id")?,
        command: r.get("command")?,
        program: r.get("program")?,
        args: serde_json::from_str(&args).unwrap_or_default(),
        cwd: r.get("cwd")?,
        risk: risk_from_str(&r.get::<_, String>("risk")?),
        summary: r.get("summary")?,
        reasons: serde_json::from_str(&reasons).unwrap_or_default(),
        decision: Decision::parse(&r.get::<_, String>("decision")?),
        status: RunStatus::parse(&r.get::<_, String>("status")?),
        exit_code: r.get("exit_code")?,
        error: r.get("error")?,
        timeout_secs: r.get::<_, i64>("timeout_secs")?.max(0) as u64,
        requested_at: r.get("requested_at")?,
        decided_at: r.get("decided_at")?,
        started_at: r.get("started_at")?,
        finished_at: r.get("finished_at")?,
        output_truncated: r.get("output_truncated")?,
    })
}

pub fn get(conn: &Connection, id: &str) -> Result<(CommandRun, Vec<OutputChunk>), AppError> {
    let found = conn
        .query_row(
            &format!("SELECT {COLUMNS}, output_json FROM command_runs WHERE id = ?1"),
            params![id],
            |r| {
                let output: Option<String> = r.get("output_json")?;
                Ok((from_row(r)?, output))
            },
        )
        .optional()?;
    let (run, output) = found.ok_or_else(|| AppError::NotFound(format!("command {id}")))?;
    let output = output
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Ok((run, output))
}

/// Newest first. `before` is a `requested_at` cursor for paging.
#[cfg(test)]
pub fn list(
    conn: &Connection,
    workspace_id: Option<&str>,
    before: Option<&str>,
    limit: u32,
) -> Result<Vec<CommandRun>, AppError> {
    let limit = limit.clamp(1, 500) as i64;
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM command_runs
         WHERE (?1 IS NULL OR workspace_id = ?1) AND (?2 IS NULL OR requested_at < ?2)
         ORDER BY requested_at DESC LIMIT ?3"
    ))?;
    let rows = stmt.query_map(params![workspace_id, before, limit], from_row)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// An agent session's commands, oldest first (the action log).
pub fn list_for_session(conn: &Connection, session_id: &str) -> Result<Vec<CommandRun>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM command_runs WHERE session_id = ?1 ORDER BY requested_at"
    ))?;
    let rows = stmt.query_map(params![session_id], from_row)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Called at startup: anything left pending or running belonged to a previous run of Relay.
pub fn mark_interrupted(conn: &Connection) -> Result<usize, AppError> {
    Ok(conn.execute(
        "UPDATE command_runs SET status = 'interrupted',
            decision = CASE decision WHEN 'pending' THEN 'rejected' ELSE decision END
         WHERE status IN ('awaiting-approval', 'running')",
        [],
    )?)
}
