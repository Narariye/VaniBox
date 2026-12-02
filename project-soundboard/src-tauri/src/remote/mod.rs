//! Mobile remote (opsional, Phase 5; blueprint §7).
//!
//! Keamanan:
//! - Nonaktif secara default; bind ke `127.0.0.1` sampai `allow_lan = true`.
//! - Pairing dengan token acak; hanya hash SHA-256 token sesi yang disimpan di SQLite.
//! - Whitelist command (`play_sound`, `stop_sound`, `stop_all`, `set_volume`, `select_board`).

use std::{
    net::{SocketAddr, UdpSocket},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State as AxumState,
    },
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Json},
    routing::{get, post},
    Router,
};
use qrcode::{render::svg, QrCode};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

use crate::{
    error::AppError,
    soundboard::playback::{prepare_voice, PlaybackMode, PlayerCmd, SoundboardPlayer},
    state::AppState,
    storage::{boards, sounds},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteConfig {
    pub enabled: bool,
    pub allow_lan: bool,
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            allow_lan: false,
        }
    }
}

/// Satu-satunya aksi yang boleh dikirim remote. Tidak ada file, shell,
/// ataupun perubahan konfigurasi keamanan.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum RemoteCommand {
    PlaySound { sound_id: String },
    StopSound { sound_id: String },
    StopAll,
    SetVolume { volume: f32 },
    SelectBoard { board_id: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub paired_at: String,
    pub last_seen_at: Option<String>,
    pub revoked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RemoteStatus {
    pub running: bool,
    pub allow_lan: bool,
    pub url: Option<String>,
    pub pairing_token: Option<String>,
    pub qr_svg: Option<String>,
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn list_devices(conn: &Connection) -> Result<Vec<PairedDevice>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, paired_at, last_seen_at, revoked_at FROM remote_devices ORDER BY paired_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PairedDevice {
            id: r.get(0)?,
            name: r.get(1)?,
            paired_at: r.get(2)?,
            last_seen_at: r.get(3)?,
            revoked_at: r.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn record_paired_device(
    conn: &Connection,
    name: &str,
    session_token: &str,
) -> Result<String, AppError> {
    let id = uuid::Uuid::new_v4().to_string();
    let hash = hash_token(session_token);
    let clean_name = if name.trim().is_empty() {
        "Mobile Controller"
    } else {
        name.trim()
    };
    conn.execute(
        "INSERT INTO remote_devices (id, name, token_hash, last_seen_at) VALUES (?1, ?2, ?3, datetime('now'))",
        params![id, clean_name, hash],
    )?;
    Ok(id)
}

pub fn revoke_device(conn: &Connection, device_id: &str) -> Result<(), AppError> {
    let changed = conn.execute(
        "UPDATE remote_devices SET revoked_at = datetime('now') WHERE id = ?1",
        params![device_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound(format!("remote device {device_id}")));
    }
    Ok(())
}

pub fn validate_session_token(conn: &Connection, session_token: &str) -> bool {
    let hash = hash_token(session_token);
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM remote_devices WHERE token_hash = ?1 AND revoked_at IS NULL",
            params![hash],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    if let Some(id) = found {
        let _ = conn.execute(
            "UPDATE remote_devices SET last_seen_at = datetime('now') WHERE id = ?1",
            params![id],
        );
        true
    } else {
        false
    }
}

fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

#[derive(Clone)]
struct ServerCtx {
    app: AppHandle,
    pairing_token: String,
    active_board_id: Arc<Mutex<Option<String>>>,
}

pub struct RemoteServer {
    status: RemoteStatus,
    shutdown_tx: Option<oneshot::Sender<()>>,
    thread_handle: Option<JoinHandle<()>>,
}

impl RemoteServer {
    pub fn start(app: AppHandle, allow_lan: bool, port: u16) -> Result<Self, AppError> {
        let bind_ip = if allow_lan { "0.0.0.0" } else { "127.0.0.1" };
        let addr: SocketAddr = format!("{bind_ip}:{port}")
            .parse()
            .map_err(|e| AppError::Validation(format!("alamat bind tidak valid: {e}")))?;

        let pairing_token = uuid::Uuid::new_v4().to_string();
        let display_ip = if allow_lan {
            detect_lan_ip()
        } else {
            "127.0.0.1".to_string()
        };
        let url = format!("http://{display_ip}:{port}/?token={pairing_token}");
        let qr_svg = QrCode::new(url.as_bytes())
            .ok()
            .map(|code| code.render::<svg::Color>().min_dimensions(180, 180).build());

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), AppError>>();

        let ctx = ServerCtx {
            app,
            pairing_token: pairing_token.clone(),
            active_board_id: Arc::new(Mutex::new(None)),
        };

        let thread_handle = thread::Builder::new()
            .name("mobile-remote-http".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                else {
                    let _ = ready_tx.send(Err(AppError::Internal("gagal buat tokio runtime".into())));
                    return;
                };

                rt.block_on(async move {
                    let listener = match tokio::net::TcpListener::bind(addr).await {
                        Ok(l) => l,
                        Err(e) => {
                            let _ = ready_tx.send(Err(AppError::Internal(format!(
                                "gagal bind remote server di {addr}: {e}"
                            ))));
                            return;
                        }
                    };
                    let _ = ready_tx.send(Ok(()));

                    let router = Router::new()
                        .route("/", get(serve_mobile_ui))
                        .route("/api/pair", post(handle_pair))
                        .route("/api/state", get(handle_state))
                        .route("/api/command", post(handle_command))
                        .route("/ws", get(handle_ws))
                        .with_state(ctx);

                    let _ = axum::serve(listener, router)
                        .with_graceful_shutdown(async {
                            let _ = shutdown_rx.await;
                        })
                        .await;
                });
            })
            .map_err(|e| AppError::Internal(format!("gagal spawn remote thread: {e}")))?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                status: RemoteStatus {
                    running: true,
                    allow_lan,
                    url: Some(url),
                    pairing_token: Some(pairing_token),
                    qr_svg,
                },
                shutdown_tx: Some(shutdown_tx),
                thread_handle: Some(thread_handle),
            }),
            Ok(Err(e)) => {
                let _ = thread_handle.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread_handle.join();
                Err(AppError::Internal("remote thread berhenti sebelum siap".into()))
            }
        }
    }

    pub fn status(&self) -> RemoteStatus {
        self.status.clone()
    }

    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.thread_handle.take() {
            let _ = h.join();
        }
        self.status.running = false;
    }
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn serve_mobile_ui() -> Html<&'static str> {
    Html(MOBILE_REMOTE_HTML)
}

