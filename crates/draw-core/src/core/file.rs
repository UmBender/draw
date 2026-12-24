//! The document file `Ctrl+S` writes and `draw file.draw` reads (T108,
//! ADR-T108-1).
//!
//! Unlike a [`crate::core::snapshot::Snapshot`] it holds the document only:
//! every page's shapes, locks and view. Every later build reads every
//! version from 1 up; `tests/files/v1.draw` must keep loading.

use std::fmt::Write as _;

use crate::core::editor::{Editor, PAGE_COUNT};
use crate::core::snapshot::{Reader, SnapshotError, Writer};

/// First word of the first line of a document file.
pub const HEADER: &str = "draw-file";

/// The version this build writes and the newest it reads.
pub const VERSION: u32 = 1;

/// A validated document file: what [`Editor::file`] captures and
/// [`DocFile::parse`] accepts. Applying it cannot fail.
#[derive(Debug, Clone, PartialEq)]
pub struct DocFile(pub(crate) Editor);

impl DocFile {
    /// The number of pages that the start of a document file gives. `head`
    /// may end anywhere after the `count` line.
    ///
    /// # Errors
    ///
    /// A [`SnapshotError`], as [`DocFile::parse`] gives for the same lines.
    pub fn page_count(head: &str) -> Result<usize, SnapshotError> {
        let mut r = Reader::new(head);
        read_header(&mut r)?;
        r.section("pages")?;
        let mut t = r.record("current")?;
        let current: usize = t.number("current page")?;
        t.end()?;
        if current >= PAGE_COUNT {
            return Err(t.error(format!("page {current} out of range")));
        }
        let mut t = r.record("count")?;
        let count: usize = t.number("page count")?;
        t.end()?;
        if count > PAGE_COUNT {
            return Err(t.error(format!("{count} pages")));
        }
        Ok(count.max(1))
    }

    /// The canonical text of this file.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut w = Writer::default();
        w.out.push_str(HEADER);
        let _ = writeln!(w.out, " {VERSION}");
        self.0.write_file(&mut w);
        w.out
    }

    /// Reads a document file from `text`.
    ///
    /// # Errors
    ///
    /// A [`SnapshotError`] naming the first bad line: wrong header, a
    /// version this build does not read (older than 1 or newer than
    /// [`VERSION`]), a truncated or malformed file, or a page that breaks
    /// an invariant.
    pub fn parse(text: &str) -> Result<Self, SnapshotError> {
        let mut r = Reader::new(text);
        let version = read_header(&mut r)?;
        let editor = Editor::read_file(&mut r, version)?;
        r.finish()?;
        Ok(Self(editor))
    }
}

/// Reads the first line and answers its version, one this build reads.
fn read_header(r: &mut Reader<'_>) -> Result<u32, SnapshotError> {
    let mut header = r.record(HEADER)?;
    let version: u32 = header.number("version")?;
    if !(1..=VERSION).contains(&version) {
        return Err(header.error(format!(
            "unsupported file version {version} (this build reads up to version {VERSION})"
        )));
    }
    header.end()?;
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::editor::PAGE_COUNT;

    // ---- T246 AC-6 number of pages ------------------------------------------

    #[test]
    fn page_count_is_read_from_the_head() {
        for (head, pages) in [
            // Cut right after the `count` line.
            ("draw-file 1\n[pages]\ncurrent 2\ncount 2\n", 2),
            // Cut inside a later line.
            ("draw-file 1\n[pages]\ncurrent 0\ncount 1\n[page]\nind", 1),
            // Nothing after `count` is looked at.
            ("draw-file 1\n[pages]\ncurrent 0\ncount 3\n\u{fffd}\"\n", 3),
            ("draw-file 1\r\n[pages]\r\ncurrent 0\r\ncount 2\r\n", 2),
            // A drawing has at least one page.
            ("draw-file 1\n[pages]\ncurrent 0\ncount 0\n", 1),
        ] {
            assert_eq!(DocFile::page_count(head), Ok(pages), "{head:?}");
        }

        // What this build writes.
        let blank = Editor::new().file().to_text();
        assert_eq!(DocFile::page_count(&blank), Ok(1));
        let v1 = include_str!("../../../../tests/files/v1.draw");
        assert_eq!(DocFile::page_count(v1), Ok(2));
    }

    #[test]
    fn page_count_refuses_a_bad_head() {
        for head in [
            String::new(),
            "\n".to_owned(),
            "draw-snapshot 1\n[pages]\ncurrent 0\ncount 1\n".to_owned(),
            "draw-file\n[pages]\ncurrent 0\ncount 1\n".to_owned(),
            "draw-file 0\n[pages]\ncurrent 0\ncount 1\n".to_owned(),
            format!("draw-file {}\n[pages]\ncurrent 0\ncount 1\n", VERSION + 1),
            "draw-file 1 1\n[pages]\ncurrent 0\ncount 1\n".to_owned(),
            "draw-file 1\n[page]\ncurrent 0\ncount 1\n".to_owned(),
            format!("draw-file 1\n[pages]\ncurrent {PAGE_COUNT}\ncount 1\n"),
            format!(
                "draw-file 1\n[pages]\ncurrent 0\ncount {}\n",
                PAGE_COUNT + 1
            ),
            "draw-file 1\n[pages]\ncurrent 0\ncount x\n".to_owned(),
            "draw-file 1\n[pages]\ncurrent 0\ncount 1 2\n".to_owned(),
            // Cut before the `count` line.
            "draw-file 1\n[pages]\ncurrent 0\n".to_owned(),
        ] {
            let error = DocFile::page_count(&head).err();
            assert!(error.is_some(), "{head:?}");
            assert_eq!(error, DocFile::parse(&head).err(), "{head:?}");
        }
    }
}
