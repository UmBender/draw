//! Packaging checks that need no packaging tools (T27, T193): Linux library
//! and desktop metadata checks, plus Windows PE/WiX/manifest/workflow checks.

use std::path::Path;

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

#[allow(dead_code)]
fn read_bytes(path: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn crate_version() -> String {
    read("Cargo.toml")
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.split('"').next())
        .map_or_else(|| panic!("version in Cargo.toml"), str::to_owned)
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

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::{read, toml_table};
    use draw::shell::app::WM_CLASS;
    use draw::shell::preflight::{RUNTIME_LIBS, Role, RuntimeLib, parse_runtime_libs};

    const APP_ID: &str = "io.github.UmBender.draw";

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
} // mod linux

// ---- T193: Windows packaging, hardening, signing, and manifests ------------

mod pe {
    #[allow(dead_code)]
    #[derive(Debug)]
    pub struct PeInfo {
        pub dll_characteristics: u16,
        pub ex_dll_characteristics: u32,
        pub imports: Vec<String>,
        pub has_group_icon: bool,
        pub has_version_info: bool,
    }

    fn read_u16(bytes: &[u8], off: usize) -> Result<u16, String> {
        let slice = bytes
            .get(off..off + 2)
            .ok_or_else(|| format!("unexpected EOF reading u16 at {off:#x}"))?;
        Ok(u16::from_le_bytes([slice[0], slice[1]]))
    }

    fn read_u32(bytes: &[u8], off: usize) -> Result<u32, String> {
        let slice = bytes
            .get(off..off + 4)
            .ok_or_else(|| format!("unexpected EOF reading u32 at {off:#x}"))?;
        Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    struct Section {
        virtual_size: u32,
        virtual_address: u32,
        size_of_raw_data: u32,
        pointer_to_raw_data: u32,
    }

    fn rva_to_offset(sections: &[Section], rva: u32) -> Option<usize> {
        for sec in sections {
            let span = sec.virtual_size.max(sec.size_of_raw_data);
            if rva >= sec.virtual_address && rva < sec.virtual_address.saturating_add(span) {
                let delta = rva - sec.virtual_address;
                if delta < sec.size_of_raw_data {
                    return Some((sec.pointer_to_raw_data + delta) as usize);
                }
            }
        }
        None
    }

    fn read_c_string(bytes: &[u8], off: usize) -> Result<String, String> {
        let tail = bytes
            .get(off..)
            .ok_or_else(|| format!("string offset {off:#x} out of bounds"))?;
        let end = tail
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| format!("unterminated string at {off:#x}"))?;
        Ok(String::from_utf8_lossy(&tail[..end]).into_owned())
    }

    fn parse_ex_dll_characteristics(
        bytes: &[u8],
        sections: &[Section],
        dbg_rva: u32,
        dbg_size: u32,
    ) -> Result<u32, String> {
        if dbg_rva == 0 || dbg_size < 28 {
            return Ok(0);
        }
        let Some(dbg_off) = rva_to_offset(sections, dbg_rva) else {
            return Ok(0);
        };
        let mut ex_dll_characteristics = 0u32;
        let count = (dbg_size as usize) / 28;
        for i in 0..count {
            let entry = dbg_off + i * 28;
            if entry + 28 > bytes.len() {
                break;
            }
            let dbg_type = read_u32(bytes, entry + 12)?;
            let data_size = read_u32(bytes, entry + 16)?;
            let raw_ptr = read_u32(bytes, entry + 24)?;
            if dbg_type == 20 && data_size >= 4 {
                let data_off = if raw_ptr != 0 {
                    Some(raw_ptr as usize)
                } else {
                    let raw_rva = read_u32(bytes, entry + 20)?;
                    rva_to_offset(sections, raw_rva)
                };
                if let Some(off) = data_off {
                    ex_dll_characteristics = read_u32(bytes, off)?;
                }
            }
        }
        Ok(ex_dll_characteristics)
    }

    fn parse_imports(
        bytes: &[u8],
        sections: &[Section],
        imp_rva: u32,
        imp_size: u32,
    ) -> Result<Vec<String>, String> {
        if imp_rva == 0 || imp_size < 20 {
            return Ok(Vec::new());
        }
        let Some(imp_off) = rva_to_offset(sections, imp_rva) else {
            return Ok(Vec::new());
        };
        let mut imports = Vec::new();
        let mut idx = 0usize;
        loop {
            let entry = imp_off + idx * 20;
            if entry + 20 > bytes.len() {
                break;
            }
            let name_rva = read_u32(bytes, entry + 12)?;
            if name_rva == 0 {
                break;
            }
            if let Some(name_off) = rva_to_offset(sections, name_rva) {
                imports.push(read_c_string(bytes, name_off)?);
            }
            idx += 1;
        }
        Ok(imports)
    }

