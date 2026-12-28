//! Son kalınan konum (resume) kaydı. `resume.json` içinde dosya yoluna göre tutulur.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Bu süreden önceki konumlar kaydedilmez (yeni başlayan dosya).
pub const MIN_RESUME_SECS: f64 = 5.0;
/// Bitişe bu kadar yakın konumlar "izlendi" sayılır ve kayıt silinir.
pub const END_MARGIN_SECS: f64 = 10.0;
/// En fazla tutulan kayıt sayısı (en eskiler silinir).
pub const MAX_ENTRIES: usize = 500;

/// Tek bir medya için kayıtlı konum.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ResumeEntry {
    /// Kaldığı konum (saniye).
    pub position_secs: f64,
    /// Bilinen toplam süre (saniye, 0 = bilinmiyor).
    pub duration_secs: f64,
    /// Kayıt zamanı (Unix saniyesi); eski kayıtları budamak için.
    pub updated_unix: u64,
}

/// Dosya yolu → son konum haritası.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ResumeStore {
    #[serde(default)]
    entries: BTreeMap<String, ResumeEntry>,
}

impl ResumeStore {
    /// Boş kayıt.
    pub fn new() -> Self {
        Self::default()
    }

    /// JSON dosyasından yükler; dosya yoksa boş döner.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        serde_json::from_str(&text).map_err(|source| CoreError::Json {
            path: path.to_path_buf(),
            source: Box::new(source),
        })
    }

    /// JSON dosyasına yazar.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|source| CoreError::Json {
            path: path.to_path_buf(),
            source: Box::new(source),
        })?;
        std::fs::write(path, text).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Konumu kaydeder. Çok başta ya da bitişe yakınsa kayıt silinir.
    /// Dönen değer, bir kayıt yazıldı mı (`true`) yoksa silindi mi (`false`) bilgisidir.
    pub fn record(&mut self, key: &str, position_secs: f64, duration_secs: f64) -> bool {
        let finished = duration_secs > 0.0 && position_secs >= duration_secs - END_MARGIN_SECS;
        if position_secs < MIN_RESUME_SECS || finished || !position_secs.is_finite() {
            self.entries.remove(key);
            return false;
        }
        self.entries.insert(
            key.to_string(),
            ResumeEntry {
                position_secs,
                duration_secs: duration_secs.max(0.0),
                updated_unix: now_unix(),
            },
        );
        self.prune();
        true
    }

    /// Kayıtlı konum (saniye).
    pub fn position_for(&self, key: &str) -> Option<f64> {
        self.entries.get(key).map(|e| e.position_secs)
    }

    /// Kaydı siler.
    pub fn remove(&mut self, key: &str) -> bool {
        self.entries.remove(key).is_some()
    }

    /// Kayıt sayısı.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Kayıt yok mu?
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn prune(&mut self) {
        if self.entries.len() <= MAX_ENTRIES {
            return;
        }
        let mut by_age: Vec<(u64, String)> = self
            .entries
            .iter()
            .map(|(k, e)| (e.updated_unix, k.clone()))
            .collect();
        by_age.sort();
        let excess = self.entries.len() - MAX_ENTRIES;
        for (_, key) in by_age.into_iter().take(excess) {
            self.entries.remove(&key);
        }
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::unique_temp_dir;

    #[test]
    fn records_and_reads_position() {
        let mut store = ResumeStore::new();
        assert!(store.record("D:/a.mkv", 120.0, 3600.0));
        assert_eq!(store.position_for("D:/a.mkv"), Some(120.0));
        assert_eq!(store.position_for("D:/b.mkv"), None);
    }

    #[test]
    fn ignores_very_start_and_clears_finished() {
        let mut store = ResumeStore::new();
        store.record("x", 120.0, 3600.0);
        assert!(!store.record("x", 2.0, 3600.0));
        assert_eq!(store.position_for("x"), None);
        store.record("y", 120.0, 3600.0);
        assert!(!store.record("y", 3595.0, 3600.0));
        assert_eq!(store.position_for("y"), None);
    }

    #[test]
    fn unknown_duration_keeps_position() {
        let mut store = ResumeStore::new();
        assert!(store.record("stream", 60.0, 0.0));
        assert_eq!(store.position_for("stream"), Some(60.0));
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = unique_temp_dir("resume");
        let path = dir.join("resume.json");
        let mut store = ResumeStore::new();
        store.record("D:/film.mp4", 300.5, 7200.0);
        store.save(&path).unwrap();
        let loaded = ResumeStore::load(&path).unwrap();
        assert_eq!(loaded, store);
        assert_eq!(loaded.position_for("D:/film.mp4"), Some(300.5));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_empty() {
        let dir = unique_temp_dir("resume-missing");
        assert!(ResumeStore::load(&dir.join("resume.json")).unwrap().is_empty());
    }
}
