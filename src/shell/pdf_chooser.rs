//! Solving a list in PDF: its pages are chosen, then they join a drawing one
//! at a time (ADR-T254-1).

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

use draw_gfx::gpu::Gpu;
use draw_sys::android::incoming::IncomingFile;
use draw_sys::android::lifecycle::SafeInsets;
use draw_sys::android::pdf::{PdfError, PdfEvent, PdfId, PdfInfo, PdfPageRequest, PdfScale};
use draw_sys::platform::Platform;

use crate::core::background::{BackgroundError, BackgroundImage, DecodedImage, PageSource};
use crate::core::camera::Camera;
use crate::core::command::{Command, Tool};
use crate::core::document::Document;
use crate::core::editor::{Editor, PAGE_LIMIT};
use crate::core::geom::{Aabb, Vec2};
use crate::core::image::ImageData;
use crate::core::input::{InputEvent, PointerButton};
use crate::shell::app::TabletShell;
use crate::shell::drawing_store::DrawingStore;
use crate::shell::drawings;
use crate::shell::drawings_screen::{boxed, centred, cut, label, upload};
use crate::shell::message::{Message, MessageAction};
use crate::shell::pdf_source::PdfSource;
use crate::shell::render::hex_color;
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::{DockEdge, safe_rect};
use crate::shell::ui_shapes;
use crate::theme;

/// Margin of the chooser and of the view of a page, in dp.
pub(super) const MARGIN: f32 = 16.0;
/// Margin of the view of a page on the side of the dock.
pub(super) const DOCK_MARGIN: f32 = 72.0;
/// How much of a landscape window the page may reach to the right.
const PAGE_SHARE: f32 = 0.62;
/// Space between targets.
const GAP: f32 = 12.0;
/// Height of a button.
const BUTTON: f32 = 48.0;
/// Width of *All* and *None*.
const SMALL: f32 = 80.0;
/// The narrowest card before the grid takes one column less.
const CARD_WIDTH: f32 = 180.0;
/// A finger that moved more than this scrolls.
const DRAG_SLOP: f32 = 8.0;
/// Size of the text.
const TEXT_PX: u16 = 16;

/// The width of a PDF page on the canvas, in world units.
pub const PAGE_WIDTH: f32 = 480.0;

