//! Conversation IPC. The WebView names files to attach by workspace path; Rust reads them
//! through the conversation's workspace scope and sends them only to the conversation's model.

use tauri::{AppHandle, Emitter, State};

use crate::chat::attachments;
use crate::chat::service::ChatEvents;
use crate::chat::types::{Conversation, DeltaEvent, Message, SendResult};
use crate::providers::types::ModelRef;
use crate::state::AppState;
use crate::AppError;

pub const EVENT_DELTA: &str = "chat-delta";
pub const EVENT_MESSAGE: &str = "chat-message";

/// Forwards answer progress to the WebView.
pub struct TauriChatEvents(pub AppHandle);

impl ChatEvents for TauriChatEvents {
    fn delta(&self, event: &DeltaEvent) {
        let _ = self.0.emit(EVENT_DELTA, event);
    }
    fn message(&self, message: &Message) {
        let _ = self.0.emit(EVENT_MESSAGE, message);
    }
}

#[tauri::command(async)]
pub fn conversation_list(
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<Vec<Conversation>, AppError> {
    state.chat.list(&workspace_id)
}

#[tauri::command(async)]
pub fn conversation_create(
    state: State<'_, AppState>,
    workspace_id: String,
    model: Option<ModelRef>,
) -> Result<Conversation, AppError> {
    // Conversations belong to a workspace the user has opened.
    state.scope(&workspace_id)?;
    state.chat.create(&workspace_id, model)
}

#[tauri::command(async)]
pub fn conversation_rename(
    state: State<'_, AppState>,
    id: String,
    title: String,
) -> Result<Conversation, AppError> {
    state.chat.rename(&id, &title)
}

#[tauri::command(async)]
pub fn conversation_set_instructions(
    state: State<'_, AppState>,
    id: String,
    instructions: String,
) -> Result<Conversation, AppError> {
    state.chat.set_instructions(&id, &instructions)
}

#[tauri::command(async)]
pub fn conversation_set_model(
    state: State<'_, AppState>,
    id: String,
    model: ModelRef,
) -> Result<Conversation, AppError> {
    state.chat.set_model(&id, &model)
}

#[tauri::command(async)]
pub fn conversation_delete(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.chat.delete(&id)
}

#[tauri::command(async)]
pub fn conversation_messages(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<Message>, AppError> {
    state.chat.messages(&id)
}

#[tauri::command(async)]
pub fn chat_send(
    state: State<'_, AppState>,
    conversation_id: String,
    text: String,
    attachments: Vec<String>,
) -> Result<SendResult, AppError> {
    let conversation = state.chat.get(&conversation_id)?;
    let files = if attachments.is_empty() {
        Vec::new()
    } else {
        attachments::read(&*state.scope(&conversation.workspace_id)?, &attachments)?
    };
    state.chat.send(&conversation_id, &text, files)
}

/// Replaces an earlier message of the user's and answers again from there; the messages after
/// it are removed. Its attachments are kept as they were sent.
#[tauri::command(async)]
pub fn chat_edit(
    state: State<'_, AppState>,
    message_id: String,
    text: String,
) -> Result<SendResult, AppError> {
    state.chat.edit(&message_id, &text)
}

#[tauri::command(async)]
pub fn chat_cancel(state: State<'_, AppState>, message_id: String) -> Result<Message, AppError> {
    state.chat.cancel(&message_id)
}

#[tauri::command(async)]
pub fn chat_retry(state: State<'_, AppState>, message_id: String) -> Result<Message, AppError> {
    state.chat.retry(&message_id)
}
