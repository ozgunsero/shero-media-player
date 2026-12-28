//! Oynatma listesi: ekle, sil, sırala, sıradaki/önceki parça ve tekrar modu.

use i18n::trf;
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Tekrar modu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    /// Listenin sonunda dur.
    #[default]
    Off,
    /// Mevcut parçayı tekrarla.
    One,
    /// Liste sonunda başa dön.
    All,
}

/// Listedeki tek bir öğe: yerel dosya yolu ya da URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistItem {
    /// Dosya yolu veya URL metni (mpv'ye olduğu gibi verilir).
    pub location: String,
}

impl PlaylistItem {
    /// Yeni öğe. Boşluklar kırpılır.
    pub fn new(location: impl Into<String>) -> Self {
        Self {
            location: location.into().trim().to_string(),
        }
    }

    /// Öğe bir URL mi (`http://`, `https://`, `rtmp://` vb.)?
    pub fn is_url(&self) -> bool {
        is_url(&self.location)
    }

    /// Arayüzde gösterilecek kısa ad: dosya adı ya da URL.
    pub fn title(&self) -> String {
        if self.is_url() {
            return self.location.clone();
        }
        std::path::Path::new(&self.location)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.location.clone())
    }
}

/// Metnin bir URL şeması ile başlayıp başlamadığını denetler.
pub fn is_url(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    ["http://", "https://", "rtmp://", "rtsp://", "udp://", "ftp://"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
}

/// Oynatma listesi. `current` geçerli indeksi (varsa) tutar.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    items: Vec<PlaylistItem>,
    current: Option<usize>,
}

impl Playlist {
    /// Boş liste.
    pub fn new() -> Self {
        Self::default()
    }

    /// Öğe sayısı.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Liste boş mu?
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Tüm öğeler.
    pub fn items(&self) -> &[PlaylistItem] {
        &self.items
    }

    /// Geçerli indeks.
    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    /// Geçerli öğe.
    pub fn current(&self) -> Option<&PlaylistItem> {
        self.current.and_then(|i| self.items.get(i))
    }

    /// Sona ekler. İlk eklenen öğe otomatik olarak geçerli olur. Eklenen indeksi döner.
    pub fn push(&mut self, item: PlaylistItem) -> usize {
        self.items.push(item);
        let idx = self.items.len() - 1;
        if self.current.is_none() {
            self.current = Some(0);
        }
        idx
    }

    /// Verilen indekse ekler (`index == len` sona eklemek demektir).
    pub fn insert(&mut self, index: usize, item: PlaylistItem) -> Result<()> {
        if index > self.items.len() {
            return Err(index_error(index, self.items.len()));
        }
        self.items.insert(index, item);
        match self.current {
            Some(c) if index <= c => self.current = Some(c + 1),
            None => self.current = Some(0),
            _ => {}
        }
        Ok(())
    }

    /// Öğeyi siler. Geçerli öğe silinirse, yerindeki yeni öğe (ya da son öğe) seçilir.
    pub fn remove(&mut self, index: usize) -> Result<PlaylistItem> {
        if index >= self.items.len() {
            return Err(index_error(index, self.items.len()));
        }
        let removed = self.items.remove(index);
        self.current = match self.current {
            _ if self.items.is_empty() => None,
            Some(c) if index == c => Some(index.min(self.items.len() - 1)),
            Some(c) if index < c => Some(c - 1),
            other => other,
        };
        Ok(removed)
    }

    /// Öğeyi `from` konumundan `to` konumuna taşır. Geçerli öğe, taşınan öğeyi izler.
    pub fn move_item(&mut self, from: usize, to: usize) -> Result<()> {
        let len = self.items.len();
        if from >= len {
            return Err(index_error(from, len));
        }
        if to >= len {
            return Err(index_error(to, len));
        }
        if from == to {
            return Ok(());
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        self.current = self.current.map(|c| {
            if c == from {
                to
            } else if from < c && c <= to {
                c - 1
            } else if to <= c && c < from {
                c + 1
            } else {
                c
            }
        });
        Ok(())
    }

    /// Geçerli öğeyi verilen indekse ayarlar.
    pub fn select(&mut self, index: usize) -> Result<()> {
        if index >= self.items.len() {
            return Err(index_error(index, self.items.len()));
        }
        self.current = Some(index);
        Ok(())
    }

    /// Listeyi temizler.
    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
    }

    /// Sıradaki indeksi hesaplar, geçerli öğeyi günceller ve döner.
    /// Liste sonunda `RepeatMode::Off` ise `None` döner ve geçerli öğe değişmez.
    pub fn next(&mut self, repeat: RepeatMode) -> Option<usize> {
        let len = self.items.len();
        if len == 0 {
            return None;
        }
        let next = match (self.current, repeat) {
            (None, _) => 0,
            (Some(c), RepeatMode::One) => c,
            (Some(c), _) if c + 1 < len => c + 1,
            (Some(_), RepeatMode::All) => 0,
            (Some(_), _) => return None,
        };
        self.current = Some(next);
        Some(next)
    }

