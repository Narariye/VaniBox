import { invoke } from "@tauri-apps/api/core";
import type {
  AudioMetrics,
  BackupEntry,
  Board,
  DeviceInfo,
  DiagnosticsReport,
  Effect,
  HotkeyBinding,
  ImportReport,
  MicProbeResult,
  MicScanResult,
  PairedDevice,
  RemoteStatus,
  RoutingState,
  SoundItem,
  VoicePreset,
  VoiceTestStats,
} from "../types";

/**
 * Wrapper bertipe untuk command Tauri (blueprint §9). Nama argumen camelCase
 * di sini dipetakan Tauri ke snake_case di Rust.
 * Backend mengembalikan error sebagai string; "belum diimplementasikan: ..."
 * berarti stub — gunakan `isNotImplemented` untuk menanganinya.
 */
export const api = {
  boards: {
    list: () => invoke<Board[]>("boards_list"),
    create: (name: string) => invoke<Board>("boards_create", { name }),
    rename: (boardId: string, name: string) => invoke<Board>("boards_rename", { boardId, name }),
    delete: (boardId: string) => invoke<void>("boards_delete", { boardId }),
  },
  sounds: {
    pickFiles: () => invoke<string[]>("pick_audio_files"),
    import: (boardId: string, filePaths: string[]) =>
      invoke<ImportReport[]>("sounds_import", { boardId, filePaths }),
    list: (boardId: string, search?: string) =>
      invoke<SoundItem[]>("sounds_list", { boardId, search: search ?? null }),
    play: (soundId: string, mode: string) => invoke<void>("sounds_play", { soundId, mode }),
    stop: (soundId: string) => invoke<void>("sounds_stop", { soundId }),
    stopAll: () => invoke<void>("sounds_stop_all"),
    setVolume: (soundId: string, volume: number) => invoke<void>("sounds_set_volume", { soundId, volume }),
    setMasterVolume: (volume: number) => invoke<void>("sounds_set_master_volume", { volume }),
    rename: (soundId: string, name: string) => invoke<void>("sounds_rename", { soundId, name }),
    delete: (boardId: string, soundId: string) => invoke<void>("sounds_delete", { boardId, soundId }),
    reorder: (boardId: string, soundIds: string[]) =>
      invoke<void>("sounds_reorder", { boardId, soundIds }),
    listLibrary: (search?: string, favoritesOnly = false) =>
      invoke<SoundItem[]>("sounds_list_library", { search: search ?? null, favoritesOnly }),
    setFavorite: (soundId: string, isFavorite: boolean) =>
      invoke<void>("sounds_set_favorite", { soundId, isFavorite }),
    linkToBoard: (boardId: string, soundId: string) =>
      invoke<void>("sounds_link_to_board", { boardId, soundId }),
    playingIds: () => invoke<string[]>("sounds_playing_ids"),
    getQuickDeck: () => invoke<(string | null)[]>("quick_deck_get"),
    setQuickDeck: (slots: (string | null)[]) =>
      invoke<(string | null)[]>("quick_deck_set", { slots }),
  },
  hotkeys: {
    register: (actionId: string, shortcut: string, triggerMode = "press") =>
      invoke<HotkeyBinding>("hotkeys_register", { actionId, shortcut, triggerMode }),
    unregister: (actionId: string) => invoke<void>("hotkeys_unregister", { actionId }),
    list: () => invoke<HotkeyBinding[]>("hotkeys_list"),
    trigger: (actionId: string, pressed = true) =>
      invoke<void>("hotkeys_trigger", { actionId, pressed }),
  },
  voice: {
    listInputDevices: () => invoke<DeviceInfo[]>("voice_list_input_devices"),
    listOutputDevices: () => invoke<DeviceInfo[]>("voice_list_output_devices"),
    start: (inputDeviceId: string, virtualOutputId: string, monitorOutputId?: string | null) =>
      invoke<void>("voice_start", {
        inputDeviceId,
        virtualOutputId,
        monitorOutputId: monitorOutputId ?? null,
      }),
    stop: () => invoke<void>("voice_stop"),
    metrics: () => invoke<AudioMetrics>("voice_metrics"),
    listPresets: () => invoke<VoicePreset[]>("voice_list_presets"),
    savePreset: (
      name: string,
      inputGainDb: number,
      outputGainDb: number,
      wetMix: number,
      effects: Effect[],
    ) =>
      invoke<VoicePreset>("voice_save_preset", {
        name,
        inputGainDb,
        outputGainDb,
        wetMix,
        effects,
      }),
    deletePreset: (presetId: string) => invoke<void>("voice_delete_preset", { presetId }),
    setPreset: (presetId: string) => invoke<void>("voice_set_preset", { presetId }),
    setChain: (inputGainDb: number, outputGainDb: number, wetMix: number, effects: Effect[]) =>
      invoke<void>("voice_set_chain", { inputGainDb, outputGainDb, wetMix, effects }),
    setParameter: (effectId: string, parameter: string, value: number) =>
      invoke<void>("voice_set_parameter", { effectId, parameter, value }),
    setBypass: (enabled: boolean) => invoke<void>("voice_set_bypass", { enabled }),
    setMute: (enabled: boolean) => invoke<void>("voice_set_mute", { enabled }),
    setMonitoring: (enabled: boolean) => invoke<void>("voice_set_monitoring", { enabled }),
    testStart: (inputDeviceId: string) => invoke<void>("voice_test_start", { inputDeviceId }),
    testStop: () => invoke<VoiceTestStats>("voice_test_stop"),
    testRender: () => invoke<ArrayBuffer>("voice_test_render"),
    testPlay: (outputDeviceId: string | null) =>
      invoke<VoiceTestStats>("voice_test_play", { outputDeviceId }),
    testStopPlayback: () => invoke<void>("voice_test_stop_playback"),
    testProbe: (inputDeviceId: string) => invoke<MicProbeResult[]>("voice_test_probe", { inputDeviceId }),
    testScan: (seconds?: number) => invoke<MicScanResult[]>("voice_test_scan", { seconds: seconds ?? null }),
  },
  routing: {
    get: () => invoke<RoutingState>("routing_get"),
    setVoiceToVirtualMic: (enabled: boolean) => invoke<void>("routing_set_voice_to_virtual_mic", { enabled }),
    setSoundboardToVirtualMic: (enabled: boolean) =>
      invoke<void>("routing_set_soundboard_to_virtual_mic", { enabled }),
    setSoundMonitor: (enabled: boolean) => invoke<void>("routing_set_sound_monitor", { enabled }),
    setPanicMute: (enabled: boolean) => invoke<void>("routing_set_panic_mute", { enabled }),
  },
  backup: {
    create: (destination?: string | null) =>
      invoke<BackupEntry>("backup_create", { destination: destination ?? null }),
    restore: (archivePath: string) => invoke<void>("backup_restore", { archivePath }),
    history: () => invoke<BackupEntry[]>("backup_history"),
    storageInfo: () => invoke<string>("storage_info"),
  },
  diagnostics: {
    report: () => invoke<DiagnosticsReport>("diagnostics_report"),
  },
  system: {
    openVbCablePage: () => invoke<void>("open_vbcable_download"),
  },
  remote: {
    start: (allowLan: boolean, port = 8787) =>
      invoke<RemoteStatus>("remote_start", { allowLan, port }),
    stop: () => invoke<RemoteStatus>("remote_stop"),
    status: () => invoke<RemoteStatus>("remote_status"),
    listDevices: () => invoke<PairedDevice[]>("remote_list_devices"),
    revokeDevice: (deviceId: string) => invoke<void>("remote_revoke_device", { deviceId }),
  },
};

export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}

export function isNotImplemented(e: unknown): boolean {
  return errorMessage(e).startsWith("belum diimplementasikan");
}
