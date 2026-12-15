use serde::Serialize;

use crate::AppError;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub tauri_version: String,
    pub os: String,
    pub arch: String,
    pub debug: bool,
}

/// Basic facts about the running app, shown in the status bar and Settings → About.
#[tauri::command]
pub fn app_info(app: tauri::AppHandle) -> Result<AppInfo, AppError> {
    let pkg = app.package_info();
    Ok(AppInfo {
        name: pkg.name.clone(),
        version: pkg.version.to_string(),
        tauri_version: tauri::VERSION.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        debug: cfg!(debug_assertions),
    })
}

/// Emitted when the window is asked to close while the WebView has unsaved edits.
pub const EVENT_CLOSE_REQUESTED: &str = "app-close-requested";

/// The WebView reports whether any editor has unsaved changes, so closing the window can ask
/// first instead of losing them.
#[tauri::command]
pub fn app_set_unsaved(state: tauri::State<'_, crate::state::AppState>, unsaved: bool) {
    state.set_unsaved(unsaved);
}

/// Closes Relay after the user chose to discard (or saved) their changes.
#[tauri::command]
pub fn app_quit(app: tauri::AppHandle) {
    app.exit(0);
}
