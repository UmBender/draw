//! Static and dynamic checks for the Android build, Gradle packaging
//! skeleton, CI job, and helper script (T227, ADR-T227-1).
//!
//! Static checks read the ADR, `Cargo.toml`, `packaging/android/`,
//! `.github/workflows/ci.yml`, and `scripts/android.sh` as plain text so no
//! parser dependencies are needed (ADR-0014) and every static check runs on
//! Windows CI too. Unix executable-bit and bash-execution checks run on Linux
//! only.

#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::Command;

const ADR_T227_1: &str = "docs/decisions/ADR-T227-1 Android build toolchain and APK packaging.md";
const CI: &str = ".github/workflows/ci.yml";
const ANDROID_SCRIPT: &str = "scripts/android.sh";

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &str) -> String {
    let full = repo_root().join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|err| panic!("{}: {err}", full.display()))
}

/// Non-empty, non-comment lines inside a top-level `[section]` of a TOML file.
fn toml_section<'a>(text: &'a str, header: &str) -> Vec<&'a str> {
    let wanted = format!("[{header}]");
    let mut lines = text.lines();
    let found = lines.by_ref().any(|line| line.trim() == wanted);
    assert!(found, "no TOML section `{wanted}`");
    lines
        .take_while(|line| !line.trim_start().starts_with('['))
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// Number of leading spaces on `line`.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Lines nested under the first line equal to `header` at `level` spaces.
fn yaml_block<'a>(text: &'a str, level: usize, header: &str) -> Vec<&'a str> {
    let mut lines = text.lines();
    let found = lines.by_ref().any(|line| {
        indent(line) == level && line.trim_end() == format!("{}{header}", " ".repeat(level))
    });
    assert!(found, "no `{header}` at indent {level}");
    lines
        .take_while(|line| line.trim().is_empty() || indent(line) > level)
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .collect()
}

/// Lines of job `name` under `jobs:` in a GitHub Actions workflow.
fn yaml_job<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let jobs = yaml_block(text, 0, "jobs:");
    let header = format!("  {name}:");
    let mut lines = jobs.into_iter();
    assert!(
        lines.by_ref().any(|line| line.trim_end() == header),
        "no job `{name}`"
    );
    lines.take_while(|line| indent(line) > 2).collect()
}

/// Scalar value after `key:` on a trimmed YAML line, without quotes or `#` comments.
fn yaml_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.trim().trim_start_matches("- ").strip_prefix(key)?;
    let rest = rest.strip_prefix(':')?;
    let rest = rest.split(" #").next().unwrap_or(rest);
    Some(rest.trim().trim_matches(|c| c == '"' || c == '\''))
}

fn yaml_values<'a>(lines: &[&'a str], key: &str) -> Vec<&'a str> {
    lines
        .iter()
        .filter_map(|line| yaml_value(line, key))
        .collect()
}

/// Lightweight well-formedness check for UTF-8 XML resource and manifest files:
/// balanced tags, valid XML declaration/comments, closed quotes, and a single
/// root element.
fn assert_well_formed_xml(path: &str, xml: &str) {
    let bytes = xml.as_bytes();
    let mut i = 0;
    let mut stack: Vec<String> = Vec::new();
    let mut root_count = 0usize;

    while i < bytes.len() {
        let Some(rel) = xml[i..].find('<') else {
            break;
        };
        i += rel;

        if xml[i..].starts_with("<!--") {
            let end = xml[i + 4..]
                .find("-->")
                .unwrap_or_else(|| panic!("{path}: unclosed XML comment at byte {i}"));
            i += 4 + end + 3;
            continue;
        }
        if xml[i..].starts_with("<?") {
            let end = xml[i + 2..]
                .find("?>")
                .unwrap_or_else(|| panic!("{path}: unclosed XML processing instruction at {i}"));
            i += 2 + end + 2;
            continue;
        }

        // Scan to the closing `>`, respecting quoted attribute values.
        let mut j = i + 1;
        let mut quote: Option<u8> = None;
        while j < bytes.len() {
            let b = bytes[j];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b == b'>' {
                break;
            }
            j += 1;
        }
        assert!(quote.is_none(), "{path}: unclosed quote in tag at byte {i}");
        assert!(j < bytes.len(), "{path}: unclosed `<` at byte {i}");

        let inside = xml[i + 1..j].trim();
        assert!(!inside.is_empty(), "{path}: empty tag `<>` at byte {i}");

        if let Some(closing) = inside.strip_prefix('/') {
            let name = closing.trim();
            let opened = stack
                .pop()
                .unwrap_or_else(|| panic!("{path}: unexpected closing tag `</{name}>`"));
            assert_eq!(
                opened, name,
                "{path}: mismatched closing tag `</{name}>` for `<{opened}>`"
            );
        } else {
            let self_closing = inside.ends_with('/');
            let body = inside.strip_suffix('/').unwrap_or(inside).trim();
            let name: String = body.chars().take_while(|c| !c.is_whitespace()).collect();
            assert!(!name.is_empty(), "{path}: missing tag name at byte {i}");
            if stack.is_empty() {
                root_count += 1;
            }
            if !self_closing {
                stack.push(name);
            }
        }
        i = j + 1;
    }

    assert_eq!(root_count, 1, "{path}: expected exactly one root element");
    assert!(stack.is_empty(), "{path}: unclosed XML elements: {stack:?}");
}

/// Recursively collects tracked-style files under `dir`, skipping gitignored
/// Android build output directories so local APK builds do not interfere.
fn collect_android_source_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
            .path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if matches!(name, ".gradle" | "build" | "jniLibs") {
                continue;
            }
            collect_android_source_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// T227 AC-1: `ADR-T227-1` exists, is accepted, and pins the Android target,
/// NDK, API levels, `cargo-ndk`, Gradle/AGP versions, `NativeActivity` entry
/// point, `rlib`+`cdylib` crate types, and desktop-unchanged guarantees.
#[test]
fn adr_t227_1_exists_and_records_toolchain_contract() {
    // Arrange & Act
    let adr = read(ADR_T227_1);

    // Assert
    for needle in [
        "id: ADR-T227-1",
        "status: accepted",
        "task: T227",
        "aarch64-linux-android",
        "arm64-v8a",
        "27.2.12479018",
        "minSdk = 26",
        "compileSdk = 35",
        "targetSdk = 35",
        "cargo-ndk",
        "4.1.2",
        "8.11.1",
        "8.7.3",
        "android.app.NativeActivity",
        "android.app.lib_name",
        "rlib",
        "cdylib",
        "pdf",
        "ADR-0014",
        "ADR-T82-1",
    ] {
        assert!(adr.contains(needle), "{ADR_T227_1}: missing `{needle}`");
    }
}

/// T227 AC-2: root `Cargo.toml` declares `[features]` with `default = []` and
/// `pdf` so desktop builds do not enable PDF support by default (T233 AC-1).
#[test]
fn cargo_toml_declares_pdf_feature_off_by_default() {
    // Arrange
    let manifest = read("Cargo.toml");

    // Act
    let features = toml_section(&manifest, "features");

    // Assert
    let compact: Vec<String> = features
        .iter()
        .map(|line| line.split('#').next().unwrap_or(line).replace(' ', ""))
        .collect();
    assert!(
        compact.iter().any(|line| line == "default=[]"),
        "expected `default = []` in [features], got {features:?}"
    );
    assert!(
        compact
            .iter()
            .any(|line| line == "pdf=[\"dep:pdfium-render\"]"),
        "expected `pdf = [\"dep:pdfium-render\"]` in [features], got {features:?}"
    );
}

/// T227 AC-2: root `Cargo.toml` declares `[lib]` with `rlib` and `cdylib`
/// crate types so both desktop tests/binary and Android `libdraw.so` build.
#[test]
fn cargo_toml_declares_rlib_and_cdylib() {
    // Arrange
    let manifest = read("Cargo.toml");

    // Act
    let lib = toml_section(&manifest, "lib");

    // Assert
    let crate_type_line = lib
        .iter()
        .find(|line| line.starts_with("crate-type"))
        .unwrap_or_else(|| panic!("no `crate-type` entry in [lib]: {lib:?}"));
    assert!(
        crate_type_line.contains("\"rlib\"") && crate_type_line.contains("\"cdylib\""),
        "expected both rlib and cdylib in `{crate_type_line}`"
    );
}

