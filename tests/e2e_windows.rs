//! End-to-end tests on Windows (T204).
//!
//! Runs the same `tests/e2e/` cases as the Linux harness against `draw.exe`,
//! driving input with `SendInput` (`draw_sys::win32::send_simulated`) and
//! reading snapshots and frames via `--e2e-dump`, `--e2e-idle`,
//! `--e2e-clipboard`, and `--e2e-frame`.

mod common;

use std::path::{Path, PathBuf};

use common::e2e::{Backend, Case, Ending, Step, golden_path, parse_input};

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
    Pointer { x: i32, y: i32, buttons: u8 },
    Key { vk: u16, down: bool },
    Char(u16),
    Wheel { delta: i16, horizontal: bool },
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

/// Maps a pointer button name to its bit in `PointerState::buttons`.
fn button_bit(name: &str) -> u8 {
    match name {
        "left" => 1 << 0,
        "right" => 1 << 1,
        "middle" => 1 << 2,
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
                    "-s" => {
                        idx += 1;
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
    use draw_sys::win32::{Simulated, is_window, process_window, send_simulated};

    use super::{PointerState, WinInput, step_to_simulated};
    use crate::common::e2e::{
        Backend, Case, Ending, Image, Step, compare_images, compare_snapshot, decode_png,
        golden_path, hide_cursor_box, last_pointer, parse_input, select_sections, update_requested,
    };
    use crate::common::scenes;

    const SYNC_TIMEOUT: Duration = Duration::from_secs(120);
    const POLL: Duration = Duration::from_millis(5);
    const PARK: (i32, i32) = (400, 300);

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
            WinInput::Char(unit) => Simulated::Char(unit),
            WinInput::Wheel { delta, horizontal } => Simulated::Wheel { delta, horizontal },
        };
        if send_simulated(hwnd, sim) {
            Ok(())
        } else {
            Err(format!("send_simulated failed for {input:?}"))
        }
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
        frame_file: &Path,
        update: bool,
    ) -> Result<(), String> {
        let Some(tolerance) = case.screenshot else {
            return Ok(());
        };
        let ppm = std::fs::read(frame_file).map_err(|e| format!("read frame.ppm: {e}"))?;
        let mut actual_img = Image::parse_ppm(&ppm)?;
        let ppm_golden = golden_path(case_dir, "expected.ppm", Backend::D3d11);
        let png_golden = golden_path(case_dir, "expected.png", Backend::D3d11);
        if update {
            std::fs::write(&ppm_golden, &ppm).map_err(|e| format!("write golden ppm: {e}"))?;
            return Ok(());
        }
        let expected_img = if ppm_golden.exists() {
            let bytes = std::fs::read(&ppm_golden).map_err(|e| format!("read golden ppm: {e}"))?;
            Image::parse_ppm(&bytes)?
        } else {
            let bytes = std::fs::read(&png_golden).map_err(|e| format!("read golden png: {e}"))?;
            decode_png(&bytes)?
        };
        let pointer = last_pointer(&case.steps, PARK);
        hide_cursor_box(&mut actual_img, &expected_img, pointer);
        compare_images(&actual_img, &expected_img, tolerance).map_err(|diff| {
            let path = work_dir.join("diff.ppm");
            let saved = std::fs::write(&path, diff.image.to_ppm());
            format!("{} (diff: {} {saved:?})", diff.message, path.display())
        })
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
        let log_text = std::fs::read_to_string(log_file).unwrap_or_default();
        let bad: Vec<&str> = log_text
            .lines()
            .filter(|line| line.contains(" WARN ") || line.contains(" ERROR "))
            .collect();
        if !bad.is_empty() {
            return Err(format!("anomalies in draw.log:\n{}", bad.join("\n")));
        }
        let crash = state_dir.join("draw").join("crash.log");
        if let Ok(text) = std::fs::read_to_string(&crash) {
            return Err(format!("crash.log was written:\n{text}"));
        }
        Ok(())
    }

    fn run_case(case_dir: &Path, work_dir: &Path, update: bool) -> Result<(), String> {
        let _ = std::fs::remove_dir_all(work_dir);
        std::fs::create_dir_all(work_dir).map_err(|e| format!("mkdir: {e}"))?;

        let input_text =
            std::fs::read_to_string(case_dir.join("input")).map_err(|e| format!("input: {e}"))?;
        let case = parse_input(&input_text)?;

        let dump_file = work_dir.join("dump.snap");
        let idle_file = work_dir.join("idle");
        let clip_file = work_dir.join("clipboard");
        let frame_file = work_dir.join("frame.ppm");
        let state_dir = work_dir.join("state");
        std::fs::create_dir_all(&state_dir).map_err(|e| format!("mkdir state: {e}"))?;
        let log_file = state_dir.join("draw.log");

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
            .arg("--e2e-frame")
            .arg(&frame_file)
            .env("LOCALAPPDATA", &state_dir)
            .env("APPDATA", &state_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if has_start {
            if case.recover {
                let autosave = state_dir.join("draw").join("autosave.snap");
                if let Some(parent) = autosave.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| format!("mkdir autosave: {e}"))?;
                }
                std::fs::copy(&start_snap, &autosave).map_err(|e| format!("copy autosave: {e}"))?;
                cmd.arg("--recover");
            } else {
                cmd.arg("--snapshot").arg(&start_snap);
            }
        }

        let mut child = cmd.spawn().map_err(|e| format!("spawn draw.exe: {e}"))?;
        let hwnd = wait_for_window(&mut child, &log_file)?;

        let mut pointer_state = PointerState {
            x: PARK.0,
            y: PARK.1,
            buttons: 0,
        };
        send_win_input(
            hwnd,
            WinInput::Pointer {
                x: PARK.0,
                y: PARK.1,
                buttons: 0,
            },
        )?;
        let mut syncs = 1u64;
        send_sync_chord(hwnd)?;
        wait_for_sync(&idle_file, syncs, &mut child, &log_file)?;

        for step in &case.steps {
            match step {
                Step::Checkpoint(name) => {
                    let actual = std::fs::read_to_string(&dump_file)
                        .map_err(|e| format!("read dump: {e}"))?;
                    let filtered = select_sections(&actual, &case.sections);
                    let expected = golden_path(case_dir, &format!("{name}.snap"), Backend::D3d11);
                    compare_snapshot(&filtered, &expected, update)?;
                    continue;
                }
                Step::Clipboard(text) => {
                    std::fs::write(&clip_file, text).map_err(|e| format!("write clip: {e}"))?;
                    continue;
                }
                Step::Output(..) | Step::EndKeyboard => continue,
                Step::Type(_) | Step::Pointer(_) | Step::Wheel(_) => {
                    for ev in step_to_simulated(step, &mut pointer_state) {
                        send_win_input(hwnd, ev)?;
                    }
                }
            }
            syncs += 1;
            send_sync_chord(hwnd)?;
            wait_for_sync(&idle_file, syncs, &mut child, &log_file)?;
        }

        let actual_snap =
            std::fs::read_to_string(&dump_file).map_err(|e| format!("read dump: {e}"))?;
        let filtered = select_sections(&actual_snap, &case.sections);
        let expected_snap = golden_path(case_dir, "expected.snap", Backend::D3d11);
        compare_snapshot(&filtered, &expected_snap, update)?;

        check_screenshot(&case, case_dir, work_dir, &frame_file, update)?;
        finish_and_check_logs(case.ending, hwnd, &mut child, &log_file, &state_dir)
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

        let mut failures = Vec::new();
        for case_dir in cases {
            let name = case_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown");
            eprintln!("e2e-windows: running {name}");
            if let Err(err) = run_case(&case_dir, &work_root.join(name), update) {
                eprintln!("e2e-windows: FAILED {name}: {err}");
                failures.push(format!("{name}: {err}"));
            }
        }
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
