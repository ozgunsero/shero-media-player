//! Eklentiler paneli: Wasm eklentileri (`plugin-wasm`) ve PotPlayer/KMPlayer
//! uyumluluk taraması (`plugin-legacy-bridge`). Tarama arka plan thread'inde çalışır.
//!
//! Wasm eklentileri iki kaynaktan yüklenir: kullanıcı dizini
//! (`%APPDATA%\SheroMediaPlayer\plugins`, kurulum/kaldırma buraya yapılır) ve exe yanındaki
//! `plugins\` (yerleşik, salt-okunur listelenir). `PluginManager` tek dizin desteklediği için
//! iki ayrı örnek tutulur; her birinin durum dosyası ayrıdır.

use i18n::{tr, trf, Text};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};
use plugin_legacy_bridge::client::HostSet;
use plugin_legacy_bridge::scan::{scan_directory, CompatStatus, ScanOptions, ScanReport};
use plugin_wasm::{PlayerHost, PluginManager, PluginStatus, SandboxConfig};

use crate::host_bridge::{BridgeHandle, UiHost};
use crate::icons::Icon;
use crate::theme::ThemeTokens;

pub const WASM_DIR_NAME: &str = "plugins";
pub const WASM_STATE_FILE_NAME: &str = "plugins_state.json";
pub const BUNDLED_STATE_FILE_NAME: &str = "plugins_state_bundled.json";

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

struct Slot {
    origin: Text,
    /// Yalnızca kullanıcı dizini değiştirilebilir (kurulum/kaldırma).
    writable: bool,
    manager: PluginManager,
}

pub struct PluginsController {
    slots: Vec<Slot>,
    pub messages: Vec<String>,
    pending_uninstall: Option<(usize, String)>,
    install_dialog_source: Option<PathBuf>,
    last_tick: Option<Instant>,
    running: bool,

    pub legacy_recursive: bool,
    pub legacy_report: Option<ScanReport>,
    pub legacy_error: Option<String>,
    pub legacy_busy: bool,
    legacy_rx: Option<Receiver<Result<ScanReport, String>>>,
    legacy_host_dir: Option<PathBuf>,
}

impl PluginsController {
    /// `config_dir`: `%APPDATA%\SheroMediaPlayer`. `bridge`: oynatıcı köprü tamponu.
    pub fn new(config_dir: &Path, bridge: BridgeHandle) -> Self {
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let mut ctrl = Self {
            slots: Vec::new(),
            messages: Vec::new(),
            pending_uninstall: None,
            install_dialog_source: None,
            last_tick: None,
            running: false,
            legacy_recursive: false,
            legacy_report: None,
            legacy_error: None,
            legacy_busy: false,
            legacy_rx: None,
            legacy_host_dir: exe_dir.clone(),
        };
        ctrl.add_slot(
            Text("Kullanıcı", "User"),
            true,
            config_dir.join(WASM_DIR_NAME),
            config_dir.join(WASM_STATE_FILE_NAME),
            Arc::new(Mutex::new(UiHost::new(bridge.clone()))),
        );
        if let Some(dir) = exe_dir.map(|d| d.join(WASM_DIR_NAME)).filter(|d| d.is_dir()) {
            ctrl.add_slot(
                Text("Yerleşik", "Built-in"),
                false,
                dir,
                config_dir.join(BUNDLED_STATE_FILE_NAME),
                Arc::new(Mutex::new(UiHost::new(bridge))),
            );
        }
        ctrl
    }

    fn add_slot(&mut self, origin: Text, writable: bool, dir: PathBuf, state: PathBuf, host: Arc<Mutex<dyn PlayerHost>>) {
        match PluginManager::new(dir.clone(), state, host, SandboxConfig::default()) {
            Ok(mut manager) => {
                for (id, err) in manager.load_enabled(now_millis()) {
                    self.messages.push(trf!("{} eklentisi '{id}' yüklenemedi: {err}", "{} plugin '{id}' could not be loaded: {err}", origin.get()));
                }
                self.slots.push(Slot { origin, writable, manager });
            }
            Err(e) => self.messages.push(trf!("{} eklenti motoru başlatılamadı ({}): {e}", "{} plugin engine could not start ({}): {e}", origin.get(), dir.display())),
        }
    }

