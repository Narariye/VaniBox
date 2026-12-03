//! Voice Changer Test: rekam mic -> proses lewat DSP chain aktif -> putar.
//!
//! Berbeda dari versi lama:
//! - Rekaman menyimpan SEMUA channel, lalu memilih channel/campuran terbaik.
//!   (Mic array laptop kadang punya channel berlawanan fase; rata-rata naif
//!   `sum / ch` bisa menghasilkan hampir nol.)
//! - Statistik dikembalikan terpisah: peak MENTAH vs peak SETELAH FX, supaya
//!   jelas apakah mic-nya yang bisu atau DSP-nya (mis. noise gate) yang menelan.
//! - Pemutaran dilakukan dari Rust lewat cpal ke device output yang dipilih,
//!   tidak bergantung pada `<audio>` WebView2 yang selalu keluar ke default
//!   Windows (yang sering berupa VB-Cable setelah instalasi).
//! - Error stream dicatat, tidak ditelan.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use cpal::traits::{DeviceTrait, StreamTrait};
use serde::Serialize;
use tauri::State;

#[cfg(target_os = "windows")]
use crate::audio::wasapi_capture::{CaptureMode, WasapiCaptureStream};
use crate::{
    audio::devices,
    error::AppError,
    state::AppState,
    voice_changer::dsp::{VoiceChainConfig, VoiceDspProcessor},
};

const MAX_RECORD_SECONDS: usize = 20;

struct ActiveRecording {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<Result<RawRecording, AppError>>,
}

#[derive(Clone)]
struct RawRecording {
    sample_rate: u32,
    mono: Vec<f32>,
    channels: usize,
    channel_used: String,
    device_name: String,
}