/// T227 AC-3: `packaging/android/` contains the Gradle wrapper metadata,
/// Kotlin DSL build files pinning Gradle 8.11.1 / AGP 8.7.3 / SDK 26..35 /
/// `arm64-v8a`, proguard rules, `.gitignore`, and pure-XML resources with no
/// committed binary jars or keystores.
#[test]
fn android_gradle_project_files_exist_and_pin_versions() {
    // Arrange & Act
    let wrapper_props = read("packaging/android/gradle/wrapper/gradle-wrapper.properties");
    let settings = read("packaging/android/settings.gradle.kts");
    let root_build = read("packaging/android/build.gradle.kts");
    let app_build = read("packaging/android/app/build.gradle.kts");
    let proguard = read("packaging/android/app/proguard-rules.pro");
    let gitignore = read("packaging/android/.gitignore");
    let strings_xml = read("packaging/android/app/src/main/res/values/strings.xml");
    let themes_xml = read("packaging/android/app/src/main/res/values/themes.xml");
    let icon_xml = read("packaging/android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml");
    let icon_background =
        read("packaging/android/app/src/main/res/drawable/ic_launcher_background.xml");
    let icon_foreground =
        read("packaging/android/app/src/main/res/drawable/ic_launcher_foreground.xml");

    // Assert: wrapper and Gradle/AGP pins
    assert!(
        wrapper_props.contains("gradle-8.11.1-"),
        "gradle-wrapper.properties must pin Gradle 8.11.1:\n{wrapper_props}"
    );
    assert!(
        settings.contains("rootProject.name = \"draw\"") && settings.contains("include(\":app\")"),
        "settings.gradle.kts must configure rootProject and :app:\n{settings}"
    );
    assert!(
        settings.contains("google()") && settings.contains("mavenCentral()"),
        "settings.gradle.kts must declare google() and mavenCentral():\n{settings}"
    );
    assert!(
        root_build.contains("com.android.application") && root_build.contains("8.7.3"),
        "build.gradle.kts must pin AGP 8.7.3:\n{root_build}"
    );

    // Assert: app/build.gradle.kts contract
    for needle in [
        "namespace = \"io.github.umbender.draw\"",
        "applicationId = \"io.github.umbender.draw\"",
        "compileSdk = 35",
        "minSdk = 26",
        "targetSdk = 35",
        "abiFilters",
        "\"arm64-v8a\"",
        "versionCode",
        "versionName",
    ] {
        assert!(
            app_build.contains(needle),
            "app/build.gradle.kts missing `{needle}`:\n{app_build}"
        );
    }
    assert!(
        !proguard.is_empty(),
        "app/proguard-rules.pro should exist with a header comment"
    );

    // Assert: .gitignore keeps Gradle/NDK artifacts untracked
    for ignored in [
        ".gradle/",
        "build/",
        "app/build/",
        "app/src/main/jniLibs/",
        "local.properties",
    ] {
        assert!(
            gitignore.lines().any(|l| l.trim() == ignored),
            "packaging/android/.gitignore missing `{ignored}`:\n{gitignore}"
        );
    }

    // Assert: pure-XML resources are well-formed
    for (path, xml) in [
        ("values/strings.xml", strings_xml.as_str()),
        ("values/themes.xml", themes_xml.as_str()),
        ("mipmap-anydpi-v26/ic_launcher.xml", icon_xml.as_str()),
        (
            "drawable/ic_launcher_background.xml",
            icon_background.as_str(),
        ),
        (
            "drawable/ic_launcher_foreground.xml",
            icon_foreground.as_str(),
        ),
    ] {
        assert_well_formed_xml(path, xml);
    }
    assert!(
        strings_xml.contains("name=\"app_name\"") && strings_xml.contains(">draw<"),
        "strings.xml must define app_name=draw:\n{strings_xml}"
    );
    assert!(
        icon_xml.contains("<adaptive-icon"),
        "ic_launcher.xml must be an API 26+ adaptive icon:\n{icon_xml}"
    );

    // Assert: no binary jars or keystores in source tree
    let mut files = Vec::new();
    collect_android_source_files(&repo_root().join("packaging/android"), &mut files);
    for file in files {
        let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("");
        assert!(
            !matches!(ext, "jar" | "keystore" | "jks" | "p12"),
            "binary file `{}` must not live in packaging/android/",
            file.display()
        );
    }
}

/// T227 AC-3: `AndroidManifest.xml` is well-formed XML with `NativeActivity`,
/// `android.app.lib_name = "draw"`, `MAIN`/`LAUNCHER`, portrait/landscape +
/// resizable support, OpenGL ES 3.0 feature, and no `INTERNET` or legacy
/// external storage permissions.
#[test]
fn android_manifest_is_well_formed_xml_with_activity_and_features() {
    // Arrange
    let path = "packaging/android/app/src/main/AndroidManifest.xml";
    let manifest = read(path);

    // Act
    assert_well_formed_xml(path, &manifest);

    // Assert
    for required in [
        "<?xml",
        "<manifest",
        "android:name=\".DrawActivity\"",
        "android:exported=\"true\"",
        "android:name=\"android.app.lib_name\"",
        "android:value=\"draw\"",
        "android.intent.action.MAIN",
        "android.intent.category.LAUNCHER",
        "android:resizeableActivity=\"true\"",
        "android:glEsVersion=\"0x00030000\"",
        "android:required=\"true\"",
    ] {
        assert!(
            manifest.contains(required),
            "{path}: missing `{required}`:\n{manifest}"
        );
    }

    for config in [
        "orientation",
        "screenSize",
        "screenLayout",
        "smallestScreenSize",
        "keyboard",
        "keyboardHidden",
        "density",
    ] {
        assert!(
            manifest.contains(config),
            "{path}: configChanges should handle `{config}`"
        );
    }

    for forbidden in [
        "android.permission.INTERNET",
        "android.permission.WRITE_EXTERNAL_STORAGE",
        "android.permission.READ_EXTERNAL_STORAGE",
        "screenOrientation=\"portrait\"",
        "screenOrientation=\"landscape\"",
    ] {
        assert!(
            !manifest.contains(forbidden),
            "{path}: must not declare `{forbidden}`"
        );
    }
}

/// T227 AC-4: `.github/workflows/ci.yml` has an `android` job on
/// `ubuntu-latest` that installs `aarch64-linux-android`, NDK `27.2.12479018`,
/// SDK 35, and `cargo-ndk 4.1.2`, builds via `scripts/android.sh build` with
/// `RUSTFLAGS="-D warnings"`, uploads `android-debug-apk`, and leaves all
/// existing jobs intact.
#[test]
fn ci_android_job_builds_and_uploads_debug_apk() {
    // Arrange
    let ci = read(CI);

    // Act
    let android = yaml_job(&ci, "android");
    let joined = android.join("\n");

    // Assert: existing jobs remain untouched
    for existing in ["gates", "windows", "coverage", "msrv", "site"] {
        assert!(
            !yaml_job(&ci, existing).is_empty(),
            "missing job `{existing}`"
        );
    }

    // Assert: android job configuration
    assert_eq!(yaml_values(&android, "runs-on"), ["ubuntu-latest"]);
    assert!(
        yaml_values(&android, "targets")
            .iter()
            .any(|t| t.contains("aarch64-linux-android")),
        "android job must install aarch64-linux-android target:\n{joined}"
    );
    for needle in [
        "27.2.12479018",
        "android-35",
        "cargo-ndk",
        "4.1.2",
        "-D warnings",
        "scripts/android.sh build",
    ] {
        assert!(
            joined.contains(needle),
            "android job missing `{needle}`:\n{joined}"
        );
    }
    assert!(
        yaml_values(&android, "uses")
            .iter()
            .any(|u| u.starts_with("actions/upload-artifact@")),
        "android job must upload debug APK via actions/upload-artifact:\n{joined}"
    );
    assert!(
        yaml_values(&android, "name").contains(&"android-debug-apk"),
        "android job must name the artifact `android-debug-apk`:\n{joined}"
    );
    assert!(
        yaml_values(&android, "path")
            .contains(&"packaging/android/app/build/outputs/apk/debug/app-debug.apk"),
        "android job must upload app-debug.apk:\n{joined}"
    );
}

/// T227 AC-5: `scripts/android.sh` starts with bash shebang and strict mode,
/// is executable on Linux, and passes `bash -n`.
#[test]
fn android_script_has_valid_bash_syntax_and_strict_mode() {
    // Arrange & Act
    let script = read(ANDROID_SCRIPT);
    let first_line = script.lines().next().unwrap_or("");

    // Assert
    assert_eq!(first_line, "#!/usr/bin/env bash");
    assert!(
        script.lines().any(|l| l.trim() == "set -euo pipefail"),
        "{ANDROID_SCRIPT} must enable `set -euo pipefail`"
    );

    #[cfg(target_os = "linux")]
    {
        let path = repo_root().join(ANDROID_SCRIPT);
        let mode = std::fs::metadata(&path)
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()))
            .permissions()
            .mode();
        assert_ne!(
            mode & 0o111,
            0,
            "{ANDROID_SCRIPT} must have executable permissions (mode {mode:o})"
        );

        let check = Command::new("bash")
            .arg("-n")
            .arg(&path)
            .output()
            .unwrap_or_else(|err| panic!("bash -n: {err}"));
        assert!(
            check.status.success(),
            "bash -n failed:\n{}",
            String::from_utf8_lossy(&check.stderr)
        );
    }
}

