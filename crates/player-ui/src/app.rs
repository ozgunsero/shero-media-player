//! Ana uygulama durumu ve pencere düzeni.

use i18n::{tr, trf};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, Key, RichText, Sense, ViewportBuilder, ViewportId};

use crate::about;
use crate::mpv_backend::{self, MpvBackend};
use crate::video::{self, Engine, SharedVideo};
use std::sync::{Arc, Mutex};
use player_core::{Preset, PresetLibrary, Player, RepeatMode, ResumeStore, SubtitleSelection, TrackKind};
use crate::icons::{icon_button, toggle_button, volume_button, Icon, VolumeAnimation, TEXT_ICON};
use crate::host_bridge::{self, BridgeCommand, BridgeHandle, BridgeState};
use crate::codecs::CodecController;
use crate::plugins::PluginsController;
use crate::config::{self, UiConfig};
use crate::playback::{self, AbLoopState, PlaybackBackend, PlaybackResult, UnavailableBackend};
use crate::playlist::{Playlist, PlaylistItem, MEDIA_EXTENSIONS};
use crate::settings_catalog::Category;
use crate::shortcuts::{self, ACTIONS};
use crate::theme::{self, ThemeTokens};

/// Motor çağrısını yapar ve sonucu durum satırına yansıtır. (Makro: çağrı ile
/// `self` üzerindeki mutable ödünç alma çakışmasını önler.)
macro_rules! engine {
    ($this:ident, $call:expr) => {{
        let result = $call;
        $this.report(result)
    }};
}

pub const APP_TITLE: &str = "Shero Media Player";

/// Oynatıcının o anki çalışma zamanı durumu (kalıcı değil).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerState {
    pub loaded: bool,
    pub paused: bool,
    pub position: f64,
    pub duration: f64,
    pub speed: f64,
    pub volume: u8,
    pub muted: bool,
    pub ab_loop: AbLoopState,
    pub fullscreen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub error: bool,
}

pub struct ShApp {
    pub(crate) config: UiConfig,
    /// Diske son yazılan hali; farklıysa otomatik kaydedilir.
    saved: UiConfig,
    /// Uygulama açılışındaki değerler (yeniden başlatma rozeti için).
    pub(crate) launch: UiConfig,
    pub(crate) config_path: PathBuf,
    pub(crate) playlist: Playlist,
    pub(crate) backend: Box<dyn PlaybackBackend>,
    pub(crate) player: PlayerState,
    pub(crate) status: Option<Status>,
    applied_theme: Option<crate::config::AppearanceSettings>,
    /// Ekran bildiriminin (OSD) kaybolacağı an.
    osd_until: Option<Instant>,
    /// Motora yüklenen dosya. Listedeki seçim ondan önce değişebildiği için ayrı tutulur.
    playing: Option<String>,
    /// Önceki karede menü açık mıydı? Menüyü kapatan tıklama filmi duraklatmasın.
    popup_was_open: bool,
    /// Açılması beklenen dosya (loadfile eşzamansızdır).
    opening: Option<Instant>,
    /// Dosya sonu olayı işlendi mi?
    finished: bool,
    pub(crate) aspect: String,
    /// Yeni tuşu beklenen kısayol eylemi.
    pub(crate) capture: Option<&'static str>,
    pub(crate) settings_open: bool,
    pub(crate) settings_category: Category,
    pub(crate) settings_query: String,
    pub(crate) about_open: bool,
    pub(crate) url_input: Option<String>,
    pub(crate) plugins_window: bool,
    pub(crate) codecs_window: bool,
    pub(crate) codec: CodecController,
    pub(crate) update: crate::update::UpdateController,
    /// Codec penceresi ilk karesinde öne getirilsin mi?
    focus_codecs: bool,
    pub(crate) plugins: PluginsController,
    pub(crate) logo: Option<eframe::egui::TextureHandle>,
    /// Ses tekerleğinin henüz tam yüzdeye ulaşmamış kısmı.
    wheel_rest: f32,
    volume_animation: VolumeAnimation,
    pub(crate) bridge: BridgeHandle,
    pub(crate) app_icon: Option<std::sync::Arc<eframe::egui::IconData>>,
    pub(crate) video: Option<Arc<Mutex<SharedVideo>>>,
    pub(crate) player_ref: Option<Arc<Player>>,
    applied_mpv: Option<(crate::config::AudioSettings, crate::config::SubtitleSettings, crate::config::PlaybackSettings)>,
    /// Son kalınan yer kayıtları (`resume.json`).
    pub(crate) resume: ResumeStore,
    pub(crate) resume_path: PathBuf,
    /// Dosya yüklendikten sonra uygulanacak konum (sn).
    pending_seek: Option<f64>,
    /// Seçili birincil/ikincil altyazı izleri (oturum içi).
    pub(crate) subs: SubtitleSelection,
    /// Yerleşik + kullanıcı EQ presetleri (`eq_presets.json`).
    pub(crate) presets: PresetLibrary,
    pub(crate) presets_path: PathBuf,
    resume_timer: f32,
    /// Ekran görüntüsü klasörü/biçimi son uygulananı (değişince motor yeniden kurulur).
    applied_shot: (String, String),
    /// Dosya başına bir kez hwdec-current günlüğe yazılır.
    hwdec_logged: bool,
    applied_top: Option<bool>,
    /// Dönüştürülmüş (UTF-8) altyazı kopyaları.
    pub(crate) subtitle_cache: PathBuf,
}

impl ShApp {
    pub fn new(config: UiConfig, config_path: PathBuf) -> Self {
        Self::with_backend(config, config_path, Box::new(UnavailableBackend))
    }

    /// Test edilebilir kurucu: gerçek motor yerine herhangi bir `PlaybackBackend` verilebilir.
    pub fn with_backend(config: UiConfig, config_path: PathBuf, backend: Box<dyn PlaybackBackend>) -> Self {
        let player = PlayerState {
            loaded: false,
            paused: true,
            position: 0.0,
            duration: 0.0,
            speed: config.playback.default_speed as f64,
            volume: config.audio.volume,
            muted: false,
            ab_loop: AbLoopState::Off,
            fullscreen: false,
        };
        let config_dir = config_path.parent().map(PathBuf::from).unwrap_or_else(crate::config::app_config_dir);
        let codec = CodecController::new(codec_manager::default_cache_dir());
        let bridge = host_bridge::new_handle();
        let plugins = PluginsController::new(&config_dir, bridge.clone());
        Self {
            codec,
            update: Default::default(),
            focus_codecs: false,
            plugins,
            logo: None,
            wheel_rest: 0.0,
            volume_animation: VolumeAnimation::default(),
            bridge,
            app_icon: None,
            video: None,
            player_ref: None,
            applied_mpv: None,
            resume: ResumeStore::load(&config_dir.join("resume.json")).unwrap_or_else(|_| ResumeStore::new()),
            resume_path: config_dir.join("resume.json"),
            pending_seek: None,
            subs: SubtitleSelection::default(),
            presets: PresetLibrary::load(&config_dir.join("eq_presets.json")).unwrap_or_else(|_| PresetLibrary::new()),
            presets_path: config_dir.join("eq_presets.json"),
            resume_timer: 0.0,
            applied_shot: (String::new(), String::new()),
            hwdec_logged: false,
            applied_top: None,
            subtitle_cache: config_dir.join("subtitle-cache"),
            saved: config.clone(),
            launch: config.clone(),
            config,
            config_path,
            playlist: Playlist::default(),
            backend,
            player,
            status: None,
            applied_theme: None,
            osd_until: None,
            playing: None,
            popup_was_open: false,
            opening: None,
            finished: false,
            aspect: "-1".into(),
            capture: None,
            settings_open: false,
            settings_category: Category::General,
            settings_query: String::new(),
            about_open: false,
            url_input: None,
            plugins_window: false,
            codecs_window: false,
        }
    }

