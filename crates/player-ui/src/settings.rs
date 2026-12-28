//! Ayar Paneli (dashboard): sol kategori menüsü, sağ kart tabanlı içerik, üstte arama.
//! Her değişiklik `ShApp::save_if_changed` ile config.toml'a anında yazılır.

use std::collections::HashSet;

use eframe::egui::{self, RichText};

use crate::app::ShApp;
use crate::config::{self, UiConfig};
use crate::eq::{self, BAND_FREQUENCIES_HZ, GAIN_MAX_DB, GAIN_MIN_DB};
use crate::mpv_backend::eq_from_config;
use player_core::{Preset, PresetLibrary, RepeatMode};
use crate::playback::SPEED_STEPS;
use crate::settings_catalog::{self, Category};
use crate::shortcuts::{self, ACTIONS};
use crate::theme::{LetterboxMode, ThemeChoice, ThemeTokens};

/// (mpv değeri, etiket); sağ tuş menüsü de bu listeyi kullanır.
pub(crate) const HWDEC_OPTIONS: &[(&str, &str)] = &[
    ("auto-safe", "Otomatik (önerilen)"),
    ("auto-copy-safe", "Otomatik, kopyalamalı"),
    ("d3d11va", "D3D11VA"),
    ("nvdec", "NVDEC (NVIDIA)"),
    ("dxva2", "DXVA2"),
    ("no", "Kapalı (yazılım)"),
];
/// UTF-8 olmayan altyazılar için; UTF-8 ve UTF-16 (BOM) kendiliğinden tanınır.
pub(crate) const ENCODING_OPTIONS: &[(&str, &str)] = &[
    ("windows-1254", "Türkçe (windows-1254)"),
    ("windows-1252", "Batı Avrupa (windows-1252)"),
    ("windows-1250", "Orta Avrupa (windows-1250)"),
    ("windows-1251", "Kiril (windows-1251)"),
    ("windows-1253", "Yunanca (windows-1253)"),
    ("windows-1256", "Arapça (windows-1256)"),
];

fn option_label<'a>(options: &[(&str, &'a str)], value: &'a str) -> &'a str {
    options.iter().find(|(v, _)| *v == value).map_or(value, |(_, label)| label)
}

const LOG_LEVELS: &[&str] = &["error", "warn", "info", "debug", "trace"];

/// "#RRGGBB" veya "RRGGBB" metnini renk bileşenlerine çevirir.
pub fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn format_hex_color(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Ayar satırı: etiket, (gerekiyorsa) yeniden başlatma rozeti, sağda kontrol.
fn setting_row(ui: &mut egui::Ui, tokens: &ThemeTokens, label: &str, restart: bool, body: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(tokens.text_primary));
        if restart {
            ui.label(
                RichText::new(" Yeniden başlatma gerekir ")
                    .small()
                    .background_color(tokens.warning.gamma_multiply(0.25))
                    .color(tokens.warning),
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| body(ui));
    });
    ui.add_space(4.0);
}

/// Çerçeveli renk kutusu; beyaz renk açık temada da seçilebilsin.
fn color_button(ui: &mut egui::Ui, tokens: &ThemeTokens, rgb: &mut [u8; 3]) -> bool {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, tokens.text_secondary))
        .corner_radius(egui::CornerRadius::same(4))
        .show(ui, |ui| ui.color_edit_button_srgb(rgb).changed())
        .inner
}

/// Kart: başlık + satırlar. Hiçbir satırı aramayla eşleşmiyorsa kart gizlenir.
fn card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    title: &str,
    ids: &[&str],
    show: &dyn Fn(&str) -> bool,
    add: impl FnOnce(&mut egui::Ui),
) {
    if !ids.iter().any(|id| show(id)) {
        return;
    }
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(egui::Stroke::new(1.0, tokens.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).strong().size(15.0).color(tokens.text_primary));
            ui.add_space(6.0);
            add(ui);
        });
    ui.add_space(10.0);
}

impl ShApp {
    /// Yeniden başlatma gerektiren bir değer, açılıştaki değerinden farklı mı?
    pub(crate) fn restart_differs(&self, id: &str) -> bool {
        let (c, l) = (&self.config, &self.launch);
        match id {
            "log_level" => c.advanced.log_level != l.advanced.log_level,
            "mpv_args" => c.advanced.extra_mpv_args != l.advanced.extra_mpv_args,
            "cache_secs" => c.advanced.cache_secs != l.advanced.cache_secs,
            _ => false,
        }
    }