/// Creates a clean temp directory under `CARGO_TARGET_TMPDIR` with symlinks to
/// `bash` and minimal POSIX utilities so `scripts/android.sh` can be exercised
/// without leaking host `cargo-ndk`, `gradle`, or `adb`.
#[cfg(target_os = "linux")]
fn isolated_bin_dir(label: &str, stubs: &[(&str, &str)]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("android-script-tests")
        .join(label);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    }
    std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));

    for util in ["bash", "dirname", "mkdir"] {
        let src = ["/usr/bin/", "/bin/"]
            .into_iter()
            .map(|prefix| PathBuf::from(format!("{prefix}{util}")))
            .find(|candidate| candidate.exists())
            .unwrap_or_else(|| panic!("system utility `{util}` not found"));
        let dst = dir.join(util);
        std::os::unix::fs::symlink(&src, &dst)
            .unwrap_or_else(|err| panic!("symlink {}: {err}", dst.display()));
    }

    for (name, body) in stubs {
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    }
    dir
}

/// Runs `scripts/android.sh` with `args` under an isolated environment.
#[cfg(target_os = "linux")]
fn run_android_script(
    bin_dir: &Path,
    home_dir: &Path,
    extra_env: &[(&str, &str)],
    args: &[&str],
) -> std::process::Output {
    let script = repo_root().join(ANDROID_SCRIPT);
    let mut cmd = Command::new("bash");
    cmd.arg(&script)
        .args(args)
        .current_dir(repo_root())
        .env("PATH", bin_dir)
        .env("HOME", home_dir)
        .env_remove("ANDROID_HOME")
        .env_remove("ANDROID_SDK_ROOT")
        .env_remove("ANDROID_NDK_HOME")
        .env_remove("ANDROID_NDK_ROOT")
        .env_remove("RUSTFLAGS")
        .env_remove("DRAW_ANDROID_APK");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.output()
        .unwrap_or_else(|err| panic!("run android.sh {args:?}: {err}"))
}

/// Verifies `scripts/android.sh` reports actionable errors when a subcommand is
/// unknown or any prerequisite tool/env var is missing.
#[cfg(target_os = "linux")]
fn assert_script_missing_tool_errors(
    tmp: &Path,
    empty_home: &Path,
    sdk_root: &Path,
    ndk_dir: &Path,
    fake_cargo: &str,
    fake_cargo_ndk: &str,
) {
    let bare_bin = isolated_bin_dir("bare", &[]);
    let cargo_only = isolated_bin_dir("cargo-only", &[("cargo", fake_cargo)]);
    let no_gradle = isolated_bin_dir(
        "no-gradle",
        &[("cargo", fake_cargo), ("cargo-ndk", fake_cargo_ndk)],
    );
    let sdk_str = sdk_root.to_str().unwrap_or_default();
    let ndk_str = ndk_dir.to_str().unwrap_or_default();

    // --help lists every subcommand.
    let help = run_android_script(&bare_bin, empty_home, &[], &["--help"]);
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(
        help.status.success(),
        "--help failed: {}",
        String::from_utf8_lossy(&help.stderr)
    );
    for cmd in ["check", "build", "install", "log"] {
        assert!(
            help_out.contains(cmd),
            "--help output missing `{cmd}`:\n{help_out}"
        );
    }

    // Unknown subcommand fails with clear stderr.
    let bad = run_android_script(&bare_bin, empty_home, &[], &["bogus-subcmd"]);
    assert!(!bad.status.success(), "unknown subcommand must fail");
    assert!(
        !String::from_utf8_lossy(&bad.stderr).trim().is_empty(),
        "unknown subcommand must print an error to stderr"
    );

    // Missing cargo-ndk reports actionable error.
    let miss_ndk_bin = run_android_script(
        &cargo_only,
        empty_home,
        &[("ANDROID_HOME", sdk_str), ("ANDROID_NDK_HOME", ndk_str)],
        &["check"],
    );
    assert!(
        !miss_ndk_bin.status.success(),
        "check without cargo-ndk must fail"
    );
    let err = String::from_utf8_lossy(&miss_ndk_bin.stderr);
    assert!(
        err.contains("cargo-ndk"),
        "missing cargo-ndk error should mention cargo-ndk:\n{err}"
    );

    // Missing ANDROID_NDK_HOME reports actionable error.
    let miss_env = run_android_script(&no_gradle, empty_home, &[], &["check"]);
    assert!(
        !miss_env.status.success(),
        "check without ANDROID_NDK_HOME must fail"
    );
    let err = String::from_utf8_lossy(&miss_env.stderr);
    assert!(
        err.contains("ANDROID_NDK_HOME"),
        "missing NDK env error should mention ANDROID_NDK_HOME:\n{err}"
    );

    // Missing gradle reports actionable error on build.
    let miss_gradle = run_android_script(
        &no_gradle,
        empty_home,
        &[
            ("ANDROID_HOME", sdk_str),
            ("ANDROID_NDK_HOME", ndk_str),
            (
                "ANDROID_TEST_LOG",
                tmp.join("miss-gradle.log").to_str().unwrap_or_default(),
            ),
        ],
        &["build"],
    );
    assert!(
        !miss_gradle.status.success(),
        "build without gradle must fail"
    );
    let err = String::from_utf8_lossy(&miss_gradle.stderr);
    assert!(
        err.contains("gradle"),
        "missing gradle error should mention gradle:\n{err}"
    );

    // Missing adb reports actionable error on install and log.
    for sub in ["install", "log"] {
        let miss_adb = run_android_script(&bare_bin, empty_home, &[], &[sub]);
        assert!(!miss_adb.status.success(), "{sub} without adb must fail");
        let err = String::from_utf8_lossy(&miss_adb.stderr);
        assert!(
            err.contains("adb"),
            "{sub}: missing adb error should mention adb:\n{err}"
        );
    }
}

