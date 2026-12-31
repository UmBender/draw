//! The document file (T108, ADR-T108-1): the committed version-1 fixture,
//! round trips and refused input.

mod common;

use common::scenes::{self, v};
use draw::core::background::{BackgroundImage, decode_base64};
use draw::core::command::{Command, Tool};
use draw::core::document::ShapeId;
use draw::core::editor::Editor;
use draw::core::file::{DocFile, VERSION};

const V1: &str = include_str!("files/v1.draw");
const V2: &str = include_str!("files/v2.draw");
const V2_IMAGES: &str = include_str!("files/v2-images.draw");
const V3_TIMES: &str = include_str!("files/v3-times.draw");

fn load(text: &str) -> Editor {
    let file = DocFile::parse(text).unwrap_or_else(|err| panic!("{err}"));
    let mut ed = Editor::new();
    ed.apply_file(file);
    ed
}

#[test]
fn v1_fixture_loads() {
    // Arrange / Act
    let mut ed = load(V1);

    // Assert: page 3 is the last one, is current and holds the ellipse.
    assert_eq!(VERSION, 3);
    assert_eq!(ed.page_count(), 3);
    assert_eq!(ed.page(), 2);
    assert_eq!(ed.document().shapes().count(), 1);
    ed.apply(Command::GoToPage(0));
    assert_eq!(ed.document().shapes().count(), 2);
    assert_eq!(ed.document().locked_ids().count(), 1);
    assert!((ed.camera().zoom() - 2.0).abs() < 1e-6);
    ed.apply(Command::GoToPage(1));
    assert_eq!(ed.document().shapes().count(), 0);
}

#[test]
fn fixture_saved_again_is_the_same_bytes() {
    assert_eq!(load(V1).file().to_text(), V1);
}

/// T249 AC-3: eight pages, the third current, the eighth blank.
#[test]
fn version_two_keeps_every_page() {
    // Arrange / Act
    let mut ed = load(V2);

    // Assert
    assert_eq!(ed.file().to_text(), V2);
    assert_eq!((ed.page_count(), ed.page()), (8, 2));
    for (page, shapes) in [2, 0, 1, 0, 0, 0, 1, 0].into_iter().enumerate() {
        ed.apply(Command::GoToPage(page));
        assert_eq!(ed.document().shapes().count(), shapes, "page {page}");
        assert!(!ed.can_undo(), "page {page}");
    }
    assert_eq!(ed.page_count(), 8);
    ed.apply(Command::GoToPage(6));
    assert!((ed.camera().zoom() - 0.5).abs() < 1e-6);

    // Looking at every page and coming back changes no byte.
    ed.apply(Command::GoToPage(2));
    assert_eq!(ed.file().to_text(), V2);
}

/// T255 AC-4: two images, used four times on two pages.
#[test]
fn images_fixture_loads_and_saves_the_same_bytes() {
    // Arrange: the PNGs of the fixture are good.
    let records: Vec<&str> = V2_IMAGES
        .lines()
        .filter_map(|line| line.strip_prefix("image-data "))
        .collect();
    assert_eq!(records.len(), 2);
    for record in records {
        let png = decode_base64(record).unwrap_or_else(|err| panic!("{err}"));
        assert!(BackgroundImage::from_png(png, v(0.0, 0.0), 1.0).is_ok());
    }

    // Act
    let mut ed = load(V2_IMAGES);

    // Assert
    assert_eq!(ed.file().to_text(), V2_IMAGES);
    assert_eq!((ed.page_count(), ed.page()), (2, 0));
    assert_eq!(ed.document().shapes().count(), 4);
    assert_eq!(ed.document().locked_ids().count(), 1);
    assert!(ed.background().is_none());
    ed.apply(Command::GoToPage(1));
    assert_eq!(ed.document().shapes().count(), 1);
    ed.apply(Command::GoToPage(0));
    assert_eq!(ed.file().to_text(), V2_IMAGES);
}

/// T283 AC-3: page 2 has only the time of erased strokes.
#[test]
fn file_with_times_is_version_3() {
    // Arrange / Act
    let mut ed = load(V3_TIMES);

    // Assert
    assert_eq!(ed.file().to_text(), V3_TIMES);
    assert_eq!((ed.page_count(), ed.page()), (2, 0));
    let times: Vec<_> = [0, 2, 4]
        .into_iter()
        .map(|id| ed.document().stroke_times(ShapeId(id)))
        .map(|times| times.map(|t| (t.start_ms(), t.duration_ms())))
        .collect();
    let expected = [
        Some((1_798_650_000_000, 850)),
        Some((1_798_650_001_200, 700)),
        None,
    ];
    assert_eq!(times, expected);
    assert_eq!(ed.document().erased_ms(), 5_400);
    ed.apply(Command::GoToPage(1));
    assert!(ed.document().is_empty());
    assert_eq!(ed.document().erased_ms(), 700);
    ed.apply(Command::GoToPage(0));
    assert_eq!(ed.file().to_text(), V3_TIMES);

    // A drawing made while recording.
    let mut ed = scenes::editor();
    ed.set_wall_clock(Some(1_798_650_000_000));
    scenes::drag(&mut ed, v(10.0, 10.0), v(200.0, 90.0));
    let text = ed.file().to_text();
    assert!(text.starts_with("draw-file 3\n"), "{text}");
    assert!(
        text.ends_with("\ntime 0 1798650000000 1798650000000\n"),
        "{text}"
    );
    assert_eq!(load(&text).document(), ed.document());
}

