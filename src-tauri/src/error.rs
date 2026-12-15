use serde::Serialize;
use std::io::ErrorKind;

/// Error type returned by every IPC command.
///
/// Serialized as `{ "kind": "...", "message": "..." }` so the WebView can branch on `kind`
/// (mirrored in `src/core/ipc/errors.ts`). Messages must never contain secrets.
#[derive(Debug, thiserror::Error, Serialize)]
#[serde(tag = "kind", content = "message", rename_all = "kebab-case")]
pub enum AppError {
    #[error("path is outside the workspace: {0}")]
    OutOfScope(String),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("protected path: {0}")]
    Protected(String),
    #[error("workspace is not open: {0}")]
    WorkspaceNotOpen(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("already exists: {0}")]
    AlreadyExists(String),
    /// The file changed on disk since the caller last read it.
    #[error("conflict: {0}")]
    Conflict(String),
    /// The command line can't be run as given (shell syntax, unclosed quote…).
    #[error("invalid command: {0}")]
    InvalidCommand(String),
    /// A form value the backend refuses (bad URL, empty name…).
    #[error("{0}")]
    InvalidInput(String),
    /// The OS credential store failed (locked keychain, no Secret Service…).
    #[error("credential store: {0}")]
    CredentialStore(String),
    /// A model provider request failed. The message is redacted.
    #[error("{0}")]
    Provider(String),
    #[error("i/o error: {0}")]
    Io(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        match err.kind() {
            ErrorKind::NotFound => AppError::NotFound(err.to_string()),
            ErrorKind::AlreadyExists => AppError::AlreadyExists(err.to_string()),
            _ => AppError::Io(err.to_string()),
        }
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        AppError::Database(err.to_string())
    }
}

impl From<tauri::Error> for AppError {
    fn from(err: tauri::Error) -> Self {
        AppError::Internal(err.to_string())
    }
}