    fn parse_resources(
        bytes: &[u8],
        sections: &[Section],
        res_rva: u32,
        res_size: u32,
    ) -> Result<(bool, bool), String> {
        if res_rva == 0 || res_size < 16 {
            return Ok((false, false));
        }
        let Some(res_off) = rva_to_offset(sections, res_rva) else {
            return Ok((false, false));
        };
        if res_off + 16 > bytes.len() {
            return Ok((false, false));
        }
        let mut has_group_icon = false;
        let mut has_version_info = false;
        let num_named = read_u16(bytes, res_off + 12)? as usize;
        let num_id = read_u16(bytes, res_off + 14)? as usize;
        for i in num_named..num_named + num_id {
            let entry = res_off + 16 + i * 8;
            if entry + 8 > bytes.len() {
                break;
            }
            match read_u32(bytes, entry)? {
                14 => has_group_icon = true,
                16 => has_version_info = true,
                _ => {}
            }
        }
        Ok((has_group_icon, has_version_info))
    }

    #[allow(dead_code)]
    pub fn parse_pe32_plus(bytes: &[u8]) -> Result<PeInfo, String> {
        if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
            return Err("missing MZ header".into());
        }
        let pe = read_u32(bytes, 0x3C)? as usize;
        if bytes.get(pe..pe + 4) != Some(b"PE\0\0") {
            return Err("missing PE signature".into());
        }

        let coff = pe + 4;
        let num_sections = read_u16(bytes, coff + 2)? as usize;
        let opt_size = read_u16(bytes, coff + 16)? as usize;
        let opt = coff + 20;
        if opt + opt_size > bytes.len() || opt_size < 112 {
            return Err("truncated PE optional header".into());
        }
        let magic = read_u16(bytes, opt)?;
        if magic != 0x020B {
            return Err(format!("not PE32+ (magic {magic:#06x})"));
        }

        let dll_characteristics = read_u16(bytes, opt + 70)?;
        let num_dirs = (read_u32(bytes, opt + 108)? as usize).min((opt_size - 112) / 8);
        let data_dir = |idx: usize| -> Result<(u32, u32), String> {
            if idx >= num_dirs {
                return Ok((0, 0));
            }
            let base = opt + 112 + idx * 8;
            Ok((read_u32(bytes, base)?, read_u32(bytes, base + 4)?))
        };

        let sec_base = opt + opt_size;
        let mut sections = Vec::with_capacity(num_sections);
        for i in 0..num_sections {
            let s = sec_base + i * 40;
            if s + 40 > bytes.len() {
                return Err("truncated section table".into());
            }
            sections.push(Section {
                virtual_size: read_u32(bytes, s + 8)?,
                virtual_address: read_u32(bytes, s + 12)?,
                size_of_raw_data: read_u32(bytes, s + 16)?,
                pointer_to_raw_data: read_u32(bytes, s + 20)?,
            });
        }

        let (dbg_rva, dbg_size) = data_dir(6)?;
        let ex_dll_characteristics =
            parse_ex_dll_characteristics(bytes, &sections, dbg_rva, dbg_size)?;

        let (imp_rva, imp_size) = data_dir(1)?;
        let imports = parse_imports(bytes, &sections, imp_rva, imp_size)?;

        let (res_rva, res_size) = data_dir(2)?;
        let (has_group_icon, has_version_info) =
            parse_resources(bytes, &sections, res_rva, res_size)?;

        Ok(PeInfo {
            dll_characteristics,
            ex_dll_characteristics,
            imports,
            has_group_icon,
            has_version_info,
        })
    }
}

fn is_40_hex(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_64_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn workflow_uses(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let rest = line
                .trim_start()
                .trim_start_matches("- ")
                .strip_prefix("uses:")?;
            Some(rest.split('#').next()?.trim().to_owned())
        })
        .collect()
}

