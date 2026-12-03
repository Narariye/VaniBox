//! CRUD untuk tabel `sounds` dan relasi many-to-many `board_sounds`.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SoundItem {
    pub id: String,
    pub name: String,
    pub file_path: String,
    pub storage_mode: String,
    pub format: String,
    pub duration_ms: u64,
    pub size_bytes: u64,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub loudness_lufs: Option<f64>,
    pub peak_db: Option<f64>,
    pub gain_offset_db: f64,
    pub volume: f32,
    pub playback_mode: String,
    pub is_favorite: bool,
    pub position: i64,
}

#[derive(Debug, Clone)]
pub struct NewSound {
    pub id: String,
    pub name: String,
    pub file_path: String,
    pub storage_mode: String,
    pub format: String,
    pub duration_ms: u64,
    pub size_bytes: u64,
    pub sample_rate: u32,
    pub channels: u32,
    pub loudness_lufs: f64,
    pub peak_db: f64,
    pub gain_offset_db: f64,
}

fn map_row(r: &rusqlite::Row<'_>, position: i64) -> rusqlite::Result<SoundItem> {
    Ok(SoundItem {
        id: r.get(0)?,
        name: r.get(1)?,
        file_path: r.get(2)?,
        storage_mode: r.get(3)?,
        format: r.get(4)?,
        duration_ms: r.get::<_, i64>(5)? as u64,
        size_bytes: r.get::<_, i64>(6)? as u64,
        sample_rate: r.get::<_, Option<i64>>(7)?.map(|v| v as u32),
        channels: r.get::<_, Option<i64>>(8)?.map(|v| v as u32),
        loudness_lufs: r.get(9)?,
        peak_db: r.get(10)?,
        gain_offset_db: r.get(11)?,
        volume: r.get::<_, f64>(12)? as f32,
        playback_mode: r.get(13)?,
        is_favorite: r.get::<_, i64>(14)? != 0,
        position,
    })
}

/// Masukkan sound baru dan tautkan ke `board_id` dalam satu transaksi.
/// Jika gagal, seluruh perubahan di-rollback otomatis.
pub fn insert_and_link(
    conn: &mut Connection,
    board_id: &str,
    s: &NewSound,
) -> Result<SoundItem, AppError> {
    let name = s.name.trim();
    if name.is_empty() {
        return Err(AppError::Validation("nama sound tidak boleh kosong".into()));
    }

    let tx = conn.transaction()?;
    let board_exists: Option<String> = tx
        .query_row(
            "SELECT id FROM boards WHERE id = ?1",
            params![board_id],
            |r| r.get(0),
        )
        .optional()?;
    if board_exists.is_none() {
        return Err(AppError::NotFound(format!("board {board_id}")));
    }

    tx.execute(
        "INSERT INTO sounds (
            id, name, file_path, storage_mode, format, duration_ms, size_bytes,
            sample_rate, channels, loudness_lufs, peak_db, gain_offset_db
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            s.id,
            name,
            s.file_path,
            s.storage_mode,
            s.format,
            s.duration_ms as i64,
            s.size_bytes as i64,
            s.sample_rate as i64,
            s.channels as i64,
            s.loudness_lufs,
            s.peak_db,
            s.gain_offset_db,
        ],
    )?;

    let position: i64 = tx.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM board_sounds WHERE board_id = ?1",
        params![board_id],
        |r| r.get(0),
    )?;

    tx.execute(
        "INSERT INTO board_sounds (board_id, sound_id, position) VALUES (?1, ?2, ?3)",
        params![board_id, s.id, position],
    )?;

    tx.commit()?;
    get_in_board(conn, board_id, &s.id)
}

pub fn get(conn: &Connection, sound_id: &str) -> Result<SoundItem, AppError> {
    conn.query_row(
        "SELECT id, name, file_path, storage_mode, format, duration_ms, size_bytes,
                sample_rate, channels, loudness_lufs, peak_db, gain_offset_db, volume,
                playback_mode, is_favorite
         FROM sounds WHERE id = ?1",
        params![sound_id],
        |r| map_row(r, 0),
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("sound {sound_id}")))
}

pub fn get_in_board(
    conn: &Connection,
    board_id: &str,
    sound_id: &str,
) -> Result<SoundItem, AppError> {
    conn.query_row(
        "SELECT s.id, s.name, s.file_path, s.storage_mode, s.format, s.duration_ms, s.size_bytes,
                s.sample_rate, s.channels, s.loudness_lufs, s.peak_db, s.gain_offset_db, s.volume,
                s.playback_mode, s.is_favorite, bs.position
         FROM sounds s
         JOIN board_sounds bs ON bs.sound_id = s.id
         WHERE bs.board_id = ?1 AND s.id = ?2",
        params![board_id, sound_id],
        |r| map_row(r, r.get(15)?),
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("sound {sound_id} di board {board_id}")))
}

