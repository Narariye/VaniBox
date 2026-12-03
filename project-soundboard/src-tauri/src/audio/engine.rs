//! Phase 0 Real-Time Audio Engine (CPAL/WASAPI Shared Mode + SPSC + ASRC).
//!
//! Arsitektur:
//!   Mic Callback --(in_ring)--> DSP/ASRC Thread --(out_ring)--> Output Callback(s)
//!
//! Kedua OS audio callback hanya menyalin slice `f32` ke/dari SPSC ring buffer
//! tanpa alokasi heap, mutex, disk I/O, atau logging (blueprint §5).

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use cpal::{
    traits::{DeviceTrait, StreamTrait},
    BufferSize, StreamConfig,
};
#[cfg(not(target_os = "windows"))]
use cpal::SampleFormat;

#[cfg(target_os = "windows")]
use crate::audio::wasapi_capture::{CaptureMode, WasapiCaptureStream};
use crate::{
    audio::{
        asrc::{AdaptiveResampler, DriftCompensator, PidDriftCompensator},
        devices::{find_default_physical_output_device, find_output_device},
        graph::RoutingState,
        ring_buffer::create_spsc,
        INTERNAL_SAMPLE_RATE_HZ,
    },
    error::AppError,
    soundboard::playback::{PlayerCmd, SoundboardMixer},
    voice_changer::dsp::{VoiceChainConfig, VoiceDspProcessor},
};

/// Perintah dari thread non-audio ke audio engine.
#[derive(Debug, Clone)]
pub enum EngineCommand {
    PlaySound { sound_id: String, volume: f32 },
    StopSound { sound_id: String },
    StopAll,
    SetMasterVolume(f32),
    SetVoiceBypass(bool),
    SetVoiceMute(bool),
    SetVoiceInputGain(f32),
    SetVoiceToneEnabled(bool),
    SetVoiceChain(VoiceChainConfig),
    SetRouting(RoutingState),
}

/// Statistik real-time Phase 0/2 untuk pengukuran latency, meter & clock drift.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct AudioMetrics {
    pub running: bool,
    pub sample_rate_hz: u32,
    pub buffer_frames: u32,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub fill_pct: f32,
    pub drift_ppm: f64,
    pub input_peak: f32,
    pub output_peak: f32,
    pub clipped: bool,
    pub underruns: u64,
    pub overruns: u64,
}

#[derive(Default)]
struct SharedTelemetry {
    running: AtomicBool,
    bypass: AtomicBool,
    mute: AtomicBool,
    tone_enabled: AtomicBool,
    voice_to_virtual_mic: AtomicBool,
    monitor_voice: AtomicBool,
    soundboard_to_virtual_mic: AtomicBool,
    monitor_soundboard: AtomicBool,
    panic_mute: AtomicBool,
    clipped: AtomicBool,
    /// `f32::to_bits`
    input_gain_bits: AtomicU32,
    input_peak_bits: AtomicU32,
    output_peak_bits: AtomicU32,
    fill_pct_bits: AtomicU32,
    drift_ppm_bits: AtomicU64,
    p50_ms_bits: AtomicU32,
    p95_ms_bits: AtomicU32,
    underruns: AtomicU64,
    overruns: AtomicU64,
}

impl SharedTelemetry {
    fn new() -> Self {
        Self {
            tone_enabled: AtomicBool::new(true),
            voice_to_virtual_mic: AtomicBool::new(true),
            soundboard_to_virtual_mic: AtomicBool::new(true),
            monitor_soundboard: AtomicBool::new(true),
            input_gain_bits: AtomicU32::new(1.0f32.to_bits()),
            ..Default::default()
        }
    }
}

/// Konfigurasi untuk memulai Phase 0 audio spike.
#[derive(Debug, Clone)]
pub struct SpikeConfig {
    pub input_device: String,
    pub virtual_output_device: String,
    pub monitor_output_device: Option<String>,
    pub buffer_frames: u32,
}

