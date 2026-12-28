//! `plugin.toml` manifest'inin ayrıştırılması ve doğrulanması.

use i18n::trf;
use std::path::{Component, Path};

use serde::Deserialize;

use crate::host::Permission;

/// Manifest dosyasının adı.
pub const MANIFEST_FILE: &str = "plugin.toml";

/// Doğrulanmış eklenti manifest'i.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    /// `MAJOR.MINOR.PATCH` biçiminde sürüm (isteğe bağlı `-pre`/`+build` eki ile).
    pub version: String,
    pub author: String,
    pub description: String,
    /// Eklenti dizinine göre göreli `.wasm` giriş dosyası.
    pub entry: String,
    pub permissions: Vec<Permission>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("{}", trf!("TOML ayrıştırma hatası: {}", "TOML parse error: {}", .0))]
    Parse(String),
    #[error("{}", trf!("zorunlu alan boş: {}", "required field is empty: {}", .0))]
    EmptyField(&'static str),
    #[error("{}", trf!("geçersiz id '{}': 1-64 karakter, yalnızca a-z, 0-9, '-' ve '_', ilk karakter harf/rakam", "invalid id '{}': 1-64 characters, only a-z, 0-9, '-' and '_', starting with a letter or digit", .0))]
    InvalidId(String),
    #[error("{}", trf!("geçersiz sürüm '{}': MAJOR.MINOR.PATCH bekleniyor", "invalid version '{}': expected MAJOR.MINOR.PATCH", .0))]
    InvalidVersion(String),
    #[error("{}", trf!("geçersiz giriş dosyası '{}': eklenti dizini içinde göreli bir .wasm yolu olmalı", "invalid entry file '{}': it must be a relative .wasm path inside the plugin folder", .0))]
    InvalidEntry(String),
    #[error("{}", trf!("bilinmeyen izin '{}'", "unknown permission '{}'", .0))]
    UnknownPermission(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    plugin: RawPlugin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlugin {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    entry: String,
    #[serde(default)]
    permissions: Vec<String>,
}

impl PluginManifest {
    /// `plugin.toml` metnini ayrıştırıp doğrular.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let raw: RawFile = toml::from_str(text).map_err(|e| ManifestError::Parse(e.to_string()))?;
        let p = raw.plugin;

        if p.name.trim().is_empty() {
            return Err(ManifestError::EmptyField("name"));
        }
        validate_id(&p.id)?;
        validate_version(&p.version)?;
        validate_entry(&p.entry)?;

        let mut permissions: Vec<Permission> = Vec::new();
        for name in &p.permissions {
            let perm = Permission::from_name(name)
                .ok_or_else(|| ManifestError::UnknownPermission(name.clone()))?;
            if !permissions.contains(&perm) {
                permissions.push(perm);
            }
        }

        Ok(Self {
            id: p.id,
            name: p.name,
            version: p.version,
            author: p.author,
            description: p.description,
            entry: p.entry,
            permissions,
        })
    }
}

fn validate_id(id: &str) -> Result<(), ManifestError> {
    let ok_len = (1..=64).contains(&id.len());
    let ok_chars = id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    let starts_ok = id
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if ok_len && ok_chars && starts_ok {
        Ok(())
    } else {
        Err(ManifestError::InvalidId(id.to_string()))
    }
}

fn validate_version(version: &str) -> Result<(), ManifestError> {
    let core = version.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    let ok = parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if ok {
        Ok(())
    } else {
        Err(ManifestError::InvalidVersion(version.to_string()))
    }
}

fn validate_entry(entry: &str) -> Result<(), ManifestError> {
    let path = Path::new(entry);
    let relative_ok = !entry.is_empty()
        && !path.is_absolute()
        && path.components().all(|c| matches!(c, Component::Normal(_)));
    let is_wasm = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wasm"));
    if relative_ok && is_wasm {
        Ok(())
    } else {
        Err(ManifestError::InvalidEntry(entry.to_string()))
    }
}
