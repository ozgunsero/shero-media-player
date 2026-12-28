//! Ana süreç ↔ bridge-host protokolü.
//!
//! Çerçeve formatı: `u32` little-endian uzunluk öneki + UTF-8 JSON gövde.
//! Stdin/stdout üzerinden konuşulur (Windows'ta named pipe'a da taşınabilir).
//! Her istek bir `id` taşıyabilir; yanıtlar istek sırasıyla gelir (senkron).

use i18n::trf;
use std::io::{Read, Write};
use std::path::PathBuf;

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::arch::PeArch;
use crate::error::{BridgeError, Result};

/// Tek bir çerçevenin üst sınırı (16 MiB). Bozuk uzunlukla bellek tüketilmesin diye.
pub const MAX_FRAME_BYTES: u32 = 16 * 1024 * 1024;

/// Ses bloğu. TODO: Gerçek ses yolunda JSON yerine ikili (bytemuck/raw f32) yük
/// kullanılmalı; JSON f32 dizisi her blokta yüksek CPU maliyeti getirir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioBlock {
    pub sample_rate: u32,
    pub channels: u16,
    /// Interleaved örnekler.
    pub samples: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Host'un çalışıp çalışmadığını ve mimarisini sorgular.
    Ping { nonce: u64 },
    /// Bir DLL'i host sürecine yükler.
    Load { id: u32, path: PathBuf },
    /// Yüklü bir modülle bir ses bloğunu işletir.
    ProcessAudioBlock { id: u32, block: AudioBlock },
    /// Modülü boşaltır.
    Unload { id: u32 },
    /// Host sürecini temiz biçimde kapatır.
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    ArchMismatch,
    DllNotFound,
    LoadFailed,
    UnknownModule,
    Unsupported,
    BadRequest,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Pong { nonce: u64, host_arch: PeArch },
    Loaded { id: u32, arch: PeArch, dsp_symbol_found: bool },
    Processed { id: u32, block: AudioBlock },
    Unloaded { id: u32 },
    Bye,
    Error { id: Option<u32>, code: ErrorCode, message: String },
}

/// Bir mesajı çerçeve olarak yazar ve akışı boşaltır.
pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, msg: &T) -> Result<()> {
    let body = serde_json::to_vec(msg)?;
    let len = u32::try_from(body.len())
        .ok()
        .filter(|&l| l <= MAX_FRAME_BYTES)
        .ok_or_else(|| BridgeError::Protocol(trf!("çerçeve çok büyük: {} bayt", "frame too large: {} bytes", body.len())))?;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(&body)?;
    writer.flush()?;
    Ok(())
}

/// Bir çerçeve okur. Akış temiz biçimde kapandıysa `Ok(None)` döner.
pub fn read_frame<R: Read, T: DeserializeOwned>(reader: &mut R) -> Result<Option<T>> {
    let mut len_buf = [0u8; 4];
    // İlk bayt yoksa akış kapanmıştır; kısmi başlık ise protokol hatasıdır.
    if reader.read(&mut len_buf[..1])? == 0 {
        return Ok(None);
    }
    reader
        .read_exact(&mut len_buf[1..])
        .map_err(|e| BridgeError::Protocol(trf!("uzunluk başlığı kesik: {e}", "truncated length header: {e}")))?;
    let len = u32::from_le_bytes(len_buf);
    if len > MAX_FRAME_BYTES {
        return Err(BridgeError::Protocol(trf!("çerçeve boyutu sınırı aşıyor: {len}", "frame size over the limit: {len}")));
    }
    let mut body = vec![0u8; len as usize];
    reader
        .read_exact(&mut body)
        .map_err(|e| BridgeError::Protocol(trf!("çerçeve gövdesi kesik: {e}", "truncated frame body: {e}")))?;
    Ok(Some(serde_json::from_slice(&body)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample_block() -> AudioBlock {
        AudioBlock {
            sample_rate: 48_000,
            channels: 2,
            samples: vec![0.0, 0.5, -0.5, 1.0],
        }
    }

    #[test]
    fn request_json_has_snake_case_tag() {
        let json = serde_json::to_string(&Request::Ping { nonce: 7 }).unwrap();
        assert_eq!(json, r#"{"type":"ping","nonce":7}"#);
    }

    #[test]
    fn request_round_trip_all_variants() {
        let reqs = vec![
            Request::Ping { nonce: 42 },
            Request::Load { id: 1, path: PathBuf::from(r"C:\plugins\dsp_x.dll") },
            Request::ProcessAudioBlock { id: 1, block: sample_block() },
            Request::Unload { id: 1 },
            Request::Shutdown,
        ];
        let mut buf = Vec::new();
        for r in &reqs {
            write_frame(&mut buf, r).unwrap();
        }
        let mut cur = Cursor::new(buf);
        for expected in &reqs {
            let got: Request = read_frame(&mut cur).unwrap().unwrap();
            assert_eq!(&got, expected);
        }
        // Akış temiz kapandı.
        assert!(read_frame::<_, Request>(&mut cur).unwrap().is_none());
    }

    #[test]
    fn response_round_trip() {
        let resps = vec![
            Response::Pong { nonce: 9, host_arch: PeArch::X64 },
            Response::Loaded { id: 3, arch: PeArch::X86, dsp_symbol_found: true },
            Response::Processed { id: 3, block: sample_block() },
            Response::Unloaded { id: 3 },
            Response::Bye,
            Response::Error {
                id: Some(3),
                code: ErrorCode::ArchMismatch,
                message: "x86 modül, x64 host".into(),
            },
        ];
        for r in resps {
            let mut buf = Vec::new();
            write_frame(&mut buf, &r).unwrap();
            let got: Response = read_frame(&mut Cursor::new(buf)).unwrap().unwrap();
            assert_eq!(got, r);
        }
    }

    #[test]
    fn rejects_oversized_length_prefix() {
        let mut buf = (MAX_FRAME_BYTES + 1).to_le_bytes().to_vec();
        buf.extend_from_slice(b"{}");
        let err = read_frame::<_, Request>(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, BridgeError::Protocol(_)));
    }

    #[test]
    fn rejects_truncated_body() {
        let mut buf = 10u32.to_le_bytes().to_vec();
        buf.extend_from_slice(b"{\"type\"");
        let err = read_frame::<_, Request>(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, BridgeError::Protocol(_)));
    }

    #[test]
    fn rejects_partial_length_header() {
        let buf = vec![0x05, 0x00];
        let err = read_frame::<_, Request>(&mut Cursor::new(buf)).unwrap_err();
        assert!(matches!(err, BridgeError::Protocol(_)));
    }
}
