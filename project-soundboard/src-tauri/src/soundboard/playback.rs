//! Hybrid Soundboard Playback Engine Phase 1 (blueprint §3.2):
//! - Preload PCM ke RAM untuk sound < 30 detik (`DecodeStrategy::PreloadRam`)
//! - Streaming decode via worker thread ke lock-free SPSC ring buffer untuk
//!   sound >= 30 detik (`DecodeStrategy::StreamRingBuffer`)
//! - Simultaneous playback (hingga `MAX_VOICES`), `ParamSmoother`, `MicroFade`
//!   anti-klik, master/per-sound volume, dan soft limiter.

use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, StreamConfig,
};
use serde::{Deserialize, Serialize};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::DecoderOptions,
    errors::Error as SymphoniaError,
    formats::FormatOptions,
    io::MediaSourceStream,
    meta::MetadataOptions,
    probe::Hint,
};

use crate::{
    audio::{
        dsp::{MicroFade, ParamSmoother},
        ring_buffer::{create_spsc, SpscConsumer, SpscProducer},
        INTERNAL_SAMPLE_RATE_HZ,
    },
    error::AppError,
    soundboard::import::decode_audio_f32,
};

/// Ambang hybrid playback: di bawah ini preload PCM ke RAM, di atasnya
/// streaming decode ke ring buffer (blueprint §3.2).
pub const PRELOAD_THRESHOLD_MS: u64 = 30_000;

/// Batas maksimum suara simultan agar CPU tetap stabil (blueprint §3.2).
pub const MAX_VOICES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeStrategy {
    PreloadRam,
    StreamRingBuffer,
}

impl DecodeStrategy {
    pub fn for_duration_ms(duration_ms: u64) -> Self {
        if duration_ms < PRELOAD_THRESHOLD_MS {
            Self::PreloadRam
        } else {
            Self::StreamRingBuffer
        }
    }
}

/// Harus sinkron dengan CHECK constraint `sounds.playback_mode` di SQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackMode {
    OneShot,
    Loop,
    Toggle,
    Hold,
}

impl PlaybackMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "loop" => Self::Loop,
            "toggle" => Self::Toggle,
            "hold" => Self::Hold,
            _ => Self::OneShot,
        }
    }
}

/// Sumber sample stereo interleaved pada `target_rate_hz`.
pub enum VoiceSource {
    Preloaded {
        samples: Arc<Vec<f32>>,
        cursor: usize,
    },
    Streaming {
        rx: SpscConsumer,
        eof: Arc<AtomicBool>,
        stop_worker: Arc<AtomicBool>,
    },
}

pub struct ActiveVoice {
    pub sound_id: String,
    pub mode: PlaybackMode,
    pub source: VoiceSource,
    pub gain_offset_linear: f32,
    pub volume: ParamSmoother,
    pub fade: MicroFade,
    pub stopping: bool,
    pub finished: bool,
}

impl ActiveVoice {
    pub fn new_preloaded(
        sound_id: String,
        samples: Arc<Vec<f32>>,
        mode: PlaybackMode,
        volume: f32,
        gain_offset_db: f64,
        sample_rate_hz: u32,
    ) -> Self {
        Self {
            sound_id,
            mode,
            source: VoiceSource::Preloaded { samples, cursor: 0 },
            gain_offset_linear: 10f32.powf((gain_offset_db as f32) / 20.0),
            volume: ParamSmoother::new(volume.clamp(0.0, 2.0), sample_rate_hz, 8.0),
            fade: MicroFade::new(true, sample_rate_hz, 3.0),
            stopping: false,
            finished: false,
        }
    }

    pub fn new_streaming(
        sound_id: String,
        rx: SpscConsumer,
        eof: Arc<AtomicBool>,
        stop_worker: Arc<AtomicBool>,
        mode: PlaybackMode,
        volume: f32,
        gain_offset_db: f64,
        sample_rate_hz: u32,
    ) -> Self {
        Self {
            sound_id,
            mode,
            source: VoiceSource::Streaming {
                rx,
                eof,
                stop_worker,
            },
            gain_offset_linear: 10f32.powf((gain_offset_db as f32) / 20.0),
            volume: ParamSmoother::new(volume.clamp(0.0, 2.0), sample_rate_hz, 8.0),
            fade: MicroFade::new(true, sample_rate_hz, 3.0),
            stopping: false,
            finished: false,
        }
    }

