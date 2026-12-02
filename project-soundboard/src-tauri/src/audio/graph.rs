use serde::{Deserialize, Serialize};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    Voice,
    Soundboard,
    VirtualMic,
}

/// Toggle routing wajib (blueprint §5). Default mengikuti blueprint:
/// voice -> virtual mic aktif; soundboard -> virtual mic nonaktif;
/// monitor voice nonaktif sampai pengguna menyalakan (hindari feedback).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingState {
    pub voice_to_virtual_mic: bool,
    pub monitor_voice: bool,
    pub soundboard_to_virtual_mic: bool,
    pub monitor_soundboard: bool,
    /// Panic mute: memutus jalur virtual mic dengan satu aksi.
    pub panic_mute: bool,
}

impl Default for RoutingState {
    fn default() -> Self {
        Self {
            voice_to_virtual_mic: true,
            monitor_voice: false,
            soundboard_to_virtual_mic: false,
            monitor_soundboard: true,
            panic_mute: false,
        }
    }
}
