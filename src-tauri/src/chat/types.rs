use serde::Serialize;

use crate::providers::chat::{StopReason, TokenUsage};
use crate::providers::types::{ModelRef, ProviderError};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    /// The model new answers come from. `None` until the user picks one.
    pub model: Option<ModelRef>,
    /// Standing instructions sent to the model as its system prompt. Empty when unset.
    pub instructions: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MessageRole {
    User,
    Assistant,
}

impl MessageRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s == "assistant" {
            Self::Assistant
        } else {
            Self::User
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MessageStatus {
    /// An answer still arriving.
    Streaming,
    Complete,
    /// Stopped by the user; keeps what had arrived.
    Cancelled,
    /// The provider failed, or Relay closed before the answer finished.
    Error,
}

impl MessageStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Streaming => "streaming",
            Self::Complete => "complete",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "streaming" => Self::Streaming,
            "complete" => Self::Complete,
            "cancelled" => Self::Cancelled,
            _ => Self::Error,
        }
    }
}

/// A file sent with a message. Its text is kept in the database (it is exactly what the
/// provider received) but not sent back to the WebView with every message list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    pub path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct AttachmentInput {
    pub path: String,
    pub text: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub seq: i64,
    pub role: MessageRole,
    pub content: String,
    pub reasoning: String,
    pub status: MessageStatus,
    /// For answers: the model that wrote it.
    pub model: Option<ModelRef>,
    pub usage: Option<TokenUsage>,
    pub stop_reason: Option<StopReason>,
    pub error: Option<ProviderError>,
    pub attachments: Vec<AttachmentInfo>,
    /// For answers: earlier messages left out of the request to fit the context window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_omitted: Option<u32>,
    pub created_at: String,
    /// For an answer still streaming: how many delta events `content` already includes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_seq: Option<u64>,
}

/// New text for an answer that is streaming. Events for one message are numbered from 0.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeltaEvent {
    pub conversation_id: String,
    pub message_id: String,
    pub seq: u64,
    pub text: String,
    pub reasoning: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub conversation: Conversation,
    pub user: Message,
    pub assistant: Message,
}
