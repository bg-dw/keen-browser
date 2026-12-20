# Keen Browser

Browser Windows berbahasa **Rust**, dibuat **seringan mungkin tanpa
menghilangkan fungsi browser**.

- **Ukuran: installer 510 KB**; terpasang `KeenBrowser.exe` 691 KB +
  `WebView2Loader.dll` 158 KB.
  Bandingkan Chrome/Edge ±300 MB, Firefox ±250 MB.
- **Tidak ada layanan latar, telemetri, iklan, atau akun.**
- Tab latar diturunkan target memorinya, tab pemulihan sesi dimuat malas
  (lazy) — hanya tab yang dibuka yang memakai memori.

## Kenapa bisa seringan itu?

Mesin webnya **tidak dibundel ulang**. Keen memakai **Microsoft Edge
WebView2 (Chromium)** yang sudah terpasang di Windows 10/11 yang terbarui.
Jadi situs tampil sama persis seperti di Edge/Chrome (JavaScript, video,
WebGL, PDF, unduhan, kamera/mikrofon dengan izin, dsb), sedangkan berkas
Keen sendiri hanya berisi antarmuka tab/toolbar dan logika browser.

Syarat: Windows 10/11 64-bit + WebView2 Runtime (bawaan Windows modern).
Bila belum ada, pasang gratis dari
<https://developer.microsoft.com/microsoft-edge/webview2/>.

## Cara pakai

Cara termudah — installer:

1. Jalankan `Keen-Browser-Setup-v0.2.0.exe` (bahasa Indonesia).
2. Terpasang per-pengguna **tanpa admin** ke
   `%LOCALAPPDATA%\Programs\KeenBrowser`, lengkap dengan shortcut desktop,
   shortcut Start Menu, dan uninstaller. Ada pilihan mendaftarkannya agar
   muncul di **Pengaturan > Aplikasi > Aplikasi default** (Windows tidak
   mengizinkan installer menjadikannya browser utama secara diam-diam —
   Ayah yang memilih sendiri di Pengaturan).
3. Installer memeriksa WebView2 Runtime dan menawarkan halaman unduh
   Microsoft bila belum ada.
4. Windows SmartScreen mungkin memperingatkan karena installer belum
   ditandatangani sertifikat berbayar — klik **More info → Run anyway**
   bila Ayah percaya sumbernya (berkas ini dari Keen).

Atau portabel dari zip: ekstrak lalu jalankan `KeenBrowser.exe`
(**jangan pisahkan dari `WebView2Loader.dll`**, harus satu folder).

Data (bookmark, riwayat, sesi, cookie, cache) disimpan di
`%APPDATA%\KeenBrowser`. Hapus folder itu untuk mengembalikan seperti baru.
Unduhan masuk ke folder **Downloads** Windows.

## Fitur

- Tab: buka/tutup/pindah, klik tengah menutup, buka lagi tab tertutup,
  pemulihan sesi saat dibuka kembali.
- Address bar: ketik domain, `localhost:8080`, jalur file `C:\...`, atau kata
  kunci (langsung mencari di Google). Ikon gembok/peringatan HTTPS.
- Kembali/maju/beranda/muat ulang/berhenti, indikator memuat.
- Bookmark: bintang/Ctrl+D, bar bookmark, halaman bookmark.
- Riwayat (Ctrl+H) dengan waktu lokal, bisa dihapus.
- Unduhan ke folder Downloads, nama bentrok diberi nomor, toast selesai
  dengan tombol buka folder.
- Tab privat (Ctrl+Shift+N): riwayat dan cookie tidak disimpan.
- Cari di halaman (Ctrl+F), zoom per tab, cetak (Ctrl+P), lihat sumber
  (Ctrl+U), alat pengembang (F12), layar penuh (F11).
- Tautan tab baru/klik Ctrl menjadi tab; popup kecil (login/OAuth) dibuka
  sebagai jendela popup asli agar alur login tetap bekerja.
- Skema eksternal (`mailto:`, `tel:`, dll) diteruskan ke aplikasi Windows.
- Tema terang/gelap mengikuti Windows.
- Argumen baris perintah: `KeenBrowser.exe https://example.com` atau
  `KeenBrowser.exe --private`.

