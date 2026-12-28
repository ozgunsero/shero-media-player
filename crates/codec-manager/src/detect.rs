//! Codec bileşenlerinin tanımları ve **saf** (I/O içermeyen) durum değerlendirmesi.
//!
//! Registry ve dosya sistemi okuması `scan.rs` içindedir; burada yalnızca toplanmış
//! kanıtlardan (`ScanInput`) bir bileşenin Kurulu / Kurulu değil / Bilinmiyor durumunu
//! hesaplarız. Bu sayede eşleşme mantığı tüm platformlarda test edilebilir.

use std::path::PathBuf;

use serde::Serialize;

/// Taranan codec/filtre bileşenleri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum ComponentKind {
    MadVr,
    LavFilters,
    Svp,
    VsFilter,
    Ac3Filter,
    MpcVideoRenderer,
}

impl ComponentKind {
    /// Tüm bileşenler, UI'da gösterilecek sırayla.
    pub const ALL: [ComponentKind; 6] = [
        ComponentKind::MadVr,
        ComponentKind::LavFilters,
        ComponentKind::Svp,
        ComponentKind::VsFilter,
        ComponentKind::Ac3Filter,
        ComponentKind::MpcVideoRenderer,
    ];

    /// Kullanıcıya gösterilen ad.
    pub fn display_name(self) -> &'static str {
        match self {
            ComponentKind::MadVr => "madVR",
            ComponentKind::LavFilters => "LAV Filters",
            ComponentKind::Svp => "SVP (SmoothVideo Project)",
            ComponentKind::VsFilter => "VSFilter",
            ComponentKind::Ac3Filter => "AC3Filter",
            ComponentKind::MpcVideoRenderer => "MPC Video Renderer",
        }
    }

    /// Kayıt defteri adlarında (Uninstall `DisplayName`, CLSID varsayılan değeri,
    /// MF `FriendlyName`) aranan alt dizgiler. Büyük/küçük harf duyarsızdır.
    pub fn name_patterns(self) -> &'static [&'static str] {
        match self {
            ComponentKind::MadVr => &["madvr"],
            ComponentKind::LavFilters => &["lav filters", "lav video decoder", "lav audio decoder", "lavsplitter"],
            ComponentKind::Svp => &["smoothvideo project", "svp manager"],
            ComponentKind::VsFilter => &["vsfilter", "videosubfilter", "vobsub"],
            ComponentKind::Ac3Filter => &["ac3filter"],
            ComponentKind::MpcVideoRenderer => &["mpc video renderer"],
        }
    }

    /// Program dizinlerindeki klasör adları (büyük/küçük harf duyarsız TAM eşleşme).
    pub fn folder_names(self) -> &'static [&'static str] {
        match self {
            ComponentKind::MadVr => &["madVR"],
            ComponentKind::LavFilters => &["LAV Filters", "LAVFilters"],
            ComponentKind::Svp => &["SVP", "SVP4", "SmoothVideo Project"],
            ComponentKind::VsFilter => &["VSFilter", "VideoSubFilter", "xy-VSFilter"],
            ComponentKind::Ac3Filter => &["AC3Filter"],
            ComponentKind::MpcVideoRenderer => &["MPC Video Renderer", "MpcVideoRenderer"],
        }
    }
}

/// Bir bileşenin kurulu olup olmadığı.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum InstallState {
    /// En az bir kayıt veya dizin eşleşti.
    Installed,
    /// Tüm kaynaklar okundu, eşleşme yok.
    NotInstalled,
    /// Bazı kaynaklar okunamadı (ör. erişim reddi), eşleşme de yok; kesin bilgi yok.
    Unknown,
}

/// Tek bir bileşen için tarama sonucu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComponentReport {
    pub kind: ComponentKind,
    pub state: InstallState,
    /// Bulunabildiyse sürüm (Uninstall `DisplayVersion`).
    pub version: Option<String>,
    /// Eşleşen kayıt/CLSID/MF adları (tanı için).
    pub matched_names: Vec<String>,
    /// Eşleşen program klasörleri.
    pub locations: Vec<PathBuf>,
}

/// Uninstall anahtarından okunan bir giriş.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UninstallEntry {
    pub display_name: String,
    pub display_version: Option<String>,
}

/// Registry ve dosya sistemi taramasının ham çıktısı.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScanInput {
    /// `Uninstall` anahtarlarındaki programlar.
    pub uninstall: Vec<UninstallEntry>,
    /// DirectShow CLSID varsayılan değerleri ve Media Foundation kayıt adları.
    pub registered_names: Vec<String>,
    /// Program dizinlerinin (Program Files, Program Files (x86), %LOCALAPPDATA%\Programs) alt klasörleri.
    pub install_dirs: Vec<PathBuf>,
    /// En az bir kaynak okunamadıysa `true`. Eşleşme yoksa sonuç `Unknown` olur.
    pub incomplete: bool,
}

