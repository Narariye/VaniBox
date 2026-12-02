use std::path::PathBuf;

/// Layout folder data aplikasi (blueprint §8). `root` seharusnya direktori
/// AppData milik Windows, bukan folder instalasi.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root: PathBuf,
}

#[allow(dead_code)] // sebagian besar dipakai modul import/backup nanti
impl AppPaths {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn database_dir(&self) -> PathBuf { self.root.join("database") }
    pub fn database_file(&self) -> PathBuf { self.database_dir().join("soundboard.sqlite") }
    pub fn audio_library_dir(&self) -> PathBuf { self.root.join("audio").join("library") }
    pub fn audio_imported_dir(&self) -> PathBuf { self.root.join("audio").join("imported") }
    pub fn voice_presets_dir(&self) -> PathBuf { self.root.join("presets").join("voice") }
    pub fn thumbnails_dir(&self) -> PathBuf { self.root.join("thumbnails") }
    pub fn backups_dir(&self) -> PathBuf { self.root.join("backups") }
    pub fn exports_dir(&self) -> PathBuf { self.root.join("exports") }
    pub fn logs_dir(&self) -> PathBuf { self.root.join("logs") }
    pub fn cache_dir(&self) -> PathBuf { self.root.join("cache") }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            self.database_dir(),
            self.audio_library_dir(),
            self.audio_imported_dir(),
            self.voice_presets_dir(),
            self.thumbnails_dir(),
            self.backups_dir(),
            self.exports_dir(),
            self.logs_dir(),
            self.cache_dir(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}
