-- Project Soundboard — schema v1 (blueprint §8)
-- Versi skema disimpan di PRAGMA user_version oleh migration runner
-- (src-tauri/src/storage/db.rs). Jangan taruh PRAGMA foreign_keys di sini:
-- PRAGMA itu no-op di dalam transaksi; diatur saat koneksi dibuka.

CREATE TABLE categories (
  id   TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE
);

CREATE TABLE tags (
  id   TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE
);

CREATE TABLE boards (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL CHECK (length(trim(name)) > 0),
  position   INTEGER NOT NULL DEFAULT 0,
  color      TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Satu baris = satu file audio di library (bukan per board).
CREATE TABLE sounds (
  id                     TEXT PRIMARY KEY,
  name                   TEXT NOT NULL CHECK (length(trim(name)) > 0),
  file_path              TEXT NOT NULL,            -- relatif ke audio/ bila 'copied'
  storage_mode           TEXT NOT NULL DEFAULT 'copied'
                         CHECK (storage_mode IN ('copied', 'linked')),
  format                 TEXT NOT NULL,            -- wav | mp3 | ogg | flac
  duration_ms            INTEGER NOT NULL CHECK (duration_ms >= 0),
  size_bytes             INTEGER NOT NULL CHECK (size_bytes >= 0),
  sample_rate            INTEGER,
  channels               INTEGER,
  loudness_lufs          REAL,                     -- Integrated Loudness saat import
  peak_db                REAL,
  gain_offset_db         REAL NOT NULL DEFAULT 0,  -- otomatis dari LUFS, bisa di-override
  gain_offset_overridden INTEGER NOT NULL DEFAULT 0 CHECK (gain_offset_overridden IN (0, 1)),
  volume                 REAL NOT NULL DEFAULT 1.0 CHECK (volume >= 0 AND volume <= 2),
  playback_mode          TEXT NOT NULL DEFAULT 'one_shot'
                         CHECK (playback_mode IN ('one_shot', 'loop', 'toggle', 'hold')),
  send_to_virtual_mic    INTEGER CHECK (send_to_virtual_mic IN (0, 1)),  -- NULL = ikut toggle global
  is_favorite            INTEGER NOT NULL DEFAULT 0 CHECK (is_favorite IN (0, 1)),
  color                  TEXT,
  thumbnail_path         TEXT,
  category_id            TEXT REFERENCES categories(id) ON DELETE SET NULL,
  created_at             TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at             TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_sounds_name     ON sounds(name);
CREATE INDEX idx_sounds_category ON sounds(category_id);

-- Many-to-many: satu sound bisa ada di banyak board tanpa duplikasi file.
CREATE TABLE board_sounds (
  board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
  sound_id TEXT NOT NULL REFERENCES sounds(id) ON DELETE CASCADE,
  position INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (board_id, sound_id)
);
CREATE INDEX idx_board_sounds_sound ON board_sounds(sound_id);
CREATE INDEX idx_board_sounds_order ON board_sounds(board_id, position);

CREATE TABLE sound_tags (
  sound_id TEXT NOT NULL REFERENCES sounds(id) ON DELETE CASCADE,
  tag_id   TEXT NOT NULL REFERENCES tags(id)   ON DELETE CASCADE,
  PRIMARY KEY (sound_id, tag_id)
);

CREATE TABLE hotkeys (
  id            TEXT PRIMARY KEY,
  action_id     TEXT NOT NULL UNIQUE,   -- mis. 'sound:<id>', 'stop_all', 'voice_mute'
  shortcut      TEXT NOT NULL UNIQUE,   -- UNIQUE = deteksi konflik tingkat DB
  trigger_mode  TEXT NOT NULL DEFAULT 'press'
                CHECK (trigger_mode IN ('press', 'hold', 'toggle')),
  enabled       INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  created_at    TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE voice_presets (
  id             TEXT PRIMARY KEY,
  name           TEXT NOT NULL CHECK (length(trim(name)) > 0),
  is_builtin     INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),
  is_favorite    INTEGER NOT NULL DEFAULT 0 CHECK (is_favorite IN (0, 1)),
  input_gain_db  REAL NOT NULL DEFAULT 0,
  output_gain_db REAL NOT NULL DEFAULT 0,
  wet_mix        REAL NOT NULL DEFAULT 1.0 CHECK (wet_mix >= 0 AND wet_mix <= 1),
  schema_version INTEGER NOT NULL DEFAULT 1,
  created_at     TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at     TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Urutan baris = urutan effect chain. Parameter divalidasi di Rust
-- (voice_changer/effects.rs) sebelum disimpan.
CREATE TABLE voice_effects (
  id          TEXT PRIMARY KEY,
  preset_id   TEXT NOT NULL REFERENCES voice_presets(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL,
  type        TEXT NOT NULL,
  enabled     INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  params_json TEXT NOT NULL DEFAULT '{}',
  UNIQUE (preset_id, position)
);

-- Tabel singleton (id selalu 1).
CREATE TABLE audio_preferences (
  id                INTEGER PRIMARY KEY CHECK (id = 1),
  input_device_id   TEXT,
  monitor_device_id TEXT,
  virtual_output_id TEXT,
  sample_rate       INTEGER NOT NULL DEFAULT 48000,
  buffer_frames     INTEGER NOT NULL DEFAULT 256,
  monitor_enabled   INTEGER NOT NULL DEFAULT 0 CHECK (monitor_enabled IN (0, 1))
);
INSERT INTO audio_preferences (id) VALUES (1);

CREATE TABLE routing_preferences (
  id                        INTEGER PRIMARY KEY CHECK (id = 1),
  voice_to_virtual_mic      INTEGER NOT NULL DEFAULT 1 CHECK (voice_to_virtual_mic IN (0, 1)),
  monitor_voice             INTEGER NOT NULL DEFAULT 0 CHECK (monitor_voice IN (0, 1)),
  soundboard_to_virtual_mic INTEGER NOT NULL DEFAULT 0 CHECK (soundboard_to_virtual_mic IN (0, 1)),
  monitor_soundboard        INTEGER NOT NULL DEFAULT 1 CHECK (monitor_soundboard IN (0, 1))
);
INSERT INTO routing_preferences (id) VALUES (1);

CREATE TABLE profiles (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  data_json  TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Simpan hash token, bukan token mentah.
CREATE TABLE remote_devices (
  id           TEXT PRIMARY KEY,
  name         TEXT NOT NULL,
  token_hash   TEXT NOT NULL UNIQUE,
  paired_at    TEXT NOT NULL DEFAULT (datetime('now')),
  last_seen_at TEXT,
  revoked_at   TEXT
);

CREATE TABLE app_settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE backup_history (
  id         TEXT PRIMARY KEY,
  kind       TEXT NOT NULL CHECK (kind IN ('backup', 'restore')),
  path       TEXT NOT NULL,
  status     TEXT NOT NULL CHECK (status IN ('ok', 'failed')),
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
