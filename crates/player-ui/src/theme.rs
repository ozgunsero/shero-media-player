//! Merkezi tema modeli. Arayüzde sabit renk kodu kullanılmaz; tüm renkler
//! [`ThemeTokens`] üzerinden gelir.

use i18n::tr;
use egui::{Color32, Stroke, Visuals};
use serde::{Deserialize, Serialize};

/// Kullanıcının seçtiği tema (config'e kaydedilir).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    Dark,
    Light,
    /// İşletim sisteminin açık/koyu tercihini izler.
    #[default]
    System,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System];

    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::Dark => tr("Koyu", "Dark"),
            ThemeChoice::Light => tr("Açık", "Light"),
            ThemeChoice::System => tr("Sistem", "System"),
        }
    }

    /// Sistem teması bilinmiyorsa (`None`) koyu tema varsayılır.
    pub fn resolve(self, system: Option<egui::Theme>) -> ResolvedTheme {
        match self {
            ThemeChoice::Dark => ResolvedTheme::Dark,
            ThemeChoice::Light => ResolvedTheme::Light,
            ThemeChoice::System => match system {
                Some(egui::Theme::Light) => ResolvedTheme::Light,
                _ => ResolvedTheme::Dark,
            },
        }
    }
}

/// Seçimin çözümlenmiş hali: gerçekte uygulanan tema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    Dark,
    Light,
}

/// Video alanının (letterbox) arka planı.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LetterboxMode {
    /// Her temada sabit siyah (varsayılan, en yüksek kontrast).
    #[default]
    Black,
    /// Aktif temanın video arka planı.
    Theme,
}

/// Tüm UI renk rolleri.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeTokens {
    pub mode: ResolvedTheme,
    pub background: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub slider_track: Color32,
    pub slider_fill: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub video_letterbox: Color32,
}

impl ThemeTokens {
    pub fn dark(letterbox: LetterboxMode) -> Self {
        let background = Color32::from_rgb(24, 26, 31);
        Self {
            mode: ResolvedTheme::Dark,
            background,
            surface: Color32::from_rgb(34, 37, 44),
            surface_hover: Color32::from_rgb(46, 50, 60),
            border: Color32::from_rgb(58, 63, 74),
            text_primary: Color32::from_rgb(232, 235, 241),
            text_secondary: Color32::from_rgb(154, 162, 178),
            // Simge setinin turkuazı.
            accent: Color32::from_rgb(76, 195, 224),
            accent_text: Color32::from_rgb(10, 14, 22),
            slider_track: Color32::from_rgb(104, 112, 130),
            slider_fill: Color32::from_rgb(76, 195, 224),
            success: Color32::from_rgb(80, 200, 120),
            warning: Color32::from_rgb(240, 180, 60),
            danger: Color32::from_rgb(235, 95, 95),
            video_letterbox: letterbox_color(letterbox, Color32::BLACK, background),
        }
    }

    pub fn light(letterbox: LetterboxMode) -> Self {
        let background = Color32::from_rgb(244, 245, 248);
        Self {
            mode: ResolvedTheme::Light,
            background,
            surface: Color32::from_rgb(255, 255, 255),
            surface_hover: Color32::from_rgb(234, 238, 246),
            border: Color32::from_rgb(210, 215, 225),
            text_primary: Color32::from_rgb(22, 26, 34),
            text_secondary: Color32::from_rgb(90, 98, 115),
            accent: Color32::from_rgb(0, 112, 140),
            accent_text: Color32::WHITE,
            slider_track: Color32::from_rgb(128, 137, 155),
            slider_fill: Color32::from_rgb(0, 112, 140),
            success: Color32::from_rgb(18, 116, 56),
            warning: Color32::from_rgb(140, 86, 0),
            danger: Color32::from_rgb(200, 40, 40),
            // Açık temada da video alanı yüksek kontrastlı kalır.
            video_letterbox: letterbox_color(letterbox, Color32::BLACK, Color32::from_rgb(230, 232, 238)),
        }
    }

