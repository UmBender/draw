//! Solving a list in PDF: its pages are chosen, then they join a drawing one
//! at a time (ADR-T254-1).

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::time::Instant;

use draw_gfx::gpu::Gpu;
use draw_sys::android::lifecycle::SafeInsets;
use draw_sys::android::pdf::{PdfId, PdfInfo};
use draw_sys::platform::Platform;

use crate::core::background::{BackgroundError, BackgroundImage, DecodedImage};
use crate::core::camera::Camera;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::InputEvent;
use crate::shell::app::TabletShell;
use crate::shell::drawing_store::DrawingStore;
use crate::shell::pdf_source::PdfSource;
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::DockEdge;

/// The width of a PDF page on the canvas, in world units.
pub const PAGE_WIDTH: f32 = 480.0;

/// Where a PDF was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfEntry {
    /// *Open PDF* on the Drawings screen.
    Drawings,
    /// *Add PDF pages* in the drawing menu.
    Canvas,
}

/// The drawing that gets the pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfTarget {
    /// A new drawing, named after the file.
    NewDrawing,
    /// The open drawing, after the current page.
    ThisDrawing,
}

/// What the chooser asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChooserRequest {
    /// Add the ticked pages.
    Confirm,
    /// Close and add nothing.
    Cancel,
}

/// A finger that is down on the chooser.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    start: Vec2,
    scroll: f32,
    moved: bool,
}

/// The screen where the pages of a PDF are chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfChooser {
    /// The open document.
    pub doc: PdfId,
    /// Its name and pages.
    pub info: PdfInfo,
    /// Whether each page is chosen.
    pub ticked: Vec<bool>,
    /// The drawing that gets the pages.
    pub target: PdfTarget,
    /// How far the grid is scrolled.
    pub scroll: f32,
    press: Option<Press>,
}

impl PdfChooser {
    /// Every page ticked; the target follows `entry`.
    #[must_use]
    pub fn new(doc: PdfId, info: PdfInfo, entry: PdfEntry) -> Self {
        todo!()
    }

    /// The ticked pages, from 0, in order.
    #[must_use]
    pub fn chosen(&self) -> Vec<usize> {
        todo!()
    }

    /// Handles an event: whether to draw again, and what is asked for.
    pub fn handle(
        &mut self,
        event: &InputEvent,
        viewport: Vec2,
        insets: SafeInsets,
    ) -> (bool, Option<ChooserRequest>) {
        todo!()
    }

    /// Forgets the finger that is down.
    pub fn cancel_press(&mut self) {
        self.press = None;
    }
}

/// Where everything of the chooser is.
#[derive(Debug, Clone, PartialEq)]
pub struct ChooserLayout {
    /// The whole chooser.
    pub frame: Aabb,
    /// The part where the grid shows.
    pub clip: Aabb,
    /// The largest scroll.
    pub max_scroll: f32,
    /// The pages that meet `clip`, from 0, and their places.
    pub cards: Vec<(usize, Aabb)>,
    /// *All*.
    pub all: Aabb,
    /// *None*.
    pub none: Aabb,
    /// *New drawing*.
    pub new_drawing: Aabb,
    /// *This drawing*.
    pub this_drawing: Aabb,
    /// *Cancel*.
    pub cancel: Aabb,
    /// The button that adds the pages.
    pub confirm: Aabb,
}

/// Where `chooser` puts everything.
#[must_use]
pub fn layout(chooser: &PdfChooser, viewport: Vec2, insets: SafeInsets) -> ChooserLayout {
    todo!()
}

/// Pages on their way into the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfImport {
    /// The open document.
    pub doc: PdfId,
    /// The name of the file.
    pub name: String,
    /// The chosen pages of the PDF, from 0.
    pub pages: Vec<usize>,
    /// How many of them are dealt with, failed ones included.
    pub done: usize,
    /// The pages of the PDF that failed, from 0.
    pub failed: Vec<usize>,
    /// The place of the next page in the drawing.
    pub next_at: usize,
}

/// Where the flow of a PDF stands.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum PdfFlow {
    /// No PDF.
    #[default]
    Idle,
    /// The picker is open.
    Opening(PdfId, PdfEntry),
    /// The pages are being chosen.
    Choosing(PdfChooser),
    /// The pages are being added.
    Importing(PdfImport),
}

impl PdfFlow {
    /// Goes to [`PdfFlow::Idle`] and returns the document to close.
    pub fn stop(&mut self) -> Option<PdfId> {
        todo!()
    }
}

