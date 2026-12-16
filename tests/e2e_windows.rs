//! End-to-end tests on Windows (T204).
//!
//! Runs the same `tests/e2e/` cases as the Linux harness against `draw.exe`,
//! driving input with posted messages (`draw_sys::win32::send_simulated`) and
//! reading the state through `--e2e-dump`, `--e2e-idle` and
//! `--e2e-clipboard`. `scripts/e2e.ps1` sizes and captures the window, and
//! the user's own folders are set aside during the run (ADR-T214-1).

mod common;

use std::path::{Path, PathBuf};

use common::e2e::{Backend, Case, Ending, Step, backend_golden, golden_path, parse_input};

/// A shared case that cannot run on Windows.
struct Skip {
    case: &'static str,
    reason: &'static str,
}

/// The cases left out on Windows, each printed with its reason by the run.
const WINDOWS_SKIPS: &[Skip] = &[
    Skip {
        case: "launch-sigint",
        reason: "Windows has no SIGINT; tests/windows_process.rs covers log-off",
    },
    Skip {
        case: "regression-T79-no-keymap",
        reason: "needs a Wayland keyboard without a keymap",
    },
];

/// Why `case` is skipped on Windows; `None` when it runs.
fn skip_reason(case: &str) -> Option<&'static str> {
    WINDOWS_SKIPS
        .iter()
        .find(|skip| skip.case == case)
        .map(|skip| skip.reason)
}

/// Whether `DRAW_E2E_CASE` lets `case` run. Unset and empty select all.
fn case_selected(case: &str, filter: Option<&str>) -> bool {
    filter.is_none_or(|wanted| wanted.is_empty() || wanted == case)
}

/// What the window mode of `scripts/e2e.ps1` does to the window.
enum WindowAction {
    /// Set the client size, at the top left corner and above the others.
    Resize(u32, u32),
    /// Write the client area as a binary PPM to this absolute path.
    Capture(PathBuf),
    /// Post the auto-repeat of this held virtual key, which
    /// `send_simulated` cannot mark as one.
    Repeat(u16),
}

/// The arguments of `scripts/e2e.ps1` that apply `action` to `window`.
fn window_args(window: usize, action: &WindowAction) -> Vec<String> {
    let mut args = vec!["-Window".to_owned(), window.to_string()];
    match action {
        WindowAction::Resize(width, height) => args.extend([
            "-Width".to_owned(),
            width.to_string(),
            "-Height".to_owned(),
            height.to_string(),
        ]),
        WindowAction::Capture(file) => {
            args.extend(["-Capture".to_owned(), file.display().to_string()]);
        }
        WindowAction::Repeat(vk) => args.extend(["-Repeat".to_owned(), vk.to_string()]),
    }
    args
}

/// The one PNG in `dir`; an error if there is none or several.
fn exported_png(dir: &Path) -> Result<PathBuf, String> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|err| format!("{}: {err}", dir.display()))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
        .collect();
    match (found.pop(), found.is_empty()) {
        (Some(path), true) => Ok(path),
        (last, _) => Err(format!(
            "expected one exported PNG in {}, found {last:?} {found:?}",
            dir.display()
        )),
    }
}

/// A folder of the user, renamed for the length of a run.
#[derive(Debug)]
struct SetAside {
    dir: PathBuf,
    saved: PathBuf,
    /// Whether there was a folder to bring back.
    moved: bool,
}

impl SetAside {
    /// Renames `dir` to `<dir>.e2e-saved`. Refuses when that name is taken:
    /// it is the user's data from a run that was killed.
    fn new(dir: &Path) -> Result<Self, String> {
        let mut saved = dir.as_os_str().to_owned();
        saved.push(".e2e-saved");
        let saved = PathBuf::from(saved);
        if saved.exists() {
            return Err(format!(
                "{} is left from a run that was killed; move it back to {} first",
                saved.display(),
                dir.display()
            ));
        }
        let moved = dir.exists();
        if moved {
            std::fs::rename(dir, &saved)
                .map_err(|err| format!("cannot set {} aside: {err}", dir.display()))?;
        }
        Ok(Self {
            dir: dir.to_owned(),
            saved,
            moved,
        })
    }
}

impl Drop for SetAside {
    fn drop(&mut self) {
        // Nothing to remove when the run wrote nothing.
        let _ = std::fs::remove_dir_all(&self.dir);
        if self.moved
            && let Err(err) = std::fs::rename(&self.saved, &self.dir)
        {
            eprintln!(
                "e2e-windows: your files are in {}: {err}",
                self.saved.display()
            );
        }
    }
}

/// Where `-Update` writes the golden `name`: only a Direct3D 11 image, never
/// a file the other backends share (T214 AC-4).
fn update_target(case_dir: &Path, name: &str) -> Option<PathBuf> {
    Path::new(name)
        .extension()
        .is_some_and(|ext| ext == "ppm")
        .then(|| backend_golden(case_dir, name, Backend::D3d11))
}

/// Current pointer coordinates and button mask for translating relative/button steps.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct PointerState {
    x: i32,
    y: i32,
    buttons: u8,
}

/// Platform-independent representation of a simulated Windows input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WinInput {
    Pointer {
        x: i32,
        y: i32,
        buttons: u8,
    },
    Key {
        vk: u16,
        down: bool,
    },
    Char(u16),
    Wheel {
        delta: i16,
        horizontal: bool,
    },
    /// Milliseconds to wait before the next event.
    Wait(u32),
}

/// Maps a modifier name used in `wtype` directives to a Windows virtual-key code.
fn modifier_vk(name: &str) -> u16 {
    match name {
        "ctrl" | "control" => 0x11,
        "shift" => 0x10,
        "alt" => 0x12,
        other => panic!("unknown e2e modifier `{other}`"),
    }
}

