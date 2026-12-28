//! WAT kaynağını `.wasm` ikilisine derler.
//!
//! Kullanım (crate kökünden değil, workspace kökünden):
//!   cargo run -p plugin-wasm --example build_wat -- plugins/hello-osd/src/hello_osd.wat plugins/hello-osd/hello_osd.wasm

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [input, output] = args.as_slice() else {
        eprintln!("kullanım: build_wat <giriş.wat> <çıkış.wasm>");
        return ExitCode::from(2);
    };
    match wat::parse_file(input) {
        Ok(bytes) => match std::fs::write(output, &bytes) {
            Ok(()) => {
                println!("{} -> {} ({} bayt)", input.display(), output.display(), bytes.len());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("yazılamadı {}: {e}", output.display());
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("derleme hatası: {e}");
            ExitCode::FAILURE
        }
    }
}
