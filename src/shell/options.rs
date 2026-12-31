//! The command line as one typed value (T154, ADR-T154-1).
//!
//! [`parse`] turns the arguments into [`Options`] once, in `main`, before
//! anything else starts; nothing is read from the environment under a
//! `DRAW_` name. A bad value and an unknown flag are refused, never
//! guessed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use draw_sys::android::session::{self, Address, Question, SessionMessage, SessionStep};

use crate::shell::app::DEFAULT_MSAA_SAMPLES;
use crate::shell::autosave::Launch;
use crate::shell::backend::Backend;
use crate::shell::diag::Level;

/// Whether pen mode is forced (`--tablet`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabletMode {
    /// Detect a pen tablet from the input devices (the default).
    #[default]
    Auto,
    /// Pen mode on, whatever the devices say.
    On,
    /// Pen mode off, whatever the devices say.
    Off,
}

/// How the document is drawn (`--renderer`, T172).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Renderer {
    /// The cached document layer, blitted moved and scaled (T24, T26).
    #[default]
    Layers,
    /// Retained chunks drawn through the camera uniform (T146, T173).
    Retained,
}

/// Which Direct3D 11 device Windows uses (`--gpu`, hidden from `--help`,
/// T192).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuMode {
    /// A hardware adapter, WARP when none works (the default).
    #[default]
    Auto,
    /// Always the WARP software rasterizer (debugging).
    Warp,
}

/// The files the end-to-end harness gives the app (`--e2e-*`, hidden from
/// `--help`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct E2eFiles {
    /// Receives the editor snapshot after each sync chord.
    pub dump: Option<PathBuf>,
    /// Receives the sync count once the frame is on screen.
    pub idle: Option<PathBuf>,
    /// Holds the text that goes on the clipboard.
    pub clipboard: Option<PathBuf>,
    /// Receives the settled frame as a binary PPM after each sync chord.
    pub frame: Option<PathBuf>,
}

/// What the command line asks for, with a value for every setting.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// What the session log says (`--log`).
    pub log: Level,
    /// MSAA samples of the cached frame (`--msaa`).
    pub msaa_samples: i32,
    /// Whether every re-render logs its time (`--frame-times`).
    pub frame_times: bool,
    /// The window backend, or the session's default when `None`
    /// (`--backend`).
    pub backend: Option<Backend>,
    /// Whether to skip the start-up check (`--skip-preflight`).
    pub skip_preflight: bool,
    /// The Direct3D 11 device on Windows (`--gpu`, hidden).
    pub gpu: GpuMode,
    /// Pen mode (`--tablet`).
    pub tablet: TabletMode,
    /// A snapshot file to start from (`--snapshot`, hidden).
    pub snapshot: Option<PathBuf>,
    /// The end-to-end harness files (hidden).
    pub e2e: E2eFiles,
    /// How the document is drawn (`--renderer`).
    pub renderer: Renderer,
    /// Whether to start from an autosave (`--recover [prev]`).
    pub launch: Launch,
    /// A Markdown file to convert to `.draw` without opening a window
    /// (`--from-md`).
    pub from_md: Option<PathBuf>,
    /// A diagnostics report to print, and one to compare it with, without
    /// opening a window (`--report A [B]`).
    pub report: Option<(PathBuf, Option<PathBuf>)>,
    /// A dump to turn into a Chrome JSON trace, and where to write it,
    /// without opening a window (`--trace-export DUMP OUT.json`).
    pub trace_export: Option<(PathBuf, PathBuf)>,
    /// The file to open (or output `.draw` path with `--from-md`).
    pub file: Option<PathBuf>,
    /// A PDF whose pages become backgrounds (T233). It is never the file
    /// that is saved to.
    pub pdf: Option<PathBuf>,
    /// A PNG image to load as the active page's background layer
    /// (`--background`, T228).
    pub background: Option<PathBuf>,
    /// Whether to start the window in a detached background process and
    /// return to the shell at once (`--detach`).
    pub detach: bool,
    /// Whether to enable the adaptive tablet touch interface (`--tablet-ui`,
    /// T231, ADR-T231-1).
    pub tablet_ui: bool,
    /// The study session to start (`--session`, `--session-document`,
    /// `--question`, `--session-picture`, ADR-T232-1).
    pub session: Option<SessionMessage>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            log: Level::Info,
            msaa_samples: DEFAULT_MSAA_SAMPLES,
            frame_times: false,
            backend: None,
            skip_preflight: false,
            gpu: GpuMode::Auto,
            tablet: TabletMode::Auto,
            snapshot: None,
            e2e: E2eFiles::default(),
            renderer: Renderer::Layers,
            launch: Launch::Normal,
            from_md: None,
            report: None,
            trace_export: None,
            file: None,
            pdf: None,
            background: None,
            detach: false,
            tablet_ui: false,
            session: None,
        }
    }
}

