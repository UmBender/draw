//! Static checks of the GitHub Actions workflows (T73): they call the same
//! gates as `scripts/check.sh`, build on the declared `rust-version`, and
//! pin every action. The workflows are read as plain text, line by line,
//! so no YAML parser is needed (ADR-0014).
//!
//! Also runs `scripts/check.sh` with stand-ins for `cargo`, `rustc`,
//! `systemd-run` and `systemctl`, to check the limits every step gets (T77)
//! and the Windows clippy (T187). Those runs need bash and are Linux-only;
//! the static checks run on the Windows job too.

#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::process::Command;
#[cfg(target_os = "linux")]
use std::sync::OnceLock;

const CI: &str = ".github/workflows/ci.yml";
const NIGHTLY: &str = ".github/workflows/nightly.yml";

/// The Windows target of the port (ADR-T187-7).
const WINDOWS_TARGET: &str = "x86_64-pc-windows-msvc";

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// Number of leading spaces.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Lines nested under the first line equal to `header` at `level` spaces
/// of indentation, up to the next line at that level or less.
fn block<'a>(text: &'a str, level: usize, header: &str) -> Vec<&'a str> {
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

/// The lines of job `name` under `jobs:`.
fn job<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let jobs = block(text, 0, "jobs:");
    let header = format!("  {name}:");
    let mut lines = jobs.into_iter();
    assert!(
        lines.by_ref().any(|line| line.trim_end() == header),
        "no job `{name}`"
    );
    lines.take_while(|line| indent(line) > 2).collect()
}

/// The value after `key:` on a trimmed line, without quotes or comments.
fn value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.trim().trim_start_matches("- ").strip_prefix(key)?;
    let rest = rest.strip_prefix(':')?;
    let rest = rest.split(" #").next().unwrap_or(rest);
    Some(rest.trim().trim_matches(|c| c == '"' || c == '\''))
}

fn values<'a>(lines: &[&'a str], key: &str) -> Vec<&'a str> {
    lines.iter().filter_map(|line| value(line, key)).collect()
}

/// `1.99.1` → `[1, 99, 1]`.
fn version(text: &str) -> Vec<u32> {
    text.split('.')
        .map(|part| {
            part.parse()
                .unwrap_or_else(|err| panic!("version {text}: {err}"))
        })
        .collect()
}

/// The `rust-version` of `Cargo.toml`.
fn rust_version() -> String {
    read("Cargo.toml")
        .lines()
        .find_map(|line| {
            let rest = line
                .strip_prefix("rust-version")?
                .trim_start()
                .strip_prefix('=')?;
            Some(rest.trim().trim_matches('"').to_owned())
        })
        .unwrap_or_else(|| panic!("Cargo.toml has no rust-version"))
}

#[test]
fn ci_workflow_runs_on_push_and_pull_request() {
    // Arrange
    let ci = read(CI);

    // Act
    let on = block(&ci, 0, "on:");

    // Assert
    assert!(on.iter().any(|l| l.trim() == "push:"), "{on:?}");
    assert!(on.iter().any(|l| l.trim() == "pull_request:"), "{on:?}");
    assert!(
        on.iter().any(|l| l.contains("main")),
        "pull requests to main: {on:?}"
    );
    assert!(
        ci.lines().any(|l| l.trim_end() == "concurrency:"),
        "older runs are cancelled"
    );
    assert!(ci.contains("cancel-in-progress: true"));
}

#[test]
fn ci_gates_job_runs_check_script() {
    // Arrange
    let ci = read(CI);

    // Act
    let gates = job(&ci, "gates");

    // Assert
    assert!(
        values(&gates, "run").contains(&"scripts/check.sh"),
        "{gates:?}"
    );
    assert_eq!(values(&gates, "toolchain"), ["stable"]);
    let components = values(&gates, "components").join(",");
    assert!(
        components.contains("rustfmt") && components.contains("clippy"),
        "{components}"
    );
}

#[test]
fn ci_msrv_job_uses_cargo_rust_version() {
    // Arrange
    let ci = read(CI);
    let declared = rust_version();

    // Act
    let msrv = job(&ci, "msrv");

    // Assert
    assert_eq!(values(&msrv, "toolchain"), [declared.as_str()]);
    assert!(
        values(&msrv, "run").contains(&"cargo check --all-targets --locked"),
        "{msrv:?}"
    );
}

#[test]
fn containerfile_rust_is_at_least_rust_version() {
    // Arrange
    let declared = version(&rust_version());

    // Act
    let pinned = read("packaging/Containerfile")
        .lines()
        .find_map(|line| line.strip_prefix("ARG RUST_VERSION=").map(version))
        .unwrap_or_else(|| panic!("Containerfile has no RUST_VERSION"));

    // Assert: cargo refuses a toolchain older than rust-version.
    assert!(pinned >= declared, "{pinned:?} < {declared:?}");
}

#[test]
fn site_install_build_requirement_names_rust_version() {
    // Arrange
    let expected = format!("Rust **{}** or newer", rust_version());

    // Act
    let install = read("site/src/install.md");

    // Assert
    assert!(
        install.contains(&expected),
        "site/src/install.md should say {expected}"
    );
}

#[test]
fn nightly_runs_fuzz_and_soak_on_schedule_and_dispatch() {
    // Arrange
    let nightly = read(NIGHTLY);

    // Act
    let on = block(&nightly, 0, "on:");
    let fuzz = job(&nightly, "fuzz");
    let soak = job(&nightly, "soak");

    // Assert
    assert!(on.iter().any(|l| l.trim() == "schedule:"), "{on:?}");
    assert_eq!(values(&on, "cron").len(), 1, "{on:?}");
    assert!(
        on.iter().any(|l| l.trim() == "workflow_dispatch:"),
        "{on:?}"
    );
    assert!(
        values(&fuzz, "run").contains(&"scripts/check.sh --fuzz"),
        "{fuzz:?}"
    );
    let soak_run = values(&soak, "run").join(" ");
    assert!(soak_run.contains("--release --test soak"), "{soak_run}");
    assert!(
        soak_run.contains("--ignored") && soak_run.contains("--test-threads=1"),
        "{soak_run}"
    );
}

#[test]
fn nightly_uploads_fuzz_regressions_on_failure() {
    // Arrange
    let nightly = read(NIGHTLY);

    // Act
    let fuzz = job(&nightly, "fuzz");

    // Assert
    assert!(values(&fuzz, "if").contains(&"failure()"), "{fuzz:?}");
    assert!(
        values(&fuzz, "uses")
            .iter()
            .any(|u| u.starts_with("actions/upload-artifact@")),
        "{fuzz:?}"
    );
    assert!(
        values(&fuzz, "path").contains(&"tests/fuzz.proptest-regressions"),
        "{fuzz:?}"
    );
}

