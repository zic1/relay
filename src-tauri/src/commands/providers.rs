//! Provider and model IPC. API keys can be written or removed from the WebView, never read:
//! no command returns one, and keys are only placed in request headers inside Rust.

use tauri::State;

use crate::providers::store;
use crate::providers::types::{
    DefaultModels, ModelCapabilities, ModelDescriptor, ProviderConfig, ProviderInput,
    ProviderStatus,
};
use crate::state::AppState;
use crate::AppError;

#[tauri::command(async)]
pub fn provider_list(state: State<'_, AppState>) -> Result<Vec<ProviderConfig>, AppError> {
    store::list_providers(&*state.providers.db()?)
}

#[tauri::command(async)]
pub fn provider_create(
    state: State<'_, AppState>,
    input: ProviderInput,
    api_key: Option<String>,
) -> Result<ProviderConfig, AppError> {
    state.providers.create(&input, api_key.as_deref())
}

#[tauri::command(async)]
pub fn provider_update(
    state: State<'_, AppState>,
    id: String,
    input: ProviderInput,
) -> Result<ProviderConfig, AppError> {
    store::update_provider(&*state.providers.db()?, &id, &input)
}

#[tauri::command(async)]
pub fn provider_set_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<ProviderConfig, AppError> {
    store::set_enabled(&*state.providers.db()?, &id, enabled)
}

#[tauri::command(async)]
pub fn provider_set_key(
    state: State<'_, AppState>,
    id: String,
    api_key: String,
) -> Result<ProviderConfig, AppError> {
    state.providers.set_key(&id, &api_key)
}

#[tauri::command(async)]
pub fn provider_remove_key(
    state: State<'_, AppState>,
    id: String,
) -> Result<ProviderConfig, AppError> {
    state.providers.remove_key(&id)
}

#[tauri::command(async)]
pub fn provider_delete(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.providers.delete(&id)
}

#[tauri::command(async)]
pub fn provider_test(state: State<'_, AppState>, id: String) -> Result<ProviderStatus, AppError> {
    state.providers.test(&id)
}

#[tauri::command(async)]
pub fn models_list(state: State<'_, AppState>) -> Result<Vec<ModelDescriptor>, AppError> {
    store::list_models(&*state.providers.db()?, None)
}

#[tauri::command(async)]
pub fn models_refresh(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<Vec<ModelDescriptor>, AppError> {
    state.providers.refresh(&provider_id)
}

#[tauri::command(async)]
pub fn model_add(
    state: State<'_, AppState>,
    provider_id: String,
    model_id: String,
    display_name: String,
    capabilities: ModelCapabilities,
) -> Result<ModelDescriptor, AppError> {
    store::add_manual_model(
        &*state.providers.db()?,
        &provider_id,
        &model_id,
        &display_name,
        &capabilities,
    )
}

/// `capabilities: null` removes the user's override.
#[tauri::command(async)]
pub fn model_set_capabilities(
    state: State<'_, AppState>,
    provider_id: String,
    model_id: String,
    capabilities: Option<ModelCapabilities>,
) -> Result<ModelDescriptor, AppError> {
    store::set_model_capabilities(
        &*state.providers.db()?,
        &provider_id,
        &model_id,
        capabilities.as_ref(),
    )
}

#[tauri::command(async)]
pub fn model_delete(
    state: State<'_, AppState>,
    provider_id: String,
    model_id: String,
) -> Result<(), AppError> {
    store::delete_manual_model(&*state.providers.db()?, &provider_id, &model_id)
}

#[tauri::command(async)]
pub fn model_defaults_get(state: State<'_, AppState>) -> Result<DefaultModels, AppError> {
    store::load_defaults(&*state.providers.db()?)
}

#[tauri::command(async)]
pub fn model_defaults_set(
    state: State<'_, AppState>,
    defaults: DefaultModels,
) -> Result<DefaultModels, AppError> {
    store::save_defaults(&*state.providers.db()?, &defaults)
}
