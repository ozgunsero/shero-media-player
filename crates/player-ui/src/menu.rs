//! Üst menü ve sağ tuş menüsü. İkisi de aşağıdaki aynı alt menü işlevlerini kullanır;
//! değişiklikler doğrudan `config` üzerinden yapılır, böylece ayarlar ekranı da aynı anda güncellenir.

use i18n::{tr, Language, Text};
use eframe::egui::{self, Button, PopupCloseBehavior, RichText, ScrollArea, UiKind, UiStackInfo};
use egui::containers::menu::{MenuBar, MenuConfig};
use player_core::{PresetLibrary, RepeatMode, TrackInfo, TrackKind};

use crate::app::{track_label, ShApp};
use crate::mpv_backend;
use crate::playback::{AbLoopState, SPEED_STEPS};
use crate::settings::{ENCODING_OPTIONS, HWDEC_OPTIONS, LANGUAGE_TITLE};
use crate::settings_catalog::Category;
use crate::shortcuts;
use crate::theme::{ThemeChoice, ThemeTokens};

/// (etiket, mpv `video-aspect-override` değeri)
const ASPECTS: &[(Text, &str)] = &[
    (Text("Otomatik", "Automatic"), "-1"),
    (Text("16:9", "16:9"), "16:9"),
    (Text("4:3", "4:3"), "4:3"),
    (Text("2.35:1", "2.35:1"), "2.35:1"),
];

pub fn repeat_label(mode: RepeatMode) -> &'static str {
    match mode {
        RepeatMode::Off => tr("Kapalı", "Off"),
        RepeatMode::One => tr("Tek dosya", "One file"),
        RepeatMode::All => tr("Tüm liste", "Whole list"),
    }
}

/// Onay/seçim öğeleri menüyü kapatmaz; eylem öğeleri `ui.close()` ile kapatır.
fn sticky_config() -> MenuConfig {
    MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside)
}

fn scroll_list(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ScrollArea::vertical().max_height(320.0).show(ui, add);
}

