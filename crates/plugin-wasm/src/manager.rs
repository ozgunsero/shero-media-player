//! Eklentilerin yaşam döngüsü: yükle, kaldır, etkinleştir, devre dışı bırak, olay dağıtımı.

use i18n::{tr, trf};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::PluginError;
use crate::host::Permission;
use crate::manifest::{PluginManifest, MANIFEST_FILE};
use crate::registry::{self, DiscoveryError, PluginStateFile};
use crate::runtime::{PluginRuntime, SandboxConfig, SharedHost, WasmEngine};

/// Bir eklentinin o anki durumu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginStatus {
    /// Etkin ve çalışıyor.
    Loaded,
    /// Kullanıcı tarafından devre dışı bırakılmış.
    Disabled,
    /// Etkin ama yüklenemedi (derleme, init veya çalışma hatası).
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub permissions: Vec<Permission>,
    pub enabled: bool,
    pub status: PluginStatus,
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub plugins: Vec<PluginInfo>,
    /// Manifest/giriş hatası olan (ve bu yüzden atlanan) eklentiler.
    pub discovery_errors: Vec<DiscoveryError>,
}

pub struct PluginManager {
    plugins_dir: PathBuf,
    state_path: PathBuf,
    engine: WasmEngine,
    state: PluginStateFile,
    runtimes: BTreeMap<String, PluginRuntime>,
    /// Yükleme/çalışma hataları (eklenti id'sine göre).
    errors: BTreeMap<String, String>,
}

impl PluginManager {
    /// `plugins_dir`: eklenti dizinleri; `state_path`: etkin/devre dışı JSON dosyası.
    pub fn new(
        plugins_dir: impl Into<PathBuf>,
        state_path: impl Into<PathBuf>,
        host: SharedHost,
        config: SandboxConfig,
    ) -> Result<Self, PluginError> {
        let state_path = state_path.into();
        // Bozuk durum dosyası uygulamayı düşürmez; `load` onu yedekleyip boş döner.
        let state = PluginStateFile::load(&state_path).unwrap_or_default();
        Ok(Self {
            plugins_dir: plugins_dir.into(),
            state_path,
            engine: WasmEngine::new(host, config)?,
            state,
            runtimes: BTreeMap::new(),
            errors: BTreeMap::new(),
        })
    }

    pub fn plugins_dir(&self) -> &Path {
        &self.plugins_dir
    }

    /// Keşfi yapar ve her eklentinin durumunu raporlar. Yüklemez.
    pub fn scan(&self) -> ScanReport {
        let discovery = registry::discover(&self.plugins_dir);
        let plugins = discovery
            .plugins
            .iter()
            .map(|d| {
                let id = d.manifest.id.clone();
                let enabled = self.state.is_enabled(&id);
                let status = if !enabled {
                    PluginStatus::Disabled
                } else if let Some(msg) = self.errors.get(&id) {
                    PluginStatus::Error(msg.clone())
                } else if self.runtimes.contains_key(&id) {
                    PluginStatus::Loaded
                } else {
                    PluginStatus::Error(tr("henüz yüklenmedi", "not loaded yet").into())
                };
                PluginInfo {
                    id,
                    name: d.manifest.name.clone(),
                    version: d.manifest.version.clone(),
                    author: d.manifest.author.clone(),
                    description: d.manifest.description.clone(),
                    permissions: d.manifest.permissions.clone(),
                    enabled,
                    status,
                }
            })
            .collect();
        ScanReport {
            plugins,
            discovery_errors: discovery.errors,
        }
    }

    /// Etkin tüm eklentileri yükler. Her eklenti bağımsızdır: biri başarısız olursa diğerleri
    /// yüklenmeye devam eder. Başarısız olanların hataları döndürülür.
    pub fn load_enabled(&mut self, now_ms: i64) -> Vec<(String, PluginError)> {
        let discovery = registry::discover(&self.plugins_dir);
        let mut failures = Vec::new();
        for plugin in discovery.plugins {
            let id = plugin.manifest.id.clone();
            if !self.state.is_enabled(&id) || self.runtimes.contains_key(&id) {
                continue;
            }
            if let Err(e) = self.load_one(&plugin.manifest, &plugin.wasm_path, now_ms) {
                tracing::warn!(plugin = %id, error = %e, "eklenti yüklenemedi");
                self.errors.insert(id.clone(), e.to_string());
                failures.push((id, e));
            }
        }
        failures
    }

    fn load_one(
        &mut self,
        manifest: &PluginManifest,
        wasm_path: &Path,
        now_ms: i64,
    ) -> Result<(), PluginError> {
        let bytes = fs::read(wasm_path).map_err(|e| PluginError::io(wasm_path, e))?;
        let mut runtime = self.engine.instantiate(manifest, &bytes)?;
        runtime.call_init(now_ms)?;
        self.errors.remove(&manifest.id);
        self.runtimes.insert(manifest.id.clone(), runtime);
        Ok(())
    }