/// Maps a key name used in `wtype -k` directives to a Windows virtual-key code.
fn key_vk(name: &str) -> u16 {
    match name {
        "Return" | "Enter" => 0x0D,
        "Escape" => 0x1B,
        "BackSpace" => 0x08,
        "Tab" => 0x09,
        "Delete" => 0x2E,
        "Insert" => 0x2D,
        "Home" => 0x24,
        "End" => 0x23,
        "Prior" | "Page_Up" => 0x21,
        "Next" | "Page_Down" => 0x22,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "space" => 0x20,
        "plus" | "equal" => 0xBB,
        "minus" => 0xBD,
        "bracketleft" => 0xDB,
        "bracketright" => 0xDD,
        "period" => 0xBE,
        "comma" => 0xBC,
        "slash" => 0xBF,
        "semicolon" => 0xBA,
        "apostrophe" => 0xDE,
        "grave" => 0xC0,
        "backslash" => 0xDC,
        _ if name.starts_with('F') && name.len() <= 3 => {
            let n: u16 = name[1..]
                .parse()
                .unwrap_or_else(|_| panic!("unknown e2e key `{name}`"));
            0x6F + n
        }
        _ if name.len() == 1 => {
            let ch = name.as_bytes()[0];
            assert!(ch.is_ascii_alphanumeric(), "unknown e2e key `{name}`");
            u16::from(ch.to_ascii_uppercase())
        }
        other => panic!("unknown e2e key `{other}`"),
    }
}

/// Maps a button as the parser writes it to its bit in
/// `PointerState::buttons`: left, right, middle, as `draw-sys` reads them.
fn button_bit(name: &str) -> u8 {
    match name {
        "button1" => 1 << 0,
        "button3" => 1 << 1,
        "button2" => 1 << 2,
        other => panic!("unknown pointer button `{other}`"),
    }
}

/// Translates one e2e [`Step`] into a sequence of [`WinInput`] events.
fn step_to_simulated(step: &Step, state: &mut PointerState) -> Vec<WinInput> {
    let mut out = Vec::new();
    match step {
        Step::Pointer(args) => match args.first().map(String::as_str) {
            Some("set") => {
                let x = args[1]
                    .parse()
                    .unwrap_or_else(|e| panic!("pointer x `{}`: {e}", args[1]));
                let y = args[2]
                    .parse()
                    .unwrap_or_else(|e| panic!("pointer y `{}`: {e}", args[2]));
                state.x = x;
                state.y = y;
                out.push(WinInput::Pointer {
                    x: state.x,
                    y: state.y,
                    buttons: state.buttons,
                });
            }
            Some("move") => {
                let dx: i32 = args[1]
                    .parse()
                    .unwrap_or_else(|e| panic!("pointer dx `{}`: {e}", args[1]));
                let dy: i32 = args[2]
                    .parse()
                    .unwrap_or_else(|e| panic!("pointer dy `{}`: {e}", args[2]));
                state.x += dx;
                state.y += dy;
                out.push(WinInput::Pointer {
                    x: state.x,
                    y: state.y,
                    buttons: state.buttons,
                });
            }
            Some("press") => {
                state.buttons |= button_bit(&args[1]);
                out.push(WinInput::Pointer {
                    x: state.x,
                    y: state.y,
                    buttons: state.buttons,
                });
            }
            Some("release") => {
                state.buttons &= !button_bit(&args[1]);
                out.push(WinInput::Pointer {
                    x: state.x,
                    y: state.y,
                    buttons: state.buttons,
                });
            }
            other => panic!("unknown pointer directive {other:?}"),
        },
        Step::Type(args) => {
            let mut idx = 0;
            let mut held = None;
            while idx < args.len() {
                match args[idx].as_str() {
                    "-M" => {
                        idx += 1;
                        let vk = modifier_vk(&args[idx]);
                        out.push(WinInput::Key { vk, down: true });
                    }
                    "-m" => {
                        idx += 1;
                        let vk = modifier_vk(&args[idx]);
                        out.push(WinInput::Key { vk, down: false });
                    }
                    "-k" => {
                        idx += 1;
                        let vk = key_vk(&args[idx]);
                        out.push(WinInput::Key { vk, down: true });
                        out.push(WinInput::Key { vk, down: false });
                    }
                    "-P" => {
                        idx += 1;
                        let vk = key_vk(&args[idx]);
                        held = Some(vk);
                        out.push(WinInput::Key { vk, down: true });
                    }
                    "-p" => {
                        idx += 1;
                        let vk = key_vk(&args[idx]);
                        held = None;
                        out.push(WinInput::Key { vk, down: false });
                    }
                    "-s" => {
                        idx += 1;
                        let ms = args[idx]
                            .parse()
                            .unwrap_or_else(|e| panic!("wait `{}`: {e}", args[idx]));
                        out.push(WinInput::Wait(ms));
                        // Posted messages have no auto-repeat of their own.
                        out.extend(held.map(|vk| WinInput::Key { vk, down: true }));
                    }
                    text => {
                        for unit in text.encode_utf16() {
                            out.push(WinInput::Char(unit));
                        }
                    }
                }
                idx += 1;
            }
        }
        Step::Wheel(notches) => {
            let delta = i16::try_from(-notches * 120)
                .unwrap_or_else(|e| panic!("wheel delta fits i16 ({notches}): {e}"));
            out.push(WinInput::Wheel {
                delta,
                horizontal: false,
            });
        }
        Step::Output(..) | Step::Checkpoint(_) | Step::EndKeyboard | Step::Clipboard(_) => {}
    }
    out
}

