//! The drawings of a folder as a list with names, and the operations on
//! their files: rename, duplicate, delete and undo of the delete (T246,
//! ADR-T246-1). Pure of the window: tested on its own.

use std::fmt;
use std::fs::{self, File};
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::core::file::DocFile;
use crate::shell::diag::file::utc_stamp;

/// The extension of a drawing's file.
const EXTENSION: &str = "draw";

/// What a name neither starts nor ends with.
const TRIMMED: [char; 2] = [' ', '.'];

/// The folder of the files folder that holds the deleted drawings.
pub const TRASH_DIR: &str = ".trash";

/// How long a deleted drawing is kept.
pub const TRASH_KEEP: Duration = Duration::from_hours(30 * 24);

/// The most characters of a drawing's name.
pub const MAX_NAME_CHARS: usize = 80;

/// The most bytes of a drawing's name.
pub const MAX_NAME_BYTES: usize = 200;

/// How much of a file the list reads.
pub const HEAD_BYTES: u64 = 4096;

/// One drawing of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingEntry {
    /// The drawing's file.
    pub path: PathBuf,
    /// The file stem.
    pub name: String,
    /// When the file was last written.
    pub modified: SystemTime,
    /// The size of the file.
    pub bytes: u64,
    /// The number of pages, or why the file is damaged.
    pub pages: Result<usize, String>,
}

/// A deleted drawing: what [`restore`] needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trashed {
    /// Where the drawing was.
    pub from: PathBuf,
    /// Where it is in the trash.
    pub trashed: PathBuf,
}

/// Why an operation on a drawing failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawingError {
    /// Nothing is left of the typed name.
    EmptyName,
    /// Another drawing has this name.
    Taken(String),
    /// The open drawing could not be saved, and why.
    NotSaved(String),
    /// The drawing to open is missing or damaged; the message names it.
    NotOpened(String),
    /// A file operation failed; the message names the file.
    Io(String),
}

impl fmt::Display for DrawingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("Type a name"),
            Self::Taken(name) => write!(f, "There is already a drawing called {name}"),
            Self::NotSaved(why) => write!(f, "The open drawing could not be saved: {why}"),
            Self::NotOpened(message) | Self::Io(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for DrawingError {}

/// The drawings of `files_dir`, newest first.
#[must_use]
pub fn list(files_dir: &Path) -> Vec<DrawingEntry> {
    let Ok(folder) = fs::read_dir(files_dir) else {
        return Vec::new();
    };
    let mut entries: Vec<DrawingEntry> = folder
        .filter_map(|file| entry_of(file.ok()?.path()))
        .collect();
    entries.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.name.cmp(&b.name))
    });
    entries
}

/// The entry of `path`, `None` when it is not a drawing or has vanished.
fn entry_of(path: PathBuf) -> Option<DrawingEntry> {
    let hidden = path.file_name()?.as_encoded_bytes().starts_with(b".");
    let drawing = path.extension()?.eq_ignore_ascii_case(EXTENSION);
    let metadata = fs::metadata(&path).ok()?;
    if hidden || !drawing || !metadata.is_file() {
        return None;
    }
    let pages = match read_head(&path) {
        Ok(head) if head.trim().is_empty() => Ok(1),
        Ok(head) => DocFile::page_count(&head).map_err(|err| err.to_string()),
        Err(err) if err.kind() == ErrorKind::NotFound => return None,
        Err(err) => Err(err.to_string()),
    };
    Some(DrawingEntry {
        name: name_of(&path),
        modified: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        bytes: metadata.len(),
        pages,
        path,
    })
}

/// The first [`HEAD_BYTES`] of `path`, as text.
fn read_head(path: &Path) -> std::io::Result<String> {
    let mut head = Vec::new();
    File::open(path)?.take(HEAD_BYTES).read_to_end(&mut head)?;
    Ok(String::from_utf8_lossy(&head).into_owned())
}

/// The name of the drawing at `path`: its file stem.
#[must_use]
pub fn name_of(path: &Path) -> String {
    path.file_stem()
        .map_or_default(|stem| stem.to_string_lossy().into_owned())
}

/// `typed` as a name that a file can have, `None` when nothing is left.
#[must_use]
pub fn safe_name(typed: &str) -> Option<String> {
    let replaced: String = typed
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let name = cut(
        replaced.trim_matches(TRIMMED),
        MAX_NAME_CHARS,
        MAX_NAME_BYTES,
    );
    (!name.is_empty()).then(|| name.to_owned())
}

