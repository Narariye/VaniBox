//! CRUD board — satu-satunya modul yang sudah berisi logika nyata di scaffold
//! ini; dijadikan pola untuk repository lain (sounds, hotkeys, presets).

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Board {
    pub id: String,
    pub name: String,
    pub position: i64,
    pub created_at: String,
}

fn clean_name(name: &str) -> Result<&str, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::Validation("nama board tidak boleh kosong".into()));
    }
    Ok(name)
}

fn map_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Board> {
    Ok(Board {
        id: r.get(0)?,
        name: r.get(1)?,
        position: r.get(2)?,
        created_at: r.get(3)?,
    })
}

pub fn get(conn: &Connection, id: &str) -> Result<Board, AppError> {
    conn.query_row(
        "SELECT id, name, position, created_at FROM boards WHERE id = ?1",
        params![id],
        map_row,
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("board {id}")))
}

pub fn list(conn: &Connection) -> Result<Vec<Board>, AppError> {
    let mut stmt = conn
        .prepare("SELECT id, name, position, created_at FROM boards ORDER BY position, created_at")?;
    let rows = stmt.query_map([], map_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn create(conn: &Connection, name: &str) -> Result<Board, AppError> {
    let name = clean_name(name)?;
    let id = uuid::Uuid::new_v4().to_string();
    let position: i64 =
        conn.query_row("SELECT COALESCE(MAX(position) + 1, 0) FROM boards", [], |r| r.get(0))?;
    conn.execute(
        "INSERT INTO boards (id, name, position) VALUES (?1, ?2, ?3)",
        params![id, name, position],
    )?;
    get(conn, &id)
}

pub fn rename(conn: &Connection, id: &str, name: &str) -> Result<Board, AppError> {
    let name = clean_name(name)?;
    let changed = conn.execute(
        "UPDATE boards SET name = ?1, updated_at = datetime('now') WHERE id = ?2",
        params![name, id],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound(format!("board {id}")));
    }
    get(conn, id)
}

/// Menghapus board TIDAK menghapus sound/file: baris `board_sounds` ikut
/// terhapus (ON DELETE CASCADE), sound tetap ada di library.
pub fn delete(conn: &Connection, id: &str) -> Result<(), AppError> {
    let changed = conn.execute("DELETE FROM boards WHERE id = ?1", params![id])?;
    if changed == 0 {
        return Err(AppError::NotFound(format!("board {id}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::db::open_in_memory;

    #[test]
    fn create_list_rename_delete() {
        let conn = open_in_memory();
        let a = create(&conn, "  Meme  ").unwrap();
        let b = create(&conn, "Game").unwrap();
        assert_eq!(a.name, "Meme");
        assert_eq!((a.position, b.position), (0, 1));
        assert_eq!(list(&conn).unwrap().len(), 2);

        let renamed = rename(&conn, &a.id, "Memes").unwrap();
        assert_eq!(renamed.name, "Memes");

        delete(&conn, &a.id).unwrap();
        assert_eq!(list(&conn).unwrap().len(), 1);
        assert!(matches!(delete(&conn, &a.id), Err(AppError::NotFound(_))));
    }

    #[test]
    fn empty_name_rejected() {
        let conn = open_in_memory();
        assert!(matches!(create(&conn, "   "), Err(AppError::Validation(_))));
    }

    #[test]
    fn deleting_board_keeps_sound_in_library() {
        let conn = open_in_memory();
        let board = create(&conn, "B").unwrap();
        conn.execute(
            "INSERT INTO sounds (id, name, file_path, format, duration_ms, size_bytes)
             VALUES ('s1', 'Boom', 'a.wav', 'wav', 1000, 10)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO board_sounds (board_id, sound_id) VALUES (?1, 's1')",
            params![board.id],
        )
        .unwrap();
        delete(&conn, &board.id).unwrap();
        let sounds: i64 = conn.query_row("SELECT COUNT(*) FROM sounds", [], |r| r.get(0)).unwrap();
        let links: i64 = conn.query_row("SELECT COUNT(*) FROM board_sounds", [], |r| r.get(0)).unwrap();
        assert_eq!((sounds, links), (1, 0));
    }
}
