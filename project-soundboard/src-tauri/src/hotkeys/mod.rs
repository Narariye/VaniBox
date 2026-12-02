//! Global hotkey Phase 3 (blueprint §3.3):
//! - Windows Low-Level Keyboard Hook (`WH_KEYBOARD_LL`) untuk mendukung
//!   event pressed & released (hold-to-play) serta key pass-through ke game.
//! - Persistensi binding + deteksi konflik di SQLite (`hotkeys` table).

use std::{
    collections::HashMap,
    sync::{
        mpsc::Sender,
        Arc, Mutex, OnceLock,
    },
    thread::{self, JoinHandle},
};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_F1, VK_F12, VK_MENU, VK_RETURN, VK_SHIFT,
            VK_SPACE, VK_TAB, VK_DOWN, VK_LEFT, VK_RIGHT, VK_UP,
        },
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
            TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL,
            WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct HotkeyBinding {
    pub action_id: String,
    pub shortcut: String,
    pub trigger_mode: String,
    pub enabled: bool,
}

/// Payload event `hotkey_pressed` / `hotkey_released` (blueprint §9).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HotkeyEvent {
    Pressed { action_id: String },
    Released { action_id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParsedShortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub vk: u16,
}

impl ParsedShortcut {
    pub fn parse(raw: &str) -> Result<(Self, String), AppError> {
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut main_key: Option<(u16, String)> = None;

        for part in raw.split('+').map(str::trim).filter(|s| !s.is_empty()) {
            let upper = part.to_ascii_uppercase();
            match upper.as_str() {
                "CTRL" | "CONTROL" => ctrl = true,
                "SHIFT" => shift = true,
                "ALT" => alt = true,
                _ => {
                    if main_key.is_some() {
                        return Err(AppError::Validation(format!(
                            "shortcut hanya boleh punya 1 tombol utama: {raw}"
                        )));
                    }
                    let vk = key_name_to_vk(&upper).ok_or_else(|| {
                        AppError::Validation(format!("tombol tidak dikenal: {part}"))
                    })?;
                    main_key = Some((vk, canonical_key_name(&upper)));
                }
            }
        }

        let (vk, key_label) = main_key.ok_or_else(|| {
            AppError::Validation("shortcut harus memiliki tombol utama".into())
        })?;

        let mut parts = Vec::new();
        if ctrl {
            parts.push("Ctrl");
        }
        if shift {
            parts.push("Shift");
        }
        if alt {
            parts.push("Alt");
        }
        parts.push(&key_label);
        let normalized = parts.join("+");

        Ok((
            Self {
                ctrl,
                shift,
                alt,
                vk,
            },
            normalized,
        ))
    }
}

fn canonical_key_name(upper: &str) -> String {
    match upper {
        "SPACE" => "Space".into(),
        "ENTER" | "RETURN" => "Enter".into(),
        "ESC" | "ESCAPE" => "Escape".into(),
        "TAB" => "Tab".into(),
        "UP" => "Up".into(),
        "DOWN" => "Down".into(),
        "LEFT" => "Left".into(),
        "RIGHT" => "Right".into(),
        other => other.to_string(),
    }
}

fn key_name_to_vk(upper: &str) -> Option<u16> {
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b as u16);
        }
    }
    if let Some(num) = upper.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=12).contains(&num) {
            let vk = VK_F1 + (num - 1);
            if vk <= VK_F12 {
                return Some(vk);
            }
        }
    }
    match upper {
        "SPACE" => Some(VK_SPACE),
        "ENTER" | "RETURN" => Some(VK_RETURN),
        "ESC" | "ESCAPE" => Some(VK_ESCAPE),
        "TAB" => Some(VK_TAB),
        "UP" => Some(VK_UP),
        "DOWN" => Some(VK_DOWN),
        "LEFT" => Some(VK_LEFT),
        "RIGHT" => Some(VK_RIGHT),
        _ => None,
    }
}

pub fn list_bindings(conn: &Connection) -> Result<Vec<HotkeyBinding>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT action_id, shortcut, trigger_mode, enabled FROM hotkeys ORDER BY created_at",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(HotkeyBinding {
            action_id: r.get(0)?,
            shortcut: r.get(1)?,
            trigger_mode: r.get(2)?,
            enabled: r.get::<_, i64>(3)? != 0,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn register_binding(
    conn: &Connection,
    action_id: &str,
    shortcut: &str,
    trigger_mode: &str,
) -> Result<HotkeyBinding, AppError> {
    let clean_action = action_id.trim();
    if clean_action.is_empty() {
        return Err(AppError::Validation("action_id tidak boleh kosong".into()));
    }
    let (_, normalized_shortcut) = ParsedShortcut::parse(shortcut)?;
    let mode = match trigger_mode.trim().to_ascii_lowercase().as_str() {
        "hold" => "hold",
        "toggle" => "toggle",
        _ => "press",
    };

    // Deteksi konflik shortcut dengan aksi lain.
    let conflict: Option<String> = conn
        .query_row(
            "SELECT action_id FROM hotkeys WHERE shortcut = ?1 AND action_id != ?2",
            params![normalized_shortcut, clean_action],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(other_action) = conflict {
        return Err(AppError::Validation(format!(
            "konflik shortcut: {normalized_shortcut} sudah dipakai oleh {other_action}"
        )));
    }

    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO hotkeys (id, action_id, shortcut, trigger_mode, enabled)
         VALUES (?1, ?2, ?3, ?4, 1)
         ON CONFLICT(action_id) DO UPDATE SET shortcut = excluded.shortcut, trigger_mode = excluded.trigger_mode, enabled = 1",
        params![id, clean_action, normalized_shortcut, mode],
    )?;

    Ok(HotkeyBinding {
        action_id: clean_action.to_string(),
        shortcut: normalized_shortcut,
        trigger_mode: mode.to_string(),
        enabled: true,
    })
}