/// Handle sisi pengirim (dipertahankan kompatibel dengan scaffold).
#[derive(Clone)]
pub struct EngineHandle {
    tx: Sender<EngineCommand>,
    sound_tx: Sender<PlayerCmd>,
    telemetry: Arc<SharedTelemetry>,
    sample_rate_hz: u32,
    active_sound_ids: Arc<Mutex<Vec<String>>>,
}

impl EngineHandle {
    pub fn channel() -> (Self, Receiver<EngineCommand>) {
        let (tx, rx) = mpsc::channel();
        let (sound_tx, _) = mpsc::channel();
        (
            Self {
                tx,
                sound_tx,
                telemetry: Arc::new(SharedTelemetry::new()),
                sample_rate_hz: INTERNAL_SAMPLE_RATE_HZ,
                active_sound_ids: Arc::new(Mutex::new(Vec::with_capacity(16))),
            },
            rx,
        )
    }

    pub fn active_sound_ids(&self) -> Vec<String> {
        self.active_sound_ids
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    pub fn send_sound(&self, cmd: PlayerCmd) -> Result<(), AppError> {
        self.sound_tx
            .send(cmd)
            .map_err(|_| AppError::Internal("audio engine tidak berjalan".into()))
    }

    pub fn send(&self, cmd: EngineCommand) -> Result<(), AppError> {
        match &cmd {
            EngineCommand::SetVoiceBypass(v) => self.telemetry.bypass.store(*v, Ordering::Relaxed),
            EngineCommand::SetVoiceMute(v) => self.telemetry.mute.store(*v, Ordering::Relaxed),
            EngineCommand::SetVoiceInputGain(g) => {
                self.telemetry
                    .input_gain_bits
                    .store(g.to_bits(), Ordering::Relaxed);
            }
            EngineCommand::SetVoiceToneEnabled(v) => {
                self.telemetry.tone_enabled.store(*v, Ordering::Relaxed)
            }
            EngineCommand::SetRouting(r) => {
                self.telemetry
                    .voice_to_virtual_mic
                    .store(r.voice_to_virtual_mic, Ordering::Relaxed);
                self.telemetry
                    .monitor_voice
                    .store(r.monitor_voice, Ordering::Relaxed);
                self.telemetry
                    .soundboard_to_virtual_mic
                    .store(r.soundboard_to_virtual_mic, Ordering::Relaxed);
                self.telemetry
                    .monitor_soundboard
                    .store(r.monitor_soundboard, Ordering::Relaxed);
                self.telemetry
                    .panic_mute
                    .store(r.panic_mute, Ordering::Relaxed);
            }
            _ => {}
        }
        let _ = self.tx.send(cmd);
        Ok(())
    }
}

/// Instance aktif dari Phase 0 audio engine.
pub struct AudioEngine {
    telemetry: Arc<SharedTelemetry>,
    stop_flag: Arc<AtomicBool>,
    host_thread: Option<JoinHandle<()>>,
    sample_rate_hz: u32,
    buffer_frames: u32,
}

impl AudioEngine {
    /// Mulai capture mic -> DSP/ASRC -> output (virtual mic & opsional monitor).
    ///
    /// `cpal::Stream` adalah `!Send`, sehingga dibuat dan dimiliki oleh thread
    /// `audio-host` tersendiri agar `AudioEngine` tetap `Send + Sync` untuk Tauri `AppState`.
    pub fn start(cfg: SpikeConfig) -> Result<(Self, EngineHandle), AppError> {
        let virt_dev = find_output_device(&cfg.virtual_output_device)?;
        let out_default = virt_dev
            .default_output_config()
            .map_err(|e| AppError::Internal(format!("gagal baca config output: {e}")))?;
        let out_rate = out_default.sample_rate().0;
        let _ = virt_dev;

        let telemetry = Arc::new(SharedTelemetry::new());
        let stop_flag = Arc::new(AtomicBool::new(false));
        let active_sound_ids = Arc::new(Mutex::new(Vec::with_capacity(16)));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (sound_tx, sound_rx) = mpsc::channel();
        let handle = EngineHandle {
            tx: cmd_tx,
            sound_tx,
            telemetry: Arc::clone(&telemetry),
            sample_rate_hz: out_rate,
            active_sound_ids: Arc::clone(&active_sound_ids),
        };

        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), AppError>>();
        let tel_host = Arc::clone(&telemetry);
        let stop_host = Arc::clone(&stop_flag);
        let active_host = Arc::clone(&active_sound_ids);
        let cfg_clone = cfg.clone();

