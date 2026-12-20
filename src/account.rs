//! Akun Google, sinkron Drive, dan brankas password Keen Browser.
//! Login OAuth 2.0 PKCE lewat loopback, data sinkron di appDataFolder
//! Google Drive, brankas lokal dienkripsi DPAPI Windows, brankas sinkron
//! dienkripsi AES-256-GCM dengan kunci dari kata sandi sinkron pengguna.
//! HTTP memakai curl.exe bawaan Windows agar exe tetap kecil.

use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;

/// Satu kredensial tersimpan di brankas.
#[derive(Clone)]
pub struct Cred {
    pub origin: String,
    pub username: String,
    pub password: String,
    pub updated: u64,
}

/// Byte acak dari generator sistem operasi.
/// @param n jumlah byte.
/// @return byte acak sebanyak n.
pub fn random_bytes(n: usize) -> Vec<u8> {
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(alg: *mut std::ffi::c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
        }
        let mut buf = vec![0u8; n];
        let status = unsafe {
            BCryptGenRandom(std::ptr::null_mut(), buf.as_mut_ptr(), n as u32, 0x2)
        };
        if status == 0 {
            return buf;
        }
    }
    // Cadangan: hash waktu + pid + penghitung.
    let mut out = Vec::new();
    let mut counter = 0u64;
    while out.len() < n {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut h = Sha256::new();
        h.update(now.to_le_bytes());
        h.update(std::process::id().to_le_bytes());
        h.update(counter.to_le_bytes());
        out.extend_from_slice(&h.finalize());
        counter += 1;
    }
    out.truncate(n);
    out
}

/// Enkripsi data dengan DPAPI Windows (terikat akun Windows pengguna).
/// @param data data polos.
/// @return data terenkripsi, atau None bila gagal/bukan Windows.
#[cfg(windows)]
pub fn dpapi_protect(data: &[u8]) -> Option<Vec<u8>> {
    #[repr(C)]
    struct DataBlob {
        cb: u32,
        pb: *mut u8,
    }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            input: *const DataBlob,
            desc: *const u16,
            entropy: *const DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt: *mut std::ffi::c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }
    unsafe {
        let input = DataBlob { cb: data.len() as u32, pb: data.as_ptr() as *mut u8 };
        let mut output = DataBlob { cb: 0, pb: std::ptr::null_mut() };
        let ok = CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            &mut output,
        );
        if ok == 0 || output.pb.is_null() {
            return None;
        }
        let result = std::slice::from_raw_parts(output.pb, output.cb as usize).to_vec();
        LocalFree(output.pb as *mut std::ffi::c_void);
        Some(result)
    }
}

/// Enkripsi data dengan DPAPI Windows (terikat akun Windows pengguna).
/// @param data data polos.
/// @return data terenkripsi, atau None bila gagal/bukan Windows.
#[cfg(not(windows))]
pub fn dpapi_protect(_data: &[u8]) -> Option<Vec<u8>> {
    None
}

/// Dekripsi data DPAPI Windows.
/// @param data data terenkripsi DPAPI.
/// @return data polos, atau None bila gagal/bukan Windows.
#[cfg(windows)]
pub fn dpapi_unprotect(data: &[u8]) -> Option<Vec<u8>> {
    #[repr(C)]
    struct DataBlob {
        cb: u32,
        pb: *mut u8,
    }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptUnprotectData(
            input: *const DataBlob,
            desc: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut std::ffi::c_void,
            prompt: *mut std::ffi::c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }
    unsafe {
        let input = DataBlob { cb: data.len() as u32, pb: data.as_ptr() as *mut u8 };
        let mut output = DataBlob { cb: 0, pb: std::ptr::null_mut() };
        let ok = CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            &mut output,
        );
        if ok == 0 || output.pb.is_null() {
            return None;
        }
        let result = std::slice::from_raw_parts(output.pb, output.cb as usize).to_vec();
        LocalFree(output.pb as *mut std::ffi::c_void);
        Some(result)
    }
}

/// Dekripsi data DPAPI Windows.
/// @param data data terenkripsi DPAPI.
/// @return data polos, atau None bila gagal/bukan Windows.
#[cfg(not(windows))]
pub fn dpapi_unprotect(_data: &[u8]) -> Option<Vec<u8>> {
    None
}

/// Enkode base64url tanpa padding.
/// @param data byte masukan.
/// @return teks base64url.
pub fn b64url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(T[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(T[n as usize & 63] as char);
        }
    }
    out
}