fn temp_dir(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("draw-e2e-win-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn d3d11_golden_path_prefers_backend_file() -> std::io::Result<()> {
    // Arrange
    let dir = temp_dir("prefer-backend")?;
    std::fs::write(dir.join("screen.ppm"), b"gl")?;
    std::fs::write(dir.join("screen.d3d11.ppm"), b"d3d11")?;

    // Act
    let resolved = golden_path(&dir, "screen.ppm", Backend::D3d11);

    // Assert
    assert_eq!(resolved, dir.join("screen.d3d11.ppm"));
    Ok(())
}

#[test]
fn d3d11_golden_path_falls_back_to_shared_file() -> std::io::Result<()> {
    // Arrange
    let dir = temp_dir("fallback-shared")?;
    std::fs::write(dir.join("screen.ppm"), b"gl")?;

    // Act
    let resolved = golden_path(&dir, "screen.ppm", Backend::D3d11);

    // Assert
    assert_eq!(resolved, dir.join("screen.ppm"));
    Ok(())
}

#[test]
fn step_to_simulated_translates_keys_and_pointer() {
    // Arrange
    let mut state = PointerState::default();
    let move_step = Step::Pointer(vec!["set".into(), "120".into(), "240".into()]);
    let press_step = Step::Pointer(vec!["press".into(), "button1".into()]);
    let key_step = Step::Type(vec!["-k".into(), "Return".into()]);
    let text_step = Step::Type(vec!["ab".into()]);

    // Act
    let moved = step_to_simulated(&move_step, &mut state);
    let pressed = step_to_simulated(&press_step, &mut state);
    let keyed = step_to_simulated(&key_step, &mut state);
    let typed = step_to_simulated(&text_step, &mut state);

    // Assert
    assert_eq!(
        moved,
        vec![WinInput::Pointer {
            x: 120,
            y: 240,
            buttons: 0
        }]
    );
    assert_eq!(
        pressed,
        vec![WinInput::Pointer {
            x: 120,
            y: 240,
            buttons: 1
        }]
    );
    assert_eq!(
        keyed,
        vec![
            WinInput::Key {
                vk: 0x0D,
                down: true
            },
            WinInput::Key {
                vk: 0x0D,
                down: false
            },
        ]
    );
    assert_eq!(
        typed,
        vec![WinInput::Char('a' as u16), WinInput::Char('b' as u16)]
    );
}

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// Every shared case, by name, parsed.
fn shared_cases() -> Vec<(String, Case)> {
    let dir = repo("tests/e2e");
    let mut cases: Vec<(String, Case)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let input = std::fs::read_to_string(path.join("input")).ok()?;
            let name = path.file_name()?.to_str()?.to_owned();
            let case = parse_input(&input).unwrap_or_else(|err| panic!("{name}: {err}"));
            Some((name, case))
        })
        .collect();
    cases.sort_by(|(a, _), (b, _)| a.cmp(b));
    assert!(cases.len() > 10, "only {} cases", cases.len());
    cases
}

/// T214 AC-2: the cases Windows cannot run are those that need a Unix
/// signal or a Wayland keyboard, and no others.
#[test]
fn windows_skips_are_listed_with_a_reason() {
    // Arrange
    let needs_unix: Vec<String> = shared_cases()
        .into_iter()
        .filter(|(_, case)| {
            case.ending == Ending::Sigint || case.steps.contains(&Step::EndKeyboard)
        })
        .map(|(name, _)| name)
        .collect();

    // Act
    let mut listed: Vec<&str> = WINDOWS_SKIPS.iter().map(|skip| skip.case).collect();
    listed.sort_unstable();

    // Assert
    assert_eq!(listed, needs_unix);
    for skip in WINDOWS_SKIPS {
        assert!(
            !skip.reason.trim().is_empty(),
            "{} has no reason",
            skip.case
        );
        assert_eq!(skip_reason(skip.case), Some(skip.reason));
    }
    assert_eq!(skip_reason("launch-close"), None);
}

/// T214 AC-3: no step of a case that runs on Windows is unknown to the
/// translation, and none leaves a key or a button down.
#[test]
fn every_windows_case_translates() {
    for (name, case) in shared_cases() {
        // Arrange
        if skip_reason(&name).is_some() {
            continue;
        }
        let mut state = PointerState::default();
        let mut held: Vec<u16> = Vec::new();

        for step in &case.steps {
            // Act
            let inputs = step_to_simulated(step, &mut state);

            // Assert
            if matches!(step, Step::Type(_) | Step::Pointer(_) | Step::Wheel(_)) {
                assert!(!inputs.is_empty(), "{name}: {step:?} sends nothing");
            }
            for input in inputs {
                match input {
                    WinInput::Key { vk, down: true } => held.push(vk),
                    WinInput::Key { vk, down: false } => held.retain(|&key| key != vk),
                    _ => {}
                }
            }
            assert!(held.is_empty(), "{name}: {step:?} leaves {held:?} down");
        }
        assert_eq!(state.buttons, 0, "{name} leaves a button down");
    }
}

/// T214 AC-3: the parser's button names map to the mask of `Simulated`.
#[test]
fn button_bit_reads_the_parser_names() {
    for (directive, bit) in [("press", 1), ("press right", 2), ("press middle", 4)] {
        // Arrange
        let case = parse_input(directive).unwrap_or_else(|err| panic!("{directive}: {err}"));
        let mut state = PointerState::default();

        // Act
        let inputs = step_to_simulated(&case.steps[0], &mut state);

        // Assert
        assert_eq!(
            inputs,
            [WinInput::Pointer {
                x: 0,
                y: 0,
                buttons: bit
            }],
            "{directive}"
        );
    }
}

