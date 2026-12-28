//! Codec Yöneticisi: `codec-manager` durumunu UI'ya bağlar.
//!
//! Tek bileşen (`show_panel`) hem Ayarlar > Codecler sekmesinde hem de bağımsız
//! pencerede çizilir; ikisi de aynı [`CodecController`] örneğini paylaşır.
//! Tarama, kataloğu internetten okuma ve kurulum arka plandaki tokio runtime'ında çalışır; UI
//! thread'i yalnızca olay kanallarını boşaltır.
//! Kurulum yalnızca kullanıcı seçim yapıp onay penceresinde onayladığında başlar.

use i18n::{tr, trf};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use codec_manager::{
    build_http_client, built_in_catalog, compare_versions, filters, latest_catalog, remove_blocking, CancelToken, CodecEntry, CodecManagerState,
    CodecProgress, ComponentKind, ComponentReport, InstallOutcome, InstallState,
};
use eframe::egui::{self, RichText};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::icons::Icon;
use crate::theme::ThemeTokens;

enum Event {
    Scanned { components: Result<Vec<ComponentReport>, String>, entries: Vec<CodecEntry>, bundled: BTreeSet<String>, online: bool },
    InstallDone(Vec<(String, InstallOutcome)>),
    Removed(String, InstallOutcome),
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
    pub selected: BTreeSet<String>,
    pub outcomes: BTreeMap<String, InstallOutcome>,
    pub progress: BTreeMap<String, RowProgress>,
    pub scanned: bool,
    /// Kurulum dosyası uygulamayla birlikte gelen codec'ler (internet gerekmez).
    pub bundled: BTreeSet<String>,
    /// Bu uygulamanın kurduğu filtreler ve sürümleri.
    pub managed: BTreeMap<String, String>,
    /// Son sürümler internetten okunabildi mi?
    pub online: bool,
    pub busy: bool,
    pub installing: bool,
    pub confirm_open: bool,
    /// Kurulumdan sonraki ilk açılış: tarama bitince eksikler sorulmadan kurulur.
    pub prepare_all: bool,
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
            selected: BTreeSet::new(),
            outcomes: BTreeMap::new(),
            progress: BTreeMap::new(),
            scanned: false,
            bundled: BTreeSet::new(),
            managed: BTreeMap::new(),
            online: false,
            busy: false,
            installing: false,
            confirm_open: false,
            prepare_all: false,
            message: None,
        }
    }

    /// Bilgisayarı tarar ve codec'lerin son sürümlerini internetten okur.
    pub fn start_scan(&mut self) {
        if self.busy || self.installing {
            return;
        }
        self.busy = true;
        let state = self.state.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let (manifest, online) = match build_http_client() {
                Ok(client) => latest_catalog(&client).await,
                Err(_) => (built_in_catalog(), false),
            };
            let entries = manifest.entries.clone();
            let scan = tokio::task::spawn_blocking(move || {
                let mut guard = state.blocking_lock();
                let bundled = manifest.entries.iter().filter(|e| guard.bundled_file(e).is_some()).map(|e| e.id.clone()).collect();
                guard.manifest = Some(manifest);
                (guard.scan().map(|_| guard.components.clone()).map_err(|e| e.to_string()), bundled)
            });
            let (components, bundled) = scan.await.unwrap_or_else(|e| (Err(e.to_string()), BTreeSet::new()));
            let _ = tx.send(Event::Scanned { components, entries, bundled, online });
        });
    }

    fn component(&self, id: &str) -> Option<&ComponentReport> {
        let kind = match id {
            "lav-filters" => ComponentKind::LavFilters,
            "mpc-video-renderer" => ComponentKind::MpcVideoRenderer,
            "xy-vsfilter" => ComponentKind::VsFilter,
            _ => return None,
        };
        self.components.iter().find(|c| c.kind == kind)
    }

    fn status(&self, entry: &CodecEntry) -> Status {
        let found = self.component(&entry.id).filter(|c| c.state == InstallState::Installed);
        let version = self.managed.get(&entry.id).or_else(|| found.and_then(|c| c.version.as_ref()));
        match version {
            Some(v) if compare_versions(v, &entry.version).is_lt() => Status::Outdated(v.clone()),
            Some(_) => Status::Installed,
            None if found.is_some() => Status::Installed,
            None => Status::Missing,
        }
    }

    /// Bu uygulamanın kurduğu bir filtreyi arka planda kaldırır.
    pub fn start_remove(&mut self, id: String) {
        if self.busy || self.installing {
            return;
        }
        self.busy = true;
        let tx = self.tx.clone();
        self.rt.spawn_blocking(move || {
            let outcome = remove_blocking(&id);
            let _ = tx.send(Event::Removed(id, outcome));
        });
    }

    /// Eksik ve güncellenebilir codec'leri seçer.
    pub fn select_all(&mut self) {
        self.selected = self
            .entries
            .iter()
            .filter(|e| self.status(e) != Status::Installed)
            .map(|e| e.id.clone())
            .collect();
    }

    /// Önerilenlerden eksik ya da eski olanlar.
    pub fn missing_recommended(&self) -> BTreeSet<String> {
        let wanted = self.entries.iter().filter(|e| RECOMMENDED.contains(&e.id.as_str()) && self.status(e) != Status::Installed);
        wanted.map(|e| e.id.clone()).collect()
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
                Event::Scanned { components, entries, bundled, online } => {
                    self.busy = false;
                    self.scanned = true;
                    self.online = online;
                    self.managed = entries.iter().filter_map(|e| Some((e.id.clone(), filters::installed_version(&e.id)?))).collect();
                    self.entries = entries;
                    self.bundled = bundled;
                    match components {
                        Ok(components) => self.components = components,
                        Err(e) => self.message = Some(trf!("Tarama yapılamadı: {e}", "Scan failed: {e}")),
                    }
                    let installed: Vec<String> =
                        self.entries.iter().filter(|e| self.status(e) == Status::Installed).map(|e| e.id.clone()).collect();
                    self.selected.retain(|id| !installed.contains(id));
                    if std::mem::take(&mut self.prepare_all) {
                        self.select_all();
                        self.start_install();
                    }
                }
                Event::Removed(id, outcome) => {
                    self.busy = false;
                    self.message = match &outcome {
                        InstallOutcome::Installed { .. } => None,
                        InstallOutcome::ElevationDeclined => Some(tr("Yönetici onayı verilmedi; kaldırılmadı.", "Administrator approval was not given; nothing was removed.").into()),
                        other => Some(outcome_label(other).0),
                    };
                    self.outcomes.remove(&id);
                    self.start_scan();
                }
                Event::InstallDone(results) => {
                    self.installing = false;
                    self.cancel = None;
                    for (id, outcome) in results {
                        self.outcomes.insert(id, outcome);
                    }
                    self.progress.clear();
                    // Yeni kurulanlar listede "Yüklü" görünsün.
                    self.start_scan();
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
}

/// Listedeki bir codec'in bu bilgisayardaki durumu.
#[derive(Debug, Clone, PartialEq)]
enum Status {
    Missing,
    /// Yüklü ama eski; içindeki değer yüklü sürümdür.
    Outdated(String),
    Installed,
}

fn description(id: &str) -> &'static str {
    match id {
        "lav-filters" => tr("Neredeyse tüm video ve ses biçimlerini açan codec paketi (H.264, HEVC, AV1, AC3, DTS…).", "Codec pack that opens nearly all video and audio formats (H.264, HEVC, AV1, AC3, DTS…)."),
        "mpc-video-renderer" => tr("MPC-HC ve MPC-BE için güncel görüntü işleyici; HDR destekler.", "Modern video renderer for MPC-HC and MPC-BE, with HDR support."),
        "xy-vsfilter" => tr("Diğer oynatıcılarda ASS, SSA ve SRT altyazıları gösterir (DirectVobSub).", "Shows ASS, SSA and SRT subtitles in other players (DirectVobSub)."),
        _ => "",
    }
}