/// Where a PDF was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfEntry {
    /// *Open PDF* on the Drawings screen.
    Drawings,
    /// *Add PDF pages* in the drawing menu.
    Canvas,
    /// Another app gave it to draw (T264).
    Received,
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
        let ticked = vec![true; info.pages.len()];
        let target = match entry {
            PdfEntry::Drawings | PdfEntry::Received => PdfTarget::NewDrawing,
            PdfEntry::Canvas => PdfTarget::ThisDrawing,
        };
        Self {
            doc,
            info,
            ticked,
            target,
            scroll: 0.0,
            press: None,
        }
    }

    /// The ticked pages, from 0, in order.
    #[must_use]
    pub fn chosen(&self) -> Vec<usize> {
        let ticked = self.ticked.iter().enumerate();
        ticked
            .filter_map(|(page, &on)| on.then_some(page))
            .collect()
    }

    /// Handles an event: whether to draw again, and what is asked for.
    pub fn handle(
        &mut self,
        event: &InputEvent,
        viewport: Vec2,
        insets: SafeInsets,
    ) -> (bool, Option<ChooserRequest>) {
        match *event {
            InputEvent::PointerDown {
                pos,
                button: PointerButton::Left,
                ..
            } => {
                self.press = Some(Press {
                    start: pos,
                    scroll: self.scroll,
                    moved: false,
                });
                (false, None)
            }
            InputEvent::PointerMove { pos, .. } => {
                let found = layout(self, viewport, insets);
                let Some(press) = &mut self.press else {
                    return (false, None);
                };
                press.moved |= (pos - press.start).length() > DRAG_SLOP;
                if !press.moved || !found.clip.contains(press.start) {
                    return (false, None);
                }
                let scroll = press.scroll + press.start.y - pos.y;
                self.scroll = scroll.clamp(0.0, found.max_scroll);
                (true, None)
            }
            InputEvent::PointerUp {
                pos,
                button: PointerButton::Left,
                ..
            } => match self.press.take() {
                Some(press) if !press.moved => (true, self.tap(pos, viewport, insets)),
                _ => (false, None),
            },
            InputEvent::PointerDown { .. }
            | InputEvent::PointerUp { .. }
            | InputEvent::Scroll { .. }
            | InputEvent::KeyDown { .. }
            | InputEvent::KeyUp { .. }
            | InputEvent::Char { .. }
            | InputEvent::Pressure { .. }
            | InputEvent::Paste(_)
            | InputEvent::PasteGrid(_)
            | InputEvent::Resize { .. } => (false, None),
        }
    }

    fn tap(&mut self, pos: Vec2, viewport: Vec2, insets: SafeInsets) -> Option<ChooserRequest> {
        let found = layout(self, viewport, insets);
        let card = found.cards.iter().find(|(_, card)| card.contains(pos));
        if let Some(&(page, _)) = card.filter(|_| found.clip.contains(pos)) {
            if let Some(ticked) = self.ticked.get_mut(page) {
                *ticked = !*ticked;
            }
        } else if found.all.contains(pos) {
            self.ticked.fill(true);
        } else if found.none.contains(pos) {
            self.ticked.fill(false);
        } else if found.new_drawing.contains(pos) {
            self.target = PdfTarget::NewDrawing;
        } else if found.this_drawing.contains(pos) {
            self.target = PdfTarget::ThisDrawing;
        } else if found.cancel.contains(pos) {
            return Some(ChooserRequest::Cancel);
        } else if found.confirm.contains(pos) && self.ticked.contains(&true) {
            return Some(ChooserRequest::Confirm);
        }
        None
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
    let frame = safe_rect(viewport, insets);
    let (left, right) = (frame.min.x + MARGIN, frame.max.x - MARGIN);
    let width = (right - left).max(0.0);
    let button = |x: f32, y: f32, width: f32| {
        Aabb::from_corners(Vec2::new(x, y), Vec2::new(x + width, y + BUTTON))
    };
    let header = frame.min.y + GAP;
    let targets = header + BUTTON + GAP;
    let footer = frame.max.y - GAP - BUTTON;
    let half = ((width - GAP) * 0.5).clamp(0.0, 200.0);
    let clip = Aabb::from_corners(
        Vec2::new(left, targets + BUTTON + GAP),
        Vec2::new(right, (footer - GAP).max(targets + BUTTON + GAP)),
    );

    let columns = ((width + GAP) / (CARD_WIDTH + GAP)).floor().max(2.0);
    let card_width = ((width - GAP * (columns - 1.0)) / columns).max(0.0);
    let card = Vec2::new(card_width, card_width * 1.3);
    let columns = columns as usize;
    let pages = chooser.info.pages.len();
    let content = pages.div_ceil(columns) as f32 * (card.y + GAP) - GAP;
    let max_scroll = (content - clip.height()).max(0.0);
    let scroll = chooser.scroll.clamp(0.0, max_scroll);
    let cards = (0..pages)
        .filter_map(|page| {
            let cell = Vec2::new((page % columns) as f32, (page / columns) as f32);
            let min = Vec2::new(
                left + cell.x * (card.x + GAP),
                clip.min.y + cell.y * (card.y + GAP) - scroll,
            );
            let place = Aabb::from_corners(min, min + card);
            let shows = place.max.y > clip.min.y && place.min.y < clip.max.y;
            shows.then_some((page, place))
        })
        .collect();

    ChooserLayout {
        frame,
        clip,
        max_scroll,
        cards,
        all: button(right - 2.0 * SMALL - GAP, header, SMALL),
        none: button(right - SMALL, header, SMALL),
        new_drawing: button(left, targets, half),
        this_drawing: button(left + half + GAP, targets, half),
        cancel: button(left, footer, 140.0),
        confirm: button(right - 220.0, footer, 220.0),
    }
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
    /// One page, from 0, is on its way to the session (T232).
    Lending(PdfId, usize),
}

impl PdfFlow {
    /// Goes to [`PdfFlow::Idle`] and returns the document to close.
    pub fn stop(&mut self) -> Option<PdfId> {
        match std::mem::take(self) {
            Self::Idle => None,
            Self::Opening(doc, _) | Self::Lending(doc, _) => Some(doc),
            Self::Choosing(chooser) => Some(chooser.doc),
            Self::Importing(import) => Some(import.doc),
        }
    }
}

