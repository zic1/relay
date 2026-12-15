use serde::{Deserialize, Serialize};

use super::classify::Risk;

/// Who asked for the command. IPC requests are always `User`; the agent engine will use `Agent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    User,
    Agent,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::User => "user",
            Origin::Agent => "agent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Decision {
    /// Waiting for the user.
    Pending,
    /// Allowed by policy without asking (read-only commands when configured).
    AutoApproved,
    Approved,
    Rejected,
    /// Never allowed (blocked classification).
    Denied,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Pending => "pending",
            Decision::AutoApproved => "auto-approved",
            Decision::Approved => "approved",
            Decision::Rejected => "rejected",
            Decision::Denied => "denied",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "auto-approved" => Decision::AutoApproved,
            "approved" => Decision::Approved,
            "rejected" => Decision::Rejected,
            "denied" => Decision::Denied,
            _ => Decision::Pending,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RunStatus {
    AwaitingApproval,
    Blocked,
    Rejected,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    TimedOut,
    /// Could not start (program not found, invalid arguments…).
    Error,
    /// Relay closed while it was pending or running.
    Interrupted,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::AwaitingApproval => "awaiting-approval",
            RunStatus::Blocked => "blocked",
            RunStatus::Rejected => "rejected",
            RunStatus::Running => "running",
            RunStatus::Succeeded => "succeeded",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
            RunStatus::TimedOut => "timed-out",
            RunStatus::Error => "error",
            RunStatus::Interrupted => "interrupted",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "awaiting-approval" => RunStatus::AwaitingApproval,
            "blocked" => RunStatus::Blocked,
            "rejected" => RunStatus::Rejected,
            "running" => RunStatus::Running,
            "succeeded" => RunStatus::Succeeded,
            "failed" => RunStatus::Failed,
            "cancelled" => RunStatus::Cancelled,
            "timed-out" => RunStatus::TimedOut,
            "error" => RunStatus::Error,
            _ => RunStatus::Interrupted,
        }
    }
    pub fn is_finished(self) -> bool {
        !matches!(self, RunStatus::AwaitingApproval | RunStatus::Running)
    }
}

pub fn risk_from_str(s: &str) -> Risk {
    match s {
        "read" => Risk::Read,
        "write" => Risk::Write,
        "network" => Risk::Network,
        "destructive" => Risk::Destructive,
        _ => Risk::Blocked,
    }
}

/// One command request and its lifecycle, as shown in the UI and stored in the audit log.
/// `command` and `args` are redacted copies; the real argv only lives in memory.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandRun {
    pub id: String,
    pub workspace_id: String,
    pub workspace_name: String,
    pub origin: Origin,
    /// The agent session that asked for it (agent commands only).
    pub session_id: Option<String>,
    pub command: String,
    pub program: String,
    pub args: Vec<String>,
    /// Workspace-relative working directory ("" = workspace root).
    pub cwd: String,
    pub risk: Risk,
    pub summary: String,
    pub reasons: Vec<String>,
    pub decision: Decision,
    pub status: RunStatus,
    pub exit_code: Option<i32>,
    pub error: Option<String>,
    pub timeout_secs: u64,
    pub requested_at: String,
    pub decided_at: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub output_truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    Stdout,
    Stderr,
    /// Messages from Relay itself (e.g. "Timed out after 120 s").
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputChunk {
    pub stream: Stream,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDetail {
    pub run: CommandRun,
    pub output: Vec<OutputChunk>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputEvent {
    pub id: String,
    pub stream: Stream,
    pub text: String,
}
