//! Eklentiler paneli: Wasm eklentileri (`plugin-wasm`) ve PotPlayer/KMPlayer
//! uyumluluk taraması (`plugin-legacy-bridge`). Tarama arka plan thread'inde çalışır.
//!
//! Wasm eklentileri iki kaynaktan yüklenir: kullanıcı dizini
//! (`%APPDATA%\SheroMediaPlayer\plugins`, kurulum/kaldırma buraya yapılır) ve exe yanındaki
//! `plugins\` (yerleşik, salt-okunur listelenir). `PluginManager` tek dizin desteklediği için
//! iki ayrı örnek tutulur; her birinin durum dosyası ayrıdır.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};
use plugin_legacy_bridge::client::HostSet;
use plugin_legacy_bridge::scan::{scan_directory, CompatStatus, ScanOptions, ScanReport};
use plugin_wasm::{PlayerHost, PluginManager, PluginStatus, SandboxConfig};

use crate::host_bridge::{BridgeHandle, UiHost};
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
    origin: &'static str,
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
            "Kullanıcı",
            true,
            config_dir.join(WASM_DIR_NAME),
            config_dir.join(WASM_STATE_FILE_NAME),
            Arc::new(Mutex::new(UiHost::new(bridge.clone()))),
        );
        if let Some(dir) = exe_dir.map(|d| d.join(WASM_DIR_NAME)).filter(|d| d.is_dir()) {
            ctrl.add_slot(
                "Yerleşik",
                false,
                dir,
                config_dir.join(BUNDLED_STATE_FILE_NAME),
                Arc::new(Mutex::new(UiHost::new(bridge))),
            );
        }
        ctrl
    }

    fn add_slot(&mut self, origin: &'static str, writable: bool, dir: PathBuf, state: PathBuf, host: Arc<Mutex<dyn PlayerHost>>) {
        match PluginManager::new(dir.clone(), state, host, SandboxConfig::default()) {
            Ok(mut manager) => {
                for (id, err) in manager.load_enabled(now_millis()) {
                    self.messages.push(format!("{origin} eklentisi '{id}' yüklenemedi: {err}"));
                }
                self.slots.push(Slot { origin, writable, manager });
            }
            Err(e) => self.messages.push(format!("{origin} eklenti motoru başlatılamadı ({}): {e}", dir.display())),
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
                self.messages.push(format!("'{id}' zamanlayıcı hatası: {err}"));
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
                self.messages.push(format!("'{id}' kısayol hatası: {err}"));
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
                Ok(id) => self.messages.push(format!("'{id}' eklentisi kuruldu")),
                Err(e) => self.messages.push(format!("Kurulum başarısız: {e}")),
            },
            None => self.messages.push("Kullanıcı eklenti dizini kullanılamıyor".into()),
        }
    }

    fn uninstall(&mut self, slot_index: usize, id: &str) {
        if let Some(slot) = self.slots.get_mut(slot_index) {
            match slot.manager.uninstall(id) {
                Ok(()) => self.messages.push(format!("'{id}' kaldırıldı")),
                Err(e) => self.messages.push(format!("Kaldırma başarısız: {e}")),
            }
        }
    }

    fn set_enabled(&mut self, slot_index: usize, id: &str, enabled: bool) {
        let now = now_millis();
        if let Some(slot) = self.slots.get_mut(slot_index) {
            if let Err(e) = slot.manager.set_enabled(id, enabled, now) {
                self.messages.push(format!("'{id}' etkinleştirme hatası: {e}"));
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
            self.legacy_error = Some(format!("Tarama başlatılamadı: {e}"));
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
        CompatStatus::Supported => ("Destekleniyor", true),
        CompatStatus::Partial => ("Kısmi destek", false),
        CompatStatus::Unsupported => ("Desteklenmiyor", false),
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
        ui.label(RichText::new("Wasm eklentileri").strong().color(tokens.text_primary));
        if ui.button("Eklenti yükle…").on_hover_text("Eklenti klasörünü (plugin.toml içeren) seçin").clicked() {
            if let Some(dir) = rfd::FileDialog::new().set_title("Eklenti klasörü seç").pick_folder() {
                ctrl.install_dialog_source = Some(dir);
            }
        }
    });
    if let Some(source) = ctrl.install_dialog_source.clone() {
        ui.label(RichText::new(format!("Kurulsun mu? {}", source.display())).color(tokens.warning));
        ui.horizontal(|ui| {
            if ui.button("Kur").clicked() {
                ctrl.install_from(&source);
                ctrl.install_dialog_source = None;
            }
            if ui.button("Vazgeç").clicked() {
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
                if ui.checkbox(&mut enabled, "").on_hover_text("Etkin / devre dışı").changed() {
                    toggles.push((slot_index, p.id.clone(), enabled));
                }
                ui.label(RichText::new(format!("{} {}", p.name, p.version)).strong().color(tokens.text_primary));
                ui.label(RichText::new(format!("[{}]", slot.origin)).small().color(tokens.text_secondary));
                let perms: Vec<String> = p.permissions.iter().map(|perm| format!("{perm:?}")).collect();
                if !perms.is_empty() {
                    ui.label(RichText::new(format!("İzinler: {}", perms.join(", "))).small().color(tokens.text_secondary));
                }
                match &p.status {
                    PluginStatus::Loaded => ui.label(RichText::new("Çalışıyor").color(tokens.success)),
                    PluginStatus::Disabled => ui.label(RichText::new("Devre dışı").color(tokens.text_secondary)),
                    PluginStatus::Error(e) => ui.label(RichText::new(format!("Hata: {e}")).color(tokens.danger)),
                };
                if slot.writable && ui.small_button("Kaldır").clicked() {
                    uninstall_request = Some((slot_index, p.id.clone()));
                }
            });
            if !p.description.is_empty() {
                ui.label(RichText::new(p.description.clone()).small().color(tokens.text_secondary));
            }
        }
        for d in &report.discovery_errors {
            any = true;
            ui.label(RichText::new(format!("Atlandı {}: {}", d.dir.display(), d.message)).small().color(tokens.warning));
        }
    }
    if !any {
        ui.label(RichText::new("Eklenti bulunamadı. Eklenti klasörünü 'Eklenti yükle' ile ekleyin.").color(tokens.text_secondary));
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
        egui::Window::new("Eklentiyi kaldır")
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                ui.label(format!("'{id}' eklentisi ve dosyaları silinecek. Devam edilsin mi?"));
                ui.horizontal(|ui| {
                    if ui.button("Kaldır").clicked() {
                        decided = Some(true);
                    }
                    if ui.button("Vazgeç").clicked() {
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
    ui.label(RichText::new("PotPlayer / KMPlayer uyumluluk taraması").strong().color(tokens.text_primary));
    ui.horizontal(|ui| {
        if ui.add_enabled(!ctrl.legacy_busy, egui::Button::new("Klasör seç ve tara…")).clicked() {
            if let Some(dir) = rfd::FileDialog::new().set_title("Eklenti klasörü seç").pick_folder() {
                ctrl.start_legacy_scan(dir);
            }
        }
        ui.checkbox(&mut ctrl.legacy_recursive, "Alt klasörler dahil");
        if ctrl.legacy_busy {
            ui.spinner();
            ui.label(RichText::new("Taranıyor…").color(tokens.text_secondary));
        }
    });
    if let Some(e) = ctrl.legacy_error.clone() {
        ui.label(RichText::new(e).color(tokens.danger));
    }
    if let Some(report) = ctrl.legacy_report.as_ref() {
        ui.label(format!(
            "Desteklenen: {} · Kısmi: {} · Desteklenmeyen: {}",
            report.summary.supported, report.summary.partial, report.summary.unsupported
        ));
        if ui.button("Raporu JSON olarak kaydet…").clicked() {
            if let Some(path) = rfd::FileDialog::new().set_file_name("uyumluluk-raporu.json").save_file() {
                if let Err(e) = report.write_json(&path) {
                    ctrl.legacy_error = Some(format!("Rapor yazılamadı: {e}"));
                }
            }
        }
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            egui::Grid::new("legacy_report_grid").num_columns(4).striped(true).show(ui, |ui| {
                ui.label(RichText::new("Dosya").strong().color(tokens.text_primary));
                ui.label(RichText::new("Durum").strong().color(tokens.text_primary));
                ui.label(RichText::new("Mimari").strong().color(tokens.text_primary));
                ui.label(RichText::new("Açıklama").strong().color(tokens.text_primary));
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