struct ActivePlayback {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

static ACTIVE_REC: OnceLock<Mutex<Option<ActiveRecording>>> = OnceLock::new();
static LAST_RAW_REC: OnceLock<Mutex<Option<RawRecording>>> = OnceLock::new();
static ACTIVE_PLAY: OnceLock<Mutex<Option<ActivePlayback>>> = OnceLock::new();

/// Hasil analisis yang ditampilkan di UI.
#[derive(Debug, Clone, Serialize)]
pub struct TestStats {
    pub device: String,
    pub sample_rate: u32,
    pub channels: usize,
    pub channel_used: String,
    pub seconds: f32,
    /// Peak 0.0..1.0 dari rekaman mentah (sebelum DSP).
    pub raw_peak: f32,
    /// Peak 0.0..1.0 setelah chain DSP aktif.
    pub processed_peak: f32,
    /// Nama device tempat hasil diputar (jika sudah diputar).
    pub played_on: Option<String>,
    /// Ringkasan diagnosis berbahasa manusia.
    pub verdict: String,
}

/// Ambil teks pesan tanpa prefix variant (hindari "internal: internal: ...").
fn inner_msg(e: &AppError) -> String {
    match e {
        AppError::Internal(m) | AppError::Validation(m) | AppError::NotFound(m) => m.clone(),
        other => other.to_string(),
    }
}

fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

fn rms(buf: &[f32]) -> f32 {
    if buf.is_empty() {
        return 0.0;
    }
    (buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32).sqrt()
}

/// Pilih sinyal mono terbaik dari data interleaved: tiap channel dan rata-ratanya
/// dibandingkan menurut RMS, yang terkuat dipakai.
fn pick_best_mono(interleaved: &[f32], channels: usize) -> (Vec<f32>, String) {
    let ch = channels.max(1);
    if ch == 1 {
        return (interleaved.to_vec(), "mono".into());
    }
    let frames = interleaved.len() / ch;
    let mut best: Vec<f32> = Vec::new();
    let mut best_rms = -1.0f32;
    let mut best_name = String::new();

    for c in 0..ch {
        let v: Vec<f32> = (0..frames).map(|f| interleaved[f * ch + c]).collect();
        let r = rms(&v);
        if r > best_rms {
            best_rms = r;
            best = v;
            best_name = format!("channel {}", c + 1);
        }
    }
    let avg: Vec<f32> = (0..frames)
        .map(|f| {
            let mut s = 0.0;
            for c in 0..ch {
                s += interleaved[f * ch + c];
            }
            s / ch as f32
        })
        .collect();
    if rms(&avg) > best_rms {
        best = avg;
        best_name = "rata-rata semua channel".into();
    }
    (best, best_name)
}

fn process_chain(sr: u32, raw: &[f32], chain: &VoiceChainConfig) -> Vec<f32> {
    let mut processed = raw.to_vec();
    let mut dsp = VoiceDspProcessor::new(sr);
    dsp.apply_config(chain);
    dsp.process_mono(&mut processed);
    processed
}

fn to_wav(sr: u32, samples: &[f32]) -> Vec<u8> {
    let data_bytes = samples.len() as u32 * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sr.to_le_bytes());
    wav.extend_from_slice(&(sr * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav
}

fn verdict(raw_peak: f32, processed_peak: f32) -> String {
    if raw_peak < 0.0005 {
        "Rekaman mentah SENYAP: mic tidak menangkap suara. Cek device input yang dipilih, \
         izin mikrofon Windows (Settings > Privacy > Microphone > desktop apps), mute fisik, \
         atau app lain yang mengunci mic."
            .into()
    } else if raw_peak < 0.01 {
        "Mic menangkap sinyal tapi SANGAT pelan (< 1%). Naikkan level mic di Windows \
         (Sound settings > Input > Properties) atau naikkan Input Gain; noise gate -50 dB \
         kemungkinan menelannya."
            .into()
    } else if processed_peak < raw_peak * 0.05 {
        "Mic OK, tapi chain DSP menelan hampir semua sinyal. Matikan Noise Gate atau \
         turunkan threshold-nya."
            .into()
    } else {
        "Rekaman dan hasil proses sehat. Jika tetap tidak terdengar, masalahnya ada di \
         device output pemutaran: pilih headphone/speaker fisik (bukan CABLE Input)."
            .into()
    }
}

fn build_stats(raw: &RawRecording, processed: &[f32], played_on: Option<String>) -> TestStats {
    let raw_peak = peak(&raw.mono);
    let processed_peak = peak(processed);
    TestStats {
        device: raw.device_name.clone(),
        sample_rate: raw.sample_rate,
        channels: raw.channels,
        channel_used: raw.channel_used.clone(),
        seconds: raw.mono.len() as f32 / raw.sample_rate.max(1) as f32,
        raw_peak,
        processed_peak,
        played_on,
        verdict: verdict(raw_peak, processed_peak),
    }
}

fn current_chain(state: &State<'_, AppState>) -> Result<VoiceChainConfig, AppError> {
    Ok(state
        .voice_chain
        .lock()
        .map_err(|_| AppError::Internal("lock voice_chain gagal".into()))?
        .clone())
}

// --------------------------------------------------------------------------
// Rekam
// --------------------------------------------------------------------------

fn push_frames<T: Copy>(
    buf: &Arc<Mutex<Vec<f32>>>,
    data: &[T],
    max_samples: usize,
    conv: impl Fn(T) -> f32,
) {
    if let Ok(mut b) = buf.lock() {
        let room = max_samples.saturating_sub(b.len());
        for &s in data.iter().take(room) {
            b.push(conv(s));
        }
    }
}

#[tauri::command]
pub fn voice_test_start(input_device_id: String) -> Result<(), AppError> {
    stop_playback_inner();

    let rec_lock = ACTIVE_REC.get_or_init(|| Mutex::new(None));
    let mut guard = rec_lock
        .lock()
        .map_err(|_| AppError::Internal("recording lock gagal".into()))?;
    if let Some(prev) = guard.take() {
        prev.stop.store(true, Ordering::Relaxed);
        let _ = prev.handle.join();
    }

    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();

    // Hasil pembukaan stream dikirim balik supaya error (mis. device tidak ada,
    // izin ditolak) muncul di UI saat klik Record, bukan hilang di thread.
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), AppError>>();

    let handle = thread::spawn(move || -> Result<RawRecording, AppError> {
        #[cfg(target_os = "windows")]
        {
            let buf = Arc::new(Mutex::new(Vec::<f32>::with_capacity(48_000 * 2 * 5)));
            let b = buf.clone();
            let s = stop_flag.clone();
            let stream = match WasapiCaptureStream::start(
                &input_device_id,
                CaptureMode::RawPreferred,
                None,
                None,
                move |d: &[f32], ch: usize| {
                    if !s.load(Ordering::Relaxed) {
                        let max_samples = 48_000 * ch.max(1) * MAX_RECORD_SECONDS;
                        push_frames(&b, d, max_samples, |x| x);
                    }
                },
            ) {
                Ok(st) => {
                    let _ = ready_tx.send(Ok(()));
                    st
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(AppError::Internal(inner_msg(&e))));
                    return Err(e);
                }
            };

            let info = stream.info.clone();
            while !stop_flag.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(20));
            }
            drop(stream);

            let interleaved = buf.lock().map(|b| b.clone()).unwrap_or_default();
            let (mono, channel_used) = pick_best_mono(&interleaved, info.channels);
            let device_name = if info.raw_mode_active {
                format!("{} [RAW]", info.device_name)
            } else {
                info.device_name
            };
            return Ok(RawRecording {
                sample_rate: info.sample_rate,
                mono,
                channels: info.channels,
                channel_used,
                device_name,
            });
        }

