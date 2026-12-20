# Bangun installer Keen Browser di Windows (NSIS).
# Syarat: Rust (https://rustup.rs) dan NSIS (https://nsis.sourceforge.io
# atau: choco install nsis). Hasil: dist\Keen-Browser-Setup-vX.Y.Z.exe
param([switch]$SkipBuild)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

if (-not $SkipBuild) {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build gagal" }
}

# Siapkan payload. Build MSVC me-link loader WebView2 secara statis,
# jadi DLL hanya disalin bila build GNU yang dipakai.
New-Item -ItemType Directory -Force installer\payload, dist | Out-Null
$exe = "target\release\keen-browser.exe"
if (-not (Test-Path $exe)) { $exe = "target\x86_64-pc-windows-gnu\release\keen-browser.exe" }
Copy-Item $exe installer\payload\KeenBrowser.exe -Force
$dll = Get-ChildItem target\x86_64-pc-windows-gnu\release\build -Recurse -Filter WebView2Loader.dll -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match "\\x64\\" } | Select-Object -First 1
if ($dll) { Copy-Item $dll.FullName installer\payload\WebView2Loader.dll -Force }
Copy-Item README.md installer\payload\README.md -Force

# Cari makensis di PATH atau folder pemasangan baku NSIS.
$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) {
    foreach ($candidate in @(
        "C:\Program Files (x86)\NSIS\makensis.exe",
        "C:\Program Files\NSIS\makensis.exe")) {
        if (Test-Path $candidate) { $makensis = $candidate; break }
    }
}
if (-not $makensis) { throw "makensis tidak ditemukan; pasang NSIS dulu" }

& $makensis /V2 installer\keen-browser.nsi
if ($LASTEXITCODE -ne 0) { throw "makensis gagal" }
Get-ChildItem dist | Format-Table Name, Length
