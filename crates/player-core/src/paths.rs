//! Uygulama veri dizini ve dosya yolları.
//!
//! Windows'ta kök dizin `%APPDATA%\SheroMediaPlayer\` (Roaming) olur.
//! Testler `AppPaths::in_dir` ile geçici bir kök kullanır.

use std::path::{Path, PathBuf};

use crate::error::{CoreError, Result};

/// Uygulama veri klasörünün adı.
pub const APP_DIR_NAME: &str = "SheroMediaPlayer";

/// Uygulamanın kullandığı tüm dosya yollarının kökü.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    root: PathBuf,
}

impl AppPaths {
    /// Varsayılan konum: `%APPDATA%\SheroMediaPlayer`.
    pub fn default_location() -> Result<Self> {
        let base = dirs::config_dir().ok_or(CoreError::NoAppDataDir)?;
        Ok(Self {
            root: base.join(APP_DIR_NAME),
        })
    }

    /// Verilen kök dizini kullanır (testler ve taşınabilir kurulumlar için).
    pub fn in_dir(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Kök dizin.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `config.toml` yolu.
    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.toml")
    }

    /// Kullanıcı presetlerinin JSON dosyası.
    pub fn presets_file(&self) -> PathBuf {
        self.root.join("presets.json")
    }

    /// Son kalınan konum (resume) JSON dosyası.
    pub fn resume_file(&self) -> PathBuf {
        self.root.join("resume.json")
    }

    /// Log klasörü.
    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// Varsayılan ekran görüntüsü klasörü.
    pub fn screenshots_dir(&self) -> PathBuf {
        self.root.join("screenshots")
    }

    /// Kök ve alt klasörleri (logs, screenshots) oluşturur.
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [self.root.clone(), self.logs_dir(), self.screenshots_dir()] {
            std::fs::create_dir_all(&dir).map_err(|source| CoreError::Io {
                path: dir.clone(),
                source,
            })?;
        }
        Ok(())
    }
}

/// Testler için benzersiz geçici dizin yolu üretir (oluşturmaz).
#[cfg(test)]
pub(crate) fn unique_temp_dir(tag: &str) -> PathBuf {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "spc-core-test-{tag}-{}-{nanos}",
        std::process::id()
    ))
}
