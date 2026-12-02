use tauri::State;

use crate::{
    error::AppError,
    state::AppState,
    storage::backup::{self, BackupEntry},
};

#[tauri::command]
pub fn backup_create(
    state: State<'_, AppState>,
    destination: Option<String>,
) -> Result<BackupEntry, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    backup::create_backup(&db, &state.paths, destination.as_deref())
}

#[tauri::command]
pub fn backup_restore(state: State<'_, AppState>, archive_path: String) -> Result<(), AppError> {
    let new_conn = backup::restore_backup(&state.paths, &archive_path)?;
    let mut db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    *db = new_conn;
    Ok(())
}

#[tauri::command]
pub fn backup_history(state: State<'_, AppState>) -> Result<Vec<BackupEntry>, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    backup::list_history(&db)
}

#[tauri::command]
pub fn storage_info(state: State<'_, AppState>) -> String {
    state.paths.root.to_string_lossy().to_string()
}