/// Runs `scripts/android.sh` with `ANDROID_TEST_LOG` pointing to a fresh file,
/// asserts exit code 0, and returns the recorded log contents.
#[cfg(target_os = "linux")]
fn run_and_read_log(
    tmp: &Path,
    name: &str,
    auto_home: &Path,
    full_bin: &Path,
    extra_env: &[(&str, &str)],
    args: &[&str],
) -> String {
    let log_path = tmp.join(format!("{name}.log"));
    let _ = std::fs::remove_file(&log_path);
    let log_str = log_path.to_str().unwrap_or_default();
    let mut env = vec![("ANDROID_TEST_LOG", log_str)];
    env.extend_from_slice(extra_env);
    let output = run_android_script(full_bin, auto_home, &env, args);
    assert!(
        output.status.success(),
        "{name} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read_to_string(&log_path).unwrap_or_else(|e| panic!("{}: {e}", log_path.display()))
}

/// Verifies happy-path subcommand dispatch (`check`, `build`, `install`, `log`)
/// and `HOME`-based SDK/NDK auto-detection using fake tools.
#[cfg(target_os = "linux")]
fn assert_script_happy_paths(tmp: &Path, auto_home: &Path, full_bin: &Path) {
    // Happy-path `check` auto-detects SDK/NDK from HOME and passes -D warnings.
    let logged = run_and_read_log(tmp, "check", auto_home, full_bin, &[], &["check"]);
    for needle in [
        "cargo ndk",
        "-t arm64-v8a",
        "-P 26",
        "check",
        "--lib",
        "RUSTFLAGS=-D warnings",
        "27.2.12479018",
    ] {
        assert!(
            logged.contains(needle),
            "check log missing `{needle}`:\n{logged}"
        );
    }

    // Happy-path `build` invokes cargo ndk build + gradle :app:assembleDebug.
    let logged = run_and_read_log(tmp, "build", auto_home, full_bin, &[], &["build"]);
    for needle in [
        "cargo ndk",
        "-t arm64-v8a",
        "-P 26",
        "jniLibs",
        "build",
        "--lib",
        "RUSTFLAGS=-D warnings",
        "gradle",
        ":app:assembleDebug",
        "--release",
    ] {
        assert!(
            logged.contains(needle),
            "build log missing `{needle}`:\n{logged}"
        );
    }

    // T274: `--debug` builds without optimisation, and is no cargo argument.
    let args = ["build", "--debug"];
    let logged = run_and_read_log(tmp, "build-debug", auto_home, full_bin, &[], &args);
    assert!(
        !logged.contains("--release") && !logged.contains("--debug"),
        "debug build log unexpected:\n{logged}"
    );

    // Happy-path `install` calls `adb install` on the APK.
    let dummy_apk = tmp.join("dummy-debug.apk");
    std::fs::write(&dummy_apk, b"fake-apk")
        .unwrap_or_else(|e| panic!("{}: {e}", dummy_apk.display()));
    let logged = run_and_read_log(
        tmp,
        "install",
        auto_home,
        full_bin,
        &[("DRAW_ANDROID_APK", dummy_apk.to_str().unwrap_or_default())],
        &["install"],
    );
    assert!(
        logged.contains("adb install") && logged.contains("dummy-debug.apk"),
        "install log unexpected:\n{logged}"
    );

    // Happy-path `log` calls `adb logcat`.
    let logged = run_and_read_log(tmp, "log", auto_home, full_bin, &[], &["log"]);
    assert!(
        logged.contains("adb logcat"),
        "log output unexpected:\n{logged}"
    );
}

/// T227 AC-5: `scripts/android.sh` supports `check`, `build`, `install`,
/// `log`, and `--help`, auto-detects `ANDROID_HOME`/`ANDROID_NDK_HOME`,
/// passes `-t arm64-v8a -P 26` and `RUSTFLAGS="-D warnings"`, and reports
/// actionable errors when any prerequisite tool or env var is missing.
#[test]
fn android_script_supports_all_subcommands_and_reports_missing_tools() {
    // Arrange: static assertions (run on Linux and Windows)
    let script = read(ANDROID_SCRIPT);
    for needle in [
        "check",
        "build",
        "install",
        "log",
        "--help",
        "arm64-v8a",
        "ANDROID_HOME",
        "ANDROID_NDK_HOME",
        "RUSTFLAGS",
        "-D warnings",
        "cargo-ndk",
        "gradlew",
        "gradle",
        "adb",
    ] {
        assert!(
            script.contains(needle),
            "{ANDROID_SCRIPT}: missing `{needle}`"
        );
    }

    #[cfg(target_os = "linux")]
    {
        let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("android-script-tests");
        let empty_home = tmp.join("empty-home");
        std::fs::create_dir_all(&empty_home)
            .unwrap_or_else(|err| panic!("{}: {err}", empty_home.display()));

        let sdk_root = tmp.join("fake-sdk");
        let ndk_dir = sdk_root.join("ndk/27.2.12479018");
        std::fs::create_dir_all(&ndk_dir)
            .unwrap_or_else(|err| panic!("{}: {err}", ndk_dir.display()));

        let auto_home = tmp.join("auto-home");
        let auto_ndk = auto_home.join(".local/share/android-sdk/ndk/27.2.12479018");
        std::fs::create_dir_all(&auto_ndk)
            .unwrap_or_else(|err| panic!("{}: {err}", auto_ndk.display()));

        let fake_cargo = "#!/usr/bin/env bash\nprintf 'cargo %s | RUSTFLAGS=%s | ANDROID_HOME=%s | ANDROID_NDK_HOME=%s\\n' \"$*\" \"${RUSTFLAGS:-}\" \"${ANDROID_HOME:-}\" \"${ANDROID_NDK_HOME:-}\" >>\"$ANDROID_TEST_LOG\"\n";
        let fake_cargo_ndk = "#!/usr/bin/env bash\nexit 0\n";
        let fake_gradle =
            "#!/usr/bin/env bash\nprintf 'gradle %s\\n' \"$*\" >>\"$ANDROID_TEST_LOG\"\n";
        let fake_adb = "#!/usr/bin/env bash\nprintf 'adb %s\\n' \"$*\" >>\"$ANDROID_TEST_LOG\"\n";

        let full_bin = isolated_bin_dir(
            "full",
            &[
                ("cargo", fake_cargo),
                ("cargo-ndk", fake_cargo_ndk),
                ("gradle", fake_gradle),
                ("adb", fake_adb),
            ],
        );

        // Act & Assert
        assert_script_missing_tool_errors(
            &tmp,
            &empty_home,
            &sdk_root,
            &ndk_dir,
            fake_cargo,
            fake_cargo_ndk,
        );
        assert_script_happy_paths(&tmp, &auto_home, &full_bin);
    }
}

/// The code of a Java class of the app, without its comment lines, so that a
/// comment can neither satisfy nor break a check.
fn java_code(class: &str) -> String {
    read(&format!(
        "packaging/android/app/src/main/java/io/github/umbender/draw/{class}.java"
    ))
    .lines()
    .filter(|line| {
        let line = line.trim_start();
        !["//", "/*", "*"].iter().any(|mark| line.starts_with(mark))
    })
    .collect::<Vec<_>>()
    .join("\n")
}

/// The body of the Java method declared as `<type> name(…)`, by its braces.
fn java_method<'a>(code: &'a str, name: &str) -> &'a str {
    let start = code
        .find(&format!(" {name}("))
        .unwrap_or_else(|| panic!("no method `{name}`"));
    let rest = &code[start..];
    let open = rest
        .find('{')
        .unwrap_or_else(|| panic!("`{name}` has no body"));
    let mut depth = 0usize;
    for (at, ch) in rest[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &rest[open..=open + at];
        }
    }
    panic!("`{name}` is not closed")
}

fn assert_contains_all(what: &str, text: &str, needles: &[&str]) {
    for needle in needles {
        assert!(text.contains(needle), "{what}: missing `{needle}`:\n{text}");
    }
}

fn assert_contains_none(what: &str, text: &str, needles: &[&str]) {
    for needle in needles {
        assert!(!text.contains(needle), "{what}: must not use `{needle}`");
    }
}

/// T261 AC-1: the clips of draw carry its label, and only the SDK is used.
#[test]
fn android_clipboard_labels_its_clips_and_uses_only_stock_sdk() {
    let bridge = java_code("ClipboardBridge");

    assert_contains_all(
        "ClipboardBridge.java",
        &bridge,
        &["android.content.ClipboardManager", "\"draw\""],
    );
    assert_contains_all(
        "setText",
        java_method(&bridge, "setText"),
        &["ClipData.newPlainText(", "setPrimaryClip("],
    );
    assert_contains_none(
        "ClipboardBridge.java",
        &bridge,
        &["androidx", "coerceTo", "PrimaryClipChangedListener"],
    );
    assert_contains_all(
        "DrawActivity.java",
        &java_code("DrawActivity"),
        &["ClipboardBridge"],
    );
}

/// T261 AC-2: the content is read for *Paste* alone; the description, which
/// shows no notice, does the rest.
#[test]
fn android_clipboard_content_is_read_only_by_the_paste_methods() {
    let bridge = java_code("ClipboardBridge");
    let info = java_method(&bridge, "info");
    assert_contains_all(
        "info",
        info,
        &[
            "getPrimaryClipDescription()",
            "getTimestamp()",
            "getLabel()",
        ],
    );
    assert_contains_all(
        "text",
        java_method(&bridge, "text"),
        &["getPrimaryClip()", "getText()"],
    );

    // One place for text and one for images.
    for (class, reads) in [
        ("ClipboardBridge", 1),
        ("ImageBridge", 1),
        ("FileBridge", 0),
        ("DrawActivity", 0),
    ] {
        let found = java_code(class).matches("getPrimaryClip()").count();
        assert_eq!(found, reads, "{class}.java");
    }
    assert_contains_none("info", info, &["getPrimaryClip()", "getItemAt("]);
}

/// T261 AC-3: a copied image is an address of the provider of T242.
#[test]
fn android_copy_image_hands_out_a_provider_address() {
    let bridge = java_code("FileBridge");
    assert_contains_all(
        "FileBridge.java",
        &bridge,
        &[
            "CLIPBOARD = 3",
            "ShareProvider",
            "ClipData.newUri(",
            "\"draw image\"",
            "setPrimaryClip(",
        ],
    );

    let manifest = read("packaging/android/app/src/main/AndroidManifest.xml");
    assert_contains_all(
        "ShareProvider",
        manifest_provider(&manifest, "ShareProvider"),
        &["android:grantUriPermissions=\"true\""],
    );
}

