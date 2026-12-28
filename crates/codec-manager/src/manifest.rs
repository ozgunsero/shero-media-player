//! `codecs_manifest.json` okuma ve doğrulama.
//!
//! Biçim:
//! ```json
//! { "schema_version": 1, "codecs": [ { "id": "...", "name": "...", ... } ] }
//! ```
//! Hatalı girdiler tek tek atlanır ve `Manifest::issues` içinde raporlanır; geçerli girdiler
//! yüklenmeye devam eder. `sha256` boşsa girdi yüklenir ama `is_downloadable()` false döner
//! ve indirici bu girdiyi reddeder.

use i18n::{tr, trf};
use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CodecError, Result};

/// Desteklenen manifest şema sürümü.
pub const SUPPORTED_SCHEMA_VERSION: u64 = 1;

/// Kurulum programının türü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallerKind {
    /// Doğrudan çalıştırılabilir kurulum (`.exe`).
    Exe,
    /// Windows Installer paketi (`.msi`); `msiexec /i` ile çalıştırılır.
    Msi,
}

impl InstallerKind {
    /// İndirilen dosyanın uzantısı.
    pub fn extension(self) -> &'static str {
        match self {
            InstallerKind::Exe => "exe",
            InstallerKind::Msi => "msi",
        }
    }
}

/// Doğrulanmış tek bir codec girdisi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodecEntry {
    /// Benzersiz kimlik: yalnızca `a-z`, `0-9`, `-`, `_` (en fazla 64 karakter).
    pub id: String,
    /// Kullanıcıya gösterilen ad.
    pub name: String,
    /// Kısa açıklama (isteğe bağlı).
    #[serde(default)]
    pub description: String,
    /// Sürüm metni.
    pub version: String,
    /// Yalnızca `https://` adresleri kabul edilir.
    pub download_url: String,
    /// Installer dosyasının SHA-256 özeti (64 hex karakter). Boş olabilir; boşsa indirilemez.
    #[serde(default)]
    pub sha256: String,
    /// Installer türü.
    pub installer: InstallerKind,
    /// Sessiz kurulum argümanları. Shell'den geçmez; her eleman ayrı bir argümandır.
    #[serde(default)]
    pub silent_args: Vec<String>,
}

impl CodecEntry {
    /// SHA-256 tanımlıysa indirmeye izin verilir.
    pub fn is_downloadable(&self) -> bool {
        !self.sha256.is_empty()
    }
}

/// Atlanan bir manifest girdisinin raporu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManifestIssue {
    /// `codecs` dizisindeki sıra (0 tabanlı).
    pub index: usize,
    /// Girdide okunabilen `id` varsa.
    pub id: Option<String>,
    /// Atlanma nedeni (Türkçe).
    pub reason: String,
}

/// Ayrıştırılmış manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Manifest {
    pub schema_version: u64,
    pub entries: Vec<CodecEntry>,
    pub issues: Vec<ManifestIssue>,
}

impl Manifest {
    /// Kimliğe göre girdi bulur.
    pub fn find(&self, id: &str) -> Option<&CodecEntry> {
        self.entries.iter().find(|e| e.id == id)
    }
}