/// `args` without every `--detach` and `-d`: what the detached copy is
/// started with.
#[must_use]
pub fn without_detach(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    args.into_iter()
        .filter(|arg| arg != "--detach" && arg != "-d")
        .collect()
}

/// The command that starts the detached copy of `exe` with `args`: on Unix
/// `setsid --fork`, on Windows the executable with `DETACHED_PROCESS |
/// CREATE_NEW_PROCESS_GROUP`; stdin, stdout and stderr are null.
#[must_use]
pub fn detach_command(exe: &Path, args: &[OsString]) -> Command {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        let mut command = Command::new(exe);
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = Command::new("setsid");
        command.arg("--fork").arg(exe);
        command
    };
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// Starts the detached copy of this program with `args` (minus
/// `--detach`) and returns without waiting for it.
///
/// # Errors
///
/// When the executable path is unknown or the process cannot be started.
pub fn detach(args: impl IntoIterator<Item = OsString>) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let rest = without_detach(args);
    let mut command = detach_command(&exe, &rest);
    match command.spawn() {
        Ok(_child) => Ok(()),
        #[cfg(unix)]
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // No `setsid` program: run the executable in its own process group.
            use std::os::unix::process::CommandExt;
            Command::new(&exe)
                .args(&rest)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .map(|_child| ())
        }
        Err(error) => Err(error),
    }
}

/// What [`parse`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::large_enum_variant,
    reason = "built once at start-up and moved once; boxing would change every caller"
)]
pub enum Parsed {
    /// Start the app with these options.
    Run(Options),
    /// Print the help text and exit.
    Help,
    /// Print the version and exit.
    Version,
    /// A flag or value that is not valid; the message says which.
    Refused(String),
}

/// Whether `parsed` prints to the terminal, so that `main` attaches to the
/// parent console on Windows: `--help`, `--version`, refused arguments and
/// the command-line modes (`--from-md`, `--report`, `--trace-export`);
/// never the window.
#[must_use]
pub fn needs_console(parsed: &Parsed) -> bool {
    match parsed {
        Parsed::Help | Parsed::Version | Parsed::Refused(_) => true,
        Parsed::Run(options) => {
            options.from_md.is_some() || options.report.is_some() || options.trace_export.is_some()
        }
    }
}

/// Reads the arguments (without the program name). `--help` and
/// `--version` win over everything else, even a bad value.
#[must_use]
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Parsed {
    let args: Vec<OsString> = args.into_iter().collect();
    if let Some(early) = args.iter().find_map(|arg| match arg.to_str() {
        Some("--help") => Some(Parsed::Help),
        Some("--version") => Some(Parsed::Version),
        _ => None,
    }) {
        return early;
    }
    match read(&args) {
        Ok(options) => Parsed::Run(options),
        Err(message) => Parsed::Refused(message),
    }
}