    pub fn begin_stop(&mut self) {
        self.stopping = true;
        self.fade.set_active(false);
        if let VoiceSource::Streaming { stop_worker, .. } = &self.source {
            stop_worker.store(true, Ordering::Release);
        }
    }
}

/// Mixer soundboard real-time safe (tanpa alokasi di `mix_into`).
pub struct SoundboardMixer {
    voices: Vec<ActiveVoice>,
    master_volume: ParamSmoother,
    sample_rate_hz: u32,
    dirty: bool,
}

impl SoundboardMixer {
    pub fn new(sample_rate_hz: u32) -> Self {
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
            master_volume: ParamSmoother::new(1.0, sample_rate_hz, 8.0),
            sample_rate_hz,
            dirty: false,
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        let was = self.dirty;
        self.dirty = false;
        was
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn write_active_ids(&self, out: &mut Vec<String>) {
        out.clear();
        for v in &self.voices {
            if !v.stopping && !v.finished && !out.iter().any(|id| id == &v.sound_id) {
                out.push(v.sound_id.clone());
            }
        }
    }

    pub fn active_count(&self) -> usize {
        self.voices.len()
    }

    pub fn has_active(&self, sound_id: &str) -> bool {
        self.voices
            .iter()
            .any(|v| v.sound_id == sound_id && !v.stopping && !v.finished)
    }

    pub fn add_voice(&mut self, voice: ActiveVoice) {
        if self.voices.len() >= MAX_VOICES {
            // Hentikan suara paling lama jika penuh.
            if let Some(oldest) = self.voices.first_mut() {
                oldest.begin_stop();
            }
            self.voices.remove(0);
        }
        self.voices.push(voice);
        self.dirty = true;
    }

    pub fn stop_sound(&mut self, sound_id: &str) {
        for v in &mut self.voices {
            if v.sound_id == sound_id {
                v.begin_stop();
                self.dirty = true;
            }
        }
    }

    pub fn stop_all(&mut self) {
        for v in &mut self.voices {
            v.begin_stop();
            self.dirty = true;
        }
    }

    pub fn set_sound_volume(&mut self, sound_id: &str, volume: f32) {
        let clamped = volume.clamp(0.0, 2.0);
        for v in &mut self.voices {
            if v.sound_id == sound_id {
                v.volume.set_target(clamped);
            }
        }
    }

    pub fn set_master_volume(&mut self, volume: f32) {
        self.master_volume.set_target(volume.clamp(0.0, 2.0));
    }

    /// Campurkan semua voice aktif ke `out_interleaved` (stereo 2ch).
    pub fn mix_into(&mut self, out_interleaved: &mut [f32], channels: usize) {
        out_interleaved.fill(0.0);
        let ch = channels.max(1);
        let frames = out_interleaved.len() / ch;

        for frame_idx in 0..frames {
            let master = self.master_volume.next();
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;

            for v in &mut self.voices {
                if v.finished {
                    continue;
                }
                let vol = v.volume.next() * v.gain_offset_linear;
                let fade = v.fade.next_gain();
                if v.stopping && fade <= 1e-5 {
                    v.finished = true;
                    continue;
                }

                let (l, r) = match &mut v.source {
                    VoiceSource::Preloaded { samples, cursor } => {
                        if samples.is_empty() {
                            v.finished = true;
                            (0.0, 0.0)
                        } else if *cursor + 1 >= samples.len() {
                            if v.mode == PlaybackMode::Loop && !v.stopping {
                                *cursor = 0;
                                let sl = samples[0];
                                let sr = samples[1];
                                *cursor = 2;
                                (sl, sr)
                            } else {
                                v.finished = true;
                                (0.0, 0.0)
                            }
                        } else {
                            let sl = samples[*cursor];
                            let sr = samples[*cursor + 1];
                            *cursor += 2;
                            (sl, sr)
                        }
                    }
                    VoiceSource::Streaming { rx, eof, .. } => {
                        let mut pair = [0.0f32; 2];
                        let got = rx.pop_slice(&mut pair);
                        if got < 2 {
                            if eof.load(Ordering::Acquire) {
                                v.finished = true;
                            }
                            (0.0, 0.0)
                        } else {
                            (pair[0], pair[1])
                        }
                    }
                };

                let g = vol * fade;
                sum_l += l * g;
                sum_r += r * g;
            }

            let base = frame_idx * ch;
            if ch == 1 {
                out_interleaved[base] = ((sum_l + sum_r) * 0.5 * master).tanh().clamp(-0.98, 0.98);
            } else {
                out_interleaved[base] = (sum_l * master).tanh().clamp(-0.98, 0.98);
                out_interleaved[base + 1] = (sum_r * master).tanh().clamp(-0.98, 0.98);
            }
        }

        let before = self.voices.len();
        self.voices.retain(|v| !v.finished);
        if self.voices.len() != before {
            self.dirty = true;
        }
    }

    pub fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }
}

