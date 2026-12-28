//! Crate genelinde kullanılan hata tipi.

use std::path::PathBuf;

/// codec-manager hataları. Mesajlar kullanıcıya gösterilebilecek Türkçe metinlerdir.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    /// Bu platformda (Windows dışı) kayıt defteri/codec taraması yapılamaz.
    #[error("codec taraması bu platformda desteklenmiyor")]
    Unsupported,

    /// Manifest dosyası okunamadı.
    #[error("manifest okunamadı ({path}): {source}")]
    ManifestIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Manifest geçerli JSON değil.
    #[error("manifest geçerli bir JSON değil: {0}")]
    ManifestJson(#[source] serde_json::Error),

    /// Manifest JSON'u var ama beklenen yapıda değil (ör. `codecs` dizisi yok).
    #[error("manifest yapısı geçersiz: {0}")]
    ManifestShape(String),

    /// İstenen codec kimliği manifestte yok.
    #[error("'{0}' kimliğine sahip codec manifestte bulunamadı")]
    UnknownCodec(String),

    /// Manifest girdisinde SHA-256 boş; doğrulamasız indirme reddedilir.
    #[error("'{id}' için SHA-256 tanımlı değil; doğrulanamayan indirme reddedildi")]
    MissingChecksum { id: String },

    /// İndirme adresi geçersiz veya https değil.
    #[error("indirme adresi reddedildi: {0}")]
    InvalidUrl(String),

    /// HTTP indirme hatası.
    #[error("indirme başarısız: {0}")]
    Http(#[from] reqwest::Error),

    /// Dosya sistemi hatası.
    #[error("dosya işlemi başarısız: {0}")]
    Io(#[from] std::io::Error),

    /// İndirilen içeriğin özeti beklenenle eşleşmedi; dosya silindi.
    #[error("SHA-256 doğrulaması başarısız (beklenen {expected}, hesaplanan {actual}); dosya silindi")]
    ChecksumMismatch { expected: String, actual: String },

    /// Kullanıcı tarafından iptal edildi.
    #[error("işlem iptal edildi")]
    Cancelled,

    /// Kurulum sürecinin başlatılamadı.
    #[error("kurulum başlatılamadı: {0}")]
    Spawn(String),

    /// Arka plan görevi (spawn_blocking) beklenmedik şekilde sonlandı.
    #[error("arka plan görevi çöktü: {0}")]
    TaskJoin(String),
}

/// Crate genelinde kısaltma.
pub type Result<T> = std::result::Result<T, CodecError>;