        #[cfg(not(target_os = "windows"))]
        {
            let setup = || -> Result<(cpal::Stream, Arc<Mutex<Vec<f32>>>, u32, usize, String), AppError> {
                let dev = devices::find_input_device(&input_device_id)?;
                let device_name = dev.name().unwrap_or_else(|_| "Unknown".into());
                let cfg = dev
                    .default_input_config()
                    .map_err(|e| AppError::Internal(format!("config input gagal: {e}")))?;
                let sr = cfg.sample_rate().0;
                let ch = cfg.channels().max(1) as usize;
                let max_samples = sr as usize * ch * MAX_RECORD_SECONDS;
                let buf = Arc::new(Mutex::new(Vec::<f32>::with_capacity(sr as usize * ch * 5)));
                let b = buf.clone();
                let s = stop_flag.clone();
                let err_cb = |e: cpal::StreamError| tracing::error!("voice test mic stream error: {e}");

                let stream = match cfg.sample_format() {
                    cpal::SampleFormat::F32 => dev.build_input_stream(
                        &cfg.into(),
                        move |d: &[f32], _| {
                            if !s.load(Ordering::Relaxed) {
                                push_frames(&b, d, max_samples, |x| x);
                            }
                        },
                        err_cb,
                        None,
                    ),
                    cpal::SampleFormat::I16 => dev.build_input_stream(
                        &cfg.into(),
                        move |d: &[i16], _| {
                            if !s.load(Ordering::Relaxed) {
                                push_frames(&b, d, max_samples, |x| x as f32 / 32768.0);
                            }
                        },
                        err_cb,
                        None,
                    ),
                    cpal::SampleFormat::U16 => dev.build_input_stream(
                        &cfg.into(),
                        move |d: &[u16], _| {
                            if !s.load(Ordering::Relaxed) {
                                push_frames(&b, d, max_samples, |x| (x as f32 - 32768.0) / 32768.0);
                            }
                        },
                        err_cb,
                        None,
                    ),
                    other => {
                        return Err(AppError::Internal(format!(
                            "format sample belum didukung: {other:?}"
                        )))
                    }
                }
                .map_err(|e| AppError::Internal(format!("gagal membuka mic ({device_name}): {e}")))?;

                stream
                    .play()
                    .map_err(|e| AppError::Internal(format!("gagal memulai mic: {e}")))?;
                Ok((stream, buf, sr, ch, device_name))
            };

            let (stream, buf, sr, ch, device_name) = match setup() {
                Ok(v) => {
                    let _ = ready_tx.send(Ok(()));
                    v
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(AppError::Internal(inner_msg(&e))));
                    return Err(e);
                }
            };

            while !stop_flag.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(20));
            }
            drop(stream);

            let interleaved = buf.lock().map(|b| b.clone()).unwrap_or_default();
            let (mono, channel_used) = pick_best_mono(&interleaved, ch);
            Ok(RawRecording {
                sample_rate: sr,
                mono,
                channels: ch,
                channel_used,
                device_name,
            })
        }
    });

    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => {
            *guard = Some(ActiveRecording { stop, handle });
            Ok(())
        }
        Ok(Err(e)) => {
            let _ = handle.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            Err(AppError::Internal(
                "mic tidak merespons dalam 5 detik (cek izin mikrofon Windows)".into(),
            ))
        }
    }
}

