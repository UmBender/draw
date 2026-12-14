//! Packaging checks that need no packaging tools (T27): the library list
//! matches the binary and the package metadata, and the desktop files
//! match the window.

#![cfg(target_os = "linux")]

use std::collections::BTreeSet;
use std::path::Path;

use draw::shell::app::WM_CLASS;
use draw::shell::preflight::{RUNTIME_LIBS, Role, RuntimeLib, parse_runtime_libs};

const APP_ID: &str = "io.github.UmBender.draw";

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn runtime_libs() -> Vec<RuntimeLib> {
    parse_runtime_libs(RUNTIME_LIBS).unwrap_or_else(|err| panic!("runtime-libs: {err}"))
}

/// Packages a package manager must install: `required` and `gl` roles.
fn declared(pick: fn(&RuntimeLib) -> &str) -> BTreeSet<String> {
    runtime_libs()
        .iter()
        .filter(|lib| matches!(lib.role, Role::Required | Role::Gl))
        .map(|lib| pick(lib).to_owned())
        .collect()
}

/// Lines of the TOML table `[name]` up to the next table header.
fn toml_table<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("[{name}]");
    text.lines()
        .skip_while(|line| line.trim() != header)
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// The part of a soname before `.so`: `libX11.so.6` → `libX11`.
fn soname_base(soname: &str) -> &str {
    soname.find(".so").map_or(soname, |end| &soname[..end])
}

/// Every `lib<name>.so` string in `bytes`, as its base `lib<name>`.
fn library_bases(bytes: &[u8]) -> BTreeSet<String> {
    let is_name = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-');
    let mut bases = BTreeSet::new();
    let mut i = 0;
    while let Some(offset) = bytes[i..].windows(3).position(|w| w == b"lib") {
        let start = i + offset;
        let mut end = start + 3;
        while end < bytes.len() && is_name(bytes[end]) && !bytes[end..].starts_with(b".so") {
            end += 1;
        }
        if end > start + 3 && bytes[end..].starts_with(b".so") {
            bases.insert(String::from_utf8_lossy(&bytes[start..end]).into_owned());
        }
        i = start + 3;
    }
    bases
}

#[test]
fn library_bases_finds_packed_strings() {
    // Arrange
    let bytes = b"\0libX11.solibX11.so.6Xfoo libGL.so.1X11 library libxkbcommon.so.0.0.0";

    // Act
    let bases = library_bases(bytes);

    // Assert
    let expected: BTreeSet<String> = ["libGL", "libX11", "libxkbcommon"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(bases, expected);
}

#[test]
fn runtime_libs_names_every_library_the_binary_mentions() {
    // Arrange
    let binary = std::fs::read(env!("CARGO_BIN_EXE_draw")).unwrap_or_default();
    let listed: BTreeSet<&str> = RUNTIME_LIBS
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|word| !word.starts_with('#'))
        .map(soname_base)
        .collect();

    // Act
    let mentioned = library_bases(&binary);

    // Assert
    assert!(
        mentioned.contains("libX11"),
        "scan found nothing: {mentioned:?}"
    );
    let unlisted: Vec<&String> = mentioned
        .iter()
        .filter(|base| !listed.contains(base.as_str()))
        .collect();
    assert!(
        unlisted.is_empty(),
        "add these to packaging/runtime-libs: {unlisted:?}"
    );
}

#[test]
fn deb_depends_match_runtime_libs() {
    // Arrange
    let cargo = read("Cargo.toml");
    let table = toml_table(&cargo, "package.metadata.deb");
    let depends = table
        .iter()
        .find_map(|line| line.strip_prefix("depends = "))
        .unwrap_or_default()
        .trim_matches('"');

    // Act
    let packages: BTreeSet<String> = depends
        .split(',')
        .map(|dep| dep.trim().to_owned())
        .filter(|dep| !dep.is_empty())
        .collect();

    // Assert
    assert_eq!(packages, declared(|lib| &lib.debian));
}

#[test]
fn rpm_requires_match_runtime_libs() {
    // Arrange
    let cargo = read("Cargo.toml");
    let table = toml_table(&cargo, "package.metadata.generate-rpm.requires");

    // Act
    let packages: BTreeSet<String> = table
        .iter()
        .filter_map(|line| line.split_once('='))
        .map(|(name, _)| name.trim().to_owned())
        .collect();

    // Assert
    assert_eq!(packages, declared(|lib| &lib.fedora));
}