    /// Kullanıcının vurgu rengini uygular; üstündeki yazı rengi parlaklığa göre seçilir.
    pub fn with_accent(mut self, accent: Option<Color32>) -> Self {
        if let Some(c) = accent {
            self.accent = c;
            self.slider_fill = c;
            let luma = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
            self.accent_text = if luma > 140.0 { Color32::BLACK } else { Color32::WHITE };
        }
        self
    }

    pub fn for_theme(theme: ResolvedTheme, letterbox: LetterboxMode) -> Self {
        match theme {
            ResolvedTheme::Dark => Self::dark(letterbox),
            ResolvedTheme::Light => Self::light(letterbox),
        }
    }

    /// Bu tokenlardan egui `Visuals` üretir.
    pub fn to_visuals(&self) -> Visuals {
        let mut v = match self.mode {
            ResolvedTheme::Dark => Visuals::dark(),
            ResolvedTheme::Light => Visuals::light(),
        };
        v.dark_mode = self.mode == ResolvedTheme::Dark;
        v.panel_fill = self.background;
        v.window_fill = self.surface;
        v.window_stroke = Stroke::new(1.0, self.border);
        v.faint_bg_color = self.surface;
        v.extreme_bg_color = self.background;
        v.override_text_color = Some(self.text_primary);
        v.weak_text_color = Some(self.text_secondary);
        v.hyperlink_color = self.accent;
        // Girintinin yanındaki dikey çizgi bilgi taşımıyor.
        v.indent_has_left_vline = false;
        v.warn_fg_color = self.warning;
        v.error_fg_color = self.danger;
        v.selection.bg_fill = self.accent.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, self.accent);

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = self.surface;
        w.noninteractive.weak_bg_fill = self.surface;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text_secondary);
        // egui kaydırıcı çizgisini ve onay kutusunu `bg_fill` ile, düğmeleri `weak_bg_fill` ile boyar.
        w.inactive.bg_fill = self.slider_track;
        w.inactive.weak_bg_fill = self.surface;
        w.inactive.bg_stroke = Stroke::new(1.0, self.border);
        w.inactive.fg_stroke = Stroke::new(1.0, self.text_primary);
        w.hovered.bg_fill = self.surface_hover;
        w.hovered.weak_bg_fill = self.surface_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        w.hovered.fg_stroke = Stroke::new(1.5, self.text_primary);
        w.active.bg_fill = self.accent;
        w.active.weak_bg_fill = self.accent;
        w.active.bg_stroke = Stroke::new(1.0, self.accent);
        w.active.fg_stroke = Stroke::new(2.0, self.accent_text);
        w.open.bg_fill = self.surface_hover;
        w.open.weak_bg_fill = self.surface_hover;
        w.open.fg_stroke = Stroke::new(1.0, self.text_primary);
        v
    }
}

fn letterbox_color(mode: LetterboxMode, black: Color32, theme_bg: Color32) -> Color32 {
    match mode {
        LetterboxMode::Black => black,
        LetterboxMode::Theme => theme_bg,
    }
}

/// Seçimi uygular: egui'nin tema tercihini ayarlar ve her iki tema için
/// token'lardan üretilen `Visuals` değerlerini yazar. Yeniden başlatma gerektirmez.
pub fn apply_theme(ctx: &egui::Context, choice: ThemeChoice, letterbox: LetterboxMode, accent: Option<Color32>) {
    let pref = match choice {
        ThemeChoice::Dark => egui::ThemePreference::Dark,
        ThemeChoice::Light => egui::ThemePreference::Light,
        ThemeChoice::System => egui::ThemePreference::System,
    };
    ctx.set_theme(pref);
    ctx.all_styles_mut(|style| {
        // egui'nin 9 puntoluk küçük yazısı okunmuyor.
        style.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        style.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
    });
    ctx.set_visuals_of(
        egui::Theme::Dark,
        ThemeTokens::dark(letterbox).with_accent(accent).to_visuals(),
    );
    ctx.set_visuals_of(
        egui::Theme::Light,
        ThemeTokens::light(letterbox).with_accent(accent).to_visuals(),
    );
}

