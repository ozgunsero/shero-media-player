//! Altyazı yardımcıları: uzantı denetimi, yan dosya bulma, kodlama algılama ve
//! çift altyazı (primary/secondary) seçim durumu.

use i18n::tr;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, Result};

/// Desteklenen altyazı uzantıları (küçük harf).
pub const SUBTITLE_EXTENSIONS: [&str; 5] = ["srt", "ass", "ssa", "vtt", "sub"];

/// Videonun yanındaki altyazıları aranan alt klasör adları (küçük harf).
const SUBTITLE_SUBDIRS: [&str; 5] = ["subs", "subtitles", "altyazi", "altyazı", "altyazılar"];

/// Video uzantıları: bir klasörde birden çok video varsa dil-only altyazılar eşleştirilmez.
const VIDEO_EXTENSIONS: [&str; 9] = ["mkv", "mp4", "avi", "mov", "wmv", "m4v", "webm", "ts", "mpg"];

/// Dil adı/kodu → (kısa kod, görünen ad). Dosya adındaki belirteçlerle eşleşir.
const LANGUAGES: &[(&[&str], &str, &str)] = &[
    (&["english", "en", "eng", "ingilizce"], "en", "English"),
    (&["turkish", "turkce", "türkçe", "tr", "tur"], "tr", "Türkçe"),
    (&["french", "fr", "fre", "fra", "fransizca", "fransızca"], "fr", "Français"),
    (&["german", "de", "ger", "deu", "almanca"], "de", "Deutsch"),
    (&["spanish", "es", "spa", "ispanyolca"], "es", "Español"),
    (&["italian", "it", "ita", "italyanca"], "it", "Italiano"),
    (&["russian", "ru", "rus", "rusca"], "ru", "Русский"),
];

/// Altyazı dosya adından dil etiketini bulur (`Pitch...-English.srt` → `("en", "English")`).
pub fn language_label(stem: &str) -> Option<(&'static str, &'static str)> {
    let lower = stem.to_lowercase();
    lower
        .split(is_name_separator)
        .filter(|t| !t.is_empty())
        .find_map(|token| {
            LANGUAGES
                .iter()
                .find(|(words, _, _)| words.contains(&token))
                .map(|(_, code, title)| (*code, *title))
        })
}

/// Ad ayraçları: `. - _ boşluk ( [`.
fn is_name_separator(c: char) -> bool {
    matches!(c, '.' | '-' | '_' | ' ' | '(' | '[' | ')' | ']')
}

/// `sub` dosya adı, `video` adıyla eşleşiyor mu? Tam ad veya ayraçla ayrılmış önek.
fn name_matches_video(sub_stem: &str, video_stem: &str) -> bool {
    if sub_stem == video_stem {
        return true;
    }
    let Some(rest) = sub_stem.strip_prefix(video_stem) else {
        return false;
    };
    match rest.chars().next() {
        Some(c) if is_name_separator(c) => true,
        // Ayraçsız dil eki: `...LAMAEnglish` → "english" bir dil adıdır.
        Some(_) => language_label(rest).is_some() && rest.chars().all(char::is_alphabetic),
        None => false,
    }
}

/// Dil-only altyazılar (`2_English`, `tr`) — önek sayı/ayraç olabilir.
fn is_language_only_stem(stem: &str) -> bool {
    let word = stem.trim_start_matches(|c: char| c.is_ascii_digit() || is_name_separator(c));
    language_label(word).is_some() && word.chars().all(|c| !c.is_ascii_digit())
}

/// Desteklenen altyazı biçimleri.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtitleFormat {
    Srt,
    Ass,
    Ssa,
    Vtt,
    Sub,
}

impl SubtitleFormat {
    /// Yolun uzantısından biçim çıkarır (büyük/küçük harf duyarsız).
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "srt" => Some(Self::Srt),
            "ass" => Some(Self::Ass),
            "ssa" => Some(Self::Ssa),
            "vtt" => Some(Self::Vtt),
            "sub" => Some(Self::Sub),
            _ => None,
        }
    }
}

