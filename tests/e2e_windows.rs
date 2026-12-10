//! The end-to-end suite on Windows (T204, ADR-T204-1): the cases of
//! `tests/e2e/` against `draw.exe`, input through the `scripts/e2e.ps1
//! -Serve` input server, pixels from the frame the app reads back.
//!
//! The pure parts (parsing, key codes, translation, goldens, PPM, the time
//! limit) are tested on every platform; the suite itself runs only through
//! `scripts/e2e.ps1` on the Windows CI job.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use draw::shell::diag::e2e::{encode_ppm, Frame};

/// Longest a case's `draw.exe` may run; it is then killed and the case fails.
const CASE_LIMIT: Duration = Duration::from_secs(120);

/// Straight pieces of a `drag` without its own count.
const DRAG_SEGMENTS: u32 = 4;

/// A mouse button of `press` and `release`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Left,
    Middle,
    Right,
}

/// One input step of a case `input` file.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Directive {
    /// `key <keysym>`.
    Key(String),
    /// `chord <mod>... <keysym>`: pressed in order, released in reverse.
    Chord(Vec<String>),
    /// `text <text>`: typed literally.
    Text(String),
    /// `clipboard <text>`: left for the app's clipboard hook.
    Clipboard(String),
    /// `hold <keysym> <ms>`.
    Hold(String, u32),
    /// `move x y`.
    Move(i32, i32),
    /// `press [button]`.
    Press(Button),
    /// `release [button]`.
    Release(Button),
    /// `click x y`: left button.
    Click(i32, i32),
    /// `drag x1 y1 x2 y2 [segments]`: left button.
    Drag {
        from: (i32, i32),
        to: (i32, i32),
        segments: u32,
    },
    /// `wheel up/down`: notches, positive up.
    Wheel(i32),
    /// `resize w h`: the window's client size.
    Resize(u32, u32),
    /// `checkpoint <name>`: compare with `<name>.snap`.
    Checkpoint(String),
}

/// How a case ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Ending {
    /// The window is closed.
    #[default]
    Close,
}

/// How strictly a screenshot is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tolerance {
    /// Pixels allowed to differ.
    pixels: usize,
    /// Largest difference of one channel that still matches.
    channel: u8,
}

/// One parsed case.
#[derive(Debug, Default)]
struct Case {
    /// Generated start state.
    scene: Option<String>,
    /// Start from the state as an autosave, with `--recover`.
    recover: bool,
    /// Snapshot sections to compare; empty means the whole snapshot.
    sections: Vec<String>,
    /// Whether the case must leave one exported PNG.
    export: bool,
    /// The input.
    steps: Vec<Directive>,
    /// How the case ends.
    ending: Ending,
    /// Whether to compare a screenshot, and how strictly.
    screenshot: Option<Tolerance>,
    /// Why the case does not run on Windows, if it does not.
    skip: Option<String>,
}

/// An 8-bit RGB image, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Image {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

/// Parses an `input` file (the directives of `tests/e2e.rs`). Blank lines
/// and `#` lines are skipped; a bad line is reported with its number.
/// `sigint` and `end-keyboard` mark the case skipped.
fn parse_input(text: &str) -> Result<Case, String> {
    let _ = text;
    todo!("T204 behaviour step")
}

/// The Windows virtual-key code of a case key name.
fn vk_of(keysym: &str) -> Option<u16> {
    let _ = keysym;
    todo!("T204 behaviour step")
}

/// The input-server lines of one step (key codes in decimal).
fn translate(step: &Directive) -> Result<Vec<String>, String> {
    let _ = step;
    todo!("T204 behaviour step")
}

/// The golden `name` of the case in `source`: its `.d3d11.` variant if
/// present, else the shared file.
fn golden(source: &Path, name: &str) -> PathBuf {
    let _ = (source, name);
    todo!("T204 behaviour step")
}

/// Reads a binary 8-bit PPM (`P6`, maxval 255).
fn decode_ppm(bytes: &[u8]) -> Result<Image, String> {
    let _ = bytes;
    todo!("T204 behaviour step")
}

/// Waits for `child` at most `limit`; past it the child is killed and
/// reaped, and the error names the limit.
fn wait_with_limit(child: &mut Child, limit: Duration) -> Result<ExitStatus, String> {
    let _ = (child, limit);
    todo!("T204 behaviour step")
}

/// Refuses to run the suite unless `DRAW_E2E_WINDOWS` is `1`, as
/// `scripts/e2e.ps1` sets it.
fn require_script(value: Option<&str>) -> Result<(), String> {
    let _ = value;
    todo!("T204 behaviour step")
}

/// The input server, `scripts/e2e.ps1 -Serve`, one line per input event.
#[cfg(windows)]
struct Server {
    child: Child,
    stdin: std::process::ChildStdin,
}

