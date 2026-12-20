//! Keen Browser — browser Windows berbahasa Rust, seringan mungkin.
//!
//! Kunci ringannya: mesin web tidak dibundel. Keen memakai Microsoft Edge
//! WebView2 (Chromium) yang sudah ada di Windows 10/11, jadi .exe hanya
//! berisi antarmuka tab/toolbar dan logika browser. Tab latar diturunkan
//! target memorinya, tab hasil pemulihan sesi dimuat malas (lazy), dan
//! tidak ada layanan latar/telemetri.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod pages;
mod util;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{ElementState, Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::keyboard::{Key, ModifiersState};
use tao::window::{Fullscreen, Icon, Window, WindowBuilder};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

#[cfg(windows)]
use wry::{MemoryUsageLevel, WebViewBuilderExtWindows, WebViewExtWindows};

use util::{decode_component, escape_json, escape_tsv, host_of, normalize_input, unescape_tsv};

/// Versi aplikasi, mengikuti Cargo.toml.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Tinggi awal chrome (tab + toolbar) dalam piksel logis.
const CHROME_H: f64 = 88.0;
/// Lebar panel menu melayang dalam piksel logis.
const MENU_W: f64 = 300.0;
/// Tinggi panel menu melayang (16 item) dalam piksel logis.
const MENU_H: f64 = 572.0;
/// Argumen mesin WebView2 hemat RAM: tanpa renderer cadangan, tanpa
/// back/forward cache, cache cakram dibatasi. Dua fitur pertama bawaan wry
/// (menu mini + SmartScreen) tetap dipertahankan.
#[cfg(windows)]
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,SpareRendererForSitePerProcess,BackForwardCache --disk-cache-size=67108864 --media-cache-size=33554432";

/// Peristiwa dari webview (chrome/halaman) ke loop utama.
enum UserEvent {
    /// Pesan IPC dari chrome (toolbar/tab).
    Chrome(String),
    /// Pesan IPC terverifikasi token dari halaman web.
    Page(u64, String),
    /// Judul dokumen tab berubah.
    Title(u64, String),
    /// Navigasi utama tab dimulai (URL tujuan).
    Navigating(u64, String),
    /// Halaman selesai dimuat.
    Loaded(u64, String),
    /// Permintaan jendela/tab baru dari halaman.
    NewWindow(String),
    /// Aksi internal keen:// dari halaman internal.
    Internal(u64, String),
    /// Skema eksternal (mailto:, tel:, dll) untuk dibuka aplikasi lain.
    External(String),
    /// Unduhan dimulai (nama berkas).
    DownloadStarted(String),
    /// Unduhan selesai (nama berkas, berhasil).
    DownloadDone(String, bool),
    /// Kecepatan internet perangkat (byte/detik): unduh, unggah.
    Speed(u32, u32),
    /// Buka URL di tab baru (halaman otorisasi Google).
    OpenUrl(String),
    /// Login Google berhasil: email dan refresh token.
    GoogleLoggedIn(String, String),
    /// Login Google gagal dengan pesan.
    GoogleLoginFailed(String),
    /// Data sinkron hasil gabungan dari Drive siap diterapkan.
    SyncMerged(SyncData),
    /// Unggah sinkron selesai: berhasil dan pesan.
    SyncUploaded(bool, String),
}

/// Satu tab browser; webview dibuat malas saat tab pertama diaktifkan.
struct Tab {
    id: u64,
    view: Option<WebView>,
    title: String,
    url: String,
    favicon: String,
    loading: bool,
    zoom: f64,
    incognito: bool,
    /// Renderer ditidurkan (TrySuspend) karena tab di latar.
    suspended: bool,
}

/// Seluruh keadaan browser.
struct App {
    window: Window,
    chrome: Option<WebView>,
    /// Panel menu melayang di atas halaman, dibuat malas saat pertama dibuka.
    menu: Option<WebView>,
    menu_open: bool,
    context: WebContext,
    proxy: EventLoopProxy<UserEvent>,
    token: String,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    chrome_h: f64,
    bookmarks: Vec<(String, String)>,
    /// Riwayat: (detik unix sebagai teks, url, judul).
    history: Vec<(String, String, String)>,
    data_dir: PathBuf,
    downloads_dir: PathBuf,
    show_bookmarks: bool,
    closed: Vec<String>,
    fullscreen: bool,
    /// Diminta keluar lewat tombol tutup title bar.
    should_exit: bool,
    modifiers: ModifiersState,
    /// URL terkini tiap tab, dibaca handler navigasi untuk validasi keen://.
    shared_urls: Arc<Mutex<HashMap<u64, String>>>,
    /// Brankas password autofill.
    creds: Vec<account::Cred>,
    /// Kredensial yang baru ditangkap, menunggu persetujuan simpan.
    pending_cred: Option<account::Cred>,
    /// Email Google yang login, kosong bila belum.
    account_email: String,
    /// OAuth client ID desktop milik pengguna.
    google_client_id: String,
    /// OAuth client secret desktop milik pengguna.
    google_client_secret: String,
    /// Refresh token Google tersimpan.
    google_refresh: String,
    /// Kata sandi sinkron brankas.
    sync_passphrase: String,
    /// Teks waktu sinkron terakhir.
    last_sync: String,
}

/// Data hasil gabungan sinkron Drive yang diterapkan ke aplikasi.
struct SyncData {
    history: Vec<(String, String, String)>,
    bookmarks: Vec<(String, String)>,
    creds: Vec<account::Cred>,
    vault_ok: bool,
}

/// Folder data aplikasi: %APPDATA%\KeenBrowser (cadangan: folder exe).
fn data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata).join("KeenBrowser");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home).join(".keen-browser");
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("KeenBrowserData")))
        .unwrap_or_else(|| PathBuf::from("KeenBrowserData"))
}

/// Folder unduhan pengguna: %USERPROFILE%\Downloads.
fn downloads_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.is_empty() {
            return PathBuf::from(profile).join("Downloads");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Downloads");
    }
    PathBuf::from("Downloads")
}

/// Token acak per proses untuk memverifikasi pesan dari halaman web,
/// agar situs tidak bisa memalsukan perintah browser lewat window.ipc.
fn make_token() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut x = now ^ ((std::process::id() as u128) << 64) ^ 0x9e3779b97f4a7c15u128;
    // xorshift sederhana; cukup untuk token sesi lokal.
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    format!("{x:032x}")
}

/// Ikon jendela 64x64: kotak biru membulat dengan huruf K putih.
fn window_icon() -> Option<Icon> {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            // Sudut membulat radius 14.
            let (cx, cy) = (x as i32, y as i32);
            let corner = [(14, 14), (49, 14), (14, 49), (49, 49)]
                .iter()
                .any(|&(px, py)| {
                    let in_corner = (cx < 14 || cx > 49) && (cy < 14 || cy > 49);
                    in_corner && (cx - px).pow(2) + (cy - py).pow(2) > 14 * 14
                });
            if corner {
                continue;
            }
            // Huruf K: batang vertikal + dua diagonal.
            let stem = (18..=25).contains(&cx) && (14..=49).contains(&cy);
            let diag_up = (26..=44).contains(&cx) && (cy - (57 - cx)).abs() <= 4;
            let diag_down = (26..=43).contains(&cx) && (cy - (cx + 6)).abs() <= 4;
            let i = ((y * size + x) * 4) as usize;
            if stem || diag_up || diag_down {
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            } else {
                rgba[i..i + 4].copy_from_slice(&[46, 107, 255, 255]);
            }
        }
    }
    Icon::from_rgba(rgba, size, size).ok()
}

/// Tampilkan kotak pesan Windows (dipakai bila WebView2 tidak tersedia).
#[cfg(windows)]
fn message_box(title: &str, text: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        MessageBoxW(0, wide(text).as_ptr(), wide(title).as_ptr(), 0x10);
    }
}

/// Cadangan kotak pesan di luar Windows.
#[cfg(not(windows))]
fn message_box(title: &str, text: &str) {
    eprintln!("{title}: {text}");
}

/// Buka URL/folder dengan aplikasi bawaan sistem (mailto:, folder unduhan).
fn shell_open(target: &str) -> bool {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                op: *const u16,
                file: *const u16,
                params: *const u16,
                dir: *const u16,
                show: i32,
            ) -> isize;
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let result = unsafe {
            ShellExecuteW(
                0,
                wide("open").as_ptr(),
                wide(target).as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        result > 32
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .is_ok()
    }
}