/// Bir yolun desteklenen bir altyazı dosyası olup olmadığını denetler.
pub fn is_subtitle_path(path: &Path) -> bool {
    SubtitleFormat::from_path(path).is_some()
}

/// Altyazı metninin kodlaması.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtitleEncoding {
    /// UTF-8 (BOM'lu ya da BOM'suz) ve UTF-16 BOM'lu dosyalar bu gruba girer.
    Utf8,
    /// Windows-1254 (Türkçe ANSI): ğ ş ı İ Ş Ğ gibi harfler için.
    Windows1254,
}

impl SubtitleEncoding {
    /// mpv `sub-codepage` özelliği için kodlama adı.
    pub fn mpv_codepage(self) -> &'static str {
        match self {
            Self::Utf8 => "utf-8",
            Self::Windows1254 => "windows-1254",
        }
    }

    /// `config.toml` içindeki `subtitle.encoding` değerini çözer.
    /// `auto` ve bilinmeyen değerler `None` döner (otomatik algılama).
    pub fn from_config(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "utf-8" | "utf8" => Some(Self::Utf8),
            "windows-1254" | "cp1254" | "1254" => Some(Self::Windows1254),
            _ => None,
        }
    }
}

/// Bayt dizisinin kodlamasını algılar. BOM varsa ona bakar; geçerli UTF-8 ise
/// UTF-8, değilse Türkçe kullanıcılar için Windows-1254 kabul edilir.
pub fn detect_encoding(bytes: &[u8]) -> SubtitleEncoding {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) || bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return SubtitleEncoding::Utf8;
    }
    if std::str::from_utf8(bytes).is_ok() {
        SubtitleEncoding::Utf8
    } else {
        SubtitleEncoding::Windows1254
    }
}

/// Bayt dizisini çözer ve kullanılan kodlamayı döner. `forced` verilirse algılama atlanır.
pub fn decode_subtitle_bytes(bytes: &[u8], forced: Option<SubtitleEncoding>) -> (String, SubtitleEncoding) {
    // UTF-16 BOM'ları her zaman öncelikli.
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (text, _, _) = encoding_rs::UTF_16LE.decode(&bytes[2..]);
        return (text.into_owned(), SubtitleEncoding::Utf8);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (text, _, _) = encoding_rs::UTF_16BE.decode(&bytes[2..]);
        return (text.into_owned(), SubtitleEncoding::Utf8);
    }
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let encoding = forced.unwrap_or_else(|| detect_encoding(body));
    match encoding {
        SubtitleEncoding::Utf8 => (String::from_utf8_lossy(body).into_owned(), SubtitleEncoding::Utf8),
        SubtitleEncoding::Windows1254 => {
            let (text, _, _) = encoding_rs::WINDOWS_1254.decode(body);
            (text.into_owned(), SubtitleEncoding::Windows1254)
        }
    }
}

