use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Mutex,
    time::Instant,
};

use rusqlite::{params, Connection, OptionalExtension};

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

const ROUTING_SETTING_KEY: &str = "routing_state_v2";

pub fn load_routing_state(conn: &Connection) -> RoutingState {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![ROUTING_SETTING_KEY],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    raw.and_then(|s| serde_json::from_str::<RoutingState>(&s).ok())
        .unwrap_or_default()
}

pub fn save_routing_state(conn: &Connection, routing: &RoutingState) -> Result<(), AppError> {
    let json = serde_json::to_string(routing)
        .map_err(|e| AppError::Internal(format!("gagal serialisasi routing: {e}")))?;
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![ROUTING_SETTING_KEY, json],
    )?;
    Ok(())
}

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
    pub last_hotkey_trigger: Mutex<HashMap<String, Instant>>,
}

impl AppState {
    pub fn init(base_dir: PathBuf) -> Result<Self, AppError> {
        let paths = AppPaths::new(base_dir);
        paths.ensure_dirs()?;
        let mut conn = storage::db::open(&paths.database_file())?;
        presets::seed_builtins(&mut conn)?;
        let initial_routing = load_routing_state(&conn);
        Ok(Self {
            db: Mutex::new(conn),
            paths,
            audio_engine: Mutex::new(None),
            soundboard_player: Mutex::new(None),
            remote_server: Mutex::new(None),
            routing: Mutex::new(initial_routing),
            voice_chain: Mutex::new(VoiceChainConfig::default()),
            last_hotkey_trigger: Mutex::new(HashMap::new()),
        })
    }
}