/// Skrip yang disisipkan ke setiap halaman: pintasan keyboard browser,
/// pelacakan URL SPA, dan laporan favicon. Token hanya ada di closure ini,
/// tidak bisa dibaca JavaScript halaman.
fn page_script(token: &str) -> String {
    format!(
        r#"(() => {{
  if (window.top !== window) return;
  const T = "{token}";
  const send = a => {{ try {{ window.ipc.postMessage("key\t" + T + "\t" + a); }} catch (e) {{}} }};
  addEventListener("keydown", e => {{
    const k = (e.key || "").toLowerCase();
    const ctrl = e.ctrlKey || e.metaKey;
    let a = null;
    if (e.key === "F5") a = "reload";
    else if (e.key === "F11") a = "fullscreen";
    else if (e.key === "F12") a = "devtools";
    else if (e.key === "Escape" && window.__keenFullscreen) a = "escape";
    else if (e.altKey && e.key === "ArrowLeft") a = "back";
    else if (e.altKey && e.key === "ArrowRight") a = "forward";
    else if (e.altKey && k === "d") a = "focus-address";
    else if (ctrl && k === "tab") a = e.shiftKey ? "prev-tab" : "next-tab";
    else if (ctrl && e.shiftKey && k === "t") a = "reopen-closed";
    else if (ctrl && e.shiftKey && k === "n") a = "new-private-tab";
    else if (ctrl && e.shiftKey && (k === "i" || k === "j")) a = "devtools";
    else if (ctrl && /^[1-9]$/.test(k)) a = "tab-index\t" + k;
    else if (ctrl) a = {{t:"new-tab",w:"close-active",l:"focus-address",
      r:"reload",f:"find-open",d:"bookmark-toggle",h:"history",j:"downloads",
      p:"print",u:"view-source",n:"new-tab","=":"zoom-in","+":"zoom-in",
      "-":"zoom-out","0":"zoom-reset"}}[k] || null;
    if (a) {{ e.preventDefault(); e.stopPropagation(); send(a); }}
  }}, true);
  let last = location.href;
  const report = () => {{
    if (location.href !== last) {{ last = location.href; send("url\t" + last); }}
  }};
  for (const m of ["pushState", "replaceState"]) {{
    const orig = history[m];
    history[m] = function () {{ const r = orig.apply(this, arguments); report(); return r; }};
  }}
  addEventListener("mousedown", () => send("page-mousedown"), true);
  addEventListener("submit", e => {{
    try {{
      const form = e.target;
      const pw = form.querySelector('input[type="password"]');
      if (!pw || !pw.value) return;
      const inputs = [...form.querySelectorAll("input")];
      const user = inputs.slice(0, inputs.indexOf(pw)).reverse()
        .find(i => ["text","email","tel",""].includes(i.type) && i.value);
      send("cred-capture\t" + encodeURIComponent(location.origin) + "\t" +
        encodeURIComponent(user ? user.value : "") + "\t" +
        encodeURIComponent(pw.value));
    }} catch (err) {{}}
  }}, true);
  addEventListener("popstate", report);
  addEventListener("hashchange", report);
  setInterval(report, 2000);
  const favicon = () => {{
    const l = document.querySelector('link[rel~="icon"]');
    if (l && l.href) send("favicon\t" + l.href);
  }};
  addEventListener("load", favicon);
  favicon();
}})();"#
    )
}

/// Judul awal tab dari URL sebelum judul dokumen tiba.
fn title_for(url: &str) -> String {
    match url {
        "keen://home" => "Tab baru".to_string(),
        "keen://history" => "Riwayat".to_string(),
        "keen://bookmarks" => "Bookmark".to_string(),
        "keen://about" => "Tentang Keen Browser".to_string(),
        "keen://account" => "Akun Google & Sinkron".to_string(),
        _ => {
            let host = host_of(url);
            if host.is_empty() {
                "Tab baru".to_string()
            } else {
                host
            }
        }
    }
}

/// Apakah URL adalah halaman internal keen://.
fn is_internal(url: &str) -> bool {
    url.starts_with("keen://")
}

/// Favicon tebakan dari akar situs, diganti laporan halaman bila ada.
fn guess_favicon(url: &str) -> String {
    if let Some((scheme, rest)) = url.split_once("://") {
        if scheme == "http" || scheme == "https" {
            let host = rest.split(['/', '?', '#']).next().unwrap_or("");
            if !host.is_empty() {
                return format!("{scheme}://{host}/favicon.ico");
            }
        }
    }
    String::new()
}

impl App {
    /// Ukuran logis area jendela.
    fn logical_size(&self) -> (f64, f64) {
        let size = self.window.inner_size();
        let scale = self.window.scale_factor();
        (size.width as f64 / scale, size.height as f64 / scale)
    }

    /// Batas area halaman (di bawah chrome, atau penuh saat layar penuh).
    fn page_bounds(&self) -> Rect {
        let (w, h) = self.logical_size();
        let top = if self.fullscreen { 0.0 } else { self.chrome_h };
        Rect {
            position: LogicalPosition::new(0.0, top).into(),
            size: LogicalSize::new(w.max(1.0), (h - top).max(1.0)).into(),
        }
    }