/// Dekode base64url tanpa padding.
/// @param text teks base64url.
/// @return byte hasil, atau None bila tidak sah.
pub fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= val(*c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// Enkripsi brankas untuk sinkron: PBKDF2-HMAC-SHA256 + AES-256-GCM.
/// Format keluaran: base64url(salt16 || nonce12 || ciphertext).
/// @param passphrase kata sandi sinkron pengguna.
/// @param plain data polos brankas.
/// @return teks terenkripsi.
pub fn vault_encrypt(passphrase: &str, plain: &[u8]) -> String {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    let salt = random_bytes(16);
    let nonce = random_bytes(12);
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), &salt, 200_000, &mut key);
    let cipher = Aes256Gcm::new_from_slice(&key).expect("kunci 32 byte");
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce), plain)
        .expect("enkripsi AES-GCM");
    let mut blob = salt;
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ct);
    b64url(&blob)
}

/// Dekripsi brankas sinkron; kata sandi salah menghasilkan None.
/// @param passphrase kata sandi sinkron pengguna.
/// @param text teks terenkripsi format vault_encrypt.
/// @return data polos, atau None.
pub fn vault_decrypt(passphrase: &str, text: &str) -> Option<Vec<u8>> {
    use aes_gcm::{aead::Aead, Aes256Gcm, KeyInit, Nonce};
    let blob = b64url_decode(text)?;
    if blob.len() < 28 {
        return None;
    }
    let (salt, rest) = blob.split_at(16);
    let (nonce, ct) = rest.split_at(12);
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), salt, 200_000, &mut key);
    let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
    cipher.decrypt(Nonce::from_slice(nonce), ct).ok()
}

/// Ambil nilai string satu field JSON sederhana.
/// @param json teks JSON.
/// @param field nama field.
/// @return nilai string field, atau None.
pub fn json_str(json: &str, field: &str) -> Option<String> {
    let pat = format!("\"{field}\"");
    let start = json.find(&pat)? + pat.len();
    let rest = json[start..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}

/// Jalankan curl.exe bawaan Windows dan ambil keluaran standarnya.
/// @param args argumen curl.
/// @return teks keluaran, atau None bila curl gagal.
pub fn curl(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("curl.exe")
        .args(["-s", "--max-time", "30"])
        .args(args)
        .output()
        .ok()?;
    if out.stdout.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Enkode satu nilai formulir URL.
/// @param value nilai polos.
/// @return nilai terenkode persen.
pub fn form_encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Hasil login Google yang berhasil.
pub struct GoogleLogin {
    pub email: String,
    pub refresh_token: String,
}

/// Mulai login Google: buka URL otorisasi lewat callback, tangkap kode
/// di loopback, tukar jadi token, ambil email. Berjalan di utas sendiri.
/// @param client_id OAuth client ID desktop milik pengguna.
/// @param client_secret OAuth client secret desktop milik pengguna.
/// @param open_url pembuka URL otorisasi di tab browser.
/// @return hasil login, atau pesan galat.
pub fn google_login(
    client_id: &str,
    client_secret: &str,
    open_url: impl FnOnce(String),
) -> Result<GoogleLogin, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/");
    let verifier = b64url(&random_bytes(32));
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    let state = b64url(&random_bytes(16));
    let scope = "openid email profile https://www.googleapis.com/auth/drive.appdata";
    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&state={}&access_type=offline&prompt=consent",
        form_encode(client_id),
        form_encode(&redirect),
        form_encode(scope),
        challenge,
        state
    );
    open_url(auth_url);

    listener
        .set_nonblocking(false)
        .map_err(|e| e.to_string())?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    let code = loop {
        if std::time::Instant::now() > deadline {
            return Err("Login Google kehabisan waktu (5 menit).".into());
        }
        let (mut stream, _) = listener.accept().map_err(|e| e.to_string())?;
        let mut buf = [0u8; 8192];
        let n = stream.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let query = req
            .split_whitespace()
            .nth(1)
            .and_then(|p| p.split_once('?').map(|(_, q)| q.to_string()))
            .unwrap_or_default();
        let param = |name: &str| {
            query.split('&').find_map(|kv| {
                kv.split_once('=')
                    .filter(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            })
        };
        let page = "<html><body style=\"font-family:Segoe UI;text-align:center;padding:60px\"><h2>Login selesai</h2><p>Silakan kembali ke Keen Browser, tab ini boleh ditutup.</p></body></html>";
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            page.len(),
            page
        );
        if param("state").as_deref() != Some(state.as_str()) {
            continue;
        }
        match param("code") {
            Some(c) => break c,
            None => return Err("Google tidak memberikan kode otorisasi.".into()),
        }
    };

    let body = format!(
        "code={}&client_id={}&client_secret={}&redirect_uri={}&grant_type=authorization_code&code_verifier={}",
        form_encode(&code),
        form_encode(client_id),
        form_encode(client_secret),
        form_encode(&redirect),
        verifier
    );
    let resp = curl(&[
        "-X", "POST", "https://oauth2.googleapis.com/token",
        "-H", "Content-Type: application/x-www-form-urlencoded",
        "--data", &body,
    ])
    .ok_or("Gagal menukar kode login ke Google.")?;
    let access = json_str(&resp, "access_token")
        .ok_or_else(|| format!("Google menolak login: {}", resp.chars().take(200).collect::<String>()))?;
    let refresh = json_str(&resp, "refresh_token").unwrap_or_default();
    let info = curl(&[
        "-H", &format!("Authorization: Bearer {access}"),
        "https://openidconnect.googleapis.com/v1/userinfo",
    ])
    .ok_or("Gagal membaca profil Google.")?;
    let email = json_str(&info, "email").ok_or("Email Google tidak terbaca.")?;
    Ok(GoogleLogin { email, refresh_token: refresh })
}