/// The flags in `args`, or why one is refused.
fn read(args: &[OsString]) -> Result<Options, String> {
    let mut options = Options::default();
    // What `--recover` and the file argument read: the words that are
    // neither a flag nor a flag's value.
    let mut rest: Vec<OsString> = Vec::new();
    let mut session = SessionFlags::default();
    let mut words = args.iter().peekable();
    while let Some(arg) = words.next() {
        let text = arg.to_string_lossy();
        if text == "-d" {
            options.detach = true;
            continue;
        }
        let Some(flag) = text.strip_prefix("--").filter(|name| !name.is_empty()) else {
            if text.starts_with('-') && text.len() > 1 {
                return Err(format!("unknown option `{text}`"));
            }
            rest.push(arg.clone());
            continue;
        };
        let (name, inline) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(OsString::from(value))),
            None => (flag, None),
        };
        match name {
            "frame-times" | "skip-preflight" | "detach" | "tablet-ui" => {
                if inline.is_some() {
                    return Err(format!("`--{name}` takes no value"));
                }
                match name {
                    "frame-times" => options.frame_times = true,
                    "skip-preflight" => options.skip_preflight = true,
                    "detach" => options.detach = true,
                    _ => options.tablet_ui = true,
                }
            }
            "recover" => {
                rest.push(OsString::from("--recover"));
                let value = inline.or_else(|| {
                    words
                        .next_if(|next| !next.to_string_lossy().starts_with('-'))
                        .cloned()
                });
                rest.extend(value);
            }
            "report" => {
                let is_word = |next: &&OsString| !next.to_string_lossy().starts_with('-');
                let first = inline
                    .or_else(|| words.next_if(is_word).cloned())
                    .ok_or("`--report` needs a report file")?;
                let second = words.next_if(is_word).cloned();
                options.report = Some((PathBuf::from(first), second.map(PathBuf::from)));
            }
            "trace-export" => {
                let is_word = |next: &&OsString| !next.to_string_lossy().starts_with('-');
                let missing = "`--trace-export` needs a dump file and an output file";
                let dump = inline
                    .or_else(|| words.next_if(is_word).cloned())
                    .ok_or(missing)?;
                let output = words.next_if(is_word).cloned().ok_or(missing)?;
                options.trace_export = Some((PathBuf::from(dump), PathBuf::from(output)));
            }
            "log" | "msaa" | "backend" | "gpu" | "tablet" | "renderer" | "from-md" | "snapshot"
            | "background" | "e2e-dump" | "e2e-idle" | "e2e-clipboard" | "e2e-frame" => {
                let value = inline
                    .or_else(|| words.next().cloned())
                    .ok_or_else(|| format!("`--{name}` needs a value"))?;
                apply(&mut options, name, &value)?;
            }
            "session" | "session-document" | "question" | "session-picture" => {
                let value = inline
                    .or_else(|| words.next().cloned())
                    .ok_or_else(|| format!("`--{name}` needs a value"))?;
                session.set(name, &value)?;
            }
            _ => return Err(format!("unknown option `--{flag}`")),
        }
    }
    if options.report.is_some() && !rest.is_empty() {
        return Err("`--report` takes one or two report files and nothing else".to_owned());
    }
    if options.trace_export.is_some() && !rest.is_empty() {
        return Err(
            "`--trace-export` takes a dump file and an output file and nothing else".to_owned(),
        );
    }
    session.start(&mut options, &rest)?;
    options.launch = Launch::from_args(rest.iter().cloned());
    options.file = crate::shell::file::path_from_args(rest);
    if options.background.is_some()
        && options
            .file
            .as_deref()
            .is_some_and(crate::shell::file::is_png_path)
    {
        return Err("cannot combine `--background` with a positional PNG file".to_owned());
    }
    take_pdf(&mut options)?;
    Ok(options)
}

/// Moves a PDF named as the file to `pdf`: it is only read, so it is never
/// the file that is saved to (T233).
fn take_pdf(options: &mut Options) -> Result<(), String> {
    options.pdf = options
        .file
        .take_if(|file| options.from_md.is_none() && crate::shell::file::is_pdf_path(file));
    if options.pdf.is_none() {
        return Ok(());
    }
    let flag = if options.background.is_some() {
        "--background"
    } else if options.launch != Launch::Normal {
        "--recover"
    } else {
        return Ok(());
    };
    Err(format!("cannot combine `{flag}` with a PDF file"))
}

