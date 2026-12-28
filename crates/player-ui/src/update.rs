//! GitHub üzerinden sürüm güncelleme.
//!
//! Son yayın denetlenir; uygulama kurulum programıyla kurulduysa yeni `Setup.exe` indirilir,
//! SHA-256 ile doğrulanır ve başlatılır. Zip'ten çalışan kopyada indirme sayfası açılır.
//! Ağ işleri ayrı bir iş parçacığında yürür, arayüz yalnızca olayları okur.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use codec_manager::{
    build_http_client, compare_versions, download_verified, latest_release, CancelToken, CodecEntry, CodecProgress, InstallerKind, Release,
};
use eframe::egui::{self, RichText};
use i18n::{tr, trf};

use crate::icons::Icon;
use crate::theme::ThemeTokens;

const REPO: &str = "ozgunsero/shero-media-player";
const SETUP_PREFIX: &str = "shero-media-player-";
const SETUP_SUFFIX: &str = "-setup.exe";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading { done: u64, total: Option<u64> },
    /// Doğrulanmış kurulum dosyası hazır.
    Ready(PathBuf),
    Failed(String),
}

#[derive(Default)]
pub struct UpdateController {
    pub state: UpdateState,
    events: Option<Receiver<UpdateState>>,
}

impl UpdateController {
    pub fn check(&mut self) {
        self.run(UpdateState::Checking, |client, _| async move {
            match latest_release(&client, REPO, SETUP_PREFIX, SETUP_SUFFIX).await {
                Ok(release) => compare(release),
                Err(e) => {
                    tracing::warn!(error = %e, "sürüm denetlenemedi");
                    UpdateState::Failed(tr("Sürüm bilgisine ulaşılamadı. Biraz sonra yeniden deneyin.", "Could not reach the release information. Try again shortly.").into())
                }
            }
        });
    }

    fn download(&mut self, release: Release, dir: PathBuf) {
        self.run(UpdateState::Downloading { done: 0, total: None }, move |client, events| async move {
            let entry = setup_entry(release);
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let forward = tokio::spawn(async move {
                while let Some(event) = rx.recv().await {
                    if let CodecProgress::Downloading { downloaded, total, .. } = event {
                        let _ = events.send(UpdateState::Downloading { done: downloaded, total });
                    }
                }
            });
            let result = download_verified(&client, &entry, &dir, Some(&tx), &CancelToken::new()).await;
            drop(tx);
            let _ = forward.await;
            match result {
                Ok(path) => UpdateState::Ready(path),
                Err(e) => UpdateState::Failed(trf!("Güncelleme indirilemedi: {e}", "Could not download the update: {e}")),
            }
        });
    }

    /// İşi kendi iş parçacığında çalıştırır; ara olaylar ve sonuç kanaldan gelir.
    fn run<F, Fut>(&mut self, first: UpdateState, work: F)
    where
        F: FnOnce(codec_manager::HttpClient, Sender<UpdateState>) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = UpdateState>,
    {
        if self.is_busy() {
            return;
        }
        self.state = first;
        let (tx, rx) = mpsc::channel();
        self.events = Some(rx);
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            let result = match (runtime, build_http_client()) {
                (Ok(runtime), Ok(client)) => runtime.block_on(work(client, tx.clone())),
                (Err(e), _) => UpdateState::Failed(e.to_string()),
                (_, Err(e)) => UpdateState::Failed(e.to_string()),
            };
            let _ = tx.send(result);
        });
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.state, UpdateState::Checking | UpdateState::Downloading { .. })
    }

    /// Bekleyen olayları okur; yeni sürüm bu çağrıda bulunduysa numarasını döner.
    pub fn poll(&mut self) -> Option<String> {
        let mut found = None;
        while let Some(state) = self.events.as_ref().and_then(|rx| rx.try_recv().ok()) {
            if let UpdateState::Available(release) = &state {
                found = Some(release.version.clone());
            }
            self.state = state;
        }
        found
    }
}

fn compare(release: Release) -> UpdateState {
    if compare_versions(&release.version, CURRENT).is_gt() {
        UpdateState::Available(release)
    } else {
        UpdateState::UpToDate
    }
}

fn setup_entry(release: Release) -> CodecEntry {
    CodecEntry {
        id: "shero-setup".into(),
        name: "Shero Media Player".into(),
        description: String::new(),
        version: release.version,
        download_url: release.url,
        sha256: release.sha256,
        installer: InstallerKind::Exe,
        silent_args: Vec::new(),
    }
}

/// Uygulama kurulum programıyla mı kuruldu? (Kurulum, kaydını exe'nin yanına yazar.)
pub fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.parent().is_some_and(has_install_record))
}

