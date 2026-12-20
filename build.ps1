# Build Keen Browser di Windows. Syarat: Rust dari https://rustup.rs
# Hasil akhir disalin ke folder dist\ siap pakai.
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build gagal" }

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\keen-browser.exe dist\KeenBrowser.exe -Force
# Build MSVC me-link loader WebView2 secara statis; DLL hanya ada pada
# build GNU, salin bila ditemukan agar dist tetap lengkap.
$dll = Get-ChildItem target\release\build -Recurse -Filter WebView2Loader.dll |
    Where-Object { $_.FullName -match "\\x64\\" } | Select-Object -First 1
if ($dll) { Copy-Item $dll.FullName dist\WebView2Loader.dll -Force }
Copy-Item README.md dist\README.md -Force

Write-Host "Selesai: dist\KeenBrowser.exe"
Get-ChildItem dist | Format-Table Name, Length