/// The flags that make one message of a study session (ADR-T232-1).
#[derive(Debug, Default)]
struct SessionFlags {
    id: Option<String>,
    document: Option<PathBuf>,
    reference: Option<String>,
    picture: Option<PathBuf>,
}

impl SessionFlags {
    /// Sets the flag `name` from `value`, or says why the value is not valid.
    fn set(&mut self, name: &str, value: &OsString) -> Result<(), String> {
        let text = value.to_string_lossy();
        let bad = |error: session::SessionError| format!("`--{name}`: {error}");
        match name {
            "session" => self.id = Some(session::session_id(&text).map_err(bad)?),
            "question" => self.reference = Some(session::reference(&text).map_err(bad)?),
            "session-document" => self.document = Some(PathBuf::from(value)),
            _ => self.picture = Some(PathBuf::from(value)),
        }
        Ok(())
    }

    /// Puts the message in `options`, with the tablet interface, or says why
    /// it does not go with them or with the words in `rest`.
    fn start(self, options: &mut Options, rest: &[OsString]) -> Result<(), String> {
        options.session = self.message()?;
        if options.session.is_none() {
            return Ok(());
        }
        if !rest.is_empty() || options.background.is_some() || options.snapshot.is_some() {
            return Err(
                "`--session` opens its own drawing: it takes no file, `--recover`, \
                 `--background` or `--snapshot`"
                    .to_owned(),
            );
        }
        options.tablet_ui = true;
        Ok(())
    }

    /// The message, `None` without any flag, or why the flags are not whole.
    fn message(self) -> Result<Option<SessionMessage>, String> {
        let (id, document) = match (self.id, self.document) {
            (Some(id), Some(document)) => (id, Address::File(document)),
            (None, None) if self.reference.is_none() && self.picture.is_none() => return Ok(None),
            _ => return Err("a session needs `--session` and `--session-document`".to_owned()),
        };
        let step = match (self.reference, self.picture) {
            (Some(reference), Some(picture)) => SessionStep::Question(Question {
                reference,
                document,
                picture: Address::File(picture),
                sheet: None,
            }),
            (None, None) => SessionStep::Start { document },
            _ => return Err("`--question` and `--session-picture` go together".to_owned()),
        };
        Ok(Some(SessionMessage { id, step }))
    }
}

