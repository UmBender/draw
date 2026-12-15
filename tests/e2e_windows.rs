//! End-to-end tests on Windows (T204).
//!
//! Runs the same `tests/e2e/` cases as the Linux harness against `draw.exe`,
//! driving input with `SendInput` (`draw_sys::win32::send_simulated`) and
//! reading snapshots and frames via `--e2e-dump`, `--e2e-idle`,
//! `--e2e-clipboard`, and `--e2e-frame`.

mod common;

use std::path::PathBuf;

use common::e2e::{Backend, Step, golden_path};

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
    let press_step = Step::Pointer(vec!["press".into(), "left".into()]);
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
