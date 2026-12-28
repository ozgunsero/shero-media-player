//! VapourSynth (.vpy) / AviSynth (.avs) betik profilleri, DirectShow filtre
//! profilleri ve betik motoru soyutlaması.
//!
//! Motor gerçek SDK'ya bağlı olduğu için yürütme `ScriptEngine` trait'i arkasında.
//! Motor bulunamazsa `EngineNotFound` döner; uygulama çökmez.

use i18n::{tr, trf};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{BridgeError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScriptKind {
    VapourSynth,
    AviSynth,
}

impl ScriptKind {
    /// Dosya uzantısından tür. `.vpy` → VapourSynth, `.avs` → AviSynth.
    pub fn from_path(path: &Path) -> Option<ScriptKind> {
        match path.extension().and_then(OsStr::to_str).map(str::to_ascii_lowercase).as_deref() {
            Some("vpy") => Some(ScriptKind::VapourSynth),
            Some("avs") => Some(ScriptKind::AviSynth),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ScriptKind::VapourSynth => "vpy",
            ScriptKind::AviSynth => "avs",
        }
    }
}

/// Adlandırılmış bir betik profili.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptProfile {
    pub name: String,
    pub script_path: PathBuf,
    pub kind: ScriptKind,
}

/// Adlandırılmış bir DirectShow filtresi (CLSID ile).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectShowProfile {
    pub name: String,
    /// Normalize edilmiş biçim: `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` (büyük harf).
    pub clsid: String,
}

/// CLSID metnini doğrular ve normalize eder. Süslü parantez isteğe bağlıdır.
pub fn parse_clsid(input: &str) -> Result<String> {
    let trimmed = input.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(trimmed);
    let groups: Vec<&str> = inner.split('-').collect();
    let expected = [8usize, 4, 4, 4, 12];
    let valid = groups.len() == 5
        && groups
            .iter()
            .zip(expected)
            .all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()));
    if !valid {
        return Err(BridgeError::InvalidProfile(trf!("geçersiz CLSID: {input}", "invalid CLSID: {input}")));
    }
    Ok(format!("{{{}}}", inner.to_ascii_uppercase()))
}

/// Kalıcı profil deposu. JSON olarak diske yazılır (`profiles.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileStore {
    #[serde(default)]
    pub scripts: Vec<ScriptProfile>,
    #[serde(default)]
    pub directshow: Vec<DirectShowProfile>,
}

impl ProfileStore {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)?;
        let store: ProfileStore = serde_json::from_str(&text)?;
        store.validate()?;
        Ok(store)
    }

    /// Önce geçici dosyaya yazar, sonra yeniden adlandırır (yarım dosya kalmasın diye).
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn add_script(&mut self, profile: ScriptProfile) -> Result<()> {
        check_name(&profile.name)?;
        if self.scripts.iter().any(|p| p.name == profile.name) {
            return Err(BridgeError::InvalidProfile(trf!("ad zaten var: {}", "name already exists: {}", profile.name)));
        }
        if ScriptKind::from_path(&profile.script_path) != Some(profile.kind) {
            return Err(BridgeError::InvalidProfile(trf!(
                "uzantı {:?} türüyle eşleşmiyor ({})", "extension {:?} does not match the type ({})",
                profile.script_path,
                profile.kind.extension()
            )));
        }
        self.scripts.push(profile);
        Ok(())
    }

    pub fn remove_script(&mut self, name: &str) -> bool {
        let before = self.scripts.len();
        self.scripts.retain(|p| p.name != name);
        self.scripts.len() != before
    }

    pub fn add_directshow(&mut self, name: &str, clsid: &str) -> Result<()> {
        check_name(name)?;
        let clsid = parse_clsid(clsid)?;
        if self.directshow.iter().any(|p| p.name == name) {
            return Err(BridgeError::InvalidProfile(trf!("ad zaten var: {name}", "name already exists: {name}")));
        }
        self.directshow.push(DirectShowProfile { name: name.to_string(), clsid });
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        for s in &self.scripts {
            check_name(&s.name)?;
            if ScriptKind::from_path(&s.script_path) != Some(s.kind) {
                return Err(BridgeError::InvalidProfile(trf!("betik uzantısı uyuşmuyor: {}", "script extension mismatch: {}", s.name)));
            }
        }
        for d in &self.directshow {
            check_name(&d.name)?;
            parse_clsid(&d.clsid)?;
        }
        Ok(())
    }
}

fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(BridgeError::InvalidProfile(tr("profil adı boş olamaz", "profile name cannot be empty").into()));
    }
    Ok(())
}

/// Motor durumu: kullanıcıya gösterilecek bilgi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EngineStatus {
    /// Motor bulundu; `location` kurulum yolu.
    Found { location: PathBuf },
    /// Motor bulunamadı.
    NotFound,
}

/// Bir betik motorunun soyutlaması. Gerçek bağlama (vsscript / avisynth) bu trait'i uygular.
pub trait ScriptEngine: Send + Sync {
    fn kind(&self) -> ScriptKind;
    fn status(&self) -> EngineStatus;
    /// Betiği başlatır. Motor yoksa `EngineNotFound` döner.
    fn start(&self, profile: &ScriptProfile) -> Result<()>;
}

/// Motor bulunamadığında kullanılan güvenli varsayılan.
pub struct MissingEngine {
    kind: ScriptKind,
}

impl MissingEngine {
    pub fn new(kind: ScriptKind) -> Self {
        Self { kind }
    }
}

impl ScriptEngine for MissingEngine {
    fn kind(&self) -> ScriptKind {
        self.kind
    }
    fn status(&self) -> EngineStatus {
        EngineStatus::NotFound
    }
    fn start(&self, _profile: &ScriptProfile) -> Result<()> {
        Err(BridgeError::EngineNotFound(self.kind))
    }
}

/// Motor kütüphanesi bulunmuş ama bağlama henüz yazılmamış durum.
///
/// TODO(vapoursynth): `VSScript.dll` (vsscript_* API) ile `vsscript_evaluateFile`
/// ve çıktı node'unun video kaynağına bağlanması. Şu an `start` açıkça `Unsupported`
/// döner; sahte oynatma yapılmaz.
///
/// TODO(avisynth): `avisynth.dll` / `AVSC` arayüzü ile script açma ve frame okuma.
pub struct ProbedEngine {
    kind: ScriptKind,
    location: PathBuf,
}

impl ProbedEngine {
    pub fn new(kind: ScriptKind, location: PathBuf) -> Self {
        Self { kind, location }
    }
}

impl ScriptEngine for ProbedEngine {
    fn kind(&self) -> ScriptKind {
        self.kind
    }
    fn status(&self) -> EngineStatus {
        EngineStatus::Found { location: self.location.clone() }
    }
    fn start(&self, _profile: &ScriptProfile) -> Result<()> {
        Err(BridgeError::Unsupported(trf!(
            "{:?} betik köprüsü henüz bağlanmadı (motor bulundu: {})", "{:?} script bridge is not connected yet (engine found: {})",
            self.kind,
            self.location.display()
        )))
    }
}

/// Bir motor türü için sistemde kurulu kütüphaneyi arar.
/// Arama yerleri: PATH dizinleri ve kurulum klasörleri (ortam değişkenleri üzerinden).
pub fn probe_engine(kind: ScriptKind) -> Option<PathBuf> {
    let candidates: &[&str] = match kind {
        ScriptKind::VapourSynth => &["VSScript.dll", "vsscript.dll"],
        ScriptKind::AviSynth => &["avisynth.dll", "AviSynth.dll"],
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(var) {
            let base = PathBuf::from(pf);
            match kind {
                ScriptKind::VapourSynth => dirs.push(base.join("VapourSynth")),
                ScriptKind::AviSynth => {
                    dirs.push(base.join("AviSynth+"));
                    dirs.push(base.join("AviSynth"));
                }
            }
        }
    }
    dirs.into_iter()
        .flat_map(|d| candidates.iter().map(move |c| d.join(c)))
        .find(|p| p.is_file())
}