/// The start of `name` that has at most `chars` characters and `bytes`
/// bytes, without spaces or dots at its end.
fn cut(name: &str, chars: usize, bytes: usize) -> &str {
    let end = name
        .char_indices()
        .take(chars)
        .map(|(at, c)| at + c.len_utf8())
        .take_while(|&end| end <= bytes)
        .last()
        .unwrap_or(0);
    name.get(..end).unwrap_or(name).trim_end_matches(TRIMMED)
}

/// The name of a new drawing made at `unix_secs`.
#[must_use]
pub fn default_name(unix_secs: u64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    // `YYYYMMDDThhmmssZ`: the month and the day end the date.
    let stamp = utc_stamp(unix_secs);
    let date = stamp.split('T').next().unwrap_or_default();
    let number = |from_end: usize| -> usize {
        let start = date.len().saturating_sub(from_end);
        date.get(start..start + 2)
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(1)
    };
    let month = MONTHS.get(number(4).saturating_sub(1)).unwrap_or(&"Jan");
    format!("Drawing {} {month}", number(2))
}

/// The first file of `dir` that is free for `name`.
#[must_use]
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let mut number = 1_u64;
    loop {
        let suffix = numbering(number);
        let stem = cut(
            name,
            MAX_NAME_CHARS.saturating_sub(suffix.len()),
            MAX_NAME_BYTES.saturating_sub(suffix.len()),
        );
        let path = dir.join(format!("{stem}{suffix}.{EXTENSION}"));
        if !taken(&path) {
            return path;
        }
        number += 1;
    }
}

/// What tells apart the `number`th file of one name.
fn numbering(number: u64) -> String {
    if number == 1 {
        String::new()
    } else {
        format!(" ({number})")
    }
}

/// Whether something is at `path`.
pub(crate) fn taken(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Whether `dir` has an entry called exactly `file`.
fn has_entry(dir: &Path, file: &str) -> bool {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    fs::read_dir(dir).is_ok_and(|folder| folder.flatten().any(|entry| entry.file_name() == file))
}

/// The folder that holds `path`.
fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new(""))
}

/// The error of a file operation on `path`.
fn io_error(path: &Path, err: &std::io::Error) -> DrawingError {
    DrawingError::Io(format!("{}: {err}", path.display()))
}

/// Renames the drawing at `path` to `typed` and answers the new path.
///
/// # Errors
///
/// [`DrawingError::EmptyName`], [`DrawingError::Taken`] or
/// [`DrawingError::Io`].
pub fn rename(path: &Path, typed: &str) -> Result<PathBuf, DrawingError> {
    let name = safe_name(typed).ok_or(DrawingError::EmptyName)?;
    let old = name_of(path);
    if name == old {
        return Ok(path.to_owned());
    }
    let dir = folder_of(path);
    let file = format!("{name}.{EXTENSION}");
    let target = dir.join(&file);
    // A folder that ignores case finds the drawing itself at the target.
    let exists = if name.to_lowercase() == old.to_lowercase() {
        has_entry(dir, &file)
    } else {
        taken(&target)
    };
    if exists {
        return Err(DrawingError::Taken(name));
    }
    fs::rename(path, &target).map_err(|err| io_error(path, &err))?;
    Ok(target)
}

/// Copies the drawing at `path` to a free name and answers the copy.
///
/// # Errors
///
/// [`DrawingError::Io`].
pub fn duplicate(path: &Path) -> Result<PathBuf, DrawingError> {
    let copy = free_path(folder_of(path), &format!("{} copy", name_of(path)));
    // Not a `.draw` name: half a copy is never listed.
    let mut temporary = copy.clone().into_os_string();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let copied = fs::copy(path, &temporary).and_then(|_| fs::rename(&temporary, &copy));
    if let Err(err) = copied {
        let _ = fs::remove_file(&temporary);
        return Err(io_error(path, &err));
    }
    Ok(copy)
}

/// Moves the drawing at `path` to the trash.
///
/// # Errors
///
/// [`DrawingError::Io`].
pub fn delete(path: &Path, unix_secs: u64) -> Result<Trashed, DrawingError> {
    let trash = folder_of(path).join(TRASH_DIR);
    fs::create_dir_all(&trash).map_err(|err| io_error(&trash, &err))?;
    let name = name_of(path);
    let mut number = 1_u64;
    let trashed = loop {
        let suffix = numbering(number);
        let trashed = trash.join(format!("{unix_secs} {name}{suffix}.{EXTENSION}"));
        if !taken(&trashed) {
            break trashed;
        }
        number += 1;
    };
    fs::rename(path, &trashed).map_err(|err| io_error(path, &err))?;
    Ok(Trashed {
        from: path.to_owned(),
        trashed,
    })
}

