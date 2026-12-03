use tauri::State;

use crate::{
    audio::{
        devices::{self, DeviceInfo},
        engine::{AudioEngine, AudioMetrics, EngineCommand, SpikeConfig},
    },
    error::AppError,
    state::AppState,
    voice_changer::{
        dsp::VoiceChainConfig,
        effects::{Effect, EffectKind},
        presets::{self, VoicePreset},
    },
};

#[tauri::command]
pub fn voice_list_input_devices() -> Result<Vec<DeviceInfo>, AppError> {
    devices::list_input_devices()
}

#[tauri::command]
pub fn voice_list_output_devices() -> Result<Vec<DeviceInfo>, AppError> {
    devices::list_output_devices()
}

#[tauri::command]
pub fn voice_start(
    state: State<'_, AppState>,
    input_device_id: String,
    virtual_output_id: String,
    monitor_output_id: Option<String>,
) -> Result<(), AppError> {
    let mut guard = state
        .audio_engine
        .lock()
        .map_err(|_| AppError::Internal("lock audio_engine rusak".into()))?;
    if let Some((mut prev, _)) = guard.take() {
        prev.stop();
    }

    let cfg = SpikeConfig {
        input_device: input_device_id,
        virtual_output_device: virtual_output_id,
        monitor_output_device: monitor_output_id,
        buffer_frames: 256,
    };
    let (engine, handle) = AudioEngine::start(cfg)?;
    if let Ok(routing) = state.routing.lock() {
        let _ = handle.send(EngineCommand::SetRouting(*routing));
    }
    if let Ok(chain) = state.voice_chain.lock() {
        let _ = handle.send(EngineCommand::SetVoiceChain(chain.clone()));
    }
    *guard = Some((engine, handle));
    Ok(())
}

#[tauri::command]
pub fn voice_stop(state: State<'_, AppState>) -> Result<(), AppError> {
    let mut guard = state
        .audio_engine
        .lock()
        .map_err(|_| AppError::Internal("lock audio_engine rusak".into()))?;
    if let Some((mut engine, _)) = guard.take() {
        engine.stop();
    }
    Ok(())
}

#[tauri::command]
pub fn voice_metrics(state: State<'_, AppState>) -> AudioMetrics {
    state
        .audio_engine
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|(e, _)| e.metrics()))
        .unwrap_or_default()
}

#[tauri::command]
pub fn voice_list_presets(state: State<'_, AppState>) -> Result<Vec<VoicePreset>, AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    presets::list_presets(&db)
}

#[tauri::command]
pub fn voice_save_preset(
    state: State<'_, AppState>,
    name: String,
    input_gain_db: f32,
    output_gain_db: f32,
    wet_mix: f32,
    effects: Vec<Effect>,
) -> Result<VoicePreset, AppError> {
    let mut db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    presets::save_custom_preset(&mut db, &name, input_gain_db, output_gain_db, wet_mix, effects)
}

#[tauri::command]
pub fn voice_delete_preset(state: State<'_, AppState>, preset_id: String) -> Result<(), AppError> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Internal("lock db rusak".into()))?;
    presets::delete_preset(&db, &preset_id)
}