impl ShApp {
    /// `run_action` eylemini çalıştıran, güncel kısayolunu gösteren menü öğesi.
    fn action_item(&mut self, ui: &mut egui::Ui, enabled: bool, label: &str, id: &str) {
        let key = shortcuts::binding_for(&self.config.shortcuts, id).unwrap_or_default().to_string();
        if ui.add_enabled(enabled, Button::new(label).shortcut_text(key)).clicked() {
            let ctx = ui.ctx().clone();
            ui.close();
            self.run_action(&ctx, id);
        }
    }

    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui, tokens: &ThemeTokens) {
        MenuBar::new().config(sticky_config()).ui(ui, |ui| {
            ui.menu_button(tr("Dosya", "File"), |ui| {
                self.open_menu(ui);
                ui.separator();
                self.quit_item(ui);
            });
            ui.menu_button(tr("Oynatma", "Playback"), |ui| self.playback_menu(ui));
            ui.menu_button(tr("Video", "Video"), |ui| self.video_menu(ui));
            ui.menu_button(tr("Ses", "Audio"), |ui| {
                self.audio_menu(ui);
                ui.separator();
                ui.menu_button(tr("Ekolayzır", "Equalizer"), |ui| self.eq_menu(ui));
            });
            ui.menu_button(tr("Altyazı", "Subtitles"), |ui| self.subtitle_menu(ui));
            ui.menu_button(tr("Görünüm", "View"), |ui| self.view_menu(ui));
            ui.menu_button(tr("Araçlar", "Tools"), |ui| self.tool_items(ui));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for choice in ThemeChoice::ALL.iter().rev() {
                    let selected = self.config.appearance.theme == *choice;
                    let text = RichText::new(choice.label()).color(tokens.text_primary);
                    if ui.add(Button::new(text).selected(selected)).clicked() {
                        self.config.appearance.theme = *choice;
                    }
                }
                ui.label(RichText::new(tr("Tema:", "Theme:")).color(tokens.text_secondary));
            });
        });
    }

    /// Video alanının sağ tuş menüsü.
    pub(crate) fn show_context_menu(&mut self, response: &egui::Response) {
        let config = sticky_config();
        egui::Popup::context_menu(response)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .info(UiStackInfo::new(UiKind::Menu).with_tag_value(MenuConfig::MENU_CONFIG_TAG, config))
            .show(|ui| self.context_items(ui));
    }

    fn context_items(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(190.0);
        let loaded = self.player.loaded;
        let has_list = !self.playlist.items().is_empty();
        self.action_item(ui, loaded, if self.player.paused { tr("Oynat", "Play") } else { tr("Duraklat", "Pause") }, "play_pause");
        self.action_item(ui, loaded, tr("Durdur", "Stop"), "stop");
        self.action_item(ui, has_list, tr("Önceki", "Previous"), "previous");
        self.action_item(ui, has_list, tr("Sonraki", "Next"), "next");
        ui.separator();
        ui.menu_button(tr("Aç", "Open"), |ui| self.open_menu(ui));
        ui.menu_button(tr("Oynatma", "Playback"), |ui| self.playback_menu(ui));
        ui.menu_button(tr("Video", "Video"), |ui| self.video_menu(ui));
        ui.menu_button(tr("Ses", "Audio"), |ui| self.audio_menu(ui));
        ui.menu_button(tr("Ekolayzır", "Equalizer"), |ui| self.eq_menu(ui));
        ui.menu_button(tr("Altyazı", "Subtitles"), |ui| self.subtitle_menu(ui));
        ui.menu_button(tr("Görünüm", "View"), |ui| self.view_menu(ui));
        ui.separator();
        self.tool_items(ui);
        ui.separator();
        self.quit_item(ui);
    }

    fn quit_item(&mut self, ui: &mut egui::Ui) {
        if ui.button(tr("Çıkış", "Exit")).clicked() {
            ui.close();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn open_menu(&mut self, ui: &mut egui::Ui) {
        self.action_item(ui, true, tr("Dosya…", "File…"), "open_file");
        if ui.button(tr("Klasör…", "Folder…")).clicked() {
            ui.close();
            self.pick_folder();
        }
        if ui.button(tr("İnternet adresi…", "Web address…")).clicked() {
            ui.close();
            self.url_input = Some(String::new());
        }
    }

    fn tool_items(&mut self, ui: &mut egui::Ui) {
        if ui.button(tr("Eklentiler…", "Plugins…")).clicked() {
            ui.close();
            self.plugins_window = true;
        }
        if ui.button(tr("Codec Yöneticisi…", "Codec Manager…")).clicked() {
            ui.close();
            self.codecs_window = true;
        }
        self.action_item(ui, true, tr("Ayarlar…", "Settings…"), "settings");
        if ui.button(tr("Hakkında", "About")).clicked() {
            ui.close();
            self.about_open = true;
        }
    }

    fn playback_menu(&mut self, ui: &mut egui::Ui) {
        let loaded = self.player.loaded;
        ui.menu_button(tr("Hız", "Speed"), |ui| {
            for s in SPEED_STEPS {
                if ui.radio((self.player.speed - s).abs() < 1e-3, format!("{s}x")).clicked() {
                    self.set_speed(*s);
                }
            }
        });
        ui.menu_button(tr("Tekrar", "Repeat"), |ui| {
            for mode in [RepeatMode::Off, RepeatMode::One, RepeatMode::All] {
                ui.radio_value(&mut self.config.playback.repeat, mode, repeat_label(mode));
            }
        });
        let ab = match self.player.ab_loop {
            AbLoopState::Off => tr("A-B döngüsü: A noktasını koy", "A-B loop: set point A"),
            AbLoopState::SetA => tr("A-B döngüsü: B noktasını koy", "A-B loop: set point B"),
            AbLoopState::Active => tr("A-B döngüsünü kaldır", "Clear A-B loop"),
        };
        self.action_item(ui, loaded, ab, "ab_loop");
        ui.separator();
        self.action_item(ui, loaded, tr("Kare ileri", "Next frame"), "frame_step");
        self.action_item(ui, loaded, tr("Kare geri", "Previous frame"), "frame_back");
        ui.separator();
        ui.checkbox(&mut self.config.general.resume_playback, tr("Kaldığı yerden devam et", "Resume where you left off"));
    }

    fn video_menu(&mut self, ui: &mut egui::Ui) {
        let loaded = self.player.loaded;
        ui.menu_button(tr("Donanım hızlandırma", "Hardware decoding"), |ui| {
            for (value, label) in HWDEC_OPTIONS {
                ui.radio_value(&mut self.config.playback.hwdec, value.to_string(), label.get());
            }
        });
        ui.menu_button(tr("En-boy oranı", "Aspect ratio"), |ui| {
            for (label, value) in ASPECTS {
                if ui.radio(self.aspect == *value, label.get()).clicked() {
                    self.set_aspect(value);
                }
            }
        });
        ui.separator();
        self.action_item(ui, loaded, tr("Ekran görüntüsü al", "Take screenshot"), "screenshot");
        self.action_item(ui, true, if self.player.fullscreen { tr("Tam ekrandan çık", "Exit full screen") } else { tr("Tam ekran", "Full screen") }, "fullscreen");
    }

    fn audio_menu(&mut self, ui: &mut egui::Ui) {
        let tracks = self.tracks(TrackKind::Audio);
        ui.add_enabled_ui(!tracks.is_empty(), |ui| {
            ui.menu_button(tr("Ses izi", "Audio track"), |ui| {
                scroll_list(ui, |ui| {
                    for t in &tracks {
                        if ui.radio(t.selected, track_label(t)).clicked() {
                            self.set_mpv_property("aid", &t.id.to_string());
                        }
                    }
                });
            });
        });
        ui.menu_button(tr("Çıkış cihazı", "Output device"), |ui| {
            let devices = self.player_ref.as_ref().map(|p| p.audio_devices()).unwrap_or_default();
            scroll_list(ui, |ui| {
                ui.radio_value(&mut self.config.audio.device, "auto".to_string(), tr("Sistem varsayılanı", "System default"));
                for d in devices.iter().filter(|d| d.name != "auto") {
                    ui.radio_value(&mut self.config.audio.device, d.name.clone(), &d.description);
                }
            });
        });
        ui.separator();
        let mut muted = self.player.muted;
        if ui.checkbox(&mut muted, tr("Sessiz", "Mute")).changed() {
            self.set_muted(muted);
        }
        ui.checkbox(&mut self.config.audio.normalize, tr("Ses seviyesini dengele", "Normalize volume"));
        ui.checkbox(&mut self.config.audio.night_mode, tr("Gece modu", "Night mode"));
        ui.separator();
        let delay = &mut self.config.playback.sync_offset_ms;
        ui.horizontal(|ui| {
            ui.label(tr("Ses gecikmesi", "Audio delay"));
            if ui.button("−").clicked() {
                *delay -= 50;
            }
            ui.monospace(format!("{delay} ms"));
            if ui.button("+").clicked() {
                *delay += 50;
            }
            if ui.button(tr("Sıfırla", "Reset")).clicked() {
                *delay = 0;
            }
        });
    }

    fn eq_menu(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.config.audio.eq_enabled, tr("Açık", "On"));
        ui.separator();
        let (builtin, user): (Vec<_>, Vec<_>) =
            self.presets.all().into_iter().partition(|p| PresetLibrary::is_builtin(&p.name));
        for (title, list) in [(tr("Hazır presetler", "Built-in presets"), builtin), (tr("Kendi presetlerim", "My presets"), user)] {
            ui.add_enabled_ui(!list.is_empty(), |ui| {
                ui.menu_button(title, |ui| {
                    scroll_list(ui, |ui| {
                        for p in &list {
                            if ui.radio(self.config.audio.eq_preset == p.name, &p.name).clicked() {
                                self.apply_preset(p);
                            }
                        }
                    });
                });
            });
        }
        ui.separator();
        if ui.button(tr("Ekolayzırı aç…", "Open equalizer…")).clicked() {
            ui.close();
            self.settings_open = true;
            self.settings_query.clear();
            self.settings_category = Category::Audio;
        }
    }

    fn subtitle_menu(&mut self, ui: &mut egui::Ui) {
        let tracks: Vec<TrackInfo> = self.tracks(TrackKind::Subtitle);
        self.sync_subtitle_selection();
        let (primary, secondary) = (self.subs.primary, self.subs.secondary);
        ui.add_enabled_ui(!tracks.is_empty(), |ui| {
            ui.menu_button(tr("Birincil altyazı (altta)", "Primary subtitle (bottom)"), |ui| {
                scroll_list(ui, |ui| {
                    if ui.radio(primary.is_none(), tr("Kapalı", "Off")).clicked() {
                        self.subs.set_primary(None);
                        self.apply_subtitles();
                    }
                    for t in &tracks {
                        if ui.radio(primary == Some(t.id), track_label(t)).clicked() {
                            self.subs.set_primary(Some(t.id));
                            self.apply_subtitles();
                        }
                    }
                });
            });
            ui.menu_button(tr("İkincil altyazı (üstte)", "Secondary subtitle (top)"), |ui| {
                scroll_list(ui, |ui| {
                    if ui.radio(secondary.is_none(), tr("Kapalı", "Off")).clicked() {
                        self.config.subtitle.secondary_enabled = false;
                        self.apply_subtitles();
                    }
                    for t in tracks.iter().filter(|t| Some(t.id) != primary) {
                        if ui.radio(secondary == Some(t.id), track_label(t)).clicked() {
                            self.config.subtitle.secondary_enabled = true;
                            match self.subs.set_secondary(Some(t.id)) {
                                Ok(()) => self.apply_subtitles(),
                                Err(e) => self.set_status(e.to_string(), true),
                            }
                        }
                    }
                });
            });
        });
        if ui.add_enabled(self.player.loaded, Button::new(tr("Dosyadan ekle…", "Add from file…"))).clicked() {
            ui.close();
            self.add_external_subtitle();
        }
        ui.separator();
        ui.menu_button(tr("Karakter kodlaması", "Character encoding"), |ui| {
            for (value, label) in ENCODING_OPTIONS {
                ui.radio_value(&mut self.config.subtitle.encoding, value.to_string(), label.get());
            }
        });
        let size = &mut self.config.subtitle.font_size;
        ui.horizontal(|ui| {
            ui.label(tr("Boyut", "Size"));
            if ui.button("−").clicked() {
                *size = size.saturating_sub(2).max(12);
            }
            ui.monospace(size.to_string());
            if ui.button("+").clicked() {
                *size = (*size + 2).min(120);
            }
        });
        let Some(player) = self.player_ref.clone() else {
            return;
        };
        let step = self.config.subtitle.delay_step_ms.max(1) as i64;
        let delay = (player.get_f64("sub-delay").unwrap_or(0.0) * 1000.0).round() as i64;
        let mut change = None;
        ui.horizontal(|ui| {
            ui.label(tr("Gecikme", "Delay"));
            if ui.button("−").clicked() {
                change = Some(-step);
            }
            ui.monospace(format!("{delay} ms"));
            if ui.button("+").clicked() {
                change = Some(step);
            }
            if ui.button(tr("Sıfırla", "Reset")).clicked() {
                change = Some(-delay);
            }
        });
        if let Some(delta) = change {
            let result = mpv_backend::nudge_subtitle_delay(&player, delta);
            self.report(result);
        }
    }

    fn view_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(LANGUAGE_TITLE, |ui| {
            for language in Language::ALL {
                ui.radio_value(&mut self.config.general.language, language, language.label());
            }
        });
        ui.separator();
        for choice in ThemeChoice::ALL {
            let label = match choice {
                ThemeChoice::Dark => tr("Koyu tema", "Dark theme"),
                ThemeChoice::Light => tr("Açık tema", "Light theme"),
                ThemeChoice::System => tr("Sistem teması", "System theme"),
            };
            ui.radio_value(&mut self.config.appearance.theme, choice, label);
        }
        ui.separator();
        ui.checkbox(&mut self.config.appearance.show_playlist, tr("Oynatma listesi", "Playlist"));
        ui.checkbox(&mut self.config.appearance.always_on_top, tr("Her zaman üstte", "Always on top"));
    }
}
