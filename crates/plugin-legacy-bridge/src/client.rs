//! Ana süreç tarafı: bridge-host sürecini başlatır, istek/yanıt yapar.
//! DLL'in mimarisine göre doğru host seçilir; yoksa açık hata döner.

use i18n::{tr, trf};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use crate::arch::{read_pe_header, PeArch};
use crate::error::{BridgeError, Result};
use crate::ipc::{read_frame, write_frame, AudioBlock, Request, Response};

/// Bulunan bridge-host çalıştırılabilirleri ve mimarileri.
#[derive(Debug, Clone, Default)]
pub struct HostSet {
    hosts: Vec<(PeArch, PathBuf)>,
}

impl HostSet {
    /// Dizindeki `bridge-host*.exe` dosyalarını tarar; her birinin PE mimarisini okur.
    /// Mimarisi okunamayan dosyalar atlanır.
    pub fn discover(dir: &Path) -> Result<Self> {
        let mut hosts = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            let is_host = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("bridge-host") && n.ends_with(".exe"))
                .unwrap_or(false);
            if !is_host {
                continue;
            }
            if let Ok(info) = read_pe_header(&path) {
                hosts.push((info.arch, path));
            }
        }
        Ok(Self { hosts })
    }

    pub fn from_entries(entries: Vec<(PeArch, PathBuf)>) -> Self {
        Self { hosts: entries }
    }

    pub fn architectures(&self) -> Vec<PeArch> {
        self.hosts.iter().map(|(a, _)| *a).collect()
    }

    pub fn host_for(&self, arch: PeArch) -> Result<&Path> {
        self.hosts
            .iter()
            .find(|(a, _)| *a == arch)
            .map(|(_, p)| p.as_path())
            .ok_or(BridgeError::HostMissing(arch))
    }
}

/// Çalışan bir bridge-host süreci.
pub struct BridgeProcess {
    child: Child,
    stdin: BufWriter<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    expected_arch: PeArch,
    next_nonce: u64,
    closed: bool,
}

impl BridgeProcess {
    /// Verilen host çalıştırılabilirini başlatır ve mimarisini `expected_arch` ile doğrular.
    pub fn spawn(host_exe: &Path, expected_arch: PeArch) -> Result<Self> {
        let mut command = Command::new(host_exe);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Arayüzden başlatılınca konsol penceresi açılmasın.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| BridgeError::Protocol(tr("stdin yok", "no stdin").into()))?;
        let stdout = child.stdout.take().ok_or_else(|| BridgeError::Protocol(tr("stdout yok", "no stdout").into()))?;
        let mut proc = Self {
            child,
            stdin: BufWriter::new(stdin),
            stdout: BufReader::new(stdout),
            expected_arch,
            next_nonce: 1,
            closed: false,
        };
        let host_arch = proc.ping()?;
        if host_arch != expected_arch {
            return Err(BridgeError::ArchMismatch { module: expected_arch, host: host_arch });
        }
        Ok(proc)
    }

    /// DLL'in mimarisine göre host seçer ve başlatır. Uyumsuzluk varsa açık hata döner.
    pub fn spawn_for_module(hosts: &HostSet, dll: &Path) -> Result<Self> {
        let info = read_pe_header(dll)?;
        let host = hosts.host_for(info.arch)?;
        Self::spawn(host, info.arch)
    }

    pub fn ping(&mut self) -> Result<PeArch> {
        let nonce = self.next_nonce;
        self.next_nonce += 1;
        match self.call(&Request::Ping { nonce })? {
            Response::Pong { nonce: n, host_arch } if n == nonce => Ok(host_arch),
            other => Err(unexpected(other)),
        }
    }

    pub fn load(&mut self, id: u32, path: &Path) -> Result<bool> {
        match self.call(&Request::Load { id, path: path.to_path_buf() })? {
            Response::Loaded { id: rid, arch, dsp_symbol_found } if rid == id => {
                if arch != self.expected_arch {
                    return Err(BridgeError::ArchMismatch { module: arch, host: self.expected_arch });
                }
                Ok(dsp_symbol_found)
            }
            other => Err(unexpected(other)),
        }
    }

    pub fn process(&mut self, id: u32, block: AudioBlock) -> Result<AudioBlock> {
        match self.call(&Request::ProcessAudioBlock { id, block })? {
            Response::Processed { id: rid, block } if rid == id => Ok(block),
            other => Err(unexpected(other)),
        }
    }

    pub fn unload(&mut self, id: u32) -> Result<()> {
        match self.call(&Request::Unload { id })? {
            Response::Unloaded { id: rid } if rid == id => Ok(()),
            other => Err(unexpected(other)),
        }
    }

    /// Host'a kapanma isteği gönderir ve süreci bekler.
    pub fn shutdown(mut self) -> Result<()> {
        if let Ok(Response::Bye) = self.call(&Request::Shutdown) {
            self.closed = true;
            let _ = self.child.wait();
        }
        Ok(())
    }

    fn call(&mut self, req: &Request) -> Result<Response> {
        write_frame(&mut self.stdin, req)?;
        let resp: Option<Response> = read_frame(&mut self.stdout)?;
        match resp {
            None => Err(BridgeError::Protocol(tr("host yanıt vermeden kapandı", "the host closed without answering").into())),
            Some(Response::Error { code, message, .. }) => Err(BridgeError::Remote { code, message }),
            Some(r) => Ok(r),
        }
    }
}

impl Drop for BridgeProcess {
    fn drop(&mut self) {
        if !self.closed {
            let _ = self.stdin.flush();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn unexpected(resp: Response) -> BridgeError {
    BridgeError::Protocol(trf!("beklenmeyen yanıt: {resp:?}", "unexpected response: {resp:?}"))
}
