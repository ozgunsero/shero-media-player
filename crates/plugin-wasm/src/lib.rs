//! `plugin-wasm` — wasmtime tabanlı, sandbox'lı WebAssembly eklenti motoru.
//!
//! Bileşenler:
//! - [`manifest`]: `plugin.toml` ayrıştırma ve doğrulama
//! - [`registry`]: `plugins/` keşfi, kalıcı etkin/devre dışı durumu, dosya kopyalama
//! - [`host`]: [`host::PlayerHost`] trait'i ve izin modeli ([`host::Permission`])
//! - [`runtime`]: wasmtime motoru, host API bağlamaları, yakıt ve bellek limitleri
//! - [`manager`]: yükle / kaldır / etkinleştir / devre dışı bırak ve olay dağıtımı
//!
//! Ayrıntılı ABI ve kullanım için `crates/plugin-wasm/README.md` dosyasına bakın.

pub mod error;
pub mod host;
pub mod manager;
pub mod manifest;
pub mod registry;
pub mod runtime;

pub use error::PluginError;
pub use host::{MockHost, PlaybackState, Permission, PlayerHost};
pub use manager::{PluginInfo, PluginManager, PluginStatus, ScanReport};
pub use manifest::{ManifestError, PluginManifest};
pub use registry::{DiscoveredPlugin, DiscoveryError, PluginStateFile};
pub use runtime::{PluginRuntime, SandboxConfig, SharedHost, WasmEngine};