#[test]
fn desktop_file_matches_wm_class_and_icon() {
    // Arrange
    let desktop = read(&format!("packaging/{APP_ID}.desktop"));

    // Act
    let entry: Vec<(&str, &str)> = desktop
        .lines()
        .skip_while(|line| line.trim() != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .collect();
    let get = |key: &str| entry.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);

    // Assert
    assert_eq!(get("Type"), Some("Application"));
    assert_eq!(get("Exec"), Some("draw"));
    assert_eq!(get("Icon"), Some(APP_ID));
    assert_eq!(get("StartupWMClass"), Some(WM_CLASS));
    assert!(get("Categories").unwrap_or_default().contains("Graphics"));
}

#[test]
fn metainfo_release_is_crate_version() {
    // Arrange
    let metainfo = read(&format!("packaging/{APP_ID}.metainfo.xml"));

    // Act
    let first_release = metainfo
        .split("<release ")
        .nth(1)
        .and_then(|rest| rest.split("version=\"").nth(1))
        .and_then(|rest| rest.split('"').next());

    // Assert
    assert!(metainfo.contains(&format!("<id>{APP_ID}</id>")));
    assert!(metainfo.contains(&format!(
        "<launchable type=\"desktop-id\">{APP_ID}.desktop</launchable>"
    )));
    assert_eq!(first_release, Some(env!("CARGO_PKG_VERSION")));
}

#[test]
fn icons_have_every_size() {
    // Arrange
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/icons");

    // Act / Assert
    let svg = std::fs::read_to_string(dir.join("draw.svg")).unwrap_or_default();
    assert!(svg.contains("<svg"), "draw.svg is not an SVG");
    for size in [48_u32, 128, 256] {
        let png = std::fs::read(dir.join(format!("draw-{size}.png"))).unwrap_or_default();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "draw-{size}.png");
        let dimension = |at: usize| {
            png.get(at..at + 4)
                .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        };
        assert_eq!(dimension(16), Some(size), "draw-{size}.png width");
        assert_eq!(dimension(20), Some(size), "draw-{size}.png height");
    }
}

#[test]
fn package_script_binary_limit_is_20_mib() {
    // Arrange
    let script = read("scripts/package.sh");

    // Act
    let limit: Vec<&str> = script
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("max_binary_bytes="))
        .collect();

    // Assert: ADR-T82-1 — counted in MiB, set once.
    assert_eq!(limit, ["max_binary_bytes=$((20 * 1024 * 1024))"]);
}

#[test]
fn binary_limit_adr_amends_t29_1_and_names_what_bounds_size() {
    // Arrange / Act
    let adr = read("docs/decisions/ADR-T82-1 Shipped binary limit of 20 MiB.md");

    // Assert
    assert!(adr.contains("amends: [ADR-T29-1]"), "{adr}");
    assert!(adr.contains("20 971 520 bytes"), "{adr}");
    assert!(adr.contains("Start-up time"), "{adr}");
    assert!(adr.contains("per-font guards"), "{adr}");
}

#[test]
fn cargo_has_no_miniquad_or_macroquad() {
    // Arrange
    let manifest = read("Cargo.toml");
    let lock = read("Cargo.lock");

    // Assert: ADR-T127-4 / T149 — miniquad and macroquad are gone.
    assert!(
        !manifest.contains("macroquad"),
        "Cargo.toml still names macroquad"
    );
    assert!(
        !manifest.contains("miniquad"),
        "Cargo.toml still names miniquad"
    );
    assert!(
        !Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("vendor/miniquad")
            .exists(),
        "vendor/miniquad still exists"
    );
    let entry: Vec<&str> = lock
        .split("[[package]]")
        .filter(|block| {
            block.contains("name = \"miniquad\"") || block.contains("name = \"macroquad\"")
        })
        .collect();
    assert!(entry.is_empty(), "{entry:?}");
}

