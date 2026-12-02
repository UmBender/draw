//! The checked-in DXBC is what `fxc` makes of the HLSL sources (T189 AC-5,
//! ADR-T189-1). Runs on the Windows job, where the Windows SDK has `fxc`.
//! It writes what `fxc` made to `target/tmp/dxbc`, which the job uploads
//! as the artifact `dxbc`, so a machine without `fxc` can check it in.
//!
//! Self-contained on purpose: it needs nothing of the crate, so the job can
//! run it alone before the other tests build.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// The shader sources and bytecode.
fn shaders_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders")
}

/// Where this test writes what `fxc` made.
fn output_dir() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("dxbc")
}

/// The `fxc` profile of a source named `<name>.<stage>.hlsl`.
fn profile(file_name: &str) -> Option<&'static str> {
    if file_name.ends_with(".vs.hlsl") {
        Some("vs_4_0")
    } else if file_name.ends_with(".ps.hlsl") {
        Some("ps_4_0")
    } else {
        None
    }
}

/// `fxc`: `$FXC` when set, else the newest one of the Windows 10 SDK.
fn fxc() -> PathBuf {
    if let Some(path) = std::env::var_os("FXC") {
        return PathBuf::from(path);
    }
    let program_files =
        std::env::var_os("ProgramFiles(x86)").unwrap_or_else(|| "C:\\Program Files (x86)".into());
    let bin = Path::new(&program_files).join("Windows Kits\\10\\bin");
    let mut found: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(&bin)
        .unwrap_or_else(|e| panic!("{}: {e}", bin.display()))
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let version: Vec<u32> = name.split('.').map_while(|p| p.parse().ok()).collect();
            let path = entry.path().join("x64\\fxc.exe");
            (version.len() == 4 && path.is_file()).then_some((version, path))
        })
        .collect();
    found.sort();
    found
        .pop()
        .map(|(_, path)| path)
        .unwrap_or_else(|| panic!("no fxc.exe under {}", bin.display()))
}

/// Every `.hlsl` source with its profile, sorted by name.
fn sources() -> Vec<(String, &'static str)> {
    let mut sources: Vec<(String, &'static str)> = std::fs::read_dir(shaders_dir())
        .unwrap()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let stem = name.strip_suffix(".hlsl")?.to_owned();
            Some((stem, profile(&name)?))
        })
        .collect();
    sources.sort();
    sources
}

#[test]
fn hlsl_bytecode_matches_the_sources() {
    // Arrange
    let fxc = fxc();
    let out = output_dir();
    std::fs::create_dir_all(&out).unwrap();
    let sources = sources();
    assert_eq!(sources.len(), 3, "{sources:?}");

    // Act: compile every source into `target/tmp/dxbc`.
    let mut differ = Vec::new();
    for (stem, profile) in &sources {
        let made = out.join(format!("{stem}.dxbc"));
        let status = Command::new(&fxc)
            .current_dir(shaders_dir())
            .args(["/nologo", "/O3", "/T", profile, "/E", "main", "/Fo"])
            .arg(&made)
            .arg(format!("{stem}.hlsl"))
            .status()
            .unwrap();
        assert!(status.success(), "fxc failed on {stem}.hlsl");
        let made = std::fs::read(&made).unwrap();
        let checked_in = std::fs::read(shaders_dir().join(format!("{stem}.dxbc")));
        if checked_in.ok().as_ref() != Some(&made) {
            differ.push(stem.clone());
        }
    }

    // Assert
    assert!(
        differ.is_empty(),
        "the checked-in bytecode of {differ:?} is not what {} makes; take it \
         from {} (the Windows job uploads it as the artifact `dxbc`)",
        fxc.display(),
        out.display()
    );
}
