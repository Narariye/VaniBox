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

const MOBILE_REMOTE_HTML: &str = r##"<!doctype html>
<html lang="en" data-style="signal" class="dark">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no,viewport-fit=cover" />
  <title>VaniBox Remote</title>
  <style>
    :root {
      --bg: #f1f5f9;
      --bg-glow-1: rgba(99, 102, 241, .12);
      --bg-glow-2: rgba(16, 185, 129, .10);
      --grid-line: rgba(15, 23, 42, .04);
      --surface: rgba(255, 255, 255, .9);
      --surface-2: #e2e8f0;
      --dock: rgba(255, 255, 255, .92);
      --border: rgba(148, 163, 184, .35);
      --text: #0f172a;
      --muted: #64748b;
      --accent: #4f46e5;
      --accent-soft: rgba(79, 70, 229, .12);
      --accent-glow: rgba(79, 70, 229, .28);
      --meter: #10b981;
      --danger: #ef4444;
      --radius: 16px;
      --shadow: 0 4px 16px rgba(15, 23, 42, .06);
    }
    html.dark[data-style="signal"] {
      --bg: #0b0e14;
      --bg-glow-1: rgba(99, 102, 241, .22);
      --bg-glow-2: rgba(16, 185, 129, .15);
      --grid-line: rgba(148, 163, 184, .045);
      --surface: #131924;
      --surface-2: #1b2333;
      --dock: rgba(15, 20, 30, .92);
      --border: rgba(148, 163, 184, .18);
      --text: #f8fafc;
      --muted: #94a3b8;
      --accent: #6366f1;
      --accent-soft: rgba(99, 102, 241, .18);
      --accent-glow: rgba(99, 102, 241, .38);
      --meter: #10b981;
      --danger: #ef4444;
      --radius: 16px;
      --shadow: 0 8px 24px rgba(0, 0, 0, .35);
    }
    html[data-style="glass"] {
      --bg: #e8effc;
      --bg-glow-1: rgba(99, 102, 241, .28);
      --bg-glow-2: rgba(16, 185, 129, .22);
      --grid-line: rgba(99, 102, 241, .04);
      --surface: rgba(255, 255, 255, .64);
      --surface-2: rgba(255, 255, 255, .44);
      --dock: rgba(255, 255, 255, .75);
      --border: rgba(255, 255, 255, .85);
      --text: #0f172a;
      --muted: #475569;
      --accent: #6366f1;
      --accent-soft: rgba(99, 102, 241, .16);
      --accent-glow: rgba(99, 102, 241, .3);
      --meter: #10b981;
      --danger: #e11d48;
      --radius: 20px;
      --shadow: 0 10px 30px rgba(31, 41, 55, .08);
    }
    html.dark[data-style="glass"] {
      --bg: #080c17;
      --bg-glow-1: rgba(129, 140, 248, .28);
      --bg-glow-2: rgba(52, 211, 153, .18);
      --grid-line: rgba(148, 163, 184, .035);
      --surface: rgba(25, 34, 54, .58);
      --surface-2: rgba(15, 23, 42, .52);
      --dock: rgba(15, 22, 38, .78);
      --border: rgba(148, 163, 184, .22);
      --text: #f8fafc;
      --muted: #94a3b8;
      --accent: #818cf8;
      --accent-soft: rgba(129, 140, 248, .2);
      --accent-glow: rgba(129, 140, 248, .35);
      --meter: #34d399;
      --danger: #f43f5e;
      --radius: 20px;
      --shadow: 0 12px 34px rgba(0, 0, 0, .42);
    }
    html[data-style="cartoon"] {
      --bg: #fff8e7;
      --bg-glow-1: rgba(250, 204, 21, .28);
      --bg-glow-2: rgba(56, 189, 248, .2);
      --grid-line: rgba(30, 41, 59, .04);
      --surface: #ffffff;
      --surface-2: #fef3c7;
      --dock: #fffbeb;
      --border: #1e293b;
      --text: #0f172a;
      --muted: #475569;
      --accent: #f97316;
      --accent-soft: #ffedd5;
      --accent-glow: rgba(249, 115, 22, .25);
      --meter: #16a34a;
      --danger: #ef4444;
      --radius: 16px;
      --shadow: 0 4px 0 #1e293b;
    }
    html.dark[data-style="cartoon"] {
      --bg: #171426;
      --bg-glow-1: rgba(251, 146, 60, .14);
      --bg-glow-2: rgba(56, 189, 248, .12);
      --grid-line: rgba(255, 255, 255, .03);
      --surface: #241f3b;
      --surface-2: #30294e;
      --dock: #1e1932;
      --border: #0a0814;
      --text: #fefce8;
      --muted: #cbd5e1;
      --accent: #fb923c;
      --accent-soft: rgba(251, 146, 60, .2);
      --accent-glow: rgba(251, 146, 60, .32);
      --meter: #22c55e;
      --danger: #f87171;
      --radius: 16px;
      --shadow: 0 5px 0 #0a0814;
    }

    * { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
    html, body { height: 100%; margin: 0; }
    body {
      font-family: system-ui, -apple-system, 'Segoe UI', sans-serif;
      background-color: var(--bg);
      background-image:
        radial-gradient(circle at 12% 0%, var(--bg-glow-1), transparent 46%),
        radial-gradient(circle at 92% 85%, var(--bg-glow-2), transparent 48%),
        linear-gradient(to right, var(--grid-line) 1px, transparent 1px),
        linear-gradient(to bottom, var(--grid-line) 1px, transparent 1px);
      background-size: 100% 100%, 100% 100%, 34px 34px, 34px 34px;
      background-attachment: fixed;
      color: var(--text);
    }

    .app {
      max-width: 720px;
      margin: 0 auto;
      padding: 0 16px 124px;
    }

    /* Sticky Top Header */
    .topbar {
      position: sticky;
      top: 0;
      z-index: 30;
      margin: 0 -16px 14px;
      padding: max(12px, env(safe-area-inset-top)) 16px 12px;
      background: var(--dock);
      backdrop-filter: blur(18px);
      border-bottom: 1px solid var(--border);
    }
    .topbar-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
    }
    .brand {
      display: flex;
      align-items: center;
      gap: 10px;
      min-width: 0;
    }
    .logo-mark {
      width: 34px;
      height: 34px;
      border-radius: 10px;
      background: #121724;
      border: 1px solid rgba(99, 102, 241, .45);
      display: flex;
      align-items: center;
      justify-content: center;
      flex-shrink: 0;
      box-shadow: 0 4px 12px rgba(99, 102, 241, .24);
    }
    .brand-title {
      font-size: 1.05rem;
      font-weight: 800;
      letter-spacing: -.02em;
      line-height: 1.1;
    }
    .status-line {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: .72rem;
      font-family: ui-monospace, monospace;
      color: var(--muted);
      margin-top: 2px;
    }
    .dot {
      width: 7px;
      height: 7px;
      border-radius: 999px;
      background: var(--muted);
    }
    .status-line.ok { color: var(--meter); }
    .status-line.ok .dot {
      background: var(--meter);
      box-shadow: 0 0 8px var(--meter);
      animation: vb-pulse 1.8s ease-in-out infinite;
    }
    @keyframes vb-pulse {
      0%, 100% { opacity: 1; transform: scale(1); }
      50% { opacity: .55; transform: scale(.82); }
    }

    .top-actions { display: flex; align-items: center; gap: 8px; }
    .icon-btn {
      height: 36px;
      min-width: 36px;
      padding: 0 10px;
      border-radius: 11px;
      background: var(--surface);
      color: var(--text);
      border: 1px solid var(--border);
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 6px;
      font-size: .78rem;
      font-weight: 700;
      cursor: pointer;
      box-shadow: var(--shadow);
      transition: transform 110ms ease, border-color 140ms ease;
    }
    .icon-btn:active { transform: scale(.94); }
    .icon-btn.active { border-color: var(--accent); background: var(--accent-soft); }

    /* Collapsible Theme Drawer */
    .theme-drawer {
      display: none;
      margin-top: 10px;
      padding-top: 10px;
      border-top: 1px solid var(--border);
      gap: 6px;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
    }
    .theme-drawer.open { display: flex; }
    .chip-group { display: flex; gap: 6px; flex-wrap: wrap; }
    .chip {
      padding: 6px 11px;
      border-radius: 999px;
      font-size: .75rem;
      font-weight: 700;
      background: var(--surface-2);
      color: var(--muted);
      border: 1px solid var(--border);
      cursor: pointer;
    }
    .chip.active {
      background: var(--accent);
      border-color: var(--accent);
      color: #ffffff;
    }

    /* Search Bar */
    .search-wrap {
      position: relative;
      margin-bottom: 12px;
    }
    .search-icon {
      position: absolute;
      left: 13px;
      top: 50%;
      transform: translateY(-50%);
      color: var(--muted);
      pointer-events: none;
    }
    .search-input {
      width: 100%;
      height: 42px;
      padding: 0 38px 0 38px;
      border-radius: var(--radius);
      border: 1px solid var(--border);
      background: var(--surface);
      color: var(--text);
      font-size: .9rem;
      font-weight: 500;
      outline: none;
      box-shadow: var(--shadow);
      backdrop-filter: blur(14px);
    }
    .search-input:focus { border-color: var(--accent); }
    .search-clear {
      position: absolute;
      right: 8px;
      top: 50%;
      transform: translateY(-50%);
      width: 28px;
      height: 28px;
      border-radius: 999px;
      border: none;
      background: var(--surface-2);
      color: var(--muted);
      font-weight: 700;
      cursor: pointer;
      display: none;
      align-items: center;
      justify-content: center;
    }
    .search-clear.visible { display: flex; }

    /* Horizontal Board Switcher */
    .section-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      margin: 0 2px 8px;
      font-size: .7rem;
      font-family: ui-monospace, monospace;
      font-weight: 700;
      letter-spacing: .08em;
      text-transform: uppercase;
      color: var(--muted);
    }
    .boards-rail {
      display: flex;
      gap: 8px;
      overflow-x: auto;
      padding: 2px 2px 10px;
      margin-bottom: 10px;
      scrollbar-width: none;
    }
    .boards-rail::-webkit-scrollbar { display: none; }
    .board-pill {
      flex-shrink: 0;
      padding: 8px 14px;
      border-radius: 999px;
      background: var(--surface);
      color: var(--muted);
      border: 1px solid var(--border);
      font-size: .84rem;
      font-weight: 700;
      cursor: pointer;
      box-shadow: var(--shadow);
      transition: transform 110ms ease, background 140ms ease, color 140ms ease;
    }
    .board-pill:active { transform: scale(.95); }
    .board-pill.active {
      background: var(--accent);
      border-color: var(--accent);
      color: #ffffff;
      box-shadow: 0 6px 18px var(--accent-glow);
    }

    /* Hardware Sound Pad Grid */
    .pad-grid {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 12px;
    }
    @media (min-width: 560px) {
      .pad-grid { grid-template-columns: repeat(3, minmax(0, 1fr)); }
    }
    .pad {
      position: relative;
      min-height: 112px;
      padding: 13px 14px;
      border-radius: var(--radius);
      background: var(--surface);
      border: 1px solid var(--border);
      box-shadow: var(--shadow);
      backdrop-filter: blur(14px);
      color: var(--text);
      display: flex;
      flex-direction: column;
      justify-content: space-between;
      align-items: stretch;
      text-align: left;
      cursor: pointer;
      touch-action: manipulation;
      overflow: hidden;
      transition: transform 110ms cubic-bezier(0.22, 1, 0.36, 1), border-color 140ms ease, box-shadow 140ms ease;
    }
    .pad:active { transform: scale(.96); }
    .pad.playing {
      border-color: var(--accent);
      background: linear-gradient(155deg, var(--accent-soft), var(--surface));
      box-shadow: 0 0 22px var(--accent-glow), var(--shadow);
    }

    .pad-top {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
    }
    .pad-icon {
      width: 26px;
      height: 26px;
      border-radius: 8px;
      background: var(--accent-soft);
      color: var(--accent);
      display: flex;
      align-items: center;
      justify-content: center;
    }
    .pad.playing .pad-icon {
      background: var(--accent);
      color: #ffffff;
    }
    .pad-dur {
      font-family: ui-monospace, monospace;
      font-size: .72rem;
      font-weight: 700;
      color: var(--muted);
    }
    .pad.playing .pad-dur { color: var(--meter); }

    .pad-name {
      font-size: .96rem;
      font-weight: 750;
      line-height: 1.25;
      margin: 8px 0;
      display: -webkit-box;
      -webkit-line-clamp: 2;
      -webkit-box-orient: vertical;
      overflow: hidden;
      word-break: break-word;
    }

    /* 5-bar CSS Equalizer */
    .eq {
      display: flex;
      align-items: flex-end;
      gap: 3px;
      height: 14px;
    }
    .eq span {
      width: 3px;
      height: 4px;
      border-radius: 99px;
      background: var(--border);
      transition: height 150ms ease, background 150ms ease;
    }
    .pad.playing .eq span {
      background: var(--meter);
      animation: vb-eq 520ms ease-in-out infinite alternate;
    }
    .pad.playing .eq span:nth-child(2) { animation-delay: 90ms; }
    .pad.playing .eq span:nth-child(3) { animation-delay: 180ms; }
    .pad.playing .eq span:nth-child(4) { animation-delay: 60ms; }
    .pad.playing .eq span:nth-child(5) { animation-delay: 240ms; }
    @keyframes vb-eq {
      0% { height: 4px; }
      100% { height: 14px; }
    }

    /* Cartoon Overrides */
    html[data-style="cartoon"] .pad,
    html[data-style="cartoon"] .board-pill,
    html[data-style="cartoon"] .icon-btn,
    html[data-style="cartoon"] .search-input,
    html[data-style="cartoon"] .dock-inner {
      border-width: 2px;
      border-color: var(--border);
    }
    html[data-style="cartoon"] .pad:active { transform: translate(0, 4px); box-shadow: none; }
    html[data-style="cartoon"] .pad:nth-child(5n+1) { background: #38bdf8; color: #0f172a; }
    html[data-style="cartoon"] .pad:nth-child(5n+2) { background: #f472b6; color: #0f172a; }
    html[data-style="cartoon"] .pad:nth-child(5n+3) { background: #facc15; color: #0f172a; }
    html[data-style="cartoon"] .pad:nth-child(5n+4) { background: #4ade80; color: #0f172a; }
    html[data-style="cartoon"] .pad:nth-child(5n+5) { background: #a78bfa; color: #0f172a; }
    html[data-style="cartoon"] .pad .pad-dur { color: rgba(15, 23, 42, .72); }
    html[data-style="cartoon"] .pad .pad-icon { background: rgba(15, 23, 42, .12); color: #0f172a; }
    html[data-style="cartoon"] .pad .eq span { background: rgba(15, 23, 42, .25); }
    html[data-style="cartoon"] .pad.playing .eq span { background: #0f172a; }

    .empty-state {
      grid-column: 1 / -1;
      padding: 36px 20px;
      border-radius: var(--radius);
      background: var(--surface);
      border: 1px dashed var(--border);
      text-align: center;
      color: var(--muted);
      font-size: .9rem;
    }

    /* Thumb-Friendly Sticky Bottom Dock */
    .dock {
      position: fixed;
      left: 0;
      right: 0;
      bottom: 0;
      z-index: 40;
      padding: 10px 14px max(12px, env(safe-area-inset-bottom));
      background: var(--dock);
      backdrop-filter: blur(18px);
      border-top: 1px solid var(--border);
    }
    .dock-inner {
      max-width: 720px;
      margin: 0 auto;
      display: flex;
      align-items: center;
      gap: 12px;
    }
    .vol-box {
      flex: 1;
      display: flex;
      align-items: center;
      gap: 10px;
      background: var(--surface);
      border: 1px solid var(--border);
      border-radius: 14px;
      padding: 8px 12px;
      min-width: 0;
    }
    .vol-pct {
      font-family: ui-monospace, monospace;
      font-size: .76rem;
      font-weight: 700;
      color: var(--muted);
      min-width: 38px;
      text-align: right;
    }
    input[type="range"] {
      flex: 1;
      min-width: 60px;
      accent-color: var(--accent);
      cursor: pointer;
    }
    .stop-btn {
      flex-shrink: 0;
      height: 44px;
      padding: 0 16px;
      border-radius: 14px;
      border: 1px solid var(--danger);
      background: var(--danger);
      color: #ffffff;
      font-size: .84rem;
      font-weight: 800;
      letter-spacing: .02em;
      display: inline-flex;
      align-items: center;
      gap: 7px;
      cursor: pointer;
      box-shadow: 0 6px 18px rgba(239, 68, 68, .32);
      transition: transform 100ms ease;
    }
    .stop-btn:active { transform: scale(.94); }

    .ps-ripple {
      position: fixed;
      width: 44px;
      height: 44px;
      margin: -22px 0 0 -22px;
      border-radius: 999px;
      pointer-events: none;
      z-index: 999;
      border: 2px solid var(--accent);
      opacity: .55;
      transform: scale(.25);
      animation: ps-tap 360ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
    }
    @keyframes ps-tap {
      0% { transform: scale(.25); opacity: .55; }
      100% { transform: scale(2); opacity: 0; }
    }
  </style>
</head>
<body>
  <div class="app">
    <header class="topbar">
      <div class="topbar-row">
        <div class="brand">
          <div class="logo-mark" aria-hidden="true">
            <svg width="20" height="20" viewBox="0 0 24 24" fill="none">
              <path d="M5 10V14M9 7V17M13 5V19M17 8V16M21 11V13" stroke="#38BDF8" stroke-width="2.4" stroke-linecap="round"/>
            </svg>
          </div>
          <div>
            <div class="brand-title">VaniBox Remote</div>
            <div id="status" class="status-line">
              <span class="dot"></span>
              <span id="statusText">Connecting...</span>
            </div>
          </div>
        </div>
        <div class="top-actions">
          <button type="button" class="icon-btn" onclick="refresh()" title="Refresh boards">
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round">
              <path d="M21 12a9 9 0 1 1-2.64-6.36"/><polyline points="21 3 21 9 15 9"/>
            </svg>
          </button>
          <button type="button" id="themeToggleBtn" class="icon-btn" onclick="toggleThemeDrawer()">
            Theme
          </button>
        </div>
      </div>

      <div id="themeDrawer" class="theme-drawer">
        <div class="chip-group">
          <button type="button" class="chip" data-style-opt="signal" onclick="setStyle('signal')">Signal</button>
          <button type="button" class="chip" data-style-opt="glass" onclick="setStyle('glass')">Glass</button>
          <button type="button" class="chip" data-style-opt="cartoon" onclick="setStyle('cartoon')">Cartoon</button>
        </div>
        <button type="button" id="modeBtn" class="chip" onclick="toggleMode()">Dark</button>
      </div>
    </header>

    <div class="search-wrap">
      <svg class="search-icon" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round">
        <circle cx="11" cy="11" r="7"/><line x1="21" y1="21" x2="16.65" y2="16.65"/>
      </svg>
      <input id="searchInput" class="search-input" type="search" placeholder="Search sounds..." autocomplete="off" />
      <button type="button" id="searchClear" class="search-clear" aria-label="Clear search">&times;</button>
    </div>

    <div class="section-head">
      <span>Boards</span>
      <span id="padCount">0 pads</span>
    </div>
    <div id="boards" class="boards-rail"></div>

    <div id="sounds" class="pad-grid"></div>
  </div>

  <footer class="dock">
    <div class="dock-inner">
      <div class="vol-box">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" style="color:var(--muted);flex-shrink:0">
          <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/>
          <path d="M15.54 8.46a5 5 0 0 1 0 7.07"/>
        </svg>
        <input id="vol" type="range" min="0" max="2" step="0.05" value="1" />
        <span id="volPct" class="vol-pct">100%</span>
      </div>
      <button type="button" class="stop-btn" onclick="stopAllPads()">
        <svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor">
          <rect x="4" y="4" width="16" height="16" rx="3"/>
        </svg>
        STOP ALL
      </button>
    </div>
  </footer>

  <script>
    const root = document.documentElement;
    function applyTheme() {
      const s = localStorage.getItem('ps_remote_style') || 'signal';
      const m = localStorage.getItem('ps_remote_mode') || 'dark';
      root.setAttribute('data-style', s);
      root.classList.toggle('dark', m === 'dark');
      document.getElementById('modeBtn').textContent = m === 'dark' ? 'Dark Mode' : 'Bright Mode';
      document.querySelectorAll('[data-style-opt]').forEach((el) => {
        el.classList.toggle('active', el.getAttribute('data-style-opt') === s);
      });
    }
    function setStyle(s) { localStorage.setItem('ps_remote_style', s); applyTheme(); }
    function toggleMode() {
      const next = root.classList.contains('dark') ? 'light' : 'dark';
      localStorage.setItem('ps_remote_mode', next);
      applyTheme();
    }
    function toggleThemeDrawer() {
      const drawer = document.getElementById('themeDrawer');
      const btn = document.getElementById('themeToggleBtn');
      const open = drawer.classList.toggle('open');
      btn.classList.toggle('active', open);
    }
    applyTheme();

    window.addEventListener('pointerdown', (e) => {
      const r = document.createElement('span');
      r.className = 'ps-ripple';
      r.style.left = e.clientX + 'px';
      r.style.top = e.clientY + 'px';
      document.body.appendChild(r);
      setTimeout(() => r.remove(), 380);
    }, { passive: true });

    const volInput = document.getElementById('vol');
    const volPct = document.getElementById('volPct');
    volInput.addEventListener('input', () => {
      volPct.textContent = Math.round(parseFloat(volInput.value) * 100) + '%';
    });
    volInput.addEventListener('change', () => {
      sendCmd({ cmd: 'set_volume', volume: parseFloat(volInput.value) });
    });

    const searchInput = document.getElementById('searchInput');
    const searchClear = document.getElementById('searchClear');
    let lastState = { boards: [], active_board_id: null, sounds: [] };
    const playingTimers = new Map();

    searchInput.addEventListener('input', () => {
      searchClear.classList.toggle('visible', searchInput.value.length > 0);
      renderSounds();
    });
    searchClear.addEventListener('click', () => {
      searchInput.value = '';
      searchClear.classList.remove('visible');
      renderSounds();
    });

    function fmtDur(ms) {
      if (!ms || ms <= 0) return '0:01';
      const sec = Math.max(1, Math.round(ms / 1000));
      const m = Math.floor(sec / 60);
      const s = sec % 60;
      return m + ':' + String(s).padStart(2, '0');
    }

    function markPlaying(id, durationMs, el) {
      if (playingTimers.has(id)) clearTimeout(playingTimers.get(id));
      el.classList.add('playing');
      const holdMs = Math.max(900, Math.min(durationMs || 1500, 15000));
      const t = setTimeout(() => {
        el.classList.remove('playing');
        playingTimers.delete(id);
      }, holdMs);
      playingTimers.set(id, t);
    }

    function stopAllPads() {
      if (navigator.vibrate) navigator.vibrate(18);
      playingTimers.forEach((t) => clearTimeout(t));
      playingTimers.clear();
      document.querySelectorAll('.pad.playing').forEach((p) => p.classList.remove('playing'));
      sendCmd({ cmd: 'stop_all' });
    }

    function renderBoards() {
      const bDiv = document.getElementById('boards');
      bDiv.innerHTML = '';
      (lastState.boards || []).forEach((b) => {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'board-pill' + (b.id === lastState.active_board_id ? ' active' : '');
        btn.textContent = b.name;
        btn.onclick = async () => {
          if (navigator.vibrate) navigator.vibrate(10);
          await sendCmd({ cmd: 'select_board', board_id: b.id });
          await refresh();
        };
        bDiv.appendChild(btn);
      });
    }

    function renderSounds() {
      const sDiv = document.getElementById('sounds');
      const countEl = document.getElementById('padCount');
      const q = (searchInput.value || '').trim().toLowerCase();
      const all = lastState.sounds || [];
      const list = q ? all.filter((s) => (s.name || '').toLowerCase().includes(q)) : all;
      countEl.textContent = list.length + (list.length === 1 ? ' pad' : ' pads');
      sDiv.innerHTML = '';

      if (list.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'empty-state';
        empty.textContent = q
          ? 'No sounds matching "' + searchInput.value.trim() + '".'
          : 'This board has no sounds yet.';
        sDiv.appendChild(empty);
        return;
      }

      list.forEach((s) => {
        const pad = document.createElement('button');
        pad.type = 'button';
        pad.className = 'pad' + (playingTimers.has(s.id) ? ' playing' : '');

        const top = document.createElement('div');
        top.className = 'pad-top';
        top.innerHTML =
          '<span class="pad-icon"><svg width="13" height="13" viewBox="0 0 24 24" fill="currentColor"><polygon points="6 4 20 12 6 20 6 4"/></svg></span>' +
          '<span class="pad-dur">' + fmtDur(s.duration_ms) + '</span>';

        const name = document.createElement('div');
        name.className = 'pad-name';
        name.textContent = s.name;

        const eq = document.createElement('div');
        eq.className = 'eq';
        eq.innerHTML = '<span></span><span></span><span></span><span></span><span></span>';

        pad.appendChild(top);
        pad.appendChild(name);
        pad.appendChild(eq);
        pad.onclick = () => {
          if (navigator.vibrate) navigator.vibrate(12);
          markPlaying(s.id, s.duration_ms, pad);
          sendCmd({ cmd: 'play_sound', sound_id: s.id });
        };
        sDiv.appendChild(pad);
      });
    }

    let session = localStorage.getItem('ps_session') || '';
    const params = new URLSearchParams(location.search);
    const pairToken = params.get('token');
    async function init() {
      if (pairToken) {
        try {
          const res = await fetch('/api/pair', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ token: pairToken, device_name: navigator.userAgent.slice(0, 40) })
          });
          if (res.ok) {
            const data = await res.json();
            session = data.session_token;
            localStorage.setItem('ps_session', session);
            if (window.history && history.replaceState) {
              history.replaceState(null, '', '/');
            }
          }
        } catch (_) {}
      }
      await refresh();
    }
    async function refresh() {
      const stEl = document.getElementById('status');
      const stTxt = document.getElementById('statusText');
      try {
        const res = await fetch('/api/state', { headers: { 'Authorization': 'Bearer ' + session } });
        if (!res.ok) {
          stTxt.textContent = 'Not paired — rescan QR';
          stEl.className = 'status-line';
          return;
        }
        stTxt.textContent = 'LAN Connected';
        stEl.className = 'status-line ok';
        lastState = await res.json();
        renderBoards();
        renderSounds();
      } catch (_) {
        stTxt.textContent = 'Connection lost';
        stEl.className = 'status-line';
      }
    }
    async function sendCmd(c) {
      await fetch('/api/command', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'Authorization': 'Bearer ' + session },
        body: JSON.stringify(c)
      });
    }
    init();
  </script>
</body>
</html>"##;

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