#[test]
fn cargo_config_hardens_windows_target() {
    // Arrange
    let config = read(".cargo/config.toml");
    let win_table = toml_table(&config, "target.x86_64-pc-windows-msvc");
    let joined = win_table.join("\n");

    // Assert
    assert!(
        joined.contains("+crt-static"),
        "Windows target must enable +crt-static"
    );
    assert!(
        joined.contains("control-flow-guard"),
        "Windows target must enable control-flow-guard"
    );
    assert!(
        joined.contains("/CETCOMPAT"),
        "Windows target must enable /CETCOMPAT"
    );

    let build_table = toml_table(&config, "build").join("\n");
    assert!(
        !build_table.contains("+crt-static")
            && !build_table.contains("control-flow-guard")
            && !build_table.contains("/CETCOMPAT"),
        "Windows hardening flags must only apply to x86_64-pc-windows-msvc"
    );
}

#[test]
fn pe_header_parser_detects_cfg_cet_and_imports() {
    // Arrange: synthetic PE32+ image with 1 .rdata section at RVA 0x1000 / file offset 0x200
    let mut img = vec![0u8; 0x500];
    img[0..2].copy_from_slice(b"MZ");
    img[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    let pe = 0x80usize;
    img[pe..pe + 4].copy_from_slice(b"PE\0\0");
    // COFF header: Machine = 0x8664 (AMD64), NumberOfSections = 1, SizeOfOptionalHeader = 0xF0
    img[pe + 4..pe + 6].copy_from_slice(&0x8664u16.to_le_bytes());
    img[pe + 6..pe + 8].copy_from_slice(&1u16.to_le_bytes());
    img[pe + 20..pe + 22].copy_from_slice(&0xF0u16.to_le_bytes());
    // Optional header (PE32+): Magic = 0x020B, DllCharacteristics at +70 = 0x4000 (GUARD_CF)
    let opt = pe + 24;
    img[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
    img[opt + 70..opt + 72].copy_from_slice(&0x4000u16.to_le_bytes());
    img[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
    // DataDirectory[1] (Import) at opt + 112 + 8: RVA 0x1040, Size 60
    img[opt + 120..opt + 124].copy_from_slice(&0x1040u32.to_le_bytes());
    img[opt + 124..opt + 128].copy_from_slice(&60u32.to_le_bytes());
    // DataDirectory[6] (Debug) at opt + 112 + 48: RVA 0x1000, Size 28
    img[opt + 160..opt + 164].copy_from_slice(&0x1000u32.to_le_bytes());
    img[opt + 164..opt + 168].copy_from_slice(&28u32.to_le_bytes());
    // Section header .rdata
    let sec = opt + 0xF0;
    img[sec..sec + 8].copy_from_slice(b".rdata\0\0");
    img[sec + 8..sec + 12].copy_from_slice(&0x300u32.to_le_bytes()); // VirtualSize
    img[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // VirtualAddress
    img[sec + 16..sec + 20].copy_from_slice(&0x300u32.to_le_bytes()); // SizeOfRawData
    img[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes()); // PointerToRawData

    // Debug directory at file 0x200 (RVA 0x1000): Type = 20 (EX_DLLCHARACTERISTICS)
    let dbg = 0x200usize;
    img[dbg + 12..dbg + 16].copy_from_slice(&20u32.to_le_bytes());
    img[dbg + 16..dbg + 20].copy_from_slice(&4u32.to_le_bytes());
    img[dbg + 20..dbg + 24].copy_from_slice(&0x1020u32.to_le_bytes());
    img[dbg + 24..dbg + 28].copy_from_slice(&0x220u32.to_le_bytes());
    img[0x220..0x224].copy_from_slice(&0x0001u32.to_le_bytes()); // CET_COMPAT

    // Import descriptors at file 0x240 (RVA 0x1040): 2 entries + null
    img[0x240 + 12..0x240 + 16].copy_from_slice(&0x1090u32.to_le_bytes());
    img[0x240 + 20 + 12..0x240 + 20 + 16].copy_from_slice(&0x10A0u32.to_le_bytes());
    img[0x290..0x29D].copy_from_slice(b"KERNEL32.dll\0");
    img[0x2A0..0x2AB].copy_from_slice(b"USER32.dll\0");

    // Act
    let info = pe::parse_pe32_plus(&img).unwrap_or_else(|e| panic!("valid synthetic PE32+: {e}"));

    // Assert
    assert_ne!(info.dll_characteristics & 0x4000, 0, "GUARD_CF missing");
    assert_ne!(
        info.ex_dll_characteristics & 0x0001,
        0,
        "CET_COMPAT missing"
    );
    assert_eq!(info.imports, vec!["KERNEL32.dll", "USER32.dll"]);
}

#[test]
fn wix_manifest_installs_per_user_and_registers_draw_assoc() {
    // Arrange
    let wxs = read("packaging/windows/draw.wxs");

    // Assert
    for needle in [
        "Scope=\"perUser\"",
        "LocalAppDataFolder",
        "ProgramMenuFolder",
        "HKCU",
        ".draw",
        "UmBender.draw.1",
        "\"%1\"",
        "UpgradeCode",
    ] {
        assert!(wxs.contains(needle), "draw.wxs lacks {needle}");
    }
}

#[test]
fn release_windows_workflow_pins_shas_and_verifies_signatures() {
    // Arrange
    let wf = read(".github/workflows/release-windows.yml");
    let used = workflow_uses(&wf);

    // Assert
    assert!(!used.is_empty(), "release-windows.yml has no uses: steps");
    for action in &used {
        let sha = action
            .split_once('@')
            .map_or_else(|| panic!("unpinned action: {action}"), |(_, s)| s);
        assert!(is_40_hex(sha), "action not pinned to 40-hex SHA: {action}");
    }
    for needle in [
        "wix build",
        "SIGNPATH_API_TOKEN",
        "SIGNPATH_ORGANIZATION_ID",
        "SIGNPATH_PROJECT_SLUG",
        "SIGNPATH_SIGNING_POLICY_SLUG",
        "signtool verify /pa",
        "draw.pdb",
    ] {
        assert!(wf.contains(needle), "release-windows.yml lacks {needle}");
    }
}

/// The steps of a workflow, each as the text from its `      - ` line up to the
/// next one (T215). A step is found by the `name:` it carries.
fn workflow_steps(text: &str) -> Vec<String> {
    let mut steps: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.starts_with("      - ") {
            steps.push(String::new());
        }
        if let Some(step) = steps.last_mut() {
            step.push_str(line);
            step.push('\n');
        }
    }
    steps
}

/// The steps whose `name:` starts with `prefix`.
fn steps_named<'a>(steps: &'a [String], prefix: &str) -> Vec<&'a String> {
    steps
        .iter()
        .filter(|step| {
            step.lines().any(|line| {
                let line = line.trim_start().trim_start_matches("- ");
                line.strip_prefix("name:")
                    .is_some_and(|name| name.trim().starts_with(prefix))
            })
        })
        .collect()
}

/// The one step named `prefix`.
fn the_step<'a>(steps: &'a [String], prefix: &str) -> &'a String {
    let found = steps_named(steps, prefix);
    assert_eq!(found.len(), 1, "expected one step named {prefix:?}");
    found.first().copied().unwrap_or_else(|| unreachable!())
}