/// Runs the case in `source` against `draw.exe`.
#[cfg(windows)]
fn run_case(server: &mut Server, source: &Path) -> Result<(), String> {
    let _ = (&server.child, &server.stdin, source);
    todo!("T204 behaviour step")
}

/// Runs every case of `tests/e2e/` on Windows; elsewhere an error.
fn run_every_case() -> Result<(), String> {
    todo!("T204 behaviour step")
}

/// An empty directory of its own for one test.
fn temp_dir(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("draw-e2e-win-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn lines(words: &[&str]) -> Vec<String> {
    words.iter().map(|&w| w.to_owned()).collect()
}

/// T204 AC-1: the suite, only through `scripts/e2e.ps1`.
#[test]
#[ignore = "Windows CI only: run through scripts/e2e.ps1"]
fn e2e_windows_every_case() -> Result<(), String> {
    require_script(std::env::var("DRAW_E2E_WINDOWS").ok().as_deref())?;
    run_every_case()
}

/// T204 AC-1: without `DRAW_E2E_WINDOWS=1` the suite refuses to start and
/// names its script.
#[test]
fn e2e_windows_refuses_outside_its_script() {
    for value in [None, Some(""), Some("0"), Some("yes")] {
        let refused = require_script(value);
        assert!(
            refused
                .as_ref()
                .is_err_and(|e| e.contains("DRAW_E2E_WINDOWS") && e.contains("scripts/e2e.ps1")),
            "{value:?}: {refused:?}"
        );
    }
    assert_eq!(require_script(Some("1")), Ok(()));
}

/// T204 AC-3: virtual-key codes of case key names.
#[test]
fn vk_of_letters_digits_and_named_keys() {
    for (name, vk) in [
        ("a", 0x41),
        ("z", 0x5A),
        ("0", 0x30),
        ("9", 0x39),
        ("Return", 0x0D),
        ("Escape", 0x1B),
        ("F1", 0x70),
        ("F2", 0x71),
        ("ctrl", 0x11),
        ("shift", 0x10),
        ("alt", 0x12),
        ("Delete", 0x2E),
    ] {
        assert_eq!(vk_of(name), Some(vk), "{name}");
    }
    assert_eq!(vk_of("NoSuchKey"), None);
    assert_eq!(vk_of(""), None);
}

/// T204 AC-3: a chord presses its keys in order and releases them in
/// reverse; a single key is a press and a release. Codes are decimal.
#[test]
fn translate_chord_presses_in_order_and_releases_in_reverse() {
    assert_eq!(
        translate(&Directive::Chord(lines(&["ctrl", "shift", "z"]))),
        Ok(lines(&[
            "key down 17",
            "key down 16",
            "key down 90",
            "key up 90",
            "key up 16",
            "key up 17",
        ]))
    );
    assert_eq!(
        translate(&Directive::Key("Escape".to_owned())),
        Ok(lines(&["key down 27", "key up 27"]))
    );
    let unknown = translate(&Directive::Key("NoSuchKey".to_owned()));
    assert!(
        unknown.as_ref().is_err_and(|e| e.contains("NoSuchKey")),
        "{unknown:?}"
    );
}

/// T204 AC-3: a click is a move, a left press and a left release.
#[test]
fn translate_click_is_move_down_up() {
    assert_eq!(
        translate(&Directive::Click(10, 20)),
        Ok(lines(&["move 10 20", "down left", "up left"]))
    );
}

/// T204 AC-3: a drag moves through `segments` straight pieces.
#[test]
fn translate_drag_interpolates_the_moves() {
    // Arrange
    let drag = Directive::Drag {
        from: (0, 0),
        to: (40, 80),
        segments: DRAG_SEGMENTS,
    };

    // Act
    let lines_of_drag = translate(&drag);

    // Assert
    assert_eq!(DRAG_SEGMENTS, 4);
    assert_eq!(
        lines_of_drag,
        Ok(lines(&[
            "move 0 0",
            "down left",
            "move 10 20",
            "move 20 40",
            "move 30 60",
            "move 40 80",
            "up left",
        ]))
    );
    assert_eq!(
        parse_input("drag 0 0 40 80\n").map(|c| c.steps),
        Ok(vec![drag])
    );
}

/// T204 AC-3: `wheel up` is one notch up (positive), `wheel down` one down.
#[test]
fn translate_wheel_is_signed_notches() {
    let steps = parse_input("wheel up\nwheel down\n").map(|c| c.steps);
    assert_eq!(steps, Ok(vec![Directive::Wheel(1), Directive::Wheel(-1)]));
    assert_eq!(translate(&Directive::Wheel(1)), Ok(lines(&["wheel 1"])));
    assert_eq!(translate(&Directive::Wheel(-1)), Ok(lines(&["wheel -1"])));
}

/// T204 AC-3: text and resize go to the server as they are.
#[test]
fn translate_text_and_resize_pass_through() {
    assert_eq!(
        translate(&Directive::Text("x = 1 + 2".to_owned())),
        Ok(lines(&["text x = 1 + 2"]))
    );
    assert_eq!(
        translate(&Directive::Resize(800, 600)),
        Ok(lines(&["resize 800 600"]))
    );
}

/// T204 AC-3: a bad line is reported with its number.
#[test]
fn parse_reports_an_unknown_directive_with_its_line() {
    let parsed = parse_input("# a comment\n\nkey a\nfrobnicate 1\n");
    assert!(
        parsed
            .as_ref()
            .is_err_and(|e| e.contains("line 4") && e.contains("frobnicate")),
        "{parsed:?}"
    );
}

/// T204 AC-3: `sigint` and `end-keyboard` have no Windows meaning; the
/// case is skipped with the reason, other cases are not.
#[test]
fn case_with_sigint_or_end_keyboard_is_skipped() {
    for (input, word) in [
        ("key a\nsigint\n", "sigint"),
        ("key a\nend-keyboard\nkey b\n", "end-keyboard"),
    ] {
        let case = parse_input(input);
        assert!(
            case.as_ref()
                .is_ok_and(|c| c.skip.as_deref().is_some_and(|s| s.contains(word))),
            "{input:?}: {case:?}"
        );
    }
    let kept = parse_input("key a\nclose\n");
    assert!(kept.as_ref().is_ok_and(|c| c.skip.is_none()), "{kept:?}");
}

/// T204 AC-3: a `.d3d11.` golden wins over the shared one.
#[test]
fn golden_prefers_the_d3d11_file() -> std::io::Result<()> {
    // Arrange
    let dir = temp_dir("golden")?;
    std::fs::write(dir.join("expected.ppm"), b"shared")?;

    // Act / Assert
    assert_eq!(golden(&dir, "expected.ppm"), dir.join("expected.ppm"));
    std::fs::write(dir.join("expected.d3d11.ppm"), b"d3d11")?;
    assert_eq!(golden(&dir, "expected.ppm"), dir.join("expected.d3d11.ppm"));
    assert_eq!(golden(&dir, "missing.ppm"), dir.join("missing.ppm"));
    std::fs::remove_dir_all(&dir)
}

/// T204 AC-3: the harness reads the frames the app writes.
#[test]
fn decode_ppm_reads_what_encode_ppm_writes() {
    // Arrange
    let frame = Frame {
        width: 2,
        height: 1,
        rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
        bottom_up: false,
    };
    let bytes = encode_ppm(&frame).unwrap_or_default();

    // Act
    let image = decode_ppm(&bytes);

    // Assert
    assert_eq!(
        image,
        Ok(Image {
            width: 2,
            height: 1,
            rgb: vec![1, 2, 3, 4, 5, 6],
        })
    );
    assert!(decode_ppm(b"P3\n1 1\n255\n0 0 0\n").is_err());
    assert!(decode_ppm(b"P6\n2 2\n255\n\x01\x02").is_err());
    assert!(decode_ppm(b"P6\n1 1\n65535\n\0\0\0\0\0\0").is_err());
}

/// A child that does not exit by itself.
fn sleeper() -> std::io::Result<std::process::Child> {
    if cfg!(windows) {
        Command::new("powershell")
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30"])
            .spawn()
    } else {
        Command::new("sleep").arg("30").spawn()
    }
}

/// T204 AC-4: a hung child is killed and reaped at the limit.
#[test]
fn wait_with_limit_kills_a_hung_child() -> std::io::Result<()> {
    // Arrange
    let mut child = sleeper()?;
    let started = Instant::now();

    // Act
    let waited = wait_with_limit(&mut child, Duration::from_millis(200));

    // Assert
    assert!(
        waited.as_ref().is_err_and(|e| e.contains("200ms")),
        "{waited:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(child.try_wait()?.is_some(), "the child is reaped");
    assert_eq!(CASE_LIMIT, Duration::from_secs(120));
    Ok(())
}

/// T204 AC-4: a child that exits in time is waited for.
#[test]
fn wait_with_limit_returns_the_status_of_a_quick_child() -> std::io::Result<()> {
    // Arrange
    let mut child = if cfg!(windows) {
        Command::new("cmd").args(["/C", "exit 0"]).spawn()?
    } else {
        Command::new("true").spawn()?
    };

    // Act
    let waited = wait_with_limit(&mut child, Duration::from_secs(20));

    // Assert
    assert!(waited.as_ref().is_ok_and(|s| s.success()), "{waited:?}");
    Ok(())
}
