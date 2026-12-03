//! Satu audio graph untuk mic, efek, soundboard, mixing, dan routing
//! (blueprint §5). Folder ini sengaja HANYA berisi tipe, konstanta, dan
//! kerangka; tidak ada I/O audio, DSP, atau resampling.
//!
//! Aturan real-time (callback audio dilarang): file/database, network,
//! mutex blocking, alokasi heap berulang, logging sinkron, operasi UI.

pub mod asrc;
pub mod devices;
pub mod dsp;
pub mod engine;
pub mod graph;
pub mod ring_buffer;
#[cfg(target_os = "windows")]
pub mod wasapi_capture;

/// Format pemrosesan internal: float32, 48 kHz (resample bila perangkat beda).
pub const INTERNAL_SAMPLE_RATE_HZ: u32 = 48_000;

/// Ukuran buffer kandidat yang harus diuji (frame). Pilih berdasarkan
/// pengukuran per perangkat, bukan asumsi.
pub const CANDIDATE_BUFFER_FRAMES: [u32; 3] = [128, 256, 480];

/// Rentang parameter smoothing (ms) dan micro-fade (ms) menurut blueprint.
pub const PARAM_SMOOTHING_MS: (u32, u32) = (5, 10);
pub const MICRO_FADE_MS: (u32, u32) = (2, 5);

/// Target latency input -> virtual output. TARGET yang harus dibuktikan
/// lewat pengukuran p50/p95 (Phase 0), bukan klaim.
pub const LATENCY_TARGET_MS: u32 = 50;