/// T261 AC-3: a pasted image is converted as a picked one.
#[test]
fn android_pasted_image_goes_through_the_image_bridge() {
    let bridge = java_code("ImageBridge");
    assert_contains_all(
        "ImageBridge.java",
        &bridge,
        &["CLIPBOARD = 3", "getPrimaryClip()", "getUri()"],
    );
    assert_contains_all("pick", java_method(&bridge, "pick"), &["CLIPBOARD"]);
    // The one that takes the result of a picker, and the one of the clipboard.
    assert!(bridge.matches("convert(id, ").count() >= 2, "{bridge}");
}

/// T242 AC-2: a PNG goes to `Pictures/draw` through `MediaStore` from Android
/// 10 on, hidden until it is complete, and no permission is asked for.
#[test]
fn android_gallery_uses_media_store_without_permissions() {
    // Act
    let bridge = java_code("FileBridge");

    // Assert
    assert_contains_all(
        "FileBridge.java",
        &bridge,
        &[
            "Build.VERSION_CODES.Q",
            "MediaStore",
            "RELATIVE_PATH",
            "DIRECTORY_PICTURES",
            "/draw\"",
            "IS_PENDING",
        ],
    );
    assert_contains_none(
        "FileBridge.java",
        &bridge,
        &["requestPermissions", "EXTERNAL_STORAGE"],
    );
}

/// T245 AC-4: leaving moves the task to the background, on the thread of the
/// interface, and Back stays a key event (no predictive back).
#[test]
fn android_back_moves_the_task_to_the_background() {
    // Act
    let activity = java_code("DrawActivity");
    let manifest = read("packaging/android/app/src/main/AndroidManifest.xml");
    let jni = read("crates/draw-sys/src/android/jni.rs");
    let ffi = read("crates/draw-sys/src/android/ffi.rs");

    // Assert
    let leave = java_method(&activity, "leave");
    assert_contains_all(
        "DrawActivity.leave",
        leave,
        &["runOnUiThread(", "moveTaskToBack(true)"],
    );
    assert_contains_none("DrawActivity.leave", leave, &["finish"]);
    assert_contains_none(
        "DrawActivity.java",
        &activity,
        &["OnBackInvokedCallback", "onBackPressed"],
    );
    assert_contains_none(
        "AndroidManifest.xml",
        &manifest,
        &["enableOnBackInvokedCallback=\"true\""],
    );
    assert_contains_all("jni.rs", &jni, &["c\"leave\""]);
    assert_contains_all("ffi.rs", &ffi, &["\"AKeyEvent_getFlags\"", "back.apply("]);
}

/// T265 AC-2: the activity says whether a keyboard is attached, at the start
/// and when that changes.
#[test]
fn android_activity_reports_the_hardware_keyboard() {
    // Act
    let activity = java_code("DrawActivity");
    let native = read("crates/draw-sys/src/android/mod.rs");

    // Assert
    assert_in_order(
        "DrawActivity.onCreate",
        java_method(&activity, "void onCreate"),
        &[
            "super.onCreate(",
            "reportKeyboard(getResources().getConfiguration())",
        ],
    );
    assert_in_order(
        "DrawActivity.onConfigurationChanged",
        java_method(&activity, "void onConfigurationChanged"),
        &["super.onConfigurationChanged(", "reportKeyboard("],
    );
    assert_contains_all(
        "DrawActivity.reportKeyboard",
        java_method(&activity, "void reportKeyboard"),
        &[
            "nativeHardwareKeyboard(",
            ".keyboard == Configuration.KEYBOARD_QWERTY",
            ".hardKeyboardHidden == Configuration.HARDKEYBOARDHIDDEN_NO",
        ],
    );
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &["native void nativeHardwareKeyboard(boolean "],
    );
    assert_contains_all("mod.rs", &native, &["c\"nativeHardwareKeyboard\""]);
}

/// T242 AC-3: the folder picker suggests name and type, and the copy runs on
/// the worker thread with a stream that shortens an existing file.
#[test]
fn android_activity_creates_documents_off_the_main_thread() {
    // Act
    let bridge = java_code("FileBridge");
    let activity = java_code("DrawActivity");

    // Assert
    assert_contains_all(
        "FileBridge.java",
        &bridge,
        &[
            "ACTION_CREATE_DOCUMENT",
            "CATEGORY_OPENABLE",
            "EXTRA_TITLE",
            "setType(",
            "\"wt\"",
            "startActivityForResult(",
            "newSingleThreadExecutor(",
            "shutdown()",
        ],
    );
    let result = java_method(&bridge, "onActivityResult");
    assert_contains_all(
        "FileBridge.onActivityResult",
        result,
        &["worker.execute(", "CANCELLED"],
    );
    let forward = java_method(&activity, "onActivityResult").replace("super.onActivityResult(", "");
    assert_contains_all(
        "DrawActivity.onActivityResult",
        &forward,
        &[".onActivityResult("],
    );
}

/// The attributes of the one `<provider>` of the manifest with this class.
fn manifest_provider<'a>(manifest: &'a str, class: &str) -> &'a str {
    let name = format!("android:name=\".{class}\"");
    let found: Vec<&str> = manifest
        .split("<provider")
        .skip(1)
        .map(|rest| rest.split('>').next().unwrap_or(rest))
        .filter(|attributes| attributes.contains(&name))
        .collect();
    assert_eq!(found.len(), 1, "expected one {class}:\n{manifest}");
    found[0]
}

/// T242 AC-4: other apps read a shared file only through a private provider
/// that serves one folder, read-only, one granted address at a time.
#[test]
fn android_share_provider_is_private_and_scoped() {
    // Arrange
    let path = "packaging/android/app/src/main/AndroidManifest.xml";
    let manifest = read(path);

    // Act
    let provider = java_code("ShareProvider");
    let bridge = java_code("FileBridge");

    // Assert: the manifest.
    assert_well_formed_xml(path, &manifest);
    assert_contains_all(
        path,
        manifest_provider(&manifest, "ShareProvider"),
        &[
            "android:authorities=\"${applicationId}.share\"",
            "android:exported=\"false\"",
            "android:grantUriPermissions=\"true\"",
        ],
    );

    // Assert: the provider.
    assert!(
        provider.contains("getCanonicalFile") || provider.contains("getCanonicalPath"),
        "ShareProvider.java must compare canonical paths:\n{provider}"
    );
    assert_contains_all(
        "ShareProvider.java",
        &provider,
        &[
            "extends ContentProvider",
            "getCacheDir()",
            "\"share\"",
            "MODE_READ_ONLY",
            "OpenableColumns",
            "UnsupportedOperationException",
        ],
    );
    assert_contains_none(
        "ShareProvider.java",
        &provider,
        &[
            "MODE_READ_WRITE",
            "MODE_WRITE_ONLY",
            "MODE_CREATE",
            "MODE_TRUNCATE",
            "MODE_APPEND",
            "parseMode",
        ],
    );

    // Assert: the share screen.
    assert_contains_all(
        "FileBridge.java",
        &bridge,
        &[
            "ACTION_SEND",
            "createChooser",
            "ClipData",
            "EXTRA_STREAM",
            "FLAG_GRANT_READ_URI_PERMISSION",
        ],
    );
    assert_contains_none(
        "FileBridge.java",
        &bridge,
        &["FLAG_GRANT_WRITE_URI_PERMISSION"],
    );
}

/// T242 AC-5: whatever goes wrong in Java becomes a failed result, with the
/// codes that `FileOutcome::from_code` reads.
#[test]
fn android_file_bridge_reports_exceptions_as_failures() {
    // Act
    let bridge = java_code("FileBridge");
    let activity = java_code("DrawActivity");

    // Assert
    assert_contains_all(
        "FileBridge.java",
        &bridge,
        &[
            "catch (Exception ",
            "DONE = 0",
            "CANCELLED = 1",
            "FAILED = 2",
            "nativeFileResult(",
        ],
    );
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &["native void nativeFileResult(long", "void sendFile(long"],
    );
}

/// The first `catch` of `code` whose types start with `kind`, up to the next
/// `catch`.
fn java_catch<'a>(code: &'a str, kind: &str) -> &'a str {
    code.split("catch (")
        .skip(1)
        .find(|part| part.starts_with(kind))
        .unwrap_or_else(|| panic!("no `catch ({kind}`:\n{code}"))
}

