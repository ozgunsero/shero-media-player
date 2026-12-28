//! UI'dan bağımsız durum modeli `CodecManagerState`.
//!
//! `player-ui` bu yapıyı tutar; `CodecManagerView` yalnızca bu durumu okuyup
//! `scan`, `load_manifest`, `set_selected`, `install_selected` gibi çağrıları yönlendirir.
//! Egui/görsel bağımlılığı burada yoktur.

use i18n::{tr, trf};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tokio::sync::mpsc::UnboundedSender;

use crate::detect::ComponentReport;
use crate::download::{build_http_client, download_verified, CancelToken};
use crate::error::{CodecError, Result};
use crate::install::{install_blocking, is_elevated, InstallOutcome};
use crate::manifest::{load_manifest as read_manifest, CodecEntry, Manifest};
use crate::progress::CodecProgress;
use crate::scan::scan_system;

/// Varsayılan indirme/önbellek klasörü: `%LOCALAPPDATA%\SheroMediaPlayer\codecs`.
/// `LOCALAPPDATA` yoksa işletim sisteminin geçici klasörü kullanılır.
pub fn default_cache_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(base) => PathBuf::from(base).join("SheroMediaPlayer").join("codecs"),
        None => std::env::temp_dir().join("SheroMediaPlayer").join("codecs"),
    }
}

/// Codec yöneticisinin tüm durumu.
#[derive(Debug)]
pub struct CodecManagerState {
    /// Son sistem taraması sonuçları (boş = henüz taranmadı veya desteklenmiyor).
    pub components: Vec<ComponentReport>,
    /// Yüklü manifest; yoksa `None`.
    pub manifest: Option<Manifest>,
    /// Kullanıcının kurulum için seçtiği codec kimlikleri (sıralı).
    pub selected: BTreeSet<String>,
    /// Sürecin yönetici olup olmadığı (`None` = bilinmiyor). Tarama sırasında güncellenir.
    pub elevated: Option<bool>,
    /// Her codec'in son kurulum sonucu.
    pub last_outcomes: BTreeMap<String, InstallOutcome>,
    cache_dir: PathBuf,
}