### Pintasan keyboard

| Pintasan | Fungsi |
|---|---|
| Ctrl+T / Ctrl+W | Tab baru / tutup tab |
| Ctrl+Shift+T | Buka lagi tab tertutup |
| Ctrl+Shift+N | Tab privat |
| Ctrl+L / Alt+D | Fokus address bar |
| Ctrl+Tab / Ctrl+Shift+Tab / Ctrl+1..9 | Pindah tab |
| Alt+Kiri / Alt+Kanan | Kembali / maju |
| Ctrl+R / F5, Esc | Muat ulang, berhenti |
| Ctrl+F | Cari di halaman |
| Ctrl+D | Bookmark |
| Ctrl+H / Ctrl+J | Riwayat / folder unduhan |
| Ctrl++ / Ctrl+- / Ctrl+0 | Zoom |
| Ctrl+P / Ctrl+U | Cetak / sumber halaman |
| F11 / F12 | Layar penuh / alat pengembang |

## Batas yang jujur

- **Ekstensi Chrome tidak didukung** (WebView2 tidak menyediakan toko
  ekstensi; ini harga dari ukuran di bawah 1 MB).
- Tidak ada sinkronisasi akun antar-perangkat.
- Mesinnya Chromium dari Microsoft, jadi pembaruan keamanan mengikuti
  pembaruan WebView2/Edge di Windows — justru itu keuntungannya.
- Seret berkas ke halaman untuk unggah tetap bekerja seperti browser biasa;
  membuka berkas lokal lewat address bar (ketik jalurnya) atau argumen.

## Keamanan

- Perintah dari halaman web diverifikasi token acak per proses yang hanya
  ada di closure skrip sisipan — situs tidak bisa memalsukan perintah
  browser (mis. menutup tab) lewat `window.ipc`.
- Aksi internal `keen://` (hapus riwayat/bookmark) hanya diterima dari
  halaman internal, bukan dari situs luar.
- Izin kamera/mikrofon/lokasi memakai prompt bawaan WebView2.

## Build sendiri

Di Windows (perlu [Rust](https://rustup.rs)):

```powershell
cargo build --release
# hasil: target\release\keen-browser.exe (loader WebView2 ter-link statis)
```

Dari Linux (cross-compile, seperti paket ini dibuat):

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64 nsis
cargo build --release --target x86_64-pc-windows-gnu
# sertakan WebView2Loader.dll x64 di samping .exe
```

Installer (NSIS) dari Linux:

```bash
installer/build-installer.sh
# hasil: dist/Keen-Browser-Setup-v0.2.0.exe
```

Di Windows: pasang NSIS dari <https://nsis.sourceforge.io>, build exe
(lihat `build.ps1`), salin exe + WebView2Loader.dll + README.md ke
`installer\payload\`, lalu `makensis installer\keen-browser.nsi`.

Tes fungsi murni (normalisasi alamat, escaping, dll):

```bash
rustc --edition 2021 --test src/util.rs -o /tmp/util-test && /tmp/util-test
```

## Pengembangan

Repo: <https://github.com/bg-dw/keen-browser> (publik, lisensi MIT).
Setiap push ke `main` dan setiap tag `v*` dibangun otomatis oleh
GitHub Actions (Windows): tes util, build release, lalu installer NSIS
sebagai artifact; tag `v*` sekaligus menerbitkan GitHub Release berisi
installer dan zip portabel. Menaikkan versi: ubah `version` di
`Cargo.toml` dan `APPVERSION` di `installer/keen-browser.nsi`.

## Struktur kode

- `src/main.rs` — jendela, tab, handler WebView2, perintah, penyimpanan.
- `src/chrome.html` — antarmuka tab + toolbar (HTML/CSS/JS, tanpa framework).
- `src/pages.rs` — halaman internal beranda/riwayat/bookmark/tentang.
- `src/util.rs` — fungsi murni + tes unit.
- `installer/keen-browser.nsi` — skrip installer NSIS.
- `assets/keen.ico` + `resource.rc` + `build.rs` — ikon dan info versi exe.
- Dependensi hanya dua: `tao` (jendela) dan `wry` (WebView2).
