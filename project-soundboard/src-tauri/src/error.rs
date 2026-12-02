use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("belum diimplementasikan: {0}")]
    NotImplemented(&'static str),
    #[error("data tidak valid: {0}")]
    Validation(String),
    #[error("tidak ditemukan: {0}")]
    NotFound(String),
    #[error("database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("internal: {0}")]
    Internal(String),
}

// Tauri mewajibkan tipe error command bisa di-serialize ke frontend.
impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
