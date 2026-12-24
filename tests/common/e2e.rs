//! Shared helpers for the Linux and Windows end-to-end harnesses (T75, T204).

use std::path::{Path, PathBuf};

use draw::core::snapshot::golden::{self, Golden};

/// Segments of a `drag` that does not name its own.
const DRAG_SEGMENTS: u32 = 4;

/// One input step of a case; each ends in a sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// `wtype` arguments.
    Type(Vec<String>),
    /// `swaymsg seat - cursor` arguments.
    Pointer(Vec<String>),
    /// One wheel notch: negative is up (ADR-T75-2).
    Wheel(i32),
    /// Output size to set, waited for in the snapshot.
    Output(u32, u32),
    /// Compare the state with `<name>.snap` here.
    Checkpoint(String),
    /// Let this many milliseconds go by without any input (T275).
    Wait(u32),
    /// End the seat's active keyboard, then type through a new one (T79).
    EndKeyboard,
    /// Put this text on the system clipboard (ADR-T83-1).
    Clipboard(String),
}

/// How much two screenshots may differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tolerance {
    /// Pixels allowed to differ.
    pub pixels: usize,
    /// Largest difference, per channel, that does not count.
    pub channel: u8,
}

impl Default for Tolerance {
    fn default() -> Self {
        Self {
            pixels: 64,
            channel: 8,
        }
    }
}

/// How a case ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ending {
    /// The compositor closes the window.
    #[default]
    Close,
    /// `SIGINT`.
    Sigint,
}

/// A parsed `input` file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Case {
    /// A generated start state, instead of `start.snap`.
    pub scene: Option<String>,
    /// Start from the state as an autosave, through `draw --recover`.
    pub recover: bool,
    /// Snapshot sections to compare; empty means the whole snapshot.
    pub sections: Vec<String>,
    /// Whether to compare a screenshot, and how strictly.
    pub screenshot: Option<Tolerance>,
    /// Whether the case must leave one exported PNG, showing the window.
    pub export: bool,
    /// The input.
    pub steps: Vec<Step>,
    /// How the case ends.
    pub ending: Ending,
}

/// Parses `word` with `FromStr`.
pub fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse()
        .map_err(|_| format!("`{word}` is not a number"))
}

fn button(word: Option<&str>) -> Result<&'static str, String> {
    match word {
        None | Some("left") => Ok("button1"),
        Some("middle") => Ok("button2"),
        Some("right") => Ok("button3"),
        Some(other) => Err(format!("unknown button `{other}`")),
    }
}

/// Builds a [`Step::Pointer`] from `args`.
pub fn pointer(args: &[&str]) -> Step {
    Step::Pointer(args.iter().map(|&a| a.to_owned()).collect())
}

/// Builds a [`Step::Pointer`] moving the cursor to `(x, y)`.
pub fn move_to(x: i32, y: i32) -> Step {
    pointer(&["set", &x.to_string(), &y.to_string()])
}

/// The steps of a left drag through `segments` straight pieces.
pub fn drag(from: (i32, i32), to: (i32, i32), segments: u32) -> Vec<Step> {
    let mut steps = vec![move_to(from.0, from.1), pointer(&["press", "button1"])];
    let n = i32::try_from(segments.max(1)).unwrap_or(1);
    for i in 1..=n {
        steps.push(move_to(
            from.0 + (to.0 - from.0) * i / n,
            from.1 + (to.1 - from.1) * i / n,
        ));
    }
    steps.push(pointer(&["release", "button1"]));
    steps
}

/// `wtype` arguments of a chord: modifiers pressed in order and released in
/// reverse, around the last word as the key.
pub fn chord(words: &[&str]) -> Result<Vec<String>, String> {
    let (key, mods) = words.split_last().ok_or("chord needs a key")?;
    let mut args = Vec::with_capacity(2 * mods.len() + 2);
    for m in mods {
        args.extend(["-M".to_owned(), (*m).to_owned()]);
    }
    args.extend(["-k".to_owned(), (*key).to_owned()]);
    for m in mods.iter().rev() {
        args.extend(["-m".to_owned(), (*m).to_owned()]);
    }
    Ok(args)
}