/// Manifest JSON metnini ayrıştırır.
///
/// Üst düzey hatalar (`ManifestJson`, `ManifestShape`) tüm manifesti reddeder;
/// tek tek girdi hataları yalnızca o girdiyi atlar.
pub fn parse_manifest(text: &str) -> Result<Manifest> {
    let root: serde_json::Value = serde_json::from_str(text).map_err(CodecError::ManifestJson)?;

    let obj = root
        .as_object()
        .ok_or_else(|| CodecError::ManifestShape(tr("kök nesne değil", "the root is not an object").into()))?;

    let schema_version = match obj.get("schema_version") {
        None => SUPPORTED_SCHEMA_VERSION,
        Some(v) => v
            .as_u64()
            .ok_or_else(|| CodecError::ManifestShape(tr("schema_version sayı değil", "schema_version is not a number").into()))?,
    };
    if schema_version != SUPPORTED_SCHEMA_VERSION {
        return Err(CodecError::ManifestShape(format!(
            "desteklenmeyen schema_version {schema_version} (beklenen {SUPPORTED_SCHEMA_VERSION})"
        )));
    }

    let codecs = obj
        .get("codecs")
        .and_then(|v| v.as_array())
        .ok_or_else(|| CodecError::ManifestShape(tr("'codecs' dizisi yok", "the 'codecs' array is missing").into()))?;

    let mut manifest = Manifest {
        schema_version,
        ..Default::default()
    };
    let mut seen_ids: HashSet<String> = HashSet::new();

    for (index, raw) in codecs.iter().enumerate() {
        let raw_id = raw.get("id").and_then(|v| v.as_str()).map(str::to_string);

        let mut entry: CodecEntry = match serde_json::from_value(raw.clone()) {
            Ok(e) => e,
            Err(e) => {
                manifest.issues.push(ManifestIssue {
                    index,
                    id: raw_id,
                    reason: trf!("alanlar eksik veya hatalı: {e}", "missing or invalid fields: {e}"),
                });
                continue;
            }
        };

        if let Err(reason) = validate_entry(&mut entry) {
            manifest.issues.push(ManifestIssue {
                index,
                id: Some(entry.id.clone()),
                reason,
            });
            continue;
        }

        if !seen_ids.insert(entry.id.clone()) {
            manifest.issues.push(ManifestIssue {
                index,
                id: Some(entry.id.clone()),
                reason: tr("yinelenen id", "duplicate id").into(),
            });
            continue;
        }

        manifest.entries.push(entry);
    }

    Ok(manifest)
}

/// Manifest dosyasını diskten okur ve ayrıştırır.
pub fn load_manifest(path: &Path) -> Result<Manifest> {
    let text = std::fs::read_to_string(path).map_err(|source| CodecError::ManifestIo {
        path: path.to_path_buf(),
        source,
    })?;
    parse_manifest(&text)
}

