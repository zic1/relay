//! M9 settings that aren't owned by another module (ADR-0012): appearance, the token usage
//! log and storage housekeeping. Command rules live with the command policy in `exec`.

pub mod appearance;
pub mod storage;
pub mod usage;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};

use crate::AppError;

pub(crate) fn load_json<T: DeserializeOwned + Default>(
    conn: &Connection,
    key: &str,
) -> Result<T, AppError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub(crate) fn save_json<T: Serialize>(
    conn: &Connection,
    key: &str,
    value: &T,
) -> Result<(), AppError> {
    let json = serde_json::to_string(value).map_err(|e| AppError::Internal(e.to_string()))?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, json],
    )?;
    Ok(())
}
