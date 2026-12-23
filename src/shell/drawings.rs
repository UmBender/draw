//! The drawings of a folder as a list with names, and the operations on
//! their files: rename, duplicate, delete and undo of the delete (T246,
//! ADR-T246-1). Pure of the window: tested on its own.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The folder of the files folder that holds the deleted drawings.
pub const TRASH_DIR: &str = ".trash";

/// How long a deleted drawing is kept.
pub const TRASH_KEEP: Duration = Duration::from_secs(30 * 86_400);

/// The most characters of a drawing's name.
pub const MAX_NAME_CHARS: usize = 80;

/// The most bytes of a drawing's name.
pub const MAX_NAME_BYTES: usize = 200;

/// How much of a file the list reads.
pub const HEAD_BYTES: u64 = 4096;

/// One drawing of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingEntry {
    pub path: PathBuf,
    pub name: String,
    pub modified: SystemTime,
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
        todo!("show {self:?} with a width of {:?}", f.width())
    }
}

impl std::error::Error for DrawingError {}

/// The drawings of `files_dir`, newest first.
#[must_use]
pub fn list(files_dir: &Path) -> Vec<DrawingEntry> {
    todo!("list {}", files_dir.display())
}

/// The name of the drawing at `path`: its file stem.
#[must_use]
pub fn name_of(path: &Path) -> String {
    todo!("name {}", path.display())
}

/// `typed` as a name that a file can have, `None` when nothing is left.
#[must_use]
pub fn safe_name(typed: &str) -> Option<String> {
    todo!("make {typed} safe")
}

/// The name of a new drawing made at `unix_secs`.
#[must_use]
pub fn default_name(unix_secs: u64) -> String {
    todo!("name the day of {unix_secs}")
}

/// The first file of `dir` that is free for `name`.
#[must_use]
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    todo!("find {name} in {}", dir.display())
}

/// Renames the drawing at `path` to `typed` and answers the new path.
///
/// # Errors
///
/// [`DrawingError::EmptyName`], [`DrawingError::Taken`] or
/// [`DrawingError::Io`].
pub fn rename(path: &Path, typed: &str) -> Result<PathBuf, DrawingError> {
    todo!("rename {} to {typed}", path.display())
}

/// Copies the drawing at `path` to a free name and answers the copy.
///
/// # Errors
///
/// [`DrawingError::Io`].
pub fn duplicate(path: &Path) -> Result<PathBuf, DrawingError> {
    todo!("duplicate {}", path.display())
}

/// Moves the drawing at `path` to the trash.
///
/// # Errors
///
/// [`DrawingError::Io`].
pub fn delete(path: &Path, unix_secs: u64) -> Result<Trashed, DrawingError> {
    todo!("delete {} at {unix_secs}", path.display())
}

/// Takes a deleted drawing out of the trash and answers where it is now.
///
/// # Errors
///
/// [`DrawingError::Io`].
pub fn restore(trashed: &Trashed) -> Result<PathBuf, DrawingError> {
    todo!("restore {}", trashed.from.display())
}

/// Removes the drawings that were deleted more than [`TRASH_KEEP`] before
/// `unix_secs` and answers how many.
pub fn empty_trash(files_dir: &Path, unix_secs: u64) -> usize {
    todo!("empty {} at {unix_secs}", files_dir.display())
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