fn step_has_line(step: &str, wanted: &str) -> bool {
    step.lines().any(|line| line.trim() == wanted)
}

const ON_TAG: &str = "if: startsWith(github.ref, 'refs/tags/v')";
const OFF_TAG: &str = "if: ${{ !startsWith(github.ref, 'refs/tags/v') }}";

#[test]
fn release_windows_signs_every_tag() {
    // Arrange
    let wf = read(".github/workflows/release-windows.yml");
    let steps = workflow_steps(&wf);

    // Act
    let sign = the_step(&steps, "Sign draw.exe and MSI via SignPath Foundation");
    let verify = the_step(&steps, "Verify Authenticode signatures");

    // Assert
    assert!(step_has_line(sign, ON_TAG), "signing must run on tags only");
    assert!(
        step_has_line(verify, ON_TAG),
        "the signature check must run on tags only"
    );
    assert!(
        step_has_line(sign, "if (-not $env:SIGNPATH_API_TOKEN) {")
            && sign.contains("throw \"SIGNPATH_API_TOKEN secret is not configured\""),
        "a tag without the secret must still fail the run"
    );
}

#[test]
fn release_windows_rehearsal_publishes_nothing() {
    // Arrange
    let wf = read(".github/workflows/release-windows.yml");
    let steps = workflow_steps(&wf);

    // Act
    let attach = the_step(&steps, "Attach packages to GitHub Release");
    let upload = the_step(&steps, "Upload Windows release packages");
    let releasing: Vec<&String> = steps
        .iter()
        .filter(|step| step.contains("gh release"))
        .collect();
    let artifact_name = upload
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("name: ${{"))
        .unwrap_or_else(|| panic!("the upload step names its artifact with an expression"));

    // Assert
    assert!(
        step_has_line(attach, ON_TAG),
        "attach to a release on tags only"
    );
    assert_eq!(releasing.len(), 1, "only one step may run `gh release`");
    assert!(
        releasing.iter().all(|step| step_has_line(step, ON_TAG)),
        "`gh release` must only run on tags"
    );
    assert!(
        artifact_name.contains("startsWith(github.ref, 'refs/tags/v')")
            && artifact_name.contains("'draw-windows-x86_64'")
            && artifact_name.contains("'draw-windows-x86_64-unsigned'"),
        "artifact name must tell a rehearsal from a release: {artifact_name}"
    );
}

