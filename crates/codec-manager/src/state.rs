//! UI'dan bağımsız durum modeli `CodecManagerState`.
//!
//! `player-ui` bu yapıyı tutar; `CodecManagerView` yalnızca bu durumu okuyup
//! `scan`, `load_manifest`, `set_selected`, `install_selected` gibi çağrıları yönlendirir.
//! Egui/görsel bağımlılığı burada yoktur.

use i18n::{tr, trf};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tokio::sync::mpsc::UnboundedSender;

use crate::catalog::built_in_catalog;
use crate::detect::ComponentReport;
use crate::download::{build_http_client, download_verified, verify_file_sha256, CancelToken};
use crate::error::{CodecError, Result};
use crate::install::{install_batch, is_elevated, BatchItem, InstallOutcome};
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
    /// Uygulamayla birlikte gelen kurulum dosyaları (`<exe klasörü>\codecs`).
    bundled_dir: Option<PathBuf>,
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
            bundled_dir: std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("codecs"))),
        }
    }

    /// Girdinin uygulamayla birlikte gelen, özeti doğrulanmış kurulum dosyası.
    pub fn bundled_file(&self, entry: &CodecEntry) -> Option<PathBuf> {
        let path = self.bundled_dir.as_ref()?.join(format!("{}.{}", entry.id, entry.installer.extension()));
        (path.is_file() && verify_file_sha256(&path, &entry.sha256).is_ok()).then_some(path)
    }

    /// Kurulacak dosya: pakettekiyle aynı sürümse paketten, değilse internetten alınır.
    /// İnternetten alınamazsa pakette hangi sürüm varsa o kurulur.
    async fn obtain(
        &self,
        entry: CodecEntry,
        client: &std::result::Result<reqwest::Client, CodecError>,
        progress: &UnboundedSender<CodecProgress>,
        cancel: &CancelToken,
    ) -> std::result::Result<(CodecEntry, PathBuf), InstallOutcome> {
        if let Some(path) = self.bundled_file(&entry) {
            return Ok((entry, path));
        }
        let error = match client {
            Ok(client) => match download_verified(client, &entry, &self.cache_dir, Some(progress), cancel).await {
                Ok(path) => return Ok((entry, path)),
                Err(CodecError::Cancelled) => return Err(InstallOutcome::Cancelled),
                Err(e) => e.to_string(),
            },
            Err(e) => e.to_string(),
        };
        let packaged = built_in_catalog().entries.into_iter().find(|e| e.id == entry.id);
        match packaged.and_then(|e| self.bundled_file(&e).map(|path| (e, path))) {
            Some(found) => {
                tracing::warn!(id = %entry.id, %error, "indirilemedi, paketteki sürüm kuruluyor");
                Ok(found)
            }
            None => Err(InstallOutcome::DownloadFailed { message: error }),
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

    /// Verilen codec'leri indirir, doğrular ve tek yönetici onayıyla sessiz kurar.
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
        let mut outcomes: BTreeMap<String, InstallOutcome> = BTreeMap::new();
        let mut items = Vec::new();
        let finish = |id: &str, outcome: InstallOutcome, outcomes: &mut BTreeMap<String, InstallOutcome>| {
            let _ = progress.send(CodecProgress::Finished { id: id.to_string(), outcome: outcome.clone() });
            outcomes.insert(id.to_string(), outcome);
        };

        // Önce bütün dosyalar hazırlanır, sonra hepsi tek yönetici onayıyla kurulur.
        for id in ids {
            match self.prepare(id, &client, &progress, cancel).await {
                Ok(item) => {
                    let _ = progress.send(CodecProgress::Verified { id: id.clone() });
                    items.push(item);
                }
                Err(outcome) => finish(id, outcome, &mut outcomes),
            }
        }
        if cancel.is_cancelled() {
            for item in items.drain(..) {
                finish(&item.entry.id, InstallOutcome::Cancelled, &mut outcomes);
            }
        }
        if !items.is_empty() {
            for item in &items {
                let _ = progress.send(CodecProgress::Installing { id: item.entry.id.clone() });
            }
            let (batch, dir) = (items.clone(), self.cache_dir.clone());
            let results = tokio::task::spawn_blocking(move || {
                let _ = std::fs::create_dir_all(&dir);
                install_batch(&batch, &dir)
            })
            .await
            .unwrap_or_else(|e| {
                tracing::error!(error = %e, "kurulum görevi çöktü");
                let message = trf!("kurulum görevi çöktü: {e}", "the installation task crashed: {e}");
                vec![InstallOutcome::Failed { exit_code: None, message }; items.len()]
            });
            for (item, outcome) in items.iter().zip(results) {
                finish(&item.entry.id, outcome, &mut outcomes);
            }
        }
        self.last_outcomes.extend(outcomes.clone());
        ids.iter().filter_map(|id| Some((id.clone(), outcomes.get(id)?.clone()))).collect()
    }

    /// Girdiyi bulur ve doğrulanmış kurulum dosyasını hazırlar.
    async fn prepare(
        &self,
        id: &str,
        client: &std::result::Result<reqwest::Client, CodecError>,
        progress: &UnboundedSender<CodecProgress>,
        cancel: &CancelToken,
    ) -> std::result::Result<BatchItem, InstallOutcome> {
        if cancel.is_cancelled() {
            return Err(InstallOutcome::Cancelled);
        }
        let Some(entry) = self.manifest.as_ref().and_then(|m| m.find(id)).cloned() else {
            return Err(InstallOutcome::Skipped {
                reason: trf!("'{id}' manifestte bulunamadı", "'{id}' was not found in the manifest"),
            });
        };
        if !entry.is_downloadable() {
            return Err(InstallOutcome::Skipped {
                reason: tr("SHA-256 tanımlı değil; doğrulanamayan indirme reddedildi", "no SHA-256 defined; unverifiable download rejected").into(),
            });
        }
        let (entry, file) = self.obtain(entry, client, progress, cancel).await?;
        Ok(BatchItem { entry, file })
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

    #[tokio::test]
    async fn bundled_file_is_used_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = CodecManagerState::new(dir.path().join("cache"));
        state.bundled_dir = Some(dir.path().to_path_buf());
        let mut entry = built_in_catalog().entries[0].clone();
        let file = dir.path().join("lav-filters.exe");
        std::fs::write(&file, b"paket").unwrap();
        assert_eq!(state.bundled_file(&entry), None, "özeti tutmayan dosya kullanılmamalı");

        entry.sha256 = crate::download::sha256_hex(b"paket");
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        // İstemci yok: dosya ağa çıkmadan bulunmalı.
        let offline = Err(CodecError::Unsupported);
        let (_, path) = state.obtain(entry.clone(), &offline, &tx, &CancelToken::new()).await.unwrap();
        assert_eq!(path, file);

        entry.sha256 = "0".repeat(64);
        let result = state.obtain(entry, &offline, &tx, &CancelToken::new()).await;
        assert!(matches!(result, Err(InstallOutcome::DownloadFailed { .. })));
    }

    #[test]
    fn default_cache_dir_ends_with_codecs() {
        let p = default_cache_dir();
        assert!(p.ends_with(Path::new("SheroMediaPlayer").join("codecs")));
    }
}