    /// Zamanlayıcıları işletir (en fazla 4 Hz). Hata veren eklentiler mesaj listesine eklenir.
    pub fn tick(&mut self) {
        if self.last_tick.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        self.last_tick = Some(Instant::now());
        let now = now_millis();
        let mut running = false;
        for slot in &mut self.slots {
            for (id, err) in slot.manager.tick(now) {
                self.messages.push(trf!("'{id}' zamanlayıcı hatası: {err}", "'{id}' timer error: {err}"));
            }
            running |= slot.manager.scan().plugins.iter().any(|p| p.status == PluginStatus::Loaded);
        }
        self.running = running;
    }

    /// Çalışan eklenti var mı? (`tick` tarafından güncellenir)
    pub fn has_running_plugins(&self) -> bool {
        self.running
    }

    /// Basılan tuşu (ör. "F5") kayıtlı eklenti kısayollarına iletir.
    pub fn dispatch_key(&mut self, key: &str) {
        let now = now_millis();
        for slot in &mut self.slots {
            for (id, err) in slot.manager.dispatch_shortcut(key, now) {
                self.messages.push(trf!("'{id}' kısayol hatası: {err}", "'{id}' shortcut error: {err}"));
            }
        }
    }

    fn user_slot_mut(&mut self) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.writable)
    }

    pub fn install_from(&mut self, source: &Path) {
        let now = now_millis();
        match self.user_slot_mut() {
            Some(slot) => match slot.manager.install(source, now) {
                Ok(id) => self.messages.push(trf!("'{id}' eklentisi kuruldu", "Plugin '{id}' installed")),
                Err(e) => self.messages.push(trf!("Kurulum başarısız: {e}", "Installation failed: {e}")),
            },
            None => self.messages.push(tr("Kullanıcı eklenti dizini kullanılamıyor", "The user plugin folder is unavailable").into()),
        }
    }

    fn uninstall(&mut self, slot_index: usize, id: &str) {
        if let Some(slot) = self.slots.get_mut(slot_index) {
            match slot.manager.uninstall(id) {
                Ok(()) => self.messages.push(trf!("'{id}' kaldırıldı", "'{id}' removed")),
                Err(e) => self.messages.push(trf!("Kaldırma başarısız: {e}", "Removal failed: {e}")),
            }
        }
    }

    fn set_enabled(&mut self, slot_index: usize, id: &str, enabled: bool) {
        let now = now_millis();
        if let Some(slot) = self.slots.get_mut(slot_index) {
            if let Err(e) = slot.manager.set_enabled(id, enabled, now) {
                self.messages.push(trf!("'{id}' etkinleştirme hatası: {e}", "Could not enable or disable '{id}': {e}"));
            }
        }
    }

    pub fn start_legacy_scan(&mut self, root: PathBuf) {
        if self.legacy_busy {
            return;
        }
        self.legacy_busy = true;
        self.legacy_error = None;
        let recursive = self.legacy_recursive;
        let host_dir = self.legacy_host_dir.clone();
        let (tx, rx) = mpsc::channel();
        self.legacy_rx = Some(rx);
        let spawned = std::thread::Builder::new().name("legacy-scan".into()).spawn(move || {
            let hosts = host_dir.and_then(|dir| HostSet::discover(&dir).ok()).unwrap_or_default();
            let opts = ScanOptions::detect(&hosts, recursive);
            let result = scan_directory(&root, &opts).map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
        if let Err(e) = spawned {
            self.legacy_busy = false;
            self.legacy_rx = None;
            self.legacy_error = Some(trf!("Tarama başlatılamadı: {e}", "Could not start the scan: {e}"));
        }
    }

    /// Arka plan taramasının sonucunu alır. Her karede çağrılabilir.
    pub fn poll(&mut self) {
        let Some(rx) = &self.legacy_rx else {
            return;
        };
        if let Ok(result) = rx.try_recv() {
            self.legacy_busy = false;
            self.legacy_rx = None;
            match result {
                Ok(report) => {
                    self.legacy_report = Some(report);
                    self.legacy_error = None;
                }
                Err(e) => self.legacy_error = Some(e),
            }
        }
    }
}

fn compat_label(status: CompatStatus) -> (&'static str, bool) {
    match status {
        CompatStatus::Supported => (tr("Destekleniyor", "Supported"), true),
        CompatStatus::Partial => (tr("Kısmi destek", "Partial support"), false),
        CompatStatus::Unsupported => (tr("Desteklenmiyor", "Not supported"), false),
    }
}

/// Eklentiler paneli.
pub fn show_panel(ui: &mut egui::Ui, tokens: &ThemeTokens, ctrl: &mut PluginsController) {
    ctrl.poll();
    if ctrl.legacy_busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    ui.add_space(4.0);

    // --- Wasm eklentileri ---
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Wasm eklentileri", "Wasm plugins")).strong().color(tokens.text_primary));
        if ui.button(Icon::Install.with(ui, tr("Eklenti yükle…", "Install plugin…"))).on_hover_text(tr("Eklenti klasörünü (plugin.toml içeren) seçin", "Choose the plugin folder (the one with plugin.toml)")).clicked() {
            if let Some(dir) = rfd::FileDialog::new().set_title(tr("Eklenti klasörü seç", "Choose the plugin folder")).pick_folder() {
                ctrl.install_dialog_source = Some(dir);
            }
        }
    });
    if let Some(source) = ctrl.install_dialog_source.clone() {
        ui.label(RichText::new(trf!("Kurulsun mu? {}", "Install this? {}", source.display())).color(tokens.warning));
        ui.horizontal(|ui| {
            if ui.button(tr("Kur", "Install")).clicked() {
                ctrl.install_from(&source);
                ctrl.install_dialog_source = None;
            }
            if ui.button(tr("Vazgeç", "Cancel")).clicked() {
                ctrl.install_dialog_source = None;
            }
        });
    }

    let mut toggles: Vec<(usize, String, bool)> = Vec::new();
    let mut uninstall_request: Option<(usize, String)> = None;
    let mut any = false;
    for (slot_index, slot) in ctrl.slots.iter().enumerate() {
        let report = slot.manager.scan();
        for p in &report.plugins {
            any = true;
            ui.horizontal(|ui| {
                let mut enabled = p.enabled;
                if ui.checkbox(&mut enabled, "").on_hover_text(tr("Etkin / devre dışı", "Enabled / disabled")).changed() {
                    toggles.push((slot_index, p.id.clone(), enabled));
                }
                ui.label(RichText::new(format!("{} {}", p.name, p.version)).strong().color(tokens.text_primary));
                ui.label(RichText::new(format!("[{}]", slot.origin.get())).small().color(tokens.text_secondary));
                let perms: Vec<String> = p.permissions.iter().map(|perm| format!("{perm:?}")).collect();
                if !perms.is_empty() {
                    ui.label(RichText::new(trf!("İzinler: {}", "Permissions: {}", perms.join(", "))).small().color(tokens.text_secondary));
                }
                match &p.status {
                    PluginStatus::Loaded => ui.label(RichText::new(tr("Çalışıyor", "Running")).color(tokens.success)),
                    PluginStatus::Disabled => ui.label(RichText::new(tr("Devre dışı", "Disabled")).color(tokens.text_secondary)),
                    PluginStatus::Error(e) => ui.label(RichText::new(trf!("Hata: {e}", "Error: {e}")).color(tokens.danger)),
                };
                if slot.writable && ui.small_button(Icon::Remove.with(ui, tr("Kaldır", "Remove"))).clicked() {
                    uninstall_request = Some((slot_index, p.id.clone()));
                }
            });
            if !p.description.is_empty() {
                ui.label(RichText::new(p.description.clone()).small().color(tokens.text_secondary));
            }
        }
        for d in &report.discovery_errors {
            any = true;
            ui.label(RichText::new(trf!("Atlandı {}: {}", "Skipped {}: {}", d.dir.display(), d.message)).small().color(tokens.warning));
        }
    }
    if !any {
        ui.label(RichText::new(tr("Eklenti bulunamadı. Eklenti klasörünü 'Eklenti yükle' ile ekleyin.", "No plugins found. Add a plugin folder with 'Install plugin'.")).color(tokens.text_secondary));
    }
    for (slot_index, id, enabled) in toggles {
        ctrl.set_enabled(slot_index, &id, enabled);
    }
    if let Some(req) = uninstall_request {
        ctrl.pending_uninstall = Some(req);
    }
    if let Some((slot_index, id)) = ctrl.pending_uninstall.clone() {
        let mut open = true;
        let mut decided = None;
        egui::Window::new(tr("Eklentiyi kaldır", "Remove plugin"))
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                ui.label(trf!("'{id}' eklentisi ve dosyaları silinecek. Devam edilsin mi?", "Plugin '{id}' and its files will be deleted. Continue?"));
                ui.horizontal(|ui| {
                    if ui.button(tr("Kaldır", "Remove")).clicked() {
                        decided = Some(true);
                    }
                    if ui.button(tr("Vazgeç", "Cancel")).clicked() {
                        decided = Some(false);
                    }
                });
            });
        match decided {
            Some(true) => {
                ctrl.uninstall(slot_index, &id);
                ctrl.pending_uninstall = None;
            }
            Some(false) => ctrl.pending_uninstall = None,
            None if !open => ctrl.pending_uninstall = None,
            None => {}
        }
    }
    for msg in ctrl.messages.iter().rev().take(6) {
        ui.label(RichText::new(msg.clone()).small().color(tokens.warning));
    }

    ui.add_space(12.0);
    ui.separator();

    // --- Uyumluluk taraması ---
    ui.label(RichText::new(tr("PotPlayer / KMPlayer uyumluluk taraması", "PotPlayer / KMPlayer compatibility scan")).strong().color(tokens.text_primary));
    ui.horizontal(|ui| {
        if ui.add_enabled(!ctrl.legacy_busy, egui::Button::new(Icon::Scan.with(ui, tr("Klasör seç ve tara…", "Choose a folder and scan…")))).clicked() {
            if let Some(dir) = rfd::FileDialog::new().set_title(tr("Eklenti klasörü seç", "Choose the plugin folder")).pick_folder() {
                ctrl.start_legacy_scan(dir);
            }
        }
        ui.checkbox(&mut ctrl.legacy_recursive, tr("Alt klasörler dahil", "Include subfolders"));
        if ctrl.legacy_busy {
            ui.spinner();
            ui.label(RichText::new(tr("Taranıyor…", "Scanning…")).color(tokens.text_secondary));
        }
    });
    if let Some(e) = ctrl.legacy_error.clone() {
        ui.label(RichText::new(e).color(tokens.danger));
    }
    if let Some(report) = ctrl.legacy_report.as_ref() {
        ui.label(trf!(
            "Desteklenen: {} · Kısmi: {} · Desteklenmeyen: {}", "Supported: {} · Partial: {} · Not supported: {}",
            report.summary.supported, report.summary.partial, report.summary.unsupported
        ));
        if ui.button(Icon::Save.with(ui, tr("Raporu JSON olarak kaydet…", "Save report as JSON…"))).clicked() {
            if let Some(path) = rfd::FileDialog::new().set_file_name(tr("uyumluluk-raporu.json", "compatibility-report.json")).save_file() {
                if let Err(e) = report.write_json(&path) {
                    ctrl.legacy_error = Some(trf!("Rapor yazılamadı: {e}", "Could not write the report: {e}"));
                }
            }
        }
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            egui::Grid::new("legacy_report_grid").num_columns(4).striped(true).show(ui, |ui| {
                ui.label(RichText::new(tr("Dosya", "File")).strong().color(tokens.text_primary));
                ui.label(RichText::new(tr("Durum", "Status")).strong().color(tokens.text_primary));
                ui.label(RichText::new(tr("Mimari", "Architecture")).strong().color(tokens.text_primary));
                ui.label(RichText::new(tr("Açıklama", "Description")).strong().color(tokens.text_primary));
                ui.end_row();
                for e in &report.entries {
                    ui.label(e.file_name.clone());
                    let (text, ok) = compat_label(e.status);
                    ui.label(RichText::new(text).color(if ok { tokens.success } else { tokens.warning }));
                    ui.label(e.arch.map(|a| a.label()).unwrap_or("-"));
                    ui.label(RichText::new(e.reason.clone()).small().color(tokens.text_secondary));
                    ui.end_row();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compat_labels_cover_all_statuses() {
        assert!(compat_label(CompatStatus::Supported).1);
        assert!(!compat_label(CompatStatus::Partial).1);
        assert!(!compat_label(CompatStatus::Unsupported).1);
    }
}
