//! # codec-manager
//!
//! Shero Media Player'ın codec/filtre yöneticisi. **UI'dan bağımsız** iş mantığını içerir;
//! görsel bileşen (`CodecManagerView`) `player-ui` crate'inde, bu crate'in durum modelini kullanır.
//!
//! ## Sorumluluklar
//! 1. **Sistem taraması** ([`scan_system`]): Windows kayıt defteri (Uninstall, DirectShow CLSID,
//!    Media Foundation) ve program dizinleri. madVR, LAV Filters, SVP, VSFilter, AC3Filter için
//!    Kurulu / Kurulu değil / Bilinmiyor durumu ve bulunursa sürüm. Windows dışında `Unsupported`.
//! 2. **Manifest** ([`load_manifest`], [`parse_manifest`]): `codecs_manifest.json`; hatalı girdiler
//!    tek tek atlanır ve [`Manifest::issues`] ile raporlanır. SHA-256'sı boş girdi indirilmez.
//! 3. **İndirici** ([`download_verified`]): https, `.partial` geçici dosya, SHA-256 doğrulaması,
//!    eşleşmezse silme, [`CancelToken`] ile iptal.
//! 4. **Sessiz kurulum** ([`install`]): `exe` (silent_args) ve `msi` (`msiexec /i`). Kurulum
//!    yönetici yetkisi isterse Windows'un UAC onay penceresi açılır.
//! 5. **Durum** ([`CodecManagerState`]): seçim, tarama sonuçları, son kurulum sonuçları ve
//!    [`CodecManagerState::install_selected`] (ilerleme kanalı: [`CodecProgress`]).
//!
//! ## Hızlı kullanım
//! ```no_run
//! # async fn demo() -> codec_manager::Result<()> {
//! use codec_manager::{CancelToken, CodecManagerState, default_cache_dir};
//! use tokio::sync::mpsc;
//!
//! let mut state = CodecManagerState::new(default_cache_dir());
//! state.scan()?;                                   // Windows dışında Err(Unsupported)
//! state.load_manifest(std::path::Path::new("codecs_manifest.json"))?;
//! state.set_selected("lav-filters", true)?;
//!
//! let (tx, mut rx) = mpsc::unbounded_channel();
//! let cancel = CancelToken::new();
//! let ids = state.selected_ids();
//! let results = state.install_selected(&ids, tx, &cancel).await;
//! # let _ = (results, rx.recv().await);
//! # Ok(()) }
//! ```

pub mod catalog;
pub mod detect;
pub mod download;
pub mod error;
pub mod filters;
pub mod install;
pub mod manifest;
pub mod progress;
pub mod scan;
pub mod state;

pub use catalog::{built_in_catalog, compare_versions, latest_catalog, latest_release, Release};
pub use detect::{ComponentKind, ComponentReport, InstallState, ScanInput, UninstallEntry};
pub use download::{build_http_client, download_verified, sha256_file, sha256_hex, verify_file_sha256, CancelToken};
pub use reqwest::Client as HttpClient;
pub use error::{CodecError, Result};
pub use install::{build_install_plan, remove_blocking, install_batch, interpret, is_elevated, InstallOutcome, InstallPlan, RawRun};
pub use manifest::{load_manifest, parse_manifest, CodecEntry, InstallerKind, Manifest, ManifestIssue};
pub use progress::CodecProgress;
pub use scan::{is_supported, scan_system};
pub use state::{default_cache_dir, CodecManagerState};