/// The pages of `chosen` that fit the target, and the message when some do not.
#[must_use]
pub fn pages_that_fit(
    chosen: &[usize],
    editor: &Editor,
    target: PdfTarget,
) -> (Vec<usize>, Option<String>) {
    let room = match target {
        PdfTarget::NewDrawing => PAGE_LIMIT,
        PdfTarget::ThisDrawing => {
            let blank = usize::from(*editor.document() == Document::new());
            PAGE_LIMIT.saturating_sub(editor.page_count()) + blank
        }
    };
    if chosen.len() <= room {
        return (chosen.to_vec(), None);
    }
    let message = format!(
        "Only {room} of {} pages fit: a drawing has at most {PAGE_LIMIT}",
        chosen.len()
    );
    (chosen.iter().copied().take(room).collect(), Some(message))
}

/// The camera that shows `page` with room to write beside it.
#[must_use]
pub fn pdf_page_view(page: Aabb, viewport: Vec2, insets: SafeInsets, dock: DockEdge) -> Camera {
    let positive = |size: Vec2| size.is_finite() && size.x > 0.0 && size.y > 0.0;
    let size = Vec2::new(page.width(), page.height());
    if !positive(viewport) || !positive(size) || !page.min.is_finite() {
        return Camera::default();
    }
    let safe = safe_rect(viewport, insets);
    let margin = |side| if dock == side { DOCK_MARGIN } else { MARGIN };
    let left = margin(DockEdge::Left);
    let top = margin(DockEdge::Top);
    let width = safe.width() - left - margin(DockEdge::Right);
    let zoom = if safe.width() > safe.height() {
        let beside = safe.width() * PAGE_SHARE - left;
        ((safe.height() - top - MARGIN) / size.y).min(beside / size.x)
    } else {
        width / size.x
    };
    if zoom <= 0.0 {
        return Camera::default();
    }
    let corner = safe.min + Vec2::new(left, top);
    Camera::new(page.min - corner / zoom, zoom)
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
    // Its own width gives the scale. Android or draw has just made the file,
    // so it is checked and not decoded (ADR-T274-1).
    let width = ImageData::from_stored(png.clone())?.width();
    let scale = PAGE_WIDTH / width as f32;
    let source = PageSource {
        name: name.to_owned(),
        page: u32::try_from(page.saturating_add(1)).unwrap_or(u32::MAX),
    };
    let image = BackgroundImage::from_stored(png, Vec2::ZERO, scale, true)?;
    Ok(image.with_dark(true).with_source(Some(source)))
}

/// Puts the next page of `import` in the drawing; `false` when it does not fit.
pub fn place(
    editor: &mut Editor,
    import: &mut PdfImport,
    image: BackgroundImage,
    camera: Camera,
) -> bool {
    let Some(&page) = import.pages.get(import.done) else {
        return false;
    };
    let none_placed = import.done == import.failed.len();
    let mut at = import.next_at.min(editor.page_count());
    // The user may have moved the last page placed: follow it.
    let last = import.pages[..import.done]
        .iter()
        .rev()
        .find(|page| !import.failed.contains(page));
    if let Some(&last) = last {
        let is_last = |place: &usize| {
            let image = editor.page_document(*place).and_then(Document::background);
            image
                .and_then(BackgroundImage::source)
                .is_some_and(|source| {
                    source.name == import.name && source.page as usize == last + 1
                })
        };
        let expected = at.checked_sub(1).filter(is_last);
        if let Some(found) = expected.or_else(|| (0..editor.page_count()).find(is_last)) {
            at = found + 1;
        }
    }
    let fills = none_placed && at == editor.page() && *editor.document() == Document::new();
    let placed = if fills {
        editor.fill_blank_page(at, image, camera)
    } else {
        editor.insert_image_page(at, image, camera)
    };
    if placed {
        debug_assert!(page < usize::MAX);
        import.done += 1;
        import.next_at = at + 1;
    }
    placed
}

/// A file the worker reads for [`PdfDesk`].
#[derive(Debug)]
struct Job {
    doc: PdfId,
    page: usize,
    scale: PdfScale,
    /// The name of the PDF, for a large page.
    name: String,
    /// `None` for a page that was not drawn.
    path: Option<PathBuf>,
}

/// What the worker made of a [`Job`].
#[derive(Debug)]
enum Done {
    Preview(PdfId, usize, Option<DecodedImage>),
    Page(PdfId, usize, Option<BackgroundImage>),
}

