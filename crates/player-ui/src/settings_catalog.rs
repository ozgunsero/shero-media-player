//! Ayar Paneli kategorileri ve arama kataloğu. Arama, GUI'den bağımsız olarak
//! burada test edilir.

use i18n::Text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    General,
    Appearance,
    Playback,
    Audio,
    Subtitle,
    Plugins,
    Codecs,
    Shortcuts,
    Advanced,
}

impl Category {
    pub const ALL: [Category; 9] = [
        Category::General,
        Category::Appearance,
        Category::Playback,
        Category::Audio,
        Category::Subtitle,
        Category::Plugins,
        Category::Codecs,
        Category::Shortcuts,
        Category::Advanced,
    ];

    pub fn label(self) -> Text {
        match self {
            Category::General => Text("Genel", "General"),
            Category::Appearance => Text("Görünüm & Tema", "Appearance & Theme"),
            Category::Playback => Text("Oynatma & Video", "Playback & Video"),
            Category::Audio => Text("Ses & Ekolayzır", "Audio & Equalizer"),
            Category::Subtitle => Text("Altyazı", "Subtitles"),
            Category::Plugins => Text("Eklentiler", "Plugins"),
            Category::Codecs => Text("Codecler", "Codecs"),
            Category::Shortcuts => Text("Kısayollar", "Shortcuts"),
            Category::Advanced => Text("Gelişmiş", "Advanced"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingEntry {
    pub id: &'static str,
    pub category: Category,
    pub title: Text,
    /// Aramada da eşleşen ek anahtar kelimeler (boşlukla ayrılmış).
    pub keywords: &'static str,
    /// Değiştiğinde yeniden başlatma gerektiren ayar mı?
    pub restart_required: bool,
}

pub const CATALOG: &[SettingEntry] = &[
    SettingEntry { id: "language", category: Category::General, title: Text("Arayüz dili", "Interface language"), keywords: "türkçe turkish ingilizce english", restart_required: false },
    SettingEntry { id: "resume", category: Category::General, title: Text("Son kalınan yerden devam et", "Resume where you left off"), keywords: "resume kaldığım yer", restart_required: false },
    SettingEntry { id: "start_maximized", category: Category::General, title: Text("Pencere açılışta büyütülmüş", "Start maximized"), keywords: "maximize tam pencere window", restart_required: false },
    SettingEntry { id: "add_on_open", category: Category::General, title: Text("Açılan dosyayı oynatma listesine ekle", "Add opened files to the playlist"), keywords: "playlist liste", restart_required: false },
    SettingEntry { id: "theme", category: Category::Appearance, title: Text("Tema", "Theme"), keywords: "koyu açık sistem dark light renk system color", restart_required: false },
    SettingEntry { id: "letterbox", category: Category::Appearance, title: Text("Video arka planı (letterbox)", "Video background (letterbox)"), keywords: "siyah zemin kontrast black", restart_required: false },
    SettingEntry { id: "show_playlist", category: Category::Appearance, title: Text("Oynatma listesini göster", "Show playlist"), keywords: "playlist panel", restart_required: false },
    SettingEntry { id: "hwdec", category: Category::Playback, title: Text("Donanım hızlandırma (hwdec)", "Hardware decoding (hwdec)"), keywords: "d3d11va nvdec dxva2 gpu decode acceleration", restart_required: false },
    SettingEntry { id: "default_speed", category: Category::Playback, title: Text("Varsayılan oynatma hızı", "Default playback speed"), keywords: "speed 0.25 4x hız", restart_required: false },
    SettingEntry { id: "screenshot_dir", category: Category::Playback, title: Text("Ekran görüntüsü klasörü", "Screenshot folder"), keywords: "screenshot resim kaydet save", restart_required: false },
    SettingEntry { id: "screenshot_format", category: Category::Playback, title: Text("Ekran görüntüsü biçimi", "Screenshot format"), keywords: "png jpg", restart_required: false },
    SettingEntry { id: "sync_offset", category: Category::Playback, title: Text("Ses-video senkron kaydırma (ms)", "Audio-video sync offset (ms)"), keywords: "offset gecikme delay", restart_required: false },
    SettingEntry { id: "volume", category: Category::Audio, title: Text("Başlangıç ses seviyesi", "Initial volume"), keywords: "volume ses yüzde", restart_required: false },
    SettingEntry { id: "eq_enabled", category: Category::Audio, title: Text("Ekolayzır", "Equalizer"), keywords: "equalizer eq bant", restart_required: false },
    SettingEntry { id: "eq_preamp", category: Category::Audio, title: Text("Ön amfi (preamp)", "Preamp"), keywords: "preamp kazanç db gain", restart_required: false },
    SettingEntry { id: "eq_bands", category: Category::Audio, title: Text("10 bant kazançları", "10 band gains"), keywords: "31hz 62hz 1khz 16khz", restart_required: false },
    SettingEntry { id: "audio_device", category: Category::Audio, title: Text("Ses çıkış cihazı", "Audio output device"), keywords: "device cihaz hoparlör kulaklık wasapi speaker headphones", restart_required: false },
    SettingEntry { id: "eq_night", category: Category::Audio, title: Text("Gece modu", "Night mode"), keywords: "night compressor sıkıştırma compression", restart_required: false },
    SettingEntry { id: "eq_presets", category: Category::Audio, title: Text("Hazır presetler", "Built-in presets"), keywords: "rock pop jazz classical bass cinema night vocal", restart_required: false },
    SettingEntry { id: "sub_font_size", category: Category::Subtitle, title: Text("Altyazı font boyutu", "Subtitle font size"), keywords: "font yazı boyut", restart_required: false },
    SettingEntry { id: "sub_font_color", category: Category::Subtitle, title: Text("Altyazı rengi", "Subtitle color"), keywords: "renk color", restart_required: false },
    SettingEntry { id: "sub_border", category: Category::Subtitle, title: Text("Altyazı kenarlığı", "Subtitle border"), keywords: "outline border", restart_required: false },
    SettingEntry { id: "sub_secondary", category: Category::Subtitle, title: Text("Çift altyazı", "Dual subtitles"), keywords: "ikinci secondary iki dil second two languages", restart_required: false },
    SettingEntry { id: "sub_encoding", category: Category::Subtitle, title: Text("Karakter kodlaması", "Character encoding"), keywords: "windows-1254 utf-8 türkçe encoding turkish", restart_required: false },
    SettingEntry { id: "sub_auto_scan", category: Category::Subtitle, title: Text("Klasörde otomatik altyazı tarama", "Find subtitles in the folder automatically"), keywords: "srt tara scan", restart_required: false },
    SettingEntry { id: "sub_delay_step", category: Category::Subtitle, title: Text("Altyazı gecikme adımı (ms)", "Subtitle delay step (ms)"), keywords: "delay adım", restart_required: false },
    SettingEntry { id: "plugins", category: Category::Plugins, title: Text("Wasm eklentileri", "Wasm plugins"), keywords: "plugin wasm eklenti", restart_required: false },
    SettingEntry { id: "codecs", category: Category::Codecs, title: Text("Codec Yöneticisi", "Codec Manager"), keywords: "codec ffmpeg indir kur tara download install scan", restart_required: false },
    SettingEntry { id: "shortcuts", category: Category::Shortcuts, title: Text("Klavye kısayolları", "Keyboard shortcuts"), keywords: "keyboard tuş hotkey key", restart_required: false },
    SettingEntry { id: "log_level", category: Category::Advanced, title: Text("Log seviyesi", "Log level"), keywords: "log debug trace hata error", restart_required: true },
    SettingEntry { id: "mpv_args", category: Category::Advanced, title: Text("libmpv ek parametreleri", "Extra libmpv parameters"), keywords: "mpv conf cli argüman argument", restart_required: true },
    SettingEntry { id: "cache_secs", category: Category::Advanced, title: Text("Ağ önbelleği (sn)", "Network cache (s)"), keywords: "cache ağ network stream", restart_required: true },
    SettingEntry { id: "open_logs", category: Category::Advanced, title: Text("Log klasörünü aç", "Open log folder"), keywords: "log klasör explorer", restart_required: false },
    SettingEntry { id: "default_apps", category: Category::General, title: Text("Windows varsayılan oynatıcısı", "Windows default player"), keywords: "varsayılan uygulama dosya ilişkilendir default apps file association", restart_required: false },
    SettingEntry { id: "update", category: Category::General, title: Text("Sürüm güncelleme", "Software update"), keywords: "güncelle yeni sürüm github version upgrade", restart_required: false },
    SettingEntry { id: "check_updates", category: Category::General, title: Text("Açılışta güncellemeleri denetle", "Check for updates at startup"), keywords: "güncelle otomatik sürüm version auto", restart_required: false },
    SettingEntry { id: "config_io", category: Category::General, title: Text("Ayarları içe / dışa aktar", "Import / export settings"), keywords: "import export yedek toml config backup", restart_required: false },
    SettingEntry { id: "reset", category: Category::General, title: Text("Tüm ayarları sıfırla", "Reset all settings"), keywords: "reset varsayılan fabrika default", restart_required: false },
    SettingEntry { id: "accent", category: Category::Appearance, title: Text("Vurgu rengi", "Accent color"), keywords: "accent renk color", restart_required: false },
    SettingEntry { id: "ui_scale", category: Category::Appearance, title: Text("Arayüz ölçeği", "Interface scale"), keywords: "scale boyut büyüt zoom size", restart_required: false },
    SettingEntry { id: "always_on_top", category: Category::Appearance, title: Text("Her zaman üstte", "Always on top"), keywords: "pencere topmost window", restart_required: false },
    SettingEntry { id: "repeat", category: Category::Playback, title: Text("Dosya bitince tekrar", "Repeat at end of file"), keywords: "repeat loop döngü liste playlist", restart_required: false },
    SettingEntry { id: "glsl", category: Category::Playback, title: Text("GLSL gölgelendiriciler", "GLSL shaders"), keywords: "shader glsl anime4k fsr", restart_required: false },
    SettingEntry { id: "normalize", category: Category::Audio, title: Text("Ses seviyesini dengele", "Normalize volume"), keywords: "normalization normalizasyon loudness", restart_required: false },
    SettingEntry { id: "sub_font", category: Category::Subtitle, title: Text("Altyazı yazı tipi", "Subtitle font"), keywords: "font yazı tipi", restart_required: false },
];

/// Türkçe karakterleri katlayarak küçük harfe çevirir ("Ekolayzır" -> "ekolayzir").
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let mapped = match c {
                'İ' | 'I' => 'i',
                'ı' => 'i',
                'ş' | 'Ş' => 's',
                'ğ' | 'Ğ' => 'g',
                'ü' | 'Ü' => 'u',
                'ö' | 'Ö' => 'o',
                'ç' | 'Ç' => 'c',
                other => other,
            };
            mapped.to_lowercase()
        })
        .collect()
}

/// Sorguyla eşleşen ayar kimlikleri. Boş sorgu tüm ayarları döndürür.
/// Her sorgu kelimesi başlık, kategori veya anahtar kelimelerden birinde geçmelidir (VE mantığı).
pub fn search(query: &str) -> Vec<&'static SettingEntry> {
    let terms: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    CATALOG
        .iter()
        .filter(|e| {
            if terms.is_empty() {
                return true;
            }
            // İki dilde birden aranır; arayüz dili ne olursa olsun bilinen ad bulunsun.
            let (title, category) = (e.title, e.category.label());
            let haystack = fold(&format!("{} {} {} {} {}", title.0, title.1, e.keywords, category.0, category.1));
            terms.iter().all(|t| haystack.contains(t.as_str()))
        })
        .collect()
}