pub fn unregister_binding(conn: &Connection, action_id: &str) -> Result<(), AppError> {
    let changed = conn.execute("DELETE FROM hotkeys WHERE action_id = ?1", params![action_id])?;
    if changed == 0 {
        return Err(AppError::NotFound(format!("hotkey {action_id}")));
    }
    Ok(())
}

// --- Windows Low-Level Keyboard Hook (`WH_KEYBOARD_LL`) ---

#[derive(Clone)]
struct HookEntry {
    action_id: String,
    shortcut: ParsedShortcut,
    pressed_now: bool,
}

struct HookGlobalState {
    entries: Mutex<Vec<HookEntry>>,
    tx: Mutex<Option<Sender<HotkeyEvent>>>,
}

static HOOK_STATE: OnceLock<HookGlobalState> = OnceLock::new();

fn global_state() -> &'static HookGlobalState {
    HOOK_STATE.get_or_init(|| HookGlobalState {
        entries: Mutex::new(Vec::new()),
        tx: Mutex::new(None),
    })
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
        let msg = wparam as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        if is_down || is_up {
            let vk = kb.vkCode as u16;
            let ctrl = (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            let shift = (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
            let alt = (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0;

            let state = global_state();
            if let (Ok(mut entries), Ok(tx_guard)) = (state.entries.lock(), state.tx.lock()) {
                if let Some(tx) = tx_guard.as_ref() {
                    for entry in entries.iter_mut() {
                        if is_down
                            && entry.shortcut.vk == vk
                            && entry.shortcut.ctrl == ctrl
                            && entry.shortcut.shift == shift
                            && entry.shortcut.alt == alt
                            && !entry.pressed_now
                        {
                            entry.pressed_now = true;
                            let _ = tx.send(HotkeyEvent::Pressed {
                                action_id: entry.action_id.clone(),
                            });
                        } else if is_up && entry.shortcut.vk == vk && entry.pressed_now {
                            entry.pressed_now = false;
                            let _ = tx.send(HotkeyEvent::Released {
                                action_id: entry.action_id.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
    // Pass-through: jangan menelan tombol agar game/aplikasi lain tetap menerimanya.
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

pub struct WindowsHotkeyManager {
    thread_id: Arc<Mutex<Option<u32>>>,
    thread_handle: Option<JoinHandle<()>>,
}

impl WindowsHotkeyManager {
    pub fn start(initial_bindings: Vec<HotkeyBinding>, tx: Sender<HotkeyEvent>) -> Self {
        let state = global_state();
        if let Ok(mut tx_g) = state.tx.lock() {
            *tx_g = Some(tx);
        }
        Self::sync_bindings(&initial_bindings);

        let tid_arc = Arc::new(Mutex::new(None));
        let tid_clone = Arc::clone(&tid_arc);
        let handle = thread::Builder::new()
            .name("win-hotkey-hook".into())
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                if let Ok(mut g) = tid_clone.lock() {
                    *g = Some(tid);
                }
                let hook: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), std::ptr::null_mut(), 0);
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if !hook.is_null() {
                    UnhookWindowsHookEx(hook);
                }
            })
            .ok();

        Self {
            thread_id: tid_arc,
            thread_handle: handle,
        }
    }

    pub fn sync_bindings(bindings: &[HotkeyBinding]) {
        let mut parsed = Vec::new();
        for b in bindings {
            if !b.enabled {
                continue;
            }
            if let Ok((shortcut, _)) = ParsedShortcut::parse(&b.shortcut) {
                parsed.push(HookEntry {
                    action_id: b.action_id.clone(),
                    shortcut,
                    pressed_now: false,
                });
            }
        }
        if let Ok(mut entries) = global_state().entries.lock() {
            *entries = parsed;
        }
    }
}

impl Drop for WindowsHotkeyManager {
    fn drop(&mut self) {
        if let Ok(g) = self.thread_id.lock() {
            if let Some(tid) = *g {
                unsafe {
                    PostThreadMessageW(tid, WM_QUIT, 0, 0);
                }
            }
        }
        if let Some(h) = self.thread_handle.take() {
            let _ = h.join();
        }
    }
}

#[allow(dead_code)]
pub fn bindings_map(bindings: &[HotkeyBinding]) -> HashMap<String, HotkeyBinding> {
    bindings
        .iter()
        .cloned()
        .map(|b| (b.action_id.clone(), b))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::db;

    #[test]
    fn shortcut_parsing_normalizes_and_validates() {
        let (p, norm) = ParsedShortcut::parse(" ctrl + shift + m ").unwrap();
        assert!(p.ctrl && p.shift && !p.alt);
        assert_eq!(p.vk, b'M' as u16);
        assert_eq!(norm, "Ctrl+Shift+M");

        assert!(ParsedShortcut::parse("Ctrl+").is_err());
        assert!(ParsedShortcut::parse("A+B").is_err());
    }

    #[test]
    fn conflict_detection_rejects_duplicate_shortcut() {
        let conn = db::open_in_memory();
        register_binding(&conn, "stop_all", "F12", "press").unwrap();
        let err = register_binding(&conn, "voice_mute", "f12", "toggle").unwrap_err();
        assert!(err.to_string().contains("konflik shortcut"));

        register_binding(&conn, "voice_mute", "Ctrl+Shift+M", "toggle").unwrap();
        assert_eq!(list_bindings(&conn).unwrap().len(), 2);
        unregister_binding(&conn, "stop_all").unwrap();
        assert_eq!(list_bindings(&conn).unwrap().len(), 1);
    }
}