/// Takes a deleted drawing out of the trash and answers where it is now.
///
/// # Errors
///
/// [`DrawingError::Io`].
pub fn restore(trashed: &Trashed) -> Result<PathBuf, DrawingError> {
    let from = &trashed.from;
    let to = if taken(from) {
        free_path(folder_of(from), &name_of(from))
    } else {
        from.clone()
    };
    fs::rename(&trashed.trashed, &to).map_err(|err| io_error(&trashed.trashed, &err))?;
    Ok(to)
}

/// Removes the drawings that were deleted more than [`TRASH_KEEP`] before
/// `unix_secs` and answers how many.
#[must_use]
pub fn empty_trash(files_dir: &Path, unix_secs: u64) -> usize {
    let Ok(trash) = fs::read_dir(files_dir.join(TRASH_DIR)) else {
        return 0;
    };
    trash
        .flatten()
        .filter(|entry| {
            let file = entry.file_name();
            let deleted = file
                .to_str()
                .and_then(|file| file.split_once(' '))
                .and_then(|(time, _)| time.parse::<u64>().ok());
            deleted.is_some_and(|at| unix_secs.saturating_sub(at) > TRASH_KEEP.as_secs())
        })
        .filter(|entry| fs::remove_file(entry.path()).is_ok())
        .count()
}

