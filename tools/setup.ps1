# Kurulum programını (Setup.exe) dist\ altında oluşturur; önce tools\package.ps1 çalışmış olmalı.
# Kullanım: tools\setup.ps1 -SetupBuilder <SetupBuilder deposunun klasörü> [-Screenshots <klasör>]
# -Screenshots: sihirbazda gösterilecek "01-Başlık.png" adlı görseller; başlık dosya adından alınır.
param([Parameter(Mandatory)][string]$SetupBuilder, [string]$Screenshots = "docs/kurulum-gorselleri")
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot)
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$source = "$PWD\dist\shero-media-player-$version-windows-x64"
$output = "$PWD\dist\shero-media-player-$version-setup.exe"
if (-not (Test-Path "$source\shero-media-player.exe")) { throw "önce tools\package.ps1 çalıştırılmalı" }
$shots = @(Get-ChildItem $Screenshots -Filter *.png | Sort-Object Name | ForEach-Object {
    @{ sourcePath = $_.FullName; caption = ($_.BaseName -replace '^\d+-', '') }
})
$project = [ordered]@{
    projectVersion = 3
    manifest = [ordered]@{
        schemaVersion = 1
        product = [ordered]@{
            name = "Shero Media Player"; publisher = "Shero"; version = $version
            # Yükseltmeler bu kimlikle eşleşir; hiç değiştirilmemeli.
            productCode = "8f1c4a52-3e0b-4d6e-b7a9-61d2c95e7f30"
            description = "Codec'leri içinde gelen, hafif ve hızlı video oynatıcı."
        }
        install = [ordered]@{
            defaultInstallPath = "{ProgramFiles}\{ProductName}"; allowUserPathChange = $true
            mainExecutable = "shero-media-player.exe"; scope = "PerMachine"; architecture = "X64"
            registerInAddRemovePrograms = $true; createUninstaller = $true; createUninstallShortcut = $true
            offerRunAfterInstall = $true; allowOverwriteExisting = $true; closeRunningApplications = $true
            allowPortableMode = $true
            # Windows "Varsayılan uygulamalar" kaydı. Başarısız olursa kurulum yine tamamlanır.
            postInstallCommands = @(@{ fileName = "shero-media-player.exe"; arguments = "--register-default-apps"; timeoutSeconds = 30; ignoreFailure = $true })
            preUninstallCommands = @(@{ fileName = "shero-media-player.exe"; arguments = "--unregister-default-apps"; timeoutSeconds = 30; ignoreFailure = $true })
        }
        shortcuts = [ordered]@{
            offerDesktopShortcut = $true; desktopShortcutDefaultChecked = $true
            offerStartMenuShortcut = $true; startMenuShortcutDefaultChecked = $true
            startMenuFolderName = "Shero Media Player"; shortcutDisplayName = "Shero Media Player"
        }
        license = @{ format = "PlainText"; requireAcceptance = $false }
        ui = [ordered]@{
            windowTitle = "Shero Media Player Kurulumu"; accentColor = "#F2673A"; language = "tr"
            theme = [ordered]@{
                windowBackground = "#0B1220"; headerBackground = "#0B1220"; headerTitleColor = "#FFFFFF"
                headerSubtitleColor = "#A9C6DA"; bodyTextColor = "#EAF2FB"; mutedTextColor = "#93AAC6"
                footerBackground = "#080D18"; separatorColor = "#1A2940"; accentColor = "#4CC3E0"
                primaryButtonBackground = "#D9532A"; primaryButtonForeground = "#FFFFFF"
                secondaryButtonBackground = "#14243A"; secondaryButtonForeground = "#D9E6F5"
                headerImageFit = "Cover"; headerImageOverlay = $true; headerOverlayOpacity = 35
                fullBackgroundImageFit = "Cover"; fullBackgroundOverlayOpacity = 30; transparentChrome = $true
                titleFontFamily = "Segoe UI Semibold"; titleFontSize = 17; titleBold = $true
                bodyFontFamily = "Segoe UI"; bodyFontSize = 9.75
                windowWidth = 760; windowHeight = 560; headerHeight = 150
                buttonStyle = "Flat"; buttonCornerRadius = 6; buttonHeight = 34; buttonWidth = 112; showHeaderIcon = $true
            }
            screenshotsTitle = "Shero Media Player'a göz atın"
            screenshotsSubtitle = "Kurulum bitince Codec Yöneticisi açılır ve eksik codec'leri hazırlar."
        }
        payload = @{ compression = "Deflate" }
    }
    sourceDirectory = $source
    engineTemplatePath = "$SetupBuilder\artifacts\engine\win-x64\InstallerEngine.exe"
    outputSetupPath = $output
    iconSourcePath = "$PWD\assets\icon.ico"; setupIconSourcePath = "$PWD\assets\icon.ico"
    uninstallIconSourcePath = "$SetupBuilder\assets\uninstall.ico"
    licenseSourcePath = "$PWD\LICENSE-MIT"
    screenshots = $shots
    themeImages = @{ fullBackgroundImage = "$SetupBuilder\assets\temalar\04-isik-izleri.png" }
    excludePatterns = "*.pdb"
}
# Proje dosyası bu bilgisayarın klasör yollarını içerir; depoya girmeyen dist\ altında kalır.
$file = "$PWD\dist\shero-setup.sbproj"
$project | ConvertTo-Json -Depth 8 | Set-Content $file
if (Test-Path $output) { Remove-Item $output }
$log = "$PWD\dist\setup-build.log"
$process = Start-Process "$SetupBuilder\artifacts\release\stage\SetupBuilder.exe" "--build `"$file`" --log `"$log`"" -Wait -PassThru
Get-Content $log
if ($process.ExitCode -ne 0 -or -not (Test-Path $output)) { throw "kurulum dosyası oluşturulamadı" }
$bytes = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($output))
if ($bytes.Contains($HOME)) { throw "kurulum dosyası kişisel klasör yolu içeriyor" }
"$((Get-FileHash $output).Hash.ToLower())  $(Split-Path $output -Leaf)" | Set-Content "$output.sha256"
Get-Item $output
