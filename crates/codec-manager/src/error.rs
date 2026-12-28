//! Crate genelinde kullanılan hata tipi.

use i18n::{tr, trf};
use std::path::PathBuf;

/// codec-manager hataları. Mesajlar kullanıcıya gösterilebilecek Türkçe metinlerdir.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    /// Bu platformda (Windows dışı) kayıt defteri/codec taraması yapılamaz.
    #[error("{}", tr("codec taraması bu platformda desteklenmiyor", "codec scanning is not supported on this platform"))]
    Unsupported,

    /// Manifest dosyası okunamadı.
    #[error("{}", trf!("manifest okunamadı ({}): {}", "could not read the manifest ({}): {}", .path.display(), .source))]
    ManifestIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Manifest geçerli JSON değil.
    #[error("{}", trf!("manifest geçerli bir JSON değil: {}", "the manifest is not valid JSON: {}", .0))]
    ManifestJson(#[source] serde_json::Error),

    /// Manifest JSON'u var ama beklenen yapıda değil (ör. `codecs` dizisi yok).
    #[error("{}", trf!("manifest yapısı geçersiz: {}", "invalid manifest structure: {}", .0))]
    ManifestShape(String),

    /// İstenen codec kimliği manifestte yok.
    #[error("{}", trf!("'{}' kimliğine sahip codec manifestte bulunamadı", "no codec with id '{}' in the manifest", .0))]
    UnknownCodec(String),

    /// Manifest girdisinde SHA-256 boş; doğrulamasız indirme reddedilir.
    #[error("{}", trf!("'{}' için SHA-256 tanımlı değil; doğrulanamayan indirme reddedildi", "no SHA-256 defined for '{}'; unverifiable download rejected", .id))]
    MissingChecksum { id: String },

    /// İndirme adresi geçersiz veya https değil.
    #[error("{}", trf!("indirme adresi reddedildi: {}", "download address rejected: {}", .0))]
    InvalidUrl(String),

    /// HTTP indirme hatası.
    #[error("{}", trf!("indirme başarısız: {}", "download failed: {}", .0))]
    Http(#[from] reqwest::Error),

    /// Dosya sistemi hatası.
    #[error("{}", trf!("dosya işlemi başarısız: {}", "file operation failed: {}", .0))]
    Io(#[from] std::io::Error),

    /// İndirilen içeriğin özeti beklenenle eşleşmedi; dosya silindi.
    #[error("{}", trf!("SHA-256 doğrulaması başarısız (beklenen {}, hesaplanan {}); dosya silindi", "SHA-256 check failed (expected {}, got {}); the file was deleted", .expected, .actual))]
    ChecksumMismatch { expected: String, actual: String },

    /// Kullanıcı tarafından iptal edildi.
    #[error("{}", tr("işlem iptal edildi", "operation cancelled"))]
    Cancelled,

    /// Kurulum sürecinin başlatılamadı.
    #[error("{}", trf!("kurulum başlatılamadı: {}", "could not start the installation: {}", .0))]
    Spawn(String),

    /// Arka plan görevi (spawn_blocking) beklenmedik şekilde sonlandı.
    #[error("{}", trf!("arka plan görevi çöktü: {}", "background task crashed: {}", .0))]
    TaskJoin(String),
}

/// Crate genelinde kısaltma.
pub type Result<T> = std::result::Result<T, CodecError>;
