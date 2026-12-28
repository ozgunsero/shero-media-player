//! SHA-256 doğrulamalı asenkron indirici.
//!
//! Akış: önce yerel önbellek kontrolü (doğru özetli dosya varsa ağa çıkılmaz) → `https`
//! GET → `<id>.partial` geçici dosyasına yazım (her parçada özet güncellenir, iptal kontrol edilir)
//! → özet eşleşirse `<id>.<exe|msi>` adına taşıma; eşleşmezse geçici dosya silinir ve hata döner.
//!
//! SHA-256 boş olan girdi hiçbir koşulda indirilmez.

use i18n::tr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc::UnboundedSender;

use crate::error::{CodecError, Result};
use crate::manifest::CodecEntry;
use crate::progress::CodecProgress;

/// Paylaşılabilir iptal bayrağı. Klonlar aynı bayrağı görür.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// İptal isteği gönderir; devam eden indirme bir sonraki parçada durur.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Bayt dizisinin SHA-256 özetini küçük harf hex olarak döner.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    to_hex(&h.finalize())
}

/// Dosyanın SHA-256 özetini küçük harf hex olarak döner (akış halinde okur).
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(to_hex(&hasher.finalize()))
}

/// Dosyanın özetini beklenen değerle karşılaştırır (büyük/küçük harf duyarsız).
///
/// `expected` boşsa her zaman hata döner: doğrulanmamış dosya kabul edilmez.
pub fn verify_file_sha256(path: &Path, expected: &str) -> Result<()> {
    let expected = normalize_expected(expected).ok_or_else(|| CodecError::ChecksumMismatch {
        expected: expected.to_string(),
        actual: tr("(geçersiz beklenen değer)", "(invalid expected value)").into(),
    })?;
    let actual = sha256_file(path)?;
    if actual == expected {
        Ok(())
    } else {
        Err(CodecError::ChecksumMismatch { expected, actual })
    }
}