/// T214 AC-3: a held key goes down, repeats after the wait and comes up.
/// Posted messages have no auto-repeat, so the harness sends it.
#[test]
fn step_to_simulated_hold_repeats_then_releases() {
    // Arrange
    let case = parse_input("hold r 900").unwrap_or_else(|err| panic!("{err}"));
    let key = |down| WinInput::Key {
        vk: u16::from(b'R'),
        down,
    };

    // Act
    let inputs = step_to_simulated(&case.steps[0], &mut PointerState::default());

    // Assert
    assert_eq!(
        inputs,
        [key(true), WinInput::Wait(900), key(true), key(false)]
    );
}

/// T214 AC-3: `-Case` picks one case by its whole name.
#[test]
fn case_filter_selects_by_exact_name() {
    for (case, filter, selected) in [
        ("text-formula", None, true),
        ("text-formula", Some(""), true),
        ("text-formula", Some("text-formula"), true),
        ("paste-text-clipboard", Some("text-formula"), false),
        ("text-formula", Some("text"), false),
    ] {
        // Act
        let actual = case_selected(case, filter);

        // Assert
        assert_eq!(actual, selected, "{case} with {filter:?}");
    }
}

/// T214 AC-3: the script hands `-Case` to the harness in the environment.
/// A second libtest filter would only add tests with that name.
#[test]
fn e2e_script_passes_the_case_to_the_harness() {
    // Arrange
    let script = std::fs::read_to_string(repo("scripts/e2e.ps1"))
        .unwrap_or_else(|err| panic!("e2e.ps1: {err}"));

    // Act
    let lines: Vec<&str> = script.lines().map(str::trim).collect();

    // Assert
    assert!(
        lines.contains(&"$env:DRAW_E2E_CASE = $Case"),
        "e2e.ps1 does not set DRAW_E2E_CASE"
    );
    assert!(
        !lines.iter().any(|line| line.contains("$testArgs += $Case")),
        "e2e.ps1 passes the case as a libtest filter"
    );
}

/// T214 AC-3, ADR-T214-1: the arguments of the window mode of `e2e.ps1`,
/// each of them a parameter the script has.
#[test]
fn window_args_size_and_capture() {
    // Arrange
    let file = PathBuf::from("actual.ppm");
    let script = std::fs::read_to_string(repo("scripts/e2e.ps1"))
        .unwrap_or_else(|err| panic!("e2e.ps1: {err}"));
    let params = script.split("$ErrorActionPreference").next().unwrap_or("");

    // Act
    let resize = window_args(4242, &WindowAction::Resize(640, 480));
    let capture = window_args(4242, &WindowAction::Capture(file));

    // Assert
    assert_eq!(
        resize,
        ["-Window", "4242", "-Width", "640", "-Height", "480"]
    );
    assert_eq!(capture, ["-Window", "4242", "-Capture", "actual.ppm"]);
    for arg in resize.iter().chain(&capture) {
        if let Some(name) = arg.strip_prefix('-') {
            assert!(params.contains(&format!("${name}")), "no parameter {name}");
        }
    }
}

/// T214 AC-3: a held key repeats through the script.
#[test]
fn window_args_repeat_names_a_script_parameter() {
    // Arrange
    let script = std::fs::read_to_string(repo("scripts/e2e.ps1"))
        .unwrap_or_else(|err| panic!("e2e.ps1: {err}"));

    // Act
    let repeat = window_args(4242, &WindowAction::Repeat(0x52));

    // Assert
    assert_eq!(repeat, ["-Window", "4242", "-Repeat", "82"]);
    assert!(script.contains("[int]$Repeat"), "no parameter Repeat");
}

/// T214 AC-3: the export check needs one PNG, not the first of several.
#[test]
fn exported_png_needs_exactly_one_file() -> std::io::Result<()> {
    // Arrange
    let dir = temp_dir("exported-png")?;
    std::fs::write(dir.join("drawing.draw"), b"not a png")?;

    // Act
    let missing = exported_png(&dir.join("no-such-folder"));
    let none = exported_png(&dir);
    std::fs::write(dir.join("a.png"), b"a")?;
    let one = exported_png(&dir);
    std::fs::write(dir.join("b.png"), b"b")?;
    let two = exported_png(&dir);

    // Assert
    assert!(missing.is_err(), "{missing:?}");
    assert!(none.is_err(), "{none:?}");
    assert_eq!(one, Ok(dir.join("a.png")));
    assert!(two.is_err(), "{two:?}");
    std::fs::remove_dir_all(dir)
}

/// T214 AC-3, ADR-T214-1: the user's folder comes back as it was, without
/// what the run wrote.
#[test]
fn set_aside_restores_the_folder() -> std::io::Result<()> {
    // Arrange
    let root = temp_dir("aside-restores")?;
    let (dir, saved) = (root.join("draw"), root.join("draw.e2e-saved"));
    std::fs::create_dir(&dir)?;
    std::fs::write(dir.join("autosave.snap"), b"mine")?;

    // Act
    let aside = SetAside::new(&dir).unwrap_or_else(|err| panic!("{err}"));
    let during = std::fs::read(saved.join("autosave.snap"))?;
    let left_in_place = dir.join("autosave.snap").exists();
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("autosave.snap"), b"from the run")?;
    std::fs::write(dir.join("draw.log"), b"from the run")?;
    drop(aside);

    // Assert
    assert_eq!(during, b"mine");
    assert!(!left_in_place, "the run would see the user's autosave");
    assert_eq!(std::fs::read(dir.join("autosave.snap"))?, b"mine");
    assert!(!dir.join("draw.log").exists(), "the run's log was kept");
    assert!(!saved.exists(), "the saved folder was left");
    std::fs::remove_dir_all(root)
}

