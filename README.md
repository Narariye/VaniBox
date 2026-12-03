# VaniBox

A **local-first** (100% offline) low-latency Soundboard & Voice Changer built with **Rust + Tauri + WebView2** and a **WASAPI 48 kHz float32** audio engine.
*(Named **VaniBox** after the Sanskrit word **Vāṇī / वाणी**, meaning voice, speech, or sound.)*

[![Download VaniBox](https://img.shields.io/badge/Download_VaniBox-Windows_64--bit-6366F1?style=for-the-badge&logo=windows11&logoColor=white)](https://github.com/Narariye/VaniBox/releases)
![Offline-First](https://img.shields.io/badge/100%25_Offline-Zero_Cloud-10B981?style=for-the-badge)

https://github.com/user-attachments/assets/4a6446d4-131c-4380-ab11-df43d7c8bab3

---

## 1. Files in This Folder
- **`VaniBox.exe`** — Main desktop application (UI & fonts embedded inside the executable).
- **`WebView2Loader.dll`** — **Required** alongside `VaniBox.exe` in the same folder.
- **`Install-VaniBox.bat`** / **`Install-VaniBox.ps1`** — Quick installer that copies VaniBox to `%LocalAppData%\Programs\VaniBox`, creates Desktop & Start Menu shortcuts, and checks for **VB-Cable**.

---

## 2. Compatibility & Minimum Requirements

| Component | Minimum | Recommended |
|---|---|---|
| **OS** | **Windows 10 64-bit** (Version 1809 / Build 17763+) or **Windows 11 64-bit** | Latest Windows 10/11 64-bit |
| **Runtime** | **Microsoft Edge WebView2 Runtime** *(built-in on Win 11, usually present on Win 10)* | Latest WebView2 Runtime |
| **CPU** | Dual-Core 64-bit (`x86_64`) | Quad-Core or better |
| **RAM** | **4 GB** *(~408 MB idle footprint measured)* | **8 GB+** *(when running alongside Discord / Roblox)* |
| **Storage** | **~35 MB** for app + **500 MB** free space | 1 GB+ *(for audio clips & ZIP backups)* |
| **Audio** | Standard onboard/USB audio (**WASAPI 48 kHz**) | + **VB-Audio Virtual Cable** *(for virtual mic)* |
| **Network** | **Not required** (100% offline) | Local Wi-Fi *(only when using Mobile Remote)* |

> **32-bit Note:** The current release targets **Windows 64-bit (`x86_64`)** only and does not support 32-bit (`x86`) Windows.

---

## 3. Connecting Your Microphone to Discord / Roblox / OBS

Because Discord, Roblox, and OBS read microphones from a **Windows kernel audio driver**, a **Virtual Audio Cable** is required so your processed mic and soundboard audio appear as a microphone:

1. **Install VB-Cable (once):**
   - Download from [vb-audio.com/Cable](https://vb-audio.com/Cable/) (free).
   - Extract the ZIP → right-click `VBCABLE_Setup_x64.exe` → **Run as administrator** → **Install Driver** (reboot if prompted).
   - *Tip:* After installing VB-Cable, if your PC speaker audio goes silent because Windows switched Default Output to `CABLE Input`, click the Speaker icon in the Windows taskbar and switch back to your original speakers/headphones.
2. **Configure VaniBox:**
   - Open **Voice Studio**:
     - **Microphone Input:** select your physical microphone.
     - **Virtual Mic Output:** select **`CABLE Input (VB-Audio Virtual Cable)`**.
     - **Monitor Headphone:** leave `(Disabled)` unless testing locally with headphones.
     - Click **Start Engine**.
   - Open **Mixer**: make sure **Send Voice Changer to Virtual Mic** and **Send Soundboard to Virtual Mic** are **ON**, and **Panic Mute** is **OFF**.
3. **Configure Your Target App:**
   - **Discord:** *Settings → Voice & Video → Microphone* → **`CABLE Output (VB-Audio Virtual Cable)`**.
   - **Roblox Voice:** *Esc → Settings → Input Device* → **`CABLE Output (VB-Audio Virtual Cable)`** *(or set `CABLE Output` as Default Recording Device in Windows Sound Settings)*.
   - **OBS:** add an *Audio Input Capture* source using **`CABLE Output (VB-Audio Virtual Cable)`**.

---

## 4. Key Features & Controls
- **Theme Wheel (Left Sidebar):** Hover to preview, click to **PIN** open, and **scroll your mouse wheel** to switch styles (**Studio Signal**, **Frosted Aurora Glass**, **Tactile Cartoon Arcade**) and **Dark / Bright** modes.
- **Setup Tutorial:** Reopen anytime from the **Tutorial** button in the top bar or **Setup Tutorial** in the left sidebar.
- **Emergency Controls (Top Bar):** **Stop All Sounds (`F12`)** and **Panic Mute Virtual Mic**.
- **Quick Deck (10 Slots):** Pin favorite soundboard clips with global hotkeys (`WH_KEYBOARD_LL` + NumPad support) and automatic one-shot clear when playback finishes.
- **Voice Studio:** **WASAPI RAW** microphone capture with **Natural**, **Female**, **Male**, **Deep**, **High**, **Robot**, **Radio**, **Monster**, and **Chipmunk** presets, custom preset saving, and **Reset to Default**.
- **Mobile Remote:** Enable in **Remote** and scan the QR code from your phone on the same Wi-Fi network.

---

## 5. Building From Source (Developer Notes)

1. **Build Frontend UI (`apps/desktop-ui`):**
   ```powershell
   npm --prefix project-soundboard/apps/desktop-ui run build
   ```
2. **Run Rust Unit Tests (`35` tests):**
   Ensure **WinLibs 64-bit (`mingw64\bin`)** is ahead of any 32-bit MinGW (`C:\MinGW\bin`) in `PATH`:
   ```powershell
   cargo +stable-x86_64-pc-windows-gnu test --manifest-path project-soundboard/src-tauri/Cargo.toml
   ```
3. **Build Release `.exe` (requires `--features tauri/custom-protocol` to embed UI & fonts):**
   ```powershell
   cargo +stable-x86_64-pc-windows-gnu build --release --manifest-path project-soundboard/src-tauri/Cargo.toml --features tauri/custom-protocol
   ```
4. **Deploy:**
   Copy `project-soundboard\src-tauri\target\release\project-soundboard.exe` to `VaniBox.exe` alongside `WebView2Loader.dll`.
