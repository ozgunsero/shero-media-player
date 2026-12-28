//! Codec Yöneticisi: `codec-manager` durumunu UI'ya bağlar.
//!
//! Tek bileşen (`show_panel`) hem Ayarlar > Codecler sekmesinde hem de bağımsız
//! pencerede çizilir; ikisi de aynı [`CodecController`] örneğini paylaşır.
//! Tarama, manifest okuma ve kurulum arka plandaki tokio runtime'ında çalışır; UI
//! thread'i yalnızca olay kanallarını boşaltır.
//! Kurulum yalnızca kullanıcı seçim yapıp onay penceresinde onayladığında başlar.

use i18n::{tr, trf};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use codec_manager::{
    CancelToken, CodecEntry, CodecManagerState, CodecProgress, ComponentReport, InstallOutcome, InstallState,
    ManifestIssue,
};
use eframe::egui::{self, RichText};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::icons::Icon;
use crate::theme::ThemeTokens;

pub const MANIFEST_FILE_NAME: &str = "codecs_manifest.json";

enum Event {
    Scanned(Result<Vec<ComponentReport>, String>, Option<bool>),
    Manifest(Result<(Vec<CodecEntry>, Vec<ManifestIssue>), String>),
    InstallDone(Vec<(String, InstallOutcome)>),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub stage: String,
}

pub struct CodecController {
    rt: tokio::runtime::Runtime,
    state: Arc<tokio::sync::Mutex<CodecManagerState>>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    progress_tx: tokio::sync::mpsc::UnboundedSender<CodecProgress>,
    progress_rx: UnboundedReceiver<CodecProgress>,
    cancel: Option<CancelToken>,

    // UI'nın okuduğu anlık kopya (kurulum sırasında state kilitli kalır).
    pub components: Vec<ComponentReport>,
    pub entries: Vec<CodecEntry>,
    pub issues: Vec<ManifestIssue>,
    pub manifest_path: Option<PathBuf>,
    pub selected: BTreeSet<String>,
    pub outcomes: BTreeMap<String, InstallOutcome>,
    pub progress: BTreeMap<String, RowProgress>,
    pub elevated: Option<bool>,
    pub scanned: bool,
    pub busy: bool,
    pub installing: bool,
    pub confirm_open: bool,
    pub message: Option<String>,
}