/// Konversi & resample sederhana (linear) ke stereo `target_rate_hz` untuk preload RAM.
pub fn resample_to_stereo_f32(
    src_rate: u32,
    src_channels: u32,
    src_samples: &[f32],
    target_rate: u32,
) -> Vec<f32> {
    let ch = src_channels.max(1) as usize;
    let src_frames = src_samples.len() / ch;
    if src_frames == 0 {
        return Vec::new();
    }

    if src_rate == target_rate && ch == 2 {
        return src_samples.to_vec();
    }

    let ratio = src_rate as f64 / target_rate.max(1) as f64;
    let out_frames = ((src_frames as f64) / ratio).ceil() as usize;
    let mut out = Vec::with_capacity(out_frames * 2);

    for i in 0..out_frames {
        let pos = i as f64 * ratio;
        let idx0 = (pos.floor() as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (pos - idx0 as f64) as f32;

        let l0 = src_samples[idx0 * ch];
        let r0 = if ch > 1 { src_samples[idx0 * ch + 1] } else { l0 };
        let l1 = src_samples[idx1 * ch];
        let r1 = if ch > 1 { src_samples[idx1 * ch + 1] } else { l1 };

        out.push(l0 + (l1 - l0) * frac);
        out.push(r0 + (r1 - r0) * frac);
    }
    out
}

fn spawn_stream_decoder(
    path: PathBuf,
    target_rate: u32,
    mut tx: SpscProducer,
    eof: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name("sound-stream-decode".into())
        .spawn(move || {
            let Ok(file) = File::open(&path) else {
                eof.store(true, Ordering::Release);
                return;
            };
            let mss = MediaSourceStream::new(Box::new(file), Default::default());
            let mut hint = Hint::new();
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                hint.with_extension(ext);
            }
            let Ok(probed) = symphonia::default::get_probe().format(
                &hint,
                mss,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            ) else {
                eof.store(true, Ordering::Release);
                return;
            };

            let mut format = probed.format;
            let Some(track) = format.default_track() else {
                eof.store(true, Ordering::Release);
                return;
            };
            let track_id = track.id;
            let codec_params = track.codec_params.clone();
            let src_rate = codec_params.sample_rate.unwrap_or(target_rate);
            let src_ch = codec_params.channels.map(|c| c.count() as u32).unwrap_or(2);
            let Ok(mut decoder) =
                symphonia::default::get_codecs().make(&codec_params, &DecoderOptions::default())
            else {
                eof.store(true, Ordering::Release);
                return;
            };

            while !stop.load(Ordering::Relaxed) {
                let packet = match format.next_packet() {
                    Ok(p) => p,
                    Err(SymphoniaError::IoError(ref e))
                        if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                    {
                        break;
                    }
                    Err(SymphoniaError::ResetRequired) => {
                        decoder.reset();
                        continue;
                    }
                    Err(_) => break,
                };
                if packet.track_id() != track_id {
                    continue;
                }
                if let Ok(decoded) = decoder.decode(&packet) {
                    let spec = *decoded.spec();
                    let mut sbuf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                    sbuf.copy_interleaved_ref(decoded);
                    let stereo = resample_to_stereo_f32(
                        src_rate,
                        src_ch,
                        sbuf.samples(),
                        target_rate,
                    );
                    let mut offset = 0;
                    while offset < stereo.len() && !stop.load(Ordering::Relaxed) {
                        let pushed = tx.push_slice(&stereo[offset..]);
                        offset += pushed;
                        if pushed == 0 {
                            thread::sleep(Duration::from_millis(5));
                        }
                    }
                }
            }
            eof.store(true, Ordering::Release);
        })
        .ok();
}