/// Parses one directive into `case`.
fn parse_line(line: &str, case: &mut Case) -> Result<(), String> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let args: Vec<&str> = rest.split_whitespace().collect();
    match (word, args.as_slice()) {
        ("scene", [name]) => case.scene = Some((*name).to_owned()),
        ("recover", []) => case.recover = true,
        ("sections", names) if !names.is_empty() => {
            case.sections = names.iter().map(|&n| n.to_owned()).collect();
        }
        ("screenshot", []) => case.screenshot = Some(Tolerance::default()),
        ("screenshot", [pixels, channel]) => {
            case.screenshot = Some(Tolerance {
                pixels: number(pixels)?,
                channel: number(channel)?,
            });
        }
        ("export", []) => case.export = true,
        // wtype would read a leading dash as an option.
        ("text", _) if !rest.is_empty() && !rest.starts_with('-') => {
            case.steps.push(Step::Type(vec![rest.to_owned()]));
        }
        // wl-copy would read a leading dash as an option.
        ("clipboard", _) if !rest.is_empty() && !rest.starts_with('-') => {
            case.steps.push(Step::Clipboard(rest.to_owned()));
        }
        ("key", [key]) => {
            case.steps
                .push(Step::Type(vec!["-k".to_owned(), (*key).to_owned()]));
        }
        ("chord", words) if !words.is_empty() => case.steps.push(Step::Type(chord(words)?)),
        ("hold", [key, ms]) => {
            let ms: u32 = number(ms)?;
            case.steps.push(Step::Type(vec![
                "-P".to_owned(),
                (*key).to_owned(),
                "-s".to_owned(),
                ms.to_string(),
                "-p".to_owned(),
                (*key).to_owned(),
            ]));
        }
        ("move", [x, y]) => case.steps.push(move_to(number(x)?, number(y)?)),
        ("press", [] | [_]) => {
            case.steps
                .push(pointer(&["press", button(args.first().copied())?]));
        }
        ("release", [] | [_]) => {
            case.steps
                .push(pointer(&["release", button(args.first().copied())?]));
        }
        ("click", [x, y]) => {
            case.steps.extend([
                move_to(number(x)?, number(y)?),
                pointer(&["press", "button1"]),
                pointer(&["release", "button1"]),
            ]);
        }
        ("drag", [x1, y1, x2, y2] | [x1, y1, x2, y2, _]) => {
            let segments = args.get(4).map_or(Ok(DRAG_SEGMENTS), |s| number(s))?;
            case.steps.extend(drag(
                (number(x1)?, number(y1)?),
                (number(x2)?, number(y2)?),
                segments,
            ));
        }
        ("wheel", ["up"]) => case.steps.push(Step::Wheel(-1)),
        ("wheel", ["down"]) => case.steps.push(Step::Wheel(1)),
        ("resize", [w, h]) => case.steps.push(Step::Output(number(w)?, number(h)?)),
        ("checkpoint", [name]) => case.steps.push(Step::Checkpoint((*name).to_owned())),
        ("wait", [ms]) => case.steps.push(Step::Wait(number(ms)?)),
        ("end-keyboard", []) => case.steps.push(Step::EndKeyboard),
        ("close", []) => case.ending = Ending::Close,
        ("sigint", []) => case.ending = Ending::Sigint,
        _ => return Err(format!("unknown directive: {line}")),
    }
    Ok(())
}

/// Parses an `input` file. Blank lines and lines starting with `#` are
/// skipped; a bad line is reported with its number.
pub fn parse_input(text: &str) -> Result<Case, String> {
    let mut case = Case::default();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.trim_start().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        parse_line(line.trim_start(), &mut case).map_err(|err| format!("line {}: {err}", n + 1))?;
    }
    Ok(case)
}