/// The words of the `apt-get install` lines of job `name` in `workflow`.
fn apt_packages(workflow: &str, name: &str) -> Vec<String> {
    let text = read(workflow);
    let lines = job(&text, name);
    values(&lines, "run")
        .into_iter()
        .filter(|run| run.contains("apt-get install"))
        .flat_map(|run| run.split_whitespace().map(str::to_owned))
        .collect()
}

/// The words of the `apt-get install` lines of the Nightly `e2e` job.
fn e2e_job_packages() -> Vec<String> {
    apt_packages(NIGHTLY, "e2e")
}

/// The first string literal of each call `name(…)` in `text`, where
/// `name` is a whole word: `tool(sway, "wl-paste")` gives `wl-paste`.
fn literal_args(text: &str, name: &str) -> Vec<String> {
    let call = format!("{name}(");
    text.match_indices(&call)
        .filter(|(at, _)| {
            text[..*at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_')
        })
        .filter_map(|(at, _)| {
            let args = text[at + call.len()..].split(')').next()?;
            let (_, rest) = args.split_once('"')?;
            rest.split('"').next().map(str::to_owned)
        })
        .collect()
}

/// The programs the tests start, from the test sources of every crate:
/// literal `Command::new` names and those passed to the `tool` helpers
/// (`tool(sway, "wl-paste")`, `.tool("wl-copy")`). `tests/e2e.rs` is left
/// out: it runs only under `scripts/e2e.sh`, whose tools
/// `regression_T194_nightly_e2e_installs_every_e2e_tool` checks.
fn programs_started_by_tests() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut dirs = vec![root.join("tests")];
    let crates =
        std::fs::read_dir(root.join("crates")).unwrap_or_else(|err| panic!("crates: {err}"));
    dirs.extend(
        crates
            .filter_map(Result::ok)
            .map(|e| e.path().join("tests")),
    );
    let mut programs = Vec::new();
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.filter_map(Result::ok).map(|e| e.path()) {
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs")
                && path != root.join("tests/e2e.rs")
            {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                programs.extend(literal_args(&text, "Command::new"));
                programs.extend(literal_args(&text, "tool"));
            }
        }
    }
    programs.sort();
    programs.dedup();
    programs
}

/// The Ubuntu package of a program the tests start, `None` for programs
/// every runner has.
fn package_of_test_program(program: &str) -> Option<&'static str> {
    match program {
        // python3: on every GitHub runner; the T223 tests skip where it cannot run.
        "bash" | "sh" | "kill" | "sleep" | "true" | "git" | "python3" => None,
        built if built.starts_with("CARGO_BIN_EXE_") => None,
        "sway" | "swaymsg" => Some("sway"),
        "wtype" => Some("wtype"),
        "xclip" => Some("xclip"),
        "xdotool" => Some("xdotool"),
        "Xvfb" => Some("xvfb"),
        "wl-copy" | "wl-paste" => Some("wl-clipboard"),
        "xprop" => Some("x11-utils"),
        other => panic!("add the Ubuntu package of `{other}` to package_of_test_program"),
    }
}

/// T194: the jobs that run every test (`gates` and `coverage` of CI,
/// `fuzz` of the Nightly through `check.sh --fuzz`) need the programs the
/// `draw-sys` integration tests start; those fail, never skip, without
/// them. The jobs installed only Xvfb, or nothing.
#[test]
#[allow(non_snake_case)] // `regression_<ID>_<slug>` (Workflow)
fn regression_T194_ci_test_jobs_install_every_test_program() {
    // Arrange
    let programs = programs_started_by_tests();
    assert!(programs.iter().any(|p| p == "sway"), "{programs:?}");
    assert!(programs.iter().any(|p| p == "wl-paste"), "{programs:?}");

    for (workflow, name) in [(CI, "gates"), (CI, "coverage"), (NIGHTLY, "fuzz")] {
        // Act
        let packages = apt_packages(workflow, name);

        // Assert
        for program in &programs {
            if let Some(package) = package_of_test_program(program) {
                assert!(
                    packages.iter().any(|p| p == package),
                    "{name}: {program} needs {package}, missing from {packages:?}"
                );
            }
        }
    }
}

/// The Ubuntu package that provides an e2e tool.
fn package_of_tool(tool: &str) -> &'static str {
    match tool {
        "sway" | "swaymsg" => "sway",
        "wtype" => "wtype",
        "grim" => "grim",
        "Xvfb" => "xvfb",
        "xdotool" => "xdotool",
        "import" => "imagemagick",
        other => panic!("add the Ubuntu package of `{other}` to package_of_tool"),
    }
}

/// T194: the Wayland half of the suite passed, then `e2e.sh` stopped on
/// `xdotool is not installed`: the job had no X11 tools.
#[test]
#[allow(non_snake_case)] // `regression_<ID>_<slug>` (Workflow)
fn regression_T194_nightly_e2e_installs_every_e2e_tool() {
    // Arrange
    let script = read("scripts/e2e.sh");
    let packages = e2e_job_packages();

    // Act
    let tools: Vec<&str> = script
        .lines()
        .filter_map(|line| line.trim().strip_prefix("need_tools "))
        .flat_map(str::split_whitespace)
        .collect();

    // Assert
    assert!(tools.contains(&"xdotool"), "{tools:?}");
    for tool in tools {
        let package = package_of_tool(tool);
        assert!(
            packages.iter().any(|p| p == package),
            "{tool}: {package} missing from {packages:?}"
        );
    }
}

/// T75: with a stale cache the nightly job compiled the release build inside
/// the memory limit of `e2e.sh`, which is meant for the cases, and was killed.
#[test]
#[allow(non_snake_case)] // `regression_<ID>_<slug>` (Workflow)
fn regression_T75_nightly_builds_e2e_outside_the_memory_limit() {
    // Arrange
    let nightly = read(".github/workflows/nightly.yml");

    // Act
    let build = nightly.find("- run: cargo test --release --test e2e --no-run");
    let run = nightly.find("- run: scripts/e2e.sh");

    // Assert
    assert!(build.is_some() && build < run, "{build:?} {run:?}");
}

/// T236: tests of draw-sys that read or write files stopped Miri, which
/// isolates a program from the file system unless told not to.
#[test]
#[allow(non_snake_case)] // `regression_<ID>_<slug>` (Workflow)
fn regression_T236_miri_may_use_files() {
    let script = read("scripts/unsafe-tests.sh");

    assert!(script.contains("-Zmiri-disable-isolation"), "{script}");
}

/// T194: the X11 run needs the libraries the X11 backend loads.
#[test]
fn nightly_e2e_installs_the_runtime_libraries() {
    // Arrange
    let libs = read("packaging/runtime-libs");
    let packages = e2e_job_packages();

    // Act
    let needed: Vec<&str> = libs
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            match fields.as_slice() {
                [_, role, _, debian] if ["required", "gl", "wayland"].contains(role) => {
                    Some(*debian)
                }
                _ => None,
            }
        })
        .collect();

    // Assert
    assert!(needed.contains(&"libx11-6"), "{needed:?}");
    for package in needed {
        assert!(
            packages.iter().any(|p| p == package),
            "{package} missing from {packages:?}"
        );
    }
}

