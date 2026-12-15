//! Build script: embeds `packaging/windows/draw.manifest` (T192) and
//! `packaging/windows/draw.rc` (icon + version resource, T193) in `draw.exe`.
//! Does nothing for other targets.

use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> PathBuf {
    if let Ok(output) = Command::new("rc.exe").arg("/?").output()
        && (output.status.success() || !output.stdout.is_empty() || !output.stderr.is_empty())
    {
        return PathBuf::from("rc.exe");
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        let kits_bin = Path::new(&pf86).join("Windows Kits").join("10").join("bin");
        if let Ok(entries) = std::fs::read_dir(kits_bin) {
            let mut candidates: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("x64").join("rc.exe"))
                .filter(|p| p.is_file())
                .collect();
            candidates.sort();
            if let Some(newest) = candidates.pop() {
                return newest;
            }
        }
    }
    PathBuf::from("rc.exe")
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/windows/draw.manifest");
    println!("cargo:rerun-if-changed=packaging/windows/draw.rc");
    println!("cargo:rerun-if-changed=packaging/windows/draw.ico");

    // The target, not the host: a Linux clippy of the Windows target and a
    // Windows host building for Linux both read the right values.
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" || env != "msvc" {
        return;
    }

    let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") else {
        return;
    };
    let win_dir = Path::new(&dir).join("packaging").join("windows");
    let manifest = win_dir.join("draw.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest.display()
    );

    // Compiling the .rc file requires Windows' rc.exe, which is only available
    // on a Windows host (cross-checking from Linux with `cargo clippy --target
    // x86_64-pc-windows-msvc` does not link a binary).
    if !cfg!(target_os = "windows") {
        return;
    }

    let Ok(out_dir) = std::env::var("OUT_DIR") else {
        return;
    };
    let res_path = Path::new(&out_dir).join("draw.res");
    let rc_path = win_dir.join("draw.rc");

    let major = std::env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into());
    let minor = std::env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".into());
    let patch = std::env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into());
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());

    match Command::new(find_rc_exe())
        .arg("/nologo")
        .arg("/I")
        .arg(&win_dir)
        .arg(format!("/dDRAW_VERSION_CSV={major},{minor},{patch},0"))
        .arg(format!("/dDRAW_VERSION_STR={version}"))
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
    {
        Ok(status) if status.success() => {}
        Ok(status) => {
            eprintln!("rc.exe failed with status {status}");
            std::process::exit(1);
        }
        Err(err) => {
            eprintln!("failed to invoke rc.exe for packaging/windows/draw.rc: {err}");
            std::process::exit(1);
        }
    }

    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}