#[test]
fn release_windows_rehearsal_skips_only_the_signature_test() {
    // Arrange
    let wf = read(".github/workflows/release-windows.yml");
    let steps = workflow_steps(&wf);
    let base = "cargo test --test packaging -- --ignored --test-threads=1";

    // Act
    let test_steps = steps_named(&steps, "Run Windows packaging verification tests");
    let on_tag: Vec<&&String> = test_steps
        .iter()
        .filter(|step| step_has_line(step, ON_TAG))
        .collect();
    let off_tag: Vec<&&String> = test_steps
        .iter()
        .filter(|step| step_has_line(step, OFF_TAG))
        .collect();

    // Assert
    assert_eq!(test_steps.len(), 2, "one test step per kind of run");
    assert_eq!(on_tag.len(), 1, "one test step runs on tags");
    assert_eq!(off_tag.len(), 1, "one test step runs outside tags");
    assert!(
        on_tag.iter().all(|step| step_has_line(step, base)),
        "on a tag the packaging tests run without any skip"
    );
    let rehearsal = format!("{base} --skip release_artifacts_are_signed");
    assert!(
        off_tag.iter().all(|step| step_has_line(step, &rehearsal)),
        "outside a tag only the signature test is skipped"
    );
    assert_eq!(wf.matches("--skip").count(), 1, "no other --skip exists");
}

#[test]
fn windows_manifests_match_the_release() {
    // Arrange
    let version = crate_version();
    let release_prefix = format!("https://github.com/UmBender/draw/releases/download/v{version}/");

    let winget_ver = read("packaging/windows/winget/UmBender.draw.yaml");
    let winget_inst = read("packaging/windows/winget/UmBender.draw.installer.yaml");
    let winget_loc = read("packaging/windows/winget/UmBender.draw.locale.en-US.yaml");
    let scoop = read("packaging/windows/scoop/draw.json");

    // Assert
    for (name, text) in [
        ("UmBender.draw.yaml", &winget_ver),
        ("UmBender.draw.installer.yaml", &winget_inst),
        ("UmBender.draw.locale.en-US.yaml", &winget_loc),
    ] {
        assert!(
            text.contains(&format!("PackageVersion: {version}")),
            "{name} PackageVersion drifted from {version}"
        );
    }
    assert!(
        winget_inst.contains(&release_prefix),
        "winget installer lacks release URL {release_prefix}"
    );
    let winget_sha = winget_inst
        .lines()
        .find_map(|l| l.trim().strip_prefix("InstallerSha256:"))
        .map_or_default(str::trim);
    assert!(
        is_64_hex(winget_sha),
        "winget InstallerSha256 is not 64-hex: {winget_sha:?}"
    );

    assert!(
        scoop.contains(&format!("\"version\": \"{version}\"")),
        "scoop draw.json version drifted from {version}"
    );
    assert!(
        scoop.contains(&release_prefix),
        "scoop draw.json lacks release URL {release_prefix}"
    );
    let scoop_sha = scoop
        .lines()
        .find_map(|l| l.trim().strip_prefix("\"hash\":"))
        .map_or_default(|s| s.trim().trim_matches(|c| c == '"' || c == ','));
    assert!(
        is_64_hex(scoop_sha),
        "scoop hash is not 64-hex: {scoop_sha:?}"
    );
}

