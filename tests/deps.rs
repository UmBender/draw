//! Guard: no crate of the workspace has a dependency that `ADR-T127-3`,
//! `ADR-T132-1` and `ADR-T187-2` do not list.

use std::fs;
use std::path::PathBuf;

/// The crate whose root manifest is `Cargo.toml`, and the member crates.
const CRATES: [&str; 5] = ["draw", "draw-types", "draw-core", "draw-gfx", "draw-sys"];

/// The workspace crates; a path dependency may only name one of these.
const OWN: [&str; 5] = CRATES;

/// What each crate may depend on at run time (ADR-T132-1).
fn runtime_allowed(krate: &str) -> &'static [&'static str] {
    match krate {
        "draw" => &[
            "fontdue",
            "png",
            "ttf-parser",
            "draw-types",
            "draw-core",
            "draw-gfx",
            "draw-sys",
            // Optional, for the `pdf` feature only (ADR-T233-1).
            "pdfium-render",
        ],
        "draw-core" => &["fontdue", "png", "ttf-parser", "draw-types"],
        // `draw-sys` gives the GL contexts of the `Gpu` (T145); `draw-core`
        // gives the shapes the chunks read (ADR-T146-1).
        "draw-gfx" => &["draw-types", "draw-core", "draw-sys"],
        // `draw-types` and `draw-sys` have none, and a crate not listed may not
        // have any either.
        _ => &[],
    }
}

/// The `cfg` of the target tables that may hold Windows dependencies.
const WINDOWS_CFG: &str = "cfg(windows)";

/// The crates that call Windows through the `windows` crate (ADR-T187-2).
const WINDOWS_USERS: [&str; 2] = ["draw-gfx", "draw-sys"];

/// What each crate may depend on at run time on Windows only, in
/// `[target.'cfg(windows)'.dependencies]` (ADR-T187-2).
fn windows_allowed(krate: &str) -> &'static [&'static str] {
    if WINDOWS_USERS.contains(&krate) {
        &["windows"]
    } else {
        &[]
    }
}

/// What each crate may depend on for its tests (ADR-T127-3).
fn dev_allowed(_krate: &str) -> &'static [&'static str] {
    &["proptest"]
}

fn manifest_path(krate: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if krate == "draw" {
        root.join("Cargo.toml")
    } else {
        root.join("crates").join(krate).join("Cargo.toml")
    }
}

/// One dependency found in a manifest.
#[derive(Debug, PartialEq, Eq)]
struct Dep {
    name: String,
    /// `dependencies`, `dev-dependencies` or `build-dependencies`.
    table: String,
    /// The `cfg` or triple of a `[target.<x>.…]` table, quotes removed.
    target: Option<String>,
    path: bool,
    /// The version requirement, when the line gives one.
    version: Option<String>,
}

/// One dependency table: its kind, its target and, for the
/// `[dependencies.name]` form, the dependency's name.
struct Table {
    kind: String,
    target: Option<String>,
    named: Option<String>,
}

/// The dependency table of a header, if it is one: `[dependencies]`,
/// `[dev-dependencies]`, `[target.x.dependencies]`, and the
/// `[dependencies.name]` form, which also gives the name.
fn table_kind(header: &str) -> Option<Table> {
    let inner = header.trim_start_matches('[').trim_end_matches(']').trim();
    for kind in ["dev-dependencies", "build-dependencies", "dependencies"] {
        if inner == kind {
            return Some(Table {
                kind: kind.to_owned(),
                target: None,
                named: None,
            });
        }
        if let Some(target) = inner
            .strip_prefix("target.")
            .and_then(|rest| rest.strip_suffix(&format!(".{kind}")))
        {
            return Some(Table {
                kind: kind.to_owned(),
                target: Some(target.trim_matches(|c| c == '\'' || c == '"').to_owned()),
                named: None,
            });
        }
        if let Some(rest) = inner.strip_prefix(&format!("{kind}.")) {
            return Some(Table {
                kind: kind.to_owned(),
                target: None,
                named: Some(rest.trim_matches('"').to_owned()),
            });
        }
    }
    None
}

/// The version requirement of a dependency line's value: `"1"` or
/// `{ version = "=1.2.3", … }`.
fn version_of(value: &str) -> Option<String> {
    let value = value.trim();
    if let Some(plain) = value.strip_prefix('"') {
        return plain.split('"').next().map(str::to_owned);
    }
    let (_, rest) = value.split_once("version")?;
    let (_, rest) = rest.split_once('"')?;
    rest.split('"').next().map(str::to_owned)
}

/// Every dependency of a manifest, from every dependency table.
fn read_deps(manifest: &str) -> Vec<Dep> {
    let mut deps: Vec<Dep> = Vec::new();
    let mut current: Option<Table> = None;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            current = table_kind(line);
            if let Some(Table {
                kind,
                target,
                named: Some(name),
            }) = &current
            {
                deps.push(Dep {
                    name: name.clone(),
                    table: kind.clone(),
                    target: target.clone(),
                    path: false,
                    version: None,
                });
            }
            continue;
        }
        let Some(table) = &current else {
            continue;
        };
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        match &table.named {
            Some(_) => {
                if let Some(last) = deps.last_mut() {
                    if key == "path" {
                        last.path = true;
                    } else if key == "version" {
                        last.version = version_of(value);
                    }
                }
            }
            None => deps.push(Dep {
                name: key.split('.').next().unwrap_or(key).to_owned(),
                table: table.kind.clone(),
                target: table.target.clone(),
                path: value.contains("path"),
                version: version_of(value),
            }),
        }
    }
    deps
}