/// Siapkan `ActiveVoice` (preload RAM < 30 dtk atau streaming SPSC >= 30 dtk)
/// pada `target_rate_hz` agar bisa diputar oleh `SoundboardPlayer` maupun
/// unified `AudioEngine`.
pub fn prepare_voice(
    sound_id: String,
    path: &Path,
    duration_ms: u64,
    mode: PlaybackMode,
    volume: f32,
    gain_offset_db: f64,
    target_rate_hz: u32,
) -> Result<ActiveVoice, AppError> {
    let rate = target_rate_hz.max(INTERNAL_SAMPLE_RATE_HZ);
    let voice = match DecodeStrategy::for_duration_ms(duration_ms) {
        DecodeStrategy::PreloadRam => {
            let (src_rate, src_ch, raw) = decode_audio_f32(path)?;
            let stereo = resample_to_stereo_f32(src_rate, src_ch, &raw, target_rate_hz);
            ActiveVoice::new_preloaded(
                sound_id,
                Arc::new(stereo),
                mode,
                volume,
                gain_offset_db,
                target_rate_hz,
            )
        }
        DecodeStrategy::StreamRingBuffer => {
            let (tx, rx) = create_spsc((rate as usize) * 2 * 2);
            let eof = Arc::new(AtomicBool::new(false));
            let stop = Arc::new(AtomicBool::new(false));
            spawn_stream_decoder(
                path.to_path_buf(),
                target_rate_hz,
                tx,
                Arc::clone(&eof),
                Arc::clone(&stop),
            );
            ActiveVoice::new_streaming(
                sound_id,
                rx,
                eof,
                stop,
                mode,
                volume,
                gain_offset_db,
                target_rate_hz,
            )
        }
    };
    Ok(voice)
}

pub enum PlayerCmd {
    Play(ActiveVoice),
    Toggle { sound_id: String, voice: ActiveVoice },
    Stop(String),
    StopAll,
    SetVolume(String, f32),
    SetMasterVolume(f32),
}

/// Player soundboard standalone (CPAL default output) agar playback Phase 1
/// langsung berfungsi tanpa harus menyalakan Voice Changer terlebih dahulu.
pub struct SoundboardPlayer {
    tx: Sender<PlayerCmd>,
    stop_flag: Arc<AtomicBool>,
    host_thread: Option<JoinHandle<()>>,
    sample_rate_hz: u32,
    active_ids: Arc<Mutex<Vec<String>>>,
}

impl SoundboardPlayer {
    pub fn start() -> Result<Self, AppError> {
        let host = cpal::default_host();
        let dev = host
            .default_output_device()
            .ok_or_else(|| AppError::NotFound("tidak ada default output device".into()))?;
        let default_cfg = dev
            .default_output_config()
            .map_err(|e| AppError::Internal(format!("gagal baca config output: {e}")))?;
        let sample_rate_hz = default_cfg.sample_rate().0;

        let (tx, rx) = mpsc::channel();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_host = Arc::clone(&stop_flag);
        let active_ids = Arc::new(Mutex::new(Vec::with_capacity(MAX_VOICES)));
        let active_ids_host = Arc::clone(&active_ids);
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), AppError>>();

