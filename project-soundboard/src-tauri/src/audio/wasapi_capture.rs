//! Native Windows WASAPI Capture dengan `AUDCLNT_STREAMOPTIONS_RAW`.
//!
//! Mengapa modul ini diperlukan di samping `cpal`:
//! Pada banyak laptop Windows 10/11 dengan kombinasi Intel Smart Sound Technology
//! (SST) + Realtek Audio + Nahimic / Waves / Dolby APO (mis. Lenovo, MSI, ASUS, Acer),
//! stream capture WASAPI default (`AUDIO_SIGNALPROCESSINGMODE_DEFAULT`) yang dibuka
//! `cpal` melewati APO OEM yang kerap menghasilkan sampel `0.00000` (bisu total) pada
//! Microphone Array maupun jack mic earphone, padahal meter bawaan Windows Settings
//! tetap hidup karena membuka endpoint dengan `AUDCLNT_STREAMOPTIONS_RAW`.
//!
//! Modul ini:
//! 1. Menjalankan seluruh siklus hidup COM (`CoInitializeEx`, `IMMDevice`,
//!    `IAudioClient2`, `IAudioCaptureClient`) di satu thread khusus `"wasapi-raw-in"`
//!    tanpa memindahkan pointer COM lintas-apartment.
//! 2. Meminta `AUDCLNT_STREAMOPTIONS_RAW` terlebih dahulu agar sinyal langsung diambil
//!    dari ADC hardware (bebas distorsi/gerbang bisu APO OEM), lalu otomatis fallback
//!    ke mode shared standar bila driver perangkat (mis. virtual cable lama) menolak RAW.
//! 3. Mempertahankan `WAVEFORMATEX` asli dari `GetMixFormat()` (termasuk `dwChannelMask`
//!    yang valid, tidak ditimpa `0` seperti `cpal` 0.15) dan mengonversi sampel ke
//!    `f32` interleaved tanpa alokasi heap di loop real-time.

use std::{
    ffi::OsString,
    mem,
    os::windows::ffi::OsStringExt,
    ptr, slice,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
};

use windows::{
    core::{GUID, PCWSTR},
    Win32::{
        Devices::Properties::DEVPKEY_Device_FriendlyName,
        Foundation::{CloseHandle, BOOL, HANDLE, WAIT_OBJECT_0},
        Media::{
            Audio::{
                eCapture, eCommunications, eConsole, AudioCategory_Other, AudioClientProperties,
                IAudioCaptureClient, IAudioClient, IAudioClient2, IMMDevice, IMMDeviceEnumerator,
                MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDCLNT_STREAMOPTIONS_RAW,
                DEVICE_STATE_ACTIVE, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM,
            },
            KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE},
            Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT},
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                StructuredStorage::PropVariantClear, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
            },
            Threading::{
                CreateEventW, GetCurrentThread, SetEvent, SetThreadPriority,
                WaitForMultipleObjects, INFINITE, THREAD_PRIORITY_TIME_CRITICAL,
            },
            Variant::VT_LPWSTR,
        },
    },
};

use crate::error::AppError;

/// Mode pembukaan stream input WASAPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    /// Coba `AUDCLNT_STREAMOPTIONS_RAW` (bypass APO OEM), fallback ke shared biasa bila ditolak.
    RawPreferred,
    /// Pakai mode shared standar (melewati APO bawaan driver/OEM).
    DefaultApo,
}

/// Metadata stream capture yang berhasil dibuka.
#[derive(Debug, Clone)]
pub struct WasapiCaptureInfo {
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: usize,
    pub bits_per_sample: u16,
    pub raw_mode_active: bool,
}

/// Stream capture aktif; otomatis berhenti dan menutup handle saat di-`drop`.
pub struct WasapiCaptureStream {
    pub info: WasapiCaptureInfo,
    stop_flag: Arc<AtomicBool>,
    wake_event: isize,
    thread: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy)]
enum DecodedFormat {
    F32,
    I16,
    I24In32,
    I24Packed,
    I32,
}

struct WaveFormatGuard(*mut WAVEFORMATEX);
impl Drop for WaveFormatGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CoTaskMemFree(Some(self.0 as *const _)) };
        }
    }
}

