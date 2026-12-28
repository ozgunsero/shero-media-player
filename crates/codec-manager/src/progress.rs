//! `install_selected` sırasında UI'a gönderilen ilerleme olayları.

use serde::Serialize;

use crate::install::InstallOutcome;

/// Kurulum akışındaki bir codec için ilerleme olayı.
///
/// Bir codec için sıra: `Downloading*` → `Verified` → `Installing` → `Finished`.
/// Atlanan veya indirmesi başarısız olan codec'ler doğrudan `Finished` alır.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum CodecProgress {
    /// İndirme ilerlemesi. `total` sunucu `Content-Length` vermezse `None`.
    Downloading {
        id: String,
        downloaded: u64,
        total: Option<u64>,
    },
    /// Dosya indirildi ve SHA-256 doğrulandı.
    Verified { id: String },
    /// Sessiz kurulum başlatıldı.
    Installing { id: String },
    /// Codec için nihai sonuç.
    Finished { id: String, outcome: InstallOutcome },
}

impl CodecProgress {
    /// Olayın ilgili codec kimliği.
    pub fn id(&self) -> &str {
        match self {
            CodecProgress::Downloading { id, .. }
            | CodecProgress::Verified { id }
            | CodecProgress::Installing { id }
            | CodecProgress::Finished { id, .. } => id,
        }
    }
}
