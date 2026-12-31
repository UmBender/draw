//! The document file `Ctrl+S` writes and `draw file.draw` reads (T108,
//! ADR-T108-1).
//!
//! Unlike a [`crate::core::snapshot::Snapshot`] it holds the document only:
//! every page's shapes, locks and view. Every later build reads every
//! version from 1 up; `tests/files/v1.draw` must keep loading.
//!
//! Version 2 added the `total` record, the number of pages with the blank
//! ones, and the images that are shapes, each different one stored once
//! before the first page (ADR-T255-1). A drawing that version 1 holds
//! exactly is still written as version 1, so older builds keep reading it
//! (ADR-T249-1).
//!
//! Version 3 added the stroke times and the writing time of the erased
//! strokes, and is written only when a page has them (ADR-T283-1).

use std::fmt::Write as _;

use crate::core::editor::{Editor, FIXED_PAGES};
use crate::core::snapshot::{self, Reader, SnapshotError, Writer};

/// First word of the first line of a document file.
pub const HEADER: &str = "draw-file";

/// The newest version this build reads and writes.
pub const VERSION: u32 = 3;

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
        let version = read_header(&mut r)?;
        let head = read_pages_head(&mut r, version)?;
        Ok(head.total.unwrap_or(head.count.max(head.current + 1)))
    }

    /// The canonical text of this file.
    #[must_use]
    pub fn to_text(&self) -> String {
        let version = self.0.file_version();
        let mut w = Writer::default();
        w.out.push_str(HEADER);
        let _ = writeln!(w.out, " {version}");
        self.0.write_file(&mut w, version);
        w.finish()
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

/// The start of the `[pages]` section of a document file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PagesHead {
    /// The current page, `0` for page 1.
    pub(crate) current: usize,
    /// How many pages there are, above `current`; `None` in version 1.
    pub(crate) total: Option<usize>,
    /// How many `[page]` sections follow.
    pub(crate) count: usize,
}

