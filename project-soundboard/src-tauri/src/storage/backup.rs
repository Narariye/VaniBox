//! Backup & Restore Phase 4 (blueprint §3.1, §8, §13):
//! Mengemas snapshot SQLite (`VACUUM INTO`) dan folder `audio/` ke arsip `.zip`,
//! serta memulihkannya secara aman (validasi path traversal).

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

use rusqlite::{params, Connection};
use serde::Serialize;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

use crate::{
    error::AppError,
    storage::{self, AppPaths},
};

#[derive(Debug, Clone, Serialize)]
pub struct BackupEntry {
    pub id: String,
    pub archive_path: String,
    pub size_bytes: u64,
    pub created_at: String,
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn is_safe_rel_path(rel: &Path) -> bool {
    !rel.is_absolute()
        && rel
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

pub fn create_backup(
    conn: &Connection,
    paths: &AppPaths,
    destination: Option<&str>,
) -> Result<BackupEntry, AppError> {
    paths.ensure_dirs()?;
    let id = uuid::Uuid::new_v4().to_string();
    let dest_path = match destination.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let p = PathBuf::from(raw);
            if p.is_dir() {
                p.join(format!("soundboard-backup-{}.zip", &id[..8]))
            } else {
                p
            }
        }
        None => paths
            .backups_dir()
            .join(format!("soundboard-backup-{}.zip", &id[..8])),
    };

    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
    }

    // Snapshot konsisten memakai VACUUM INTO ke file sementara.
    let tmp_db = paths.cache_dir().join(format!("backup-tmp-{id}.sqlite"));
    let _ = fs::remove_file(&tmp_db);
    let tmp_db_str = tmp_db.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!("VACUUM INTO '{tmp_db_str}';"))?;

    let file = File::create(&dest_path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    // 1. Database snapshot
    zip.start_file("database/soundboard.sqlite", opts)
        .map_err(|e| AppError::Internal(format!("zip db error: {e}")))?;
    let db_bytes = fs::read(&tmp_db)?;
    zip.write_all(&db_bytes)?;
    let _ = fs::remove_file(&tmp_db);

    // 2. Folder audio/
    let audio_root = paths.root.join("audio");
    if audio_root.exists() {
        let mut files = Vec::new();
        collect_files(&audio_root, &mut files)?;
        let mut buf = Vec::new();
        for file_path in files {
            let Ok(rel) = file_path.strip_prefix(&paths.root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            zip.start_file(&rel_str, opts)
                .map_err(|e| AppError::Internal(format!("zip audio error: {e}")))?;
            buf.clear();
            File::open(&file_path)?.read_to_end(&mut buf)?;
            zip.write_all(&buf)?;
        }
    }

    zip.finish()
        .map_err(|e| AppError::Internal(format!("zip finish error: {e}")))?;

    let size_bytes = fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
    let dest_str = dest_path.to_string_lossy().to_string();
    conn.execute(
        "INSERT INTO backup_history (id, kind, path, status) VALUES (?1, 'backup', ?2, 'ok')",
        params![id, dest_str],
    )?;

    let created_at: String = conn.query_row(
        "SELECT created_at FROM backup_history WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?;

    Ok(BackupEntry {
        id,
        archive_path: dest_str,
        size_bytes,
        created_at,
    })
}

pub fn restore_backup(paths: &AppPaths, archive_path: &str) -> Result<Connection, AppError> {
    let src = Path::new(archive_path.trim());
    if !src.exists() {
        return Err(AppError::NotFound(format!("arsip backup: {archive_path}")));
    }
    paths.ensure_dirs()?;

    let file = File::open(src)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| AppError::Validation(format!("arsip zip tidak valid: {e}")))?;

    let tmp_db = paths
        .cache_dir()
        .join(format!("restore-tmp-{}.sqlite", uuid::Uuid::new_v4()));
    let mut has_db = false;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| AppError::Validation(format!("gagal baca entry zip: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err(AppError::Validation("path tidak aman di dalam zip".into()));
        };
        if !is_safe_rel_path(&rel) {
            return Err(AppError::Validation("path tidak aman di dalam zip".into()));
        }

        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str == "database/soundboard.sqlite" {
            let mut out = File::create(&tmp_db)?;
            std::io::copy(&mut entry, &mut out)?;
            has_db = true;
        } else if rel_str.starts_with("audio/") {
            let target = paths.root.join(&rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            std::io::copy(&mut entry, &mut out)?;
        }
    }

    if !has_db {
        let _ = fs::remove_file(&tmp_db);
        return Err(AppError::Validation(
            "arsip backup tidak berisi database/soundboard.sqlite".into(),
        ));
    }

    // Validasi bahwa file database benar-benar valid sebelum menimpa DB utama.
    let test_conn = storage::db::open(&tmp_db)?;
    drop(test_conn);

    let main_db = paths.database_file();
    fs::copy(&tmp_db, &main_db)?;
    let _ = fs::remove_file(&tmp_db);

    storage::db::open(&main_db)
}

pub fn list_history(conn: &Connection) -> Result<Vec<BackupEntry>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, path, created_at FROM backup_history ORDER BY created_at DESC LIMIT 20",
    )?;
    let rows = stmt.query_map([], |r| {
        let path: String = r.get(1)?;
        let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Ok(BackupEntry {
            id: r.get(0)?,
            archive_path: path,
            size_bytes,
            created_at: r.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::boards;

    #[test]
    fn backup_and_restore_preserves_boards_and_audio() {
        let tmp = std::env::temp_dir().join(format!("ps_bak_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::new(tmp.clone());
        paths.ensure_dirs().unwrap();

        let conn = storage::db::open(&paths.database_file()).unwrap();
        boards::create(&conn, "Board Backup").unwrap();
        let audio_file = paths.audio_imported_dir().join("sample.wav");
        fs::write(&audio_file, b"RIFFdemo").unwrap();

        let entry = create_backup(&conn, &paths, None).unwrap();
        assert!(Path::new(&entry.archive_path).exists());
        drop(conn);

        // Hapus DB & audio lalu pulihkan.
        fs::remove_file(paths.database_file()).unwrap();
        fs::remove_file(&audio_file).unwrap();

        let restored = restore_backup(&paths, &entry.archive_path).unwrap();
        let list = boards::list(&restored).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Board Backup");
        assert_eq!(fs::read(&audio_file).unwrap(), b"RIFFdemo");

        let _ = fs::remove_dir_all(tmp);
    }
}