impl CodecManagerState {
    /// Yeni durum oluşturur; indirmeler `cache_dir` altına yapılır.
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            components: Vec::new(),
            manifest: None,
            selected: BTreeSet::new(),
            elevated: None,
            last_outcomes: BTreeMap::new(),
            cache_dir,
        }
    }

    /// İndirme/önbellek klasörü.
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Sistem taraması yapar ve `components` alanını günceller.
    /// Windows dışında `CodecError::Unsupported` döner.
    pub fn scan(&mut self) -> Result<()> {
        self.components = scan_system()?;
        self.elevated = is_elevated();
        Ok(())
    }

    /// Manifest dosyasını yükler. Manifestte olmayan seçimler temizlenir.
    /// Atlanan girdiler `manifest.issues` içinde görülebilir.
    pub fn load_manifest(&mut self, path: &Path) -> Result<()> {
        let manifest = read_manifest(path)?;
        self.selected.retain(|id| manifest.find(id).is_some());
        self.manifest = Some(manifest);
        Ok(())
    }

    /// Yüklü manifestteki girdiler; manifest yoksa boş dilim.
    pub fn entries(&self) -> &[CodecEntry] {
        self.manifest.as_ref().map(|m| m.entries.as_slice()).unwrap_or(&[])
    }

    /// Bir codec'i seçer veya seçimi kaldırır. Manifestte olmayan kimlik `UnknownCodec` döner.
    pub fn set_selected(&mut self, id: &str, selected: bool) -> Result<()> {
        if self.manifest.as_ref().and_then(|m| m.find(id)).is_none() {
            return Err(CodecError::UnknownCodec(id.to_string()));
        }
        if selected {
            self.selected.insert(id.to_string());
        } else {
            self.selected.remove(id);
        }
        Ok(())
    }

    /// Tüm seçimi temizler.
    pub fn clear_selection(&mut self) {
        self.selected.clear();
    }

    /// Seçili kimlikleri sıralı döner.
    pub fn selected_ids(&self) -> Vec<String> {
        self.selected.iter().cloned().collect()
    }

    /// Bir codec'in son kurulum sonucu.
    pub fn last_outcome(&self, id: &str) -> Option<&InstallOutcome> {
        self.last_outcomes.get(id)
    }

    /// Verilen codec'leri sırayla indirir, doğrular ve sessiz kurar.
    ///
    /// - Manifestte olmayan veya SHA-256'sı boş girdiler `Skipped` olarak raporlanır (indirilmez).
    /// - İlerleme olayları `progress` kanalına gönderilir; alıcı kapandıysa sessizce yok sayılır.
    /// - `cancel` tetiklenirse devam eden indirme durur ve kalan codec'ler `Cancelled` alır.
    /// - Her codec için nihai sonuç döndürülür ve `last_outcomes` güncellenir.
    pub async fn install_selected(
        &mut self,
        ids: &[String],
        progress: UnboundedSender<CodecProgress>,
        cancel: &CancelToken,
    ) -> Vec<(String, InstallOutcome)> {
        let client = build_http_client();
        let mut results = Vec::with_capacity(ids.len());

        for id in ids {
            let outcome = self.install_one(id, &client, &progress, cancel).await;
            let _ = progress.send(CodecProgress::Finished {
                id: id.clone(),
                outcome: outcome.clone(),
            });
            self.last_outcomes.insert(id.clone(), outcome.clone());
            results.push((id.clone(), outcome));
        }
        results
    }

    async fn install_one(
        &self,
        id: &str,
        client: &std::result::Result<reqwest::Client, CodecError>,
        progress: &UnboundedSender<CodecProgress>,
        cancel: &CancelToken,
    ) -> InstallOutcome {
        if cancel.is_cancelled() {
            return InstallOutcome::Cancelled;
        }
        let Some(entry) = self.manifest.as_ref().and_then(|m| m.find(id)).cloned() else {
            return InstallOutcome::Skipped {
                reason: trf!("'{id}' manifestte bulunamadı", "'{id}' was not found in the manifest"),
            };
        };
        if !entry.is_downloadable() {
            return InstallOutcome::Skipped {
                reason: tr("SHA-256 tanımlı değil; doğrulanamayan indirme reddedildi", "no SHA-256 defined; unverifiable download rejected").into(),
            };
        }
        let client = match client {
            Ok(c) => c,
            Err(e) => {
                return InstallOutcome::DownloadFailed {
                    message: e.to_string(),
                }
            }
        };

        let path = match download_verified(client, &entry, &self.cache_dir, Some(progress), cancel).await {
            Ok(p) => p,
            Err(CodecError::Cancelled) => return InstallOutcome::Cancelled,
            Err(e) => {
                return InstallOutcome::DownloadFailed {
                    message: e.to_string(),
                }
            }
        };

        let _ = progress.send(CodecProgress::Verified { id: entry.id.clone() });
        let _ = progress.send(CodecProgress::Installing { id: entry.id.clone() });

        let install_id = entry.id.clone();
        match tokio::task::spawn_blocking(move || install_blocking(&entry, &path)).await {
            Ok(outcome) => outcome,
            Err(e) => {
                tracing::error!(id = %install_id, error = %e, "kurulum görevi çöktü");
                InstallOutcome::Failed {
                    exit_code: None,
                    message: trf!("kurulum görevi çöktü: {e}", "the installation task crashed: {e}"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    fn write_manifest(dir: &Path, body: &str) -> PathBuf {
        let p = dir.join("codecs_manifest.json");
        std::fs::write(&p, body).unwrap();
        p
    }

    const MANIFEST: &str = r#"{
        "schema_version": 1,
        "codecs": [
            { "id": "placeholder", "name": "Yer tutucu", "version": "1",
              "download_url": "https://example.com/PLACEHOLDER/p.exe",
              "sha256": "", "installer": "exe", "silent_args": ["/S"] },
            { "id": "pinned", "name": "Sabit", "version": "1",
              "download_url": "https://example.com/PLACEHOLDER/q.msi",
              "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
              "installer": "msi", "silent_args": ["/qn"] }
        ]
    }"#;

    #[test]
    fn selection_requires_known_codec_and_prunes_on_reload() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = CodecManagerState::new(dir.path().join("cache"));
        assert!(matches!(state.set_selected("placeholder", true), Err(CodecError::UnknownCodec(_))));

        let path = write_manifest(dir.path(), MANIFEST);
        state.load_manifest(&path).unwrap();
        state.set_selected("pinned", true).unwrap();
        state.set_selected("placeholder", true).unwrap();
        assert_eq!(state.selected_ids(), vec!["pinned".to_string(), "placeholder".to_string()]);
        state.set_selected("placeholder", false).unwrap();
        assert_eq!(state.selected_ids(), vec!["pinned".to_string()]);

        // Manifest yeniden yüklenip "pinned" kaldırılırsa seçim de temizlenmeli.
        let slim = write_manifest(
            dir.path(),
            r#"{"codecs":[{"id":"placeholder","name":"n","version":"1","download_url":"https://e.com/a","installer":"exe"}]}"#,
        );
        state.load_manifest(&slim).unwrap();
        assert!(state.selected.is_empty());
    }

    #[tokio::test]
    async fn install_selected_skips_unknown_and_unchecksummed_without_network() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = CodecManagerState::new(dir.path().join("cache"));
        state.load_manifest(&write_manifest(dir.path(), MANIFEST)).unwrap();

        let (tx, mut rx) = mpsc::unbounded_channel();
        let ids = vec!["placeholder".to_string(), "olmayan".to_string()];
        let results = state.install_selected(&ids, tx, &CancelToken::new()).await;

        assert_eq!(results.len(), 2);
        assert!(matches!(results[0].1, InstallOutcome::Skipped { .. }));
        assert!(matches!(results[1].1, InstallOutcome::Skipped { .. }));
        assert_eq!(state.last_outcome("placeholder"), Some(&results[0].1));

        let mut finished = 0;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, CodecProgress::Finished { .. }) {
                finished += 1;
            }
        }
        assert_eq!(finished, 2);
        assert!(!state.cache_dir().exists(), "önbellek klasörü oluşturulmamalı");
    }

    #[tokio::test]
    async fn cancelled_run_marks_every_codec_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = CodecManagerState::new(dir.path().join("cache"));
        state.load_manifest(&write_manifest(dir.path(), MANIFEST)).unwrap();

        let cancel = CancelToken::new();
        cancel.cancel();
        let (tx, _rx) = mpsc::unbounded_channel();
        let results = state.install_selected(&["pinned".to_string()], tx, &cancel).await;
        assert_eq!(results[0].1, InstallOutcome::Cancelled);
    }

    #[test]
    fn default_cache_dir_ends_with_codecs() {
        let p = default_cache_dir();
        assert!(p.ends_with(Path::new("SheroMediaPlayer").join("codecs")));
    }
}
