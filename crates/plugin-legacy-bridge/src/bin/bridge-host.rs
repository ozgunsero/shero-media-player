//! Bağımsız bridge-host süreci. Ana uygulama bu süreci stdin/stdout üzerinden
//! başlatır ve DLL yüklemelerini burada izole eder. Bit yüksekliği (x86/x64)
//! ayrı derlenmiş bir host ile eşleştirilir.

use std::io::{self, BufReader, BufWriter};

use plugin_legacy_bridge::arch::PeArch;
use plugin_legacy_bridge::host::{serve, LibraryBackend};

fn main() {
    let host_arch = match PeArch::host() {
        Some(a) => a,
        None => {
            eprintln!("bridge-host: bu hedef mimari desteklenmiyor");
            std::process::exit(2);
        }
    };
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut input = BufReader::new(stdin.lock());
    let mut output = BufWriter::new(stdout.lock());
    let mut backend = LibraryBackend::new();
    if let Err(e) = serve(&mut input, &mut output, &mut backend, host_arch) {
        eprintln!("bridge-host: {e}");
        std::process::exit(1);
    }
}
