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

use draw::shell::diag::e2e::{Frame, encode_ppm};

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
    let mut case = Case::default();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        parse_line(line, &mut case).map_err(|err| format!("line {}: {err}", index + 1))?;
    }
    Ok(case)
}

fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse()
        .map_err(|_| format!("`{word}` is not a number"))
}

fn button(word: Option<&str>) -> Result<Button, String> {
    match word {
        None | Some("left") => Ok(Button::Left),
        Some("middle") => Ok(Button::Middle),
        Some("right") => Ok(Button::Right),
        Some(other) => Err(format!("unknown button `{other}`")),
    }
}

/// Parses one directive into `case`, as `tests/e2e.rs` does.
fn parse_line(line: &str, case: &mut Case) -> Result<(), String> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let args: Vec<&str> = rest.split_whitespace().collect();
    let step = match (word, args.as_slice()) {
        ("scene", [name]) => {
            case.scene = Some((*name).to_owned());
            None
        }
        ("recover", []) => {
            case.recover = true;
            None
        }
        ("sections", names) if !names.is_empty() => {
            case.sections = names.iter().map(|&n| n.to_owned()).collect();
            None
        }
        ("screenshot", []) => {
            case.screenshot = Some(Tolerance {
                pixels: 64,
                channel: 8,
            });
            None
        }
        ("screenshot", [pixels, channel]) => {
            case.screenshot = Some(Tolerance {
                pixels: number(pixels)?,
                channel: number(channel)?,
            });
            None
        }
        ("export", []) => {
            case.export = true;
            None
        }
        ("text", _) if !rest.is_empty() => Some(Directive::Text(rest.to_owned())),
        ("clipboard", _) if !rest.is_empty() => Some(Directive::Clipboard(rest.to_owned())),
        ("key", [key]) => Some(Directive::Key((*key).to_owned())),
        ("chord", words) if !words.is_empty() => Some(Directive::Chord(
            words.iter().map(|&w| w.to_owned()).collect(),
        )),
        ("hold", [key, ms]) => Some(Directive::Hold((*key).to_owned(), number(ms)?)),
        ("move", [x, y]) => Some(Directive::Move(number(x)?, number(y)?)),
        ("press", [] | [_]) => Some(Directive::Press(button(args.first().copied())?)),
        ("release", [] | [_]) => Some(Directive::Release(button(args.first().copied())?)),
        ("click", [x, y]) => Some(Directive::Click(number(x)?, number(y)?)),
        ("drag", [x1, y1, x2, y2] | [x1, y1, x2, y2, _]) => Some(Directive::Drag {
            from: (number(x1)?, number(y1)?),
            to: (number(x2)?, number(y2)?),
            segments: args.get(4).map_or(Ok(DRAG_SEGMENTS), |s| number(s))?,
        }),
        ("wheel", ["up"]) => Some(Directive::Wheel(1)),
        ("wheel", ["down"]) => Some(Directive::Wheel(-1)),
        ("resize", [w, h]) => Some(Directive::Resize(number(w)?, number(h)?)),
        ("checkpoint", [name]) => Some(Directive::Checkpoint((*name).to_owned())),
        ("close", []) => {
            case.ending = Ending::Close;
            None
        }
        ("sigint" | "end-keyboard", []) => {
            case.skip = Some(format!("`{word}` has no Windows meaning"));
            None
        }
        _ => return Err(format!("unknown directive: {line}")),
    };
    case.steps.extend(step);
    Ok(())
}

/// The Windows virtual-key code of a case key name.
fn vk_of(keysym: &str) -> Option<u16> {
    let mut chars = keysym.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphanumeric()
    {
        return Some(u16::from(c.to_ascii_uppercase() as u8));
    }
    if let Some(n) = keysym.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then(|| 0x6F + n);
    }
    Some(match keysym {
        "BackSpace" => 0x08,
        "Tab" => 0x09,
        "Return" => 0x0D,
        "shift" | "Shift_L" => 0x10,
        "ctrl" | "Control_L" => 0x11,
        "alt" | "Alt_L" => 0x12,
        "Escape" => 0x1B,
        "space" => 0x20,
        "Prior" | "Page_Up" => 0x21,
        "Next" | "Page_Down" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        "logo" | "Super_L" => 0x5B,
        "plus" | "equal" => 0xBB,
        "comma" => 0xBC,
        "minus" => 0xBD,
        "period" => 0xBE,
        "slash" => 0xBF,
        "bracketleft" => 0xDB,
        "backslash" => 0xDC,
        "bracketright" => 0xDD,
        _ => return None,
    })
}

