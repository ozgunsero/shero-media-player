//! Arayüz simgeleri: `assets/icons` altındaki 96×96 saydam PNG'ler exe'ye gömülür.
//! Çizimler koyu zemin içindir; açık temada aynı dosyalardan koyulaştırılmış hâl türetilir.

use eframe::egui::{self, Color32, ColorImage, Image, Rect, Response, Sense, TextureHandle, Vec2};
use egui::load::SizedTexture;

use crate::settings_catalog::Category;
use crate::theme::{ThemeChoice, ThemeTokens};

/// Yazının yanındaki simgelerin kenarı.
pub const TEXT_ICON: f32 = 20.0;
const BAR_ICON: f32 = 26.0;

macro_rules! icons {
    ($($variant:ident => $file:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon { $($variant,)* }

        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$variant,)*];

            fn file(self) -> (&'static str, &'static [u8]) {
                match self {
                    $(Icon::$variant => ($file, include_bytes!(concat!("../../../assets/icons/", $file, ".png"))),)*
                }
            }
        }
    };
}

icons! {
    AbLoop => "ab-loop",
    About => "about",
    Add => "add",
    AlwaysOnTop => "always-on-top",
    AspectRatio => "aspect-ratio",
    AudioDevice => "audio-device",
    AudioTrack => "audio-track",
    CatAdvanced => "cat-advanced",
    CatAppearance => "cat-appearance",
    CatAudio => "cat-audio",
    CatCodecs => "cat-codecs",
    CatGeneral => "cat-general",
    CatPlayback => "cat-playback",
    CatPlugins => "cat-plugins",
    CatShortcuts => "cat-shortcuts",
    CatSubtitles => "cat-subtitles",
    Clear => "clear",
    Copy => "copy",
    Delete => "delete",
    Encoding => "encoding",
    Exit => "exit",
    Export => "export",
    FrameNext => "frame-next",
    FramePrevious => "frame-previous",
    FullscreenExit => "fullscreen-exit",
    Fullscreen => "fullscreen",
    Hardware => "hardware",
    Import => "import",
    Install => "install",
    Language => "language",
    MenuEqualizer => "menu-equalizer",
    MenuFile => "menu-file",
    MenuTools => "menu-tools",
    MenuVideo => "menu-video",
    Minus => "minus",
    MoveUp => "move-up",
    Next => "next",
    OpenFile => "open-file",
    OpenFolder => "open-folder",
    OpenUrl => "open-url",
    Pause => "pause",
    Play => "play",
    Playlist => "playlist",
    Presets => "presets",
    Previous => "previous",
    Remove => "remove",
    RepeatAll => "repeat-all",
    RepeatOff => "repeat-off",
    RepeatOne => "repeat-one",
    Reset => "reset",
    Save => "save",
    Scan => "scan",
    Screenshot => "screenshot",
    SeekBack => "seek-back",
    SeekForward => "seek-forward",
    Settings => "settings",
    ShowInFolder => "show-in-folder",
    Speed => "speed",
    Stop => "stop",
    SubtitleAdd => "subtitle-add",
    SubtitlePrimary => "subtitle-primary",
    SubtitleSecondary => "subtitle-secondary",
    ThemeDark => "theme-dark",
    ThemeLight => "theme-light",
    ThemeSystem => "theme-system",
    VolumeOff => "volume-off",
    VolumeOn => "volume-on",
}

impl Icon {
    pub fn image(self, ui: &egui::Ui, size: f32) -> Image<'static> {
        let texture = self.texture(ui.ctx(), ui.visuals().dark_mode, (size * ui.ctx().pixels_per_point()).round() as usize, ALL_WAVES);
        Image::new(SizedTexture::new(texture.id(), Vec2::splat(size))).fit_to_exact_size(Vec2::splat(size)).alt_text(self.file().0)
    }

    /// Düğme, menü, radyo ve onay kutularına verilecek "simge + yazı".
    pub fn with<T>(self, ui: &egui::Ui, text: T) -> (Image<'static>, T) {
        (self.image(ui, TEXT_ICON), text)
    }

    /// Doku ilk kullanımda, ekranda kaplayacağı piksel boyutunda hazırlanır ve egui belleğinde tutulur.
    fn texture(self, ctx: &egui::Context, dark: bool, pixels: usize, waves: u8) -> TextureHandle {
        let id = egui::Id::unique(("icon", self, dark, pixels, waves));
        if let Some(texture) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
            return texture;
        }
        let image = self.decode(dark).map(|full| shrink(&keep_waves(full, waves), pixels)).unwrap_or_else(|e| {
            tracing::warn!("simge çözülemedi: {}: {e}", self.file().0);
            ColorImage::filled([1, 1], Color32::TRANSPARENT)
        });
        let texture = ctx.load_texture(self.file().0, image, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
        texture
    }

    fn decode(self, dark: bool) -> Result<ColorImage, String> {
        let mut icon = eframe::icon_data::from_png_bytes(self.file().1).map_err(|e| e.to_string())?;
        if !dark {
            for px in icon.rgba.as_chunks_mut::<4>().0 {
                let [r, g, b] = if px[0] > px[2] { [196, 72, 8] } else { [0, 112, 150] };
                // Parıltı açık zeminde kir gibi durmasın: zayıf alfa bastırılır, çizgi korunur.
                let alpha = (f32::from(px[3]) / 255.0).powf(1.6) * 1.15;
                *px = [r, g, b, (alpha.min(1.0) * 255.0).round() as u8];
            }
        }
        Ok(ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba))
    }
}