    /// Uygulama gerçekten açılırken bir kez çağrılır: sürüm denetimi ve kurulumdan
    /// sonraki ilk açılışta codec'lerin hazırlanması.
    pub fn on_launch(&mut self) {
        if self.config.general.check_updates {
            self.update.check();
        }
        let exe_dir = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_path_buf()));
        if let (Some(exe_dir), Some(data_dir)) = (exe_dir, self.config_path.parent()) {
            if crate::update::take_first_run(&exe_dir, data_dir) {
                self.codec.prepare_all = true;
                self.codecs_window = true;
                self.focus_codecs = true;
            }
        }
    }

    /// libmpv oynatma motorunu bağlar (render modunda). Ayarlar hemen uygulanır.
    pub fn attach_engine(&mut self, engine: Engine) {
        self.backend = Box::new(MpvBackend::new(engine.player.clone(), &self.config));
        self.player_ref = Some(engine.player.clone());
        self.video = Some(engine.video);
        self.applied_shot = (self.config.playback.screenshot_dir.clone(), self.config.playback.screenshot_format.clone());
        self.apply_engine_settings(&engine.player);
        let volume = self.config.audio.volume;
        self.set_volume(volume as i32);
        self.player.speed = self.config.playback.default_speed as f64;
        let speed = self.player.speed;
        self.set_speed(speed);
    }

    fn apply_engine_settings(&mut self, player: &Player) {
        // Reddedilen değer her karede yeniden denenmesin diye hata olsa da işaretlenir.
        self.applied_mpv = Some((self.config.audio.clone(), self.config.subtitle.clone(), self.config.playback.clone()));
        if let Err(e) = mpv_backend::apply_settings(player, &self.config) {
            self.set_status(e.to_string(), true);
        }
    }

    /// Açılan dosyanın yan altyazılarını (aynı klasör) libmpv'ye ekler.
    fn auto_load_subtitles(&mut self, source: &str) {
        let Some(player) = self.player_ref.clone() else {
            return;
        };
        if player_core::is_url(source) {
            return;
        }
        let cache = self.subtitle_cache.clone();
        if let Err(e) = crate::subtitles::add_candidates(&player, std::path::Path::new(source), &self.config, &cache) {
            tracing::warn!("altyazı adayları eklenemedi: {e}");
        }
    }

    /// Birincil/ikincil altyazı seçimini libmpv'ye uygular. `secondary_enabled` kapalıysa ikincil kapalı kalır.
    pub(crate) fn apply_subtitles(&mut self) {
        if !self.config.subtitle.secondary_enabled {
            self.subs.secondary = None;
        }
        if let Some(player) = self.player_ref.clone() {
            if let Err(e) = player.set_subtitles(&self.subs) {
                self.set_status(e.to_string(), true);
            }
        }
    }

    /// Mevcut konumu `resume.json`'a yazar (kaydedilecek bir kaynak ve konum varsa).
    pub(crate) fn save_resume(&mut self) {
        // Dosya açılırken ya da kayıtlı konuma sarılırken okunan konum henüz geçerli değildir.
        if !self.player.loaded || !self.config.general.resume_playback || self.opening.is_some() || self.pending_seek.is_some() {
            return;
        }
        let Some(source) = self.playing.clone() else {
            return;
        };
        if self.resume.record(&source, self.player.position, self.player.duration) {
            if let Err(e) = self.resume.save(&self.resume_path) {
                tracing::warn!("kalınan yer kaydedilemedi: {e}");
            }
        }
    }

    /// Oynatıcı durumunu libmpv'den okur; bekleyen konum/ayarları uygular.
    fn sync_engine(&mut self, dt: f32) {
        let Some(player) = self.player_ref.clone() else {
            return;
        };
        if self.player.loaded {
            let s = player.snapshot();
            self.player.position = s.position_secs;
            self.player.duration = s.duration_secs;
            let finished = s.status == player_core::PlaybackStatus::Finished;
            self.player.paused = finished || s.status == player_core::PlaybackStatus::Paused;
            if let Some(since) = self.opening {
                let source = self.playlist.current().map(|i| i.source.clone()).unwrap_or_default();
                let idle = s.status == player_core::PlaybackStatus::Idle;
                // `path` kontrolü, önceki dosyanın değerlerinin yenisi sanılmasını önler.
                let same = player.get_property("path").is_some_and(|p| same_location(&p, &source)) || since.elapsed().as_secs() >= 5;
                let has_tracks = player.get_f64("track-list/count").unwrap_or(0.0) > 0.0;
                if !idle && same && has_tracks {
                    self.opening = None;
                    self.finished = false;
                    self.on_file_ready(&source);
                } else if idle && since.elapsed().as_secs() >= 2 {
                    self.opening = None;
                    self.player.loaded = false;
                    self.set_status(trf!("Açılamadı: {source}", "Could not open: {source}"), true);
                }
                return;
            }
            if finished != self.finished {
                self.finished = finished;
                if finished {
                    self.on_finished();
                    return;
                }
            }
            if !self.hwdec_logged && self.player.duration > 0.0 {
                self.hwdec_logged = true;
                tracing::info!(
                    hwdec_config = %self.config.playback.hwdec,
                    hwdec_current = ?player.get_property("hwdec-current"),
                    vo = ?player.get_property("current-vo"),
                    "video kod çözücü durumu"
                );
            }
            if let Some(target) = self.pending_seek {
                if self.player.duration > 0.0 {
                    // Henüz sarılamıyorsa sonraki karede yeniden denenir.
                    if player.seek_absolute(target).is_ok() {
                        self.set_status(trf!("Kalınan yerden devam: {}", "Resuming at {}", playback::format_time(target)), false);
                        self.pending_seek = None;
                    }
                }
            }
            self.resume_timer += dt;
            if self.resume_timer >= 5.0 {
                self.resume_timer = 0.0;
                self.save_resume();
            }
        }
        let shot = (self.config.playback.screenshot_dir.clone(), self.config.playback.screenshot_format.clone());
        if self.applied_shot != shot {
            self.applied_shot = shot;
            self.backend = Box::new(MpvBackend::new(player.clone(), &self.config));
        }
        let current = (&self.config.audio, &self.config.subtitle, &self.config.playback);
        if self.applied_mpv.as_ref().map(|(a, s, p)| (a, s, p)) != Some(current) {
            let encoding_changed = self.applied_mpv.as_ref().is_some_and(|(_, s, _)| s.encoding != self.config.subtitle.encoding);
            self.apply_engine_settings(&player);
            if encoding_changed && self.player.loaded {
                self.reload_current();
            }
        }
    }

    pub(crate) fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some(Status { text: text.into(), error });
        self.osd_until = Some(Instant::now() + Duration::from_millis(if error { 6000 } else { 1800 }));
    }

    /// Motor sonucunu UI durumuna çevirir; hata varsa durum satırında gösterir.
    pub(crate) fn report<T>(&mut self, result: PlaybackResult<T>) -> Option<T> {
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                tracing::warn!("{e}");
                self.set_status(e.to_string(), true);
                None
            }
        }
    }

    /// Komut satırından: dosya, adres ya da klasör.
    pub(crate) fn open_initial(&mut self, source: &str) {
        let path = PathBuf::from(source);
        if !path.is_dir() {
            self.open_source(source);
        } else if self.playlist.add_paths(&[path]) > 0 {
            self.playlist.select(0);
            self.play_current();
        }
    }

    pub(crate) fn open_source(&mut self, source: &str) {
        let item = PlaylistItem::from_source(source);
        if self.config.general.add_to_playlist_on_open {
            self.playlist.push(item);
            let last = self.playlist.items().len() - 1;
            self.playlist.select(last);
        } else {
            self.playlist.clear();
            self.playlist.push(item);
            self.playlist.select(0);
        }
        self.play_current();
    }

    pub(crate) fn play_current(&mut self) {
        let Some(source) = self.playlist.current().map(|i| i.source.clone()) else {
            return;
        };
        self.save_resume();
        match self.backend.load(&source) {
            Ok(()) => {
                self.playing = Some(source.clone());
                self.player.loaded = true;
                self.player.paused = false;
                self.player.position = 0.0;
                self.pending_seek = if self.config.general.resume_playback {
                    self.resume.position_for(&source).filter(|p| *p > 5.0)
                } else {
                    None
                };
                self.hwdec_logged = false;
                self.player.ab_loop = AbLoopState::Off;
                self.opening = Some(Instant::now());
                self.subs = SubtitleSelection::default();
                if let Some(player) = self.player_ref.clone() {
                    // Önceki dosyada seçilen iz numaraları yeni dosyaya taşınmasın.
                    for (name, value) in [("aid", "auto"), ("sid", "auto"), ("secondary-sid", "no")] {
                        let _ = player.set_property(name, value);
                    }
                }
                let title = self.playlist.current().map(|i| i.title.clone()).unwrap_or(source);
                self.set_status(title, false);
            }
            Err(e) => {
                self.player.loaded = false;
                self.set_status(e.to_string(), true);
            }
        }
    }

    pub(crate) fn toggle_pause(&mut self) {
        if !self.player.loaded {
            return;
        }
        if self.finished {
            self.restart_current();
            return;
        }
        let target = !self.player.paused;
        if engine!(self, self.backend.set_paused(target)).is_some() {
            self.player.paused = target;
        }
    }

    pub(crate) fn seek_relative(&mut self, delta: f64) {
        if !self.player.loaded {
            return;
        }
        if engine!(self, self.backend.seek_relative_secs(delta)).is_some() {
            self.player.position = (self.player.position + delta).max(0.0);
        }
    }

    pub(crate) fn set_volume(&mut self, volume: i32) {
        let v = volume.clamp(0, 130) as u8;
        if engine!(self, self.backend.set_volume(v)).is_some() {
            self.player.volume = v;
        }
    }

    pub(crate) fn set_muted(&mut self, muted: bool) {
        if engine!(self, self.backend.set_muted(muted)).is_some() {
            self.player.muted = muted;
        }
    }

    pub(crate) fn set_speed(&mut self, speed: f64) {
        if engine!(self, self.backend.set_speed(speed)).is_some() {
            self.player.speed = speed;
        }
    }

    pub(crate) fn stop(&mut self) {
        if !self.player.loaded {
            return;
        }
        self.save_resume();
        self.opening = None;
        if engine!(self, self.backend.stop()).is_some() {
            self.player.loaded = false;
            self.player.paused = true;
            self.player.ab_loop = AbLoopState::Off;
            self.player.position = 0.0;
        }
    }

    pub(crate) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.player.fullscreen = !self.player.fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.player.fullscreen));
    }

    pub(crate) fn pick_files(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title(tr("Medya dosyası seç", "Choose media files"))
            .add_filter(tr("Medya", "Media"), MEDIA_EXTENSIONS)
            .pick_files();
        if let Some(paths) = picked {
            let mut paths = paths.iter().map(|p| p.to_string_lossy().into_owned());
            if let Some(first) = paths.next() {
                self.open_source(&first);
            }
            for rest in paths {
                self.playlist.push(PlaylistItem::from_source(&rest));
            }
        }
    }

    pub(crate) fn pick_folder(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().set_title(tr("Klasör seç", "Choose a folder")).pick_folder() {
            let added = self.playlist.add_paths(std::slice::from_ref(&dir));
            self.set_status(trf!("{added} medya dosyası eklendi: {}", "{added} media files added: {}", dir.display()), false);
            if !self.player.loaded && self.playlist.current_index().is_none() && added > 0 {
                self.playlist.select(0);
                self.play_current();
            }
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if dropped.is_empty() {
            return;
        }
        // Filmin üstüne bırakılan altyazı dosyası doğrudan eklenir.
        if let (true, Some(player), [path]) = (self.player.loaded, self.player_ref.clone(), dropped.as_slice()) {
            if player_core::is_subtitle_path(path) {
                match crate::subtitles::add_selected(&player, path, &self.config, &self.subtitle_cache) {
                    Ok(()) => self.set_status(tr("Altyazı eklendi", "Subtitle added"), false),
                    Err(e) => self.set_status(e.to_string(), true),
                }
                return;
            }
        }
        let first_new = self.playlist.items().len();
        let added = self.playlist.add_paths(&dropped);
        if added == 0 {
            self.set_status(tr("Bırakılan öğelerde medya dosyası bulunamadı", "No media files found in the dropped items"), true);
        } else if !self.player.loaded {
            self.playlist.select(first_new);
            self.play_current();
        } else {
            self.set_status(trf!("{added} öğe oynatma listesine eklendi", "{added} items added to the playlist"), false);
        }
    }

    /// "Yeni tuş ata" beklerken basılan tuşu kısayol olarak kaydeder.
    fn capture_shortcut(&mut self, ctx: &egui::Context, id: &'static str) {
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        let Some((key, m)) = pressed else {
            return;
        };
        self.capture = None;
        if key == Key::Escape {
            return;
        }
        let mut text = String::new();
        for (on, name) in [(m.ctrl, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")] {
            if on {
                text.push_str(name);
            }
        }
        text.push_str(key.name());
        self.config.shortcuts.insert(id.to_string(), text);
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.capture {
            if self.settings_open {
                self.capture_shortcut(ctx, id);
                return;
            }
            self.capture = None;
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if self.player.fullscreen && !egui::Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.toggle_fullscreen(ctx);
        }
        let mut triggered: Vec<&'static str> = Vec::new();
        for action in ACTIONS {
            let Some(text) = shortcuts::binding_for(&self.config.shortcuts, action.id) else {
                continue;
            };
            let Some(parsed) = shortcuts::parse_shortcut(text) else {
                continue;
            };
            let Some(key) = key_from_text(&parsed.key) else {
                continue;
            };
            let hit = ctx.input(|i| {
                i.key_pressed(key)
                    && i.modifiers.ctrl == parsed.ctrl
                    && i.modifiers.shift == parsed.shift
                    && i.modifiers.alt == parsed.alt
            });
            if hit {
                triggered.push(action.id);
            }
        }
        for id in triggered {
            self.run_action(ctx, id);
        }
        let pressed: Vec<Key> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, .. } => Some(*key),
                    _ => None,
                })
                .collect()
        });
        for key in pressed {
            self.plugins.dispatch_key(&format!("{key:?}"));
        }
    }

    /// Oynatıcı durumunu eklenti köprüsüne yazar, eklenti zamanlayıcılarını işletir ve
    /// eklentilerin istediği komutları/OSD mesajlarını uygular.
    fn sync_plugins(&mut self, ctx: &egui::Context) {
        let playback = if !self.player.loaded {
            plugin_wasm::PlaybackState::Stopped
        } else if self.player.paused {
            plugin_wasm::PlaybackState::Paused
        } else {
            plugin_wasm::PlaybackState::Playing
        };
        host_bridge::publish_state(
            &self.bridge,
            BridgeState {
                playback,
                position_ms: (self.player.position * 1000.0) as i64,
                duration_ms: (self.player.duration * 1000.0) as i64,
                subtitle: self.player_ref.as_ref().filter(|_| self.player.loaded).and_then(|p| p.get_property("sub-text")),
                ..BridgeState::default()
            },
        );
        self.plugins.tick();
        let (commands, osd) = host_bridge::drain(&self.bridge);
        for cmd in commands {
            match cmd {
                BridgeCommand::Play => {
                    if self.player.loaded && self.player.paused {
                        self.toggle_pause();
                    }
                }
                BridgeCommand::Pause => {
                    if self.player.loaded && !self.player.paused {
                        self.toggle_pause();
                    }
                }
                BridgeCommand::SeekMs(ms) => {
                    let target = ms as f64 / 1000.0;
                    if engine!(self, self.backend.seek_absolute_secs(target)).is_some() {
                        self.player.position = target;
                    }
                }
            }
        }
        if let Some(text) = osd.last() {
            self.set_status(text.clone(), false);
        }
        if self.plugins.has_running_plugins() {
            // Zamanlayıcılar boşta da çalışsın; çizim yalnızca bu aralıkta tetiklenir.
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    pub(crate) fn ensure_logo(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if self.logo.is_none() {
            let bytes = include_bytes!("../../../assets/logo.png");
            match eframe::icon_data::from_png_bytes(bytes) {
                Ok(icon) => {
                    let size = [icon.width as usize, icon.height as usize];
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
                    self.logo = Some(ctx.load_texture("shero-logo", image, egui::TextureOptions::LINEAR));
                }
                Err(e) => tracing::warn!("logo çözülemedi: {e}"),
            }
        }
        self.logo.as_ref().map(|t| t.id())
    }

    pub(crate) fn run_action(&mut self, ctx: &egui::Context, id: &str) {
        match id {
            "play_pause" => self.toggle_pause(),
            "stop" => self.stop(),
            "seek_back" => self.seek_relative(-5.0),
            "seek_forward" => self.seek_relative(5.0),
            "seek_back_long" => self.seek_relative(-30.0),
            "seek_forward_long" => self.seek_relative(30.0),
            "volume_up" => {
                self.set_volume(self.player.volume as i32 + 5);
                self.set_status(trf!("Ses: %{}", "Volume: {}%", self.player.volume), false);
            }
            "volume_down" => {
                self.set_volume(self.player.volume as i32 - 5);
                self.set_status(trf!("Ses: %{}", "Volume: {}%", self.player.volume), false);
            }
            "mute" => {
                self.set_muted(!self.player.muted);
                self.set_status(if self.player.muted { tr("Sessiz", "Muted") } else { tr("Ses açık", "Sound on") }, false);
            }
            "speed_up" => {
                self.set_speed(playback::step_speed(self.player.speed, true));
                self.set_status(trf!("Hız: {}x", "Speed: {}x", self.player.speed), false);
            }
            "speed_down" => {
                self.set_speed(playback::step_speed(self.player.speed, false));
                self.set_status(trf!("Hız: {}x", "Speed: {}x", self.player.speed), false);
            }
            "speed_reset" => {
                self.set_speed(1.0);
                self.set_status(trf!("Hız: {}x", "Speed: {}x", self.player.speed), false);
            }
            "frame_step" => {
                engine!(self, self.backend.frame_step(true));
            }
            "frame_back" => {
                engine!(self, self.backend.frame_step(false));
            }
            "ab_loop" => {
                if let Some(state) = engine!(self, self.backend.toggle_ab_loop()) {
                    self.player.ab_loop = state;
                    let text = match state {
                        AbLoopState::Off => tr("A-B döngüsü kapalı", "A-B loop off"),
                        AbLoopState::SetA => tr("A noktası kondu", "Point A set"),
                        AbLoopState::Active => tr("A-B döngüsü açık", "A-B loop on"),
                    };
                    self.set_status(text, false);
                }
            }
            "screenshot" => {
                if let Some(path) = engine!(self, self.backend.screenshot()) {
                    self.set_status(trf!("Ekran görüntüsü kaydedildi: {path}", "Screenshot saved: {path}"), false);
                }
            }
            "fullscreen" => self.toggle_fullscreen(ctx),
            "playlist" => self.config.appearance.show_playlist = !self.config.appearance.show_playlist,
            "open_file" => self.pick_files(),
            "next" => {
                if self.playlist.next().is_some() {
                    self.play_current();
                }
            }
            "previous" => {
                if self.playlist.previous().is_some() {
                    self.play_current();
                }
            }
            "settings" => self.settings_open = true,
            _ => {}
        }
    }

    fn save_if_changed(&mut self) {
        if self.config != self.saved {
            match config::save_to(&self.config_path, &self.config) {
                Ok(()) => self.saved = self.config.clone(),
                Err(e) => self.set_status(trf!("Ayarlar kaydedilemedi: {e}", "Could not save settings: {e}"), true),
            }
        }
    }

    /// Presetini EQ ayarlarına uygular (ses ayarları ve config güncellenir; libmpv'ye sync'te gider).
    pub(crate) fn apply_preset(&mut self, p: &Preset) {
        self.config.audio.eq_bands = p.eq.bands_db;
        self.config.audio.preamp_db = p.eq.preamp_db;
        self.config.audio.night_mode = p.eq.night_mode;
        self.config.audio.eq_preset = p.name.clone();
    }

    pub(crate) fn add_external_subtitle(&mut self) {
        let Some(player) = self.player_ref.clone() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Altyazı", "Subtitles"), player_core::subtitle::SUBTITLE_EXTENSIONS.as_slice())
            .pick_file()
        else {
            return;
        };
        match crate::subtitles::add_selected(&player, &path, &self.config, &self.subtitle_cache) {
            Ok(()) => self.set_status(trf!("Altyazı eklendi: {}", "Subtitle added: {}", path.display()), false),
            Err(e) => self.set_status(e.to_string(), true),
        }
    }

    /// Açık dosyanın verilen türdeki izleri.
    pub(crate) fn tracks(&self, kind: TrackKind) -> Vec<player_core::TrackInfo> {
        match &self.player_ref {
            Some(p) if self.player.loaded => p.tracks().into_iter().filter(|t| t.kind == kind).collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn set_mpv_property(&mut self, name: &str, value: &str) -> bool {
        let Some(player) = self.player_ref.clone() else {
            return false;
        };
        match player.set_property(name, value) {
            Ok(()) => true,
            Err(e) => {
                self.set_status(e.to_string(), true);
                false
            }
        }
    }

    pub(crate) fn set_aspect(&mut self, value: &str) {
        if self.set_mpv_property("video-aspect-override", value) {
            self.aspect = value.to_string();
        }
    }

    /// libmpv'nin kendi seçtiği izleri de kapsayacak şekilde seçimi günceller; yoksa ikincil
    /// altyazı seçilirken birincil yanlışlıkla kapanırdı.
    pub(crate) fn sync_subtitle_selection(&mut self) {
        let Some(player) = self.player_ref.clone() else {
            return;
        };
        let id = |name: &str| player.get_property(name).and_then(|v| v.parse::<i64>().ok());
        let mut subs = SubtitleSelection::default();
        subs.set_primary(id("sid"));
        let _ = subs.set_secondary(id("secondary-sid"));
        self.subs = subs;
    }

    /// Dosya gerçekten açıldıktan sonra: yan altyazıları ekler, çift altyazı açıksa ikinciyi seçer.
    fn on_file_ready(&mut self, source: &str) {
        self.auto_load_subtitles(source);
        self.sync_subtitle_selection();
        if self.config.subtitle.secondary_enabled && self.subs.primary.is_some() && self.subs.secondary.is_none() {
            let primary = self.subs.primary;
            let others: Vec<_> = self.tracks(TrackKind::Subtitle).into_iter().filter(|t| Some(t.id) != primary).collect();
            if let Some(t) = others.iter().find(|t| t.external).or_else(|| others.first()) {
                if self.subs.set_secondary(Some(t.id)).is_ok() {
                    self.apply_subtitles();
                }
            }
        }
    }

    /// Dosyayı bulunduğu yerden yeniden açar (ör. altyazı kodlaması değişince).
    fn reload_current(&mut self) {
        let position = self.player.position;
        self.play_current();
        self.pending_seek = Some(position);
    }

    /// Dosya bittiğinde tekrar ayarına göre devam eder.
    fn on_finished(&mut self) {
        self.save_resume();
        match self.config.playback.repeat {
            RepeatMode::One => self.restart_current(),
            RepeatMode::Off => {
                if self.playlist.next().is_some() {
                    self.play_current();
                }
            }
            RepeatMode::All => {
                if self.playlist.next().is_some() {
                    self.play_current();
                } else if self.playlist.items().len() > 1 {
                    self.playlist.select(0);
                    self.play_current();
                } else {
                    self.restart_current();
                }
            }
        }
    }

    fn restart_current(&mut self) {
        if engine!(self, self.backend.seek_absolute_secs(0.0)).is_some() {
            engine!(self, self.backend.set_paused(false));
        }
    }

    pub(crate) fn data_dir(&self) -> PathBuf {
        self.config_path.parent().map(PathBuf::from).unwrap_or_else(config::app_config_dir)
    }

    fn playlist_panel(&mut self, ui: &mut egui::Ui, tokens: &ThemeTokens) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Oynatma listesi", "Playlist")).strong().color(tokens.text_primary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(Icon::Clear.with(ui, tr("Temizle", "Clear"))).clicked() {
                    self.stop();
                    self.playlist.clear();
                }
                if ui.small_button(Icon::Add.with(ui, tr("Ekle…", "Add…"))).clicked() {
                    self.pick_files();
                }
            });
        });
        ui.separator();
        if self.playlist.items().is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Liste boş. Dosya sürükleyip bırakın.", "The list is empty. Drag and drop files here.")).color(tokens.text_secondary));
            return;
        }
        let current = self.playlist.current_index();
        let mut select: Option<usize> = None;
        let mut remove: Option<usize> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, item) in self.playlist.items().iter().enumerate() {
                ui.horizontal(|ui| {
                    // Sağdan sola: önce × (yer ayrılır), kalan genişlik başlığa verilir ve kısaltılır.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(Icon::Remove.image(ui, 18.0)).on_hover_text(tr("Listeden kaldır", "Remove from list")).clicked() {
                            remove = Some(i);
                        }
                        let label = format!("{}. {}", i + 1, item.title);
                        let text = if current == Some(i) {
                            RichText::new(label).color(tokens.accent).strong()
                        } else {
                            RichText::new(label).color(tokens.text_primary)
                        };
                        let resp = ui
                            .with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.add(egui::Label::new(text).truncate().sense(Sense::click()))
                            })
                            .inner
                            .on_hover_text(format!("{}\n{}", item.title, item.source));
                        if resp.double_clicked() || resp.clicked() {
                            select = Some(i);
                        }
                        let source = item.source.clone();
                        resp.context_menu(|ui| {
                            if ui.button(Icon::Play.with(ui, tr("Oynat", "Play"))).clicked() {
                                select = Some(i);
                                ui.close();
                            }
                            if ui.button(Icon::Remove.with(ui, tr("Listeden kaldır", "Remove from list"))).clicked() {
                                remove = Some(i);
                                ui.close();
                            }
                            if ui.add_enabled(!player_core::is_url(&source), egui::Button::new(Icon::ShowInFolder.with(ui, tr("Klasörde göster", "Show in folder")))).clicked() {
                                if let Some(dir) = std::path::Path::new(&source).parent() {
                                    if let Err(e) = crate::about::open_folder(dir) {
                                        tracing::warn!("klasör açılamadı: {e}");
                                    }
                                }
                                ui.close();
                            }
                        });
                    });
                });
            }
        });
        if let Some(i) = remove {
            self.playlist.remove(i);
        }
        if let Some(i) = select {
            if self.playlist.select(i).is_some() {
                self.play_current();
            }
        }
    }

    fn video_area(&mut self, ui: &mut egui::Ui, tokens: &ThemeTokens) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, tokens.video_letterbox);
        if self.player.loaded {
            if let Some(video) = self.video.clone() {
                ui.painter().add(video::paint_callback(video, rect));
            }
        }
        let response = ui.interact(rect, ui.scope_id().with("video_surface"), Sense::click());
        if response.double_clicked() {
            let ctx = ui.ctx().clone();
            self.toggle_fullscreen(&ctx);
            // Çift tıklamanın ilk tıklaması duraklatmıştı; geri al.
            self.toggle_pause();
        } else if response.clicked() && self.player.loaded && !self.popup_was_open {
            self.toggle_pause();
        }
        self.show_context_menu(&response);

        self.osd(ui, rect, tokens);
        if self.player.loaded {
            return;
        }
        let area = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width() * 0.9, 260.0_f32.min(rect.height())));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.vertical_centered(|ui| {
                if let Some(id) = self.ensure_logo(ui.ctx()) {
                    ui.image(egui::load::SizedTexture::new(id, [160.0, 160.0]));
                }
                // Zemin varsayılan olarak siyah: yazı rengi temadan değil zeminden seçilir.
                let dark = tokens.video_letterbox.intensity() < 0.5;
                let color = ThemeTokens::for_theme(if dark { theme::ResolvedTheme::Dark } else { theme::ResolvedTheme::Light }, Default::default()).text_secondary;
                ui.label(RichText::new(APP_TITLE).size(26.0).color(color));
                ui.label(RichText::new(tr("Dosya veya klasörü buraya sürükleyin; sağ tıklayarak menüyü açın.", "Drag a file or folder here, or right-click for the menu.")).color(color));
            });
        });
    }

    /// Kısa ömürlü ekran bildirimi; motor/açma hatası ise dosya açılana kadar kalır.
    fn osd(&mut self, ui: &egui::Ui, rect: egui::Rect, tokens: &ThemeTokens) {
        let Some(status) = &self.status else {
            return;
        };
        let remaining = self.osd_until.and_then(|t| t.checked_duration_since(Instant::now()));
        if remaining.is_none() && !(status.error && !self.player.loaded) {
            return;
        }
        let color = if status.error { tokens.danger } else { tokens.text_primary };
        let galley = ui.painter().layout(status.text.clone(), egui::FontId::proportional(17.0), color, rect.width() - 48.0);
        let pos = rect.min + egui::vec2(18.0, 16.0);
        let bg = egui::Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(10.0, 6.0));
        ui.painter().rect_filled(bg, 6.0, tokens.surface.gamma_multiply(0.92));
        ui.painter().galley(pos, galley, color);
        if let Some(left) = remaining {
            ui.ctx().request_repaint_after(left);
        }
    }

    fn controls_bar(&mut self, ui: &mut egui::Ui, tokens: &ThemeTokens) {
        ui.add_space(4.0);
        let loaded = self.player.loaded;
        let has_playlist = !self.playlist.items().is_empty();
        let duration = self.player.duration.max(0.0);

        // Satır 1: tüm genişlikte sarma çubuğu; üzerine gelince hedef süre görünür.
        let mut pos = self.player.position.clamp(0.0, duration.max(0.0));
        let seek = ui
            .add_enabled_ui(loaded && duration > 0.0, |ui| {
                // Slider'ın kendi genişliği var (varsayılan 100 px); tüm satır genişliğine açıkça ayarlanır.
                let width = ui.available_width();
                ui.spacing_mut().slider_width = width;
                let slider = egui::Slider::new(&mut pos, 0.0..=duration.max(1.0))
                    .show_value(false)
                    .trailing_fill(true);
                ui.add_sized([width, 16.0], slider)
            })
            .inner;
        if let Some(hover) = seek.hover_pos() {
            let frac = ((hover.x - seek.rect.left()) / seek.rect.width().max(1.0)).clamp(0.0, 1.0);
            let text = playback::format_time(f64::from(frac) * duration);
            let _ = seek.clone().on_hover_text_at_pointer(text);
        }
        if (seek.drag_stopped() || (seek.changed() && !seek.dragged()))
            && engine!(self, self.backend.seek_absolute_secs(pos)).is_some()
        {
            self.player.position = pos;
        }

        // Satır 2: oynatma düğmeleri, süre, ses, hız, ekran görüntüsü, tam ekran.
        ui.horizontal(|ui| {
            if icon_button(ui, Icon::Previous, tr("Önceki (PageUp)", "Previous (PageUp)"), has_playlist, tokens).clicked() && self.playlist.previous().is_some() {
                self.play_current();
            }
            let play_icon = if self.player.paused { Icon::Play } else { Icon::Pause };
            let play_tip = if self.player.paused { tr("Oynat (Space)", "Play (Space)") } else { tr("Duraklat (Space)", "Pause (Space)") };
            if icon_button(ui, play_icon, play_tip, loaded, tokens).clicked() {
                self.toggle_pause();
            }
            if icon_button(ui, Icon::Stop, tr("Durdur (S)", "Stop (S)"), loaded, tokens).clicked() {
                self.stop();
            }
            if icon_button(ui, Icon::Next, tr("Sonraki (PageDown)", "Next (PageDown)"), has_playlist, tokens).clicked() && self.playlist.next().is_some() {
                self.play_current();
            }
            ui.add_space(6.0);
            if icon_button(ui, Icon::SeekBack, tr("5 sn geri (Sol)", "Back 5 s (Left)"), loaded, tokens).clicked() {
                self.seek_relative(-5.0);
            }
            if icon_button(ui, Icon::SeekForward, tr("5 sn ileri (Sağ)", "Forward 5 s (Right)"), loaded, tokens).clicked() {
                self.seek_relative(5.0);
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("{} / {}", playback::format_time(self.player.position), playback::format_time(duration)))
                    .monospace()
                    .color(tokens.text_secondary),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Dar pencerede soldaki süreyle çakışmasın: hız seçimi gizlenir (menüde de var), ses kaydırıcısı kısalır.
                let room = ui.available_width();
                let show_speed = room >= 430.0;
                if !show_speed {
                    ui.spacing_mut().slider_width = (room - 228.0).clamp(20.0, 100.0);
                }
                let fs_icon = if self.player.fullscreen { Icon::FullscreenExit } else { Icon::Fullscreen };
                let fs_tip = if self.player.fullscreen { tr("Tam ekrandan çık (F)", "Exit full screen (F)") } else { tr("Tam ekran (F)", "Full screen (F)") };
                if icon_button(ui, fs_icon, fs_tip, true, tokens).clicked() {
                    let ctx = ui.ctx().clone();
                    self.toggle_fullscreen(&ctx);
                }
                // Tam ekranda liste paneli çizilmediği için düğmesi de gösterilmez.
                if !self.player.fullscreen {
                    let shown = self.config.appearance.show_playlist;
                    let key = crate::shortcuts::binding_for(&self.config.shortcuts, "playlist").unwrap_or_default();
                    let tip = if shown { trf!("Oynatma listesini gizle ({key})", "Hide playlist ({key})") } else { trf!("Oynatma listesini göster ({key})", "Show playlist ({key})") };
                    if toggle_button(ui, Icon::Playlist, &tip, shown, tokens).clicked() {
                        self.config.appearance.show_playlist = !shown;
                    }
                }
                if icon_button(ui, Icon::Screenshot, tr("Ekran görüntüsü (Ctrl+S)", "Screenshot (Ctrl+S)"), loaded, tokens).clicked() {
                    let ctx = ui.ctx().clone();
                    self.run_action(&ctx, "screenshot");
                }

                let mut vol = if self.player.muted { 0 } else { self.player.volume as i32 };
                let vol_resp = ui.add(egui::Slider::new(&mut vol, 0..=130).show_value(true).suffix("%").trailing_fill(true));
                if vol_resp.changed() {
                    if self.player.muted {
                        self.set_muted(false);
                    }
                    self.set_volume(vol);
                }
                let level = if self.player.muted { 0 } else { self.player.volume };
                self.volume_animation.update(level, ui.input(|i| i.time));
                let mute_resp = volume_button(ui, self.player.muted, self.player.volume, tr("Sessiz (M)", "Mute (M)"), &self.volume_animation, tokens);
                if mute_resp.clicked() {
                    self.set_muted(!self.player.muted);
                }
                // Hoparlör ve ses çubuğu üzerinde fare tekerleği sesi değiştirir.
                if ui.rect_contains_pointer(mute_resp.rect.union(vol_resp.rect)) {
                    let change = ui.input(|i| wheel_volume(&i.raw.events, &mut self.wheel_rest));
                    if change > 0 && self.player.muted {
                        self.set_muted(false);
                    }
                    if change != 0 && !self.player.muted {
                        self.set_volume(self.player.volume as i32 + change);
                    }
                }

                if show_speed {
                    let speed_text = format!("{}x", self.player.speed);
                    egui::ComboBox::from_id_salt("speed_combo")
                        .width(70.0)
                        .selected_text(speed_text)
                        .show_ui(ui, |ui| {
                            for s in playback::SPEED_STEPS {
                                let selected = (self.player.speed - s).abs() < 1e-3;
                                if ui.selectable_label(selected, format!("{s}x")).clicked() {
                                    self.set_speed(*s);
                                }
                            }
                        });
                    ui.add(Icon::Speed.image(ui, TEXT_ICON)).on_hover_text(tr("Hız", "Speed"));
                }
            });
        });
        ui.add_space(4.0);
    }

    /// Tam ekranda fare oynayınca görünen, videoyu daraltmayan kontroller.
    fn fullscreen_controls(&mut self, ctx: &egui::Context, tokens: &ThemeTokens) {
        let screen = ctx.content_rect();
        let over_bar = ctx.pointer_latest_pos().is_some_and(|p| p.y > screen.bottom() - 90.0);
        let idle = ctx.input(|i| i.pointer.time_since_last_movement());
        let busy = egui::Popup::is_any_open(ctx) || self.settings_open || self.about_open || self.url_input.is_some();
        if idle > 2.5 && !over_bar && !busy {
            ctx.set_cursor_icon(egui::CursorIcon::None);
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(300));
        egui::Area::new(egui::Id::unique("fullscreen_controls"))
            .order(egui::Order::Middle)
            .anchor(egui::Align2::LEFT_BOTTOM, [0.0, 0.0])
            .show(ctx, |ui| {
                egui::Frame::new().fill(tokens.background.gamma_multiply(0.94)).inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| {
                    ui.set_width(screen.width() - 24.0);
                    self.controls_bar(ui, tokens);
                });
            });
    }

    fn url_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.url_input.take() else {
            return;
        };
        let mut keep_open = true;
        let mut submit = false;
        egui::Window::new(tr("URL aç", "Open URL")).id(egui::Id::unique("url_window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(tr("Akış veya dosya adresi (http, https, rtsp, …):", "Stream or file address (http, https, rtsp, …):"));
                let resp = ui.add(egui::TextEdit::singleline(&mut text).desired_width(420.0));
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.horizontal(|ui| {
                    if ui.button(tr("Aç", "Open")).clicked() || enter {
                        submit = true;
                    }
                    if ui.button(tr("İptal", "Cancel")).clicked() {
                        keep_open = false;
                    }
                });
            });
        if submit {
            let trimmed = text.trim().to_string();
            if crate::playlist::looks_like_url(&trimmed) {
                self.open_source(&trimmed);
            } else {
                self.set_status(tr("Geçerli bir adres girin (ör. https://…)", "Enter a valid address (e.g. https://…)"), true);
            }
            keep_open = false;
        }
        if keep_open {
            self.url_input = Some(text);
        }
    }

    fn about_window(&mut self, ctx: &egui::Context, tokens: &ThemeTokens) {
        let mut open = self.about_open;
        let hwdec = self.config.playback.hwdec.clone();
        egui::Window::new(tr("Hakkında", "About")).id(egui::Id::unique("about_window")).open(&mut open).default_width(460.0).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                if let Some(id) = self.ensure_logo(ui.ctx()) {
                    ui.image(egui::load::SizedTexture::new(id, [112.0, 112.0]));
                }
                ui.label(RichText::new(about::APP_NAME).size(24.0).strong().color(tokens.accent));
                ui.label(RichText::new(trf!("Sürüm {}", "Version {}", about::APP_VERSION)).color(tokens.text_primary));
                ui.label(RichText::new(trf!("Derleme: {}", "Built: {}", about::build_date())).color(tokens.text_secondary));
                ui.label(RichText::new(format!("Platform: {}", about::platform_string())).color(tokens.text_secondary));
            });
            ui.separator();
            ui.label(RichText::new(tr("Motor ve bileşenler", "Engine and components")).strong().color(tokens.text_primary));
            egui::Grid::new("about_engines").striped(true).show(ui, |ui| {
                for (name, version, license) in about::components(self.player_ref.as_deref()) {
                    ui.label(name);
                    ui.label(version);
                    ui.label(RichText::new(license).color(tokens.text_secondary));
                    ui.end_row();
                }
            });
            ui.separator();
            ui.label(trf!("Lisans: {}", "License: {}", about::LICENSE));
            ui.label(RichText::new(tr("Geliştirici: Shero Media Player katkıda bulunanları", "Developer: Shero Media Player contributors")).color(tokens.text_secondary));
            ui.collapsing(tr("Üçüncü taraf lisansları", "Third-party licenses"), |ui| {
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    ui.label(RichText::new(about::THIRD_PARTY).small().monospace());
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(Icon::ShowInFolder.with(ui, tr("Yapılandırma klasörünü aç", "Open settings folder"))).clicked() {
                    let dir = self.data_dir();
                    if let Err(e) = about::open_folder(&dir) {
                        self.set_status(e, true);
                    }
                }
                if ui.button(Icon::ShowInFolder.with(ui, tr("Log klasörünü aç", "Open log folder"))).clicked() {
                    if let Err(e) = about::open_folder(&self.data_dir().join("logs")) {
                        self.set_status(e, true);
                    }
                }
                if ui.button(Icon::Copy.with(ui, tr("Sistem Bilgisini Kopyala", "Copy system information"))).clicked() {
                    ui.ctx().copy_text(about::system_info_text(self.player_ref.as_deref(), &hwdec));
                    self.set_status(tr("Sistem bilgisi panoya kopyalandı", "System information copied to the clipboard"), false);
                }
            });
        });
        self.about_open = open;
    }

    fn standalone_windows(&mut self, ctx: &egui::Context, tokens: &ThemeTokens) {
        if self.plugins_window {
            let mut open = true;
            let tokens = *tokens;
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("shero_plugins_window"),
                with_optional_icon(ViewportBuilder::default().with_title(tr("Eklentiler — Shero Media Player", "Plugins — Shero Media Player")).with_inner_size([720.0, 480.0]), self.app_icon.clone()),
                |ui, _class| {
                    if ui.ctx().input(|i| i.viewport().close_requested()) {
                        open = false;
                    }
                    egui::CentralPanel::default().show(ui, |ui| crate::plugins::show_panel(ui, &tokens, &mut self.plugins));
                },
            );
            self.plugins_window = open;
        }
        if self.codecs_window {
            let mut open = true;
            let tokens = *tokens;
            let focus = std::mem::take(&mut self.focus_codecs);
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("shero_codecs_window"),
                with_optional_icon(ViewportBuilder::default().with_title(tr("Codec Yöneticisi — Shero Media Player", "Codec Manager — Shero Media Player")).with_inner_size([760.0, 520.0]), self.app_icon.clone()),
                |ui, _class| {
                    if ui.ctx().input(|i| i.viewport().close_requested()) {
                        open = false;
                    }
                    if focus {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    egui::CentralPanel::default().show(ui, |ui| crate::codecs::show_panel(ui, &tokens, &mut self.codec));
                },
            );
            self.codecs_window = open;
        }
    }
}