/// Altyazı dosyasını okur ve çözer.
pub fn read_subtitle_file(path: &Path, forced: Option<SubtitleEncoding>) -> Result<(String, SubtitleEncoding)> {
    let bytes = std::fs::read(path).map_err(|source| CoreError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(decode_subtitle_bytes(&bytes, forced))
}

/// Videonun yanındaki altyazı dosyalarını bulur.
///
/// Arama sırası:
/// 1. Video ile aynı klasör: `film.srt` (tam ad eşleşmesi) ve `film.*.srt` (dil eki, ör. `film.tr.srt`).
/// 2. Aynı klasördeki `Subs`, `Subtitles`, `Altyazı`, `Altyazılar` gibi alt klasörler (aynı kurallarla).
///
/// Tam eşleşmeler önce, sonra ada göre sıralanır. Alt klasör yoksa hata vermez.
pub fn find_subtitles_for(video: &Path) -> Result<Vec<PathBuf>> {
    let Some(dir) = video.parent() else {
        return Ok(Vec::new());
    };
    let Some(stem) = video.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else {
        return Ok(Vec::new());
    };

    // Aynı klasördeki diğer videolar: daha uzun adı eşleşen altyazı onlara aittir (film.mkv / film-2.mkv + film-2.srt).
    let others: Vec<String> = video_stems(dir).into_iter().filter(|s| *s != stem).collect();
    let single_video = others.is_empty();
    let owns = |sub_stem: &str| !others.iter().any(|o| o.len() > stem.len() && name_matches_video(sub_stem, o));

    let mut exact = Vec::new();
    let mut tagged = Vec::new();
    let mut language_only = Vec::new();
    collect_matches(dir, &stem, &owns, &mut exact, &mut tagged)?;

    for entry in read_dir_sorted(dir)? {
        if entry.is_dir() {
            let name = entry
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if SUBTITLE_SUBDIRS.contains(&name.as_str()) {
                collect_matches(&entry, &stem, &owns, &mut exact, &mut tagged)?;
                // Dil-only adaylar yalnızca klasörde tek video varsa alınır.
                if single_video {
                    collect_language_only(&entry, &mut language_only);
                }
            }
        }
    }

    let by_name = |a: &PathBuf, b: &PathBuf| a.file_name().cmp(&b.file_name());
    exact.sort_by(by_name);
    tagged.sort_by(by_name);
    language_only.sort_by(by_name);
    exact.dedup();
    let mut out = exact;
    for p in tagged.into_iter().chain(language_only) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    Ok(out)
}

/// Klasördeki video dosyalarının (küçük harf) dosya adları.
fn video_stems(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|e| VIDEO_EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))
                    .unwrap_or(false)
        })
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .collect()
}

/// `2_English.srt`, `tr.srt` gibi yalnızca dil adı taşıyan altyazıları toplar.
fn collect_language_only(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_subtitle_path(&path) {
            continue;
        }
        let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else {
            continue;
        };
        if is_language_only_stem(&stem) {
            out.push(path);
        }
    }
}

fn collect_matches(
    dir: &Path,
    video_stem_lower: &str,
    owns: &dyn Fn(&str) -> bool,
    exact: &mut Vec<PathBuf>,
    tagged: &mut Vec<PathBuf>,
) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_subtitle_path(&path) {
            continue;
        }
        let Some(file_stem) = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else {
            continue;
        };
        if !name_matches_video(&file_stem, video_stem_lower) || !owns(&file_stem) {
            continue;
        }
        if file_stem == video_stem_lower {
            exact.push(path);
        } else {
            tagged.push(path);
        }
    }
    Ok(())
}

fn read_dir_sorted(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd.flatten().map(|e| e.path()).collect(),
        Err(source) => {
            return Err(CoreError::Io {
                path: dir.to_path_buf(),
                source,
            })
        }
    };
    out.sort();
    Ok(out)
}

/// Çift altyazı seçimi. mpv'de `sid` (primary) ve `secondary-sid` özellikleriyle eşlenir.
/// Aynı iz hem primary hem secondary olamaz.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SubtitleSelection {
    /// Birincil altyazı izi kimliği (`None` = kapalı).
    pub primary: Option<i64>,
    /// İkincil altyazı izi kimliği (`None` = kapalı).
    pub secondary: Option<i64>,
}

impl SubtitleSelection {
    /// Birincil izi seçer. İkincil iz aynıysa ikincil kapatılır.
    pub fn set_primary(&mut self, track: Option<i64>) {
        self.primary = track;
        if track.is_some() && self.secondary == track {
            self.secondary = None;
        }
    }

    /// İkincil izi seçer. Primary ile aynı iz istenirse hata döner.
    pub fn set_secondary(&mut self, track: Option<i64>) -> Result<()> {
        if track.is_some() && track == self.primary {
            return Err(CoreError::InvalidArgument(
                tr("ikincil altyazı, birincil altyazı ile aynı olamaz", "the secondary subtitle cannot be the same as the primary").to_string(),
            ));
        }
        self.secondary = track;
        Ok(())
    }

    /// Çift altyazı etkin mi (ikisi de seçili)?
    pub fn is_dual(&self) -> bool {
        self.primary.is_some() && self.secondary.is_some()
    }

    /// mpv `sid` değeri: iz kimliği ya da `no`.
    pub fn mpv_sid(&self) -> String {
        self.primary.map(|id| id.to_string()).unwrap_or_else(|| "no".to_string())
    }

