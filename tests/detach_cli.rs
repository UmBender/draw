//! `--detach` with commands that never open a window (T210): they are
//! handled in the foreground, before any detaching.

#![allow(clippy::expect_used)]

use std::process::Command;

fn draw() -> Command {
    Command::new(env!("CARGO_BIN_EXE_draw"))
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