pub fn list_for_board(
    conn: &Connection,
    board_id: &str,
    search: Option<&str>,
) -> Result<Vec<SoundItem>, AppError> {
    let query_pat = search
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| format!("%{}%", q.to_lowercase()));

    let mut out = Vec::new();
    if let Some(pat) = query_pat {
        let mut stmt = conn.prepare(
            "SELECT s.id, s.name, s.file_path, s.storage_mode, s.format, s.duration_ms, s.size_bytes,
                    s.sample_rate, s.channels, s.loudness_lufs, s.peak_db, s.gain_offset_db, s.volume,
                    s.playback_mode, s.is_favorite, bs.position
             FROM sounds s
             JOIN board_sounds bs ON bs.sound_id = s.id
             WHERE bs.board_id = ?1 AND lower(s.name) LIKE ?2
             ORDER BY bs.position, s.created_at",
        )?;
        let rows = stmt.query_map(params![board_id, pat], |r| map_row(r, r.get(15)?))?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT s.id, s.name, s.file_path, s.storage_mode, s.format, s.duration_ms, s.size_bytes,
                    s.sample_rate, s.channels, s.loudness_lufs, s.peak_db, s.gain_offset_db, s.volume,
                    s.playback_mode, s.is_favorite, bs.position
             FROM sounds s
             JOIN board_sounds bs ON bs.sound_id = s.id
             WHERE bs.board_id = ?1
             ORDER BY bs.position, s.created_at",
        )?;
        let rows = stmt.query_map(params![board_id], |r| map_row(r, r.get(15)?))?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

/// Global library search lintas semua board + filter favorit.
pub fn list_library(
    conn: &Connection,
    search: Option<&str>,
    favorites_only: bool,
) -> Result<Vec<SoundItem>, AppError> {
    let pat = search
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| format!("%{}%", q.to_lowercase()))
        .unwrap_or_else(|| "%".to_string());
    let fav_clause = if favorites_only {
        "AND is_favorite = 1"
    } else {
        ""
    };
    let sql = format!(
        "SELECT id, name, file_path, storage_mode, format, duration_ms, size_bytes,
                sample_rate, channels, loudness_lufs, peak_db, gain_offset_db, volume,
                playback_mode, is_favorite
         FROM sounds
         WHERE lower(name) LIKE ?1 {fav_clause}
         ORDER BY is_favorite DESC, name ASC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![pat], |r| map_row(r, 0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn set_favorite(conn: &Connection, sound_id: &str, is_favorite: bool) -> Result<(), AppError> {
    let changed = conn.execute(
        "UPDATE sounds SET is_favorite = ?1, updated_at = datetime('now') WHERE id = ?2",
        params![if is_favorite { 1 } else { 0 }, sound_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound(format!("sound {sound_id}")));
    }
    Ok(())
}

pub fn link_to_board(conn: &Connection, board_id: &str, sound_id: &str) -> Result<(), AppError> {
    let pos: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM board_sounds WHERE board_id = ?1",
        params![board_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO board_sounds (board_id, sound_id, position) VALUES (?1, ?2, ?3)",
        params![board_id, sound_id, pos],
    )?;
    Ok(())
}

pub fn set_volume(conn: &Connection, sound_id: &str, volume: f32) -> Result<(), AppError> {
    if !volume.is_finite() || !(0.0..=2.0).contains(&volume) {
        return Err(AppError::Validation(
            "volume harus berada di rentang 0.0..=2.0".into(),
        ));
    }
    let changed = conn.execute(
        "UPDATE sounds SET volume = ?1, updated_at = datetime('now') WHERE id = ?2",
        params![volume as f64, sound_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound(format!("sound {sound_id}")));
    }
    Ok(())
}

pub fn rename(conn: &Connection, sound_id: &str, name: &str) -> Result<(), AppError> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(AppError::Validation("nama sound tidak boleh kosong".into()));
    }
    let changed = conn.execute(
        "UPDATE sounds SET name = ?1, updated_at = datetime('now') WHERE id = ?2",
        params![clean, sound_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound(format!("sound {sound_id}")));
    }
    Ok(())
}

pub fn remove_from_board(
    conn: &Connection,
    board_id: &str,
    sound_id: &str,
) -> Result<(), AppError> {
    let changed = conn.execute(
        "DELETE FROM board_sounds WHERE board_id = ?1 AND sound_id = ?2",
        params![board_id, sound_id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound(format!(
            "sound {sound_id} di board {board_id}"
        )));
    }
    Ok(())
}

