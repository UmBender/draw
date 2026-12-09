//! T192: the Windows `main`, the embedded manifest and the preflight.
//!
//! The manifest and build-script tests read files and run on every OS;
//! the `#[cfg(windows)]` tests run only on the Windows CI job.

#![allow(clippy::expect_used)]

/// The application manifest embedded in `draw.exe`.
const MANIFEST: &str = include_str!("../packaging/windows/draw.manifest");

/// The build script that embeds it.
const BUILD_SCRIPT: &str = include_str!("../build.rs");

/// The `supportedOS` id of Windows 10 and 11.
const WINDOWS_10_ID: &str = "{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}";

#[test]
fn manifest_declares_per_monitor_v2_utf8_and_long_paths() {
    // Arrange / Act / Assert
    for needed in [
        "PerMonitorV2",
        "<activeCodePage>UTF-8</activeCodePage>",
        "<longPathAware>true</longPathAware>",
        WINDOWS_10_ID,
    ] {
        assert!(MANIFEST.contains(needed), "{needed} missing");
    }
    assert!(MANIFEST.trim_start().starts_with("<?xml"), "not XML");
}

#[test]
fn build_script_links_the_manifest_only_for_windows_msvc() {
    // Arrange / Act / Assert
    for needed in [
        "cargo:rerun-if-changed=",
        "draw.manifest",
        "CARGO_CFG_TARGET_OS",
        "CARGO_CFG_TARGET_ENV",
        "\"windows\"",
        "\"msvc\"",
        "cargo:rustc-link-arg-bins=/MANIFEST:EMBED",
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:",
    ] {
        assert!(BUILD_SCRIPT.contains(needed), "{needed} missing");
    }
    // The target is read from the environment, not from the host cfg.
    assert!(!BUILD_SCRIPT.contains("cfg!(windows)"));
    assert!(!BUILD_SCRIPT.contains("#[cfg(windows)]"));
}

#[cfg(windows)]
#[test]
fn draw_exe_prints_the_version_in_a_console() {
    // Arrange / Act
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_draw"))
        .arg("--version")
        .output()
        .expect("draw.exe starts");

    // Assert
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    assert!(
        stdout.contains(&format!("draw {}", env!("CARGO_PKG_VERSION"))),
        "{stdout}"
    );
}

#[cfg(windows)]
#[test]
fn draw_exe_has_the_manifest() {
    // Arrange
    let bytes = std::fs::read(env!("CARGO_BIN_EXE_draw")).expect("draw.exe is readable");

    // Act
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|window| window == needle);

    // Assert
    assert!(has(b"PerMonitorV2"));
    assert!(has(b"UTF-8"));
}

#[cfg(windows)]
#[test]
fn windows_preflight_passes_on_the_ci_runner() {
    use draw::shell::preflight::{
        GpuChoice, MIN_WINDOWS_BUILD, WindowsVersion, check_windows_version, choose_gpu,
    };
    use draw_gfx::gpu::d3d11::{D3d11Gpu, D3d11Options};
    use draw_sys::win32::Win32Platform;

    // Arrange
    let (major, minor, build) = Win32Platform::os_version();
    let version = WindowsVersion {
        major,
        minor,
        build,
    };

    // Act
    let checked = check_windows_version(version);
    let choice = choose_gpu(false, |gpu| {
        D3d11Gpu::new(D3d11Options {
            warp: gpu == GpuChoice::Warp,
            debug: false,
        })
        .map(drop)
        .map_err(|error| error.to_string())
    });

    // Assert
    assert!(
        major > 10 || (major == 10 && build >= MIN_WINDOWS_BUILD),
        "{version:?}"
    );
    assert_eq!(checked, Ok(()));
    assert!(choice.is_ok(), "{choice:?}");
}