/// Beklenen SHA-256 metnini doğrular ve küçük harfe çevirir (64 hex karakter değilse `None`).
pub fn normalize_expected(expected: &str) -> Option<String> {
    let s = expected.trim().to_ascii_lowercase();
    (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

/// İndirme adresinin güvenli (https, host içeren) olduğunu kontrol eder.
pub fn validate_download_url(url: &str) -> Result<reqwest::Url> {
    let parsed = reqwest::Url::parse(url).map_err(|_| CodecError::InvalidUrl(url.to_string()))?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err(CodecError::InvalidUrl(url.to_string()));
    }
    Ok(parsed)
}

/// Yalnızca https kabul eden HTTP istemcisi (yönlendirmeler de https ile sınırlıdır).
pub fn build_http_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("shero-media-player/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()?)
}

/// Girdiyi `dest_dir` altına SHA-256 doğrulayarak indirir ve nihai dosya yolunu döner.
///
/// - SHA-256 boşsa veya geçersizse ağa çıkmadan `MissingChecksum` / `ChecksumMismatch` döner.
/// - `dest_dir` içinde doğru özetli `<id>.<uzantı>` varsa yeniden indirilmez.
/// - `progress` verilirse her parça için `CodecProgress::Downloading` gönderilir.
/// - İptal edilirse geçici dosya silinir ve `Cancelled` döner.
pub async fn download_verified(
    client: &reqwest::Client,
    entry: &CodecEntry,
    dest_dir: &Path,
    progress: Option<&UnboundedSender<CodecProgress>>,
    cancel: &CancelToken,
) -> Result<PathBuf> {
    if !entry.is_downloadable() {
        return Err(CodecError::MissingChecksum { id: entry.id.clone() });
    }
    let expected = normalize_expected(&entry.sha256).ok_or_else(|| CodecError::ChecksumMismatch {
        expected: entry.sha256.clone(),
        actual: tr("(geçersiz beklenen değer)", "(invalid expected value)").into(),
    })?;
    let url = validate_download_url(&entry.download_url)?;

    tokio::fs::create_dir_all(dest_dir).await?;
    let final_path = dest_dir.join(format!("{}.{}", entry.id, entry.installer.extension()));
    let partial_path = dest_dir.join(format!("{}.partial", entry.id));

    // Önbellek: doğru özetli dosya zaten varsa tekrar indirme.
    if final_path.is_file() && verify_file_sha256(&final_path, &expected).is_ok() {
        tracing::info!(id = %entry.id, "önbellekteki doğrulanmış dosya kullanılıyor");
        return Ok(final_path);
    }

    let mut response = client.get(url).send().await?.error_for_status()?;
    let total = response.content_length();

    let mut file = tokio::fs::File::create(&partial_path).await?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;

    loop {
        if cancel.is_cancelled() {
            drop(file);
            let _ = tokio::fs::remove_file(&partial_path).await;
            return Err(CodecError::Cancelled);
        }
        let chunk = match response.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(e) => {
                drop(file);
                let _ = tokio::fs::remove_file(&partial_path).await;
                return Err(CodecError::Http(e));
            }
        };
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        if let Some(tx) = progress {
            let _ = tx.send(CodecProgress::Downloading {
                id: entry.id.clone(),
                downloaded,
                total,
            });
        }
    }
    file.flush().await?;
    drop(file);

    let actual = to_hex(&hasher.finalize());
    if actual != expected {
        let _ = tokio::fs::remove_file(&partial_path).await;
        return Err(CodecError::ChecksumMismatch { expected, actual });
    }

    if final_path.exists() {
        tokio::fs::remove_file(&final_path).await?;
    }
    tokio::fs::rename(&partial_path, &final_path).await?;
    tracing::info!(id = %entry.id, bytes = downloaded, "indirme doğrulandı");
    Ok(final_path)
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::InstallerKind;

    /// "abc" için bilinen SHA-256 test vektörü (FIPS 180-2).
    const ABC_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn entry_with(sha: &str, url: &str) -> CodecEntry {
        CodecEntry {
            id: "test-codec".into(),
            name: "Test".into(),
            description: String::new(),
            version: "1".into(),
            download_url: url.into(),
            sha256: sha.into(),
            installer: InstallerKind::Exe,
            silent_args: vec![],
        }
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(sha256_hex(b"abc"), ABC_SHA);
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }

    #[test]
    fn verify_file_accepts_correct_hash_case_insensitive() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("payload.bin");
        std::fs::write(&p, b"abc").unwrap();
        assert!(verify_file_sha256(&p, ABC_SHA).is_ok());
        assert!(verify_file_sha256(&p, &ABC_SHA.to_uppercase()).is_ok());
    }

    #[test]
    fn verify_file_rejects_wrong_hash() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("payload.bin");
        std::fs::write(&p, b"sahte icerik").unwrap();
        match verify_file_sha256(&p, ABC_SHA) {
            Err(CodecError::ChecksumMismatch { expected, actual }) => {
                assert_eq!(expected, ABC_SHA);
                assert_ne!(actual, ABC_SHA);
            }
            other => panic!("beklenen ChecksumMismatch, gelen {other:?}"),
        }
    }

    #[test]
    fn verify_file_rejects_empty_or_malformed_expected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("payload.bin");
        std::fs::write(&p, b"abc").unwrap();
        assert!(verify_file_sha256(&p, "").is_err());
        assert!(verify_file_sha256(&p, "xyz").is_err());
    }

    #[test]
    fn normalize_expected_validates_shape() {
        assert_eq!(normalize_expected(&ABC_SHA.to_uppercase()).as_deref(), Some(ABC_SHA));
        assert_eq!(normalize_expected(""), None);
        assert_eq!(normalize_expected("abc"), None);
    }

    #[test]
    fn download_url_must_be_https() {
        assert!(validate_download_url("https://example.com/a.exe").is_ok());
        assert!(validate_download_url("http://example.com/a.exe").is_err());
        assert!(validate_download_url("file:///C:/a.exe").is_err());
        assert!(validate_download_url("not a url").is_err());
    }

    #[test]
    fn cancel_token_is_shared_between_clones() {
        let a = CancelToken::new();
        let b = a.clone();
        assert!(!b.is_cancelled());
        a.cancel();
        assert!(b.is_cancelled());
    }

    #[tokio::test]
    async fn download_refuses_entry_without_checksum_before_network() {
        let dir = tempfile::tempdir().unwrap();
        let client = build_http_client().unwrap();
        let entry = entry_with("", "https://example.com/PLACEHOLDER/a.exe");
        let err = download_verified(&client, &entry, dir.path(), None, &CancelToken::new())
            .await
            .unwrap_err();
        assert!(matches!(err, CodecError::MissingChecksum { .. }));
        assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[tokio::test]
    async fn download_refuses_non_https_url_before_network() {
        let dir = tempfile::tempdir().unwrap();
        let client = build_http_client().unwrap();
        let entry = entry_with(ABC_SHA, "http://example.com/a.exe");
        let err = download_verified(&client, &entry, dir.path(), None, &CancelToken::new())
            .await
            .unwrap_err();
        assert!(matches!(err, CodecError::InvalidUrl(_)));
    }
}