#[test]
fn windows_icon_is_valid_ico_with_multiple_sizes() {
    // Arrange
    let bytes = read_bytes("packaging/windows/draw.ico");
    assert!(bytes.len() >= 6, "draw.ico too small");
    assert_eq!(u16::from_le_bytes([bytes[0], bytes[1]]), 0, "reserved != 0");
    assert_eq!(
        u16::from_le_bytes([bytes[2], bytes[3]]),
        1,
        "type != 1 (ICO)"
    );
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    assert!(count >= 3, "expected at least 3 icon sizes, got {count}");
    assert!(bytes.len() >= 6 + count * 16, "truncated ICO directory");

    // Act
    let mut sizes = Vec::new();
    for i in 0..count {
        let entry = &bytes[6 + i * 16..6 + (i + 1) * 16];
        let w = if entry[0] == 0 {
            256
        } else {
            u16::from(entry[0])
        };
        let h = if entry[1] == 0 {
            256
        } else {
            u16::from(entry[1])
        };
        let data_size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        assert!(data_size > 0, "empty icon entry {i}");
        assert!(
            offset
                .checked_add(data_size)
                .is_some_and(|end| end <= bytes.len()),
            "icon entry {i} out of bounds"
        );
        sizes.push((w, h));
    }

    // Assert
    for expected in [(48, 48), (128, 128), (256, 256)] {
        assert!(sizes.contains(&expected), "draw.ico missing {expected:?}");
    }
}