/// Sets the option `name` from `value`, or says why the value is not valid.
fn apply(options: &mut Options, name: &str, value: &OsString) -> Result<(), String> {
    let text = value.to_string_lossy();
    let bad = |expected: &str| format!("`--{name}`: unknown value `{text}` (expected {expected})");
    match name {
        "log" => {
            options.log = Level::from_name(&text)
                .ok_or_else(|| bad("off, error, warn, info, debug or trace"))?;
        }
        "msaa" => {
            options.msaa_samples = match text.trim().to_ascii_lowercase().as_str() {
                "off" | "1" => 1,
                "2" => 2,
                "4" => 4,
                "8" => 8,
                _ => return Err(bad("off, 2, 4 or 8")),
            };
        }
        "backend" => {
            options.backend = Some(Backend::from_name(&text).ok_or_else(|| bad("wayland or x11"))?);
        }
        "gpu" => {
            options.gpu = match text.trim().to_ascii_lowercase().as_str() {
                "auto" => GpuMode::Auto,
                "warp" => GpuMode::Warp,
                _ => return Err(bad("auto or warp")),
            };
        }
        "tablet" => {
            options.tablet = match text.trim().to_ascii_lowercase().as_str() {
                "auto" => TabletMode::Auto,
                "on" => TabletMode::On,
                "off" => TabletMode::Off,
                _ => return Err(bad("auto, on or off")),
            };
        }
        "renderer" => {
            options.renderer = match text.trim().to_ascii_lowercase().as_str() {
                "layers" => Renderer::Layers,
                "retained" => Renderer::Retained,
                _ => return Err(bad("layers or retained")),
            };
        }
        "from-md" => options.from_md = Some(PathBuf::from(value)),
        "snapshot" => options.snapshot = Some(PathBuf::from(value)),
        "background" => options.background = Some(PathBuf::from(value)),
        "e2e-dump" => options.e2e.dump = Some(PathBuf::from(value)),
        "e2e-idle" => options.e2e.idle = Some(PathBuf::from(value)),
        "e2e-frame" => options.e2e.frame = Some(PathBuf::from(value)),
        _ => options.e2e.clipboard = Some(PathBuf::from(value)),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(list: &[&str]) -> Parsed {
        parse(list.iter().map(OsString::from))
    }

    #[test]
    fn renderer_flag_defaults_to_layers() {
        assert_eq!(Options::default().renderer, Renderer::Layers);
    }

    #[test]
    fn renderer_flag_takes_layers_and_retained() {
        let Parsed::Run(a) = parsed(&["--renderer", "retained"]) else {
            panic!("refused");
        };
        let Parsed::Run(b) = parsed(&["--renderer=layers"]) else {
            panic!("refused");
        };
        assert_eq!(a.renderer, Renderer::Retained);
        assert_eq!(b.renderer, Renderer::Layers);
    }

    #[test]
    fn renderer_flag_refuses_other_values() {
        assert!(matches!(parsed(&["--renderer", "gl"]), Parsed::Refused(_)));
        assert!(matches!(parsed(&["--renderer"]), Parsed::Refused(_)));
    }

    #[test]
    fn e2e_frame_flag_sets_frame_path() {
        let Parsed::Run(a) = parsed(&["--e2e-frame", "/tmp/out.ppm"]) else {
            panic!("refused");
        };
        let Parsed::Run(b) = parsed(&["--e2e-frame=/tmp/eq.ppm"]) else {
            panic!("refused");
        };
        assert_eq!(a.e2e.frame, Some(PathBuf::from("/tmp/out.ppm")));
        assert_eq!(b.e2e.frame, Some(PathBuf::from("/tmp/eq.ppm")));
    }

    /// T233 AC-2: a PDF is never the file that `Ctrl+S` writes.
    #[test]
    fn pdf_argument_is_a_document_to_choose_from() {
        assert_eq!(Options::default().pdf, None);
        for name in ["list.pdf", "dir/List 3.PDF", "a.Pdf"] {
            let Parsed::Run(options) = parsed(&["--tablet-ui", name, "--detach"]) else {
                panic!("refused {name}");
            };
            assert_eq!(options.pdf, Some(PathBuf::from(name)));
            assert_eq!(options.file, None);
        }

        for name in ["notes.draw", "sheet.png", "pdf", "list.pdf.draw"] {
            let Parsed::Run(options) = parsed(&[name]) else {
                panic!("refused {name}");
            };
            assert_eq!(options.pdf, None);
            assert_eq!(options.file, Some(PathBuf::from(name)));
        }

        // The second word of `--from-md` stays the output file.
        let Parsed::Run(options) = parsed(&["--from-md", "notes.md", "out.pdf"]) else {
            panic!("refused --from-md");
        };
        assert_eq!(options.pdf, None);
        assert_eq!(options.file, Some(PathBuf::from("out.pdf")));
    }

    #[test]
    fn pdf_argument_refuses_background_and_recover() {
        for (flag, args) in [
            (
                "--background",
                &["--background", "sheet.png", "list.pdf"][..],
            ),
            ("--background", &["list.PDF", "--background=sheet.png"]),
            ("--recover", &["list.pdf", "--recover"]),
            ("--recover", &["--recover", "prev", "list.pdf"]),
        ] {
            let Parsed::Refused(text) = parsed(args) else {
                panic!("accepted {args:?}");
            };
            assert!(text.contains(flag) && text.contains("PDF"), "{text}");
        }
    }

    #[test]
    fn options_parse_accepts_background_flag_and_equals_form() {
        assert_eq!(Options::default().background, None);

        let Parsed::Run(a) = parsed(&["--background", "sheet.png"]) else {
            panic!("refused --background");
        };
        let Parsed::Run(b) = parsed(&["--background=sheet.png", "notes.draw"]) else {
            panic!("refused --background=...");
        };

        assert_eq!(a.background, Some(PathBuf::from("sheet.png")));
        assert_eq!(a.file, None);
        assert_eq!(b.background, Some(PathBuf::from("sheet.png")));
        assert_eq!(b.file, Some(PathBuf::from("notes.draw")));
    }

    #[test]
    fn options_parse_refuses_background_without_value_or_with_png_positional() {
        let missing = parsed(&["--background"]);
        assert!(
            matches!(missing, Parsed::Refused(ref msg) if msg.contains("--background")),
            "{missing:?}"
        );
        assert!(matches!(
            parsed(&["--background", "a.png", "b.png"]),
            Parsed::Refused(_)
        ));
        assert!(matches!(
            parsed(&["--background=a.png", "B.PNG"]),
            Parsed::Refused(_)
        ));
    }

    /// T232 AC-7: the flags are the message of the study tool, with files in
    /// place of addresses.
    #[test]
    fn session_flags_parse() {
        use draw_sys::android::session::{Address, Question, SessionMessage, SessionStep};

        const START: [&str; 4] = ["--session", "list-1", "--session-document", "out/a.draw"];
        const QUESTION: [&str; 4] = ["--question", " 12 b ", "--session-picture", "out/12.png"];
        let file = |path: &str| Address::File(PathBuf::from(path));
        let with = |more: &[&str]| parsed(&[&START[..], more].concat());

        // Act, Assert: without the flags there is no session.
        assert_eq!(Options::default().session, None);

        // Act, Assert: the start alone.
        let Parsed::Run(start) = with(&[]) else {
            panic!("refused the start");
        };
        assert_eq!(
            start.session,
            Some(SessionMessage {
                id: "list-1".to_owned(),
                step: SessionStep::Start {
                    document: file("out/a.draw"),
                },
            })
        );
        assert!(start.tablet_ui);
        assert_eq!(start.file, None);

        // Act, Assert: at a question, in any order and with `=`.
        let expected = Some(SessionMessage {
            id: "list-1".to_owned(),
            step: SessionStep::Question(Question {
                reference: "12 b".to_owned(),
                document: file("out/a.draw"),
                picture: file("out/12.png"),
                sheet: None,
            }),
        });
        let equals = [
            "--session-picture=out/12.png",
            "--question=12 b",
            "--session-document=out/a.draw",
            "--session=list-1",
        ];
        for found in [with(&QUESTION), parsed(&equals)] {
            let Parsed::Run(options) = found else {
                panic!("refused the question: {found:?}");
            };
            assert_eq!(options.session, expected);
            assert!(options.tablet_ui);
        }

        // Act, Assert: a pair that is not whole, a value that is not valid, or
        // another thing to open. The message names a flag.
        for refused in [
            parsed(&START[..2]),
            parsed(&START[2..]),
            parsed(&START[..1]),
            parsed(&QUESTION),
            with(&QUESTION[..2]),
            with(&QUESTION[2..]),
            parsed(&["--session", "../a", "--session-document", "a.draw"]),
            with(&["--question", " ", "--session-picture", "a.png"]),
            with(&["notes.draw"]),
            with(&["--background", "sheet.png"]),
            with(&["--snapshot", "a.snap"]),
        ] {
            assert!(
                matches!(&refused, Parsed::Refused(why) if why.contains("--session") || why.contains("--question")),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn options_parse_accepts_tablet_ui_flag_and_refuses_value() {
        // Arrange / Act
        assert!(!Options::default().tablet_ui);

        let Parsed::Run(flag_only) = parsed(&["--tablet-ui"]) else {
            panic!("refused --tablet-ui");
        };
        let Parsed::Run(with_file) = parsed(&["--tablet-ui", "notes.draw"]) else {
            panic!("refused --tablet-ui with file");
        };
        let refused = parsed(&["--tablet-ui=true"]);

        // Assert
        assert!(flag_only.tablet_ui);
        assert_eq!(flag_only.file, None);
        assert!(with_file.tablet_ui);
        assert_eq!(with_file.file, Some(PathBuf::from("notes.draw")));
        assert!(
            matches!(refused, Parsed::Refused(ref msg) if msg.contains("--tablet-ui")),
            "{refused:?}"
        );
    }
}
