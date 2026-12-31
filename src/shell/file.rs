//! Opening and saving the `.draw` file: the path, the atomic write and the
//! log lines (T108, ADR-T108-1). Pure of the window: tested on its own.

use std::ffi::OsString;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::background::BackgroundImage;
use crate::core::file::DocFile;
use crate::shell::diag::{self, Level};

/// Numbers the temporary files, so two quick saves never share one.
static CALLS: AtomicU64 = AtomicU64::new(0);

/// What opening the command-line file gave.
#[derive(Debug)]
pub enum Opened {
    /// The file loaded.
    Loaded(Box<DocFile>),
    /// There is no such file: start empty, the first save creates it.
    Missing,
    /// The file exists, is valid UTF-8 and has only whitespace (or no
    /// bytes): start empty, the first save writes the drawing over it
    /// (ADR-T216-1).
    Empty,
    /// The file exists but cannot be read or is damaged or newer; the
    /// message names the file. It is never overwritten.
    Refused(String),
}

/// The `.draw` file named on the command line: the first argument that is
/// not an option and not the value of `--recover`.
#[must_use]
pub fn path_from_args(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--recover" {
            // Its value, `prev` or an unknown word, is not a file.
            args.next();
        } else if !arg.to_string_lossy().starts_with("--") {
            return Some(PathBuf::from(arg));
        }
    }
    None
}

/// `draw-<UTC date>-<time>.draw` in `home`, with `-<attempt>` before the
/// extension unless `attempt` is 0.
#[must_use]
pub fn default_path(home: &Path, unix_secs: u64, attempt: u32) -> PathBuf {
    // `20261109T143005Z` to `20261109-143005`.
    let stamp = diag::file::utc_stamp(unix_secs)
        .trim_end_matches('Z')
        .replacen('T', "-", 1);
    if attempt == 0 {
        home.join(format!("draw-{stamp}.draw"))
    } else {
        home.join(format!("draw-{stamp}-{attempt}.draw"))
    }
}

/// Writes `text` to a temporary file next to `path` and renames it over
/// `path`, so a reader never sees half a file.
///
/// # Errors
///
/// The I/O error of the first step that failed; the temporary file is
/// removed.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let mut name = path.file_name().map_or_default(OsString::from);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    name.push(format!(".{}.{call}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    let written = std::fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let done = written.and_then(|()| std::fs::rename(&temporary, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    done
}

/// Reads and parses `path`.
#[must_use]
pub fn open(path: &Path) -> Opened {
    let text = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return Opened::Missing,
        Err(err) => return Opened::Refused(format!("{} not opened: {err}", path.display())),
    };
    let Ok(text) = String::from_utf8(text) else {
        return Opened::Refused(format!("{} not opened: not text", path.display()));
    };
    if text.trim().is_empty() {
        return Opened::Empty;
    }
    match DocFile::parse(&text) {
        Ok(file) => Opened::Loaded(Box::new(file)),
        Err(err) => Opened::Refused(format!("{} not opened: {err}", path.display())),
    }
}

/// Whether `path` can be opened and later saved, without writing anything:
/// an error when [`open`] refuses it, or when it is missing and its folder
/// does not exist (the save would fail). A bare name lives in the current
/// folder.
///
/// # Errors
///
/// The message to print for the user, naming the file.
pub fn check(path: &Path) -> Result<(), String> {
    match open(path) {
        Opened::Refused(message) => Err(message),
        Opened::Missing => missing_folder(path).map_or(Ok(()), Err),
        Opened::Loaded(_) | Opened::Empty => Ok(()),
    }
}

/// The message when the folder that should hold the missing `path` does
/// not exist.
#[must_use]
pub fn missing_folder(path: &Path) -> Option<String> {
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())?;
    (!folder.is_dir()).then(|| {
        format!(
            "{} not saved yet: the folder {} does not exist",
            path.display(),
            folder.display()
        )
    })
}

/// The file `Ctrl+S` writes to after opening `arg` gave `opened`: the
/// argument, unless it was refused (a damaged file is never overwritten).
#[must_use]
pub fn save_target(opened: &Opened, arg: Option<PathBuf>) -> Option<PathBuf> {
    if arg.as_deref().is_some_and(is_png_path) {
        return None;
    }
    match opened {
        Opened::Refused(_) => None,
        Opened::Loaded(_) | Opened::Missing | Opened::Empty => arg,
    }
}

