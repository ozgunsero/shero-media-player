//! PE başlığından (COFF Machine alanı) x86/x64 tespiti.
//!
//! Dosyanın tamamı okunmaz; yalnızca MZ + `e_lfanew` + PE imzası + COFF
//! başlığı kadar veri okunur.

use i18n::{tr, trf};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;

const IMAGE_FILE_DLL: u16 = 0x2000;
const MACHINE_I386: u16 = 0x014c;
const MACHINE_AMD64: u16 = 0x8664;
const MACHINE_ARM64: u16 = 0xAA64;

/// Bir PE modülünün hedef mimarisi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeArch {
    X86,
    X64,
    Arm64,
}

impl PeArch {
    /// Bu sürecin (host) mimarisi. Desteklenmeyen hedeflerde `None`.
    pub fn host() -> Option<PeArch> {
        if cfg!(target_arch = "x86") {
            Some(PeArch::X86)
        } else if cfg!(target_arch = "x86_64") {
            Some(PeArch::X64)
        } else if cfg!(target_arch = "aarch64") {
            Some(PeArch::Arm64)
        } else {
            None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PeArch::X86 => "x86 (32-bit)",
            PeArch::X64 => "x64 (64-bit)",
            PeArch::Arm64 => "arm64",
        }
    }
}

/// PE başlığından çıkarılan temel bilgiler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeInfo {
    pub arch: PeArch,
    /// `IMAGE_FILE_DLL` bayrağı. DSP eklentileri ve DirectShow filtreleri DLL'dir.
    pub is_dll: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PeError {
    #[error("{}", tr("dosya çok kısa veya başlık kesik", "the file is too short or its header is truncated"))]
    Truncated,
    #[error("{}", tr("MZ imzası yok (PE dosyası değil)", "no MZ signature (not a PE file)"))]
    NotMz,
    #[error("{}", tr("PE imzası geçersiz", "invalid PE signature"))]
    BadPeSignature,
    #[error("{}", trf!("desteklenmeyen COFF makine tipi 0x{:04x}", "unsupported COFF machine type 0x{:04x}", .0))]
    UnsupportedMachine(u16),
}

/// Bellekteki baytlardan PE bilgisi çıkarır.
pub fn parse_pe_header(bytes: &[u8]) -> std::result::Result<PeInfo, PeError> {
    if bytes.len() < 0x40 {
        return Err(PeError::Truncated);
    }
    if &bytes[0..2] != b"MZ" {
        return Err(PeError::NotMz);
    }
    let e_lfanew = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    // PE imzası (4) + COFF başlığı (20). Characteristics ofseti COFF içinde 18.
    let needed = e_lfanew.checked_add(24).ok_or(PeError::Truncated)?;
    if bytes.len() < needed {
        return Err(PeError::Truncated);
    }
    if &bytes[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return Err(PeError::BadPeSignature);
    }
    let coff = e_lfanew + 4;
    let machine = u16::from_le_bytes([bytes[coff], bytes[coff + 1]]);
    let characteristics = u16::from_le_bytes([bytes[coff + 18], bytes[coff + 19]]);
    let arch = match machine {
        MACHINE_I386 => PeArch::X86,
        MACHINE_AMD64 => PeArch::X64,
        MACHINE_ARM64 => PeArch::Arm64,
        other => return Err(PeError::UnsupportedMachine(other)),
    };
    Ok(PeInfo {
        arch,
        is_dll: characteristics & IMAGE_FILE_DLL != 0,
    })
}

/// Diskteki bir dosyanın PE başlığını okur.
pub fn read_pe_header(path: &Path) -> Result<PeInfo> {
    let mut file = File::open(path)?;
    let mut head = [0u8; 0x40];
    if file.read_exact(&mut head).is_err() {
        return Err(PeError::Truncated.into());
    }
    if &head[0..2] != b"MZ" {
        return Err(PeError::NotMz.into());
    }
    let e_lfanew = u32::from_le_bytes([head[0x3C], head[0x3D], head[0x3E], head[0x3F]]) as usize;
    let needed = e_lfanew.checked_add(24).ok_or(PeError::Truncated)?;
    // Başlığın gerçek uzunluğu kadar baştan oku ve bellek versiyonuyla ayrıştır.
    let mut buf = vec![0u8; needed];
    file.seek(SeekFrom::Start(0))?;
    if file.read_exact(&mut buf).is_err() {
        return Err(PeError::Truncated.into());
    }
    Ok(parse_pe_header(&buf)?)
}



/// Test ve araçlar için: minimal, geçerli bir PE başlığı üretir.
#[cfg(test)]
pub(crate) fn fake_pe(machine: u16, dll: bool) -> Vec<u8> {
    let e_lfanew: u32 = 0x80;
    let mut buf = vec![0u8; 0x80 + 24];
    buf[0] = b'M';
    buf[1] = b'Z';
    buf[0x3C..0x40].copy_from_slice(&e_lfanew.to_le_bytes());
    buf[0x80..0x84].copy_from_slice(b"PE\0\0");
    buf[0x84..0x86].copy_from_slice(&machine.to_le_bytes());
    let ch: u16 = if dll { IMAGE_FILE_DLL | 0x0002 } else { 0x0002 };
    buf[0x84 + 18..0x84 + 20].copy_from_slice(&ch.to_le_bytes());
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_x86_dll() {
        let info = parse_pe_header(&fake_pe(MACHINE_I386, true)).unwrap();
        assert_eq!(info, PeInfo { arch: PeArch::X86, is_dll: true });
    }

    #[test]
    fn detects_x64_exe() {
        let info = parse_pe_header(&fake_pe(MACHINE_AMD64, false)).unwrap();
        assert_eq!(info, PeInfo { arch: PeArch::X64, is_dll: false });
    }

    #[test]
    fn rejects_unknown_machine() {
        assert_eq!(
            parse_pe_header(&fake_pe(0x1234, true)),
            Err(PeError::UnsupportedMachine(0x1234))
        );
    }

    #[test]
    fn rejects_non_mz() {
        let mut b = fake_pe(MACHINE_AMD64, true);
        b[0] = b'X';
        assert_eq!(parse_pe_header(&b), Err(PeError::NotMz));
    }

    #[test]
    fn rejects_bad_pe_signature() {
        let mut b = fake_pe(MACHINE_AMD64, true);
        b[0x80] = b'Q';
        assert_eq!(parse_pe_header(&b), Err(PeError::BadPeSignature));
    }

    #[test]
    fn rejects_truncated_input() {
        let b = fake_pe(MACHINE_AMD64, true);
        assert_eq!(parse_pe_header(&b[..0x20]), Err(PeError::Truncated));
        assert_eq!(parse_pe_header(&b[..0x90]), Err(PeError::Truncated));
    }

    #[test]
    fn reads_header_from_file() {
        let dir = std::env::temp_dir().join(format!("plb-arch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fake.dll");
        std::fs::write(&path, fake_pe(MACHINE_I386, true)).unwrap();
        let info = read_pe_header(&path).unwrap();
        assert_eq!(info.arch, PeArch::X86);
        assert!(info.is_dll);
        std::fs::remove_dir_all(&dir).ok();
    }
}