    pub(crate) fn settings_window(&mut self, ctx: &egui::Context, tokens: &ThemeTokens) {
        if !self.settings_open {
            return;
        }
        let mut open = self.settings_open;
        let tokens = *tokens;
        egui::Window::new("Ayarlar")
            .open(&mut open)
            .default_size([960.0, 640.0])
            .min_size([640.0, 400.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Ara:").color(tokens.text_secondary));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_query)
                            .hint_text("Ayarlarda ara (ör. altyazı, hwdec, tema)")
                            .desired_width(380.0),
                    );
                });
                ui.separator();

                let searching = !self.settings_query.trim().is_empty();
                let matched: HashSet<&'static str> = settings_catalog::search(&self.settings_query).iter().map(|e| e.id).collect();
                let show = move |id: &str| !searching || matched.contains(id);

                egui::Panel::left("settings_nav").default_size(210.0).resizable(false).show(ui, |ui| {
                    for cat in Category::ALL {
                        let has_hits = !searching || settings_catalog::entries_in(cat).any(|e| show(e.id));
                        let selected = self.settings_category == cat;
                        let text = cat.label();
                        ui.add_enabled_ui(has_hits, |ui| {
                            if ui.add(egui::Button::new(text).selected(selected).min_size([190.0, 28.0].into())).clicked() {
                                self.settings_category = cat;
                            }
                        });
                    }
                });