    /// Atur ulang posisi chrome dan tab aktif; tab latar disembunyikan
    /// dan renderer-nya ditidurkan agar RAM hemat.
    fn layout(&mut self) {
        let (w, _) = self.logical_size();
        if let Some(chrome) = &self.chrome {
            let _ = chrome.set_visible(!self.fullscreen);
            let _ = chrome.set_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(w.max(1.0), self.chrome_h).into(),
            });
        }
        if self.menu_open {
            if let Some(menu) = &self.menu {
                let _ = menu.set_bounds(self.menu_bounds());
            }
        }
        let bounds = self.page_bounds();
        for i in 0..self.tabs.len() {
            let is_active = i == self.active;
            if self.tabs[i].view.is_none() {
                continue;
            }
            if is_active {
                if self.tabs[i].suspended {
                    resume_view(self.tabs[i].view.as_ref().unwrap());
                    self.tabs[i].suspended = false;
                }
            } else if !self.tabs[i].suspended && !self.tabs[i].loading {
                suspend_view(self.tabs[i].view.as_ref().unwrap());
                self.tabs[i].suspended = true;
            }
            let view = self.tabs[i].view.as_ref().unwrap();
            let _ = view.set_visible(is_active);
            if is_active {
                let _ = view.set_bounds(bounds);
            }
        }
    }

    /// Batas panel menu melayang: kanan atas, tepat di bawah chrome,
    /// menimpa halaman tanpa mendorongnya.
    fn menu_bounds(&self) -> Rect {
        let (w, h) = self.logical_size();
        let y = self.chrome_h + 4.0;
        Rect {
            position: LogicalPosition::new((w - MENU_W - 6.0).max(0.0), y).into(),
            size: LogicalSize::new(
                MENU_W.min(w.max(1.0)),
                MENU_H.min((h - y - 8.0).max(120.0)),
            )
            .into(),
        }
    }

    /// Buka/tutup panel menu melayang; webview-nya dibuat saat pertama dibuka.
    /// @param open true untuk membuka, false untuk menutup.
    /// @param refocus true bila fokus dikembalikan ke halaman sesudah menutup.
    fn set_menu(&mut self, open: bool, refocus: bool) {
        if open && self.menu.is_none() {
            let proxy = self.proxy.clone();
            let bounds = self.menu_bounds();
            let builder = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_bounds(bounds)
                .with_html(include_str!("menu.html"))
                .with_ipc_handler(move |req| {
                    let _ = proxy.send_event(UserEvent::Chrome(req.body().clone()));
                });
            #[cfg(windows)]
            let builder = builder
                .with_browser_accelerator_keys(false)
                .with_additional_browser_args(BROWSER_ARGS);
            match builder.build_as_child(&self.window) {
                Ok(menu) => self.menu = Some(menu),
                Err(_) => return,
            }
        }
        self.menu_open = open;
        if open {
            if let Some(menu) = &self.menu {
                let _ = menu.set_visible(true);
                let _ = menu.set_bounds(self.menu_bounds());
                let _ = menu.focus();
            }
        } else {
            // Panel dihancurkan agar RAM-nya kembali; dibuat lagi saat dibuka.
            self.menu = None;
        }
        if !open && refocus {
            self.focus_page();
        }
    }

    /// Kirim state terbaru ke chrome untuk digambar ulang.
    fn push_state(&self, force_url: bool) {
        let Some(chrome) = &self.chrome else { return };
        let mut tabs = String::from("[");
        for (i, tab) in self.tabs.iter().enumerate() {
            if i > 0 {
                tabs.push(',');
            }
            tabs.push_str(&format!(
                "{{\"id\":{},\"title\":{},\"url\":{},\"favicon\":{},\"loading\":{},\"incognito\":{}}}",
                tab.id,
                escape_json(&tab.title),
                escape_json(&tab.url),
                escape_json(&tab.favicon),
                tab.loading,
                tab.incognito
            ));
        }
        tabs.push(']');
        let mut bookmarks = String::from("[");
        for (i, (url, title)) in self.bookmarks.iter().enumerate() {
            if i > 0 {
                bookmarks.push(',');
            }
            bookmarks.push_str(&format!("[{},{}]", escape_json(url), escape_json(title)));
        }
        bookmarks.push(']');
        let active = self.tabs.get(self.active);
        let (url, loading, zoom) = active
            .map(|t| (t.url.as_str(), t.loading, t.zoom))
            .unwrap_or(("", false, 1.0));
        let bookmarked = self.bookmarks.iter().any(|(u, _)| u == url);
        let script = format!(
            "window.__setState && window.__setState({{\"tabs\":{tabs},\"active\":{},\
             \"url\":{},\"loading\":{loading},\"bookmarked\":{bookmarked},\"zoom\":{zoom},\
             \"bookmarks\":{bookmarks},\"showBookmarks\":{}}},{force_url})",
            self.active,
            escape_json(url),
            self.show_bookmarks
        );
        let _ = chrome.evaluate_script(&script);
    }

    /// Tampilkan toast di chrome, boleh dengan satu tombol aksi.
    fn toast(&self, message: &str, action_label: Option<&str>, action: Option<&str>) {
        if let Some(chrome) = &self.chrome {
            let script = format!(
                "window.__toast && window.__toast({},{},{})",
                escape_json(message),
                action_label.map(escape_json).unwrap_or_else(|| "null".into()),
                action.map(escape_json).unwrap_or_else(|| "null".into())
            );
            let _ = chrome.evaluate_script(&script);
        }
    }

    /// Simpan bookmark ke berkas TSV di folder data.
    fn save_bookmarks(&self) {
        let mut out = String::new();
        for (url, title) in &self.bookmarks {
            out.push_str(&format!("{}\t{}\n", escape_tsv(url), escape_tsv(title)));
        }
        let _ = std::fs::write(self.data_dir.join("bookmarks.tsv"), out);
    }

    /// Simpan riwayat ke berkas TSV di folder data.
    fn save_history(&self) {
        let mut out = String::new();
        for (when, url, title) in &self.history {
            out.push_str(&format!(
                "{}\t{}\t{}\n",
                escape_tsv(when),
                escape_tsv(url),
                escape_tsv(title)
            ));
        }
        let _ = std::fs::write(self.data_dir.join("history.tsv"), out);
    }

    /// Simpan sesi (tab terbuka non-privat) untuk dipulihkan saat dibuka lagi.
    fn save_session(&self) {
        let mut urls: Vec<&str> = Vec::new();
        let mut active = 0usize;
        for (i, tab) in self.tabs.iter().enumerate() {
            if tab.incognito {
                continue;
            }
            if i == self.active {
                active = urls.len();
            }
            urls.push(&tab.url);
        }
        let mut out = format!("{active}\n");
        for url in urls {
            out.push_str(&escape_tsv(url));
            out.push('\n');
        }
        let _ = std::fs::write(self.data_dir.join("session.tsv"), out);
    }

    /// Simpan pengaturan sederhana (bar bookmark tampil/tidak).
    fn save_settings(&self) {
        let _ = std::fs::write(
            self.data_dir.join("settings.txt"),
            format!("show_bookmarks={}\n", if self.show_bookmarks { 1 } else { 0 }),
        );
    }


    /// Muat data akun dari berkas terenkripsi DPAPI.
    fn load_account(&mut self) {
        let Ok(blob) = std::fs::read(self.data_dir.join("account.bin")) else {
            return;
        };
        let Some(plain) = account::dpapi_unprotect(&blob) else {
            return;
        };
        for line in String::from_utf8_lossy(&plain).lines() {
            if let Some((k, v)) = line.split_once('\t') {
                let v = unescape_tsv(v);
                match k {
                    "email" => self.account_email = v,
                    "client_id" => self.google_client_id = v,
                    "client_secret" => self.google_client_secret = v,
                    "refresh" => self.google_refresh = v,
                    "passphrase" => self.sync_passphrase = v,
                    "last_sync" => self.last_sync = v,
                    _ => {}
                }
            }
        }
    }

    /// Simpan data akun terenkripsi DPAPI.
    fn save_account(&self) {
        let text = format!(
            "email\t{}\nclient_id\t{}\nclient_secret\t{}\nrefresh\t{}\npassphrase\t{}\nlast_sync\t{}\n",
            escape_tsv(&self.account_email),
            escape_tsv(&self.google_client_id),
            escape_tsv(&self.google_client_secret),
            escape_tsv(&self.google_refresh),
            escape_tsv(&self.sync_passphrase),
            escape_tsv(&self.last_sync),
        );
        if let Some(blob) = account::dpapi_protect(text.as_bytes()) {
            let _ = std::fs::write(self.data_dir.join("account.bin"), blob);
        }
    }

    /// Muat brankas password dari berkas terenkripsi DPAPI.
    fn load_vault(&mut self) {
        let Ok(blob) = std::fs::read(self.data_dir.join("vault.bin")) else {
            return;
        };
        let Some(plain) = account::dpapi_unprotect(&blob) else {
            return;
        };
        self.creds = parse_creds(&String::from_utf8_lossy(&plain));
    }

    /// Simpan brankas password terenkripsi DPAPI.
    fn save_vault(&self) {
        let text = serialize_creds(&self.creds);
        if let Some(blob) = account::dpapi_protect(text.as_bytes()) {
            let _ = std::fs::write(self.data_dir.join("vault.bin"), blob);
        }
    }

    /// Mulai login Google di utas terpisah; halaman otorisasi dibuka di tab.
    fn start_google_login(&mut self) {
        if self.google_client_id.is_empty() || self.google_client_secret.is_empty() {
            self.toast("Isi OAuth client ID + secret dulu di halaman akun.", None, None);
            return;
        }
        let (id, secret, proxy) = (
            self.google_client_id.clone(),
            self.google_client_secret.clone(),
            self.proxy.clone(),
        );
        self.toast("Membuka login Google…", None, None);
        std::thread::spawn(move || {
            let p = proxy.clone();
            match account::google_login(&id, &secret, move |url| {
                let _ = p.send_event(UserEvent::OpenUrl(url));
            }) {
                Ok(login) => {
                    let _ = proxy.send_event(UserEvent::GoogleLoggedIn(
                        login.email,
                        login.refresh_token,
                    ));
                }
                Err(msg) => {
                    let _ = proxy.send_event(UserEvent::GoogleLoginFailed(msg));
                }
            }
        });
    }

    /// Mulai sinkron Drive: unduh, gabungkan, lalu unggah hasil gabungan.
    fn start_sync(&mut self) {
        if self.account_email.is_empty() || self.google_refresh.is_empty() {
            self.toast("Login Google dulu untuk sinkron.", None, None);
            return;
        }
        let (id, secret, refresh, proxy) = (
            self.google_client_id.clone(),
            self.google_client_secret.clone(),
            self.google_refresh.clone(),
            self.proxy.clone(),
        );
        let local = SyncData {
            history: self.history.clone(),
            bookmarks: self.bookmarks.clone(),
            creds: self.creds.clone(),
            vault_ok: true,
        };
        let passphrase = self.sync_passphrase.clone();
        self.toast("Menyinkronkan ke Google Drive…", None, None);
        std::thread::spawn(move || {
            let Some(access) = account::google_refresh(&id, &secret, &refresh) else {
                let _ = proxy.send_event(UserEvent::SyncUploaded(
                    false,
                    "Token Google tidak bisa disegarkan, login ulang.".into(),
                ));
                return;
            };
            let remote = account::drive_find(&access)
                .and_then(|fid| account::drive_download(&access, &fid))
                .unwrap_or_default();
            let merged = merge_sync(local, &remote, &passphrase);
            let _ = proxy.send_event(UserEvent::SyncMerged(merged));
        });
    }

    /// Terapkan hasil gabungan sinkron lalu unggah kembali ke Drive.
    /// @param data data gabungan dari utas sinkron.
    fn apply_sync(&mut self, data: SyncData) {
        self.history = data.history;
        self.bookmarks = data.bookmarks;
        self.creds = data.creds;
        self.save_history();
        self.save_bookmarks();
        self.save_vault();
        self.push_state(true);
        let json = build_sync_json(
            &self.history,
            &self.bookmarks,
            &self.creds,
            &self.sync_passphrase,
        );
        let (id, secret, refresh, proxy) = (
            self.google_client_id.clone(),
            self.google_client_secret.clone(),
            self.google_refresh.clone(),
            self.proxy.clone(),
        );
        let vault_note = if data.vault_ok {
            String::new()
        } else {
            " Brankas jauh tidak dibuka (kata sandi sinkron beda/kosong).".into()
        };
        std::thread::spawn(move || {
            let ok = account::google_refresh(&id, &secret, &refresh)
                .map(|access| {
                    let existing = account::drive_find(&access);
                    account::drive_upload(&access, existing.as_deref(), &json)
                })
                .unwrap_or(false);
            let msg = if ok {
                format!("Sinkron selesai.{vault_note}")
            } else {
                "Unggah sinkron ke Drive gagal.".into()
            };
            let _ = proxy.send_event(UserEvent::SyncUploaded(ok, msg));
        });
    }


    /// Isi formulir login tab dengan kredensial brankas yang cocok origin-nya.
    /// @param idx indeks tab yang selesai dimuat.
    fn autofill(&self, idx: usize) {
        let url = &self.tabs[idx].url;
        let Some(origin) = origin_of(url) else {
            return;
        };
        let Some(cred) = self.creds.iter().find(|c| c.origin == origin) else {
            return;
        };
        let Some(view) = &self.tabs[idx].view else {
            return;
        };
        let script = format!(
            "(() => {{ const pw = document.querySelector('input[type=\"password\"]'); \
             if (!pw || pw.value) return; \
             const inputs = [...document.querySelectorAll('input')]; \
             const user = inputs.slice(0, inputs.indexOf(pw)).reverse() \
               .find(i => ['text','email','tel',''].includes(i.type)); \
             const set = (el, v) => {{ if (!el) return; \
               Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value') \
                 .set.call(el, v); \
               el.dispatchEvent(new Event('input', {{bubbles: true}})); \
               el.dispatchEvent(new Event('change', {{bubbles: true}})); }}; \
             set(user, {}); set(pw, {}); }})()",
            escape_json(&cred.username),
            escape_json(&cred.password)
        );
        let _ = view.evaluate_script(&script);
    }

    /// HTML halaman internal sesuai URL keen:// tab.
    fn internal_html(&self, url: &str) -> String {
        match url {
            "keen://history" => pages::history(&self.history),
            "keen://bookmarks" => pages::bookmarks(&self.bookmarks),
            "keen://about" => pages::about(VERSION, &self.data_dir.display().to_string()),
            "keen://account" => pages::account(
                &self.account_email,
                !self.google_client_id.is_empty(),
                self.creds.len(),
                &self.last_sync,
            ),
            _ => pages::home(&self.bookmarks),
        }
    }

    /// Buat webview untuk tab yang belum punya (lazy), lengkap dengan handler.
    fn ensure_view(&mut self, idx: usize) {
        if self.tabs[idx].view.is_some() {
            return;
        }
        let tab = &self.tabs[idx];
        let (id, url, incognito) = (tab.id, tab.url.clone(), tab.incognito);
        let html = if is_internal(&url) {
            Some(self.internal_html(&url))
        } else {
            None
        };
        let bounds = self.page_bounds();
        let visible = idx == self.active;
        let proxy = self.proxy.clone();
        let token = self.token.clone();
        let downloads = self.downloads_dir.clone();
        let shared = self.shared_urls.clone();

        let mut builder = if incognito {
            WebViewBuilder::new()
        } else {
            WebViewBuilder::new_with_web_context(&mut self.context)
        };
        builder = builder
            .with_bounds(bounds)
            .with_visible(visible)
            .with_devtools(true)
            .with_clipboard(true)
            .with_back_forward_navigation_gestures(true)
            .with_incognito(incognito)
            .with_initialization_script(page_script(&token));
        #[cfg(windows)]
        {
            // Pintasan browser ditangani skrip kita sendiri agar konsisten
            // (Ctrl+T/W/L/F/dll); menu klik kanan bawaan tetap aktif.
            builder = builder
                .with_browser_accelerator_keys(false)
                .with_additional_browser_args(BROWSER_ARGS);
        }
        if let Some(html) = html {
            builder = builder.with_html(html);
        } else {
            builder = builder.with_url(&url);
        }

        let p = proxy.clone();
        let ipc_token = token.clone();
        builder = builder.with_ipc_handler(move |req| {
            let body = req.body().clone();
            if let Some(rest) = body
                .strip_prefix("key\t")
                .and_then(|s| s.strip_prefix(&ipc_token))
                .and_then(|s| s.strip_prefix('\t'))
            {
                let _ = p.send_event(UserEvent::Page(id, rest.to_string()));
            }
        });

        let p = proxy.clone();
        builder = builder.with_document_title_changed_handler(move |title| {
            let _ = p.send_event(UserEvent::Title(id, title));
        });

        let p = proxy.clone();
        builder = builder.with_on_page_load_handler(move |event, url| {
            let ev = match event {
                PageLoadEvent::Started => UserEvent::Navigating(id, url),
                PageLoadEvent::Finished => UserEvent::Loaded(id, url),
            };
            let _ = p.send_event(ev);
        });

        let p = proxy.clone();
        builder = builder.with_navigation_handler(move |url| {
            if url.starts_with("keen://") {
                // Hanya halaman internal yang boleh memicu aksi keen://,
                // situs luar tidak bisa menghapus riwayat/bookmark.
                let from_internal = shared
                    .lock()
                    .map(|map| map.get(&id).map(|u| is_internal(u)).unwrap_or(false))
                    .unwrap_or(false);
                if from_internal {
                    let _ = p.send_event(UserEvent::Internal(id, url));
                }
                return false;
            }
            let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
            match scheme.as_str() {
                "http" | "https" | "file" | "about" | "blob" | "data" | "view-source"
                | "ws" | "wss" | "chrome" | "edge" | "devtools" => true,
                _ => {
                    let _ = p.send_event(UserEvent::External(url));
                    false
                }
            }
        });

        let p = proxy.clone();
        builder = builder.with_new_window_req_handler(move |url, features| {
            // Popup kecil (login/OAuth) dibuka sebagai jendela popup asli agar
            // window.opener tetap bekerja; tautan tab baru menjadi tab.
            let is_popup = features
                .size
                .map(|s| s.width > 0.0 && s.width < 1100.0 && s.height > 0.0 && s.height < 900.0)
                .unwrap_or(false);
            if is_popup && !url.is_empty() && url != "about:blank" {
                return NewWindowResponse::Allow;
            }
            let _ = p.send_event(UserEvent::NewWindow(url));
            NewWindowResponse::Deny
        });

        let p = proxy.clone();
        builder = builder.with_download_started_handler(move |_url, path| {
            let wanted = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "unduhan".to_string());
            let _ = std::fs::create_dir_all(&downloads);
            let existing: Vec<String> = std::fs::read_dir(&downloads)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            let name = util::unique_filename(&existing, &wanted);
            *path = downloads.join(&name);
            let _ = p.send_event(UserEvent::DownloadStarted(name));
            true
        });

        let p = proxy;
        builder = builder.with_download_completed_handler(move |_url, path, success| {
            let name = path
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "berkas".to_string());
            let _ = p.send_event(UserEvent::DownloadDone(name, success));
        });

        match builder.build_as_child(&self.window) {
            Ok(view) => {
                let zoom = self.tabs[idx].zoom;
                if (zoom - 1.0).abs() > f64::EPSILON {
                    let _ = view.zoom(zoom);
                }
                self.tabs[idx].view = Some(view);
            }
            Err(e) => {
                self.toast(
                    &format!("Gagal membuat tab: {e}. WebView2 Runtime mungkin belum terpasang."),
                    None,
                    None,
                );
            }
        }
    }

    /// Tambah tab baru; kembalikan indeksnya.
    fn add_tab(&mut self, url: &str, activate: bool, incognito: bool) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab {
            id,
            view: None,
            title: title_for(url),
            url: url.to_string(),
            favicon: guess_favicon(url),
            loading: false,
            zoom: 1.0,
            incognito,
            suspended: false,
        });
        if let Ok(mut map) = self.shared_urls.lock() {
            map.insert(id, url.to_string());
        }
        let idx = self.tabs.len() - 1;
        if activate {
            self.activate_tab(idx);
        } else {
            self.push_state(false);
            self.save_session();
        }
        idx
    }

    /// Aktifkan tab: buat webview bila perlu, atur fokus dan judul jendela.
    fn activate_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.active = idx;
        self.ensure_view(idx);
        self.layout();
        let tab = &self.tabs[idx];
        self.window
            .set_title(&format!("{} — Keen Browser", tab.title));
        self.push_state(true);
        self.save_session();
        if self.fullscreen {
            self.eval_active("window.__keenFullscreen = true");
        }
        if tab.url == "keen://home" && !self.fullscreen {
            self.focus_address();
        } else if let Some(view) = &self.tabs[idx].view {
            let _ = view.focus();
        }
    }

    /// Tutup tab; tab terakhir yang ditutup diganti beranda.
    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(idx);
        if let Ok(mut map) = self.shared_urls.lock() {
            map.remove(&tab.id);
        }
        if !tab.incognito && !is_internal(&tab.url) {
            self.closed.push(tab.url.clone());
            if self.closed.len() > 25 {
                self.closed.remove(0);
            }
        }
        if self.tabs.is_empty() {
            self.active = 0;
            self.add_tab("keen://home", true, false);
            return;
        }
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if idx < self.active {
            self.active -= 1;
        }
        let active = self.active;
        self.activate_tab(active);
    }

    /// Indeks tab berdasarkan id.
    fn tab_index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Perbarui URL tab dan peta bersama untuk validasi handler.
    fn set_tab_url(&mut self, idx: usize, url: &str) {
        let tab = &mut self.tabs[idx];
        if tab.url != url {
            let old_host = host_of(&tab.url);
            tab.url = url.to_string();
            if host_of(url) != old_host {
                tab.favicon = guess_favicon(url);
            }
            let id = tab.id;
            if let Ok(mut map) = self.shared_urls.lock() {
                map.insert(id, url.to_string());
            }
        }
    }

    /// Arahkan tab aktif ke URL (sudah ternormalisasi) atau halaman internal.
    fn navigate_active(&mut self, url: &str) {
        let idx = self.active;
        self.ensure_view(idx);
        self.set_tab_url(idx, url);
        self.tabs[idx].title = title_for(url);
        self.tabs[idx].loading = !is_internal(url);
        if is_internal(url) {
            let html = self.internal_html(url);
            if let Some(view) = &self.tabs[idx].view {
                let _ = view.load_html(&html);
            }
            self.tabs[idx].loading = false;
        } else if let Some(view) = &self.tabs[idx].view {
            let _ = view.load_url(url);
        }
        self.window
            .set_title(&format!("{} — Keen Browser", self.tabs[idx].title));
        self.push_state(true);
        self.save_session();
        if url == "keen://home" {
            self.focus_address();
        } else if let Some(view) = &self.tabs[idx].view {
            let _ = view.focus();
        }
    }

    /// Fokuskan address bar di chrome.
    fn focus_address(&self) {
        if let Some(chrome) = &self.chrome {
            let _ = chrome.focus();
            let _ = chrome.evaluate_script("window.__focusAddress && window.__focusAddress()");
        }
    }

    /// Fokuskan halaman tab aktif.
    fn focus_page(&self) {
        if let Some(view) = self.tabs.get(self.active).and_then(|t| t.view.as_ref()) {
            let _ = view.focus();
        }
    }

    /// Jalankan skrip di halaman tab aktif.
    fn eval_active(&self, script: &str) {
        if let Some(view) = self.tabs.get(self.active).and_then(|t| t.view.as_ref()) {
            let _ = view.evaluate_script(script);
        }
    }
}