/// Parça menüsünde gösterilen etiket: `#id dil başlık (harici)`.
pub(crate) fn track_label(t: &player_core::TrackInfo) -> String {
    let mut parts = vec![format!("#{}", t.id)];
    if let Some(lang) = &t.lang {
        parts.push(lang.clone());
    }
    parts.push(t.title.clone().unwrap_or_else(|| tr("Parça", "Track").into()));
    if t.external {
        parts.push(tr("(harici)", "(external)").into());
    }
    parts.join(" ")
}

/// Tekerlek olaylarını ses değişimine çevirir: bir kademe klavyedeki gibi %5'tir.
/// Dokunmatik yüzeyin küçük adımları `rest` içinde birikir.
fn wheel_volume(events: &[egui::Event], rest: &mut f32) -> i32 {
    for event in events {
        if let egui::Event::MouseWheel { unit, delta, .. } = event {
            *rest += 5.0 * match unit {
                egui::MouseWheelUnit::Point => delta.y / 50.0,
                egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y,
            };
        }
    }
    let change = rest.trunc();
    *rest -= change;
    change as i32
}

impl eframe::App for ShApp {
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.save_resume();
        // Render context, oynatıcıdan ÖNCE ve GL bağlamı güncelken serbest bırakılır.
        if let Some(video) = self.video.take() {
            if let Ok(mut guard) = video.lock() {
                guard.release(gl);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        i18n::set(self.config.general.language);

        let look = &self.config.appearance;
        let accent = crate::settings::parse_hex_color(&look.accent).map(|[r, g, b]| egui::Color32::from_rgb(r, g, b));
        if self.applied_theme.as_ref() != Some(look) {
            theme::apply_theme(&ctx, look.theme, look.letterbox, accent);
            ctx.set_zoom_factor(look.ui_scale.clamp(0.75, 2.0));
            self.applied_theme = Some(look.clone());
        }
        let tokens = theme::current_tokens(&ctx, look.theme, look.letterbox, accent);

        self.handle_shortcuts(&ctx);
        self.handle_drops(&ctx);
        self.sync_engine(ctx.input(|i| i.stable_dt));
        let top = self.config.appearance.always_on_top;
        if self.applied_top != Some(top) {
            self.applied_top = Some(top);
            let level = if top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }
        self.sync_plugins(&ctx);
        self.codec.poll();
        if let Some(version) = self.update.poll() {
            self.set_status(trf!("Yeni sürüm var: {version}. Ayarlar > Genel bölümünden kurabilirsiniz.", "New version available: {version}. You can install it from Settings > General."), false);
        }
        if self.player.loaded && !self.player.paused {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.opening.is_some() || self.pending_seek.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        let fullscreen = self.player.fullscreen;
        if !fullscreen {
            egui::Panel::top("top_bar").show(ui, |ui| self.top_bar(ui));
            egui::Panel::bottom("controls").show(ui, |ui| self.controls_bar(ui, &tokens));
            egui::Panel::bottom("status").exact_size(24.0).show(ui, |ui| {
                let (text, color) = match &self.status {
                    Some(s) if s.error => (s.text.clone(), tokens.danger),
                    Some(s) => (s.text.clone(), tokens.text_secondary),
                    None => (String::new(), tokens.text_secondary),
                };
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new(text).color(color).small());
                });
            });
            if self.config.appearance.show_playlist {
                egui::Panel::right("playlist")
                    .default_size(300.0)
                    .min_size(200.0)
                    .resizable(true)
                    .show(ui, |ui| self.playlist_panel(ui, &tokens));
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(tokens.video_letterbox))
            .show(ui, |ui| self.video_area(ui, &tokens));

        if fullscreen {
            self.fullscreen_controls(&ctx, &tokens);
        }
        self.popup_was_open = egui::Popup::is_any_open(&ctx);

        self.url_dialog(&ctx);
        self.about_window(&ctx, &tokens);
        self.settings_window(&ctx, &tokens);
        self.standalone_windows(&ctx, &tokens);

        // Pencere ayarlarının değişmesi, görünümü ve kaydı tetikler.
        self.save_if_changed();
    }
}