    /// mpv `secondary-sid` değeri: iz kimliği ya da `no`.
    pub fn mpv_secondary_sid(&self) -> String {
        self.secondary.map(|id| id.to_string()).unwrap_or_else(|| "no".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::unique_temp_dir;

    #[test]
    fn extension_checks() {
        assert!(is_subtitle_path(Path::new("D:/a/film.SRT")));
        assert!(is_subtitle_path(Path::new("film.ass")));
        assert!(is_subtitle_path(Path::new("film.SSA")));
        assert_eq!(SubtitleFormat::from_path(Path::new("x.ssa")), Some(SubtitleFormat::Ssa));
        assert!(is_subtitle_path(Path::new("film.vtt")));
        assert!(is_subtitle_path(Path::new("film.sub")));
        assert!(!is_subtitle_path(Path::new("film.mkv")));
        assert!(!is_subtitle_path(Path::new("film")));
        assert_eq!(SubtitleFormat::from_path(Path::new("x.vtt")), Some(SubtitleFormat::Vtt));
    }

    #[test]
    fn decodes_windows_1254_turkish_letters() {
        // "şğıİŞĞ" Windows-1254 karşılıkları.
        let bytes = [0xFE, 0xF0, 0xFD, 0xDD, 0xDE, 0xD0];
        let (text, enc) = decode_subtitle_bytes(&bytes, None);
        assert_eq!(enc, SubtitleEncoding::Windows1254);
        assert_eq!(text, "şğıİŞĞ");
    }

    #[test]
    fn utf8_detection_and_bom_stripping() {
        let text = "Merhaba dünya ğüşıöç";
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(text.as_bytes());
        assert_eq!(detect_encoding(&bytes), SubtitleEncoding::Utf8);
        let (decoded, enc) = decode_subtitle_bytes(&bytes, None);
        assert_eq!(enc, SubtitleEncoding::Utf8);
        assert_eq!(decoded, text);
    }

    #[test]
    fn utf16_le_bom_is_decoded() {
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "Şapka".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        let (decoded, _) = decode_subtitle_bytes(&bytes, None);
        assert_eq!(decoded, "Şapka");
    }

    #[test]
    fn forced_encoding_overrides_detection() {
        // Geçerli UTF-8 gibi görünen ama Windows-1254 olarak yorumlanmak istenen bayt dizisi.
        let bytes = [0xC3, 0xA7]; // UTF-8 için "ç", Windows-1254 için "Ã§"
        let (forced, _) = decode_subtitle_bytes(&bytes, Some(SubtitleEncoding::Windows1254));
        assert_eq!(forced, "Ã§");
        assert_eq!(SubtitleEncoding::from_config("auto"), None);
        assert_eq!(SubtitleEncoding::from_config("windows-1254"), Some(SubtitleEncoding::Windows1254));
        assert_eq!(SubtitleEncoding::Windows1254.mpv_codepage(), "windows-1254");
    }

    #[test]
    fn finds_same_name_tagged_and_subfolder_subtitles() {
        let dir = unique_temp_dir("subs");
        let subs = dir.join("Altyazı");
        std::fs::create_dir_all(&subs).unwrap();
        let video = dir.join("film.mkv");
        std::fs::write(&video, b"").unwrap();
        std::fs::write(dir.join("film.srt"), b"1").unwrap();
        std::fs::write(dir.join("film.tr.srt"), b"2").unwrap();
        std::fs::write(dir.join("film2.srt"), b"3").unwrap(); // eşleşmemeli
        std::fs::write(dir.join("film.txt"), b"4").unwrap(); // uzantı uymuyor
        std::fs::write(subs.join("film.en.vtt"), b"5").unwrap();
        std::fs::write(dir.join("baska.srt"), b"6").unwrap();

        let found = find_subtitles_for(&video).unwrap();
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["film.srt", "film.en.vtt", "film.tr.srt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn language_only_subtitles_in_subfolder_match_single_video_folder() {
        let dir = unique_temp_dir("subs-lang");
        let subs = dir.join("Subs");
        std::fs::create_dir_all(&subs).unwrap();
        let video = dir.join("film.mkv");
        std::fs::write(&video, b"").unwrap();
        std::fs::write(dir.join("film.tr.srt"), b"1").unwrap();
        std::fs::write(subs.join("2_English.srt"), b"2").unwrap();
        std::fs::write(subs.join("3_Random.srt"), b"3").unwrap(); // dil adı değil, alınmamalı

        let names: Vec<String> = find_subtitles_for(&video)
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["film.tr.srt", "2_English.srt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn language_only_subtitles_ignored_when_folder_has_several_videos() {
        let dir = unique_temp_dir("subs-multi");
        let subs = dir.join("Subs");
        std::fs::create_dir_all(&subs).unwrap();
        let video = dir.join("a.mkv");
        std::fs::write(&video, b"").unwrap();
        std::fs::write(dir.join("b.mkv"), b"").unwrap();
        std::fs::write(subs.join("2_English.srt"), b"2").unwrap();

        let found = find_subtitles_for(&video).unwrap();
        assert!(found.is_empty(), "birden çok videoda dil-only altyazı alınmamalı: {found:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn language_labels_from_file_names() {
        assert_eq!(language_label("Pitch.Perfect.2.2015-English"), Some(("en", "English")));
        assert_eq!(language_label("movie (tr)"), Some(("tr", "Türkçe")));
        assert_eq!(language_label("film.TUR"), Some(("tr", "Türkçe")));
        assert_eq!(language_label("film-2"), None);
    }

    #[test]
    fn separators_and_attached_language_names_match_video() {
        let dir = unique_temp_dir("subs-sep");
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("Pitch.Perfect.2.2015.x265-LAMA.mkv");
        std::fs::write(&video, b"").unwrap();
        std::fs::write(dir.join("Pitch.Perfect.2.2015.x265-LAMA-English.srt"), b"1").unwrap();
        std::fs::write(dir.join("Pitch.Perfect.2.2015.x265-LAMAEnglish.srt"), b"2").unwrap();
        std::fs::write(dir.join("Pitch.Perfect.2.2015.x265-LAMA_tr.srt"), b"3").unwrap();
        let names: Vec<String> = find_subtitles_for(&video)
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(names.contains(&"Pitch.Perfect.2.2015.x265-LAMA-English.srt".to_string()));
        assert!(names.contains(&"Pitch.Perfect.2.2015.x265-LAMAEnglish.srt".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn longer_named_video_owns_its_subtitle() {
        let dir = unique_temp_dir("subs-owner");
        std::fs::create_dir_all(&dir).unwrap();
        let film = dir.join("film.mkv");
        let film2 = dir.join("film-2.mkv");
        std::fs::write(&film, b"").unwrap();
        std::fs::write(&film2, b"").unwrap();
        std::fs::write(dir.join("film-2.srt"), b"1").unwrap();
        std::fs::write(dir.join("film.srt"), b"2").unwrap();
        let names = |v: &Path| -> Vec<String> {
            find_subtitles_for(v)
                .unwrap()
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(names(&film), vec!["film.srt"]);
        assert_eq!(names(&film2), vec!["film-2.srt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_video_directory_is_error_but_no_subs_is_empty() {
        let dir = unique_temp_dir("subs-empty");
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("yok.mp4");
        assert!(find_subtitles_for(&video).unwrap().is_empty());
        assert!(find_subtitles_for(Path::new("Z:/yok-klasor/x.mp4")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dual_subtitle_selection_rules() {
        let mut sel = SubtitleSelection::default();
        sel.set_primary(Some(1));
        sel.set_secondary(Some(2)).unwrap();
        assert!(sel.is_dual());
        assert!(sel.set_secondary(Some(1)).is_err());
        assert_eq!(sel.mpv_sid(), "1");
        assert_eq!(sel.mpv_secondary_sid(), "2");
        // Primary, secondary ile aynı yapılırsa secondary kapanır.
        sel.set_primary(Some(2));
        assert_eq!(sel.secondary, None);
        sel.set_primary(None);
        assert_eq!(sel.mpv_sid(), "no");
    }
}