/// Sonames named by the flake: the quoted value of every `soname = "…"`.
fn flake_sonames(flake: &str) -> BTreeSet<String> {
    flake
        .split("soname = \"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn flake_sonames_reads_quoted_values() {
    // Arrange
    let text = "{ soname = \"libA.so.1\"; pkg = a; } { soname = \"libB.so.2\"; }";

    // Act
    let found = flake_sonames(text);

    // Assert
    assert_eq!(found.len(), 2);
    assert!(found.contains("libA.so.1") && found.contains("libB.so.2"));
}

#[test]
fn flake_exposes_package_app_shell_and_overlay() {
    // Arrange
    let flake = read("flake.nix");

    // Act / Assert
    for needle in [
        "packages",
        "apps",
        "devShells",
        "overlays.default",
        "x86_64-linux",
        "aarch64-linux",
        "LD_LIBRARY_PATH",
        "io.github.UmBender.draw",
    ] {
        assert!(flake.contains(needle), "flake.nix lacks {needle}");
    }
    assert!(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("flake.lock")
            .exists()
    );
}

#[test]
fn flake_libraries_match_runtime_libs() {
    // Arrange
    let wanted: BTreeSet<String> = runtime_libs()
        .iter()
        .filter(|lib| {
            matches!(
                lib.role,
                Role::Required | Role::Gl | Role::Wayland | Role::Optional
            )
        })
        .map(|lib| lib.soname.clone())
        .collect();

    // Act
    let named = flake_sonames(&read("flake.nix"));

    // Assert
    assert_eq!(
        named, wanted,
        "flake.nix drifted from packaging/runtime-libs"
    );
}

#[test]
fn flake_toolchain_matches_rust_version() {
    // Arrange
    let cargo = read("Cargo.toml");
    let minimum = cargo
        .lines()
        .find_map(|line| line.strip_prefix("rust-version = \""))
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("rust-version in Cargo.toml"));

    // Act
    let flake = read("flake.nix");

    // Assert
    assert!(
        flake.contains(&format!("rustVersion = \"{minimum}.")),
        "flake.nix rustVersion is not {minimum}.x"
    );
}

#[test]
fn site_install_has_nixos_section() {
    // Arrange
    let install = read("site/src/install.md");

    // Act / Assert
    assert!(install.contains("### Install on NixOS"));
    for needle in [
        "nix run github:UmBender/draw",
        "nix profile install",
        "environment.systemPackages",
    ] {
        assert!(
            install.contains(needle),
            "site/src/install.md lacks {needle}"
        );
    }
}

#[test]
fn aur_pkgbuild_matches_version_and_runtime_libs() {
    let cargo = read("Cargo.toml");
    let version = cargo
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("version in Cargo.toml"));

    let pkgbuild = read("packaging/aur/PKGBUILD");
    let srcinfo = read("packaging/aur/.SRCINFO");
    assert!(
        pkgbuild.contains(&format!("pkgver={version}")),
        "PKGBUILD pkgver drifted from {version}"
    );
    assert!(
        srcinfo.contains(&format!("pkgver = {version}")),
        ".SRCINFO pkgver drifted from {version}"
    );
    for pkg in ["libx11", "libxi", "libxkbcommon", "libglvnd", "wayland"] {
        assert!(
            pkgbuild.contains(&format!("'{pkg}'")),
            "PKGBUILD depends lacks {pkg}"
        );
        assert!(
            srcinfo.contains(&format!("depends = {pkg}")),
            ".SRCINFO depends lacks {pkg}"
        );
    }
}

#[test]
fn fedora_spec_matches_version_and_runtime_libs() {
    let cargo = read("Cargo.toml");
    let version = cargo
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("version in Cargo.toml"));

    let spec = read("packaging/rpm/draw.spec");
    assert!(
        spec.contains(&format!("Version:        {version}")),
        "draw.spec Version drifted from {version}"
    );
    for pkg in declared(|lib| &lib.fedora) {
        assert!(
            spec.contains(&format!("Requires:       {pkg}"))
                || spec.contains(&format!("Recommends:     {pkg}")),
            "draw.spec lacks {pkg}"
        );
    }
}

#[test]
fn flatpak_repo_descriptor_matches_app_id() {
    let repo = read("packaging/flatpak/draw.flatpakrepo");
    assert!(repo.contains("[Flatpak Repo]"));
    assert!(repo.contains("io.github.UmBender.draw"));
    assert!(repo.contains("Url=https://"));
}

#[test]
fn site_install_has_aur_copr_and_flatpak_sections() {
    let install = read("site/src/install.md");
    for needle in [
        "### Install on Arch Linux (AUR)",
        "yay -S draw",
        "### Install on Fedora (COPR)",
        "dnf copr enable",
        "### Install via Flatpak",
        "flatpak remote-add",
        "draw.flatpakrepo",
    ] {
        assert!(
            install.contains(needle),
            "site/src/install.md lacks {needle}"
        );
    }
}

#[test]
fn packaging_scripts_read_icons_by_package_name() {
    for path in [
        "packaging/aur/PKGBUILD",
        "packaging/rpm/draw.spec",
        "packaging/build.sh",
        "scripts/flatpak-repo.sh",
    ] {
        let content = read(path);
        assert!(
            !content.contains("packaging/icons/$app_id")
                && !content.contains("packaging/icons/${app_id}")
                && !content.contains("packaging/icons/%{app_id}")
                && !content.contains(&format!("packaging/icons/{APP_ID}")),
            "{path} reads icons by app_id instead of draw/pkgname"
        );
    }
}