/// T283 AC-3.
#[test]
fn file_without_times_does_not_change() {
    for text in [V1, V2, V2_IMAGES] {
        assert_eq!(load(text).file().to_text(), text);
    }

    // Recording alone changes nothing, and neither does the other version.
    let mut ed = drawn();
    let before = ed.file().to_text();
    assert!(before.starts_with("draw-file 1\n"), "{before}");
    ed.set_wall_clock(Some(1_798_650_000_000));
    assert_eq!(ed.file().to_text(), before);
    ed.apply(Command::GoToPage(6));
    ed.apply(Command::SetTool(Tool::Rect));
    scenes::drag(&mut ed, v(100.0, 100.0), v(300.0, 200.0));
    let text = ed.file().to_text();
    assert!(text.starts_with("draw-file 2\n"), "{text}");
    for record in ["\ntime ", "\nerased "] {
        assert!(!text.contains(record), "{text}");
    }
}

fn drawn() -> Editor {
    let mut ed = scenes::editor();
    ed.apply(Command::SetTool(Tool::Rect));
    scenes::drag(&mut ed, v(100.0, 100.0), v(300.0, 200.0));
    ed.apply(Command::SelectAll);
    ed.apply(Command::LockSelection);
    ed.apply(Command::GoToPage(4));
    ed.apply(Command::SetTool(Tool::Pen));
    scenes::drag(&mut ed, v(10.0, 10.0), v(200.0, 90.0));
    ed.apply(Command::FitView);
    ed
}

#[test]
fn round_trip_gives_an_equal_document_on_every_page() {
    // Arrange
    let mut original = drawn();

    // Act
    let mut loaded = load(&original.file().to_text());

    // Assert
    assert_eq!(loaded.page(), original.page());
    assert_eq!(loaded.document(), original.document());
    assert_eq!(loaded.camera(), original.camera());
    for page in [0, 4] {
        original.apply(Command::GoToPage(page));
        loaded.apply(Command::GoToPage(page));
        assert_eq!(loaded.document(), original.document());
        assert_eq!(loaded.camera(), original.camera());
    }
}

#[test]
fn file_holds_no_history_or_settings() {
    let text = drawn().file().to_text();
    for word in ["[history]", "[editor]", "[clipboard]", "undo", "toolbar"] {
        assert!(!text.contains(word), "{word} in the file");
    }
    assert!(text.starts_with("draw-file 1\n"));
}

#[test]
fn newer_version_is_refused() {
    let newer = VERSION + 1;
    let text = V2.replacen("draw-file 2", &format!("draw-file {newer}"), 1);
    match DocFile::parse(&text) {
        Err(err) => assert!(
            err.message.contains(&format!("version {newer}")) && err.line == 1,
            "{err}"
        ),
        Ok(_) => panic!("a newer file must be refused"),
    }
}

#[test]
fn version_zero_and_foreign_headers_are_refused() {
    assert!(DocFile::parse(&V1.replacen("draw-file 1", "draw-file 0", 1)).is_err());
    assert!(DocFile::parse(&V1.replacen("draw-file", "draw-snapshot", 1)).is_err());
    assert!(DocFile::parse("").is_err());
}

#[test]
fn every_truncation_of_the_fixture_is_handled() {
    for text in [V1, V2, V2_IMAGES, V3_TIMES] {
        for end in 0..text.len() {
            if text.is_char_boundary(end) {
                // Must not panic; a cut at a section edge may still be valid.
                let _ = DocFile::parse(&text[..end]);
            }
        }
    }
    assert!(DocFile::parse(&V1[..V1.len() - 9]).is_err());
}

#[test]
fn page_out_of_order_or_range_is_refused() {
    assert!(DocFile::parse(&V1.replacen("index 2", "index 0", 1)).is_err());
    assert!(DocFile::parse(&V1.replacen("index 2", "index 10", 1)).is_err());
    assert!(DocFile::parse(&V1.replacen("current 2", "current 10", 1)).is_err());
    assert!(DocFile::parse(&V1.replacen("count 2", "count 3", 1)).is_err());
}

#[test]
fn applying_a_file_keeps_the_editor_settings() {
    let mut ed = Editor::new();
    ed.apply(Command::SetTool(Tool::Line));
    ed.apply_file(DocFile::parse(V1).unwrap_or_else(|err| panic!("{err}")));
    assert_eq!(ed.tool(), Tool::Line);
    assert!(!ed.can_undo(), "a loaded file has no history");
}

#[test]
#[allow(non_snake_case)] // `regression_<ID>_<slug>` (Workflow)
fn regression_T186_crlf_draw_file_opens() {
    // Arrange: the committed fixture as a Windows checkout would hold it.
    let crlf = V1.replace('\n', "\r\n");

    // Act
    let loaded = load(&crlf);

    // Assert
    assert_eq!(loaded, load(V1));
}

#[test]
fn draw_file_text_has_no_carriage_return() {
    // Arrange / Act
    let text = drawn().file().to_text();

    // Assert
    assert!(!text.contains('\r'), "{text:?}");
}
