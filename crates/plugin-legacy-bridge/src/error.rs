//! Crate genelinde ortak hata tipi.

use std::path::PathBuf;

use crate::arch::{PeArch, PeError};
use crate::ipc::ErrorCode;
use crate::script::ScriptKind;

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("I/O hatası: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON hatası: {0}")]
    Json(#[from] serde_json::Error),

    #[error("PE başlığı okunamadı: {0}")]
    Pe(#[from] PeError),

    #[error("DLL bulunamadı: {0}")]
    DllNotFound(PathBuf),

    #[error("bit yüksekliği uyumsuz: modül {module:?}, host {host:?}")]
    ArchMismatch { module: PeArch, host: PeArch },

    #[error("{0:?} mimarisi için bridge-host bulunamadı")]
    HostMissing(PeArch),

    #[error("DLL yüklenemedi: {0}")]
    LoadFailed(String),

    #[error("bilinmeyen modül kimliği: {0}")]
    UnknownModule(u32),

    #[error("IPC protokol hatası: {0}")]
    Protocol(String),

    #[error("bridge-host hatası ({code:?}): {message}")]
    Remote { code: ErrorCode, message: String },

    #[error("desteklenmiyor: {0}")]
    Unsupported(String),

    #[error("geçersiz profil: {0}")]
    InvalidProfile(String),

    #[error("{0:?} betik motoru bulunamadı")]
    EngineNotFound(ScriptKind),
}

pub type Result<T> = std::result::Result<T, BridgeError>;