#[tauri::command]
pub async fn voice_test_stop(state: State<'_, AppState>) -> Result<TestStats, AppError> {
    let rec = {
        let rec_lock = ACTIVE_REC.get_or_init(|| Mutex::new(None));
        let mut guard = rec_lock
            .lock()
            .map_err(|_| AppError::Internal("recording lock gagal".into()))?;
        guard.take()
    }
    .ok_or_else(|| AppError::Validation("tidak ada rekaman aktif".into()))?;

    rec.stop.store(true, Ordering::Relaxed);
    let raw = tauri::async_runtime::spawn_blocking(move || {
        rec.handle
            .join()
            .map_err(|_| AppError::Internal("thread rekaman panic".into()))?
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))??;

    if raw.mono.is_empty() {
        return Err(AppError::Validation(
            "tidak ada audio tertangkap dari mic (cek device input atau izin mikrofon Windows)"
                .into(),
        ));
    }

    let chain = current_chain(&state)?;
    let processed = process_chain(raw.sample_rate, &raw.mono, &chain);
    let stats = build_stats(&raw, &processed, None);

    let cache = LAST_RAW_REC.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = cache.lock() {
        *g = Some(raw);
    }
    Ok(stats)
}

/// WAV hasil proses (fallback untuk `<audio>` di UI / untuk disimpan).
#[tauri::command]
pub fn voice_test_render(state: State<'_, AppState>) -> Result<tauri::ipc::Response, AppError> {
    let raw = last_raw()?;
    let chain = current_chain(&state)?;
    let processed = process_chain(raw.sample_rate, &raw.mono, &chain);
    Ok(tauri::ipc::Response::new(to_wav(raw.sample_rate, &processed)))
}

fn last_raw() -> Result<RawRecording, AppError> {
    let cache = LAST_RAW_REC.get_or_init(|| Mutex::new(None));
    let guard = cache
        .lock()
        .map_err(|_| AppError::Internal("cache lock gagal".into()))?;
    guard
        .clone()
        .ok_or_else(|| AppError::Validation("rekam sampel suara dulu".into()))
}

// --------------------------------------------------------------------------
// Putar (Rust -> cpal -> device pilihan)
// --------------------------------------------------------------------------

fn resample_linear(input: &[f32], from_hz: u32, to_hz: u32) -> Vec<f32> {
    if from_hz == to_hz || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from_hz as f64 / to_hz as f64;
    let out_len = (input.len() as f64 / ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let i0 = pos as usize;
        let i1 = (i0 + 1).min(input.len() - 1);
        let frac = (pos - i0 as f64) as f32;
        out.push(input[i0] + (input[i1] - input[i0]) * frac);
    }
    out
}

fn build_out<T>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    samples: Vec<f32>,
    ch: usize,
    done: Arc<AtomicBool>,
) -> Result<cpal::Stream, AppError>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut pos = 0usize;
    dev.build_output_stream(
        cfg,
        move |data: &mut [T], _| {
            for frame in data.chunks_mut(ch) {
                let v = if pos < samples.len() {
                    let s = samples[pos];
                    pos += 1;
                    s
                } else {
                    done.store(true, Ordering::Relaxed);
                    0.0
                };
                for o in frame.iter_mut() {
                    *o = T::from_sample(v);
                }
            }
        },
        |e| tracing::error!("voice test playback stream error: {e}"),
        None,
    )
    .map_err(|e| AppError::Internal(format!("gagal membuka output: {e}")))
}

fn stop_playback_inner() {
    let lock = ACTIVE_PLAY.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = lock.lock() {
        if let Some(p) = g.take() {
            p.stop.store(true, Ordering::Relaxed);
            let _ = p.handle.join();
        }
    }
}