impl App {
    /// Tangani satu perintah dari chrome atau pintasan halaman.
    /// `from_tab` terisi bila perintah berasal dari halaman web tertentu.
    fn handle_action(&mut self, message: &str, from_tab: Option<u64>) {
        let (action, arg) = match message.split_once('\t') {
            Some((a, rest)) => (a, rest),
            None => (message, ""),
        };
        if self.menu_open
            && !matches!(
                action,
                "menu-toggle" | "chrome-ready" | "chrome-height" | "url" | "favicon"
            )
        {
            self.set_menu(false, false);
        }
        match action {
            "drag-window" => {
                let _ = self.window.drag_window();
            }
            "win-min" => self.window.set_minimized(true),
            "win-max" => {
                let max = self.window.is_maximized();
                self.window.set_maximized(!max);
            }
            "win-close" => {
                self.save_session();
                self.should_exit = true;
            }
            "menu-toggle" => {
                let open = !self.menu_open;
                self.set_menu(open, true);
            }
            "menu-close" => self.set_menu(false, true),
            "page-mousedown" => {}
            "chrome-ready" => {
                self.push_state(true);
                if self.tabs.get(self.active).map(|t| t.url.as_str()) == Some("keen://home") {
                    self.focus_address();
                }
            }
            "chrome-height" => {
                if let Ok(h) = arg.parse::<f64>() {
                    let h = h.clamp(40.0, 640.0);
                    if (h - self.chrome_h).abs() > 0.5 {
                        self.chrome_h = h;
                        self.layout();
                    }
                }
            }
            "new-tab" => {
                self.add_tab("keen://home", true, false);
            }
            "new-private-tab" => {
                self.add_tab("keen://home", true, true);
                self.toast("Tab privat: riwayat dan cookie tidak disimpan.", None, None);
            }
            "close-tab" => {
                if let Ok(id) = arg.parse::<u64>() {
                    if let Some(idx) = self.tab_index(id) {
                        self.close_tab(idx);
                    }
                }
            }
            "close-active" => {
                let idx = from_tab
                    .and_then(|id| self.tab_index(id))
                    .unwrap_or(self.active);
                self.close_tab(idx);
            }
            "activate-tab" => {
                if let Ok(id) = arg.parse::<u64>() {
                    if let Some(idx) = self.tab_index(id) {
                        self.activate_tab(idx);
                    }
                }
            }
            "next-tab" | "prev-tab" => {
                if !self.tabs.is_empty() {
                    let n = self.tabs.len();
                    let idx = if action == "next-tab" {
                        (self.active + 1) % n
                    } else {
                        (self.active + n - 1) % n
                    };
                    self.activate_tab(idx);
                }
            }
            "tab-index" => {
                if let Ok(n) = arg.parse::<usize>() {
                    let idx = if n == 9 {
                        self.tabs.len().saturating_sub(1)
                    } else {
                        n.saturating_sub(1)
                    };
                    if idx < self.tabs.len() {
                        self.activate_tab(idx);
                    }
                }
            }
            "reopen-closed" => match self.closed.pop() {
                Some(url) => {
                    self.add_tab(&url, true, false);
                }
                None => self.toast("Tidak ada tab tertutup untuk dibuka lagi.", None, None),
            },
            "navigate" => {
                let url = normalize_input(arg);
                self.navigate_active(&url);
            }
            "back" => self.eval_active("history.back()"),
            "forward" => self.eval_active("history.forward()"),
            "reload" => {
                let idx = self.active;
                let url = self.tabs[idx].url.clone();
                if is_internal(&url) {
                    self.navigate_active(&url);
                } else if let Some(view) = &self.tabs[idx].view {
                    let _ = view.reload();
                }
            }
            "stop" => self.eval_active("window.stop()"),
            "escape" => {
                if self.fullscreen {
                    self.set_fullscreen(false);
                } else {
                    self.eval_active("window.stop()");
                }
            }
            "home" => self.navigate_active("keen://home"),
            "history" => self.navigate_active("keen://history"),
            "bookmarks-page" => self.navigate_active("keen://bookmarks"),
            "about" => self.navigate_active("keen://about"),
            "account" => self.navigate_active("keen://account"),
            "cred-save" => {
                if let Some(cred) = self.pending_cred.take() {
                    match self.creds.iter_mut().find(|c| {
                        c.origin == cred.origin && c.username == cred.username
                    }) {
                        Some(existing) => *existing = cred,
                        None => self.creds.push(cred),
                    }
                    self.save_vault();
                    self.toast("Password tersimpan di brankas.", None, None);
                }
            }
            _ if action == "cred-capture" => {
                let parts: Vec<&str> = arg.split('\t').collect();
                if parts.len() == 3 {
                    let origin = decode_component(parts[0]);
                    let username = decode_component(parts[1]);
                    let password = decode_component(parts[2]);
                    let incognito = from_tab
                        .and_then(|id| self.tab_index(id))
                        .map(|i| self.tabs[i].incognito)
                        .unwrap_or(true);
                    let known = self.creds.iter().any(|c| {
                        c.origin == origin && c.username == username && c.password == password
                    });
                    if !incognito && !known && origin.starts_with("https://") {
                        let host = host_of(&origin);
                        self.pending_cred = Some(account::Cred {
                            origin,
                            username,
                            password,
                            updated: SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0),
                        });
                        self.toast(
                            &format!("Simpan password untuk {host}?"),
                            Some("Simpan"),
                            Some("cred-save"),
                        );
                    }
                }
            }
            "focus-address" => {
                if self.fullscreen {
                    self.set_fullscreen(false);
                }
                self.focus_address();
            }
            "focus-page" => self.focus_page(),
            "bookmark-toggle" => self.toggle_bookmark(),
            "bookmark-open" => {
                let url = arg.to_string();
                self.navigate_active(&url);
            }
            "bookmark-open-bg" => {
                self.add_tab(arg, false, false);
            }
            "toggle-bookmarks-bar" => {
                self.show_bookmarks = !self.show_bookmarks;
                self.save_settings();
                self.push_state(false);
            }
            "downloads" => {
                let _ = std::fs::create_dir_all(&self.downloads_dir);
                if !shell_open(&self.downloads_dir.display().to_string()) {
                    self.toast("Tidak bisa membuka folder unduhan.", None, None);
                }
            }
            "clear-data" => {
                self.history.clear();
                self.save_history();
                if let Some(view) = self.tabs.get(self.active).and_then(|t| t.view.as_ref()) {
                    let _ = view.clear_all_browsing_data();
                }
                self.toast("Riwayat dan data situs dihapus. Bookmark tetap.", None, None);
            }
            "devtools" => {
                if let Some(view) = self.tabs.get(self.active).and_then(|t| t.view.as_ref()) {
                    view.open_devtools();
                }
            }
            "print" => {
                if let Some(view) = self.tabs.get(self.active).and_then(|t| t.view.as_ref()) {
                    let _ = view.print();
                }
            }
            "view-source" => {
                let url = self.tabs[self.active].url.clone();
                if url.starts_with("http") || url.starts_with("file:") {
                    self.add_tab(&format!("view-source:{url}"), true, false);
                } else {
                    self.toast("Sumber halaman hanya untuk halaman web.", None, None);
                }
            }
            "zoom-in" => self.set_zoom(1.1),
            "zoom-out" => self.set_zoom(1.0 / 1.1),
            "zoom-reset" => {
                self.tabs[self.active].zoom = 1.0;
                self.apply_zoom();
            }
            "find-open" => {
                if self.fullscreen {
                    self.set_fullscreen(false);
                }
                if let Some(chrome) = &self.chrome {
                    let _ = chrome.focus();
                    let _ = chrome
                        .evaluate_script("window.__openFind && window.__openFind()");
                }
            }
            "find" | "find-next" | "find-prev" => {
                if !arg.is_empty() {
                    let backwards = action == "find-prev";
                    self.eval_active(&format!(
                        "window.find({}, false, {backwards}, true)",
                        escape_json(arg)
                    ));
                }
            }
            "fullscreen" => {
                let next = !self.fullscreen;
                self.set_fullscreen(next);
            }
            // Laporan dari skrip halaman.
            "url" => {
                if let Some(idx) = from_tab.and_then(|id| self.tab_index(id)) {
                    if !is_internal(&self.tabs[idx].url) && !arg.is_empty() {
                        self.set_tab_url(idx, arg);
                        if idx == self.active {
                            self.push_state(false);
                        }
                        self.save_session();
                    }
                }
            }
            "favicon" => {
                if let Some(idx) = from_tab.and_then(|id| self.tab_index(id)) {
                    if !arg.is_empty() && self.tabs[idx].favicon != arg {
                        self.tabs[idx].favicon = arg.to_string();
                        self.push_state(false);
                    }
                }
            }
            _ => {}
        }
    }

    /// Tambah/hapus bookmark halaman aktif.
    fn toggle_bookmark(&mut self) {
        let tab = &self.tabs[self.active];
        let (url, title) = (tab.url.clone(), tab.title.clone());
        if is_internal(&url) {
            self.toast("Halaman internal tidak perlu dibookmark.", None, None);
            return;
        }
        if let Some(pos) = self.bookmarks.iter().position(|(u, _)| *u == url) {
            self.bookmarks.remove(pos);
            self.toast("Bookmark dihapus.", None, None);
        } else {
            self.bookmarks.push((url, title));
            self.toast("Bookmark ditambahkan.", None, None);
        }
        self.save_bookmarks();
        self.push_state(false);
    }

    /// Ubah zoom tab aktif dengan faktor pengali.
    fn set_zoom(&mut self, factor: f64) {
        let tab = &mut self.tabs[self.active];
        tab.zoom = (tab.zoom * factor).clamp(0.25, 5.0);
        self.apply_zoom();
    }

    /// Terapkan zoom tab aktif ke webview dan chrome.
    fn apply_zoom(&self) {
        let tab = &self.tabs[self.active];
        if let Some(view) = &tab.view {
            let _ = view.zoom(tab.zoom);
        }
        self.push_state(false);
    }

    /// Masuk/keluar layar penuh; chrome disembunyikan saat layar penuh.
    fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        self.window
            .set_fullscreen(if on { Some(Fullscreen::Borderless(None)) } else { None });
        self.layout();
        self.eval_active(if on {
            "window.__keenFullscreen = true"
        } else {
            "window.__keenFullscreen = false"
        });
        self.focus_page();
    }

    /// Tangani peristiwa dari webview.
    fn handle_event(&mut self, event: UserEvent) {
        match event {
            UserEvent::Chrome(message) => self.handle_action(&message, None),
            UserEvent::Page(id, message) => self.handle_action(&message, Some(id)),
            UserEvent::Title(id, title) => {
                if let Some(idx) = self.tab_index(id) {
                    if !title.trim().is_empty() {
                        self.tabs[idx].title = title.clone();
                        if idx == self.active {
                            self.window.set_title(&format!("{title} — Keen Browser"));
                        }
                        // Lengkapi judul entri riwayat terakhir untuk URL ini.
                        let url = self.tabs[idx].url.clone();
                        if let Some(entry) =
                            self.history.iter_mut().rev().find(|(_, u, _)| *u == url)
                        {
                            if entry.2 != title {
                                entry.2 = title;
                                self.save_history();
                            }
                        }
                        self.push_state(false);
                    }
                }
            }
            UserEvent::Navigating(id, url) => {
                if let Some(idx) = self.tab_index(id) {
                    if url == "about:blank" && is_internal(&self.tabs[idx].url) {
                        return;
                    }
                    self.tabs[idx].loading = true;
                    if !url.is_empty() {
                        self.set_tab_url(idx, &url);
                    }
                    if !self.tabs[idx].incognito {
                        self.autofill(idx);
                    }
                    self.push_state(false);
                }
            }
            UserEvent::Loaded(id, url) => {
                if let Some(idx) = self.tab_index(id) {
                    self.tabs[idx].loading = false;
                    if idx != self.active {
                        self.layout();
                    }
                    if url == "about:blank" && is_internal(&self.tabs[idx].url) {
                        self.push_state(false);
                        return;
                    }
                    if !url.is_empty() {
                        self.set_tab_url(idx, &url);
                    }
                    let tab = &self.tabs[idx];
                    let record = !tab.incognito
                        && (tab.url.starts_with("http://")
                            || tab.url.starts_with("https://")
                            || tab.url.starts_with("file:"));
                    if record {
                        let when = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs().to_string())
                            .unwrap_or_default();
                        let (url, title) = (tab.url.clone(), tab.title.clone());
                        if let Some(last) = self.history.last_mut() {
                            if last.1 == url {
                                last.0 = when;
                                if !title.is_empty() {
                                    last.2 = title;
                                }
                                self.save_history();
                                self.push_state(false);
                                self.save_session();
                                return;
                            }
                        }
                        self.history.push((when, url, title));
                        if self.history.len() > 1000 {
                            let excess = self.history.len() - 1000;
                            self.history.drain(..excess);
                        }
                        self.save_history();
                    }
                    self.push_state(false);
                    self.save_session();
                }
            }
            UserEvent::NewWindow(url) => {
                if url.is_empty() || url == "about:blank" {
                    self.add_tab("keen://home", true, false);
                } else {
                    let incognito = self.tabs[self.active].incognito;
                    self.add_tab(&url, true, incognito);
                }
            }
            UserEvent::Internal(_id, url) => {
                if url == "keen://clear-history" {
                    self.history.clear();
                    self.save_history();
                    self.navigate_active("keen://history");
                    self.toast("Riwayat dihapus.", None, None);
                } else if let Some(rest) = url.strip_prefix("keen://remove-bookmark?u=") {
                    let target = decode_component(rest);
                    self.bookmarks.retain(|(u, _)| *u != target);
                    self.save_bookmarks();
                    self.navigate_active("keen://bookmarks");
                    self.push_state(false);
                } else if url == "keen://account-login" {
                    self.start_google_login();
                    self.navigate_active("keen://account");
                } else if url == "keen://account-sync" {
                    self.start_sync();
                    self.navigate_active("keen://account");
                } else if url == "keen://account-logout" {
                    self.account_email.clear();
                    self.google_refresh.clear();
                    self.save_account();
                    self.toast("Sudah keluar dari akun Google.", None, None);
                    self.navigate_active("keen://account");
                } else if let Some(rest) = url.strip_prefix("keen://account-save-client?") {
                    for kv in rest.split('&') {
                        if let Some((k, v)) = kv.split_once('=') {
                            match k {
                                "id" => self.google_client_id = decode_component(v),
                                "secret" => {
                                    self.google_client_secret = decode_component(v)
                                }
                                _ => {}
                            }
                        }
                    }
                    self.save_account();
                    self.toast("OAuth client tersimpan.", None, None);
                    self.navigate_active("keen://account");
                } else if let Some(rest) =
                    url.strip_prefix("keen://account-save-passphrase?p=")
                {
                    self.sync_passphrase = decode_component(rest);
                    self.save_account();
                    self.toast("Kata sandi sinkron tersimpan.", None, None);
                    self.navigate_active("keen://account");
                } else if [
                    "keen://home",
                    "keen://history",
                    "keen://bookmarks",
                    "keen://about",
                    "keen://account",
                ]
                .contains(&url.as_str())
                {
                    self.navigate_active(&url);
                }
            }
            UserEvent::External(url) => {
                if !shell_open(&url) {
                    self.toast(
                        &format!("Tidak ada aplikasi untuk membuka {url}"),
                        None,
                        None,
                    );
                }
            }
            UserEvent::Speed(down, up) => {
                if let Some(chrome) = &self.chrome {
                    let _ = chrome.evaluate_script(&format!(
                        "window.__speed && window.__speed({down}, {up})"
                    ));
                }
            }
            UserEvent::OpenUrl(url) => {
                self.add_tab(&url, true, false);
            }
            UserEvent::GoogleLoggedIn(email, refresh) => {
                self.account_email = email.clone();
                if !refresh.is_empty() {
                    self.google_refresh = refresh;
                }
                self.save_account();
                self.toast(&format!("Login Google sebagai {email}."), None, None);
                self.navigate_active("keen://account");
                self.start_sync();
            }
            UserEvent::GoogleLoginFailed(msg) => {
                self.toast(&msg, None, None);
            }
            UserEvent::SyncMerged(data) => self.apply_sync(data),
            UserEvent::SyncUploaded(ok, msg) => {
                if ok {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    self.last_sync = format!("unix {now}");
                    self.save_account();
                }
                self.toast(&msg, None, None);
            }
            UserEvent::DownloadStarted(name) => {
                self.toast(&format!("Mengunduh {name}…"), None, None);
            }
            UserEvent::DownloadDone(name, success) => {
                if success {
                    self.toast(
                        &format!("Unduhan selesai: {name}"),
                        Some("Buka folder"),
                        Some("downloads"),
                    );
                } else {
                    self.toast(&format!("Unduhan gagal: {name}"), None, None);
                }
            }
        }
    }
}