fn work(job: Job) -> Done {
    let png = job.path.and_then(|path| std::fs::read(path).ok());
    match job.scale {
        PdfScale::Preview => {
            let image = png.and_then(|png| BackgroundImage::from_png(png, Vec2::ZERO, 1.0).ok());
            let pixels = image.and_then(|image| image.decode().ok());
            Done::Preview(job.doc, job.page, pixels)
        }
        PdfScale::Page => {
            let image = png.and_then(|png| pdf_page_image(png, &job.name, job.page).ok());
            Done::Page(job.doc, job.page, image)
        }
    }
}

/// The thread that reads the files of the pages, one at a time.
#[derive(Debug)]
struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl Worker {
    /// `None` when no thread can be started.
    fn start() -> Option<Self> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, done) = mpsc::channel();
        thread::Builder::new()
            .name("pdf-pages".to_owned())
            .spawn(move || {
                for job in inbox {
                    if outbox.send(work(job)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { jobs, done })
    }
}

/// What the loop keeps to serve a PDF.
#[derive(Debug)]
pub struct PdfDesk {
    source: PdfSource,
    /// Decoded previews that wait to be uploaded, by page.
    pub ready: VecDeque<(usize, DecodedImage)>,
    /// Started with the first file.
    worker: Option<Worker>,
    /// Jobs the worker has not answered.
    pending: usize,
    /// Large pages that wait to be placed, in order.
    waiting: VecDeque<(PdfId, usize, Option<BackgroundImage>)>,
    /// Said when the import ends: not all chosen pages fit.
    cut: Option<String>,
    /// The page that the session asked for, or why there is none.
    lent: Option<Result<BackgroundImage, String>>,
    /// The name of the PDF that is lent.
    lent_name: String,
}

impl PdfDesk {
    /// A desk over the files of `files_dir`.
    #[must_use]
    pub fn new(files_dir: Option<&Path>) -> Self {
        Self {
            source: PdfSource::new(files_dir),
            ready: VecDeque::new(),
            worker: None,
            pending: 0,
            waiting: VecDeque::new(),
            cut: None,
            lent: None,
            lent_name: String::new(),
        }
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
        let mut changed = self.close_asked(platform, shell);
        if let Some(entry) = shell.pdf_asked.take() {
            changed = true;
            let opened = if shell.pdf == PdfFlow::Idle {
                self.source.open(platform)
            } else {
                Err(PdfError::Busy)
            };
            match opened {
                Ok(doc) => shell.pdf = PdfFlow::Opening(doc, entry),
                Err(error) => fail(shell, &format!("Could not open a PDF: {error}"), now),
            }
        }
        match shell.pdf_answer.take() {
            Some(ChooserRequest::Cancel) => {
                changed = true;
                shell.pdf_closing = shell.pdf.stop();
                self.close_asked(platform, shell);
            }
            Some(ChooserRequest::Confirm) => {
                changed = true;
                self.confirm(platform, shell, store, editor, files_dir, now);
            }
            None => {}
        }
        while let Some(event) = self.source.poll(platform) {
            changed |= self.take_lending_event(platform, shell, &event)
                || self.take_event(platform, shell, event, now);
        }
        changed |= self.take_done(shell);
        self.place_lent(platform, shell);
        changed |= self.place_waiting(platform, shell, editor, now);
        // The progress goes away with the import, however it ended.
        let stale = shell
            .messages
            .message()
            .is_some_and(|message| message.action == Some(MessageAction::StopPdf));
        if stale && !matches!(shell.pdf, PdfFlow::Importing(_)) {
            shell.say_pdf(Message::done("PDF import stopped"), now);
            changed = true;
        }
        changed
    }

    /// Opens a PDF of another app: closes an open chooser, then goes on as if
    /// the person had chosen `file`. Says why when it does not start.
    pub fn open_file<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        file: &IncomingFile,
        now: Instant,
    ) {
        self.stop(platform, shell);
        match platform.open_pdf_file(file) {
            Ok(doc) => shell.pdf = PdfFlow::Opening(doc, PdfEntry::Received),
            Err(error) => fail(shell, &format!("Could not open the PDF: {error}"), now),
        }
    }

    /// Opens the PDF file `path` of the command line (T233). Says why when
    /// it does not start.
    pub fn open_path(&mut self, shell: &mut TabletShell, path: &Path, now: Instant) {
        match self.source.open_path(path) {
            Ok(doc) => shell.pdf = PdfFlow::Opening(doc, PdfEntry::Received),
            Err(error) => fail(shell, &format!("Could not open the PDF: {error}"), now),
        }
    }

    /// Reads page `page` (from 0) of `file` for the session, with no chooser
    /// and no previews. It arrives in [`PdfDesk::take_lent`], and the document
    /// is closed then (T232).
    ///
    /// # Errors
    /// The reason the opening did not start.
    pub fn lend<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        file: &IncomingFile,
        page: usize,
    ) -> Result<(), PdfError> {
        self.stop(platform, shell);
        self.lent = None;
        let doc = platform.open_pdf_file(file)?;
        shell.pdf = PdfFlow::Lending(doc, page);
        Ok(())
    }

    /// Ends [`PdfFlow::Lending`] with `lent`, and closes the document.
    fn end_lending<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        lent: Result<BackgroundImage, String>,
    ) {
        self.lent = Some(lent);
        if let Some(doc) = shell.pdf.stop() {
            self.close(platform, doc);
        }
    }

    /// Takes what happened to the PDF of the session; `false` when `event` is
    /// not about it.
    fn take_lending_event<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        event: &PdfEvent,
    ) -> bool {
        let PdfFlow::Lending(lending, page) = shell.pdf else {
            return false;
        };
        let failure = match event {
            PdfEvent::Opened { doc, info } if *doc == lending => {
                self.lent_name.clone_from(&info.name);
                let request = PdfPageRequest {
                    doc: lending,
                    page,
                    scale: PdfScale::Page,
                };
                if page >= info.pages.len() {
                    format!("it has no page {}", page + 1)
                } else if let Err(error) = self.source.request_page(platform, request) {
                    error.to_string()
                } else {
                    return true;
                }
            }
            PdfEvent::OpenCancelled { doc } if *doc == lending => "it was closed".to_owned(),
            PdfEvent::OpenFailed { doc, failure } if *doc == lending => failure.to_string(),
            PdfEvent::Opened { .. }
            | PdfEvent::OpenCancelled { .. }
            | PdfEvent::OpenFailed { .. }
            | PdfEvent::PageReady { .. }
            | PdfEvent::PageFailed { .. } => return false,
        };
        self.end_lending(platform, shell, Err(failure));
        true
    }

    /// Hands over the page of the session when it was read.
    fn place_lent<P: Platform>(&mut self, platform: &mut P, shell: &mut TabletShell) {
        let PdfFlow::Lending(lending, page) = shell.pdf else {
            return;
        };
        while let Some((doc, _, image)) = self.waiting.pop_front() {
            if doc == lending {
                let lent = image.ok_or_else(|| format!("page {} cannot be read", page + 1));
                self.end_lending(platform, shell, lent);
                return;
            }
        }
    }

    /// Takes the page that [`PdfDesk::lend`] asked for, once, or why it could
    /// not be had.
    pub fn take_lent(&mut self) -> Option<Result<BackgroundImage, String>> {
        self.lent.take()
    }

    /// Ends the flow and forgets what the shell asked of it (T264).
    pub(super) fn stop<P: Platform>(&mut self, platform: &mut P, shell: &mut TabletShell) {
        self.close_asked(platform, shell);
        shell.pdf_closing = shell.pdf.stop();
        self.close_asked(platform, shell);
        shell.pdf_asked = None;
        shell.pdf_answer = None;
    }

    /// Whether the loop has to come back.
    #[must_use]
    pub fn is_working(&self) -> bool {
        self.pending > 0 || !self.ready.is_empty() || self.source.is_working()
    }

    /// Closes the document that the shell gave up.
    fn close_asked<P: Platform>(&mut self, platform: &mut P, shell: &mut TabletShell) -> bool {
        let Some(doc) = shell.pdf_closing.take() else {
            return false;
        };
        self.close(platform, doc);
        true
    }

    fn close<P: Platform>(&mut self, platform: &mut P, doc: PdfId) {
        self.source.close(platform, doc);
        self.ready.clear();
        self.waiting.clear();
    }

    fn confirm<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        store: Option<&mut DrawingStore>,
        editor: &mut Editor,
        files_dir: Option<&Path>,
        now: Instant,
    ) {
        let PdfFlow::Choosing(chooser) = &shell.pdf else {
            return;
        };
        let (doc, name) = (chooser.doc, chooser.info.name.clone());
        // With no drawing store there is no other drawing to go to (T233).
        let target = if store.is_some() {
            chooser.target
        } else {
            PdfTarget::ThisDrawing
        };
        let (pages, cut) = pages_that_fit(&chooser.chosen(), editor, target);
        if pages.is_empty() {
            if let Some(cut) = cut {
                fail(shell, &cut, now);
            }
            return;
        }
        if target == PdfTarget::NewDrawing
            && let Err(reason) = new_drawing(store, editor, files_dir, &name)
        {
            fail(shell, &reason, now);
            return;
        }
        shell.drawings = None;
        let blank = *editor.document() == Document::new();
        let next_at = editor.page() + usize::from(!blank);
        for &page in &pages {
            let request = PdfPageRequest {
                doc,
                page,
                scale: PdfScale::Page,
            };
            if self.source.request_page(platform, request).is_err() {
                // Counted as failed, in its turn.
                self.waiting.push_back((doc, page, None));
            }
        }
        self.ready.clear();
        self.cut = cut;
        shell.say_pdf(Message::pdf_progress(1, pages.len()), now);
        shell.pdf = PdfFlow::Importing(PdfImport {
            doc,
            name,
            pages,
            done: 0,
            failed: Vec::new(),
            next_at,
        });
    }

    fn take_event<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        event: PdfEvent,
        now: Instant,
    ) -> bool {
        match event {
            PdfEvent::Opened { doc, info } => {
                let PdfFlow::Opening(opening, entry) = shell.pdf else {
                    return false;
                };
                if opening != doc {
                    return false;
                }
                for page in 0..info.pages.len() {
                    let request = PdfPageRequest {
                        doc,
                        page,
                        scale: PdfScale::Preview,
                    };
                    // A preview that cannot be asked keeps its number.
                    let _ = self.source.request_page(platform, request);
                }
                shell.pdf = PdfFlow::Choosing(PdfChooser::new(doc, info, entry));
            }
            PdfEvent::OpenCancelled { doc } => {
                if !matches!(shell.pdf, PdfFlow::Opening(opening, _) if opening == doc) {
                    return false;
                }
                shell.pdf = PdfFlow::Idle;
                self.close(platform, doc);
            }
            PdfEvent::OpenFailed { doc, failure } => {
                if !matches!(shell.pdf, PdfFlow::Opening(opening, _) if opening == doc) {
                    return false;
                }
                shell.pdf = PdfFlow::Idle;
                self.close(platform, doc);
                fail(shell, &format!("Could not open the PDF: {failure}"), now);
            }
            PdfEvent::PageReady { request, path } => self.send(shell, request, Some(path)),
            PdfEvent::PageFailed { request, .. } => self.send(shell, request, None),
        }
        true
    }

    /// Gives the file of a page to the worker, when somebody still wants it.
    fn send(&mut self, shell: &TabletShell, request: PdfPageRequest, path: Option<PathBuf>) {
        let PdfPageRequest { doc, page, scale } = request;
        let name = match (&shell.pdf, scale) {
            (PdfFlow::Choosing(chooser), PdfScale::Preview) if chooser.doc == doc => String::new(),
            (PdfFlow::Importing(import), PdfScale::Page) if import.doc == doc => {
                import.name.clone()
            }
            (PdfFlow::Lending(lending, _), PdfScale::Page) if *lending == doc => {
                self.lent_name.clone()
            }
            _ => return,
        };
        let job = Job {
            doc,
            page,
            scale,
            name,
            path,
        };
        if self.worker.is_none() {
            self.worker = Worker::start();
        }
        match &self.worker {
            Some(worker) if worker.jobs.send(job).is_ok() => self.pending += 1,
            _ if scale == PdfScale::Page => self.waiting.push_back((doc, page, None)),
            _ => {}
        }
    }

    /// Takes what the worker made.
    fn take_done(&mut self, shell: &TabletShell) -> bool {
        let mut changed = false;
        while let Some(done) = self
            .worker
            .as_ref()
            .and_then(|worker| worker.done.try_recv().ok())
        {
            self.pending = self.pending.saturating_sub(1);
            match done {
                Done::Preview(doc, page, Some(pixels)) => {
                    if matches!(&shell.pdf, PdfFlow::Choosing(chooser) if chooser.doc == doc) {
                        self.ready.push_back((page, pixels));
                        changed = true;
                    }
                }
                Done::Preview(..) => {}
                Done::Page(doc, page, image) => self.waiting.push_back((doc, page, image)),
            }
        }
        changed
    }

    /// Places the pages that wait, unless a gesture or a text edit is open.
    fn place_waiting<P: Platform>(
        &mut self,
        platform: &mut P,
        shell: &mut TabletShell,
        editor: &mut Editor,
        now: Instant,
    ) -> bool {
        let mut changed = false;
        while editor.active_gesture().is_none() && editor.text_edit().is_none() {
            let PdfFlow::Importing(import) = &mut shell.pdf else {
                break;
            };
            let Some((doc, page, image)) = self.waiting.pop_front() else {
                break;
            };
            if doc != import.doc {
                continue;
            }
            changed = true;
            let full = if let Some(image) = image {
                let camera = pdf_page_view(
                    image.bounds(),
                    editor.viewport(),
                    shell.insets,
                    shell.ui.dock_edge,
                );
                !place(editor, import, image, camera)
            } else {
                import.failed.push(page);
                import.done += 1;
                false
            };
            let (done, total) = (import.done, import.pages.len());
            if !full && done < total {
                shell.say_pdf(Message::pdf_progress(done + 1, total), now);
                continue;
            }
            let failed: Vec<String> = import
                .failed
                .iter()
                .map(|page| (page + 1).to_string())
                .collect();
            let added = done - failed.len();
            let cut = self.cut.take();
            shell.pdf = PdfFlow::Idle;
            self.close(platform, doc);
            if full {
                fail(shell, "The drawing has no room for more pages", now);
            } else if !failed.is_empty() {
                let text = format!("Could not add page {} of the PDF", failed.join(", "));
                fail(shell, &text, now);
            } else if let Some(cut) = cut {
                fail(shell, &cut, now);
            } else {
                shell.say_pdf(Message::done(format!("Pages added: {added}")), now);
            }
        }
        changed
    }
}