/// libmpv, Windows yollarındaki `/` karakterini `\\` olarak döndürebilir.
fn same_location(a: &str, b: &str) -> bool {
    a.replace('\\', "/") == b.replace('\\', "/")
}

/// Kısayol metnindeki tuş adını egui tuşuna çevirir.
pub fn key_from_text(name: &str) -> Option<Key> {
    let mapped = match name {
        "," => "Comma",
        "." => "Period",
        "[" => "OpenBracket",
        "]" => "CloseBracket",
        "+" => "Plus",
        "-" => "Minus",
        "=" => "Equals",
        ";" => "Semicolon",
        "/" => "Slash",
        "\\" => "Backslash",
        "'" => "Quote",
        "`" => "Backtick",
        other => other,
    };
    Key::from_name(mapped)
}

/// Pencereye uygulama ikonunu (varsa) ekler.
pub fn with_optional_icon(builder: ViewportBuilder, icon: Option<std::sync::Arc<egui::IconData>>) -> ViewportBuilder {
    match icon {
        Some(icon) => builder.with_icon(icon),
        None => builder,
    }
}

#[cfg(test)]
mod tests {
    use super::same_location;

    #[test]
    fn separators_do_not_matter() {
        assert!(same_location("G:\\Film\\a.mp4", "G:/Film/a.mp4"));
        assert!(!same_location("G:/Film/a.mp4", "G:/Film/b.mp4"));
    }