/// The named `[section]`s of a snapshot, header kept. No names keeps all.
pub fn select_sections(snapshot: &str, sections: &[String]) -> String {
    if sections.is_empty() {
        return snapshot.to_owned();
    }
    let mut out = String::new();
    let mut keep = true;
    for line in snapshot.lines() {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            keep = sections.iter().any(|s| s == name);
        }
        if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Set to `1` to rewrite the goldens.
pub fn update_requested() -> bool {
    super::snapshots::update_requested()
}

/// Compares `actual` with the golden at `path`, or rewrites it when
/// `update`. The error is a printable line diff.
pub fn compare_snapshot(actual: &str, path: &Path, update: bool) -> Result<(), String> {
    let expected = std::fs::read_to_string(path).ok();
    match golden::check(actual, expected.as_deref(), update) {
        Golden::Match => Ok(()),
        Golden::Write => std::fs::write(path, actual)
            .map_err(|err| format!("cannot write {}: {err}", path.display())),
        Golden::Missing => Err(format!(
            "no golden at {}; run with DRAW_UPDATE_SNAPSHOTS=1",
            path.display()
        )),
        Golden::Mismatch(diff) => Err(format!("state differs from {}\n{diff}", path.display())),
    }
}

/// An RGB image, as `grim -t ppm` and `--e2e-frame` write it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Packed RGB24 bytes (`width * height * 3`).
    pub rgb: Vec<u8>,
}

impl Image {
    /// Reads a binary PPM (`P6`) with a maxval of 255.
    pub fn parse_ppm(bytes: &[u8]) -> Result<Self, String> {
        let mut at = 0;
        let mut token = || -> Result<String, String> {
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            let start = at;
            while bytes.get(at).is_some_and(|b| !b.is_ascii_whitespace()) {
                at += 1;
            }
            let word = bytes.get(start..at).ok_or("ppm: truncated header")?;
            String::from_utf8(word.to_vec()).map_err(|_| "ppm: bad header".to_owned())
        };
        if token()? != "P6" {
            return Err("ppm: not a P6 file".to_owned());
        }
        let width: usize = number(&token()?)?;
        let height: usize = number(&token()?)?;
        if token()? != "255" {
            return Err("ppm: maxval is not 255".to_owned());
        }
        // Exactly one whitespace byte separates the header from the data.
        let data = bytes.get(at + 1..).ok_or("ppm: no pixel data")?;
        if data.len() != width * height * 3 {
            return Err(format!(
                "ppm: {} bytes of data for {width}x{height}",
                data.len()
            ));
        }
        Ok(Self {
            width,
            height,
            rgb: data.to_vec(),
        })
    }

    /// Encodes `self` as a binary PPM (`P6`).
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.extend_from_slice(&self.rgb);
        out
    }
}

/// Why two screenshots do not match, with an image showing where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageDiff {
    /// Human-readable mismatch summary.
    pub message: String,
    /// Diff visualization image.
    pub image: Image,
}

/// Compares two screenshots within `tolerance`. In the diff image the
/// differing pixels are red and the rest a dimmed copy of `actual`.
pub fn compare_images(
    actual: &Image,
    expected: &Image,
    tolerance: Tolerance,
) -> Result<(), ImageDiff> {
    if (actual.width, actual.height) != (expected.width, expected.height) {
        return Err(ImageDiff {
            message: format!(
                "screenshot is {}x{}, golden is {}x{}",
                actual.width, actual.height, expected.width, expected.height
            ),
            image: actual.clone(),
        });
    }
    let mut rgb = Vec::with_capacity(actual.rgb.len());
    let mut differing = 0usize;
    let (actual_pixels, _) = actual.rgb.as_chunks::<3>();
    let (expected_pixels, _) = expected.rgb.as_chunks::<3>();
    for (a, e) in actual_pixels.iter().zip(expected_pixels) {
        if a.iter()
            .zip(e)
            .any(|(x, y)| x.abs_diff(*y) > tolerance.channel)
        {
            differing += 1;
            rgb.extend([255, 0, 0]);
        } else {
            rgb.extend(a.iter().map(|c| c / 3));
        }
    }
    if differing > tolerance.pixels {
        return Err(ImageDiff {
            message: format!(
                "{differing} pixels differ by more than {} (allowed: {})",
                tolerance.channel, tolerance.pixels
            ),
            image: Image {
                width: actual.width,
                height: actual.height,
                rgb,
            },
        });
    }
    Ok(())
}

/// Side of the box a screenshot comparison ignores under the pointer.
const CURSOR_BOX_SIZE: i32 = 26;

/// How far the ignored box starts above and left of the pointer.
const CURSOR_BOX_BEFORE: i32 = 2;

