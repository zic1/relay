mod agent;
mod chat;
mod commands;
mod db;
mod error;
mod exec;
mod providers;
mod review;
mod settings;
mod state;
mod terminal;
mod workspace;

pub use error::AppError;

use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Used from Rust only (folder picker). No dialog permission is granted to the WebView.
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let conn = db::open(&data_dir.join("relay.db"))?;
            exec::audit::mark_interrupted(&conn)?;
            if let Ok(a) = settings::appearance::load(&conn) {
                commands::settings::apply_zoom(app.handle(), &a);
            }
            chat::store::mark_interrupted(&conn)?;
            let db = Arc::new(Mutex::new(conn));
            let commands = exec::service::CommandService::new(
                Arc::clone(&db),
                Arc::new(commands::exec::TauriEvents(app.handle().clone())),
            );
            let providers = Arc::new(providers::service::ProviderService::new(
                Arc::clone(&db),
                Arc::new(providers::http::UreqHttp::new()),
                Arc::new(providers::secrets::KeyringStore),
            ));
            let chat = chat::service::ChatService::new(
                Arc::clone(&db),
                Arc::clone(&providers),
                Arc::new(commands::chat::TauriChatEvents(app.handle().clone())),
            );
            let agent = agent::service::AgentService::new(
                Arc::clone(&db),
                Arc::clone(&providers),
                Arc::clone(&commands),
                Arc::new(commands::agent::TauriAgentEvents(app.handle().clone())),
                data_dir.join("agent"),
            );
            let terminals = terminal::service::TerminalService::new(Arc::new(
                commands::terminal::TauriTerminalEvents(app.handle().clone()),
            ));
            app.manage(state::AppState::new(
                db, commands, providers, chat, agent, terminals,
            ));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Unsaved edits: ask in the WebView instead of closing (it calls app_quit after).
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let unsaved = window
                    .try_state::<state::AppState>()
                    .is_some_and(|s| s.has_unsaved());
                if unsaved {
                    api.prevent_close();
                    let _ = window.emit(commands::app::EVENT_CLOSE_REQUESTED, ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::app_info,
            commands::app::app_set_unsaved,
            commands::app::app_quit,
            commands::settings::settings_appearance,
            commands::settings::settings_set_appearance,
            commands::settings::usage_summary,
            commands::settings::storage_info,
            commands::settings::storage_clear,
            commands::settings::storage_compact,
            commands::review::review_status,
            commands::review::review_diff,
            commands::review::review_stage,
            commands::review::review_unstage,
            commands::review::review_discard,
            commands::review::review_undo_discard,
            commands::review::review_agent_changes,
            commands::review::review_agent_diff,
            commands::terminal::terminal_create,
            commands::terminal::terminal_list,
            commands::terminal::terminal_snapshot,
            commands::terminal::terminal_write,
            commands::terminal::terminal_resize,
            commands::terminal::terminal_close,
            commands::workspace::workspace_pick,
            commands::workspace::workspace_open,
            commands::workspace::workspace_close,
            commands::workspace::workspace_list_recent,
            commands::workspace::workspace_forget,
            commands::workspace::fs_list_dir,
            commands::workspace::fs_read_file,
            commands::workspace::fs_write_file,
            commands::workspace::fs_create_dir,
            commands::workspace::fs_rename,
            commands::workspace::fs_delete,
            commands::exec::command_preview,
            commands::exec::command_request,
            commands::exec::command_approve,
            commands::exec::command_reject,
            commands::exec::command_cancel,
            commands::exec::command_live,
            commands::exec::command_get,
            commands::exec::exec_policy_get,
            commands::exec::exec_policy_set,
            commands::providers::provider_list,
            commands::providers::provider_create,
            commands::providers::provider_update,
            commands::providers::provider_set_enabled,
            commands::providers::provider_set_key,
            commands::providers::provider_remove_key,
            commands::providers::provider_delete,
            commands::providers::provider_test,
            commands::providers::models_list,
            commands::providers::models_refresh,
            commands::providers::model_add,
            commands::providers::model_set_capabilities,
            commands::providers::model_delete,
            commands::providers::model_defaults_get,
            commands::providers::model_defaults_set,
            commands::chat::conversation_list,
            commands::chat::conversation_create,
            commands::chat::conversation_rename,
            commands::chat::conversation_set_instructions,
            commands::chat::conversation_set_model,
            commands::chat::conversation_delete,
            commands::chat::conversation_messages,
            commands::chat::chat_send,
            commands::chat::chat_edit,
            commands::chat::chat_cancel,
            commands::chat::chat_retry,
            commands::agent::agent_status,
            commands::agent::agent_start,
            commands::agent::agent_session_list,
            commands::agent::agent_session_create,
            commands::agent::agent_session_set_model,
            commands::agent::agent_session_delete,
            commands::agent::agent_transcript,
            commands::agent::agent_session_log,
            commands::agent::agent_prompt,
            commands::agent::agent_stop,
            commands::agent::agent_permissions_pending,
            commands::agent::agent_permission_reply,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Relay")
        .run(|app, event| {
            // Engines are child processes: stop them with the app, never leave them behind.
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<state::AppState>() {
                    state.agent.shutdown();
                    state.terminals.shutdown();
                }
            }
        });
}
