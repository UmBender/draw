//! `--detach` with commands that never open a window (T210): they are
//! handled in the foreground, before any detaching.

#![allow(clippy::expect_used)]

use std::process::Command;

/// The binary with no display to reach, so that a copy that is wrongly
/// started cannot open a window on the machine that runs the tests.
fn draw() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_draw"));
    command
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY");
    command
}

#[test]
fn detach_with_version_prints_in_the_foreground() {
    // Arrange, Act
    let output = draw()
        .args(["--detach", "--version"])
        .output()
        .expect("run draw");

    // Assert
    assert!(output.status.success());
    assert_ne!(output.stdout.len(), 0);
}

/// A fresh, empty folder of this test run.
fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("draw-detach-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create folder");
    dir
}

#[test]
fn detach_with_a_damaged_file_exits_1() {
    // Arrange: a drawing cut short is refused before any window starts.
    let dir = temp_dir("damaged");
    let file = dir.join("cut.draw");
    std::fs::write(&file, "draw-file 1\n[pa").expect("write file");

    // Act
    let output = draw()
        .arg("--detach")
        .arg(&file)
        .output()
        .expect("run draw");

    // Assert
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("draw:"), "{stderr}");
    assert!(stderr.contains("cut.draw"), "{stderr}");
    assert_eq!(
        std::fs::read(&file).expect("read file"),
        b"draw-file 1\n[pa",
        "the file is not touched"
    );
}

#[test]
fn detach_with_a_missing_folder_exits_1() {
    // Arrange
    let dir = temp_dir("orphan");
    let file = dir.join("no/such/x.draw");

    // Act: the short flag takes the same path as `--detach`.
    let output = draw().arg("-d").arg(&file).output().expect("run draw");

    // Assert
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("draw:"), "{stderr}");
    assert!(stderr.contains("x.draw"), "{stderr}");
    assert!(!dir.join("no").exists(), "no folder is created");
}

#[test]
fn detach_with_bad_flag_exits_2() {
    // Arrange, Act
    let output = draw()
        .args(["--detach", "--nope"])
        .output()
        .expect("run draw");

    // Assert
    assert_eq!(output.status.code(), Some(2));
}
