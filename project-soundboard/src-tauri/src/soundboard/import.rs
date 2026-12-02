//! Pipeline import audio Phase 1 (blueprint §3.1):
//!   1. Validasi format (WAV, MP3, OGG, FLAC) & decode lewat Symphonia
//!   2. Hitung durasi, ukuran, LUFS/peak -> `gain_offset_db` otomatis (target -14 LUFS)
//!   3. Salin ke `AppPaths::audio_imported_dir()` dengan ID unik (UUID)
//!   4. INSERT metadata dalam satu transaksi; gagal = rollback + hapus file salinan

use std::{
    fs::{self, File},
    path::Path,
};

use rusqlite::Connection;
use serde::Serialize;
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
    error::AppError,
    storage::{
        sounds::{insert_and_link, NewSound, SoundItem},
        AppPaths,
    },
};

const TARGET_LUFS: f64 = -14.0;

#[derive(Debug, Clone, Serialize)]
pub struct ImportReport {
    pub file_name: String,
    pub duration_ms: Option<u64>,
    pub size_bytes: u64,
    pub status: ImportStatus,
    pub sound: Option<SoundItem>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ImportStatus {
    Pending,
    Imported,
    Failed { reason: String },
}

#[derive(Debug, Clone)]
pub struct AudioAnalysis {
    pub format: String,
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub channels: u32,
    pub loudness_lufs: f64,
    pub peak_db: f64,
    pub gain_offset_db: f64,
}

fn supported_ext(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "wav" | "mp3" | "ogg" | "flac" => Some(ext),
        _ => None,
    }
}

/// Decode file audio dengan Symphonia dan kembalikan `(sample_rate, channels, interleaved_f32)`.
pub fn decode_audio_f32(path: &Path) -> Result<(u32, u32, Vec<f32>), AppError> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| AppError::Validation(format!("format audio tidak didukung: {e}")))?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| AppError::Validation("tidak ada audio track pada file".into()))?;
    let track_id = track.id;
    let codec_params = track.codec_params.clone();

    let sample_rate = codec_params
        .sample_rate
        .ok_or_else(|| AppError::Validation("sample rate audio tidak diketahui".into()))?;
    let channels = codec_params
        .channels
        .map(|c| c.count() as u32)
        .unwrap_or(2)
        .max(1);

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|e| AppError::Validation(format!("decoder tidak tersedia: {e}")))?;

    let mut samples = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => {
                return Err(AppError::Validation(format!("gagal membaca paket audio: {e}")));
            }
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let mut sbuf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                sbuf.copy_interleaved_ref(decoded);
                samples.extend_from_slice(sbuf.samples());
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => {
                return Err(AppError::Validation(format!("gagal decode audio: {e}")));
            }
        }
    }

    if samples.is_empty() {
        return Err(AppError::Validation("file audio kosong".into()));
    }

    Ok((sample_rate, channels, samples))
}

/// Hitung durasi, peak, dan estimasi Integrated Loudness (LUFS) dari file audio.
pub fn analyze_audio_file(path: &Path) -> Result<AudioAnalysis, AppError> {
    let ext = supported_ext(path).ok_or_else(|| {
        AppError::Validation("hanya mendukung format WAV, MP3, OGG, dan FLAC".into())
    })?;
    let (sample_rate, channels, samples) = decode_audio_f32(path)?;
    let frames = samples.len() / channels as usize;
    let duration_ms = ((frames as f64 / sample_rate as f64) * 1000.0).round() as u64;

    let mut peak = 0.0f64;
    let mut sum_sq = 0.0f64;
    for &s in &samples {
        let v = s as f64;
        peak = peak.max(v.abs());
        sum_sq += v * v;
    }

    let mean_sq = (sum_sq / samples.len().max(1) as f64).max(1e-12);
    let loudness_lufs = (-0.691 + 10.0 * mean_sq.log10()).clamp(-70.0, 0.0);
    let peak_db = (20.0 * peak.max(1e-9).log10()).clamp(-96.0, 0.0);
    let gain_offset_db = (TARGET_LUFS - loudness_lufs).clamp(-12.0, 12.0);

    Ok(AudioAnalysis {
        format: ext,
        duration_ms,
        sample_rate,
        channels,
        loudness_lufs,
        peak_db,
        gain_offset_db,
    })
}