#[test]
fn windows_rc_references_icon_and_version_macros() {
    // Arrange
    let rc = read("packaging/windows/draw.rc");

    // Assert
    for needle in [
        "draw.ico",
        "VS_VERSION_INFO",
        "DRAW_VERSION_CSV",
        "DRAW_VERSION_STR",
    ] {
        assert!(rc.contains(needle), "draw.rc lacks {needle}");
    }
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Windows release CI only"]
fn release_exe_has_cfg_and_cet_compat() {
    let exe =
        std::env::var("DRAW_RELEASE_EXE").unwrap_or_else(|_| "target/release/draw.exe".into());
    let bytes = std::fs::read(&exe).unwrap_or_else(|e| panic!("{exe}: {e}"));
    let info = pe::parse_pe32_plus(&bytes).unwrap_or_else(|e| panic!("parse draw.exe PE32+: {e}"));
    assert_ne!(info.dll_characteristics & 0x4000, 0, "GUARD_CF missing");
    assert_ne!(
        info.ex_dll_characteristics & 0x0001,
        0,
        "CET_COMPAT missing"
    );
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Windows release CI only"]
fn release_exe_imports_only_system_dlls() {
    let exe =
        std::env::var("DRAW_RELEASE_EXE").unwrap_or_else(|_| "target/release/draw.exe".into());
    let bytes = std::fs::read(&exe).unwrap_or_else(|e| panic!("{exe}: {e}"));
    let info = pe::parse_pe32_plus(&bytes).unwrap_or_else(|e| panic!("parse draw.exe PE32+: {e}"));
    for dll in &info.imports {
        let lower = dll.to_ascii_lowercase();
        assert!(
            !lower.starts_with("vcruntime")
                && !lower.starts_with("ucrtbase")
                && !lower.starts_with("api-ms-win-crt-"),
            "unexpected CRT DLL import: {dll}"
        );
    }
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Windows release CI only"]
fn release_exe_is_under_the_limit() {
    let exe =
        std::env::var("DRAW_RELEASE_EXE").unwrap_or_else(|_| "target/release/draw.exe".into());
    let len = std::fs::metadata(&exe)
        .unwrap_or_else(|e| panic!("{exe}: {e}"))
        .len();
    assert!(
        len <= 20 * 1024 * 1024,
        "draw.exe is {len} bytes (> 20 MiB)"
    );
}

#[cfg(target_os = "windows")]
fn win_cmd(program: &str) -> std::process::Command {
    std::process::Command::new(program)
}

/// Absolute path of the MSI with backslashes: `msiexec` rejects relative paths
/// and forward slashes with exit code 1619.
#[cfg(target_os = "windows")]
fn release_msi_path() -> String {
    let msi = std::env::var("DRAW_RELEASE_MSI")
        .unwrap_or_else(|e| panic!("DRAW_RELEASE_MSI must be set: {e}"));
    let cwd = std::env::current_dir().unwrap_or_else(|e| panic!("current dir: {e}"));
    cwd.join(msi).to_string_lossy().replace('/', "\\")
}

#[cfg(target_os = "windows")]
fn msiexec(flag: &str, msi: &str) -> std::process::ExitStatus {
    win_cmd("msiexec")
        .args([flag, msi, "/qn"])
        .status()
        .unwrap_or_else(|e| panic!("run msiexec {flag}: {e}"))
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Windows release CI only"]
fn msi_installs_and_uninstalls_per_user() {
    let msi = release_msi_path();
    let install = msiexec("/i", &msi);
    assert!(install.success(), "msiexec /i failed: {install}");

    let local_app_data =
        std::env::var("LOCALAPPDATA").unwrap_or_else(|e| panic!("LOCALAPPDATA: {e}"));
    let installed_exe = Path::new(&local_app_data).join("Programs\\draw\\draw.exe");
    assert!(installed_exe.is_file(), "installed draw.exe missing");

    let app_data = std::env::var("APPDATA").unwrap_or_else(|e| panic!("APPDATA: {e}"));
    let shortcut =
        Path::new(&app_data).join("Microsoft\\Windows\\Start Menu\\Programs\\draw\\draw.lnk");
    assert!(shortcut.is_file(), "Start menu shortcut missing");

    let reg = win_cmd("reg")
        .args(["query", r"HKCU\Software\Classes\.draw", "/ve"])
        .output()
        .unwrap_or_else(|e| panic!("query .draw registry: {e}"));
    assert!(reg.status.success(), ".draw registry key missing");
    assert!(
        String::from_utf8_lossy(&reg.stdout).contains("UmBender.draw.1"),
        ".draw ProgId mismatch"
    );

    let uninstall = msiexec("/x", &msi);
    assert!(uninstall.success(), "msiexec /x failed: {uninstall}");
    assert!(!installed_exe.exists(), "draw.exe left after uninstall");
    assert!(
        !shortcut.exists(),
        "Start menu shortcut left after uninstall"
    );
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Windows release CI only"]
fn draw_file_association_opens_draw() {
    // The association is written by the MSI, so install it here: the tests run
    // one at a time, and this one must not depend on the order of the others.
    let msi = release_msi_path();
    let install = msiexec("/i", &msi);
    assert!(install.success(), "msiexec /i failed: {install}");

    let reg = win_cmd("reg")
        .args([
            "query",
            r"HKCU\Software\Classes\UmBender.draw.1\shell\open\command",
            "/ve",
        ])
        .output()
        .unwrap_or_else(|e| panic!("query open command: {e}"));
    let out = String::from_utf8_lossy(&reg.stdout).into_owned();
    let command_ok = reg.status.success() && out.contains("draw.exe") && out.contains("%1");

    // Opening a file would start the window and wait for it to close, which a
    // CI runner cannot do: check that the registered program exists instead.
    let local_app_data =
        std::env::var("LOCALAPPDATA").unwrap_or_else(|e| panic!("LOCALAPPDATA: {e}"));
    let installed_exe = Path::new(&local_app_data).join("Programs\\draw\\draw.exe");
    let exe_there = installed_exe.is_file();

    let uninstall = msiexec("/x", &msi);
    assert!(command_ok, "open command missing or bad: {out}");
    assert!(exe_there, "registered draw.exe missing");
    assert!(uninstall.success(), "msiexec /x failed: {uninstall}");
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Windows release CI only"]
fn release_artifacts_are_signed() {
    let exe =
        std::env::var("DRAW_RELEASE_EXE").unwrap_or_else(|_| "target/release/draw.exe".into());
    let msi = std::env::var("DRAW_RELEASE_MSI")
        .unwrap_or_else(|e| panic!("DRAW_RELEASE_MSI must be set: {e}"));
    for artifact in [exe, msi] {
        let status = win_cmd("signtool")
            .args(["verify", "/pa", &artifact])
            .status()
            .unwrap_or_else(|e| panic!("run signtool verify: {e}"));
        assert!(status.success(), "signtool verify failed for {artifact}");
    }
}

#[cfg(target_os = "windows")]
#[test]
#[ignore = "Windows release CI only"]
fn release_exe_has_icon_and_version() {
    let exe =
        std::env::var("DRAW_RELEASE_EXE").unwrap_or_else(|_| "target/release/draw.exe".into());
    let bytes = std::fs::read(&exe).unwrap_or_else(|e| panic!("{exe}: {e}"));
    let info = pe::parse_pe32_plus(&bytes).unwrap_or_else(|e| panic!("parse draw.exe PE32+: {e}"));
    assert!(info.has_group_icon, "RT_GROUP_ICON missing from draw.exe");
    assert!(info.has_version_info, "RT_VERSION missing from draw.exe");
}