/// T194: Cargo 1.100 moved the intermediate files out of
/// `target/debug/deps` (the build-dir layout), so `compile_fail.sh` could
/// not find the rlibs it named by hand; it takes them from Cargo's
/// artifact messages instead.
#[test]
#[allow(non_snake_case)] // `regression_<ID>_<slug>` (Workflow)
fn regression_T194_compile_fail_takes_rlibs_from_cargo() {
    // Arrange
    let script = read("scripts/compile_fail.sh");

    // Act
    let code: Vec<&str> = script
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect();

    // Assert
    assert!(
        !code.iter().any(|line| line.contains("target/debug/deps")),
        "{code:?}"
    );
    assert!(
        code.iter()
            .any(|line| line.contains("--message-format=json")),
        "{code:?}"
    );
}

#[test]
fn workflow_actions_are_pinned_to_full_sha() {
    for path in [CI, NIGHTLY] {
        // Arrange
        let text = read(path);
        let lines: Vec<&str> = text.lines().collect();

        // Act
        let uses = values(&lines, "uses");

        // Assert
        assert!(!uses.is_empty(), "{path}: no actions");
        for action in uses {
            let (_, reference) = action
                .split_once('@')
                .unwrap_or_else(|| panic!("{path}: {action} has no ref"));
            assert!(
                reference.len() == 40 && reference.bytes().all(|b| b.is_ascii_hexdigit()),
                "{path}: {action} is not pinned to a commit SHA"
            );
        }
    }
}

#[test]
fn workflow_permissions_are_read_only() {
    for path in [CI, NIGHTLY] {
        // Arrange
        let text = read(path);

        // Act
        let permissions = block(&text, 0, "permissions:");

        // Assert
        assert_eq!(
            permissions.iter().map(|l| l.trim()).collect::<Vec<_>>(),
            ["contents: read"],
            "{path}"
        );
        assert!(!text.contains(": write"), "{path}: no write permission");
    }
}

#[test]
fn readme_has_ci_badge() {
    // Arrange
    let badge = "https://github.com/UmBender/draw/actions/workflows/ci.yml/badge.svg";

    // Act
    let readme = read("README.md");

    // Assert
    assert!(readme.contains(badge), "README has no CI badge");
}

#[test]
fn readme_is_short_and_links_to_site() {
    // Arrange
    let readme = read("README.md");
    let line_count = readme.lines().count();

    // Act / Assert
    assert!(
        line_count <= 70,
        "README.md should be at most 70 lines (got {line_count})"
    );
    assert!(
        readme.contains("[MIT](LICENSE)"),
        "README.md should retain the MIT licence link"
    );
    assert!(
        readme.contains("https://umbender.github.io/draw/"),
        "README.md should link to the documentation site"
    );
    assert!(
        readme.contains("https://umbender.github.io/draw/contributing.html"),
        "README.md should link to the contributing page on the site"
    );
    assert!(
        readme.to_ascii_lowercase().contains("screenshot"),
        "README.md should include a screenshot section or placeholder"
    );
}

/// Records one line per step: its arguments and what it runs under.
#[cfg(target_os = "linux")]
const FAKE_CARGO: &str = r#"#!/usr/bin/env bash
printf '%s | jobs=%s | threads=%s | nice=%s | io=%s | scope=%s\n' "$*" \
    "${CARGO_BUILD_JOBS:-}" "${RUST_TEST_THREADS:-}" "$(nice)" "$(ionice)" \
    "${GATE_SCOPE:-}" >>"$GATE_LOG"
[[ "$1" != "${FAKE_CARGO_FAILS:-}" ]] || exit 101
if [[ "$1" == llvm-cov && -n "${FAKE_SUMMARY:-}" ]]; then
    while (($#)); do
        if [[ "$1" == --output-path ]]; then cp "$FAKE_SUMMARY" "$2"; fi
        shift
    done
fi
"#;

/// Answers `--print sysroot` with the sysroot the test asked for.
#[cfg(target_os = "linux")]
const FAKE_RUSTC: &str = r#"#!/usr/bin/env bash
[[ "$*" == "--print sysroot" ]] || exit 3
printf '%s\n' "$FAKE_SYSROOT"
"#;

/// Runs the command after `--`, passing its own options on to it.
#[cfg(target_os = "linux")]
const FAKE_SYSTEMD_RUN: &str = r#"#!/usr/bin/env bash
[[ -z "${FAKE_SCOPE_FAILS:-}" ]] || exit 1
options=()
while (($#)) && [[ "$1" != -- ]]; do options+=("$1"); shift; done
shift
GATE_SCOPE="${options[*]}" exec "$@"
"#;

/// Answers `show` with the result the test asked for.
#[cfg(target_os = "linux")]
const FAKE_SYSTEMCTL: &str = r#"#!/usr/bin/env bash
[[ " $* " != *" show "* ]] || printf '%s\n' "${FAKE_SCOPE_RESULT:-success}"
"#;

/// The `cargo` subcommands of `check.sh --fuzz`, in order: the second
/// `clippy` is the Windows one (T187), the third and the second `test` are
/// those of the `pdf` feature (T233).
#[cfg(target_os = "linux")]
const GATES: [&str; 8] = [
    "fmt", "clippy", "clippy", "clippy", "test", "test", "doc", "test",
];

/// A sysroot for the fake `rustc`, with the Windows target's library
/// directory when `windows` (T187).
#[cfg(target_os = "linux")]
fn fake_sysroot(windows: bool) -> PathBuf {
    let name = if windows {
        "with-windows"
    } else {
        "without-windows"
    };
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("gate-sysroot")
        .join(name);
    let lib = root.join("lib/rustlib");
    let dir = if windows {
        lib.join(WINDOWS_TARGET)
    } else {
        lib.join("x86_64-unknown-linux-gnu")
    };
    std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    root
}

/// The directory of the stand-ins. They are written once, before any
/// test starts a process: a script still open for writing in a forked
/// child could not be executed (`ETXTBSY`).
#[cfg(target_os = "linux")]
fn fake_tools() -> &'static Path {
    static TOOLS: OnceLock<PathBuf> = OnceLock::new();
    TOOLS.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("gate-tools");
        std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
        for (name, body) in [
            ("cargo", FAKE_CARGO),
            ("rustc", FAKE_RUSTC),
            ("systemd-run", FAKE_SYSTEMD_RUN),
            ("systemctl", FAKE_SYSTEMCTL),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, body).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        }
        dir
    })
}

