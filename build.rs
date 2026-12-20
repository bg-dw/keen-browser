//! Tanam ikon dan info versi ke .exe Windows lewat resource.rc.
//! Bila alat resource tidak tersedia, build tetap jalan tanpa ikon
//! (ikon jendela saat runtime tetap digambar kode utama).

use std::path::PathBuf;
use std::process::Command;

/// Jalankan perintah dan kembalikan true bila berhasil.
fn run(cmd: &mut Command) -> bool {
    matches!(cmd.status(), Ok(status) if status.success())
}

/// Titik masuk build script: hanya bekerja untuk target Windows.
fn main() {
    println!("cargo:rerun-if-changed=resource.rc");
    println!("cargo:rerun-if-changed=assets/keen.ico");
    println!("cargo:rerun-if-changed=build.rs");

    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());

    if target.contains("gnu") {
        // Cross-compile mingw: windres menghasilkan objek COFF.
        let windres = if target.starts_with("i686") {
            "i686-w64-mingw32-windres"
        } else {
            "x86_64-w64-mingw32-windres"
        };
        let obj = out_dir.join("resource.o");
        let ok = run(Command::new(windres)
            .arg("resource.rc")
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&obj));
        if ok {
            println!("cargo:rustc-link-arg={}", obj.display());
        } else {
            println!("cargo:warning=windres gagal, exe dibangun tanpa ikon resource");
        }
    } else if target.contains("msvc") {
        // Build di Windows: rc.exe dari Windows SDK menghasilkan .res.
        let res = out_dir.join("resource.res");
        let ok = run(Command::new("rc")
            .arg("/nologo")
            .arg(format!("/fo{}", res.display()))
            .arg("resource.rc"));
        if ok {
            println!("cargo:rustc-link-arg={}", res.display());
        } else {
            println!("cargo:warning=rc.exe tidak ditemukan, exe dibangun tanpa ikon resource");
        }
    }
}
