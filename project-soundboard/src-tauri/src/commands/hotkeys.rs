use tauri::State;

use crate::{
    error::AppError,
    hotkeys::{self, HotkeyBinding, WindowsHotkeyManager},
    state::AppState,
};

#[tauri::command]
pub fn hotkeys_register(
    state: State<'_, AppState>,
    action_id: String,
    shortcut: String,
    trigger_mode: Option<String>,
) -> Result<HotkeyBinding, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    let binding = hotkeys::register_binding(
        &db,
        &action_id,
        &shortcut,
        trigger_mode.as_deref().unwrap_or("press"),
    )?;
    if let Ok(all) = hotkeys::list_bindings(&db) {
        WindowsHotkeyManager::sync_bindings(&all);
    }
    Ok(binding)
}

#[tauri::command]
pub fn hotkeys_unregister(state: State<'_, AppState>, action_id: String) -> Result<(), AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    hotkeys::unregister_binding(&db, &action_id)?;
    if let Ok(all) = hotkeys::list_bindings(&db) {
        WindowsHotkeyManager::sync_bindings(&all);
    }
    Ok(())
}

#[tauri::command]
pub fn hotkeys_list(state: State<'_, AppState>) -> Result<Vec<HotkeyBinding>, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    hotkeys::list_bindings(&db)
}

#[tauri::command]
pub fn hotkeys_trigger(
    app: tauri::AppHandle,
    action_id: String,
    pressed: Option<bool>,
) -> Result<(), AppError> {
    crate::trigger_hotkey_action(&app, &action_id, pressed.unwrap_or(true));
    Ok(())
}
