//! Ayar Paneli (dashboard): sol kategori menüsü, sağ kart tabanlı içerik, üstte arama.
//! Her değişiklik `ShApp::save_if_changed` ile config.toml'a anında yazılır.

use i18n::{tr, trf, Language, Text};
use std::collections::HashSet;

use eframe::egui::{self, RichText};

use crate::app::ShApp;
use crate::config::{self, UiConfig};
use crate::icons::{category_icon, theme_icon, Icon};
use crate::eq::{self, BAND_FREQUENCIES_HZ, GAIN_MAX_DB, GAIN_MIN_DB};
use crate::mpv_backend::eq_from_config;
use player_core::{Preset, PresetLibrary, RepeatMode};
use crate::playback::SPEED_STEPS;
use crate::settings_catalog::{self, Category};
use crate::shortcuts::{self, ACTIONS};
use crate::theme::{LetterboxMode, ThemeChoice, ThemeTokens};

/// (mpv değeri, etiket); sağ tuş menüsü de bu listeyi kullanır.
pub(crate) const HWDEC_OPTIONS: &[(&str, Text)] = &[
    ("auto-safe", Text("Otomatik (önerilen)", "Automatic (recommended)")),
    ("auto-copy-safe", Text("Otomatik, kopyalamalı", "Automatic, copy-back")),
    ("d3d11va", Text("D3D11VA", "D3D11VA")),
    ("nvdec", Text("NVDEC (NVIDIA)", "NVDEC (NVIDIA)")),
    ("dxva2", Text("DXVA2", "DXVA2")),
    ("no", Text("Kapalı (yazılım)", "Off (software)")),
];
/// UTF-8 olmayan altyazılar için; UTF-8 ve UTF-16 (BOM) kendiliğinden tanınır.
pub(crate) const ENCODING_OPTIONS: &[(&str, Text)] = &[
    ("windows-1254", Text("Türkçe (windows-1254)", "Turkish (windows-1254)")),
    ("windows-1252", Text("Batı Avrupa (windows-1252)", "Western European (windows-1252)")),
    ("windows-1250", Text("Orta Avrupa (windows-1250)", "Central European (windows-1250)")),
    ("windows-1251", Text("Kiril (windows-1251)", "Cyrillic (windows-1251)")),
    ("windows-1253", Text("Yunanca (windows-1253)", "Greek (windows-1253)")),
    ("windows-1256", Text("Arapça (windows-1256)", "Arabic (windows-1256)")),
];

fn option_label<'a>(options: &[(&str, Text)], value: &'a str) -> &'a str {
    options.iter().find(|(v, _)| *v == value).map_or(value, |(_, label)| label.get())
}

/// Yanlış dilde kalan kullanıcı da bulabilsin diye her zaman iki dilde.
pub(crate) const LANGUAGE_TITLE: &str = "Dil / Language";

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

/// İçerik sütununun en büyük genişliği; etiket ile denetim birbirinden kopmasın.
const CONTENT_WIDTH: f32 = 640.0;
const ROW_HEIGHT: f32 = 34.0;

/// Ayar satırı: üstte ince çizgi, solda etiket (gerekiyorsa yeniden başlatma notu), sağda denetim.
fn setting_row(ui: &mut egui::Ui, tokens: &ThemeTokens, label: &str, restart: bool, body: impl FnOnce(&mut egui::Ui)) {
    row_line(ui, tokens);
    ui.horizontal(|ui| {
        ui.set_min_height(ROW_HEIGHT);
        ui.label(RichText::new(label).color(tokens.text_primary));
        if restart {
            ui.label(RichText::new(tr("Yeniden başlatınca uygulanır", "Applies after a restart")).small().color(tokens.warning));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| body(ui));
    });
}

fn row_line(ui: &mut egui::Ui, tokens: &ThemeTokens) {
    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), egui::Stroke::new(1.0, tokens.border));
}