pub fn entries_in(category: Category) -> impl Iterator<Item = &'static SettingEntry> {
    CATALOG.iter().filter(move |e| e.category == category)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_and_every_category_has_entries() {
        let ids: HashSet<&str> = CATALOG.iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), CATALOG.len());
        for c in Category::ALL {
            assert!(entries_in(c).next().is_some(), "{:?} boş", c);
        }
    }

    #[test]
    fn empty_query_returns_everything() {
        assert_eq!(search("   ").len(), CATALOG.len());
    }

    #[test]
    fn turkish_diacritics_are_folded_in_search() {
        let hits: Vec<&str> = search("ekolayzir").iter().map(|e| e.id).collect();
        assert!(hits.contains(&"eq_enabled"));
        assert!(search("ÇİFT").iter().any(|e| e.id == "sub_secondary"));
    }

    #[test]
    fn keywords_match_and_terms_are_combined() {
        assert!(search("hwdec").iter().any(|e| e.id == "hwdec"));
        let narrow: Vec<&str> = search("altyazı kodlama").iter().map(|e| e.id).collect();
        assert_eq!(narrow, vec!["sub_encoding"]);
        assert!(search("zzzbulunmaz").is_empty());
    }

    #[test]
    fn both_languages_are_searchable() {
        for query in ["dil", "language", "english"] {
            assert!(search(query).iter().any(|e| e.id == "language"), "{query}");
        }
        assert!(search("dual subtitles").iter().any(|e| e.id == "sub_secondary"));
    }

    #[test]
    fn category_name_is_searchable() {
        assert!(search("codecler").iter().any(|e| e.category == Category::Codecs));
    }
}
