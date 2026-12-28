//! Oynatma listesi modeli ve sürükle-bırak girdilerinin çözümlenmesi.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "ts", "mpg", "mpeg",
    "mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "wma",
];

pub fn is_media_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| MEDIA_EXTENSIONS.iter().any(|m| m.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

/// Bir URL mi? (http/https/rtsp/… gibi şemalı girdiler)
pub fn looks_like_url(text: &str) -> bool {
    let t = text.trim();
    match t.find("://") {
        Some(idx) => {
            idx > 0
                && t.len() > idx + 3
                && t[..idx].chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-')
        }
        None => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistItem {
    /// Yerel yol veya URL metni.
    pub source: String,
    pub title: String,
}

impl PlaylistItem {
    pub fn from_source(source: &str) -> Self {
        let title = if looks_like_url(source) {
            source.trim().to_string()
        } else {
            Path::new(source)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| source.to_string())
        };
        Self { source: source.to_string(), title }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Playlist {
    items: Vec<PlaylistItem>,
    current: Option<usize>,
}

impl Playlist {
    pub fn items(&self) -> &[PlaylistItem] {
        &self.items
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn current(&self) -> Option<&PlaylistItem> {
        self.current.and_then(|i| self.items.get(i))
    }

    pub fn push(&mut self, item: PlaylistItem) {
        self.items.push(item);
    }

    pub fn select(&mut self, index: usize) -> Option<&PlaylistItem> {
        if index < self.items.len() {
            self.current = Some(index);
            self.items.get(index)
        } else {
            None
        }
    }

    /// Sıradaki öğeye geçer (`Iterator::next` değildir; oynatma sırası yönetimidir).
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&PlaylistItem> {
        let next = match self.current {
            Some(i) if i + 1 < self.items.len() => i + 1,
            Some(_) => return None,
            None if !self.items.is_empty() => 0,
            None => return None,
        };
        self.select(next)
    }

    pub fn previous(&mut self) -> Option<&PlaylistItem> {
        match self.current {
            Some(i) if i > 0 => self.select(i - 1),
            _ => None,
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        self.items.remove(index);
        self.current = match self.current {
            Some(c) if c == index => None,
            Some(c) if c > index => Some(c - 1),
            other => other,
        };
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
    }

    /// Sürüklenen yolları listeye ekler. Klasörler bir seviye (alt klasörlere inmeden)
    /// taranır; medya olmayan dosyalar atlanır. Eklenen öğe sayısını döndürür.
    pub fn add_paths(&mut self, paths: &[PathBuf]) -> usize {
        let before = self.items.len();
        for path in paths {
            if path.is_dir() {
                let mut found: Vec<PathBuf> = match std::fs::read_dir(path) {
                    Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file() && is_media_path(p)).collect(),
                    Err(e) => {
                        tracing::warn!("klasör okunamadı {}: {e}", path.display());
                        Vec::new()
                    }
                };
                found.sort();
                for f in found {
                    self.push(PlaylistItem::from_source(&f.to_string_lossy()));
                }
            } else if is_media_path(path) {
                self.push(PlaylistItem::from_source(&path.to_string_lossy()));
            }
        }
        self.items.len() - before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> PlaylistItem {
        PlaylistItem::from_source(name)
    }

    #[test]
    fn media_extension_detection_is_case_insensitive() {
        assert!(is_media_path(Path::new("film.MKV")));
        assert!(!is_media_path(Path::new("belge.txt")));
        assert!(!is_media_path(Path::new("noext")));
    }

    #[test]
    fn url_detection() {
        assert!(looks_like_url("https://example.com/a.mp4"));
        assert!(looks_like_url("  rtsp://cam/stream "));
        assert!(!looks_like_url("C:\\film.mp4"));
        assert!(!looks_like_url("yol://"));
    }

    #[test]
    fn title_is_file_name_or_url() {
        assert_eq!(item("C:\\Filmler\\a.mp4").title, "a.mp4");
        assert_eq!(item("https://x.y/z.webm").title, "https://x.y/z.webm");
    }

    #[test]
    fn next_previous_walk_the_list() {
        let mut pl = Playlist::default();
        pl.push(item("a.mp3"));
        pl.push(item("b.mp3"));
        assert_eq!(pl.next().unwrap().title, "a.mp3");
        assert_eq!(pl.next().unwrap().title, "b.mp3");
        assert!(pl.next().is_none());
        assert_eq!(pl.previous().unwrap().title, "a.mp3");
        assert!(pl.previous().is_none());
    }

    #[test]
    fn removing_current_clears_selection_and_shifts_others() {
        let mut pl = Playlist::default();
        for n in ["a", "b", "c"] {
            pl.push(item(n));
        }
        pl.select(2);
        pl.remove(0);
        assert_eq!(pl.current_index(), Some(1));
        pl.remove(1);
        assert_eq!(pl.current_index(), None);
        assert_eq!(pl.items().len(), 1);
    }

    #[test]
    fn add_paths_filters_non_media_and_scans_folders() {
        let dir = std::env::temp_dir().join(format!("shero-pl-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("v.mkv"), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        let mut pl = Playlist::default();
        let added = pl.add_paths(&[dir.clone(), dir.join("notes.txt")]);
        assert_eq!(added, 1);
        assert_eq!(pl.items()[0].title, "v.mkv");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
