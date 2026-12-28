//! Ayar Paneli kategorileri ve arama kataloğu. Arama, GUI'den bağımsız olarak
//! burada test edilir.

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

    pub fn label(self) -> &'static str {
        match self {
            Category::General => "Genel",
            Category::Appearance => "Görünüm & Tema",
            Category::Playback => "Oynatma & Video",
            Category::Audio => "Ses & Ekolayzır",
            Category::Subtitle => "Altyazı",
            Category::Plugins => "Eklentiler",
            Category::Codecs => "Codecler",
            Category::Shortcuts => "Kısayollar",
            Category::Advanced => "Gelişmiş",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingEntry {
    pub id: &'static str,
    pub category: Category,
    pub title: &'static str,
    /// Aramada da eşleşen ek anahtar kelimeler (boşlukla ayrılmış).
    pub keywords: &'static str,
    /// Değiştiğinde yeniden başlatma gerektiren ayar mı?
    pub restart_required: bool,
}

pub const CATALOG: &[SettingEntry] = &[
    SettingEntry { id: "resume", category: Category::General, title: "Son kalınan yerden devam et", keywords: "resume kaldığım yer", restart_required: false },
    SettingEntry { id: "start_maximized", category: Category::General, title: "Pencere açılışta büyütülmüş", keywords: "maximize tam pencere", restart_required: false },
    SettingEntry { id: "add_on_open", category: Category::General, title: "Açılan dosyayı oynatma listesine ekle", keywords: "playlist liste", restart_required: false },
    SettingEntry { id: "theme", category: Category::Appearance, title: "Tema", keywords: "koyu açık sistem dark light renk", restart_required: false },
    SettingEntry { id: "letterbox", category: Category::Appearance, title: "Video arka planı (letterbox)", keywords: "siyah zemin kontrast", restart_required: false },
    SettingEntry { id: "show_playlist", category: Category::Appearance, title: "Oynatma listesini göster", keywords: "playlist panel", restart_required: false },
    SettingEntry { id: "hwdec", category: Category::Playback, title: "Donanım hızlandırma (hwdec)", keywords: "d3d11va nvdec dxva2 gpu decode", restart_required: false },
    SettingEntry { id: "default_speed", category: Category::Playback, title: "Varsayılan oynatma hızı", keywords: "speed 0.25 4x hız", restart_required: false },
    SettingEntry { id: "screenshot_dir", category: Category::Playback, title: "Ekran görüntüsü klasörü", keywords: "screenshot resim kaydet", restart_required: false },
    SettingEntry { id: "screenshot_format", category: Category::Playback, title: "Ekran görüntüsü biçimi", keywords: "png jpg", restart_required: false },
    SettingEntry { id: "sync_offset", category: Category::Playback, title: "Ses-video senkron kaydırma (ms)", keywords: "offset gecikme delay", restart_required: false },
    SettingEntry { id: "volume", category: Category::Audio, title: "Başlangıç ses seviyesi", keywords: "volume ses yüzde", restart_required: false },
    SettingEntry { id: "eq_enabled", category: Category::Audio, title: "Ekolayzır (bypass kapalı)", keywords: "equalizer eq bant", restart_required: false },
    SettingEntry { id: "eq_preamp", category: Category::Audio, title: "Ön amfi (preamp)", keywords: "preamp kazanç db", restart_required: false },
    SettingEntry { id: "eq_bands", category: Category::Audio, title: "10 bant kazançları", keywords: "31hz 62hz 1khz 16khz", restart_required: false },
    SettingEntry { id: "audio_device", category: Category::Audio, title: "Ses çıkış cihazı", keywords: "device cihaz hoparlör kulaklık wasapi", restart_required: false },
    SettingEntry { id: "eq_night", category: Category::Audio, title: "Gece modu", keywords: "night compressor sıkıştırma", restart_required: false },
    SettingEntry { id: "eq_presets", category: Category::Audio, title: "Hazır presetler", keywords: "rock pop jazz classical bass cinema night vocal", restart_required: false },
    SettingEntry { id: "sub_font_size", category: Category::Subtitle, title: "Altyazı font boyutu", keywords: "font yazı boyut", restart_required: false },
    SettingEntry { id: "sub_font_color", category: Category::Subtitle, title: "Altyazı rengi", keywords: "renk color", restart_required: false },
    SettingEntry { id: "sub_border", category: Category::Subtitle, title: "Altyazı kenarlığı", keywords: "outline border", restart_required: false },
    SettingEntry { id: "sub_secondary", category: Category::Subtitle, title: "Çift altyazı", keywords: "ikinci secondary iki dil", restart_required: false },
    SettingEntry { id: "sub_encoding", category: Category::Subtitle, title: "Karakter kodlaması", keywords: "windows-1254 utf-8 türkçe encoding", restart_required: false },
    SettingEntry { id: "sub_auto_scan", category: Category::Subtitle, title: "Klasörde otomatik altyazı tarama", keywords: "srt tara", restart_required: false },
    SettingEntry { id: "sub_delay_step", category: Category::Subtitle, title: "Altyazı gecikme adımı (ms)", keywords: "delay adım", restart_required: false },
    SettingEntry { id: "plugins", category: Category::Plugins, title: "Wasm eklentileri", keywords: "plugin wasm eklenti", restart_required: false },
    SettingEntry { id: "codecs", category: Category::Codecs, title: "Codec Yöneticisi", keywords: "codec ffmpeg indir kur tara", restart_required: false },
    SettingEntry { id: "shortcuts", category: Category::Shortcuts, title: "Klavye kısayolları", keywords: "keyboard tuş hotkey", restart_required: false },
    SettingEntry { id: "log_level", category: Category::Advanced, title: "Log seviyesi", keywords: "log debug trace hata", restart_required: true },
    SettingEntry { id: "mpv_args", category: Category::Advanced, title: "libmpv ek parametreleri", keywords: "mpv conf cli argüman", restart_required: true },
    SettingEntry { id: "cache_secs", category: Category::Advanced, title: "Ağ önbelleği (sn)", keywords: "cache ağ network stream", restart_required: true },
    SettingEntry { id: "open_logs", category: Category::Advanced, title: "Log klasörünü aç", keywords: "log klasör explorer", restart_required: false },
    SettingEntry { id: "config_io", category: Category::General, title: "Ayarları içe / dışa aktar", keywords: "import export yedek toml config", restart_required: false },
    SettingEntry { id: "reset", category: Category::General, title: "Tüm ayarları sıfırla", keywords: "reset varsayılan fabrika", restart_required: false },
    SettingEntry { id: "accent", category: Category::Appearance, title: "Vurgu rengi", keywords: "accent renk color", restart_required: false },
    SettingEntry { id: "ui_scale", category: Category::Appearance, title: "Arayüz ölçeği", keywords: "scale boyut büyüt zoom", restart_required: false },
    SettingEntry { id: "always_on_top", category: Category::Appearance, title: "Her zaman üstte", keywords: "pencere topmost", restart_required: false },
    SettingEntry { id: "repeat", category: Category::Playback, title: "Dosya bitince tekrar", keywords: "repeat loop döngü liste", restart_required: false },
    SettingEntry { id: "glsl", category: Category::Playback, title: "GLSL gölgelendiriciler", keywords: "shader glsl anime4k fsr", restart_required: false },
    SettingEntry { id: "normalize", category: Category::Audio, title: "Ses seviyesini dengele", keywords: "normalization normalizasyon loudness", restart_required: false },
    SettingEntry { id: "sub_font", category: Category::Subtitle, title: "Altyazı yazı tipi", keywords: "font yazı tipi", restart_required: false },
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
            let haystack = fold(&format!("{} {} {}", e.title, e.keywords, e.category.label()));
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
    fn category_name_is_searchable() {
        assert!(search("codecler").iter().any(|e| e.category == Category::Codecs));
    }
}
