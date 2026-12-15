//! The user's command permission policy, stored in the `settings` table.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::classify::Risk;
use crate::AppError;

const KEY: &str = "exec.policy";
pub const MIN_TIMEOUT_SECS: u64 = 1;
pub const MAX_TIMEOUT_SECS: u64 = 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReadOnlyMode {
    /// Read-only commands still wait for approval (default).
    Ask,
    /// Read-only commands start immediately; everything else still asks.
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecPolicy {
    pub read_only: ReadOnlyMode,
    pub default_timeout_secs: u64,
}

impl Default for ExecPolicy {
    fn default() -> Self {
        Self {
            read_only: ReadOnlyMode::Ask,
            default_timeout_secs: 120,
        }
    }
}

/// What happens to a request before any user input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    RunNow,
    Ask,
    Deny,
}

/// The single place that maps a classification to a gate. Only `Read` can ever skip approval.
pub fn gate(risk: Risk, policy: &ExecPolicy) -> Gate {
    match risk {
        Risk::Blocked => Gate::Deny,
        Risk::Read if policy.read_only == ReadOnlyMode::Auto => Gate::RunNow,
        _ => Gate::Ask,
    }
}

pub fn clamp_timeout(secs: u64) -> u64 {
    secs.clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS)
}

pub fn load(conn: &Connection) -> Result<ExecPolicy, AppError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub fn save(conn: &Connection, policy: &ExecPolicy) -> Result<ExecPolicy, AppError> {
    let policy = ExecPolicy {
        default_timeout_secs: clamp_timeout(policy.default_timeout_secs),
        ..*policy
    };
    let json = serde_json::to_string(&policy).map_err(|e| AppError::Internal(e.to_string()))?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![KEY, json],
    )?;
    Ok(policy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_read_can_skip_approval() {
        let auto = ExecPolicy {
            read_only: ReadOnlyMode::Auto,
            ..Default::default()
        };
        let ask = ExecPolicy::default();
        assert_eq!(gate(Risk::Read, &auto), Gate::RunNow);
        assert_eq!(gate(Risk::Read, &ask), Gate::Ask);
        for risk in [Risk::Write, Risk::Network, Risk::Destructive] {
            assert_eq!(gate(risk, &auto), Gate::Ask, "{risk:?}");
            assert_eq!(gate(risk, &ask), Gate::Ask, "{risk:?}");
        }
        assert_eq!(gate(Risk::Blocked, &auto), Gate::Deny);
    }

    #[test]
    fn persists_and_clamps() {
        let conn = crate::db::open_in_memory().unwrap();
        assert_eq!(load(&conn).unwrap(), ExecPolicy::default());
        let saved = save(
            &conn,
            &ExecPolicy {
                read_only: ReadOnlyMode::Auto,
                default_timeout_secs: 999_999,
            },
        )
        .unwrap();
        assert_eq!(saved.default_timeout_secs, MAX_TIMEOUT_SECS);
        assert_eq!(load(&conn).unwrap(), saved);
    }
}