/// What one run of `check.sh --fuzz` did.
#[cfg(target_os = "linux")]
struct GateRun {
    code: Option<i32>,
    /// Standard output followed by standard error.
    output: String,
    /// One recorded line per `cargo` step.
    steps: Vec<String>,
}

/// Runs `check.sh --fuzz` with the stand-ins, in an environment holding
/// none of the limits, so that they can only come from the script. The
/// fake `rustc` has the Windows target unless `env` names another
/// `FAKE_SYSROOT`.
#[cfg(target_os = "linux")]
fn run_gates(test: &str, env: &[(&str, &str)]) -> GateRun {
    let tools = fake_tools();
    let log = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("gate-{test}.log"));
    if log.exists() {
        std::fs::remove_file(&log).unwrap_or_else(|err| panic!("{}: {err}", log.display()));
    }
    let path = std::env::var("PATH").unwrap_or_else(|err| panic!("PATH: {err}"));
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/check.sh");

    let result = Command::new(script)
        .arg("--fuzz")
        .env("PATH", format!("{}:{path}", tools.display()))
        .env("FAKE_SYSROOT", fake_sysroot(true))
        .env("GATE_LOG", &log)
        .env_remove("CARGO_BUILD_JOBS")
        .env_remove("RUST_TEST_THREADS")
        .env_remove("DRAW_GATE_JOBS")
        .env_remove("DRAW_GATE_THREADS")
        .env_remove("DRAW_GATE_MEMORY")
        .env_remove("DRAW_GATE_CPU")
        .env("COMPILE_FAIL_CMD", "true")
        .envs(env.iter().copied())
        .output()
        .unwrap_or_else(|err| panic!("check.sh: {err}"));

    let steps = std::fs::read_to_string(&log).unwrap_or_default();
    GateRun {
        code: result.status.code(),
        output: format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ),
        steps: steps.lines().map(str::to_owned).collect(),
    }
}

/// The value of `name` in a recorded step.
#[cfg(target_os = "linux")]
fn field<'a>(step: &'a str, name: &str) -> &'a str {
    let prefix = format!("{name}=");
    step.split(" | ")
        .find_map(|part| part.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("no {name} in {step}"))
}