pub const QUICK_DECK_SIZE: usize = 10;
const QUICK_DECK_SETTING_KEY: &str = "quick_deck_slots";

fn normalize_quick_deck(slots: &[Option<String>]) -> Vec<Option<String>> {
    let mut normalized: Vec<Option<String>> = slots
        .iter()
        .take(QUICK_DECK_SIZE)
        .map(|s| {
            s.as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(ToString::to_string)
        })
        .collect();
    while normalized.len() < QUICK_DECK_SIZE {
        normalized.push(None);
    }
    normalized
}

pub fn get_quick_deck(conn: &Connection) -> Result<Vec<Option<String>>, AppError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![QUICK_DECK_SETTING_KEY],
            |r| r.get(0),
        )
        .optional()?;
    let parsed: Vec<Option<String>> = raw
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    let mut normalized = normalize_quick_deck(&parsed);
    for slot in &mut normalized {
        if let Some(id) = slot.as_ref() {
            let exists: Option<String> = conn
                .query_row("SELECT id FROM sounds WHERE id = ?1", params![id], |r| r.get(0))
                .optional()?;
            if exists.is_none() {
                *slot = None;
            }
        }
    }
    Ok(normalized)
}

pub fn set_quick_deck(
    conn: &Connection,
    slots: &[Option<String>],
) -> Result<Vec<Option<String>>, AppError> {
    let normalized = normalize_quick_deck(slots);
    let json = serde_json::to_string(&normalized)
        .map_err(|e| AppError::Internal(format!("gagal serialisasi quick deck: {e}")))?;
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![QUICK_DECK_SETTING_KEY, json],
    )?;
    Ok(normalized)
}

pub fn reorder_in_board(
    conn: &mut Connection,
    board_id: &str,
    sound_ids: &[String],
) -> Result<(), AppError> {
    let tx = conn.transaction()?;
    for (idx, sid) in sound_ids.iter().enumerate() {
        tx.execute(
            "UPDATE board_sounds SET position = ?1 WHERE board_id = ?2 AND sound_id = ?3",
            params![idx as i64, board_id, sid],
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{boards, db};

    fn sample_sound(id: &str, name: &str) -> NewSound {
        NewSound {
            id: id.into(),
            name: name.into(),
            file_path: format!("imported/{id}.wav"),
            storage_mode: "copied".into(),
            format: "wav".into(),
            duration_ms: 1500,
            size_bytes: 128_000,
            sample_rate: 48_000,
            channels: 2,
            loudness_lufs: -16.0,
            peak_db: -1.5,
            gain_offset_db: 2.0,
        }
    }

    #[test]
    fn insert_search_volume_and_reorder() {
        let mut conn = db::open_in_memory();
        let b = boards::create(&conn, "Main").unwrap();

        let s1 = insert_and_link(&mut conn, &b.id, &sample_sound("s1", "Airhorn")).unwrap();
        let s2 = insert_and_link(&mut conn, &b.id, &sample_sound("s2", "Applause")).unwrap();
        assert_eq!(s1.position, 0);
        assert_eq!(s2.position, 1);

        let all = list_for_board(&conn, &b.id, None).unwrap();
        assert_eq!(all.len(), 2);

        let filtered = list_for_board(&conn, &b.id, Some("horn")).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "s1");

        set_volume(&conn, "s1", 0.75).unwrap();
        assert!((get(&conn, "s1").unwrap().volume - 0.75).abs() < 1e-6);
        assert!(set_volume(&conn, "s1", 3.5).is_err());

        reorder_in_board(&mut conn, &b.id, &["s2".into(), "s1".into()]).unwrap();
        let reordered = list_for_board(&conn, &b.id, None).unwrap();
        assert_eq!(reordered[0].id, "s2");
        assert_eq!(reordered[1].id, "s1");
    }

    #[test]
    fn quick_deck_defaults_and_roundtrip() {
        let mut conn = db::open_in_memory();
        let initial = get_quick_deck(&conn).unwrap();
        assert_eq!(initial.len(), QUICK_DECK_SIZE);
        assert!(initial.iter().all(|s| s.is_none()));

        let b = boards::create(&conn, "Main").unwrap();
        insert_and_link(&mut conn, &b.id, &sample_sound("s1", "Bruh")).unwrap();

        let saved = set_quick_deck(&conn, &[Some("s1".into()), None, Some("missing".into())]).unwrap();
        assert_eq!(saved.len(), QUICK_DECK_SIZE);
        assert_eq!(saved[0].as_deref(), Some("s1"));

        let loaded = get_quick_deck(&conn).unwrap();
        assert_eq!(loaded.len(), QUICK_DECK_SIZE);
        assert_eq!(loaded[0].as_deref(), Some("s1"));
        assert!(loaded[2].is_none());
    }
}