/// Tek girdiyi doğrular; `sha256` alanını küçük harfe normalize eder.
fn validate_entry(entry: &mut CodecEntry) -> std::result::Result<(), String> {
    if entry.id.is_empty() || entry.id.len() > 64 {
        return Err(tr("id boş veya 64 karakterden uzun", "id is empty or longer than 64 characters").into());
    }
    if !entry
        .id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(tr("id yalnızca a-z, 0-9, '-' ve '_' içerebilir", "id may only contain a-z, 0-9, '-' and '_'").into());
    }
    if entry.name.trim().is_empty() {
        return Err(tr("ad boş", "name is empty").into());
    }
    if entry.version.trim().is_empty() {
        return Err(tr("sürüm boş", "version is empty").into());
    }

    let url = reqwest::Url::parse(&entry.download_url)
        .map_err(|e| trf!("download_url geçersiz: {e}", "invalid download_url: {e}"))?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err(tr("download_url yalnızca https olmalı", "download_url must use https").into());
    }

    if !entry.sha256.is_empty() {
        let normalized = entry.sha256.trim().to_ascii_lowercase();
        if normalized.len() != 64 || !normalized.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(tr("sha256 64 karakterlik hex olmalı (veya boş bırakılmalı)", "sha256 must be 64 hex characters (or left empty)").into());
        }
        entry.sha256 = normalized;
    }

    if entry.silent_args.iter().any(|a| a.contains('\0')) {
        return Err(tr("silent_args NUL karakteri içeremez", "silent_args cannot contain NUL characters").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn doc(codecs: &str) -> String {
        format!(r#"{{ "schema_version": 1, "codecs": [{codecs}] }}"#)
    }

    fn good(id: &str) -> String {
        format!(
            r#"{{
                "id": "{id}", "name": "Test {id}", "description": "d",
                "version": "1.0", "download_url": "https://example.com/PLACEHOLDER/{id}.exe",
                "sha256": "{VALID_SHA}", "installer": "exe",
                "silent_args": ["/S"]
            }}"#
        )
    }

    #[test]
    fn parses_valid_entries() {
        let m = parse_manifest(&doc(&format!("{},{}", good("madvr"), good("lav-filters")))).unwrap();
        assert_eq!(m.entries.len(), 2);
        assert!(m.issues.is_empty());
        assert_eq!(m.find("madvr").unwrap().installer, InstallerKind::Exe);
        assert_eq!(m.find("madvr").unwrap().silent_args, vec!["/S".to_string()]);
        assert!(m.find("madvr").unwrap().is_downloadable());
    }

    #[test]
    fn invalid_entries_are_skipped_and_reported() {
        let bad_json_field = r#"{ "id": "x1", "name": "n", "version": "1", "download_url": "https://e.com/a", "installer": "zip" }"#;
        let bad_url = r#"{ "id": "x2", "name": "n", "version": "1", "download_url": "http://e.com/a", "installer": "exe" }"#;
        let bad_sha = r#"{ "id": "x3", "name": "n", "version": "1", "download_url": "https://e.com/a", "installer": "msi", "sha256": "zz" }"#;
        let bad_id = r#"{ "id": "Bad Id!", "name": "n", "version": "1", "download_url": "https://e.com/a", "installer": "exe" }"#;
        let text = doc(&format!("{good_a},{bad_json_field},{bad_url},{bad_sha},{bad_id},{good_b}",
            good_a = good("a-ok"), good_b = good("b-ok")));

        let m = parse_manifest(&text).unwrap();
        let ids: Vec<_> = m.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["a-ok", "b-ok"]);
        assert_eq!(m.issues.len(), 4);
        assert_eq!(m.issues[0].index, 1);
        assert_eq!(m.issues[1].index, 2);
        assert!(m.issues[1].reason.contains("https"));
        assert!(m.issues[2].reason.contains("sha256"));
        assert!(m.issues[3].reason.contains("id"));
    }

    #[test]
    fn duplicate_ids_keep_first_only() {
        let m = parse_manifest(&doc(&format!("{},{}", good("dup"), good("dup")))).unwrap();
        assert_eq!(m.entries.len(), 1);
        assert_eq!(m.issues.len(), 1);
        assert_eq!(m.issues[0].reason, "yinelenen id");
    }

    #[test]
    fn empty_sha_is_loaded_but_not_downloadable() {
        let text = doc(r#"{ "id": "placeholder", "name": "P", "version": "1", "download_url": "https://example.com/PLACEHOLDER/p.exe", "installer": "exe", "sha256": "" }"#);
        let m = parse_manifest(&text).unwrap();
        assert_eq!(m.entries.len(), 1);
        assert!(!m.entries[0].is_downloadable());
    }

    #[test]
    fn sha_is_normalized_to_lowercase() {
        let upper = good("up").replace(VALID_SHA, &VALID_SHA.to_uppercase());
        let m = parse_manifest(&doc(&upper)).unwrap();
        assert_eq!(m.entries[0].sha256, VALID_SHA);
    }

    #[test]
    fn top_level_errors_reject_whole_manifest() {
        assert!(matches!(parse_manifest("{ not json"), Err(CodecError::ManifestJson(_))));
        assert!(matches!(parse_manifest("[]"), Err(CodecError::ManifestShape(_))));
        assert!(matches!(parse_manifest(r#"{"schema_version": 1}"#), Err(CodecError::ManifestShape(_))));
        assert!(matches!(
            parse_manifest(r#"{"schema_version": 2, "codecs": []}"#),
            Err(CodecError::ManifestShape(_))
        ));
    }

    #[test]
    fn load_manifest_reads_file_and_reports_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("codecs_manifest.json");
        std::fs::write(&path, doc(&good("from-file"))).unwrap();
        let m = load_manifest(&path).unwrap();
        assert_eq!(m.entries[0].id, "from-file");

        let missing = dir.path().join("yok.json");
        assert!(matches!(load_manifest(&missing), Err(CodecError::ManifestIo { .. })));
    }

    #[test]
    fn bundled_example_manifest_parses_and_is_not_downloadable() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("codecs_manifest.json");
        let m = load_manifest(&path).expect("örnek manifest geçerli olmalı");
        assert!(!m.entries.is_empty());
        assert!(m.entries.iter().all(|e| !e.is_downloadable()));
        assert!(m.entries.iter().all(|e| e.download_url.contains("PLACEHOLDER")));
    }
}
