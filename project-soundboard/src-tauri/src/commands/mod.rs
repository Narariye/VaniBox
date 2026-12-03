//! Command Tauri (kontrak awal: blueprint §9). Hanya `boards_*` dan
//! `diagnostics_report` yang berisi logika; sisanya mengembalikan
//! `AppError::NotImplemented` agar frontend bisa menanganinya dengan rapi.

pub mod backup;
pub mod boards;
pub mod diagnostics;
pub mod hotkeys;
pub mod remote;
pub mod routing;
pub mod sounds;
pub mod voice;
pub mod voice_test;
