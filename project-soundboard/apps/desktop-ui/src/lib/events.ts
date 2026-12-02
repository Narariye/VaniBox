import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/**
 * Event dari backend (blueprint §9). Hanya status/meter/metadata; JANGAN
 * mengirim data audio mentah lewat event UI.
 */
export interface EventMap {
  playback_started: { sound_id: string };
  playback_stopped: { sound_id: string; reason: string };
  playback_meter: { peak: number; rms: number };
  hotkey_pressed: { action_id: string };
  hotkey_released: { action_id: string };
  hotkey_conflict: { action_id: string; shortcut: string };
  voice_device_changed: { device_id: string; state: string };
  voice_meter: { input_peak: number; output_peak: number; clipping: boolean };
  voice_latency_stats: { p50_ms: number; p95_ms: number; drift_ppm: number };
  voice_virtual_output_state: { connected: boolean; device_name: string };
  remote_device_paired: { device_id: string };
  remote_device_disconnected: { device_id: string };
}

export function onEvent<K extends keyof EventMap>(
  name: K,
  handler: (payload: EventMap[K]) => void,
): Promise<UnlistenFn> {
  return listen<EventMap[K]>(name, (e) => handler(e.payload));
}