/// Aktif çözümlenmiş tema için tokenlar.
pub fn current_tokens(ctx: &egui::Context, choice: ThemeChoice, letterbox: LetterboxMode, accent: Option<Color32>) -> ThemeTokens {
    let resolved = choice.resolve(ctx.system_theme());
    ThemeTokens::for_theme(resolved, letterbox).with_accent(accent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_choices_ignore_system() {
        assert_eq!(ThemeChoice::Dark.resolve(Some(egui::Theme::Light)), ResolvedTheme::Dark);
        assert_eq!(ThemeChoice::Light.resolve(Some(egui::Theme::Dark)), ResolvedTheme::Light);
    }

    #[test]
    fn system_follows_os_and_defaults_to_dark() {
        assert_eq!(ThemeChoice::System.resolve(Some(egui::Theme::Light)), ResolvedTheme::Light);
        assert_eq!(ThemeChoice::System.resolve(Some(egui::Theme::Dark)), ResolvedTheme::Dark);
        assert_eq!(ThemeChoice::System.resolve(None), ResolvedTheme::Dark);
    }

    #[test]
    fn letterbox_defaults_to_black_in_both_themes() {
        assert_eq!(ThemeTokens::dark(LetterboxMode::Black).video_letterbox, Color32::BLACK);
        assert_eq!(ThemeTokens::light(LetterboxMode::Black).video_letterbox, Color32::BLACK);
    }

    #[test]
    fn letterbox_theme_mode_uses_theme_background() {
        let dark = ThemeTokens::dark(LetterboxMode::Theme);
        assert_eq!(dark.video_letterbox, dark.background);
    }

    #[test]
    fn light_and_dark_tokens_differ_and_have_matching_mode() {
        let d = ThemeTokens::dark(LetterboxMode::Black);
        let l = ThemeTokens::light(LetterboxMode::Black);
        assert_ne!(d.background, l.background);
        assert_ne!(d.text_primary, l.text_primary);
        assert_eq!(d.mode, ResolvedTheme::Dark);
        assert_eq!(l.mode, ResolvedTheme::Light);
    }

    /// WCAG karşıtlık oranı.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let part = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn colors_are_readable_in_both_themes() {
        for t in [ThemeTokens::dark(LetterboxMode::Black), ThemeTokens::light(LetterboxMode::Black)] {
            for bg in [t.background, t.surface] {
                for text in [t.text_primary, t.text_secondary, t.accent, t.success, t.warning, t.danger] {
                    assert!(contrast(text, bg) >= 4.5, "{:?} {text:?} / {bg:?}: {}", t.mode, contrast(text, bg));
                }
                assert!(contrast(t.slider_track, bg) >= 3.0, "{:?} denetim kenarı: {}", t.mode, contrast(t.slider_track, bg));
            }
            assert!(contrast(t.accent_text, t.accent) >= 4.5);
        }
    }

    #[test]
    fn visuals_follow_tokens() {
        let t = ThemeTokens::light(LetterboxMode::Black);
        let v = t.to_visuals();
        assert!(!v.dark_mode);
        assert_eq!(v.panel_fill, t.background);
        assert_eq!(v.hyperlink_color, t.accent);
    }

    #[test]
    fn theme_choice_serializes_lowercase() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct W {
            theme: ThemeChoice,
        }
        let s = toml::to_string(&W { theme: ThemeChoice::System }).unwrap();
        assert_eq!(s.trim(), "theme = \"system\"");
        let back: W = toml::from_str("theme = \"dark\"").unwrap();
        assert_eq!(back.theme, ThemeChoice::Dark);
    }
}