/// `volume-on` çizimindeki dalga sayısı.
const ALL_WAVES: u8 = 3;

/// Ses yüzdesine göre hoparlörde görünecek dalga sayısı.
fn wave_count(volume: u8) -> u8 {
    match volume {
        0 => 0,
        1..=33 => 1,
        34..=66 => 2,
        _ => ALL_WAVES,
    }
}

/// Hoparlör simgesinde yalnızca içteki `waves` dalgayı bırakır. Dalgalar ortak merkezli
/// yaylardır; ölçüler `volume-on.png` çiziminin kenarına oranlıdır.
fn keep_waves(mut image: ColorImage, waves: u8) -> ColorImage {
    const CENTER_X: f32 = 0.561;
    let Some(limit) = [0.05, 0.17, 0.285].get(usize::from(waves)).copied() else {
        return image;
    };
    let [width, height] = image.resolution();
    for y in 0..height {
        for x in 0..width {
            let dx = (x as f32 + 0.5) / width as f32 - CENTER_X;
            let dy = (y as f32 + 0.5) / height as f32 - 0.5;
            if dx > 0.03 {
                let keep = ((limit - dx.hypot(dy)) / 0.02 + 0.5).clamp(0.0, 1.0);
                image[(x, y)] = image[(x, y)].gamma_multiply(keep);
            }
        }
    }
    image
}

/// Alan ortalamasıyla küçültür; ekran kartının küçültmesi ince çizgileri bulandırıyor.
/// Küçük boyutta incelen çizgiler sönmesin diye renkler biraz güçlendirilir.
fn shrink(image: &ColorImage, side: usize) -> ColorImage {
    let [width, height] = image.resolution();
    if side == 0 || side >= width {
        return image.clone();
    }
    let scale = width as f32 / side as f32;
    let gain = if scale > 3.0 { 1.35 } else { 1.0 };
    // Hedef pikselin kapladığı kaynak pikseller ve ağırlıkları.
    let cover = |i: usize, limit: usize| {
        let (from, to) = (i as f32 * scale, (i + 1) as f32 * scale);
        (from as usize..limit.min(to.ceil() as usize)).map(move |k| (k, to.min(k as f32 + 1.0) - from.max(k as f32)))
    };
    let mut pixels = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let mut sum = [0.0_f32; 4];
            for (sy, wy) in cover(y, height) {
                for (sx, wx) in cover(x, width) {
                    for (total, value) in sum.iter_mut().zip(image.pixels()[sy * width + sx].to_array()) {
                        *total += f32::from(value) * wx * wy;
                    }
                }
            }
            // Renkler alfa ile çarpılmış durumda; dört kanal aynı oranda büyür, alfa 255'i geçmez.
            let k = (gain / (scale * scale)).min(255.0 / sum[3].max(1.0));
            let [r, g, b, a] = sum.map(|v| (v * k).round() as u8);
            pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
        }
    }
    ColorImage::new([side, side], pixels)
}

pub fn category_icon(category: Category) -> Icon {
    match category {
        Category::General => Icon::CatGeneral,
        Category::Appearance => Icon::CatAppearance,
        Category::Playback => Icon::CatPlayback,
        Category::Audio => Icon::CatAudio,
        Category::Subtitle => Icon::CatSubtitles,
        Category::Plugins => Icon::CatPlugins,
        Category::Codecs => Icon::CatCodecs,
        Category::Shortcuts => Icon::CatShortcuts,
        Category::Advanced => Icon::CatAdvanced,
    }
}

pub fn theme_icon(choice: ThemeChoice) -> Icon {
    match choice {
        ThemeChoice::Dark => Icon::ThemeDark,
        ThemeChoice::Light => Icon::ThemeLight,
        ThemeChoice::System => Icon::ThemeSystem,
    }
}