        let host_thread = thread::Builder::new()
            .name("audio-host".into())
            .spawn(move || {
                Self::run_host_loop(
                    cfg_clone,
                    tel_host,
                    stop_host,
                    active_host,
                    cmd_rx,
                    sound_rx,
                    ready_tx,
                );
            })
            .map_err(|e| AppError::Internal(format!("gagal spawn audio-host thread: {e}")))?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok((
                Self {
                    telemetry,
                    stop_flag,
                    host_thread: Some(host_thread),
                    sample_rate_hz: out_rate,
                    buffer_frames: cfg.buffer_frames,
                },
                handle,
            )),
            Ok(Err(e)) => {
                stop_flag.store(true, Ordering::Release);
                let _ = host_thread.join();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Release);
                let _ = host_thread.join();
                Err(AppError::Internal("audio-host thread berhenti sebelum siap".into()))
            }
        }
    }

    fn run_host_loop(
        cfg: SpikeConfig,
        telemetry: Arc<SharedTelemetry>,
        stop_flag: Arc<AtomicBool>,
        active_sound_ids: Arc<Mutex<Vec<String>>>,
        cmd_rx: Receiver<EngineCommand>,
        sound_rx: Receiver<PlayerCmd>,
        ready_tx: Sender<Result<(), AppError>>,
    ) {
        let init = (|| -> Result<_, AppError> {
            let virt_dev = find_output_device(&cfg.virtual_output_device)?;
            let mon_dev = match &cfg.monitor_output_device {
                Some(name) if !name.is_empty() => Some(find_output_device(name)?),
                _ => find_default_physical_output_device(),
            };

            let out_default = virt_dev
                .default_output_config()
                .map_err(|e| AppError::Internal(format!("gagal baca config output: {e}")))?;

            let out_rate = out_default.sample_rate().0;
            let out_channels = out_default.channels().min(2) as usize;
            let chunk_frames = cfg.buffer_frames.max(64) as usize;

            let out_stream_cfg = StreamConfig {
                channels: out_channels as u16,
                sample_rate: out_default.sample_rate(),
                buffer_size: BufferSize::Fixed(cfg.buffer_frames),
            };

            let ring_cap = chunk_frames * out_channels * 8;
            let (mut in_tx, mut in_rx) = create_spsc(chunk_frames * 16);
            let (mut virt_tx, mut virt_rx) = create_spsc(ring_cap);
            let (mut mon_tx_opt, mon_rx_opt) = if mon_dev.is_some() {
                let (tx, rx) = create_spsc(ring_cap);
                (Some(tx), Some(rx))
            } else {
                (None, None)
            };

            telemetry.running.store(true, Ordering::Release);

            let tel_in = Arc::clone(&telemetry);
            #[cfg(target_os = "windows")]
            let (raw_in_stream, in_rate) = {
                let stream = WasapiCaptureStream::start(
                    &cfg.input_device,
                    CaptureMode::RawPreferred,
                    Some(cfg.buffer_frames),
                    None,
                    move |data: &[f32], in_channels: usize| {
                        let ch = in_channels.max(1);
                        let mut mono = [0.0f32; 2048];
                        for chunk in data.chunks(2048 * ch) {
                            let frames = chunk.len() / ch;
                            if frames == 0 {
                                continue;
                            }
                            let mut peak = 0.0f32;
                            if ch == 1 {
                                for (i, &s) in chunk.iter().take(frames).enumerate() {
                                    peak = peak.max(s.abs());
                                    mono[i] = s;
                                }
                            } else {
                                let mut avg_e = 0.0f32;
                                let mut best_ch = 0usize;
                                let mut best_ch_e = -1.0f32;
                                for c in 0..ch {
                                    let mut ce = 0.0f32;
                                    for f in 0..frames {
                                        let v = chunk[f * ch + c];
                                        ce += v * v;
                                    }
                                    if ce > best_ch_e {
                                        best_ch_e = ce;
                                        best_ch = c;
                                    }
                                }
                                for f in 0..frames {
                                    let mut sum = 0.0f32;
                                    for c in 0..ch {
                                        sum += chunk[f * ch + c];
                                    }
                                    let a = sum / ch as f32;
                                    avg_e += a * a;
                                    mono[f] = a;
                                }
                                if best_ch_e > avg_e * 1.25 {
                                    for f in 0..frames {
                                        mono[f] = chunk[f * ch + best_ch];
                                    }
                                }
                                for &s in &mono[..frames] {
                                    peak = peak.max(s.abs());
                                }
                            }
                            let pushed = in_tx.push_slice(&mono[..frames]);
                            if pushed < frames {
                                tel_in.overruns.fetch_add(1, Ordering::Relaxed);
                            }
                            let prev = f32::from_bits(tel_in.input_peak_bits.load(Ordering::Relaxed));
                            let smooth_peak = peak.max(prev * 0.82);
                            tel_in
                                .input_peak_bits
                                .store(smooth_peak.to_bits(), Ordering::Relaxed);
                        }
                    },
                )?;
                let sr = stream.info.sample_rate;
                (stream, sr)
            };

            let tel_out = Arc::clone(&telemetry);
            let virt_stream = virt_dev
                .build_output_stream(
                    &out_stream_cfg,
                    move |data: &mut [f32], _| {
                        let read = virt_rx.pop_slice(data);
                        if read < data.len() {
                            data[read..].fill(0.0);
                            tel_out.underruns.fetch_add(1, Ordering::Relaxed);
                        }
                        let mut peak = 0.0f32;
                        for &s in data.iter() {
                            peak = peak.max(s.abs());
                        }
                        tel_out
                            .output_peak_bits
                            .store(peak.to_bits(), Ordering::Relaxed);
                    },
                    |err| tracing::error!("virtual output stream error: {err}"),
                    None,
                )
                .map_err(|e| AppError::Internal(format!("gagal buat virtual output stream: {e}")))?;

            let mut streams = vec![virt_stream];

            if let (Some(m_dev), Some(mut m_rx)) = (mon_dev, mon_rx_opt) {
                let built_mon = m_dev
                    .default_output_config()
                    .map_err(|e| format!("gagal baca config monitor: {e}"))
                    .and_then(|m_default| {
                        let m_cfg = StreamConfig {
                            channels: out_channels as u16,
                            sample_rate: m_default.sample_rate(),
                            buffer_size: BufferSize::Default,
                        };
                        m_dev
                            .build_output_stream(
                                &m_cfg,
                                move |data: &mut [f32], _| {
                                    let read = m_rx.pop_slice(data);
                                    if read < data.len() {
                                        data[read..].fill(0.0);
                                    }
                                },
                                |err| tracing::error!("monitor stream error: {err}"),
                                None,
                            )
                            .map_err(|e| format!("gagal buat monitor stream: {e}"))
                    });
                match built_mon {
                    Ok(mon_stream) => streams.push(mon_stream),
                    Err(err) => {
                        tracing::warn!("{err} (monitor lokal dilewati, virtual mic tetap aktif)");
                        mon_tx_opt = None;
                    }
                }
            }

            let tel_dsp = Arc::clone(&telemetry);
            let stop_dsp = Arc::clone(&stop_flag);
            let active_dsp = Arc::clone(&active_sound_ids);
            let dsp_thread = thread::Builder::new()
                .name("audio-dsp-asrc".into())
                .spawn(move || {
                    let mut proc = VoiceDspProcessor::new(in_rate.max(INTERNAL_SAMPLE_RATE_HZ));
                    let mut sb_mixer = SoundboardMixer::new(out_rate);
                    let mut drift = PidDriftCompensator::new();
                    let Ok(mut asrc) = AdaptiveResampler::new(in_rate, out_rate, chunk_frames, 1)
                    else {
                        tel_dsp.running.store(false, Ordering::Release);
                        return;
                    };

                    let mut mono_chunk = vec![0.0f32; chunk_frames];
                    let mut resampled_mono = Vec::with_capacity(chunk_frames * 2);
                    let mut sb_interleaved = Vec::with_capacity(chunk_frames * 2 * out_channels);
                    let mut virt_mix_out = Vec::with_capacity(chunk_frames * 2 * out_channels);
                    let mut mon_mix_out = Vec::with_capacity(chunk_frames * 2 * out_channels);
                    let mut latency_ring = [0.0f32; 128];
                    let mut latency_idx = 0usize;
                    let mut latency_filled = 0usize;

                    while !stop_dsp.load(Ordering::Relaxed) {
                        while let Ok(cmd) = cmd_rx.try_recv() {
                            if let EngineCommand::SetVoiceChain(chain) = cmd {
                                proc.apply_config(&chain);
                            }
                        }
                        while let Ok(scmd) = sound_rx.try_recv() {
                            match scmd {
                                PlayerCmd::Play(v) => sb_mixer.add_voice(v),
                                PlayerCmd::Toggle { sound_id, voice } => {
                                    if sb_mixer.has_active(&sound_id) {
                                        sb_mixer.stop_sound(&sound_id);
                                    } else {
                                        sb_mixer.add_voice(voice);
                                    }
                                }
                                PlayerCmd::Stop(id) => sb_mixer.stop_sound(&id),
                                PlayerCmd::StopAll => sb_mixer.stop_all(),
                                PlayerCmd::SetVolume(id, vol) => sb_mixer.set_sound_volume(&id, vol),
                                PlayerCmd::SetMasterVolume(vol) => sb_mixer.set_master_volume(vol),
                            }
                        }

                        proc.set_bypass(tel_dsp.bypass.load(Ordering::Relaxed));
                        let muted = tel_dsp.mute.load(Ordering::Relaxed)
                            || tel_dsp.panic_mute.load(Ordering::Relaxed);
                        proc.set_muted(muted);

                        if in_rx.len() < chunk_frames {
                            thread::sleep(Duration::from_micros(500));
                            continue;
                        }

                        let got = in_rx.pop_slice(&mut mono_chunk);
                        if got < chunk_frames {
                            continue;
                        }

                        proc.process_mono(&mut mono_chunk);
                        tel_dsp.clipped.store(proc.last_clipped, Ordering::Relaxed);

                        let fill_ratio = virt_tx.fill_ratio();
                        let ratio = drift.update(fill_ratio);
                        tel_dsp
                            .fill_pct_bits
                            .store((fill_ratio * 100.0).to_bits(), Ordering::Relaxed);
                        tel_dsp
                            .drift_ppm_bits
                            .store(drift.drift_ppm().to_bits(), Ordering::Relaxed);

                        if asrc
                            .process_interleaved(&mono_chunk, ratio, &mut resampled_mono)
                            .is_err()
                        {
                            continue;
                        }

                        let out_len = resampled_mono.len() * out_channels;
                        sb_interleaved.resize(out_len, 0.0);
                        sb_mixer.mix_into(&mut sb_interleaved, out_channels);
                        if sb_mixer.take_dirty() {
                            if let Ok(mut guard) = active_dsp.try_lock() {
                                sb_mixer.write_active_ids(&mut guard);
                            } else {
                                sb_mixer.mark_dirty();
                            }
                        }

                        let panic = tel_dsp.panic_mute.load(Ordering::Relaxed);
                        let voice_to_vm = tel_dsp.voice_to_virtual_mic.load(Ordering::Relaxed) && !panic;
                        let sb_to_vm = tel_dsp.soundboard_to_virtual_mic.load(Ordering::Relaxed) && !panic;
                        let mon_voice = tel_dsp.monitor_voice.load(Ordering::Relaxed);
                        let mon_sb = tel_dsp.monitor_soundboard.load(Ordering::Relaxed);

                        virt_mix_out.clear();
                        mon_mix_out.clear();
                        for (frame_idx, &v_s) in resampled_mono.iter().enumerate() {
                            for ch in 0..out_channels {
                                let sb_s = sb_interleaved[frame_idx * out_channels + ch];
                                let vm = (if voice_to_vm { v_s } else { 0.0 }
                                    + if sb_to_vm { sb_s } else { 0.0 })
                                    .clamp(-0.98, 0.98);
                                virt_mix_out.push(vm);

                                let mon = (if mon_voice { v_s } else { 0.0 }
                                    + if mon_sb { sb_s } else { 0.0 })
                                    .clamp(-0.98, 0.98);
                                mon_mix_out.push(mon);
                            }
                        }

                        let pushed = virt_tx.push_slice(&virt_mix_out);
                        if pushed < virt_mix_out.len() {
                            tel_dsp.overruns.fetch_add(1, Ordering::Relaxed);
                        }

                        if let Some(ref mut m_tx) = mon_tx_opt {
                            let _ = m_tx.push_slice(&mon_mix_out);
                        }

                        let in_buf_ms = (in_rx.len() as f32 / in_rate as f32) * 1000.0;
                        let out_buf_ms =
                            (fill_ratio * (ring_cap as f32 / out_channels as f32) / out_rate as f32)
                                * 1000.0;
                        let hw_ms = ((chunk_frames * 2) as f32 / out_rate as f32) * 1000.0;
                        let total_ms = in_buf_ms + out_buf_ms + hw_ms;

                        latency_ring[latency_idx] = total_ms;
                        latency_idx = (latency_idx + 1) % latency_ring.len();
                        latency_filled = (latency_filled + 1).min(latency_ring.len());

                        if latency_filled > 0 {
                            let mut sorted = latency_ring[..latency_filled].to_vec();
                            sorted.sort_by(|a, b| a.total_cmp(b));
                            let p50 = sorted[sorted.len() / 2];
                            let p95_idx =
                                ((sorted.len() as f32 * 0.95) as usize).min(sorted.len() - 1);
                            let p95 = sorted[p95_idx];
                            tel_dsp.p50_ms_bits.store(p50.to_bits(), Ordering::Relaxed);
                            tel_dsp.p95_ms_bits.store(p95.to_bits(), Ordering::Relaxed);
                        }
                    }
                    if let Ok(mut guard) = active_dsp.lock() {
                        guard.clear();
                    }
                    tel_dsp.running.store(false, Ordering::Release);
                })
                .map_err(|e| AppError::Internal(format!("gagal spawn DSP thread: {e}")))?;

            for s in &streams {
                s.play()
                    .map_err(|e| AppError::Internal(format!("gagal memulai audio stream: {e}")))?;
            }

            Ok((raw_in_stream, streams, dsp_thread))
        })();

        match init {
            Ok((raw_in_stream, streams, dsp_thread)) => {
                let _ = ready_tx.send(Ok(()));
                while !stop_flag.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(25));
                }
                drop(raw_in_stream);
                drop(streams);
                let _ = dsp_thread.join();
                telemetry.running.store(false, Ordering::Release);
            }
            Err(e) => {
                telemetry.running.store(false, Ordering::Release);
                let _ = ready_tx.send(Err(e));
            }
        }
    }

    pub fn metrics(&self) -> AudioMetrics {
        AudioMetrics {
            running: self.telemetry.running.load(Ordering::Acquire),
            sample_rate_hz: self.sample_rate_hz,
            buffer_frames: self.buffer_frames,
            p50_ms: f32::from_bits(self.telemetry.p50_ms_bits.load(Ordering::Relaxed)),
            p95_ms: f32::from_bits(self.telemetry.p95_ms_bits.load(Ordering::Relaxed)),
            fill_pct: f32::from_bits(self.telemetry.fill_pct_bits.load(Ordering::Relaxed)),
            drift_ppm: f64::from_bits(self.telemetry.drift_ppm_bits.load(Ordering::Relaxed)),
            input_peak: f32::from_bits(self.telemetry.input_peak_bits.load(Ordering::Relaxed)),
            output_peak: f32::from_bits(self.telemetry.output_peak_bits.load(Ordering::Relaxed)),
            clipped: self.telemetry.clipped.load(Ordering::Relaxed),
            underruns: self.telemetry.underruns.load(Ordering::Relaxed),
            overruns: self.telemetry.overruns.load(Ordering::Relaxed),
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.host_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}