/// The pages of `chosen` that fit the target, and the message when some do not.
#[must_use]
pub fn pages_that_fit(
    chosen: &[usize],
    editor: &Editor,
    target: PdfTarget,
) -> (Vec<usize>, Option<String>) {
    todo!()
}

/// The camera that shows `page` with room to write beside it.
#[must_use]
pub fn pdf_page_view(page: Aabb, viewport: Vec2, insets: SafeInsets, dock: DockEdge) -> Camera {
    todo!()
}

/// The background of page `page` (from 0) of the PDF `name`.
///
/// # Errors
///
/// When `png` is not an image that can be a background.
pub fn pdf_page_image(
    png: Vec<u8>,
    name: &str,
    page: usize,
) -> Result<BackgroundImage, BackgroundError> {
    todo!()
}

/// Puts the next page of `import` in the drawing; `false` when it does not fit.
pub fn place(
    editor: &mut Editor,
    import: &mut PdfImport,
    image: BackgroundImage,
    camera: Camera,
) -> bool {
    todo!()
}

/// What the loop keeps to serve a PDF.
#[derive(Debug)]
pub struct PdfDesk {
    source: PdfSource,
    /// Decoded previews that wait to be uploaded, by page.
    pub ready: VecDeque<(usize, DecodedImage)>,
}

impl PdfDesk {
    /// A desk over the files of `files_dir`.
    #[must_use]
    pub fn new(files_dir: Option<&Path>) -> Self {
        todo!()
    }

    /// Does what the shell asks and takes what arrived; `true` to draw again.
    pub fn step<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        store: Option<&mut DrawingStore>,
        editor: &mut Editor,
        files_dir: Option<&Path>,
        now: Instant,
    ) -> bool {
        todo!()
    }

    /// Whether the loop has to come back.
    #[must_use]
    pub fn is_working(&self) -> bool {
        todo!()
    }
}

/// The preview textures of one document.
pub struct PdfPreviews<G: Gpu> {
    doc: Option<PdfId>,
    textures: BTreeMap<usize, G::Texture>,
}

impl<G: Gpu> PdfPreviews<G> {
    /// No previews.
    #[must_use]
    pub fn new() -> Self {
        Self {
            doc: None,
            textures: BTreeMap::new(),
        }
    }

