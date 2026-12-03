//! Enumerasi perangkat audio Windows via CPAL (WASAPI Shared Mode).

use cpal::traits::{DeviceTrait, HostTrait};
use serde::Serialize;

use crate::error::AppError;

#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// Perangkat Bluetooth: latency tinggi, jangan jadi baseline performa.
    pub is_bluetooth: bool,
    /// Heuristik apakah endpoint ini kemungkinan Virtual Audio Cable / Virtual Mic.
    pub is_virtual_cable: bool,
}

fn is_bluetooth_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("bluetooth")
        || lower.contains("hands-free")
        || lower.contains("ag audio")
        || lower.contains("airpods")
        || lower.contains("buds")
}

fn is_virtual_cable_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("vb-audio")
        || lower.contains("cable input")
        || lower.contains("cable output")
        || lower.contains("voicemeeter")
        || lower.contains("virtual")
}

pub fn list_input_devices() -> Result<Vec<DeviceInfo>, AppError> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|d| d.name().ok());

    let devices = host
        .input_devices()
        .map_err(|e| AppError::Internal(format!("gagal enumerasi input devices: {e}")))?;

    let mut out = Vec::new();
    for dev in devices {
        let name = dev.name().unwrap_or_else(|_| "Unknown Input".to_string());
        let is_default = default_name.as_deref() == Some(name.as_str());
        out.push(DeviceInfo {
            id: name.clone(),
            is_bluetooth: is_bluetooth_name(&name),
            is_virtual_cable: is_virtual_cable_name(&name),
            name,
            is_default,
        });
    }
    Ok(out)
}

pub fn list_output_devices() -> Result<Vec<DeviceInfo>, AppError> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.name().ok());

    let devices = host
        .output_devices()
        .map_err(|e| AppError::Internal(format!("gagal enumerasi output devices: {e}")))?;

    let mut out = Vec::new();
    for dev in devices {
        let name = dev.name().unwrap_or_else(|_| "Unknown Output".to_string());
        let is_default = default_name.as_deref() == Some(name.as_str());
        out.push(DeviceInfo {
            id: name.clone(),
            is_bluetooth: is_bluetooth_name(&name),
            is_virtual_cable: is_virtual_cable_name(&name),
            name,
            is_default,
        });
    }
    Ok(out)
}

pub(crate) fn find_input_device(id_or_name: &str) -> Result<cpal::Device, AppError> {
    let host = cpal::default_host();
    if id_or_name.is_empty() || id_or_name.eq_ignore_ascii_case("default") {
        return host
            .default_input_device()
            .ok_or_else(|| AppError::NotFound("tidak ada default input device".into()));
    }
    let needle = id_or_name.to_ascii_lowercase();
    let devices = host
        .input_devices()
        .map_err(|e| AppError::Internal(format!("gagal enumerasi input devices: {e}")))?;
    for dev in devices {
        if let Ok(name) = dev.name() {
            if name == id_or_name || name.to_ascii_lowercase().contains(&needle) {
                return Ok(dev);
            }
        }
    }
    Err(AppError::NotFound(format!(
        "input device tidak ditemukan: {id_or_name}"
    )))
}

pub(crate) fn find_output_device(id_or_name: &str) -> Result<cpal::Device, AppError> {
    let host = cpal::default_host();
    if id_or_name.is_empty() || id_or_name.eq_ignore_ascii_case("default") {
        return host
            .default_output_device()
            .ok_or_else(|| AppError::NotFound("tidak ada default output device".into()));
    }
    let needle = id_or_name.to_ascii_lowercase();
    let devices = host
        .output_devices()
        .map_err(|e| AppError::Internal(format!("gagal enumerasi output devices: {e}")))?;
    for dev in devices {
        if let Ok(name) = dev.name() {
            if name == id_or_name || name.to_ascii_lowercase().contains(&needle) {
                return Ok(dev);
            }
        }
    }
    Err(AppError::NotFound(format!(
        "output device tidak ditemukan: {id_or_name}"
    )))
}

pub(crate) fn find_default_physical_output_device() -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(def) = host.default_output_device() {
        if let Ok(name) = def.name() {
            if !is_virtual_cable_name(&name) {
                return Some(def);
            }
        }
    }
    if let Ok(devs) = host.output_devices() {
        for dev in devs {
            if let Ok(name) = dev.name() {
                if !is_virtual_cable_name(&name) {
                    return Some(dev);
                }
            }
        }
    }
    None
}