/// K-Lite'ın önerdiği "Standard" paketindeki bileşenlerden listemizde olanlar.
const RECOMMENDED: &[&str] = &["lav-filters", "mpc-video-renderer", "xy-vsfilter"];

/// LAV Filters'ın çözdüğü görüntü codec'leri (kaynağındaki `LAVVideoCodec` listesi, 0.83).
const LAV_VIDEO: &[&str] = &[
    "H.264/AVC", "H.264 MVC (3D)", "H.265/HEVC", "H.266/VVC", "AV1", "VP9", "VP8", "VP7", "VP6", "VP4", "MPEG-1", "MPEG-2",
    "MPEG-4 (DivX, Xvid)", "MS-MPEG-4", "VC-1", "WMV3", "WMV1/2", "Theora", "MJPEG", "JPEG 2000", "ProRes", "DNxHD", "CineForm HD",
    "DV", "Dirac", "APV", "FFV1", "HuffYUV", "Lagarith", "Ut Video", "MagicYUV", "v210", "LOCO", "Snow", "FLV1", "Sorenson (SVQ)",
    "H.261", "H.263", "RealVideo 1/2", "RealVideo 3/4", "Indeo", "Cinepak", "TrueMotion", "Bink", "Smacker", "THP", "FLIC",
    "QuickTime RLE", "QuickTime RPZA", "8BPS", "QPEG", "MS RLE", "MS Video 1", "TechSmith (TSCC)", "CamStudio", "Fraps",
    "GoToMeeting", "FIC", "VMware (VMNC)", "ZMBV", "ZLIB", "ATI VCR1", "PNG", "ICOD",
];
/// LAV Filters'ın çözdüğü ses codec'leri (`LAVAudioCodec` listesi, 0.83).
const LAV_AUDIO: &[&str] = &[
    "AAC", "AC3", "E-AC3", "DTS", "TrueHD", "MP3", "MP2", "FLAC", "ALAC", "Opus", "Vorbis", "WavPack", "TTA", "TAK", "LPCM", "PCM",
    "MS PCM", "ADPCM", "WMA 1/2", "WMA Pro", "WMA Lossless", "RealAudio", "Cook", "ATRAC", "AMR", "Nellymoser", "Truespeech", "IMC",
];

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