/// The `cargo` subcommand of a recorded step.
#[cfg(target_os = "linux")]
fn subcommand(step: &str) -> &str {
    step.split(' ').next().unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn subcommands(run: &GateRun) -> Vec<&str> {
    run.steps.iter().map(|step| subcommand(step)).collect()
}

/// The arguments of a recorded step, without what it runs under.
#[cfg(target_os = "linux")]
fn arguments(step: &str) -> &str {
    step.split(" | ").next().unwrap_or_default()
}

/// T187 AC-1: the Windows target is linted from Linux, right after the
/// Linux clippy, within the same limits.
#[test]
#[cfg(target_os = "linux")]
fn check_sh_lints_the_windows_target() {
    // Arrange, Act
    let run = run_gates("windows-clippy", &[]);

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
    assert_eq!(subcommands(&run), GATES);
    let expected =
        format!("clippy --target {WINDOWS_TARGET} --workspace --all-targets -- -D warnings");
    assert_eq!(arguments(&run.steps[2]), expected, "{:?}", run.steps);
    assert!(run.output.contains("==> clippy-windows"), "{}", run.output);
}

/// T187 AC-1: without the Windows target, `check.sh` says how to install
/// it and runs the other gates.
#[test]
#[cfg(target_os = "linux")]
fn check_sh_says_how_to_install_the_windows_target() {
    // Arrange
    let sysroot = fake_sysroot(false);
    let sysroot = sysroot.to_str().unwrap_or_default();

    // Act
    let run = run_gates("no-windows-target", &[("FAKE_SYSROOT", sysroot)]);

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
    assert_eq!(
        subcommands(&run),
        ["fmt", "clippy", "clippy", "test", "test", "doc", "test"],
        "{:?}",
        run.steps
    );
    let hint = format!("rustup target add {WINDOWS_TARGET}");
    assert!(run.output.contains(&hint), "{}", run.output);
    assert!(
        !run.steps.iter().any(|step| step.contains("--target")),
        "{:?}",
        run.steps
    );
}

#[test]
#[cfg(target_os = "linux")]
fn gates_limit_threads() {
    // Arrange, Act
    let run = run_gates("threads", &[]);

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
    assert_eq!(subcommands(&run), GATES);
    for step in &run.steps {
        assert_eq!(field(step, "jobs"), "1", "{step}");
        assert_eq!(field(step, "threads"), "3", "{step}");
    }
}

#[test]
#[cfg(target_os = "linux")]
fn gates_stop_when_the_tests_fail() {
    // Arrange, Act
    let run = run_gates("tests-fail", &[("FAKE_CARGO_FAILS", "test")]);

    // Assert
    assert_ne!(run.code, Some(0), "{}", run.output);
    assert_eq!(
        subcommands(&run),
        ["fmt", "clippy", "clippy", "clippy", "test"]
    );
    assert!(
        arguments(&run.steps[4]).contains("--no-fail-fast"),
        "{:?}",
        run.steps
    );
}

#[test]
#[cfg(target_os = "linux")]
fn gates_stop_when_the_compile_fail_tests_fail() {
    // Arrange, Act
    let run = run_gates("compile-fail", &[("COMPILE_FAIL_CMD", "false")]);

    // Assert
    assert_ne!(run.code, Some(0), "{}", run.output);
    assert!(run.output.contains("==> compile-fail"), "{}", run.output);
    assert_eq!(
        subcommands(&run),
        ["fmt", "clippy", "clippy", "clippy", "test", "test"]
    );
}

#[test]
#[cfg(target_os = "linux")]
fn gates_run_under_a_memory_cap() {
    // Arrange, Act
    let run = run_gates("cap", &[]);

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
    assert_eq!(subcommands(&run), GATES);
    for step in &run.steps {
        let scope: Vec<&str> = field(step, "scope").split(' ').collect();
        for option in [
            "--user",
            "--scope",
            "MemoryMax=1536M",
            "MemorySwapMax=0",
            "CPUQuota=300%",
        ] {
            assert!(scope.contains(&option), "{option} missing: {step}");
        }
    }
}

#[test]
#[cfg(target_os = "linux")]
fn gates_run_at_low_priority() {
    // Arrange, Act
    let run = run_gates("priority", &[]);

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
    assert_eq!(subcommands(&run), GATES);
    for step in &run.steps {
        assert_eq!(field(step, "nice"), "19", "{step}");
        assert_eq!(field(step, "io"), "idle", "{step}");
        let scope: Vec<&str> = field(step, "scope").split(' ').collect();
        for option in ["CPUWeight=1", "IOWeight=1"] {
            assert!(scope.contains(&option), "{option} missing: {step}");
        }
    }
}

#[test]
#[cfg(target_os = "linux")]
fn gates_warn_without_a_memory_cap() {
    // Arrange, Act
    let run = run_gates("no-cap", &[("FAKE_SCOPE_FAILS", "1")]);

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
    assert_eq!(subcommands(&run), GATES);
    for step in &run.steps {
        assert_eq!(field(step, "scope"), "", "{step}");
        assert_eq!(field(step, "jobs"), "1", "{step}");
        assert_eq!(field(step, "threads"), "3", "{step}");
        assert_eq!(field(step, "nice"), "19", "{step}");
        assert_eq!(field(step, "io"), "idle", "{step}");
    }
    assert!(
        run.output
            .lines()
            .any(|l| l.contains("memory cap") && l.contains("not enforced")),
        "{}",
        run.output
    );
}

#[test]
#[cfg(target_os = "linux")]
fn gates_name_step_and_limit_when_out_of_memory() {
    // Arrange, Act
    let run = run_gates(
        "out-of-memory",
        &[
            ("FAKE_CARGO_FAILS", "clippy"),
            ("FAKE_SCOPE_RESULT", "oom-kill"),
        ],
    );

    // Assert
    assert_eq!(run.code, Some(101), "{}", run.output);
    assert_eq!(subcommands(&run), ["fmt", "clippy"]);
    assert!(
        run.output
            .lines()
            .any(|l| l.contains("clippy") && l.contains("1536M") && l.contains("memory limit")),
        "{}",
        run.output
    );
}

#[test]
#[cfg(target_os = "linux")]
fn gates_blame_no_limit_for_an_ordinary_failure() {
    // Arrange, Act
    let run = run_gates("ordinary-failure", &[("FAKE_CARGO_FAILS", "clippy")]);

    // Assert
    assert_eq!(run.code, Some(101), "{}", run.output);
    assert_eq!(subcommands(&run), ["fmt", "clippy"]);
    assert!(!run.output.contains("memory limit"), "{}", run.output);
}

// ---- coverage ratchet (T130) ----

/// A `cargo llvm-cov --json` summary: `(file, lines, covered)`.
#[cfg(target_os = "linux")]
fn summary_json(files: &[(&str, u32, u32)]) -> String {
    let files: Vec<String> = files
        .iter()
        .map(|(name, count, covered)| {
            format!(
                r#"{{"filename":"/work/draw/{name}","summary":{{"lines":{{"count":{count},"covered":{covered}}}}}}}"#
            )
        })
        .collect();
    format!(r#"{{"data":[{{"files":[{}]}}]}}"#, files.join(","))
}

/// What one run of `coverage.sh` did.
#[cfg(target_os = "linux")]
struct CoverageRun {
    code: Option<i32>,
    /// Standard output followed by standard error.
    output: String,
    /// The recorded `cargo` steps.
    steps: Vec<String>,
}

/// Runs `coverage.sh` with the stand-ins. `summary` is the JSON the fake
/// `cargo llvm-cov` writes (when `use_flag` is false) or the file passed
/// with `--summary`; `baseline` is the content of the baseline file.
#[cfg(target_os = "linux")]
fn run_coverage(test: &str, summary: &str, baseline: &str, use_flag: bool) -> CoverageRun {
    let tools = fake_tools();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("coverage-{test}"));
    std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
    let write = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        path
    };
    let summary_path = write("summary.json", summary);
    let baseline_path = write("baseline.toml", baseline);
    let log = dir.join("cargo.log");
    if log.exists() {
        std::fs::remove_file(&log).unwrap_or_else(|err| panic!("{}: {err}", log.display()));
    }
    let path = std::env::var("PATH").unwrap_or_else(|err| panic!("PATH: {err}"));
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/coverage.sh");

    let mut command = Command::new("bash");
    command
        .arg(script)
        .arg("--baseline")
        .arg(&baseline_path)
        .env("PATH", format!("{}:{path}", tools.display()))
        .env("GATE_LOG", &log)
        .env("FAKE_SUMMARY", &summary_path)
        .env_remove("CARGO_BUILD_JOBS")
        .env_remove("RUST_TEST_THREADS")
        .env_remove("DRAW_GATE_JOBS")
        .env_remove("DRAW_GATE_THREADS")
        .env_remove("DRAW_GATE_MEMORY")
        .env_remove("DRAW_GATE_CPU");
    if use_flag {
        command.arg("--summary").arg(&summary_path);
    }
    let result = command
        .output()
        .unwrap_or_else(|err| panic!("coverage.sh: {err}"));

    let steps = std::fs::read_to_string(&log).unwrap_or_default();
    CoverageRun {
        code: result.status.code(),
        output: format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ),
        steps: steps.lines().map(str::to_owned).collect(),
    }
}

/// Two `core` files at 90 % together, one `shell` file at 50 %, and a
/// file outside `src/` that is ignored.
#[cfg(target_os = "linux")]
fn sample_summary() -> String {
    summary_json(&[
        ("src/core/a.rs", 100, 90),
        ("src/core/tools/b.rs", 100, 90),
        ("src/shell/c.rs", 200, 100),
        ("tests/ci.rs", 50, 50),
    ])
}

#[test]
#[cfg(target_os = "linux")]
fn coverage_summary_is_parsed() {
    // Arrange, Act
    let run = run_coverage(
        "parsed",
        &sample_summary(),
        "core = 90.0\nshell = 50.0\n",
        true,
    );

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
    let lines: Vec<&str> = run.output.lines().map(str::trim).collect();
    assert!(lines.contains(&"core 90.0"), "{}", run.output);
    assert!(lines.contains(&"shell 50.0"), "{}", run.output);
    assert!(!run.output.contains("tests"), "{}", run.output);
    assert!(run.steps.is_empty(), "--summary must skip cargo");
}

#[test]
#[cfg(target_os = "linux")]
fn coverage_script_runs_under_the_caps() {
    // Arrange, Act
    let run = run_coverage(
        "caps",
        &sample_summary(),
        "core = 90.0\nshell = 50.0\n",
        false,
    );

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
    assert_eq!(run.steps.len(), 1, "{:?}", run.steps);
    let step = &run.steps[0];
    assert_eq!(subcommand(step), "llvm-cov");
    assert_eq!(field(step, "jobs"), "1");
    assert_eq!(field(step, "threads"), "3");
    assert_eq!(field(step, "nice"), "19");
    assert!(field(step, "scope").contains("MemoryMax=1536M"), "{step}");
}

#[test]
#[cfg(target_os = "linux")]
fn ratchet_fails_when_a_module_falls() {
    // Arrange: core is 90.0, the baseline says 91.0.
    let run = run_coverage(
        "falls",
        &sample_summary(),
        "core = 91.0\nshell = 50.0\n",
        true,
    );

    // Assert
    assert_eq!(run.code, Some(1), "{}", run.output);
    assert!(
        run.output.contains("core") && run.output.contains("fell"),
        "{}",
        run.output
    );
}