/// T253 AC-1: the picker offers PDF only, and the copy to the cache runs on
/// the worker thread.
#[test]
fn android_pdf_picker_copies_the_document_to_the_cache() {
    // Act
    let bridge = java_code("PdfBridge");
    let activity = java_code("DrawActivity");

    // Assert
    assert_contains_all(
        "PdfBridge.java",
        &bridge,
        &[
            "ACTION_OPEN_DOCUMENT",
            "CATEGORY_OPENABLE",
            "\"application/pdf\"",
            "startActivityForResult(",
            "OPEN_PDF = 2",
            "\"document.pdf\"",
        ],
    );
    assert_contains_all(
        "PdfBridge.onActivityResult",
        java_method(&bridge, "onActivityResult"),
        &["worker.execute(", "CANCELLED"],
    );
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &["PdfBridge pdf = new PdfBridge(this)", "void openPdf(long"],
    );
    assert_contains_all(
        "DrawActivity.onActivityResult",
        java_method(&activity, "onActivityResult"),
        &["files.onActivityResult(", "pdf.onActivityResult("],
    );
}

/// T253 AC-2: pages are drawn on white paper, on the one worker thread.
#[test]
fn android_pdf_renders_on_one_worker_thread() {
    // Act
    let bridge = java_code("PdfBridge");
    let activity = java_code("DrawActivity");

    // Assert
    assert_contains_all(
        "PdfBridge.java",
        &bridge,
        &[
            "newSingleThreadExecutor(",
            "ARGB_8888",
            "RENDER_MODE_FOR_DISPLAY",
            "PngWriter.write(",
            "recycle()",
        ],
    );
    assert_contains_all(
        "PdfBridge.renderPage",
        java_method(&bridge, "void renderPage"),
        &["worker.execute("],
    );
    let paper = bridge.find("eraseColor(Color.WHITE)");
    let ink = bridge.find(".render(");
    assert!(
        paper.is_some() && ink.is_some() && paper < ink,
        "PdfBridge.java must paint the paper white before it renders:\n{bridge}"
    );
    assert_contains_all("DrawActivity.java", &activity, &["void renderPdfPage(long"]);
}

/// T274 AC-3: the PNG of a page is written fast, in grey when it has no
/// colour, and the picture of Android's own writer is not used.
#[test]
fn android_pdf_pages_use_the_fast_png_writer() {
    // Act
    let bridge = java_code("PdfBridge");
    let writer = java_code("PngWriter");

    // Assert
    assert!(!bridge.contains(".compress("), "{bridge}");
    assert_contains_all(
        "PngWriter.java",
        &writer,
        &[
            "Deflater.BEST_SPEED",
            "Deflater.SYNC_FLUSH",
            "Adler32",
            "CRC32",
            "getPixels(",
        ],
    );
    assert_contains_all(
        "PdfBridge.close",
        java_method(&bridge, "void close"),
        &["packers.shutdown()"],
    );
}

/// T253 AC-4: the renderer is closed on the thread that uses it, also when
/// the activity ends.
#[test]
fn android_pdf_close_frees_the_renderer() {
    // Act
    let bridge = java_code("PdfBridge");
    let activity = java_code("DrawActivity");

    // Assert
    let close = java_method(&bridge, "void closePdf");
    let on_worker = close
        .split_once("worker.execute(")
        .unwrap_or_else(|| panic!("closePdf must use the worker:\n{close}"))
        .1;
    assert_contains_all("PdfBridge.closePdf", on_worker, &["closeRenderer("]);
    assert_contains_all(
        "PdfBridge.closeRenderer",
        java_method(&bridge, "void closeRenderer"),
        &["renderer.close()"],
    );
    assert_contains_all(
        "PdfBridge.close",
        java_method(&bridge, "void close"),
        &["closeRenderer(", "worker.shutdown()"],
    );
    assert_contains_all("DrawActivity.java", &activity, &["void closePdf(long"]);
    assert_contains_all(
        "DrawActivity.onDestroy",
        java_method(&activity, "onDestroy"),
        &["files.close()", "pdf.close()"],
    );
}

/// T253 AC-5: a password, a damaged file and anything else have codes of
/// their own, those of `PdfFailure::from_code`.
#[test]
fn android_pdf_reports_failures_by_kind() {
    // Act
    let bridge = java_code("PdfBridge");
    let activity = java_code("DrawActivity");
    let module = read("crates/draw-sys/src/android/mod.rs");
    let jni = read("crates/draw-sys/src/android/jni.rs");

    // Assert
    assert_contains_all(
        "PdfBridge.java",
        &bridge,
        &[
            "DONE = 0",
            "CANCELLED = 1",
            "FAILED = 2",
            "PASSWORD = 3",
            "DAMAGED = 4",
            "nativePdfResult(",
            "catch (Exception | OutOfMemoryError ",
        ],
    );
    let (_, after) = bridge
        .split_once("new PdfRenderer(")
        .unwrap_or_else(|| panic!("PdfBridge.java never makes a renderer:\n{bridge}"));
    assert_contains_all(
        "PdfBridge.java, a password",
        java_catch(after, "SecurityException "),
        &["PASSWORD"],
    );
    assert_contains_all(
        "PdfBridge.java, a damaged file",
        java_catch(after, "IOException "),
        &["DAMAGED"],
    );

    // Assert: both sides of the bridge have the same names.
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &["native void nativePdfResult(long"],
    );
    assert_contains_all("mod.rs", &module, &["c\"nativePdfResult\""]);
    assert_contains_all(
        "jni.rs",
        &jni,
        &["c\"openPdf\"", "c\"renderPdfPage\"", "c\"closePdf\""],
    );
}

/// The values of `attribute` in `xml`, sorted, each once.
fn xml_values<'a>(xml: &'a str, attribute: &str) -> Vec<&'a str> {
    let start = format!("{attribute}=\"");
    let mut values: Vec<&str> = xml
        .split(start.as_str())
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    values.sort_unstable();
    values.dedup();
    values
}

/// T264 AC-1: PDF and images to view and send, unknown files to view only.
#[test]
fn android_manifest_accepts_files() {
    // Act
    let manifest = read("packaging/android/app/src/main/AndroidManifest.xml");
    let filters: Vec<&str> = manifest
        .split("<intent-filter")
        .skip(1)
        .filter_map(|rest| rest.split("</intent-filter>").next())
        .collect();
    let with = |action: &str| -> String {
        let action = format!("\"android.intent.action.{action}\"");
        let found: Vec<&str> = filters
            .iter()
            .copied()
            .filter(|filter| filter.contains(&action))
            .collect();
        assert!(!found.is_empty(), "no filter for {action}");
        for filter in &found {
            assert_contains_all(
                "intent filter",
                filter,
                &["\"android.intent.category.DEFAULT\""],
            );
        }
        found.join("\n")
    };
    let (view, send) = (with("VIEW"), with("SEND"));

    // Assert
    assert_eq!(
        xml_values(&view, "android:mimeType"),
        ["application/octet-stream", "application/pdf", "image/*"]
    );
    assert_eq!(xml_values(&view, "android:scheme"), ["content"]);
    assert_eq!(
        xml_values(&send, "android:mimeType"),
        ["application/pdf", "image/*"]
    );
    assert_contains_all(
        "AndroidManifest.xml",
        &manifest,
        &["android:launchMode=\"singleTask\""],
    );
    assert_contains_none(
        "AndroidManifest.xml",
        &manifest,
        &["SEND_MULTIPLE", "\"*/*\"", "category.BROWSABLE"],
    );
}

/// T264 AC-5: a new intent is taken, and the one of a recreated activity, or
/// of a start from the recent apps, is not taken again.
#[test]
fn android_activity_takes_an_intent_once() {
    // Act
    let bridge = java_code("IncomingBridge");
    let activity = java_code("DrawActivity");

    // Assert
    assert_in_order(
        "DrawActivity.onCreate",
        java_method(&activity, "onCreate"),
        &["savedInstanceState == null", "incoming.take(getIntent())"],
    );
    assert_contains_all(
        "DrawActivity.onNewIntent",
        java_method(&activity, "onNewIntent"),
        &["incoming.take("],
    );
    assert_contains_all(
        "DrawActivity.onDestroy",
        java_method(&activity, "onDestroy"),
        &["incoming.close()"],
    );
    assert_contains_all(
        "IncomingBridge.take",
        java_method(&bridge, "void take"),
        &["FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY"],
    );
}

