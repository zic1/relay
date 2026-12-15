mod commands;
mod db;
mod error;
mod exec;
mod providers;
mod state;
mod workspace;

pub use error::AppError;

use std::sync::{Arc, Mutex};

use tauri::Manager;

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
            let db = Arc::new(Mutex::new(conn));
            let commands = exec::service::CommandService::new(
                Arc::clone(&db),
                Arc::new(commands::exec::TauriEvents(app.handle().clone())),
            );
            let providers = providers::service::ProviderService::new(
                Arc::clone(&db),
                Arc::new(providers::http::UreqHttp::new()),
                Arc::new(providers::secrets::KeyringStore),
            );
            app.manage(state::AppState::new(db, commands, providers));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::app_info,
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running Relay");
}
