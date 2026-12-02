import { create } from "zustand";

export type AppLang = "en" | "id";

interface LangState {
  lang: AppLang;
  setLang: (lang: AppLang) => void;
}

const LANG_KEY = "ps_lang";

function readInitialLang(): AppLang {
  const saved = localStorage.getItem(LANG_KEY);
  return saved === "id" ? "id" : "en";
}

export const useLangStore = create<LangState>((set) => ({
  lang: readInitialLang(),
  setLang: (lang) => {
    localStorage.setItem(LANG_KEY, lang);
    set({ lang });
  },
}));

const DICT = {
  en: {
    // AppShell & Nav
    nav_soundboard: "Soundboard",
    nav_voice: "Voice Studio",
    nav_mixer: "Mixer",
    nav_hotkeys: "Hotkeys",
    nav_library: "Library",
    nav_settings: "Settings",
    nav_remote: "Remote",
    nav_diagnostics: "Diagnostics",
    tutorial_btn: "Tutorial",
    setup_tutorial: "Setup Tutorial",
    stop_all: "Stop All Sounds",
    panic_mute: "Panic Mute Virtual Mic",
    panic_muted: "Virtual Mic MUTED",
    // Settings
    settings_title: "Settings & Backups",
    settings_sub: "Customize visual style, language, Dark/Bright mode, and local backups.",
    lang_title: "Language",
    lang_sub: "Switch interface language between English and Bahasa Indonesia.",
    appearance_title: "Appearance",
    appearance_sub: "Choose between all 3 studio themes and Dark or Bright polarity.",
    storage_title: "Storage & Snapshots",
    storage_sub: "Create a full ZIP backup of your SQLite database and imported audio assets.",
    create_backup: "Create Backup",
    backup_history: "Backup History",
    no_backups: "No backups recorded yet.",
    restore: "Restore",
    // Onboarding
    ob_title: "Quick Setup & Guide",
    ob_step_of: "of",
    ob_step: "Step",
    ob_skip: "Skip",
    ob_back: "Back",
    ob_next: "Next",
    ob_done: "Get Started",
    ob_s1_title: "Welcome to VaniBox",
    ob_s1_sub: "Local-first, low-latency Soundboard & Voice Changer powered by Rust. Pick your favorite visual style:",
    ob_s2_title: "Virtual Mic Check (VB-Cable)",
    ob_s2_sub: "To route your mic & soundboard into Discord, Roblox, or OBS, Windows requires a Virtual Audio Cable driver.",
    ob_s2_ok: "Virtual Mic Detected:",
    ob_s2_missing: "Virtual Mic not detected on Windows",
    ob_s2_missing_sub: "Download & install VB-Cable (free; run Setup x64 as Administrator).",
    ob_s2_dl: "Download VB-Cable",
    ob_s2_recheck: "Re-check",
    ob_s2_tip_title: "Tip after installing VB-Cable:",
    ob_s2_tip_body: "If your PC audio goes silent, Windows may have switched Default Speaker to CABLE Input. Click the taskbar Speaker icon and switch back to your original speakers/headphones.",
    ob_s3_title: "Connecting to Discord / Roblox / OBS",
    ob_s3_sub: "Once VB-Cable is installed, follow these 3 quick steps:",
    ob_s3_1_t: "Open Voice Studio",
    ob_s3_1_b: "Select your physical Microphone Input, set Virtual Mic Output to CABLE Input, then click Start Engine.",
    ob_s3_2_t: "Set Input in Discord / Roblox / OBS",
    ob_s3_2_b: "Open Voice / Audio Settings -> Microphone and select CABLE Output (VB-Audio Virtual Cable).",
    ob_s3_3_t: "Trigger Effects & Soundboards",
    ob_s3_3_b: "Pick voice presets in Voice Studio, import clips in Soundboard, and bind shortcuts in Hotkeys.",
    ob_s4_title: "Ready to Go!",
    ob_s4_sub: "You're all set. Control soundboards from your phone via Remote (QR pairing) or reopen this tutorial anytime.",
    // Voice Studio
    vs_no_vm_title: "Virtual Mic (VB-Cable) not detected.",
    vs_no_vm_sub: "Install VB-Cable so your mic & soundboard appear in Discord/Roblox/OBS, then click Re-check.",
    vs_reset: "Reset to Default",
    vs_save: "Save",
    vs_preset_ph: "New preset name...",
    // Soundboards
    sb_new_ph: "New board name...",
    sb_empty_boards: "No boards yet.",
    sb_sounds_on_board: "Sounds on Board",
    sb_search_ph: "Search sounds...",
    sb_import_ph: "Audio file path (WAV / MP3 / OGG / FLAC)...",
    sb_empty_sounds: "No sounds on this board yet. Enter a WAV/MP3/OGG/FLAC file path above to import.",
    // Mixer & Hotkeys
    mx_sub: "Route processed voice and soundboard audio.",
    hk_add: "Add / Update Binding",
    hk_register: "Register",
    hk_remove: "Remove",
    hk_empty: "No hotkeys registered yet.",
  },
  id: {
    // AppShell & Nav
    nav_soundboard: "Soundboard",
    nav_voice: "Voice Studio",
    nav_mixer: "Mixer",
    nav_hotkeys: "Hotkeys",
    nav_library: "Library",
    nav_settings: "Pengaturan",
    nav_remote: "Remote",
    nav_diagnostics: "Diagnostik",
    tutorial_btn: "Tutorial",
    setup_tutorial: "Panduan Setup",
    stop_all: "Stop Semua Suara",
    panic_mute: "Panic Mute Virtual Mic",
    panic_muted: "Virtual Mic DIBISUKAN",
    // Settings
    settings_title: "Pengaturan & Backup",
    settings_sub: "Atur tampilan, bahasa, mode Dark/Bright, dan backup lokal.",
    lang_title: "Bahasa / Language",
    lang_sub: "Pilih bahasa antarmuka antara English dan Bahasa Indonesia.",
    appearance_title: "Tampilan",
    appearance_sub: "Pilih salah satu dari 3 tema studio dan mode Dark atau Bright.",
    storage_title: "Penyimpanan & Snapshot",
    storage_sub: "Buat backup ZIP lengkap berisi database SQLite dan file audio.",
    create_backup: "Buat Backup",
    backup_history: "Riwayat Backup",
    no_backups: "Belum ada backup tersimpan.",
    restore: "Pulihkan",
    // Onboarding
    ob_title: "Setup & Panduan Cepat",
    ob_step_of: "dari",
    ob_step: "Langkah",
    ob_skip: "Lewati",
    ob_back: "Kembali",
    ob_next: "Lanjut",
    ob_done: "Mulai Pakai",
    ob_s1_title: "Selamat Datang di VaniBox",
    ob_s1_sub: "Soundboard & Voice Changer lokal berlatensi rendah berbasis Rust. Pilih tampilan favoritmu:",
    ob_s2_title: "Cek Virtual Mic (VB-Cable)",
    ob_s2_sub: "Agar suara mic & soundboard muncul di Discord, Roblox, atau OBS, Windows membutuhkan driver Virtual Audio Cable.",
    ob_s2_ok: "Virtual Mic Terdeteksi:",
    ob_s2_missing: "Virtual Mic belum terdeteksi di Windows",
    ob_s2_missing_sub: "Download & install VB-Cable (gratis; jalankan Setup x64 sebagai Administrator).",
    ob_s2_dl: "Download VB-Cable",
    ob_s2_recheck: "Cek Ulang",
    ob_s2_tip_title: "Tips setelah install VB-Cable:",
    ob_s2_tip_body: "Jika suara laptop/PC tiba-tiba hilang, Windows biasanya memindahkan Default Speaker ke CABLE Input. Klik ikon Speaker di taskbar lalu kembalikan ke speaker/headphone asli kamu.",
    ob_s3_title: "Menyambungkan ke Discord / Roblox / OBS",
    ob_s3_sub: "Setelah VB-Cable terpasang, ikuti 3 langkah singkat ini:",
    ob_s3_1_t: "Buka Voice Studio",
    ob_s3_1_b: "Pilih Microphone Input fisik kamu, set Virtual Mic Output ke CABLE Input, lalu klik Start Engine.",
    ob_s3_2_t: "Atur Input di Discord / Roblox / OBS",
    ob_s3_2_b: "Buka Settings -> Voice / Audio -> Microphone lalu pilih CABLE Output (VB-Audio Virtual Cable).",
    ob_s3_3_t: "Mainkan Efek & Soundboard",
    ob_s3_3_b: "Pilih preset suara di Voice Studio, import klip di Soundboard, dan atur shortcut di Hotkeys.",
    ob_s4_title: "Siap Digunakan!",
    ob_s4_sub: "Semua siap. Kontrol soundboard dari HP lewat menu Remote (scan QR) atau buka ulang panduan ini kapan saja.",
    // Voice Studio
    vs_no_vm_title: "Virtual Mic (VB-Cable) belum terdeteksi.",
    vs_no_vm_sub: "Pasang VB-Cable agar mic & soundboard muncul di Discord/Roblox/OBS, lalu klik Cek Ulang.",
    vs_reset: "Reset ke Default",
    vs_save: "Simpan",
    vs_preset_ph: "Nama preset baru...",
    // Soundboards
    sb_new_ph: "Nama board baru...",
    sb_empty_boards: "Belum ada board.",
    sb_sounds_on_board: "Sound di Board",
    sb_search_ph: "Cari sound...",
    sb_import_ph: "Path file audio (WAV / MP3 / OGG / FLAC)...",
    sb_empty_sounds: "Belum ada sound di board ini. Masukkan path file WAV/MP3/OGG/FLAC di atas untuk import.",
    // Mixer & Hotkeys
    mx_sub: "Atur routing suara mic dan playback soundboard.",
    hk_add: "Tambah / Ubah Binding",
    hk_register: "Daftarkan",
    hk_remove: "Hapus",
    hk_empty: "Belum ada hotkey terdaftar.",
  },
} as const;

export type I18nKey = keyof typeof DICT.en;

export function useT() {
  const lang = useLangStore((s) => s.lang);
  return (key: I18nKey): string => DICT[lang][key];
}