/// T264 AC-6: only addresses of other apps, copied on a worker to a numbered
/// file, up to the limit that Rust names.
#[test]
fn android_incoming_bridge_limits_the_copy() {
    // Act
    let bridge = java_code("IncomingBridge");
    let activity = java_code("DrawActivity");
    let module = read("crates/draw-sys/src/android/mod.rs");
    let module = module.split("\nmod tests {").next().unwrap_or(&module);
    let jni = read("crates/draw-sys/src/android/jni.rs");
    let megabytes = draw_sys::android::incoming::MAX_INCOMING_BYTES >> 20;

    // Assert
    assert_contains_all(
        "IncomingBridge.java",
        &bridge,
        &[
            &format!("MAX_BYTES = {megabytes}L << 20"),
            "DONE = 0",
            "REFUSED = 1",
            "TOO_LARGE = 2",
            "NO_SPACE = 3",
            "FAILED = 4",
            "Intent.ACTION_VIEW",
            "Intent.ACTION_SEND",
            "Intent.EXTRA_STREAM",
            "\"content\".equals(",
            "getAuthority()",
            "getPackageName()",
            "getCacheDir()",
            "\"incoming\"",
            "newSingleThreadExecutor(",
            "> MAX_BYTES",
            ".delete()",
            "ENOSPC",
            "nativeIncoming(",
        ],
    );
    let take = java_method(&bridge, "void take");
    assert_contains_all("IncomingBridge.take", take, &["worker.execute("]);
    assert_contains_none("IncomingBridge.take", take, &["openInputStream("]);
    assert_contains_none(
        "IncomingBridge.java",
        &bridge,
        &["getLastPathSegment(", "getPath()", "\"file\""],
    );

    // Assert: both sides of the bridge have the same names.
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &[
            "IncomingBridge incoming = new IncomingBridge(this)",
            "native void nativeIncoming(long",
            "void openPdfFile(long",
            "void convertImage(long",
        ],
    );
    assert_contains_all("mod.rs", module, &["c\"nativeIncoming\""]);
    assert_contains_all("jni.rs", &jni, &["c\"openPdfFile\"", "c\"convertImage\""]);
}

/// T232 AC-6: one action of draw's own. Without a type or an address in the
/// filter, no other app shows draw for it by accident.
#[test]
fn android_manifest_accepts_sessions() {
    // Act
    let manifest = read("packaging/android/app/src/main/AndroidManifest.xml");
    let filters: Vec<&str> = manifest
        .split("<intent-filter")
        .skip(1)
        .filter_map(|rest| rest.split("</intent-filter>").next())
        .filter(|filter| filter.contains("\"io.github.umbender.draw.action.SESSION\""))
        .collect();

    // Assert
    let [filter] = filters.as_slice() else {
        panic!("{} filters for a session", filters.len());
    };
    assert_contains_all(
        "session filter",
        filter,
        &["\"android.intent.category.DEFAULT\""],
    );
    assert_contains_none("session filter", filter, &["<data", "BROWSABLE"]);
    assert_eq!(filter.matches("<action").count(), 1);
}

/// T232 AC-4, AC-6: a message is taken once and read on a worker, addresses
/// of draw itself are refused, and the files are written on a worker.
#[test]
fn android_session_bridge_checks_and_writes() {
    // Act
    let bridge = java_code("SessionBridge");
    let activity = java_code("DrawActivity");
    let module = read("crates/draw-sys/src/android/mod.rs");
    let module = module.split("\nmod tests {").next().unwrap_or(&module);
    let jni = read("crates/draw-sys/src/android/jni.rs");

    // Assert: the message, as the feature note gives it.
    assert_contains_all(
        "SessionBridge.java",
        &bridge,
        &[
            "\"io.github.umbender.draw.action.SESSION\"",
            "\"version\"",
            "\"kind\"",
            "\"session\"",
            "\"question\"",
            "\"page\"",
            "getClipData()",
            "isForeign(",
            "newSingleThreadExecutor(",
            "openOutputStream(",
            "\"wt\"",
            "nativeSession(",
            "nativeSessionWritten(",
        ],
    );
    // Extras of another app can fail to unpack: never on the UI thread.
    let take = java_method(&bridge, "void take");
    assert_contains_all(
        "SessionBridge.take",
        take,
        &["FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY", ".execute("],
    );
    assert_contains_none(
        "SessionBridge.take",
        take,
        &["getStringExtra(", "getIntExtra(", "getClipData("],
    );
    let write = java_method(&bridge, "void write");
    assert_contains_all("SessionBridge.write", write, &[".execute("]);
    assert_contains_none("SessionBridge.write", write, &["openOutputStream("]);
    // What was asked before the end is still written.
    let close = java_method(&bridge, "void close");
    assert_contains_all("SessionBridge.close", close, &[".shutdown()"]);
    // One limit and one row of numbers for the folder that both bridges use.
    assert_contains_all("SessionBridge.java", &bridge, &["IncomingBridge"]);
    assert_contains_none(
        "SessionBridge.java",
        &bridge,
        &[
            "L << 20",
            "new AtomicLong(",
            "shutdownNow(",
            "takePersistableUriPermission(",
        ],
    );

    // Assert: once for each intent.
    assert_in_order(
        "DrawActivity.onCreate",
        java_method(&activity, "onCreate"),
        &["savedInstanceState == null", "sessions.take(getIntent())"],
    );
    assert_contains_all(
        "DrawActivity.onNewIntent",
        java_method(&activity, "onNewIntent"),
        &["sessions.take("],
    );
    assert_contains_all(
        "DrawActivity.onDestroy",
        java_method(&activity, "onDestroy"),
        &["sessions.close()"],
    );

    // Assert: both sides of the bridge have the same names.
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &[
            "SessionBridge sessions = new SessionBridge(this",
            "native void nativeSession(long",
            "native void nativeSessionWritten(long",
            "void writeAddress(long",
        ],
    );
    assert_contains_all(
        "mod.rs",
        module,
        &["c\"nativeSession\"", "c\"nativeSessionWritten\""],
    );
    assert_contains_all("jni.rs", &jni, &["c\"writeAddress\""]);
}

/// T264 AC-5: the loop of the app serves the files that arrive.
#[test]
fn app_serves_the_received_files() {
    let app = read("src/shell/app.rs");
    let code = app.split("\nmod tests {").next().unwrap_or(&app);
    assert_contains_all("app.rs", code, &["incoming: IncomingDesk"]);
    assert_in_order(
        "serve_drawings_and_pdf",
        code,
        &["desks.image.step(", "desks.incoming.step("],
    );
}

/// Checks that `text` has every needle, each after the one before it.
fn assert_in_order(what: &str, text: &str, needles: &[&str]) {
    let mut from = 0;
    for needle in needles {
        let at = text[from..]
            .find(needle)
            .unwrap_or_else(|| panic!("{what}: no `{needle}` in its place:\n{text}"));
        from += at + needle.len();
    }
}

/// T258 AC-1: the photo picker, the file picker and the camera app, with no
/// permission.
#[test]
fn android_images_ask_android_for_each_source() {
    // Act
    let bridge = java_code("ImageBridge");
    let activity = java_code("DrawActivity");
    let jni = read("crates/draw-sys/src/android/jni.rs");

    // Assert
    assert_contains_all(
        "ImageBridge.java",
        &bridge,
        &[
            "PHOTOS = 0",
            "FILE = 1",
            "CAMERA = 2",
            "PICK_IMAGE = 3",
            "Build.VERSION_CODES.TIRAMISU",
            "ACTION_PICK_IMAGES",
            "ACTION_OPEN_DOCUMENT",
            "CATEGORY_OPENABLE",
            "\"image/*\"",
            "ACTION_IMAGE_CAPTURE",
            "EXTRA_OUTPUT",
            "ClipData",
            "FLAG_GRANT_WRITE_URI_PERMISSION",
            "startActivityForResult(",
        ],
    );
    assert_contains_all(
        "ImageBridge.pick",
        java_method(&bridge, "void pick"),
        &["runOnUiThread("],
    );
    assert_contains_none(
        "ImageBridge.java",
        &bridge,
        &[
            "requestPermissions",
            "Manifest.permission",
            "resolveActivity",
        ],
    );
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &[
            "ImageBridge images = new ImageBridge(this)",
            "void pickImage(long",
        ],
    );
    assert_contains_all(
        "DrawActivity.onActivityResult",
        java_method(&activity, "onActivityResult"),
        &[
            "files.onActivityResult(",
            "pdf.onActivityResult(",
            "images.onActivityResult(",
        ],
    );
    assert_contains_all(
        "jni.rs",
        &jni,
        &["c\"pickImage\"", "c\"(JILjava/lang/String;)V\""],
    );
}