/// Reads the `[pages]` section of a file of `version` up to its `count`
/// line (ADR-T249-1).
pub(crate) fn read_pages_head(
    r: &mut Reader<'_>,
    version: u32,
) -> Result<PagesHead, SnapshotError> {
    r.section("pages")?;
    let (current, total) = snapshot::read_page_range(r, version >= 2)?;
    let mut t = r.record("count")?;
    let count: usize = t.number("page count")?;
    t.end()?;
    if count > total.unwrap_or(FIXED_PAGES) {
        return Err(t.error(format!("{count} pages")));
    }
    Ok(PagesHead {
        current,
        total,
        count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::background::{BackgroundImage, PageSource};
    use crate::core::command::Command;
    use crate::core::editor::PAGE_LIMIT;
    use crate::core::geom::Vec2;
    use crate::core::palette::ColorId;
    use crate::core::shape::{Shape, Style};

    // ---- T246 AC-6 number of pages ------------------------------------------

    #[test]
    fn page_count_is_read_from_the_head() {
        for (head, pages) in [
            // Cut right after the `count` line.
            ("draw-file 1\n[pages]\ncurrent 2\ncount 2\n", 3),
            ("draw-file 1\n[pages]\ncurrent 5\ncount 0\n", 6),
            // Version 2 says it.
            ("draw-file 2\n[pages]\ncurrent 2\ntotal 8\ncount 3\n", 8),
            ("draw-file 2\n[pages]\ncurrent 0\ntotal 500\ncount 0\n", 500),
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
        assert_eq!(DocFile::page_count(v1), Ok(3));
        let v2 = include_str!("../../../../tests/files/v2.draw");
        assert_eq!(DocFile::page_count(v2), Ok(8));
    }

    // ---- T249 any number of pages -------------------------------------------

    /// A page to go to, and whether to put a shape on it.
    type Step = (usize, bool);

    /// An editor taken through `steps`.
    fn walked(steps: &[Step]) -> Editor {
        let mut ed = Editor::new();
        for &(page, draw) in steps {
            ed.apply(Command::GoToPage(page));
            if draw {
                ed.insert_shape(Shape::Rect {
                    a: Vec2::new(0.0, 0.0),
                    b: Vec2::new(10.0, 10.0),
                    style: Style {
                        color: ColorId::INK,
                        width: 1.0,
                    },
                    fill: None,
                    label: None,
                    text: None,
                });
            }
        }
        ed
    }

    #[test]
    fn smallest_version_that_fits_is_written() {
        let cases: [(&[Step], u32, usize); 10] = [
            (&[], 1, 1),
            (&[(0, true)], 1, 1),
            // The last page is current, or drawn on.
            (&[(3, false)], 1, 4),
            (&[(3, true), (0, false)], 1, 4),
            (&[(5, false)], 1, 6),
            (&[(5, true), (1, true)], 1, 6),
            // It is neither.
            (&[(3, false), (0, false)], 2, 4),
            (&[(1, true), (3, false), (0, true)], 2, 4),
            // A seventh page.
            (&[(6, false)], 2, 7),
            (&[(6, true), (0, false)], 2, 7),
        ];
        for (steps, version, pages) in cases {
            // Act
            let ed = walked(steps);
            let text = ed.file().to_text();
            let mut loaded = Editor::new();
            loaded.apply_file(DocFile::parse(&text).unwrap_or_else(|err| panic!("{err}\n{text}")));

            // Assert
            assert_eq!(ed.file_version(), version, "{steps:?}");
            assert!(
                text.starts_with(&format!("draw-file {version}\n")),
                "{text}"
            );
            assert_eq!((ed.page_count(), loaded.page_count()), (pages, pages));
            assert_eq!(loaded.page(), ed.page());
            assert_eq!(loaded.file().to_text(), text);
        }

        let text = walked(&[(3, false), (0, false)]).file().to_text();
        assert_eq!(text, "draw-file 2\n[pages]\ncurrent 0\ntotal 4\ncount 0\n");
    }

    /// A file with `head` after its `[pages]` line and one shape on each
    /// page of `indexes`; a page takes 7 lines.
    fn listed(version: u32, head: &str, indexes: &[usize]) -> String {
        let mut text = format!("draw-file {version}\n[pages]\n{head}");
        for index in indexes {
            let _ = write!(
                text,
                "[page]\nindex {index}\ncamera 0.0 0.0 1.0\nnumber 1\n[document]\nnext-id 1\n\
                 shape 0 line 0 3.0 20.0 30.0 220.0 90.0\n"
            );
        }
        text
    }

    #[test]
    fn bad_page_lists_are_refused() {
        let good = listed(2, "current 0\ntotal 8\ncount 2\n", &[1, 6]);
        assert_eq!(DocFile::parse(&good).err(), None);
        let good = listed(1, "current 0\ncount 2\n", &[1, 5]);
        assert_eq!(DocFile::parse(&good).err(), None);

        let cases: [(u32, &str, &[usize], usize); 14] = [
            (2, "current 0\ntotal 0\ncount 0\n", &[], 4),
            (2, "current 0\ntotal 501\ncount 0\n", &[], 4),
            (2, "current 8\ntotal 8\ncount 0\n", &[], 4),
            (2, "current 0\ntotal 1\ncount 2\n", &[0, 1], 5),
            // An index out of range, repeated, then lower.
            (2, "current 0\ntotal 2\ncount 1\n", &[2], 7),
            (2, "current 0\ntotal 3\ncount 2\n", &[1, 1], 14),
            (2, "current 0\ntotal 3\ncount 2\n", &[2, 1], 14),
            // One page too few, then one too many.
            (2, "current 0\ntotal 3\ncount 2\n", &[1], 13),
            (2, "current 0\ntotal 3\ncount 1\n", &[1, 2], 13),
            // No `total`.
            (2, "current 0\ncount 0\n", &[], 4),
            // Version 1 keeps its six pages and has no `total`.
            (1, "current 6\ncount 0\n", &[], 3),
            (1, "current 0\ncount 7\n", &[], 4),
            (1, "current 0\ncount 1\n", &[6], 6),
            (1, "current 0\ntotal 1\ncount 0\n", &[], 4),
        ];
        for (version, head, indexes, line) in cases {
            let text = listed(version, head, indexes);
            let refused = DocFile::parse(&text).err().map(|err| err.line);
            assert_eq!(refused, Some(line), "{text}");
        }
    }

    // ---- T252 dark paper and source -----------------------------------------

    /// A white 1 × 1 image.
    fn white_page() -> BackgroundImage {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&[255; 3]))
            .unwrap_or_else(|err| panic!("{err}"));
        BackgroundImage::from_png(png, Vec2::ZERO, 1.0).unwrap_or_else(|err| panic!("{err}"))
    }

    fn page_source(name: &str, page: u32) -> PageSource {
        PageSource {
            name: name.to_owned(),
            page,
        }
    }

    #[test]
    fn background_flag_and_origin_round_trip() {
        let plain = white_page();
        let odd = "Lista 3 — funções \"extra\" \\ fim.pdf";
        for (image, version) in [
            (plain.clone(), 1),
            (plain.clone().with_dark(true), 2),
            (plain.clone().with_source(Some(page_source("a.pdf", 1))), 2),
            (plain.clone().with_source(Some(page_source("", 7))), 2),
            (
                plain
                    .clone()
                    .with_dark(true)
                    .with_source(Some(page_source(odd, u32::MAX))),
                2,
            ),
        ] {
            // Act
            let mut ed = Editor::new();
            assert!(ed.set_background(Some(image.clone())));
            let text = ed.file().to_text();
            let file = DocFile::parse(&text).unwrap_or_else(|err| panic!("{err}\n{text}"));
            let mut loaded = Editor::new();
            loaded.apply_file(file);

            // Assert
            assert_eq!(ed.file_version(), version, "{text}");
            assert_eq!(text.contains("\nbackground-dark\n"), image.is_dark());
            assert_eq!(
                text.contains("\nbackground-source "),
                image.source().is_some()
            );
            let back = loaded.background().unwrap_or_else(|| panic!("{text}"));
            assert_eq!(back.is_dark(), image.is_dark(), "{text}");
            assert_eq!(back.source(), image.source(), "{text}");
            assert_eq!(back.png_bytes(), image.png_bytes());
            assert_eq!(loaded.file().to_text(), text);
        }

        // An image on a page that is not the current one counts too.
        let mut ed = Editor::new();
        assert!(ed.set_background(Some(plain.with_dark(true))));
        ed.apply(Command::GoToPage(1));
        assert_eq!(ed.file_version(), 2);
        assert_eq!(DocFile::parse(&ed.file().to_text()).err(), None);
    }

    #[test]
    fn bad_background_extras_are_refused() {
        let image = crate::core::background::encode_base64(white_page().png_bytes());
        let with = |version: u32, records: &str| {
            let total = if version >= 2 { "total 1\n" } else { "" };
            format!(
                "draw-file {version}\n[pages]\ncurrent 0\n{total}count 1\n[page]\nindex 0\n\
                 camera 0.0 0.0 1.0\nnumber 1\n[document]\nnext-id 0\n{records}"
            )
        };
        let page = format!("background 0.0 0.0 1.0 1 {image}\n");
        let dark = "background-dark\n";
        let source = "background-source 2 \"a.pdf\"\n";
        for records in [
            page.clone(),
            format!("{page}{dark}"),
            format!("{page}{source}"),
            format!("{page}{dark}{source}"),
        ] {
            assert_eq!(DocFile::parse(&with(2, &records)).err(), None, "{records}");
        }

        for (version, records) in [
            // Version 1 does not have them.
            (1, format!("{page}{dark}")),
            (1, format!("{page}{source}")),
            // No image.
            (2, dark.to_owned()),
            (2, source.to_owned()),
            // Twice, or more than there is to say.
            (2, format!("{page}{dark}{dark}")),
            (2, format!("{page}{source}{source}")),
            (2, format!("{page}background-dark 1\n")),
            (2, format!("{page}background-source 2 \"a.pdf\" 3\n")),
            // A bad source.
            (2, format!("{page}background-source 0 \"a.pdf\"\n")),
            (2, format!("{page}background-source -1 \"a.pdf\"\n")),
            (2, format!("{page}background-source 2\n")),
        ] {
            let text = with(version, &records);
            assert!(DocFile::parse(&text).is_err(), "{text}");
        }
    }

    // ---- T255 images ---------------------------------------------------------

    use crate::core::background::encode_base64;
    use crate::core::image::testkit::{data, data_of, grey_png, image_shape};

    fn reloaded(text: &str) -> Editor {
        let file = DocFile::parse(text).unwrap_or_else(|err| panic!("{err}\n{text}"));
        let mut ed = Editor::new();
        ed.apply_file(file);
        ed
    }

    #[test]
    fn repeated_image_is_stored_once() {
        // Arrange: twice on page 1; the same bytes, loaded apart, on page 2.
        let image = data(4, 2, 100);
        let mut ed = Editor::new();
        ed.insert_shape(image_shape(0.0, 0.0, 40.0, 20.0, &image));
        ed.insert_shape(image_shape(50.0, 0.0, 80.0, 40.0, &image));
        ed.apply(Command::GoToPage(1));
        ed.insert_shape(image_shape(0.0, 0.0, 40.0, 20.0, &data(4, 2, 100)));

        // Act
        let text = ed.file().to_text();
        let mut loaded = reloaded(&text);

        // Assert: one record, before the pages.
        let record = format!(
            "\nimage-data {}\n[page]\n",
            encode_base64(image.png_bytes())
        );
        assert_eq!(text.matches("image-data").count(), 1, "{text}");
        assert!(text.contains(&record), "{text}");
        assert_eq!(text.matches(" image 0 ").count(), 3, "{text}");
        assert_eq!(loaded.file().to_text(), text);

        // Every copy has the same buffer after loading.
        let mut found = Vec::new();
        for page in [1, 0] {
            loaded.apply(Command::GoToPage(page));
            ed.apply(Command::GoToPage(page));
            assert_eq!(loaded.document(), ed.document());
            found.extend(
                loaded
                    .document()
                    .shapes()
                    .map(|(_, shape)| data_of(shape).clone()),
            );
        }
        assert_eq!(found.len(), 3);
        assert!(found.iter().all(|other| other.shares(&found[0])));

        // Another image is another record, after the first one used.
        ed.insert_shape(image_shape(0.0, 90.0, 10.0, 10.0, &data(3, 3, 7)));
        let text = ed.file().to_text();
        assert_eq!(text.matches("image-data").count(), 2, "{text}");
        assert_eq!(text.matches(" image 1 ").count(), 1, "{text}");
        assert_eq!(reloaded(&text).file().to_text(), text);
    }

    #[test]
    fn images_need_file_version_two() {
        // Arrange
        let mut ed = walked(&[(0, true)]);
        assert_eq!(ed.file_version(), 1);

        // Act / Assert
        ed.insert_shape_undoable(image_shape(0.0, 0.0, 40.0, 20.0, &data(4, 2, 100)));
        assert_eq!(ed.file_version(), 2);
        assert!(ed.file().to_text().starts_with("draw-file 2\n"));
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.file_version(), 1);
        assert!(!ed.file().to_text().contains("image"));

        // One on a page that is not current counts too.
        assert!(ed.apply(Command::Redo));
        ed.apply(Command::GoToPage(1));
        assert_eq!(ed.file_version(), 2);
    }

    #[test]
    fn bad_images_are_refused() {
        // Arrange: the image is on line 6 and the shape on line 13; version
        // 1 has no `total`.
        let with = |version: u32, records: &str, shape: &str| {
            let total = if version >= 2 { "total 1\n" } else { "" };
            format!(
                "draw-file {version}\n[pages]\ncurrent 0\n{total}count 1\n{records}[page]\n\
                 index 0\ncamera 0.0 0.0 1.0\nnumber 1\n[document]\nnext-id 1\nshape 0 {shape}\n"
            )
        };
        let base64 = |width, height| encode_base64(&grey_png(width, height, 100));
        let image = format!("image-data {}\n", base64(4, 2));
        let good = "image 0 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.0 0 -";
        for shape in [
            good,
            "image 0 0.0 0.0 5.0 5.0 0.25 0.0 0.5 1.0 1 3 \"a b.pdf\"",
        ] {
            let text = with(2, &image, shape);
            assert_eq!(reloaded(&text).file().to_text(), text);
        }

        // Version 1 has neither record.
        let refused = |text: &str| DocFile::parse(text).err().map(|err| err.line);
        assert_eq!(refused(&with(1, &image, good)), Some(5));
        assert_eq!(refused(&with(1, "", good)), Some(11));

        // A bad image.
        for record in [
            "image-data\n".to_owned(),
            "image-data ???\n".to_owned(),
            format!("image-data {}\n", encode_base64(b"not a png")),
            format!("image-data {}\n", base64(8193, 1)),
            format!("image-data {}\n", base64(1, 8193)),
            format!("image-data {} 1\n", base64(4, 2)),
        ] {
            let text = with(2, &record, good);
            assert_eq!(refused(&text), Some(6), "{record}");
        }

        // A bad shape: no such image, a bad crop, box, flag or source, and
        // more or less than there is to say.
        assert_eq!(refused(&with(2, "", good)), Some(12));
        for shape in [
            "image 1 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.0 0 -",
            "image -1 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.0 0 -",
            "image 0 10.0 20.0 50.0 40.0 0.5 0.0 0.5 1.0 0 -",
            "image 0 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.5 0 -",
            "image 0 10.0 20.0 50.0 40.0 0.0 NaN 1.0 1.0 0 -",
            "image 0 10.0 20.0 10.0 40.0 0.0 0.0 1.0 1.0 0 -",
            "image 0 50.0 20.0 10.0 40.0 0.0 0.0 1.0 1.0 0 -",
            "image 0 10.0 20.0 inf 40.0 0.0 0.0 1.0 1.0 0 -",
            "image 0 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.0 2 -",
            "image 0 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.0 0 0 \"a.pdf\"",
            "image 0 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.0 0 3",
            "image 0 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.0 0 - -",
            "image 0 10.0 20.0 50.0 40.0 0.0 0.0 1.0 1.0 0",
        ] {
            assert_eq!(refused(&with(2, &image, shape)), Some(13), "{shape}");
        }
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
            "draw-file 1\n[pages]\ncurrent 6\ncount 1\n".to_owned(),
            "draw-file 1\n[pages]\ncurrent 0\ncount 7\n".to_owned(),
            "draw-file 1\n[pages]\ncurrent 0\ntotal 1\ncount 1\n".to_owned(),
            "draw-file 2\n[pages]\ncurrent 0\ncount 1\n".to_owned(),
            "draw-file 2\n[pages]\ncurrent 0\ntotal 0\ncount 0\n".to_owned(),
            "draw-file 2\n[pages]\ncurrent 3\ntotal 3\ncount 1\n".to_owned(),
            "draw-file 2\n[pages]\ncurrent 0\ntotal 3\ncount 4\n".to_owned(),
            format!(
                "draw-file 2\n[pages]\ncurrent 0\ntotal {}\ncount 1\n",
                PAGE_LIMIT + 1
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

    // ---- T283 stroke times ---------------------------------------------------

    use crate::core::document::{MAX_TIME_MS, ShapeId, StrokeTimes};
    use crate::core::input::{InputEvent, Modifiers, PointerButton};

    /// A level pen stroke at `y`, written from `start` to `end`.
    fn write_stroke(ed: &mut Editor, y: f32, start: u64, end: u64) {
        let mods = Modifiers::NONE;
        let button = PointerButton::Left;
        let (a, b) = (Vec2::new(100.0, y), Vec2::new(300.0, y));
        ed.set_wall_clock(Some(start));
        ed.handle(InputEvent::PointerDown {
            pos: a,
            button,
            mods,
        });
        ed.handle(InputEvent::PointerMove { pos: b, mods });
        ed.set_wall_clock(Some(end));
        ed.handle(InputEvent::PointerUp {
            pos: b,
            button,
            mods,
        });
        ed.set_wall_clock(None);
    }

    /// AC-4.
    #[test]
    fn erased_time_is_saved_as_one_number() {
        // Arrange: stroke 0 is erased before stroke 1 is drawn.
        let mut ed = Editor::new();
        write_stroke(&mut ed, 100.0, 1_000, 1_400);
        ed.apply(Command::ClearAll);
        write_stroke(&mut ed, 200.0, 2_000, 2_900);

        // Act
        let text = ed.file().to_text();

        // Assert: the total, and not when the erased stroke was made.
        assert!(text.ends_with("\ntime 1 2000 2900\nerased 400\n"), "{text}");
        assert!(!text.contains("1000 1400"), "{text}");
        assert_eq!(ed.document().erased_ms(), 400);
        assert!(ed.apply(Command::Undo));
        assert!(ed.apply(Command::Undo));
        let first = ed.document().stroke_times(ShapeId(0));
        let end = first.map(StrokeTimes::end_ms);
        assert_eq!(end, Some(1_400), "a save keeps undo");

        // Strokes erased after loading add to the number.
        let mut loaded = reloaded(&text);
        assert_eq!(loaded.file().to_text(), text);
        assert_eq!(loaded.document().erased_ms(), 400);
        assert!(loaded.apply(Command::ClearAll));
        assert_eq!(loaded.document().erased_ms(), 1_300);
        let text = loaded.file().to_text();
        assert!(text.starts_with("draw-file 3\n"), "{text}");
        assert!(text.ends_with("\nerased 1300\n"), "{text}");
        assert!(!text.contains("\ntime "), "{text}");
        assert_eq!(reloaded(&text).document().erased_ms(), 1_300);
        assert!(loaded.apply(Command::Undo));
        assert_eq!(loaded.document().erased_ms(), 400);

        // Every page has its own.
        loaded.apply(Command::GoToPage(1));
        write_stroke(&mut loaded, 100.0, 10, 60);
        loaded.apply(Command::ClearAll);
        loaded.apply(Command::GoToPage(0));
        let text = loaded.file().to_text();
        assert_eq!(text.matches("\nerased ").count(), 2, "{text}");
        assert!(text.ends_with("\nerased 50\n"), "{text}");
        assert_eq!(reloaded(&text).file().to_text(), text);
    }

    /// AC-5.
    #[test]
    fn bad_stroke_times_are_refused() {
        // Arrange: the first record is on line 14, or 13 without `total`.
        let with = |version: u32, records: &str| {
            let total = if version >= 2 { "total 1\n" } else { "" };
            format!(
                "draw-file {version}\n[pages]\ncurrent 0\n{total}count 1\n[page]\nindex 0\n\
                 camera 0.0 0.0 1.0\nnumber 1\n[document]\nnext-id 3\n\
                 shape 0 line 0 3.0 20.0 30.0 220.0 90.0\n\
                 shape 1 stroke 0 3.0 2 20.0 20.0 30.0 30.0 -\n{records}"
            )
        };
        let max = MAX_TIME_MS;
        let over = MAX_TIME_MS + 1;

        // Good ones; an id that is not a stroke here counts as erased.
        for (records, erased) in [
            (String::new(), 0),
            ("time 1 5 9\n".to_owned(), 0),
            ("time 1 5 5\nerased 7\n".to_owned(), 7),
            (
                "time 0 5 9\ntime 1 1 3\ntime 2 1 3\nerased 7\n".to_owned(),
                13,
            ),
            (format!("time 1 {max} {max}\nerased {max}\n"), max),
            (format!("time 2 0 {max}\nerased {max}\n"), max),
        ] {
            let text = with(3, &records);
            assert_eq!(reloaded(&text).document().erased_ms(), erased, "{text}");
        }

        for (version, records, line) in [
            (3, "time 1 9 5\n".to_owned(), 14),
            (3, format!("time 1 0 {over}\n"), 14),
            (3, format!("time 1 {over} {over}\n"), 14),
            (3, "time 1 -1 5\n".to_owned(), 14),
            (3, "time 1 1.5 5\n".to_owned(), 14),
            (3, "time 1 99999999999999999999 5\n".to_owned(), 14),
            // A missing or an extra field.
            (3, "time\n".to_owned(), 14),
            (3, "time 1\n".to_owned(), 14),
            (3, "time 1 5\n".to_owned(), 14),
            (3, "time 1 5 9 9\n".to_owned(), 14),
            // An id at or above `next-id`, repeated, or lower.
            (3, "time 3 5 9\n".to_owned(), 14),
            (3, "time 9 5 9\n".to_owned(), 14),
            (3, "time 1 5 9\ntime 1 5 9\n".to_owned(), 15),
            (3, "time 1 5 9\ntime 0 5 9\n".to_owned(), 15),
            // The total.
            (3, format!("erased {over}\n"), 14),
            (3, "erased\n".to_owned(), 14),
            (3, "erased -1\n".to_owned(), 14),
            (3, "erased 1 2\n".to_owned(), 14),
            (3, "erased 1\nerased 2\n".to_owned(), 15),
            (3, "erased 1\ntime 1 5 9\n".to_owned(), 15),
            // The versions before.
            (2, "time 1 5 9\n".to_owned(), 14),
            (2, "erased 7\n".to_owned(), 14),
            (1, "time 1 5 9\n".to_owned(), 13),
            (1, "erased 7\n".to_owned(), 13),
        ] {
            let text = with(version, &records);
            let refused = DocFile::parse(&text).err().map(|err| err.line);
            assert_eq!(refused, Some(line), "{text}");
        }
    }
}
