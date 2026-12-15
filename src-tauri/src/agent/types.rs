//! Types shared with the WebView (`src/core/agent/types.ts`). Everything the engine says is
//! normalized here; the WebView never sees OpenCode's own shapes.

use serde::Serialize;

use crate::exec::types::CommandRun;
use crate::providers::types::ModelRef;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum EngineStatus {
    /// The engine binary isn't there (run `npm run fetch:opencode`).
    Missing {
        message: String,
    },
    Stopped,
    Starting,
    Ready {
        version: String,
    },
    Crashed {
        error: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatusEvent {
    pub workspace_id: String,
    pub status: EngineStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub model: ModelRef,
    /// True while the agent is working on a request in this session.
    pub busy: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// One entry of a session's transcript, rebuilt from the engine's history.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "role", rename_all = "kebab-case")]
pub enum TranscriptItem {
    #[serde(rename_all = "camelCase")]
    User { id: String, text: String, at: i64 },
    #[serde(rename_all = "camelCase")]
    Assistant {
        id: String,
        model_id: Option<String>,
        parts: Vec<Part>,
        /// Set once the step ended; `None` while it is still being written.
        finish: Option<String>,
        at: i64,
    },
    /// The agent stopped working (end of a request).
    #[serde(rename_all = "camelCase")]
    Idle {
        id: String,
        outcome: String,
        at: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Part {
    Text {
        text: String,
    },
    Reasoning {
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    Tool {
        call_id: String,
        tool: String,
        /// One line describing the call (the command, the file, the URL...).
        summary: String,
        status: ToolStatus,
        output: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolStatus {
    Running,
    Completed,
    Failed,
}

/// Something the agent wants that Relay asks the user about.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PermissionRequest {
    #[serde(rename_all = "camelCase")]
    Edit {
        id: String,
        session_id: String,
        files: Vec<FileChange>,
    },
    #[serde(rename_all = "camelCase")]
    Read {
        id: String,
        session_id: String,
        paths: Vec<String>,
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    Web {
        id: String,
        session_id: String,
        action: String,
        targets: Vec<String>,
    },
    /// An engine action Relay doesn't know. Described as plainly as the request allows.
    #[serde(rename_all = "camelCase")]
    Other {
        id: String,
        session_id: String,
        action: String,
        targets: Vec<String>,
    },
}

impl PermissionRequest {
    pub fn session_id(&self) -> &str {
        match self {
            Self::Edit { session_id, .. }
            | Self::Read { session_id, .. }
            | Self::Web { session_id, .. }
            | Self::Other { session_id, .. } => session_id,
        }
    }
    /// One line for the action log.
    pub fn describe(&self) -> String {
        match self {
            Self::Edit { files, .. } => format!(
                "Edit {}",
                files
                    .iter()
                    .map(|f| f.path.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Read { paths, .. } => format!("Read {}", paths.join(", ")),
            Self::Web {
                action, targets, ..
            } => format!("{action}: {}", targets.join(", ")),
            Self::Other {
                action, targets, ..
            } => format!("{action}: {}", targets.join(", ")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    /// Workspace-relative path.
    pub path: String,
    /// added | modified | deleted (as the engine reported it).
    pub status: String,
    /// Unified diff of the change.
    pub patch: String,
    pub additions: u32,
    pub deletions: u32,
}

/// One approved agent edit of one file, as listed for review (the diff is fetched on demand).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentChangeFile {
    pub id: String,
    pub path: String,
    pub status: String,
    pub additions: u32,
    pub deletions: u32,
    pub at: String,
}

/// The edits approved during one turn (one prompt) of an agent session.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentChangeSet {
    /// `None` for edits recorded before turns were.
    pub turn_id: Option<String>,
    pub session_id: String,
    /// `None` when the session was deleted since.
    pub session_title: Option<String>,
    pub prompt: Option<String>,
    pub at: String,
    pub files: Vec<AgentChangeFile>,
}

/// Normalized, ordered events for one session.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum AgentEvent {
    TurnStarted,
    #[serde(rename_all = "camelCase")]
    TextDelta {
        message_id: String,
        ordinal: u32,
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    ReasoningDelta {
        message_id: String,
        ordinal: u32,
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    ToolStarted {
        message_id: String,
        call_id: String,
        tool: String,
        summary: String,
    },
    #[serde(rename_all = "camelCase")]
    ToolFinished {
        message_id: String,
        call_id: String,
        ok: bool,
        output: String,
    },
    PermissionRequested {
        request: PermissionRequest,
    },
    #[serde(rename_all = "camelCase")]
    PermissionResolved {
        request_id: String,
        approved: bool,
    },
    TurnFinished {
        outcome: TurnOutcome,
        error: Option<String>,
    },
    /// The session's title or model changed.
    SessionUpdated {
        session: AgentSession,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TurnOutcome {
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentEventEnvelope {
    pub session_id: String,
    pub workspace_id: String,
    pub event: AgentEvent,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAction {
    pub id: String,
    pub session_id: String,
    /// permission-granted | permission-denied | prompt | stopped | ...
    pub kind: String,
    /// Exact and human-readable (the files, the URL...). Never contains secrets.
    pub detail: String,
    pub at: String,
}

/// What `agent_session_log` returns: the decisions and the commands, both in order.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionLog {
    pub actions: Vec<AgentAction>,
    pub commands: Vec<CommandRun>,
}