/// T258 AC-2: the copy and the PNG are made on the worker thread, which ends
/// with the activity.
#[test]
fn android_images_convert_on_a_worker() {
    // Act
    let bridge = java_code("ImageBridge");
    let activity = java_code("DrawActivity");

    // Assert
    assert_contains_all(
        "ImageBridge.java",
        &bridge,
        &[
            "newSingleThreadExecutor(",
            "\"original\"",
            "\"image.png\"",
            "ARGB_8888",
            "inPreferredColorSpace",
            "ColorSpace.Named.SRGB",
            "recycle()",
        ],
    );
    let result = java_method(&bridge, "onActivityResult");
    assert_contains_all(
        "ImageBridge.onActivityResult",
        result,
        &["worker.execute(", "convert(", "CANCELLED"],
    );
    assert_contains_none(
        "ImageBridge.onActivityResult",
        result,
        &["BitmapFactory", "openInputStream("],
    );
    assert_contains_all(
        "ImageBridge.convert",
        java_method(&bridge, "void convert"),
        &["CompressFormat.PNG"],
    );
    assert_contains_all(
        "ImageBridge.close",
        java_method(&bridge, "void close"),
        &["worker.shutdown()"],
    );
    assert_contains_all(
        "DrawActivity.onDestroy",
        java_method(&activity, "onDestroy"),
        &["files.close()", "pdf.close()", "images.close()"],
    );
}

/// T258 AC-3: the size is read, and Rust gives the target, before a pixel is
/// decoded.
#[test]
fn android_images_read_the_size_before_the_pixels() {
    // Act
    let bridge = java_code("ImageBridge");
    let activity = java_code("DrawActivity");
    let module = read("crates/draw-sys/src/android/mod.rs");

    // Assert
    assert_contains_all(
        "ImageBridge.readBounds",
        java_method(&bridge, "BitmapFactory.Options readBounds"),
        &["inJustDecodeBounds = true"],
    );
    assert_in_order(
        "ImageBridge.convert",
        java_method(&bridge, "void convert"),
        &[
            "readBounds(",
            "nativeImageTarget(",
            "inSampleSize",
            "BitmapFactory.decode",
            "Bitmap.createBitmap(",
            ".compress(",
        ],
    );
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &["native long nativeImageTarget(int"],
    );
    assert_contains_all(
        "mod.rs",
        &module,
        &["c\"nativeImageTarget\"", "c\"(II)J\"", "pack_size("],
    );
}

/// T258 AC-4: each orientation has its turn, applied once and after the scale.
#[test]
fn android_images_apply_the_photo_rotation() {
    // Act
    let bridge = java_code("ImageBridge");
    let orient = java_method(&bridge, "Matrix orient");
    let convert = java_method(&bridge, "void convert");

    // Assert: a turn and then a mirror, as the EXIF values are defined.
    assert_contains_all("ImageBridge.orient", orient, &["TAG_ORIENTATION"]);
    for (orientation, turn) in [
        ("ORIENTATION_FLIP_HORIZONTAL", &["postScale(-1, 1)"][..]),
        ("ORIENTATION_ROTATE_180", &["postRotate(180)"]),
        ("ORIENTATION_FLIP_VERTICAL", &["postScale(1, -1)"]),
        (
            "ORIENTATION_TRANSPOSE",
            &["postRotate(90)", "postScale(-1, 1)"],
        ),
        ("ORIENTATION_ROTATE_90", &["postRotate(90)"]),
        (
            "ORIENTATION_TRANSVERSE",
            &["postRotate(270)", "postScale(-1, 1)"],
        ),
        ("ORIENTATION_ROTATE_270", &["postRotate(270)"]),
    ] {
        let case = orient
            .split("case ")
            .skip(1)
            .find(|case| case.contains(orientation))
            .unwrap_or_else(|| panic!("no `case` for {orientation}:\n{orient}"));
        assert_in_order(orientation, case, turn);
        assert_eq!(
            case.matches(".post").count(),
            turn.len(),
            "{orientation}:\n{case}"
        );
    }
    assert_eq!(convert.matches("orient(").count(), 1, "{convert}");
    assert_contains_all("ImageBridge.convert", convert, &["preScale("]);
    assert_contains_none("ImageBridge.java", &bridge, &["ImageDecoder"]);
}

/// T258 AC-5: the camera app writes only the file of its request, through a
/// private provider.
#[test]
fn android_camera_provider_is_private_and_scoped() {
    // Arrange
    let path = "packaging/android/app/src/main/AndroidManifest.xml";
    let manifest = read(path);

    // Act
    let provider = java_code("CameraProvider");

    // Assert
    assert_well_formed_xml(path, &manifest);
    assert_contains_all(
        path,
        manifest_provider(&manifest, "CameraProvider"),
        &[
            "android:authorities=\"${applicationId}.camera\"",
            "android:exported=\"false\"",
            "android:grantUriPermissions=\"true\"",
        ],
    );
    assert_contains_all(
        "CameraProvider.java",
        &provider,
        &[
            "extends ContentProvider",
            "\".camera\"",
            // The two roots of `AndroidPaths`.
            "getExternalFilesDir(null)",
            "getFilesDir()",
            "\"cache/images\"",
            "\"original\"",
            "\"[0-9]+\"",
            "isDirectory()",
            "parseMode(",
            "OpenableColumns",
            "\"image/jpeg\"",
            "UnsupportedOperationException",
        ],
    );
    assert_contains_none(
        "CameraProvider.java",
        &provider,
        &["getCacheDir()", "mkdir"],
    );
}

/// T258 AC-6: no camera app, a damaged image and a full disk have codes of
/// their own, those of `ImageFailure::from_code`.
#[test]
fn android_images_report_failures_by_kind() {
    // Act
    let bridge = java_code("ImageBridge");
    let activity = java_code("DrawActivity");
    let module = read("crates/draw-sys/src/android/mod.rs");

    // Assert
    assert_contains_all(
        "ImageBridge.java",
        &bridge,
        &[
            "DONE = 0",
            "CANCELLED = 1",
            "FAILED = 2",
            "NO_CAMERA = 3",
            "DAMAGED = 4",
            "NO_SPACE = 5",
            "ErrnoException",
            "OsConstants.ENOSPC",
            "nativeImageResult(",
        ],
    );
    assert_contains_all(
        "ImageBridge.java, no camera app",
        java_catch(&bridge, "ActivityNotFoundException "),
        &["NO_CAMERA"],
    );
    assert_contains_all(
        "ImageBridge.convert",
        java_method(&bridge, "void convert"),
        &[
            "DAMAGED",
            "NO_SPACE",
            "catch (Exception | OutOfMemoryError ",
        ],
    );

    // Assert: both sides of the bridge have the same names.
    assert_contains_all(
        "DrawActivity.java",
        &activity,
        &["native void nativeImageResult(long"],
    );
    assert_contains_all(
        "mod.rs",
        &module,
        &["c\"nativeImageResult\"", "c\"(JILjava/lang/String;)V\""],
    );
}

/// T242 AC-6: the APK asks for no permission and is stock SDK Java only.
#[test]
fn android_manifest_requests_no_permissions() {
    // Arrange
    let manifest = read("packaging/android/app/src/main/AndroidManifest.xml");
    let mut files = Vec::new();
    collect_android_source_files(&repo_root().join("packaging/android/app/src"), &mut files);
    let with_extension = |wanted: &str| -> Vec<&std::path::PathBuf> {
        files
            .iter()
            .filter(|file| file.extension().is_some_and(|ext| ext == wanted))
            .collect()
    };

    // Act
    let java = with_extension("java");
    let kotlin = with_extension("kt");

    // Assert
    assert!(
        !manifest.contains("uses-permission"),
        "the app must not request a permission:\n{manifest}"
    );
    assert!(kotlin.is_empty(), "Kotlin sources: {kotlin:?}");
    assert!(!java.is_empty(), "no Java sources found");
    for file in java {
        let source =
            std::fs::read_to_string(file).unwrap_or_else(|err| panic!("{}: {err}", file.display()));
        for import in source
            .lines()
            .filter_map(|line| line.trim().strip_prefix("import "))
        {
            let import = import.trim_start_matches("static ");
            assert!(
                import.starts_with("android.") || import.starts_with("java."),
                "{}: not a stock SDK import: {import}",
                file.display()
            );
        }
    }
}

/// T277 AC-1: another app that depends on draw defines the entry itself.
#[test]
fn android_entry_is_left_to_the_app_with_the_library_feature() {
    // Arrange
    let manifest = read("Cargo.toml");
    let source = read("src/lib.rs");

    // Act
    let features = toml_section(&manifest, "features");
    let before_entry = source
        .split("pub extern \"Rust\" fn __draw_android_main")
        .next()
        .unwrap_or_default();
    let gate = before_entry
        .lines()
        .rev()
        .find(|line| line.starts_with("#[cfg("));

    // Assert
    assert!(features.contains(&"library = []"), "{features:?}");
    assert!(features.contains(&"default = []"), "{features:?}");
    assert_eq!(
        gate,
        Some("#[cfg(all(target_os = \"android\", not(feature = \"library\")))]")
    );
}