fn vk(keysym: &str) -> Result<u16, String> {
    vk_of(keysym).ok_or_else(|| format!("no Windows key for `{keysym}`"))
}

fn button_name(button: Button) -> &'static str {
    match button {
        Button::Left => "left",
        Button::Middle => "middle",
        Button::Right => "right",
    }
}

/// The input-server lines of one step (key codes in decimal).
fn translate(step: &Directive) -> Result<Vec<String>, String> {
    Ok(match step {
        Directive::Key(key) => {
            let code = vk(key)?;
            vec![format!("key down {code}"), format!("key up {code}")]
        }
        Directive::Chord(keys) => {
            let codes = keys.iter().map(|k| vk(k)).collect::<Result<Vec<_>, _>>()?;
            let downs = codes.iter().map(|c| format!("key down {c}"));
            let ups = codes.iter().rev().map(|c| format!("key up {c}"));
            downs.chain(ups).collect()
        }
        Directive::Text(text) => vec![format!("text {text}")],
        // Left in a file by the driver, not sent to the server.
        Directive::Clipboard(_) | Directive::Checkpoint(_) => Vec::new(),
        Directive::Hold(key, ms) => {
            let code = vk(key)?;
            vec![
                format!("key down {code}"),
                format!("sleep {ms}"),
                format!("key up {code}"),
            ]
        }
        Directive::Move(x, y) => vec![format!("move {x} {y}")],
        Directive::Press(b) => vec![format!("down {}", button_name(*b))],
        Directive::Release(b) => vec![format!("up {}", button_name(*b))],
        Directive::Click(x, y) => {
            vec![
                format!("move {x} {y}"),
                "down left".to_owned(),
                "up left".to_owned(),
            ]
        }
        Directive::Drag { from, to, segments } => {
            let mut out = vec![
                format!("move {} {}", from.0, from.1),
                "down left".to_owned(),
            ];
            let n = i32::try_from((*segments).max(1)).unwrap_or(1);
            for i in 1..=n {
                let x = from.0 + (to.0 - from.0) * i / n;
                let y = from.1 + (to.1 - from.1) * i / n;
                out.push(format!("move {x} {y}"));
            }
            out.push("up left".to_owned());
            out
        }
        Directive::Wheel(notches) => vec![format!("wheel {notches}")],
        Directive::Resize(w, h) => vec![format!("resize {w} {h}")],
    })
}

/// The golden `name` of the case in `source`: its `.d3d11.` variant if
/// present, else the shared file.
fn golden(source: &Path, name: &str) -> PathBuf {
    let own = match name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}.d3d11.{ext}"),
        None => format!("{name}.d3d11"),
    };
    let own = source.join(own);
    if own.exists() { own } else { source.join(name) }
}

/// Reads a binary 8-bit PPM (`P6`, maxval 255).
fn decode_ppm(bytes: &[u8]) -> Result<Image, String> {
    let mut fields = Vec::with_capacity(4);
    let mut at = 0;
    while fields.len() < 4 {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let start = at;
        while bytes.get(at).is_some_and(|b| !b.is_ascii_whitespace()) {
            at += 1;
        }
        if start == at {
            return Err("PPM header is cut short".to_owned());
        }
        fields.push(String::from_utf8_lossy(&bytes[start..at]).into_owned());
    }
    // One whitespace byte ends the header.
    at += 1;
    if fields[0] != "P6" {
        return Err(format!("not a binary PPM: `{}`", fields[0]));
    }
    if fields[3] != "255" {
        return Err(format!("maxval {} is not 255", fields[3]));
    }
    let width: u32 = number(&fields[1])?;
    let height: u32 = number(&fields[2])?;
    let size = usize::try_from(u64::from(width) * u64::from(height) * 3)
        .map_err(|_| "PPM is too large".to_owned())?;
    let rgb = bytes
        .get(at..)
        .and_then(|data| data.get(..size))
        .ok_or_else(|| format!("PPM data is shorter than {width}x{height}"))?;
    Ok(Image {
        width,
        height,
        rgb: rgb.to_vec(),
    })
}