#[test]
#[cfg(target_os = "linux")]
fn ratchet_asks_to_raise_the_baseline() {
    // Arrange: shell is 50.0, the baseline says 49.0.
    let run = run_coverage(
        "raise",
        &sample_summary(),
        "core = 90.0\nshell = 49.0\n",
        true,
    );

    // Assert
    assert_eq!(run.code, Some(1), "{}", run.output);
    assert!(
        run.output.contains("shell") && run.output.contains("coverage-baseline.toml"),
        "{}",
        run.output
    );
}

#[test]
#[cfg(target_os = "linux")]
fn ratchet_passes_within_the_tolerance() {
    // Arrange: 0.5 below and 0.5 above are both accepted.
    let run = run_coverage(
        "tolerance",
        &sample_summary(),
        "core = 90.5\nshell = 49.5\n",
        true,
    );

    // Assert
    assert_eq!(run.code, Some(0), "{}", run.output);
}

#[test]
#[cfg(target_os = "linux")]
fn ratchet_fails_for_a_module_without_a_baseline() {
    // Arrange, Act
    let run = run_coverage("missing", &sample_summary(), "core = 90.0\n", true);

    // Assert
    assert_eq!(run.code, Some(1), "{}", run.output);
    assert!(
        run.output.contains("shell") && run.output.contains("no baseline"),
        "{}",
        run.output
    );
}

#[test]
fn ci_coverage_job_runs_the_ratchet() {
    // Arrange
    let text = read(CI);

    // Act
    let coverage = job(&text, "coverage");

    // Assert
    assert!(
        values(&coverage, "run").contains(&"bash scripts/coverage.sh"),
        "the coverage job must run scripts/coverage.sh"
    );
}

#[test]
fn quality_gates_name_the_coverage_ratchet() {
    // Arrange, Act
    let gates = read("docs/process/Quality Gates.md");

    // Assert
    assert!(gates.contains("scripts/coverage.sh"), "gate not listed");
    assert!(
        gates.contains("coverage-baseline.toml"),
        "baseline not named"
    );
    let done = gates
        .split("## Definition of Done")
        .nth(1)
        .unwrap_or_default();
    assert!(
        done.contains("coverage"),
        "Definition of Done does not name coverage"
    );
}

// ---- Windows (T187) ----

/// The gates of `check.sh` that `check.ps1` leaves out: the Windows clippy
/// (clippy on Windows already lints Windows) and the compile-fail tests (a
/// bash script over Linux-only code), ADR-T187-7.
const LINUX_ONLY_GATES: [&str; 2] = ["clippy-windows", "compile-fail"];

/// One gate of a check script.
#[derive(Debug, PartialEq, Eq)]
struct Gate {
    /// Variables set for this gate only, as `(name, value)`.
    env: Vec<(String, String)>,
    name: String,
    /// The command, quotes removed.
    command: String,
}

/// The gates of `check.sh`: lines `[VAR=value] gate "name" command...`.
fn sh_gates(text: &str) -> Vec<Gate> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (prefix, rest) = line.split_once("gate \"")?;
            let (name, command) = rest.split_once('"')?;
            let env = prefix
                .trim()
                .split_once('=')
                .map(|(key, value)| (key.to_owned(), value.trim_matches('"').to_owned()))
                .into_iter()
                .collect();
            Some(Gate {
                env,
                name: name.to_owned(),
                command: command.trim().to_owned(),
            })
        })
        .collect()
}

/// The gates of `check.ps1`: lines `gate 'name' { command }`, each with the
/// `$env:VAR = 'value'` lines just before it.
fn ps1_gates(text: &str) -> Vec<Gate> {
    let mut env = Vec::new();
    let mut gates = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.strip_prefix("$env:").and_then(|r| r.split_once('=')) {
            env.push((
                key.trim().to_owned(),
                value.trim().trim_matches('\'').to_owned(),
            ));
            continue;
        }
        let Some((name, rest)) = line
            .strip_prefix("gate '")
            .and_then(|rest| rest.split_once('\''))
        else {
            continue;
        };
        let command = rest
            .trim()
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
            .unwrap_or_else(|| panic!("gate '{name}' has no {{ command }}: {line}"));
        gates.push(Gate {
            env: std::mem::take(&mut env),
            name: name.to_owned(),
            command: command.replace('\'', "").trim().to_owned(),
        });
    }
    gates
}

/// T187 AC-1: the CI `gates` job can run the Windows clippy of `check.sh`.
#[test]
fn ci_gates_job_installs_the_windows_target() {
    // Arrange
    let ci = read(CI);

    // Act
    let gates = job(&ci, "gates");

    // Assert
    assert_eq!(values(&gates, "targets"), [WINDOWS_TARGET], "{gates:?}");
}

/// T187 AC-6: a Windows job runs `check.ps1`, which has fmt, clippy and
/// the whole test suite.
#[test]
fn ci_has_a_windows_job_with_the_gates() {
    // Arrange
    let ci = read(CI);

    // Act
    let windows = job(&ci, "windows");
    let gates = ps1_gates(&read("scripts/check.ps1"));

    // Assert
    assert_eq!(values(&windows, "runs-on"), ["windows-latest"]);
    assert_eq!(values(&windows, "toolchain"), ["stable"]);
    let components = values(&windows, "components").join(",");
    assert!(
        components.contains("rustfmt") && components.contains("clippy"),
        "{components}"
    );
    assert!(
        values(&windows, "run").contains(&"./scripts/check.ps1"),
        "{windows:?}"
    );
    assert_eq!(values(&windows, "shell"), ["pwsh"]);
    for (name, command) in [
        ("format", "cargo fmt --all -- --check"),
        (
            "clippy",
            "cargo clippy --workspace --all-targets -- -D warnings",
        ),
        (
            "tests",
            "cargo test --workspace --all-targets --no-fail-fast",
        ),
    ] {
        assert!(
            gates.iter().any(|g| g.name == name && g.command == command),
            "{name}: {command} missing from {gates:?}"
        );
    }
}

/// T217 AC-3: the gates step of the Windows job ends a hung run after 20
/// minutes, while the job keeps its 60.
#[test]
fn ci_windows_gates_have_a_time_limit() {
    // Arrange
    let ci = read(CI);

    // Act
    let windows = job(&ci, "windows");
    let at = windows
        .iter()
        .position(|line| line.trim() == "- run: ./scripts/check.ps1")
        .unwrap_or_else(|| panic!("no check.ps1 step: {windows:?}"));
    let step: Vec<&str> = windows[at + 1..]
        .iter()
        .copied()
        .take_while(|line| !line.trim_start().starts_with("- "))
        .collect();

    // Assert
    assert_eq!(values(&step, "timeout-minutes"), ["20"], "{step:?}");
    assert_eq!(values(&windows, "timeout-minutes").first(), Some(&"60"));
}

