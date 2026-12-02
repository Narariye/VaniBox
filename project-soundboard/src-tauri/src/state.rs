use std::{path::PathBuf, sync::Mutex};

use rusqlite::Connection;

use crate::{
    audio::{
        engine::{AudioEngine, EngineHandle},
        graph::RoutingState,
    },
    error::AppError,
    remote::RemoteServer,
    soundboard::playback::SoundboardPlayer,
    storage::{self, AppPaths},
    voice_changer::{dsp::VoiceChainConfig, presets},
};

/// State bersama untuk command Tauri.
///
/// `db` hanya boleh dipakai dari thread non-audio. Audio thread tidak pernah
/// memegang koneksi ini (blueprint §5, "Aturan real-time audio").
pub struct AppState {
    pub db: Mutex<Connection>,
    pub paths: AppPaths,
    pub audio_engine: Mutex<Option<(AudioEngine, EngineHandle)>>,
    pub soundboard_player: Mutex<Option<SoundboardPlayer>>,
    pub remote_server: Mutex<Option<RemoteServer>>,
    pub routing: Mutex<RoutingState>,
    pub voice_chain: Mutex<VoiceChainConfig>,
}

impl AppState {
    pub fn init(base_dir: PathBuf) -> Result<Self, AppError> {
        let paths = AppPaths::new(base_dir);
        paths.ensure_dirs()?;
        let mut conn = storage::db::open(&paths.database_file())?;
        presets::seed_builtins(&mut conn)?;
        Ok(Self {
            db: Mutex::new(conn),
            paths,
            audio_engine: Mutex::new(None),
            soundboard_player: Mutex::new(None),
            remote_server: Mutex::new(None),
            routing: Mutex::new(RoutingState::default()),
            voice_chain: Mutex::new(VoiceChainConfig::default()),
        })
    }
}