impl CodecController {
    pub fn new(cache_dir: PathBuf) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("codec-worker")
            .build()
            .expect("tokio runtime oluşturulamadı");
        let (tx, rx) = mpsc::channel();
        let (progress_tx, progress_rx) = tokio::sync::mpsc::unbounded_channel();
        Self {
            rt,
            state: Arc::new(tokio::sync::Mutex::new(CodecManagerState::new(cache_dir))),
            tx,
            rx,
            progress_tx,
            progress_rx,
            cancel: None,
            components: Vec::new(),
            entries: Vec::new(),
            issues: Vec::new(),
            manifest_path: None,
            selected: BTreeSet::new(),
            outcomes: BTreeMap::new(),
            progress: BTreeMap::new(),
            elevated: None,
            scanned: false,
            busy: false,
            installing: false,
            confirm_open: false,
            message: None,
        }
    }

    /// Sistem taramasını arka planda başlatır.
    pub fn start_scan(&mut self) {
        if self.busy || self.installing {
            return;
        }
        self.busy = true;
        let state = self.state.clone();
        let tx = self.tx.clone();
        self.rt.spawn_blocking(move || {
            let mut guard = state.blocking_lock();
            let result = guard.scan().map(|_| guard.components.clone()).map_err(|e| e.to_string());
            let elevated = guard.elevated;
            drop(guard);
            let _ = tx.send(Event::Scanned(result, elevated));
        });
    }

    /// Manifest dosyasını arka planda yükler.
    pub fn load_manifest(&mut self, path: PathBuf) {
        if self.busy || self.installing {
            self.message = Some(tr("Meşgul: önce mevcut işlemin bitmesini bekleyin", "Busy: wait for the current operation to finish").into());
            return;
        }
        self.busy = true;
        self.manifest_path = Some(path.clone());
        let state = self.state.clone();
        let tx = self.tx.clone();
        self.rt.spawn_blocking(move || {
            let mut guard = state.blocking_lock();
            let result = guard
                .load_manifest(&path)
                .map(|_| {
                    let issues = guard.manifest.as_ref().map(|m| m.issues.clone()).unwrap_or_default();
                    (guard.entries().to_vec(), issues)
                })
                .map_err(|e| e.to_string());
            drop(guard);
            let _ = tx.send(Event::Manifest(result));
        });
    }

    /// Kullanıcı onayladıktan sonra seçili codec'leri kurar. Onaysız çağrılmamalıdır.
    pub fn start_install(&mut self) {
        self.confirm_open = false;
        if self.installing || self.busy {
            return;
        }
        let ids: Vec<String> = self.selected.iter().cloned().collect();
        if ids.is_empty() {
            return;
        }
        self.installing = true;
        self.progress.clear();
        self.outcomes.clear();
        let token = CancelToken::new();
        self.cancel = Some(token.clone());
        let state = self.state.clone();
        let progress_tx = self.progress_tx.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let mut guard = state.lock().await;
            let results = guard.install_selected(&ids, progress_tx, &token).await;
            drop(guard);
            let _ = tx.send(Event::InstallDone(results));
        });
    }

    pub fn cancel_install(&mut self) {
        if let Some(token) = &self.cancel {
            token.cancel();
        }
    }

    /// Bekleyen olayları UI thread'ine çeker. Her karede çağrılabilir.
    pub fn poll(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Scanned(result, elevated) => {
                    self.busy = false;
                    self.elevated = elevated;
                    self.scanned = true;
                    match result {
                        Ok(components) => {
                            self.components = components;
                            self.message = None;
                        }
                        Err(e) => self.message = Some(trf!("Tarama yapılamadı: {e}", "Scan failed: {e}")),
                    }
                }
                Event::Manifest(result) => {
                    self.busy = false;
                    match result {
                        Ok((entries, issues)) => {
                            self.selected.retain(|id| entries.iter().any(|e| &e.id == id));
                            self.entries = entries;
                            self.issues = issues;
                            self.message = None;
                        }
                        Err(e) => self.message = Some(trf!("Manifest yüklenemedi: {e}", "Could not load the manifest: {e}")),
                    }
                }
                Event::InstallDone(results) => {
                    self.installing = false;
                    self.cancel = None;
                    for (id, outcome) in results {
                        self.outcomes.insert(id, outcome);
                    }
                    self.progress.clear();
                    self.message = Some(tr("Kurulum işlemi tamamlandı", "Installation finished").into());
                }
            }
        }
        while let Ok(event) = self.progress_rx.try_recv() {
            match event {
                CodecProgress::Downloading { id, downloaded, total } => {
                    let row = self.progress.entry(id).or_default();
                    row.downloaded = downloaded;
                    row.total = total;
                    row.stage = tr("İndiriliyor", "Downloading").into();
                }
                CodecProgress::Verified { id } => {
                    self.progress.entry(id).or_default().stage = tr("SHA-256 doğrulandı", "SHA-256 verified").into();
                }
                CodecProgress::Installing { id } => {
                    self.progress.entry(id).or_default().stage = tr("Sessiz kurulum çalışıyor", "Silent installation running").into();
                }
                CodecProgress::Finished { id, outcome } => {
                    self.progress.remove(&id);
                    self.outcomes.insert(id, outcome);
                }
            }
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy || self.installing
    }

    /// Uygulama açılışında varsayılan manifest varsa yükler.
    pub fn autoload_default_manifest(&mut self, config_dir: &Path) {
        let path = config_dir.join(MANIFEST_FILE_NAME);
        if path.is_file() {
            self.load_manifest(path);
        }
    }
}