    /// Önceki indeksi hesaplar, geçerli öğeyi günceller ve döner.
    /// Liste başında `RepeatMode::All` değilse `None` döner.
    pub fn previous(&mut self, repeat: RepeatMode) -> Option<usize> {
        let len = self.items.len();
        if len == 0 {
            return None;
        }
        let prev = match (self.current, repeat) {
            (None, _) => 0,
            (Some(c), RepeatMode::One) => c,
            (Some(c), _) if c > 0 => c - 1,
            (Some(_), RepeatMode::All) => len - 1,
            (Some(_), _) => return None,
        };
        self.current = Some(prev);
        Some(prev)
    }
}

fn index_error(index: usize, len: usize) -> CoreError {
    CoreError::InvalidArgument(trf!("playlist indeksi {index} geçersiz (öğe sayısı {len})", "invalid playlist index {index} (item count {len})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Playlist {
        let mut p = Playlist::new();
        for n in names {
            p.push(PlaylistItem::new(*n));
        }
        p
    }

    #[test]
    fn first_push_becomes_current() {
        let p = list(&["a.mkv", "b.mkv"]);
        assert_eq!(p.current_index(), Some(0));
        assert_eq!(p.current().unwrap().location, "a.mkv");
    }

    #[test]
    fn insert_and_remove_keep_current_pointing_at_same_item() {
        let mut p = list(&["a", "b", "c"]);
        p.select(1).unwrap(); // "b"
        p.insert(0, PlaylistItem::new("z")).unwrap();
        assert_eq!(p.current().unwrap().location, "b");
        p.remove(0).unwrap(); // "z" silindi; geçerli hâlâ "b" (indeks 0)
        assert_eq!(p.current().unwrap().location, "b");
        p.remove(2).unwrap(); // "c" silindi; geçerli "b" yerinde kalır
        assert_eq!(p.current().unwrap().location, "b");
        assert!(p.remove(5).is_err());
    }

    #[test]
    fn removing_current_selects_neighbour() {
        let mut p = list(&["a", "b", "c"]);
        p.select(2).unwrap();
        p.remove(2).unwrap();
        assert_eq!(p.current_index(), Some(1));
        p.remove(0).unwrap();
        assert_eq!(p.current().unwrap().location, "b");
        p.remove(0).unwrap();
        assert_eq!(p.current_index(), None);
        assert!(p.is_empty());
    }

    #[test]
    fn move_item_follows_current() {
        let mut p = list(&["a", "b", "c", "d"]);
        p.select(0).unwrap();
        p.move_item(0, 3).unwrap();
        assert_eq!(p.current().unwrap().location, "a");
        assert_eq!(p.items().last().unwrap().location, "a");
        p.move_item(3, 0).unwrap();
        assert_eq!(p.current_index(), Some(0));
        assert!(p.move_item(0, 9).is_err());
        assert!(p.move_item(9, 0).is_err());
    }

    #[test]
    fn next_and_previous_repeat_modes() {
        let mut p = list(&["a", "b"]);
        assert_eq!(p.next(RepeatMode::Off), Some(1));
        assert_eq!(p.next(RepeatMode::Off), None);
        assert_eq!(p.current_index(), Some(1));
        assert_eq!(p.next(RepeatMode::All), Some(0));
        assert_eq!(p.next(RepeatMode::One), Some(0));
        assert_eq!(p.previous(RepeatMode::Off), None);
        assert_eq!(p.previous(RepeatMode::All), Some(1));
        assert_eq!(p.previous(RepeatMode::One), Some(1));
    }

    #[test]
    fn empty_playlist_navigation_is_none() {
        let mut p = Playlist::new();
        assert_eq!(p.next(RepeatMode::All), None);
        assert_eq!(p.previous(RepeatMode::All), None);
        assert!(p.remove(0).is_err());
    }

    #[test]
    fn titles_and_url_detection() {
        assert!(PlaylistItem::new("https://x.y/a.mp4").is_url());
        assert!(!PlaylistItem::new("D:/film/a.mkv").is_url());
        assert_eq!(PlaylistItem::new("D:/film/a.mkv").title(), "a.mkv");
        assert_eq!(PlaylistItem::new("https://x.y/a.mp4").title(), "https://x.y/a.mp4");
    }

    #[test]
    fn json_round_trip() {
        let mut p = list(&["a", "https://e.com/b"]);
        p.select(1).unwrap();
        let json = serde_json::to_string(&p).unwrap();
        let back: Playlist = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
    }
}