fn cmp_guid(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

unsafe fn detect_sample_format(wfx: *const WAVEFORMATEX) -> Option<DecodedFormat> {
    let tag = (*wfx).wFormatTag as u32;
    let bits = (*wfx).wBitsPerSample;
    match (tag, bits) {
        (WAVE_FORMAT_IEEE_FLOAT, 32) => Some(DecodedFormat::F32),
        (WAVE_FORMAT_PCM, 16) => Some(DecodedFormat::I16),
        (WAVE_FORMAT_PCM, 24) => Some(DecodedFormat::I24Packed),
        (WAVE_FORMAT_PCM, 32) => Some(DecodedFormat::I32),
        (WAVE_FORMAT_EXTENSIBLE, _) => {
            let ext = wfx as *const WAVEFORMATEXTENSIBLE;
            let sub = ptr::addr_of!((*ext).SubFormat).read_unaligned();
            let valid_bits = ptr::addr_of!((*ext).Samples.wValidBitsPerSample).read_unaligned();
            if bits == 32 && cmp_guid(&sub, &KSDATAFORMAT_SUBTYPE_IEEE_FLOAT) {
                Some(DecodedFormat::F32)
            } else if cmp_guid(&sub, &KSDATAFORMAT_SUBTYPE_PCM) {
                match (bits, valid_bits) {
                    (16, _) => Some(DecodedFormat::I16),
                    (24, _) => Some(DecodedFormat::I24Packed),
                    (32, 24) => Some(DecodedFormat::I24In32),
                    (32, _) => Some(DecodedFormat::I32),
                    _ => None,
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

unsafe fn device_friendly_name(device: &IMMDevice) -> Result<String, AppError> {
    let store = device
        .OpenPropertyStore(STGM_READ)
        .map_err(|e| AppError::Internal(format!("OpenPropertyStore gagal: {e}")))?;
    let mut prop = store
        .GetValue(&DEVPKEY_Device_FriendlyName as *const _ as *const _)
        .map_err(|e| AppError::Internal(format!("GetValue FriendlyName gagal: {e}")))?;
    let prop_raw = &prop.as_raw().Anonymous.Anonymous;
    let vt = prop_raw.vt;
    if vt != VT_LPWSTR.0 {
        let _ = PropVariantClear(&mut prop);
        return Err(AppError::Internal(format!("tipe nama perangkat tak valid: {vt}")));
    }
    let ptr_utf16 = *(&prop_raw.Anonymous as *const _ as *const *const u16);
    if ptr_utf16.is_null() {
        let _ = PropVariantClear(&mut prop);
        return Ok("Unknown Input".into());
    }
    let mut len = 0usize;
    while *ptr_utf16.add(len) != 0 {
        len += 1;
    }
    let name = OsString::from_wide(slice::from_raw_parts(ptr_utf16, len))
        .to_string_lossy()
        .into_owned();
    let _ = PropVariantClear(&mut prop);
    Ok(name)
}

fn is_virtual_cable_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("vb-audio")
        || lower.contains("cable input")
        || lower.contains("cable output")
        || lower.contains("voicemeeter")
        || lower.contains("virtual")
}

unsafe fn find_capture_immdevice(
    enumerator: &IMMDeviceEnumerator,
    id_or_name: &str,
) -> Result<(IMMDevice, String), AppError> {
    if id_or_name.is_empty() || id_or_name.eq_ignore_ascii_case("default") {
        // Jika eConsole dibajak VB-Cable, utamakan eCommunications bila itu mic fisik.
        let console_dev = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).ok();
        let comm_dev = enumerator
            .GetDefaultAudioEndpoint(eCapture, eCommunications)
            .ok();

        if let Some(ref c_dev) = console_dev {
            let c_name = device_friendly_name(c_dev).unwrap_or_default();
            if is_virtual_cable_name(&c_name) {
                if let Some(comm) = comm_dev {
                    let comm_name = device_friendly_name(&comm).unwrap_or_default();
                    if !is_virtual_cable_name(&comm_name) {
                        return Ok((comm, comm_name));
                    }
                }
            }
            return Ok((c_dev.clone(), c_name));
        }
        if let Some(comm) = comm_dev {
            let comm_name = device_friendly_name(&comm)?;
            return Ok((comm, comm_name));
        }
        return Err(AppError::NotFound("tidak ada default input device".into()));
    }

    let needle = id_or_name.to_ascii_lowercase();
    let col = enumerator
        .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
        .map_err(|e| AppError::Internal(format!("EnumAudioEndpoints gagal: {e}")))?;
    let count = col
        .GetCount()
        .map_err(|e| AppError::Internal(format!("GetCount gagal: {e}")))?;

    // Pass 1: exact match nama perangkat
    for i in 0..count {
        if let Ok(dev) = col.Item(i) {
            if let Ok(name) = device_friendly_name(&dev) {
                if name == id_or_name {
                    return Ok((dev, name));
                }
            }
        }
    }
    // Pass 2: substring case-insensitive
    for i in 0..count {
        if let Ok(dev) = col.Item(i) {
            if let Ok(name) = device_friendly_name(&dev) {
                if name.to_ascii_lowercase().contains(&needle) {
                    return Ok((dev, name));
                }
            }
        }
    }

    Err(AppError::NotFound(format!(
        "input device tidak ditemukan: {id_or_name}"
    )))
}

unsafe fn activate_and_init_client(
    dev: &IMMDevice,
    mode: CaptureMode,
    requested_frames: Option<u32>,
    requested_rate: Option<u32>,
) -> Result<(IAudioClient, u32, usize, u16, DecodedFormat, bool), AppError> {
    let try_open = |want_raw: bool| -> Result<(IAudioClient, u32, usize, u16, DecodedFormat, bool), String> {
        let client2: IAudioClient2 = dev
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("Activate IAudioClient2 gagal: {e}"))?;

        let mut raw_active = false;
        if want_raw {
            let props = AudioClientProperties {
                cbSize: mem::size_of::<AudioClientProperties>() as u32,
                bIsOffload: BOOL(0),
                eCategory: AudioCategory_Other,
                Options: AUDCLNT_STREAMOPTIONS_RAW,
            };
            client2
                .SetClientProperties(&props)
                .map_err(|e| format!("SetClientProperties(RAW) ditolak: {e}"))?;
            raw_active = true;
        }

        let mix_ptr = client2
            .GetMixFormat()
            .map_err(|e| format!("GetMixFormat gagal: {e}"))?;
        let _guard = WaveFormatGuard(mix_ptr);

        let tag = (*mix_ptr).wFormatTag;
        let mut sr = (*mix_ptr).nSamplesPerSec;
        let ch = (*mix_ptr).nChannels.max(1) as usize;
        let bits = (*mix_ptr).wBitsPerSample;
        let decoded = detect_sample_format(mix_ptr)
            .ok_or_else(|| format!("format mix belum didukung (tag={tag}, bits={bits})"))?;

        let mut stream_flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        if let Some(target_sr) = requested_rate {
            if target_sr > 0 && target_sr != sr {
                let bytes_per_sample = (bits / 8) as u32;
                (*mix_ptr).nSamplesPerSec = target_sr;
                (*mix_ptr).nAvgBytesPerSec = target_sr * (ch as u32) * bytes_per_sample;
                sr = target_sr;
                stream_flags |=
                    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            }
        }

        let hns_duration = match requested_frames {
            Some(frames) if frames > 0 => (frames as i64 * 10_000_000) / (sr.max(1) as i64),
            _ => 0,
        };

        let client: IAudioClient = client2.into();
        if let Err(first_err) = client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            stream_flags,
            hns_duration,
            0,
            mix_ptr,
            None,
        ) {
            if hns_duration != 0 {
                // Bila driver menolak ukuran buffer custom, ulangi dengan period default driver (0).
                let retry2: IAudioClient2 = dev
                    .Activate(CLSCTX_ALL, None)
                    .map_err(|e| format!("re-Activate gagal: {e}"))?;
                if want_raw {
                    let props = AudioClientProperties {
                        cbSize: mem::size_of::<AudioClientProperties>() as u32,
                        bIsOffload: BOOL(0),
                        eCategory: AudioCategory_Other,
                        Options: AUDCLNT_STREAMOPTIONS_RAW,
                    };
                    retry2
                        .SetClientProperties(&props)
                        .map_err(|e| format!("re-SetClientProperties(RAW) gagal: {e}"))?;
                }
                let retry_client: IAudioClient = retry2.into();
                retry_client
                    .Initialize(AUDCLNT_SHAREMODE_SHARED, stream_flags, 0, 0, mix_ptr, None)
                    .map_err(|e| format!("Initialize gagal ({first_err}; retry default: {e})"))?;
                return Ok((retry_client, sr, ch, bits, decoded, raw_active));
            }
            return Err(format!("Initialize gagal: {first_err}"));
        }

        Ok((client, sr, ch, bits, decoded, raw_active))
    };

    match mode {
        CaptureMode::RawPreferred => match try_open(true) {
            Ok(ok) => Ok(ok),
            Err(raw_err) => {
                tracing::warn!("WASAPI RAW tidak didukung pada perangkat ini ({raw_err}), fallback ke mode shared standar");
                try_open(false).map_err(AppError::Internal)
            }
        },
        CaptureMode::DefaultApo => try_open(false).map_err(AppError::Internal),
    }
}

unsafe fn decode_into_f32(
    src: *const u8,
    samples_total: usize,
    fmt: DecodedFormat,
    out: &mut Vec<f32>,
) {
    out.clear();
    if out.capacity() < samples_total {
        out.reserve(samples_total - out.capacity());
    }
    match fmt {
        DecodedFormat::F32 => {
            let s = slice::from_raw_parts(src as *const f32, samples_total);
            out.extend_from_slice(s);
        }
        DecodedFormat::I16 => {
            let s = slice::from_raw_parts(src as *const i16, samples_total);
            for &v in s {
                out.push(v as f32 / 32768.0);
            }
        }
        DecodedFormat::I32 => {
            let s = slice::from_raw_parts(src as *const i32, samples_total);
            for &v in s {
                out.push((v as f64 / 2147483648.0) as f32);
            }
        }
        DecodedFormat::I24In32 => {
            let s = slice::from_raw_parts(src as *const i32, samples_total);
            for &v in s {
                // Pada WAVEFORMATEXTENSIBLE 32-bit container dengan 24 valid bits,
                // data adalah MSB-justified (24 bit teratas dari i32).
                out.push((v as f64 / 2147483648.0) as f32);
            }
        }
        DecodedFormat::I24Packed => {
            let bytes = slice::from_raw_parts(src, samples_total * 3);
            for chunk in bytes.chunks_exact(3) {
                let raw = ((chunk[2] as i32) << 24)
                    | ((chunk[1] as u32 as i32) << 16)
                    | ((chunk[0] as u32 as i32) << 8);
                out.push((raw as f64 / 2147483648.0) as f32);
            }
        }
    }
}

impl WasapiCaptureStream {
    /// Buka dan langsung jalankan capture WASAPI pada perangkat `id_or_name`.
    /// `on_samples` menerima slice interleaved `&[f32]` dan jumlah channel.
    pub fn start<F>(
        id_or_name: &str,
        mode: CaptureMode,
        requested_frames: Option<u32>,
        requested_rate: Option<u32>,
        mut on_samples: F,
    ) -> Result<Self, AppError>
    where
        F: FnMut(&[f32], usize) + Send + 'static,
    {
        let wake_handle = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
            .map_err(|e| AppError::Internal(format!("CreateEventW wake gagal: {e}")))?;
        let wake_raw = wake_handle.0;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop_flag);
        let target_id = id_or_name.to_string();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<WasapiCaptureInfo, AppError>>();

        let thread = thread::Builder::new()
            .name("wasapi-raw-in".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);

                let setup = (|| -> Result<(IAudioClient, IAudioCaptureClient, HANDLE, WasapiCaptureInfo, DecodedFormat), AppError> {
                    let enumerator: IMMDeviceEnumerator =
                        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                            .map_err(|e| AppError::Internal(format!("MMDeviceEnumerator gagal: {e}")))?;
                    let (dev, device_name) = find_capture_immdevice(&enumerator, &target_id)?;
                    let (client, sample_rate, channels, bits_per_sample, decoded_fmt, raw_mode_active) =
                        activate_and_init_client(&dev, mode, requested_frames, requested_rate)?;

                    let sample_event = CreateEventW(None, false, false, PCWSTR::null())
                        .map_err(|e| AppError::Internal(format!("CreateEventW sample gagal: {e}")))?;
                    if let Err(e) = client.SetEventHandle(sample_event) {
                        let _ = CloseHandle(sample_event);
                        return Err(AppError::Internal(format!("SetEventHandle gagal: {e}")));
                    }
                    let capture_client: IAudioCaptureClient = match client.GetService() {
                        Ok(c) => c,
                        Err(e) => {
                            let _ = CloseHandle(sample_event);
                            return Err(AppError::Internal(format!("GetService(IAudioCaptureClient) gagal: {e}")));
                        }
                    };
                    if let Err(e) = client.Start() {
                        let _ = CloseHandle(sample_event);
                        return Err(AppError::Internal(format!("IAudioClient::Start gagal: {e}")));
                    }

                    let info = WasapiCaptureInfo {
                        device_name,
                        sample_rate,
                        channels,
                        bits_per_sample,
                        raw_mode_active,
                    };
                    Ok((client, capture_client, sample_event, info, decoded_fmt))
                })();

                let (client, capture_client, sample_event, info, decoded_fmt) = match setup {
                    Ok(ok) => {
                        let _ = ready_tx.send(Ok(ok.3.clone()));
                        ok
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };

                let channels = info.channels;
                let mut f32_scratch: Vec<f32> = Vec::with_capacity(4096 * channels);
                let handles = [HANDLE(wake_raw), sample_event];

                while !stop_thread.load(Ordering::Relaxed) {
                    let wait_rc = WaitForMultipleObjects(&handles, false, INFINITE);
                    if wait_rc == WAIT_OBJECT_0 || stop_thread.load(Ordering::Relaxed) {
                        break;
                    }
                    if wait_rc.0 != WAIT_OBJECT_0.0 + 1 {
                        break;
                    }

                    loop {
                        let next_frames = match capture_client.GetNextPacketSize() {
                            Ok(0) => break,
                            Ok(n) => n,
                            Err(e) => {
                                tracing::error!("WASAPI GetNextPacketSize error: {e}");
                                stop_thread.store(true, Ordering::Relaxed);
                                break;
                            }
                        };
                        let _ = next_frames;

                        let mut data_ptr: *mut u8 = ptr::null_mut();
                        let mut frames_to_read: u32 = 0;
                        let mut flags: u32 = 0;
                        if let Err(e) = capture_client.GetBuffer(
                            &mut data_ptr,
                            &mut frames_to_read,
                            &mut flags,
                            None,
                            None,
                        ) {
                            tracing::error!("WASAPI GetBuffer error: {e}");
                            break;
                        }

                        if frames_to_read > 0 {
                            let total_samples = frames_to_read as usize * channels;
                            let is_silent =
                                (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();
                            if is_silent {
                                f32_scratch.clear();
                                f32_scratch.resize(total_samples, 0.0);
                            } else {
                                decode_into_f32(data_ptr, total_samples, decoded_fmt, &mut f32_scratch);
                            }
                            on_samples(&f32_scratch, channels);
                        }

                        let _ = capture_client.ReleaseBuffer(frames_to_read);
                    }
                }

                let _ = client.Stop();
                let _ = CloseHandle(sample_event);
            })
            .map_err(|e| {
                unsafe {
                    let _ = CloseHandle(wake_handle);
                }
                AppError::Internal(format!("gagal spawn thread wasapi-raw-in: {e}"))
            })?;

        match ready_rx.recv() {
            Ok(Ok(info)) => Ok(Self {
                info,
                stop_flag,
                wake_event: wake_raw,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                stop_flag.store(true, Ordering::Release);
                unsafe {
                    let _ = SetEvent(wake_handle);
                }
                let _ = thread.join();
                unsafe {
                    let _ = CloseHandle(wake_handle);
                }
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Release);
                unsafe {
                    let _ = SetEvent(wake_handle);
                }
                let _ = thread.join();
                unsafe {
                    let _ = CloseHandle(wake_handle);
                }
                Err(AppError::Internal(
                    "thread wasapi-raw-in berhenti sebelum siap".into(),
                ))
            }
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            unsafe {
                let _ = SetEvent(HANDLE(self.wake_event));
            }
            let _ = handle.join();
            unsafe {
                let _ = CloseHandle(HANDLE(self.wake_event));
            }
        }
    }
}

impl Drop for WasapiCaptureStream {
    fn drop(&mut self) {
        self.stop();
    }
}