/// T233 AC-6: both check scripts lint and test the `pdf` feature, each right
/// after its plain gate, and both CI jobs get the library before the gates.
#[test]
fn pdf_feature_is_in_the_gates() {
    // Arrange
    let sh = sh_gates(&read("scripts/check.sh"));
    let ps1 = ps1_gates(&read("scripts/check.ps1"));
    let ci = read(CI);

    for (gates, clippy) in [(&sh, "clippy-windows"), (&ps1, "clippy")] {
        for (before, name, command) in [
            (
                clippy,
                "clippy-pdf",
                "cargo clippy -p draw --features pdf --all-targets -- -D warnings",
            ),
            (
                "tests",
                "tests-pdf",
                "cargo test -p draw --features pdf --lib -- pdf",
            ),
        ] {
            // Act
            let at = gates.iter().position(|gate| gate.name == name);

            // Assert
            let at = at.unwrap_or_else(|| panic!("no {name}: {gates:?}"));
            assert_eq!(gates[at].command, command);
            assert!(gates[at].env.is_empty(), "{:?}", gates[at]);
            assert_eq!(gates[at - 1].name, before);
        }
    }
    for (name, check) in [
        ("gates", "scripts/check.sh"),
        ("windows", "./scripts/check.ps1"),
    ] {
        let steps = job(&ci, name);
        let runs = values(&steps, "run");
        let place = |wanted: &str| runs.iter().position(|run| *run == wanted);
        let library = place("bash scripts/pdfium.sh");
        assert!(library.is_some() && library < place(check), "{runs:?}");
    }
}

/// T233 AC-6: `pdfium.sh` takes the pinned archive of its system and checks
/// it before it unpacks it.
#[test]
fn pdfium_script_checks_the_sha256() {
    // Arrange, Act
    let script = read("scripts/pdfium.sh");
    let code: Vec<&str> = script
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .collect();
    let first = |wanted: &str| code.iter().position(|line| line.contains(wanted));

    // Assert
    assert!(script.starts_with("#!/usr/bin/env bash\n"));
    for wanted in [
        "set -euo pipefail",
        "https://github.com/bblanchon/pdfium-binaries/releases/download/",
        "chromium/8244",
        "pdfium-linux-x64.tgz",
        "ad5d71bf468039425f6022ddcb1e4e30059dba4f5b72c65a22cd1f9b4d9aff44",
        "pdfium-win-x64.tgz",
        "10b05c6add7e0cdc5d675321b794215356c3ec48bff410c673d62a83538b798b",
        "libpdfium.so",
        "pdfium.dll",
        "target/pdfium",
    ] {
        assert!(first(wanted).is_some(), "{wanted} missing");
    }
    let (download, check, unpack) = (first("curl "), first("sha256sum"), first("tar "));
    assert!(
        download.is_some() && download < check && check < unpack,
        "curl {download:?}, sha256sum {check:?}, tar {unpack:?}"
    );
}

/// T187 AC-6: `check.ps1` runs the gates of `check.sh`, in the same order,
/// with the same commands and variables, minus the Linux-only ones.
#[test]
fn check_ps1_and_check_sh_run_the_same_gates() {
    // Arrange
    let sh = sh_gates(&read("scripts/check.sh"));
    let ps1 = ps1_gates(&read("scripts/check.ps1"));

    // Act
    let portable: Vec<Gate> = sh
        .into_iter()
        .filter(|gate| !LINUX_ONLY_GATES.contains(&gate.name.as_str()))
        .collect();

    // Assert
    assert!(
        portable.iter().any(|gate| gate.name == "tests"),
        "{portable:?}"
    );
    assert_eq!(ps1, portable);
}

/// T187 AC-5: every text file is checked out with LF on every OS, the
/// index holds no CRLF, and every file that is not text is `binary`.
#[test]
fn gitattributes_keeps_lf_and_binary_goldens() {
    // Arrange
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = read(".gitattributes");
    let rules: Vec<Vec<&str>> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split_whitespace().collect())
        .collect();
    let binary: Vec<&str> = rules
        .iter()
        .filter(|rule| rule.len() == 2 && rule[1] == "binary")
        .filter_map(|rule| rule[0].strip_prefix("*."))
        .collect();

    // Act
    let listed = Command::new("git")
        .args(["ls-files", "--eol"])
        .current_dir(root)
        .output()
        .unwrap_or_else(|err| panic!("git ls-files: {err}"));
    let listed = String::from_utf8_lossy(&listed.stdout);

    // Assert
    assert!(
        rules
            .iter()
            .any(|rule| rule == &["*", "text=auto", "eol=lf"]),
        "{rules:?}"
    );
    for extension in ["png", "ppm", "ttf", "otf"] {
        assert!(binary.contains(&extension), "{extension}: {binary:?}");
    }
    let mut files = 0;
    for line in listed.lines() {
        let Some((info, name)) = line.split_once('\t') else {
            continue;
        };
        files += 1;
        let index = info.split_whitespace().next().unwrap_or_default();
        assert!(
            index != "i/crlf" && index != "i/mixed",
            "{name} has CRLF in the index"
        );
        let Ok(bytes) = std::fs::read(root.join(name)) else {
            continue;
        };
        if std::str::from_utf8(&bytes).is_err() || bytes.contains(&0) {
            let extension = Path::new(name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            assert!(
                binary.contains(&extension),
                "{name} is not text and has no binary rule"
            );
        }
    }
    assert!(files > 100, "git listed {files} files");
}

