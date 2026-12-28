//! İndirilebilir codec kataloğu.
//!
//! Son sürümün adresi ve SHA-256 değeri her projenin kendi GitHub sayfasından okunur.
//! Oraya ulaşılamazsa uygulamaya gömülü `codecs_manifest.json` kullanılır. Adres yalnızca
//! o projenin yayın klasöründeyse kabul edilir.

use std::cmp::Ordering;

use crate::error::{CodecError, Result};
use crate::manifest::{parse_manifest, CodecEntry, Manifest};

const BUILT_IN: &str = include_str!("../codecs_manifest.json");

/// Bir codec'in GitHub deposu ve kurulum dosyasının adı.
struct Source {
    id: &'static str,
    repo: &'static str,
    prefix: &'static str,
    suffix: &'static str,
}

const SOURCES: [Source; 3] = [
    Source { id: "lav-filters", repo: "Nevcairiel/LAVFilters", prefix: "LAVFilters-", suffix: "-Installer.exe" },
    Source { id: "mpc-video-renderer", repo: "Aleksoid1978/VideoRenderer", prefix: "MpcVideoRenderer-", suffix: ".zip" },
    Source { id: "xy-vsfilter", repo: "Masaiki/xy-VSFilter", prefix: "xy-VSFilter_with_libass_", suffix: ".zip" },
];

/// Uygulamaya gömülü katalog.
pub fn built_in_catalog() -> Manifest {
    parse_manifest(BUILT_IN).expect("gömülü codecs_manifest.json geçerli olmalı")
}

/// Kataloğu internetten günceller. Okunamayan girdi gömülü sürümünde kalır;
/// dönen `bool`, bütün girdilerin güncellenip güncellenmediğidir.
pub async fn latest_catalog(client: &reqwest::Client) -> (Manifest, bool) {
    let mut manifest = built_in_catalog();
    let mut all_fresh = true;
    for source in &SOURCES {
        let Some(entry) = manifest.entries.iter_mut().find(|e| e.id == source.id) else {
            continue;
        };
        if let Err(error) = refresh(client, source, entry).await {
            tracing::warn!(id = source.id, %error, "katalog okunamadı, gömülü sürüm kullanılıyor");
            all_fresh = false;
        }
    }
    (manifest, all_fresh)
}

async fn refresh(client: &reqwest::Client, source: &Source, entry: &mut CodecEntry) -> Result<()> {
    let release = latest_release(client, source.repo, source.prefix, source.suffix).await?;
    if compare_versions(&release.version, &entry.version).is_gt() {
        entry.version = release.version;
        entry.download_url = release.url;
        entry.sha256 = release.sha256;
    }
    Ok(())
}

/// GitHub'daki son yayın ve kurulum dosyası.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

/// Bir GitHub deposunun son yayınını okur; dosya, adının başı ve sonuyla seçilir.
pub async fn latest_release(client: &reqwest::Client, repo: &str, prefix: &str, suffix: &str) -> Result<Release> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let request = client.get(url).timeout(std::time::Duration::from_secs(15));
    let json = request.send().await?.error_for_status()?.text().await?;
    parse_release(&json, repo, prefix, suffix)
}