/// Sonucu kullanıcıya gösterilecek Türkçe metne çevirir.
pub fn outcome_label(outcome: &InstallOutcome) -> (String, bool) {
    match outcome {
        InstallOutcome::Installed { exit_code, reboot_required } => {
            let extra = if *reboot_required { tr(" — yeniden başlatma gerekli", " — restart required") } else { "" };
            (trf!("Kuruldu (kod {exit_code}){extra}", "Installed (code {exit_code}){extra}"), false)
        }
        InstallOutcome::NeedsElevation { message } => (
            trf!("Yönetici yetkisi gerekli: uygulamayı yönetici olarak yeniden başlatın. ({message})", "Administrator rights required: restart the app as administrator. ({message})"),
            true,
        ),
        InstallOutcome::ElevationDeclined => (tr("UAC isteği reddedildi; kurulum yapılmadı", "UAC request declined; nothing was installed").into(), true),
        InstallOutcome::Failed { exit_code, message } => {
            let code = exit_code.map(|c| trf!(" (kod {c})", " (code {c})")).unwrap_or_default();
            (trf!("Kurulum başarısız{code}: {message}", "Installation failed{code}: {message}"), true)
        }
        InstallOutcome::Skipped { reason } => (trf!("Atlandı: {reason}", "Skipped: {reason}"), false),
        InstallOutcome::DownloadFailed { message } => {
            if message.to_ascii_lowercase().contains("sha") {
                (trf!("SHA-256 uyuşmazlığı: dosya reddedildi ({message})", "SHA-256 mismatch: file rejected ({message})"), true)
            } else {
                (trf!("İndirme/doğrulama hatası: {message}", "Download or verification error: {message}"), true)
            }
        }
        InstallOutcome::Cancelled => (tr("İptal edildi", "Cancelled").into(), false),
    }
}

fn state_label(state: InstallState) -> (&'static str, bool) {
    match state {
        InstallState::Installed => (tr("Yüklü", "Installed"), true),
        InstallState::NotInstalled => (tr("Yüklü değil", "Not installed"), false),
        InstallState::Unknown => (tr("Bilinmiyor (erişim kısıtlı)", "Unknown (access restricted)"), false),
    }
}

/// Codec Yöneticisi görünümü: tarama, manifest, seçim, onay, ilerleme ve sonuçlar.
pub fn show_panel(ui: &mut egui::Ui, tokens: &ThemeTokens, ctrl: &mut CodecController) {
    ctrl.poll();
    if ctrl.is_busy() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(!ctrl.is_busy(), egui::Button::new(Icon::Scan.with(ui, tr("Sistemi tara", "Scan system")))).clicked() {
            ctrl.start_scan();
        }
        if ui.add_enabled(!ctrl.is_busy(), egui::Button::new(Icon::Import.with(ui, tr("Manifest yükle…", "Load manifest…")))).clicked() {
            if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).set_title(tr("codecs_manifest.json seç", "Choose codecs_manifest.json")).pick_file() {
                ctrl.load_manifest(path);
            }
        }
        if let Some(path) = &ctrl.manifest_path {
            ui.label(RichText::new(path.display().to_string()).small().color(tokens.text_secondary));
        }
        if ctrl.busy {
            ui.spinner();
        }
    });
    if let Some(msg) = &ctrl.message {
        ui.label(RichText::new(msg.clone()).color(tokens.text_secondary));
    }
    if ctrl.elevated == Some(false) {
        ui.label(
            RichText::new(tr("Uyarı: uygulama yönetici olarak çalışmıyor; bazı kurulumlar yetki gerektirebilir.", "Warning: the app is not running as administrator; some installers may need elevated rights."))
                .color(tokens.warning)
                .small(),
        );
    }
    ui.separator();

    // Sistem taraması sonuçları
    ui.label(RichText::new(tr("Sistem durumu", "System status")).strong().color(tokens.text_primary));
    if ctrl.components.is_empty() {
        let hint = if ctrl.scanned { tr("Bileşen bulunamadı.", "No components found.") } else { tr("Henüz taranmadı.", "Not scanned yet.") };
        ui.label(RichText::new(hint).color(tokens.text_secondary));
    } else {
        egui::Grid::new("codec_components").num_columns(3).striped(true).show(ui, |ui| {
            for c in &ctrl.components {
                ui.label(format!("{:?}", c.kind));
                let (text, ok) = state_label(c.state);
                ui.label(RichText::new(text).color(if ok { tokens.success } else { tokens.text_secondary }));
                ui.label(RichText::new(c.version.clone().unwrap_or_default()).color(tokens.text_secondary));
                ui.end_row();
            }
        });
    }
    ui.add_space(8.0);

    // Manifest girdileri
    ui.label(RichText::new(tr("Kurulabilir codec'ler", "Available codecs")).strong().color(tokens.text_primary));
    if ctrl.entries.is_empty() {
        ui.label(RichText::new(tr("Manifest yüklenmedi.", "No manifest loaded.")).color(tokens.text_secondary));
    }
    let installing = ctrl.installing;
    for entry in ctrl.entries.clone() {
        let downloadable = entry.is_downloadable();
        ui.horizontal(|ui| {
            let mut checked = ctrl.selected.contains(&entry.id);
            let resp = ui.add_enabled(!installing && downloadable, egui::Checkbox::new(&mut checked, ""));
            if resp.changed() {
                if checked {
                    ctrl.selected.insert(entry.id.clone());
                } else {
                    ctrl.selected.remove(&entry.id);
                }
            }
            ui.label(RichText::new(format!("{} {}", entry.name, entry.version)).strong().color(tokens.text_primary));
            if !downloadable {
                ui.label(
                    RichText::new(tr("Seçilemez: SHA-256 tanımlı değil; doğrulanamayan indirme reddedilir.", "Not selectable: no SHA-256 defined; downloads that cannot be verified are rejected."))
                        .small()
                        .color(tokens.danger),
                );
            }
        });
        if !entry.description.is_empty() {
            ui.label(RichText::new(entry.description.clone()).small().color(tokens.text_secondary));
        }
        if let Some(p) = ctrl.progress.get(&entry.id) {
            let fraction = match p.total {
                Some(t) if t > 0 => (p.downloaded as f32 / t as f32).clamp(0.0, 1.0),
                _ => 0.0,
            };
            ui.add(egui::ProgressBar::new(fraction).text(format!("{} — {}", p.stage, human_bytes(p.downloaded))).desired_width(360.0));
        } else if let Some(outcome) = ctrl.outcomes.get(&entry.id) {
            let (text, is_error) = outcome_label(outcome);
            ui.label(RichText::new(text).color(if is_error { tokens.danger } else { tokens.text_secondary }));
        }
        ui.add_space(4.0);
    }
    if !ctrl.issues.is_empty() {
        ui.label(RichText::new(trf!("{} manifest girdisi atlandı", "{} manifest entries skipped", ctrl.issues.len())).small().color(tokens.warning));
    }

    ui.separator();
    ui.horizontal(|ui| {
        let can_start = !installing && !ctrl.busy && !ctrl.selected.is_empty();
        if ui.add_enabled(can_start, egui::Button::new(Icon::Install.with(ui, trf!("Seçilenleri kur ({})", "Install selected ({})", ctrl.selected.len())))).clicked() {
            ctrl.confirm_open = true;
        }
        if installing && ui.button(tr("İptal", "Cancel")).clicked() {
            ctrl.cancel_install();
        }
    });

    confirm_dialog(ui.ctx(), tokens, ctrl);
}