/// Tooltip'li simge düğmesi. `enabled` false ise tıklanamaz ve soluk çizilir.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str, enabled: bool, tokens: &ThemeTokens) -> Response {
    draw_button(ui, icon, tooltip, enabled, false, tokens)
}

/// Aç/kapat düğmesi: açıkken zemini vurgu rengiyle dolar.
pub fn toggle_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str, on: bool, tokens: &ThemeTokens) -> Response {
    draw_button(ui, icon, tooltip, true, on, tokens)
}

/// Hoparlör düğmesi; ses değişince `animation` boyunca hareket eder.
pub fn volume_button(ui: &mut egui::Ui, muted: bool, volume: u8, tooltip: &str, animation: &VolumeAnimation, tokens: &ThemeTokens) -> Response {
    let icon = if muted { Icon::VolumeOff } else { Icon::VolumeOn };
    let pulse = animation.pulse(ui.input(|i| i.time));
    if pulse.is_some() {
        ui.ctx().request_repaint();
    }
    // Kısılırken eski dalgalar içe çekilir, geri gelişte yeni sayı görünür.
    let shown = match pulse {
        Some(p) if !p.louder && p.phase < Pulse::RETRACT => animation.previous.max(volume),
        _ => volume,
    };
    let waves = if muted { ALL_WAVES } else { wave_count(shown) };
    let (rect, response) = button_frame(ui, tooltip, true, false, tokens);
    if ui.is_rect_visible(rect) {
        let still = Pulse { phase: 1.0, louder: true };
        paint_strips(ui, icon, Rect::from_center_size(rect.center(), Vec2::splat(BAR_ICON)), pulse.unwrap_or(still), waves);
    }
    response
}

/// Hoparlör hareketinin bir anı; `phase` 0 ile 1 arasındadır.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pulse {
    phase: f32,
    louder: bool,
}

impl Pulse {
    /// Kısılırken dalgaların tamamen içe çekildiği an.
    const RETRACT: f32 = 0.6;

    /// Ses açılırken simge hafifçe büyür, kısılırken küçülür; sonda eski boyuna döner.
    fn scale(self) -> f32 {
        let swing = (self.phase * std::f32::consts::PI).sin();
        1.0 + swing * if self.louder { 0.16 } else { -0.16 }
    }

    /// Simgenin soldan `x` (0-1) konumundaki opaklığı. Yalnızca ses dalgaları solar.
    fn opacity(self, x: f32) -> f32 {
        const WAVES_START: f32 = 0.57;
        if x <= WAVES_START {
            return 1.0;
        }
        // Dalgaların ulaştığı yer: açılırken içten dışa yayılır, kısılırken içe çekilip geri gelir.
        let reach = if self.louder {
            self.phase
        } else if self.phase < Self::RETRACT {
            1.0 - self.phase / Self::RETRACT
        } else {
            (self.phase - Self::RETRACT) / (1.0 - Self::RETRACT)
        };
        let distance = (x - WAVES_START) / (1.0 - WAVES_START);
        ((reach * 1.3 - distance) / 0.3).clamp(0.12, 1.0)
    }
}

/// Duyulan ses seviyesini izler ve değişince hareketi başlatır. Tekerlek çevrildikçe
/// hareket yarıda kesilmez, son değişikliğin turu bitene kadar yinelenir.
#[derive(Debug, Default)]
pub struct VolumeAnimation {
    level: Option<u8>,
    previous: u8,
    louder: bool,
    start: f64,
    end: f64,
}

impl VolumeAnimation {
    const SECONDS: f64 = 0.45;

    pub fn update(&mut self, level: u8, now: f64) {
        let Some(previous) = self.level.replace(level) else {
            return; // Açılıştaki ses seviyesi bir değişiklik değildir.
        };
        if previous == level {
            return;
        }
        self.previous = previous;
        let louder = level > previous;
        if now >= self.end || louder != self.louder {
            self.start = now;
            self.louder = louder;
        }
        self.end = self.start + (((now - self.start) / Self::SECONDS).floor() + 1.0) * Self::SECONDS;
    }

    fn pulse(&self, now: f64) -> Option<Pulse> {
        let phase = ((now - self.start) / Self::SECONDS).fract() as f32;
        (now < self.end).then_some(Pulse { phase, louder: self.louder })
    }
}

fn draw_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str, enabled: bool, on: bool, tokens: &ThemeTokens) -> Response {
    let (rect, response) = button_frame(ui, tooltip, enabled, on, tokens);
    if ui.is_rect_visible(rect) {
        let tint = if enabled { Color32::WHITE } else { Color32::WHITE.gamma_multiply(0.35) };
        icon.image(ui, BAR_ICON).tint(tint).paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(BAR_ICON)));
    }
    response
}