        let host_thread = thread::Builder::new()
            .name("soundboard-host".into())
            .spawn(move || {
                Self::run_host(rx, stop_host, active_ids_host, ready_tx);
            })
            .map_err(|e| AppError::Internal(format!("gagal spawn soundboard-host: {e}")))?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                tx,
                stop_flag,
                host_thread: Some(host_thread),
                sample_rate_hz,
                active_ids,
            }),
            Ok(Err(e)) => {
                stop_flag.store(true, Ordering::Release);
                let _ = host_thread.join();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Release);
                let _ = host_thread.join();
                Err(AppError::Internal("soundboard-host berhenti sebelum siap".into()))
            }
        }
    }

    pub fn active_sound_ids(&self) -> Vec<String> {
        self.active_ids
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn run_host(
        rx: Receiver<PlayerCmd>,
        stop_flag: Arc<AtomicBool>,
        active_ids: Arc<Mutex<Vec<String>>>,
        ready_tx: Sender<Result<(), AppError>>,
    ) {
        let init = (|| -> Result<_, AppError> {
            let host = cpal::default_host();
            let dev = host
                .default_output_device()
                .ok_or_else(|| AppError::NotFound("tidak ada default output device".into()))?;
            let default_cfg = dev
                .default_output_config()
                .map_err(|e| AppError::Internal(format!("gagal baca config output: {e}")))?;
            let rate = default_cfg.sample_rate().0;
            let channels = default_cfg.channels().min(2).max(1) as usize;
            let cfg = StreamConfig {
                channels: channels as u16,
                sample_rate: default_cfg.sample_rate(),
                buffer_size: cpal::BufferSize::Default,
            };

            let mut mixer = SoundboardMixer::new(rate);
            let active_ids_cb = Arc::clone(&active_ids);
            let stream = match default_cfg.sample_format() {
                SampleFormat::F32 => dev.build_output_stream(
                    &cfg,
                    move |data: &mut [f32], _| {
                        while let Ok(cmd) = rx.try_recv() {
                            match cmd {
                                PlayerCmd::Play(v) => mixer.add_voice(v),
                                PlayerCmd::Toggle { sound_id, voice } => {
                                    if mixer.has_active(&sound_id) {
                                        mixer.stop_sound(&sound_id);
                                    } else {
                                        mixer.add_voice(voice);
                                    }
                                }
                                PlayerCmd::Stop(id) => mixer.stop_sound(&id),
                                PlayerCmd::StopAll => mixer.stop_all(),
                                PlayerCmd::SetVolume(id, vol) => mixer.set_sound_volume(&id, vol),
                                PlayerCmd::SetMasterVolume(vol) => mixer.set_master_volume(vol),
                            }
                        }
                        mixer.mix_into(data, channels);
                        if mixer.take_dirty() {
                            if let Ok(mut guard) = active_ids_cb.try_lock() {
                                mixer.write_active_ids(&mut guard);
                            } else {
                                mixer.mark_dirty();
                            }
                        }
                    },
                    |err| tracing::error!("soundboard output error: {err}"),
                    None,
                ),
                fmt => {
                    return Err(AppError::Internal(format!(
                        "format output belum didukung: {fmt:?}"
                    )))
                }
            }
            .map_err(|e| AppError::Internal(format!("gagal buat soundboard stream: {e}")))?;

            stream
                .play()
                .map_err(|e| AppError::Internal(format!("gagal play soundboard stream: {e}")))?;
            Ok(stream)
        })();

        match init {
            Ok(stream) => {
                let _ = ready_tx.send(Ok(()));
                while !stop_flag.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(25));
                }
                drop(stream);
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
            }
        }
    }

    pub fn play_file(
        &self,
        sound_id: String,
        path: &Path,
        duration_ms: u64,
        mode: PlaybackMode,
        volume: f32,
        gain_offset_db: f64,
    ) -> Result<(), AppError> {
        let voice = prepare_voice(
            sound_id.clone(),
            path,
            duration_ms,
            mode,
            volume,
            gain_offset_db,
            self.sample_rate_hz,
        )?;

        let cmd = if mode == PlaybackMode::Toggle {
            PlayerCmd::Toggle { sound_id, voice }
        } else {
            PlayerCmd::Play(voice)
        };
        self.tx
            .send(cmd)
            .map_err(|_| AppError::Internal("soundboard player tidak aktif".into()))
    }

    pub fn stop(&self, sound_id: String) -> Result<(), AppError> {
        self.tx
            .send(PlayerCmd::Stop(sound_id))
            .map_err(|_| AppError::Internal("soundboard player tidak aktif".into()))
    }

    pub fn stop_all(&self) -> Result<(), AppError> {
        self.tx
            .send(PlayerCmd::StopAll)
            .map_err(|_| AppError::Internal("soundboard player tidak aktif".into()))
    }

    pub fn set_volume(&self, sound_id: String, volume: f32) -> Result<(), AppError> {
        self.tx
            .send(PlayerCmd::SetVolume(sound_id, volume))
            .map_err(|_| AppError::Internal("soundboard player tidak aktif".into()))
    }

    pub fn set_master_volume(&self, volume: f32) -> Result<(), AppError> {
        self.tx
            .send(PlayerCmd::SetMasterVolume(volume))
            .map_err(|_| AppError::Internal("soundboard player tidak aktif".into()))
    }
}