#[test]
fn reader_finds_every_dependency_table() {
    let manifest = r#"
[package]
name = "x"
[dependencies]
fontdue = "0.9"
inner = { path = "../inner" }
png.workspace = true
[dev-dependencies]
proptest = "1"
[target.'cfg(unix)'.dependencies]
libc = "0.2"
[target.'cfg(windows)'.dependencies]
windows = { version = "=0.101.0", features = ["Win32_UI_Shell"] }
[dependencies.serde]
version = "1"
[lints.rust]
unsafe_code = "forbid"
"#;

    let deps = read_deps(manifest);

    let names: Vec<_> = deps
        .iter()
        .map(|d| {
            (
                d.name.as_str(),
                d.table.as_str(),
                d.target.as_deref(),
                d.path,
                d.version.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        names,
        vec![
            ("fontdue", "dependencies", None, false, Some("0.9")),
            ("inner", "dependencies", None, true, None),
            ("png", "dependencies", None, false, None),
            ("proptest", "dev-dependencies", None, false, Some("1")),
            (
                "libc",
                "dependencies",
                Some("cfg(unix)"),
                false,
                Some("0.2")
            ),
            (
                "windows",
                "dependencies",
                Some("cfg(windows)"),
                false,
                Some("=0.101.0")
            ),
            ("serde", "dependencies", None, false, Some("1")),
        ]
    );
}

/// T187 AC-4: `windows` is a dependency of `draw-sys` and `draw-gfx` on
/// the Windows target only, pinned to one version; no other crate and no
/// other table has it, so a Linux build never compiles it.
#[test]
fn windows_crate_only_on_the_windows_target() {
    // Arrange
    let mut found = Vec::new();
    let mut misplaced = Vec::new();

    // Act
    for krate in CRATES {
        let path = manifest_path(krate);
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for dep in read_deps(&text).into_iter().filter(|d| d.name == "windows") {
            let pinned = dep.version.as_deref().is_some_and(|v| v.starts_with('='));
            if dep.table == "dependencies"
                && dep.target.as_deref() == Some(WINDOWS_CFG)
                && pinned
                && WINDOWS_USERS.contains(&krate)
            {
                found.push((krate, dep.version));
            } else {
                misplaced.push(format!("{krate}: {dep:?}"));
            }
        }
    }

    // Assert
    assert!(misplaced.is_empty(), "{misplaced:?}");
    let crates: Vec<&str> = found.iter().map(|(krate, _)| *krate).collect();
    assert_eq!(crates, WINDOWS_USERS, "{found:?}");
    assert_eq!(found[0].1, found[1].1, "one version: {found:?}");
}

/// T233 AC-1: `pdfium-render` is an optional dependency of `draw`, pinned,
/// that only the `pdf` feature turns on, and no default feature does.
#[test]
fn pdfium_is_only_behind_the_pdf_feature() {
    // Arrange, Act
    let mut lines = Vec::new();
    let mut users = Vec::new();
    for krate in CRATES {
        let path = manifest_path(krate);
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for dep in read_deps(&text) {
            if dep.name == "pdfium-render" {
                users.push((krate, dep.table, dep.target, dep.version));
            }
        }
        for line in text.lines().map(str::trim) {
            if line.contains("pdfium") && !line.starts_with('#') {
                lines.push(line.replace(' ', ""));
            }
        }
        if krate == "draw" {
            assert!(text.lines().any(|line| line.trim() == "default = []"));
        }
    }

    // Assert
    let version = Some("=0.9.8".to_owned());
    assert_eq!(users, [("draw", "dependencies".to_owned(), None, version)]);
    assert_eq!(
        lines,
        [
            r#"pdf=["dep:pdfium-render"]"#,
            concat!(
                r#"pdfium-render={version="=0.9.8",optional=true,default-features=false,"#,
                r#"features=["pdfium_latest","thread_safe"]}"#
            ),
        ]
    );
}

#[test]
fn deps_match_the_adr() {
    let mut extra = Vec::new();
    for krate in CRATES {
        let path = manifest_path(krate);
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for dep in read_deps(&text) {
            let allowed = if dep.table == "dev-dependencies" {
                dev_allowed(krate)
            } else if dep.target.as_deref() == Some(WINDOWS_CFG) {
                windows_allowed(krate)
            } else {
                runtime_allowed(krate)
            };
            if dep.table == "build-dependencies" || !allowed.contains(&dep.name.as_str()) {
                extra.push(format!("{krate}: {} in [{}]", dep.name, dep.table));
            }
        }
    }

    assert!(
        extra.is_empty(),
        "dependencies not in ADR-T127-3 / ADR-T132-1:\n{}",
        extra.join("\n")
    );
}

#[test]
fn path_dependencies_stay_between_draw_crates() {
    let mut bad = Vec::new();
    for krate in CRATES {
        let path = manifest_path(krate);
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for dep in read_deps(&text).iter().filter(|d| d.path) {
            if !OWN.contains(&dep.name.as_str()) {
                bad.push(format!("{krate}: {}", dep.name));
            }
        }
    }

    assert!(
        bad.is_empty(),
        "path dependencies outside the workspace:\n{}",
        bad.join("\n")
    );
}