/// Segarkan access token dari refresh token.
/// @param client_id OAuth client ID.
/// @param client_secret OAuth client secret.
/// @param refresh_token refresh token tersimpan.
/// @return access token baru, atau None.
pub fn google_refresh(client_id: &str, client_secret: &str, refresh_token: &str) -> Option<String> {
    let body = format!(
        "client_id={}&client_secret={}&refresh_token={}&grant_type=refresh_token",
        form_encode(client_id),
        form_encode(client_secret),
        form_encode(refresh_token)
    );
    let resp = curl(&[
        "-X", "POST", "https://oauth2.googleapis.com/token",
        "-H", "Content-Type: application/x-www-form-urlencoded",
        "--data", &body,
    ])?;
    json_str(&resp, "access_token")
}

/// Nama berkas sinkron di appDataFolder Drive.
pub const SYNC_FILE: &str = "keen-browser-sync.json";

/// Cari id berkas sinkron di appDataFolder.
/// @param access access token Google.
/// @return id berkas, atau None bila belum ada.
pub fn drive_find(access: &str) -> Option<String> {
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?spaces=appDataFolder&q={}&fields=files(id)",
        form_encode(&format!("name='{SYNC_FILE}'"))
    );
    let resp = curl(&["-H", &format!("Authorization: Bearer {access}"), &url])?;
    json_str(&resp, "id")
}

/// Unduh isi berkas sinkron dari Drive.
/// @param access access token Google.
/// @param file_id id berkas Drive.
/// @return isi berkas, atau None.
pub fn drive_download(access: &str, file_id: &str) -> Option<String> {
    let url = format!("https://www.googleapis.com/drive/v3/files/{file_id}?alt=media");
    curl(&["-H", &format!("Authorization: Bearer {access}"), &url])
}

/// Unggah isi berkas sinkron ke Drive (buat baru atau timpa).
/// @param access access token Google.
/// @param existing id berkas lama bila ada.
/// @param content isi JSON sinkron.
/// @return true bila berhasil.
pub fn drive_upload(access: &str, existing: Option<&str>, content: &str) -> bool {
    let tmp = std::env::temp_dir().join("keen-sync-upload.json");
    if std::fs::write(&tmp, content).is_err() {
        return false;
    }
    let tmp_arg = format!("@{}", tmp.display());
    let auth = format!("Authorization: Bearer {access}");
    let result = match existing {
        Some(id) => {
            let url = format!(
                "https://www.googleapis.com/upload/drive/v3/files/{id}?uploadType=media"
            );
            curl(&["-X", "PATCH", "-H", &auth, "-H", "Content-Type: application/json",
                   "--data-binary", &tmp_arg, &url])
        }
        None => {
            let meta = format!(
                "{{\"name\":\"{SYNC_FILE}\",\"parents\":[\"appDataFolder\"]}}"
            );
            curl(&[
                "-X", "POST",
                "-H", &auth,
                "-F", &format!("metadata={meta};type=application/json"),
                "-F", &format!("file={tmp_arg};type=application/json"),
                "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart",
            ])
        }
    };
    let _ = std::fs::remove_file(&tmp);
    result.map(|r| json_str(&r, "id").is_some()).unwrap_or(false)
}