/// Tespit edilen kurulumlara göre motor nesnesi üretir; bulunamayanlar `MissingEngine`.
pub fn detect_engine(kind: ScriptKind) -> Box<dyn ScriptEngine> {
    match probe_engine(kind) {
        Some(location) => Box::new(ProbedEngine::new(kind, location)),
        None => Box::new(MissingEngine::new(kind)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "plb-script-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn script_kind_from_extension() {
        assert_eq!(ScriptKind::from_path(Path::new("a.vpy")), Some(ScriptKind::VapourSynth));
        assert_eq!(ScriptKind::from_path(Path::new("A.AVS")), Some(ScriptKind::AviSynth));
        assert_eq!(ScriptKind::from_path(Path::new("a.txt")), None);
    }

    #[test]
    fn clsid_normalization_and_validation() {
        assert_eq!(
            parse_clsid("8d0d8ea1-1b2c-4f5e-9a3b-0123456789ab").unwrap(),
            "{8D0D8EA1-1B2C-4F5E-9A3B-0123456789AB}"
        );
        assert_eq!(
            parse_clsid("{8d0d8ea1-1b2c-4f5e-9a3b-0123456789ab}").unwrap(),
            "{8D0D8EA1-1B2C-4F5E-9A3B-0123456789AB}"
        );
        assert!(parse_clsid("8d0d8ea1-1b2c-4f5e-9a3b").is_err());
        assert!(parse_clsid("ZZZZZZZZ-1b2c-4f5e-9a3b-0123456789ab").is_err());
    }

    #[test]
    fn add_script_rejects_mismatched_extension_and_duplicates() {
        let mut store = ProfileStore::default();
        let bad = ScriptProfile {
            name: "x".into(),
            script_path: PathBuf::from("x.avs"),
            kind: ScriptKind::VapourSynth,
        };
        assert!(store.add_script(bad).is_err());

        let ok = ScriptProfile {
            name: "deinterlace".into(),
            script_path: PathBuf::from("deint.vpy"),
            kind: ScriptKind::VapourSynth,
        };
        store.add_script(ok.clone()).unwrap();
        assert!(store.add_script(ok).is_err());
    }

    #[test]
    fn profile_store_save_and_load_round_trip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("profiles.json");
        let mut store = ProfileStore::default();
        store
            .add_script(ScriptProfile {
                name: "Sharpen".into(),
                script_path: PathBuf::from(r"C:\scripts\sharp.avs"),
                kind: ScriptKind::AviSynth,
            })
            .unwrap();
        store.add_directshow("LAV Video", "{B7E7F2B1-0000-4000-8000-000000000001}").unwrap();
        store.save(&path).unwrap();

        let loaded = ProfileStore::load(&path).unwrap();
        assert_eq!(loaded, store);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_missing_file_gives_empty_store() {
        let dir = temp_dir("missing");
        let store = ProfileStore::load(&dir.join("none.json")).unwrap();
        assert!(store.scripts.is_empty() && store.directshow.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn load_rejects_invalid_clsid_in_file() {
        let dir = temp_dir("badclsid");
        let path = dir.join("profiles.json");
        std::fs::write(
            &path,
            r#"{"directshow":[{"name":"bad","clsid":"not-a-clsid"}]}"#,
        )
        .unwrap();
        assert!(ProfileStore::load(&path).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_engine_reports_not_found_without_panicking() {
        let engine = MissingEngine::new(ScriptKind::VapourSynth);
        assert_eq!(engine.status(), EngineStatus::NotFound);
        let profile = ScriptProfile {
            name: "p".into(),
            script_path: PathBuf::from("p.vpy"),
            kind: ScriptKind::VapourSynth,
        };
        assert!(matches!(
            engine.start(&profile),
            Err(BridgeError::EngineNotFound(ScriptKind::VapourSynth))
        ));
    }
}