/// Copies the drawing in `file`, which another app gave to draw as `name`,
/// into `files_dir` under a free name, and gives its new path (T264). `name` is
/// not trusted: it loses its extension and goes through [`safe_name`]. What is
/// written is what was checked, so the file is read once.
///
/// # Errors
///
/// [`DrawingError::NotOpened`] when `file` is empty or no drawing, and
/// [`DrawingError::Io`] when it cannot be read or written; `files_dir` is then
/// as it was.
pub fn import(file: &Path, name: &str, files_dir: &Path) -> Result<PathBuf, DrawingError> {
    let bytes = fs::read(file).map_err(|err| DrawingError::Io(err.to_string()))?;
    let text = String::from_utf8(bytes)
        .ok()
        .filter(|text| DocFile::parse(text).is_ok())
        .ok_or_else(|| DrawingError::NotOpened("it is not a draw drawing".to_owned()))?;
    let stem = name
        .len()
        .checked_sub(EXTENSION.len() + 1)
        .and_then(|at| name.split_at_checked(at))
        .filter(|(_, end)| end.eq_ignore_ascii_case(".draw"))
        .map_or(name, |(stem, _)| stem);
    let name = safe_name(stem).unwrap_or_else(|| "Drawing".to_owned());
    let path = free_path(files_dir, &name);
    fs::create_dir_all(files_dir)
        .and_then(|()| crate::shell::file::write_atomic(&path, &text))
        .map_err(|err| DrawingError::Io(err.to_string()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const DAY: u64 = 86_400;

    /// 2026-12-22 00:00:00 UTC.
    const DEC_22: u64 = 1_797_897_600;

    /// The start of a file with three pages.
    const HEAD: &str = "draw-file 1\n[pages]\ncurrent 0\ncount 3\n";

    /// An empty files folder for one test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> io::Result<Self> {
            let root =
                std::env::temp_dir().join(format!("draw-drawings-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root)?;
            Ok(Self(root))
        }

        /// Writes `bytes` to the file called `file`.
        fn put(&self, file: &str, bytes: impl AsRef<[u8]>) -> io::Result<PathBuf> {
            let path = self.0.join(file);
            fs::write(&path, bytes)?;
            Ok(path)
        }

        /// The names in the folder, sorted.
        fn files(&self) -> io::Result<Vec<String>> {
            names_in(&self.0)
        }

        /// The names in the trash, sorted.
        fn trash(&self) -> io::Result<Vec<String>> {
            names_in(&self.0.join(TRASH_DIR))
        }
    }

    fn names_in(dir: &Path) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(dir)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        Ok(names)
    }

    /// The time `secs` seconds after the epoch.
    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn set_date(path: &Path, secs: u64) -> io::Result<()> {
        File::options()
            .write(true)
            .open(path)?
            .set_modified(at(secs))
    }

    fn date(path: &Path) -> io::Result<SystemTime> {
        fs::metadata(path)?.modified()
    }

    fn listed(folder: &Folder) -> Vec<String> {
        list(&folder.0)
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    }

    /// Checks that `name` is inside both limits.
    fn assert_fits(name: &str) {
        assert!(name.chars().count() <= MAX_NAME_CHARS, "{name}");
        assert!(name.len() <= MAX_NAME_BYTES, "{name}");
    }

    // ---- AC-1 list ----------------------------------------------------------

    #[test]
    fn list_is_newest_first() -> io::Result<()> {
        // Arrange: written in an order that is neither by name nor by date.
        let folder = Folder::new("newest")?;
        for (file, secs) in [
            ("Same B.draw", 2_000),
            ("Old.draw", 1_000),
            ("New.draw", 3_000),
            ("Same A.draw", 2_000),
        ] {
            set_date(&folder.put(file, HEAD)?, secs)?;
        }

        // Act
        let entries = list(&folder.0);

        // Assert
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["New", "Same A", "Same B", "Old"]);
        assert_eq!(
            entries[0],
            DrawingEntry {
                path: folder.0.join("New.draw"),
                name: "New".to_owned(),
                modified: at(3_000),
                bytes: HEAD.len() as u64,
                pages: Ok(3),
            }
        );
        Ok(())
    }

    #[test]
    fn list_skips_what_is_not_a_drawing() -> io::Result<()> {
        // Arrange
        let folder = Folder::new("skips")?;
        let deleted = folder.put("Deleted.draw", HEAD)?;
        delete(&deleted, 100).map_err(io::Error::other)?;
        folder.put("image.png", "png")?;
        folder.put("draw", HEAD)?;
        folder.put("Kept.draw.123.0.tmp", HEAD)?;
        folder.put(".hidden.draw", HEAD)?;
        fs::create_dir(folder.0.join("x.draw"))?;
        set_date(&folder.put("Kept.draw", HEAD)?, 2_000)?;
        set_date(&folder.put("Shouted.DRAW", HEAD)?, 1_000)?;

        // Act, Assert
        assert_eq!(listed(&folder), ["Kept", "Shouted"]);
        Ok(())
    }

    #[test]
    fn list_marks_damaged_drawings() -> io::Result<()> {
        // Arrange
        let folder = Folder::new("damaged")?;
        folder.put("Bytes.draw", [0xff, 0xfe, 0x00, 0x80])?;
        folder.put("Header.draw", "draw-snapshot 1\n[pages]\n")?;
        folder.put("Newer.draw", "draw-file 999\n[pages]\ncurrent 0\ncount 1\n")?;
        folder.put("Cut.draw", "draw-file 1\n[pages]\ncurr")?;
        folder.put("Empty.draw", "")?;
        folder.put("Spaces.draw", " \r\n\n")?;
        folder.put("Good.draw", HEAD)?;

        // Act
        let entries = list(&folder.0);

        // Assert
        assert_eq!(entries.len(), 7);
        for entry in &entries {
            match entry.name.as_str() {
                "Empty" | "Spaces" => assert_eq!(entry.pages, Ok(1), "{entry:?}"),
                "Good" => assert_eq!(entry.pages, Ok(3)),
                "Newer" => assert!(
                    entry.pages.as_ref().is_err_and(|why| why.contains("999")),
                    "{entry:?}"
                ),
                _ => assert!(
                    entry.pages.as_ref().is_err_and(|why| !why.is_empty()),
                    "{entry:?}"
                ),
            }
        }
        Ok(())
    }

    #[test]
    fn list_of_a_missing_folder_is_empty() -> io::Result<()> {
        let folder = Folder::new("missing")?;
        assert_eq!(list(&folder.0.join("gone")), Vec::new());
        assert_eq!(list(&folder.0), Vec::new());
        Ok(())
    }

    // ---- AC-2 names ---------------------------------------------------------

    #[test]
    fn names_are_safe_and_unique() -> io::Result<()> {
        // Safe.
        for (typed, safe) in [
            ("a/b\\c:d*e?f\"g<h>i|j", "a-b-c-d-e-f-g-h-i-j"),
            ("one\ntwo\tthree\u{7f}four", "one-two-three-four"),
            ("  Graph notes  ", "Graph notes"),
            (" ..hidden. . ", "hidden"),
            ("v1.2", "v1.2"),
            ("Questão é ação", "Questão é ação"),
            ("漢字 🙂", "漢字 🙂"),
            ("/", "-"),
        ] {
            assert_eq!(safe_name(typed).as_deref(), Some(safe), "{typed:?}");
        }
        for typed in ["", "   ", "...", " . . "] {
            assert_eq!(safe_name(typed), None, "{typed:?}");
        }

        // Unique, also with a dot in the name.
        let folder = Folder::new("unique")?;
        for name in ["Drawing 22 Dec", "v1.2"] {
            for file in [
                format!("{name}.draw"),
                format!("{name} (2).draw"),
                format!("{name} (3).draw"),
            ] {
                let path = free_path(&folder.0, name);
                assert_eq!(path, folder.0.join(&file));
                assert!(!path.exists(), "free_path must not create the file");
                folder.put(&file, HEAD)?;
            }
        }
        assert_eq!(name_of(&folder.0.join("v1.2 (2).draw")), "v1.2 (2)");
        Ok(())
    }

    #[test]
    fn safe_name_limits_characters_and_bytes() {
        assert_eq!((MAX_NAME_CHARS, MAX_NAME_BYTES), (80, 200));
        for (typed, safe) in [
            ("a".repeat(80), "a".repeat(80)),
            ("a".repeat(100), "a".repeat(80)),
            // Two bytes each: the characters are the limit.
            ("é".repeat(100), "é".repeat(80)),
            // Three and four bytes each: the bytes are, at a whole character.
            ("漢".repeat(100), "漢".repeat(66)),
            ("🙂".repeat(100), "🙂".repeat(50)),
            // What the cut leaves at the end goes too.
            (format!("{} bcd", "a".repeat(79)), "a".repeat(79)),
            (format!("{}. x", "漢".repeat(66)), "漢".repeat(66)),
            // Spaces at the start do not count.
            (format!("   {}", "a".repeat(80)), "a".repeat(80)),
        ] {
            assert_eq!(safe_name(&typed), Some(safe), "{typed}");
        }
    }

    #[test]
    fn default_name_has_the_day_and_month() {
        assert_eq!(default_name(DEC_22), "Drawing 22 Dec");
        assert_eq!(default_name(DEC_22 + DAY - 1), "Drawing 22 Dec");
        assert_eq!(default_name(DEC_22 + DAY), "Drawing 23 Dec");
        assert_eq!(default_name(2 * DAY), "Drawing 3 Jan");
        // 2024-02-29.
        assert_eq!(default_name(1_709_164_800), "Drawing 29 Feb");
        // The first day of every month of 1970.
        for (day, month) in [
            (0, "Jan"),
            (31, "Feb"),
            (59, "Mar"),
            (90, "Apr"),
            (120, "May"),
            (151, "Jun"),
            (181, "Jul"),
            (212, "Aug"),
            (243, "Sep"),
            (273, "Oct"),
            (304, "Nov"),
            (334, "Dec"),
        ] {
            assert_eq!(default_name(day * DAY), format!("Drawing 1 {month}"));
        }
    }

    #[test]
    fn numbered_names_stay_within_the_limit() -> io::Result<()> {
        let folder = Folder::new("numbered")?;
        for (letter, first, numbered) in [("a", 80, 76), ("漢", 66, 65)] {
            // Arrange
            let name = letter.repeat(first);

            // Act: ten drawings that all want the same long name.
            let mut names = Vec::new();
            for _ in 0..10 {
                let path = free_path(&folder.0, &name);
                assert!(!path.exists());
                fs::write(&path, HEAD)?;
                names.push(name_of(&path));
            }

            // Assert
            assert_eq!(names[0], name);
            assert_eq!(names[1], format!("{} (2)", letter.repeat(numbered)));
            assert!(names[9].ends_with(" (10)"), "{}", names[9]);
            for name in &names {
                assert_fits(name);
            }
        }
        Ok(())
    }

    // ---- AC-3 rename and duplicate ------------------------------------------

    #[test]
    fn rename_never_overwrites() -> io::Result<()> {
        // Arrange
        let folder = Folder::new("rename")?;
        let a = folder.put("A.draw", "a")?;
        let b = folder.put("B.draw", "b")?;

        // Act, Assert: a name in use, also after it is made safe.
        for typed in ["B", "  B. "] {
            assert_eq!(
                rename(&a, typed),
                Err(DrawingError::Taken("B".to_owned())),
                "{typed:?}"
            );
        }
        assert_eq!((fs::read(&a)?, fs::read(&b)?), (b"a".into(), b"b".into()));

        // Act, Assert: a free name, with a dot and a character to replace.
        let renamed = rename(&a, "v1.2/x").map_err(io::Error::other)?;
        assert_eq!(renamed, folder.0.join("v1.2-x.draw"));
        assert_eq!(fs::read(&renamed)?, b"a");
        assert_eq!(folder.files()?, ["B.draw", "v1.2-x.draw"]);

        // Act, Assert: the file is gone.
        let gone = rename(&a, "C");
        assert!(
            matches!(&gone, Err(DrawingError::Io(why)) if why.contains("A.draw")),
            "{gone:?}"
        );
        assert_eq!(folder.files()?, ["B.draw", "v1.2-x.draw"]);
        Ok(())
    }

    #[test]
    fn rename_refuses_an_empty_name() -> io::Result<()> {
        let folder = Folder::new("rename-empty")?;
        let a = folder.put("A.draw", "a")?;
        for typed in ["", "  ", " .. "] {
            assert_eq!(rename(&a, typed), Err(DrawingError::EmptyName), "{typed:?}");
        }
        assert_eq!(folder.files()?, ["A.draw"]);
        Ok(())
    }

    #[test]
    fn rename_to_the_same_name_changes_nothing() -> io::Result<()> {
        let folder = Folder::new("rename-same")?;
        let a = folder.put("A.draw", "a")?;
        for typed in ["A", " A "] {
            assert_eq!(rename(&a, typed), Ok(a.clone()), "{typed:?}");
        }
        assert_eq!(folder.files()?, ["A.draw"]);
        assert_eq!(fs::read(&a)?, b"a");
        Ok(())
    }

    #[test]
    fn rename_can_change_only_the_case() -> io::Result<()> {
        // Arrange
        let folder = Folder::new("rename-case")?;
        let lower = folder.put("graph.draw", "a")?;

        // Act
        let renamed = rename(&lower, "Graph");

        // Assert
        assert_eq!(renamed, Ok(folder.0.join("Graph.draw")));
        assert_eq!(folder.files()?, ["Graph.draw"]);
        assert_eq!(fs::read(folder.0.join("Graph.draw"))?, b"a");

        // Where the case makes another file, that file is not overwritten.
        #[cfg(target_os = "linux")]
        {
            let lower = folder.put("graph.draw", "b")?;
            assert_eq!(
                rename(&lower, "Graph"),
                Err(DrawingError::Taken("Graph".to_owned()))
            );
            assert_eq!(fs::read(folder.0.join("Graph.draw"))?, b"a");
            assert_eq!(fs::read(&lower)?, b"b");
        }
        Ok(())
    }

    #[test]
    fn duplicate_never_overwrites() -> io::Result<()> {
        // Arrange: the bytes are copied as they are, damaged or not.
        let folder = Folder::new("duplicate")?;
        let a = folder.put("A.draw", [0xff, 0x00, 0x01])?;

        // Act, Assert
        assert_eq!(duplicate(&a), Ok(folder.0.join("A copy.draw")));
        folder.put("A copy.draw", "changed")?;
        assert_eq!(duplicate(&a), Ok(folder.0.join("A copy (2).draw")));

        // Assert: nothing else is left in the folder.
        assert_eq!(
            folder.files()?,
            ["A copy (2).draw", "A copy.draw", "A.draw"]
        );
        assert_eq!(fs::read(folder.0.join("A copy.draw"))?, b"changed");
        for file in ["A.draw", "A copy (2).draw"] {
            assert_eq!(fs::read(folder.0.join(file))?, [0xff, 0x00, 0x01]);
        }

        // Act, Assert: a name with no room for ` copy`.
        let long = folder.put(&format!("{}.draw", "a".repeat(80)), "long")?;
        let copy = duplicate(&long).map_err(io::Error::other)?;
        assert_ne!(copy, long);
        assert_fits(&name_of(&copy));
        assert_eq!(
            (fs::read(&long)?, fs::read(&copy)?),
            (b"long".into(), b"long".into())
        );

        // Act, Assert: the file is gone, and no part of a copy is left.
        let before = folder.files()?;
        let gone = duplicate(&folder.0.join("Gone.draw"));
        assert!(
            matches!(&gone, Err(DrawingError::Io(why)) if why.contains("Gone")),
            "{gone:?}"
        );
        assert_eq!(folder.files()?, before);
        Ok(())
    }

    #[test]
    fn errors_say_what_happened() {
        for (error, line) in [
            (DrawingError::EmptyName, "Type a name"),
            (
                DrawingError::Taken("B".to_owned()),
                "There is already a drawing called B",
            ),
            (
                DrawingError::NotSaved("disk full".to_owned()),
                "The open drawing could not be saved: disk full",
            ),
            (
                DrawingError::NotOpened("b.draw not opened".to_owned()),
                "b.draw not opened",
            ),
            (DrawingError::Io("a.draw: gone".to_owned()), "a.draw: gone"),
        ] {
            assert_eq!(error.to_string(), line);
        }
    }

    // ---- drawings of other apps (T264) --------------------------------------

    /// T264 AC-4.
    #[test]
    fn import_takes_a_free_safe_name() -> io::Result<()> {
        // Arrange: the copy is outside the files folder, which has a Graph.
        let (cache, folder) = (Folder::new("import-from")?, Folder::new("import-to")?);
        let text = crate::core::editor::Editor::new().file().to_text();
        let copy = cache.put("7", &text)?;
        folder.put("Graph.draw", "mine")?;

        // Act, Assert: the name of the file without its extension, made free.
        let free = free_path(&folder.0, "Graph");
        assert_eq!(import(&copy, "Graph.draw", &folder.0), Ok(free.clone()));
        assert_eq!(fs::read_to_string(&free)?, text);
        assert_eq!(fs::read_to_string(folder.0.join("Graph.draw"))?, "mine");
        assert_eq!(
            import(&copy, "Tree", &folder.0),
            Ok(folder.0.join("Tree.draw"))
        );

        // Act, Assert: no name leads out of the folder, and none is needed.
        for name in ["../../evil.draw", "/etc/evil.draw", "a\\b\n.draw", "", ".."] {
            let before = folder.files()?.len();
            let path = import(&copy, name, &folder.0).map_err(io::Error::other)?;
            assert_eq!(path.parent(), Some(folder.0.as_path()), "{name:?}");
            assert_eq!(path.extension(), Some("draw".as_ref()), "{name:?}");
            assert_eq!(fs::read_to_string(&path)?, text, "{name:?}");
            assert_eq!(folder.files()?.len(), before + 1, "{name:?}");
        }
        Ok(())
    }

    /// T264 AC-4.
    #[test]
    fn import_refuses_what_is_no_drawing() -> io::Result<()> {
        let (cache, folder) = (Folder::new("refuse-from")?, Folder::new("refuse-to")?);
        for bytes in [
            b"".as_slice(),
            b"hello",
            b"\xff\xfe\0\x01",
            b"draw-file 1\n[pages]\ncurrent x\n",
        ] {
            // Act
            let copy = cache.put("7", bytes)?;
            let refused = import(&copy, "Graph.draw", &folder.0);

            // Assert
            let reason = refused.map_err(|error| error.to_string());
            assert_eq!(reason, Err("it is not a draw drawing".to_owned()));
            assert!(folder.files()?.is_empty(), "{bytes:?}");
        }

        // Act, Assert: a copy that is gone.
        assert!(import(&cache.0.join("gone"), "Graph.draw", &folder.0).is_err());
        assert_eq!(folder.files()?, [] as [String; 0]);
        Ok(())
    }

    // ---- AC-4 delete --------------------------------------------------------

    #[test]
    fn delete_can_be_undone() -> io::Result<()> {
        // Arrange
        let folder = Folder::new("delete")?;
        let a = folder.put("A v1.2.draw", "a")?;
        set_date(&a, 5_000)?;

        // Act
        let trashed = delete(&a, DEC_22).map_err(io::Error::other)?;

        // Assert
        let file = format!("{DEC_22} A v1.2.draw");
        assert_eq!(
            trashed,
            Trashed {
                from: a.clone(),
                trashed: folder.0.join(TRASH_DIR).join(&file),
            }
        );
        assert_eq!(folder.files()?, [TRASH_DIR]);
        assert_eq!(folder.trash()?, [file]);
        assert_eq!(listed(&folder), Vec::<String>::new());

        // Act
        let restored = restore(&trashed);

        // Assert: the same path, bytes and date.
        assert_eq!(restored, Ok(a.clone()));
        assert_eq!(fs::read(&a)?, b"a");
        assert_eq!(date(&a)?, at(5_000));
        assert_eq!(folder.trash()?, Vec::<String>::new());

        // Act, Assert: what is not there can be neither restored nor deleted.
        let again = restore(&trashed);
        assert!(
            matches!(&again, Err(DrawingError::Io(why)) if why.contains("A v1.2")),
            "{again:?}"
        );
        assert_eq!(fs::read(&a)?, b"a");
        let gone = delete(&folder.0.join("Gone.draw"), DEC_22);
        assert!(
            matches!(&gone, Err(DrawingError::Io(why)) if why.contains("Gone")),
            "{gone:?}"
        );
        Ok(())
    }

    #[test]
    fn restore_never_overwrites() -> io::Result<()> {
        // Arrange: another drawing took the name.
        let folder = Folder::new("restore")?;
        let a = folder.put("A.draw", "old")?;
        let trashed = delete(&a, 100).map_err(io::Error::other)?;
        folder.put("A.draw", "new")?;

        // Act
        let restored = restore(&trashed);

        // Assert
        let second = folder.0.join("A (2).draw");
        assert_eq!(restored, Ok(second.clone()));
        assert_eq!(
            (fs::read(&a)?, fs::read(&second)?),
            (b"new".into(), b"old".into())
        );
        assert_eq!(folder.trash()?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn two_deleted_drawings_with_one_name_are_both_kept() -> io::Result<()> {
        // Arrange, Act: deleted in the same second.
        let folder = Folder::new("same-name")?;
        let a = folder.put("A.draw", "first")?;
        let first = delete(&a, 100).map_err(io::Error::other)?;
        folder.put("A.draw", "second")?;
        let second = delete(&a, 100).map_err(io::Error::other)?;

        // Assert
        assert_ne!(first.trashed, second.trashed);
        assert_eq!((&first.from, &second.from), (&a, &a));
        assert_eq!(fs::read(&first.trashed)?, b"first");
        assert_eq!(fs::read(&second.trashed)?, b"second");

        // The time is at the start of both names, so both are emptied later.
        for file in folder.trash()? {
            assert!(file.starts_with("100 "), "{file}");
        }
        assert_eq!(restore(&second), Ok(a.clone()));
        assert_eq!(fs::read(&a)?, b"second");
        Ok(())
    }

    #[test]
    fn empty_trash_removes_only_old_files() -> io::Result<()> {
        // Arrange: no trash yet.
        assert_eq!(TRASH_KEEP, Duration::from_secs(30 * DAY));
        let folder = Folder::new("empty-trash")?;
        assert_eq!(empty_trash(&folder.0, DEC_22), 0);
        assert_eq!(empty_trash(&folder.0.join("gone"), DEC_22), 0);
        assert_eq!(folder.files()?, Vec::<String>::new());

        // Arrange: the date of the last edit says the opposite of the delete.
        let limit = DEC_22 - 30 * DAY;
        for (name, edited, deleted) in [
            ("Older", DEC_22, limit - 1),
            ("Oldest", DEC_22, 100),
            ("Limit", 100, limit),
            ("Today", 100, DEC_22),
            ("Future", 100, DEC_22 + DAY),
        ] {
            let path = folder.put(&format!("{name}.draw"), HEAD)?;
            set_date(&path, edited)?;
            delete(&path, deleted).map_err(io::Error::other)?;
        }
        let trash = folder.0.join(TRASH_DIR);
        fs::write(trash.join("notes.draw"), HEAD)?;
        fs::write(trash.join("Copy 100.draw"), HEAD)?;
        set_date(&trash.join("notes.draw"), 100)?;
        folder.put("100 Open.draw", HEAD)?;

        // Act
        let removed = empty_trash(&folder.0, DEC_22);

        // Assert
        assert_eq!(removed, 2);
        let mut kept = vec![
            format!("{limit} Limit.draw"),
            format!("{DEC_22} Today.draw"),
            format!("{} Future.draw", DEC_22 + DAY),
            "notes.draw".to_owned(),
            "Copy 100.draw".to_owned(),
        ];
        kept.sort();
        assert_eq!(folder.trash()?, kept);
        assert_eq!(folder.files()?, [TRASH_DIR, "100 Open.draw"]);
        assert_eq!(empty_trash(&folder.0, DEC_22), 0);
        Ok(())
    }

    // ---- AC-6 number of pages -----------------------------------------------

    #[test]
    fn page_count_is_read_from_the_head() -> io::Result<()> {
        // Arrange: only the head of the file is good.
        let folder = Folder::new("pages")?;
        let mut bytes = HEAD.as_bytes().to_vec();
        bytes.resize(HEAD.len() + 3 * 4096, 0xff);
        folder.put("Large.draw", &bytes)?;

        // Act
        let entries = list(&folder.0);

        // Assert
        assert_eq!(HEAD_BYTES, 4096);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].pages, Ok(3));
        assert_eq!(entries[0].bytes, bytes.len() as u64);
        Ok(())
    }
}
