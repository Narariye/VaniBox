use tauri::State;

use crate::{error::AppError, state::AppState, storage::boards, storage::boards::Board};

fn lock_err<T>(_: T) -> AppError {
    AppError::Internal("kunci database rusak (poisoned)".into())
}

#[tauri::command]
pub fn boards_list(state: State<'_, AppState>) -> Result<Vec<Board>, AppError> {
    let conn = state.db.lock().map_err(lock_err)?;
    boards::list(&conn)
}

#[tauri::command]
pub fn boards_create(state: State<'_, AppState>, name: String) -> Result<Board, AppError> {
    let conn = state.db.lock().map_err(lock_err)?;
    boards::create(&conn, &name)
}

#[tauri::command]
pub fn boards_rename(
    state: State<'_, AppState>,
    board_id: String,
    name: String,
) -> Result<Board, AppError> {
    let conn = state.db.lock().map_err(lock_err)?;
    boards::rename(&conn, &board_id, &name)
}

#[tauri::command]
pub fn boards_delete(state: State<'_, AppState>, board_id: String) -> Result<(), AppError> {
    let conn = state.db.lock().map_err(lock_err)?;
    boards::delete(&conn, &board_id)
}
