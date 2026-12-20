//! Fungsi murni tanpa dependensi: normalisasi alamat, escaping, dan format
//! penyimpanan sederhana. Sengaja dipisah agar bisa dites sendiri.

/// Escape teks untuk disisipkan aman ke dalam HTML.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Escape teks menjadi string JSON (termasuk tanda kutip pembungkus).
pub fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            // Cegah penutup </script> dan pemisah baris JS lolos.
            '<' => out.push_str("\\u003c"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Encode komponen URL (persen-encoding) untuk query pencarian.
pub fn encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Decode persen-encoding sederhana; byte tidak valid dibiarkan apa adanya.
pub fn decode_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Escape satu kolom TSV (tab/baris baru/backslash) untuk file penyimpanan.
pub fn escape_tsv(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// Kebalikan `escape_tsv`.
pub fn unescape_tsv(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Ambil host dari URL untuk judul tab cadangan dan favicon.
pub fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    host.split(':').next().unwrap_or(host).to_string()
}

/// Apakah teks tampak seperti alamat IP v4 (boleh dengan port/jalur).
fn is_ipv4(s: &str) -> bool {
    let host = s.split(['/', ':', '?', '#']).next().unwrap_or("");
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Apakah teks tampak seperti nama domain (boleh dengan port/jalur).
fn is_domain(s: &str) -> bool {
    let hostport = s.split(['/', '?', '#']).next().unwrap_or("");
    let host = hostport.split(':').next().unwrap_or("");
    if !host.contains('.') || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    let tld = host.rsplit('.').next().unwrap_or("");
    tld.len() >= 2
        && tld.chars().all(|c| c.is_ascii_alphabetic())
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
}

/// Ubah ketikan address bar menjadi URL: URL utuh, domain, localhost,
/// jalur file Windows, atau pencarian Google.
pub fn normalize_input(input: &str) -> String {
    let s = input.trim();
    if s.is_empty() {
        return "keen://home".to_string();
    }
    let lower = s.to_ascii_lowercase();
    // Skema yang sudah lengkap dibiarkan.
    for scheme in [
        "http://",
        "https://",
        "file://",
        "about:",
        "view-source:",
        "keen://",
        "data:",
        "blob:",
    ] {
        if lower.starts_with(scheme) {
            return s.to_string();
        }
    }
    // Jalur file Windows: C:\... atau \\server\...
    let bytes = s.as_bytes();
    if (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/'))
        || s.starts_with("\\\\")
    {
        let path = s.replace('\\', "/").replace(' ', "%20");
        return if path.starts_with("//") {
            format!("file:{path}")
        } else {
            format!("file:///{path}")
        };
    }
    if s.contains(char::is_whitespace) {
        return search_url(s);
    }
    let host = s.split(['/', ':', '?', '#']).next().unwrap_or("");
    if host == "localhost" || host == "127.0.0.1" || s.starts_with("[::1]") {
        return format!("http://{s}");
    }
    if is_ipv4(s) {
        return format!("http://{s}");
    }
    if is_domain(s) {
        return format!("https://{s}");
    }
    search_url(s)
}

/// URL pencarian Google untuk kata kunci.
pub fn search_url(query: &str) -> String {
    format!(
        "https://www.google.com/search?q={}",
        encode_component(query)
    )
}

/// Nama file unduhan yang belum dipakai: "a.pdf", "a (1).pdf", dst.
pub fn unique_filename(existing: &[String], wanted: &str) -> String {
    if !existing.iter().any(|e| e == wanted) {
        return wanted.to_string();
    }
    let (stem, ext) = match wanted.rfind('.') {
        Some(i) if i > 0 => (&wanted[..i], &wanted[i..]),
        _ => (wanted, ""),
    };
    for n in 1..1000 {
        let candidate = format!("{stem} ({n}){ext}");
        if !existing.iter().any(|e| e == &candidate) {
            return candidate;
        }
    }
    format!("{stem} (1000){ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// URL utuh dan skema khusus tidak diubah.
    #[test]
    fn url_utuh_tetap() {
        assert_eq!(normalize_input("https://example.com/a"), "https://example.com/a");
        assert_eq!(normalize_input("keen://history"), "keen://history");
        assert_eq!(normalize_input("about:blank"), "about:blank");
    }

    /// Domain polos menjadi HTTPS, localhost/IP menjadi HTTP.
    #[test]
    fn domain_dan_lokal() {
        assert_eq!(normalize_input("example.com"), "https://example.com");
        assert_eq!(normalize_input("sub.example.co.id/x?y=1"), "https://sub.example.co.id/x?y=1");
        assert_eq!(normalize_input("localhost:8080/app"), "http://localhost:8080/app");
        assert_eq!(normalize_input("192.168.1.10:3000"), "http://192.168.1.10:3000");
    }

    /// Kata kunci menjadi pencarian, termasuk yang mirip domain tapi ber-spasi.
    #[test]
    fn kata_kunci_jadi_pencarian() {
        assert_eq!(
            normalize_input("cara membuat kopi"),
            "https://www.google.com/search?q=cara%20membuat%20kopi"
        );
        assert_eq!(
            normalize_input("kopi"),
            "https://www.google.com/search?q=kopi"
        );
    }

    /// Jalur file Windows menjadi URL file.
    #[test]
    fn jalur_windows() {
        assert_eq!(
            normalize_input(r"C:\Dokumen\a b.pdf"),
            "file:///C:/Dokumen/a%20b.pdf"
        );
    }

    /// Escaping tidak membocorkan markup atau penutup script.
    #[test]
    fn escaping_aman() {
        assert_eq!(escape_html("<a>&\""), "&lt;a&gt;&amp;&quot;");
        assert!(!escape_json("</script>").contains("</script>"));
        assert_eq!(unescape_tsv(&escape_tsv("a\tb\nc\\d")), "a\tb\nc\\d");
        assert_eq!(decode_component(&encode_component("a b&c=d")), "a b&c=d");
    }

    /// Nama unduhan bentrok diberi nomor urut.
    #[test]
    fn nama_unduhan_unik() {
        let ada = vec!["a.pdf".to_string(), "a (1).pdf".to_string()];
        assert_eq!(unique_filename(&ada, "a.pdf"), "a (2).pdf");
        assert_eq!(unique_filename(&ada, "b.pdf"), "b.pdf");
        assert_eq!(host_of("https://user@sub.example.com:8443/x"), "sub.example.com");
    }
}
