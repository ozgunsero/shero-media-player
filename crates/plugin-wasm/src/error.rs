//! Eklenti motorunun ortak hata tipi.

use std::path::PathBuf;

use crate::manifest::ManifestError;

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("manifest hatası: {0}")]
    Manifest(#[from] ManifestError),

    #[error("dosya işlemi başarısız ({path}): {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("eklenti durum dosyası geçersiz: {0}")]
    State(String),

    #[error("wasm derleme/başlatma hatası: {0}")]
    Wasm(String),

    #[error("eklenti bulunamadı: {0}")]
    NotFound(String),

    #[error("eklenti zaten kurulu: {0}")]
    AlreadyInstalled(String),

    #[error("eklenti init fonksiyonu {0} kodu döndürdü")]
    InitFailed(i32),

    #[error("eklenti çalışma zamanı hatası: {0}")]
    Runtime(String),

    #[error("eklenti yakıt (fuel) limitini aştı; sonsuz döngü şüphesi, çağrı sonlandırıldı")]
    OutOfFuel,
}

impl PluginError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
