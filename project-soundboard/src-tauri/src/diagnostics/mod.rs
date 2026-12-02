use std::process::Command;

use serde::Serialize;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// `None` = belum bisa ditentukan.
#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticsReport {
    pub app_version: String,
    /// Status elevasi UAC (penting untuk hotkey saat game berjalan sebagai Admin).
    pub is_elevated: Option<bool>,
    /// Status Windows Firewall / Network Profile (true bila profil Private/Domain atau tidak terblokir).
    pub firewall_ok: Option<bool>,
    /// p95 latency dari audio engine (Phase 0/2).
    pub latency_p95_ms: Option<f32>,
}

fn detect_uac_elevation() -> Option<bool> {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        if ok != 0 {
            Some(elevation.TokenIsElevated != 0)
        } else {
            None
        }
    }
}

fn detect_firewall_profile_ok() -> Option<bool> {
    #[cfg(target_os = "windows")]
    let out = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("netsh")
            .args(["advfirewall", "show", "currentprofile"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?
    };
    #[cfg(not(target_os = "windows"))]
    let out = Command::new("netsh")
        .args(["advfirewall", "show", "currentprofile"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
    if text.contains("public profile") {
        Some(false)
    } else if text.contains("private profile") || text.contains("domain profile") {
        Some(true)
    } else {
        None
    }
}

pub fn collect(latency_p95_ms: Option<f32>) -> DiagnosticsReport {
    DiagnosticsReport {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        is_elevated: detect_uac_elevation(),
        firewall_ok: detect_firewall_profile_ok(),
        latency_p95_ms,
    }
}