/// Codec Yöneticisi görünümü: tarama, seçim, onay, ilerleme ve sonuçlar.
pub fn show_panel(ui: &mut egui::Ui, tokens: &ThemeTokens, ctrl: &mut CodecController) {
    ctrl.poll();
    // Ekran ilk açıldığında kendiliğinden tarar (testlerde ağa çıkılmaz).
    if !ctrl.scanned && !cfg!(test) {
        ctrl.start_scan();
    }
    if ctrl.is_busy() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    let idle = !ctrl.is_busy();

    ui.add_space(4.0);
    ui.label(
        RichText::new(tr(
            "Shero kendi codec'leriyle gelir, oynatmak için bunlara ihtiyaç duymaz. Bunlar bilgisayardaki diğer oynatıcılar içindir.",
            "Shero has its own codecs and does not need these for playback. They are for other players on this computer.",
        ))
        .color(tokens.text_secondary),
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(idle, egui::Button::new(Icon::Scan.with(ui, tr("Yeniden tara", "Scan again")))).clicked() {
            ctrl.message = None;
            ctrl.start_scan();
        }
        let recommended = ctrl.missing_recommended();
        if ui
            .add_enabled(idle && ctrl.scanned && !recommended.is_empty(), egui::Button::new(Icon::Install.with(ui, tr("Önerilenleri kur", "Install recommended"))))
            .on_hover_text(tr("K-Lite'ın önerdiği Standard paketindeki bileşenleri seçer ve kurulumu başlatır.", "Selects the components in K-Lite's recommended Standard pack and starts the installation."))
            .clicked()
        {
            ctrl.selected = recommended;
            ctrl.confirm_open = true;
        }
        let any_missing = ctrl.entries.iter().any(|e| ctrl.status(e) != Status::Installed);
        if ui.add_enabled(idle && ctrl.scanned && any_missing, egui::Button::new(tr("Tümünü seç", "Select all"))).clicked() {
            ctrl.select_all();
        }
        if ui.add_enabled(idle && !ctrl.selected.is_empty(), egui::Button::new(tr("Seçimi kaldır", "Clear selection"))).clicked() {
            ctrl.selected.clear();
        }
        if ctrl.busy {
            ui.spinner();
            ui.label(RichText::new(tr("Taranıyor…", "Scanning…")).color(tokens.text_secondary));
        }
    });
    if ctrl.installing {
        ui.label(RichText::new(tr("Codec'ler hazırlanıyor. Windows bir kez yönetici onayı isteyecek.", "Preparing codecs. Windows will ask for administrator approval once.")).color(tokens.accent));
    } else if !ctrl.entries.is_empty() && ctrl.entries.iter().all(|e| ctrl.status(e) == Status::Installed) {
        ui.label(RichText::new(tr("Bütün codec'ler hazır.", "All codecs are ready.")).color(tokens.success));
    }
    if let Some(msg) = &ctrl.message {
        ui.label(RichText::new(msg).color(tokens.danger));
    }
    if ctrl.scanned && !ctrl.online && !ctrl.busy {
        ui.label(RichText::new(tr("Son sürümler internetten okunamadı; bilinen sürümler gösteriliyor.", "Could not read the latest versions online; showing known versions.")).small().color(tokens.warning));
    }
    ui.separator();

    for entry in ctrl.entries.clone() {
        let status = ctrl.status(&entry);
        ui.horizontal(|ui| {
            let mut checked = ctrl.selected.contains(&entry.id);
            let title = RichText::new(format!("{} {}", entry.name, entry.version)).strong().color(tokens.text_primary);
            let enabled = idle && status != Status::Installed;
            if ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, title)).changed() {
                if checked {
                    ctrl.selected.insert(entry.id.clone());
                } else {
                    ctrl.selected.remove(&entry.id);
                }
            }
            let (text, color) = match &status {
                Status::Missing => (tr("Yüklü değil", "Not installed").to_string(), tokens.text_secondary),
                Status::Outdated(v) => (trf!("Güncelleme var (yüklü: {v})", "Update available (installed: {v})"), tokens.warning),
                Status::Installed => (tr("Yüklü", "Installed").to_string(), tokens.success),
            };
            ui.label(RichText::new(text).color(color));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ctrl.managed.contains_key(&entry.id) && ui.add_enabled(idle, egui::Button::new(Icon::Delete.with(ui, tr("Kaldır", "Remove")))).clicked() {
                    ctrl.start_remove(entry.id.clone());
                }
            });
        });
        ui.indent(&entry.id, |ui| {
            ui.label(RichText::new(description(&entry.id)).color(tokens.text_secondary));
            let mut notes = Vec::new();
            if status != Status::Installed {
                if RECOMMENDED.contains(&entry.id.as_str()) {
                    notes.push(tr("Önerilir", "Recommended"));
                }
                notes.push(if ctrl.bundled.contains(&entry.id) { tr("pakette hazır", "included") } else { tr("internetten indirilir", "downloaded online") });
            }
            if !notes.is_empty() {
                ui.label(RichText::new(notes.join(", ")).small().color(tokens.text_secondary));
            }
            if entry.id == "lav-filters" {
                let title = trf!("İçindeki codec'ler: {} video, {} ses", "Codecs inside: {} video, {} audio", LAV_VIDEO.len(), LAV_AUDIO.len());
                egui::CollapsingHeader::new(RichText::new(title).color(tokens.accent)).id_salt("lav_codecs").show(ui, |ui| {
                    for (label, names) in [(tr("Video", "Video"), LAV_VIDEO), (tr("Ses", "Audio"), LAV_AUDIO)] {
                        ui.label(RichText::new(label).strong().color(tokens.text_primary));
                        ui.label(RichText::new(names.join(" · ")).color(tokens.text_secondary));
                    }
                });
            }
            if let Some(p) = ctrl.progress.get(&entry.id) {
                let fraction = match p.total {
                    Some(t) if t > 0 => (p.downloaded as f32 / t as f32).clamp(0.0, 1.0),
                    _ => 0.0,
                };
                ui.add(egui::ProgressBar::new(fraction).text(format!("{} — {}", p.stage, human_bytes(p.downloaded))).desired_width(360.0));
            } else if let Some(outcome) = ctrl.outcomes.get(&entry.id) {
                let (text, is_error) = outcome_label(outcome);
                ui.label(RichText::new(text).color(if is_error { tokens.danger } else { tokens.success }));
            }
        });
        ui.add_space(12.0);
    }

    ui.separator();
    ui.horizontal(|ui| {
        let label = trf!("Seçilenleri kur ({})", "Install selected ({})", ctrl.selected.len());
        if ui.add_enabled(idle && !ctrl.selected.is_empty(), egui::Button::new(Icon::Install.with(ui, label))).clicked() {
            ctrl.confirm_open = true;
        }
        if ctrl.installing && ui.button(tr("İptal", "Cancel")).clicked() {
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
            ui.label(tr("Bu codec'ler kurulacak. Pakette olmayanlar resmi GitHub sayfasından indirilir:", "These codecs will be installed. Those not included are downloaded from their official GitHub pages:"));
            for id in &ctrl.selected {
                if let Some(entry) = ctrl.entries.iter().find(|e| &e.id == id) {
                    ui.label(format!("• {} {}", entry.name, entry.version)).on_hover_text(&entry.download_url);
                }
            }
            ui.label(RichText::new(tr("Windows, kurulum için yönetici onayı isteyebilir.", "Windows may ask for administrator approval.")).color(tokens.warning));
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

pub(crate) fn human_bytes(n: u64) -> String {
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
    fn select_all_takes_missing_and_outdated_only() {
        let mut ctrl = CodecController::new(std::env::temp_dir());
        ctrl.entries = built_in_catalog().entries;
        ctrl.select_all();
        assert_eq!(ctrl.selected.len(), 3);

        let mut report = |version: &str| {
            ctrl.components = vec![ComponentReport {
                kind: ComponentKind::LavFilters,
                state: InstallState::Installed,
                version: Some(version.into()),
                matched_names: vec![],
                locations: vec![],
            }];
            ctrl.select_all();
            assert_eq!(ctrl.missing_recommended(), ctrl.selected, "üç codec de önerilenlerde");
            ctrl.selected.len()
        };
        assert_eq!(report("0.79"), 3);
        assert_eq!(report("99.0"), 2, "güncel LAV seçilmemeli");
    }

    #[test]
    fn every_listed_codec_is_known_to_the_scanner() {
        let mut ctrl = CodecController::new(std::env::temp_dir());
        ctrl.components = ComponentKind::ALL
            .iter()
            .map(|kind| ComponentReport { kind: *kind, state: InstallState::NotInstalled, version: None, matched_names: vec![], locations: vec![] })
            .collect();
        for entry in built_in_catalog().entries {
            assert!(ctrl.component(&entry.id).is_some() && !description(&entry.id).is_empty(), "{}", entry.id);
        }
    }

    #[test]
    fn human_bytes_formats_units() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(2048), "2.0 KB");
    }
}