/// Writes a fake `gh` into a fresh temporary directory and returns it.
#[cfg(target_os = "linux")]
fn write_fake_gh() -> PathBuf {
    let stub_dir =
        std::env::temp_dir().join(format!("draw-release-win-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stub_dir);
    std::fs::create_dir_all(&stub_dir).unwrap_or_else(|err| panic!("mkdir: {err}"));
    let gh_path = stub_dir.join("gh");
    let gh_script = r#"#!/usr/bin/env bash
case "${1:-}" in
  run)
    if [[ "${FAKE_GH_RUN_MISSING:-0}" == "1" ]]; then
      echo "[]"
    else
      echo '[{"databaseId":123,"headSha":"'"$(git rev-parse HEAD)"'"}]'
    fi
    ;;
  api)
    # Realistic jobs JSON; the `--jq` filter is applied with the system jq.
    filter=""
    while [[ $# -gt 0 ]]; do
      if [[ "$1" == "--jq" ]]; then filter="$2"; fi
      shift
    done
    win="${FAKE_GH_CONCLUSION:-success}"
    if [[ "$win" == "null" ]]; then win_json=null; else win_json="\"$win\""; fi
    if [[ "${FAKE_GH_ONLY_OTHER:-0}" == "1" ]]; then
      jobs='{"name":"check (stable)","conclusion":"success"}'
    else
      jobs='{"name":"check (stable)","conclusion":"success"},{"name":"windows (stable)","conclusion":'"$win_json"'}'
    fi
    echo '{"total_count":2,"jobs":['"$jobs"']}' | jq -r "$filter"
    ;;
  *)
    exit 1
    ;;
esac
"#;
    std::fs::write(&gh_path, gh_script).unwrap_or_else(|err| panic!("write gh: {err}"));
    std::fs::set_permissions(&gh_path, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|err| panic!("chmod gh: {err}"));
    stub_dir
}

/// T204 AC-2: `scripts/release.sh` gates packaging on the Windows CI job
/// for `HEAD`.
#[cfg(target_os = "linux")]
#[test]
fn release_requires_the_windows_job() {
    // Arrange
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cargo_toml = read("Cargo.toml");
    let version = cargo_toml
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
        .unwrap_or_else(|| panic!("no version in Cargo.toml"))
        .to_owned();

    // Act 1: --dry-run orders windows-ci before package.
    let dry = Command::new("bash")
        .args(["scripts/release.sh", "--dry-run", &version])
        .current_dir(root)
        .output()
        .unwrap_or_else(|err| panic!("release.sh --dry-run: {err}"));
    let dry_out = String::from_utf8_lossy(&dry.stdout);
    let dry_err = String::from_utf8_lossy(&dry.stderr);
    assert!(dry.status.success(), "{dry_err}");
    let at = |step: &str| {
        dry_out
            .find(&format!("==> {step}"))
            .unwrap_or_else(|| panic!("no step {step} in {dry_out}"))
    };
    assert!(at("windows-ci") < at("package"), "{dry_out}");

    // Act 2: DRAW_RELEASE_FAIL=windows-ci stops before package.
    let fail = Command::new("bash")
        .args(["scripts/release.sh", "--dry-run", &version])
        .env("DRAW_RELEASE_FAIL", "windows-ci")
        .current_dir(root)
        .output()
        .unwrap_or_else(|err| panic!("release.sh fail: {err}"));
    let fail_out = String::from_utf8_lossy(&fail.stdout);
    assert!(!fail.status.success());
    assert!(!fail_out.contains("==> package"), "{fail_out}");

    // Act 3: stub `gh`, `scripts/check.sh`, `scripts/e2e.sh`, `scripts/package.sh`
    // via a temporary bin directory on PATH for `gh` and test missing/failed/pending/success.
    let stub_dir = write_fake_gh();

    let path_env = format!(
        "{}:{}",
        stub_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    for (label, missing, conclusion, only_other) in [
        ("missing", "1", "success", "0"),
        ("failed", "0", "failure", "0"),
        ("pending", "0", "null", "0"),
        ("only-other-job", "0", "success", "1"),
    ] {
        let out = Command::new("bash")
            .args(["scripts/release.sh", "--check-windows-ci"])
            .env("PATH", &path_env)
            .env("FAKE_GH_RUN_MISSING", missing)
            .env("FAKE_GH_CONCLUSION", conclusion)
            .env("FAKE_GH_ONLY_OTHER", only_other)
            .current_dir(root)
            .output()
            .unwrap_or_else(|err| panic!("release.sh {label}: {err}"));
        assert!(
            !out.status.success(),
            "expected {label} windows job to fail release.sh"
        );
    }

    let ok = Command::new("bash")
        .args(["scripts/release.sh", "--check-windows-ci"])
        .env("PATH", &path_env)
        .env("FAKE_GH_RUN_MISSING", "0")
        .env("FAKE_GH_CONCLUSION", "success")
        .current_dir(root)
        .output()
        .unwrap_or_else(|err| panic!("release.sh success: {err}"));
    assert!(
        ok.status.success(),
        "expected success windows job to pass: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let _ = std::fs::remove_dir_all(&stub_dir);
}

/// T211 AC-2: the job name in `release.sh` is the one `ci.yml` gives its
/// Windows job.
#[test]
fn release_gate_names_the_ci_job() {
    // Arrange
    let script = read("scripts/release.sh");
    let ci = read(".github/workflows/ci.yml");

    // Act
    let in_script = script
        .split("select(.name == \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("no select(.name == \"…\") in release.sh"));
    let in_ci = ci
        .split("\n  windows:")
        .nth(1)
        .and_then(|rest| rest.lines().find_map(|l| l.trim().strip_prefix("name: ")))
        .unwrap_or_else(|| panic!("no jobs.windows.name in ci.yml"));

    // Assert
    assert_eq!(in_script, in_ci);
}

/// T204 AC-1: `.github/workflows/nightly.yml` runs `./scripts/e2e.ps1` on
/// `windows-latest`.
#[test]
fn nightly_has_windows_e2e_job() {
    // Arrange
    let nightly = read(NIGHTLY);

    // Act
    let win = job(&nightly, "e2e-windows");

    // Assert
    assert_eq!(values(&win, "runs-on"), ["windows-latest"]);
    assert!(
        values(&win, "run").contains(&"./scripts/e2e.ps1"),
        "{win:?}"
    );
}

/// The `sparse-checkout` settings of a job: the cone mode and the patterns.
fn sparse_checkout<'a>(job: &[&'a str]) -> (Vec<&'a str>, Vec<&'a str>) {
    let patterns = job
        .iter()
        .position(|line| line.trim() == "sparse-checkout: |")
        .map_or_else(Vec::new, |at| {
            job[at + 1..]
                .iter()
                .take_while(|line| indent(line) > indent(job[at]))
                .map(|line| line.trim())
                .collect()
        });
    (values(job, "sparse-checkout-cone-mode"), patterns)
}

/// T214 AC-1: the Windows job of the nightly checks out like the one of
/// `ci.yml`, because one task note has a name Windows cannot write, and it
/// cannot hang for the six hours a job has by default.
#[test]
fn nightly_windows_job_checks_out_like_ci() {
    // Arrange
    let ci = read(CI);
    let nightly = read(NIGHTLY);
    let gates = job(&ci, "windows");
    let e2e = job(&nightly, "e2e-windows");

    // Act
    let protect = e2e
        .iter()
        .position(|line| value(line, "run") == Some("git config --global core.protectNTFS false"));
    let checkout = e2e
        .iter()
        .position(|line| line.contains("uses: actions/checkout@"));
    let wanted = sparse_checkout(&gates);

    // Assert
    assert!(
        protect.is_some() && protect < checkout,
        "protectNTFS at {protect:?}, checkout at {checkout:?}: {e2e:?}"
    );
    assert!(wanted.1.len() > 1, "{wanted:?}");
    assert_eq!(sparse_checkout(&e2e), wanted);
    assert_eq!(values(&e2e, "timeout-minutes").len(), 1, "{e2e:?}");
}