#[tauri::command]
pub fn voice_set_preset(state: State<'_, AppState>, preset_id: String) -> Result<(), AppError> {
    let preset = {
        let db = state
            .db
            .lock()
            .map_err(|_| AppError::Internal("lock db rusak".into()))?;
        presets::get_preset(&db, &preset_id)?
    };
    let chain = VoiceChainConfig::from(&preset);
    {
        let mut c = state
            .voice_chain
            .lock()
            .map_err(|_| AppError::Internal("lock voice_chain rusak".into()))?;
        *c = chain.clone();
    }
    if let Ok(guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = guard.as_ref() {
            handle.send(EngineCommand::SetVoiceChain(chain))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn voice_set_chain(
    state: State<'_, AppState>,
    input_gain_db: f32,
    output_gain_db: f32,
    wet_mix: f32,
    effects: Vec<Effect>,
) -> Result<(), AppError> {
    for fx in &effects {
        fx.validate()?;
    }
    let chain = VoiceChainConfig {
        input_gain_db: input_gain_db.clamp(-24.0, 24.0),
        output_gain_db: output_gain_db.clamp(-24.0, 24.0),
        wet_mix: wet_mix.clamp(0.0, 1.0),
        effects,
    };
    {
        let mut c = state
            .voice_chain
            .lock()
            .map_err(|_| AppError::Internal("lock voice_chain rusak".into()))?;
        *c = chain.clone();
    }
    if let Ok(guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = guard.as_ref() {
            handle.send(EngineCommand::SetVoiceChain(chain))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn voice_set_parameter(
    state: State<'_, AppState>,
    effect_id: String,
    parameter: String,
    value: f64,
) -> Result<(), AppError> {
    let updated = {
        let mut chain = state
            .voice_chain
            .lock()
            .map_err(|_| AppError::Internal("lock voice_chain rusak".into()))?;
        let val = value as f32;
        for fx in &mut chain.effects {
            match (&mut fx.kind, effect_id.as_str(), parameter.as_str()) {
                (EffectKind::NoiseGate { threshold_db }, "noise_gate", "threshold_db") => {
                    *threshold_db = val;
                }
                (EffectKind::PitchShift { semitones }, "pitch_shift", "semitones") => {
                    *semitones = val;
                }
                (EffectKind::Compressor { ratio }, "compressor", "ratio") => {
                    *ratio = val;
                }
                (EffectKind::Limiter { ceiling_db }, "limiter", "ceiling_db") => {
                    *ceiling_db = val;
                }
                (kind, id, "enabled")
                    if matches!(
                        (&*kind, id),
                        (EffectKind::NoiseGate { .. }, "noise_gate")
                            | (EffectKind::PitchShift { .. }, "pitch_shift")
                            | (EffectKind::Eq { .. }, "eq")
                            | (EffectKind::Compressor { .. }, "compressor")
                            | (EffectKind::Limiter { .. }, "limiter")
                    ) =>
                {
                    fx.enabled = value != 0.0;
                }
                _ => {}
            }
            fx.validate()?;
        }
        chain.clone()
    };

    if let Ok(guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = guard.as_ref() {
            handle.send(EngineCommand::SetVoiceChain(updated))?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn voice_set_bypass(state: State<'_, AppState>, enabled: bool) -> Result<(), AppError> {
    let guard = state
        .audio_engine
        .lock()
        .map_err(|_| AppError::Internal("lock audio_engine rusak".into()))?;
    if let Some((_, handle)) = guard.as_ref() {
        handle.send(EngineCommand::SetVoiceBypass(enabled))?;
    }
    Ok(())
}

#[tauri::command]
pub fn voice_set_mute(state: State<'_, AppState>, enabled: bool) -> Result<(), AppError> {
    let guard = state
        .audio_engine
        .lock()
        .map_err(|_| AppError::Internal("lock audio_engine rusak".into()))?;
    if let Some((_, handle)) = guard.as_ref() {
        handle.send(EngineCommand::SetVoiceMute(enabled))?;
    }
    Ok(())
}

#[tauri::command]
pub fn voice_set_monitoring(state: State<'_, AppState>, enabled: bool) -> Result<(), AppError> {
    let updated = {
        let mut routing = state
            .routing
            .lock()
            .map_err(|_| AppError::Internal("lock routing rusak".into()))?;
        routing.monitor_voice = enabled;
        *routing
    };
    if let Ok(db) = state.db.lock() {
        let _ = crate::state::save_routing_state(&db, &updated);
    }
    if let Ok(guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = guard.as_ref() {
            handle.send(EngineCommand::SetRouting(updated))?;
        }
    }
    Ok(())
}