fn parse_release(json: &str, repo: &str, prefix: &str, suffix: &str) -> Result<Release> {
    let shape = |what: &str| CodecError::ManifestShape(format!("{repo}: {what}"));
    let root: serde_json::Value = serde_json::from_str(json).map_err(CodecError::ManifestJson)?;
    let version = root["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_string();
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) {
        return Err(shape("tag_name"));
    }
    let is_installer = |name: &str| name.starts_with(prefix) && name.ends_with(suffix) && !name.contains("Debug");
    let asset = root["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|a| a["name"].as_str().is_some_and(is_installer)))
        .ok_or_else(|| shape("assets"))?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default().to_string();
    if !url.starts_with(&format!("https://github.com/{repo}/releases/download/")) {
        return Err(CodecError::InvalidUrl(url));
    }
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .and_then(crate::download::normalize_expected)
        .ok_or_else(|| shape("digest"))?;
    Ok(Release { version, url, sha256 })
}

/// Sürümleri sayı sayı karşılaştırır: `0.9 < 0.83`, `0.82.0 < 0.83`, `1.0 = 1.0.0`.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let numbers = |v: &str| -> Vec<u64> { v.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect() };
    let (a, b) = (numbers(a), numbers(b));
    (0..a.len().max(b.len()))
        .map(|i| a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0)))
        .find(|order| *order != Ordering::Equal)
        .unwrap_or(Ordering::Equal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(name: &str, repo: &str, digest: &str) -> String {
        format!(
            r#"{{"tag_name":"v0.90","assets":[
                {{"name":"LAVFilters-0.90-x64.zip"}},
                {{"name":"{name}","digest":"{digest}","browser_download_url":"https://github.com/{repo}/releases/download/0.90/{name}"}}]}}"#
        )
    }

    #[test]
    fn built_in_entries_are_downloadable_from_their_own_projects() {
        let manifest = built_in_catalog();
        assert!(manifest.issues.is_empty());
        assert_eq!(manifest.entries.len(), SOURCES.len());
        for source in &SOURCES {
            let entry = manifest.find(source.id).unwrap();
            assert!(entry.is_downloadable());
            assert!(entry.download_url.starts_with(&format!("https://github.com/{}/releases/download/", source.repo)));
            assert!(source.suffix.ends_with(entry.installer.extension()));
        }
    }

    #[test]
    fn picks_the_installer_from_a_release() {
        let digest = format!("sha256:{}", "AB".repeat(32));
        let name = "LAVFilters-0.90-Installer.exe";
        let found = parse_release(&release(name, "Nevcairiel/LAVFilters", &digest), SOURCES[0].repo, SOURCES[0].prefix, SOURCES[0].suffix).unwrap();
        assert_eq!((found.version.as_str(), found.sha256.as_str()), ("0.90", "ab".repeat(32).as_str()));
        assert!(found.url.ends_with(name));
        // Yabancı depo, eksik özet ve hata ayıklama derlemesi kabul edilmez.
        assert!(parse_release(&release(name, "baska/LAVFilters", &digest), SOURCES[0].repo, SOURCES[0].prefix, SOURCES[0].suffix).is_err());
        assert!(parse_release(&release(name, "Nevcairiel/LAVFilters", ""), SOURCES[0].repo, SOURCES[0].prefix, SOURCES[0].suffix).is_err());
        assert!(parse_release(&release("MpcVideoRenderer-1_Debug.zip", SOURCES[1].repo, &digest), SOURCES[1].repo, SOURCES[1].prefix, SOURCES[1].suffix).is_err());
    }

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(compare_versions("0.9", "0.83"), Ordering::Less);
        assert_eq!(compare_versions("0.83", "0.82.0"), Ordering::Greater);
        assert_eq!(compare_versions("1.0", "1.0.0"), Ordering::Equal);
    }

    /// Gerçek kataloğu okur (yalnızca metin; kurulum dosyası indirilmez):
    /// `cargo test -p codec-manager -- --ignored`
    #[tokio::test]
    #[ignore = "internet gerektirir"]
    async fn live_catalog_is_readable() {
        let client = crate::download::build_http_client().unwrap();
        for source in &SOURCES {
            let mut entry = built_in_catalog().find(source.id).unwrap().clone();
            entry.version = "0".into();
            entry.sha256.clear();
            refresh(&client, source, &mut entry).await.unwrap();
            println!("{} {} {} {}", entry.id, entry.version, entry.download_url, entry.sha256);
            assert_eq!(entry.sha256.len(), 64);
        }
    }

    /// İndiriciyi gerçek ağda küçük bir metin dosyasıyla dener.
    #[tokio::test]
    #[ignore = "internet gerektirir"]
    async fn live_download_is_verified() {
        let client = crate::download::build_http_client().unwrap();
        let url = "https://raw.githubusercontent.com/microsoft/winget-pkgs/master/manifests/n/Nevcairiel/LAVFilters/0.83/Nevcairiel.LAVFilters.yaml";
        let text = client.get(url).send().await.unwrap().text().await.unwrap();
        let mut entry = built_in_catalog().entries[0].clone();
        entry.download_url = url.into();
        entry.sha256 = crate::download::sha256_hex(text.as_bytes());
        let dir = tempfile::tempdir().unwrap();
        let cancel = crate::download::CancelToken::new();
        let path = crate::download::download_verified(&client, &entry, dir.path(), None, &cancel).await.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        std::fs::remove_file(&path).unwrap();
        entry.sha256 = "0".repeat(64);
        let wrong = crate::download::download_verified(&client, &entry, dir.path(), None, &cancel).await;
        assert!(matches!(wrong, Err(CodecError::ChecksumMismatch { .. })));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "bozuk dosya silinmeli");
    }
}
