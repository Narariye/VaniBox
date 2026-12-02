//! Project Soundboard — backend Tauri.
//!
//! Aturan emas (blueprint §5): audio callback tidak boleh menyentuh disk,
//! database, network, mutex blocking, atau alokasi tak terkontrol. Semua
//! command di `commands/` berjalan di thread non-audio dan berbicara ke audio
//! engine lewat `audio::engine::EngineCommand`.

#![allow(dead_code)] // scaffold: banyak tipe baru dipakai setelah modulnya diimplementasikan

pub mod audio;
mod commands;
mod diagnostics;
pub mod error;
mod hotkeys;
mod remote;
mod soundboard;
mod state;
mod storage;
mod voice_changer;

use std::{path::PathBuf, sync::mpsc};

use tauri::{Emitter, Manager};

use crate::{
    audio::engine::EngineCommand,
    hotkeys::{HotkeyEvent, WindowsHotkeyManager},
    soundboard::playback::{prepare_voice, PlaybackMode, PlayerCmd, SoundboardPlayer},
    storage::sounds,
};

fn dispatch_hotkey_event(app: &tauri::AppHandle, ev: HotkeyEvent) {
    let state = app.state::<state::AppState>();
    match ev {
        HotkeyEvent::Pressed { action_id } => {
            let _ = app.emit("hotkey_pressed", serde_json::json!({ "action_id": action_id }));
            match action_id.as_str() {
                "stop_all" => {
                    if let Ok(g) = state.audio_engine.lock() {
                        if let Some((_, h)) = g.as_ref() {
                            let _ = h.send_sound(PlayerCmd::StopAll);
                        }
                    }
                    if let Ok(g) = state.soundboard_player.lock() {
                        if let Some(p) = g.as_ref() {
                            let _ = p.stop_all();
                        }
                    }
                }
                "panic_mute" => {
                    if let Ok(mut r) = state.routing.lock() {
                        r.panic_mute = !r.panic_mute;
                        if let Ok(g) = state.audio_engine.lock() {
                            if let Some((_, h)) = g.as_ref() {
                                let _ = h.send(EngineCommand::SetRouting(*r));
                            }
                        }
                    }
                }
                id if id.starts_with("sound:") => {
                    let sound_id = &id["sound:".len()..];
                    let binding_mode = state
                        .db
                        .lock()
                        .ok()
                        .and_then(|db| {
                            hotkeys::list_bindings(&db)
                                .ok()
                                .and_then(|list| list.into_iter().find(|b| b.action_id == id))
                        })
                        .map(|b| b.trigger_mode)
                        .unwrap_or_else(|| "press".into());

                    let mode = match binding_mode.as_str() {
                        "hold" => PlaybackMode::Hold,
                        "toggle" => PlaybackMode::Toggle,
                        _ => PlaybackMode::OneShot,
                    };

                    if let Ok(item) = state.db.lock().and_then(|db| {
                        sounds::get(&db, sound_id).map_err(|_| std::sync::PoisonError::new(db))
                    }) {
                        let abs: PathBuf = if item.storage_mode == "copied" {
                            state.paths.root.join("audio").join(&item.file_path)
                        } else {
                            PathBuf::from(&item.file_path)
                        };

                        let mut handled = false;
                        if let Ok(g) = state.audio_engine.lock() {
                            if let Some((_, h)) = g.as_ref() {
                                if let Ok(v) = prepare_voice(
                                    item.id.clone(),
                                    &abs,
                                    item.duration_ms,
                                    mode,
                                    item.volume,
                                    item.gain_offset_db,
                                    h.sample_rate_hz(),
                                ) {
                                    let cmd = if mode == PlaybackMode::Toggle {
                                        PlayerCmd::Toggle {
                                            sound_id: item.id.clone(),
                                            voice: v,
                                        }
                                    } else {
                                        PlayerCmd::Play(v)
                                    };
                                    let _ = h.send_sound(cmd);
                                    handled = true;
                                }
                            }
                        }
                        if !handled {
                            if let Ok(mut g) = state.soundboard_player.lock() {
                                if g.is_none() {
                                    *g = SoundboardPlayer::start().ok();
                                }
                                if let Some(p) = g.as_ref() {
                                    let _ = p.play_file(
                                        item.id,
                                        &abs,
                                        item.duration_ms,
                                        mode,
                                        item.volume,
                                        item.gain_offset_db,
                                    );
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        HotkeyEvent::Released { action_id } => {
            let _ = app.emit("hotkey_released", serde_json::json!({ "action_id": action_id }));
            if let Some(sound_id) = action_id.strip_prefix("sound:") {
                let is_hold = state
                    .db
                    .lock()
                    .ok()
                    .and_then(|db| {
                        hotkeys::list_bindings(&db)
                            .ok()
                            .and_then(|list| list.into_iter().find(|b| b.action_id == action_id))
                    })
                    .map(|b| b.trigger_mode == "hold")
                    .unwrap_or(false);
                if is_hold {
                    if let Ok(g) = state.audio_engine.lock() {
                        if let Some((_, h)) = g.as_ref() {
                            let _ = h.send_sound(PlayerCmd::Stop(sound_id.to_string()));
                        }
                    }
                    if let Ok(g) = state.soundboard_player.lock() {
                        if let Some(p) = g.as_ref() {
                            let _ = p.stop(sound_id.to_string());
                        }
                    }
                }
            }
        }
    }
}

pub fn run() {
    tracing_subscriber::fmt::init();

    tauri::Builder::default()
        .setup(|app| {
            let base_dir = app.path().app_data_dir()?;
            let state = state::AppState::init(base_dir)?;
            let initial_hotkeys = state
                .db
                .lock()
                .ok()
                .and_then(|db| hotkeys::list_bindings(&db).ok())
                .unwrap_or_default();
            app.manage(state);

            let (hk_tx, hk_rx) = mpsc::channel();
            let _hk_mgr = WindowsHotkeyManager::start(initial_hotkeys, hk_tx);
            let app_handle = app.handle().clone();
            std::thread::Builder::new()
                .name("hotkey-dispatcher".into())
                .spawn(move || {
                    let _keep_alive = _hk_mgr;
                    while let Ok(ev) = hk_rx.recv() {
                        dispatch_hotkey_event(&app_handle, ev);
                    }
                })?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::boards::boards_create,
            commands::boards::boards_rename,
            commands::boards::boards_delete,
            commands::boards::boards_list,
            commands::sounds::sounds_import,
            commands::sounds::sounds_list,
            commands::sounds::sounds_play,
            commands::sounds::sounds_stop,
            commands::sounds::sounds_stop_all,
            commands::sounds::sounds_set_volume,
            commands::sounds::sounds_set_master_volume,
            commands::sounds::sounds_rename,
            commands::sounds::sounds_delete,
            commands::sounds::sounds_reorder,
            commands::sounds::sounds_list_library,
            commands::sounds::sounds_set_favorite,
            commands::sounds::sounds_link_to_board,
            commands::hotkeys::hotkeys_register,
            commands::hotkeys::hotkeys_unregister,
            commands::hotkeys::hotkeys_list,
            commands::voice::voice_list_input_devices,
            commands::voice::voice_list_output_devices,
            commands::voice::voice_start,
            commands::voice::voice_stop,
            commands::voice::voice_metrics,
            commands::voice::voice_list_presets,
            commands::voice::voice_save_preset,
            commands::voice::voice_delete_preset,
            commands::voice::voice_set_preset,
            commands::voice::voice_set_chain,
            commands::voice::voice_set_parameter,
            commands::voice::voice_set_bypass,
            commands::voice::voice_set_mute,
            commands::voice::voice_set_monitoring,
            commands::voice::voice_test_start,
            commands::voice::voice_test_stop,
            commands::voice::voice_test_render,
            commands::routing::routing_get,
            commands::routing::routing_set_voice_to_virtual_mic,
            commands::routing::routing_set_soundboard_to_virtual_mic,
            commands::routing::routing_set_sound_monitor,
            commands::routing::routing_set_panic_mute,
            commands::backup::backup_create,
            commands::backup::backup_restore,
            commands::backup::backup_history,
            commands::backup::storage_info,
            commands::remote::remote_start,
            commands::remote::remote_stop,
            commands::remote::remote_status,
            commands::remote::remote_list_devices,
            commands::remote::remote_revoke_device,
            commands::diagnostics::diagnostics_report,
            commands::diagnostics::open_vbcable_download,
            commands::diagnostics::pick_audio_files,
        ])
        .run(tauri::generate_context!())
        .expect("gagal menjalankan Project Soundboard");
}