/// Açma/kapama satırı.
fn check_row(ui: &mut egui::Ui, tokens: &ThemeTokens, label: &str, value: &mut bool) {
    setting_row(ui, tokens, label, false, |ui| {
        // İşaretli kutu vurgu renginde dolu, işaretsiz kutu boş ve çerçeveli.
        ui.spacing_mut().icon_width = 18.0;
        ui.spacing_mut().icon_width_inner = 11.0;
        let on = *value;
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [&mut widgets.inactive, &mut widgets.hovered] {
            state.bg_fill = if on { tokens.accent } else { tokens.background };
            state.bg_stroke = egui::Stroke::new(1.0, if on { tokens.accent } else { tokens.slider_track });
            state.fg_stroke = egui::Stroke::new(2.0, tokens.accent_text);
        }
        widgets.hovered.bg_stroke = egui::Stroke::new(2.0, tokens.text_primary);
        let response = ui.add(egui::Checkbox::without_text(value));
        // Ekran okuyucu kutunun neyi açtığını söylesin.
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *value, label));
    });
}

/// Çerçeveli renk kutusu; beyaz renk açık temada da seçilebilsin.
fn color_button(ui: &mut egui::Ui, tokens: &ThemeTokens, rgb: &mut [u8; 3]) -> bool {
    let response = ui.color_edit_button_srgb(rgb);
    ui.painter().rect_stroke(response.rect, 4.0, egui::Stroke::new(1.0, tokens.text_secondary), egui::StrokeKind::Outside);
    response.changed()
}

