use std::path::PathBuf;

use tauri::State;

use crate::{
    error::AppError,
    soundboard::{
        import::{self, ImportReport},
        playback::{prepare_voice, PlaybackMode, PlayerCmd, SoundboardPlayer},
    },
    state::AppState,
    storage::sounds::{self, SoundItem},
};

fn resolve_sound_path(state: &AppState, file_path: &str, storage_mode: &str) -> PathBuf {
    if storage_mode == "copied" {
        state.paths.root.join("audio").join(file_path)
    } else {
        PathBuf::from(file_path)
    }
}

#[tauri::command]
pub fn sounds_import(
    state: State<'_, AppState>,
    board_id: String,
    file_paths: Vec<String>,
) -> Result<Vec<ImportReport>, AppError> {
    let mut db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    Ok(import::import_files(&mut db, &state.paths, &board_id, &file_paths))
}

#[tauri::command]
pub fn sounds_list(
    state: State<'_, AppState>,
    board_id: String,
    search: Option<String>,
) -> Result<Vec<SoundItem>, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::list_for_board(&db, &board_id, search.as_deref())
}

#[tauri::command]
pub fn sounds_play(
    state: State<'_, AppState>,
    sound_id: String,
    mode: String,
) -> Result<(), AppError> {
    let item = {
        let db = state
            .db
            .lock()
            .map_err(|_| AppError::Internal("lock db rusak".into()))?;
        sounds::get(&db, &sound_id)?
    };
    let abs_path = resolve_sound_path(&state, &item.file_path, &item.storage_mode);
    let playback_mode = PlaybackMode::parse(&mode);

    // Jika unified AudioEngine sedang berjalan, route soundboard melalui graph utama.
    if let Ok(eng_guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = eng_guard.as_ref() {
            let voice = prepare_voice(
                item.id.clone(),
                &abs_path,
                item.duration_ms,
                playback_mode,
                item.volume,
                item.gain_offset_db,
                handle.sample_rate_hz(),
            )?;
            let cmd = if playback_mode == PlaybackMode::Toggle {
                PlayerCmd::Toggle {
                    sound_id: item.id,
                    voice,
                }
            } else {
                PlayerCmd::Play(voice)
            };
            return handle.send_sound(cmd);
        }
    }

    let mut guard = state
        .soundboard_player
        .lock()
        .map_err(|_| AppError::Internal("lock soundboard_player rusak".into()))?;
    if guard.is_none() {
        *guard = Some(SoundboardPlayer::start()?);
    }
    let player = guard.as_ref().unwrap();
    player.play_file(
        item.id,
        &abs_path,
        item.duration_ms,
        playback_mode,
        item.volume,
        item.gain_offset_db,
    )
}

#[tauri::command]
pub fn sounds_stop(state: State<'_, AppState>, sound_id: String) -> Result<(), AppError> {
    if let Ok(eng_guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = eng_guard.as_ref() {
            handle.send_sound(PlayerCmd::Stop(sound_id.clone()))?;
        }
    }
    let guard = state
        .soundboard_player
        .lock()
        .map_err(|_| AppError::Internal("lock soundboard_player rusak".into()))?;
    if let Some(player) = guard.as_ref() {
        player.stop(sound_id)?;
    }
    Ok(())
}

#[tauri::command]
pub fn sounds_stop_all(state: State<'_, AppState>) -> Result<(), AppError> {
    if let Ok(eng_guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = eng_guard.as_ref() {
            handle.send_sound(PlayerCmd::StopAll)?;
        }
    }
    let guard = state
        .soundboard_player
        .lock()
        .map_err(|_| AppError::Internal("lock soundboard_player rusak".into()))?;
    if let Some(player) = guard.as_ref() {
        player.stop_all()?;
    }
    Ok(())
}

#[tauri::command]
pub fn sounds_set_volume(
    state: State<'_, AppState>,
    sound_id: String,
    volume: f32,
) -> Result<(), AppError> {
    {
        let db = state
            .db
            .lock()
            .map_err(|_| AppError::Internal("lock db rusak".into()))?;
        sounds::set_volume(&db, &sound_id, volume)?;
    }
    if let Ok(eng_guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = eng_guard.as_ref() {
            handle.send_sound(PlayerCmd::SetVolume(sound_id.clone(), volume))?;
        }
    }
    let guard = state
        .soundboard_player
        .lock()
        .map_err(|_| AppError::Internal("lock soundboard_player rusak".into()))?;
    if let Some(player) = guard.as_ref() {
        player.set_volume(sound_id, volume)?;
    }
    Ok(())
}

#[tauri::command]
pub fn sounds_set_master_volume(state: State<'_, AppState>, volume: f32) -> Result<(), AppError> {
    let clamped = volume.clamp(0.0, 2.0);
    if let Ok(eng_guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = eng_guard.as_ref() {
            handle.send_sound(PlayerCmd::SetMasterVolume(clamped))?;
        }
    }
    let guard = state
        .soundboard_player
        .lock()
        .map_err(|_| AppError::Internal("lock soundboard_player rusak".into()))?;
    if let Some(player) = guard.as_ref() {
        player.set_master_volume(clamped)?;
    }
    Ok(())
}

#[tauri::command]
pub fn sounds_rename(
    state: State<'_, AppState>,
    sound_id: String,
    name: String,
) -> Result<(), AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::rename(&db, &sound_id, &name)
}

#[tauri::command]
pub fn sounds_delete(
    state: State<'_, AppState>,
    board_id: String,
    sound_id: String,
) -> Result<(), AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::remove_from_board(&db, &board_id, &sound_id)
}

#[tauri::command]
pub fn sounds_reorder(
    state: State<'_, AppState>,
    board_id: String,
    sound_ids: Vec<String>,
) -> Result<(), AppError> {
    let mut db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::reorder_in_board(&mut db, &board_id, &sound_ids)
}

#[tauri::command]
pub fn sounds_list_library(
    state: State<'_, AppState>,
    search: Option<String>,
    favorites_only: Option<bool>,
) -> Result<Vec<SoundItem>, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::list_library(&db, search.as_deref(), favorites_only.unwrap_or(false))
}

#[tauri::command]
pub fn sounds_set_favorite(
    state: State<'_, AppState>,
    sound_id: String,
    is_favorite: bool,
) -> Result<(), AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::set_favorite(&db, &sound_id, is_favorite)
}

#[tauri::command]
pub fn sounds_link_to_board(
    state: State<'_, AppState>,
    board_id: String,
    sound_id: String,
) -> Result<(), AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::link_to_board(&db, &board_id, &sound_id)
}

#[tauri::command]
pub fn sounds_playing_ids(state: State<'_, AppState>) -> Result<Vec<String>, AppError> {
    let mut ids = Vec::new();
    if let Ok(eng_guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = eng_guard.as_ref() {
            for id in handle.active_sound_ids() {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    if let Ok(guard) = state.soundboard_player.lock() {
        if let Some(player) = guard.as_ref() {
            for id in player.active_sound_ids() {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    Ok(ids)
}

#[tauri::command]
pub fn quick_deck_get(state: State<'_, AppState>) -> Result<Vec<Option<String>>, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::get_quick_deck(&db)
}

#[tauri::command]
pub fn quick_deck_set(
    state: State<'_, AppState>,
    slots: Vec<Option<String>>,
) -> Result<Vec<Option<String>>, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    sounds::set_quick_deck(&db, &slots)
}