                egui::CentralPanel::default().show(ui, |ui| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        if searching {
                            let total = settings_catalog::search(&self.settings_query).len();
                            ui.label(RichText::new(format!("{total} sonuç")).color(tokens.text_secondary));
                            ui.add_space(6.0);
                            for cat in Category::ALL {
                                if settings_catalog::entries_in(cat).any(|e| show(e.id)) {
                                    ui.label(RichText::new(cat.label()).strong().color(tokens.accent));
                                    self.render_category(ui, cat, &show, &tokens);
                                }
                            }
                        } else {
                            let cat = self.settings_category;
                            ui.heading(RichText::new(cat.label()).color(tokens.text_primary));
                            ui.add_space(8.0);
                            self.render_category(ui, cat, &show, &tokens);
                        }
                    });
                });
            });
        self.settings_open = open;
    }

    fn render_category(&mut self, ui: &mut egui::Ui, cat: Category, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        match cat {
            Category::General => {
                self.general_cards(ui, show, tokens);
                self.config_io_cards(ui, show, tokens);
            }
            Category::Appearance => self.appearance_cards(ui, show, tokens),
            Category::Playback => self.playback_cards(ui, show, tokens),
            Category::Audio => self.audio_cards(ui, show, tokens),
            Category::Subtitle => self.subtitle_cards(ui, show, tokens),
            Category::Plugins => self.plugin_cards(ui, show, tokens),
            Category::Codecs => self.codec_cards(ui, show, tokens),
            Category::Shortcuts => self.shortcut_cards(ui, show, tokens),
            Category::Advanced => self.advanced_cards(ui, show, tokens),
        }
        ui.add_space(8.0);
    }

    fn general_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Oynatma", &["resume", "start_maximized", "add_on_open"], show, |ui| {
            if show("resume") {
                setting_row(ui, tokens, "Son kalınan yerden devam et", false, |ui| {
                    ui.checkbox(&mut self.config.general.resume_playback, "");
                });
            }
            if show("start_maximized") {
                setting_row(ui, tokens, "Pencere açılışta büyütülmüş (sonraki açılış)", false, |ui| {
                    ui.checkbox(&mut self.config.general.start_maximized, "");
                });
            }
            if show("add_on_open") {
                setting_row(ui, tokens, "Açılan dosyayı oynatma listesine ekle", false, |ui| {
                    ui.checkbox(&mut self.config.general.add_to_playlist_on_open, "");
                });
            }
        });
    }

    fn config_io_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Yapılandırma", &["config_io", "reset"], show, |ui| {
            if show("config_io") {
                setting_row(ui, tokens, "Ayarları dosyaya aktar / dosyadan al", false, |ui| {
                    let dialog = || rfd::FileDialog::new().add_filter("TOML", &["toml"]);
                    if ui.button("İçe aktar…").clicked() {
                        if let Some(path) = dialog().pick_file() {
                            let parsed = std::fs::read_to_string(&path)
                                .map_err(|e| e.to_string())
                                .and_then(|t| {
                                    if !t.contains("[ui") {
                                        return Err("bu dosya bir Shero ayar dosyası değil".into());
                                    }
                                    config::parse_ui_config(&t).map_err(|e| e.to_string())
                                });
                            match parsed {
                                Ok(cfg) => {
                                    self.config = cfg;
                                    self.set_status("Ayarlar içe aktarıldı", false);
                                }
                                Err(e) => self.set_status(format!("Ayarlar okunamadı: {e}"), true),
                            }
                        }
                    }
                    if ui.button("Dışa aktar…").clicked() {
                        if let Some(path) = dialog().set_file_name("shero-ayarlar.toml").save_file() {
                            match config::save_to(&path, &self.config) {
                                Ok(()) => self.set_status("Ayarlar dışa aktarıldı", false),
                                Err(e) => self.set_status(e, true),
                            }
                        }
                    }
                });
            }
            if show("reset") {
                setting_row(ui, tokens, "Tüm ayarları varsayılana döndür", false, |ui| {
                    if ui.button("Sıfırla…").clicked() {
                        let answer = rfd::MessageDialog::new()
                            .set_title("Ayarları sıfırla")
                            .set_description("Kısayollar dahil tüm ayarlar varsayılana dönecek. Kendi ekolayzır presetleriniz silinmez.")
                            .set_buttons(rfd::MessageButtons::YesNo)
                            .show();
                        if answer == rfd::MessageDialogResult::Yes {
                            self.config = UiConfig::default();
                            self.set_status("Ayarlar sıfırlandı", false);
                        }
                    }
                });
            }
        });
    }

    fn appearance_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Tema", &["theme", "accent", "ui_scale", "letterbox", "show_playlist", "always_on_top"], show, |ui| {
            if show("theme") {
                setting_row(ui, tokens, "Tema (anında uygulanır)", false, |ui| {
                    for choice in ThemeChoice::ALL.iter().rev() {
                        let selected = self.config.appearance.theme == *choice;
                        if ui.add(egui::Button::new(choice.label()).selected(selected)).clicked() {
                            self.config.appearance.theme = *choice;
                        }
                    }
                });
            }
            if show("accent") {
                setting_row(ui, tokens, "Vurgu rengi", false, |ui| {
                    if ui.add_enabled(!self.config.appearance.accent.is_empty(), egui::Button::new("Tema rengi")).clicked() {
                        self.config.appearance.accent.clear();
                    }
                    let mut rgb = [tokens.accent.r(), tokens.accent.g(), tokens.accent.b()];
                    if color_button(ui, tokens, &mut rgb) {
                        self.config.appearance.accent = format_hex_color(rgb);
                    }
                });
            }
            if show("ui_scale") {
                setting_row(ui, tokens, "Arayüz ölçeği", false, |ui| {
                    let label = |s: f32| format!("%{:.0}", s * 100.0);
                    egui::ComboBox::from_id_salt("ui_scale").selected_text(label(self.config.appearance.ui_scale)).show_ui(ui, |ui| {
                        for s in [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0] {
                            ui.selectable_value(&mut self.config.appearance.ui_scale, s, label(s));
                        }
                    });
                });
            }
            if show("letterbox") {
                setting_row(ui, tokens, "Video arka planı", false, |ui| {
                    let text = |m: LetterboxMode| match m {
                        LetterboxMode::Black => "Siyah (varsayılan)",
                        LetterboxMode::Theme => "Tema rengi",
                    };
                    ui.radio_value(&mut self.config.appearance.letterbox, LetterboxMode::Theme, text(LetterboxMode::Theme));
                    ui.radio_value(&mut self.config.appearance.letterbox, LetterboxMode::Black, text(LetterboxMode::Black));
                });
            }
            if show("show_playlist") {
                setting_row(ui, tokens, "Oynatma listesini göster", false, |ui| {
                    ui.checkbox(&mut self.config.appearance.show_playlist, "");
                });
            }
            if show("always_on_top") {
                setting_row(ui, tokens, "Her zaman üstte", false, |ui| {
                    ui.checkbox(&mut self.config.appearance.always_on_top, "");
                });
            }
        });
    }

    fn playback_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(
            ui,
            tokens,
            "Donanım & Video",
            &["hwdec", "default_speed", "repeat"],
            show,
            |ui| {
                if show("hwdec") {
                    setting_row(ui, tokens, "Donanım hızlandırma (hwdec)", false, |ui| {
                        egui::ComboBox::from_id_salt("hwdec_combo")
                            .selected_text(option_label(HWDEC_OPTIONS, &self.config.playback.hwdec).to_string())
                            .show_ui(ui, |ui| {
                                for (value, label) in HWDEC_OPTIONS {
                                    ui.selectable_value(&mut self.config.playback.hwdec, value.to_string(), *label);
                                }
                            });
                    });
                }
                if show("default_speed") {
                    setting_row(ui, tokens, "Varsayılan oynatma hızı", false, |ui| {
                        ui.add(egui::Slider::new(&mut self.config.playback.default_speed, SPEED_STEPS[0] as f32..=4.0).suffix("x"));
                    });
                }
                if show("repeat") {
                    setting_row(ui, tokens, "Dosya bitince tekrar", false, |ui| {
                        for mode in [RepeatMode::All, RepeatMode::One, RepeatMode::Off] {
                            ui.radio_value(&mut self.config.playback.repeat, mode, crate::menu::repeat_label(mode));
                        }
                    });
                }
            },
        );
        card(ui, tokens, "GLSL gölgelendiriciler", &["glsl"], show, |ui| {
            let list = &mut self.config.playback.glsl_shaders;
            let (mut remove, mut up) = (None, None);
            for (i, path) in list.iter().enumerate() {
                let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
                setting_row(ui, tokens, &name, false, |ui| {
                    if ui.button("Kaldır").clicked() {
                        remove = Some(i);
                    }
                    if ui.add_enabled(i > 0, egui::Button::new("Yukarı")).clicked() {
                        up = Some(i);
                    }
                });
            }
            if let Some(i) = up {
                list.swap(i, i - 1);
            }
            if let Some(i) = remove {
                list.remove(i);
            }
            if list.is_empty() {
                ui.label(RichText::new("Etkin gölgelendirici yok.").color(tokens.text_secondary));
            }
            if ui.button("Ekle…").clicked() {
                for path in rfd::FileDialog::new().add_filter("GLSL", &["glsl", "hook"]).pick_files().unwrap_or_default() {
                    let path = path.to_string_lossy().into_owned();
                    if !list.contains(&path) {
                        list.push(path);
                    }
                }
            }
        });
        card(
            ui,
            tokens,
            "Ekran görüntüsü & Senkron",
            &["screenshot_dir", "screenshot_format", "sync_offset"],
            show,
            |ui| {
                if show("screenshot_dir") {
                    setting_row(ui, tokens, "Ekran görüntüsü klasörü", false, |ui| {
                        if ui.button("Seç…").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.config.playback.screenshot_dir = dir.to_string_lossy().into_owned();
                            }
                        }
                        ui.add(egui::TextEdit::singleline(&mut self.config.playback.screenshot_dir).desired_width(260.0).hint_text("Varsayılan: Videolar"));
                    });
                }
                if show("screenshot_format") {
                    setting_row(ui, tokens, "Ekran görüntüsü biçimi", false, |ui| {
                        egui::ComboBox::from_id_salt("shot_fmt")
                            .selected_text(self.config.playback.screenshot_format.clone())
                            .show_ui(ui, |ui| {
                                for f in ["png", "jpg"] {
                                    ui.selectable_value(&mut self.config.playback.screenshot_format, f.to_string(), f);
                                }
                            });
                    });
                }
                if show("sync_offset") {
                    setting_row(ui, tokens, "Ses-video senkron kaydırma (ms)", false, |ui| {
                        ui.add(egui::DragValue::new(&mut self.config.playback.sync_offset_ms).range(-5000..=5000).suffix(" ms"));
                    });
                }
            },
        );
    }

    fn audio_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Ses", &["volume", "audio_device", "normalize"], show, |ui| {
            if show("audio_device") {
                setting_row(ui, tokens, "Ses çıkış cihazı (anında)", false, |ui| {
                    let devices = self.player_ref.as_ref().map(|p| p.audio_devices()).unwrap_or_default();
                    let current = self.config.audio.device.clone();
                    let shown = if current == "auto" {
                        "Sistem varsayılanı".to_string()
                    } else {
                        devices.iter().find(|d| d.name == current).map(|d| d.description.clone()).unwrap_or(current.clone())
                    };
                    egui::ComboBox::from_id_salt("audio_device_combo").width(300.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.config.audio.device, "auto".to_string(), "Sistem varsayılanı");
                        for d in devices.iter().filter(|d| d.name != "auto") {
                            ui.selectable_value(&mut self.config.audio.device, d.name.clone(), d.description.clone());
                        }
                    });
                    if self.player_ref.is_none() {
                        ui.label(RichText::new("Motor yok").small().color(tokens.text_secondary));
                    }
                });
            }
            if show("volume") {
                setting_row(ui, tokens, "Başlangıç ses seviyesi", false, |ui| {
                    let mut v = self.config.audio.volume as i32;
                    if ui.add(egui::Slider::new(&mut v, 0..=130).suffix("%")).changed() {
                        self.config.audio.volume = v.clamp(0, 130) as u8;
                    }
                });
            }
            if show("normalize") {
                setting_row(ui, tokens, "Ses seviyesini dengele", false, |ui| {
                    ui.checkbox(&mut self.config.audio.normalize, "");
                });
            }
        });

        card(ui, tokens, "10 Bant Ekolayzır", &["eq_enabled", "eq_preamp", "eq_night", "eq_bands", "eq_presets"], show, |ui| {
            if show("eq_enabled") {
                setting_row(ui, tokens, "Ekolayzır açık (kapalıysa bypass)", false, |ui| {
                    ui.checkbox(&mut self.config.audio.eq_enabled, "");
                });
            }
            if show("eq_preamp") {
                setting_row(ui, tokens, "Ön amfi (preamp, dB)", false, |ui| {
                    let mut p = self.config.audio.preamp_db;
                    if ui.add(egui::Slider::new(&mut p, GAIN_MIN_DB..=GAIN_MAX_DB).suffix(" dB")).changed() {
                        self.config.audio.preamp_db = eq::clamp_gain(p);
                    }
                });
            }
            if show("eq_presets") {
                setting_row(ui, tokens, "Hazır preset", false, |ui| {
                    let names: Vec<String> = self.presets.all().into_iter().map(|p| p.name).collect();
                    egui::ComboBox::from_id_salt("eq_preset_combo")
                        .selected_text(self.config.audio.eq_preset.clone())
                        .show_ui(ui, |ui| {
                            for name in names {
                                if ui.selectable_label(self.config.audio.eq_preset == name, &name).clicked() {
                                    if let Some(p) = self.presets.find(&name) {
                                        self.apply_preset(&p);
                                    }
                                }
                            }
                        });
                });
                setting_row(ui, tokens, "Mevcut ayarı preset olarak kaydet / sil", false, |ui| {
                    let draft_id = ui.scope_id().with("preset_draft");
                    let mut draft: String = ui.data_mut(|d| d.get_temp(draft_id).unwrap_or_default());
                    ui.add(egui::TextEdit::singleline(&mut draft).desired_width(140.0).hint_text("Preset adı"));
                    ui.data_mut(|d| d.insert_temp(draft_id, draft.clone()));
                    if ui.button("Kaydet").clicked() {
                        let name = draft.trim().to_string();
                        let preset = Preset::new(name.clone(), eq_from_config(&self.config.audio));
                        let exists = self.presets.find(&name).is_some() && !PresetLibrary::is_builtin(&name);
                        let res = if exists { self.presets.update(&name, preset) } else { self.presets.add(preset) };
                        match res.and_then(|_| self.presets.save(&self.presets_path)) {
                            Ok(()) => {
                                self.config.audio.eq_preset = name.clone();
                                self.set_status(format!("Preset kaydedildi: {name}"), false);
                            }
                            Err(e) => self.set_status(e.to_string(), true),
                        }
                    }
                    let current = self.config.audio.eq_preset.clone();
                    let user = self.presets.user_presets().iter().any(|p| p.name == current);
                    if ui.add_enabled(user, egui::Button::new("Sil")).clicked() {
                        match self.presets.remove(&current).and_then(|_| self.presets.save(&self.presets_path)) {
                            Ok(()) => {
                                self.config.audio.eq_preset = "Flat".into();
                                self.set_status(format!("Preset silindi: {current}"), false);
                            }
                            Err(e) => self.set_status(e.to_string(), true),
                        }
                    }
                });
            }
            if show("eq_night") {
                setting_row(ui, tokens, "Gece modu (dinamik sıkıştırma)", false, |ui| {
                    ui.checkbox(&mut self.config.audio.night_mode, "");
                });
            }
            if show("eq_bands") {
                ui.horizontal(|ui| {
                    for (i, freq) in BAND_FREQUENCIES_HZ.iter().enumerate() {
                        ui.vertical(|ui| {
                            let mut g = self.config.audio.eq_bands[i];
                            if ui
                                .add(egui::Slider::new(&mut g, GAIN_MIN_DB..=GAIN_MAX_DB).vertical().show_value(true))
                                .changed()
                            {
                                self.config.audio.eq_bands[i] = eq::clamp_gain(g);
                                self.config.audio.eq_preset = "Özel".into();
                            }
                            let label = if *freq >= 1000 { format!("{}k", freq / 1000) } else { freq.to_string() };
                            ui.label(RichText::new(label).small().color(tokens.text_secondary));
                        });
                    }
                });
            }
        });
    }

    fn subtitle_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Görünüm", &["sub_font", "sub_font_size", "sub_font_color", "sub_border"], show, |ui| {
            if show("sub_font") {
                setting_row(ui, tokens, "Yazı tipi", false, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.config.subtitle.font).desired_width(200.0).hint_text("Varsayılan (ör. Arial)"));
                });
            }
            if show("sub_font_size") {
                setting_row(ui, tokens, "Font boyutu", false, |ui| {
                    ui.add(egui::DragValue::new(&mut self.config.subtitle.font_size).range(12..=120));
                });
            }
            if show("sub_font_color") {
                setting_row(ui, tokens, "Font rengi", false, |ui| {
                    let mut rgb = parse_hex_color(&self.config.subtitle.font_color).unwrap_or([255, 255, 255]);
                    if color_button(ui, tokens, &mut rgb) {
                        self.config.subtitle.font_color = format_hex_color(rgb);
                    }
                    ui.label(RichText::new(self.config.subtitle.font_color.clone()).monospace().color(tokens.text_secondary));
                });
            }
            if show("sub_border") {
                setting_row(ui, tokens, "Kenarlık (gölge/outline)", false, |ui| {
                    ui.checkbox(&mut self.config.subtitle.border, "");
                });
            }
        });
        card(ui, tokens, "Dil & Dosya", &["sub_secondary", "sub_encoding", "sub_auto_scan", "sub_delay_step"], show, |ui| {
            if show("sub_secondary") {
                setting_row(ui, tokens, "Çift altyazı", false, |ui| {
                    ui.checkbox(&mut self.config.subtitle.secondary_enabled, "");
                });
            }
            if show("sub_encoding") {
                setting_row(ui, tokens, "UTF-8 olmayan altyazıların kodlaması", false, |ui| {
                    egui::ComboBox::from_id_salt("sub_enc")
                        .selected_text(option_label(ENCODING_OPTIONS, &self.config.subtitle.encoding).to_string())
                        .show_ui(ui, |ui| {
                            for (value, label) in ENCODING_OPTIONS {
                                ui.selectable_value(&mut self.config.subtitle.encoding, value.to_string(), *label);
                            }
                        });
                });
            }
            if show("sub_auto_scan") {
                setting_row(ui, tokens, "Klasörde otomatik altyazı tarama", false, |ui| {
                    ui.checkbox(&mut self.config.subtitle.auto_scan_folder, "");
                });
            }
            if show("sub_delay_step") {
                setting_row(ui, tokens, "Gecikme adımı (ms)", false, |ui| {
                    ui.add(egui::DragValue::new(&mut self.config.subtitle.delay_step_ms).range(10..=2000));
                });
            }
        });
    }

    fn plugin_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Eklentiler", &["plugins"], show, |ui| {
            if show("plugins") {
                setting_row(ui, tokens, "Wasm eklentileri", false, |ui| {
                    if ui.button("Ayrı pencerede aç").clicked() {
                        self.plugins_window = true;
                    }
                });
            }
        });
        if show("plugins") {
            crate::plugins::show_panel(ui, tokens, &mut self.plugins);
        }
    }

    fn codec_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Codec Yöneticisi", &["codecs"], show, |ui| {
            if show("codecs") {
                setting_row(ui, tokens, "Bağımsız pencerede aç", false, |ui| {
                    if ui.button("Codec Yöneticisi").clicked() {
                        self.codecs_window = true;
                    }
                });
            }
        });
        if show("codecs") {
            crate::codecs::show_panel(ui, tokens, &mut self.codec);
        }
    }

    fn shortcut_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Klavye kısayolları", &["shortcuts"], show, |ui| {
            if !show("shortcuts") {
                return;
            }
            ui.horizontal(|ui| {
                if ui.button("Tümünü varsayılana döndür").clicked() {
                    self.config.shortcuts = shortcuts::default_shortcuts();
                }
            });
            ui.add_space(6.0);
            egui::Grid::new("shortcut_grid").num_columns(4).striped(true).spacing([16.0, 6.0]).show(ui, |ui| {
                for action in ACTIONS {
                    ui.label(action.label);
                    let waiting = self.capture == Some(action.id);
                    let current = shortcuts::binding_for(&self.config.shortcuts, action.id).unwrap_or_default().to_string();
                    let text = if waiting { "Tuşa basın… (Esc: vazgeç)" } else { current.as_str() };
                    if ui.add(egui::Button::new(text).selected(waiting).min_size([190.0, 0.0].into())).clicked() {
                        self.capture = if waiting { None } else { Some(action.id) };
                    }
                    let (note, color) = if !shortcuts::is_valid_binding(&current) {
                        ("Geçersiz tuş".to_string(), tokens.danger)
                    } else if let Some(other) = shortcuts::conflict_for(&self.config.shortcuts, action.id) {
                        (format!("Çakışıyor: {other}"), tokens.warning)
                    } else {
                        (String::new(), tokens.text_secondary)
                    };
                    ui.label(RichText::new(note).color(color));
                    if ui.add_enabled(current != action.default_key, egui::Button::new("Varsayılan").small()).clicked() {
                        self.config.shortcuts.insert(action.id.to_string(), action.default_key.to_string());
                    }
                    ui.end_row();
                }
            });
        });
    }

    fn advanced_cards(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        card(ui, tokens, "Motor & Günlük", &["log_level", "cache_secs", "open_logs"], show, |ui| {
            if show("log_level") {
                let restart = self.restart_differs("log_level");
                setting_row(ui, tokens, "Log seviyesi", restart, |ui| {
                    egui::ComboBox::from_id_salt("log_level_combo")
                        .selected_text(self.config.advanced.log_level.clone())
                        .show_ui(ui, |ui| {
                            for lvl in LOG_LEVELS {
                                ui.selectable_value(&mut self.config.advanced.log_level, lvl.to_string(), *lvl);
                            }
                        });
                });
            }
            if show("cache_secs") {
                let restart = self.restart_differs("cache_secs");
                setting_row(ui, tokens, "Ağ önbelleği (sn)", restart, |ui| {
                    ui.add(egui::DragValue::new(&mut self.config.advanced.cache_secs).range(0..=3600));
                });
            }
            if show("open_logs") {
                setting_row(ui, tokens, "Log klasörünü aç", false, |ui| {
                    if ui.button("Aç").clicked() {
                        let dir = self.data_dir().join("logs");
                        if let Err(e) = crate::about::open_folder(&dir) {
                            self.set_status(e, true);
                        }
                    }
                });
            }
        });
        card(ui, tokens, "libmpv özel parametreleri", &["mpv_args"], show, |ui| {
            if show("mpv_args") {
                let restart = self.restart_differs("mpv_args");
                if restart {
                    ui.label(RichText::new("Yeniden başlatma gerekir").color(tokens.warning).small());
                }
                ui.label(RichText::new("Satır başına bir --anahtar=değer (ör. --sub-delay=0.5)").small().color(tokens.text_secondary));
                ui.add(egui::TextEdit::multiline(&mut self.config.advanced.extra_mpv_args).desired_rows(4).desired_width(f32::INFINITY));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_color_roundtrip() {
        assert_eq!(parse_hex_color("#FF8000"), Some([255, 128, 0]));
        assert_eq!(parse_hex_color("00ff10"), Some([0, 255, 16]));
        assert_eq!(parse_hex_color("#GG0000"), None);
        assert_eq!(parse_hex_color("#FFF"), None);
        assert_eq!(format_hex_color([255, 128, 0]), "#FF8000");
    }

    #[test]
    fn section_list_matches_catalog_categories() {
        // Her kategori için en az bir satır tanımlı olmalı (menüde boş kategori olmasın).
        for cat in Category::ALL {
            assert!(settings_catalog::entries_in(cat).count() > 0);
        }
    }
}