/// Bölüm: başlık + satırlar. Hiçbir satırı aramayla eşleşmiyorsa gizlenir.
fn section(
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
    ui.label(RichText::new(title).strong().size(15.0).color(tokens.text_primary));
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
    ui.add_space(24.0);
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
        egui::Window::new(tr("Ayarlar", "Settings"))
            .id(egui::Id::unique("settings_window"))
            .open(&mut open)
            .default_size([960.0, 640.0])
            .min_size([640.0, 400.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let searching = !self.settings_query.trim().is_empty();
                let matched: HashSet<&'static str> = settings_catalog::search(&self.settings_query).iter().map(|e| e.id).collect();
                let show = move |id: &str| !searching || matched.contains(id);

                egui::Panel::left("settings_nav").default_size(210.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(8)).show(ui, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.settings_query).hint_text(tr("Ayarlarda ara", "Search settings")).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    // Menü satırları düz durur; yalnızca seçili ve üzerine gelinen satır dolar.
                    let widgets = &mut ui.visuals_mut().widgets;
                    widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                    widgets.inactive.bg_stroke = egui::Stroke::NONE;
                    widgets.noninteractive.weak_bg_fill = egui::Color32::TRANSPARENT;
                    widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
                    let width = ui.available_width();
                    for cat in Category::ALL {
                        let has_hits = !searching || settings_catalog::entries_in(cat).any(|e| show(e.id));
                        let selected = !searching && self.settings_category == cat;
                        let text = cat.label().get();
                        ui.add_enabled_ui(has_hits, |ui| {
                            if ui.add(egui::Button::new((category_icon(cat).image(ui, 24.0), text)).selected(selected).min_size([width, 36.0].into())).clicked() {
                                self.settings_category = cat;
                                self.settings_query.clear();
                            }
                        });
                    }
                });

                egui::CentralPanel::default().frame(egui::Frame::new().fill(tokens.background).inner_margin(egui::Margin::symmetric(24, 16))).show(ui, |ui| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_max_width(CONTENT_WIDTH.min(ui.available_width() - 12.0));
                        if searching {
                            let total = settings_catalog::search(&self.settings_query).len();
                            let text = if total == 0 {
                                tr("Eşleşen ayar yok. Daha kısa bir sözcük deneyin.", "No matching settings. Try a shorter word.").to_string()
                            } else {
                                trf!("{total} sonuç", "Results: {total}")
                            };
                            ui.label(RichText::new(text).color(tokens.text_secondary));
                            ui.add_space(16.0);
                            for cat in Category::ALL {
                                if settings_catalog::entries_in(cat).any(|e| show(e.id)) {
                                    ui.heading(RichText::new(cat.label().get()).color(tokens.text_primary));
                                    ui.add_space(8.0);
                                    self.render_category(ui, cat, &show, &tokens);
                                }
                            }
                        } else {
                            let cat = self.settings_category;
                            ui.heading(RichText::new(cat.label().get()).color(tokens.text_primary));
                            ui.add_space(16.0);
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
                self.general_sections(ui, show, tokens);
                self.update_section(ui, show, tokens);
                self.config_io_sections(ui, show, tokens);
            }
            Category::Appearance => self.appearance_sections(ui, show, tokens),
            Category::Playback => self.playback_sections(ui, show, tokens),
            Category::Audio => self.audio_sections(ui, show, tokens),
            Category::Subtitle => self.subtitle_sections(ui, show, tokens),
            Category::Plugins => self.plugin_sections(ui, show, tokens),
            Category::Codecs => self.codec_sections(ui, show, tokens),
            Category::Shortcuts => self.shortcut_sections(ui, show, tokens),
            Category::Advanced => self.advanced_sections(ui, show, tokens),
        }
        ui.add_space(8.0);
    }

    fn general_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        section(ui, tokens, LANGUAGE_TITLE, &["language"], show, |ui| {
            setting_row(ui, tokens, tr("Arayüz dili", "Interface language"), false, |ui| {
                for language in Language::ALL.into_iter().rev() {
                    ui.radio_value(&mut self.config.general.language, language, language.label());
                }
            });
        });
        section(ui, tokens, tr("Oynatma", "Playback"), &["resume", "start_maximized", "add_on_open", "default_apps"], show, |ui| {
            if show("resume") {
                check_row(ui, tokens, tr("Son kalınan yerden devam et", "Resume where you left off"), &mut self.config.general.resume_playback);
            }
            if show("start_maximized") {
                check_row(ui, tokens, tr("Pencereyi büyütülmüş aç", "Start maximized"), &mut self.config.general.start_maximized);
            }
            if show("add_on_open") {
                check_row(ui, tokens, tr("Açılan dosyayı oynatma listesine ekle", "Add opened files to the playlist"), &mut self.config.general.add_to_playlist_on_open);
            }
            #[cfg(windows)]
            if show("default_apps") {
                setting_row(ui, tokens, tr("Video ve müzikleri Shero ile aç", "Open videos and music with Shero"), false, |ui| {
                    let hint = tr("Shero'yu Windows'un varsayılan uygulamalar listesine ekler ve seçim sayfasını açar.", "Adds Shero to the Windows default apps list and opens the selection page.");
                    if ui.button(tr("Windows'ta seç…", "Choose in Windows…")).on_hover_text(hint).clicked() {
                        if let Err(e) = crate::default_apps::choose_in_windows() {
                            self.set_status(trf!("Varsayılan uygulamalar açılamadı: {e}", "Could not open default apps: {e}"), true);
                        }
                    }
                });
            }
        });
    }

    fn update_section(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        let mut quit = false;
        section(ui, tokens, tr("Sürüm güncelleme", "Software update"), &["update", "check_updates"], show, |ui| {
            if show("update") {
                row_line(ui, tokens);
                ui.add_space(6.0);
                quit = crate::update::show_row(ui, tokens, &mut self.update, &codec_manager::default_cache_dir());
                ui.add_space(6.0);
            }
            if show("check_updates") {
                check_row(ui, tokens, tr("Açılışta güncellemeleri denetle", "Check for updates at startup"), &mut self.config.general.check_updates);
            }
        });
        if quit {
            // Kurulum, açık uygulamanın dosyalarını değiştiremez.
            ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
    }

    fn config_io_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        section(ui, tokens, tr("Yapılandırma", "Configuration"), &["config_io", "reset"], show, |ui| {
            if show("config_io") {
                setting_row(ui, tokens, tr("Ayarları yedekle ya da geri yükle", "Back up or restore settings"), false, |ui| {
                    let dialog = || rfd::FileDialog::new().add_filter("TOML", &["toml"]);
                    if ui.button(Icon::Import.with(ui, tr("İçe aktar…", "Import…"))).clicked() {
                        if let Some(path) = dialog().pick_file() {
                            let parsed = std::fs::read_to_string(&path)
                                .map_err(|e| e.to_string())
                                .and_then(|t| {
                                    if !t.contains("[ui") {
                                        return Err(tr("bu dosya bir Shero ayar dosyası değil", "this is not a Shero settings file").into());
                                    }
                                    config::parse_ui_config(&t).map_err(|e| e.to_string())
                                });
                            match parsed {
                                Ok(cfg) => {
                                    self.config = cfg;
                                    self.set_status(tr("Ayarlar içe aktarıldı", "Settings imported"), false);
                                }
                                Err(e) => self.set_status(trf!("Ayarlar okunamadı: {e}", "Could not read the settings: {e}"), true),
                            }
                        }
                    }
                    if ui.button(Icon::Export.with(ui, tr("Dışa aktar…", "Export…"))).clicked() {
                        if let Some(path) = dialog().set_file_name(tr("shero-ayarlar.toml", "shero-settings.toml")).save_file() {
                            match config::save_to(&path, &self.config) {
                                Ok(()) => self.set_status(tr("Ayarlar dışa aktarıldı", "Settings exported"), false),
                                Err(e) => self.set_status(e, true),
                            }
                        }
                    }
                });
            }
            if show("reset") {
                setting_row(ui, tokens, tr("Tüm ayarları varsayılana döndür", "Restore all settings to defaults"), false, |ui| {
                    if ui.button(Icon::Reset.with(ui, tr("Sıfırla…", "Reset…"))).clicked() {
                        let answer = rfd::MessageDialog::new()
                            .set_title(tr("Ayarları sıfırla", "Reset settings"))
                            .set_description(tr("Kısayollar dahil tüm ayarlar varsayılana dönecek. Kendi ekolayzır presetleriniz silinmez.", "All settings, including shortcuts, will return to their defaults. Your own equalizer presets are kept."))
                            .set_buttons(rfd::MessageButtons::YesNo)
                            .show();
                        if answer == rfd::MessageDialogResult::Yes {
                            self.config = UiConfig::default();
                            self.set_status(tr("Ayarlar sıfırlandı", "Settings reset"), false);
                        }
                    }
                });
            }
        });
    }

    fn appearance_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        section(ui, tokens, tr("Tema", "Theme"), &["theme", "accent", "ui_scale", "letterbox", "show_playlist", "always_on_top"], show, |ui| {
            if show("theme") {
                setting_row(ui, tokens, tr("Renk teması", "Color theme"), false, |ui| {
                    for choice in ThemeChoice::ALL.iter().rev() {
                        let selected = self.config.appearance.theme == *choice;
                        if ui.add(egui::Button::new(theme_icon(*choice).with(ui, choice.label())).selected(selected)).clicked() {
                            self.config.appearance.theme = *choice;
                        }
                    }
                });
            }
            if show("accent") {
                setting_row(ui, tokens, tr("Vurgu rengi", "Accent color"), false, |ui| {
                    if ui.add_enabled(!self.config.appearance.accent.is_empty(), egui::Button::new(tr("Tema rengi", "Theme color"))).clicked() {
                        self.config.appearance.accent.clear();
                    }
                    let mut rgb = [tokens.accent.r(), tokens.accent.g(), tokens.accent.b()];
                    if color_button(ui, tokens, &mut rgb) {
                        self.config.appearance.accent = format_hex_color(rgb);
                    }
                });
            }
            if show("ui_scale") {
                setting_row(ui, tokens, tr("Arayüz ölçeği", "Interface scale"), false, |ui| {
                    let label = |s: f32| trf!("%{:.0}", "{:.0}%", s * 100.0);
                    egui::ComboBox::from_id_salt("ui_scale").selected_text(label(self.config.appearance.ui_scale)).show_ui(ui, |ui| {
                        for s in [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0] {
                            ui.selectable_value(&mut self.config.appearance.ui_scale, s, label(s));
                        }
                    });
                });
            }
            if show("letterbox") {
                setting_row(ui, tokens, tr("Video arka planı", "Video background"), false, |ui| {
                    let text = |m: LetterboxMode| match m {
                        LetterboxMode::Black => tr("Siyah (varsayılan)", "Black (default)"),
                        LetterboxMode::Theme => tr("Tema rengi", "Theme color"),
                    };
                    ui.radio_value(&mut self.config.appearance.letterbox, LetterboxMode::Theme, text(LetterboxMode::Theme));
                    ui.radio_value(&mut self.config.appearance.letterbox, LetterboxMode::Black, text(LetterboxMode::Black));
                });
            }
            if show("show_playlist") {
                check_row(ui, tokens, tr("Oynatma listesini göster", "Show playlist"), &mut self.config.appearance.show_playlist);
            }
            if show("always_on_top") {
                check_row(ui, tokens, tr("Her zaman üstte", "Always on top"), &mut self.config.appearance.always_on_top);
            }
        });
    }

    fn playback_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        section(
            ui,
            tokens,
            tr("Donanım & Video", "Hardware & Video"),
            &["hwdec", "default_speed", "repeat"],
            show,
            |ui| {
                if show("hwdec") {
                    setting_row(ui, tokens, tr("Donanım hızlandırma (hwdec)", "Hardware decoding (hwdec)"), false, |ui| {
                        egui::ComboBox::from_id_salt("hwdec_combo")
                            .selected_text(option_label(HWDEC_OPTIONS, &self.config.playback.hwdec).to_string())
                            .show_ui(ui, |ui| {
                                for (value, label) in HWDEC_OPTIONS {
                                    ui.selectable_value(&mut self.config.playback.hwdec, value.to_string(), label.get());
                                }
                            });
                    });
                }
                if show("default_speed") {
                    setting_row(ui, tokens, tr("Varsayılan oynatma hızı", "Default playback speed"), false, |ui| {
                        ui.add(egui::Slider::new(&mut self.config.playback.default_speed, SPEED_STEPS[0] as f32..=4.0).suffix("x"));
                    });
                }
                if show("repeat") {
                    setting_row(ui, tokens, tr("Dosya bitince tekrar", "Repeat at end of file"), false, |ui| {
                        for mode in [RepeatMode::All, RepeatMode::One, RepeatMode::Off] {
                            ui.radio_value(&mut self.config.playback.repeat, mode, crate::menu::repeat_label(mode));
                        }
                    });
                }
            },
        );
        section(ui, tokens, tr("GLSL gölgelendiriciler", "GLSL shaders"), &["glsl"], show, |ui| {
            let list = &mut self.config.playback.glsl_shaders;
            let (mut remove, mut up) = (None, None);
            for (i, path) in list.iter().enumerate() {
                let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
                setting_row(ui, tokens, &name, false, |ui| {
                    if ui.button(Icon::Remove.with(ui, tr("Kaldır", "Remove"))).clicked() {
                        remove = Some(i);
                    }
                    if ui.add_enabled(i > 0, egui::Button::new(Icon::MoveUp.with(ui, tr("Yukarı", "Up")))).clicked() {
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
            row_line(ui, tokens);
            ui.add_space(8.0);
            if list.is_empty() {
                ui.label(RichText::new(tr("Etkin gölgelendirici yok.", "No active shaders.")).color(tokens.text_secondary));
                ui.add_space(8.0);
            }
            if ui.button(Icon::Add.with(ui, tr("Ekle…", "Add…"))).clicked() {
                for path in rfd::FileDialog::new().add_filter("GLSL", &["glsl", "hook"]).pick_files().unwrap_or_default() {
                    let path = path.to_string_lossy().into_owned();
                    if !list.contains(&path) {
                        list.push(path);
                    }
                }
            }
        });
        section(
            ui,
            tokens,
            tr("Ekran görüntüsü & Senkron", "Screenshots & Sync"),
            &["screenshot_dir", "screenshot_format", "sync_offset"],
            show,
            |ui| {
                if show("screenshot_dir") {
                    setting_row(ui, tokens, tr("Ekran görüntüsü klasörü", "Screenshot folder"), false, |ui| {
                        if ui.button(Icon::OpenFolder.with(ui, tr("Seç…", "Choose…"))).clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.config.playback.screenshot_dir = dir.to_string_lossy().into_owned();
                            }
                        }
                        ui.add(egui::TextEdit::singleline(&mut self.config.playback.screenshot_dir).desired_width(260.0).hint_text(tr("Varsayılan: Videolar", "Default: Videos")));
                    });
                }
                if show("screenshot_format") {
                    setting_row(ui, tokens, tr("Ekran görüntüsü biçimi", "Screenshot format"), false, |ui| {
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
                    setting_row(ui, tokens, tr("Ses-video senkron kaydırma (ms)", "Audio-video sync offset (ms)"), false, |ui| {
                        ui.add(egui::DragValue::new(&mut self.config.playback.sync_offset_ms).range(-5000..=5000).suffix(" ms"));
                    });
                }
            },
        );
    }

    fn audio_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        section(ui, tokens, tr("Ses", "Audio"), &["volume", "audio_device", "normalize"], show, |ui| {
            if show("audio_device") {
                setting_row(ui, tokens, tr("Ses çıkış cihazı", "Audio output device"), false, |ui| {
                    let devices = self.player_ref.as_ref().map(|p| p.audio_devices()).unwrap_or_default();
                    let current = self.config.audio.device.clone();
                    let shown = if current == "auto" {
                        tr("Sistem varsayılanı", "System default").to_string()
                    } else {
                        devices.iter().find(|d| d.name == current).map(|d| d.description.clone()).unwrap_or(current.clone())
                    };
                    egui::ComboBox::from_id_salt("audio_device_combo").width(300.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.config.audio.device, "auto".to_string(), tr("Sistem varsayılanı", "System default"));
                        for d in devices.iter().filter(|d| d.name != "auto") {
                            ui.selectable_value(&mut self.config.audio.device, d.name.clone(), d.description.clone());
                        }
                    });
                    if self.player_ref.is_none() {
                        ui.label(RichText::new(tr("Motor yok", "No engine")).small().color(tokens.text_secondary));
                    }
                });
            }
            if show("volume") {
                setting_row(ui, tokens, tr("Başlangıç ses seviyesi", "Initial volume"), false, |ui| {
                    let mut v = self.config.audio.volume as i32;
                    if ui.add(egui::Slider::new(&mut v, 0..=130).suffix("%")).changed() {
                        self.config.audio.volume = v.clamp(0, 130) as u8;
                    }
                });
            }
            if show("normalize") {
                check_row(ui, tokens, tr("Ses seviyesini dengele", "Normalize volume"), &mut self.config.audio.normalize);
            }
        });

        section(ui, tokens, tr("10 Bant Ekolayzır", "10-Band Equalizer"), &["eq_enabled", "eq_preamp", "eq_night", "eq_bands", "eq_presets"], show, |ui| {
            if show("eq_enabled") {
                check_row(ui, tokens, tr("Ekolayzırı kullan", "Use the equalizer"), &mut self.config.audio.eq_enabled);
            }
            if show("eq_preamp") {
                setting_row(ui, tokens, tr("Ön yükseltme", "Preamp"), false, |ui| {
                    let mut p = self.config.audio.preamp_db;
                    if ui.add(egui::Slider::new(&mut p, GAIN_MIN_DB..=GAIN_MAX_DB).suffix(" dB")).changed() {
                        self.config.audio.preamp_db = eq::clamp_gain(p);
                    }
                });
            }
            if show("eq_presets") {
                setting_row(ui, tokens, tr("Hazır ayar", "Preset"), false, |ui| {
                    let names: Vec<String> = self.presets.all().into_iter().map(|p| p.name).collect();
                    egui::ComboBox::from_id_salt("eq_preset_combo")
                        .selected_text(eq::preset_label(&self.config.audio.eq_preset))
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
                setting_row(ui, tokens, tr("Bu ayarı sakla", "Save these settings"), false, |ui| {
                    let draft_id = ui.scope_id().with("preset_draft");
                    let mut draft: String = ui.data_mut(|d| d.get_temp(draft_id).unwrap_or_default());
                    ui.add(egui::TextEdit::singleline(&mut draft).desired_width(140.0).hint_text(tr("Ayar adı", "Preset name")));
                    ui.data_mut(|d| d.insert_temp(draft_id, draft.clone()));
                    if ui.button(Icon::Save.with(ui, tr("Kaydet", "Save"))).clicked() {
                        let name = draft.trim().to_string();
                        let preset = Preset::new(name.clone(), eq_from_config(&self.config.audio));
                        let exists = self.presets.find(&name).is_some() && !PresetLibrary::is_builtin(&name);
                        let res = if exists { self.presets.update(&name, preset) } else { self.presets.add(preset) };
                        match res.and_then(|_| self.presets.save(&self.presets_path)) {
                            Ok(()) => {
                                self.config.audio.eq_preset = name.clone();
                                self.set_status(trf!("Hazır ayar kaydedildi: {name}", "Preset saved: {name}"), false);
                            }
                            Err(e) => self.set_status(e.to_string(), true),
                        }
                    }
                    let current = self.config.audio.eq_preset.clone();
                    let user = self.presets.user_presets().iter().any(|p| p.name == current);
                    if ui.add_enabled(user, egui::Button::new(Icon::Delete.with(ui, tr("Sil", "Delete")))).clicked() {
                        match self.presets.remove(&current).and_then(|_| self.presets.save(&self.presets_path)) {
                            Ok(()) => {
                                self.config.audio.eq_preset = "Flat".into();
                                self.set_status(trf!("Hazır ayar silindi: {current}", "Preset deleted: {current}"), false);
                            }
                            Err(e) => self.set_status(e.to_string(), true),
                        }
                    }
                });
            }
            if show("eq_night") {
                check_row(ui, tokens, tr("Gece modu (yüksek sesleri kısar)", "Night mode (softens loud sounds)"), &mut self.config.audio.night_mode);
            }
            if show("eq_bands") {
                row_line(ui, tokens);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    for (i, freq) in BAND_FREQUENCIES_HZ.iter().enumerate() {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let mut g = self.config.audio.eq_bands[i];
                            if ui
                                .add(egui::Slider::new(&mut g, GAIN_MIN_DB..=GAIN_MAX_DB).vertical().show_value(true))
                                .changed()
                            {
                                self.config.audio.eq_bands[i] = eq::clamp_gain(g);
                                self.config.audio.eq_preset = eq::CUSTOM_PRESET.into();
                            }
                            let label = if *freq >= 1000 { format!("{}k", freq / 1000) } else { freq.to_string() };
                            ui.label(RichText::new(label).small().color(tokens.text_secondary));
                        });
                    }
                });
            }
        });
    }

    fn subtitle_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        section(ui, tokens, tr("Görünüm", "Appearance"), &["sub_font", "sub_font_size", "sub_font_color", "sub_border"], show, |ui| {
            if show("sub_font") {
                setting_row(ui, tokens, tr("Yazı tipi", "Font"), false, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.config.subtitle.font).desired_width(200.0).hint_text(tr("Varsayılan (ör. Arial)", "Default (e.g. Arial)")));
                });
            }
            if show("sub_font_size") {
                setting_row(ui, tokens, tr("Yazı boyutu", "Font size"), false, |ui| {
                    ui.add(egui::DragValue::new(&mut self.config.subtitle.font_size).range(12..=120));
                });
            }
            if show("sub_font_color") {
                setting_row(ui, tokens, tr("Yazı rengi", "Font color"), false, |ui| {
                    let mut rgb = parse_hex_color(&self.config.subtitle.font_color).unwrap_or([255, 255, 255]);
                    if color_button(ui, tokens, &mut rgb) {
                        self.config.subtitle.font_color = format_hex_color(rgb);
                    }
                    ui.label(RichText::new(self.config.subtitle.font_color.clone()).monospace().color(tokens.text_secondary));
                });
            }
            if show("sub_border") {
                check_row(ui, tokens, tr("Yazı kenarlığı", "Text outline"), &mut self.config.subtitle.border);
            }
        });
        section(ui, tokens, tr("Dil & Dosya", "Language & Files"), &["sub_secondary", "sub_encoding", "sub_auto_scan", "sub_delay_step"], show, |ui| {
            if show("sub_secondary") {
                check_row(ui, tokens, tr("Çift altyazı", "Dual subtitles"), &mut self.config.subtitle.secondary_enabled);
            }
            if show("sub_encoding") {
                setting_row(ui, tokens, tr("UTF-8 olmayan altyazıların kodlaması", "Encoding for non-UTF-8 subtitles"), false, |ui| {
                    egui::ComboBox::from_id_salt("sub_enc")
                        .selected_text(option_label(ENCODING_OPTIONS, &self.config.subtitle.encoding).to_string())
                        .show_ui(ui, |ui| {
                            for (value, label) in ENCODING_OPTIONS {
                                ui.selectable_value(&mut self.config.subtitle.encoding, value.to_string(), label.get());
                            }
                        });
                });
            }
            if show("sub_auto_scan") {
                check_row(ui, tokens, tr("Klasörde otomatik altyazı tarama", "Find subtitles in the folder automatically"), &mut self.config.subtitle.auto_scan_folder);
            }
            if show("sub_delay_step") {
                setting_row(ui, tokens, tr("Gecikme adımı (ms)", "Delay step (ms)"), false, |ui| {
                    ui.add(egui::DragValue::new(&mut self.config.subtitle.delay_step_ms).range(10..=2000));
                });
            }
        });
    }

    fn plugin_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        if show("plugins") {
            crate::plugins::show_panel(ui, tokens, &mut self.plugins);
            ui.add_space(24.0);
        }
        section(ui, tokens, tr("Pencere", "Window"), &["plugins"], show, |ui| {
            if show("plugins") {
                setting_row(ui, tokens, tr("Eklenti yöneticisi", "Plugin manager"), false, |ui| {
                    if ui.button(Icon::CatPlugins.with(ui, tr("Ayrı pencerede aç", "Open in separate window"))).clicked() {
                        self.plugins_window = true;
                    }
                });
            }
        });
    }

    fn codec_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        if show("codecs") {
            crate::codecs::show_panel(ui, tokens, &mut self.codec);
            ui.add_space(24.0);
        }
        section(ui, tokens, tr("Pencere", "Window"), &["codecs"], show, |ui| {
            if show("codecs") {
                setting_row(ui, tokens, tr("Codec yöneticisi", "Codec manager"), false, |ui| {
                    if ui.button(Icon::CatCodecs.with(ui, tr("Ayrı pencerede aç", "Open in separate window"))).clicked() {
                        self.codecs_window = true;
                    }
                });
            }
        });
    }

    fn shortcut_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        section(ui, tokens, tr("Klavye kısayolları", "Keyboard shortcuts"), &["shortcuts"], show, |ui| {
            if !show("shortcuts") {
                return;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(Icon::Reset.with(ui, tr("Tümünü varsayılana döndür", "Restore all defaults"))).clicked() {
                    self.config.shortcuts = shortcuts::default_shortcuts();
                }
            });
            ui.add_space(6.0);
            egui::Grid::new("shortcut_grid").num_columns(4).striped(true).spacing([16.0, 6.0]).show(ui, |ui| {
                for action in ACTIONS {
                    ui.label(action.label.get());
                    let waiting = self.capture == Some(action.id);
                    let current = shortcuts::binding_for(&self.config.shortcuts, action.id).unwrap_or_default().to_string();
                    let text = if waiting { tr("Tuşa basın… (Esc: vazgeç)", "Press a key… (Esc: cancel)") } else { current.as_str() };
                    if ui.add(egui::Button::new(text).selected(waiting).min_size([190.0, 0.0].into())).clicked() {
                        self.capture = if waiting { None } else { Some(action.id) };
                    }
                    let (note, color) = if !shortcuts::is_valid_binding(&current) {
                        (tr("Geçersiz tuş", "Invalid key").to_string(), tokens.danger)
                    } else if let Some(other) = shortcuts::conflict_for(&self.config.shortcuts, action.id) {
                        (trf!("Çakışıyor: {other}", "Conflicts with: {other}"), tokens.warning)
                    } else {
                        (String::new(), tokens.text_secondary)
                    };
                    ui.label(RichText::new(note).color(color));
                    if ui.add_visible(current != action.default_key, egui::Button::new(tr("Varsayılan", "Default")).small()).clicked() {
                        self.config.shortcuts.insert(action.id.to_string(), action.default_key.to_string());
                    }
                    ui.end_row();
                }
            });
        });
    }

    fn advanced_sections(&mut self, ui: &mut egui::Ui, show: &dyn Fn(&str) -> bool, tokens: &ThemeTokens) {
        section(ui, tokens, tr("Motor & Günlük", "Engine & Logs"), &["log_level", "cache_secs", "open_logs"], show, |ui| {
            if show("log_level") {
                let restart = self.restart_differs("log_level");
                setting_row(ui, tokens, tr("Günlük ayrıntısı", "Log detail"), restart, |ui| {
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
                setting_row(ui, tokens, tr("Ağ önbelleği (sn)", "Network cache (s)"), restart, |ui| {
                    ui.add(egui::DragValue::new(&mut self.config.advanced.cache_secs).range(0..=3600));
                });
            }
            if show("open_logs") {
                setting_row(ui, tokens, tr("Günlük klasörü", "Log folder"), false, |ui| {
                    if ui.button(Icon::ShowInFolder.with(ui, tr("Aç", "Open"))).clicked() {
                        let dir = self.data_dir().join("logs");
                        if let Err(e) = crate::about::open_folder(&dir) {
                            self.set_status(e, true);
                        }
                    }
                });
            }
        });
        section(ui, tokens, tr("libmpv özel parametreleri", "Custom libmpv parameters"), &["mpv_args"], show, |ui| {
            if show("mpv_args") {
                let restart = self.restart_differs("mpv_args");
                if restart {
                    ui.label(RichText::new(tr("Yeniden başlatınca uygulanır", "Applies after a restart")).color(tokens.warning).small());
                }
                ui.label(RichText::new(tr("Satır başına bir --anahtar=değer (ör. --sub-delay=0.5)", "One --key=value per line (e.g. --sub-delay=0.5)")).color(tokens.text_secondary));
                ui.add_space(8.0);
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
