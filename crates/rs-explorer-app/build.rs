use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=../../assets/rs-explorer.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let rc_file = manifest_dir.join("resources").join("app.rc");
    let ico_file = manifest_dir
        .join("..")
        .join("..")
        .join("assets")
        .join("rs-explorer.ico");
    if !rc_file.is_file() || !ico_file.is_file() {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let res_file = out_dir.join("rs-explorer.res");
    let ver_major: u16 = env::var("CARGO_PKG_VERSION_MAJOR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let ver_minor: u16 = env::var("CARGO_PKG_VERSION_MINOR")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let ver_patch: u16 = env::var("CARGO_PKG_VERSION_PATCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let ver_str = format!("{ver_major}.{ver_minor}.{ver_patch}.0");
    let ver_header = out_dir.join("version_defines.h");
    let header_body = format!(
        "#define RS_VER_MAJOR {ver_major}\n#define RS_VER_MINOR {ver_minor}\n#define RS_VER_PATCH {ver_patch}\n#define RS_VER_STR \"{ver_str}\"\n"
    );
    if let Err(err) = std::fs::write(&ver_header, header_body) {
        println!(
            "cargo:warning=failed to write version_defines.h ({err}); skipping embedded resources"
        );
        return;
    }

    // Choose `rc.exe` matching the build HOST architecture (not TARGET), so cross-compiling
    // ARM64 on an x64 host invokes a runnable `x64\rc.exe` (.res output is arch-independent).
    let host = env::var("HOST").unwrap_or_default();
    let host_arch = if host.starts_with("aarch64") {
        "arm64"
    } else if host.starts_with("i686") || host.starts_with("i586") {
        "x86"
    } else {
        "x64"
    };

    let Some(rc_exe) = find_rc_exe(host_arch) else {
        println!("cargo:warning=Windows SDK rc.exe not found; skipping embedded application icon");
        return;
    };

    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/c65001")
        .arg("/I")
        .arg(&out_dir)
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status();

    match status {
        Ok(st) if st.success() && res_file.is_file() => {
            println!(
                "cargo:rustc-link-arg-bin=rs-explorer={}",
                res_file.display()
            );
        }
        Ok(st) => {
            println!("cargo:warning=rc.exe exited with status {st}; skipping embedded app icon");
        }
        Err(err) => {
            println!("cargo:warning=failed to invoke rc.exe ({err}); skipping embedded app icon");
        }
    }
}

fn find_rc_exe(host_arch: &str) -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = std::fs::read_dir(kits_root).ok()?;
    let version_dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    let search_order: &[&str] = if host_arch == "arm64" {
        &["arm64", "x64"]
    } else {
        &[host_arch, "x64"]
    };
    for arch in search_order {
        let mut candidates: Vec<PathBuf> = version_dirs
            .iter()
            .map(|dir| dir.join(arch).join("rc.exe"))
            .filter(|p| p.is_file())
            .collect();
        candidates.sort();
        if let Some(found) = candidates.pop() {
            return Some(found);
        }
    }
    None
}
