mod commands;
mod db;
mod error;
mod state;
mod workspace;

pub use error::AppError;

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
            app.manage(state::AppState::new(conn));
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running Relay");
}