fn confirm_dialog(ctx: &egui::Context, tokens: &ThemeTokens, ctrl: &mut CodecController) {
    if !ctrl.confirm_open {
        return;
    }
    let mut open = true;
    let mut approve = false;
    egui::Window::new(tr("Codec kurulumunu onaylayın", "Confirm codec installation"))
        .open(&mut open)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(tr("Aşağıdaki codec'ler indirilip doğrulanarak sessiz kurulacak:", "These codecs will be downloaded, verified and installed silently:"));
            for id in &ctrl.selected {
                if let Some(entry) = ctrl.entries.iter().find(|e| &e.id == id) {
                    ui.label(format!("• {} {} — {}", entry.name, entry.version, entry.download_url));
                }
            }
            ui.label(RichText::new(tr("Kurulum sistemde değişiklik yapar.", "Installation changes your system.")).color(tokens.warning));
            ui.horizontal(|ui| {
                if ui.button(tr("Onayla ve kur", "Confirm and install")).clicked() {
                    approve = true;
                }
                if ui.button(tr("İptal", "Cancel")).clicked() {
                    ctrl.confirm_open = false;
                }
            });
        });
    if !open {
        ctrl.confirm_open = false;
    }
    if approve {
        ctrl.start_install();
    }
}

fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha_mismatch_is_reported_distinctly() {
        let (text, err) = outcome_label(&InstallOutcome::DownloadFailed { message: "SHA-256 eşleşmedi".into() });
        assert!(err);
        assert!(text.contains("uyuşmazlığı"));
    }

    #[test]
    fn elevation_needs_user_action_message() {
        let (text, err) = outcome_label(&InstallOutcome::NeedsElevation { message: "x".into() });
        assert!(err);
        assert!(text.contains("yönetici"));
    }

    #[test]
    fn human_bytes_formats_units() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(2048), "2.0 KB");
    }
}
