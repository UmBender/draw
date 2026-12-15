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
}

/// Translates one e2e [`Step`] into a sequence of [`WinInput`] events.
fn step_to_simulated(_step: &Step, _state: &mut PointerState) -> Vec<WinInput> {
    todo!("implement in behaviour step")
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
