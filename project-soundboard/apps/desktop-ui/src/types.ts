// Cermin tipe Rust. Jaga agar sinkron dengan src-tauri/src (serde -> JSON).

export interface Board {
  id: string;
  name: string;
  position: number;
  created_at: string;
}

export interface SoundItem {
  id: string;
  name: string;
  file_path: string;
  storage_mode: string;
  format: string;
  duration_ms: number;
  size_bytes: number;
  sample_rate: number | null;
  channels: number | null;
  loudness_lufs: number | null;
  peak_db: number | null;
  gain_offset_db: number;
  volume: number;
  playback_mode: PlaybackMode;
  is_favorite: boolean;
  position: number;
}

export interface BackupEntry {
  id: string;
  archive_path: string;
  size_bytes: number;
  created_at: string;
}

export interface RemoteStatus {
  running: boolean;
  allow_lan: boolean;
  url: string | null;
  pairing_token: string | null;
  qr_svg: string | null;
}

export interface PairedDevice {
  id: string;
  name: string;
  paired_at: string;
  last_seen_at: string | null;
  revoked_at: string | null;
}

export interface ImportReport {
  file_name: string;
  duration_ms: number | null;
  size_bytes: number;
  status: "pending" | "imported" | { failed: { reason: string } };
  sound: SoundItem | null;
}

export interface DeviceInfo {
  id: string;
  name: string;
  is_default: boolean;
  is_bluetooth: boolean;
  is_virtual_cable: boolean;
}

export interface HotkeyBinding {
  action_id: string;
  shortcut: string;
  trigger_mode: string;
  enabled: boolean;
}

export interface RoutingState {
  voice_to_virtual_mic: boolean;
  monitor_voice: boolean;
  soundboard_to_virtual_mic: boolean;
  monitor_soundboard: boolean;
  panic_mute: boolean;
}

export interface DiagnosticsReport {
  app_version: string;
  is_elevated: boolean | null;
  firewall_ok: boolean | null;
  latency_p95_ms: number | null;
}

export type PlaybackMode = "one_shot" | "loop" | "toggle" | "hold";

export interface VoiceTestStats {
  device: string;
  sample_rate: number;
  channels: number;
  channel_used: string;
  seconds: number;
  raw_peak: number;
  processed_peak: number;
  played_on: string | null;
  verdict: string;
}

export interface MicScanResult {
  id: string;
  name: string;
  is_default: boolean;
  sample_rate: number;
  channels: number;
  peak: number;
  error: string | null;
}

export interface MicProbeResult {
  label: string;
  channels: number;
  sample_rate: number;
  format: string;
  peak: number;
  error: string | null;
}

export interface AudioMetrics {
  running: boolean;
  sample_rate_hz: number;
  buffer_frames: number;
  p50_ms: number;
  p95_ms: number;
  fill_pct: number;
  drift_ppm: number;
  input_peak: number;
  output_peak: number;
  clipped: boolean;
  underruns: number;
  overruns: number;
}

export type Effect =
  | { type: "noise_gate"; enabled: boolean; threshold_db: number }
  | { type: "pitch_shift"; enabled: boolean; semitones: number }
  | { type: "eq"; enabled: boolean; profile: string }
  | { type: "compressor"; enabled: boolean; ratio: number }
  | { type: "limiter"; enabled: boolean; ceiling_db: number };

export interface VoicePreset {
  id: string;
  name: string;
  is_builtin: boolean;
  is_favorite: boolean;
  input_gain_db: number;
  output_gain_db: number;
  wet_mix: number;
  effects: Effect[];
}