/// Serialisasi brankas jadi TSV untuk disimpan/dienkripsi.
/// @param creds daftar kredensial.
/// @return teks TSV origin, username, password, waktu ubah.
fn serialize_creds(creds: &[account::Cred]) -> String {
    let mut out = String::new();
    for c in creds {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            escape_tsv(&c.origin),
            escape_tsv(&c.username),
            escape_tsv(&c.password),
            c.updated
        ));
    }
    out
}

/// Baca brankas dari teks TSV.
/// @param text teks TSV brankas.
/// @return daftar kredensial.
fn parse_creds(text: &str) -> Vec<account::Cred> {
    text.lines()
        .filter_map(|line| {
            let mut it = line.split('\t');
            Some(account::Cred {
                origin: unescape_tsv(it.next()?),
                username: unescape_tsv(it.next()?),
                password: unescape_tsv(it.next()?),
                updated: it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            })
        })
        .collect()
}

/// Bangun JSON sinkron untuk Drive; brankas dienkripsi kata sandi sinkron.
/// @param history riwayat lokal.
/// @param bookmarks bookmark lokal.
/// @param creds brankas lokal.
/// @param passphrase kata sandi sinkron, kosong berarti brankas tidak naik.
/// @return teks JSON sinkron.
fn build_sync_json(
    history: &[(String, String, String)],
    bookmarks: &[(String, String)],
    creds: &[account::Cred],
    passphrase: &str,
) -> String {
    let hist: Vec<String> = history
        .iter()
        .map(|(when, url, title)| {
            format!(
                "{{\"when\":{},\"url\":{},\"title\":{}}}",
                escape_json(when),
                escape_json(url),
                escape_json(title)
            )
        })
        .collect();
    let bms: Vec<String> = bookmarks
        .iter()
        .map(|(url, title)| {
            format!(
                "{{\"url\":{},\"title\":{}}}",
                escape_json(url),
                escape_json(title)
            )
        })
        .collect();
    let vault = if passphrase.is_empty() {
        String::new()
    } else {
        account::vault_encrypt(passphrase, serialize_creds(creds).as_bytes())
    };
    format!(
        "{{\"history\":[{}],\"bookmarks\":[{}],\"vault\":{}}}",
        hist.join(","),
        bms.join(","),
        escape_json(&vault)
    )
}