/// Düğmenin yerini ayırır ve zeminini çizer.
fn button_frame(ui: &mut egui::Ui, tooltip: &str, enabled: bool, on: bool, tokens: &ThemeTokens) -> (Rect, Response) {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(34.0, 30.0), sense);
    let response = response.on_hover_text(tooltip);
    if on {
        ui.painter().rect_filled(rect, 5.0, tokens.accent.gamma_multiply(0.28));
    } else if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 5.0, tokens.surface_hover);
    }
    (rect, response)
}

/// Simgeyi dikey şeritlere bölerek çizer; her şerit sınırının opaklığı ayrı verilir.
fn paint_strips(ui: &egui::Ui, icon: Icon, area: Rect, pulse: Pulse, waves: u8) {
    const STRIPS: u32 = 24;
    let pixels = (BAR_ICON * ui.ctx().pixels_per_point()).round() as usize;
    let mut mesh = egui::Mesh::with_texture(icon.texture(ui.ctx(), ui.visuals().dark_mode, pixels, waves).id());
    let area = Rect::from_center_size(area.center(), area.size() * pulse.scale());
    for i in 0..=STRIPS {
        let u = i as f32 / STRIPS as f32;
        let opacity = if icon == Icon::VolumeOn { pulse.opacity(u) } else { 1.0 };
        let color = Color32::WHITE.gamma_multiply(opacity);
        for v in [0.0, 1.0] {
            let pos = egui::pos2(egui::lerp(area.x_range(), u), egui::lerp(area.y_range(), v));
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: egui::pos2(u, v), color });
        }
        if i < STRIPS {
            let k = i * 2;
            mesh.add_triangle(k, k + 1, k + 2);
            mesh.add_triangle(k + 1, k + 2, k + 3);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_shows_as_many_waves_as_the_volume() {
        for (volume, waves) in [(0, 0), (1, 1), (33, 1), (34, 2), (66, 2), (67, 3), (130, 3)] {
            assert_eq!(wave_count(volume), waves, "%{volume}");
        }
        // Orta satırda hoparlör gövdesinin sağında kaç ayrı çizgi var?
        for waves in 0..=ALL_WAVES {
            let image = keep_waves(Icon::VolumeOn.decode(true).unwrap(), waves);
            let row: Vec<bool> = (57..96).map(|x| image[(x, 48)].a() > 150).collect();
            let lines = row.windows(2).filter(|w| !w[0] && w[1]).count();
            assert_eq!(lines, usize::from(waves));
        }
    }

    #[test]
    fn volume_animation_starts_on_change_and_stops() {
        let mut a = VolumeAnimation::default();
        a.update(50, 10.0);
        assert_eq!(a.pulse(10.0), None, "açılışta hareket olmamalı");
        a.update(55, 11.0);
        let p = a.pulse(11.2).unwrap();
        assert!(p.louder && p.scale() > 1.1);
        assert_eq!(a.pulse(11.5), None);
        // Tekerlek çevrilirken hareket baştan başlamaz, bir tur daha sürer.
        a.update(60, 12.0);
        a.update(65, 12.5);
        assert!(a.pulse(12.8).is_some());
        assert_eq!(a.pulse(13.0), None);
        // Kısma yön değiştirir ve hemen baştan başlar.
        a.update(70, 14.0);
        a.update(60, 14.2);
        let p = a.pulse(14.4).unwrap();
        assert!(!p.louder && p.scale() < 0.9);
        assert_eq!(p.opacity(0.3), 1.0, "hoparlör gövdesi solmamalı");
        assert!(p.opacity(0.95) < 0.5);
    }

    #[test]
    fn every_icon_decodes_and_is_visible_in_both_themes() {
        assert_eq!(Icon::ALL.len(), 67);
        for icon in Icon::ALL {
            for dark in [true, false] {
                let image = icon.decode(dark).unwrap();
                assert_eq!(image.resolution(), [96, 96], "{icon:?}");
                assert!(image.pixels().iter().filter(|p| p.a() > 150).count() > 300, "{icon:?} soluk (koyu tema: {dark})");
                assert_eq!(image.pixels()[0].a(), 0, "{icon:?} zemini saydam değil");
                let small = shrink(&image, 20);
                assert_eq!(small.resolution(), [20, 20]);
                assert!(small.pixels().iter().any(|p| p.a() > 120), "{icon:?} küçülünce kayboluyor");
            }
        }
    }
}