    /// `source` dizinindeki eklentiyi `plugins_dir/<id>` altına kopyalar, etkin olarak işaretler
    /// ve yükler. Kurulan eklentinin id'sini döndürür.
    pub fn install(&mut self, source: &Path, now_ms: i64) -> Result<String, PluginError> {
        let discovered = registry::load_manifest_dir(source).map_err(|msg| {
            PluginError::Io {
                path: source.to_path_buf(),
                source: std::io::Error::new(std::io::ErrorKind::InvalidData, msg),
            }
        })?;
        let id = discovered.manifest.id.clone();
        let target = self.plugins_dir.join(&id);
        if target.exists() {
            return Err(PluginError::AlreadyInstalled(id));
        }
        registry::copy_plugin_dir(source, &target)?;
        self.state.set_enabled(&id, true);
        self.state.save(&self.state_path)?;

        let installed = registry::load_manifest_dir(&target)
            .map_err(|msg| PluginError::State(trf!("kurulum sonrası doğrulama: {msg}", "post-install check: {msg}")))?;
        self.load_one(&installed.manifest, &installed.wasm_path, now_ms)?;
        Ok(id)
    }

    /// Eklentiyi kaldırır: çalışan örneği durdurur, dosyalarını siler, durum kaydını temizler.
    pub fn uninstall(&mut self, id: &str) -> Result<(), PluginError> {
        let dir = self.plugins_dir.join(id);
        if !dir.join(MANIFEST_FILE).exists() && !self.runtimes.contains_key(id) {
            return Err(PluginError::NotFound(id.to_string()));
        }
        self.runtimes.remove(id);
        self.errors.remove(id);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| PluginError::io(&dir, e))?;
        }
        self.state.plugins.remove(id);
        self.state.save(&self.state_path)
    }

    /// Eklentiyi etkinleştirir (yükler) ya da devre dışı bırakır (kaldırır). Durum kalıcıdır.
    pub fn set_enabled(&mut self, id: &str, enabled: bool, now_ms: i64) -> Result<(), PluginError> {
        let discovery = registry::discover(&self.plugins_dir);
        let plugin = discovery
            .plugins
            .into_iter()
            .find(|p| p.manifest.id == id)
            .ok_or_else(|| PluginError::NotFound(id.to_string()))?;

        self.state.set_enabled(id, enabled);
        self.state.save(&self.state_path)?;

        if enabled {
            if !self.runtimes.contains_key(id) {
                self.load_one(&plugin.manifest, &plugin.wasm_path, now_ms)?;
            }
        } else {
            self.runtimes.remove(id);
            self.errors.remove(id);
        }
        Ok(())
    }

    /// Yüklü eklentilerin zamanlayıcılarını ilerletir. Bir eklenti hata verirse sandbox
    /// gereği devre dışı bırakılmaz ama çalışan örneği kaldırılır ve hatası döndürülür.
    pub fn tick(&mut self, now_ms: i64) -> Vec<(String, PluginError)> {
        let mut failures = Vec::new();
        let ids: Vec<String> = self.runtimes.keys().cloned().collect();
        for id in ids {
            let result = match self.runtimes.get_mut(&id) {
                Some(rt) => rt.tick(now_ms).map(|_| ()),
                None => continue,
            };
            if let Err(e) = result {
                self.evict_after_failure(&id, &e);
                failures.push((id, e));
            }
        }
        failures
    }

    /// Bir kısayol basıldığında ilgili eklentilerin geri çağrısını yapar.
    pub fn dispatch_shortcut(&mut self, key: &str, now_ms: i64) -> Vec<(String, PluginError)> {
        let mut failures = Vec::new();
        let ids: Vec<String> = self.runtimes.keys().cloned().collect();
        for id in ids {
            let result = match self.runtimes.get_mut(&id) {
                Some(rt) => rt.dispatch_shortcut(key, now_ms).map(|_| ()),
                None => continue,
            };
            if let Err(e) = result {
                self.evict_after_failure(&id, &e);
                failures.push((id, e));
            }
        }
        failures
    }

    fn evict_after_failure(&mut self, id: &str, e: &PluginError) {
        tracing::warn!(plugin = %id, error = %e, "eklenti çalışma hatası; örnek kaldırıldı");
        self.runtimes.remove(id);
        self.errors.insert(id.to_string(), e.to_string());
    }

    pub fn is_loaded(&self, id: &str) -> bool {
        self.runtimes.contains_key(id)
    }
}
