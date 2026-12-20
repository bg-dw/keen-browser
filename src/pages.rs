//! Halaman internal Keen Browser: beranda, riwayat, bookmark, dan tentang.
//! Dihasilkan sebagai HTML lalu dimuat ke tab (alamat keen://...).

use crate::util::{encode_component, escape_html, host_of};

/// Gaya bersama halaman internal, mengikuti tema terang/gelap Windows.
const STYLE: &str = r#"
:root{--bg:#f4f6fa;--card:#fff;--text:#1c2430;--muted:#5b6575;
--accent:#2e6bff;--border:#d7dde8}
@media(prefers-color-scheme:dark){:root{--bg:#14181f;--card:#1d232e;
--text:#e8ecf3;--muted:#9aa6b8;--accent:#5b8cff;--border:#333d4d}}
*{box-sizing:border-box;font-family:"Segoe UI",system-ui,sans-serif}
body{margin:0;background:var(--bg);color:var(--text)}
main{max-width:760px;margin:0 auto;padding:48px 20px}
h1{font-size:26px;margin:0 0 6px}
.sub{color:var(--muted);margin:0 0 28px;font-size:14px}
.logo{width:64px;height:64px;border-radius:16px;background:var(--accent);
color:#fff;font-size:36px;font-weight:700;display:flex;align-items:center;
justify-content:center;margin-bottom:18px}
form.cari{display:flex;gap:8px;margin-bottom:34px}
form.cari input{flex:1;height:48px;padding:0 18px;font-size:16px;border-radius:24px;
border:1px solid var(--border);background:var(--card);color:var(--text);outline:0}
form.cari input:focus{border-color:var(--accent)}
form.cari button{height:48px;padding:0 24px;border:0;border-radius:24px;
background:var(--accent);color:#fff;font-size:15px;font-weight:600;cursor:pointer}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(128px,1fr));gap:12px}
.tile{background:var(--card);border:1px solid var(--border);border-radius:14px;
padding:16px 12px;text-align:center;text-decoration:none;color:var(--text)}
.tile:hover{border-color:var(--accent)}
.tile .huruf{width:42px;height:42px;margin:0 auto 9px;border-radius:50%;
background:var(--accent);color:#fff;font-size:19px;font-weight:700;
display:flex;align-items:center;justify-content:center}
.tile .nama{font-size:13px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.list{background:var(--card);border:1px solid var(--border);border-radius:14px;
overflow:hidden}
.row{display:flex;align-items:center;gap:12px;padding:12px 16px;
border-bottom:1px solid var(--border)}
.row:last-child{border-bottom:0}
.row .info{flex:1;min-width:0}
.row a.judul{color:var(--text);text-decoration:none;font-size:14.5px;
display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.row a.judul:hover{color:var(--accent)}
.row .url{color:var(--muted);font-size:12.5px;white-space:nowrap;
overflow:hidden;text-overflow:ellipsis}
.row .waktu{color:var(--muted);font-size:12px;flex:none}
.row a.hapus{color:var(--muted);text-decoration:none;font-size:13px;flex:none;
padding:5px 9px;border-radius:7px}
.row a.hapus:hover{color:#d92d20;background:rgba(217,45,32,.1)}
.kosong{color:var(--muted);text-align:center;padding:44px 0;font-size:14.5px}
.aksi{margin:0 0 18px}
.aksi a{color:#d92d20;text-decoration:none;font-size:14px;font-weight:600}
table{border-collapse:collapse;font-size:14.5px}
td{padding:7px 22px 7px 0;vertical-align:top}
td:first-child{color:var(--muted)}
kbd{background:var(--card);border:1px solid var(--border);border-bottom-width:2px;
border-radius:6px;padding:1px 7px;font-family:inherit;font-size:12.5px}
"#;

/// Bungkus isi halaman internal dengan kerangka HTML dan gaya bersama.
fn shell(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"id\"><head><meta charset=\"utf-8\">\
         <title>{}</title><style>{STYLE}</style></head><body><main>{body}</main></body></html>",
        escape_html(title)
    )
}

/// Satu ubin pintasan di beranda.
fn tile(url: &str, name: &str) -> String {
    let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
    format!(
        "<a class=\"tile\" href=\"{}\"><div class=\"huruf\">{}</div>\
         <div class=\"nama\">{}</div></a>",
        escape_html(url),
        escape_html(&letter),
        escape_html(name)
    )
}

/// Halaman beranda: pencarian + pintasan bookmark dan situs populer.
pub fn home(bookmarks: &[(String, String)]) -> String {
    let mut tiles = String::new();
    for (url, title) in bookmarks.iter().take(12) {
        let name = if title.is_empty() { host_of(url) } else { title.clone() };
        tiles.push_str(&tile(url, &name));
    }
    if tiles.is_empty() {
        for (url, name) in [
            ("https://www.google.com", "Google"),
            ("https://www.youtube.com", "YouTube"),
            ("https://www.wikipedia.org", "Wikipedia"),
            ("https://github.com", "GitHub"),
            ("https://mail.google.com", "Gmail"),
            ("https://www.google.com/maps", "Maps"),
        ] {
            tiles.push_str(&tile(url, name));
        }
    }
    shell(
        "Tab baru",
        &format!(
            "<div class=\"logo\">K</div><h1>Keen Browser</h1>\
             <p class=\"sub\">Ringan, cepat, tanpa beban tambahan.</p>\
             <form class=\"cari\" action=\"https://www.google.com/search\" method=\"get\">\
             <input name=\"q\" placeholder=\"Cari di Google\" autofocus>\
             <button type=\"submit\">Cari</button></form>\
             <div class=\"grid\">{tiles}</div>"
        ),
    )
}

/// Halaman riwayat: daftar kunjungan terakhir, terbaru di atas.
/// Setiap entri: (waktu teks, url, judul).
pub fn history(entries: &[(String, String, String)]) -> String {
    let mut rows = String::new();
    for (when, url, title) in entries.iter().rev().take(300) {
        let name = if title.is_empty() { host_of(url) } else { title.clone() };
        rows.push_str(&format!(
            "<div class=\"row\"><div class=\"info\">\
             <a class=\"judul\" href=\"{u}\">{n}</a><div class=\"url\">{u}</div></div>\
             <span class=\"waktu\" data-ts=\"{w}\"></span></div>",
            u = escape_html(url),
            n = escape_html(&name),
            w = escape_html(when)
        ));
    }
    let body = if rows.is_empty() {
        "<h1>Riwayat</h1><p class=\"sub\">Halaman yang Ayah kunjungi akan tampil di sini.</p>\
         <div class=\"kosong\">Belum ada riwayat.</div>"
            .to_string()
    } else {
        format!(
            "<h1>Riwayat</h1><p class=\"sub\">{} kunjungan terakhir.</p>\
             <p class=\"aksi\"><a href=\"keen://clear-history\">Hapus semua riwayat</a></p>\
             <div class=\"list\">{rows}</div>\
             <script>document.querySelectorAll('.waktu').forEach(el=>{{\
             const t=parseInt(el.dataset.ts,10);\
             if(t)el.textContent=new Date(t*1000).toLocaleString('id-ID',\
             {{day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'}});}});</script>",
            entries.len().min(300)
        )
    };
    shell("Riwayat", &body)
}

/// Halaman bookmark: daftar bookmark dengan tombol hapus per baris.
pub fn bookmarks(list: &[(String, String)]) -> String {
    let mut rows = String::new();
    for (url, title) in list {
        let name = if title.is_empty() { host_of(url) } else { title.clone() };
        rows.push_str(&format!(
            "<div class=\"row\"><div class=\"info\">\
             <a class=\"judul\" href=\"{u}\">{n}</a><div class=\"url\">{u}</div></div>\
             <a class=\"hapus\" href=\"keen://remove-bookmark?u={enc}\">Hapus</a></div>",
            u = escape_html(url),
            n = escape_html(&name),
            enc = encode_component(url)
        ));
    }
    let body = if rows.is_empty() {
        "<h1>Bookmark</h1><p class=\"sub\">Tekan bintang atau Ctrl+D untuk menyimpan halaman.</p>\
         <div class=\"kosong\">Belum ada bookmark.</div>"
            .to_string()
    } else {
        format!(
            "<h1>Bookmark</h1><p class=\"sub\">{} bookmark tersimpan.</p>\
             <div class=\"list\">{rows}</div>",
            list.len()
        )
    };
    shell("Bookmark", &body)
}

/// Halaman tentang: versi, mesin, lokasi data, dan daftar pintasan.
pub fn about(version: &str, data_dir: &str) -> String {
    shell(
        "Tentang Keen Browser",
        &format!(
            "<div class=\"logo\">K</div><h1>Keen Browser {}</h1>\
             <p class=\"sub\">Browser Windows berbahasa Rust, dibuat seringan mungkin \
             tanpa menghilangkan fungsi browser.</p>\
             <table>\
             <tr><td>Mesin web</td><td>Microsoft Edge WebView2 (Chromium) — sudah ada \
             di Windows 10/11, tidak dibundel ulang</td></tr>\
             <tr><td>Ukuran</td><td>Satu berkas .exe beberapa MB; tidak ada layanan \
             latar, telemetri, atau iklan</td></tr>\
             <tr><td>Data</td><td>{}</td></tr>\
             </table>\
             <h1 style=\"margin-top:36px;font-size:19px\">Pintasan keyboard</h1>\
             <table>\
             <tr><td><kbd>Ctrl+T</kbd> / <kbd>Ctrl+W</kbd></td><td>Tab baru / tutup tab</td></tr>\
             <tr><td><kbd>Ctrl+Shift+T</kbd></td><td>Buka lagi tab tertutup</td></tr>\
             <tr><td><kbd>Ctrl+Shift+N</kbd></td><td>Tab privat</td></tr>\
             <tr><td><kbd>Ctrl+L</kbd></td><td>Fokus address bar</td></tr>\
             <tr><td><kbd>Ctrl+Tab</kbd> / <kbd>Ctrl+1..9</kbd></td><td>Pindah tab</td></tr>\
             <tr><td><kbd>Alt+Kiri/Kanan</kbd></td><td>Kembali / maju</td></tr>\
             <tr><td><kbd>Ctrl+R</kbd> / <kbd>F5</kbd></td><td>Muat ulang</td></tr>\
             <tr><td><kbd>Ctrl+F</kbd></td><td>Cari di halaman</td></tr>\
             <tr><td><kbd>Ctrl+D</kbd></td><td>Bookmark</td></tr>\
             <tr><td><kbd>Ctrl+H</kbd> / <kbd>Ctrl+J</kbd></td><td>Riwayat / folder unduhan</td></tr>\
             <tr><td><kbd>Ctrl++</kbd> <kbd>Ctrl+-</kbd> <kbd>Ctrl+0</kbd></td><td>Zoom</td></tr>\
             <tr><td><kbd>Ctrl+P</kbd> / <kbd>Ctrl+U</kbd></td><td>Cetak / sumber halaman</td></tr>\
             <tr><td><kbd>F11</kbd> / <kbd>F12</kbd></td><td>Layar penuh / alat pengembang</td></tr>\
             </table>",
            escape_html(version),
            escape_html(data_dir)
        ),
    )
}

/// Halaman akun Google: status login, sinkron, dan brankas password.
/// @param email email Google yang login, kosong bila belum.
/// @param has_client true bila OAuth client ID sudah diisi.
/// @param vault_count jumlah password tersimpan di brankas.
/// @param last_sync teks waktu sinkron terakhir.
/// @return HTML halaman akun.
pub fn account(email: &str, has_client: bool, vault_count: usize, last_sync: &str) -> String {
    let status = if email.is_empty() {
        "<p class=\"sub\">Belum login. Login Google menyinkronkan riwayat, \
         bookmark, dan brankas password ke folder tersembunyi aplikasi di \
         Google Drive Ayah.</p>"
            .to_string()
    } else {
        format!(
            "<p class=\"sub\">Login sebagai <b>{}</b> — sinkron terakhir: {}</p>",
            escape_html(email),
            escape_html(if last_sync.is_empty() { "belum pernah" } else { last_sync })
        )
    };
    let client_note = if has_client {
        "OAuth client sudah diisi."
    } else {
        "Isi dulu OAuth client ID + secret (tipe Desktop app) dari Google \
         Cloud Console — project rclone Ayah yang sama bisa dipakai."
    };
    let body = format!(
        "<div class=\"logo\">K</div><h1>Akun Google &amp; Sinkron</h1>{status}\
         <div class=\"list\" style=\"padding:18px\">\
         <p style=\"margin:0 0 12px;font-size:14px\">{client_note}</p>\
         <p style=\"display:flex;gap:8px;margin:0 0 10px\">\
         <input id=\"cid\" placeholder=\"OAuth client ID\" style=\"flex:1;height:40px;\
         padding:0 12px;border-radius:9px;border:1px solid var(--border);\
         background:var(--bg);color:var(--text)\">\
         <input id=\"csecret\" type=\"password\" placeholder=\"Client secret\" \
         style=\"flex:1;height:40px;padding:0 12px;border-radius:9px;\
         border:1px solid var(--border);background:var(--bg);color:var(--text)\">\
         <button onclick=\"simpanClient()\" style=\"height:40px;padding:0 16px;border:0;\
         border-radius:9px;background:var(--accent);color:#fff;font-weight:600;\
         cursor:pointer\">Simpan</button></p>\
         <p style=\"display:flex;gap:8px;margin:0\">\
         <input id=\"pass\" type=\"password\" placeholder=\"Kata sandi sinkron brankas\" \
         style=\"flex:1;height:40px;padding:0 12px;border-radius:9px;\
         border:1px solid var(--border);background:var(--bg);color:var(--text)\">\
         <button onclick=\"simpanPass()\" style=\"height:40px;padding:0 16px;border:0;\
         border-radius:9px;background:var(--accent);color:#fff;font-weight:600;\
         cursor:pointer\">Simpan kata sandi</button></p>\
         <p style=\"font-size:12.5px;color:var(--muted);margin:10px 0 0\">Kata sandi \
         sinkron mengenkripsi brankas password sebelum naik ke Drive; tanpa kata \
         sandi yang sama di komputer lain, brankas tidak bisa dibuka. Jangan lupa.</p>\
         </div>\
         <p style=\"display:flex;gap:10px;margin:20px 0\">\
         <a href=\"keen://account-login\" style=\"padding:11px 20px;border-radius:10px;\
         background:var(--accent);color:#fff;text-decoration:none;font-weight:600\">\
         Login Google</a>\
         <a href=\"keen://account-sync\" style=\"padding:11px 20px;border-radius:10px;\
         border:1px solid var(--border);color:var(--text);text-decoration:none;\
         font-weight:600\">Sinkron sekarang</a>\
         <a href=\"keen://account-logout\" style=\"padding:11px 20px;border-radius:10px;\
         border:1px solid var(--border);color:#d92d20;text-decoration:none;\
         font-weight:600\">Keluar</a></p>\
         <table><tr><td>Brankas password</td><td>{vault_count} tersimpan, \
         terenkripsi DPAPI Windows di komputer ini</td></tr>\
         <tr><td>Autofill</td><td>Formulir login situs HTTPS diisi otomatis; \
         password baru ditawarkan untuk disimpan</td></tr></table>\
         <script>\
         function simpanClient(){{location.href='keen://account-save-client?id='+\
         encodeURIComponent(document.getElementById('cid').value)+'&secret='+\
         encodeURIComponent(document.getElementById('csecret').value);}}\
         function simpanPass(){{location.href='keen://account-save-passphrase?p='+\
         encodeURIComponent(document.getElementById('pass').value);}}\
         </script>"
    );
    shell("Akun Google & Sinkron", &body)
}