/// Copies `expected`'s pixels over the box at `pointer`, because whether a
/// capture shows the cursor depends on the compositor (ADR-T80-1).
pub fn hide_cursor_box(actual: &mut Image, expected: &Image, pointer: (i32, i32)) {
    if (actual.width, actual.height) != (expected.width, expected.height) {
        return;
    }
    let span = |at: i32, limit: usize| {
        let start = at.saturating_sub(CURSOR_BOX_BEFORE);
        let clip = |edge: i32| usize::try_from(edge).unwrap_or(0).min(limit);
        clip(start)..clip(start.saturating_add(CURSOR_BOX_SIZE))
    };
    let width = actual.width;
    let columns = span(pointer.0, width);
    for row in span(pointer.1, actual.height) {
        let line = (row * width + columns.start) * 3..(row * width + columns.end) * 3;
        actual.rgb[line.clone()].copy_from_slice(&expected.rgb[line]);
    }
}

/// The pointer's position after `steps`, which begin with it at `start`.
pub fn last_pointer(steps: &[Step], start: (i32, i32)) -> (i32, i32) {
    steps
        .iter()
        .rev()
        .find_map(|step| match step {
            Step::Pointer(args) => match args.as_slice() {
                [verb, x, y] if verb == "set" => Some((x.parse().ok()?, y.parse().ok()?)),
                _ => None,
            },
            Step::Type(_)
            | Step::Wheel(_)
            | Step::Output(..)
            | Step::Checkpoint(_)
            | Step::Wait(_)
            | Step::EndKeyboard
            | Step::Clipboard(_) => None,
        })
        .unwrap_or(start)
}

/// Decodes 8-bit RGBA PNG `bytes` to an RGB [`Image`].
pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    let bad = |err: png::DecodingError| format!("png: {err}");
    let mut reader = png::Decoder::new(bytes).read_info().map_err(bad)?;
    let mut rgba = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut rgba).map_err(bad)?;
    if (info.color_type, info.bit_depth) != (png::ColorType::Rgba, png::BitDepth::Eight) {
        return Err(format!("png: {:?} {:?}", info.color_type, info.bit_depth));
    }
    rgba.truncate(info.buffer_size());
    let (pixels, _) = rgba.as_chunks::<4>();
    let rgb = pixels
        .iter()
        .flat_map(|[red, green, blue, _]| [*red, *green, *blue])
        .collect();
    Ok(Image {
        width: info.width as usize,
        height: info.height as usize,
        rgb,
    })
}

/// The display server or renderer a run drives (T129, T204).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// The private headless sway.
    Wayland,
    /// The private Xvfb.
    X11,
    /// Direct3D 11 on Windows.
    D3d11,
}

impl Backend {
    /// The backend called `name` by `--backend`.
    pub fn from_name(name: &str) -> Result<Self, String> {
        match name {
            "wayland" => Ok(Self::Wayland),
            "x11" => Ok(Self::X11),
            "d3d11" => Ok(Self::D3d11),
            other => Err(format!("unknown backend `{other}`")),
        }
    }

    /// The backend of this run, from `DRAW_E2E_BACKEND`; Wayland if unset.
    pub fn from_env() -> Result<Self, String> {
        std::env::var("DRAW_E2E_BACKEND").map_or(Ok(Self::Wayland), |name| Self::from_name(&name))
    }
}

/// The path a golden `name` of a case has for `backend`: `expected.x11.ppm`
/// for `expected.ppm` on X11. Only a golden that differs by backend has
/// such a file.
pub fn backend_golden(source: &Path, name: &str, backend: Backend) -> PathBuf {
    match (backend, name.rsplit_once('.')) {
        (Backend::X11, Some((stem, ext))) => source.join(format!("{stem}.x11.{ext}")),
        (Backend::D3d11, Some((stem, ext))) => source.join(format!("{stem}.d3d11.{ext}")),
        _ => source.join(name),
    }
}

/// The golden `name` of a case: the backend's own file if it exists, else
/// the shared one.
pub fn golden_path(source: &Path, name: &str, backend: Backend) -> PathBuf {
    let own = backend_golden(source, name, backend);
    if own.exists() { own } else { source.join(name) }
}