/// Render ulang dengan chain saat ini lalu putar ke `output_device_id`
/// (None / "default" = default Windows). Sekaligus berfungsi sebagai "Re-apply FX".
#[tauri::command]
pub fn voice_test_play(
    state: State<'_, AppState>,
    output_device_id: Option<String>,
) -> Result<TestStats, AppError> {
    let raw = last_raw()?;
    let chain = current_chain(&state)?;
    let processed = process_chain(raw.sample_rate, &raw.mono, &chain);

    stop_playback_inner();

    let wanted = output_device_id.unwrap_or_default();
    let dev = devices::find_output_device(&wanted)?;
    let dev_name = dev.name().unwrap_or_else(|_| "Unknown".into());
    let out_cfg = dev
        .default_output_config()
        .map_err(|e| AppError::Internal(format!("config output gagal: {e}")))?;
    let out_rate = out_cfg.sample_rate().0;
    let out_ch = out_cfg.channels().max(1) as usize;
    let fmt = out_cfg.sample_format();
    let stream_cfg: cpal::StreamConfig = out_cfg.into();

    let samples = resample_linear(&processed, raw.sample_rate, out_rate);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = stop.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), AppError>>();

    let handle = thread::spawn(move || {
        #[cfg(target_os = "windows")]
        unsafe {
            #[link(name = "ole32")]
            extern "system" {
                fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_co_init: u32) -> i32;
            }
            const COINIT_MULTITHREADED: u32 = 0x0;
            let _ = CoInitializeEx(std::ptr::null_mut(), COINIT_MULTITHREADED);
        }

        let done = Arc::new(AtomicBool::new(false));
        let built = match fmt {
            cpal::SampleFormat::F32 => build_out::<f32>(&dev, &stream_cfg, samples, out_ch, done.clone()),
            cpal::SampleFormat::I16 => build_out::<i16>(&dev, &stream_cfg, samples, out_ch, done.clone()),
            cpal::SampleFormat::U16 => build_out::<u16>(&dev, &stream_cfg, samples, out_ch, done.clone()),
            other => Err(AppError::Internal(format!(
                "format output belum didukung: {other:?}"
            ))),
        };
        let stream = match built.and_then(|s| {
            s.play()
                .map_err(|e| AppError::Internal(format!("gagal memulai output: {e}")))?;
            Ok(s)
        }) {
            Ok(s) => {
                let _ = ready_tx.send(Ok(()));
                s
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        while !done.load(Ordering::Relaxed) && !stop_t.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(20));
        }
        // Beri waktu buffer perangkat untuk menghabiskan ekor suara.
        if !stop_t.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(250));
        }
        drop(stream);
    });

    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            let _ = handle.join();
            return Err(e);
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            return Err(AppError::Internal("output tidak merespons dalam 5 detik".into()));
        }
    }

    let lock = ACTIVE_PLAY.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = lock.lock() {
        *g = Some(ActivePlayback { stop, handle });
    }
    Ok(build_stats(&raw, &processed, Some(dev_name)))
}

#[tauri::command]
pub fn voice_test_stop_playback() -> Result<(), AppError> {
    stop_playback_inner();
    Ok(())
}


// --------------------------------------------------------------------------
// Scan semua mic: rekam tiap input device bersamaan, tampilkan peak masing-masing.
// --------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ScanResult {
    /// Sama dengan `DeviceInfo.id` (nama device), bisa dipakai langsung sebagai input.
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate: u32,
    pub channels: usize,
    pub peak: f32,
    pub error: Option<String>,
}

#[cfg(target_os = "windows")]
fn scan_one_windows(name: String, is_default: bool, dur: Duration) -> ScanResult {
    let peak_bits = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let pb = peak_bits.clone();
    let stream = match WasapiCaptureStream::start(
        &name,
        CaptureMode::RawPreferred,
        None,
        None,
        move |d: &[f32], _| {
            let mut m = f32::from_bits(pb.load(Ordering::Relaxed));
            for &s in d {
                m = m.max(s.abs());
            }
            pb.store(m.to_bits(), Ordering::Relaxed);
        },
    ) {
        Ok(st) => st,
        Err(e) => {
            return ScanResult {
                id: name.clone(),
                name,
                is_default,
                sample_rate: 0,
                channels: 0,
                peak: 0.0,
                error: Some(inner_msg(&e)),
            };
        }
    };

    let info = stream.info.clone();
    thread::sleep(dur);
    drop(stream);

    ScanResult {
        id: name.clone(),
        name,
        is_default,
        sample_rate: info.sample_rate,
        channels: info.channels,
        peak: f32::from_bits(peak_bits.load(Ordering::Relaxed)),
        error: None,
    }
}