/// The log level and line for the outcome of a save.
#[must_use]
pub fn save_log_line(result: &Result<PathBuf, String>) -> (Level, String) {
    match result {
        Ok(path) => (Level::Info, format!("drawing saved to {}", path.display())),
        Err(err) => (Level::Error, format!("drawing not saved: {err}")),
    }
}

/// Whether `path` has a `.png` extension (case-insensitive, T228).
#[must_use]
pub fn is_png_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

/// Whether `path` has the extension of a PDF, in any case.
#[must_use]
pub fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

/// Whether the PDF `path` can be opened (T233).
///
/// # Errors
/// The line to tell the person: this build has no `pdf` feature, or the file
/// cannot be opened for reading.
pub fn check_pdf(path: &Path) -> Result<(), String> {
    let problem = if cfg!(feature = "pdf") {
        match std::fs::File::open(path) {
            Ok(_) => return Ok(()),
            Err(err) => err.to_string(),
        }
    } else {
        "this build of draw cannot open PDF files".to_owned()
    };
    Err(format!("{} not opened: {problem}", path.display()))
}

/// Reads and decodes `path` as a locked [`BackgroundImage`] at world origin
/// `(0, 0)` and scale `1.0` (T228, ADR-T228-1).
///
/// # Errors
///
/// A user-facing message naming `path` when the file cannot be read or is not
/// a valid supported PNG.
pub fn open_background(path: &Path) -> Result<BackgroundImage, String> {
    let bytes =
        std::fs::read(path).map_err(|err| format!("{} not opened: {err}", path.display()))?;
    BackgroundImage::from_png(bytes, crate::core::geom::Vec2::ZERO, 1.0)
        .map_err(|err| format!("{} not opened: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    /// A fresh, empty directory of this test run.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("draw-file-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
        dir
    }

    const GOOD: &str = "draw-file 1\n[pages]\ncurrent 0\ncount 0\n";

    #[test]
    fn path_from_args_takes_the_first_plain_argument() {
        assert_eq!(path_from_args(args(&["a.draw"])), Some("a.draw".into()));
        assert_eq!(
            path_from_args(args(&["--recover", "a.draw"])),
            None,
            "the value of --recover is not a file"
        );
        assert_eq!(
            path_from_args(args(&["--recover", "prev", "a.draw"])),
            Some("a.draw".into())
        );
        assert_eq!(
            path_from_args(args(&["--other", "a.draw"])),
            Some("a.draw".into())
        );
        assert_eq!(path_from_args(args(&[])), None);
        assert_eq!(path_from_args(args(&["--recover"])), None);
    }

    #[test]
    fn default_path_is_draw_stamp_dot_draw_in_home() {
        let path = default_path(Path::new("/h"), 0, 0);
        assert_eq!(path, PathBuf::from("/h/draw-19700101-000000.draw"));
        assert_eq!(
            default_path(Path::new("/h"), 0, 2),
            PathBuf::from("/h/draw-19700101-000000-2.draw")
        );
    }

    #[test]
    fn write_atomic_creates_then_replaces_and_leaves_no_temporary() {
        let dir = temp_dir("atomic");
        let path = dir.join("a.draw");

        write_atomic(&path, "one").unwrap_or_else(|err| panic!("{err}"));
        write_atomic(&path, "two").unwrap_or_else(|err| panic!("{err}"));

        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), Some("two"));
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap_or_else(|err| panic!("{err}"))
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names, vec![OsString::from("a.draw")]);
    }

    #[test]
    fn write_atomic_into_a_missing_directory_is_an_error() {
        let dir = temp_dir("nodir");
        assert!(write_atomic(&dir.join("no/such/a.draw"), "x").is_err());
    }

    #[test]
    fn open_of_a_missing_file_is_missing() {
        let dir = temp_dir("missing");
        assert!(matches!(open(&dir.join("x.draw")), Opened::Missing));
    }

    #[test]
    fn open_of_a_good_file_loads_it() {
        let dir = temp_dir("good");
        let path = dir.join("x.draw");
        std::fs::write(&path, GOOD).unwrap_or_else(|err| panic!("{err}"));
        assert!(matches!(open(&path), Opened::Loaded(_)));
    }

    #[test]
    fn open_of_a_truncated_newer_or_binary_file_is_refused_and_untouched() {
        let dir = temp_dir("bad");
        let newer = format!("draw-file {}\n", crate::core::file::VERSION + 1);
        let cases: [(&str, &[u8]); 3] = [
            ("cut.draw", &GOOD.as_bytes()[..20]),
            ("new.draw", newer.as_bytes()),
            ("bin.draw", &[0xff, 0xfe, 0x00, 0x01]),
        ];
        for (name, bytes) in cases {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap_or_else(|err| panic!("{err}"));

            let opened = open(&path);

            match opened {
                Opened::Refused(message) => assert!(message.contains(name), "{message}"),
                _ => panic!("{name} should be refused"),
            }
            assert_eq!(std::fs::read(&path).ok().as_deref(), Some(bytes));
        }
    }

    #[test]
    fn save_target_is_the_argument_unless_it_was_refused() {
        let arg = Some(PathBuf::from("a.draw"));
        let loaded = DocFile::parse(GOOD).unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(save_target(&Opened::Missing, arg.clone()), arg);
        assert_eq!(save_target(&Opened::Empty, arg.clone()), arg);
        assert_eq!(
            save_target(&Opened::Loaded(Box::new(loaded)), arg.clone()),
            arg
        );
        assert_eq!(save_target(&Opened::Refused(String::new()), arg), None);
        assert_eq!(save_target(&Opened::Missing, None), None);
        assert_eq!(save_target(&Opened::Empty, None), None);
    }

    #[test]
    fn open_of_an_empty_or_blank_file_is_empty() {
        let dir = temp_dir("empty");
        let cases: [(&str, &[u8]); 3] = [
            ("zero.draw", b""),
            ("blank.draw", b" \n\t\r\n  "),
            ("newline.draw", b"\n"),
        ];
        for (name, bytes) in cases {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap_or_else(|err| panic!("{err}"));

            let opened = open(&path);

            assert!(matches!(opened, Opened::Empty), "{name}: {opened:?}");
            assert_eq!(
                std::fs::read(&path).ok().as_deref(),
                Some(bytes),
                "{name} must not change"
            );
        }
    }

    #[test]
    fn open_of_a_missing_file_creates_nothing() {
        let dir = temp_dir("nothing");
        let path = dir.join("x.draw");

        let opened = open(&path);

        assert!(matches!(opened, Opened::Missing));
        assert!(!path.exists());
        let count = std::fs::read_dir(&dir).map_or(usize::MAX, Iterator::count);
        assert_eq!(count, 0, "the folder must stay empty");
    }

    #[test]
    fn first_save_creates_the_missing_file() {
        let dir = temp_dir("first-save");
        let path = dir.join("x.draw");
        let opened = open(&path);
        let target = save_target(&opened, Some(path.clone()));

        write_atomic(target.as_deref().unwrap_or(&dir), GOOD).unwrap_or_else(|err| panic!("{err}"));

        assert_eq!(target, Some(path.clone()));
        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), Some(GOOD));
        assert!(matches!(open(&path), Opened::Loaded(_)));
    }

    #[test]
    fn check_accepts_good_empty_and_missing_files() {
        let dir = temp_dir("check-ok");
        let good = dir.join("good.draw");
        let empty = dir.join("empty.draw");
        std::fs::write(&good, GOOD).unwrap_or_else(|err| panic!("{err}"));
        std::fs::write(&empty, "").unwrap_or_else(|err| panic!("{err}"));

        assert_eq!(check(&good), Ok(()));
        assert_eq!(check(&empty), Ok(()));
        assert_eq!(check(&dir.join("new.draw")), Ok(()));
        assert_eq!(
            check(Path::new("draw-check-bare-name-that-does-not-exist.draw")),
            Ok(()),
            "a bare name has the current folder as its parent"
        );
        assert!(!dir.join("new.draw").exists(), "check writes nothing");
    }

    #[test]
    fn check_refuses_a_damaged_file_and_a_missing_folder() {
        let dir = temp_dir("check-bad");
        let cut = dir.join("cut.draw");
        std::fs::write(&cut, &GOOD.as_bytes()[..20]).unwrap_or_else(|err| panic!("{err}"));
        let orphan = dir.join("no/such/x.draw");

        let damaged = check(&cut);
        let folder = check(&orphan);

        let damaged = damaged.err().unwrap_or_default();
        assert!(damaged.contains("cut.draw"), "{damaged}");
        let folder = folder.err().unwrap_or_default();
        assert!(folder.contains("x.draw"), "{folder}");
        assert!(!dir.join("no").exists(), "check creates no folder");
    }

    #[test]
    fn save_line_names_the_file() {
        let (level, line) = save_log_line(&Ok(PathBuf::from("/h/a.draw")));
        assert_eq!(level, Level::Info);
        assert!(line.contains("/h/a.draw"), "{line}");
        let (level, line) = save_log_line(&Err("disk full".to_owned()));
        assert_eq!(level, Level::Error);
        assert!(line.contains("disk full"), "{line}");
    }

    fn write_test_png(path: &Path, width: u32, height: u32) {
        let pixels = vec![128u8; (width * height * 4) as usize];
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .unwrap_or_else(|err| panic!("png header: {err}"));
            writer
                .write_image_data(&pixels)
                .unwrap_or_else(|err| panic!("png data: {err}"));
            writer
                .finish()
                .unwrap_or_else(|err| panic!("png finish: {err}"));
        }
        std::fs::write(path, bytes).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    }

    #[test]
    fn open_png_argument_loads_background_and_leaves_save_target_none() {
        // Arrange
        let dir = temp_dir("png-ok");
        let path = dir.join("worksheet.PNG");
        write_test_png(&path, 3, 2);

        // Act / Assert: extension matching is case-insensitive
        assert!(is_png_path(&path));
        assert!(is_png_path(Path::new("scan.png")));
        assert!(!is_png_path(Path::new("notes.draw")));
        assert!(!is_png_path(Path::new("noext")));

        let bg = open_background(&path).unwrap_or_else(|err| panic!("open_background: {err}"));
        assert_eq!(bg.width(), 3);
        assert_eq!(bg.height(), 2);
        assert!(bg.is_locked());

        // Ctrl+S must never target the source PNG
        assert_eq!(save_target(&Opened::Missing, Some(path)), None);
    }

    /// T233 AC-2: a default build says that it cannot open a PDF.
    #[cfg(not(feature = "pdf"))]
    #[test]
    fn pdf_without_the_feature_is_refused() {
        assert!(is_pdf_path(Path::new("dir/List 3.PDF")));
        assert!(!is_pdf_path(Path::new("list.pdf.draw")));
        assert!(!is_pdf_path(Path::new("pdf")));

        let path = temp_dir("pdf-off").join("list.pdf");
        std::fs::write(&path, b"%PDF-1.4\n").unwrap_or_else(|err| panic!("{err}"));
        let expected = format!(
            "{} not opened: this build of draw cannot open PDF files",
            path.display()
        );
        assert_eq!(check_pdf(&path), Err(expected));
    }

    /// T233 AC-2: with the feature, only a file that cannot be read is refused.
    #[cfg(feature = "pdf")]
    #[test]
    fn pdf_with_the_feature_is_checked() {
        assert!(is_pdf_path(Path::new("dir/List 3.PDF")));
        assert!(!is_pdf_path(Path::new("list.pdf.draw")));

        let dir = temp_dir("pdf-on");
        let path = dir.join("list.pdf");
        std::fs::write(&path, b"%PDF-1.4\n").unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(check_pdf(&path), Ok(()));

        let missing = dir.join("missing.pdf");
        let text = check_pdf(&missing).err().unwrap_or_default();
        let start = format!("{} not opened: ", missing.display());
        assert!(text.starts_with(&start), "{text}");
        assert!(!missing.exists());
    }

    #[test]
    fn open_png_argument_refuses_missing_or_corrupt_png() {
        // Arrange
        let dir = temp_dir("png-bad");
        let missing = dir.join("nope.png");
        let corrupt = dir.join("bad.png");
        std::fs::write(&corrupt, b"not a valid png")
            .unwrap_or_else(|err| panic!("{}: {err}", corrupt.display()));

        // Act / Assert
        let missing_err = open_background(&missing).err().unwrap_or_default();
        assert!(missing_err.contains("nope.png"), "{missing_err}");

        let corrupt_err = open_background(&corrupt).err().unwrap_or_default();
        assert!(corrupt_err.contains("bad.png"), "{corrupt_err}");
    }
}