/// Waits for `child` at most `limit`; past it the child is killed and
/// reaped, and the error names the limit.
fn wait_with_limit(child: &mut Child, limit: Duration) -> Result<ExitStatus, String> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|err| err.to_string())? {
            return Ok(status);
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("killed after the limit of {limit:?}"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Refuses to run the suite unless `DRAW_E2E_WINDOWS` is `1`, as
/// `scripts/e2e.ps1` sets it.
fn require_script(value: Option<&str>) -> Result<(), String> {
    if value == Some("1") {
        Ok(())
    } else {
        Err(
            "the Windows e2e suite runs only through scripts/e2e.ps1 (DRAW_E2E_WINDOWS=1)"
                .to_owned(),
        )
    }
}

/// The input server, `scripts/e2e.ps1 -Serve`, one line per input event.
#[cfg(windows)]
struct Server {
    child: Child,
    stdin: std::process::ChildStdin,
    stdout: std::io::BufReader<std::process::ChildStdout>,
}

#[cfg(windows)]
impl Server {
    fn start() -> Result<Self, String> {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/e2e.ps1");
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .arg("-Serve")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .map_err(|err| format!("cannot start the input server: {err}"))?;
        let stdin = child.stdin.take().ok_or("no server stdin")?;
        let stdout = child.stdout.take().ok_or("no server stdout")?;
        Ok(Self {
            child,
            stdin,
            stdout: std::io::BufReader::new(stdout),
        })
    }

    /// Sends one line and reads its `ok` or `error <why>`.
    fn send(&mut self, line: &str) -> Result<(), String> {
        use std::io::{BufRead, Write};
        writeln!(self.stdin, "{line}").map_err(|err| format!("{line}: {err}"))?;
        self.stdin.flush().map_err(|err| format!("{line}: {err}"))?;
        let mut answer = String::new();
        self.stdout
            .read_line(&mut answer)
            .map_err(|err| format!("{line}: {err}"))?;
        match answer.trim() {
            "ok" => Ok(()),
            other => Err(format!("{line}: {other}")),
        }
    }
}

#[cfg(windows)]
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Waits until the idle file of `run` counts `count` syncs.
#[cfg(windows)]
fn wait_for_sync(idle: &Path, count: u64, child: &mut Child) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let seen = std::fs::read_to_string(idle)
            .ok()
            .and_then(|t| t.trim().parse::<u64>().ok());
        if seen >= Some(count) {
            return Ok(());
        }
        if let Some(status) = child.try_wait().map_err(|err| err.to_string())? {
            return Err(format!("draw.exe exited early: {status}"));
        }
        if started.elapsed() >= CASE_LIMIT {
            return Err(format!("no sync {count} within {CASE_LIMIT:?}"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Compares `actual` with the golden file `expected`, or writes it under
/// `DRAW_UPDATE_SNAPSHOTS=1`.
#[cfg(windows)]
fn compare_file(actual: &[u8], expected: &Path, update: bool) -> Result<(), String> {
    if update {
        return std::fs::write(expected, actual).map_err(|err| err.to_string());
    }
    let golden = std::fs::read(expected).map_err(|err| format!("{}: {err}", expected.display()))?;
    if golden == actual {
        Ok(())
    } else {
        Err(format!("differs from {}", expected.display()))
    }
}

/// Compares two images within `tolerance`.
#[cfg(windows)]
fn compare_images(actual: &Image, expected: &Image, tolerance: Tolerance) -> Result<(), String> {
    if (actual.width, actual.height) != (expected.width, expected.height) {
        return Err(format!(
            "frame is {}x{}, golden is {}x{}",
            actual.width, actual.height, expected.width, expected.height
        ));
    }
    let differing = actual
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .zip(expected.rgb.as_chunks::<3>().0)
        .filter(|(a, e)| {
            a.iter()
                .zip(e.iter())
                .any(|(a, e)| a.abs_diff(*e) > tolerance.channel)
        })
        .count();
    if differing > tolerance.pixels {
        Err(format!(
            "{differing} pixels differ (at most {} allowed)",
            tolerance.pixels
        ))
    } else {
        Ok(())
    }
}

/// The sync chord of `draw::shell::diag::e2e::SYNC_CHORD`.
#[cfg(windows)]
const SYNC_LINES: [&str; 6] = [
    "key down 17",
    "key down 16",
    "key down 57",
    "key up 57",
    "key up 16",
    "key up 17",
];

/// Runs the case in `source` against `draw.exe`.
#[cfg(windows)]
fn run_case(server: &mut Server, source: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(source.join("input")).map_err(|err| err.to_string())?;
    let case = parse_input(&text)?;
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let run = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/e2e")
        .join(&name);
    let _ = std::fs::remove_dir_all(&run);
    std::fs::create_dir_all(&run).map_err(|err| err.to_string())?;
    let (dump, idle, clipboard) = (run.join("dump"), run.join("idle"), run.join("clipboard"));
    let log = std::fs::File::create(run.join("draw.log")).map_err(|err| err.to_string())?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_draw"));
    command
        .args(["--log", "info", "--tablet", "off", "--e2e-dump"])
        .arg(&dump)
        .arg("--e2e-idle")
        .arg(&idle)
        .arg("--e2e-clipboard")
        .arg(&clipboard)
        .stderr(log);
    let start = source.join("start.snap");
    if start.exists() {
        command.arg("--snapshot").arg(&start);
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("cannot start draw.exe: {err}"))?;
    let result = drive(server, &case, source, &run, &mut child);
    let waited = wait_with_limit(&mut child, CASE_LIMIT);
    result?;
    waited.map(|_| ())
}

/// Sends the steps of `case` to the running `child` and compares results.
#[cfg(windows)]
fn drive(
    server: &mut Server,
    case: &Case,
    source: &Path,
    run: &Path,
    child: &mut Child,
) -> Result<(), String> {
    let update = std::env::var("DRAW_UPDATE_SNAPSHOTS").as_deref() == Ok("1");
    let idle = run.join("idle");
    server.send(&format!("attach {}", child.id()))?;
    let mut syncs = 0;
    let mut sync = |server: &mut Server, child: &mut Child| -> Result<(), String> {
        for line in SYNC_LINES {
            server.send(line)?;
        }
        syncs += 1;
        wait_for_sync(&idle, syncs, child)
    };
    sync(server, child)?;
    for step in &case.steps {
        match step {
            Directive::Clipboard(text) => {
                std::fs::write(run.join("clipboard"), text).map_err(|err| err.to_string())?;
            }
            Directive::Checkpoint(checkpoint) => {
                let dump = std::fs::read(run.join("dump")).map_err(|err| err.to_string())?;
                compare_file(
                    &dump,
                    &golden(source, &format!("{checkpoint}.snap")),
                    update,
                )?;
                continue;
            }
            Directive::Key(_)
            | Directive::Chord(_)
            | Directive::Text(_)
            | Directive::Hold(..)
            | Directive::Move(..)
            | Directive::Press(_)
            | Directive::Release(_)
            | Directive::Click(..)
            | Directive::Drag { .. }
            | Directive::Wheel(_)
            | Directive::Resize(..) => {}
        }
        for line in translate(step)? {
            server.send(&line)?;
        }
        sync(server, child)?;
    }
    let dump = std::fs::read(run.join("dump")).map_err(|err| err.to_string())?;
    compare_file(&dump, &golden(source, "expected.snap"), update)?;
    if let Some(tolerance) = case.screenshot {
        let frame = std::fs::read(draw::shell::diag::e2e::frame_file(&idle))
            .map_err(|err| format!("no frame read back: {err}"))?;
        let expected = golden(source, "expected.ppm");
        if update {
            compare_file(&frame, &source.join("expected.d3d11.ppm"), true)?;
        } else {
            let golden_bytes = std::fs::read(&expected).map_err(|err| err.to_string())?;
            compare_images(&decode_ppm(&frame)?, &decode_ppm(&golden_bytes)?, tolerance)?;
        }
    }
    server.send("close")
}

/// Runs every case of `tests/e2e/` on Windows; elsewhere an error.
fn run_every_case() -> Result<(), String> {
    #[cfg(windows)]
    {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/e2e");
        let mut sources: Vec<PathBuf> = std::fs::read_dir(&root)
            .map_err(|err| err.to_string())?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.join("input").is_file())
            .collect();
        sources.sort();
        let mut server = Server::start()?;
        let mut failures = Vec::new();
        for source in &sources {
            let name = source.display();
            let text =
                std::fs::read_to_string(source.join("input")).map_err(|err| err.to_string())?;
            let case = parse_input(&text).map_err(|err| format!("{name}: {err}"))?;
            let unsupported = case
                .skip
                .clone()
                .or_else(|| {
                    case.scene
                        .as_ref()
                        .map(|s| format!("scene `{s}` is Linux only"))
                })
                .or_else(|| case.recover.then(|| "`recover` is Linux only".to_owned()))
                .or_else(|| case.export.then(|| "`export` is Linux only".to_owned()));
            if let Some(why) = unsupported {
                eprintln!("skip {name}: {why}");
                continue;
            }
            if !case.sections.is_empty() {
                eprintln!("note {name}: sections are compared whole on Windows");
            }
            match run_case(&mut server, source) {
                Ok(()) => eprintln!("ok   {name}"),
                Err(err) => failures.push(format!("{name}: {err}")),
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("\n"))
        }
    }
    #[cfg(not(windows))]
    Err("the Windows e2e suite runs only on Windows".to_owned())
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
    assert!(
        waited.as_ref().is_ok_and(std::process::ExitStatus::success),
        "{waited:?}"
    );
    Ok(())
}