/// Ambil semua objek JSON datar dari satu array bernama di teks sinkron.
/// @param json teks JSON sinkron.
/// @param array nama array.
/// @return potongan teks tiap objek.
fn json_objects<'a>(json: &'a str, array: &str) -> Vec<&'a str> {
    let pat = format!("\"{array}\":[");
    let Some(start) = json.find(&pat) else {
        return Vec::new();
    };
    let rest = &json[start + pat.len()..];
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut obj_start = None;
    let mut in_str = false;
    let mut esc = false;
    for (i, c) in rest.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => {
                if depth == 0 {
                    obj_start = Some(i);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(st) = obj_start.take() {
                        out.push(&rest[st..=i]);
                    }
                }
            }
            ']' if depth == 0 => break,
            _ => {}
        }
    }
    out
}

/// Gabungkan data lokal dengan JSON sinkron jauh dari Drive.
/// @param local data lokal saat ini.
/// @param remote_json JSON jauh, boleh kosong.
/// @param passphrase kata sandi sinkron untuk membuka brankas jauh.
/// @return data gabungan; vault_ok false bila brankas jauh tak terbuka.
fn merge_sync(local: SyncData, remote_json: &str, passphrase: &str) -> SyncData {
    let mut history = local.history;
    for obj in json_objects(remote_json, "history") {
        if let (Some(when), Some(url)) =
            (account::json_str(obj, "when"), account::json_str(obj, "url"))
        {
            let title = account::json_str(obj, "title").unwrap_or_default();
            if !history.iter().any(|(w, u, _)| *w == when && *u == url) {
                history.push((when, url, title));
            }
        }
    }
    history.sort_by(|a, b| a.0.cmp(&b.0));
    if history.len() > 1000 {
        history.drain(..history.len() - 1000);
    }

    let mut bookmarks = local.bookmarks;
    for obj in json_objects(remote_json, "bookmarks") {
        if let Some(url) = account::json_str(obj, "url") {
            if !bookmarks.iter().any(|(u, _)| *u == url) {
                let title = account::json_str(obj, "title").unwrap_or_default();
                bookmarks.push((url, title));
            }
        }
    }

    let mut creds = local.creds;
    let mut vault_ok = true;
    if let Some(vault) = account::json_str(remote_json, "vault") {
        if !vault.is_empty() {
            match account::vault_decrypt(passphrase, &vault) {
                Some(plain) => {
                    for remote in parse_creds(&String::from_utf8_lossy(&plain)) {
                        match creds.iter_mut().find(|c| {
                            c.origin == remote.origin && c.username == remote.username
                        }) {
                            Some(existing) if remote.updated > existing.updated => {
                                *existing = remote;
                            }
                            Some(_) => {}
                            None => creds.push(remote),
                        }
                    }
                }
                None => vault_ok = false,
            }
        }
    }
    SyncData { history, bookmarks, creds, vault_ok }
}


