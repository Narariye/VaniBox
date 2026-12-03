use tauri::State;

use crate::{
    audio::{engine::EngineCommand, graph::RoutingState},
    error::AppError,
    state::{self, AppState},
};

fn update_routing(
    state: &State<'_, AppState>,
    mutate: impl FnOnce(&mut RoutingState),
) -> Result<(), AppError> {
    let updated = {
        let mut routing = state
            .routing
            .lock()
            .map_err(|_| AppError::Internal("lock routing rusak".into()))?;
        mutate(&mut routing);
        *routing
    };
    if let Ok(db) = state.db.lock() {
        let _ = state::save_routing_state(&db, &updated);
    }
    if let Ok(guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = guard.as_ref() {
            let _ = handle.send(EngineCommand::SetRouting(updated));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn routing_get(state: State<'_, AppState>) -> Result<RoutingState, AppError> {
    let routing = state
        .routing
        .lock()
        .map_err(|_| AppError::Internal("lock routing rusak".into()))?;
    Ok(*routing)
}

#[tauri::command]
pub fn routing_set_voice_to_virtual_mic(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), AppError> {
    update_routing(&state, |r| r.voice_to_virtual_mic = enabled)
}

#[tauri::command]
pub fn routing_set_soundboard_to_virtual_mic(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), AppError> {
    update_routing(&state, |r| r.soundboard_to_virtual_mic = enabled)
}

#[tauri::command]
pub fn routing_set_sound_monitor(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), AppError> {
    update_routing(&state, |r| r.monitor_soundboard = enabled)
}

#[tauri::command]
pub fn routing_set_panic_mute(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), AppError> {
    update_routing(&state, |r| r.panic_mute = enabled)
}