fn has_install_record(dir: &Path) -> bool {
    dir.join("install.log.json").is_file()
}

/// Kurulumdan sonraki ilk açılış mı? Bir kez `true` döner ve bunu veri klasörüne işaretler.
pub fn take_first_run(exe_dir: &Path, data_dir: &Path) -> bool {
    let marker = data_dir.join("codecs-prepared");
    if !has_install_record(exe_dir) || marker.exists() {
        return false;
    }
    // İşaret yazılamıyorsa her açılışta yeniden kurulum başlamasın.
    std::fs::create_dir_all(data_dir).and_then(|()| std::fs::write(&marker, CURRENT)).is_ok()
}

/// Ayarlar ekranındaki güncelleme satırı. Kurulum başlatıldıysa `true` döner; uygulama kapanmalıdır.
pub fn show_row(ui: &mut egui::Ui, tokens: &ThemeTokens, ctrl: &mut UpdateController, download_dir: &Path) -> bool {
    if ctrl.is_busy() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    let mut quit = false;
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!ctrl.is_busy(), egui::Button::new(Icon::Scan.with(ui, tr("Güncellemeleri denetle", "Check for updates")))).clicked() {
            ctrl.check();
        }
        let muted = |text: String| RichText::new(text).color(tokens.text_secondary);
        match ctrl.state.clone() {
            UpdateState::Idle => {
                ui.label(muted(trf!("Yüklü sürüm: {}", "Installed version: {}", CURRENT)));
            }
            UpdateState::Checking => {
                ui.spinner();
                ui.label(muted(tr("Denetleniyor…", "Checking…").into()));
            }
            UpdateState::UpToDate => {
                ui.label(RichText::new(trf!("Güncel ({})", "Up to date ({})", CURRENT)).color(tokens.success));
            }
            UpdateState::Available(release) => {
                ui.label(RichText::new(trf!("Yeni sürüm: {}", "New version: {}", release.version)).strong().color(tokens.text_primary));
                if is_installed() {
                    if ui.button(Icon::Install.with(ui, tr("İndir ve kur", "Download and install"))).clicked() {
                        ctrl.download(release, download_dir.to_path_buf());
                    }
                } else if ui.button(Icon::Install.with(ui, tr("İndirme sayfasını aç", "Open download page"))).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://github.com/{REPO}/releases/latest")));
                }
            }
            UpdateState::Downloading { done, total } => {
                let fraction = total.filter(|t| *t > 0).map_or(0.0, |t| done as f32 / t as f32);
                ui.add(egui::ProgressBar::new(fraction).text(crate::codecs::human_bytes(done)).desired_width(220.0));
            }
            UpdateState::Ready(path) => match std::process::Command::new(&path).arg("--mode=normal").spawn() {
                Ok(_) => quit = true,
                Err(e) => ctrl.state = UpdateState::Failed(trf!("Kurulum başlatılamadı: {e}", "Could not start the installer: {e}")),
            },
            UpdateState::Failed(message) => {
                ui.label(RichText::new(message).color(tokens.danger));
            }
        }
    });
    quit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str) -> Release {
        Release { version: version.into(), url: "https://github.com/x".into(), sha256: "0".repeat(64) }
    }

    #[test]
    fn only_newer_releases_are_offered() {
        assert_eq!(compare(release("999.0.0")), UpdateState::Available(release("999.0.0")));
        assert_eq!(compare(release(CURRENT)), UpdateState::UpToDate);
        assert_eq!(compare(release("0.0.1")), UpdateState::UpToDate);
    }

    #[test]
    fn first_run_happens_once_and_only_when_installed() {
        let tmp = std::env::temp_dir().join(format!("shero-first-run-{}", std::process::id()));
        let (exe, data) = (tmp.join("exe"), tmp.join("data"));
        std::fs::create_dir_all(&exe).unwrap();
        assert!(!take_first_run(&exe, &data), "zip kopyasında codec kurulumu başlamamalı");
        std::fs::write(exe.join("install.log.json"), "{}").unwrap();
        assert!(take_first_run(&exe, &data));
        assert!(!take_first_run(&exe, &data));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn found_version_is_reported_once() {
        let (tx, rx) = mpsc::channel();
        let mut ctrl = UpdateController { state: UpdateState::Checking, events: Some(rx) };
        tx.send(UpdateState::Available(release("9.9"))).unwrap();
        assert_eq!(ctrl.poll().as_deref(), Some("9.9"));
        assert_eq!(ctrl.poll(), None);
        assert!(!ctrl.is_busy());
    }
}
