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
    let mut routing = state
        .routing
        .lock()
        .map_err(|_| AppError::Internal("lock routing rusak".into()))?;
    routing.monitor_voice = enabled;
    if let Ok(guard) = state.audio_engine.lock() {
        if let Some((_, handle)) = guard.as_ref() {
            handle.send(EngineCommand::SetRouting(*routing))?;
        }
    }
    Ok(())
}

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};

struct ActiveRecording {
    stop: Arc<AtomicBool>,
    handle: std::thread::JoinHandle<Result<(u32, Vec<f32>), AppError>>,
}

static ACTIVE_REC: OnceLock<Mutex<Option<ActiveRecording>>> = OnceLock::new();
static LAST_RAW_REC: OnceLock<Mutex<Option<(u32, Vec<f32>)>>> = OnceLock::new();

#[tauri::command]
pub fn voice_test_start(input_device_id: String) -> Result<(), AppError> {
    let rec_lock = ACTIVE_REC.get_or_init(|| Mutex::new(None));
    let mut guard = rec_lock
        .lock()
        .map_err(|_| AppError::Internal("recording lock failed".into()))?;
    if let Some(prev) = guard.take() {
        prev.stop.store(true, Ordering::Relaxed);
        let _ = prev.handle.join();
    }

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();

    let handle = std::thread::spawn(move || -> Result<(u32, Vec<f32>), AppError> {
        #[cfg(target_os = "windows")]
        unsafe {
            #[link(name = "ole32")]
            extern "system" {
                fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_co_init: u32) -> i32;
            }
            const COINIT_MULTITHREADED: u32 = 0x0;
            let _ = CoInitializeEx(std::ptr::null_mut(), COINIT_MULTITHREADED);
        }
        use cpal::traits::{DeviceTrait, StreamTrait};
        let dev = devices::find_input_device(&input_device_id)?;
        let cfg = dev
            .default_input_config()
            .map_err(|e| AppError::Internal(format!("input config error: {e}")))?;
        let sr = cfg.sample_rate().0;
        let ch = cfg.channels().max(1) as usize;
        let max_samples = (sr as usize).saturating_mul(20);
        let buf = Arc::new(Mutex::new(Vec::<f32>::with_capacity(sr as usize * 5)));
        let buf_cb = buf.clone();
        let stop_cb = stop_flag.clone();

        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream(
                &cfg.into(),
                move |data: &[f32], _| {
                    if stop_cb.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Ok(mut b) = buf_cb.lock() {
                        for frame in data.chunks(ch) {
                            if b.len() >= max_samples {
                                break;
                            }
                            let sum: f32 = frame.iter().copied().sum();
                            b.push(sum / ch as f32);
                        }
                    }
                },
                |_| {},
                None,
            ),
            cpal::SampleFormat::I16 => dev.build_input_stream(
                &cfg.into(),
                move |data: &[i16], _| {
                    if stop_cb.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Ok(mut b) = buf_cb.lock() {
                        for frame in data.chunks(ch) {
                            if b.len() >= max_samples {
                                break;
                            }
                            let sum: f32 = frame.iter().map(|&s| s as f32 / 32768.0).sum();
                            b.push(sum / ch as f32);
                        }
                    }
                },
                |_| {},
                None,
            ),
            cpal::SampleFormat::U16 => dev.build_input_stream(
                &cfg.into(),
                move |data: &[u16], _| {
                    if stop_cb.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Ok(mut b) = buf_cb.lock() {
                        for frame in data.chunks(ch) {
                            if b.len() >= max_samples {
                                break;
                            }
                            let sum: f32 = frame
                                .iter()
                                .map(|&s| (s as f32 - 32768.0) / 32768.0)
                                .sum();
                            b.push(sum / ch as f32);
                        }
                    }
                },
                |_| {},
                None,
            ),
            other => {
                return Err(AppError::Internal(format!(
                    "unsupported sample format: {other:?}"
                )))
            }
        }
        .map_err(|e| AppError::Internal(format!("failed to open mic stream: {e}")))?;

        stream
            .play()
            .map_err(|e| AppError::Internal(format!("failed to start mic stream: {e}")))?;

        while !stop_flag.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        drop(stream);

        let recorded = buf
            .lock()
            .map(|b| b.clone())
            .unwrap_or_default();
        Ok((sr, recorded))
    });

    *guard = Some(ActiveRecording { stop, handle });
    Ok(())
}

fn render_processed_wav(sr: u32, raw: &[f32], chain: &VoiceChainConfig) -> Vec<u8> {
    let mut processed = raw.to_vec();
    let mut dsp = crate::voice_changer::dsp::VoiceDspProcessor::new(sr);
    dsp.apply_config(chain);
    dsp.process_mono(&mut processed);

    let num_samples = processed.len() as u32;
    let data_bytes = num_samples * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&sr.to_le_bytes());
    wav.extend_from_slice(&(sr * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in processed {
        let clamped = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        wav.extend_from_slice(&clamped.to_le_bytes());
    }
    wav
}

#[tauri::command]
pub async fn voice_test_stop(state: State<'_, AppState>) -> Result<tauri::ipc::Response, AppError> {
    let rec = {
        let rec_lock = ACTIVE_REC.get_or_init(|| Mutex::new(None));
        let mut guard = rec_lock
            .lock()
            .map_err(|_| AppError::Internal("recording lock failed".into()))?;
        guard.take()
    }
    .ok_or_else(|| AppError::Validation("no active test recording".into()))?;

    rec.stop.store(true, Ordering::Relaxed);
    let (sr, raw) = tauri::async_runtime::spawn_blocking(move || {
        rec.handle
            .join()
            .map_err(|_| AppError::Internal("recording thread panicked".into()))?
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))??;

    if raw.is_empty() {
        return Err(AppError::Validation(
            "no microphone audio captured (check Microphone Input device or Windows Mic privacy permissions)".into(),
        ));
    }

    {
        let cache = LAST_RAW_REC.get_or_init(|| Mutex::new(None));
        if let Ok(mut g) = cache.lock() {
            *g = Some((sr, raw.clone()));
        }
    }

    let chain = state
        .voice_chain
        .lock()
        .map_err(|_| AppError::Internal("lock voice_chain failed".into()))?
        .clone();

    Ok(tauri::ipc::Response::new(render_processed_wav(sr, &raw, &chain)))
}

#[tauri::command]
pub fn voice_test_render(state: State<'_, AppState>) -> Result<tauri::ipc::Response, AppError> {
    let cache = LAST_RAW_REC.get_or_init(|| Mutex::new(None));
    let guard = cache
        .lock()
        .map_err(|_| AppError::Internal("cache lock failed".into()))?;
    let (sr, raw) = guard
        .as_ref()
        .ok_or_else(|| AppError::Validation("record a voice sample first".into()))?;
    let chain = state
        .voice_chain
        .lock()
        .map_err(|_| AppError::Internal("lock voice_chain failed".into()))?
        .clone();
    Ok(tauri::ipc::Response::new(render_processed_wav(*sr, raw, &chain)))
}