/// T214 AC-3, ADR-T214-1: an account that never ran draw ends without the
/// folder, as it began.
#[test]
fn set_aside_without_a_folder_leaves_none() -> std::io::Result<()> {
    // Arrange
    let root = temp_dir("aside-none")?;
    let (dir, saved) = (root.join("draw"), root.join("draw.e2e-saved"));

    // Act
    let aside = SetAside::new(&dir).unwrap_or_else(|err| panic!("{err}"));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("draw.log"), b"from the run")?;
    drop(aside);

    // Assert
    assert!(!dir.exists(), "the run's folder was kept");
    assert!(!saved.exists(), "a saved folder was made from nothing");
    std::fs::remove_dir_all(root)
}

/// T214 AC-3, ADR-T214-1: a saved folder is the user's data from a run
/// that was killed: say where it is, and touch nothing.
#[test]
fn set_aside_refuses_an_existing_saved_folder() -> std::io::Result<()> {
    // Arrange
    let root = temp_dir("aside-refuses")?;
    let (dir, saved) = (root.join("draw"), root.join("draw.e2e-saved"));
    std::fs::create_dir(&dir)?;
    std::fs::create_dir(&saved)?;
    std::fs::write(dir.join("draw.log"), b"killed run")?;
    std::fs::write(saved.join("autosave.snap"), b"mine")?;

    // Act
    let with_both = SetAside::new(&dir).err();
    let kept = std::fs::read(dir.join("draw.log"))?;
    std::fs::remove_dir_all(&dir)?;
    let with_saved_only = SetAside::new(&dir).err();

    // Assert
    for err in [with_both, with_saved_only] {
        let err = err.unwrap_or_else(|| panic!("accepted a saved folder"));
        assert!(err.contains(&saved.display().to_string()), "{err}");
    }
    assert_eq!(kept, b"killed run");
    assert_eq!(std::fs::read(saved.join("autosave.snap"))?, b"mine");
    std::fs::remove_dir_all(root)
}

/// T214 AC-4: `-Update` can write a Direct3D 11 image and nothing shared.
#[test]
fn update_writes_only_d3d11_images() {
    // Arrange
    let case = Path::new("case");

    for (name, target) in [
        ("expected.ppm", Some(case.join("expected.d3d11.ppm"))),
        ("expected.snap", None),
        ("selected.snap", None),
        ("expected.png", None),
    ] {
        // Act
        let actual = update_target(case, name);

        // Assert
        assert_eq!(actual, target, "{name}");
    }
}

#[cfg(windows)]
mod windows_runner {
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::time::{Duration, Instant};

    use draw::core::editor::Editor;
    use draw_sys::win32::folders::{documents, local_app_data};
    use draw_sys::win32::{Simulated, is_window, process_window, send_simulated};

    use super::{
        PointerState, SetAside, WinInput, WindowAction, case_selected, exported_png, skip_reason,
        step_to_simulated, update_target, window_args,
    };
    use crate::common::e2e::{
        Backend, Case, Ending, Image, Step, Tolerance, compare_images, compare_snapshot,
        decode_png, golden_path, hide_cursor_box, last_pointer, move_to, parse_input,
        select_sections, update_requested,
    };
    use crate::common::scenes;

    const SYNC_TIMEOUT: Duration = Duration::from_secs(60);
    const POLL: Duration = Duration::from_millis(5);
    /// After a key down. `TranslateMessage` queues its char behind what is
    /// already posted: without the pause, `Ctrl+V` types a `v` after Ctrl
    /// is up.
    const KEY_PAUSE: Duration = Duration::from_millis(20);
    /// `F24`, the press that carries typed text: it has no char of its own.
    const TEXT_KEY: u16 = 0x87;
    /// Where the pointer waits before the first step.
    const PARK: (i32, i32) = (400, 300);
    /// Client size of the shared goldens.
    const WINDOW: (u32, u32) = (800, 600);

    /// Runs the window mode of `scripts/e2e.ps1` on `hwnd`.
    fn window_script(hwnd: usize, action: &WindowAction) -> Result<(), String> {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/e2e.ps1");
        let run = |shell: &str| {
            Command::new(shell)
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(&script)
                .args(window_args(hwnd, action))
                .output()
        };
        // Every Windows has `powershell`; `pwsh` is what CI runs.
        let output = run("pwsh")
            .or_else(|_| run("powershell"))
            .map_err(|err| format!("powershell: {err}"))?;
        if output.status.success() {
            return Ok(());
        }
        Err(format!(
            "e2e.ps1 {:?}: {}\n{}",
            window_args(hwnd, action),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ))
    }

    /// The folders the app writes to, which have no flag (ADR-T214-1).
    struct Folders {
        state: PathBuf,
        files: PathBuf,
    }

