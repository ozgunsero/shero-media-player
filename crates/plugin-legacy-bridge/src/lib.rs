//! plugin-legacy-bridge — PotPlayer/KMPlayer uyumluluk katmanı.
//!
//! Modüller:
//! - [`arch`]: PE başlığından x86/x64 tespiti.
//! - [`ipc`]: Ana süreç ↔ bridge-host protokolü (length-prefixed JSON).
//! - [`host`]: bridge-host sunucu döngüsü ve libloading arka ucu.
//! - [`client`]: bridge-host sürecini başlatma, mimariye göre host seçimi.
//! - [`script`]: VapourSynth/AviSynth/DirectShow profilleri, motor soyutlaması.
//! - [`scan`]: eklenti klasörü taraması ve JSON uyumluluk raporu.
//!
//! Harici SDK'lar (VapourSynth, AviSynth, Winamp DSP ABI) bu crate'te gerçek olarak
//! bağlanmamıştır; ilgili yerler `TODO` ile işaretli ve açık hata döner.

pub mod arch;
pub mod client;
pub mod error;
pub mod host;
pub mod ipc;
pub mod scan;
pub mod script;

pub use arch::{PeArch, PeInfo};
pub use client::{BridgeProcess, HostSet};
pub use error::{BridgeError, Result};
pub use scan::{scan_directory, CompatStatus, PluginKind, ScanOptions, ScanReport};
pub use script::{ProfileStore, ScriptKind, ScriptProfile};
