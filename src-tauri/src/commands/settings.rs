//! Settings → Appearance, Usage and Storage (ADR-0012).

use tauri::{Manager, State};

use crate::settings::appearance::{self, Appearance};
use crate::settings::storage::{self, Cleanup, StorageInfo};
use crate::settings::usage::{self, Period, UsageSummary};
use crate::state::AppState;
use crate::AppError;

/// Zooms the main window's page. Done in Rust so the WebView needs no webview permission.
pub fn apply_zoom(app: &tauri::AppHandle, a: &Appearance) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_zoom(a.zoom_factor());
    }
}

#[tauri::command(async)]
pub fn settings_appearance(state: State<'_, AppState>) -> Result<Appearance, AppError> {
    appearance::load(&*state.db()?)
}

#[tauri::command(async)]
pub fn settings_set_appearance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    appearance: Appearance,
) -> Result<Appearance, AppError> {
    let saved = appearance::save(&*state.db()?, appearance)?;
    apply_zoom(&app, &saved);
    Ok(saved)
}

#[tauri::command(async)]
pub fn usage_summary(state: State<'_, AppState>, period: Period) -> Result<UsageSummary, AppError> {
    usage::summary(&*state.db()?, period)
}

fn data_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, AppError> {
    app.path()
        .app_data_dir()
        .map_err(|e| AppError::Internal(e.to_string()))
}

#[tauri::command(async)]
pub fn storage_info(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<StorageInfo, AppError> {
    let dir = data_dir(&app)?;
    storage::info(&*state.db()?, &dir)
}

/// Returns how many records were removed.
#[tauri::command(async)]
pub fn storage_clear(state: State<'_, AppState>, what: Cleanup) -> Result<u64, AppError> {
    storage::clear(&*state.db()?, what)
}

#[tauri::command(async)]
pub fn storage_compact(state: State<'_, AppState>) -> Result<(), AppError> {
    storage::compact(&*state.db()?)
}