    #[test]
    fn wheel_changes_volume_in_steps_and_collects_small_moves() {
        use super::{egui, wheel_volume};
        let wheel = |unit, y| egui::Event::MouseWheel { unit, delta: egui::vec2(0.0, y), phase: egui::TouchPhase::Move, modifiers: Default::default(), source: egui::MouseWheelSource::Wheel };
        let mut rest = 0.0;
        assert_eq!(wheel_volume(&[wheel(egui::MouseWheelUnit::Line, 1.0)], &mut rest), 5);
        assert_eq!(wheel_volume(&[wheel(egui::MouseWheelUnit::Line, -2.0)], &mut rest), -10);
        assert_eq!(wheel_volume(&[], &mut rest), 0);
        let total: i32 = (0..10).map(|_| wheel_volume(&[wheel(egui::MouseWheelUnit::Point, 5.0)], &mut rest)).sum();
        assert!((4..=5).contains(&total), "{total}");
    }

    #[test]
    fn playlist_button_hides_and_shows_the_list() {
        use super::*;
        let dir = std::env::temp_dir().join(format!("shero-playlist-button-{}", std::process::id()));
        let mut app = ShApp::new(UiConfig::default(), dir.join("config.toml"));
        let tokens = ThemeTokens::dark(app.config.appearance.letterbox);
        let ctx = egui::Context::default();
        let click = |app: &mut ShApp, x: f32| {
            let pos = egui::pos2(x, 34.0);
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            for events in [vec![egui::Event::PointerMoved(pos)], vec![button(true)], vec![button(false)]] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 80.0))),
                    events,
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| app.controls_bar(ui, &tokens)).textures_delta.clear();
            }
            app.config.appearance.show_playlist
        };
        // Düğme tam ekran düğmesinin hemen solundadır; yeri yazı tipine göre birkaç piksel oynayabilir.
        let x = (1000..1060).rev().step_by(4).map(|x| x as f32).find(|x| !click(&mut app, *x)).expect("düğme listeyi gizlemedi");
        assert!(!app.player.fullscreen);
        assert!(click(&mut app, x), "düğme listeyi geri göstermedi");
        assert!(!click(&mut app, x));
    }
}