/// Toplanmış kanıtlardan tek bir bileşenin durumunu hesaplar.
///
/// Kurallar:
/// - Uninstall adı, CLSID/MF adı veya program klasörü eşleşirse → `Installed`.
/// - Eşleşme yok ve tarama eksikse → `Unknown`.
/// - Eşleşme yok ve tarama tamamsa → `NotInstalled`.
pub fn evaluate(kind: ComponentKind, input: &ScanInput) -> ComponentReport {
    let patterns = kind.name_patterns();
    let mut matched_names: Vec<String> = Vec::new();
    let mut version: Option<String> = None;

    for entry in &input.uninstall {
        if contains_any(&entry.display_name, patterns) {
            matched_names.push(entry.display_name.clone());
            if version.is_none() {
                version = entry
                    .display_version
                    .as_ref()
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty());
            }
        }
    }
    for name in &input.registered_names {
        if contains_any(name, patterns) && !matched_names.contains(name) {
            matched_names.push(name.clone());
        }
    }

    let locations: Vec<PathBuf> = input
        .install_dirs
        .iter()
        .filter(|dir| {
            dir.file_name()
                .and_then(|n| n.to_str())
                .map(|n| kind.folder_names().iter().any(|f| f.eq_ignore_ascii_case(n)))
                .unwrap_or(false)
        })
        .cloned()
        .collect();

    let state = if !matched_names.is_empty() || !locations.is_empty() {
        InstallState::Installed
    } else if input.incomplete {
        InstallState::Unknown
    } else {
        InstallState::NotInstalled
    };

    let version = if state == InstallState::Installed { version } else { None };

    ComponentReport {
        kind,
        state,
        version,
        matched_names,
        locations,
    }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    let h = haystack.to_lowercase();
    needles.iter().any(|n| h.contains(&n.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uninstall(name: &str, version: Option<&str>) -> UninstallEntry {
        UninstallEntry {
            display_name: name.to_string(),
            display_version: version.map(str::to_string),
        }
    }

    #[test]
    fn empty_complete_scan_means_not_installed() {
        let input = ScanInput::default();
        let r = evaluate(ComponentKind::MadVr, &input);
        assert_eq!(r.state, InstallState::NotInstalled);
        assert_eq!(r.version, None);
    }

    #[test]
    fn empty_incomplete_scan_means_unknown() {
        let input = ScanInput { incomplete: true, ..Default::default() };
        assert_eq!(evaluate(ComponentKind::Svp, &input).state, InstallState::Unknown);
    }

    #[test]
    fn uninstall_match_is_case_insensitive_and_reports_version() {
        let input = ScanInput {
            uninstall: vec![uninstall("MADVR 0.92.17", Some(" 0.92.17 "))],
            ..Default::default()
        };
        let r = evaluate(ComponentKind::MadVr, &input);
        assert_eq!(r.state, InstallState::Installed);
        assert_eq!(r.version.as_deref(), Some("0.92.17"));
        assert_eq!(r.matched_names, vec!["MADVR 0.92.17".to_string()]);
    }

    #[test]
    fn match_is_not_cross_component() {
        let input = ScanInput {
            uninstall: vec![uninstall("LAV Filters 0.79", Some("0.79"))],
            ..Default::default()
        };
        assert_eq!(evaluate(ComponentKind::MadVr, &input).state, InstallState::NotInstalled);
        assert_eq!(evaluate(ComponentKind::LavFilters, &input).state, InstallState::Installed);
    }

    #[test]
    fn clsid_name_counts_as_installed_without_version() {
        let input = ScanInput {
            registered_names: vec!["AC3Filter (Gabest)".to_string()],
            incomplete: true,
            ..Default::default()
        };
        let r = evaluate(ComponentKind::Ac3Filter, &input);
        assert_eq!(r.state, InstallState::Installed);
        assert_eq!(r.version, None);
    }

    #[test]
    fn folder_match_is_exact_name_case_insensitive() {
        let input = ScanInput {
            install_dirs: vec![
                PathBuf::from(r"C:\Program Files\svp"),
                PathBuf::from(r"C:\Program Files\SVPNotes"),
            ],
            ..Default::default()
        };
        let r = evaluate(ComponentKind::Svp, &input);
        assert_eq!(r.state, InstallState::Installed);
        assert_eq!(r.locations, vec![PathBuf::from(r"C:\Program Files\svp")]);
    }

    #[test]
    fn found_component_is_installed_even_if_scan_incomplete() {
        let input = ScanInput {
            uninstall: vec![uninstall("VSFilter", None)],
            incomplete: true,
            ..Default::default()
        };
        assert_eq!(evaluate(ComponentKind::VsFilter, &input).state, InstallState::Installed);
    }

    #[test]
    fn all_components_have_patterns_and_folders() {
        for k in ComponentKind::ALL {
            assert!(!k.name_patterns().is_empty(), "{:?}", k);
            assert!(!k.folder_names().is_empty(), "{:?}", k);
            assert!(!k.display_name().is_empty());
        }
    }
}
