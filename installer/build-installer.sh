#!/usr/bin/env bash
# Bangun installer Keen Browser dari Linux (cross-compile + NSIS).
# Syarat: Rust target x86_64-pc-windows-gnu, mingw, dan makensis
# (paket nsis, atau ekstrak deb nsis+nsis-common ke ~/nsis-root).
set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="$HOME/.cargo/bin:$PATH"
if [ -z "${SKIP_BUILD:-}" ]; then
  cargo build --release --target x86_64-pc-windows-gnu
fi

# Siapkan payload: exe, DLL loader WebView2 x64, dan README.
mkdir -p installer/payload dist
cp target/x86_64-pc-windows-gnu/release/keen-browser.exe installer/payload/KeenBrowser.exe
DLL="$(find target/x86_64-pc-windows-gnu/release/build -path '*/x64/WebView2Loader.dll' | head -1)"
if [ -z "$DLL" ]; then
  echo "WebView2Loader.dll tidak ditemukan di target build" >&2
  exit 1
fi
cp "$DLL" installer/payload/WebView2Loader.dll
cp README.md installer/payload/README.md

# Cari makensis: PATH dulu, lalu ekstrak lokal di home.
if command -v makensis >/dev/null 2>&1; then
  MAKENSIS=makensis
elif [ -x "$HOME/nsis-root/usr/bin/makensis" ]; then
  MAKENSIS="$HOME/nsis-root/usr/bin/makensis"
  export NSISDIR="$HOME/nsis-root/usr/share/nsis"
else
  echo "makensis tidak ditemukan; pasang paket nsis dulu" >&2
  exit 1
fi

"$MAKENSIS" -V2 installer/keen-browser.nsi
ls -lh dist/
sha256sum dist/Keen-Browser-Setup-*.exe
