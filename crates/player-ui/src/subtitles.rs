//! Harici altyazı ekleme: aday bulma, UTF-8'e dönüştürme (kodlama dosya başına), başlık/dil etiketi.
//!
//! Neden dönüştürme? mpv `sub-codepage` tek bir global değerdir; Türkçe cp1254 bir dosya ile
//! UTF-8 bir İngilizce dosya aynı anda doğru görünemez. Her dosya uygulama tarafından çözülüp
//! UTF-8 olarak önbelleğe yazılır ve mpv'ye o kopya verilir. Kaynak dosyalara yazılmaz.

use std::path::{Path, PathBuf};

use player_core::subtitle::{find_subtitles_for, language_label};
use player_core::{CoreError, Player, SubAddFlag};

use crate::config::UiConfig;

/// Videonun yanındaki altyazı adaylarını mpv'ye ekler. Eklenen sayısını döner.
///
/// Birincil (ad olarak video ile aynı) altyazı `Select` ile seçilir; diğerleri `Auto` ile
/// eklenir ve seçilmez (ikincil altyazı kullanıcı seçimine kalır).
pub fn add_candidates(player: &Player, media: &Path, cfg: &UiConfig, cache_dir: &Path) -> Result<usize, CoreError> {
    if !cfg.subtitle.auto_scan_folder {
        return Ok(0);
    }
    let video_stem = media.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let candidates = find_subtitles_for(media)?;
    if candidates.is_empty() {
        return Ok(0);
    }
    // Önceki filmin kopyaları birikmesin (mpv altyazıyı belleğe okur).
    let _ = std::fs::remove_dir_all(cache_dir);
    std::fs::create_dir_all(cache_dir).map_err(|source| CoreError::Io { path: cache_dir.to_path_buf(), source })?;
    let mut added = 0;
    for (index, path) in candidates.iter().enumerate() {
        let text = read_text(path, &cfg.subtitle.encoding)?;
        let cached = utf8_copy(cache_dir, index, path, &text)?;
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let is_primary = stem.to_lowercase() == video_stem;
        let (lang, title) = match language_label(&stem) {
            Some((code, name)) if !is_primary => (Some(code), Some(name.to_string())),
            _ => (None, Some(stem.clone())),
        };
        let flag = if is_primary { SubAddFlag::Select } else { SubAddFlag::Auto };
        player.add_subtitle_file_labeled(&cached, flag, title.as_deref(), lang)?;
        added += 1;
    }
    Ok(added)
}

/// Kullanıcının seçtiği altyazı dosyasını UTF-8'e çevirip ekler ve birincil yapar.
pub fn add_selected(player: &Player, path: &Path, cfg: &UiConfig, cache_dir: &Path) -> Result<(), CoreError> {
    let text = read_text(path, &cfg.subtitle.encoding)?;
    std::fs::create_dir_all(cache_dir).map_err(|source| CoreError::Io { path: cache_dir.to_path_buf(), source })?;
    let cached = utf8_copy(cache_dir, 99, path, &text)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let lang = language_label(&stem).map(|(code, _)| code);
    player.add_subtitle_file_labeled(&cached, SubAddFlag::Select, Some(&stem), lang)
}

fn read_text(path: &Path, fallback: &str) -> Result<String, CoreError> {
    let bytes = std::fs::read(path).map_err(|source| CoreError::Io { path: path.to_path_buf(), source })?;
    Ok(decode(&bytes, fallback))
}

/// BOM varsa ona, geçerli UTF-8 ise UTF-8'e, değilse kullanıcının seçtiği kodlamaya göre çözer.
pub fn decode(bytes: &[u8], fallback: &str) -> String {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding.decode(bytes).0.into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let encoding = encoding_rs::Encoding::for_label(fallback.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1254);
    encoding.decode_without_bom_handling(bytes).0.into_owned()
}

/// Altyazı metnini UTF-8 olarak önbelleğe yazar; uzantı korunur (srt/ass/vtt...).
fn utf8_copy(cache_dir: &Path, index: usize, original: &Path, text: &str) -> Result<PathBuf, CoreError> {
    let name = original.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "sub.srt".into());
    let out = cache_dir.join(format!("{index:02}-{name}"));
    std::fs::write(&out, text.as_bytes()).map_err(|source| CoreError::Io { path: out.clone(), source })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn utf8_is_never_broken_by_the_chosen_encoding() {
        assert_eq!(decode("ğüşıöç".as_bytes(), "windows-1251"), "ğüşıöç");
        assert_eq!(decode(b"\xf0\xfc\xfe\xfd", "windows-1254"), "ğüşı");
        assert_eq!(decode(b"\xcf\xf0\xe8", "windows-1251"), "При");
    }
}