    impl Folders {
        /// Empties both, so a case sees nothing of the one before.
        fn clear(&self) -> Result<(), String> {
            for dir in [&self.state, &self.files] {
                match std::fs::remove_dir_all(dir) {
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                        return Err(format!("cannot empty {}: {err}", dir.display()));
                    }
                    _ => {}
                }
            }
            Ok(())
        }
    }

    /// A running `draw.exe`, killed when the case ends early.
    struct App {
        child: Child,
        hwnd: usize,
        dump: PathBuf,
        idle: PathBuf,
        clipboard: PathBuf,
        log: PathBuf,
        syncs: u64,
        pointer: PointerState,
        /// Virtual keys that are down.
        held: Vec<u16>,
    }

    impl App {
        /// Waits until everything sent so far is handled and on screen.
        fn sync(&mut self) -> Result<(), String> {
            self.syncs += 1;
            send_sync_chord(self.hwnd)?;
            wait_for_sync(&self.idle, self.syncs, &mut self.child, &self.log)
        }

        fn snapshot(&self) -> Result<String, String> {
            std::fs::read_to_string(&self.dump).map_err(|e| format!("read dump: {e}"))
        }

        /// Sizes the window and waits until the app has seen it.
        fn resize(&mut self, (w, h): (u32, u32)) -> Result<(), String> {
            window_script(self.hwnd, &WindowAction::Resize(w, h))?;
            let wanted = format!("viewport {w}.0 {h}.0");
            let started = Instant::now();
            loop {
                self.sync()?;
                let snapshot = self.snapshot()?;
                if snapshot.lines().any(|line| line == wanted) {
                    return Ok(());
                }
                if started.elapsed() >= SYNC_TIMEOUT {
                    let seen = snapshot.lines().find(|line| line.starts_with("viewport"));
                    return Err(format!("timed out waiting for `{wanted}`, got {seen:?}"));
                }
            }
        }

        /// The client area as it is on the screen, kept in `file`.
        fn capture(&self, file: &Path) -> Result<Image, String> {
            window_script(self.hwnd, &WindowAction::Capture(file.to_owned()))?;
            let ppm = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
            Image::parse_ppm(&ppm)
        }

        fn run_step(&mut self, step: &Step, case: &Case, case_dir: &Path) -> Result<(), String> {
            match step {
                Step::Checkpoint(name) => {
                    let actual = select_sections(&self.snapshot()?, &case.sections);
                    let golden = golden_path(case_dir, &format!("{name}.snap"), Backend::D3d11);
                    compare_snapshot(&actual, &golden, false)
                }
                Step::Clipboard(text) => std::fs::write(&self.clipboard, text)
                    .map_err(|e| format!("write clipboard: {e}")),
                Step::Output(w, h) => self.resize((*w, *h)),
                Step::EndKeyboard => Err("end-keyboard needs Wayland".to_owned()),
                Step::Type(_) | Step::Pointer(_) | Step::Wheel(_) => {
                    for event in step_to_simulated(step, &mut self.pointer) {
                        self.send(event)?;
                    }
                    self.sync()
                }
            }
        }

        /// Sends one event of a step. A key down of a key that is already
        /// down is its auto-repeat.
        fn send(&mut self, input: WinInput) -> Result<(), String> {
            if let WinInput::Key { vk, down } = input {
                if down && self.held.contains(&vk) {
                    return window_script(self.hwnd, &WindowAction::Repeat(vk));
                }
                self.held.retain(|held| *held != vk);
                if down {
                    self.held.push(vk);
                }
            }
            send_win_input(self.hwnd, input)
        }
    }

    impl Drop for App {
        fn drop(&mut self) {
            // Both fail harmlessly on a process that already ended.
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn draw_exe() -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let release = root.join("target/release/draw.exe");
        if release.exists() {
            return release;
        }
        root.join("target/debug/draw.exe")
    }

    fn send_win_input(hwnd: usize, input: WinInput) -> Result<(), String> {
        let sim = match input {
            WinInput::Pointer { x, y, buttons } => Simulated::Pointer { x, y, buttons },
            WinInput::Key { vk, down } => Simulated::Key { vk, down },
            WinInput::Char(unit) => {
                // One press per char, as from a keyboard: the app reports
                // several chars for one press.
                let key = |down| Simulated::Key { vk: TEXT_KEY, down };
                return if [key(true), Simulated::Char(unit), key(false)]
                    .into_iter()
                    .all(|message| send_simulated(hwnd, message))
                {
                    Ok(())
                } else {
                    Err(format!("send_simulated failed for {input:?}"))
                };
            }
            WinInput::Wheel { delta, horizontal } => Simulated::Wheel { delta, horizontal },
            WinInput::Wait(ms) => {
                std::thread::sleep(Duration::from_millis(ms.into()));
                return Ok(());
            }
        };
        if !send_simulated(hwnd, sim) {
            return Err(format!("send_simulated failed for {input:?}"));
        }
        if matches!(input, WinInput::Key { down: true, .. }) {
            std::thread::sleep(KEY_PAUSE);
        }
        Ok(())
    }

    fn send_sync_chord(hwnd: usize) -> Result<(), String> {
        let seq = [
            WinInput::Key {
                vk: 0x11,
                down: true,
            },
            WinInput::Key {
                vk: 0x10,
                down: true,
            },
            WinInput::Key {
                vk: u16::from(b'9'),
                down: true,
            },
            WinInput::Key {
                vk: u16::from(b'9'),
                down: false,
            },
            WinInput::Key {
                vk: 0x10,
                down: false,
            },
            WinInput::Key {
                vk: 0x11,
                down: false,
            },
        ];
        for ev in seq {
            send_win_input(hwnd, ev)?;
        }
        Ok(())
    }

    fn wait_for_window(child: &mut Child, log: &Path) -> Result<usize, String> {
        let started = Instant::now();
        loop {
            if let Some(hwnd) = process_window(child.id(), "draw")
                && is_window(hwnd)
            {
                return Ok(hwnd);
            }
            if let Ok(Some(status)) = child.try_wait() {
                let text = std::fs::read_to_string(log).unwrap_or_else(|e| format!("<{e}>"));
                return Err(format!(
                    "draw.exe exited before opening window ({status})\n{text}"
                ));
            }
            if started.elapsed() >= SYNC_TIMEOUT {
                let text = std::fs::read_to_string(log).unwrap_or_else(|e| format!("<{e}>"));
                return Err(format!("timed out waiting for draw window\n{text}"));
            }
            std::thread::sleep(POLL);
        }
    }

    fn wait_for_sync(
        idle: &Path,
        target: u64,
        child: &mut Child,
        log: &Path,
    ) -> Result<(), String> {
        let started = Instant::now();
        loop {
            if let Ok(text) = std::fs::read_to_string(idle)
                && text.trim().parse::<u64>().is_ok_and(|n| n >= target)
            {
                return Ok(());
            }
            if let Ok(Some(status)) = child.try_wait() {
                let text = std::fs::read_to_string(log).unwrap_or_else(|e| format!("<{e}>"));
                return Err(format!(
                    "draw.exe exited while waiting for sync {target} ({status})\n{text}"
                ));
            }
            if started.elapsed() >= SYNC_TIMEOUT {
                let text = std::fs::read_to_string(log).unwrap_or_else(|e| format!("<{e}>"));
                return Err(format!("timed out waiting for sync {target}\n{text}"));
            }
            std::thread::sleep(POLL);
        }
    }

    fn wait_for_exit(child: &mut Child) -> Result<ExitStatus, String> {
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) => {
                    if started.elapsed() >= SYNC_TIMEOUT {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("timed out waiting for draw.exe to exit".to_owned());
                    }
                    std::thread::sleep(POLL);
                }
                Err(err) => return Err(format!("wait failed: {err}")),
            }
        }
    }

    fn strokes_5000() -> Editor {
        let mut editor = scenes::editor();
        for i in 0..5000u16 {
            let (x, y) = (f32::from(i % 100) * 12.0, f32::from(i / 100) * 12.0);
            scenes::drag(&mut editor, scenes::v(x, y), scenes::v(x + 9.0, y + 9.0));
        }
        editor
    }

    fn prepare_start(case: &Case, case_dir: &Path, start_snap: &Path) -> Result<bool, String> {
        if let Some(scene) = &case.scene {
            let editor = match scene.as_str() {
                "strokes-5000" => strokes_5000(),
                other => return Err(format!("unknown scene `{other}`")),
            };
            std::fs::write(start_snap, editor.snapshot().to_text())
                .map_err(|e| format!("write scene: {e}"))?;
            Ok(true)
        } else if case_dir.join("start.snap").exists() {
            std::fs::copy(case_dir.join("start.snap"), start_snap)
                .map_err(|e| format!("copy start.snap: {e}"))?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn check_screenshot(
        case: &Case,
        case_dir: &Path,
        work_dir: &Path,
        window: &Image,
        update: bool,
    ) -> Result<(), String> {
        let Some(tolerance) = case.screenshot else {
            return Ok(());
        };
        let mut actual_img = window.clone();
        let ppm_golden = golden_path(case_dir, "expected.ppm", Backend::D3d11);
        let png_golden = golden_path(case_dir, "expected.png", Backend::D3d11);
        let expected_img = if ppm_golden.exists() {
            let bytes = std::fs::read(&ppm_golden).map_err(|e| format!("read golden ppm: {e}"))?;
            Image::parse_ppm(&bytes)?
        } else {
            let bytes = std::fs::read(&png_golden).map_err(|e| format!("read golden png: {e}"))?;
            decode_png(&bytes)?
        };
        let pointer = last_pointer(&case.steps, PARK);
        hide_cursor_box(&mut actual_img, &expected_img, pointer);
        let Err(diff) = compare_images(&actual_img, &expected_img, tolerance) else {
            return Ok(());
        };
        if update && let Some(golden) = update_target(case_dir, "expected.ppm") {
            return std::fs::write(&golden, window.to_ppm())
                .map_err(|e| format!("write {}: {e}", golden.display()));
        }
        let path = work_dir.join("diff.ppm");
        let saved = std::fs::write(&path, diff.image.to_ppm());
        Err(format!(
            "{} (diff: {} {saved:?})",
            diff.message,
            path.display()
        ))
    }

    /// Compares the one exported PNG in `files` with the captured window.
    fn check_export(files: &Path, window: &Image, pointer: (i32, i32)) -> Result<(), String> {
        let path = exported_png(files)?;
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let exported = decode_png(&bytes)?;
        let mut window = window.clone();
        hide_cursor_box(&mut window, &exported, pointer);
        compare_images(&exported, &window, Tolerance::default())
            .map_err(|diff| format!("the export differs from the window: {}", diff.message))
    }

    fn finish_and_check_logs(
        ending: Ending,
        hwnd: usize,
        child: &mut Child,
        log_file: &Path,
        state_dir: &Path,
    ) -> Result<(), String> {
        match ending {
            Ending::Close => {
                let _ = send_simulated(hwnd, Simulated::Close);
            }
            Ending::Sigint => {
                let _ = send_simulated(hwnd, Simulated::EndSession);
            }
        }
        let status = wait_for_exit(child)?;
        if status.code() != Some(0) {
            return Err(format!("bad exit status: {status}"));
        }
        let log_text = std::fs::read_to_string(log_file)
            .map_err(|e| format!("{}: {e}", log_file.display()))?;
        let bad: Vec<&str> = log_text
            .lines()
            .filter(|line| line.contains(" WARN ") || line.contains(" ERROR "))
            .collect();
        if !bad.is_empty() {
            return Err(format!("anomalies in draw.log:\n{}", bad.join("\n")));
        }
        let crash = state_dir.join("crash.log");
        if let Ok(text) = std::fs::read_to_string(&crash) {
            return Err(format!("crash.log was written:\n{text}"));
        }
        Ok(())
    }

    fn run_case(
        case_dir: &Path,
        work_dir: &Path,
        folders: &Folders,
        update: bool,
    ) -> Result<(), String> {
        folders.clear()?;
        let _ = std::fs::remove_dir_all(work_dir);
        std::fs::create_dir_all(work_dir).map_err(|e| format!("mkdir: {e}"))?;

        let input_text =
            std::fs::read_to_string(case_dir.join("input")).map_err(|e| format!("input: {e}"))?;
        let case = parse_input(&input_text)?;

        let dump_file = work_dir.join("dump.snap");
        let idle_file = work_dir.join("idle");
        let clip_file = work_dir.join("clipboard");
        let log_file = folders.state.join("draw.log");

        let start_snap = work_dir.join("start.snap");
        let has_start = prepare_start(&case, case_dir, &start_snap)?;

        let mut cmd = Command::new(draw_exe());
        cmd.arg("--log")
            .arg("info")
            .arg("--e2e-dump")
            .arg(&dump_file)
            .arg("--e2e-idle")
            .arg(&idle_file)
            .arg("--e2e-clipboard")
            .arg(&clip_file)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if has_start {
            if case.recover {
                std::fs::create_dir_all(&folders.state).map_err(|e| format!("mkdir state: {e}"))?;
                let autosave = folders.state.join("autosave.snap");
                std::fs::copy(&start_snap, &autosave).map_err(|e| format!("copy autosave: {e}"))?;
                cmd.arg("--recover");
            } else {
                cmd.arg("--snapshot").arg(&start_snap);
            }
        }

        let child = cmd.spawn().map_err(|e| format!("spawn draw.exe: {e}"))?;
        let mut app = App {
            child,
            hwnd: 0,
            dump: dump_file,
            idle: idle_file,
            clipboard: clip_file,
            log: log_file,
            syncs: 0,
            pointer: PointerState::default(),
            held: Vec::new(),
        };
        let result = drive(&mut app, &case, case_dir, work_dir, folders, update);
        // What the artifact of a failed run shows; the folders are emptied.
        let window = work_dir.join("actual.ppm");
        if result.is_err() && !window.exists() {
            let _ = app.capture(&window);
        }
        let _ = std::fs::copy(&app.dump, work_dir.join("actual.snap"));
        let _ = std::fs::copy(&app.log, work_dir.join("draw.log"));
        result
    }

    /// Sends the input of `case` to `app`, then reports every problem.
    fn drive(
        app: &mut App,
        case: &Case,
        case_dir: &Path,
        work_dir: &Path,
        folders: &Folders,
        update: bool,
    ) -> Result<(), String> {
        app.hwnd = wait_for_window(&mut app.child, &app.log)?;
        app.resize(WINDOW)?;
        for step in [move_to(PARK.0, PARK.1), move_to(PARK.0 + 1, PARK.1)] {
            app.run_step(&step, case, case_dir)?;
        }
        for step in &case.steps {
            app.run_step(step, case, case_dir)?;
        }

        let actual = select_sections(&app.snapshot()?, &case.sections);
        let golden = golden_path(case_dir, "expected.snap", Backend::D3d11);
        let mut results = vec![compare_snapshot(&actual, &golden, false)];
        if case.screenshot.is_some() || case.export {
            let window = app.capture(&work_dir.join("actual.ppm"))?;
            results.push(check_screenshot(case, case_dir, work_dir, &window, update));
            if case.export {
                let pointer = last_pointer(&case.steps, PARK);
                results.push(check_export(&folders.files, &window, pointer));
            }
        }
        results.push(finish_and_check_logs(
            case.ending,
            app.hwnd,
            &mut app.child,
            &app.log,
            &folders.state,
        ));
        let problems: Vec<String> = results.into_iter().filter_map(Result::err).collect();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("\n"))
        }
    }

    pub fn run_all() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let e2e_dir = root.join("tests/e2e");
        let work_root = root.join("target/e2e");
        let update = update_requested();
        let mut cases: Vec<PathBuf> = std::fs::read_dir(&e2e_dir)
            .unwrap_or_else(|e| panic!("read tests/e2e: {e}"))
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir() && p.join("input").exists())
            .collect();
        cases.sort();

        let folder = |found: Option<PathBuf>, what: &str| {
            found
                .unwrap_or_else(|| panic!("Windows gives no {what} folder"))
                .join("draw")
        };
        let folders = Folders {
            state: folder(local_app_data(), "local application data"),
            files: folder(documents(), "documents"),
        };
        let aside = [&folders.state, &folders.files]
            .map(|dir| SetAside::new(dir).unwrap_or_else(|err| panic!("{err}")));

        let filter = std::env::var("DRAW_E2E_CASE").ok();
        let mut ran = 0usize;
        let mut failures = Vec::new();
        for case_dir in cases {
            let name = case_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown");
            if !case_selected(name, filter.as_deref()) {
                continue;
            }
            if let Some(reason) = skip_reason(name) {
                eprintln!("e2e-windows: skipped {name}: {reason}");
                continue;
            }
            ran += 1;
            eprintln!("e2e-windows: running {name}");
            if let Err(err) = run_case(&case_dir, &work_root.join(name), &folders, update) {
                eprintln!("e2e-windows: FAILED {name}: {err}");
                failures.push(format!("{name}: {err}"));
            }
        }
        // Give the user's folders back before anything can stop the test.
        drop(aside);
        assert!(ran > 0, "no case to run for {filter:?}");
        assert!(
            failures.is_empty(),
            "Windows e2e failures:\n{}",
            failures.join("\n\n")
        );
    }
}

#[cfg(windows)]
#[test]
#[ignore = "Windows e2e suite; run via scripts/e2e.ps1"]
fn e2e_windows_every_case() {
    windows_runner::run_all();
}