#[cfg(not(target_os = "windows"))]
fn scan_one(dev: cpal::Device, name: String, is_default: bool, dur: Duration) -> ScanResult {
    let fail = |sr: u32, ch: usize, msg: String| ScanResult {
        id: name.clone(),
        name: name.clone(),
        is_default,
        sample_rate: sr,
        channels: ch,
        peak: 0.0,
        error: Some(msg),
    };

    let cfg = match dev.default_input_config() {
        Ok(c) => c,
        Err(e) => return fail(0, 0, format!("config gagal: {e}")),
    };
    let sr = cfg.sample_rate().0;
    let ch = cfg.channels() as usize;
    let peak_bits = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let pb = peak_bits.clone();
    let err_cb = |e: cpal::StreamError| tracing::error!("scan stream error: {e}");

    fn upd(pb: &std::sync::atomic::AtomicU32, data: impl Iterator<Item = f32>) {
        let mut m = f32::from_bits(pb.load(Ordering::Relaxed));
        for s in data {
            m = m.max(s.abs());
        }
        pb.store(m.to_bits(), Ordering::Relaxed);
    }

    let built = match cfg.sample_format() {
        cpal::SampleFormat::F32 => dev.build_input_stream(
            &cfg.into(),
            move |d: &[f32], _| upd(&pb, d.iter().copied()),
            err_cb,
            None,
        ),
        cpal::SampleFormat::I16 => dev.build_input_stream(
            &cfg.into(),
            move |d: &[i16], _| upd(&pb, d.iter().map(|&x| x as f32 / 32768.0)),
            err_cb,
            None,
        ),
        cpal::SampleFormat::U16 => dev.build_input_stream(
            &cfg.into(),
            move |d: &[u16], _| upd(&pb, d.iter().map(|&x| (x as f32 - 32768.0) / 32768.0)),
            err_cb,
            None,
        ),
        other => return fail(sr, ch, format!("format belum didukung: {other:?}")),
    };
    let stream = match built {
        Ok(s) => s,
        Err(e) => return fail(sr, ch, format!("gagal dibuka: {e}")),
    };
    if let Err(e) = stream.play() {
        return fail(sr, ch, format!("gagal start: {e}"));
    }
    thread::sleep(dur);
    drop(stream);

    ScanResult {
        id: name.clone(),
        name,
        is_default,
        sample_rate: sr,
        channels: ch,
        peak: f32::from_bits(peak_bits.load(Ordering::Relaxed)),
        error: None,
    }
}