    /// How many previews are uploaded.
    #[must_use]
    pub fn len(&self) -> usize {
        self.textures.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    /// Uploads one of `ready`, dropping all when `doc` changes; `true` when
    /// one was uploaded.
    pub fn step(
        &mut self,
        ctx: &mut RenderCtx<G>,
        doc: PdfId,
        ready: &mut VecDeque<(usize, DecodedImage)>,
    ) -> bool {
        todo!()
    }
}

impl<G: Gpu> Default for PdfPreviews<G> {
    fn default() -> Self {
        Self::new()
    }
}

/// Draws the chooser.
pub fn draw<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    chooser: &PdfChooser,
    previews: &PdfPreviews<G>,
    editor: &Editor,
    insets: SafeInsets,
) {
    todo!()
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::fs;
    use std::future::Future;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use draw_sys::android::lifecycle::SafeInsets;
    use draw_sys::android::pdf::{
        PdfError, PdfEvent, PdfFailure, PdfId, PdfInfo, PdfOpen, PdfPageRequest, PdfPageSize,
        PdfRequests, PdfScale,
    };
    use draw_sys::platform::{Platform, RawEvent, WindowMetrics};

    use super::*;
    use crate::core::background::{BackgroundImage, PageSource};
    use crate::core::camera::Camera;
    use crate::core::command::{Command, Tool};
    use crate::core::editor::{Editor, PAGE_LIMIT};
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Modifiers, PointerButton};
    use crate::shell::app::{TabletShell, dispatch_with_shell};
    use crate::shell::drawing_store::DrawingStore;
    use crate::shell::drawings_screen::{DrawingsScreen, ScreenRequest, serve};
    use crate::shell::export::encode_png;
    use crate::shell::message::MessageKind;
    use crate::shell::recording::RecordingGpu;
    use crate::shell::render_ctx::RenderCtx;
    use crate::shell::tablet_ui::{DockEdge, safe_rect};

    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    const NONE: Modifiers = Modifiers::NONE;
    const NAME: &str = "Lista 3.pdf";

    fn must<T>(value: Option<T>, what: &str) -> T {
        value.unwrap_or_else(|| panic!("no {what}"))
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.5
    }

    fn inside(outer: Aabb, inner: Aabb) -> bool {
        inner.min.x >= outer.min.x - 0.1
            && inner.min.y >= outer.min.y - 0.1
            && inner.max.x <= outer.max.x + 0.1
            && inner.max.y <= outer.max.y + 0.1
    }

    fn apart(a: Aabb, b: Aabb) -> bool {
        a.max.x <= b.min.x || b.max.x <= a.min.x || a.max.y <= b.min.y || b.max.y <= a.min.y
    }

    fn down(pos: Vec2) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn moved(pos: Vec2) -> InputEvent {
        InputEvent::PointerMove { pos, mods: NONE }
    }

    fn up(pos: Vec2) -> InputEvent {
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    /// A PNG with the shape of an A4 page.
    fn png() -> Vec<u8> {
        must(encode_png(60, 85, &[200; 60 * 85 * 4]).ok(), "PNG")
    }

    fn image(page: usize) -> BackgroundImage {
        must(pdf_page_image(png(), NAME, page).ok(), "page image")
    }

    fn info(pages: usize) -> PdfInfo {
        let a4 = PdfPageSize {
            width: 595.0,
            height: 842.0,
        };
        PdfInfo {
            name: NAME.to_owned(),
            pages: vec![a4; pages],
        }
    }

    fn doc_id() -> PdfId {
        must(PdfRequests::new().begin_open().ok(), "document")
    }

    fn chooser(pages: usize) -> PdfChooser {
        PdfChooser::new(doc_id(), info(pages), PdfEntry::Drawings)
    }

    fn tap(chooser: &mut PdfChooser, pos: Vec2) -> Option<ChooserRequest> {
        let insets = SafeInsets::default();
        let (_, first) = chooser.handle(&down(pos), VIEW, insets);
        assert_eq!(first, None);
        chooser.handle(&up(pos), VIEW, insets).1
    }

    fn import(pages: usize, next_at: usize) -> PdfImport {
        PdfImport {
            doc: doc_id(),
            name: NAME.to_owned(),
            pages: (0..pages).collect(),
            done: 0,
            failed: Vec::new(),
            next_at,
        }
    }

    /// The page of the PDF, from 1, on each page of the drawing; 0 for none.
    fn sources(editor: &Editor) -> Vec<u32> {
        let source = |page| {
            let image = editor.page_document(page)?.background()?;
            image.source().map(|source| source.page)
        };
        (0..editor.page_count())
            .map(|page| source(page).unwrap_or(0))
            .collect()
    }

    fn draw(editor: &mut Editor) {
        let len = editor.document().len();
        editor.apply(Command::SetTool(Tool::Rect));
        editor.handle(down(Vec2::new(320.0, 320.0)));
        editor.handle(moved(Vec2::new(500.0, 460.0)));
        editor.handle(up(Vec2::new(500.0, 460.0)));
        assert_eq!(editor.document().len(), len + 1);
    }

    /// A platform with a PDF, whose results the test gives.
    struct ListPlatform {
        pdf: PdfRequests,
        folder: PathBuf,
        opens: usize,
        asked: Vec<PdfPageRequest>,
        closed: Vec<PdfId>,
    }

    impl Platform for ListPlatform {
        fn poll(&mut self, _out: &mut Vec<RawEvent>) {}

        fn window(&mut self) -> WindowMetrics {
            WindowMetrics {
                width: VIEW.x,
                height: VIEW.y,
                scale: 1.0,
            }
        }

        fn clipboard_text(&mut self) -> Option<String> {
            None
        }

        fn set_clipboard_text(&mut self, _text: &str) {}

        fn set_clipboard_png(&mut self, _png: &[u8]) {}

        fn schedule_update(&mut self) {}

        fn next_frame(&mut self) -> impl Future<Output = ()> {
            std::future::ready(())
        }

        fn open_pdf(&mut self) -> Result<PdfId, PdfError> {
            self.opens += 1;
            self.pdf.begin_open()
        }

        fn request_pdf_page(&mut self, request: PdfPageRequest) -> Result<(), PdfError> {
            self.asked.push(request);
            self.pdf.request_page(request)
        }

        fn poll_pdf(&mut self) -> Option<PdfEvent> {
            self.pdf.poll()
        }

        fn close_pdf(&mut self, doc: PdfId) {
            self.closed.push(doc);
            self.pdf.close(doc);
        }
    }

    /// The whole flow over a real folder, with `A` (one shape) open.
    struct Rig {
        files: PathBuf,
        platform: ListPlatform,
        desk: PdfDesk,
        shell: TabletShell,
        store: DrawingStore,
        editor: Editor,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            if let Some(root) = self.files.parent() {
                let _ = fs::remove_dir_all(root);
            }
        }
    }

    impl Rig {
        fn new(test: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("draw-pdf-list-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let (files, folder) = (root.join("files"), root.join("cache"));
            for dir in [&files, &folder] {
                fs::create_dir_all(dir).unwrap_or_else(|err| panic!("{}: {err}", dir.display()));
            }
            let mut one = Editor::new();
            draw(&mut one);
            let a = files.join("A.draw");
            fs::write(&a, one.file().to_text()).unwrap_or_else(|err| panic!("A: {err}"));
            let mut editor = Editor::new();
            editor.handle(InputEvent::Resize { size: VIEW });
            let state = Some(root.join("state"));
            let mut store = DrawingStore::new(Some(files.clone()), state, None, &editor);
            assert!(store.switch(&mut editor, Some(&a)).is_ok());
            Self {
                platform: ListPlatform {
                    pdf: PdfRequests::new(),
                    folder,
                    opens: 0,
                    asked: Vec::new(),
                    closed: Vec::new(),
                },
                desk: PdfDesk::new(Some(&files)),
                shell: TabletShell::new(true),
                files,
                store,
                editor,
            }
        }

        fn step(&mut self) {
            self.desk.step(
                &mut self.platform,
                &mut self.shell,
                Some(&mut self.store),
                &mut self.editor,
                Some(&self.files),
                Instant::now(),
            );
        }

        /// Steps until `done`: the worker reads files on its own thread.
        fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
            for _ in 0..5_000 {
                self.step();
                if done(self) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            panic!("never: {what}");
        }

        /// Steps for long enough that the worker would have finished.
        fn wait(&mut self) {
            for _ in 0..50 {
                self.step();
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn ask(&mut self, entry: PdfEntry) -> PdfId {
            self.shell.pdf_asked = Some(entry);
            self.step();
            assert_eq!(self.shell.pdf_asked, None);
            match self.shell.pdf {
                PdfFlow::Opening(doc, from) => {
                    assert_eq!(from, entry);
                    doc
                }
                ref flow => panic!("not opening: {flow:?}"),
            }
        }

        fn choosing(&mut self, entry: PdfEntry, pages: usize) -> PdfId {
            let doc = self.ask(entry);
            let _ = self
                .platform
                .pdf
                .deliver_open(doc.get(), PdfOpen::Done(info(pages)));
            self.until("chooser", |rig| {
                matches!(rig.shell.pdf, PdfFlow::Choosing(_))
            });
            doc
        }

        fn chooser(&self) -> &PdfChooser {
            match &self.shell.pdf {
                PdfFlow::Choosing(chooser) => chooser,
                flow => panic!("not choosing: {flow:?}"),
            }
        }

        /// Taps through the events of the app.
        fn tap(&mut self, pos: Vec2) {
            for event in [down(pos), up(pos)] {
                dispatch_with_shell(&mut self.editor, &mut self.shell, event, &mut Vec::new());
            }
        }

        /// Confirms the chooser, whose pages are then asked for.
        fn importing(&mut self, entry: PdfEntry, pages: usize) -> PdfId {
            let doc = self.choosing(entry, pages);
            let found = layout(self.chooser(), VIEW, self.shell.insets);
            self.tap(found.confirm.center());
            self.step();
            assert!(matches!(self.shell.pdf, PdfFlow::Importing(_)));
            doc
        }

        /// Ends the next request for a large page, previews before it included.
        fn deliver(&mut self, works: bool) {
            loop {
                let job = must(self.platform.pdf.next_page(), "request");
                let PdfPageRequest { doc, page, scale } = job.request;
                let path = self.platform.folder.join(format!("{page}-{scale:?}.png"));
                fs::write(&path, png()).unwrap_or_else(|err| panic!("page: {err}"));
                let large = scale == PdfScale::Page;
                let result = if works || !large {
                    Ok(path)
                } else {
                    Err(PdfFailure::Damaged)
                };
                let _ = self.platform.pdf.deliver_page(doc.get(), result);
                if large {
                    return;
                }
                self.step();
            }
        }

        fn arrive(&mut self, page: u32) {
            self.deliver(true);
            self.until("page", |rig| sources(&rig.editor).contains(&page));
        }

        fn text(&self) -> (MessageKind, String) {
            let message = must(self.shell.messages.message(), "message");
            (message.kind, message.text.clone())
        }

        fn serve(&mut self, request: ScreenRequest) {
            serve(
                request,
                &mut self.shell,
                &mut self.store,
                &mut self.editor,
                &self.files,
                1_797_897_600,
                Instant::now(),
            );
        }
    }

    // ---- AC-1 where ---------------------------------------------------------

    #[test]
    fn entry_points_open_the_picker() {
        for entry in [PdfEntry::Drawings, PdfEntry::Canvas] {
            // Act: once, however many turns follow.
            let mut rig = Rig::new(&format!("entry-{entry:?}"));
            let doc = rig.ask(entry);
            rig.step();
            assert_eq!(rig.platform.opens, 1);

            // Act, Assert: a second one is refused with the reason.
            rig.shell.pdf_asked = Some(entry);
            rig.step();
            assert_eq!(rig.shell.pdf, PdfFlow::Opening(doc, entry));
            let (kind, text) = rig.text();
            assert_eq!(kind, MessageKind::Failed);
            assert!(text.contains(&PdfError::Busy.to_string()), "{text}");
        }
    }

    #[test]
    fn failed_or_cancelled_opening_goes_back() {
        let mut rig = Rig::new("cancelled");
        let doc = rig.ask(PdfEntry::Canvas);
        let _ = rig.platform.pdf.deliver_open(doc.get(), PdfOpen::Cancelled);
        rig.step();
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        assert!(rig.shell.messages.message().is_none());

        let doc = rig.ask(PdfEntry::Canvas);
        let failure = PdfFailure::Other("no room".to_owned());
        let _ = rig
            .platform
            .pdf
            .deliver_open(doc.get(), PdfOpen::Failed(failure));
        rig.step();
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        let (kind, text) = rig.text();
        assert!(
            kind == MessageKind::Failed && text.contains("no room"),
            "{text}"
        );
    }

    // ---- AC-2 chooser -------------------------------------------------------

    #[test]
    fn all_pages_start_ticked() {
        let mut chooser = chooser(3);
        assert_eq!(chooser.chosen(), [0, 1, 2]);
        let found = layout(&chooser, VIEW, SafeInsets::default());

        assert_eq!(tap(&mut chooser, found.cards[1].1.center()), None);
        assert_eq!(chooser.chosen(), [0, 2]);
        assert_eq!(tap(&mut chooser, found.none.center()), None);
        assert_eq!(chooser.chosen(), [] as [usize; 0]);
        assert_eq!(tap(&mut chooser, found.confirm.center()), None);
        assert_eq!(tap(&mut chooser, found.all.center()), None);
        assert_eq!(chooser.chosen(), [0, 1, 2]);

        assert_eq!(tap(&mut chooser, found.this_drawing.center()), None);
        assert_eq!(chooser.target, PdfTarget::ThisDrawing);
        assert_eq!(tap(&mut chooser, found.new_drawing.center()), None);
        assert_eq!(chooser.target, PdfTarget::NewDrawing);
        assert_eq!(
            tap(&mut chooser, found.confirm.center()),
            Some(ChooserRequest::Confirm)
        );
        assert_eq!(
            tap(&mut chooser, found.cancel.center()),
            Some(ChooserRequest::Cancel)
        );
    }

    #[test]
    fn chooser_fits_every_window() {
        let insets = SafeInsets {
            top: 24.0,
            ..SafeInsets::default()
        };
        for view in [VIEW, Vec2::new(800.0, 1280.0), Vec2::new(540.0, 900.0)] {
            let mut chooser = chooser(60);
            let found = layout(&chooser, view, insets);
            assert!(inside(safe_rect(view, insets), found.frame), "{view:?}");
            assert!(found.max_scroll > 0.0 && found.cards.len() < 60);
            let buttons = [
                found.all,
                found.none,
                found.new_drawing,
                found.this_drawing,
                found.cancel,
                found.confirm,
            ];
            for (index, &button) in buttons.iter().enumerate() {
                assert!(button.width() >= 47.9 && button.height() >= 47.9);
                assert!(inside(found.frame, button) && apart(button, found.clip));
                for &other in &buttons[index + 1..] {
                    assert!(apart(button, other), "{view:?} {button:?} {other:?}");
                }
            }
            for (index, (_, card)) in found.cards.iter().enumerate() {
                assert!(card.width() >= 47.9 && card.height() >= 47.9);
                for (_, other) in &found.cards[index + 1..] {
                    assert!(apart(*card, *other), "{view:?}");
                }
            }

            // Act, Assert: a drag scrolls and ticks nothing.
            let from = found.clip.center();
            let to = from - Vec2::new(0.0, 120.0);
            for event in [down(from), moved(to), up(to)] {
                assert_eq!(chooser.handle(&event, view, insets).1, None);
            }
            assert!(near(chooser.scroll, 120.0), "{}", chooser.scroll);
            assert_eq!(chooser.chosen().len(), 60);
        }
    }

    #[test]
    fn previews_fill_in_as_they_arrive() {
        // Act, Assert: asked in order; one that fails stays ticked.
        let mut rig = Rig::new("previews");
        let doc = rig.choosing(PdfEntry::Drawings, 3);
        rig.step();
        let request = |page| PdfPageRequest {
            doc,
            page,
            scale: PdfScale::Preview,
        };
        assert_eq!(rig.platform.asked, [0, 1, 2].map(request));
        assert!(rig.platform.pdf.next_page().is_some());
        let _ = rig
            .platform
            .pdf
            .deliver_page(doc.get(), Err(PdfFailure::Damaged));
        rig.step();
        assert_eq!(rig.chooser().chosen(), [0, 1, 2]);

        // Act, Assert: one texture a frame.
        let mut ctx = RenderCtx::new(RecordingGpu::new());
        let mut previews = PdfPreviews::new();
        let decoded = |page| must(image(page).decode().ok(), "pixels");
        let mut ready = VecDeque::from([(1, decoded(1)), (2, decoded(2))]);
        for left in [1, 0] {
            assert!(previews.step(&mut ctx, doc, &mut ready));
            assert_eq!((ready.len(), previews.len()), (left, 2 - left));
        }
        assert!(!previews.step(&mut ctx, doc, &mut ready));

        // Act, Assert: another document starts with none.
        previews.step(&mut ctx, doc_id(), &mut ready);
        assert_eq!(previews.len(), 0);
    }

    // ---- AC-3 where the pages go --------------------------------------------

    #[test]
    fn pages_go_to_a_new_drawing() {
        for taken in [false, true] {
            let mut rig = Rig::new(&format!("new-{taken}"));
            rig.shell.drawings = Some(DrawingsScreen::new(&rig.files, rig.store.path()));
            draw(&mut rig.editor);
            let before = rig.editor.file().to_text();
            if taken {
                let path = rig.files.join("Lista 3.draw");
                fs::write(path, Editor::new().file().to_text())
                    .unwrap_or_else(|err| panic!("taken: {err}"));
            }
            let expected = crate::shell::drawings::free_path(&rig.files, "Lista 3");

            rig.importing(PdfEntry::Drawings, 1);
            rig.arrive(1);

            assert_eq!(rig.store.path(), Some(expected.as_path()));
            assert_eq!(rig.shell.drawings, None);
            assert_eq!(sources(&rig.editor), [1]);
            let old = fs::read_to_string(rig.files.join("A.draw"));
            assert_eq!(old.ok(), Some(before));
        }
    }

    #[test]
    fn pages_go_after_the_current_page() {
        // Act, Assert: the page with a shape stays, the PDF comes after it.
        let mut rig = Rig::new("this");
        let path = rig.store.path().map(PathBuf::from);
        rig.importing(PdfEntry::Canvas, 2);
        rig.arrive(1);
        rig.arrive(2);
        assert_eq!(sources(&rig.editor), [0, 1, 2]);
        assert_eq!(rig.store.path().map(PathBuf::from), path);

        // Act, Assert: a blank current page is used, the blank one after it not.
        let mut editor = Editor::new();
        editor.apply(Command::GoToPage(1));
        editor.apply(Command::GoToPage(0));
        let mut import = import(2, 0);
        for page in [0, 1] {
            assert!(place(
                &mut editor,
                &mut import,
                image(page),
                Camera::default()
            ));
        }
        assert_eq!(sources(&editor), [1, 2, 0]);
        assert_eq!((import.done, import.next_at), (2, 2));
    }

    #[test]
    fn more_pages_than_fit_are_cut_with_a_message() {
        let mut editor = Editor::new();
        editor.apply(Command::GoToPage(PAGE_LIMIT - 2));
        let chosen = [3, 4, 5, 6, 7];

        // Assert: the blank current page and one more.
        let (pages, message) = pages_that_fit(&chosen, &editor, PdfTarget::ThisDrawing);
        assert_eq!(pages, [3, 4]);
        let message = must(message, "message");
        assert!(message.contains('2') && message.contains('5'), "{message}");

        let new = pages_that_fit(&chosen, &editor, PdfTarget::NewDrawing);
        assert_eq!(new, (chosen.to_vec(), None));
        let many: Vec<usize> = (0..=PAGE_LIMIT).collect();
        let (pages, message) = pages_that_fit(&many, &editor, PdfTarget::NewDrawing);
        assert_eq!(pages.len(), PAGE_LIMIT);
        assert!(message.is_some());
    }

    // ---- AC-4 the page ------------------------------------------------------

    #[test]
    fn pdf_page_view_leaves_room_in_landscape() {
        let insets = SafeInsets {
            top: 24.0,
            ..SafeInsets::default()
        };
        let on_screen = |page: Aabb, view: Vec2, dock| {
            let camera = pdf_page_view(page, view, insets, dock);
            let corners = [page.min, page.max].map(|corner| camera.world_to_screen(corner));
            Aabb::from_corners(corners[0], corners[1])
        };
        let page = |height| Aabb::from_corners(Vec2::ZERO, Vec2::new(PAGE_WIDTH, height));
        for dock in [DockEdge::Top, DockEdge::Left, DockEdge::Right] {
            // Assert: landscape, a page of a list and a slide.
            let safe = safe_rect(VIEW, insets);
            for height in [679.0, 270.0] {
                let found = on_screen(page(height), VIEW, dock);
                assert!(inside(safe, found), "{dock:?} {found:?}");
                assert!(safe.max.x - found.max.x >= 0.35 * safe.width(), "{found:?}");
                match dock {
                    DockEdge::Top => assert!(found.min.y >= safe.min.y + 71.9),
                    DockEdge::Left => assert!(found.min.x >= safe.min.x + 71.9),
                    DockEdge::Right => assert!(found.max.x <= safe.max.x - 71.9),
                }
            }

            // Assert: portrait.
            let view = Vec2::new(800.0, 1280.0);
            let safe = safe_rect(view, insets);
            let found = on_screen(page(679.0), view, dock);
            let margins = if dock == DockEdge::Top { 32.0 } else { 88.0 };
            assert!(near(found.width(), safe.width() - margins), "{found:?}");
            assert!(found.min.y >= safe.min.y && found.min.y < safe.center().y);
        }
        let bad = Vec2::new(f32::NAN, 800.0);
        for (page, view) in [
            (page(679.0), Vec2::ZERO),
            (page(679.0), bad),
            (page(0.0), VIEW),
        ] {
            let camera = pdf_page_view(page, view, SafeInsets::default(), DockEdge::Top);
            assert_eq!(camera, Camera::default());
        }
    }

    #[test]
    fn pdf_page_is_locked_dark_and_has_its_source() {
        let image = image(6);
        assert!(image.is_locked() && image.is_dark());
        let source = PageSource {
            name: NAME.to_owned(),
            page: 7,
        };
        assert_eq!(image.source(), Some(&source));
        let bounds = image.bounds();
        assert_eq!(bounds.min, Vec2::ZERO);
        assert!(near(bounds.width(), 480.0) && near(bounds.height(), 680.0));
        assert!(pdf_page_image(b"no image".to_vec(), NAME, 0).is_err());
    }

    // ---- AC-5 progress ------------------------------------------------------

    #[test]
    fn writing_starts_before_the_last_page() {
        let mut rig = Rig::new("writing");
        let doc = rig.importing(PdfEntry::Drawings, 3);
        rig.arrive(1);
        draw(&mut rig.editor);
        rig.arrive(2);
        assert!(rig.platform.closed.is_empty());
        rig.arrive(3);

        assert_eq!(sources(&rig.editor), [1, 2, 3]);
        assert_eq!((rig.editor.page(), rig.editor.document().len()), (0, 1));
        assert!(rig.editor.apply(Command::Undo));
        assert_eq!(rig.editor.document().len(), 0);
        assert_eq!(sources(&rig.editor), [1, 2, 3]);
        rig.step();
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        assert_eq!(rig.platform.closed, [doc]);
    }

    #[test]
    fn a_page_waits_for_the_gesture_and_the_text() {
        let mut rig = Rig::new("waits");
        rig.importing(PdfEntry::Canvas, 2);
        rig.editor.apply(Command::SetTool(Tool::Rect));
        rig.editor.handle(down(Vec2::new(600.0, 320.0)));
        rig.editor.handle(moved(Vec2::new(700.0, 460.0)));
        assert!(rig.editor.active_gesture().is_some());
        rig.deliver(true);
        rig.wait();
        assert_eq!(sources(&rig.editor), [0]);
        assert!(rig.editor.active_gesture().is_some());
        rig.editor.handle(up(Vec2::new(700.0, 460.0)));
        rig.until("page 1", |rig| sources(&rig.editor) == [0, 1]);

        rig.editor.apply(Command::Cancel);
        rig.editor.apply(Command::SetTool(Tool::Text));
        rig.editor.handle(down(Vec2::new(900.0, 600.0)));
        rig.editor.handle(up(Vec2::new(900.0, 600.0)));
        assert!(rig.editor.text_edit().is_some());
        rig.deliver(true);
        rig.wait();
        assert_eq!(sources(&rig.editor), [0, 1]);
        assert!(rig.editor.text_edit().is_some());
        rig.editor.apply(Command::Cancel);
        rig.until("page 2", |rig| sources(&rig.editor) == [0, 1, 2]);
    }

    #[test]
    fn stopping_keeps_the_pages_that_arrived() {
        let mut rig = Rig::new("stop");
        let doc = rig.importing(PdfEntry::Drawings, 3);
        rig.arrive(1);
        rig.deliver(true);
        rig.shell.pdf_closing = rig.shell.pdf.stop();
        assert_eq!(rig.shell.pdf_closing, Some(doc));
        rig.wait();
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        assert_eq!(rig.shell.pdf_closing, None);
        assert_eq!(rig.platform.closed, [doc]);
        assert_eq!(sources(&rig.editor), [1]);
        assert!(!rig.desk.is_working());
        assert_eq!(PdfFlow::Idle.stop(), None);
    }

    #[test]
    fn a_failed_page_is_skipped_and_named() {
        let mut rig = Rig::new("failed");
        rig.importing(PdfEntry::Drawings, 3);
        rig.arrive(1);
        rig.deliver(false);
        rig.step();
        rig.arrive(3);
        rig.step();
        assert_eq!(sources(&rig.editor), [1, 3]);
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        let (kind, text) = rig.text();
        assert!(kind == MessageKind::Failed && text.contains('2'), "{text}");
    }

    #[test]
    fn opening_another_drawing_stops_the_import() {
        let mut rig = Rig::new("another");
        let a = rig.files.join("A.draw");
        let b = rig.files.join("B.draw");
        let typed = "B".to_owned();
        let importing = PdfFlow::Importing(import(3, 1));

        // Act, Assert: a new name is the same drawing.
        for request in [
            ScreenRequest::RenameOpen { typed },
            ScreenRequest::Rename {
                path: b,
                typed: "A".to_owned(),
            },
        ] {
            rig.shell.pdf = importing.clone();
            rig.serve(request);
            assert_eq!(rig.shell.pdf, importing);
            assert_eq!(rig.shell.pdf_closing, None);
        }

        // Act, Assert
        for request in [
            ScreenRequest::New,
            ScreenRequest::Open(a.clone()),
            ScreenRequest::Delete(a),
        ] {
            let flow = PdfFlow::Importing(import(3, 1));
            rig.shell.pdf = flow.clone();
            rig.serve(request.clone());
            assert_eq!(rig.shell.pdf, PdfFlow::Idle, "{request:?}");
            assert_eq!(rig.shell.pdf_closing.take(), flow.clone().stop());
        }
    }

    #[test]
    fn pages_follow_the_last_one_when_the_user_moves_it() {
        use crate::core::command::PageAction::{Delete, MoveEarlier};
        let camera = Camera::default;
        for (action, expected) in [
            // `[0, 1]` becomes `[1, 0]`; the next page goes after page 1.
            (MoveEarlier, vec![1, 2, 0]),
            // It is gone: the remembered place, kept in range.
            (Delete, vec![0, 2]),
        ] {
            let mut editor = Editor::new();
            draw(&mut editor);
            let mut import = import(2, 1);
            assert!(place(&mut editor, &mut import, image(0), camera()));
            assert_eq!((import.done, import.next_at), (1, 2));
            assert!(editor.apply(Command::Page(action, Some(1))));
            assert!(place(&mut editor, &mut import, image(1), camera()));
            assert_eq!(sources(&editor), expected, "{action:?}");
        }
    }
}