impl Drop for SoundboardPlayer {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.host_thread.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strategy_switches_at_threshold() {
        assert_eq!(
            DecodeStrategy::for_duration_ms(29_999),
            DecodeStrategy::PreloadRam
        );
        assert_eq!(
            DecodeStrategy::for_duration_ms(30_000),
            DecodeStrategy::StreamRingBuffer
        );
    }

    #[test]
    fn playback_mode_serializes_like_sql_values() {
        assert_eq!(
            serde_json::to_string(&PlaybackMode::OneShot).unwrap(),
            "\"one_shot\""
        );
    }

    #[test]
    fn simultaneous_mixing_and_stop_all_fade() {
        let mut mixer = SoundboardMixer::new(48_000);
        let s1 = Arc::new(vec![0.3f32; 2048]);
        let s2 = Arc::new(vec![0.2f32; 2048]);

        mixer.add_voice(ActiveVoice::new_preloaded(
            "a".into(),
            s1,
            PlaybackMode::OneShot,
            1.0,
            0.0,
            48_000,
        ));
        mixer.add_voice(ActiveVoice::new_preloaded(
            "b".into(),
            s2,
            PlaybackMode::OneShot,
            1.0,
            0.0,
            48_000,
        ));
        assert_eq!(mixer.active_count(), 2);

        let mut out = vec![0.0f32; 512];
        mixer.mix_into(&mut out, 2);
        assert!(out[510].abs() > 0.35);

        mixer.stop_all();
        mixer.mix_into(&mut out, 2);
        assert_eq!(mixer.active_count(), 0);
    }

    #[test]
    fn loop_mode_wraps_around() {
        let mut mixer = SoundboardMixer::new(48_000);
        let samples = Arc::new(vec![0.25f32; 16]); // 8 stereo frames
        mixer.add_voice(ActiveVoice::new_preloaded(
            "loop1".into(),
            samples,
            PlaybackMode::Loop,
            1.0,
            0.0,
            48_000,
        ));
        let mut out = vec![0.0f32; 64]; // 32 stereo frames > 8
        mixer.mix_into(&mut out, 2);
        assert_eq!(mixer.active_count(), 1);
    }

    #[test]
    fn active_ids_auto_clear_after_one_shot_finishes() {
        let mut mixer = SoundboardMixer::new(48_000);
        let samples = Arc::new(vec![0.25f32; 16]); // 8 stereo frames
        mixer.add_voice(ActiveVoice::new_preloaded(
            "s1".into(),
            samples,
            PlaybackMode::OneShot,
            1.0,
            0.0,
            48_000,
        ));
        assert!(mixer.take_dirty());
        let mut ids = Vec::new();
        mixer.write_active_ids(&mut ids);
        assert_eq!(ids, vec!["s1".to_string()]);

        let mut out = vec![0.0f32; 64]; // drains 8 frames and finishes
        mixer.mix_into(&mut out, 2);
        assert!(mixer.take_dirty());
        mixer.write_active_ids(&mut ids);
        assert!(ids.is_empty());
    }
}
