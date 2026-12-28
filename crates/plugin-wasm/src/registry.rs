//! Eklenti keşfi (`plugins/<id>/plugin.toml`), kalıcı etkin/devre dışı durumu ve dosya kopyalama.

use i18n::trf;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::PluginError;
use crate::manifest::{PluginManifest, MANIFEST_FILE};

/// Doğrulanmış ve giriş dosyası bulunmuş bir eklenti.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPlugin {
    pub manifest: PluginManifest,
    pub dir: PathBuf,
    pub wasm_path: PathBuf,
}

/// Bir eklentinin keşif sırasında oluşan hatası. Uygulamayı düşürmez; raporlanır.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryError {
    pub dir: PathBuf,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct Discovery {
    pub plugins: Vec<DiscoveredPlugin>,
    pub errors: Vec<DiscoveryError>,
}

/// `plugins_dir` altındaki eklentileri tarar. `_` ya da `.` ile başlayan dizinler atlanır
/// (`_template` gibi şablonlar). Hatalı bir eklenti yalnızca kendi hatasını üretir.
pub fn discover(plugins_dir: &Path) -> Discovery {
    let mut out = Discovery::default();
    let entries = match fs::read_dir(plugins_dir) {
        Ok(e) => e,
        Err(_) => return out, // dizin yoksa boş keşif
    };

    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.path())
        .collect();
    dirs.sort();

    for dir in dirs {
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with('_') || name.starts_with('.') {
            continue;
        }
        match load_manifest_dir(&dir) {
            Ok(plugin) => {
                if out.plugins.iter().any(|p| p.manifest.id == plugin.manifest.id) {
                    out.errors.push(DiscoveryError {
                        dir,
                        message: trf!("yinelenen eklenti id'si: {}", "duplicate plugin id: {}", plugin.manifest.id),
                    });
                } else {
                    out.plugins.push(plugin);
                }
            }
            Err(message) => out.errors.push(DiscoveryError { dir, message }),
        }
    }
    out
}

/// Tek bir eklenti dizinini (manifest + giriş dosyası) doğrular.
pub fn load_manifest_dir(dir: &Path) -> Result<DiscoveredPlugin, String> {
    let manifest_path = dir.join(MANIFEST_FILE);
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| trf!("{} okunamadı: {e}", "could not read {}: {e}", manifest_path.display()))?;
    let manifest = PluginManifest::parse(&text).map_err(|e| e.to_string())?;
    let wasm_path = dir.join(&manifest.entry);
    if !wasm_path.is_file() {
        return Err(trf!("giriş dosyası bulunamadı: {}", "entry file not found: {}", wasm_path.display()));
    }
    Ok(DiscoveredPlugin {
        manifest,
        dir: dir.to_path_buf(),
        wasm_path,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginToggle {
    pub enabled: bool,
}

/// Etkin/devre dışı durumunun kalıcı kaydı (JSON). Kaydı olmayan eklenti etkin sayılır.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginStateFile {
    #[serde(default)]
    pub plugins: BTreeMap<String, PluginToggle>,
}

impl PluginStateFile {
    /// Durum dosyasını okur. Dosya yoksa boş durum döner. Bozuksa dosyayı `.bak` olarak
    /// kenara alır ve boş durum döner (uygulama açılmaya devam eder).
    pub fn load(path: &Path) -> Result<Self, PluginError> {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(PluginError::io(path, e)),
        };
        match serde_json::from_str::<Self>(&text) {
            Ok(state) => Ok(state),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "eklenti durum dosyası bozuk; yedeğe alınıyor");
                let backup = path.with_extension("json.bak");
                let _ = fs::rename(path, backup);
                Err(PluginError::State(e.to_string()))
            }
        }
    }

    /// Durumu atomik olarak yazar (önce geçici dosya, sonra yeniden adlandırma).
    pub fn save(&self, path: &Path) -> Result<(), PluginError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| PluginError::io(parent, e))?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| PluginError::State(e.to_string()))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| PluginError::io(&tmp, e))?;
        fs::rename(&tmp, path).map_err(|e| PluginError::io(path, e))?;
        Ok(())
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.plugins.get(id).is_none_or(|t| t.enabled)
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) {
        self.plugins.insert(id.to_string(), PluginToggle { enabled });
    }
}

/// Bir eklenti dizinini özyinelemeli kopyalar. Sembolik bağlantılar atlanır.
pub fn copy_plugin_dir(src: &Path, dst: &Path) -> Result<(), PluginError> {
    fs::create_dir_all(dst).map_err(|e| PluginError::io(dst, e))?;
    for entry in fs::read_dir(src).map_err(|e| PluginError::io(src, e))? {
        let entry = entry.map_err(|e| PluginError::io(src, e))?;
        let file_type = entry.file_type().map_err(|e| PluginError::io(entry.path(), e))?;
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_plugin_dir(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target).map_err(|e| PluginError::io(entry.path(), e))?;
        }
    }
    Ok(())
}