/// Import beberapa file audio ke `board_id` dengan penyalinan ke app storage.
pub fn import_files(
    conn: &mut Connection,
    paths: &AppPaths,
    board_id: &str,
    file_paths: &[String],
) -> Vec<ImportReport> {
    let mut reports = Vec::with_capacity(file_paths.len());

    for raw in file_paths {
        let src = Path::new(raw);
        let file_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(raw)
            .to_string();
        let size_bytes = fs::metadata(src).map(|m| m.len()).unwrap_or(0);

        let analysis = match analyze_audio_file(src) {
            Ok(a) => a,
            Err(e) => {
                reports.push(ImportReport {
                    file_name,
                    duration_ms: None,
                    size_bytes,
                    status: ImportStatus::Failed {
                        reason: e.to_string(),
                    },
                    sound: None,
                });
                continue;
            }
        };

        let id = uuid::Uuid::new_v4().to_string();
        let dest_rel = format!("imported/{id}.{}", analysis.format);
        let dest_abs = paths.audio_imported_dir().join(format!("{id}.{}", analysis.format));

        if let Err(e) = fs::copy(src, &dest_abs) {
            reports.push(ImportReport {
                file_name,
                duration_ms: Some(analysis.duration_ms),
                size_bytes,
                status: ImportStatus::Failed {
                    reason: format!("gagal menyalin file: {e}"),
                },
                sound: None,
            });
            continue;
        }

        let display_name = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&file_name)
            .to_string();

        let new_sound = NewSound {
            id: id.clone(),
            name: display_name,
            file_path: dest_rel,
            storage_mode: "copied".into(),
            format: analysis.format,
            duration_ms: analysis.duration_ms,
            size_bytes,
            sample_rate: analysis.sample_rate,
            channels: analysis.channels,
            loudness_lufs: analysis.loudness_lufs,
            peak_db: analysis.peak_db,
            gain_offset_db: analysis.gain_offset_db,
        };

        match insert_and_link(conn, board_id, &new_sound) {
            Ok(item) => {
                reports.push(ImportReport {
                    file_name,
                    duration_ms: Some(analysis.duration_ms),
                    size_bytes,
                    status: ImportStatus::Imported,
                    sound: Some(item),
                });
            }
            Err(e) => {
                let _ = fs::remove_file(&dest_abs);
                reports.push(ImportReport {
                    file_name,
                    duration_ms: Some(analysis.duration_ms),
                    size_bytes,
                    status: ImportStatus::Failed {
                        reason: e.to_string(),
                    },
                    sound: None,
                });
            }
        }
    }

    reports
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{boards, db};
    use std::io::Write;

    fn write_test_wav(path: &Path, sample_rate: u32, frames: usize, amp: f32) {
        let mut f = File::create(path).unwrap();
        let data_bytes = (frames * 2) as u32; // mono i16
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
        f.write_all(&1u16.to_le_bytes()).unwrap(); // mono
        f.write_all(&sample_rate.to_le_bytes()).unwrap();
        f.write_all(&(sample_rate * 2).to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_bytes.to_le_bytes()).unwrap();
        for i in 0..frames {
            let s = ((2.0 * std::f32::consts::PI * 440.0 * i as f32 / sample_rate as f32).sin()
                * amp
                * i16::MAX as f32) as i16;
            f.write_all(&s.to_le_bytes()).unwrap();
        }
    }

    #[test]
    fn import_wav_calculates_lufs_and_copies_file() {
        let tmp = std::env::temp_dir().join(format!("ps_imp_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::new(tmp.clone());
        paths.ensure_dirs().unwrap();

        let wav_path = tmp.join("beep.wav");
        write_test_wav(&wav_path, 48_000, 24_000, 0.5); // 0.5s 440Hz

        let mut conn = db::open_in_memory();
        let board = boards::create(&conn, "Test").unwrap();

        let reports = import_files(
            &mut conn,
            &paths,
            &board.id,
            &[wav_path.to_string_lossy().to_string()],
        );
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].status, ImportStatus::Imported);
        assert_eq!(reports[0].duration_ms, Some(500));

        let sound = reports[0].sound.as_ref().unwrap();
        assert!(sound.loudness_lufs.unwrap() < -3.0);
        let copied_file = paths.root.join("audio").join(&sound.file_path);
        assert!(copied_file.exists());

        let _ = fs::remove_dir_all(tmp);
    }
}