fn fail(shell: &mut TabletShell, text: &str, now: Instant) {
    shell.say_pdf(Message::failed(text), now);
}

/// Opens a new drawing named after the PDF `name`.
fn new_drawing(
    store: Option<&mut DrawingStore>,
    editor: &mut Editor,
    files_dir: Option<&Path>,
    name: &str,
) -> Result<(), String> {
    let (Some(store), Some(dir)) = (store, files_dir) else {
        return Err("No folder for drawings".to_owned());
    };
    store
        .switch(editor, None)
        .map_err(|error| error.to_string())?;
    editor.apply(Command::SetTool(Tool::Pen));
    let stem = match name
        .len()
        .checked_sub(4)
        .and_then(|at| name.split_at_checked(at))
    {
        Some((stem, end)) if end.eq_ignore_ascii_case(".pdf") => stem,
        _ => name,
    };
    let Some(stem) = drawings::safe_name(stem) else {
        return Ok(());
    };
    let path = drawings::free_path(dir, &stem);
    let free = path.file_stem().and_then(|stem| stem.to_str());
    store
        .rename_open(editor, free.unwrap_or(&stem))
        .map_err(|error| error.to_string())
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
        if self.doc != Some(doc) {
            self.textures.clear();
            self.doc = Some(doc);
        }
        let Some((page, image)) = ready.pop_front() else {
            return false;
        };
        let size = (image.width, image.height);
        let Some(texture) = upload(ctx, size, &image.rgba) else {
            return false;
        };
        self.textures.insert(page, texture);
        true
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
    let viewport = editor.viewport();
    let found = layout(chooser, viewport, insets);
    let background = hex_color(theme::CANVAS);
    let text = hex_color(theme::TOOLBAR_TEXT);
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    let screen = |height: f32| Aabb::from_corners(Vec2::ZERO, Vec2::new(viewport.x, height));
    ui_shapes::fill(ctx, screen(viewport.y), 0.0, background);
    for &(page, card) in &found.cards {
        boxed(ctx, card);
        if let Some(texture) = previews.textures.get(&page) {
            let inner = Vec2::new(card.width() - 12.0, card.height() - 36.0);
            let size = chooser.info.pages.get(page);
            let ratio = size.map_or(1.0, |size| size.height / size.width.max(1.0));
            let width = inner.x.min(inner.y / ratio.max(0.01));
            let min = Vec2::new(card.center().x - width * 0.5, card.min.y + 6.0);
            let shown = Aabb::from_corners(min, min + Vec2::new(width, width * ratio));
            ctx.draw_texture_quad(texture, shown, false);
        }
        let number = (page + 1).to_string();
        let middle = card.max.y - 16.0;
        label(ctx, &number, card.min.x + 12.0, middle, TEXT_PX, text);
        if chooser.ticked.get(page) == Some(&true) {
            ui_shapes::ring(ctx, card, 8.0, 3.0, accent);
            let min = card.max - Vec2::new(28.0, 26.0);
            let mark = Aabb::from_corners(min, min + Vec2::new(16.0, 16.0));
            ui_shapes::fill(ctx, mark, 4.0, accent);
        }
    }

    // The header and the footer cover the cards scrolled under them.
    ui_shapes::fill(ctx, screen(found.clip.min.y), 0.0, background);
    let footer = Aabb::from_corners(Vec2::new(0.0, found.clip.max.y), viewport);
    ui_shapes::fill(ctx, footer, 0.0, background);
    let count = chooser.chosen().len();
    let title = format!("{count} of {} pages", chooser.info.pages.len());
    let title = format!("{} · {title}", chooser.info.name);
    let x = found.clip.min.x;
    let title = cut(&title, TEXT_PX, (found.all.min.x - x - GAP).max(0.0));
    label(ctx, &title, x, found.all.center().y, TEXT_PX, text);

    let confirm = match chooser.target {
        PdfTarget::NewDrawing => "Create drawing".to_owned(),
        PdfTarget::ThisDrawing => format!("Add after page {}", editor.page() + 1),
    };
    let new = chooser.target == PdfTarget::NewDrawing;
    for (rect, name, on) in [
        (found.all, "All", false),
        (found.none, "None", false),
        (found.new_drawing, "New drawing", new),
        (found.this_drawing, "This drawing", !new),
        (found.cancel, "Cancel", false),
        (found.confirm, confirm.as_str(), false),
    ] {
        boxed(ctx, rect);
        if on {
            ui_shapes::ring(ctx, rect, 8.0, 2.0, accent);
        }
        let dim = count == 0 && rect == found.confirm;
        let color = if dim {
            hex_color(theme::MENU_DIM_TEXT)
        } else {
            text
        };
        centred(ctx, name, rect, color);
    }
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
        must(encode_png(60, 85, &vec![200; 60 * 85 * 4]).ok(), "PNG")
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

    /// T233 AC-2: the desktop interface has no store and no tablet interface.
    #[test]
    fn pdf_pages_go_to_the_open_drawing_without_a_store() {
        // Arrange: a blank drawing, as after `draw file.pdf`.
        let mut rig = Rig::new("no-store");
        rig.shell = TabletShell::new(false);
        rig.editor = Editor::new();
        rig.editor.handle(InputEvent::Resize { size: VIEW });
        rig.choosing(PdfEntry::Received, 2);

        // Act: the chooser takes the tap with the tablet interface off.
        let found = layout(rig.chooser(), VIEW, rig.shell.insets);
        rig.tap(found.confirm.center());
        assert_eq!(rig.shell.pdf_answer, Some(ChooserRequest::Confirm));
        rig.desk.step(
            &mut rig.platform,
            &mut rig.shell,
            None,
            &mut rig.editor,
            None,
            Instant::now(),
        );

        // Assert
        assert!(matches!(rig.shell.pdf, PdfFlow::Importing(_)));
        assert_eq!(rig.text().1, Message::pdf_progress(1, 2).text);
        rig.arrive(1);
        rig.arrive(2);
        assert_eq!(sources(&rig.editor), [1, 2]);
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        let expected = (MessageKind::Done, "Pages added: 2".to_owned());
        assert_eq!(rig.text(), expected);
        assert_eq!(rig.editor.document().len(), 0, "a tap drew on the canvas");
    }

    /// T233 AC-2: a PDF that cannot start says why and leaves no flow.
    #[cfg(not(feature = "pdf"))]
    #[test]
    fn pdf_path_without_the_feature_is_a_message() {
        let mut rig = Rig::new("no-feature");
        rig.shell = TabletShell::new(false);
        let path = rig.files.join("Lista.pdf");
        rig.desk.open_path(&mut rig.shell, &path, Instant::now());
        assert_eq!(rig.shell.pdf, PdfFlow::Idle);
        let expected = format!("Could not open the PDF: {}", PdfError::Unsupported);
        assert_eq!(rig.text(), (MessageKind::Failed, expected));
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
        assert_eq!(rig.platform.closed, []);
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
