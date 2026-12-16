//! What Relay keeps on disk, and clearing the records that only grow. Conversations and agent
//! sessions are deleted where they are shown; here go the logs. Every clean-up is an explicit
//! user action, confirmed in the UI.

use std::path::Path;

use chrono::{Duration, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::AppError;

/// Stops a folder walk early on enormous trees; the size is then a lower bound.
const MAX_WALK_ENTRIES: usize = 200_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub conversations: u64,
    pub messages: u64,
    pub attachment_bytes: u64,
    pub agent_sessions: u64,
    pub agent_actions: u64,
    pub command_runs: u64,
    pub agent_changes: u64,
    pub usage_events: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    /// Where Relay keeps its data (shown so the user can find it; never written by the UI).
    pub data_dir: String,
    /// The database, including its write-ahead log.
    pub database_bytes: u64,
    /// The agent engine's working state (sessions, caches).
    pub engine_bytes: u64,
    pub counts: Counts,
}

fn count(conn: &Connection, sql: &str) -> Result<u64, AppError> {
    Ok(conn
        .query_row(sql, [], |r| r.get::<_, Option<i64>>(0))?
        .unwrap_or(0)
        .max(0) as u64)
}

fn file_len(path: &Path) -> u64 {
    std::fs::symlink_metadata(path)
        .map(|m| m.len())
        .unwrap_or(0)
}

/// Total size of the files under `dir`, without following links.
pub fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut seen = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            seen += 1;
            if seen > MAX_WALK_ENTRIES {
                return total;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file() {
                total += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    total
}

pub fn info(conn: &Connection, data_dir: &Path) -> Result<StorageInfo, AppError> {
    let db = data_dir.join("relay.db");
    let counts = Counts {
        conversations: count(conn, "SELECT COUNT(*) FROM conversations")?,
        messages: count(conn, "SELECT COUNT(*) FROM messages")?,
        attachment_bytes: count(
            conn,
            "SELECT SUM(LENGTH(CAST(text AS BLOB))) FROM message_attachments",
        )?,
        agent_sessions: count(conn, "SELECT COUNT(*) FROM agent_sessions")?,
        agent_actions: count(conn, "SELECT COUNT(*) FROM agent_actions")?,
        command_runs: count(conn, "SELECT COUNT(*) FROM command_runs")?,
        agent_changes: count(conn, "SELECT COUNT(*) FROM agent_changes")?,
        usage_events: count(conn, "SELECT COUNT(*) FROM usage_events")?,
    };
    Ok(StorageInfo {
        data_dir: data_dir.display().to_string(),
        database_bytes: file_len(&db) + file_len(&data_dir.join("relay.db-wal")),
        engine_bytes: dir_size(&data_dir.join("agent")),
        counts,
    })
}

/// What to clear. `older_than_days: None` clears everything of that kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum Cleanup {
    #[serde(rename_all = "camelCase")]
    CommandLog {
        older_than_days: Option<u32>,
    },
    #[serde(rename_all = "camelCase")]
    AgentChanges {
        older_than_days: Option<u32>,
    },
    Usage,
}

fn cutoff(older_than_days: Option<u32>) -> String {
    match older_than_days {
        // Every stored timestamp is before this.
        None => "9999".into(),
        Some(d) => (Utc::now() - Duration::days(i64::from(d))).to_rfc3339(),
    }
}

/// Returns how many records were removed.
pub fn clear(conn: &Connection, what: Cleanup) -> Result<u64, AppError> {
    Ok(match what {
        // Commands still waiting or running stay: they are live, and finish into the log.
        Cleanup::CommandLog { older_than_days } => conn.execute(
            "DELETE FROM command_runs
             WHERE requested_at < ?1 AND status NOT IN ('awaiting-approval', 'running')",
            params![cutoff(older_than_days)],
        )? as u64,
        Cleanup::AgentChanges { older_than_days } => {
            let c = cutoff(older_than_days);
            let n = conn.execute("DELETE FROM agent_changes WHERE at < ?1", params![c])? as u64;
            conn.execute(
                "DELETE FROM agent_turns WHERE at < ?1
                 AND id NOT IN (SELECT turn_id FROM agent_changes WHERE turn_id IS NOT NULL)",
                params![c],
            )?;
            n
        }
        Cleanup::Usage => super::usage::clear(conn)?,
    })
}

/// Gives the space of deleted records back to the file system.
pub fn compact(conn: &Connection) -> Result<(), AppError> {
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(conn: &Connection, id: &str, status: &str, at: &str) {
        conn.execute(
            "INSERT INTO command_runs (id, workspace_id, workspace_name, origin, command, program, args_json,
                 cwd, risk, summary, reasons_json, decision, status, timeout_secs, requested_at)
             VALUES (?1, 'ws', 'w', 'agent', 'ls', 'ls', '[]', '', 'read', '', '[]', 'approved', ?2, 60, ?3)",
            params![id, status, at],
        )
        .unwrap();
    }

    #[test]
    fn clears_old_finished_commands_but_never_live_ones() {
        let conn = crate::db::open_in_memory().unwrap();
        let old = (Utc::now() - Duration::days(100)).to_rfc3339();
        let new = Utc::now().to_rfc3339();
        run(&conn, "a", "succeeded", &old);
        run(&conn, "b", "awaiting-approval", &old);
        run(&conn, "c", "running", &old);
        run(&conn, "d", "failed", &new);
        let n = clear(
            &conn,
            Cleanup::CommandLog {
                older_than_days: Some(30),
            },
        )
        .unwrap();
        assert_eq!(n, 1);
        let n = clear(
            &conn,
            Cleanup::CommandLog {
                older_than_days: None,
            },
        )
        .unwrap();
        assert_eq!(n, 1);
        assert_eq!(
            count(&conn, "SELECT COUNT(*) FROM command_runs").unwrap(),
            2,
            "live runs stay"
        );
    }

    #[test]
    fn clears_agent_changes_and_their_empty_turns() {
        let conn = crate::db::open_in_memory().unwrap();
        let old = (Utc::now() - Duration::days(100)).to_rfc3339();
        crate::agent::store::insert_turn(&conn, "t1", "s", "ws", "old prompt", &old).unwrap();
        let change = crate::agent::types::FileChange {
            path: "a.rs".into(),
            status: "modified".into(),
            patch: String::new(),
            additions: 1,
            deletions: 0,
        };
        crate::agent::store::insert_change(&conn, "s", "ws", &change, &old).unwrap();
        assert_eq!(
            clear(
                &conn,
                Cleanup::AgentChanges {
                    older_than_days: Some(30)
                }
            )
            .unwrap(),
            1
        );
        assert_eq!(count(&conn, "SELECT COUNT(*) FROM agent_turns").unwrap(), 0);
    }

    #[test]
    fn reports_sizes_and_counts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("agent").join("x")).unwrap();
        std::fs::write(dir.path().join("agent").join("x").join("f"), [0u8; 1000]).unwrap();
        std::fs::write(dir.path().join("relay.db"), [0u8; 10]).unwrap();
        let conn = crate::db::open_in_memory().unwrap();
        let info = info(&conn, dir.path()).unwrap();
        assert_eq!((info.engine_bytes, info.database_bytes), (1000, 10));
        assert_eq!(info.counts, Counts::default());
        compact(&conn).unwrap();
    }
}
