//! Eklenti motorunun ortak hata tipi.

use i18n::{tr, trf};
use std::path::PathBuf;

use crate::manifest::ManifestError;

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("{}", trf!("manifest hatası: {}", "manifest error: {}", .0))]
    Manifest(#[from] ManifestError),

    #[error("{}", trf!("dosya işlemi başarısız ({}): {}", "file operation failed ({}): {}", .path.display(), .source))]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{}", trf!("eklenti durum dosyası geçersiz: {}", "invalid plugin state file: {}", .0))]
    State(String),

    #[error("{}", trf!("wasm derleme/başlatma hatası: {}", "wasm compile or start error: {}", .0))]
    Wasm(String),

    #[error("{}", trf!("eklenti bulunamadı: {}", "plugin not found: {}", .0))]
    NotFound(String),

    #[error("{}", trf!("eklenti zaten kurulu: {}", "plugin already installed: {}", .0))]
    AlreadyInstalled(String),

    #[error("{}", trf!("eklenti init fonksiyonu {} kodu döndürdü", "the plugin init function returned code {}", .0))]
    InitFailed(i32),

    #[error("{}", trf!("eklenti çalışma zamanı hatası: {}", "plugin runtime error: {}", .0))]
    Runtime(String),

    #[error("{}", tr("eklenti yakıt (fuel) limitini aştı; sonsuz döngü şüphesi, çağrı sonlandırıldı", "the plugin exceeded its fuel limit; possible infinite loop, call stopped"))]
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
