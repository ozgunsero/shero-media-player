# Yayın paketini dist\ altında oluşturur. Kullanım: tools\package.ps1 -LibMpv <libmpv-2.dll yolu>
param([Parameter(Mandatory)][string]$LibMpv, [string]$TargetDir = "target")
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot)
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
# Derleyen kişinin klasör yolları (kullanıcı adı dahil) exe'ye gömülmesin.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$PWD=src") -join [char]0x1f
cargo build --release --locked --target-dir $TargetDir -p player-ui -p plugin-legacy-bridge
if ($LASTEXITCODE -ne 0) { throw "derleme başarısız" }
foreach ($exe in "shero-media-player.exe", "bridge-host.exe") {
    $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes("$PWD/$TargetDir/release/$exe"))
    if ($text.Contains($HOME) -or $text.Contains($HOME.Replace('\', '/'))) { throw "$exe kişisel klasör yolu içeriyor" }
}
$name = "shero-media-player-$version-windows-x64"
$out = "dist/$name"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force "$out/examples" | Out-Null
Copy-Item "$TargetDir/release/shero-media-player.exe", "$TargetDir/release/bridge-host.exe", $LibMpv $out
Copy-Item README.md, LICENSE-MIT, LICENSE-APACHE, THIRD_PARTY_LICENSES.txt $out
Copy-Item third_party $out -Recurse
Copy-Item plugins/hello-osd "$out/examples" -Recurse
Compress-Archive $out "dist/$name.zip" -Force
"$((Get-FileHash "dist/$name.zip").Hash.ToLower())  $name.zip" | Set-Content "dist/$name.zip.sha256"
Get-Item "dist/$name.zip"
