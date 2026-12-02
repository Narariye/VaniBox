use tauri::{AppHandle, State};

use crate::{
    error::AppError,
    remote::{self, PairedDevice, RemoteServer, RemoteStatus},
    state::AppState,
};

#[tauri::command]
pub fn remote_start(
    app: AppHandle,
    state: State<'_, AppState>,
    allow_lan: bool,
    port: Option<u16>,
) -> Result<RemoteStatus, AppError> {
    let mut guard = state
        .remote_server
        .lock()
        .map_err(|_| AppError::Internal("lock remote_server rusak".into()))?;
    if let Some(mut prev) = guard.take() {
        prev.stop();
    }
    let srv = RemoteServer::start(app, allow_lan, port.unwrap_or(8787))?;
    let status = srv.status();
    *guard = Some(srv);
    Ok(status)
}

#[tauri::command]
pub fn remote_stop(state: State<'_, AppState>) -> Result<RemoteStatus, AppError> {
    let mut guard = state
        .remote_server
        .lock()
        .map_err(|_| AppError::Internal("lock remote_server rusak".into()))?;
    if let Some(mut srv) = guard.take() {
        srv.stop();
    }
    Ok(RemoteStatus::default())
}

#[tauri::command]
pub fn remote_status(state: State<'_, AppState>) -> RemoteStatus {
    state
        .remote_server
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.status()))
        .unwrap_or_default()
}

#[tauri::command]
pub fn remote_list_devices(state: State<'_, AppState>) -> Result<Vec<PairedDevice>, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    remote::list_devices(&db)
}

#[tauri::command]
pub fn remote_revoke_device(state: State<'_, AppState>, device_id: String) -> Result<(), AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    remote::revoke_device(&db, &device_id)
}