/// Rekam SEMUA input device secara bersamaan selama `seconds` (default 2 dtk).
/// Bicara ke mic saat scan berjalan; device dengan peak > 1% adalah yang hidup.
#[tauri::command]
pub async fn voice_test_scan(seconds: Option<f32>) -> Result<Vec<ScanResult>, AppError> {
    let dur = Duration::from_millis((seconds.unwrap_or(2.0).clamp(0.5, 6.0) * 1000.0) as u64);

    tauri::async_runtime::spawn_blocking(move || -> Result<Vec<ScanResult>, AppError> {
        #[cfg(target_os = "windows")]
        {
            let list = devices::list_input_devices()?;
            let mut handles = Vec::new();
            for d in list {
                handles.push(thread::spawn(move || {
                    scan_one_windows(d.name, d.is_default, dur)
                }));
            }
            let mut out: Vec<ScanResult> =
                handles.into_iter().filter_map(|h| h.join().ok()).collect();
            out.sort_by(|a, b| b.peak.total_cmp(&a.peak));
            return Ok(out);
        }

        #[cfg(not(target_os = "windows"))]
        {
            use cpal::traits::HostTrait;
            let host = cpal::default_host();
            let default_name = host.default_input_device().and_then(|d| d.name().ok());
            let devs = host
                .input_devices()
                .map_err(|e| AppError::Internal(format!("gagal enumerasi input: {e}")))?;

            let mut handles = Vec::new();
            for dev in devs {
                let name = dev.name().unwrap_or_else(|_| "Unknown Input".into());
                let is_default = default_name.as_deref() == Some(name.as_str());
                handles.push(thread::spawn(move || scan_one(dev, name, is_default, dur)));
            }

            let mut out: Vec<ScanResult> =
                handles.into_iter().filter_map(|h| h.join().ok()).collect();
            out.sort_by(|a, b| b.peak.total_cmp(&a.peak));
            Ok(out)
        }
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?
}


// --------------------------------------------------------------------------
// Probe konfigurasi: coba beberapa kombinasi stream pada satu device.
// --------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ProbeResult {
    pub label: String,
    pub channels: u16,
    pub sample_rate: u32,
    pub format: String,
    pub peak: f32,
    pub error: Option<String>,
}

#[cfg(not(target_os = "windows"))]
fn measure_peak(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    fmt: cpal::SampleFormat,
    dur: Duration,
) -> Result<f32, String> {
    let peak_bits = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let pb = peak_bits.clone();
    let err_cb = |e: cpal::StreamError| tracing::error!("probe stream error: {e}");

    fn upd(pb: &std::sync::atomic::AtomicU32, data: impl Iterator<Item = f32>) {
        let mut m = f32::from_bits(pb.load(Ordering::Relaxed));
        for s in data {
            m = m.max(s.abs());
        }
        pb.store(m.to_bits(), Ordering::Relaxed);
    }

    let built = match fmt {
        cpal::SampleFormat::F32 => dev.build_input_stream(
            cfg,
            move |d: &[f32], _| upd(&pb, d.iter().copied()),
            err_cb,
            None,
        ),
        cpal::SampleFormat::I16 => dev.build_input_stream(
            cfg,
            move |d: &[i16], _| upd(&pb, d.iter().map(|&x| x as f32 / 32768.0)),
            err_cb,
            None,
        ),
        cpal::SampleFormat::U16 => dev.build_input_stream(
            cfg,
            move |d: &[u16], _| upd(&pb, d.iter().map(|&x| (x as f32 - 32768.0) / 32768.0)),
            err_cb,
            None,
        ),
        other => return Err(format!("format {other:?} dilewati")),
    };
    let stream = built.map_err(|e| format!("gagal dibuka: {e}"))?;
    stream.play().map_err(|e| format!("gagal start: {e}"))?;
    thread::sleep(dur);
    drop(stream);
    Ok(f32::from_bits(peak_bits.load(Ordering::Relaxed)))
}

/// Coba beberapa konfigurasi pada SATU device. Bicara terus selama probe berjalan.
#[tauri::command]
pub async fn voice_test_probe(input_device_id: String) -> Result<Vec<ProbeResult>, AppError> {
    tauri::async_runtime::spawn_blocking(move || -> Result<Vec<ProbeResult>, AppError> {
        #[cfg(target_os = "windows")]
        {
            let trials: [(&str, CaptureMode, Option<u32>, Option<u32>); 6] = [
                ("WASAPI RAW (Bypass OEM APO) · Default Buffer", CaptureMode::RawPreferred, None, None),
                ("WASAPI RAW (Bypass OEM APO) · 256 frames", CaptureMode::RawPreferred, Some(256), None),
                ("WASAPI RAW (Bypass OEM APO) · 48000 Hz", CaptureMode::RawPreferred, None, Some(48_000)),
                ("WASAPI RAW (Bypass OEM APO) · 44100 Hz", CaptureMode::RawPreferred, None, Some(44_100)),
                ("WASAPI RAW (Bypass OEM APO) · 16000 Hz", CaptureMode::RawPreferred, None, Some(16_000)),
                ("WASAPI Default APO (Nahimic/SST)", CaptureMode::DefaultApo, None, None),
            ];

            let mut out = Vec::new();
            for (title, mode, frames, rate) in trials {
                let peak_bits = Arc::new(std::sync::atomic::AtomicU32::new(0));
                let pb = peak_bits.clone();
                match WasapiCaptureStream::start(
                    &input_device_id,
                    mode,
                    frames,
                    rate,
                    move |d: &[f32], _| {
                        let mut m = f32::from_bits(pb.load(Ordering::Relaxed));
                        for &s in d {
                            m = m.max(s.abs());
                        }
                        pb.store(m.to_bits(), Ordering::Relaxed);
                    },
                ) {
                    Ok(st) => {
                        let info = st.info.clone();
                        thread::sleep(Duration::from_millis(850));
                        drop(st);
                        let peak = f32::from_bits(peak_bits.load(Ordering::Relaxed));
                        out.push(ProbeResult {
                            label: format!(
                                "{title} -> {}ch {}Hz {}bit{}",
                                info.channels,
                                info.sample_rate,
                                info.bits_per_sample,
                                if info.raw_mode_active { " [RAW]" } else { "" }
                            ),
                            channels: info.channels as u16,
                            sample_rate: info.sample_rate,
                            format: format!("{}bit", info.bits_per_sample),
                            peak,
                            error: None,
                        });
                    }
                    Err(e) => {
                        out.push(ProbeResult {
                            label: title.into(),
                            channels: 0,
                            sample_rate: rate.unwrap_or(0),
                            format: "-".into(),
                            peak: 0.0,
                            error: Some(inner_msg(&e)),
                        });
                    }
                }
            }
            return Ok(out);
        }

        #[cfg(not(target_os = "windows"))]
        {
            let dev = devices::find_input_device(&input_device_id)?;
            let mut combos: Vec<(u16, u32, cpal::SampleFormat, Option<u32>)> = Vec::new();
            let mut push = |c: (u16, u32, cpal::SampleFormat, Option<u32>)| {
                if !combos.contains(&c) {
                    combos.push(c);
                }
            };

            if let Ok(def) = dev.default_input_config() {
                let c = (def.channels(), def.sample_rate().0, def.sample_format(), None);
                push(c);
                push((c.0, c.1, c.2, Some(512)));
                if c.0 != 1 {
                    push((1, c.1, c.2, None));
                }
            }
            if let Ok(ranges) = dev.supported_input_configs() {
                for r in ranges {
                    let (lo, hi) = (r.min_sample_rate().0, r.max_sample_rate().0);
                    for want in [16_000u32, 44_100, 48_000] {
                        if want >= lo && want <= hi {
                            push((r.channels(), want, r.sample_format(), None));
                        }
                    }
                    push((r.channels(), lo, r.sample_format(), None));
                    push((r.channels(), hi, r.sample_format(), None));
                }
            }
            combos.truncate(14);

            let mut out = Vec::new();
            for (ch, sr, fmt, buf) in combos {
                let cfg = cpal::StreamConfig {
                    channels: ch,
                    sample_rate: cpal::SampleRate(sr),
                    buffer_size: match buf {
                        Some(n) => cpal::BufferSize::Fixed(n),
                        None => cpal::BufferSize::Default,
                    },
                };
                let label = format!(
                    "{ch}ch {sr}Hz {fmt:?}{}",
                    buf.map(|n| format!(" buffer={n}")).unwrap_or_default()
                );
                match measure_peak(&dev, &cfg, fmt, Duration::from_millis(900)) {
                    Ok(peak) => out.push(ProbeResult {
                        label,
                        channels: ch,
                        sample_rate: sr,
                        format: format!("{fmt:?}"),
                        peak,
                        error: None,
                    }),
                    Err(e) => out.push(ProbeResult {
                        label,
                        channels: ch,
                        sample_rate: sr,
                        format: format!("{fmt:?}"),
                        peak: 0.0,
                        error: Some(e),
                    }),
                }
            }
            Ok(out)
        }
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_mono_survives_antiphase_stereo() {
        // Channel 2 = kebalikan channel 1: rata-rata = 0, tapi satu channel harus dipilih.
        let mut inter = Vec::new();
        for i in 0..1000 {
            let s = (i as f32 * 0.05).sin() * 0.3;
            inter.push(s);
            inter.push(-s);
        }
        let (mono, _) = pick_best_mono(&inter, 2);
        assert!(peak(&mono) > 0.25);
    }

    #[test]
    fn resample_changes_length() {
        let x = vec![0.5f32; 4410];
        let y = resample_linear(&x, 44_100, 48_000);
        assert!((y.len() as i32 - 4800).abs() <= 2);
    }

    #[test]
    fn verdict_flags_silent_raw() {
        assert!(verdict(0.0, 0.0).contains("SENYAP"));
        assert!(verdict(0.3, 0.001).contains("DSP"));
    }
}
