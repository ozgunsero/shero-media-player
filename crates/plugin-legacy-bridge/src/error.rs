//! Crate genelinde ortak hata tipi.

use i18n::trf;
use std::path::PathBuf;

use crate::arch::{PeArch, PeError};
use crate::ipc::ErrorCode;
use crate::script::ScriptKind;

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("{}", trf!("I/O hatası: {}", "I/O error: {}", .0))]
    Io(#[from] std::io::Error),

    #[error("{}", trf!("JSON hatası: {}", "JSON error: {}", .0))]
    Json(#[from] serde_json::Error),

    #[error("{}", trf!("PE başlığı okunamadı: {}", "could not read the PE header: {}", .0))]
    Pe(#[from] PeError),

    #[error("{}", trf!("DLL bulunamadı: {}", "DLL not found: {}", .0.display()))]
    DllNotFound(PathBuf),

    #[error("{}", trf!("bit yüksekliği uyumsuz: modül {:?}, host {:?}", "bitness mismatch: module {:?}, host {:?}", .module, .host))]
    ArchMismatch { module: PeArch, host: PeArch },

    #[error("{}", trf!("{:?} mimarisi için bridge-host bulunamadı", "no bridge-host found for the {:?} architecture", .0))]
    HostMissing(PeArch),

    #[error("{}", trf!("DLL yüklenemedi: {}", "could not load the DLL: {}", .0))]
    LoadFailed(String),

    #[error("{}", trf!("bilinmeyen modül kimliği: {}", "unknown module id: {}", .0))]
    UnknownModule(u32),

    #[error("{}", trf!("IPC protokol hatası: {}", "IPC protocol error: {}", .0))]
    Protocol(String),

    #[error("{}", trf!("bridge-host hatası ({:?}): {}", "bridge-host error ({:?}): {}", .code, .message))]
    Remote { code: ErrorCode, message: String },

    #[error("{}", trf!("desteklenmiyor: {}", "not supported: {}", .0))]
    Unsupported(String),

    #[error("{}", trf!("geçersiz profil: {}", "invalid profile: {}", .0))]
    InvalidProfile(String),

    #[error("{}", trf!("{:?} betik motoru bulunamadı", "{:?} script engine not found", .0))]
    EngineNotFound(ScriptKind),
}

pub type Result<T> = std::result::Result<T, BridgeError>;