#[derive(Deserialize)]
struct PairReq {
    token: String,
    device_name: Option<String>,
}

#[derive(Serialize)]
struct PairRes {
    session_token: String,
}

async fn handle_pair(
    AxumState(ctx): AxumState<ServerCtx>,
    Json(req): Json<PairReq>,
) -> impl IntoResponse {
    if req.token.trim() != ctx.pairing_token {
        return (StatusCode::UNAUTHORIZED, "token pairing salah").into_response();
    }
    let session_token = uuid::Uuid::new_v4().to_string();
    let state = ctx.app.state::<AppState>();
    let Ok(db) = state.db.lock() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(device_id) = record_paired_device(
        &db,
        req.device_name.as_deref().unwrap_or("Mobile Browser"),
        &session_token,
    ) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let _ = ctx
        .app
        .emit("remote_device_paired", serde_json::json!({ "device_id": device_id }));
    Json(PairRes { session_token }).into_response()
}

fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

async fn handle_state(
    AxumState(ctx): AxumState<ServerCtx>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(token) = extract_bearer(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let state = ctx.app.state::<AppState>();
    let Ok(db) = state.db.lock() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !validate_session_token(&db, token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let board_list = boards::list(&db).unwrap_or_default();
    let mut active_id = ctx
        .active_board_id
        .lock()
        .ok()
        .and_then(|g| g.clone());
    if active_id.is_none() || !board_list.iter().any(|b| Some(&b.id) == active_id.as_ref()) {
        active_id = board_list.first().map(|b| b.id.clone());
    }
    let sound_list = match &active_id {
        Some(bid) => sounds::list_for_board(&db, bid, None).unwrap_or_default(),
        None => Vec::new(),
    };
    Json(serde_json::json!({
        "boards": board_list,
        "active_board_id": active_id,
        "sounds": sound_list,
    }))
    .into_response()
}

fn execute_remote_command(ctx: &ServerCtx, cmd: RemoteCommand) -> Result<(), AppError> {
    let state = ctx.app.state::<AppState>();
    match cmd {
        RemoteCommand::SelectBoard { board_id } => {
            if let Ok(mut g) = ctx.active_board_id.lock() {
                *g = Some(board_id);
            }
            Ok(())
        }
        RemoteCommand::StopAll => {
            if let Ok(g) = state.audio_engine.lock() {
                if let Some((_, h)) = g.as_ref() {
                    h.send_sound(PlayerCmd::StopAll)?;
                }
            }
            if let Ok(g) = state.soundboard_player.lock() {
                if let Some(p) = g.as_ref() {
                    p.stop_all()?;
                }
            }
            Ok(())
        }
        RemoteCommand::StopSound { sound_id } => {
            if let Ok(g) = state.audio_engine.lock() {
                if let Some((_, h)) = g.as_ref() {
                    h.send_sound(PlayerCmd::Stop(sound_id.clone()))?;
                }
            }
            if let Ok(g) = state.soundboard_player.lock() {
                if let Some(p) = g.as_ref() {
                    p.stop(sound_id)?;
                }
            }
            Ok(())
        }
        RemoteCommand::SetVolume { volume } => {
            let clamped = volume.clamp(0.0, 2.0);
            if let Ok(g) = state.audio_engine.lock() {
                if let Some((_, h)) = g.as_ref() {
                    h.send_sound(PlayerCmd::SetMasterVolume(clamped))?;
                }
            }
            if let Ok(g) = state.soundboard_player.lock() {
                if let Some(p) = g.as_ref() {
                    p.set_master_volume(clamped)?;
                }
            }
            Ok(())
        }
        RemoteCommand::PlaySound { sound_id } => {
            let item = {
                let db = state
                    .db
                    .lock()
                    .map_err(|_| AppError::Internal("lock db rusak".into()))?;
                sounds::get(&db, &sound_id)?
            };
            let abs: PathBuf = if item.storage_mode == "copied" {
                state.paths.root.join("audio").join(&item.file_path)
            } else {
                PathBuf::from(&item.file_path)
            };
            if let Ok(g) = state.audio_engine.lock() {
                if let Some((_, h)) = g.as_ref() {
                    let voice = prepare_voice(
                        item.id.clone(),
                        &abs,
                        item.duration_ms,
                        PlaybackMode::OneShot,
                        item.volume,
                        item.gain_offset_db,
                        h.sample_rate_hz(),
                    )?;
                    return h.send_sound(PlayerCmd::Play(voice));
                }
            }
            let mut g = state
                .soundboard_player
                .lock()
                .map_err(|_| AppError::Internal("lock player rusak".into()))?;
            if g.is_none() {
                *g = Some(SoundboardPlayer::start()?);
            }
            g.as_ref().unwrap().play_file(
                item.id,
                &abs,
                item.duration_ms,
                PlaybackMode::OneShot,
                item.volume,
                item.gain_offset_db,
            )
        }
    }
}

async fn handle_command(
    AxumState(ctx): AxumState<ServerCtx>,
    headers: HeaderMap,
    Json(cmd): Json<RemoteCommand>,
) -> impl IntoResponse {
    let Some(token) = extract_bearer(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    {
        let state = ctx.app.state::<AppState>();
        let Ok(db) = state.db.lock() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        if !validate_session_token(&db, token) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
    }
    match execute_remote_command(&ctx, cmd) {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct WsQuery {
    session: String,
}

async fn handle_ws(
    AxumState(ctx): AxumState<ServerCtx>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let valid = {
        let state = ctx.app.state::<AppState>();
        state
            .db
            .lock()
            .map(|db| validate_session_token(&db, &q.session))
            .unwrap_or(false)
    };
    if !valid {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    ws.on_upgrade(move |socket| ws_loop(ctx, socket))
}

async fn ws_loop(ctx: ServerCtx, mut socket: WebSocket) {
    while let Some(Ok(msg)) = socket.recv().await {
        if let Message::Text(txt) = msg {
            if let Ok(cmd) = serde_json::from_str::<RemoteCommand>(&txt) {
                let _ = execute_remote_command(&ctx, cmd);
            }
        }
    }
}

const MOBILE_REMOTE_HTML: &str = r#"<!doctype html>
<html lang="en" data-style="signal" class="dark">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no" />
  <title>VaniBox Remote</title>
  <style>
    :root {
      --bg: #f4f6f8;
      --surface: #ffffff;
      --surface-2: #edf0f5;
      --border: #d0d7e2;
      --text: #111827;
      --muted: #5b6475;
      --accent: #2563eb;
      --danger: #dc2626;
      --success: #16a34a;
      --radius: 10px;
      --shadow: 0 1px 3px rgba(15, 23, 42, .08);
    }
    html.dark[data-style="signal"] {
      --bg: #0f1115;
      --surface: #171b22;
      --surface-2: #1f252f;
      --border: #2a323f;
      --text: #f3f4f6;
      --muted: #9ca3af;
      --accent: #3b82f6;
      --danger: #ef4444;
      --success: #22c55e;
      --radius: 8px;
    }
    html[data-style="glass"] {
      --bg: linear-gradient(135deg, #e0ecff 0%, #f5e8ff 50%, #e4f8f4 100%);
      --surface: rgba(255, 255, 255, .72);
      --surface-2: rgba(255, 255, 255, .52);
      --border: rgba(255, 255, 255, .85);
      --text: #0f172a;
      --muted: #475569;
      --accent: #6366f1;
      --danger: #e11d48;
      --success: #10b981;
      --radius: 16px;
      --shadow: 0 8px 24px rgba(31, 41, 55, .08);
    }
    html.dark[data-style="glass"] {
      --bg: radial-gradient(circle at top left, #1e1b4b, #0b1120 60%, #0f172a 100%);
      --surface: rgba(30, 41, 59, .62);
      --surface-2: rgba(15, 23, 42, .55);
      --border: rgba(148, 163, 184, .22);
      --text: #f8fafc;
      --muted: #94a3b8;
      --accent: #818cf8;
      --danger: #f43f5e;
      --success: #34d399;
      --radius: 16px;
      --shadow: 0 8px 32px rgba(0, 0, 0, .35);
    }
    html[data-style="cartoon"] {
      --bg: #fff8e7;
      --surface: #ffffff;
      --surface-2: #fef08a;
      --border: #1e293b;
      --text: #111827;
      --muted: #4b5563;
      --accent: #f97316;
      --danger: #ef4444;
      --success: #22c55e;
      --radius: 14px;
      --shadow: 0 4px 0 #1e293b;
    }
    html.dark[data-style="cartoon"] {
      --bg: #1e1b2e;
      --surface: #2a2540;
      --surface-2: #352f52;
      --border: #0f0d1a;
      --text: #fefce8;
      --muted: #cbd5e1;
      --accent: #fb923c;
      --danger: #f87171;
      --success: #4ade80;
      --radius: 14px;
      --shadow: 0 4px 0 #0f0d1a;
    }
    * { box-sizing: border-box; }
    body {
      font-family: system-ui, -apple-system, sans-serif;
      background: var(--bg);
      color: var(--text);
      margin: 0;
      padding: 1rem;
      min-height: 100vh;
    }
    .header {
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: .75rem;
      margin-bottom: .75rem;
      flex-wrap: wrap;
    }
    h2 { margin: 0; font-size: 1.15rem; letter-spacing: -.01em; }
    .badge {
      font-size: .75rem;
      font-family: ui-monospace, monospace;
      padding: .25rem .6rem;
      border-radius: 999px;
      background: var(--surface);
      border: 1px solid var(--border);
      color: var(--muted);
    }
    .badge.ok { color: var(--success); border-color: var(--success); }
    .row { display: flex; gap: .5rem; flex-wrap: wrap; margin-bottom: .75rem; align-items: center; }
    .card {
      background: var(--surface);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      box-shadow: var(--shadow);
      backdrop-filter: blur(14px);
      padding: .75rem;
      margin-bottom: .75rem;
    }
    html[data-style="cartoon"] .card,
    html[data-style="cartoon"] button {
      border-width: 2px;
    }
    button {
      background: var(--surface);
      color: var(--text);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      box-shadow: var(--shadow);
      padding: .55rem .85rem;
      font-size: .9rem;
      font-weight: 600;
      cursor: pointer;
      touch-action: manipulation;
      transition: transform 110ms cubic-bezier(0.22, 1, 0.36, 1), box-shadow 110ms ease-out;
    }
    button:active { transform: scale(0.96); }
    html[data-style="cartoon"] button:active { transform: translate(1px, 3px); box-shadow: none; }
    .ps-ripple {
      position: fixed;
      width: 40px;
      height: 40px;
      margin: -20px 0 0 -20px;
      border-radius: 999px;
      pointer-events: none;
      z-index: 999;
      border: 2px solid var(--accent);
      opacity: .6;
      transform: scale(.2);
      animation: ps-tap 380ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
    }
    @keyframes ps-tap {
      0% { transform: scale(.2); opacity: .6; }
      100% { transform: scale(2); opacity: 0; }
    }
    button.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
    button.danger { background: var(--danger); border-color: var(--danger); color: #fff; }
    button.chip { font-size: .78rem; padding: .35rem .65rem; }
    .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(136px, 1fr)); gap: .65rem; }
    .tile {
      min-height: 76px;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: .85rem .65rem;
      text-align: center;
      word-break: break-word;
    }
    html[data-style="cartoon"] .tile:nth-child(5n+1) { background: #38bdf8; color: #0f172a; }
    html[data-style="cartoon"] .tile:nth-child(5n+2) { background: #f472b6; color: #0f172a; }
    html[data-style="cartoon"] .tile:nth-child(5n+3) { background: #facc15; color: #0f172a; }
    html[data-style="cartoon"] .tile:nth-child(5n+4) { background: #4ade80; color: #0f172a; }
    html[data-style="cartoon"] .tile:nth-child(5n+5) { background: #a78bfa; color: #0f172a; }
    .vol-wrap { display: flex; align-items: center; gap: .5rem; flex: 1; min-width: 170px; font-size: .85rem; }
    input[type="range"] { flex: 1; accent-color: var(--accent); }
  </style>
</head>
<body>
  <div class="header">
    <div>
      <h2>VaniBox</h2>
      <span id="status" class="badge">Connecting...</span>
    </div>
    <div class="row" style="margin-bottom:0">
      <button class="chip" onclick="setStyle('signal')">Signal</button>
      <button class="chip" onclick="setStyle('glass')">Glass</button>
      <button class="chip" onclick="setStyle('cartoon')">Cartoon</button>
      <button id="modeBtn" class="chip" onclick="toggleMode()">Dark</button>
    </div>
  </div>

  <div class="card row">
    <button class="danger" onclick="sendCmd({cmd:'stop_all'})">STOP ALL</button>
    <label class="vol-wrap">Vol <input id="vol" type="range" min="0" max="1.5" step="0.05" value="1" onchange="sendCmd({cmd:'set_volume',volume:parseFloat(this.value)})" /></label>
  </div>

  <div id="boards" class="row"></div>
  <div id="sounds" class="grid"></div>

  <script>
    const root = document.documentElement;
    function applyTheme() {
      const s = localStorage.getItem('ps_remote_style') || 'signal';
      const m = localStorage.getItem('ps_remote_mode') || 'dark';
      root.setAttribute('data-style', s);
      root.classList.toggle('dark', m === 'dark');
      document.getElementById('modeBtn').textContent = m === 'dark' ? 'Dark' : 'Bright';
    }
    function setStyle(s) { localStorage.setItem('ps_remote_style', s); applyTheme(); }
    function toggleMode() {
      const next = root.classList.contains('dark') ? 'light' : 'dark';
      localStorage.setItem('ps_remote_mode', next);
      applyTheme();
    window.addEventListener('pointerdown', (e) => {
      const r = document.createElement('span');
      r.className = 'ps-ripple';
      r.style.left = e.clientX + 'px';
      r.style.top = e.clientY + 'px';
      document.body.appendChild(r);
      setTimeout(() => r.remove(), 400);
    }, { passive: true });
    }
    applyTheme();
    window.addEventListener('pointerdown', (e) => {
      const r = document.createElement('span');
      r.className = 'ps-ripple';
      r.style.left = e.clientX + 'px';
      r.style.top = e.clientY + 'px';
      document.body.appendChild(r);
      setTimeout(() => r.remove(), 400);
    }, { passive: true });

    let session = localStorage.getItem('ps_session') || '';
    const params = new URLSearchParams(location.search);
    const pairToken = params.get('token');
    async function init() {
      if (pairToken) {
        const res = await fetch('/api/pair', {
          method:'POST',
          headers:{'Content-Type':'application/json'},
          body: JSON.stringify({ token: pairToken, device_name: navigator.userAgent.slice(0,40) })
        });
        if (res.ok) {
          const data = await res.json();
          session = data.session_token;
          localStorage.setItem('ps_session', session);
        }
      }
      await refresh();
    }
    async function refresh() {
      const stEl = document.getElementById('status');
      const res = await fetch('/api/state', { headers: { 'Authorization': 'Bearer ' + session } });
      if (!res.ok) {
        stEl.textContent = 'Not paired or access revoked.';
        stEl.className = 'badge';
        return;
      }
      stEl.textContent = 'Connected';
      stEl.className = 'badge ok';
      const data = await res.json();
      const bDiv = document.getElementById('boards');
      bDiv.innerHTML = '';
      data.boards.forEach(b => {
        const btn = document.createElement('button');
        btn.textContent = b.name;
        if (b.id === data.active_board_id) btn.className = 'primary';
        btn.onclick = async () => { await sendCmd({cmd:'select_board', board_id: b.id}); await refresh(); };
        bDiv.appendChild(btn);
      });
      const sDiv = document.getElementById('sounds');
      sDiv.innerHTML = '';
      data.sounds.forEach(s => {
        const tile = document.createElement('button');
        tile.className = 'tile';
        tile.textContent = s.name;
        tile.onclick = () => sendCmd({cmd:'play_sound', sound_id: s.id});
        sDiv.appendChild(tile);
      });
    }
    async function sendCmd(c) {
      await fetch('/api/command', {
        method:'POST',
        headers:{ 'Content-Type':'application/json', 'Authorization':'Bearer ' + session },
        body: JSON.stringify(c)
      });
    }
    init();
  </script>
</body>
</html>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::db;

    #[test]
    fn remote_is_off_by_default() {
        let cfg = RemoteConfig::default();
        assert!(!cfg.enabled && !cfg.allow_lan);
    }

    #[test]
    fn unknown_command_is_rejected() {
        let r: Result<RemoteCommand, _> = serde_json::from_str(r#"{"cmd":"run_shell"}"#);
        assert!(r.is_err());
    }

    #[test]
    fn token_hashing_and_device_revocation() {
        let conn = db::open_in_memory();
        let dev_id = record_paired_device(&conn, "Pixel Phone", "secret-123").unwrap();
        assert!(validate_session_token(&conn, "secret-123"));
        assert!(!validate_session_token(&conn, "wrong"));

        revoke_device(&conn, &dev_id).unwrap();
        assert!(!validate_session_token(&conn, "secret-123"));
        assert_eq!(list_devices(&conn).unwrap().len(), 1);
    }
}