/// Origin (skema + host) URL HTTPS untuk pencocokan brankas.
/// @param url URL halaman.
/// @return origin seperti https://contoh.com, atau None.
fn origin_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty() {
        None
    } else {
        Some(format!("https://{host}"))
    }
}

/// Baca berkas TSV dua kolom (bookmark).
fn load_pairs(path: &PathBuf) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (a, b) = line.split_once('\t')?;
            Some((unescape_tsv(a), unescape_tsv(b)))
        })
        .collect()
}

/// Baca berkas TSV tiga kolom (riwayat).
fn load_triples(path: &PathBuf) -> Vec<(String, String, String)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            Some((
                unescape_tsv(parts.next()?),
                unescape_tsv(parts.next()?),
                unescape_tsv(parts.next()?),
            ))
        })
        .collect()
}

/// Baca sesi tersimpan: (indeks aktif, daftar URL).
fn load_session(path: &PathBuf) -> (usize, Vec<String>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (0, Vec::new());
    };
    let mut lines = text.lines();
    let active = lines
        .next()
        .and_then(|l| l.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let urls: Vec<String> = lines
        .map(unescape_tsv)
        .filter(|u| !u.is_empty())
        .take(20)
        .collect();
    (active, urls)
}


/// Tidurkan renderer tab latar (TrySuspend): skrip dijeda, RAM turun.
/// Di luar Windows tidak ada padanannya, jadi tidak melakukan apa-apa.
/// @param view webview tab yang ditidurkan.
#[cfg(windows)]
fn suspend_view(view: &WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use webview2_com::TrySuspendCompletedHandler;
    use windows_core::Interface;
    if let Ok(core) = view.webview().cast::<ICoreWebView2_3>() {
        let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
        unsafe {
            let _ = core.TrySuspend(&handler);
        }
    }
}

/// Tidurkan renderer tab latar (TrySuspend): skrip dijeda, RAM turun.
/// Di luar Windows tidak ada padanannya, jadi tidak melakukan apa-apa.
/// @param view webview tab yang ditidurkan.
#[cfg(not(windows))]
fn suspend_view(_view: &WebView) {}

/// Bangunkan renderer tab yang ditidurkan.
/// @param view webview tab yang dibangunkan.
#[cfg(windows)]
fn resume_view(view: &WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use windows_core::Interface;
    if let Ok(core) = view.webview().cast::<ICoreWebView2_3>() {
        unsafe {
            let _ = core.Resume();
        }
    }
}

/// Bangunkan renderer tab yang ditidurkan.
/// @param view webview tab yang dibangunkan.
#[cfg(not(windows))]
fn resume_view(_view: &WebView) {}

/// Baca counter byte antarmuka internet utama Windows.
/// @return pasangan (byte masuk, byte keluar, indeks antarmuka) bila terbaca.
#[cfg(windows)]
fn net_counters() -> Option<(u32, u32, u32)> {
    #[repr(C)]
    struct MibIfRow {
        wsz_name: [u16; 256],
        dw_index: u32,
        dw_type: u32,
        dw_mtu: u32,
        dw_speed: u32,
        dw_phys_addr_len: u32,
        b_phys_addr: [u8; 8],
        dw_admin_status: u32,
        dw_oper_status: u32,
        dw_last_change: u32,
        dw_in_octets: u32,
        dw_in_ucast_pkts: u32,
        dw_in_nucast_pkts: u32,
        dw_in_discards: u32,
        dw_in_errors: u32,
        dw_in_unknown_protos: u32,
        dw_out_octets: u32,
        dw_out_ucast_pkts: u32,
        dw_out_nucast_pkts: u32,
        dw_out_discards: u32,
        dw_out_errors: u32,
        dw_out_qlen: u32,
        dw_descr_len: u32,
        b_descr: [u8; 256],
    }
    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetBestInterface(dest: u32, index: *mut u32) -> u32;
        fn GetIfEntry(row: *mut MibIfRow) -> u32;
    }
    unsafe {
        let mut index = 0u32;
        // Tujuan 8.8.8.8 hanya untuk memilih antarmuka rute internet.
        if GetBestInterface(u32::from_ne_bytes([8, 8, 8, 8]), &mut index) != 0 {
            return None;
        }
        let mut row: MibIfRow = std::mem::zeroed();
        row.dw_index = index;
        if GetIfEntry(&mut row) != 0 {
            return None;
        }
        Some((row.dw_in_octets, row.dw_out_octets, index))
    }
}

/// Utas pengukur kecepatan internet: baca counter tiap detik, kirim
/// selisihnya (byte/detik) ke poni di chrome.
/// @param proxy saluran peristiwa ke loop utama.
#[cfg(windows)]
fn spawn_speed_meter(proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let mut prev: Option<(u32, u32, u32)> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let Some(now) = net_counters() else {
                prev = None;
                continue;
            };
            if let Some((pin, pout, pidx)) = prev {
                if pidx == now.2 {
                    let down = now.0.wrapping_sub(pin);
                    let up = now.1.wrapping_sub(pout);
                    if proxy.send_event(UserEvent::Speed(down, up)).is_err() {
                        break;
                    }
                }
            }
            prev = Some(now);
        }
    });
}

/// Utas pengukur kecepatan internet: baca counter tiap detik, kirim
/// selisihnya (byte/detik) ke poni di chrome.
/// @param proxy saluran peristiwa ke loop utama.
#[cfg(not(windows))]
fn spawn_speed_meter(_proxy: EventLoopProxy<UserEvent>) {}

/// Titik masuk: buat jendela, chrome, pulihkan sesi, lalu jalankan loop.
fn main() {
    let data = data_dir();
    let _ = std::fs::create_dir_all(data.join("profile"));

    let args: Vec<String> = std::env::args().skip(1).collect();
    let private = args.iter().any(|a| a == "--private" || a == "-p");
    let start_url = args
        .iter()
        .find(|a| !a.starts_with('-'))
        .map(|a| normalize_input(a));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = match WindowBuilder::new()
        .with_title("Keen Browser")
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(480.0, 360.0))
        .with_window_icon(window_icon())
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            message_box("Keen Browser", &format!("Gagal membuat jendela: {e}"));
            return;
        }
    };

    let bookmarks = load_pairs(&data.join("bookmarks.tsv"));
    let history = load_triples(&data.join("history.tsv"));
    let show_bookmarks = std::fs::read_to_string(data.join("settings.txt"))
        .map(|s| !s.contains("show_bookmarks=0"))
        .unwrap_or(true);

    let mut app = App {
        window,
        chrome: None,
        menu: None,
        menu_open: false,
        context: WebContext::new(Some(data.join("profile"))),
        proxy: proxy.clone(),
        token: make_token(),
        tabs: Vec::new(),
        active: 0,
        next_id: 1,
        chrome_h: CHROME_H,
        bookmarks,
        history,
        data_dir: data.clone(),
        downloads_dir: downloads_dir(),
        show_bookmarks,
        closed: Vec::new(),
        fullscreen: false,
        should_exit: false,
        modifiers: ModifiersState::default(),
        shared_urls: Arc::new(Mutex::new(HashMap::new())),
        creds: Vec::new(),
        pending_cred: None,
        account_email: String::new(),
        google_client_id: String::new(),
        google_client_secret: String::new(),
        google_refresh: String::new(),
        sync_passphrase: String::new(),
        last_sync: String::new(),
    };
    app.load_account();
    app.load_vault();

    // Chrome (tab + toolbar) sebagai webview anak di bagian atas jendela.
    let chrome_proxy = proxy.clone();
    let chrome_builder = WebViewBuilder::new_with_web_context(&mut app.context)
        .with_bounds(Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(1280.0, CHROME_H).into(),
        })
        .with_html(include_str!("chrome.html"))
        .with_ipc_handler(move |req| {
            let _ = chrome_proxy.send_event(UserEvent::Chrome(req.body().clone()));
        });
    #[cfg(windows)]
    let chrome_builder = chrome_builder
        .with_browser_accelerator_keys(false)
        .with_additional_browser_args(BROWSER_ARGS);
    match chrome_builder.build_as_child(&app.window) {
        Ok(chrome) => app.chrome = Some(chrome),
        Err(e) => {
            message_box(
                "Keen Browser",
                &format!(
                    "Gagal memulai mesin web: {e}\n\nKeen Browser membutuhkan \
                     Microsoft Edge WebView2 Runtime (sudah termasuk di Windows 10/11 \
                     yang terbarui). Pasang dari:\n\
                     https://developer.microsoft.com/microsoft-edge/webview2/"
                ),
            );
            return;
        }
    }

    // Tab awal: argumen baris perintah, sesi tersimpan, atau beranda.
    if let Some(url) = start_url {
        app.add_tab(&url, true, private);
    } else if private {
        app.add_tab("keen://home", true, true);
    } else {
        let (active, urls) = load_session(&data.join("session.tsv"));
        if urls.is_empty() {
            app.add_tab("keen://home", true, false);
        } else {
            for url in &urls {
                app.add_tab(url, false, false);
            }
            let idx = active.min(app.tabs.len() - 1);
            app.activate_tab(idx);
        }
    }
    app.layout();
    app.push_state(true);
    spawn_speed_meter(proxy.clone());

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(ev) => {
                app.handle_event(ev);
                if app.should_exit {
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    app.save_session();
                    *control_flow = ControlFlow::Exit;
                }
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    app.layout();
                }
                WindowEvent::DroppedFile(path) => {
                    let url = normalize_input(&path.display().to_string());
                    app.add_tab(&url, true, false);
                }
                WindowEvent::ModifiersChanged(modifiers) => {
                    app.modifiers = modifiers;
                }
                WindowEvent::KeyboardInput { event: key, .. } => {
                    // Cadangan bila fokus tidak di chrome/halaman (mis. PDF).
                    if key.state == ElementState::Pressed {
                        let ctrl = app.modifiers.control_key() || app.modifiers.super_key();
                        match &key.logical_key {
                            Key::F11 => app.handle_action("fullscreen", None),
                            Key::F12 => app.handle_action("devtools", None),
                            Key::F5 => app.handle_action("reload", None),
                            Key::Escape if app.fullscreen => {
                                app.handle_action("escape", None)
                            }
                            Key::Character(c) if ctrl => {
                                let action = match c.to_ascii_lowercase().as_str() {
                                    "t" => Some("new-tab"),
                                    "w" => Some("close-active"),
                                    "l" => Some("focus-address"),
                                    "r" => Some("reload"),
                                    _ => None,
                                };
                                if let Some(action) = action {
                                    app.handle_action(action, None);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                WindowEvent::Focused(focused) => {
                    // Jendela tidak aktif: turunkan target memori tab aktif.
                    #[cfg(windows)]
                    {
                        let level = if focused {
                            MemoryUsageLevel::Normal
                        } else {
                            MemoryUsageLevel::Low
                        };
                        if let Some(view) =
                            app.tabs.get(app.active).and_then(|t| t.view.as_ref())
                        {
                            let _ = view.set_memory_usage_level(level);
                        }
                        if let Some(chrome) = &app.chrome {
                            let _ = chrome.set_memory_usage_level(level);
                        }
                    }
                    #[cfg(not(windows))]
                    let _ = focused;
                }
                _ => {}
            },
            _ => {}
        }
    });
}
