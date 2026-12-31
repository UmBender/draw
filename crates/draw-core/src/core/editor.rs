//! The editor: owns all state and routes input to tools.
//!
//! [`Editor`] is the single object the shell talks to: it feeds
//! [`InputEvent`]s to [`Editor::handle`] and [`Command`]s (from the toolbar) to
//! [`Editor::apply`], then reads state back for drawing. Input is filtered at
//! the boundary: events with non-finite numbers are dropped, so tools only see
//! finite screen positions.
//!
//! Routing (ADR-T08-1): a middle drag, a left drag with the hand tool or with
//! `Space` held pans; a right drag erases from any tool; any other left drag
//! goes to the active tool. One gesture runs at a time; other buttons are
//! ignored until it ends. Keys go through the keymap, then [`Editor::apply`].
//!
//! Text edit mode (ADR-T29-2): while a text block is open, typed characters
//! and editing keys go to it and no key reaches the keymap; `Esc`, a press
//! outside the block or any applied command commits it as one undo step.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::background::BackgroundImage;
use crate::core::camera::Camera;
use crate::core::camera::{ZOOM_MAX, ZOOM_MIN};
use crate::core::clipboard::{self, Clipboard};
use crate::core::command::{Command, PageAction, Tool};
use crate::core::command_palette::CommandPalette;
use crate::core::document::{
    Document, Edit, IdSet, ShapeId, Transaction, tx_clear, tx_insert, tx_lock, tx_remove,
    tx_replace, tx_restack, tx_unlock_all,
};
use crate::core::file::{self, DocFile};
use crate::core::geom::{Aabb, Vec2};
use crate::core::history::History;
use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
use crate::core::keymap;
use crate::core::minimap::{self, Minimap};
use crate::core::numbering::{self, FIRST_NUMBER};
use crate::core::page_log::{PageEdit, PageLog};
use crate::core::palette::ColorId;
use crate::core::recognize;
use crate::core::shape::{CellStep, GRID_MAX_CELLS, Shape, Style, TextSlot, stepped_cells};
use crate::core::sheet::Sheet;
use crate::core::smoothing::SmoothingLevel;
use crate::core::snapshot::{self, Reader, Snapshot, SnapshotError, Writer};
use crate::core::tap::TapFilter;
use crate::core::tools::eraser::{self, EraserArea};
use crate::core::tools::grid::{TableError, TextTable};
use crate::core::tools::layout::{self, EdgeList, GraphError, PlotError, PointList};
use crate::core::tools::navigate::{self, Pan};
use crate::core::tools::text::{self, CaretMove, SelectBy, TextEdit, TextEnd};
use crate::core::tools::{Overlay, Phase, Pointer, ToolCtx, ToolStates, ToolView, select};
use crate::machine::{ClipboardOp, Effect, Gesture, Modal, Pages, Stage, View};

/// Stroke widths offered by `[` / `]`, in screen pixels, ascending.
pub const WIDTH_LADDER_PX: [f32; 10] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0];
/// Thinnest stroke width in screen pixels.
pub const MIN_WIDTH_PX: f32 = WIDTH_LADDER_PX[0];
/// Thickest stroke width in screen pixels.
pub const MAX_WIDTH_PX: f32 = WIDTH_LADDER_PX[WIDTH_LADDER_PX.len() - 1];
/// Stroke width of a new editor, in screen pixels.
pub const DEFAULT_WIDTH_PX: f32 = 3.0;
/// Free space kept around content by [`Command::FitView`], in pixels.
pub const FIT_MARGIN_PX: f32 = 32.0;

/// Columns and rows of a new editor's grids.
pub const DEFAULT_GRID_CELLS: u32 = 4;

/// Maps a key chord to a command; [`keymap::resolve`] by default.
pub type Keymap = fn(Key, Modifiers) -> Option<Command>;

/// Helper settings for new shapes: snapping, grid size and numbering
/// (ADR-T16-3). Only [`Editor::apply`] changes them.
// Each bool is an independent switch with its own key, not a hidden state.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Helpers {
    /// Smart snapping (round, sizes, alignment) is on.
    pub smart_snap: bool,
    /// Snapping to the world grid is on.
    pub grid_snap: bool,
    /// New rectangles and ellipses are numbered.
    pub numbering: bool,
    /// The first number is 0 instead of [`FIRST_NUMBER`] (ADR-T86-1).
    pub zero_based: bool,
    /// The number the next numbered shape gets, at least
    /// [`Self::first_number`].
    pub next_number: u32,
    /// Columns of new grids, in `1..=GRID_MAX_CELLS`.
    pub grid_cols: u32,
    /// Rows of new grids, in `1..=GRID_MAX_CELLS`.
    pub grid_rows: u32,
}

impl Helpers {
    /// The first number given out: 0 when zero-based, else [`FIRST_NUMBER`].
    #[must_use]
    pub const fn first_number(&self) -> u32 {
        if self.zero_based { 0 } else { FIRST_NUMBER }
    }
}

impl Default for Helpers {
    fn default() -> Self {
        Self {
            smart_snap: false,
            grid_snap: false,
            numbering: false,
            zero_based: false,
            next_number: FIRST_NUMBER,
            grid_cols: DEFAULT_GRID_CELLS,
            grid_rows: DEFAULT_GRID_CELLS,
        }
    }
}

/// Settings for new shapes. The width is in screen pixels; tools convert it
/// to world units with the zoom at creation time (ADR-0013). The helper
/// settings travel here so every tool sees them (ADR-T16-3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawStyle {
    /// Outline colour.
    pub color: ColorId,
    /// Outline width in screen pixels, one of [`WIDTH_LADDER_PX`].
    pub width_px: f32,
    /// Snapping, grid size and numbering.
    pub helpers: Helpers,
}

impl Default for DrawStyle {
    fn default() -> Self {
        Self {
            color: ColorId::INK,
            width_px: DEFAULT_WIDTH_PX,
            helpers: Helpers::default(),
        }
    }
}

/// The gesture in progress, as seen from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActiveGesture {
    /// Panning the view, by a drag on the canvas or in the minimap
    /// (ADR-T110-1).
    Pan,
    /// A tool gesture (`Eraser` for a right drag).
    Tool(Tool),
}

/// The most pages a drawing can have (ADR-T249-1).
pub const PAGE_LIMIT: usize = draw_types::ids::PAGE_LIMIT;

/// How many pages have a button and a key of their own: the strip of the
/// desktop, the tiles of the tablet drawer and `Alt+1` to `Alt+6`
/// (ADR-T125-1, ADR-T249-1).
pub const PAGE_BUTTONS: usize = 6;

/// The most pages that version 1 of the file and versions 2 and 3 of the
/// snapshot can hold (ADR-T249-1).
pub(crate) const FIXED_PAGES: usize = 6;

/// Stands for the content of a page: equal stamps mean equal content in the
/// whole process (T251).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PageStamp(u64);

impl PageStamp {
    /// A stamp that was never given before.
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// What one page owns besides the shapes: the state of a page that is not
/// the current one (ADR-T116-1).
#[derive(Debug, Clone)]
pub(crate) struct Page {
    doc: Document,
    history: History,
    camera: Camera,
    selection: Vec<ShapeId>,
    /// The auto-number counter of this page.
    next_number: u32,
    /// The stamp of `doc`. Not saved state.
    stamp: PageStamp,
}

impl PartialEq for Page {
    /// Compares everything but the stamp (T251).
    fn eq(&self, other: &Self) -> bool {
        self.doc == other.doc
            && self.history == other.history
            && self.camera == other.camera
            && self.selection == other.selection
            && self.next_number == other.next_number
    }
}

impl Page {
    /// An empty page whose numbering starts at `first_number`.
    fn fresh(first_number: u32) -> Self {
        Self {
            doc: Document::new(),
            history: History::new(),
            camera: Camera::default(),
            selection: Vec::new(),
            next_number: first_number,
            stamp: PageStamp::next(),
        }
    }

    /// A page that holds `doc` and is otherwise fresh.
    #[cfg(test)]
    pub(crate) fn with_document(doc: Document) -> Self {
        Self {
            doc,
            ..Self::fresh(FIRST_NUMBER)
        }
    }

    /// Whether a document file leaves this page out: nothing on it, the
    /// default view and the first number (ADR-T108-1).
    fn is_blank(&self) -> bool {
        self.doc == Document::new()
            && self.camera == Camera::default()
            && self.next_number <= FIRST_NUMBER
    }

    /// Estimated heap bytes: document, history and selection.
    pub(crate) fn heap_bytes(&self) -> usize {
        self.doc.heap_bytes()
            + self.history.bytes()
            + self.selection.capacity() * std::mem::size_of::<ShapeId>()
    }
}

/// All editor state: document, history, view, tools and settings.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct Editor {
    /// The current page's document, history, camera and selection live in
    /// the fields below; the other pages wait in `pages` (ADR-T116-1).
    /// The page region: the current index and one slot per page; the
    /// current page's slot and the slots of pages never touched are `None`
    /// (ADR-T135-1).
    pages: Pages,
    doc: Document,
    history: History,
    /// The view region: camera and selection of the current page.
    view: View,
    clipboard: Clipboard,
    tools: ToolStates,
    tool: Tool,
    style: DrawStyle,
    smoothing: SmoothingLevel,
    toolbar_visible: bool,
    /// Viewport size in pixels (finite, non-negative).
    viewport: Vec2,
    /// Last finite pointer position in screen pixels.
    cursor: Vec2,
    space_held: bool,
    gesture: Option<Gesture>,
    /// A plain Select press on the text block that was the only selection:
    /// press position and block id. Released as a click, it re-opens the
    /// block (ADR-T29-2).
    reedit: Option<(Vec2, ShapeId)>,
    /// Which press of a row the next one is, as the shell counts them
    /// (ADR-T281-1); 1 alone. Not part of a snapshot.
    clicks: u8,
    keymap: Keymap,
    /// Holds pen taps still before the events reach the tools (ADR-T34-1).
    tap: TapFilter,
    /// Pen pressure of the pointer events, in `[0, 1]` (ADR-T35-2).
    pressure: Option<f32>,
    /// Grows whenever the document may have changed (ADR-T24-1).
    doc_revision: u64,
    /// `doc_revision` of the latest change that was not a pure append of
    /// shapes on top (ADR-T24-3).
    doc_base_revision: u64,
    /// Why the latest key refused to act, for the shell's log (ADR-T84-1).
    /// Transient: not part of the saved state.
    notice: Option<String>,
    /// What the shell was asked to do (save, exports, copy as an image) and
    /// has not collected yet (ADR-T137-1). Not saved state: the shell
    /// collects it every frame.
    effects: Vec<Effect>,
    /// The content bounds the minimap shows and the document revision they
    /// were computed for; refreshed only while it shows (ADR-T110-1). Not
    /// saved state.
    minimap_content: Option<(u64, Option<Aabb>)>,
    /// The modal region: the open palette or sheet, which captures the keys
    /// (ADR-T111-1, ADR-T113-1, ADR-T135-1). Not saved state.
    modal: Modal,
    /// Undo and redo of the page operations (ADR-T250-1). Not saved state.
    page_log: PageLog,
    /// The stamp of the current page's content (T251). Not saved state.
    stamp: PageStamp,
    /// How many steps of open texts were taken back or brought back
    /// (ADR-T280-1). Not saved state.
    text_walks: u32,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for Editor {
    /// Compares the saved state (ADR-T74-1): the keymap, the document
    /// revisions and the history's change count and byte estimate are not
    /// part of it.
    fn eq(&self, other: &Self) -> bool {
        self.pages == other.pages
            && self.doc == other.doc
            && self.history == other.history
            && self.view == other.view
            && self.clipboard == other.clipboard
            && self.tools == other.tools
            && self.tool == other.tool
            && self.style == other.style
            && self.smoothing == other.smoothing
            && self.toolbar_visible == other.toolbar_visible
            && self.viewport == other.viewport
            && self.cursor == other.cursor
            && self.space_held == other.space_held
            && self.gesture == other.gesture
            && self.reedit == other.reedit
            && self.tap == other.tap
            && self.pressure == other.pressure
    }
}

impl Editor {
    /// This state as a [`Snapshot`] (ADR-T74-1).
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot(self.clone())
    }

    /// The editor a snapshot holds, with the default keymap and fresh
    /// document revisions, so the shell renders everything.
    #[must_use]
    pub fn from_snapshot(snapshot: Snapshot) -> Self {
        let mut editor = Self {
            keymap: keymap::resolve,
            doc_revision: 0,
            doc_base_revision: 0,
            minimap_content: None,
            modal: Modal::default(),
            page_log: PageLog::default(),
            ..snapshot.0
        };
        editor.restamp();
        editor
    }

    /// Gives every page a new stamp: its content came from elsewhere.
    fn restamp(&mut self) {
        self.stamp = PageStamp::next();
        for page in self.pages.slots.iter_mut().flatten() {
            page.stamp = PageStamp::next();
        }
    }

    /// The smallest snapshot version that holds this state exactly
    /// (ADR-T249-1, ADR-T283-1).
    pub(crate) fn snapshot_version(&self) -> u32 {
        let last_stored = matches!(self.pages.slots.last(), Some(Some(_)));
        if self.has_times() {
            snapshot::VERSION
        } else if self.fits_without_total(last_stored)
            && !self.has_newer_images(true)
            && !self.clipboard.shapes().iter().any(Shape::is_image)
        {
            3
        } else {
            4
        }
    }

    /// Whether a page has stroke times or a total of erased ones
    /// (ADR-T283-1).
    fn has_times(&self) -> bool {
        self.doc.has_times() || (self.pages.slots.iter().flatten()).any(|page| page.doc.has_times())
    }

    /// Whether a page, or with `edits` an undo or redo entry, has an image
    /// that is a shape (ADR-T255-1), or a background with a flag or a source
    /// (ADR-T252-1).
    fn has_newer_images(&self, edits: bool) -> bool {
        let in_edits = |history: &History| {
            let (undo, redo, ..) = history.parts();
            (undo.iter().chain(redo))
                .flat_map(Transaction::edits)
                .any(|edit| {
                    snapshot::has_background_extras(edit) || snapshot::has_image_shape(edit)
                })
        };
        let used = |doc: &Document, history: &History| {
            doc.background().is_some_and(BackgroundImage::has_extras)
                || doc.shapes().any(|(_, shape)| shape.is_image())
                || (edits && in_edits(history))
        };
        used(&self.doc, &self.history)
            || (self.pages.slots.iter().flatten()).any(|page| used(&page.doc, &page.history))
    }

    /// Whether a format that does not say how many pages there are holds
    /// this state: at most [`FIXED_PAGES`], the last one written or current
    /// (ADR-T249-1).
    fn fits_without_total(&self, last_written: bool) -> bool {
        let count = self.page_count();
        count <= FIXED_PAGES && (last_written || self.pages.current + 1 == count)
    }

    /// Writes every section after the header of `version`, one that holds
    /// this state (ADR-T74-1).
    pub(crate) fn write_snapshot(&self, w: &mut Writer, version: u32) {
        let helpers = self.style.helpers;
        w.section("editor");
        w.record("tool", |l| {
            l.put(&self.tool);
        });
        w.record("style", |l| {
            l.put(&self.style.color).f32(self.style.width_px);
        });
        w.record("helpers", |l| {
            l.bool(helpers.smart_snap)
                .bool(helpers.grid_snap)
                .bool(helpers.numbering)
                .word(helpers.next_number)
                .word(helpers.grid_cols)
                .word(helpers.grid_rows)
                .bool(helpers.zero_based);
        });
        w.record("smoothing", |l| {
            l.put(&self.smoothing);
        });
        w.record("toolbar", |l| {
            l.bool(self.toolbar_visible);
        });
        w.record("viewport", |l| {
            l.put(&self.viewport);
        });
        w.record("cursor", |l| {
            l.put(&self.cursor);
        });
        w.record("space", |l| {
            l.bool(self.space_held);
        });
        w.record("pressure", |l| {
            l.opt(self.pressure.as_ref());
        });
        w.record("tap", |l| {
            l.put(&self.tap);
        });
        w.record("gesture", |l| match self.gesture {
            None => {
                l.none();
            }
            Some(Gesture::Pan { button, pan }) => {
                l.word("pan").put(&button).put(&pan.last());
            }
            Some(Gesture::Minimap { button, world }) => {
                l.word("minimap").put(&button).put(&world);
            }
            Some(gesture @ Gesture::SelectText(_, by)) => {
                let fresh = gesture.stage() == Some(Stage::Down);
                l.word("select-text").put(&gesture.button()).bool(fresh);
                match by {
                    SelectBy::Char => {}
                    SelectBy::Word(at) => {
                        l.word("word").word(at);
                    }
                    SelectBy::Line(at) => {
                        l.word("line").word(at);
                    }
                }
            }
            Some(gesture) => {
                let tool = gesture.tool().unwrap_or_default();
                let fresh = gesture.stage() == Some(Stage::Down);
                l.word("tool").put(&gesture.button()).put(&tool).bool(fresh);
            }
        });
        w.record("reedit", |l| match &self.reedit {
            None => {
                l.none();
            }
            Some((pos, id)) => {
                l.put(pos).put(id);
            }
        });
        w.record("camera", |l| {
            l.put(&self.view.camera.offset())
                .f32(self.view.camera.zoom());
        });
        w.record("selection", |l| {
            for id in &self.view.selection {
                l.put(id);
            }
        });
        snapshot::write_document(w, &self.doc);
        let (undo, redo, limit, budget) = self.history.parts();
        w.section("history");
        w.record("limits", |l| {
            l.word(limit).word(budget);
        });
        snapshot::write_transactions(w, "undo", undo);
        snapshot::write_transactions(w, "redo", redo);
        snapshot::write_clipboard(w, self.clipboard.shapes());
        self.tools.write_snapshot(w);
        self.write_pages(w, version);
    }

    /// Reads every section after the header and checks the editor's
    /// invariants (ADR-T74-1).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn read_snapshot(r: &mut Reader<'_>, version: u32) -> Result<Self, SnapshotError> {
        r.set_background_extras(version >= 4);
        r.set_stroke_times(version >= 5);
        r.section("editor")?;
        let mut t = r.record("tool")?;
        let tool = t.get()?;
        t.end()?;

        let style = read_style(r)?;
        // Text in shapes is always on (ADR-T52-1).
        r.set_shape_text(true);

        let mut t = r.record("smoothing")?;
        let smoothing = t.get()?;
        t.end()?;
        let toolbar_visible = read_flag(r, "toolbar")?;
        let mut t = r.record("viewport")?;
        let viewport: Vec2 = t.get()?;
        t.end()?;
        if viewport.x < 0.0 || viewport.y < 0.0 {
            return Err(t.error("negative viewport"));
        }
        let mut t = r.record("cursor")?;
        let cursor = t.get()?;
        t.end()?;
        let space_held = read_flag(r, "space")?;
        let mut t = r.record("pressure")?;
        let pressure: Option<f32> = t.opt()?;
        t.end()?;
        if pressure.is_some_and(|p| !(0.0..=1.0).contains(&p)) {
            return Err(t.error("pressure outside [0, 1]"));
        }
        let mut t = r.record("tap")?;
        let tap = t.get()?;
        t.end()?;

        let gesture = read_gesture(r)?;

        let mut reedit_tokens = r.record("reedit")?;
        let reedit = if reedit_tokens.none() {
            None
        } else {
            Some((reedit_tokens.get()?, reedit_tokens.get()?))
        };
        reedit_tokens.end()?;

        let camera = read_camera(r)?;

        let mut selection_tokens = r.record("selection")?;
        let mut selection = Vec::new();
        while !selection_tokens.at_end() {
            selection.push(selection_tokens.get()?);
        }

        let doc = read_numbered_document(r)?;
        snapshot::check_unlocked_ids(&selection_tokens, &doc, &selection)?;
        if let Some((_, id)) = reedit {
            snapshot::check_ids(&reedit_tokens, &doc, &[id])?;
        }

        let history = read_history(r)?;
        let clipboard = Clipboard::from_shapes(snapshot::read_clipboard(r)?);
        let tools = ToolStates::read_snapshot(r, &doc)?;
        // Version 2 has one page.
        let pages = if version >= 3 {
            Self::read_pages(r, version)?
        } else {
            Pages::new()
        };

        Ok(Self {
            pages,
            doc,
            history,
            view: View { camera, selection },
            clipboard,
            tools,
            tool,
            style,
            smoothing,
            toolbar_visible,
            viewport,
            cursor,
            space_held,
            gesture,
            reedit,
            clicks: 1,
            keymap: keymap::resolve,
            tap,
            pressure,
            doc_revision: 0,
            doc_base_revision: 0,
            notice: None,
            effects: Vec::new(),
            minimap_content: None,
            modal: Modal::default(),
            page_log: PageLog::default(),
            stamp: PageStamp::next(),
            text_walks: 0,
        })
    }

    /// An empty document at the default view, pen tool, default style.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pages: Pages::new(),
            doc: Document::new(),
            history: History::new(),
            view: View::default(),
            clipboard: Clipboard::default(),
            tools: ToolStates::default(),
            tool: Tool::default(),
            style: DrawStyle::default(),
            smoothing: SmoothingLevel::default(),
            toolbar_visible: true,
            viewport: Vec2::ZERO,
            cursor: Vec2::ZERO,
            space_held: false,
            gesture: None,
            reedit: None,
            clicks: 1,
            keymap: keymap::resolve,
            tap: TapFilter::new(0.0),
            pressure: None,
            doc_revision: 0,
            doc_base_revision: 0,
            notice: None,
            effects: Vec::new(),
            minimap_content: None,
            modal: Modal::default(),
            page_log: PageLog::default(),
            stamp: PageStamp::next(),
            text_walks: 0,
        }
    }

    /// Inserts `shape` directly into the current page without recording
    /// undo history (for document builders such as Markdown import).
    pub(crate) fn insert_shape(&mut self, shape: Shape) {
        let tx = crate::core::document::tx_insert(&mut self.doc, [shape]);
        let _ = self.doc.apply(&tx);
    }

    /// Inserts `shape` into the current page as one undo step.
    #[cfg(test)]
    pub(crate) fn insert_shape_undoable(&mut self, shape: Shape) {
        let tx = crate::core::document::tx_insert(&mut self.doc, [shape]);
        assert!(self.history.commit(&mut self.doc, tx).is_ok());
    }

    /// This document as a [`DocFile`] (ADR-T108-1).
    #[must_use]
    pub fn file(&self) -> DocFile {
        // Only the document parts are copied: no history, clipboard or
        // tool state, so a save costs one document clone.
        let mut kept = Self::new();
        kept.pages.current = self.pages.current;
        kept.doc = self.doc.clone();
        kept.view.camera = Camera::new(self.view.camera.offset(), self.view.camera.zoom());
        kept.style.helpers.next_number = self.style.helpers.next_number;
        kept.pages.slots = self
            .pages
            .slots
            .iter()
            .map(|slot| {
                slot.as_ref().map(|p| {
                    Box::new(Page {
                        doc: p.doc.clone(),
                        history: History::new(),
                        camera: Camera::new(p.camera.offset(), p.camera.zoom()),
                        selection: Vec::new(),
                        next_number: p.next_number,
                        stamp: p.stamp,
                    })
                })
            })
            .collect();
        // A file has the time of the erased strokes only as a total
        // (ADR-T283-1).
        kept.doc.settle_times();
        for page in kept.pages.slots.iter_mut().flatten() {
            page.doc.settle_times();
        }
        DocFile(kept)
    }

    /// Replaces the document (every page and the current one) with the one
    /// in `file`; settings, tools and clipboard stay. The history starts
    /// empty and the shell redraws everything (ADR-T108-1).
    pub fn apply_file(&mut self, file: DocFile) {
        if self.tools.text.edit.is_some() {
            self.cancel_text();
        }
        self.cancel_gesture();
        let first = self.style.helpers.first_number();
        let loaded = file.0;
        self.pages = loaded.pages;
        for page in self.pages.slots.iter_mut().flatten() {
            page.next_number = page.next_number.max(first);
        }
        self.doc = loaded.doc;
        self.view.camera = loaded.view.camera;
        self.history = History::new();
        self.page_log.clear();
        self.view.selection.clear();
        self.reedit = None;
        self.style.helpers.next_number = loaded.style.helpers.next_number.max(first);
        self.restamp();
        self.doc_revision = self.doc_revision.wrapping_add(1);
        self.doc_base_revision = self.doc_revision;
    }

    /// Queues `effect` for the shell unless it is already queued
    /// (ADR-T137-1).
    fn ask(&mut self, effect: Effect) {
        if !self.effects.contains(&effect) {
            self.effects.push(effect);
        }
    }

    /// What the shell was asked to do since the last call, in the order
    /// of the requests: save, exports and copy as an image (ADR-T137-1).
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// The smallest file version that holds this drawing exactly
    /// (ADR-T249-1, ADR-T283-1).
    pub(crate) fn file_version(&self) -> u32 {
        let last_written = self
            .pages
            .slots
            .last()
            .and_then(Option::as_ref)
            .is_some_and(|page| !page.is_blank());
        if self.has_times() {
            file::VERSION
        } else if self.fits_without_total(last_written) && !self.has_newer_images(false) {
            1
        } else {
            2
        }
    }

    /// Writes the pages for a document file of `version`, one that holds
    /// this drawing (ADR-T108-1).
    ///
    /// A page that is still empty at the default view is left out; the
    /// numbers are at least 1 so the text does not depend on the
    /// zero-based setting of the writer.
    pub(crate) fn write_file(&self, w: &mut Writer, version: u32) {
        let current = Page {
            doc: self.doc.clone(),
            history: History::new(),
            camera: Camera::new(self.view.camera.offset(), self.view.camera.zoom()),
            selection: Vec::new(),
            next_number: self.style.helpers.next_number,
            stamp: self.stamp,
        };
        let written: Vec<(usize, &Page)> = (0..self.page_count())
            .filter_map(|index| {
                let page = if index == self.pages.current {
                    &current
                } else {
                    self.pages.slots.get(index)?.as_deref()?
                };
                (!page.is_blank()).then_some((index, page))
            })
            .collect();
        w.section("pages");
        w.record("current", |l| {
            l.word(self.pages.current);
        });
        if version >= 2 {
            w.record("total", |l| {
                l.word(self.page_count());
            });
        }
        w.record("count", |l| {
            l.word(written.len());
        });
        w.place_images();
        for (index, page) in written {
            w.section("page");
            w.record("index", |l| {
                l.word(index);
            });
            w.record("camera", |l| {
                l.put(&page.camera.offset()).f32(page.camera.zoom());
            });
            w.record("number", |l| {
                l.word(page.next_number.max(FIRST_NUMBER));
            });
            snapshot::write_document(w, &page.doc);
        }
    }

    /// Reads the pages of a document file of `version` (ADR-T108-1).
    ///
    /// Version 1 does not say how many pages there are: they end at the
    /// last one written or current (ADR-T249-1).
    pub(crate) fn read_file(r: &mut Reader<'_>, version: u32) -> Result<Self, SnapshotError> {
        r.set_shape_text(true);
        r.set_background_extras(version >= 2);
        r.set_stroke_times(version >= 3);
        let head = file::read_pages_head(r, version)?;
        if version >= 2 {
            r.read_images()?;
        }
        let current = head.current;
        let limit = head.total.unwrap_or(FIXED_PAGES);
        let mut ed = Self::new();
        ed.pages = Pages::with_current(current, head.total);
        let mut last: Option<usize> = None;
        for _ in 0..head.count {
            r.section("page")?;
            let mut t = r.record("index")?;
            let index: usize = t.number("page index")?;
            t.end()?;
            if index >= limit || last.is_some_and(|l| index <= l) {
                return Err(t.error(format!("page {index} out of place")));
            }
            last = Some(index);
            ed.pages.reach(index);
            let camera = read_camera(r)?;
            let mut t = r.record("number")?;
            let next_number: u32 = t.number("next number")?;
            t.end()?;
            let doc = read_numbered_document(r)?;
            if index == current {
                ed.doc = doc;
                ed.view.camera = camera;
                ed.style.helpers.next_number = next_number;
            } else {
                ed.pages.slots[index] = Some(Box::new(Page {
                    doc,
                    history: History::new(),
                    camera,
                    selection: Vec::new(),
                    next_number,
                    stamp: PageStamp::next(),
                }));
            }
        }
        Ok(ed)
    }

    /// The document of page `page` (`0` is page 1); `None` for a page that
    /// was never stored or does not exist. The current page is always
    /// `Some`.
    #[must_use]
    pub fn page_document(&self, page: usize) -> Option<&Document> {
        if page == self.pages.current {
            return Some(&self.doc);
        }
        self.pages
            .slots
            .get(page)
            .and_then(Option::as_ref)
            .map(|stored| &stored.doc)
    }

    /// Whether page `page` (`0` is page 1) holds a shape; `false` for a
    /// page out of range (ADR-T124-1).
    #[must_use]
    pub fn page_has_shapes(&self, page: usize) -> bool {
        if page == self.pages.current {
            return !self.doc.is_empty();
        }
        self.pages
            .slots
            .get(page)
            .and_then(Option::as_ref)
            .is_some_and(|stored| !stored.doc.is_empty())
    }

    /// The current page, `0` for page 1 (ADR-T116-1).
    #[must_use]
    pub fn page(&self) -> usize {
        self.pages.current
    }

    /// How many pages the drawing has, blank ones included: 1 to
    /// [`PAGE_LIMIT`], always above [`Editor::page`] (ADR-T249-1).
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.pages.count()
    }

    /// The stamp of the content of `page`; `None` for a page with no content
    /// and for one that does not exist.
    #[must_use]
    pub fn page_stamp(&self, page: usize) -> Option<PageStamp> {
        let (doc, stamp) = if page == self.pages.current {
            (&self.doc, self.stamp)
        } else {
            let stored = self.pages.slots.get(page)?.as_deref()?;
            (&stored.doc, stored.stamp)
        };
        // Not `== Document::new()`: ids never go back, after an undo either.
        (!doc.is_empty() || doc.background().is_some()).then_some(stamp)
    }

    /// Does `action` on `page`, or on the current page for `None`
    /// (ADR-T250-1). Returns whether anything changed.
    fn page_action(&mut self, action: PageAction, page: Option<usize>) -> bool {
        let count = self.pages.count();
        let at = page.unwrap_or(self.pages.current);
        if at >= count {
            return false;
        }
        let edit = match action {
            PageAction::Add | PageAction::Duplicate if count >= PAGE_LIMIT => {
                self.notice = Some(format!(
                    "page refused: a drawing has at most {PAGE_LIMIT} pages"
                ));
                return false;
            }
            PageAction::Add => PageEdit::Insert {
                at: at + 1,
                page: None,
                show: at + 1,
            },
            PageAction::Duplicate => {
                self.cancel_gesture();
                PageEdit::Insert {
                    at: at + 1,
                    page: self.copy_of_page(at),
                    show: at + 1,
                }
            }
            PageAction::MoveEarlier if at > 0 => PageEdit::Swap {
                first: at - 1,
                show: at - 1,
            },
            PageAction::MoveLater if at + 1 < count => PageEdit::Swap {
                first: at,
                show: at + 1,
            },
            PageAction::MoveEarlier | PageAction::MoveLater => return false,
            PageAction::Clear => return self.clear_page(at),
            PageAction::Delete if count > 1 => PageEdit::Remove {
                at,
                show: at.min(count - 2),
            },
            // The only page, so the current one.
            PageAction::Delete => {
                if self.doc.is_empty()
                    && self.doc.background().is_none()
                    && self.view.camera == Camera::default()
                    && self.style.helpers.next_number <= FIRST_NUMBER
                {
                    return false;
                }
                PageEdit::Replace {
                    at,
                    page: None,
                    show: at,
                }
            }
        };
        let Some(inverse) = self.apply_page_edit(edit) else {
            return false;
        };
        self.page_log.record(inverse);
        true
    }

    /// The shapes, view and number counter of page `page`, with an empty
    /// history, no selection and no stroke times; `None` for a blank page.
    fn copy_of_page(&self, page: usize) -> Option<Box<Page>> {
        let first = self.style.helpers.first_number();
        let (doc, camera, next_number, stamp) = if page == self.pages.current {
            let next_number = self.style.helpers.next_number;
            (&self.doc, self.view.camera, next_number, self.stamp)
        } else {
            let stored = self.pages.slots.get(page)?.as_deref()?;
            let Page {
                camera,
                next_number,
                stamp,
                ..
            } = *stored;
            (&stored.doc, camera, next_number, stamp)
        };
        // Writing is not counted twice (ADR-T283-1).
        let mut doc = doc.clone();
        doc.clear_times();
        let copy = Page {
            doc,
            camera,
            next_number,
            stamp,
            ..Page::fresh(first)
        };
        (copy != Page::fresh(first)).then(|| Box::new(copy))
    }

    /// Removes the unlocked shapes of page `page`. On the current page this
    /// is [`Command::ClearAll`]; on another it is a step of that page's
    /// history that the page log can undo (ADR-T250-1).
    fn clear_page(&mut self, page: usize) -> bool {
        if page == self.pages.current {
            return self.track_document(false, Self::clear_all);
        }
        let Some(stored) = self.pages.slots.get_mut(page).and_then(Option::as_mut) else {
            return false;
        };
        let tx = tx_clear(&stored.doc);
        if tx.is_empty() || stored.history.commit(&mut stored.doc, tx).is_err() {
            return false;
        }
        stored.selection.clear();
        stored.stamp = PageStamp::next();
        self.cancel_gesture();
        self.page_log.record(PageEdit::UndoIn { page });
        self.redraw_document();
        true
    }

    /// Takes the latest entry of the page log that `command` (undo or redo)
    /// asks for, applies it and keeps its inverse for the way back
    /// (ADR-T250-1).
    fn step_page_log(&mut self, command: Command) -> bool {
        let cancelled = self.cancel_gesture();
        let undo = command == Command::Undo;
        let edit = if undo {
            self.page_log.take_undo()
        } else {
            self.page_log.take_redo()
        };
        let Some(inverse) = edit.and_then(|edit| self.apply_page_edit(edit)) else {
            return cancelled;
        };
        if undo {
            self.page_log.push_redo(inverse);
        } else {
            self.page_log.push_undo(inverse);
        }
        true
    }

    /// Applies `edit` to the pages and gives its inverse, `None` if nothing
    /// changed (ADR-T250-1).
    fn apply_page_edit(&mut self, edit: PageEdit) -> Option<PageEdit> {
        let count = self.pages.count();
        let shown = self.pages.current;
        let inverse = match edit {
            PageEdit::Insert { at, page, show } => {
                if at > count || count >= PAGE_LIMIT {
                    return None;
                }
                self.park_page();
                self.pages.slots.insert(at, page);
                self.show_page(show);
                PageEdit::Remove { at, show: shown }
            }
            PageEdit::Remove { at, show } => {
                if at >= count || count <= 1 {
                    return None;
                }
                self.park_page();
                let page = self.pages.slots.remove(at);
                self.show_page(show);
                PageEdit::Insert {
                    at,
                    page,
                    show: shown,
                }
            }
            PageEdit::Replace { at, page, show } => {
                if at >= count {
                    return None;
                }
                self.park_page();
                let old = std::mem::replace(&mut self.pages.slots[at], page);
                self.show_page(show);
                PageEdit::Replace {
                    at,
                    page: old,
                    show: shown,
                }
            }
            PageEdit::Swap { first, show } => {
                if first + 1 >= count {
                    return None;
                }
                self.park_page();
                self.pages.slots.swap(first, first + 1);
                self.show_page(show);
                PageEdit::Swap { first, show: shown }
            }
            PageEdit::UndoIn { page } => {
                if page == shown {
                    let before = self.history.changes();
                    self.undo();
                    if self.history.changes() == before {
                        return None;
                    }
                } else {
                    let stored = self.pages.slots.get_mut(page)?.as_mut()?;
                    if !stored.history.undo(&mut stored.doc) {
                        return None;
                    }
                    stored.stamp = PageStamp::next();
                    select::prune(&mut stored.selection, &stored.doc);
                }
                PageEdit::RedoIn { page }
            }
            PageEdit::RedoIn { page } => {
                if page == shown {
                    let before = self.history.changes();
                    self.redo();
                    if self.history.changes() == before {
                        return None;
                    }
                } else {
                    let stored = self.pages.slots.get_mut(page)?.as_mut()?;
                    if !stored.history.redo(&mut stored.doc) {
                        return None;
                    }
                    stored.stamp = PageStamp::next();
                    select::prune(&mut stored.selection, &stored.doc);
                }
                PageEdit::UndoIn { page }
            }
        };
        self.redraw_document();
        Some(inverse)
    }

    /// Puts the state of the current page into its slot, the first half of
    /// a page change.
    fn park_page(&mut self) {
        self.cancel_gesture();
        let first = self.style.helpers.first_number();
        let outgoing = Page {
            doc: std::mem::take(&mut self.doc),
            history: std::mem::take(&mut self.history),
            camera: std::mem::take(&mut self.view.camera),
            selection: std::mem::take(&mut self.view.selection),
            next_number: self.style.helpers.next_number,
            stamp: self.stamp,
        };
        // A page left as it was found takes no slot.
        self.pages.slots[self.pages.current] =
            (outgoing != Page::fresh(first)).then(|| Box::new(outgoing));
    }

    /// Takes page `page` out of its slot and shows it, the second half of a
    /// page change.
    fn show_page(&mut self, page: usize) {
        let first = self.style.helpers.first_number();
        let incoming = match self.pages.slots[page].take() {
            Some(stored) => *stored,
            None => Page::fresh(first),
        };
        self.doc = incoming.doc;
        self.history = incoming.history;
        self.view.camera = incoming.camera;
        self.view.selection = incoming.selection;
        self.stamp = incoming.stamp;
        // The first number may have changed (zero-based) while the page
        // was away.
        self.style.helpers.next_number = incoming.next_number.max(first);
        self.pages.current = page;
    }

    /// Advances both document revisions: the shell redraws its cached layer.
    fn redraw_document(&mut self) {
        self.doc_revision = self.doc_revision.wrapping_add(1);
        self.doc_base_revision = self.doc_revision;
    }

    /// Shows page `page` (`0` is page 1): cancels the gesture, closes an
    /// open text edit and swaps the page states (ADR-T116-1). Adds the
    /// blank pages up to `page`, which is not an undo step; from
    /// [`PAGE_LIMIT`] on it does nothing (ADR-T249-1). Returns whether the
    /// view needs a redraw.
    fn go_to_page(&mut self, page: usize) -> bool {
        if page >= PAGE_LIMIT || page == self.pages.current {
            return false;
        }
        // Added pages make the page operations out of date (ADR-T250-1).
        if page >= self.pages.count() {
            self.page_log.clear();
        }
        self.pages.reach(page);
        self.park_page();
        self.show_page(page);
        // A different document.
        self.redraw_document();
        true
    }

    /// Writes the `[pages]` section and one `[page]` per stored page
    /// (ADR-T116-1).
    fn write_pages(&self, w: &mut Writer, version: u32) {
        w.section("pages");
        w.record("current", |l| {
            l.word(self.pages.current);
        });
        if version >= 4 {
            w.record("total", |l| {
                l.word(self.page_count());
            });
        }
        let stored = self.pages.slots.iter().flatten().count();
        w.record("stored", |l| {
            l.word(stored);
        });
        for (index, page) in self.pages.slots.iter().enumerate() {
            let Some(page) = page else { continue };
            w.section("page");
            w.record("index", |l| {
                l.word(index);
            });
            w.record("camera", |l| {
                l.put(&page.camera.offset()).f32(page.camera.zoom());
            });
            w.record("number", |l| {
                l.word(page.next_number);
            });
            w.record("selection", |l| {
                for id in &page.selection {
                    l.put(id);
                }
            });
            snapshot::write_document(w, &page.doc);
            let (undo, redo, limit, budget) = page.history.parts();
            w.section("history");
            w.record("limits", |l| {
                l.word(limit).word(budget);
            });
            snapshot::write_transactions(w, "undo", undo);
            snapshot::write_transactions(w, "redo", redo);
        }
    }

    /// Reads what [`Editor::write_pages`] wrote in `version`: the current
    /// page and the stored ones, each checked like the current page.
    fn read_pages(r: &mut Reader<'_>, version: u32) -> Result<Pages, SnapshotError> {
        r.section("pages")?;
        let (current, total) = snapshot::read_page_range(r, version >= 4)?;
        let limit = total.unwrap_or(FIXED_PAGES);
        let mut t = r.record("stored")?;
        let stored: usize = t.number("stored pages")?;
        t.end()?;
        if stored >= limit {
            return Err(t.error(format!("{stored} stored pages")));
        }
        let mut pages = Pages::with_current(current, total);
        let mut last: Option<usize> = None;
        for _ in 0..stored {
            r.section("page")?;
            let mut t = r.record("index")?;
            let index: usize = t.number("page index")?;
            t.end()?;
            if index >= limit || index == current || last.is_some_and(|l| index <= l) {
                return Err(t.error(format!("page {index} out of place")));
            }
            last = Some(index);
            pages.reach(index);
            let camera = read_camera(r)?;
            let mut t = r.record("number")?;
            // May sit below the first number: the switch clamps it.
            let next_number: u32 = t.number("next number")?;
            t.end()?;
            let mut selection_tokens = r.record("selection")?;
            let mut selection = Vec::new();
            while !selection_tokens.at_end() {
                selection.push(selection_tokens.get()?);
            }
            let doc = read_numbered_document(r)?;
            snapshot::check_unlocked_ids(&selection_tokens, &doc, &selection)?;
            let history = read_history(r)?;
            pages.slots[index] = Some(Box::new(Page {
                doc,
                history,
                camera,
                selection,
                next_number,
                stamp: PageStamp::next(),
            }));
        }
        Ok(pages)
    }

    /// Sets the tap slop in screen pixels: a press released within it is a
    /// click at the press point; `0` turns it off (ADR-T34-1).
    #[must_use]
    pub fn with_tap_slop(mut self, slop_px: f32) -> Self {
        self.tap = TapFilter::new(slop_px);
        self
    }

    /// The tap slop in screen pixels, `0` when off.
    #[must_use]
    pub fn tap_slop(&self) -> f32 {
        self.tap.slop()
    }

    /// The pen pressure of the pointer events, in `[0, 1]`; `None` for a
    /// mouse (ADR-T35-2).
    #[must_use]
    pub fn pressure(&self) -> Option<f32> {
        self.pressure
    }

    /// Why the latest key refused to act, once: the shell writes it to the
    /// diagnostics log (ADR-T84-1).
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// Replaces the keymap (used by tests and alternative bindings).
    #[must_use]
    pub fn with_keymap(self, keymap: Keymap) -> Self {
        Self { keymap, ..self }
    }

    /// Handles one input event. Returns whether the view needs a redraw.
    ///
    /// Events go through the tap filter first (ADR-T34-1).
    pub fn handle(&mut self, event: InputEvent) -> bool {
        let shown = self.minimap_shown();
        let mut redraw = false;
        for event in self.tap.filter(event).into_iter().flatten() {
            redraw |= self.handle_filtered(event);
        }
        self.refresh_minimap_content();
        // The minimap appearing or going is a change on screen (ADR-T110-1).
        redraw || self.minimap_shown() != shown
    }

    /// [`Editor::handle`] for one event that left the tap filter.
    fn handle_filtered(&mut self, event: InputEvent) -> bool {
        if self.modal.sheet().is_some() {
            if let Some(redraw) = self.sheet_event(&event) {
                return redraw;
            }
        } else if self.modal.palette().is_some() {
            if let Some(redraw) = self.palette_event(&event) {
                return redraw;
            }
        } else if matches!(
            event,
            InputEvent::Char { ch: '?', mods } if !mods.ctrl && !mods.alt
        ) && self.tools.text.edit.is_none()
        {
            return self.open_sheet();
        } else if matches!(
            event,
            InputEvent::KeyDown {
                key: Key::P,
                mods: Modifiers {
                    shift: true,
                    ctrl: true,
                    alt: false
                }
            }
        ) {
            return self.open_palette();
        }
        match event {
            InputEvent::PointerDown { pos, button, mods } => self
                .track_cursor(pos)
                .is_some_and(|pos| self.pointer_down(pos, button, mods)),
            InputEvent::PointerMove { pos, mods } => self
                .track_cursor(pos)
                .is_some_and(|pos| self.pointer_move(pos, mods)),
            InputEvent::PointerUp { pos, button, mods } => self
                .track_cursor(pos)
                .is_some_and(|pos| self.pointer_up(pos, button, mods)),
            InputEvent::Scroll { pos, delta } => {
                if !delta.is_finite() {
                    return false;
                }
                self.track_cursor(pos)
                    .is_some_and(|pos| navigate::zoom(&mut self.view.camera, pos, delta))
            }
            InputEvent::KeyDown { key, mods } if self.tools.text.edit.is_some() => {
                self.text_key(key, mods)
            }
            InputEvent::KeyDown {
                key: Key::Space, ..
            } => {
                self.space_held = true;
                false
            }
            InputEvent::KeyDown { key, mods } => {
                (self.keymap)(key, mods).is_some_and(|command| self.apply(command))
            }
            InputEvent::KeyUp {
                key: Key::Space, ..
            } => {
                self.space_held = false;
                false
            }
            InputEvent::KeyUp { .. } => false,
            InputEvent::Char { ch, mods } => {
                let typed = !mods.ctrl && !ch.is_control();
                match &mut self.tools.text.edit {
                    Some(edit) if typed => edit.insert(ch),
                    _ => false,
                }
            }
            InputEvent::Pressure { pressure } => {
                self.pressure = pressure
                    .filter(|p| p.is_finite())
                    .map(|p| p.clamp(0.0, 1.0));
                false
            }
            InputEvent::Paste(text) => self
                .tools
                .text
                .edit
                .as_mut()
                .is_some_and(|edit| edit.paste(&text)),
            InputEvent::PasteGrid(text) => self.grid_from_clipboard(&text),
            InputEvent::Resize { size } => match size.sanitize() {
                Some(size) if size.x >= 0.0 && size.y >= 0.0 => {
                    self.viewport = size;
                    true
                }
                _ => false,
            },
        }
    }

    /// Opens the command palette over the canvas (ADR-T111-1). A gesture
    /// in progress is cancelled and an open text block committed first, so
    /// nothing is left half-done under the overlay.
    fn open_palette(&mut self) -> bool {
        self.cancel_gesture();
        self.finish_text();
        self.modal.open_palette();
        true
    }

    /// Opens the shortcut sheet over the canvas (ADR-T113-1). A gesture in
    /// progress is cancelled first, like for the palette.
    fn open_sheet(&mut self) -> bool {
        self.cancel_gesture();
        self.modal.open_sheet();
        true
    }

    /// Handles `event` for the open shortcut sheet (ADR-T113-1). `None` for
    /// the events that are not about the keys and pointer (resize, pen
    /// pressure, key releases), which the editor handles as usual.
    #[allow(clippy::wildcard_enum_match_arm, reason = "key table, ADR-T131-1")]
    fn sheet_event(&mut self, event: &InputEvent) -> Option<bool> {
        let sheet = self.modal.sheet_mut()?;
        let redraw = match *event {
            InputEvent::KeyDown { key, .. } => match key {
                Key::Escape => {
                    self.modal.close();
                    true
                }
                Key::ArrowRight => {
                    sheet.next();
                    true
                }
                Key::ArrowLeft => {
                    sheet.prev();
                    true
                }
                Key::Digit1 => sheet.jump(1),
                Key::Digit2 => sheet.jump(2),
                Key::Digit3 => sheet.jump(3),
                Key::Digit4 => sheet.jump(4),
                Key::Digit5 => sheet.jump(5),
                Key::Digit6 => sheet.jump(6),
                Key::Digit7 => sheet.jump(7),
                Key::Digit8 => sheet.jump(8),
                Key::Digit9 => sheet.jump(9),
                _ => false,
            },
            InputEvent::Char { ch: '?', mods } if !mods.ctrl && !mods.alt => {
                self.modal.close();
                true
            }
            InputEvent::Char { .. }
            | InputEvent::PointerDown { .. }
            | InputEvent::PointerMove { .. }
            | InputEvent::PointerUp { .. }
            | InputEvent::Scroll { .. }
            | InputEvent::Paste(_)
            | InputEvent::PasteGrid(_) => false,
            InputEvent::KeyUp { .. } | InputEvent::Pressure { .. } | InputEvent::Resize { .. } => {
                return None;
            }
        };
        Some(redraw)
    }

    /// Handles `event` for the open palette (ADR-T111-1). `None` for the
    /// events that are not about the keys and pointer (resize, pen
    /// pressure, key releases), which the editor handles as usual.
    #[allow(clippy::wildcard_enum_match_arm, reason = "key table, ADR-T131-1")]
    fn palette_event(&mut self, event: &InputEvent) -> Option<bool> {
        let palette = self.modal.palette_mut()?;
        let redraw = match *event {
            InputEvent::KeyDown { key, .. } => match key {
                Key::Escape => {
                    self.modal.close();
                    true
                }
                Key::Enter => {
                    let row = palette.highlighted();
                    self.modal.close();
                    if let Some((_, command, _)) = row {
                        self.apply(command);
                    }
                    true
                }
                Key::Backspace => palette.backspace(),
                Key::ArrowUp => palette.up(),
                Key::ArrowDown => palette.down(),
                _ => false,
            },
            InputEvent::Char { ch, mods } => !mods.ctrl && !mods.alt && palette.insert(ch),
            InputEvent::PointerDown { .. }
            | InputEvent::PointerMove { .. }
            | InputEvent::PointerUp { .. }
            | InputEvent::Scroll { .. }
            | InputEvent::Paste(_)
            | InputEvent::PasteGrid(_) => false,
            InputEvent::KeyUp { .. } | InputEvent::Pressure { .. } | InputEvent::Resize { .. } => {
                return None;
            }
        };
        Some(redraw)
    }

    /// Executes `command`. Returns whether the view needs a redraw.
    ///
    /// An open text block is committed first, except that
    /// [`Command::Undo`] and [`Command::Redo`] step through its changes
    /// instead (ADR-T280-1) and
    /// [`Command::ExportView`] and [`Command::ExportSvg`] leave it alone
    /// (ADR-T92-2, ADR-T114-2). Nothing runs
    /// under the open command palette (ADR-T111-1).
    pub fn apply(&mut self, command: Command) -> bool {
        if self.modal.palette().is_some() || self.modal.sheet().is_some() {
            return false;
        }
        if self.tools.text.edit.is_some() {
            if matches!(command, Command::Undo | Command::Redo) {
                return self.step_text(command == Command::Redo);
            }
            // `Esc` during a drag that selects ends the drag only.
            if command == Command::Cancel && matches!(self.gesture, Some(Gesture::SelectText(..))) {
                return self.cancel_gesture();
            }
            if matches!(
                command,
                Command::ExportView | Command::ExportSvg | Command::CopyImage
            ) {
                return false;
            }
            let committed = self.finish_text();
            return self.apply(command) || committed;
        }
        let logged = (command == Command::Undo && self.page_log.can_undo())
            || (command == Command::Redo && self.page_log.can_redo());
        if logged {
            self.step_page_log(command)
        } else if edits_document(command) {
            let appends = matches!(command, Command::Paste | Command::Duplicate);
            self.track_document(appends, |ed| ed.execute(command))
        } else {
            self.execute(command)
        }
    }

    /// Executes `command` without tracking document changes.
    fn execute(&mut self, command: Command) -> bool {
        match command {
            Command::SetTool(tool) => {
                let cancelled = self.cancel_gesture();
                let changed = self.tool != tool;
                self.tool = tool;
                changed || cancelled
            }
            Command::SetColor(color) => {
                let changed = self.style.color != color;
                self.style.color = color;
                changed
            }
            Command::WidthUp => {
                let current = self.style.width_px;
                self.set_width(WIDTH_LADDER_PX.into_iter().find(|w| *w > current))
            }
            Command::WidthDown => {
                let current = self.style.width_px;
                self.set_width(WIDTH_LADDER_PX.into_iter().rev().find(|w| *w < current))
            }
            Command::CycleSmoothing => {
                self.smoothing = self.smoothing.next();
                true
            }
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::Copy => self.take_copy(clipboard::copy),
            Command::Cut => self.take_copy(clipboard::cut),
            Command::Paste => self.run_edit(clipboard::paste),
            Command::Duplicate => self.run_edit(clipboard::duplicate),
            Command::SelectAll => self.run_edit(select::select_all),
            Command::GridFromText => self.grid_from_selection(),
            Command::GraphFromText => self.graph_from_selection(),
            Command::ScaleUp => self.run_edit(select::scale_selection_up),
            Command::ScaleDown => self.run_edit(select::scale_selection_down),
            Command::PlotFromText => self.plot_from_selection(),
            Command::RaiseSelection => self.restack(Restack::Up),
            Command::LowerSelection => self.restack(Restack::Down),
            Command::SelectionToTop => self.restack(Restack::Top),
            Command::SelectionToBottom => self.restack(Restack::Bottom),
            Command::RecognizeShape => self.recognize_last_stroke(),
            Command::Align(side) => self.arrange(|ctx| select::align_selection(ctx, side)),
            Command::Distribute(axis) => {
                self.arrange(|ctx| select::distribute_selection(ctx, axis))
            }
            Command::DeleteSelection => self.run_edit(select::delete_selection),
            Command::ClearAll => self.clear_all(),
            Command::LockSelection => self.lock_selection(),
            Command::UnlockAll => self.unlock_all(),
            Command::Cancel => {
                if self.cancel_gesture() {
                    true
                } else if self.view.selection.is_empty() {
                    false
                } else {
                    self.view.selection.clear();
                    true
                }
            }
            Command::ResetView => {
                let before = self.view.camera;
                self.view.camera.reset();
                self.view.camera != before
            }
            Command::FitView => self.fit_view(),
            Command::ToggleToolbar => {
                self.toolbar_visible = !self.toolbar_visible;
                true
            }
            // The arrows act on the one selected grid (ADR-T85-1).
            Command::GridCols(delta) if self.resizable_grid().is_some() => {
                self.resize_selected_grid(delta, 0)
            }
            Command::GridRows(delta) if self.resizable_grid().is_some() => {
                self.resize_selected_grid(0, delta)
            }
            Command::GoToPage(page) => self.go_to_page(page),
            Command::Page(action, page) => self.page_action(action, page),
            Command::ExportView => self.ask_export(),
            Command::SaveFile => {
                self.ask(Effect::Save);
                false
            }
            Command::ExportSvg => self.ask_svg_export(),
            Command::CopyImage => self.ask_copy_image(),
            // Helper commands never cancel the gesture, so they act live
            // during a drag (ADR-T16-2).
            Command::ToggleSmartSnap
            | Command::ToggleGridSnap
            | Command::ToggleNumbering
            | Command::ResetNumbering
            | Command::ToggleZeroBased
            | Command::GridCols(_)
            | Command::GridRows(_) => apply_helper(&mut self.style.helpers, command),
        }
    }

    /// Undoes one step and gives its number back (ADR-T19-1). Returns
    /// whether anything changed.
    fn undo(&mut self) -> bool {
        let cancelled = self.cancel_gesture();
        let given = self.helpers().next_number.saturating_sub(1);
        let before = numbering::label_count(&self.doc, given);
        let changed = self.history.undo(&mut self.doc);
        let after = numbering::label_count(&self.doc, given);
        let helpers = &mut self.style.helpers;
        helpers.next_number =
            numbering::roll_back(helpers.next_number, before, after, helpers.first_number());
        self.prune_selection();
        changed || cancelled
    }

    fn redo(&mut self) -> bool {
        let cancelled = self.cancel_gesture();
        let next = self.helpers().next_number;
        let before = numbering::label_count(&self.doc, next);
        let changed = self.history.redo(&mut self.doc);
        self.advance_numbering(before);
        self.prune_selection();
        changed || cancelled
    }

    /// Frames all content, or resets the view of an empty document. Returns
    /// whether the camera moved.
    fn fit_view(&mut self) -> bool {
        let before = self.view.camera;
        let content = minimap::content_bounds(&self.doc);
        match content {
            Some(bounds) => self.view.camera.fit(bounds, self.viewport, FIT_MARGIN_PX),
            None => self.view.camera.reset(),
        }
        self.view.camera != before
    }

    /// The document.
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// The active page's optional locked background image (T228, ADR-T228-1).
    #[must_use]
    pub fn background(&self) -> Option<&BackgroundImage> {
        self.doc.background()
    }

    /// Gives the unlocked image `id` a new crop at the same scale, as one
    /// undo step. Returns `false`, with nothing recorded, when nothing
    /// changes.
    pub fn crop_image(&mut self, id: ShapeId, crop: crate::core::image::Crop) -> bool {
        let Some(mut shape) = self.unlocked_image(id) else {
            return false;
        };
        let bounds = shape.bounds();
        let Shape::Image {
            a, b, crop: old, ..
        } = &mut shape
        else {
            return false;
        };
        if *old == crop {
            return false;
        }
        let shown = crop.shown_box(old.whole_box(bounds));
        if !(shown.min.is_finite() && shown.max.is_finite()) {
            return false;
        }
        (*a, *b, *old) = (shown.min, shown.max, crop);
        self.replace_image(id, shape)
    }

    /// Switches the dark paper of the unlocked image `id`, as one undo step.
    /// Returns `false`, with nothing recorded, when nothing changes.
    pub fn set_image_dark(&mut self, id: ShapeId, dark: bool) -> bool {
        let Some(mut shape) = self.unlocked_image(id) else {
            return false;
        };
        let Shape::Image { dark: old, .. } = &mut shape else {
            return false;
        };
        if *old == dark {
            return false;
        }
        *old = dark;
        self.replace_image(id, shape)
    }

    /// A copy of the shape `id`, when it is an unlocked image.
    fn unlocked_image(&self, id: ShapeId) -> Option<Shape> {
        self.doc
            .get(id)
            .filter(|shape| matches!(shape, Shape::Image { .. }) && !self.doc.is_locked(id))
            .cloned()
    }

    /// Replaces the image `id` by `shape` as one undo step, after cancelling
    /// the gesture.
    fn replace_image(&mut self, id: ShapeId, shape: Shape) -> bool {
        self.cancel_gesture();
        self.track_document(false, |ed| {
            let tx = tx_replace(&ed.doc, id, shape);
            !tx.is_empty() && ed.history.commit(&mut ed.doc, tx).is_ok()
        })
    }

    /// Unlocks one locked shape of any kind, takes the Select tool and selects
    /// only it, as one undo step. Returns `false`, with nothing recorded, for
    /// an unlocked or missing id (T263).
    pub fn unlock_shape(&mut self, id: ShapeId) -> bool {
        if self.doc.get(id).is_none() || !self.doc.is_locked(id) {
            return false;
        }
        self.apply(Command::SetTool(Tool::Select));
        self.cancel_gesture();
        let unlocked = self.track_document(false, |ed| {
            let tx = Transaction::from(vec![Edit::Lock { id, locked: false }]);
            ed.history.commit(&mut ed.doc, tx).is_ok()
        });
        if unlocked {
            self.view.selection = vec![id];
        }
        unlocked
    }

    /// Pastes like [`Command::Paste`], with the joint bounds of the copies
    /// centred at the world point `at`; the cursor does not change. Returns
    /// `false` with nothing copied or a non-finite `at` (T263).
    pub fn paste_at(&mut self, at: Vec2) -> bool {
        let shapes = self.clipboard.shapes().to_vec();
        let Some(bounds) = shapes.iter().map(Shape::bounds).reduce(|a, b| a.union(&b)) else {
            return false;
        };
        if self.tools.text.edit.is_some() || !at.is_finite() {
            return false;
        }
        let delta = at - bounds.center();
        self.track_document(true, |ed| {
            ed.run_edit(|ctx| clipboard::insert_copies(ctx, shapes, delta))
        })
    }

    /// Unlocks one locked image, takes the Select tool and selects only it,
    /// as one undo step. Returns `false`, with nothing recorded, when nothing
    /// changes.
    pub fn unlock_image(&mut self, id: ShapeId) -> bool {
        matches!(self.doc.get(id), Some(Shape::Image { .. })) && self.unlock_shape(id)
    }

    /// Whether something was copied.
    #[must_use]
    pub fn has_copied(&self) -> bool {
        !self.clipboard.shapes().is_empty()
    }

    /// The text of the copied text shapes, from the bottom up, one per line;
    /// `None` with no text shape among them (T261).
    #[must_use]
    pub fn copied_text(&self) -> Option<String> {
        let texts: Vec<&str> = self
            .clipboard
            .shapes()
            .iter()
            .filter_map(|shape| {
                if let Shape::Text { text, .. } = shape {
                    Some(text.as_str())
                } else {
                    None
                }
            })
            .collect();
        (!texts.is_empty()).then(|| texts.join("\n"))
    }

    /// Adds `text` as one selected text shape centred at `center`, in world
    /// coordinates. `None`, and no change, for a blank text, a centre that is
    /// not finite or an open text edit (T261).
    pub fn insert_text(&mut self, text: &str, center: Vec2) -> Option<ShapeId> {
        let text = text::clean_paste(text);
        if self.tools.text.edit.is_some() || text.trim().is_empty() || !center.is_finite() {
            return None;
        }
        let new_size = self.tools.text.new_size_px(self.style.width_px);
        let shape = Shape::Text {
            origin: center,
            text,
            size: self.view.camera.world_len(new_size),
            style: Style {
                color: self.style.color,
                width: self.view.camera.world_len(self.style.width_px),
            },
        };
        let delta = center - shape.bounds().center();
        self.cancel_gesture();
        self.apply(Command::SetTool(Tool::Select));
        let done = self.track_document(true, |ed| {
            ed.run_edit(|ctx| clipboard::insert_copies(ctx, vec![shape], delta))
        });
        if done {
            self.view.selection.first().copied()
        } else {
            None
        }
    }

    /// Adds `image` on top as an image shape in the box `bounds`, as one undo
    /// step, after cancelling the gesture. Unlocked: takes the Select tool and
    /// selects only it. Locked: empties the selection and keeps the tool.
    /// Returns `None`, with nothing changed, when `bounds` is not finite or has
    /// no area (T259).
    pub fn insert_image(
        &mut self,
        image: &BackgroundImage,
        bounds: crate::core::geom::Aabb,
        locked: bool,
    ) -> Option<ShapeId> {
        let has_area = bounds.min.is_finite()
            && bounds.max.is_finite()
            && bounds.width() > 0.0
            && bounds.height() > 0.0;
        if !has_area {
            return None;
        }
        self.cancel_gesture();
        if !locked {
            self.apply(Command::SetTool(Tool::Select));
        }
        let shape = Shape::Image {
            a: bounds.min,
            b: bounds.max,
            data: image.data().clone(),
            crop: crate::core::image::Crop::FULL,
            dark: image.is_dark(),
            source: image.source().cloned().map(std::sync::Arc::new),
        };
        let id = self.doc.next_id();
        let index = self.doc.len();
        let done = self.track_document(false, |ed| {
            let mut edits = vec![Edit::Insert { index, id, shape }];
            if locked {
                edits.push(Edit::Lock { id, locked: true });
            }
            ed.history
                .commit(&mut ed.doc, Transaction::from(edits))
                .is_ok()
        });
        if !done {
            return None;
        }
        self.view.selection = if locked { Vec::new() } else { vec![id] };
        Some(id)
    }

    /// Turns the active page's background into a locked image shape at the
    /// back, with the same box, data, dark flag and source, as one undoable
    /// edit (ADR-T255-1). Returns `false` on a page without a background.
    pub fn background_to_image(&mut self) -> bool {
        let Some(background) = self.background() else {
            return false;
        };
        let bounds = background.bounds();
        let shape = Shape::Image {
            a: bounds.min,
            b: bounds.max,
            data: background.data().clone(),
            crop: crate::core::image::Crop::FULL,
            dark: background.is_dark(),
            source: background.source().cloned().map(std::sync::Arc::new),
        };
        self.track_document(false, |ed| {
            let before = ed.doc.background().cloned();
            let id = ed.doc.next_id();
            let tx = crate::core::document::Transaction::from(vec![
                Edit::SetBackground {
                    before,
                    after: None,
                },
                Edit::Insert {
                    index: 0,
                    id,
                    shape,
                },
                Edit::Lock { id, locked: true },
            ]);
            ed.history.commit(&mut ed.doc, tx).is_ok()
        })
    }

    /// Replaces the active page's background image as an undoable edit and
    /// advances both document revisions (T228, ADR-T228-1). Returns whether
    /// the background changed.
    pub fn set_background(&mut self, background: Option<BackgroundImage>) -> bool {
        self.track_document(false, |ed| {
            let tx = crate::core::document::tx_set_background(&ed.doc, background);
            !tx.is_empty() && ed.history.commit(&mut ed.doc, tx).is_ok()
        })
    }

    /// Turns to a page that has `heading`, locked, as its first shape, over
    /// `image` when there is one, seen through `camera`: the only page of a
    /// blank drawing, or else a new last page. Not an undo step. Returns the
    /// page, or `None` with nothing changed when the drawing is full or the
    /// heading is blank (T232, ADR-T232-1).
    pub fn add_headed_page(
        &mut self,
        heading: &str,
        image: Option<BackgroundImage>,
        camera: Camera,
    ) -> Option<usize> {
        /// Letter height, and the space around the heading, in screen pixels.
        const SIZE_PX: f32 = 24.0;
        const GAP_PX: f32 = 16.0;

        let last = self.pages.count();
        let refused = heading.trim().is_empty()
            || last >= PAGE_LIMIT
            || image.as_ref().is_some_and(|image| !image.is_finite());
        if refused {
            return None;
        }
        // An open text is kept, and then the drawing is not blank.
        self.cancel_gesture();
        self.finish_text();
        let page = if last == 1 && self.doc == Document::new() {
            0
        } else {
            self.go_to_page(last);
            last
        };

        let mut origin = camera.screen_to_world(Vec2::new(GAP_PX, GAP_PX));
        let mut shape = Shape::Text {
            origin,
            text: heading.to_owned(),
            size: camera.world_len(SIZE_PX),
            style: Style {
                color: self.style.color,
                width: camera.world_len(self.style.width_px),
            },
        };
        let bounds = shape.bounds();
        let corner = image.as_ref().map_or(origin, |image| {
            let top = image.bounds().min;
            Vec2::new(
                top.x,
                top.y - camera.world_len(GAP_PX) - (bounds.max.y - bounds.min.y),
            )
        });
        origin += corner - bounds.min;
        if let Shape::Text { origin: at, .. } = &mut shape {
            *at = origin;
        }

        self.doc.set_background_direct(image);
        self.view.camera = camera;
        self.view.selection.clear();
        let id = self.doc.next_id();
        let edits = vec![
            Edit::Insert {
                index: 0,
                id,
                shape,
            },
            Edit::Lock { id, locked: true },
        ];
        let added = self
            .history
            .commit(&mut self.doc, Transaction::from(edits))
            .is_ok();
        debug_assert!(added, "a new page takes its heading");
        // The heading is part of the page: undo starts after it.
        self.history = std::mem::take(&mut Page::fresh(0).history);
        self.page_log.clear();
        self.stamp = PageStamp::next();
        self.redraw_document();
        Some(page)
    }

    /// The first page that has a locked text equal to `heading`; the page
    /// shown stays (T232).
    #[must_use]
    pub fn page_with_heading(&self, heading: &str) -> Option<usize> {
        let is_headed = |doc: &Document| {
            doc.shapes().any(|(id, shape)| {
                matches!(shape, Shape::Text { text, .. } if text == heading) && doc.is_locked(id)
            })
        };
        (0..self.pages.count()).find(|&page| self.page_document(page).is_some_and(is_headed))
    }

    /// Shows the active page's background image as dark paper, or as it is,
    /// as an undoable edit (ADR-T252-1). Returns whether that changed.
    pub fn set_dark_paper(&mut self, dark: bool) -> bool {
        let Some(image) = self.background().filter(|image| image.is_dark() != dark) else {
            return false;
        };
        let image = image.clone().with_dark(dark);
        self.set_background(Some(image))
    }

    /// [`Editor::set_dark_paper`] on every page with an image; the page shown
    /// stays. Returns whether anything changed.
    pub fn set_dark_paper_on_all(&mut self, dark: bool) -> bool {
        let mut stored_changed = false;
        // The current page has no slot, so it is not in the loop.
        for stored in self.pages.slots.iter_mut().flatten() {
            let Some(image) = stored
                .doc
                .background()
                .filter(|image| image.is_dark() != dark)
            else {
                continue;
            };
            let image = image.clone().with_dark(dark);
            let tx = crate::core::document::tx_set_background(&stored.doc, Some(image));
            if stored.history.commit(&mut stored.doc, tx).is_ok() {
                stored.stamp = PageStamp::next();
                stored_changed = true;
            }
        }
        if stored_changed {
            self.page_log.clear();
            self.redraw_document();
        }
        let shown_changed = self.set_dark_paper(dark);
        stored_changed || shown_changed
    }

    /// Adds a page with a background image at place `at` without showing it
    /// and without an undo step (ADR-T254-1). `false` at [`PAGE_LIMIT`] or
    /// for a place past the end.
    pub fn insert_image_page(&mut self, at: usize, image: BackgroundImage, camera: Camera) -> bool {
        let count = self.pages.count();
        if at > count || count >= PAGE_LIMIT || !image.is_finite() {
            return false;
        }
        let mut page = Page::fresh(self.style.helpers.first_number());
        page.doc.set_background_direct(Some(image));
        page.camera = camera;
        self.pages.slots.insert(at, Some(Box::new(page)));
        if at <= self.pages.current {
            self.pages.current += 1;
        }
        self.page_log.clear();
        self.redraw_document();
        true
    }

    /// Gives the blank page `page` a background image without an undo step
    /// (ADR-T254-1). `false` when there is no such page or it is not blank.
    pub fn fill_blank_page(&mut self, page: usize, image: BackgroundImage, camera: Camera) -> bool {
        if page >= self.pages.count() || !image.is_finite() {
            return false;
        }
        if page == self.pages.current {
            if self.doc != Document::new() {
                return false;
            }
            self.doc.set_background_direct(Some(image));
            self.view.camera = camera;
            self.stamp = PageStamp::next();
        } else {
            let first = self.style.helpers.first_number();
            let stored = self.pages.slots[page].get_or_insert_with(|| Box::new(Page::fresh(first)));
            if stored.doc != Document::new() {
                return false;
            }
            stored.doc.set_background_direct(Some(image));
            stored.camera = camera;
            stored.stamp = PageStamp::next();
        }
        self.page_log.clear();
        self.redraw_document();
        true
    }

    /// Sets an initial background image on the active page without adding an
    /// undo entry (T228, ADR-T228-1).
    pub fn load_background(&mut self, background: BackgroundImage) {
        if !background.is_finite() {
            return;
        }
        self.doc.set_background_direct(Some(background));
        self.stamp = PageStamp::next();
        self.doc_revision = self.doc_revision.wrapping_add(1);
        self.doc_base_revision = self.doc_revision;
    }

    /// A counter that grows whenever the document may have changed and stays
    /// put otherwise (ADR-T24-1). The shell re-renders its document layer
    /// only when this, the camera, the viewport or the hidden set changes.
    #[must_use]
    pub fn document_revision(&self) -> u64 {
        self.doc_revision
    }

    /// The [`Editor::document_revision`] of the latest document change that
    /// was not a pure append of shapes on top (ADR-T24-3). While it stays at
    /// or below a cached revision, the document is that cached one plus the
    /// shapes from its old length on.
    #[must_use]
    pub fn document_base_revision(&self) -> u64 {
        self.doc_base_revision
    }

    /// The camera.
    #[must_use]
    pub fn camera(&self) -> &Camera {
        &self.view.camera
    }

    /// The active tool (what a left drag does).
    #[must_use]
    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// Style for new shapes.
    #[must_use]
    pub fn style(&self) -> DrawStyle {
        self.style
    }

    /// Snapping, grid size and numbering settings.
    #[must_use]
    pub fn helpers(&self) -> Helpers {
        self.style.helpers
    }

    /// Anti-tremor level for new strokes.
    #[must_use]
    pub fn smoothing(&self) -> SmoothingLevel {
        self.smoothing
    }

    /// Selected shape ids; every id exists in the document.
    #[must_use]
    pub fn selection(&self) -> &[ShapeId] {
        &self.view.selection
    }

    /// World bounds of the selected shapes, `None` if nothing is selected.
    /// A text block being edited is left out: it shows its source, and
    /// [`TextEdit::bounds`] is its box until the edit ends (T81).
    #[must_use]
    pub fn selection_bounds(&self) -> Option<Aabb> {
        let editing = self.text_edit().and_then(TextEdit::target);
        self.view
            .selection
            .iter()
            .filter(|id| Some(**id) != editing)
            .filter_map(|id| self.doc.get(*id))
            .map(Shape::bounds)
            .reduce(|a, b| a.union(&b))
    }

    /// Screen centres of the resize handles, clockwise from the top-left
    /// corner: `Some` only in the Select tool, with no gesture and no open
    /// text block, for a selection that can scale (ADR-T91-1).
    #[must_use]
    pub fn selection_handles(&self) -> Option<[Vec2; 4]> {
        if self.tool != Tool::Select || self.gesture.is_some() || self.text_edit().is_some() {
            return None;
        }
        select::handle_centers(&self.doc, &self.view.selection, &self.view.camera)
    }

    /// The first shape of [`Editor::overlay`]: the shape being drawn, if any.
    #[must_use]
    pub fn preview(&self) -> Option<Shape> {
        self.overlay().shapes.into_iter().next()
    }

    /// What the gesture in progress and the open text block draw on top of
    /// the document.
    #[must_use]
    pub fn overlay(&self) -> Overlay {
        let view = |tool| ToolView {
            doc: &self.doc,
            camera: &self.view.camera,
            selection: &self.view.selection,
            tool,
            style: self.style,
            smoothing: self.smoothing,
            cursor: self.cursor,
        };
        let mut overlay = match self.gesture.and_then(|gesture| gesture.tool()) {
            Some(tool) if tool != Tool::Text => self.tools.preview(&view(tool)),
            _ => Overlay::default(),
        };
        let edit = text::preview(&self.tools.text, &view(Tool::Text));
        overlay.shapes.extend(edit.shapes);
        overlay.hidden.extend(edit.hidden);
        overlay
    }

    /// The circle of the eraser at the pointer: while erasing, with any tool,
    /// and while the eraser tool waits for a press (ADR-T267-1).
    #[must_use]
    pub fn eraser_area(&self) -> Option<EraserArea> {
        let erasing = self.active_gesture() == Some(ActiveGesture::Tool(Tool::Eraser));
        (erasing || self.tool == Tool::Eraser).then(|| EraserArea {
            center: self.cursor,
            radius: if erasing {
                self.tools.eraser.radius()
            } else {
                eraser::ERASER_TOLERANCE_PX
            },
            erasing,
        })
    }

    /// Makes the erase drag in progress reach `radius` screen pixels from its
    /// next event on. Returns whether that changed (ADR-T267-1).
    pub fn set_eraser_radius(&mut self, radius: f32) -> bool {
        self.tools.eraser.set_radius(radius)
    }

    /// The gesture in progress, if any.
    #[must_use]
    pub fn active_gesture(&self) -> Option<ActiveGesture> {
        self.gesture.map(|gesture| gesture.active())
    }

    /// The minimap, while it shows: while `Space` is held with no text
    /// block open, during a pan with the middle button and during a drag
    /// in the minimap, in a viewport that can hold its panel. A drag in it
    /// keeps the world box of its press (ADR-T110-1).
    #[must_use]
    pub fn minimap(&self) -> Option<Minimap> {
        if !self.minimap_shown() {
            return None;
        }
        let content = self.content_bounds();
        if let Some(Gesture::Minimap { world, .. }) = self.gesture {
            return Minimap::with_world(self.viewport, content, world);
        }
        let view = self.view.camera.visible_world_rect(self.viewport);
        Minimap::new(self.viewport, content, view)
    }

    /// Whether the minimap is asked for and the viewport can hold it.
    fn minimap_shown(&self) -> bool {
        let asked = match self.gesture {
            Some(
                Gesture::Minimap { .. }
                | Gesture::Pan {
                    button: PointerButton::Middle,
                    ..
                },
            ) => true,
            _ => self.space_held && self.tools.text.edit.is_none(),
        };
        asked && minimap::panel_rect(self.viewport).is_some()
    }

    /// The bounds of every shape: the cached ones if they are of this
    /// document revision, else computed now.
    fn content_bounds(&self) -> Option<Aabb> {
        match self.minimap_content {
            Some((revision, bounds)) if revision == self.doc_revision => bounds,
            _ => minimap::content_bounds(&self.doc),
        }
    }

    /// Computes the content bounds for the minimap if it shows and the
    /// document changed since they were computed (ADR-T110-1).
    fn refresh_minimap_content(&mut self) {
        let fresh = matches!(self.minimap_content, Some((r, _)) if r == self.doc_revision);
        if !fresh && self.minimap_shown() {
            self.minimap_content = Some((self.doc_revision, minimap::content_bounds(&self.doc)));
        }
    }

    /// Pans so that `world` is at the centre of the viewport. Returns
    /// whether the camera changed.
    fn center_view(&mut self, world: Vec2) -> bool {
        let before = self.view.camera;
        let delta = self.viewport * 0.5 - self.view.camera.world_to_screen(world);
        self.view.camera.pan_by_screen(delta);
        self.view.camera != before
    }

    /// Centres the view on the point of the minimap under `pos`, with the
    /// world box `world` the drag started with. Returns whether the camera
    /// changed.
    fn minimap_drag(&mut self, world: Aabb, pos: Vec2) -> bool {
        Minimap::with_world(self.viewport, None, world)
            .is_some_and(|map| self.center_view(map.world_at(pos)))
    }

    /// Says that the next press is the `count`-th of a row: in an open
    /// text, 2 selects a word and 3 a line (ADR-T281-1).
    pub fn set_clicks(&mut self, count: u8) {
        self.clicks = count;
    }

    /// Tells the present time, in milliseconds since 1970 UTC, before a press
    /// and before a release. Pen strokes keep their times while it is `Some`;
    /// `None`, the default, records nothing (ADR-T283-1).
    pub fn set_wall_clock(&mut self, now_ms: Option<u64>) {
        self.tools.pen.set_clock(now_ms);
    }

    /// Starts a drag that moves `end` of the selection of the open text, as
    /// if a left press had put the caret there (ADR-T282-1). The moves and
    /// the release that follow are those of any drag that selects.
    ///
    /// Returns false, and changes nothing, without a selection, with a
    /// gesture in progress, or under the palette or the sheet.
    pub fn grab_text_end(&mut self, end: TextEnd) -> bool {
        if self.gesture.is_some() || self.palette().is_some() || self.sheet().is_some() {
            return false;
        }
        let held = self
            .tools
            .text
            .edit
            .as_mut()
            .is_some_and(|edit| edit.hold_end(end));
        if held {
            self.clicks = 1;
            self.gesture = Some(Gesture::select_text(PointerButton::Left, SelectBy::Char));
        }
        held
    }

    /// The text block being edited, if any (ADR-T29-2).
    #[must_use]
    pub fn text_edit(&self) -> Option<&TextEdit> {
        self.tools.text.edit.as_ref()
    }

    /// The caret of the text block being edited, as a world segment from
    /// the top to the bottom of its line; `None` when not editing.
    #[must_use]
    pub fn text_caret(&self) -> Option<[Vec2; 2]> {
        self.text_edit().map(TextEdit::caret_line)
    }

    /// Whether the toolbar is shown.
    #[must_use]
    pub fn toolbar_visible(&self) -> bool {
        self.toolbar_visible
    }

    /// Whether the view may be exported now: no text block is open and no
    /// gesture is in progress (ADR-T92-2).
    #[must_use]
    pub fn can_export(&self) -> bool {
        self.tools.text.edit.is_none() && self.gesture.is_none()
    }

    /// Records an export request if the view may be exported now. An
    /// export never needs a redraw of its own, so this returns `false`.
    fn ask_export(&mut self) -> bool {
        if self.can_export() {
            self.ask(Effect::ExportPng);
        }
        false
    }

    /// The open shortcut sheet, if any (ADR-T113-1).
    #[must_use]
    pub fn sheet(&self) -> Option<&Sheet> {
        self.modal.sheet()
    }

    /// Records an SVG export request if the drawing may be exported now
    /// (no open text block, no gesture); never needs a redraw.
    fn ask_svg_export(&mut self) -> bool {
        if self.can_export() {
            self.ask(Effect::ExportSvg);
        }
        false
    }

    /// Records the selection's box for the shell to copy as an image, or
    /// the view when nothing is selected, if the view may be exported now.
    /// Needs no redraw, so this returns `false` (ADR-T115-1, ADR-T207-1).
    fn ask_copy_image(&mut self) -> bool {
        if !self.can_export() {
            return false;
        }
        if let Some(bounds) = self.selection_bounds() {
            // A newer box replaces an older request not yet collected.
            self.effects
                .retain(|effect| !matches!(effect, Effect::CopyImage(_)));
            self.effects.push(Effect::CopyImage(bounds));
        } else {
            self.ask(Effect::CopyView);
        }
        false
    }

    /// The open command palette, if any (ADR-T111-1).
    #[must_use]
    pub fn palette(&self) -> Option<&CommandPalette> {
        self.modal.palette()
    }

    /// Whether there is an action to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.text_edit().map_or_else(
            || self.page_log.can_undo() || self.history.can_undo(),
            TextEdit::can_undo,
        )
    }

    /// Whether there is an action to redo.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.text_edit().map_or_else(
            || self.page_log.can_redo() || self.history.can_redo(),
            TextEdit::can_redo,
        )
    }

    /// Estimated heap bytes held by the undo history (ADR-T49-1) and the
    /// log of page operations (ADR-T250-1).
    #[must_use]
    pub fn history_bytes(&self) -> usize {
        self.history.bytes() + self.page_log.bytes()
    }

    /// Viewport size in pixels, as last reported by [`InputEvent::Resize`].
    #[must_use]
    pub fn viewport(&self) -> Vec2 {
        self.viewport
    }

    /// Records `pos` as the cursor if it is finite and returns it.
    fn track_cursor(&mut self, pos: Vec2) -> Option<Vec2> {
        let pos = pos.sanitize()?;
        self.cursor = pos;
        Some(pos)
    }

    /// Starts a gesture, unless one is already running and does not yield
    /// to `button`. With a text block open, a left press inside it moves
    /// the caret and any other press that does not pan commits it first
    /// (ADR-T29-2).
    fn pointer_down(&mut self, pos: Vec2, button: PointerButton, mods: Modifiers) -> bool {
        // The count is for this press, whatever it does.
        let clicks = std::mem::replace(&mut self.clicks, 1);
        let mut cancelled = false;
        if let Some(gesture) = self.gesture {
            if !gesture.yields_to(button) {
                return false;
            }
            cancelled = self.cancel_gesture();
        }
        // A press in the minimap moves the view there and never reaches a
        // tool (ADR-T110-1).
        if button == PointerButton::Left
            && self.space_held
            && let Some(map) = self.minimap().filter(|map| map.contains(pos))
        {
            self.gesture = Some(Gesture::Minimap {
                button,
                world: map.world(),
            });
            self.center_view(map.world_at(pos));
            return true;
        }
        let pans = match button {
            PointerButton::Middle => true,
            PointerButton::Left => self.tool == Tool::Hand || self.space_held,
            PointerButton::Right => false,
        };
        let mut committed = false;
        if !pans {
            let world = self.view.camera.screen_to_world(pos);
            let tol = self.view.camera.world_len(select::HIT_TOLERANCE_PX);
            if let Some(edit) = &mut self.tools.text.edit {
                // A second click stays in the text even outside its box:
                // the source can be smaller than what was clicked.
                if button == PointerButton::Left
                    && (clicks >= 2 || edit.bounds().expand(tol).contains(world))
                {
                    let by = if mods.shift {
                        edit.extend_to(world);
                        SelectBy::Char
                    } else {
                        edit.press_at(world, clicks)
                    };
                    self.gesture = Some(Gesture::select_text(button, by));
                    return true;
                }
                committed = self.finish_text();
            }
            if button == PointerButton::Left && self.tool == Tool::Select && mods == Modifiers::NONE
            {
                self.reedit = self.selected_text_at(world, tol).map(|id| (pos, id));
            }
        }
        if pans {
            self.gesture = Some(Gesture::Pan {
                button,
                pan: Pan::new(pos),
            });
            return cancelled;
        }
        let tool = if button == PointerButton::Right {
            Tool::Eraser
        } else {
            self.tool
        };
        self.gesture = Some(Gesture::for_tool(button, tool));
        self.tool_pointer(tool, Phase::Down, pos, mods) || committed || cancelled
    }

    /// Continues the gesture in progress, if any.
    fn pointer_move(&mut self, pos: Vec2, mods: Modifiers) -> bool {
        match &mut self.gesture {
            Some(Gesture::Pan { pan, .. }) => pan.drag(&mut self.view.camera, pos),
            Some(Gesture::Minimap { world, .. }) => {
                let world = *world;
                self.minimap_drag(world, pos)
            }
            Some(gesture @ Gesture::SelectText(..)) => {
                *gesture = gesture.moved();
                let Gesture::SelectText(_, by) = *gesture else {
                    return false;
                };
                self.select_text_to(pos, by)
            }
            Some(gesture) => {
                *gesture = gesture.moved();
                match gesture.tool() {
                    Some(tool) => self.tool_pointer(tool, Phase::Move, pos, mods),
                    None => false,
                }
            }
            None => false,
        }
    }

    /// Extends the selection of the open text to screen point `pos` by the
    /// units of `by`. Returns whether it changed.
    fn select_text_to(&mut self, pos: Vec2, by: SelectBy) -> bool {
        let world = self.view.camera.screen_to_world(pos);
        self.tools
            .text
            .edit
            .as_mut()
            .is_some_and(|edit| edit.drag_to(world, by))
    }

    /// How many steps of open texts were taken back or brought back
    /// (ADR-T280-1).
    #[must_use]
    pub fn text_walks(&self) -> u32 {
        self.text_walks
    }

    /// Takes back (`redo` false) or brings back the last change of the open
    /// text. Returns whether the view changed.
    fn step_text(&mut self, redo: bool) -> bool {
        let Some(edit) = &mut self.tools.text.edit else {
            return false;
        };
        let stepped = if redo { edit.redo() } else { edit.undo() };
        if stepped {
            self.end_text_selection_drag();
            self.text_walks = self.text_walks.wrapping_add(1);
        }
        stepped
    }

    /// Drops a drag that selects in the open text, which is going away.
    fn end_text_selection_drag(&mut self) {
        if matches!(self.gesture, Some(Gesture::SelectText(..))) {
            self.gesture = None;
        }
    }

    /// Ends the gesture in progress if `button` is the one driving it.
    fn pointer_up(&mut self, pos: Vec2, button: PointerButton, mods: Modifiers) -> bool {
        match self.gesture {
            Some(Gesture::Pan { button: b, mut pan }) if b == button => {
                self.gesture = None;
                pan.drag(&mut self.view.camera, pos)
            }
            Some(Gesture::Minimap { button: b, world }) if b == button => {
                self.gesture = None;
                self.minimap_drag(world, pos)
            }
            Some(gesture @ Gesture::SelectText(_, by)) if gesture.ends_on(button).is_some() => {
                self.gesture = None;
                self.select_text_to(pos, by);
                // The outline of a selected shape comes back.
                true
            }
            Some(gesture) if gesture.ends_on(button).is_some() => {
                let Some(tool) = gesture.tool() else {
                    return false;
                };
                self.gesture = None;
                let numbering = self.helpers().numbering;
                let next = self.helpers().next_number;
                let before = numbering.then(|| numbering::label_count(&self.doc, next));
                let changed = self.tool_pointer(tool, Phase::Up, pos, mods);
                if let Some(before) = before {
                    self.advance_numbering(before);
                }
                self.prune_selection();
                let reopened = self.reopen_clicked_text(pos);
                // The handles are hidden while a gesture is in progress, so
                // ending one that leaves them shown must redraw, even when a
                // click picked its shape at the press already (T184).
                let handles = self.selection_handles().is_some();
                changed || reopened || handles
            }
            _ => false,
        }
    }

    /// Moves the numbering counter on if the shapes labelled with it grew
    /// from `before` (ADR-T19-1).
    fn advance_numbering(&mut self, before: usize) {
        let helpers = &mut self.style.helpers;
        let after = numbering::label_count(&self.doc, helpers.next_number);
        helpers.next_number = numbering::advance(helpers.next_number, before, after);
    }

    /// Sends one pointer event to `tool`. Tools commit only on `Down` or
    /// `Up`, so a `Move` never touches the document revision.
    fn tool_pointer(&mut self, tool: Tool, phase: Phase, pos: Vec2, mods: Modifiers) -> bool {
        if phase == Phase::Move {
            self.send_pointer(tool, phase, pos, mods)
        } else {
            let appends = phase == Phase::Up && creates_shapes(tool);
            self.track_document(appends, |ed| ed.send_pointer(tool, phase, pos, mods))
        }
    }

    /// Runs `edit`, which may change the document through the history, and
    /// bumps the document revision if it did (ADR-T24-1): the history's
    /// change count moved (ADR-T49-1). Unless `appends` (the edit only ever
    /// inserts shapes on top) and the document grew, the base revision
    /// follows (ADR-T24-3).
    fn track_document(&mut self, appends: bool, edit: impl FnOnce(&mut Self) -> bool) -> bool {
        let before = self.history.changes();
        let len = self.doc.len();
        let changed = edit(self);
        if self.history.changes() != before {
            // An edit ends the undo of the page operations (ADR-T250-1).
            self.page_log.clear();
            self.stamp = PageStamp::next();
            self.doc_revision = self.doc_revision.wrapping_add(1);
            if !(appends && self.doc.len() > len) {
                self.doc_base_revision = self.doc_revision;
            }
        }
        changed
    }

    /// Delivers one pointer event to `tool`.
    fn send_pointer(&mut self, tool: Tool, phase: Phase, pos: Vec2, mods: Modifiers) -> bool {
        let pointer = Pointer {
            phase,
            pos,
            mods,
            pressure: self.pressure,
        };
        let mut ctx = ToolCtx {
            doc: &mut self.doc,
            history: &mut self.history,
            selection: &mut self.view.selection,
            clipboard: &mut self.clipboard,
            camera: &self.view.camera,
            tool,
            style: self.style,
            smoothing: self.smoothing,
            cursor: self.cursor,
        };
        self.tools.on_pointer(&mut ctx, pointer)
    }

    /// Runs an editing command (clipboard, selection) after cancelling the
    /// gesture, then drops selected ids that no longer exist.
    fn run_edit(&mut self, edit: impl FnOnce(&mut ToolCtx<'_>) -> bool) -> bool {
        let cancelled = self.cancel_gesture();
        let mut ctx = ToolCtx {
            doc: &mut self.doc,
            history: &mut self.history,
            selection: &mut self.view.selection,
            clipboard: &mut self.clipboard,
            camera: &self.view.camera,
            tool: self.tool,
            style: self.style,
            smoothing: self.smoothing,
            cursor: self.cursor,
        };
        let changed = edit(&mut ctx);
        self.prune_selection();
        changed || cancelled
    }

    /// Runs a copy or a cut, and tells the shell when it took shapes (T261).
    /// Returns whether a redraw is needed.
    fn take_copy(&mut self, copy: fn(&mut ToolCtx<'_>) -> bool) -> bool {
        // Looked at before the edit, since a cut empties the selection.
        let cancelled = self.cancel_gesture();
        self.prune_selection();
        let taken = !self.view.selection.is_empty();
        let changed = self.run_edit(copy);
        if taken {
            self.effects.push(Effect::Copied);
        }
        changed || cancelled
    }

    /// Replaces the only selected text block by the grid of its text, as
    /// one undo step (ADR-T84-1). Returns whether a redraw is needed.
    fn grid_from_selection(&mut self) -> bool {
        let &[id] = self.view.selection.as_slice() else {
            return false;
        };
        let Some(Shape::Text {
            origin,
            text,
            size,
            style,
        }) = self.doc.get(id)
        else {
            return false;
        };
        let (origin, size, color) = (*origin, *size, style.color);
        let parsed = TextTable::parse(text);
        let Some(grid) = self.table_grid(parsed, origin, size, color) else {
            return false;
        };
        self.run_edit(|ctx| {
            let tx = tx_replace(ctx.doc, id, grid);
            ctx.commit(tx)
        })
    }

    /// Replaces the only selected text block by the graph of its edges, as
    /// one undo step (ADR-T87-1). Returns whether a redraw is needed.
    fn graph_from_selection(&mut self) -> bool {
        // A `segtree:` block counts from the first number (ADR-T104-1).
        let first = self.style.helpers.first_number();
        self.block_to_shapes("graph", |text, origin, size, style| {
            let list = EdgeList::parse_numbered(text, first)?;
            Ok::<_, GraphError>(list.and_then(|list| list.shapes(origin, size, style)))
        })
    }

    /// Replaces the only selected text block by the coordinate plane of
    /// its points, as one undo step (ADR-T93-1). Returns whether a redraw
    /// is needed.
    fn plot_from_selection(&mut self) -> bool {
        self.block_to_shapes("plot", |text, origin, size, style| {
            let list = PointList::parse(text)?;
            Ok::<_, PlotError>(list.and_then(|list| list.shapes(origin, size, style)))
        })
    }

    /// Replaces the only selected text block by what `build` makes of its
    /// text, origin and size, in its colour and the current line width.
    /// A refusal becomes a notice naming `what`. Returns whether a redraw
    /// is needed.
    fn block_to_shapes<E: std::fmt::Display>(
        &mut self,
        what: &str,
        build: impl FnOnce(&str, Vec2, f32, Style) -> Result<Option<Vec<Shape>>, E>,
    ) -> bool {
        let &[id] = self.view.selection.as_slice() else {
            return false;
        };
        let Some(Shape::Text {
            origin,
            text,
            size,
            style,
        }) = self.doc.get(id)
        else {
            return false;
        };
        let style = Style {
            color: style.color,
            width: self.view.camera.world_len(self.style.width_px),
        };
        match build(text, *origin, *size, style) {
            Ok(Some(shapes)) => self.run_edit(|ctx| layout::replace_block(ctx, id, shapes)),
            Ok(None) => false,
            Err(err) => {
                self.notice = Some(format!("{what} from text refused: {err}"));
                false
            }
        }
    }

    /// Builds the grid of clipboard `text` at the cursor, as one undo step,
    /// and selects it (ADR-T84-1). Returns whether a redraw is needed.
    fn grid_from_clipboard(&mut self, text: &str) -> bool {
        if self.tools.text.edit.is_some() {
            return false;
        }
        let corner = self.view.camera.screen_to_world(self.cursor);
        let new_size = self.tools.text.new_size_px(self.style.width_px);
        let size = self.view.camera.world_len(new_size);
        let parsed = TextTable::parse(text);
        let Some(grid) = self.table_grid(parsed, corner, size, self.style.color) else {
            return false;
        };
        self.track_document(true, |ed| {
            ed.run_edit(|ctx| clipboard::insert_copies(ctx, vec![grid], Vec2::ZERO))
        })
    }

    /// The grid of a parsed table in the current line width, or `None`:
    /// there is no table, or it was refused and the reason is now the
    /// notice (ADR-T84-1).
    fn table_grid(
        &mut self,
        parsed: Result<Option<TextTable>, TableError>,
        corner: Vec2,
        text_size: f32,
        color: ColorId,
    ) -> Option<Shape> {
        let table = parsed
            .inspect_err(|err| self.notice = Some(format!("grid from text refused: {err}")))
            .ok()??;
        let style = Style {
            color,
            width: self.view.camera.world_len(self.style.width_px),
        };
        table.shape(corner, text_size, style, self.style.helpers.numbering)
    }

    /// Handles a key while a text block is open: editing keys edit it,
    /// `Ctrl+[` / `Ctrl+]` resize it, `Esc` and `Ctrl+Enter` commit it,
    /// `Ctrl+Z` takes back its last change, in a grid cell `Tab` and
    /// `Enter` (with or without `Shift`) move to another cell, every other
    /// key does nothing (ADR-T29-2, ADR-T29-3, ADR-T31-1, ADR-T280-1).
    /// Returns whether a redraw is needed.
    #[allow(clippy::wildcard_enum_match_arm, reason = "key table, ADR-T131-1")]
    fn text_key(&mut self, key: Key, mods: Modifiers) -> bool {
        let ctrl_only = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        let shift_only = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        let ctrl_shift = Modifiers {
            shift: true,
            ..ctrl_only
        };
        let in_cell = self
            .text_edit()
            .and_then(TextEdit::host)
            .is_some_and(|host| matches!(host.slot, TextSlot::Cell { .. }));
        match key {
            Key::Escape => return self.finish_text(),
            Key::Enter if mods.ctrl => return self.finish_text(),
            Key::Z if mods == ctrl_only => return self.step_text(false),
            Key::Z if mods == ctrl_shift => return self.step_text(true),
            Key::Y if mods == ctrl_only => return self.step_text(true),
            Key::C | Key::X if mods == ctrl_only => return self.copy_open_text(key == Key::X),
            // ADR-T31-1: Tab and Enter walk the cells of a grid.
            Key::Tab | Key::Enter if in_cell && (mods == Modifiers::NONE || mods == shift_only) => {
                let step = match (key, mods.shift) {
                    (Key::Tab, false) => CellStep::Next,
                    (Key::Tab, true) => CellStep::Prev,
                    (_, false) => CellStep::Down,
                    (_, true) => CellStep::Up,
                };
                return self.step_cell(step);
            }
            _ => {}
        }
        let Some(edit) = &mut self.tools.text.edit else {
            return false;
        };
        let go = |to, word_or_end| if mods.ctrl { word_or_end } else { to };
        let to = match key {
            // ADR-T29-3: grow or shrink the open block.
            Key::BracketLeft | Key::BracketRight if mods == ctrl_only => {
                return edit.step_size(key == Key::BracketRight, self.view.camera.zoom());
            }
            Key::A if mods == ctrl_only => return edit.select_all(),
            Key::Enter => return edit.insert('\n'),
            Key::Tab => return edit.tab(),
            Key::Backspace if mods.ctrl => return edit.delete_word(false),
            Key::Delete if mods.ctrl => return edit.delete_word(true),
            Key::Backspace => return edit.backspace(),
            Key::Delete => return edit.delete(),
            Key::ArrowLeft => go(CaretMove::Left, CaretMove::WordLeft),
            Key::ArrowRight => go(CaretMove::Right, CaretMove::WordRight),
            Key::ArrowUp => CaretMove::Up,
            Key::ArrowDown => CaretMove::Down,
            Key::Home => go(CaretMove::LineStart, CaretMove::TextStart),
            Key::End => go(CaretMove::LineEnd, CaretMove::TextEnd),
            _ => return false,
        };
        edit.go(to, mods.shift)
    }

    /// Asks for the selected text on the clipboard, and with `cut` removes it.
    /// Returns whether the view changed.
    fn copy_open_text(&mut self, cut: bool) -> bool {
        let Some(edit) = &mut self.tools.text.edit else {
            return false;
        };
        let Some(text) = edit.selected_text().map(str::to_owned) else {
            return false;
        };
        self.effects
            .push(Effect::Clipboard(ClipboardOp::Write(text)));
        cut && edit.delete()
    }

    /// Ends the open text block, committing it as one undo step: a new
    /// block is inserted, a changed one replaced, a blank one removed
    /// (ADR-T29-2). A resized block's on-screen size, kept to the text
    /// ladder's range, becomes the size of new blocks (ADR-T37-1,
    /// ADR-T76-1). Returns whether there was a block.
    fn finish_text(&mut self) -> bool {
        let Some(edit) = self.tools.text.edit.take() else {
            return false;
        };
        self.end_text_selection_drag();
        let px = edit.size * self.view.camera.zoom();
        if edit.resized() && px.is_finite() && px > 0.0 {
            let lowest = text::text_size_px(MIN_WIDTH_PX);
            let highest = text::text_size_px(MAX_WIDTH_PX);
            self.tools.text.size_px = Some(px.clamp(lowest, highest));
        }
        if let Some(host) = edit.host().copied() {
            self.track_document(false, |ed| {
                let Some(shape) = ed.doc.get(host.id) else {
                    return false;
                };
                let changed = shape.clone().with_slot_text(host.slot, edit.shape_text());
                if &changed == shape {
                    return false;
                }
                let tx = tx_replace(&ed.doc, host.id, changed);
                !tx.is_empty() && ed.history.commit(&mut ed.doc, tx).is_ok()
            });
            return true;
        }
        let appends = edit.target().is_none();
        self.track_document(appends, |ed| {
            let target = edit.target().filter(|id| ed.doc.get(*id).is_some());
            let tx = match target {
                Some(id) if edit.is_blank() => tx_remove(&ed.doc, &[id]),
                Some(id) if ed.doc.get(id) == Some(&edit.shape()) => return false,
                Some(id) => tx_replace(&ed.doc, id, edit.shape()),
                None if edit.is_blank() => return false,
                None => tx_insert(&mut ed.doc, [edit.shape()]),
            };
            let changed = !tx.is_empty() && ed.history.commit(&mut ed.doc, tx).is_ok();
            ed.prune_selection();
            changed
        });
        true
    }

    /// Commits the open grid cell and opens the cell one `step` away, its
    /// caret at the end; a new cell takes the size of the one left. Does
    /// nothing, returning `false`, when there is no such cell (ADR-T31-1).
    fn step_cell(&mut self, step: CellStep) -> bool {
        let Some(edit) = &self.tools.text.edit else {
            return false;
        };
        let Some(host) = edit.host().copied() else {
            return false;
        };
        let TextSlot::Cell { col, row } = host.slot else {
            return false;
        };
        let size = edit.size;
        let next = self
            .doc
            .get(host.id)
            .and_then(|shape| shape.grid_cell_step(col, row, step));
        let Some((col, row)) = next else {
            return false;
        };
        self.finish_text();
        let slot = TextSlot::Cell { col, row };
        self.tools.text.edit = self
            .doc
            .get(host.id)
            .and_then(|shape| TextEdit::open_in(host.id, shape, slot, size));
        true
    }

    /// Throws the open text block away. Returns whether there was one.
    fn cancel_text(&mut self) -> bool {
        self.end_text_selection_drag();
        self.tools.text.edit.take().is_some()
    }

    /// The only selected shape at world `p` (tolerance `tol`) if it can
    /// host text at `p` (ADR-T31-1, ADR-T52-1). Free `Shape::Text` blocks
    /// stay selected in `Tool::Select` so they keep their resize handles
    /// and can be resized, moved or converted; `Tool::Text` re-opens them.
    fn selected_text_at(&self, p: Vec2, tol: f32) -> Option<ShapeId> {
        let &[selected] = self.view.selection.as_slice() else {
            return None;
        };
        match self.doc.topmost_where(|shape| shape.hit(p, tol)) {
            Some(id) if id == selected => {
                let shape = self.doc.get(id)?;
                shape.text_host_at(p).is_some().then_some(id)
            }
            None => {
                let shape = self.doc.get(selected)?;
                shape.text_host_at(p).is_some().then_some(selected)
            }
            Some(_) => None,
        }
    }

    /// Re-opens the text block of a Select press armed in
    /// [`Editor::pointer_down`] if the release at `pos` makes it a click
    /// and the block is still the only selection. Returns whether it did.
    fn reopen_clicked_text(&mut self, pos: Vec2) -> bool {
        let Some((start, id)) = self.reedit.take() else {
            return false;
        };
        if start.distance(pos) >= select::CLICK_SLOP_PX || self.view.selection != [id] {
            return false;
        }
        let at = self.view.camera.screen_to_world(pos);
        let size = self
            .view
            .camera
            .world_len(self.tools.text.new_size_px(self.style.width_px));
        self.tools.text.edit = self
            .doc
            .get(id)
            .and_then(|shape| match shape.text_host_at(at) {
                Some(slot) => TextEdit::open_in(id, shape, slot, size),
                None => TextEdit::open(id, shape, at),
            });
        self.tools.text.edit.is_some()
    }

    /// Discards the gesture in progress. Returns whether there was one.
    fn cancel_gesture(&mut self) -> bool {
        self.reedit = None;
        let Some(gesture) = self.gesture.take() else {
            return false;
        };
        if let Some(tool) = gesture.tool() {
            self.tools.cancel(tool);
        }
        true
    }

    /// Sets the stroke width if `width` is `Some`, and forgets the
    /// remembered text size either way (ADR-T37-1). Returns whether the
    /// width changed.
    fn set_width(&mut self, width: Option<f32>) -> bool {
        self.tools.text.size_px = None;
        width.is_some_and(|width| {
            self.style.width_px = width;
            true
        })
    }

    /// Removes every unlocked shape as one undo step, after cancelling the
    /// gesture (ADR-T107-1). Returns whether anything changed.
    fn clear_all(&mut self) -> bool {
        let cancelled = self.cancel_gesture();
        let tx = tx_clear(&self.doc);
        if tx.is_empty() {
            return cancelled;
        }
        let changed = self.history.commit(&mut self.doc, tx).is_ok();
        self.view.selection.clear();
        changed || cancelled
    }

    /// Locks the selected shapes as one undo step and clears the selection,
    /// after cancelling the gesture (ADR-T107-2). Returns whether anything
    /// changed.
    fn lock_selection(&mut self) -> bool {
        let cancelled = self.cancel_gesture();
        self.prune_selection();
        let tx = tx_lock(&self.doc, &self.view.selection);
        let locked = !tx.is_empty() && self.history.commit(&mut self.doc, tx).is_ok();
        let deselected = !self.view.selection.is_empty();
        self.view.selection.clear();
        locked || deselected || cancelled
    }

    /// Unlocks every locked shape as one undo step, after cancelling the
    /// gesture (ADR-T107-2). Returns whether anything changed.
    fn unlock_all(&mut self) -> bool {
        let cancelled = self.cancel_gesture();
        let tx = tx_unlock_all(&self.doc);
        let unlocked = !tx.is_empty() && self.history.commit(&mut self.doc, tx).is_ok();
        unlocked || cancelled
    }

    /// The id and shape of the grid the arrow keys resize: the Select tool
    /// is active and that grid is the whole selection (ADR-T85-1).
    fn resizable_grid(&self) -> Option<(ShapeId, &Shape)> {
        let [id] = *self.view.selection.as_slice() else {
            return None;
        };
        let shape = self.doc.get(id)?;
        (self.tool == Tool::Select && matches!(shape, Shape::Grid { .. })).then_some((id, shape))
    }

    /// Adds `cols` columns and `rows` rows to the [`Self::resizable_grid`]
    /// as one undo step, cancelling the gesture in progress first. A step
    /// that changes nothing leaves the gesture alone. Returns whether
    /// anything changed.
    fn resize_selected_grid(&mut self, cols: i32, rows: i32) -> bool {
        let stepped = self
            .resizable_grid()
            .and_then(|(id, shape)| Some((id, shape.grid_stepped(cols, rows)?)));
        let Some((id, stepped)) = stepped else {
            return false;
        };
        self.cancel_gesture();
        let tx = tx_replace(&self.doc, id, stepped);
        self.history.commit(&mut self.doc, tx).is_ok()
    }

    /// Moves the selection up or down the stacking order as one undo step
    /// (ADR-T100-1). Does nothing during a gesture, with an empty
    /// selection, or when the order would not change. Returns whether the
    /// document changed.
    fn restack(&mut self, to: Restack) -> bool {
        if self.gesture.is_some() {
            return false;
        }
        self.prune_selection();
        let Some(bounds) = self.selection_bounds() else {
            return false;
        };
        let selected: IdSet = self.view.selection.iter().copied().collect();
        let is_selected = |(_, (id, _)): &(usize, (ShapeId, &Shape))| selected.contains(id);
        let (lowest, highest) = {
            let mut indices = self
                .doc
                .shapes()
                .enumerate()
                .filter(is_selected)
                .map(|(index, _)| index);
            let Some(lowest) = indices.next() else {
                return false;
            };
            (lowest, indices.next_back().unwrap_or(lowest))
        };
        let count = selected.len();
        let overlaps = |entry: &(usize, (ShapeId, &Shape))| {
            !is_selected(entry) && entry.1.1.bounds().intersects(&bounds)
        };
        // `below` counts the unselected shapes left under the block.
        let below = match to {
            Restack::Top => usize::MAX,
            Restack::Bottom => 0,
            Restack::Up => {
                let target = self
                    .doc
                    .shapes()
                    .enumerate()
                    .skip(highest + 1)
                    .find(overlaps);
                // Every selected shape lies under the target.
                let Some((index, _)) = target else {
                    return false;
                };
                index + 1 - count
            }
            Restack::Down => {
                let target = self
                    .doc
                    .shapes()
                    .enumerate()
                    .take(lowest)
                    .rev()
                    .find(overlaps);
                // No selected shape lies under the target.
                let Some((index, _)) = target else {
                    return false;
                };
                index
            }
        };
        let tx = tx_restack(&self.doc, &self.view.selection, below);
        !tx.is_empty() && self.history.commit(&mut self.doc, tx).is_ok()
    }

    /// Runs an align or distribute `edit` on the selection (ADR-T101-1).
    /// Unlike [`Self::run_edit`] it does nothing during a gesture rather
    /// than cancelling it. Returns whether the document changed.
    fn arrange(&mut self, edit: impl FnOnce(&mut ToolCtx<'_>) -> bool) -> bool {
        if self.gesture.is_some() {
            return false;
        }
        self.run_edit(edit)
    }

    /// Replaces the last pen stroke by the shape it looks like, as one undo
    /// step (ADR-T109-1). Does nothing during a gesture, when the newest
    /// undo step is not the insertion of one stroke, after an undo, or when
    /// the stroke fits nothing. Returns whether the document changed.
    fn recognize_last_stroke(&mut self) -> bool {
        if self.gesture.is_some() {
            return false;
        }
        let (undo, redo, _, _) = self.history.parts();
        let Some(last) = undo.back() else {
            return false;
        };
        let [
            Edit::Insert {
                id,
                shape: Shape::Stroke { .. },
                ..
            },
        ] = last.edits()
        else {
            return false;
        };
        let id = *id;
        if !redo.is_empty() {
            return false;
        }
        let Some(shape) = self.doc.get(id).and_then(recognize::recognize) else {
            return false;
        };
        let tx = tx_replace(&self.doc, id, shape);
        self.history.commit(&mut self.doc, tx).is_ok()
    }

    /// Removes selected ids that are no longer in the document or are
    /// locked (ADR-T107-1).
    fn prune_selection(&mut self) {
        select::prune(&mut self.view.selection, &self.doc);
    }
}

/// Reads a `camera` record: offset and a zoom inside the zoom range.
fn read_camera(r: &mut Reader<'_>) -> Result<Camera, SnapshotError> {
    let mut t = r.record("camera")?;
    let offset = t.get()?;
    let zoom = t.f32("zoom")?;
    t.end()?;
    if !(ZOOM_MIN..=ZOOM_MAX).contains(&zoom) {
        return Err(t.error(format!("zoom {zoom} outside [{ZOOM_MIN}, {ZOOM_MAX}]")));
    }
    Ok(Camera::new(offset, zoom))
}

/// Whether `tool` commits only new shapes on top, on pointer up.
fn creates_shapes(tool: Tool) -> bool {
    matches!(
        tool,
        Tool::Pen | Tool::Line | Tool::Arrow | Tool::Rect | Tool::Ellipse | Tool::Grid
    )
}

/// Whether `command` can change the document (through the history).
fn edits_document(command: Command) -> bool {
    matches!(
        command,
        Command::Undo
            | Command::Redo
            | Command::Cut
            | Command::Paste
            | Command::Duplicate
            | Command::GridFromText
            | Command::GraphFromText
            | Command::PlotFromText
            | Command::DeleteSelection
            | Command::ClearAll
            | Command::LockSelection
            | Command::UnlockAll
            | Command::GridCols(_)
            | Command::GridRows(_)
            | Command::ScaleUp
            | Command::ScaleDown
            | Command::RaiseSelection
            | Command::LowerSelection
            | Command::SelectionToTop
            | Command::SelectionToBottom
            | Command::Align(_)
            | Command::Distribute(_)
            | Command::RecognizeShape
    )
}

/// Where a restack command moves the selection (ADR-T100-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Restack {
    /// Past the nearest overlapping unselected shape above it.
    Up,
    /// Past the nearest overlapping unselected shape below it.
    Down,
    /// Above every unselected shape.
    Top,
    /// Below every unselected shape.
    Bottom,
}

/// Executes a helper command on `helpers`. Returns whether anything changed;
/// other commands change nothing.
fn apply_helper(helpers: &mut Helpers, command: Command) -> bool {
    match command {
        Command::ToggleSmartSnap => {
            helpers.smart_snap = !helpers.smart_snap;
            true
        }
        Command::ToggleGridSnap => {
            helpers.grid_snap = !helpers.grid_snap;
            true
        }
        Command::ToggleNumbering => {
            helpers.numbering = !helpers.numbering;
            true
        }
        Command::ResetNumbering => {
            let first = helpers.first_number();
            let changed = helpers.next_number != first;
            helpers.next_number = first;
            changed
        }
        Command::ToggleZeroBased => {
            helpers.zero_based = !helpers.zero_based;
            helpers.next_number = helpers.first_number();
            true
        }
        Command::GridCols(delta) => step_cells(&mut helpers.grid_cols, delta),
        Command::GridRows(delta) => step_cells(&mut helpers.grid_rows, delta),
        Command::SetTool(_)
        | Command::SetColor(_)
        | Command::WidthUp
        | Command::WidthDown
        | Command::CycleSmoothing
        | Command::Undo
        | Command::Redo
        | Command::Copy
        | Command::Cut
        | Command::Paste
        | Command::Duplicate
        | Command::SelectAll
        | Command::GridFromText
        | Command::GraphFromText
        | Command::ScaleUp
        | Command::ScaleDown
        | Command::PlotFromText
        | Command::RaiseSelection
        | Command::LowerSelection
        | Command::SelectionToTop
        | Command::SelectionToBottom
        | Command::Align(_)
        | Command::Distribute(_)
        | Command::RecognizeShape
        | Command::DeleteSelection
        | Command::ClearAll
        | Command::LockSelection
        | Command::UnlockAll
        | Command::Cancel
        | Command::ResetView
        | Command::FitView
        | Command::GoToPage(_)
        | Command::Page(..)
        | Command::ToggleToolbar
        | Command::ExportView
        | Command::SaveFile
        | Command::ExportSvg
        | Command::CopyImage => false,
    }
}

/// Adds `delta` to the grid dimension `cells`, clamped to
/// `1..=GRID_MAX_CELLS`. Returns whether it changed.
fn step_cells(cells: &mut u32, delta: i32) -> bool {
    let stepped = stepped_cells(*cells, delta);
    let changed = *cells != stepped;
    *cells = stepped;
    changed
}

/// Reads the `document` section and checks that no numbered rectangle or
/// ellipse holds text (snapshots, ADR-T74-1, ADR-T52-1).
fn read_numbered_document(r: &mut Reader<'_>) -> Result<Document, SnapshotError> {
    let line = r.line();
    let doc = snapshot::read_document(r)?;
    let both = doc
        .shapes()
        .find(|(_, s)| s.label().is_some() && s.slot_text(TextSlot::Shape).is_some());
    match both {
        Some((id, _)) => Err(SnapshotError::new(
            line,
            format!("numbered shape {id:?} holds text"),
        )),
        None => Ok(doc),
    }
}

/// Reads the `style` record (width on the ladder) and the helpers.
fn read_style(r: &mut Reader<'_>) -> Result<DrawStyle, SnapshotError> {
    let mut t = r.record("style")?;
    let color = t.get()?;
    let width_px = t.f32("width")?;
    t.end()?;
    if !WIDTH_LADDER_PX
        .iter()
        .any(|w| w.to_bits() == width_px.to_bits())
    {
        return Err(t.error(format!("width {width_px} is not on the width ladder")));
    }
    let helpers = read_helpers(r)?;
    Ok(DrawStyle {
        color,
        width_px,
        helpers,
    })
}

/// Reads the `helpers` record (snapshots, ADR-T74-1).
fn read_helpers(r: &mut Reader<'_>) -> Result<Helpers, SnapshotError> {
    let mut t = r.record("helpers")?;
    let helpers = Helpers {
        smart_snap: t.bool("smart snap")?,
        grid_snap: t.bool("grid snap")?,
        numbering: t.bool("numbering")?,
        next_number: t.number("next number")?,
        grid_cols: t.number("grid columns")?,
        grid_rows: t.number("grid rows")?,
        // Last token, the old reserved one (ADR-T86-1).
        zero_based: t.bool("zero based")?,
    };
    t.end()?;
    let cells = 1..=GRID_MAX_CELLS;
    if helpers.next_number < helpers.first_number()
        || !cells.contains(&helpers.grid_cols)
        || !cells.contains(&helpers.grid_rows)
    {
        return Err(t.error("helper settings out of range"));
    }
    Ok(helpers)
}

/// Reads a record holding one flag, such as `toolbar` or `space`
/// (snapshots, ADR-T74-1).
fn read_flag(r: &mut Reader<'_>, key: &str) -> Result<bool, SnapshotError> {
    let mut t = r.record(key)?;
    let flag = t.bool(key)?;
    t.end()?;
    Ok(flag)
}

/// Reads the `gesture` record (snapshots, ADR-T74-1).
fn read_gesture(r: &mut Reader<'_>) -> Result<Option<Gesture>, SnapshotError> {
    let mut t = r.record("gesture")?;
    let gesture = if t.none() {
        None
    } else {
        match t.word("gesture")? {
            "pan" => Some(Gesture::Pan {
                button: t.get()?,
                pan: Pan::new(t.get()?),
            }),
            "minimap" => Some(Gesture::Minimap {
                button: t.get()?,
                world: t.get()?,
            }),
            "tool" => {
                let gesture = Gesture::for_tool(t.get()?, t.get()?);
                if t.bool("fresh")? {
                    Some(gesture)
                } else {
                    Some(gesture.moved())
                }
            }
            "select-text" => {
                let button = t.get()?;
                let fresh = t.bool("fresh")?;
                // By characters nothing follows. An index past the text is
                // snapped when it is used.
                let by = if t.at_end() {
                    SelectBy::Char
                } else {
                    match t.word("selection unit")? {
                        "word" => SelectBy::Word(t.number("selection index")?),
                        "line" => SelectBy::Line(t.number("selection index")?),
                        other => {
                            return Err(t.error(format!("unknown selection unit `{other}`")));
                        }
                    }
                };
                let gesture = Gesture::select_text(button, by);
                if fresh {
                    Some(gesture)
                } else {
                    Some(gesture.moved())
                }
            }
            other => return Err(t.error(format!("unknown gesture `{other}`"))),
        }
    };
    t.end()?;
    Ok(gesture)
}

/// Reads the `[history]` section (snapshots, ADR-T74-1).
fn read_history(r: &mut Reader<'_>) -> Result<History, SnapshotError> {
    r.section("history")?;
    let mut t = r.record("limits")?;
    let limit: usize = t.number("undo limit")?;
    let budget: usize = t.number("byte budget")?;
    t.end()?;
    if limit == 0 {
        return Err(t.error("undo limit is 0"));
    }
    let undo = snapshot::read_transactions(r, "undo")?;
    if undo.len() > limit {
        return Err(SnapshotError::new(
            r.line(),
            format!("{} undo entries above the limit {limit}", undo.len()),
        ));
    }
    let redo = snapshot::read_transactions(r, "redo")?;
    let history = History::from_parts(undo.into(), redo, limit, budget);
    Ok(history)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::{Camera, ZOOM_STEP};
    use crate::core::document::tx_insert;
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::history::HISTORY_LIMIT;
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::core::numbering::FIRST_NUMBER;
    use crate::core::palette::ColorId;
    use crate::core::shape::GRID_MAX_CELLS;
    use crate::core::shape::{Shape, ShapeText, Style, TextSlot};
    use crate::core::sheet;
    use crate::core::smoothing::SmoothingLevel;
    use crate::core::tap::PEN_TAP_SLOP_PX;
    use crate::machine::Effect;

    const NONE: Modifiers = Modifiers::NONE;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Shape {
        Shape::Rect {
            a: Vec2::new(x, y),
            b: Vec2::new(x + w, y + h),
            style: Style {
                color: ColorId::INK,
                width: 1.0,
            },
            fill: None,
            label: None,
            text: None,
        }
    }

    /// Editor whose document holds `shapes`, committed as one undo step.
    fn editor_with(shapes: Vec<Shape>) -> Editor {
        let mut ed = Editor::new();
        let tx = tx_insert(&mut ed.doc, shapes);
        assert!(ed.history.commit(&mut ed.doc, tx).is_ok());
        ed
    }

    fn ids(ed: &Editor) -> Vec<ShapeId> {
        ed.document().shapes().map(|(id, _)| id).collect()
    }

    fn down(ed: &mut Editor, button: PointerButton, x: f32, y: f32) -> bool {
        ed.handle(InputEvent::PointerDown {
            pos: Vec2::new(x, y),
            button,
            mods: NONE,
        })
    }

    fn move_to(ed: &mut Editor, x: f32, y: f32) -> bool {
        ed.handle(InputEvent::PointerMove {
            pos: Vec2::new(x, y),
            mods: NONE,
        })
    }

    fn up(ed: &mut Editor, button: PointerButton, x: f32, y: f32) -> bool {
        ed.handle(InputEvent::PointerUp {
            pos: Vec2::new(x, y),
            button,
            mods: NONE,
        })
    }

    fn key(ed: &mut Editor, key: Key) -> bool {
        ed.handle(InputEvent::KeyDown { key, mods: NONE })
    }

    fn origin_on_screen(ed: &Editor) -> Vec2 {
        ed.camera().world_to_screen(Vec2::ZERO)
    }

    // ---- AC-8 defaults ----------------------------------------------------

    #[test]
    fn new_editor_defaults() {
        let ed = Editor::new();

        assert_eq!(ed.tool(), Tool::Pen);
        assert_eq!(ed.style().color, ColorId::INK);
        assert!(approx_eq(ed.style().width_px, DEFAULT_WIDTH_PX, 1e-6));
        assert_eq!(ed.smoothing(), SmoothingLevel::Low);
        assert_eq!(*ed.camera(), Camera::default());
        assert!(ed.toolbar_visible());
        assert!(ed.document().is_empty());
        assert_eq!(ed.selection(), []);
        assert!(ed.selection_bounds().is_none());
        assert!(ed.preview().is_none());
        assert_eq!(ed.overlay(), Overlay::default());
        assert!(!ed.can_undo() && !ed.can_redo());
        assert_eq!(ed.active_gesture(), None);
    }

    #[test]
    fn selection_bounds_unions_selected_shapes() {
        // Arrange
        let mut ed = editor_with(vec![
            rect(0.0, 0.0, 10.0, 10.0),
            rect(50.0, 50.0, 10.0, 10.0),
            rect(100.0, 100.0, 10.0, 10.0),
        ]);
        let all = ids(&ed);
        ed.view.selection = vec![all[0], all[1]];

        // Act
        let Some(bounds) = ed.selection_bounds() else {
            panic!("selection is not empty");
        };

        // Assert: bounds include half the outline width on every side.
        let expected = rect(0.0, 0.0, 10.0, 10.0)
            .bounds()
            .union(&rect(50.0, 50.0, 10.0, 10.0).bounds());
        assert!(bounds.min.approx_eq(expected.min, 1e-3));
        assert!(bounds.max.approx_eq(expected.max, 1e-3));
    }

    #[test]
    fn selection_bounds_none_when_empty() {
        let ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);

        assert!(ed.selection_bounds().is_none());
    }

    // ---- AC-4 boundary ----------------------------------------------------

    #[test]
    fn non_finite_pointer_ignored() {
        let mut ed = Editor::new();

        assert!(!down(&mut ed, PointerButton::Middle, f32::NAN, 0.0));
        assert_eq!(ed.active_gesture(), None);

        assert!(!down(&mut ed, PointerButton::Middle, 0.0, 0.0));
        assert!(!move_to(&mut ed, f32::INFINITY, 5.0));
        assert!(!up(&mut ed, PointerButton::Middle, 1.0, f32::NEG_INFINITY));
        assert_eq!(*ed.camera(), Camera::default());
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Pan));
    }

    #[test]
    fn non_finite_scroll_ignored() {
        let mut ed = Editor::new();

        let changed = ed.handle(InputEvent::Scroll {
            pos: Vec2::new(10.0, 10.0),
            delta: f32::NAN,
        }) || ed.handle(InputEvent::Scroll {
            pos: Vec2::new(f32::NAN, 10.0),
            delta: 1.0,
        });

        assert!(!changed);
        assert_eq!(*ed.camera(), Camera::default());
    }

    #[test]
    fn resize_sets_viewport() {
        let mut ed = Editor::new();

        assert!(ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        }));
        assert!(ed.viewport().approx_eq(Vec2::new(800.0, 600.0), 1e-6));
    }

    #[test]
    fn non_finite_resize_ignored() {
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });

        assert!(!ed.handle(InputEvent::Resize {
            size: Vec2::new(f32::NAN, 600.0),
        }));
        assert!(!ed.handle(InputEvent::Resize {
            size: Vec2::new(-1.0, 600.0),
        }));
        assert!(ed.viewport().approx_eq(Vec2::new(800.0, 600.0), 1e-6));
    }

    // ---- AC-5 navigation --------------------------------------------------

    #[test]
    fn scroll_zooms_at_cursor() {
        // Arrange
        let mut ed = Editor::new();
        let cursor = Vec2::new(100.0, 50.0);
        let world_before = ed.camera().screen_to_world(cursor);

        // Act
        let changed = ed.handle(InputEvent::Scroll {
            pos: cursor,
            delta: 1.0,
        });

        // Assert
        assert!(changed);
        assert!(approx_eq(ed.camera().zoom(), ZOOM_STEP, 1e-5));
        assert!(
            ed.camera()
                .screen_to_world(cursor)
                .approx_eq(world_before, 1e-3)
        );
    }

    #[test]
    fn middle_drag_pans_from_any_tool() {
        for tool in Tool::ALL {
            // Arrange
            let mut ed = Editor::new();
            ed.apply(Command::SetTool(tool));

            // Act
            down(&mut ed, PointerButton::Middle, 10.0, 10.0);
            let moved = move_to(&mut ed, 30.0, 40.0);
            up(&mut ed, PointerButton::Middle, 30.0, 40.0);

            // Assert
            assert!(moved, "{tool:?}");
            assert!(
                origin_on_screen(&ed).approx_eq(Vec2::new(20.0, 30.0), 1e-4),
                "{tool:?}"
            );
            assert!(ed.document().is_empty(), "{tool:?}");
            assert_eq!(ed.active_gesture(), None, "{tool:?}");
        }
    }

    #[test]
    fn space_drag_pans() {
        // Arrange
        let mut ed = Editor::new();

        // Act
        key(&mut ed, Key::Space);
        down(&mut ed, PointerButton::Left, 0.0, 0.0);
        move_to(&mut ed, 5.0, 5.0);
        ed.handle(InputEvent::KeyUp {
            key: Key::Space,
            mods: NONE,
        });
        move_to(&mut ed, 10.0, -20.0);
        up(&mut ed, PointerButton::Left, 10.0, -20.0);

        // Assert
        assert!(origin_on_screen(&ed).approx_eq(Vec2::new(10.0, -20.0), 1e-4));
        assert_eq!(ed.active_gesture(), None);
    }

    #[test]
    fn hand_tool_drag_pans() {
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Hand));

        down(&mut ed, PointerButton::Left, 0.0, 0.0);
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Pan));
        move_to(&mut ed, -7.0, 3.0);
        up(&mut ed, PointerButton::Left, -7.0, 3.0);

        assert!(origin_on_screen(&ed).approx_eq(Vec2::new(-7.0, 3.0), 1e-4));
    }

    // ---- AC-6 routing -----------------------------------------------------

    #[test]
    fn right_drag_routes_to_eraser() {
        for tool in [Tool::Pen, Tool::Rect, Tool::Select, Tool::Hand] {
            let mut ed = Editor::new();
            ed.apply(Command::SetTool(tool));

            down(&mut ed, PointerButton::Right, 0.0, 0.0);
            assert_eq!(
                ed.active_gesture(),
                Some(ActiveGesture::Tool(Tool::Eraser)),
                "{tool:?}"
            );
            assert_eq!(ed.tool(), tool, "right drag must not switch the tool");
            up(&mut ed, PointerButton::Right, 0.0, 0.0);
            assert_eq!(ed.active_gesture(), None);
        }
    }

    #[test]
    fn eraser_area_is_known_while_erasing() {
        // Arrange
        let mut ed = Editor::new();
        assert_eq!(ed.eraser_area(), None, "the pen has none");

        // Act: a right drag with the pen, made wide.
        down(&mut ed, PointerButton::Right, 10.0, 20.0);
        let grown = ed.set_eraser_radius(30.0);
        move_to(&mut ed, 40.0, 50.0);
        let erasing = ed.eraser_area();
        up(&mut ed, PointerButton::Right, 40.0, 50.0);
        let after = ed.eraser_area();
        let set_when_idle = ed.set_eraser_radius(30.0);
        ed.apply(Command::SetTool(Tool::Eraser));
        let waiting = ed.eraser_area();

        // Assert
        let area = |radius, erasing| {
            Some(EraserArea {
                center: Vec2::new(40.0, 50.0),
                radius,
                erasing,
            })
        };
        assert!(grown);
        assert_eq!(erasing, area(30.0, true));
        assert_eq!(after, None);
        assert!(!set_when_idle);
        assert_eq!(waiting, area(eraser::ERASER_TOLERANCE_PX, false));
    }

    #[test]
    fn left_drag_routes_to_active_tool() {
        for tool in Tool::ALL.into_iter().filter(|t| *t != Tool::Hand) {
            let mut ed = Editor::new();
            ed.apply(Command::SetTool(tool));

            down(&mut ed, PointerButton::Left, 0.0, 0.0);

            assert_eq!(ed.active_gesture(), Some(ActiveGesture::Tool(tool)));
        }
    }

    #[test]
    fn other_button_does_not_end_gesture() {
        let mut ed = Editor::new();

        down(&mut ed, PointerButton::Middle, 0.0, 0.0);
        down(&mut ed, PointerButton::Right, 0.0, 0.0);
        up(&mut ed, PointerButton::Left, 0.0, 0.0);
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Pan));

        up(&mut ed, PointerButton::Middle, 0.0, 0.0);
        assert_eq!(ed.active_gesture(), None);
    }

    #[test]
    fn barrel_pan_press_right_after_the_tip_takes_over() {
        // Arrange: a pen reports the tip before a held barrel button.
        let mut ed = Editor::new();
        down(&mut ed, PointerButton::Left, 10.0, 10.0);

        // Act
        down(&mut ed, PointerButton::Middle, 10.0, 10.0);
        move_to(&mut ed, 30.0, 40.0);
        up(&mut ed, PointerButton::Left, 30.0, 40.0);
        let panning = ed.active_gesture();
        up(&mut ed, PointerButton::Middle, 30.0, 40.0);

        // Assert
        assert_eq!(panning, Some(ActiveGesture::Pan));
        assert!(origin_on_screen(&ed).approx_eq(Vec2::new(20.0, 30.0), 1e-4));
        assert!(ed.document().is_empty());
        assert_eq!(ed.active_gesture(), None);
    }

    #[test]
    fn barrel_erase_press_right_after_the_tip_takes_over() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        down(&mut ed, PointerButton::Left, 0.0, 5.0);

        // Act
        down(&mut ed, PointerButton::Right, 0.0, 5.0);
        move_to(&mut ed, 0.0, 6.0);
        up(&mut ed, PointerButton::Left, 0.0, 6.0);
        up(&mut ed, PointerButton::Right, 0.0, 6.0);

        // Assert: the shape is erased and no pen stroke was added.
        assert!(ed.document().is_empty());
        assert_eq!(ed.active_gesture(), None);
    }

    #[test]
    fn barrel_press_after_the_tip_moved_does_not_take_over() {
        // Arrange
        let mut ed = Editor::new();
        down(&mut ed, PointerButton::Left, 0.0, 0.0);
        move_to(&mut ed, 20.0, 0.0);

        // Act
        down(&mut ed, PointerButton::Middle, 20.0, 0.0);

        // Assert
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Tool(Tool::Pen)));
    }

    fn test_keymap(key: Key, mods: Modifiers) -> Option<Command> {
        match (key, mods.ctrl) {
            (Key::R, false) => Some(Command::SetTool(Tool::Rect)),
            (Key::Space | Key::Tab, _) => Some(Command::ToggleToolbar),
            _ => None,
        }
    }

    #[test]
    fn keydown_uses_keymap() {
        let mut ed = Editor::new().with_keymap(test_keymap);

        assert!(key(&mut ed, Key::R));
        assert_eq!(ed.tool(), Tool::Rect);

        assert!(!key(&mut ed, Key::Q));
        assert_eq!(ed.tool(), Tool::Rect);

        assert!(key(&mut ed, Key::Tab));
        assert!(!ed.toolbar_visible());
    }

    #[test]
    fn space_key_not_resolved() {
        let mut ed = Editor::new().with_keymap(test_keymap);

        key(&mut ed, Key::Space);

        assert!(ed.toolbar_visible());
    }

    // ---- AC-7 commands ----------------------------------------------------

    #[test]
    fn set_tool_changes_tool() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::SetTool(Tool::Ellipse)));
        assert_eq!(ed.tool(), Tool::Ellipse);
        assert!(!ed.apply(Command::SetTool(Tool::Ellipse)));
    }

    #[test]
    fn set_tool_cancels_gesture() {
        let mut ed = Editor::new();
        down(&mut ed, PointerButton::Left, 0.0, 0.0);

        ed.apply(Command::SetTool(Tool::Line));

        assert_eq!(ed.active_gesture(), None);
        assert_eq!(ed.tool(), Tool::Line);
    }

    #[test]
    fn set_color_changes_style() {
        let mut ed = Editor::new();
        let Some(red) = ColorId::new(1) else {
            panic!("palette has colour 1");
        };

        assert!(ed.apply(Command::SetColor(red)));
        assert_eq!(ed.style().color, red);
        assert!(!ed.apply(Command::SetColor(red)));
    }

    #[test]
    fn width_up_steps_ladder() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::WidthUp));

        assert!(approx_eq(ed.style().width_px, 4.0, 1e-6));
    }

    #[test]
    fn width_up_clamps_at_max() {
        let mut ed = Editor::new();
        for _ in 0..20 {
            ed.apply(Command::WidthUp);
        }

        assert!(approx_eq(ed.style().width_px, MAX_WIDTH_PX, 1e-6));
        assert!(!ed.apply(Command::WidthUp));
    }

    #[test]
    fn width_down_steps_ladder() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::WidthDown));

        assert!(approx_eq(ed.style().width_px, 2.0, 1e-6));
    }

    #[test]
    fn width_down_clamps_at_min() {
        let mut ed = Editor::new();
        for _ in 0..20 {
            ed.apply(Command::WidthDown);
        }

        assert!(approx_eq(ed.style().width_px, MIN_WIDTH_PX, 1e-6));
        assert!(!ed.apply(Command::WidthDown));
    }

    #[test]
    fn width_ladder_round_trips() {
        let mut ed = Editor::new();
        for _ in 0..20 {
            ed.apply(Command::WidthDown);
        }
        let mut seen = vec![ed.style().width_px];
        while ed.apply(Command::WidthUp) {
            seen.push(ed.style().width_px);
        }

        assert_eq!(seen.len(), WIDTH_LADDER_PX.len());
        assert!(
            seen.iter()
                .zip(WIDTH_LADDER_PX)
                .all(|(a, b)| approx_eq(*a, b, 1e-6))
        );
    }

    #[test]
    fn cycle_smoothing_advances() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::CycleSmoothing));
        assert_eq!(ed.smoothing(), SmoothingLevel::Medium);
        ed.apply(Command::CycleSmoothing);
        assert_eq!(ed.smoothing(), SmoothingLevel::High);
    }

    #[test]
    fn undo_reverts_last_step() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);

        assert!(ed.apply(Command::Undo));

        assert!(ed.document().is_empty());
        assert!(!ed.can_undo());
        assert!(ed.can_redo());
    }

    #[test]
    fn undo_on_empty_history_returns_false() {
        let mut ed = Editor::new();

        assert!(!ed.apply(Command::Undo));
    }

    #[test]
    fn undo_prunes_selection() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        ed.view.selection = ids(&ed);

        ed.apply(Command::Undo);

        assert_eq!(ed.selection(), []);
    }

    #[test]
    fn undo_cancels_gesture() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        down(&mut ed, PointerButton::Right, 0.0, 0.0);

        ed.apply(Command::Undo);

        assert_eq!(ed.active_gesture(), None);
    }

    #[test]
    fn redo_reapplies_undone_step() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        let before = ids(&ed);
        ed.apply(Command::Undo);

        assert!(ed.apply(Command::Redo));

        assert_eq!(ids(&ed), before);
        assert!(!ed.can_redo());
    }

    #[test]
    fn redo_on_empty_stack_returns_false() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);

        assert!(!ed.apply(Command::Redo));
    }

    #[test]
    fn clear_all_removes_everything_in_one_step() {
        let mut ed = editor_with(vec![
            rect(0.0, 0.0, 1.0, 1.0),
            rect(5.0, 5.0, 1.0, 1.0),
            rect(9.0, 9.0, 1.0, 1.0),
        ]);
        let before = ids(&ed);

        assert!(ed.apply(Command::ClearAll));
        assert!(ed.document().is_empty());

        ed.apply(Command::Undo);
        assert_eq!(ids(&ed), before);
    }

    #[test]
    fn clear_all_on_empty_document_is_noop() {
        let mut ed = Editor::new();

        assert!(!ed.apply(Command::ClearAll));
        assert!(!ed.can_undo());
    }

    #[test]
    fn clear_all_clears_selection() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        ed.view.selection = ids(&ed);

        ed.apply(Command::ClearAll);

        assert_eq!(ed.selection(), []);
    }

    #[test]
    fn cancel_ends_gesture_first() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        ed.view.selection = ids(&ed);
        down(&mut ed, PointerButton::Middle, 0.0, 0.0);

        assert!(ed.apply(Command::Cancel));

        assert_eq!(ed.active_gesture(), None);
        assert_eq!(ed.selection().len(), 1);
    }

    #[test]
    fn cancel_clears_selection_when_idle() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        ed.view.selection = ids(&ed);

        assert!(ed.apply(Command::Cancel));

        assert_eq!(ed.selection(), []);
    }

    #[test]
    fn cancel_with_nothing_to_cancel_returns_false() {
        let mut ed = Editor::new();

        assert!(!ed.apply(Command::Cancel));
    }

    #[test]
    fn reset_view_restores_default_camera() {
        let mut ed = Editor::new();
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(30.0, 30.0),
            delta: 3.0,
        });

        assert!(ed.apply(Command::ResetView));

        assert_eq!(*ed.camera(), Camera::default());
        assert!(!ed.apply(Command::ResetView));
    }

    #[test]
    fn fit_view_frames_content() {
        // Arrange
        let mut ed = editor_with(vec![
            rect(0.0, 0.0, 100.0, 100.0),
            rect(1000.0, 1000.0, 100.0, 100.0),
        ]);
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });

        // Act
        let changed = ed.apply(Command::FitView);

        // Assert
        let cam = ed.camera();
        let min = cam.world_to_screen(Vec2::new(0.0, 0.0));
        let max = cam.world_to_screen(Vec2::new(1100.0, 1100.0));
        assert!(changed);
        assert!(min.x >= 0.0 && min.y >= 0.0, "{min:?}");
        assert!(max.x <= 800.0 && max.y <= 600.0, "{max:?}");
        assert!(((min + max) * 0.5).approx_eq(Vec2::new(400.0, 300.0), 1e-2));
    }

    #[test]
    fn fit_view_on_empty_document_resets() {
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(30.0, 30.0),
            delta: 2.0,
        });

        ed.apply(Command::FitView);

        assert_eq!(*ed.camera(), Camera::default());
    }

    #[test]
    fn toggle_toolbar_flips_visibility() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::ToggleToolbar));
        assert!(!ed.toolbar_visible());
        ed.apply(Command::ToggleToolbar);
        assert!(ed.toolbar_visible());
    }

    // ---- T16 AC-4 helpers -------------------------------------------------

    #[test]
    fn helpers_default_off_and_4x4() {
        // Arrange / Act
        let ed = Editor::new();
        let helpers = ed.helpers();

        // Assert
        assert!(!helpers.smart_snap && !helpers.grid_snap && !helpers.numbering);
        assert_eq!(helpers.next_number, FIRST_NUMBER);
        assert_eq!((helpers.grid_cols, helpers.grid_rows), (4, 4));
        assert_eq!(ed.style().helpers, helpers);
    }

    #[test]
    fn toggle_smart_snap_flips() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::ToggleSmartSnap));
        assert!(ed.helpers().smart_snap);
        assert!(ed.apply(Command::ToggleSmartSnap));
        assert!(!ed.helpers().smart_snap);
    }

    #[test]
    fn toggle_grid_snap_flips() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::ToggleGridSnap));
        assert!(ed.helpers().grid_snap);
        assert!(!ed.helpers().smart_snap, "independent flags");
        assert!(ed.apply(Command::ToggleGridSnap));
        assert!(!ed.helpers().grid_snap);
    }

    #[test]
    fn toggle_numbering_flips() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::ToggleNumbering));
        assert!(ed.helpers().numbering);
        assert!(ed.apply(Command::ToggleNumbering));
        assert!(!ed.helpers().numbering);
    }

    #[test]
    fn reset_numbering_restarts_at_one() {
        // Arrange
        let mut ed = Editor::new();
        ed.style.helpers.next_number = 5;

        // Act / Assert
        assert!(ed.apply(Command::ResetNumbering));
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER);
        assert!(!ed.apply(Command::ResetNumbering), "already at the start");
    }

    #[test]
    fn reset_numbering_restarts_at_the_first_number() {
        // Arrange
        let mut ed = Editor::new();
        ed.apply(Command::ToggleZeroBased);
        ed.style.helpers.next_number = 5;

        // Act / Assert
        assert!(ed.apply(Command::ResetNumbering));
        assert_eq!(ed.helpers().next_number, 0);
        assert!(!ed.apply(Command::ResetNumbering), "already at the start");
        assert!(ed.helpers().zero_based, "the switch stays");
    }

    #[test]
    fn zero_based_switch_flips_and_restarts_the_counter() {
        // Arrange
        let mut ed = Editor::new();
        ed.style.helpers.next_number = 5;

        // Act / Assert: to 0 …
        assert!(ed.apply(Command::ToggleZeroBased));
        assert!(ed.helpers().zero_based);
        assert_eq!(ed.helpers().first_number(), 0);
        assert_eq!(ed.helpers().next_number, 0);

        // … and back to 1.
        ed.style.helpers.next_number = 3;
        assert!(ed.apply(Command::ToggleZeroBased));
        assert!(!ed.helpers().zero_based);
        assert_eq!(ed.helpers().first_number(), FIRST_NUMBER);
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER);
    }

    #[test]
    fn zero_based_switch_keeps_the_gesture() {
        // Arrange: a drag in progress.
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Ellipse));
        down(&mut ed, PointerButton::Left, 100.0, 100.0);

        // Act
        let changed = ed.apply(Command::ToggleZeroBased);

        // Assert
        assert!(changed);
        assert_eq!(
            ed.active_gesture(),
            Some(ActiveGesture::Tool(Tool::Ellipse))
        );
    }

    #[test]
    fn grid_dims_step_by_one() {
        let mut ed = Editor::new();

        assert!(ed.apply(Command::GridCols(1)));
        assert!(ed.apply(Command::GridRows(-1)));

        assert_eq!((ed.helpers().grid_cols, ed.helpers().grid_rows), (5, 3));
    }

    #[test]
    fn grid_dims_clamped() {
        // Arrange
        let mut ed = Editor::new();

        // Act / Assert: the floor.
        for _ in 0..3 {
            ed.apply(Command::GridCols(-1));
        }
        assert_eq!(ed.helpers().grid_cols, 1);
        assert!(!ed.apply(Command::GridCols(-1)), "no change at the floor");
        assert!(!ed.apply(Command::GridCols(i32::MIN)));
        assert_eq!(ed.helpers().grid_cols, 1);

        // The ceiling.
        assert!(ed.apply(Command::GridRows(1000)));
        assert_eq!(ed.helpers().grid_rows, GRID_MAX_CELLS);
        assert!(!ed.apply(Command::GridRows(1)), "no change at the ceiling");
        assert!(ed.apply(Command::GridCols(i32::MAX)));
        assert_eq!(ed.helpers().grid_cols, GRID_MAX_CELLS);
    }

    #[test]
    fn grid_dims_change_keeps_gesture() {
        // Arrange: a grid drag in progress.
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Grid));
        down(&mut ed, PointerButton::Left, 100.0, 100.0);

        // Act
        let changed = ed.apply(Command::GridCols(1))
            && ed.apply(Command::ToggleSmartSnap)
            && ed.apply(Command::ToggleNumbering);

        // Assert
        assert!(changed);
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Tool(Tool::Grid)));
        assert_eq!(ed.helpers().grid_cols, 5);
    }

    // ---- T85 resizing a committed grid -------------------------------------

    /// Unfilled `cols × rows` grid at (100, 100) with cells of 100 × 100.
    fn plain_grid(cols: u32, rows: u32) -> Shape {
        Shape::Grid {
            a: Vec2::new(100.0, 100.0),
            b: Vec2::new(100.0 + 100.0 * cols as f32, 100.0 + 100.0 * rows as f32),
            cols,
            rows,
            style: Style {
                color: ColorId::INK,
                width: 1.0,
            },
            axes: false,
            fills: Vec::new(),
            texts: Vec::new(),
        }
    }

    /// Editor holding `shapes`, all selected, with the Select tool active.
    fn selected_editor(shapes: Vec<Shape>) -> Editor {
        let mut ed = editor_with(shapes);
        ed.apply(Command::SetTool(Tool::Select));
        ed.apply(Command::SelectAll);
        ed
    }

    fn arrow(ed: &mut Editor, key: Key) -> bool {
        ed.handle(InputEvent::KeyDown { key, mods: NONE })
    }

    /// `(cols, rows)` of the bottom shape; panics if it is not a grid.
    fn first_grid_size(ed: &Editor) -> (u32, u32) {
        match ed.document().shapes().next() {
            Some((_, Shape::Grid { cols, rows, .. })) => (*cols, *rows),
            other => panic!("not a grid: {other:?}"),
        }
    }

    fn helper_size(ed: &Editor) -> (u32, u32) {
        (ed.helpers().grid_cols, ed.helpers().grid_rows)
    }

    #[test]
    fn grid_resize_arrows_change_selected_grid_not_helpers() {
        // Arrange
        let mut ed = selected_editor(vec![plain_grid(4, 4)]);
        let helpers = helper_size(&ed);
        let selection = ed.selection().to_vec();

        // Act / Assert
        assert!(arrow(&mut ed, Key::ArrowRight));
        assert_eq!(first_grid_size(&ed), (5, 4));
        assert!(arrow(&mut ed, Key::ArrowDown));
        assert_eq!(first_grid_size(&ed), (5, 5));
        assert!(arrow(&mut ed, Key::ArrowLeft));
        assert_eq!(first_grid_size(&ed), (4, 5));
        assert!(arrow(&mut ed, Key::ArrowUp));
        assert_eq!(first_grid_size(&ed), (4, 4));

        assert_eq!(helper_size(&ed), helpers);
        assert_eq!(ed.selection(), &selection[..]);
    }

    #[test]
    fn grid_resize_clamps_to_cell_limits() {
        // Arrange
        let mut smallest = selected_editor(vec![plain_grid(1, 1)]);
        let mut largest = selected_editor(vec![plain_grid(GRID_MAX_CELLS, GRID_MAX_CELLS)]);
        let helpers = helper_size(&smallest);

        // Act / Assert
        assert!(!arrow(&mut smallest, Key::ArrowLeft));
        assert!(!arrow(&mut smallest, Key::ArrowUp));
        assert_eq!(first_grid_size(&smallest), (1, 1));
        assert!(!arrow(&mut largest, Key::ArrowRight));
        assert!(!arrow(&mut largest, Key::ArrowDown));
        assert_eq!(first_grid_size(&largest), (GRID_MAX_CELLS, GRID_MAX_CELLS));
        assert_eq!(helper_size(&smallest), helpers);
        assert_eq!(helper_size(&largest), helpers);
    }

    #[test]
    fn grid_resize_undo_restores_removed_cells() {
        // Arrange: text and a fill in the last column.
        let mut shape = plain_grid(2, 1);
        if let Shape::Grid { fills, texts, .. } = &mut shape {
            fills.push(crate::core::shape::CellFill {
                col: 1,
                row: 0,
                color: ColorId::INK,
            });
            texts.push(crate::core::shape::CellText {
                col: 1,
                row: 0,
                content: ShapeText {
                    text: "dp".to_owned(),
                    size: 16.0,
                },
            });
        }
        let mut ed = selected_editor(vec![shape.clone()]);

        // Act
        arrow(&mut ed, Key::ArrowLeft);
        let shrunk = ed.document().shapes().next().map(|(_, s)| s.clone());
        ed.apply(Command::Undo);
        let restored = ed.document().shapes().next().map(|(_, s)| s.clone());

        // Assert
        assert!(shrunk.as_ref().is_some_and(|s| s.cell_fills().is_empty()));
        assert!(shrunk.as_ref().is_some_and(|s| s.cell_texts().is_empty()));
        assert_eq!(restored, Some(shape));
        assert_eq!(first_grid_size(&ed), (2, 1));
    }

    #[test]
    fn grid_resize_each_press_is_one_undo_step() {
        // Arrange
        let mut ed = selected_editor(vec![plain_grid(4, 4)]);
        let before = ed.history.undo_len();

        // Act
        for _ in 0..3 {
            arrow(&mut ed, Key::ArrowRight);
        }

        // Assert
        assert_eq!(ed.history.undo_len(), before + 3);
        ed.apply(Command::Undo);
        assert_eq!(first_grid_size(&ed), (6, 4));
    }

    #[test]
    fn grid_resize_at_limit_adds_no_undo_step() {
        // Arrange
        let mut ed = selected_editor(vec![plain_grid(GRID_MAX_CELLS, 1)]);
        let before = ed.history.undo_len();
        let revision = ed.document_revision();

        // Act
        let changed = arrow(&mut ed, Key::ArrowRight);

        // Assert
        assert!(!changed);
        assert_eq!(ed.history.undo_len(), before);
        assert_eq!(ed.document_revision(), revision);
    }

    #[test]
    fn grid_resize_marks_the_document_changed() {
        // Arrange
        let mut ed = selected_editor(vec![plain_grid(4, 4)]);
        let revision = ed.document_revision();

        // Act
        arrow(&mut ed, Key::ArrowRight);

        // Assert: not an append, so the cached layer must be re-rendered.
        assert_ne!(ed.document_revision(), revision);
        assert_eq!(ed.document_base_revision(), ed.document_revision());
    }

    #[test]
    fn grid_arrows_change_helpers_unless_one_grid_is_selected() {
        // Arrange: nothing selected, another shape, two grids.
        let mut nothing = editor_with(vec![plain_grid(4, 4)]);
        nothing.apply(Command::SetTool(Tool::Select));
        let mut other = selected_editor(vec![plain_grid(4, 4), rect(0.0, 0.0, 10.0, 10.0)]);
        other.view.selection.remove(0);
        let mut two = selected_editor(vec![plain_grid(4, 4), plain_grid(4, 4)]);

        for ed in [&mut nothing, &mut other, &mut two] {
            let before = ed.history.undo_len();

            // Act
            let changed = arrow(ed, Key::ArrowRight);

            // Assert
            assert!(changed);
            assert_eq!(helper_size(ed), (5, 4));
            assert_eq!(first_grid_size(ed), (4, 4));
            assert_eq!(ed.history.undo_len(), before);
        }
    }

    #[test]
    fn grid_arrows_change_helpers_with_another_tool() {
        // Arrange: the grid stays selected while the Grid tool is active.
        let mut ed = selected_editor(vec![plain_grid(4, 4)]);
        ed.apply(Command::SetTool(Tool::Grid));
        assert_eq!(ed.selection().len(), 1);

        // Act
        let changed = arrow(&mut ed, Key::ArrowDown);

        // Assert
        assert!(changed);
        assert_eq!(helper_size(&ed), (4, 5));
        assert_eq!(first_grid_size(&ed), (4, 4));
    }

    #[test]
    fn grid_resize_during_a_move_cancels_it() {
        // Arrange: dragging the selected grid by its left edge.
        let mut ed = selected_editor(vec![plain_grid(4, 4)]);
        down(&mut ed, PointerButton::Left, 100.0, 150.0);
        move_to(&mut ed, 180.0, 190.0);
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Tool(Tool::Select)));

        // Act
        let changed = arrow(&mut ed, Key::ArrowRight);

        // Assert: resized where it was, and the drag is over.
        assert!(changed);
        assert_eq!(ed.active_gesture(), None);
        assert_eq!(first_grid_size(&ed), (5, 4));
        let bounds = ed.document().shapes().next().map(|(_, s)| s.bounds().min);
        assert!(bounds.is_some_and(|min| approx_eq(min.x, 100.0, 2.0)));
    }

    #[test]
    fn grid_resize_at_limit_keeps_the_gesture() {
        // Arrange
        let mut ed = selected_editor(vec![plain_grid(GRID_MAX_CELLS, 2)]);
        down(&mut ed, PointerButton::Left, 100.0, 150.0);
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Tool(Tool::Select)));

        // Act
        let changed = arrow(&mut ed, Key::ArrowRight);

        // Assert
        assert!(!changed);
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Tool(Tool::Select)));
    }

    // ---- T19 numbering ----------------------------------------------------

    /// Editor with numbering on and the ellipse tool active.
    fn numbering_editor() -> Editor {
        let mut ed = Editor::new();
        ed.apply(Command::ToggleNumbering);
        ed.apply(Command::SetTool(Tool::Ellipse));
        ed
    }

    /// Drags a 30 px node at screen `x`.
    fn draw_node(ed: &mut Editor, x: f32) {
        down(ed, PointerButton::Left, x, 0.0);
        move_to(ed, x + 30.0, 30.0);
        up(ed, PointerButton::Left, x + 30.0, 30.0);
    }

    fn labels(ed: &Editor) -> Vec<Option<u32>> {
        ed.document().shapes().map(|(_, s)| s.label()).collect()
    }

    #[test]
    fn numbered_shapes_count_up() {
        // Arrange
        let mut ed = numbering_editor();

        // Act
        draw_node(&mut ed, 0.0);
        ed.apply(Command::SetTool(Tool::Rect));
        draw_node(&mut ed, 100.0);
        ed.apply(Command::SetTool(Tool::Line));
        draw_node(&mut ed, 200.0);
        ed.apply(Command::SetTool(Tool::Ellipse));
        draw_node(&mut ed, 300.0);

        // Assert
        assert_eq!(labels(&ed), vec![Some(1), Some(2), None, Some(3)]);
        assert_eq!(ed.helpers().next_number, 4);
    }

    #[test]
    fn zero_based_nodes_count_from_zero() {
        // Arrange
        let mut ed = numbering_editor();
        ed.apply(Command::ToggleZeroBased);

        // Act
        for x in [0.0, 100.0, 200.0] {
            draw_node(&mut ed, x);
        }

        // Assert
        assert_eq!(labels(&ed), vec![Some(0), Some(1), Some(2)]);
        assert_eq!(ed.helpers().next_number, 3);
    }

    #[test]
    fn zero_based_undo_gives_zero_back_and_stops_there() {
        // Arrange: nodes 0 and 1.
        let mut ed = numbering_editor();
        ed.apply(Command::ToggleZeroBased);
        draw_node(&mut ed, 0.0);
        draw_node(&mut ed, 100.0);
        assert_eq!(ed.helpers().next_number, 2);

        // Act / Assert: undo all the way, past the bottom.
        ed.apply(Command::Undo);
        assert_eq!(ed.helpers().next_number, 1);
        ed.apply(Command::Undo);
        assert_eq!(ed.helpers().next_number, 0);
        assert_eq!(labels(&ed), Vec::<Option<u32>>::new());
        ed.apply(Command::Undo);
        assert_eq!(ed.helpers().next_number, 0);

        // Redo takes the numbers again.
        ed.apply(Command::Redo);
        ed.apply(Command::Redo);
        assert_eq!(labels(&ed), vec![Some(0), Some(1)]);
        assert_eq!(ed.helpers().next_number, 2);
    }

    #[test]
    fn one_based_undo_ignores_labels_left_at_zero() {
        // Arrange: node 0, then back to one-based.
        let mut ed = numbering_editor();
        ed.apply(Command::ToggleZeroBased);
        draw_node(&mut ed, 0.0);
        ed.apply(Command::ToggleZeroBased);
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER);
        assert_eq!(labels(&ed), vec![Some(0)], "existing labels stay");

        // Act
        ed.apply(Command::Undo);

        // Assert
        assert_eq!(labels(&ed), Vec::<Option<u32>>::new());
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER);
    }

    #[test]
    fn numbering_off_leaves_counter() {
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Ellipse));

        draw_node(&mut ed, 0.0);

        assert_eq!(labels(&ed), vec![None]);
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER);
    }

    #[test]
    fn stray_click_keeps_counter() {
        let mut ed = numbering_editor();

        down(&mut ed, PointerButton::Left, 10.0, 10.0);
        up(&mut ed, PointerButton::Left, 10.0, 10.0);

        assert!(ed.document().is_empty());
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER);
    }

    #[test]
    fn reset_restarts_at_one() {
        // Arrange
        let mut ed = numbering_editor();
        draw_node(&mut ed, 0.0);
        draw_node(&mut ed, 100.0);

        // Act
        ed.handle(InputEvent::KeyDown {
            key: Key::N,
            mods: Modifiers {
                shift: true,
                ..NONE
            },
        });
        draw_node(&mut ed, 200.0);

        // Assert
        assert_eq!(labels(&ed), vec![Some(1), Some(2), Some(1)]);
        assert_eq!(ed.helpers().next_number, 2);
    }

    /// Whether the shapes are grids with indices, `None` for other shapes.
    fn grid_axes(ed: &Editor) -> Vec<Option<bool>> {
        ed.document()
            .shapes()
            .map(|(_, s)| match s {
                Shape::Grid { axes, .. } => Some(*axes),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn numbered_grid_keeps_counter() {
        // Arrange: numbering on, counter at 5.
        let mut ed = numbering_editor();
        for i in 0..4 {
            draw_node(&mut ed, 100.0 * i as f32);
        }

        // Act: circle 5, a grid, square 6.
        draw_node(&mut ed, 400.0);
        ed.apply(Command::SetTool(Tool::Grid));
        draw_node(&mut ed, 500.0);
        ed.apply(Command::SetTool(Tool::Rect));
        draw_node(&mut ed, 600.0);

        // Assert
        let labels = labels(&ed);
        assert_eq!(labels[4..], [Some(5), None, Some(6)]);
        assert_eq!(grid_axes(&ed)[5], Some(true), "numbered grid has indices");
        assert_eq!(ed.helpers().next_number, 7);
    }

    #[test]
    fn undo_numbered_grid_keeps_counter() {
        // Arrange
        let mut ed = numbering_editor();
        draw_node(&mut ed, 0.0);
        ed.apply(Command::SetTool(Tool::Grid));
        draw_node(&mut ed, 100.0);
        assert_eq!(ed.helpers().next_number, 2);

        // Act / Assert
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.helpers().next_number, 2);
        assert!(ed.apply(Command::Redo));
        assert_eq!(ed.helpers().next_number, 2);
    }

    #[test]
    fn undo_rolls_counter_back() {
        // Arrange
        let mut ed = numbering_editor();
        draw_node(&mut ed, 0.0);
        draw_node(&mut ed, 100.0);

        // Act
        assert!(ed.apply(Command::Undo));

        // Assert: the next node reuses 2.
        assert_eq!(ed.helpers().next_number, 2);
        draw_node(&mut ed, 200.0);
        assert_eq!(labels(&ed), vec![Some(1), Some(2)]);
        assert_eq!(ed.helpers().next_number, 3);
    }

    #[test]
    fn redo_restores_counter() {
        // Arrange
        let mut ed = numbering_editor();
        draw_node(&mut ed, 0.0);
        draw_node(&mut ed, 100.0);
        ed.apply(Command::Undo);
        ed.apply(Command::Undo);
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER);

        // Act / Assert
        assert!(ed.apply(Command::Redo));
        assert_eq!(ed.helpers().next_number, 2);
        assert!(ed.apply(Command::Redo));
        assert_eq!(ed.helpers().next_number, 3);
        assert_eq!(labels(&ed), vec![Some(1), Some(2)]);
    }

    #[test]
    fn undo_after_reset_rolls_back_duplicate() {
        // Arrange: 1, 2, reset, 1 again.
        let mut ed = numbering_editor();
        draw_node(&mut ed, 0.0);
        draw_node(&mut ed, 100.0);
        ed.apply(Command::ResetNumbering);
        draw_node(&mut ed, 200.0);
        assert_eq!(ed.helpers().next_number, 2);

        // Act
        ed.apply(Command::Undo);

        // Assert
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER);
        assert_eq!(labels(&ed), vec![Some(1), Some(2)]);
    }

    #[test]
    fn undo_of_unnumbered_keeps_counter() {
        // Arrange: node 1, then an unnumbered line.
        let mut ed = numbering_editor();
        draw_node(&mut ed, 0.0);
        ed.apply(Command::SetTool(Tool::Line));
        draw_node(&mut ed, 100.0);

        // Act / Assert
        ed.apply(Command::Undo);
        assert_eq!(ed.helpers().next_number, 2);
        ed.apply(Command::Redo);
        assert_eq!(ed.helpers().next_number, 2);
    }

    #[test]
    fn duplicate_keeps_labels_and_counter() {
        // Arrange
        let mut ed = numbering_editor();
        draw_node(&mut ed, 0.0);
        draw_node(&mut ed, 100.0);

        // Act
        ed.apply(Command::SelectAll);
        ed.apply(Command::Copy);
        ed.apply(Command::Paste);
        ed.apply(Command::Duplicate);

        // Assert
        assert_eq!(
            labels(&ed),
            vec![Some(1), Some(2), Some(1), Some(2), Some(1), Some(2)]
        );
        assert_eq!(ed.helpers().next_number, 3);
    }

    // ---- AC-9 stubs -------------------------------------------------------

    #[test]
    fn stub_commands_do_not_panic() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let commands = [
            Command::SelectAll,
            Command::Copy,
            Command::Paste,
            Command::Duplicate,
            Command::Cut,
            Command::DeleteSelection,
        ];
        for command in commands {
            ed.apply(command);
        }
        for tool in Tool::ALL {
            ed.apply(Command::SetTool(tool));
            down(&mut ed, PointerButton::Left, 1.0, 1.0);
            move_to(&mut ed, 5.0, 5.0);
            let _ = ed.overlay();
            up(&mut ed, PointerButton::Left, 5.0, 5.0);
        }
        assert!(
            ed.selection()
                .iter()
                .all(|id| ed.document().get(*id).is_some())
        );
    }

    // ---- T24 AC-2 document revision ---------------------------------------

    /// Left click (down and up without moving) at screen `(x, y)`.
    fn click(ed: &mut Editor, x: f32, y: f32) -> bool {
        let pressed = down(ed, PointerButton::Left, x, y);
        up(ed, PointerButton::Left, x, y) || pressed
    }

    #[test]
    fn document_revision_new_editor_is_zero() {
        assert_eq!(Editor::new().document_revision(), 0);
    }

    #[test]
    fn document_revision_pen_drag_moves_keep_revision() {
        // Arrange
        let mut ed = Editor::new();
        down(&mut ed, PointerButton::Left, 0.0, 0.0);
        let before = ed.document_revision();

        // Act
        for i in 1..20u8 {
            assert!(move_to(&mut ed, f32::from(i) * 3.0, f32::from(i % 4)));
        }

        // Assert
        assert_eq!(ed.document_revision(), before);
    }

    #[test]
    fn document_revision_pen_commit_bumps_revision() {
        // Arrange
        let mut ed = Editor::new();
        down(&mut ed, PointerButton::Left, 0.0, 0.0);
        move_to(&mut ed, 30.0, 10.0);
        let before = ed.document_revision();

        // Act
        up(&mut ed, PointerButton::Left, 60.0, 0.0);

        // Assert
        assert_eq!(ed.document().len(), 1);
        assert!(ed.document_revision() > before);
    }

    #[test]
    fn document_revision_select_click_and_marquee_keep_revision() {
        // Arrange
        let mut ed = editor_with(vec![
            rect(0.0, 0.0, 10.0, 10.0),
            rect(50.0, 50.0, 10.0, 10.0),
        ]);
        ed.apply(Command::SetTool(Tool::Select));
        let before = ed.document_revision();

        // Act: click a shape, then marquee both from empty space.
        assert!(click(&mut ed, 0.0, 5.0));
        down(&mut ed, PointerButton::Left, -20.0, -20.0);
        assert!(move_to(&mut ed, 100.0, 100.0));
        assert!(up(&mut ed, PointerButton::Left, 100.0, 100.0));
        assert!(ed.apply(Command::Cancel));

        // Assert
        assert_eq!(ed.document_revision(), before);
    }

    #[test]
    fn document_revision_select_all_and_copy_keep_revision() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let before = ed.document_revision();

        // Act
        assert!(ed.apply(Command::SelectAll));
        ed.apply(Command::Copy);

        // Assert
        assert_eq!(ed.selection().len(), 1);
        assert_eq!(ed.document_revision(), before);
    }

    #[test]
    fn document_revision_move_drag_bumps_only_on_release() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        ed.apply(Command::SetTool(Tool::Select));
        let before = ed.document_revision();

        // Act / Assert: pressing and dragging only change the overlay.
        down(&mut ed, PointerButton::Left, 0.0, 5.0);
        move_to(&mut ed, 20.0, 5.0);
        move_to(&mut ed, 40.0, 25.0);
        assert_eq!(ed.document_revision(), before);
        assert_ne!(ed.overlay().hidden.len(), 0);

        // Act / Assert: releasing commits the move.
        up(&mut ed, PointerButton::Left, 40.0, 25.0);
        assert!(ed.document_revision() > before);
    }

    #[test]
    fn document_revision_delete_paste_duplicate_bump_revision() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        ed.apply(Command::SelectAll);

        for command in [
            Command::Duplicate,
            Command::Copy,
            Command::Paste,
            Command::DeleteSelection,
        ] {
            // Arrange
            let before = ed.document_revision();
            let len = ed.document().len();

            // Act
            ed.apply(command);

            // Assert
            if command == Command::Copy {
                assert_eq!(ed.document_revision(), before, "{command:?}");
            } else {
                assert_ne!(ed.document().len(), len, "{command:?}");
                assert!(ed.document_revision() > before, "{command:?}");
            }
        }
    }

    #[test]
    fn document_revision_undo_redo_clear_bump_revision() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);

        for command in [Command::Undo, Command::Redo, Command::ClearAll] {
            // Arrange
            let before = ed.document_revision();

            // Act
            assert!(ed.apply(command), "{command:?}");

            // Assert
            assert!(ed.document_revision() > before, "{command:?}");
        }
    }

    #[test]
    fn document_revision_noop_undo_keeps_revision() {
        // Arrange
        let mut ed = Editor::new();

        // Act
        ed.apply(Command::Undo);
        ed.apply(Command::Redo);
        ed.apply(Command::ClearAll);
        ed.apply(Command::DeleteSelection);
        ed.apply(Command::Paste);

        // Assert
        assert_eq!(ed.document_revision(), 0);
    }

    #[test]
    fn document_revision_eraser_bumps_only_on_release() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let before = ed.document_revision();

        // Act / Assert: marking hides the shape but keeps the document.
        down(&mut ed, PointerButton::Right, 0.0, 5.0);
        move_to(&mut ed, 0.0, 6.0);
        assert_eq!(ed.overlay().hidden.len(), 1);
        assert_eq!(ed.document_revision(), before);

        // Act / Assert: releasing removes it.
        up(&mut ed, PointerButton::Right, 0.0, 6.0);
        assert!(ed.document().is_empty());
        assert!(ed.document_revision() > before);
    }

    #[test]
    fn document_revision_bucket_fill_bumps_revision() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        ed.apply(Command::SetTool(Tool::Bucket));
        let before = ed.document_revision();

        // Act
        assert!(click(&mut ed, 5.0, 5.0));

        // Assert
        assert!(ed.document_revision() > before);
    }

    #[test]
    fn document_revision_view_and_settings_keep_revision() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let before = ed.document_revision();

        // Act: resize, pan, zoom, and every setting command.
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        down(&mut ed, PointerButton::Middle, 0.0, 0.0);
        move_to(&mut ed, 30.0, 20.0);
        up(&mut ed, PointerButton::Middle, 30.0, 20.0);
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(5.0, 5.0),
            delta: 1.0,
        });
        for command in [
            Command::SetTool(Tool::Rect),
            Command::SetColor(ColorId::INK),
            Command::WidthUp,
            Command::WidthDown,
            Command::CycleSmoothing,
            Command::ToggleToolbar,
            Command::ToggleSmartSnap,
            Command::ToggleGridSnap,
            Command::ToggleNumbering,
            Command::ResetNumbering,
            Command::ToggleZeroBased,
            Command::GridCols(1),
            Command::GridRows(-1),
            Command::FitView,
            Command::ResetView,
            Command::Cancel,
        ] {
            ed.apply(command);
        }
        move_to(&mut ed, 1.0, 1.0);

        // Assert
        assert_eq!(ed.document_revision(), before);
    }

    #[test]
    fn document_revision_commit_with_full_history_bumps_revision() {
        // Arrange: fill the undo stack with pen dots.
        let mut ed = Editor::new();
        for i in 0..HISTORY_LIMIT {
            click(&mut ed, i as f32, 0.0);
        }
        assert_eq!(ed.history.undo_len(), HISTORY_LIMIT);
        let before = ed.document_revision();

        // Act: one more commit keeps both stack lengths.
        click(&mut ed, -10.0, -10.0);

        // Assert
        assert_eq!(ed.history.undo_len(), HISTORY_LIMIT);
        assert!(ed.document_revision() > before);
    }

    // ---- T24 AC-3c base revision -------------------------------------------

    /// Left drag from screen `(x, y)` to `(x + 40, y + 30)`.
    fn drag(ed: &mut Editor, x: f32, y: f32) {
        down(ed, PointerButton::Left, x, y);
        move_to(ed, x + 20.0, y + 15.0);
        move_to(ed, x + 40.0, y + 30.0);
        up(ed, PointerButton::Left, x + 40.0, y + 30.0);
    }

    #[test]
    fn document_base_revision_new_editor_is_zero() {
        assert_eq!(Editor::new().document_base_revision(), 0);
    }

    #[test]
    fn document_base_revision_creation_commits_keep_base() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let tools = [
            Tool::Pen,
            Tool::Line,
            Tool::Arrow,
            Tool::Rect,
            Tool::Ellipse,
            Tool::Grid,
        ];

        for (i, tool) in tools.into_iter().enumerate() {
            // Arrange
            ed.apply(Command::SetTool(tool));
            let (revision, base) = (ed.document_revision(), ed.document_base_revision());
            let len = ed.document().len();

            // Act
            drag(&mut ed, 100.0 + 100.0 * i as f32, 50.0);

            // Assert
            assert_eq!(ed.document().len(), len + 1, "{tool:?}");
            assert!(ed.document_revision() > revision, "{tool:?}");
            assert_eq!(ed.document_base_revision(), base, "{tool:?}");
        }
    }

    #[test]
    fn document_base_revision_paste_and_duplicate_keep_base() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        ed.apply(Command::SelectAll);
        ed.apply(Command::Copy);
        let (revision, base) = (ed.document_revision(), ed.document_base_revision());

        // Act
        ed.apply(Command::Paste);
        ed.apply(Command::Duplicate);

        // Assert
        assert_eq!(ed.document().len(), 3);
        assert!(ed.document_revision() > revision);
        assert_eq!(ed.document_base_revision(), base);
    }

    /// A named edit that rewrites the document.
    type Rewrite = (&'static str, fn(&mut Editor));

    #[test]
    fn document_base_revision_rewrites_raise_base() {
        let rewrites: [Rewrite; 8] = [
            ("undo", |ed| {
                ed.apply(Command::Undo);
            }),
            ("redo", |ed| {
                ed.apply(Command::Undo);
                ed.apply(Command::Redo);
            }),
            ("delete", |ed| {
                ed.apply(Command::SelectAll);
                ed.apply(Command::DeleteSelection);
            }),
            ("cut", |ed| {
                ed.apply(Command::SelectAll);
                ed.apply(Command::Cut);
            }),
            ("clear", |ed| {
                ed.apply(Command::ClearAll);
            }),
            ("move", |ed| {
                ed.apply(Command::SetTool(Tool::Select));
                drag(ed, 0.0, 5.0);
            }),
            ("bucket", |ed| {
                ed.apply(Command::SetTool(Tool::Bucket));
                down(ed, PointerButton::Left, 5.0, 5.0);
                up(ed, PointerButton::Left, 5.0, 5.0);
            }),
            ("eraser", |ed| {
                down(ed, PointerButton::Right, 0.0, 5.0);
                up(ed, PointerButton::Right, 0.0, 5.0);
            }),
        ];

        for (name, rewrite) in rewrites {
            // Arrange: one shape committed through the editor (an append).
            let mut ed = Editor::new();
            ed.apply(Command::SetTool(Tool::Rect));
            down(&mut ed, PointerButton::Left, 0.0, 0.0);
            move_to(&mut ed, 10.0, 10.0);
            up(&mut ed, PointerButton::Left, 10.0, 10.0);
            let revision = ed.document_revision();
            assert_eq!(ed.document_base_revision(), 0, "{name}");

            // Act
            rewrite(&mut ed);

            // Assert
            assert!(ed.document_revision() > revision, "{name}");
            assert_eq!(
                ed.document_base_revision(),
                ed.document_revision(),
                "{name}"
            );
        }
    }

    // ---- T29 text blocks ---------------------------------------------------

    const CTRL: Modifiers = Modifiers {
        shift: false,
        ctrl: true,
        alt: false,
    };

    /// Editor with an 800 × 600 viewport and the Text tool.
    fn text_editor() -> Editor {
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        ed.apply(Command::SetTool(Tool::Text));
        ed
    }

    /// Types `s` as the shell does: one `Char` per character.
    fn typed(ed: &mut Editor, s: &str) {
        for ch in s.chars() {
            ed.handle(InputEvent::Char { ch, mods: NONE });
        }
    }

    fn key_with(ed: &mut Editor, key: Key, mods: Modifiers) -> bool {
        ed.handle(InputEvent::KeyDown { key, mods })
    }

    /// Clicks at screen `(x, y)` and types `s` (the block stays open).
    fn place(ed: &mut Editor, x: f32, y: f32, s: &str) {
        click(ed, x, y);
        typed(ed, s);
    }

    /// The text of every text block in the document, bottom first.
    fn texts(ed: &Editor) -> Vec<String> {
        ed.document()
            .shapes()
            .filter_map(|(_, shape)| match shape {
                Shape::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// The text being edited, if any.
    fn editing(ed: &Editor) -> Option<String> {
        ed.text_edit().map(|edit| edit.text().to_owned())
    }

    /// Screen x of caret column `col` of a block at screen x `x0`, at the
    /// default width (18 px text) and zoom 1.
    fn column_x(x0: f32, col: f32) -> f32 {
        x0 + col * 18.0 * crate::core::text_layout::ADVANCE
    }

    /// The character a bare or `Shift` chord types, if any.
    fn chord_char(key: Key, mods: Modifiers) -> Option<char> {
        if mods.ctrl || mods.alt {
            return None;
        }
        let name = format!("{key:?}");
        let ch = match key {
            Key::Space => ' ',
            Key::BracketLeft => '[',
            Key::BracketRight => ']',
            _ if name.len() == 1 => name.chars().next()?.to_ascii_lowercase(),
            _ => name.strip_prefix("Digit")?.chars().next()?,
        };
        Some(if mods.shift {
            ch.to_ascii_uppercase()
        } else {
            ch
        })
    }

    #[test]
    fn text_click_starts_block_at_pointer() {
        // Arrange
        let mut ed = text_editor();

        // Act
        let changed = click(&mut ed, 100.0, 50.0);

        // Assert
        assert!(changed);
        let Some(edit) = ed.text_edit() else {
            panic!("the click opens a block");
        };
        let world = ed.camera().screen_to_world(Vec2::new(100.0, 50.0));
        assert!(edit.origin.approx_eq(world, 1e-4), "{edit:?}");
        assert_eq!(edit.text(), "");
        assert_eq!(edit.caret(), 0);
        assert_eq!(edit.target(), None);
        assert!(ed.document().is_empty());
    }

    #[test]
    fn text_typed_chars_appear_in_overlay() {
        // Arrange
        let mut ed = text_editor();

        // Act
        place(&mut ed, 100.0, 50.0, "hi ∑");

        // Assert
        let overlay = ed.overlay();
        assert!(
            overlay
                .shapes
                .iter()
                .any(|s| matches!(s, Shape::Text { text, .. } if text == "hi ∑")),
            "{overlay:?}"
        );
        assert!(ed.document().is_empty());
    }

    #[test]
    fn text_escape_commits_one_shape() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "abc");

        // Act
        let changed = key(&mut ed, Key::Escape);

        // Assert
        assert!(changed);
        assert!(ed.text_edit().is_none());
        assert_eq!(texts(&ed), ["abc"]);
        assert_eq!(ed.document().len(), 1);
        assert!(ed.can_undo());
    }

    #[test]
    fn text_ctrl_enter_commits() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "abc");

        assert!(key_with(&mut ed, Key::Enter, CTRL));

        assert!(ed.text_edit().is_none());
        assert_eq!(texts(&ed), ["abc"]);
    }

    #[test]
    fn text_click_outside_commits_and_starts_new_block() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");

        // Act
        click(&mut ed, 400.0, 300.0);

        // Assert
        assert_eq!(texts(&ed), ["a"]);
        let Some(edit) = ed.text_edit() else {
            panic!("the click opens the next block");
        };
        assert!(edit.origin.approx_eq(Vec2::new(400.0, 300.0), 1e-4));
        assert_eq!(edit.text(), "");
    }

    #[test]
    fn text_empty_block_leaves_no_shape_and_no_history() {
        let mut ed = text_editor();

        click(&mut ed, 100.0, 50.0);
        click(&mut ed, 300.0, 50.0);
        key(&mut ed, Key::Escape);

        assert!(ed.document().is_empty());
        assert!(!ed.can_undo());
        assert!(ed.text_edit().is_none());
    }

    #[test]
    fn text_whitespace_only_block_is_discarded() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "  ");
        key(&mut ed, Key::Enter);
        key(&mut ed, Key::Tab);

        key(&mut ed, Key::Escape);

        assert!(ed.document().is_empty());
        assert!(!ed.can_undo());
    }

    #[test]
    fn text_new_block_size_follows_width_and_zoom() {
        // Arrange: one notch of zoom, one step up the width ladder (4 px).
        let mut ed = text_editor();
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(10.0, 10.0),
            delta: 1.0,
        });
        ed.apply(Command::WidthUp);

        // Act
        place(&mut ed, 100.0, 50.0, "x");
        key(&mut ed, Key::Escape);

        // Assert: 12 + 2 × 4 = 20 px on screen.
        let Some((_, Shape::Text { size, .. })) = ed.document().shapes().next() else {
            panic!("a text block was committed");
        };
        assert!(approx_eq(*size, 20.0 / ZOOM_STEP, 1e-4), "{size}");
    }

    #[test]
    fn text_new_block_uses_current_colour() {
        let Some(red) = ColorId::new(2) else {
            panic!("palette has colour 2");
        };
        let mut ed = text_editor();
        ed.apply(Command::SetColor(red));

        place(&mut ed, 100.0, 50.0, "x");
        key(&mut ed, Key::Escape);

        let Some((_, shape)) = ed.document().shapes().next() else {
            panic!("a text block was committed");
        };
        assert_eq!(shape.style().color, red);
    }

    #[test]
    fn text_edit_mode_every_binding_types_instead_of_acting() {
        for &(chord, command, _) in keymap::BINDINGS {
            // Arrange: an open block holding "x".
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "x");
            let (style, smoothing, camera) = (ed.style(), ed.smoothing(), *ed.camera());

            // Act: the shell sends the character, then the key.
            if let Some(ch) = chord_char(chord.key, chord.mods) {
                ed.handle(InputEvent::Char {
                    ch,
                    mods: chord.mods,
                });
            }
            key_with(&mut ed, chord.key, chord.mods);

            // Assert
            let label = format!("{chord:?} -> {command:?}");
            match command {
                Command::Cancel => {
                    assert_eq!(texts(&ed), ["x"], "{label}: Esc commits");
                    continue;
                }
                Command::Undo => {
                    assert_eq!(editing(&ed).as_deref(), Some(""), "{label}: one step");
                }
                _ => {}
            }
            assert!(ed.text_edit().is_some(), "{label}: still editing");
            assert!(ed.document().is_empty(), "{label}: nothing committed");
            assert_eq!(ed.tool(), Tool::Text, "{label}");
            assert_eq!(ed.style(), style, "{label}");
            assert_eq!(ed.smoothing(), smoothing, "{label}");
            assert_eq!(*ed.camera(), camera, "{label}");
            assert!(ed.toolbar_visible(), "{label}");
            assert!(ed.selection().is_empty(), "{label}");
            if let Some(ch) = chord_char(chord.key, chord.mods) {
                let text = editing(&ed).unwrap_or_default();
                assert!(text.ends_with(ch), "{label}: typed {text:?}");
            }
        }
    }

    #[test]
    fn text_after_escape_keys_act_as_shortcuts_again() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "p");
        key(&mut ed, Key::Escape);

        ed.handle(InputEvent::Char {
            ch: 'p',
            mods: NONE,
        });
        key(&mut ed, Key::D);

        assert_eq!(ed.tool(), Tool::Pen);
        assert_eq!(texts(&ed), ["p"]);
    }

    #[test]
    fn text_left_hand_keys_type_letters() {
        // Arrange
        let mut ed = text_editor();
        click(&mut ed, 100.0, 50.0);

        // Act: the shell sends a key press and a character for each.
        for (k, ch) in [(Key::D, 'd'), (Key::W, 'w'), (Key::X, 'x')] {
            key(&mut ed, k);
            ed.handle(InputEvent::Char { ch, mods: NONE });
        }
        key(&mut ed, Key::Escape);

        // Assert
        assert_eq!(ed.tool(), Tool::Text);
        assert_eq!(ed.helpers().smart_snap, Editor::new().helpers().smart_snap);
        assert_eq!(texts(&ed), ["dwx"]);
    }

    #[test]
    fn text_ctrl_chars_are_not_inserted() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");

        ed.handle(InputEvent::Char {
            ch: 'c',
            mods: CTRL,
        });
        for ch in ['\u{8}', '\r', '\t', '\u{1b}', '\u{7f}'] {
            ed.handle(InputEvent::Char { ch, mods: NONE });
        }

        assert_eq!(editing(&ed).as_deref(), Some("a"));
    }

    #[test]
    fn text_tab_types_four_spaces() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");

        key(&mut ed, Key::Tab);

        assert_eq!(editing(&ed).as_deref(), Some("a    "));
        assert!(ed.toolbar_visible());
    }

    #[test]
    fn text_space_in_edit_mode_does_not_pan() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");
        ed.handle(InputEvent::Char {
            ch: ' ',
            mods: NONE,
        });
        key(&mut ed, Key::Space);

        // Act: a left drag elsewhere.
        down(&mut ed, PointerButton::Left, 300.0, 300.0);
        move_to(&mut ed, 350.0, 320.0);
        up(&mut ed, PointerButton::Left, 350.0, 320.0);

        // Assert: no pan; the block was committed and a new one opened.
        assert_eq!(*ed.camera(), Camera::default());
        assert_eq!(texts(&ed), ["a "]);
        assert!(ed.text_edit().is_some());
    }

    #[test]
    fn text_char_outside_edit_mode_is_ignored() {
        let mut ed = text_editor();

        assert!(!ed.handle(InputEvent::Char {
            ch: 'p',
            mods: NONE
        }));

        assert!(ed.document().is_empty());
        assert!(ed.text_edit().is_none());
    }

    #[test]
    fn text_editing_keys_edit_the_block() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "aβc");

        // Act
        key(&mut ed, Key::ArrowLeft);
        key(&mut ed, Key::Backspace);
        key(&mut ed, Key::Home);
        key(&mut ed, Key::Delete);
        key(&mut ed, Key::End);
        key(&mut ed, Key::Enter);
        typed(&mut ed, "de");
        key(&mut ed, Key::ArrowUp);
        typed(&mut ed, "!");
        key(&mut ed, Key::ArrowDown);
        key(&mut ed, Key::ArrowRight);
        typed(&mut ed, "?");

        // Assert
        assert_eq!(editing(&ed).as_deref(), Some("c!\nde?"));
    }

    #[test]
    fn text_ctrl_brackets_resize_open_block() {
        // Arrange: default width gives 18 px at zoom 1.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "ab");
        let width = ed.style().width_px;

        // Act: the shell sends a control character, then the key.
        ed.handle(InputEvent::Char {
            ch: '\u{1d}',
            mods: CTRL,
        });
        assert!(key_with(&mut ed, Key::BracketRight, CTRL));
        key_with(&mut ed, Key::BracketLeft, CTRL);
        key_with(&mut ed, Key::BracketLeft, CTRL);

        // Assert
        let Some(edit) = ed.text_edit() else {
            panic!("still editing");
        };
        assert_eq!(edit.text(), "ab");
        assert!(approx_eq(edit.size, 16.0, 1e-4), "{}", edit.size);
        assert!(approx_eq(ed.style().width_px, width, 1e-6));
        key(&mut ed, Key::Escape);
        let Some((_, Shape::Text { size, .. })) = ed.document().shapes().next() else {
            panic!("a text block was committed");
        };
        assert!(approx_eq(*size, 16.0, 1e-4));
    }

    #[test]
    fn text_tool_click_on_block_reopens_it_with_caret_at_click() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abcd");
        key(&mut ed, Key::Escape);
        let ids = ids(&ed);

        // Act: just right of column 2.
        click(&mut ed, column_x(100.0, 2.0) + 1.0, 105.0);

        // Assert
        let Some(edit) = ed.text_edit() else {
            panic!("the click re-opens the block");
        };
        assert_eq!(edit.target(), Some(ids[0]));
        assert_eq!(edit.text(), "abcd");
        assert_eq!(edit.caret(), 2);
        assert_eq!(ed.document().len(), 1);
    }

    #[test]
    fn select_click_on_selected_block_keeps_it_selected_with_handles() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abcd");
        key(&mut ed, Key::Escape);
        ed.apply(Command::SetTool(Tool::Select));
        ed.apply(Command::SelectAll);
        let ids = ids(&ed);

        // Act
        click(&mut ed, column_x(100.0, 1.0), 105.0);

        // Assert
        assert!(ed.text_edit().is_none());
        assert_eq!(ed.selection(), ids);
        assert!(ed.selection_handles().is_some());
        assert_eq!(ed.tool(), Tool::Select);
    }

    #[test]
    fn select_double_click_on_block_keeps_it_selected() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abcd");
        key(&mut ed, Key::Escape);
        ed.apply(Command::SetTool(Tool::Select));

        click(&mut ed, 110.0, 105.0);
        click(&mut ed, 110.0, 105.0);

        assert!(ed.text_edit().is_none());
        assert_eq!(ed.selection(), ids(&ed));
        assert!(ed.selection_handles().is_some());
    }

    #[test]
    fn select_click_on_unselected_block_only_selects() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abcd");
        key(&mut ed, Key::Escape);
        ed.apply(Command::SetTool(Tool::Select));

        click(&mut ed, 110.0, 105.0);

        assert!(ed.text_edit().is_none());
        assert_eq!(ed.selection(), ids(&ed));
    }

    #[test]
    fn select_click_release_redraws_to_show_handles() {
        // Arrange: the shell presents press and release in separate frames,
        // and the handles are hidden while the gesture is in progress.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abcd");
        key(&mut ed, Key::Escape);
        ed.apply(Command::SetTool(Tool::Select));
        down(&mut ed, PointerButton::Left, 110.0, 105.0);
        assert!(ed.selection_handles().is_none());

        // Act
        let redraw = up(&mut ed, PointerButton::Left, 110.0, 105.0);

        // Assert
        assert_eq!(ed.selection(), ids(&ed));
        assert!(ed.selection_handles().is_some());
        assert!(redraw, "the release must redraw so the handles appear");
    }

    #[test]
    fn select_click_on_rect_release_redraws_to_show_handles() {
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Select);
        let (x, y) = (0.0, 50.0);
        let screen = ed.view.camera.world_to_screen(Vec2::new(x, y));
        down(&mut ed, PointerButton::Left, screen.x, screen.y);

        let redraw = up(&mut ed, PointerButton::Left, screen.x, screen.y);

        assert_eq!(ed.selection().len(), 1);
        assert!(ed.selection_handles().is_some());
        assert!(redraw, "the release must redraw so the handles appear");
    }

    #[test]
    fn text_reedit_hides_original_while_editing() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abcd");
        key(&mut ed, Key::Escape);
        let ids = ids(&ed);

        // Act
        click(&mut ed, 110.0, 105.0);
        typed(&mut ed, "X");

        // Assert
        let overlay = ed.overlay();
        assert_eq!(overlay.hidden, ids);
        assert!(
            overlay
                .shapes
                .iter()
                .any(|s| matches!(s, Shape::Text { text, .. } if text == "aXbcd")),
            "{overlay:?}"
        );
        assert_eq!(texts(&ed), ["abcd"], "the document keeps the old text");
    }

    #[test]
    fn text_click_inside_edited_block_moves_caret() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abcd");

        click(&mut ed, column_x(100.0, 1.0), 105.0);

        let Some(edit) = ed.text_edit() else {
            panic!("still editing");
        };
        assert_eq!(edit.target(), None);
        assert_eq!(edit.caret(), 1);
        assert!(ed.document().is_empty());
    }

    #[test]
    fn text_edit_is_one_history_entry() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "hello");
        key(&mut ed, Key::Enter);
        typed(&mut ed, "world");
        key(&mut ed, Key::Escape);

        assert!(ed.apply(Command::Undo));

        assert!(ed.document().is_empty());
        assert!(!ed.can_undo());
    }

    #[test]
    fn text_undo_redo_restore_text_exactly() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");
        key(&mut ed, Key::Escape);
        click(&mut ed, 105.0, 105.0);
        key(&mut ed, Key::End);
        typed(&mut ed, "δ");
        key(&mut ed, Key::Escape);
        assert_eq!(texts(&ed), ["abcδ"]);

        // Act / Assert
        ed.apply(Command::Undo);
        assert_eq!(texts(&ed), ["abc"]);
        ed.apply(Command::Undo);
        assert_eq!(texts(&ed), Vec::<String>::new());
        ed.apply(Command::Redo);
        assert_eq!(texts(&ed), ["abc"]);
        ed.apply(Command::Redo);
        assert_eq!(texts(&ed), ["abcδ"]);
    }

    #[test]
    fn text_ctrl_z_while_editing_takes_back_the_typing() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");
        key(&mut ed, Key::Escape);
        click(&mut ed, 105.0, 105.0);
        typed(&mut ed, "XYZ");

        // Act
        assert!(key_with(&mut ed, Key::Z, CTRL));

        // Assert: the old text is back, still open, and stays there.
        assert_eq!(editing(&ed).as_deref(), Some("abc"));
        assert!(!key_with(&mut ed, Key::Z, CTRL));
        assert_eq!(editing(&ed).as_deref(), Some("abc"));

        // Closed, the next undo removes the block.
        key(&mut ed, Key::Escape);
        assert_eq!(texts(&ed), ["abc"]);
        key_with(&mut ed, Key::Z, CTRL);
        assert!(ed.document().is_empty());
    }

    #[test]
    fn text_reedit_unchanged_adds_no_history() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");
        key(&mut ed, Key::Escape);
        let revision = ed.document_revision();

        click(&mut ed, 105.0, 105.0);
        key(&mut ed, Key::Escape);

        assert_eq!(ed.document_revision(), revision);
        ed.apply(Command::Undo);
        assert!(ed.document().is_empty());
    }

    #[test]
    fn text_reedit_to_empty_removes_block_undoably() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");
        key(&mut ed, Key::Escape);

        click(&mut ed, 105.0, 105.0);
        key(&mut ed, Key::End);
        for _ in 0..3 {
            key(&mut ed, Key::Backspace);
        }
        key(&mut ed, Key::Escape);

        assert!(ed.document().is_empty());
        ed.apply(Command::Undo);
        assert_eq!(texts(&ed), ["abc"]);
    }

    #[test]
    fn text_toolbar_command_commits_edit_first() {
        let Some(red) = ColorId::new(2) else {
            panic!("palette has colour 2");
        };
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");

        ed.apply(Command::SetColor(red));
        assert!(ed.text_edit().is_none());
        assert_eq!(texts(&ed), ["abc"]);

        // Undo and redo from the toolbar act on the open text instead.
        place(&mut ed, 300.0, 100.0, "zz");
        assert!(ed.apply(Command::Undo));
        assert_eq!(editing(&ed).as_deref(), Some(""));
        assert!(ed.apply(Command::Redo));
        assert_eq!(editing(&ed).as_deref(), Some("zz"));
        assert_eq!(texts(&ed), ["abc"]);
    }

    #[test]
    fn text_commit_bumps_document_revision() {
        // Arrange
        let mut ed = text_editor();
        let (revision, base) = (ed.document_revision(), ed.document_base_revision());

        // Act / Assert: typing touches only the overlay.
        place(&mut ed, 100.0, 100.0, "abc");
        assert_eq!(ed.document_revision(), revision);
        key(&mut ed, Key::Escape);
        assert!(ed.document_revision() > revision);
        assert_eq!(
            ed.document_base_revision(),
            base,
            "a new block is appended on top"
        );

        // Re-editing replaces a shape: the base follows.
        click(&mut ed, 105.0, 105.0);
        typed(&mut ed, "d");
        key(&mut ed, Key::Escape);
        assert_eq!(ed.document_base_revision(), ed.document_revision());
    }

    #[test]
    fn text_click_snaps_origin_to_grid() {
        let mut ed = text_editor();
        ed.apply(Command::ToggleGridSnap);

        click(&mut ed, 107.0, 52.0);

        let Some(edit) = ed.text_edit() else {
            panic!("the click opens a block");
        };
        assert!(
            edit.origin.approx_eq(Vec2::new(100.0, 60.0), 1e-4),
            "{edit:?}"
        );
    }

    #[test]
    fn text_block_moves_duplicates_and_erases_like_other_shapes() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");
        key(&mut ed, Key::Escape);
        ed.apply(Command::SetTool(Tool::Select));

        // Act / Assert: move by (40, 30).
        drag(&mut ed, 105.0, 105.0);
        let origins = |ed: &Editor| -> Vec<Vec2> {
            ed.document()
                .shapes()
                .filter_map(|(_, s)| match s {
                    Shape::Text { origin, .. } => Some(*origin),
                    _ => None,
                })
                .collect()
        };
        assert!(origins(&ed)[0].approx_eq(Vec2::new(140.0, 130.0), 1e-3));

        // Alt-drag duplicates.
        ed.handle(InputEvent::PointerDown {
            pos: Vec2::new(145.0, 135.0),
            button: PointerButton::Left,
            mods: Modifiers { alt: true, ..NONE },
        });
        ed.handle(InputEvent::PointerUp {
            pos: Vec2::new(245.0, 135.0),
            button: PointerButton::Left,
            mods: NONE,
        });
        assert_eq!(texts(&ed), ["abc", "abc"]);

        // A right click erases one.
        down(&mut ed, PointerButton::Right, 145.0, 135.0);
        up(&mut ed, PointerButton::Right, 145.0, 135.0);
        assert_eq!(texts(&ed), ["abc"]);
        assert!(origins(&ed)[0].approx_eq(Vec2::new(240.0, 130.0), 1e-3));
    }

    #[test]
    fn text_block_copy_paste_keeps_text() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "a∑b");
        key(&mut ed, Key::Escape);

        ed.apply(Command::SelectAll);
        ed.apply(Command::Copy);
        ed.apply(Command::Paste);

        assert_eq!(texts(&ed), ["a∑b", "a∑b"]);
    }

    #[test]
    fn fit_view_includes_text_blocks() {
        // Arrange: a block far off screen.
        let mut ed = editor_with(vec![Shape::Text {
            origin: Vec2::new(5000.0, 4000.0),
            text: "far".to_owned(),
            size: 20.0,
            style: Style {
                color: ColorId::INK,
                width: 0.0,
            },
        }]);
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });

        // Act
        assert!(ed.apply(Command::FitView));

        // Assert
        let view = ed.camera().visible_world_rect(ed.viewport());
        let Some((_, shape)) = ed.document().shapes().next() else {
            panic!("one shape");
        };
        let bounds = shape.bounds();
        assert!(view.contains(bounds.min) && view.contains(bounds.max));
    }

    #[test]
    fn text_bucket_ignores_text_block() {
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");
        key(&mut ed, Key::Escape);
        ed.apply(Command::SetTool(Tool::Bucket));
        let revision = ed.document_revision();

        click(&mut ed, 105.0, 105.0);

        assert_eq!(ed.document_revision(), revision);
        assert_eq!(
            ed.document().shapes().next().and_then(|(_, s)| s.fill()),
            None
        );
    }

    #[test]
    fn text_caret_follows_typing() {
        // Arrange
        let mut ed = text_editor();
        click(&mut ed, 100.0, 50.0);
        let Some([top, bottom]) = ed.text_caret() else {
            panic!("editing shows a caret");
        };
        assert!(top.approx_eq(Vec2::new(100.0, 50.0), 1e-4));
        assert!(approx_eq(bottom.y - top.y, 18.0 * 1.25, 1e-3));

        // Act
        typed(&mut ed, "ab");

        // Assert
        let Some([top, _]) = ed.text_caret() else {
            panic!("still editing");
        };
        assert!(top.approx_eq(Vec2::new(column_x(100.0, 2.0), 50.0), 1e-3));
    }

    #[test]
    fn text_caret_none_when_not_editing() {
        let mut ed = text_editor();
        assert!(ed.text_caret().is_none());

        place(&mut ed, 100.0, 50.0, "a");
        key(&mut ed, Key::Escape);

        assert!(ed.text_caret().is_none());
    }
    // ---- T31 shape text -----------------------------------------------------

    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ctrl: false,
        alt: false,
    };

    fn ellipse(x: f32, y: f32, w: f32, h: f32) -> Shape {
        Shape::Ellipse {
            a: Vec2::new(x, y),
            b: Vec2::new(x + w, y + h),
            style: Style {
                color: ColorId::INK,
                width: 1.0,
            },
            fill: None,
            label: None,
            text: None,
        }
    }

    /// Unfilled `cols × rows` grid over `(x, y)`–`(x + w, y + h)`.
    fn grid(x: f32, y: f32, w: f32, h: f32, cols: u32, rows: u32) -> Shape {
        Shape::Grid {
            a: Vec2::new(x, y),
            b: Vec2::new(x + w, y + h),
            cols,
            rows,
            style: Style {
                color: ColorId::INK,
                width: 1.0,
            },
            axes: false,
            fills: Vec::new(),
            texts: Vec::new(),
        }
    }

    fn cell(col: u32, row: u32) -> TextSlot {
        TextSlot::Cell { col, row }
    }

    /// Editor with an 800 × 600 viewport holding `shapes` and `tool`
    /// active.
    fn shape_text_editor(shapes: Vec<Shape>, tool: Tool) -> Editor {
        let mut ed = editor_with(shapes);
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        ed.apply(Command::SetTool(tool));
        ed
    }

    /// The text in `slot` of the `index`-th shape (bottom first).
    fn slot_text(ed: &Editor, index: usize, slot: TextSlot) -> Option<String> {
        let (_, shape) = ed.document().shapes().nth(index)?;
        shape.slot_text(slot).map(|t| t.text.clone())
    }

    /// The host (shape index, slot) of the open edit, if it is hosted.
    fn editing_host(ed: &Editor) -> Option<(ShapeId, TextSlot)> {
        ed.text_edit()?.host().map(|h| (h.id, h.slot))
    }

    #[test]
    fn shape_text_text_tool_click_in_rect_edits_its_text() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Text);
        let id = ids(&ed)[0];

        // Act
        place(&mut ed, 100.0, 50.0, "ab");

        // Assert: editing the rectangle, not a free block.
        assert_eq!(editing_host(&ed), Some((id, TextSlot::Shape)));
        assert_eq!(editing(&ed).as_deref(), Some("ab"));
        key(&mut ed, Key::Escape);
        assert_eq!(texts(&ed), Vec::<String>::new());
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape).as_deref(), Some("ab"));
        let Some((_, shape)) = ed.document().shapes().next() else {
            panic!("the rectangle stays");
        };
        let size = shape.slot_text(TextSlot::Shape).map(|t| t.size);
        assert!(size.is_some_and(|s| approx_eq(s, 18.0, 1e-4)), "{size:?}");
    }

    #[test]
    fn shape_text_text_tool_click_in_ellipse_edits_its_text() {
        let mut ed = shape_text_editor(vec![ellipse(0.0, 0.0, 200.0, 100.0)], Tool::Text);

        place(&mut ed, 100.0, 50.0, "3");
        key(&mut ed, Key::Escape);

        assert_eq!(slot_text(&ed, 0, TextSlot::Shape).as_deref(), Some("3"));
        assert_eq!(texts(&ed), Vec::<String>::new());
    }

    #[test]
    fn shape_text_text_tool_click_in_grid_edits_that_cell() {
        // Arrange: 4 × 4 cells of 50.
        let mut ed = shape_text_editor(vec![grid(0.0, 0.0, 200.0, 200.0, 4, 4)], Tool::Text);

        // Act
        place(&mut ed, 60.0, 110.0, "7");
        key(&mut ed, Key::Escape);

        // Assert
        assert_eq!(slot_text(&ed, 0, cell(1, 2)).as_deref(), Some("7"));
        assert_eq!(slot_text(&ed, 0, cell(0, 0)), None);
        assert_eq!(texts(&ed), Vec::<String>::new());
    }

    #[test]
    fn shape_text_text_block_on_top_of_rect_is_reopened() {
        // Arrange: a text block inside a rectangle.
        let block = Shape::Text {
            origin: Vec2::new(50.0, 40.0),
            text: "abc".to_owned(),
            size: 18.0,
            style: Style {
                color: ColorId::INK,
                width: 0.0,
            },
        };
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0), block], Tool::Text);
        let block_id = ids(&ed)[1];

        // Act
        click(&mut ed, 55.0, 45.0);

        // Assert
        assert_eq!(ed.text_edit().and_then(TextEdit::target), Some(block_id));
        assert_eq!(editing_host(&ed), None);
    }

    #[test]
    fn shape_text_select_second_click_edits_selected_shape() {
        // Arrange
        let shapes = vec![
            rect(0.0, 0.0, 200.0, 100.0),
            grid(300.0, 0.0, 200.0, 200.0, 4, 4),
        ];
        let mut ed = shape_text_editor(shapes, Tool::Select);
        let ids = ids(&ed);

        // Act / Assert: a first click on the outline only selects.
        click(&mut ed, 0.0, 50.0);
        assert_eq!(ed.selection(), [ids[0]]);
        assert!(ed.text_edit().is_none());

        // The second click, inside, opens its text.
        click(&mut ed, 100.0, 50.0);
        assert_eq!(editing_host(&ed), Some((ids[0], TextSlot::Shape)));
        typed(&mut ed, "x");
        key(&mut ed, Key::Escape);
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape).as_deref(), Some("x"));

        // A grid: select by a line, then click a cell.
        click(&mut ed, 300.0, 120.0);
        assert_eq!(ed.selection(), [ids[1]]);
        click(&mut ed, 420.0, 170.0);
        assert_eq!(editing_host(&ed), Some((ids[1], cell(2, 3))));
    }

    #[test]
    fn shape_text_edit_is_one_history_entry() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Text);
        let before = ed.history.undo_len();

        // Act
        place(&mut ed, 100.0, 50.0, "hello");
        key(&mut ed, Key::Escape);

        // Assert
        assert_eq!(ed.history.undo_len(), before + 1);
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.document().len(), 1);
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape), None);
        ed.apply(Command::Redo);
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape).as_deref(), Some("hello"));
    }

    #[test]
    fn shape_text_ctrl_z_takes_back_the_typing() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Text);
        place(&mut ed, 100.0, 50.0, "x");
        key(&mut ed, Key::Escape);
        place(&mut ed, 100.0, 50.0, "yz");

        // Act
        assert!(key_with(&mut ed, Key::Z, CTRL));

        // Assert
        assert_eq!(editing(&ed).as_deref(), Some("x"));
        key(&mut ed, Key::Escape);
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape).as_deref(), Some("x"));
    }

    #[test]
    fn shape_text_blank_edit_clears_text() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Text);
        place(&mut ed, 100.0, 50.0, "x");
        key(&mut ed, Key::Escape);

        // Act: re-open (caret at the end), delete, commit.
        click(&mut ed, 100.0, 50.0);
        key(&mut ed, Key::Backspace);
        typed(&mut ed, "  ");
        key(&mut ed, Key::Escape);

        // Assert: the rectangle stays, without text; undo brings it back.
        assert_eq!(ed.document().len(), 1);
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape), None);
        ed.apply(Command::Undo);
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape).as_deref(), Some("x"));
    }

    #[test]
    fn shape_text_overlay_hides_host_and_shows_edit_as_block() {
        // Arrange: a grid with text in cell (0, 0).
        let g = grid(0.0, 0.0, 200.0, 200.0, 4, 4)
            .with_slot_text(cell(0, 0), ShapeText::new("a".to_owned(), 18.0));
        let mut ed = shape_text_editor(vec![g.clone()], Tool::Text);
        let id = ids(&ed)[0];

        // Act: edit cell (0, 0).
        place(&mut ed, 20.0, 20.0, "b");

        // Assert: the grid is hidden and drawn without the edited text;
        // the edit is a text block.
        let overlay = ed.overlay();
        assert_eq!(overlay.hidden, [id]);
        let Some(edit) = ed.text_edit() else {
            panic!("editing");
        };
        assert_eq!(edit.text(), "ab");
        assert!(overlay.shapes.contains(&g.with_slot_text(cell(0, 0), None)));
        assert!(overlay.shapes.contains(&edit.shape()));
        assert!(matches!(edit.shape(), Shape::Text { .. }));
    }

    #[test]
    fn shape_text_tab_fills_5x5_grid_without_mouse() {
        // Arrange: 5 × 5 cells of 50; one click into cell (0, 0).
        let mut ed = shape_text_editor(vec![grid(0.0, 0.0, 250.0, 250.0, 5, 5)], Tool::Text);
        let before = ed.history.undo_len();
        click(&mut ed, 25.0, 25.0);

        // Act: type every cell, Tab to the next.
        for i in 0..25 {
            typed(&mut ed, &i.to_string());
            assert!(key(&mut ed, Key::Tab));
        }
        key(&mut ed, Key::Escape);

        // Assert: reading order, one history entry per cell.
        for row in 0..5 {
            for col in 0..5 {
                let want = (row * 5 + col).to_string();
                assert_eq!(
                    slot_text(&ed, 0, cell(col, row)),
                    Some(want),
                    "({col}, {row})"
                );
            }
        }
        assert_eq!(ed.history.undo_len(), before + 25);
    }

    #[test]
    fn shape_text_shift_tab_goes_back_and_tab_wraps() {
        let mut ed = shape_text_editor(vec![grid(0.0, 0.0, 150.0, 100.0, 3, 2)], Tool::Text);
        let id = ids(&ed)[0];
        click(&mut ed, 25.0, 25.0);

        assert!(key_with(&mut ed, Key::Tab, SHIFT));
        assert_eq!(editing_host(&ed), Some((id, cell(2, 1))));
        assert!(key(&mut ed, Key::Tab));
        assert_eq!(editing_host(&ed), Some((id, cell(0, 0))));
        assert!(key(&mut ed, Key::Tab));
        assert_eq!(editing_host(&ed), Some((id, cell(1, 0))));
        assert_eq!(
            editing(&ed).as_deref(),
            Some(""),
            "Tab types no spaces in a cell"
        );
    }

    #[test]
    fn shape_text_enter_moves_down_and_stays_at_bottom_row() {
        // Arrange
        let mut ed = shape_text_editor(vec![grid(0.0, 0.0, 100.0, 100.0, 2, 2)], Tool::Text);
        let id = ids(&ed)[0];
        place(&mut ed, 25.0, 25.0, "a");

        // Act / Assert
        key(&mut ed, Key::Enter);
        assert_eq!(editing_host(&ed), Some((id, cell(0, 1))));
        typed(&mut ed, "b");
        key(&mut ed, Key::Enter);
        assert_eq!(editing_host(&ed), Some((id, cell(0, 1))), "bottom row");
        assert_eq!(editing(&ed).as_deref(), Some("b"), "no new line in a cell");
        key_with(&mut ed, Key::Enter, SHIFT);
        assert_eq!(editing_host(&ed), Some((id, cell(0, 0))));
        assert_eq!(editing(&ed).as_deref(), Some("a"));
        assert_eq!(
            ed.text_edit().map(TextEdit::caret),
            Some(1),
            "caret at the end"
        );
        key(&mut ed, Key::Escape);
        assert_eq!(slot_text(&ed, 0, cell(0, 1)).as_deref(), Some("b"));
    }

    #[test]
    fn shape_text_enter_in_rect_is_a_new_line() {
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Text);

        place(&mut ed, 100.0, 50.0, "a");
        key(&mut ed, Key::Enter);
        typed(&mut ed, "b");

        assert_eq!(editing(&ed).as_deref(), Some("a\nb"));
    }

    #[test]
    fn shape_text_undo_restores_cells_one_edit_at_a_time() {
        // Arrange: fill three cells with Tab.
        let mut ed = shape_text_editor(vec![grid(0.0, 0.0, 150.0, 50.0, 3, 1)], Tool::Text);
        click(&mut ed, 25.0, 25.0);
        for s in ["x", "y", "z"] {
            typed(&mut ed, s);
            key(&mut ed, Key::Tab);
        }
        key(&mut ed, Key::Escape);
        let all = |ed: &Editor| {
            (0..3)
                .map(|c| slot_text(ed, 0, cell(c, 0)))
                .collect::<Vec<_>>()
        };
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(all(&ed), [some("x"), some("y"), some("z")]);

        // Act / Assert
        ed.apply(Command::Undo);
        assert_eq!(all(&ed), [some("x"), some("y"), None]);
        ed.apply(Command::Undo);
        assert_eq!(all(&ed), [some("x"), None, None]);
        ed.apply(Command::Undo);
        assert_eq!(all(&ed), [None, None, None]);
        assert_eq!(ed.document().len(), 1);
    }

    #[test]
    fn shape_text_moves_copies_and_duplicates_with_shape() {
        // Arrange
        let r = rect(0.0, 0.0, 200.0, 100.0)
            .with_slot_text(TextSlot::Shape, ShapeText::new("n".to_owned(), 18.0));
        let mut ed = shape_text_editor(vec![r], Tool::Select);

        // Act: move by dragging the outline, duplicate, copy and paste.
        down(&mut ed, PointerButton::Left, 0.0, 50.0);
        move_to(&mut ed, 10.0, 60.0);
        up(&mut ed, PointerButton::Left, 10.0, 60.0);
        ed.apply(Command::Duplicate);
        ed.apply(Command::Copy);
        ed.apply(Command::Paste);

        // Assert
        assert_eq!(ed.document().len(), 3);
        for i in 0..3 {
            assert_eq!(
                slot_text(&ed, i, TextSlot::Shape).as_deref(),
                Some("n"),
                "{i}"
            );
        }
        let Some((_, Shape::Rect { a, .. })) = ed.document().shapes().next() else {
            panic!("the rectangle stays first");
        };
        assert!(a.approx_eq(Vec2::new(10.0, 10.0), 1e-4));
    }

    #[test]
    fn shape_text_erased_with_its_shape() {
        let r = rect(0.0, 0.0, 200.0, 100.0)
            .with_slot_text(TextSlot::Shape, ShapeText::new("n".to_owned(), 18.0));
        let mut ed = shape_text_editor(vec![r], Tool::Pen);

        // A right drag across the outline removes the shape and its text.
        down(&mut ed, PointerButton::Right, 0.0, 40.0);
        move_to(&mut ed, 0.0, 60.0);
        up(&mut ed, PointerButton::Right, 0.0, 60.0);
        assert!(ed.document().is_empty());

        ed.apply(Command::Undo);
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape).as_deref(), Some("n"));
    }

    // ---- T52 numbered shapes hold no text --------------------------------

    /// The label of the `index`-th shape (bottom first).
    fn label_of(ed: &Editor, index: usize) -> Option<u32> {
        ed.document()
            .shapes()
            .nth(index)
            .and_then(|(_, s)| s.label())
    }

    #[test]
    fn shape_text_text_tool_in_numbered_rect_starts_free_block() {
        // Arrange: a numbered rectangle (label 1, counter 2).
        let mut ed = shape_text_editor(Vec::new(), Tool::Rect);
        ed.apply(Command::ToggleNumbering);
        down(&mut ed, PointerButton::Left, 0.0, 0.0);
        move_to(&mut ed, 100.0, 60.0);
        up(&mut ed, PointerButton::Left, 200.0, 100.0);
        assert_eq!(ed.helpers().next_number, 2);

        // Act: the Text tool clicks inside it and types.
        ed.apply(Command::SetTool(Tool::Text));
        place(&mut ed, 100.0, 50.0, "A");
        assert_eq!(editing_host(&ed), None, "a free block, not the shape");
        key(&mut ed, Key::Escape);

        // Assert: a free text block; the rectangle keeps its number only.
        assert_eq!(texts(&ed), ["A"]);
        assert_eq!(label_of(&ed, 0), Some(1));
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape), None);
        assert_eq!(ed.helpers().next_number, 2);
    }

    #[test]
    fn shape_text_select_second_click_on_numbered_ellipse_opens_nothing() {
        // Arrange
        let numbered = ellipse(0.0, 0.0, 200.0, 100.0).with_label(Some(3));
        let mut ed = shape_text_editor(vec![numbered], Tool::Select);
        click(&mut ed, 0.0, 50.0);
        assert_eq!(ed.selection().len(), 1);

        // Act: a second click inside, then typing.
        click(&mut ed, 100.0, 50.0);
        typed(&mut ed, "ab");

        // Assert
        assert!(ed.text_edit().is_none());
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape), None);
        assert_eq!(label_of(&ed, 0), Some(3));
        assert_eq!(texts(&ed), Vec::<String>::new());
    }

    #[test]
    fn shape_text_typing_with_numbered_rect_selected_adds_no_text() {
        // Arrange
        let numbered = rect(0.0, 0.0, 200.0, 100.0).with_label(Some(1));
        let mut ed = shape_text_editor(vec![numbered], Tool::Select);
        click(&mut ed, 0.0, 50.0);
        assert_eq!(ed.selection().len(), 1);

        // Act
        typed(&mut ed, "xy");
        key(&mut ed, Key::Enter);

        // Assert
        assert!(ed.text_edit().is_none());
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape), None);
        assert_eq!(label_of(&ed, 0), Some(1));
    }

    #[test]
    fn shape_text_paste_and_duplicate_keep_numbered_shapes_text_free() {
        // Arrange: a numbered rectangle and a named one.
        let numbered = rect(0.0, 0.0, 100.0, 100.0).with_label(Some(1));
        let named = ellipse(200.0, 0.0, 100.0, 100.0)
            .with_slot_text(TextSlot::Shape, ShapeText::new("u".to_owned(), 18.0));
        let mut ed = shape_text_editor(vec![numbered, named], Tool::Select);

        // Act
        ed.apply(Command::SelectAll);
        ed.apply(Command::Duplicate);
        ed.apply(Command::Copy);
        ed.apply(Command::Paste);

        // Assert: three of each, none both numbered and named.
        let shapes: Vec<&Shape> = ed.document().shapes().map(|(_, s)| s).collect();
        assert_eq!(shapes.len(), 6);
        let labelled = shapes.iter().filter(|s| s.label().is_some()).count();
        let named = shapes
            .iter()
            .filter(|s| s.slot_text(TextSlot::Shape).is_some())
            .count();
        assert_eq!((labelled, named), (3, 3));
        assert!(
            shapes
                .iter()
                .all(|s| s.label().is_none() || s.slot_text(TextSlot::Shape).is_none())
        );
    }

    #[test]
    fn shape_text_numbered_grid_cells_hold_text() {
        // Arrange: a grid with indices on (numbering drives them, T22).
        let mut indexed = grid(0.0, 0.0, 200.0, 200.0, 4, 4);
        if let Shape::Grid { axes, .. } = &mut indexed {
            *axes = true;
        }
        let mut ed = shape_text_editor(vec![indexed], Tool::Text);
        ed.apply(Command::ToggleNumbering);

        // Act
        place(&mut ed, 60.0, 110.0, "7");
        key(&mut ed, Key::Escape);

        // Assert
        assert_eq!(slot_text(&ed, 0, cell(1, 2)).as_deref(), Some("7"));
    }

    /// `text` with the last token of its `helpers` record set to `token`.
    fn with_helpers_last_token(text: &str, token: &str) -> String {
        text.lines()
            .map(|line| match line.strip_prefix("helpers ") {
                Some(rest) => {
                    let (head, _) = rest.rsplit_once(' ').unwrap_or((rest, ""));
                    format!("helpers {head} {token}")
                }
                None => line.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    #[test]
    fn snapshot_helpers_last_token_is_zero_based() {
        // Arrange: a rectangle holding text and a filled grid cell.
        let named = rect(0.0, 0.0, 200.0, 100.0)
            .with_slot_text(TextSlot::Shape, ShapeText::new("n".to_owned(), 18.0));
        let g = grid(300.0, 0.0, 100.0, 100.0, 2, 2)
            .with_slot_text(cell(1, 1), ShapeText::new("c".to_owned(), 18.0));
        let ed = shape_text_editor(vec![named, g], Tool::Select);
        let text = ed.snapshot().to_text();

        // Act / Assert: one-based is written as 0, what the token always
        // held while it was reserved (ADR-T86-1) …
        assert!(
            text.lines()
                .any(|l| l.starts_with("helpers ") && l.ends_with(" 0")),
            "{text}"
        );
        let Ok(same) = Snapshot::parse(&with_helpers_last_token(&text, "0")) else {
            panic!("token 0 is valid");
        };
        assert_eq!(Editor::from_snapshot(same), ed);
        // … and 1 loads a zero-based editor.
        let Ok(zero) = Snapshot::parse(&with_helpers_last_token(&text, "1")) else {
            panic!("token 1 is valid");
        };
        let zero = Editor::from_snapshot(zero);
        assert!(zero.helpers().zero_based);
        assert_eq!(zero.helpers().first_number(), 0);
    }

    #[test]
    fn read_snapshot_rejects_numbered_shape_with_text() {
        // Arrange: a rectangle with both a label and text, built directly.
        let both = Shape::Rect {
            a: Vec2::ZERO,
            b: Vec2::new(100.0, 100.0),
            style: Style {
                color: ColorId::INK,
                width: 1.0,
            },
            fill: None,
            label: Some(1),
            text: ShapeText::new("n".to_owned(), 18.0),
        };
        let text = editor_with(vec![both]).snapshot().to_text();

        // Act
        let result = Snapshot::parse(&text);

        // Assert
        let Err(err) = result else {
            panic!("a numbered shape with text loaded");
        };
        assert!(err.line >= 1, "{err}");
    }

    // ---- T34 pen taps -----------------------------------------------------

    /// A tap that slips 12 px right and 5 px down between press and
    /// release, as a pen tip does: further than the tools' own click
    /// thresholds, inside the pen slop.
    fn slipping_tap(ed: &mut Editor, at: Vec2) {
        down(ed, PointerButton::Left, at.x, at.y);
        move_to(ed, at.x + 6.0, at.y + 2.0);
        move_to(ed, at.x + 12.0, at.y + 5.0);
        up(ed, PointerButton::Left, at.x + 12.0, at.y + 5.0);
    }

    fn pen_editor(shapes: Vec<Shape>) -> Editor {
        editor_with(shapes).with_tap_slop(PEN_TAP_SLOP_PX)
    }

    #[test]
    fn tap_slop_is_off_by_default() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 100.0, 100.0)]);
        ed.apply(Command::SetTool(Tool::Select));
        let at = origin_on_screen(&ed) + Vec2::new(0.0, 50.0);

        // Act: the slip drags the rectangle along.
        slipping_tap(&mut ed, at);

        // Assert
        assert!(ed.tap_slop().abs() < f32::EPSILON);
        assert!(ed.can_undo());
        assert!(
            ed.document()
                .shapes()
                .all(|(_, s)| *s != rect(0.0, 0.0, 100.0, 100.0))
        );
    }

    #[test]
    fn pen_tap_with_select_selects_instead_of_marquee() {
        // Arrange
        let mut ed = pen_editor(vec![rect(0.0, 0.0, 100.0, 100.0)]);
        ed.apply(Command::SetTool(Tool::Select));
        let at = origin_on_screen(&ed) + Vec2::new(0.0, 50.0);

        // Act
        slipping_tap(&mut ed, at);

        // Assert
        assert!(approx_eq(ed.tap_slop(), PEN_TAP_SLOP_PX, 1e-6));
        assert_eq!(ed.selection(), ids(&ed).as_slice());
        assert_eq!(ed.selection().len(), 1);
        assert!(
            ed.document()
                .shapes()
                .all(|(_, s)| *s == rect(0.0, 0.0, 100.0, 100.0))
        );
    }

    #[test]
    fn pen_tap_with_rect_makes_no_shape() {
        // Arrange
        let mut ed = pen_editor(Vec::new());
        ed.apply(Command::SetTool(Tool::Rect));

        // Act
        slipping_tap(&mut ed, Vec2::new(200.0, 200.0));

        // Assert
        assert!(ed.document().is_empty());
        assert!(ed.preview().is_none());
    }

    #[test]
    fn pen_tap_with_pen_commits_a_dot() {
        // Arrange
        let mut ed = pen_editor(Vec::new());
        ed.apply(Command::SetTool(Tool::Pen));
        let at = Vec2::new(200.0, 200.0);

        // Act
        slipping_tap(&mut ed, at);

        // Assert
        let shapes: Vec<_> = ed.document().shapes().map(|(_, s)| s.clone()).collect();
        let [Shape::Stroke { points, .. }] = shapes.as_slice() else {
            panic!("expected one stroke, got {shapes:?}");
        };
        let press = ed.camera().screen_to_world(at);
        assert!(
            points.iter().all(|p| p.approx_eq(press, 1e-3)),
            "{points:?}"
        );
    }

    #[test]
    fn pen_stroke_beyond_slop_runs_from_press_to_release() {
        // Arrange
        let mut ed = pen_editor(Vec::new());
        ed.apply(Command::SetTool(Tool::Pen));

        // Act
        down(&mut ed, PointerButton::Left, 100.0, 100.0);
        move_to(&mut ed, 105.0, 100.0);
        move_to(&mut ed, 140.0, 100.0);
        move_to(&mut ed, 200.0, 100.0);
        up(&mut ed, PointerButton::Left, 200.0, 100.0);

        // Assert
        let shapes: Vec<_> = ed.document().shapes().map(|(_, s)| s.clone()).collect();
        let [Shape::Stroke { points, .. }] = shapes.as_slice() else {
            panic!("expected one stroke, got {shapes:?}");
        };
        let first = ed.camera().screen_to_world(Vec2::new(100.0, 100.0));
        let last = ed.camera().screen_to_world(Vec2::new(200.0, 100.0));
        assert!(
            points.first().is_some_and(|p| p.approx_eq(first, 1e-3)),
            "{points:?}"
        );
        assert!(
            points.last().is_some_and(|p| p.approx_eq(last, 1e-3)),
            "{points:?}"
        );
    }

    // ---- T92 export the view ------------------------------------------------

    fn ctrl_e(ed: &mut Editor) -> bool {
        key_with(ed, Key::E, CTRL)
    }

    #[test]
    fn export_view_when_idle_asks_once() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let before = ed.clone();

        // Act
        let redraw = ctrl_e(&mut ed);

        // Assert: nothing but the request changes.
        assert!(!redraw);
        assert_eq!(ed, before);
        assert_eq!(ed.take_effects(), vec![Effect::ExportPng]);
        assert_eq!(
            ed.take_effects(),
            Vec::<Effect>::new(),
            "a request is answered once"
        );
    }

    #[test]
    fn take_effects_repeated_request_is_queued_once() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);

        // Act
        ctrl_e(&mut ed);
        ctrl_e(&mut ed);
        key_with(&mut ed, Key::S, CTRL);
        key_with(&mut ed, Key::S, CTRL);

        // Assert
        assert_eq!(ed.take_effects(), vec![Effect::ExportPng, Effect::Save]);
    }

    #[test]
    fn take_effects_keeps_request_order() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        key_with(&mut ed, Key::A, CTRL);

        // Act
        ed.apply(Command::CopyImage);
        ed.apply(Command::SaveFile);
        ed.apply(Command::ExportSvg);

        // Assert
        let effects = ed.take_effects();
        assert!(matches!(
            effects.as_slice(),
            [Effect::CopyImage(_), Effect::Save, Effect::ExportSvg]
        ));
    }

    #[test]
    fn save_file_asks_once_and_changes_nothing_else() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let before = ed.clone();

        let redraw = key_with(&mut ed, Key::S, CTRL);

        assert!(!redraw);
        assert_eq!(ed, before);
        assert_eq!(ed.take_effects(), vec![Effect::Save]);
        assert_eq!(
            ed.take_effects(),
            Vec::<Effect>::new(),
            "a request is answered once"
        );
        assert_eq!(Editor::new().take_effects(), Vec::<Effect>::new());
    }

    #[test]
    fn save_file_during_text_edit_is_ignored_like_every_binding() {
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Text));
        place(&mut ed, 5.0, 5.0, "a");
        assert!(ed.text_edit().is_some());

        key_with(&mut ed, Key::S, CTRL);

        assert!(ed.text_edit().is_some(), "the block stays open");
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
    }

    #[test]
    fn save_file_command_during_text_edit_commits_the_text_and_asks() {
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Text));
        place(&mut ed, 5.0, 5.0, "a");

        ed.apply(Command::SaveFile);

        assert!(ed.text_edit().is_none(), "the block was committed");
        assert_eq!(ed.document().shapes().count(), 1);
        assert_eq!(ed.take_effects(), vec![Effect::Save]);
    }

    #[test]
    fn save_file_during_a_gesture_still_asks() {
        let mut ed = Editor::new();
        down(&mut ed, PointerButton::Left, 5.0, 5.0);
        assert!(ed.active_gesture().is_some());

        key_with(&mut ed, Key::S, CTRL);

        assert_eq!(ed.take_effects(), vec![Effect::Save]);
    }

    #[test]
    fn export_view_is_not_requested_by_default() {
        assert_eq!(Editor::new().take_effects(), Vec::<Effect>::new());
    }

    #[test]
    fn export_view_during_text_edit_is_ignored() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "hi");
        assert!(ed.text_edit().is_some());

        // Act
        ctrl_e(&mut ed);

        // Assert
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
        assert!(ed.text_edit().is_some(), "the block stays open");
    }

    #[test]
    fn export_view_command_during_text_edit_keeps_the_block_open() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "hi");

        // Act
        let redraw = ed.apply(Command::ExportView);

        // Assert
        assert!(!redraw);
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
        assert!(ed.text_edit().is_some(), "the block is not committed");
        assert!(ed.document().is_empty());
    }

    #[test]
    fn export_view_during_gesture_is_ignored() {
        // Arrange: a pen stroke in progress.
        let mut ed = Editor::new();
        down(&mut ed, PointerButton::Left, 10.0, 10.0);
        move_to(&mut ed, 20.0, 20.0);
        assert!(ed.active_gesture().is_some());

        // Act
        ctrl_e(&mut ed);

        // Assert
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
        assert!(ed.active_gesture().is_some(), "the stroke goes on");
    }

    #[test]
    fn can_export_is_false_during_text_edit_and_gesture() {
        // Arrange
        let idle = Editor::new();
        let mut drawing = Editor::new();
        down(&mut drawing, PointerButton::Left, 10.0, 10.0);
        let mut typing = text_editor();
        place(&mut typing, 100.0, 100.0, "hi");

        // Act / Assert
        assert!(idle.can_export());
        assert!(!drawing.can_export());
        assert!(!typing.can_export());
    }

    // ---- T114 export to SVG -------------------------------------------------

    #[test]
    fn export_svg_when_idle_asks_once_and_leaves_the_png_request_alone() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let before = ed.clone();

        // Act
        let redraw = key_with(&mut ed, Key::E, CTRL_SHIFT);

        // Assert
        assert!(!redraw);
        assert_eq!(ed, before, "nothing but the request changes");
        assert_eq!(
            ed.take_effects(),
            vec![Effect::ExportSvg],
            "not a PNG export"
        );
        assert_eq!(
            ed.take_effects(),
            Vec::<Effect>::new(),
            "a request is answered once"
        );
    }

    #[test]
    fn export_svg_is_not_requested_by_default() {
        assert_eq!(Editor::new().take_effects(), Vec::<Effect>::new());
    }

    #[test]
    fn export_svg_during_text_edit_is_ignored() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "hi");

        // Act
        let redraw = ed.apply(Command::ExportSvg);

        // Assert
        assert!(!redraw);
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
        assert!(ed.text_edit().is_some(), "the block stays open");
    }

    #[test]
    fn export_svg_during_gesture_is_ignored() {
        // Arrange
        let mut ed = Editor::new();
        down(&mut ed, PointerButton::Left, 10.0, 10.0);
        move_to(&mut ed, 20.0, 20.0);

        // Act
        ed.apply(Command::ExportSvg);

        // Assert
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
        assert!(ed.active_gesture().is_some(), "the stroke goes on");
    }

    // ---- T115 copy the selection as an image --------------------------------

    fn ctrl_shift_c(ed: &mut Editor) -> bool {
        let mods = Modifiers {
            ctrl: true,
            shift: true,
            ..NONE
        };
        key_with(ed, Key::C, mods)
    }

    #[test]
    fn copy_image_with_nothing_selected_asks_for_the_view() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        let before = ed.clone();

        // Act: twice, still one request (ADR-T207-1).
        let redraw = ctrl_shift_c(&mut ed);
        let _ = ctrl_shift_c(&mut ed);

        // Assert
        assert!(!redraw, "a copy needs no redraw");
        assert_eq!(ed.take_effects(), vec![Effect::CopyView]);
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
        assert_eq!(ed, before);
    }

    #[test]
    fn copy_view_is_refused_during_text_edit() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "hi");
        assert!(!ed.can_export());

        // Act
        ed.apply(Command::CopyImage);

        // Assert
        assert!(
            !ed.take_effects().contains(&Effect::CopyView),
            "no copy while typing"
        );
    }

    #[test]
    fn copy_image_with_a_selection_asks_once_for_its_box() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        key_with(&mut ed, Key::A, CTRL);
        let expected: Vec<Effect> = ed
            .selection_bounds()
            .map(Effect::CopyImage)
            .into_iter()
            .collect();
        assert_eq!(expected.len(), 1, "something is selected");

        // Act
        let redraw = ctrl_shift_c(&mut ed);

        // Assert
        assert!(!redraw, "a copy needs no redraw");
        assert_eq!(ed.take_effects(), expected);
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
    }

    #[test]
    fn copy_image_during_text_edit_is_ignored() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");
        assert!(ed.text_edit().is_some());

        // Act
        ctrl_shift_c(&mut ed);

        // Assert
        assert!(ed.text_edit().is_some(), "the block stays open");
        assert_eq!(ed.take_effects(), Vec::<Effect>::new());
    }

    // ---- T35 pressure -------------------------------------------------------

    fn press(ed: &mut Editor, pressure: Option<f32>) -> bool {
        ed.handle(InputEvent::Pressure { pressure })
    }

    fn only_shape(ed: &Editor) -> Shape {
        let shapes: Vec<_> = ed.document().shapes().map(|(_, s)| s.clone()).collect();
        let [shape] = shapes.as_slice() else {
            panic!("expected one shape, got {shapes:?}");
        };
        shape.clone()
    }

    #[test]
    fn pressure_event_sets_the_pen_pressure() {
        // Arrange
        let mut ed = Editor::new();
        assert_eq!(ed.pressure(), None);

        // Act
        press(&mut ed, Some(0.4));

        // Assert
        assert!(ed.pressure().is_some_and(|p| approx_eq(p, 0.4, 1e-6)));
        press(&mut ed, None);
        assert_eq!(ed.pressure(), None);
    }

    #[test]
    fn pressure_event_clamps_and_drops_non_finite_values() {
        let mut ed = Editor::new();

        press(&mut ed, Some(1.5));
        assert!(ed.pressure().is_some_and(|p| approx_eq(p, 1.0, 1e-6)));
        press(&mut ed, Some(-0.5));
        assert!(ed.pressure().is_some_and(|p| approx_eq(p, 0.0, 1e-6)));
        press(&mut ed, Some(f32::NAN));
        assert_eq!(ed.pressure(), None);
        press(&mut ed, Some(0.3));
        press(&mut ed, Some(f32::INFINITY));
        assert_eq!(ed.pressure(), None);
    }

    #[test]
    fn pressure_event_needs_no_redraw() {
        let mut ed = Editor::new();

        assert!(!press(&mut ed, Some(0.9)));
        assert!(!press(&mut ed, None));
    }

    #[test]
    fn pressure_reaches_the_pen_tool() {
        // Arrange
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Pen));

        // Act: light at the start, hard at the end.
        press(&mut ed, Some(0.1));
        down(&mut ed, PointerButton::Left, 100.0, 100.0);
        move_to(&mut ed, 150.0, 100.0);
        press(&mut ed, Some(1.0));
        move_to(&mut ed, 150.0, 150.0);
        up(&mut ed, PointerButton::Left, 200.0, 150.0);

        // Assert
        let Shape::Stroke { points, widths, .. } = only_shape(&ed) else {
            panic!("expected a stroke");
        };
        let Some(widths) = widths else {
            panic!("expected widths");
        };
        assert_eq!(widths.len(), points.len());
        assert!(widths.first().is_some_and(|w| *w < 1.0), "{widths:?}");
        assert!(widths.last().is_some_and(|w| *w > 1.0), "{widths:?}");
    }

    #[test]
    fn pressure_leaves_rect_width_alone() {
        // Arrange
        let mut plain = Editor::new();
        let mut pressed = Editor::new();
        for ed in [&mut plain, &mut pressed] {
            ed.apply(Command::SetTool(Tool::Rect));
        }

        // Act
        press(&mut pressed, Some(1.0));
        for ed in [&mut plain, &mut pressed] {
            down(ed, PointerButton::Left, 100.0, 100.0);
            move_to(ed, 200.0, 180.0);
            up(ed, PointerButton::Left, 200.0, 180.0);
        }

        // Assert
        assert_eq!(only_shape(&plain), only_shape(&pressed));
    }

    // ---- T37 remembered text size -------------------------------------------

    /// The world size of every text block in the document, bottom first.
    fn block_sizes(ed: &Editor) -> Vec<f32> {
        ed.document()
            .shapes()
            .filter_map(|(_, shape)| match shape {
                Shape::Text { size, .. } => Some(*size),
                _ => None,
            })
            .collect()
    }

    /// Types `s` in a new block at screen `(x, y)`, grows it `steps` rungs
    /// with `Ctrl+]` and finishes it.
    fn place_grown(ed: &mut Editor, x: f32, y: f32, s: &str, steps: usize) {
        place(ed, x, y, s);
        for _ in 0..steps {
            assert!(key_with(ed, Key::BracketRight, CTRL));
        }
        key(ed, Key::Escape);
    }

    /// The world size of the open edit.
    fn open_size(ed: &Editor) -> f32 {
        let Some(edit) = ed.text_edit() else {
            panic!("a text edit is open");
        };
        edit.size
    }

    #[test]
    fn text_size_memory_next_block_starts_at_last_resized_size() {
        // Arrange: 18 → 20 → 24 px.
        let mut ed = text_editor();
        place_grown(&mut ed, 100.0, 50.0, "a", 2);

        // Act
        place(&mut ed, 100.0, 300.0, "b");
        key(&mut ed, Key::Escape);

        // Assert
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 2);
        assert!(approx_eq(sizes[1], 24.0, 1e-4), "{sizes:?}");
    }

    #[test]
    fn text_size_memory_unresized_block_keeps_it() {
        // Arrange: a grown block, then one typed without resizing.
        let mut ed = text_editor();
        place_grown(&mut ed, 100.0, 50.0, "a", 2);
        place(&mut ed, 100.0, 200.0, "b");
        key(&mut ed, Key::Escape);

        // Act
        place(&mut ed, 100.0, 350.0, "c");
        key(&mut ed, Key::Escape);

        // Assert
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 3);
        assert!(approx_eq(sizes[2], 24.0, 1e-4), "{sizes:?}");
    }

    #[test]
    fn text_size_memory_cancelled_edit_is_not_remembered() {
        // Arrange: grow a block, take the size back and finish it.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");
        key_with(&mut ed, Key::BracketRight, CTRL);
        key_with(&mut ed, Key::Z, CTRL);
        assert!(approx_eq(open_size(&ed), 18.0, 1e-4));
        key(&mut ed, Key::Escape);

        // Act
        place(&mut ed, 100.0, 300.0, "b");
        key(&mut ed, Key::Escape);

        // Assert: the width rule, 18 px.
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 2);
        assert!(approx_eq(sizes[0], 18.0, 1e-4), "{sizes:?}");
        assert!(approx_eq(sizes[1], 18.0, 1e-4), "{sizes:?}");
    }

    #[test]
    fn text_size_memory_survives_undo() {
        // Arrange: grow a block, then undo it.
        let mut ed = text_editor();
        place_grown(&mut ed, 100.0, 50.0, "a", 2);
        key_with(&mut ed, Key::Z, CTRL);
        assert_eq!(block_sizes(&ed), []);

        // Act
        place(&mut ed, 100.0, 300.0, "b");
        key(&mut ed, Key::Escape);

        // Assert
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 1);
        assert!(approx_eq(sizes[0], 24.0, 1e-4), "{sizes:?}");
    }

    #[test]
    fn text_size_memory_keeps_on_screen_size_across_zoom() {
        // Arrange: 20 px at zoom 1, then one notch of zoom.
        let mut ed = text_editor();
        place_grown(&mut ed, 100.0, 50.0, "a", 1);
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(10.0, 10.0),
            delta: 1.0,
        });

        // Act
        place(&mut ed, 100.0, 300.0, "b");
        key(&mut ed, Key::Escape);

        // Assert: still 20 px on screen.
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 2);
        assert!(approx_eq(sizes[1], 20.0 / ZOOM_STEP, 1e-4), "{sizes:?}");
    }

    // ---- T81 formula box too narrow while editing ---------------------------

    /// The `index`-th shape's id and box (bottom first).
    fn shape_box(ed: &Editor, index: usize) -> (ShapeId, Aabb) {
        let (id, shape) = ed
            .document()
            .shapes()
            .nth(index)
            .unwrap_or_else(|| panic!("no shape {index}"));
        (id, shape.bounds())
    }

    fn assert_same_box(actual: Option<Aabb>, expected: Aabb) {
        let Some(actual) = actual else {
            panic!("no box, expected {expected:?}");
        };
        let close = |a: Vec2, b: Vec2| approx_eq(a.x, b.x, 1e-3) && approx_eq(a.y, b.y, 1e-3);
        assert!(
            close(actual.min, expected.min) && close(actual.max, expected.max),
            "{actual:?} {expected:?}"
        );
    }

    #[test]
    fn regression_t81_formula_box_while_editing() {
        // Arrange: a block with a formula, selected, not being edited.
        let snapshot = Snapshot::parse(include_str!(
            "../../../../tests/snapshots/regressions/T81-formula-box-while-editing.snap"
        ))
        .unwrap_or_else(|err| panic!("{err}"));
        let mut ed = Editor::from_snapshot(snapshot);
        let (id, typeset) = shape_box(&ed, 0);
        assert_eq!(ed.selection(), [id]);
        assert!(ed.text_edit().is_none());

        // Act: re-open the block with the Text tool.
        ed.apply(Command::SetTool(Tool::Text));
        click(&mut ed, 110.0, 60.0);

        // Assert: only the source box is left to outline.
        let edit = ed
            .text_edit()
            .unwrap_or_else(|| panic!("the click re-opens the block"));
        assert_eq!(edit.target(), Some(id));
        assert!(edit.bounds().width() > typeset.width());
        assert_eq!(ed.selection(), [id]);
        assert_eq!(ed.selection_bounds(), None);
    }

    #[test]
    fn selection_bounds_after_text_edit_is_the_typeset_box() {
        // Arrange: a formula block, re-opened with the Text tool.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "asdf$\\frac{a}{b}x$");
        key(&mut ed, Key::Escape);
        click(&mut ed, 110.0, 60.0);
        assert!(ed.text_edit().is_some());

        // Act
        key(&mut ed, Key::Escape);
        ed.apply(Command::SelectAll);

        // Assert
        let (id, typeset) = shape_box(&ed, 0);
        assert_eq!(ed.selection(), [id]);
        assert_same_box(ed.selection_bounds(), typeset);
    }

    #[test]
    fn selection_bounds_skips_only_the_block_being_edited() {
        // Arrange: two selected blocks.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");
        key(&mut ed, Key::Escape);
        place(&mut ed, 100.0, 200.0, "b");
        key(&mut ed, Key::Escape);
        ed.view.selection = ids(&ed);

        // Act: the Text tool re-opens the first.
        click(&mut ed, 105.0, 60.0);

        // Assert
        let (first, _) = shape_box(&ed, 0);
        let (_, second) = shape_box(&ed, 1);
        assert_eq!(ed.text_edit().and_then(TextEdit::target), Some(first));
        assert_same_box(ed.selection_bounds(), second);
    }

    #[test]
    fn selection_bounds_keeps_the_host_of_the_text_being_edited() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Select);
        click(&mut ed, 0.0, 50.0);

        // Act
        click(&mut ed, 100.0, 50.0);

        // Assert
        let (id, frame) = shape_box(&ed, 0);
        assert_eq!(editing_host(&ed), Some((id, TextSlot::Shape)));
        assert_same_box(ed.selection_bounds(), frame);
    }

    // ---- T78 formula ink outside its text box -------------------------------

    #[test]
    fn regression_t78_formula_ink_outside_box() {
        // Arrange: the seed's block, 419 characters of formula source with
        // no `$`, still open.
        let snapshot = Snapshot::parse(include_str!(
            "../../../../tests/snapshots/regressions/T78-formula-ink-outside-box.snap"
        ))
        .unwrap_or_else(|err| panic!("{err}"));
        let mut ed = Editor::from_snapshot(snapshot);

        // Act: commit it.
        key_with(&mut ed, Key::Enter, CTRL);

        // Assert: its ink is inside its box, with the fuzz invariant's slack.
        let (_, shape) = ed
            .document()
            .shapes()
            .next()
            .unwrap_or_else(|| panic!("the block was committed"));
        let Shape::Text {
            origin, text, size, ..
        } = shape
        else {
            panic!("a text block expected: {shape:?}");
        };
        assert_eq!(text.chars().count(), 419);
        let b = shape.bounds();
        let room = b.expand(1e-3 * size);
        for ink in &crate::core::text_layout::typeset(text).ink {
            let ib = ink.bounds();
            let (lo, hi) = (*origin + ib.min * *size, *origin + ib.max * *size);
            assert!(room.contains(lo) && room.contains(hi), "{ink:?} {b:?}");
        }
    }

    // ---- T76 remembered text size past the ladder ---------------------------

    /// The on-screen size remembered for new blocks.
    fn remembered_px(ed: &Editor) -> f32 {
        ed.tools
            .text
            .size_px
            .unwrap_or_else(|| panic!("a size is remembered"))
    }

    /// Zooms by `notches` of the wheel over the top-left of the window.
    fn zoom_by(ed: &mut Editor, notches: f32) {
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(10.0, 10.0),
            delta: notches,
        });
    }

    #[test]
    fn regression_t76_remembered_size_past_the_ladder() {
        // Arrange: `Ctrl+[` to 16 px at zoom 1, then a zoom to `ZOOM_MAX`
        // with the block still open.
        let snapshot = Snapshot::parse(include_str!(
            "../../../../tests/snapshots/regressions/T76-remembered-size-past-the-ladder.snap"
        ))
        .unwrap_or_else(|err| panic!("{err}"));
        let mut ed = Editor::from_snapshot(snapshot);
        assert!(approx_eq(ed.camera().zoom(), ZOOM_MAX, 1e-4));

        // Act
        key(&mut ed, Key::Escape);

        // Assert: at most the top rung, and readable again.
        let px = remembered_px(&ed);
        assert!(
            px <= text::text_size_px(MAX_WIDTH_PX) && px <= snapshot::MAX_TEXT_SIZE_PX,
            "{px}"
        );
        let text = ed.snapshot().to_text();
        let parsed = Snapshot::parse(&text).unwrap_or_else(|err| panic!("{err}\n{text}"));
        assert_eq!(parsed.to_text(), text);
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 1);
        assert!(approx_eq(sizes[0], 16.0, 1e-4), "{sizes:?}");
    }

    #[test]
    fn text_size_memory_stays_on_the_ladder_at_min_zoom() {
        // Arrange: 20 px at zoom 1, then a zoom to `ZOOM_MIN`.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");
        assert!(key_with(&mut ed, Key::BracketRight, CTRL));
        zoom_by(&mut ed, -200.0);
        assert!(approx_eq(ed.camera().zoom(), ZOOM_MIN, 1e-4));

        // Act
        key(&mut ed, Key::Escape);

        // Assert: the lowest rung, and the block keeps its own size.
        let px = remembered_px(&ed);
        assert!(
            approx_eq(px, text::text_size_px(MIN_WIDTH_PX), 1e-4),
            "{px}"
        );
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 1);
        assert!(approx_eq(sizes[0], 20.0, 1e-4), "{sizes:?}");
    }

    #[test]
    fn text_size_memory_inside_the_ladder_is_not_clamped() {
        // Arrange: 20 px at zoom 1, then one notch of zoom with the block open.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");
        assert!(key_with(&mut ed, Key::BracketRight, CTRL));
        zoom_by(&mut ed, 1.0);

        // Act
        key(&mut ed, Key::Escape);

        // Assert: the on-screen size when the edit ended, between rungs.
        let px = remembered_px(&ed);
        assert!(approx_eq(px, 20.0 * ZOOM_STEP, 1e-4), "{px}");
    }

    #[test]
    fn text_size_memory_width_up_resets_to_width_rule() {
        // Arrange
        let mut ed = text_editor();
        place_grown(&mut ed, 100.0, 50.0, "a", 3);

        // Act: width 3 → 4 px.
        ed.apply(Command::WidthUp);
        place(&mut ed, 100.0, 300.0, "b");
        key(&mut ed, Key::Escape);

        // Assert: 12 + 2 × 4 = 20 px.
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 2);
        assert!(approx_eq(sizes[1], 20.0, 1e-4), "{sizes:?}");
    }

    #[test]
    fn text_size_memory_width_key_at_ladder_end_still_resets() {
        // Arrange: the thinnest width (14 px text), a block grown to 18 px.
        let mut ed = text_editor();
        ed.apply(Command::WidthDown);
        ed.apply(Command::WidthDown);
        assert!(approx_eq(ed.style().width_px, MIN_WIDTH_PX, 1e-6));
        place_grown(&mut ed, 100.0, 50.0, "a", 2);

        // Act: the width cannot go lower.
        ed.apply(Command::WidthDown);
        place(&mut ed, 100.0, 300.0, "b");
        key(&mut ed, Key::Escape);

        // Assert
        let sizes = block_sizes(&ed);
        assert_eq!(sizes.len(), 2);
        assert!(approx_eq(sizes[0], 18.0, 1e-4), "{sizes:?}");
        assert!(approx_eq(sizes[1], 14.0, 1e-4), "{sizes:?}");
    }

    #[test]
    fn text_size_memory_reopened_block_keeps_its_size() {
        // Arrange: an 18 px block, then a block grown to 24 px.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "abcd");
        key(&mut ed, Key::Escape);
        place_grown(&mut ed, 100.0, 300.0, "b", 2);

        // Act: re-open the first block.
        click(&mut ed, column_x(100.0, 1.0), 55.0);

        // Assert
        assert_eq!(editing(&ed).as_deref(), Some("abcd"));
        assert!(approx_eq(open_size(&ed), 18.0, 1e-4));
    }

    #[test]
    fn text_size_memory_empty_shape_slot_starts_at_it() {
        // Arrange: a block grown to 24 px away from the rectangle.
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Text);
        place_grown(&mut ed, 400.0, 300.0, "a", 2);

        // Act
        click(&mut ed, 100.0, 50.0);

        // Assert
        assert!(editing_host(&ed).is_some());
        assert!(approx_eq(open_size(&ed), 24.0, 1e-4));
    }

    #[test]
    fn text_size_memory_select_click_in_empty_slot_starts_at_it() {
        // Arrange: a block grown to 24 px, then the rectangle selected.
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Text);
        place_grown(&mut ed, 400.0, 300.0, "a", 2);
        ed.apply(Command::SetTool(Tool::Select));
        click(&mut ed, 0.0, 50.0);
        assert_eq!(ed.selection().len(), 1);

        // Act
        click(&mut ed, 100.0, 50.0);

        // Assert
        assert!(editing_host(&ed).is_some());
        assert!(approx_eq(open_size(&ed), 24.0, 1e-4));
    }

    #[test]
    fn text_size_memory_existing_shape_text_keeps_its_size() {
        // Arrange: a rectangle holding 18 px text, a block grown to 24 px.
        let held = ShapeText::new("ab".to_owned(), 18.0);
        let boxed = rect(0.0, 0.0, 200.0, 100.0).with_slot_text(TextSlot::Shape, held);
        let mut ed = shape_text_editor(vec![boxed], Tool::Text);
        place_grown(&mut ed, 400.0, 300.0, "a", 2);

        // Act
        click(&mut ed, 100.0, 50.0);

        // Assert
        assert_eq!(editing(&ed).as_deref(), Some("ab"));
        assert!(approx_eq(open_size(&ed), 18.0, 1e-4));
    }

    // ---- T49 AC-4 revision under the byte budget ---------------------------

    #[test]
    fn editor_commit_dropping_old_entries_bumps_revision() {
        // Arrange: a budget of two and a half pen dots.
        let mut probe = Editor::new();
        click(&mut probe, 0.0, 0.0);
        let dot = probe.history_bytes();
        assert!(dot > 0);
        let mut ed = Editor::new();
        ed.history = History::with_limits(HISTORY_LIMIT, dot * 5 / 2);
        click(&mut ed, 0.0, 0.0);
        click(&mut ed, 10.0, 0.0);
        let lengths = (ed.history.undo_len(), ed.history.redo_len());
        assert_eq!(lengths, (2, 0));
        let before = ed.document_revision();

        // Act: the third dot drops the first one.
        click(&mut ed, 20.0, 0.0);

        // Assert
        assert_eq!((ed.history.undo_len(), ed.history.redo_len()), lengths);
        assert!(ed.document_revision() > before);
        assert_eq!(ed.document().len(), 3);
    }

    // ---- T83 paste text ----------------------------------------------------

    /// Sends clipboard text as the shell does.
    fn paste_text(ed: &mut Editor, text: &str) -> bool {
        ed.handle(InputEvent::Paste(text.to_owned()))
    }

    #[test]
    fn paste_event_in_open_edit_inserts_at_caret() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "ab");
        key(&mut ed, Key::ArrowLeft);

        // Act
        let changed = paste_text(&mut ed, "xy");
        typed(&mut ed, "!");

        // Assert: the caret ended after the pasted text.
        assert!(changed);
        assert_eq!(editing(&ed).as_deref(), Some("axy!b"));
    }

    #[test]
    fn paste_event_in_shape_text_goes_to_the_shape() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Text);
        click(&mut ed, 100.0, 50.0);

        // Act
        assert!(paste_text(&mut ed, "hi"));
        key(&mut ed, Key::Escape);

        // Assert
        assert_eq!(slot_text(&ed, 0, TextSlot::Shape).as_deref(), Some("hi"));
    }

    #[test]
    fn paste_event_in_grid_cell_keeps_line_breaks() {
        // Arrange
        let mut ed = shape_text_editor(vec![grid(0.0, 0.0, 200.0, 200.0, 4, 4)], Tool::Text);
        click(&mut ed, 25.0, 25.0);
        let cell = TextSlot::Cell { col: 0, row: 0 };
        assert_eq!(editing_host(&ed).map(|(_, slot)| slot), Some(cell));

        // Act
        assert!(paste_text(&mut ed, "1\r\n2"));

        // Assert: still in the same cell, unlike the Enter key.
        assert_eq!(editing_host(&ed).map(|(_, slot)| slot), Some(cell));
        assert_eq!(editing(&ed).as_deref(), Some("1\n2"));
        key(&mut ed, Key::Escape);
        assert_eq!(slot_text(&ed, 0, cell).as_deref(), Some("1\n2"));
    }

    #[test]
    fn paste_event_with_nothing_to_insert_changes_nothing() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "ab");

        // Act
        let empty = paste_text(&mut ed, "");
        let controls = paste_text(&mut ed, "\u{7}");

        // Assert
        assert!(!empty && !controls);
        assert_eq!(editing(&ed).as_deref(), Some("ab"));
    }

    #[test]
    fn paste_event_without_open_edit_is_ignored() {
        // Arrange
        let mut ed = text_editor();

        // Act
        let changed = paste_text(&mut ed, "text");

        // Assert
        assert!(!changed);
        assert!(ed.text_edit().is_none());
        assert!(ed.document().is_empty());
    }

    #[test]
    fn paste_event_then_ctrl_z_takes_back_the_paste() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "ab");
        paste_text(&mut ed, "cd");

        // Act
        let undone = key_with(&mut ed, Key::Z, CTRL);

        // Assert
        assert!(undone);
        assert_eq!(editing(&ed).as_deref(), Some("ab"));
        assert!(ed.document().is_empty());
        assert_eq!(ed.history.undo_len(), 0);
    }

    #[test]
    fn paste_event_then_ctrl_z_keeps_the_old_text() {
        // Arrange: a finished block, opened again.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "ab");
        key(&mut ed, Key::Escape);
        click(&mut ed, 104.0, 106.0);
        assert_eq!(editing(&ed).as_deref(), Some("ab"));
        paste_text(&mut ed, "cd");

        // Act
        key_with(&mut ed, Key::Z, CTRL);

        // Assert
        assert_eq!(editing(&ed).as_deref(), Some("ab"));
        key(&mut ed, Key::Escape);
        assert_eq!(texts(&ed), ["ab"]);
    }

    #[test]
    fn ctrl_v_outside_edit_still_pastes_shapes() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Select);
        ed.apply(Command::SelectAll);
        ed.apply(Command::Copy);

        // Act
        key_with(&mut ed, Key::V, CTRL);

        // Assert
        assert_eq!(ed.document().len(), 2);
    }

    // ---- T84 grid from text ------------------------------------------------

    /// A size-18 text block at `(x, y)`.
    fn block(x: f32, y: f32, text: &str) -> Shape {
        Shape::Text {
            origin: Vec2::new(x, y),
            text: text.to_owned(),
            size: 18.0,
            style: Style {
                color: ColorId::INK,
                width: 0.0,
            },
        }
    }

    /// Editor holding one selected block at `(40, 60)`.
    fn selected_block(text: &str) -> Editor {
        let mut ed = shape_text_editor(vec![block(40.0, 60.0, text)], Tool::Select);
        ed.apply(Command::SelectAll);
        ed
    }

    fn ctrl_t(ed: &mut Editor) -> bool {
        key_with(ed, Key::T, CTRL)
    }

    fn paste_grid(ed: &mut Editor, text: &str) -> bool {
        ed.handle(InputEvent::PasteGrid(text.to_owned()))
    }

    /// The `index`-th shape (bottom first).
    fn shape_at(ed: &Editor, index: usize) -> &Shape {
        match ed.document().shapes().nth(index) {
            Some((_, shape)) => shape,
            None => panic!("no shape {index}"),
        }
    }

    /// `(corner, cols, rows)` of a grid.
    fn grid_layout(shape: &Shape) -> (Vec2, u32, u32) {
        match shape {
            Shape::Grid { a, cols, rows, .. } => (*a, *cols, *rows),
            other => panic!("expected a grid, got {other:?}"),
        }
    }

    /// `(col, row, text)` of every cell of `shape`.
    fn cell_strings(shape: &Shape) -> Vec<(u32, u32, String)> {
        shape
            .cell_texts()
            .iter()
            .map(|t| (t.col, t.row, t.content.text.clone()))
            .collect()
    }

    /// A line of `n` tokens.
    fn wide_line(n: u32) -> String {
        vec!["x"; n as usize].join(" ")
    }

    #[test]
    fn grid_from_text_replaces_the_block_at_its_top_left() {
        // Arrange
        let mut ed = selected_block("1 2 3\n4 5 6");

        // Act
        let changed = ctrl_t(&mut ed);

        // Assert
        assert!(changed);
        assert_eq!(ed.document().len(), 1);
        let (corner, cols, rows) = grid_layout(shape_at(&ed, 0));
        assert!(corner.approx_eq(Vec2::new(40.0, 60.0), 1e-4), "{corner:?}");
        assert_eq!((cols, rows), (3, 2));
        assert_eq!(shape_at(&ed, 0).cell_texts().len(), 6);
    }

    #[test]
    fn grid_from_text_is_one_undo_step() {
        // Arrange
        let mut ed = selected_block("1 2\n3 4");
        let original = shape_at(&ed, 0).clone();
        let steps = ed.history.undo_len();
        let revision = ed.document_revision();

        // Act
        ctrl_t(&mut ed);

        // Assert
        assert_eq!(ed.history.undo_len(), steps + 1);
        assert!(ed.document_revision() > revision);
        assert!(ed.apply(Command::Undo));
        assert_eq!(shape_at(&ed, 0), &original);
        assert!(ed.apply(Command::Redo));
        assert_eq!(grid_layout(shape_at(&ed, 0)).1, 2);
    }

    #[test]
    fn grid_from_text_keeps_colour_size_and_selection() {
        // Arrange
        let red = ColorId::from_key_digit(2).unwrap_or(ColorId::INK);
        let original = Shape::Text {
            origin: Vec2::new(40.0, 60.0),
            text: "1 2".to_owned(),
            size: 30.0,
            style: Style {
                color: red,
                width: 0.0,
            },
        };
        let mut ed = shape_text_editor(
            vec![
                rect(0.0, 0.0, 10.0, 10.0),
                original,
                rect(0.0, 0.0, 20.0, 20.0),
            ],
            Tool::Select,
        );
        let id = ids(&ed)[1];
        ed.view.selection = vec![id];

        // Act
        ctrl_t(&mut ed);

        // Assert: same id, same place in the z-order.
        assert_eq!(ed.selection(), [id]);
        assert_eq!(ids(&ed)[1], id);
        let shape = shape_at(&ed, 1);
        assert!(matches!(shape, Shape::Grid { style, .. } if style.color == red));
        assert!(
            shape
                .cell_texts()
                .iter()
                .all(|t| approx_eq(t.content.size, 30.0, 1e-4))
        );
    }

    #[test]
    fn grid_from_text_cancels_a_gesture() {
        // Arrange: a rectangle drag in progress with the block selected.
        let mut ed = selected_block("1 2");
        ed.apply(Command::SetTool(Tool::Rect));
        down(&mut ed, PointerButton::Left, 400.0, 400.0);
        move_to(&mut ed, 450.0, 450.0);
        assert!(ed.active_gesture().is_some());

        // Act
        ctrl_t(&mut ed);
        up(&mut ed, PointerButton::Left, 450.0, 450.0);

        // Assert
        assert!(ed.active_gesture().is_none());
        assert_eq!(ed.document().len(), 1);
        assert!(matches!(shape_at(&ed, 0), Shape::Grid { .. }));
    }

    #[test]
    fn grid_from_text_axes_follow_numbering() {
        // Arrange
        let mut off = selected_block("1 2");
        let mut on = selected_block("1 2");
        on.apply(Command::ToggleNumbering);

        // Act
        ctrl_t(&mut off);
        ctrl_t(&mut on);

        // Assert
        assert!(matches!(shape_at(&off, 0), Shape::Grid { axes: false, .. }));
        assert!(matches!(shape_at(&on, 0), Shape::Grid { axes: true, .. }));
    }

    #[test]
    fn grid_from_text_in_open_edit_only_types() {
        // Arrange: Ctrl+T while a block is open is not a binding.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "1 2");

        // Act
        ctrl_t(&mut ed);

        // Assert
        assert_eq!(editing(&ed).as_deref(), Some("1 2"));
        assert!(ed.document().is_empty());
    }

    #[test]
    fn grid_from_text_too_wide_changes_nothing_and_leaves_a_notice() {
        // Arrange
        let mut ed = selected_block(&wide_line(GRID_MAX_CELLS + 1));
        let before = ed.clone();
        let revision = ed.document_revision();

        // Act
        let changed = ctrl_t(&mut ed);

        // Assert
        assert!(!changed);
        assert_eq!(ed, before);
        assert_eq!(ed.document_revision(), revision);
        let notice = ed.take_notice().unwrap_or_default();
        assert!(notice.contains("65"), "{notice}");
        assert_eq!(ed.take_notice(), None, "the notice is handed over once");
    }

    #[test]
    fn grid_from_text_refused_keeps_a_gesture() {
        // Arrange
        let mut ed = selected_block(&wide_line(GRID_MAX_CELLS + 1));
        ed.apply(Command::SetTool(Tool::Rect));
        down(&mut ed, PointerButton::Left, 400.0, 400.0);

        // Act
        ctrl_t(&mut ed);

        // Assert
        assert!(ed.active_gesture().is_some());
    }

    #[test]
    fn grid_from_clipboard_too_tall_changes_nothing_and_leaves_a_notice() {
        // Arrange
        let mut ed = shape_text_editor(Vec::new(), Tool::Select);
        let tall = vec!["x"; GRID_MAX_CELLS as usize + 1].join("\n");
        let before = ed.clone();

        // Act
        let changed = paste_grid(&mut ed, &tall);

        // Assert
        assert!(!changed);
        assert_eq!(ed, before);
        assert!(ed.document().is_empty(), "nothing was cut to fit");
        assert!(ed.take_notice().is_some_and(|n| n.contains("65")));
    }

    #[test]
    fn take_notice_is_empty_after_a_success() {
        // Arrange
        let mut ed = selected_block("1 2");

        // Act
        ctrl_t(&mut ed);

        // Assert
        assert_eq!(ed.take_notice(), None);
    }

    #[test]
    fn grid_from_text_without_one_text_block_does_nothing() {
        // Arrange: nothing selected, a rectangle, and two blocks.
        let mut none = shape_text_editor(vec![block(0.0, 0.0, "1 2")], Tool::Select);
        let mut other = shape_text_editor(vec![rect(0.0, 0.0, 9.0, 9.0)], Tool::Select);
        other.apply(Command::SelectAll);
        let two = vec![block(0.0, 0.0, "1 2"), block(0.0, 90.0, "3 4")];
        let mut both = shape_text_editor(two, Tool::Select);
        both.apply(Command::SelectAll);

        for ed in [&mut none, &mut other, &mut both] {
            let before = ed.clone();

            // Act
            let changed = ctrl_t(ed);

            // Assert
            assert!(!changed);
            assert_eq!(*ed, before);
            assert_eq!(ed.take_notice(), None);
        }
    }

    #[test]
    fn grid_from_text_with_blank_text_does_nothing() {
        // Arrange
        let mut ed = selected_block("  \n ");
        let before = ed.clone();

        // Act
        let changed = ctrl_t(&mut ed);

        // Assert
        assert!(!changed);
        assert_eq!(ed, before);
        assert_eq!(ed.take_notice(), None);
    }

    #[test]
    fn grid_from_clipboard_puts_the_corner_at_the_cursor() {
        // Arrange: a camera that is not the identity.
        let mut ed = shape_text_editor(Vec::new(), Tool::Select);
        ed.view.camera = Camera::new(Vec2::new(100.0, 50.0), 2.0);
        move_to(&mut ed, 300.0, 200.0);
        let world = ed.camera().screen_to_world(Vec2::new(300.0, 200.0));

        // Act
        let changed = paste_grid(&mut ed, "1 2\n3 4");

        // Assert
        assert!(changed);
        let (corner, cols, rows) = grid_layout(shape_at(&ed, 0));
        assert!(corner.approx_eq(world, 1e-3), "{corner:?} vs {world:?}");
        assert_eq!((cols, rows), (2, 2));
    }

    #[test]
    fn grid_from_clipboard_has_the_cells_of_ctrl_t() {
        // Arrange
        let text = "1 22\n\n333";
        let mut from_block = selected_block(text);
        let mut from_paste = shape_text_editor(Vec::new(), Tool::Select);

        // Act
        ctrl_t(&mut from_block);
        paste_grid(&mut from_paste, text);

        // Assert
        let (block_shape, paste_shape) = (shape_at(&from_block, 0), shape_at(&from_paste, 0));
        assert_eq!(cell_strings(block_shape), cell_strings(paste_shape));
        let dims = |shape| {
            let (_, cols, rows) = grid_layout(shape);
            (cols, rows)
        };
        assert_eq!(dims(block_shape), dims(paste_shape));
    }

    #[test]
    fn grid_from_clipboard_uses_the_new_text_size_on_screen() {
        // Arrange: at zoom 2 a new block is half as big in the world.
        let mut ed = shape_text_editor(Vec::new(), Tool::Select);
        ed.view.camera = Camera::new(Vec2::ZERO, 2.0);
        let expected = ed
            .camera()
            .world_len(text::text_size_px(ed.style().width_px));

        // Act
        paste_grid(&mut ed, "1");

        // Assert
        let size = shape_at(&ed, 0).cell_texts()[0].content.size;
        assert!(approx_eq(size, expected, 1e-4), "{size} vs {expected}");
    }

    #[test]
    fn grid_from_clipboard_is_one_undo_step_and_selected() {
        // Arrange: another shape stays below and leaves the selection.
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 9.0, 9.0)], Tool::Select);
        ed.apply(Command::SelectAll);
        let steps = ed.history.undo_len();

        // Act
        paste_grid(&mut ed, "1 2");

        // Assert
        assert_eq!(ed.history.undo_len(), steps + 1);
        assert_eq!(ed.document().len(), 2);
        assert_eq!(ed.selection(), [ids(&ed)[1]]);
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.document().len(), 1);
        assert_eq!(ed.selection(), []);
    }

    #[test]
    fn grid_from_clipboard_only_appends_to_the_document() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 9.0, 9.0)], Tool::Select);
        let base = ed.document_base_revision();

        // Act
        paste_grid(&mut ed, "1 2");

        // Assert
        assert_eq!(ed.document_base_revision(), base);
    }

    #[test]
    fn grid_from_clipboard_in_open_edit_is_ignored() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "ab");

        // Act
        let changed = paste_grid(&mut ed, "1 2");

        // Assert
        assert!(!changed);
        assert_eq!(editing(&ed).as_deref(), Some("ab"));
        assert!(ed.document().is_empty());
    }

    #[test]
    fn grid_from_clipboard_blank_does_nothing() {
        // Arrange
        let mut ed = shape_text_editor(Vec::new(), Tool::Select);
        let before = ed.clone();

        // Act
        let changed = paste_grid(&mut ed, " \n\t ");

        // Assert
        assert!(!changed);
        assert_eq!(ed, before);
        assert_eq!(ed.history.undo_len(), 0);
        assert_eq!(ed.take_notice(), None);
    }

    // ---- T87 graph from an edge list --------------------------------------

    fn ctrl_l(ed: &mut Editor) -> bool {
        key_with(ed, Key::L, CTRL)
    }

    fn count(ed: &Editor, wanted: fn(&Shape) -> bool) -> usize {
        ed.document().shapes().filter(|(_, s)| wanted(s)).count()
    }

    fn is_ellipse(shape: &Shape) -> bool {
        matches!(shape, Shape::Ellipse { .. })
    }

    fn is_line(shape: &Shape) -> bool {
        matches!(shape, Shape::Line { .. })
    }

    fn is_text(shape: &Shape) -> bool {
        matches!(shape, Shape::Text { .. })
    }

    #[test]
    fn graph_from_text_replaces_the_block() {
        // Arrange
        let mut ed = selected_block("1-2");

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert
        assert!(changed);
        assert_eq!(ed.document().len(), 3);
        assert_eq!(count(&ed, is_line), 1);
        assert_eq!(count(&ed, is_ellipse), 2);
        assert_eq!(count(&ed, is_text), 0);
    }

    #[test]
    fn graph_from_text_keeps_the_block_place_and_colour() {
        // Arrange
        let red = ColorId::from_key_digit(2).unwrap_or(ColorId::INK);
        let original = Shape::Text {
            origin: Vec2::new(40.0, 60.0),
            text: "1-2".to_owned(),
            size: 18.0,
            style: Style {
                color: red,
                width: 0.0,
            },
        };
        let mut ed = shape_text_editor(
            vec![
                rect(0.0, 0.0, 10.0, 10.0),
                original,
                rect(0.0, 0.0, 20.0, 20.0),
            ],
            Tool::Select,
        );
        let (bottom, top) = (ids(&ed)[0], ids(&ed)[2]);
        ed.view.selection = vec![ids(&ed)[1]];

        // Act
        ctrl_l(&mut ed);

        // Assert: between the two rectangles, in the block's colour.
        let now = ids(&ed);
        assert_eq!(now.len(), 5);
        assert_eq!((now[0], now[4]), (bottom, top));
        for index in 1..4 {
            let style = shape_at(&ed, index).style();
            assert_eq!(style.color, red);
            assert!(approx_eq(style.width, ed.style().width_px, 1e-4));
        }
    }

    #[test]
    fn graph_from_text_is_one_undo_step() {
        // Arrange
        let mut ed = selected_block("1-2 2-3");
        let original = shape_at(&ed, 0).clone();
        let steps = ed.history.undo_len();
        let revision = ed.document_revision();

        // Act
        ctrl_l(&mut ed);

        // Assert
        assert_eq!(ed.history.undo_len(), steps + 1);
        assert!(ed.document_revision() > revision);
        assert_eq!(ed.document().len(), 5);
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.document().len(), 1);
        assert_eq!(shape_at(&ed, 0), &original);
        assert!(ed.apply(Command::Redo));
        assert_eq!(ed.document().len(), 5);
        assert_eq!(count(&ed, is_text), 0);
    }

    #[test]
    fn graph_from_text_reads_math_names_and_weights() {
        // Arrange
        let mut ed = selected_block("$s$ $a$ $w$\n$a$ $t$");
        let steps = ed.history.undo_len();

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert
        assert!(changed);
        assert_eq!(ed.history.undo_len(), steps + 1);
        assert_eq!(count(&ed, is_ellipse), 3);
        assert_eq!(count(&ed, is_line), 2);
        let weights: Vec<&str> = ed
            .document()
            .shapes()
            .filter_map(|(_, s)| match s {
                Shape::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(weights, ["$w$"]);
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.document().len(), 1);
    }

    #[test]
    fn graph_from_text_reads_weights_after_pairs() {
        // Arrange
        let mut ed = selected_block("1>3 7\n3 - 2 $w$");

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert
        assert!(changed);
        assert_eq!(count(&ed, is_ellipse), 3);
        assert_eq!(count(&ed, |s| matches!(s, Shape::Arrow { .. })), 1);
        assert_eq!(count(&ed, is_line), 1);
        let weights: Vec<&str> = ed
            .document()
            .shapes()
            .filter_map(|(_, s)| match s {
                Shape::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(weights, ["7", "$w$"]);
    }

    #[test]
    fn graph_from_text_reads_a_parent_list() {
        // Arrange
        let mut ed = selected_block("parents:\n4\n1 1 2");
        let original = shape_at(&ed, 0).clone();
        let steps = ed.history.undo_len();

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert: four nodes, three edges, one undo step.
        assert!(changed);
        assert_eq!(count(&ed, is_ellipse), 4);
        assert_eq!(count(&ed, is_line), 3);
        assert_eq!(ed.history.undo_len(), steps + 1);
        assert!(ed.apply(Command::Undo));
        assert_eq!(shape_at(&ed, 0), &original);
    }

    #[test]
    fn graph_from_text_reads_a_directed_list() {
        // Arrange
        let mut ed = selected_block("dgraph:\n3 2\n1 2\n2 3");

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert
        assert!(changed);
        assert_eq!(count(&ed, is_ellipse), 3);
        assert_eq!(count(&ed, |s| matches!(s, Shape::Arrow { .. })), 2);
        assert_eq!(count(&ed, is_line), 0);
    }
    #[test]
    fn graph_from_text_selects_the_result() {
        // Arrange
        let mut ed = selected_block("1-2");

        // Act
        ctrl_l(&mut ed);

        // Assert
        assert_eq!(ed.selection(), ids(&ed));
    }

    #[test]
    fn graph_from_text_cancels_a_gesture() {
        // Arrange: a rectangle drag in progress with the block selected.
        let mut ed = selected_block("1-2");
        ed.apply(Command::SetTool(Tool::Rect));
        down(&mut ed, PointerButton::Left, 400.0, 400.0);
        move_to(&mut ed, 450.0, 450.0);
        assert!(ed.active_gesture().is_some());

        // Act
        ctrl_l(&mut ed);
        up(&mut ed, PointerButton::Left, 450.0, 450.0);

        // Assert
        assert!(ed.active_gesture().is_none());
        assert_eq!(ed.document().len(), 3);
    }

    #[test]
    fn graph_from_text_in_open_edit_only_types() {
        // Arrange: Ctrl+L while a block is open is not a binding.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "1-2");

        // Act
        ctrl_l(&mut ed);

        // Assert
        assert_eq!(editing(&ed).as_deref(), Some("1-2"));
        assert!(ed.document().is_empty());
    }

    #[test]
    fn graph_from_text_shapes_are_ordinary() {
        // Arrange
        let mut ed = selected_block("1-2 2>3");
        ctrl_l(&mut ed);
        let len = ed.document().len();

        // Act / Assert: selection commands treat them like any shape.
        ed.apply(Command::Duplicate);
        assert_eq!(ed.document().len(), 2 * len);
        ed.apply(Command::DeleteSelection);
        assert_eq!(ed.document().len(), len);

        // Act: the Select tool drags one circle by its outline.
        ed.apply(Command::Cancel);
        let Some((id, circle)) = ed
            .document()
            .shapes()
            .find(|(_, s)| is_ellipse(s))
            .map(|(id, s)| (id, s.bounds()))
        else {
            panic!("no circle");
        };
        let grip = ed
            .camera()
            .world_to_screen(Vec2::new(circle.center().x, circle.min.y));
        down(&mut ed, PointerButton::Left, grip.x, grip.y);
        move_to(&mut ed, grip.x + 30.0, grip.y);
        up(&mut ed, PointerButton::Left, grip.x + 30.0, grip.y);

        // Assert
        assert_eq!(ed.selection(), [id]);
        let moved = ed.document().get(id).map(Shape::bounds);
        assert!(moved.is_some_and(|b| b.center().x > circle.center().x + 15.0));
    }

    #[test]
    fn graph_from_text_survives_a_snapshot() {
        // Arrange: node 0 included, a weight, an arrow.
        let mut ed = selected_block("0 1 5\n1>2");
        ctrl_l(&mut ed);

        // Act
        let loaded = Snapshot::parse(&ed.snapshot().to_text());

        // Assert
        match loaded {
            Ok(snapshot) => assert_eq!(Editor::from_snapshot(snapshot), ed),
            Err(err) => panic!("{err}"),
        }
    }

    #[test]
    fn graph_from_text_leaves_the_counter_alone() {
        // Arrange
        let mut ed = selected_block("5-6");
        ed.style.helpers.next_number = 3;

        // Act
        ctrl_l(&mut ed);

        // Assert
        assert_eq!(ed.helpers().next_number, 3);
    }

    #[test]
    fn graph_from_text_bad_text_changes_nothing_and_leaves_a_notice() {
        // Arrange: a drag in progress must survive a refused key.
        let mut ed = selected_block("1-2\nhello world");
        ed.apply(Command::SetTool(Tool::Rect));
        down(&mut ed, PointerButton::Left, 400.0, 400.0);
        move_to(&mut ed, 450.0, 450.0);
        let before = ed.clone();

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert
        assert!(!changed);
        assert_eq!(ed, before);
        let notice = ed.take_notice().unwrap_or_default();
        assert!(notice.contains("line 2"), "{notice}");
        assert!(!notice.contains("hello"), "{notice}");
        assert_eq!(ed.take_notice(), None, "taken once");
    }

    #[test]
    fn graph_from_text_too_many_nodes_changes_nothing_and_leaves_a_notice() {
        // Arrange
        let edges: Vec<String> = (1..=200).map(|i| format!("{i}-{}", i + 1)).collect();
        let mut ed = selected_block(&edges.join("\n"));
        let before = ed.clone();

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert
        assert!(!changed);
        assert_eq!(ed, before);
        let notice = ed.take_notice().unwrap_or_default();
        assert!(notice.contains("201"), "{notice}");
    }

    #[test]
    fn graph_from_text_without_one_text_block_does_nothing() {
        // Arrange: nothing selected, two blocks, a rectangle, blank text.
        let mut none = selected_block("1-2");
        none.view.selection.clear();
        let mut two = shape_text_editor(
            vec![block(0.0, 0.0, "1-2"), block(90.0, 0.0, "3-4")],
            Tool::Select,
        );
        two.apply(Command::SelectAll);
        let mut other = shape_text_editor(vec![rect(0.0, 0.0, 9.0, 9.0)], Tool::Select);
        other.apply(Command::SelectAll);
        let blank = selected_block(" \n ");

        for mut ed in [none, two, other, blank] {
            let before = ed.clone();

            // Act
            let changed = ctrl_l(&mut ed);

            // Assert
            assert!(!changed);
            assert_eq!(ed, before);
            assert_eq!(ed.take_notice(), None);
        }
    }

    #[test]
    fn graph_from_text_only_self_loops_draws_the_nodes_and_their_loops() {
        // Arrange
        let mut ed = selected_block("1-1 2-2");

        // Act
        ctrl_l(&mut ed);

        // Assert
        // The loops are kept since ADR-T121-1: a stroke each.
        assert_eq!(count(&ed, is_ellipse), 2);
        assert_eq!(ed.document().len(), 4);
    }

    // ---- T104 segment tree -------------------------------------------------

    /// The texts inside every circle, in document order.
    fn circle_texts(ed: &Editor) -> Vec<String> {
        ed.document()
            .shapes()
            .filter(|(_, s)| is_ellipse(s) || matches!(s, Shape::Rect { .. }))
            .filter_map(|(_, s)| s.slot_text(TextSlot::Shape).map(|t| t.text.clone()))
            .collect()
    }

    #[test]
    fn segtree_from_text_starts_at_one() {
        // Arrange
        let mut ed = selected_block("segtree: 8");

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert
        assert!(changed);
        assert_eq!(count(&ed, is_ellipse), 0);
        assert_eq!(count(&ed, |s| matches!(s, Shape::Rect { .. })), 30);
        assert_eq!(count(&ed, is_line), 14);
        let texts = circle_texts(&ed);
        assert_eq!(texts.len(), 15);
        assert_eq!(texts[0], "$[1, 8]$");
        assert!(texts.iter().any(|t| t == "$[8, 8]$"));
    }

    #[test]
    fn segtree_from_text_starts_at_zero_after_ctrl_n() {
        // Arrange
        let mut ed = selected_block("segtree:\n8");
        ed.apply(Command::ToggleZeroBased);

        // Act
        let changed = ctrl_l(&mut ed);

        // Assert
        assert!(changed);
        let texts = circle_texts(&ed);
        assert_eq!(texts.len(), 15);
        assert_eq!(texts[0], "$[0, 7]$");
        assert!(texts.iter().any(|t| t == "$[0, 0]$"));
        assert!(!texts.iter().any(|t| t.contains('8')));
    }

    #[test]
    fn segtree_from_text_is_one_undo_step_and_selected() {
        // Arrange
        let mut ed = selected_block("segtree: 4");
        let original = shape_at(&ed, 0).clone();
        let steps = ed.history.undo_len();

        // Act
        ctrl_l(&mut ed);

        // Assert
        assert_eq!(ed.history.undo_len(), steps + 1);
        assert_eq!(ed.document().len(), 2 * 7 + 6);
        assert_eq!(ed.selection(), ids(&ed));
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.document().len(), 1);
        assert_eq!(shape_at(&ed, 0), &original);
    }

    #[test]
    fn segtree_from_text_bad_size_changes_nothing_and_leaves_a_notice() {
        for (text, line) in [
            ("segtree: 101", "line 1"),
            ("segtree: 0", "line 1"),
            ("segtree:\n4\nx", "line 3"),
        ] {
            // Arrange
            let mut ed = selected_block(text);
            let before = ed.clone();

            // Act
            let changed = ctrl_l(&mut ed);

            // Assert
            assert!(!changed);
            assert_eq!(ed, before);
            let notice = ed.take_notice().unwrap_or_default();
            assert!(notice.contains(line), "{notice}");
            assert!(!notice.contains("segtree"), "{notice}");
        }
    }

    // ---- T88 bucket drag across cells --------------------------------------

    /// Editor on the Bucket holding one 4 × 4 grid of 25 px cells, and its id.
    fn bucket_on_grid() -> (Editor, ShapeId) {
        let mut ed = editor_with(vec![grid(0.0, 0.0, 100.0, 100.0, 4, 4)]);
        ed.apply(Command::SetTool(Tool::Bucket));
        let id = ids(&ed)[0];
        (ed, id)
    }

    fn filled_cells(ed: &Editor, id: ShapeId) -> Vec<(u32, u32)> {
        ed.document().get(id).map_or_else(Vec::new, |shape| {
            shape.cell_fills().iter().map(|f| (f.col, f.row)).collect()
        })
    }

    #[test]
    fn bucket_escape_during_drag_restores_the_cells() {
        // Arrange
        let (mut ed, id) = bucket_on_grid();
        down(&mut ed, PointerButton::Left, 10.0, 10.0);
        move_to(&mut ed, 90.0, 10.0);
        assert!(!ed.overlay().is_empty());

        // Act
        let redraw = key(&mut ed, Key::Escape);
        up(&mut ed, PointerButton::Left, 90.0, 10.0);

        // Assert
        assert!(redraw);
        assert!(ed.overlay().is_empty());
        assert_eq!(filled_cells(&ed, id), []);
        assert_eq!(ed.history.undo_len(), 1);
    }

    #[test]
    fn bucket_drag_moves_keep_the_document_revision() {
        // Arrange
        let (mut ed, id) = bucket_on_grid();
        let before = ed.document_revision();
        down(&mut ed, PointerButton::Left, 10.0, 10.0);

        // Act
        let redraw = move_to(&mut ed, 40.0, 10.0);

        // Assert: shown at once, committed on release only.
        assert!(redraw);
        assert_eq!(ed.document_revision(), before);
        up(&mut ed, PointerButton::Left, 40.0, 10.0);
        assert!(ed.document_revision() > before);
        assert_eq!(filled_cells(&ed, id), [(0, 0), (1, 0)]);
    }

    #[test]
    fn bucket_pen_tap_fills_the_pressed_cell_only() {
        // Arrange: the release is in the next cell, within the tap slop.
        let (ed, id) = bucket_on_grid();
        let mut ed = ed.with_tap_slop(16.0);

        // Act
        down(&mut ed, PointerButton::Left, 22.0, 10.0);
        move_to(&mut ed, 28.0, 10.0);
        up(&mut ed, PointerButton::Left, 28.0, 10.0);

        // Assert
        assert_eq!(filled_cells(&ed, id), [(0, 0)]);
        assert_eq!(ed.history.undo_len(), 2);
    }

    #[test]
    fn bucket_drag_survives_a_snapshot_round_trip() {
        // Arrange: a drag that has painted two cells.
        let (mut ed, id) = bucket_on_grid();
        down(&mut ed, PointerButton::Left, 10.0, 10.0);
        move_to(&mut ed, 40.0, 10.0);

        // Act
        let text = ed.snapshot().to_text();
        let mut loaded = match Snapshot::parse(&text) {
            Ok(snapshot) => Editor::from_snapshot(snapshot),
            Err(err) => panic!("{err}\n{text}"),
        };

        // Assert: equal now, and after the drag ends the same way.
        assert_eq!(loaded, ed);
        for editor in [&mut ed, &mut loaded] {
            move_to(editor, 65.0, 10.0);
            up(editor, PointerButton::Left, 65.0, 10.0);
        }
        assert_eq!(loaded, ed);
        assert_eq!(filled_cells(&loaded, id), [(0, 0), (1, 0), (2, 0)]);
    }

    // ---- T280 undo and redo while typing ------------------------------------

    mod text_undo {
        use super::*;

        const CTRL_SHIFT: Modifiers = Modifiers {
            shift: true,
            ctrl: true,
            alt: false,
        };

        fn undo(ed: &mut Editor) -> bool {
            key_with(ed, Key::Z, CTRL)
        }

        /// The open text, its fixed end and its caret.
        fn seen(ed: &Editor) -> (&str, usize, usize) {
            let Some(edit) = ed.text_edit() else {
                panic!("a text is open");
            };
            let caret = edit.caret();
            let fixed = edit.selection().map_or(caret, |range| {
                if range.start == caret {
                    range.end
                } else {
                    range.start
                }
            });
            (edit.text(), fixed, caret)
        }

        /// A block "abc" in the document, one step to undo and one to redo.
        fn with_history() -> Editor {
            let mut ed = text_editor();
            for (y, text) in [(50.0, "abc"), (400.0, "def")] {
                place(&mut ed, 100.0, y, text);
                key(&mut ed, Key::Escape);
            }
            assert!(ed.apply(Command::Undo));
            assert!(ed.can_undo() && ed.can_redo());
            ed
        }

        // AC-1

        #[test]
        fn text_ctrl_z_takes_back_and_ctrl_shift_z_or_y_brings_back() {
            for (name, shapes) in [
                ("block", vec![]),
                ("shape", vec![rect(0.0, 0.0, 200.0, 100.0)]),
                ("cell", vec![grid(0.0, 0.0, 400.0, 200.0, 2, 2)]),
            ] {
                // Arrange: "o" is replaced by "x".
                let hosted = !shapes.is_empty();
                let mut ed = shape_text_editor(shapes, Tool::Text);
                place(&mut ed, 100.0, 50.0, "one two");
                assert_eq!(editing_host(&ed).is_some(), hosted, "{name}");
                key_with(&mut ed, Key::ArrowLeft, SHIFT);
                typed(&mut ed, "x");
                let revision = ed.document_revision();

                // Act / Assert: by each key and by the commands.
                for (key, mods) in [(Key::Z, CTRL_SHIFT), (Key::Y, CTRL)] {
                    assert!(undo(&mut ed), "{name}");
                    assert_eq!(seen(&ed), ("one two", 7, 6), "{name}");
                    assert!(key_with(&mut ed, key, mods), "{name} {key:?}");
                    assert_eq!(seen(&ed), ("one twx", 7, 7), "{name} {key:?}");
                }
                assert!(ed.apply(Command::Undo), "{name}");
                assert_eq!(seen(&ed), ("one two", 7, 6), "{name}");
                assert!(ed.apply(Command::Redo), "{name}");
                assert_eq!(seen(&ed), ("one twx", 7, 7), "{name}");
                assert_eq!(ed.text_walks(), 6, "{name}");

                // Assert: further back, and the document never moved.
                assert!(undo(&mut ed) && undo(&mut ed), "{name}");
                assert_eq!(seen(&ed), ("one ", 4, 4), "{name}");
                assert_eq!(ed.document_revision(), revision, "{name}");
            }
        }

        #[test]
        fn text_undo_needs_the_exact_chord() {
            let alt = |mods| Modifiers { alt: true, ..mods };
            for (pressed, mods) in [
                (Key::Z, NONE),
                (Key::Z, SHIFT),
                (Key::Z, alt(CTRL)),
                (Key::Z, alt(CTRL_SHIFT)),
                (Key::Y, NONE),
                (Key::Y, SHIFT),
                (Key::Y, CTRL_SHIFT),
                (Key::Y, alt(CTRL)),
            ] {
                // Arrange: a step on both sides.
                let mut ed = text_editor();
                place(&mut ed, 100.0, 50.0, "one two");
                undo(&mut ed);

                // Act / Assert
                assert!(!key_with(&mut ed, pressed, mods), "{pressed:?} {mods:?}");
                assert_eq!(seen(&ed), ("one ", 4, 4), "{pressed:?} {mods:?}");
                assert_eq!(ed.text_walks(), 1, "{pressed:?} {mods:?}");
            }
        }

        #[test]
        fn text_undo_ends_a_drag_that_selects() {
            // Arrange
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "hello world");
            down(&mut ed, PointerButton::Left, column_x(100.0, 2.0), 60.0);
            move_to(&mut ed, column_x(100.0, 7.0), 60.0);

            // Act
            assert!(undo(&mut ed));

            // Assert: the rest of the drag does nothing.
            assert_eq!(ed.active_gesture(), None);
            assert!(!move_to(&mut ed, column_x(100.0, 1.0), 60.0));
            up(&mut ed, PointerButton::Left, column_x(100.0, 1.0), 60.0);
            assert_eq!(seen(&ed), ("hello ", 6, 6));

            // Arrange: the same drag with no step to take back.
            key(&mut ed, Key::Escape);
            click(&mut ed, column_x(100.0, 1.0), 60.0);
            down(&mut ed, PointerButton::Left, column_x(100.0, 2.0), 60.0);
            move_to(&mut ed, column_x(100.0, 4.0), 60.0);

            // Act / Assert: the drag goes on.
            assert!(!undo(&mut ed));
            assert!(ed.active_gesture().is_some());
            assert!(move_to(&mut ed, column_x(100.0, 5.0), 60.0));
            assert_eq!((seen(&ed).1, seen(&ed).2), (2, 5));
        }

        #[test]
        fn text_steps_are_not_written_in_a_snapshot() {
            // Arrange: a step on both sides.
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "one two");
            undo(&mut ed);
            assert!(ed.can_undo() && ed.can_redo());
            let text = ed.snapshot().to_text();

            // Act
            let mut loaded = match Snapshot::parse(&text) {
                Ok(snapshot) => Editor::from_snapshot(snapshot),
                Err(err) => panic!("{err}\n{text}"),
            };

            // Assert
            assert_eq!(loaded, ed);
            assert_eq!(loaded.snapshot().to_text(), text);
            assert!(!loaded.can_undo() && !loaded.can_redo());
            assert!(!undo(&mut loaded));
            assert_eq!(seen(&loaded), ("one ", 4, 4));
        }

        // AC-2

        #[test]
        fn text_cut_is_one_step() {
            // Arrange
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "one two");
            key_with(&mut ed, Key::ArrowLeft, CTRL_SHIFT);
            assert!(key_with(&mut ed, Key::X, CTRL));
            assert_eq!(seen(&ed), ("one ", 4, 4));
            ed.take_effects();

            // Act / Assert: the clipboard is left alone.
            assert!(undo(&mut ed));
            assert_eq!(seen(&ed), ("one two", 7, 4));
            assert_eq!(ed.take_effects(), []);
        }

        // AC-3

        #[test]
        fn text_undo_without_a_step_keeps_the_text_open() {
            // Arrange: an empty block over a document with a history.
            let mut ed = with_history();
            click(&mut ed, 400.0, 300.0);
            let revision = ed.document_revision();

            // Act
            for (key, mods) in [(Key::Z, CTRL), (Key::Z, CTRL_SHIFT), (Key::Y, CTRL)] {
                assert!(!key_with(&mut ed, key, mods), "{key:?} {mods:?}");
            }
            for command in [Command::Undo, Command::Redo] {
                assert!(!ed.apply(command), "{command:?}");
            }

            // Assert
            assert_eq!(seen(&ed), ("", 0, 0));
            assert_eq!(ed.text_walks(), 0);
            assert_eq!(texts(&ed), ["abc"]);
            assert_eq!(ed.document_revision(), revision);
            assert_eq!(ed.history.undo_len(), 1);
        }

        #[test]
        fn can_undo_and_can_redo_answer_for_the_open_text() {
            let can = |ed: &Editor| (ed.can_undo(), ed.can_redo());
            let mut ed = with_history();

            click(&mut ed, 400.0, 300.0);
            assert_eq!(can(&ed), (false, false), "nothing typed");
            typed(&mut ed, "a");
            assert_eq!(can(&ed), (true, false), "typed");
            undo(&mut ed);
            assert_eq!(can(&ed), (false, true), "taken back");
            key(&mut ed, Key::Escape);
            assert_eq!(can(&ed), (true, true), "the document again");
        }

        #[test]
        fn text_steps_start_empty_in_the_next_cell() {
            // Arrange
            let grid = grid(0.0, 0.0, 400.0, 200.0, 2, 2);
            let mut ed = shape_text_editor(vec![grid], Tool::Text);
            place(&mut ed, 100.0, 50.0, "ab");

            // Act / Assert: the next cell, then the first one again.
            key(&mut ed, Key::Tab);
            assert!(!ed.can_undo() && !undo(&mut ed));
            assert_eq!(seen(&ed), ("", 0, 0));
            key_with(&mut ed, Key::Tab, SHIFT);
            assert!(!ed.can_undo() && !undo(&mut ed));
            assert_eq!(seen(&ed).0, "ab");
        }

        // AC-4

        #[test]
        fn text_finished_after_undo_is_one_document_step() {
            // Arrange
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "ab");
            paste_text(&mut ed, "cd");
            undo(&mut ed);

            // Act
            key(&mut ed, Key::Escape);

            // Assert
            assert_eq!(texts(&ed), ["ab"]);
            assert_eq!(ed.history.undo_len(), 1);
            assert!(undo(&mut ed) && ed.document().is_empty());
            assert!(ed.apply(Command::Redo));
            assert_eq!(texts(&ed), ["ab"]);
        }

        #[test]
        fn text_taken_back_to_its_start_leaves_no_document_step() {
            // A new block.
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "abc");
            assert!(undo(&mut ed));
            key(&mut ed, Key::Escape);
            assert!(ed.document().is_empty());
            assert_eq!(ed.history.undo_len(), 0);

            // A block opened again, typed in and resized.
            place(&mut ed, 100.0, 50.0, "abc");
            key(&mut ed, Key::Escape);
            let revision = ed.document_revision();
            click(&mut ed, 105.0, 60.0);
            typed(&mut ed, "XYZ");
            assert!(key_with(&mut ed, Key::BracketRight, CTRL));
            assert!(undo(&mut ed) && undo(&mut ed));
            key(&mut ed, Key::Escape);
            assert_eq!(texts(&ed), ["abc"]);
            assert_eq!(ed.document_revision(), revision);
            assert_eq!(ed.history.undo_len(), 1);
        }
    }

    // ---- T278 select text in a block ----------------------------------------

    mod text_selection {
        use std::ops::Range;

        use proptest::prelude::*;

        use super::*;
        use crate::machine::ClipboardOp;

        const CTRL_SHIFT: Modifiers = Modifiers {
            shift: true,
            ctrl: true,
            alt: false,
        };

        /// The selected bytes of the open text.
        fn selected(ed: &Editor) -> Option<Range<usize>> {
            ed.text_edit().and_then(TextEdit::selection)
        }

        fn caret(ed: &Editor) -> Option<usize> {
            ed.text_edit().map(TextEdit::caret)
        }

        /// An open block "hello world" at (100, 50), the caret at its end.
        fn hello() -> Editor {
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "hello world");
            ed
        }

        /// An open block "one two", line break, "six": 11 bytes.
        fn two_lines() -> Editor {
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "one two");
            key(&mut ed, Key::Enter);
            typed(&mut ed, "six");
            ed
        }

        fn press_col(ed: &mut Editor, col: f32) -> bool {
            down(ed, PointerButton::Left, column_x(100.0, col), 60.0)
        }

        fn move_col(ed: &mut Editor, col: f32) -> bool {
            move_to(ed, column_x(100.0, col), 60.0)
        }

        fn release_col(ed: &mut Editor, col: f32) -> bool {
            up(ed, PointerButton::Left, column_x(100.0, col), 60.0)
        }

        /// Drags over columns 1 to 4 of the open one-line text of `cols`
        /// characters, wherever it is shown.
        fn drag_one_to_four(ed: &mut Editor, cols: f32) {
            let Some(b) = ed.text_edit().map(TextEdit::bounds) else {
                panic!("a text is open");
            };
            let cell = (b.max.x - b.min.x) / cols;
            let y = b.center().y;
            down(ed, PointerButton::Left, b.min.x + cell, y);
            move_to(ed, b.min.x + 4.0 * cell, y);
            up(ed, PointerButton::Left, b.min.x + 4.0 * cell, y);
        }

        /// The line of the `text` record of a snapshot.
        fn text_record(ed: &Editor) -> String {
            let text = ed.snapshot().to_text();
            match text.lines().find(|line| line.starts_with("text ")) {
                Some(line) => line.to_owned(),
                None => panic!("no text record\n{text}"),
            }
        }

        fn reload(ed: &Editor) -> Editor {
            let text = ed.snapshot().to_text();
            match Snapshot::parse(&text) {
                Ok(snapshot) => Editor::from_snapshot(snapshot),
                Err(err) => panic!("{err}\n{text}"),
            }
        }

        // AC-1

        #[test]
        fn text_shift_keys_extend_the_selection() {
            let mut ed = two_lines();

            assert!(key_with(&mut ed, Key::ArrowLeft, SHIFT));
            assert_eq!(selected(&ed), Some(10..11));
            assert!(key_with(&mut ed, Key::Home, SHIFT));
            assert_eq!(selected(&ed), Some(8..11));
            assert!(key_with(&mut ed, Key::ArrowUp, SHIFT));
            assert_eq!(selected(&ed), Some(0..11));
            assert!(key_with(&mut ed, Key::End, SHIFT));
            assert_eq!(selected(&ed), Some(7..11));
            assert!(key_with(&mut ed, Key::ArrowRight, SHIFT));
            assert_eq!(selected(&ed), Some(8..11));
            assert!(key_with(&mut ed, Key::ArrowUp, SHIFT));
            assert!(key_with(&mut ed, Key::ArrowDown, SHIFT));
            assert_eq!(selected(&ed), Some(8..11));

            // Without `Shift` the arrow goes to the end of the selection.
            assert!(key(&mut ed, Key::ArrowRight));
            assert_eq!((selected(&ed), caret(&ed)), (None, Some(11)));
        }

        #[test]
        fn text_ctrl_a_selects_the_text_not_the_shapes() {
            // Arrange: another shape on the page.
            let mut ed = shape_text_editor(vec![rect(500.0, 400.0, 50.0, 50.0)], Tool::Text);
            place(&mut ed, 100.0, 50.0, "abc");

            // Act / Assert: only the plain chord selects.
            assert!(!key_with(&mut ed, Key::A, CTRL_SHIFT));
            assert_eq!(selected(&ed), None);
            assert!(key_with(&mut ed, Key::A, CTRL));
            assert_eq!((selected(&ed), caret(&ed)), (Some(0..3), Some(3)));
            assert_eq!(ed.selection(), []);
        }

        // AC-2

        #[test]
        fn text_ctrl_keys_move_by_word_and_to_the_ends() {
            let mut ed = two_lines();

            for (pressed, want) in [
                (Key::ArrowLeft, 8),
                (Key::ArrowLeft, 4),
                (Key::ArrowRight, 7),
                (Key::ArrowRight, 11),
                (Key::Home, 0),
                (Key::ArrowRight, 3),
                (Key::End, 11),
            ] {
                assert!(key_with(&mut ed, pressed, CTRL), "{pressed:?} to {want}");
                assert_eq!(caret(&ed), Some(want), "{pressed:?}");
                assert_eq!(selected(&ed), None, "{pressed:?}");
            }
        }

        #[test]
        fn text_ctrl_shift_keys_extend_by_word_and_to_the_ends() {
            let mut ed = two_lines();

            for (pressed, want) in [
                (Key::ArrowLeft, Some(8..11)),
                (Key::ArrowLeft, Some(4..11)),
                (Key::ArrowRight, Some(7..11)),
                (Key::Home, Some(0..11)),
                (Key::End, None),
            ] {
                assert!(key_with(&mut ed, pressed, CTRL_SHIFT), "{pressed:?}");
                assert_eq!(selected(&ed), want, "{pressed:?}");
            }
        }

        // AC-3

        #[test]
        fn text_drag_selects_with_the_text_and_select_tools() {
            // Arrange: the Text tool on a block.
            let mut ed = hello();

            // Act / Assert
            assert!(press_col(&mut ed, 2.0));
            assert_eq!(ed.active_gesture(), Some(ActiveGesture::Tool(Tool::Text)));
            assert_eq!((selected(&ed), caret(&ed)), (None, Some(2)));
            assert!(move_col(&mut ed, 7.0));
            assert_eq!((selected(&ed), caret(&ed)), (Some(2..7), Some(7)));
            assert!(move_col(&mut ed, 1.0));
            assert_eq!((selected(&ed), caret(&ed)), (Some(1..2), Some(1)));
            assert!(release_col(&mut ed, 5.0));
            assert_eq!(selected(&ed), Some(2..5));
            assert_eq!(ed.active_gesture(), None);

            // The Select tool on the open text of a selected shape.
            let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Select);
            click(&mut ed, 0.0, 50.0);
            click(&mut ed, 100.0, 50.0);
            typed(&mut ed, "abcdef");
            drag_one_to_four(&mut ed, 6.0);
            assert_eq!(selected(&ed), Some(1..4));
            assert_eq!(ed.tool(), Tool::Select);
        }

        #[test]
        fn text_shift_click_extends_and_a_click_clears() {
            // Arrange: the caret is at the end, 11.
            let mut ed = hello();

            for (col, want) in [(5.0, 5..11), (8.0, 8..11)] {
                // Act
                let changed = ed.handle(InputEvent::PointerDown {
                    pos: Vec2::new(column_x(100.0, col), 60.0),
                    button: PointerButton::Left,
                    mods: SHIFT,
                });
                release_col(&mut ed, col);

                // Assert
                assert!(changed);
                assert_eq!(selected(&ed), Some(want));
            }

            press_col(&mut ed, 3.0);
            release_col(&mut ed, 3.0);
            assert_eq!((selected(&ed), caret(&ed)), (None, Some(3)));
        }

        #[test]
        fn text_drag_out_of_the_block_goes_on_selecting() {
            // Arrange
            let mut ed = hello();
            press_col(&mut ed, 4.0);

            // Act / Assert: above and to the left, then below and right.
            assert!(move_to(&mut ed, 5.0, 5.0));
            assert_eq!(selected(&ed), Some(0..4));
            assert!(move_to(&mut ed, 700.0, 500.0));
            assert_eq!(selected(&ed), Some(4..11));
            up(&mut ed, PointerButton::Left, 700.0, 500.0);
            assert_eq!(selected(&ed), Some(4..11));
            assert_eq!(editing(&ed).as_deref(), Some("hello world"));
            assert!(ed.document().is_empty(), "nothing was committed");
        }

        #[test]
        fn text_closed_during_a_drag_ends_the_drag() {
            // Arrange
            let mut ed = hello();
            press_col(&mut ed, 2.0);
            move_col(&mut ed, 7.0);

            // Act
            key(&mut ed, Key::Escape);

            // Assert: the rest of the drag does nothing.
            assert_eq!(ed.active_gesture(), None);
            assert!(!move_to(&mut ed, 300.0, 300.0));
            up(&mut ed, PointerButton::Left, 300.0, 300.0);
            assert_eq!(editing(&ed), None);
            assert_eq!(texts(&ed).len(), 1);
        }

        #[test]
        fn text_cancelled_drag_keeps_the_text_and_selection() {
            // Arrange
            let mut ed = hello();
            press_col(&mut ed, 2.0);
            move_col(&mut ed, 7.0);

            // Act: what a second finger does.
            let changed = ed.apply(Command::Cancel);

            // Assert
            assert!(changed);
            assert_eq!(ed.active_gesture(), None);
            assert!(!move_col(&mut ed, 9.0));
            assert_eq!(selected(&ed), Some(2..7));
            assert_eq!(editing(&ed).as_deref(), Some("hello world"));
        }

        #[test]
        fn text_drag_selects_in_a_shape_and_a_cell() {
            for shape in [
                rect(0.0, 0.0, 200.0, 100.0),
                grid(0.0, 0.0, 400.0, 200.0, 2, 2),
            ] {
                // Arrange
                let mut ed = shape_text_editor(vec![shape], Tool::Text);
                place(&mut ed, 100.0, 50.0, "abcdef");
                assert!(editing_host(&ed).is_some());

                // Act
                drag_one_to_four(&mut ed, 6.0);

                // Assert: the band ends at the caret, as it is shown.
                assert_eq!((selected(&ed), caret(&ed)), (Some(1..4), Some(4)));
                let Some(edit) = ed.text_edit() else {
                    panic!("the text stays open");
                };
                let bands = edit.selection_bands();
                let [top, bottom] = edit.caret_line();
                assert_eq!(bands.len(), 1);
                assert!(approx_eq(bands[0].max.x, top.x, 1e-3), "{bands:?}");
                assert!(approx_eq(bands[0].min.y, top.y, 1e-3), "{bands:?}");
                assert!(approx_eq(bands[0].max.y, bottom.y, 1e-3), "{bands:?}");
            }
        }

        // AC-4

        #[test]
        fn text_keys_replace_and_remove_the_selection() {
            type Act = fn(&mut Editor) -> bool;
            let cases: [(&str, Act, &str, usize); 6] = [
                (
                    "char",
                    |ed| {
                        ed.handle(InputEvent::Char {
                            ch: 'X',
                            mods: NONE,
                        })
                    },
                    "heXworld",
                    3,
                ),
                ("enter", |ed| key(ed, Key::Enter), "he\nworld", 3),
                ("tab", |ed| key(ed, Key::Tab), "he    world", 6),
                (
                    "paste",
                    |ed| ed.handle(InputEvent::Paste("y y".to_owned())),
                    "hey yworld",
                    5,
                ),
                ("backspace", |ed| key(ed, Key::Backspace), "heworld", 2),
                ("delete", |ed| key(ed, Key::Delete), "heworld", 2),
            ];
            for (name, act, want, at) in cases {
                // Arrange: "llo " is selected.
                let mut ed = hello();
                press_col(&mut ed, 2.0);
                release_col(&mut ed, 6.0);

                // Act / Assert
                assert!(act(&mut ed), "{name}");
                assert_eq!(editing(&ed).as_deref(), Some(want), "{name}");
                assert_eq!((selected(&ed), caret(&ed)), (None, Some(at)), "{name}");
            }
        }

        #[test]
        fn text_ctrl_backspace_and_delete_remove_a_word() {
            let mut ed = hello();

            assert!(key_with(&mut ed, Key::Backspace, CTRL));
            assert_eq!(editing(&ed).as_deref(), Some("hello "));
            key_with(&mut ed, Key::Home, CTRL);
            assert!(key_with(&mut ed, Key::Delete, CTRL));
            assert_eq!(editing(&ed).as_deref(), Some(" "));
            assert_eq!(caret(&ed), Some(0));
        }

        #[test]
        fn text_tab_and_enter_in_a_cell_ignore_the_selection() {
            // Arrange: 4 × 4 cells of 50.
            let mut ed = shape_text_editor(vec![grid(0.0, 0.0, 200.0, 200.0, 4, 4)], Tool::Text);
            place(&mut ed, 60.0, 110.0, "ab");
            key_with(&mut ed, Key::A, CTRL);

            // Act / Assert
            assert!(key(&mut ed, Key::Tab));
            assert_eq!(editing_host(&ed).map(|h| h.1), Some(cell(2, 2)));
            assert_eq!(slot_text(&ed, 0, cell(1, 2)).as_deref(), Some("ab"));
            typed(&mut ed, "cd");
            key_with(&mut ed, Key::A, CTRL);
            assert!(key(&mut ed, Key::Enter));
            assert_eq!(editing_host(&ed).map(|h| h.1), Some(cell(2, 3)));
            assert_eq!(slot_text(&ed, 0, cell(2, 2)).as_deref(), Some("cd"));
            assert_eq!(selected(&ed), None);
        }

        // AC-5

        #[test]
        fn text_selection_without_a_change_asks_for_no_redraw() {
            let mut ed = hello();
            press_col(&mut ed, 2.0);
            assert!(move_col(&mut ed, 7.0));
            assert!(!move_col(&mut ed, 7.0), "same column");
            assert!(release_col(&mut ed, 7.0), "the outline comes back");
            assert!(!move_col(&mut ed, 9.0), "a hover");

            assert!(key_with(&mut ed, Key::A, CTRL));
            assert!(!key_with(&mut ed, Key::A, CTRL), "all selected already");
            assert!(!key_with(&mut ed, Key::ArrowRight, SHIFT), "at the end");
        }

        // T279 AC-1

        /// The effect that puts `text` on the system clipboard.
        fn write(text: &str) -> Effect {
            Effect::Clipboard(ClipboardOp::Write(text.to_owned()))
        }

        #[test]
        fn text_ctrl_c_and_x_write_the_selection_to_the_clipboard() {
            for (name, shapes) in [
                ("block", vec![]),
                ("shape", vec![rect(0.0, 0.0, 200.0, 100.0)]),
                ("cell", vec![grid(0.0, 0.0, 400.0, 200.0, 2, 2)]),
            ] {
                // Arrange: " é" is selected.
                let hosted = !shapes.is_empty();
                let mut ed = shape_text_editor(shapes, Tool::Text);
                place(&mut ed, 100.0, 50.0, "açb é");
                assert_eq!(editing_host(&ed).is_some(), hosted, "{name}");
                key_with(&mut ed, Key::ArrowLeft, SHIFT);
                key_with(&mut ed, Key::ArrowLeft, SHIFT);
                ed.take_effects();

                // Act / Assert: a copy changes nothing on the screen.
                assert!(!key_with(&mut ed, Key::C, CTRL), "{name}");
                assert_eq!(ed.take_effects(), [write(" é")], "{name}");
                assert_eq!(editing(&ed).as_deref(), Some("açb é"), "{name}");
                assert_eq!((selected(&ed), caret(&ed)), (Some(4..7), Some(4)));

                // Act / Assert: a cut removes the text.
                assert!(key_with(&mut ed, Key::X, CTRL), "{name}");
                assert_eq!(ed.take_effects(), [write(" é")], "{name}");
                assert_eq!(editing(&ed).as_deref(), Some("açb"), "{name}");
                assert_eq!((selected(&ed), caret(&ed)), (None, Some(4)), "{name}");
            }

            // A line break is part of the text.
            let mut ed = two_lines();
            key_with(&mut ed, Key::A, CTRL);
            assert!(key_with(&mut ed, Key::X, CTRL));
            assert_eq!(ed.take_effects(), [write("one two\nsix")]);
            assert_eq!(editing(&ed).as_deref(), Some(""));
        }

        #[test]
        fn text_ctrl_c_and_x_without_a_selection_do_nothing() {
            // Arrange: the open text belongs to a selected shape.
            let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], Tool::Select);
            click(&mut ed, 0.0, 50.0);
            click(&mut ed, 100.0, 50.0);
            typed(&mut ed, "abc");
            assert_eq!(ed.selection().len(), 1);
            ed.take_effects();

            for pressed in [Key::C, Key::X] {
                // Act / Assert
                assert!(!key_with(&mut ed, pressed, CTRL), "{pressed:?}");
                assert_eq!(ed.take_effects(), [], "{pressed:?}");
                assert_eq!(editing(&ed).as_deref(), Some("abc"), "{pressed:?}");
                assert_eq!(caret(&ed), Some(3), "{pressed:?}");
                assert!(!ed.has_copied(), "{pressed:?}");
                assert_eq!(ed.document().len(), 1, "{pressed:?}");
            }
        }

        #[test]
        fn text_ctrl_c_and_x_leave_the_shapes_and_their_copy() {
            // Arrange: a copied rectangle, and an open block beside it.
            let mut ed = shape_text_editor(vec![rect(500.0, 400.0, 50.0, 50.0)], Tool::Select);
            ed.apply(Command::SelectAll);
            ed.apply(Command::Copy);
            ed.apply(Command::SetTool(Tool::Text));
            place(&mut ed, 100.0, 50.0, "abc");
            key_with(&mut ed, Key::A, CTRL);
            ed.take_effects();

            // Act
            key_with(&mut ed, Key::C, CTRL);
            key_with(&mut ed, Key::X, CTRL);

            // Assert: two texts, and no `Effect::Copied`.
            assert_eq!(ed.take_effects(), [write("abc"), write("abc")]);
            assert_eq!(ed.document().len(), 1);
            key(&mut ed, Key::Escape);
            assert_eq!(ed.document().len(), 1, "the blank block is dropped");
            ed.apply(Command::Paste);
            assert_eq!(ed.document().len(), 2, "the rectangle is still copied");
            assert_eq!(texts(&ed), Vec::<String>::new());
        }

        #[test]
        fn text_copy_needs_exactly_ctrl() {
            let ctrl_alt = Modifiers { alt: true, ..CTRL };
            for pressed in [Key::C, Key::X] {
                for mods in [NONE, SHIFT, CTRL_SHIFT, ctrl_alt] {
                    // Arrange
                    let mut ed = hello();
                    key_with(&mut ed, Key::A, CTRL);
                    ed.take_effects();

                    // Act / Assert
                    assert!(!key_with(&mut ed, pressed, mods), "{pressed:?} {mods:?}");
                    assert_eq!(ed.take_effects(), [], "{pressed:?} {mods:?}");
                    assert_eq!(editing(&ed).as_deref(), Some("hello world"));
                    assert_eq!(selected(&ed), Some(0..11), "{pressed:?} {mods:?}");
                }
            }
        }

        // AC-6

        fn arb_mods() -> impl Strategy<Value = Modifiers> {
            (any::<bool>(), any::<bool>()).prop_map(|(shift, ctrl)| Modifiers {
                shift,
                ctrl,
                alt: false,
            })
        }

        fn arb_input() -> impl Strategy<Value = InputEvent> {
            let keys = prop::sample::select(vec![
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Home,
                Key::End,
                Key::Backspace,
                Key::Delete,
                Key::Enter,
                Key::Tab,
                Key::A,
                Key::Y,
                Key::Z,
            ]);
            let chars = prop::sample::select(vec!['a', ' ', 'β', '∑', '𝔸']);
            let pos = || (60.0f32..400.0, 30.0f32..200.0).prop_map(|(x, y)| Vec2::new(x, y));
            let button = PointerButton::Left;
            prop_oneof![
                4 => (keys, arb_mods()).prop_map(|(key, mods)| InputEvent::KeyDown { key, mods }),
                3 => chars.prop_map(|ch| InputEvent::Char { ch, mods: NONE }),
                1 => Just(InputEvent::Paste("é\r\n\tz".to_owned())),
                1 => (pos(), arb_mods())
                    .prop_map(move |(pos, mods)| InputEvent::PointerDown { pos, button, mods }),
                2 => pos().prop_map(|pos| InputEvent::PointerMove { pos, mods: NONE }),
                1 => pos().prop_map(move |pos| InputEvent::PointerUp { pos, button, mods: NONE }),
            ]
        }

        proptest! {
            #[test]
            fn text_random_input_keeps_the_selection_in_the_text(
                events in prop::collection::vec(arb_input(), 0..60),
            ) {
                // Arrange
                let mut ed = text_editor();
                place(&mut ed, 100.0, 50.0, "aβ ∑c");

                for event in events {
                    // Act
                    ed.handle(event);

                    // Assert: `get` is `None` off a boundary or the text.
                    if let Some(edit) = ed.text_edit() {
                        prop_assert!(edit.text().is_char_boundary(edit.caret()));
                        if let Some(range) = edit.selection() {
                            prop_assert!(range.start < range.end);
                            prop_assert!(edit.caret() == range.start || edit.caret() == range.end);
                            prop_assert!(edit.text().get(range).is_some());
                        }
                    }
                }
            }
        }

        // AC-7

        #[test]
        fn snapshot_round_trips_a_text_selection_and_its_drag() {
            // Arrange: a press that has not moved, then a drag.
            let mut ed = hello();
            press_col(&mut ed, 7.0);
            assert_eq!(reload(&ed), ed);
            move_col(&mut ed, 2.0);

            // Act
            let mut loaded = reload(&ed);

            // Assert: equal now, and after the drag ends the same way.
            assert!(ed.snapshot().to_text().contains("select-text "));
            assert_eq!(loaded, ed);
            assert_eq!((selected(&loaded), caret(&loaded)), (Some(2..7), Some(2)));
            for editor in [&mut ed, &mut loaded] {
                move_col(editor, 4.0);
                release_col(editor, 9.0);
            }
            assert_eq!(loaded, ed);
            assert_eq!(selected(&loaded), Some(7..9));
        }

        #[test]
        fn snapshot_without_a_text_selection_has_the_old_record() {
            // Arrange
            let mut ed = hello();
            let before = text_record(&ed);

            // Act: select, and give the selection up.
            key_with(&mut ed, Key::ArrowLeft, SHIFT);
            let with = text_record(&ed);
            key_with(&mut ed, Key::ArrowRight, SHIFT);

            // Assert: it ends `<caret> <resized>`; a selection adds a token.
            assert_eq!(before.rsplit(' ').nth(1), Some("11"));
            assert_eq!(text_record(&ed), before);
            assert_eq!(with.split(' ').count(), before.split(' ').count() + 1);
            assert_eq!(with.rsplit(' ').next(), Some("11"));
            assert_eq!(selected(&reload(&ed)), None);
        }

        #[test]
        fn snapshot_with_a_bad_selection_end_is_refused() {
            // Arrange: "aβ", the caret at 1 and the fixed end at 3.
            let mut ed = text_editor();
            place(&mut ed, 100.0, 50.0, "aβ");
            key_with(&mut ed, Key::ArrowLeft, SHIFT);
            let line = text_record(&ed);
            let Some((head, "3")) = line.rsplit_once(' ') else {
                panic!("the record ends with the fixed end: {line}");
            };

            for bad in [2, 99] {
                // Act
                let text = ed.snapshot().to_text();
                let result = Snapshot::parse(&text.replace(&line, &format!("{head} {bad}")));

                // Assert
                let err = result.err().unwrap_or_else(|| panic!("{bad} accepted"));
                assert!(err.message.contains("character boundary"), "{err}");
            }
        }

        // ---- T281 select words and lines by clicks -------------------------

        /// Presses as the `count`-th click of a row at column `col`, first line.
        fn press_nth(ed: &mut Editor, count: u8, col: f32) -> bool {
            ed.set_clicks(count);
            press_col(ed, col)
        }

        fn click_nth(ed: &mut Editor, count: u8, col: f32) {
            press_nth(ed, count, col);
            release_col(ed, col);
        }

        /// The line of the `select-text` gesture of a snapshot.
        fn gesture_record(ed: &Editor) -> String {
            let text = ed.snapshot().to_text();
            match text.lines().find(|line| line.contains("select-text ")) {
                Some(line) => line.to_owned(),
                None => panic!("no drag that selects\n{text}"),
            }
        }

        #[test]
        fn text_clicks_select_a_word_then_a_line() {
            let mut ed = hello();
            for (count, want, at) in [
                (1, None, 3),
                (2, Some(0..5), 5),
                (3, Some(0..11), 11),
                (1, None, 3),
            ] {
                assert!(press_nth(&mut ed, count, 2.75), "{count}");
                assert_eq!((selected(&ed), caret(&ed)), (want, Some(at)), "{count}");
                release_col(&mut ed, 2.75);
            }

            // Only the line under the pointer.
            let mut ed = two_lines();
            click_nth(&mut ed, 3, 2.75);
            assert_eq!(selected(&ed), Some(0..7));
            ed.set_clicks(3);
            click(&mut ed, column_x(100.0, 0.75), 82.0);
            assert_eq!(selected(&ed), Some(8..11));
        }

        #[test]
        fn text_click_count_is_for_one_press() {
            let mut ed = hello();
            click_nth(&mut ed, 2, 2.75);
            press_col(&mut ed, 2.75);
            release_col(&mut ed, 2.75);
            assert_eq!((selected(&ed), caret(&ed)), (None, Some(3)));

            // A press of another button takes it too.
            ed.set_clicks(2);
            down(&mut ed, PointerButton::Middle, 300.0, 300.0);
            up(&mut ed, PointerButton::Middle, 300.0, 300.0);
            press_col(&mut ed, 2.75);
            assert_eq!((selected(&ed), caret(&ed)), (None, Some(3)));
        }

        // T282 AC-1

        /// `hello()` with columns 2 to 7 selected by a drag.
        fn two_to_seven() -> Editor {
            let mut ed = hello();
            press_col(&mut ed, 2.0);
            move_col(&mut ed, 7.0);
            release_col(&mut ed, 7.0);
            assert_eq!((selected(&ed), caret(&ed)), (Some(2..7), Some(7)));
            ed
        }

        #[test]
        fn text_grab_end_drags_that_end_and_crosses_the_other() {
            // Arrange: a count that waits for its press.
            let mut ed = two_to_seven();
            ed.set_clicks(2);

            // Act / Assert: the start, then past the end.
            assert!(ed.grab_text_end(TextEnd::Start));
            assert_eq!((selected(&ed), caret(&ed)), (Some(2..7), Some(2)));
            assert!(move_col(&mut ed, 4.0));
            assert_eq!(selected(&ed), Some(4..7));
            assert!(move_col(&mut ed, 9.0));
            assert_eq!((selected(&ed), caret(&ed)), (Some(7..9), Some(9)));
            release_col(&mut ed, 9.0);
            assert_eq!(selected(&ed), Some(7..9));

            // The end, then onto the start: nothing is selected.
            assert!(ed.grab_text_end(TextEnd::End));
            assert!(move_col(&mut ed, 10.0));
            assert_eq!(selected(&ed), Some(7..10));
            assert!(move_col(&mut ed, 7.0));
            release_col(&mut ed, 7.0);
            assert_eq!((selected(&ed), caret(&ed)), (None, Some(7)));

            // The grab took the count.
            press_col(&mut ed, 2.75);
            release_col(&mut ed, 2.75);
            assert_eq!((selected(&ed), caret(&ed)), (None, Some(3)));

            // A grab without a move keeps the selection.
            let mut ed = two_to_seven();
            assert!(ed.grab_text_end(TextEnd::Start));
            release_col(&mut ed, 2.0);
            assert_eq!(selected(&ed), Some(2..7));
        }

        #[test]
        fn text_grab_end_needs_a_selection_and_no_gesture() {
            // Arrange: no text, nothing selected, a drag in progress, and the
            // palette and the sheet over the selected text.
            let mut dragging = two_to_seven();
            press_col(&mut dragging, 1.0);
            move_col(&mut dragging, 5.0);
            assert_eq!(selected(&dragging), Some(1..5));
            let mut palette = two_to_seven();
            assert!(palette.open_palette());
            let mut sheet = two_to_seven();
            assert!(sheet.open_sheet());

            for (name, mut ed) in [
                ("no text", text_editor()),
                ("no selection", hello()),
                ("dragging", dragging),
                ("palette", palette),
                ("sheet", sheet),
            ] {
                let before = ed.snapshot().to_text();
                for end in [TextEnd::Start, TextEnd::End] {
                    // Act / Assert
                    assert!(!ed.grab_text_end(end), "{name}");
                    assert_eq!(ed.snapshot().to_text(), before, "{name}");
                }
            }
        }

        #[test]
        fn text_shift_click_ignores_the_count() {
            for count in [2, 3] {
                // Arrange: the caret is at the end, 11.
                let mut ed = hello();
                ed.set_clicks(count);

                // Act
                ed.handle(InputEvent::PointerDown {
                    pos: Vec2::new(column_x(100.0, 5.0), 60.0),
                    button: PointerButton::Left,
                    mods: SHIFT,
                });

                // Assert: the drag goes on by characters.
                assert_eq!(selected(&ed), Some(5..11), "{count}");
                move_col(&mut ed, 7.0);
                assert_eq!(selected(&ed), Some(7..11), "{count}");
            }
        }

        #[test]
        fn text_double_click_drag_extends_by_words() {
            // Arrange: "world" is selected.
            let mut ed = hello();
            press_nth(&mut ed, 2, 7.5);

            // Act / Assert
            for (col, want, at) in [(5.5, 5..11, 5), (1.5, 0..11, 0), (8.5, 6..11, 11)] {
                assert!(move_col(&mut ed, col), "{col}");
                assert_eq!((selected(&ed), caret(&ed)), (Some(want), Some(at)));
            }
            assert!(!move_col(&mut ed, 9.5), "the same word");
            assert!(move_to(&mut ed, 5.0, 5.0), "out of the block");
            assert_eq!(selected(&ed), Some(0..11));

            // By lines after a triple click.
            let mut ed = two_lines();
            press_nth(&mut ed, 3, 1.5);
            assert!(move_to(&mut ed, column_x(100.0, 0.5), 82.0));
            assert_eq!(selected(&ed), Some(0..11));
        }

        #[test]
        fn text_release_of_a_double_click_keeps_the_word() {
            let mut ed = hello();
            press_nth(&mut ed, 2, 1.75);

            // A hand that trembles.
            assert!(release_col(&mut ed, 2.25));

            assert_eq!((selected(&ed), caret(&ed)), (Some(0..5), Some(5)));
            assert_eq!(ed.active_gesture(), None);
        }

        #[test]
        fn text_double_click_opens_a_closed_text_and_selects() {
            // Arrange
            let mut ed = hello();
            key(&mut ed, Key::Escape);
            ed.apply(Command::SetTool(Tool::Text));
            assert_eq!(editing(&ed), None);

            // Act / Assert
            for (count, want) in [(1, None), (2, Some(6..11)), (3, Some(0..11))] {
                click_nth(&mut ed, count, 7.5);
                assert_eq!(editing(&ed).as_deref(), Some("hello world"), "{count}");
                assert_eq!(selected(&ed), want, "{count}");
            }
            assert_eq!(texts(&ed).len(), 1);
        }

        #[test]
        fn text_second_click_outside_the_open_box_stays_in_the_text() {
            let mut ed = hello();
            ed.set_clicks(2);

            click(&mut ed, column_x(100.0, 7.5), 300.0);

            assert_eq!(editing(&ed).as_deref(), Some("hello world"));
            assert_eq!(selected(&ed), Some(6..11));
            assert!(ed.document().is_empty(), "nothing was committed");
        }

        #[test]
        fn text_double_click_selects_in_a_shape_and_a_cell() {
            for shape in [
                rect(0.0, 0.0, 200.0, 100.0),
                grid(0.0, 0.0, 400.0, 200.0, 2, 2),
            ] {
                // Arrange: "ab cdef" in the shape, closed; "d" is column 4.
                let mut ed = shape_text_editor(vec![shape], Tool::Text);
                place(&mut ed, 100.0, 50.0, "ab cdef");
                let Some(b) = ed.text_edit().map(TextEdit::bounds) else {
                    panic!("a text is open");
                };
                let x = b.min.x + 4.5 * (b.max.x - b.min.x) / 7.0;
                key(&mut ed, Key::Escape);
                ed.apply(Command::SetTool(Tool::Text));

                // Act
                for count in [1, 2] {
                    ed.set_clicks(count);
                    click(&mut ed, x, b.center().y);
                }

                // Assert
                assert!(editing_host(&ed).is_some());
                assert_eq!(selected(&ed), Some(3..7));
            }
        }

        #[test]
        fn text_double_click_on_the_empty_canvas_opens_one_block() {
            // Arrange
            let mut ed = text_editor();
            let corner = |ed: &Editor| ed.text_edit().map(|edit| edit.bounds().min);
            click(&mut ed, 300.0, 200.0);
            let first = corner(&ed);
            assert!(first.is_some());

            // Act
            ed.set_clicks(2);
            click(&mut ed, 307.0, 197.0);

            // Assert
            assert_eq!(corner(&ed), first);
            assert_eq!(selected(&ed), None);
        }

        #[test]
        fn snapshot_round_trips_a_drag_by_words_and_lines() {
            // By characters it is written as before.
            let mut plain = hello();
            press_col(&mut plain, 7.5);
            let plain = gesture_record(&plain);

            for (count, unit, want) in [(2, " word 7", 0..11), (3, " line 7", 0..11)] {
                // Arrange
                let mut ed = hello();
                press_nth(&mut ed, count, 7.5);
                assert_eq!(gesture_record(&ed), format!("{plain}{unit}"));
                assert_eq!(reload(&ed), ed);
                move_col(&mut ed, 5.5);

                // Act
                let mut loaded = reload(&ed);

                // Assert: equal now, and after the drag ends the same way.
                assert_eq!(loaded, ed);
                for editor in [&mut ed, &mut loaded] {
                    move_col(editor, 8.5);
                    release_col(editor, 1.5);
                }
                assert_eq!(loaded, ed);
                assert_eq!(selected(&loaded), Some(want));
            }
        }

        #[test]
        fn snapshot_with_a_bad_select_unit_is_refused() {
            // Arrange
            let mut ed = hello();
            press_nth(&mut ed, 2, 7.5);
            let text = ed.snapshot().to_text();
            let line = gesture_record(&ed);
            let with = |unit: &str| {
                let changed = line.replace(" word 7", unit);
                Snapshot::parse(&text.replace(&line, &changed))
            };

            // Act / Assert
            let Some(err) = with(" glyph 7").err() else {
                panic!("an unknown unit was accepted");
            };
            assert!(err.message.contains("unknown selection unit"), "{err}");
            assert!(with(" word").is_err());
            assert!(with(" word x").is_err());

            // An index past the text is its end.
            let Ok(snapshot) = with(" word 99") else {
                panic!("an index past the text was refused");
            };
            let mut loaded = Editor::from_snapshot(snapshot);
            move_col(&mut loaded, 7.5);
            assert_eq!(selected(&loaded), Some(6..11));
        }
    }

    // ---- T91 resize handles -----------------------------------------------

    const ALT: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: true,
    };

    /// The `(a, b)` corners of the only rectangle.
    fn rect_box(ed: &Editor) -> (Vec2, Vec2) {
        match ed.document().shapes().next() {
            Some((_, Shape::Rect { a, b, .. })) => (*a, *b),
            other => panic!("expected a rectangle, got {other:?}"),
        }
    }

    /// An editor in `tool` with one selected 100 × 100 square at the origin.
    fn selected_square(tool: Tool) -> Editor {
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 100.0, 100.0)], tool);
        ed.view.selection = ids(&ed);
        ed
    }

    #[test]
    fn alt_brackets_scale_the_selection() {
        // Arrange
        let mut ed = selected_square(Tool::Pen);
        let revision = ed.document_revision();
        let undo_len = ed.history.undo_len();

        // Act: any tool can use the keys.
        let changed = ed.handle(InputEvent::KeyDown {
            key: Key::BracketRight,
            mods: ALT,
        });

        // Assert
        assert!(changed);
        let (a, b) = rect_box(&ed);
        assert!(a.approx_eq(Vec2::new(-5.0, -5.0), 1e-3));
        assert!(b.approx_eq(Vec2::new(105.0, 105.0), 1e-3));
        assert_eq!(ed.history.undo_len(), undo_len + 1);
        assert!(ed.document_revision() > revision);
        assert_eq!(ed.document_base_revision(), ed.document_revision());

        // Act: the other key, then undoing it.
        ed.handle(InputEvent::KeyDown {
            key: Key::BracketLeft,
            mods: ALT,
        });
        let (a, _) = rect_box(&ed);
        assert!(a.approx_eq(Vec2::new(0.5, 0.5), 1e-3));
        assert!(ed.apply(Command::Undo));
        let (a, _) = rect_box(&ed);
        assert!(a.approx_eq(Vec2::new(-5.0, -5.0), 1e-3));
    }

    #[test]
    fn plain_brackets_still_change_the_stroke_width() {
        // Arrange
        let mut ed = selected_square(Tool::Select);
        let before = rect_box(&ed);
        let width = ed.style().width_px;

        // Act
        key(&mut ed, Key::BracketRight);

        // Assert
        assert!(ed.style().width_px > width);
        assert_eq!(rect_box(&ed), before);
    }

    #[test]
    fn selection_handles_show_only_when_idle_in_select() {
        // Arrange: another tool, then the Select tool.
        let mut ed = selected_square(Tool::Pen);
        assert!(ed.selection_handles().is_none());
        ed.apply(Command::SetTool(Tool::Select));
        assert!(ed.selection_handles().is_some());

        let Some(handles) = ed.selection_handles() else {
            panic!("no handles");
        };
        let at = handles[2];

        // Act / Assert: hidden during a gesture.
        down(&mut ed, PointerButton::Left, at.x, at.y);
        assert!(ed.selection_handles().is_none());
        up(&mut ed, PointerButton::Left, at.x, at.y);
        assert!(ed.selection_handles().is_some());

        // Act / Assert: hidden while the shape's text is open.
        down(&mut ed, PointerButton::Left, 50.0, 50.0);
        up(&mut ed, PointerButton::Left, 50.0, 50.0);
        assert!(ed.text_edit().is_some());
        assert!(ed.selection_handles().is_none());
    }

    #[test]
    fn resize_commits_through_the_editor() {
        // Arrange
        let mut ed = selected_square(Tool::Select);
        let Some(handles) = ed.selection_handles() else {
            panic!("no handles");
        };
        let at = handles[2];
        let revision = ed.document_revision();

        // Act
        down(&mut ed, PointerButton::Left, at.x, at.y);
        move_to(&mut ed, at.x + 100.0, at.y);
        assert_eq!(ed.document_revision(), revision);
        up(&mut ed, PointerButton::Left, at.x + 100.0, at.y);

        // Assert
        let (a, b) = rect_box(&ed);
        assert!(a.approx_eq(Vec2::ZERO, 1e-3));
        assert!(b.approx_eq(Vec2::new(200.0, 100.0), 1e-3));
        assert!(ed.document_revision() > revision);
        assert_eq!(ed.document_base_revision(), ed.document_revision());
    }

    #[test]
    fn regression_t91_scaled_box_side_overflow() {
        // Arrange: a selected grid so tall that 10 % more leaves both of
        // its corners finite but the length of its side past `f32`.
        let snapshot = Snapshot::parse(include_str!(
            "../../../../tests/snapshots/regressions/T91-scaled-box-side-overflow.snap"
        ))
        .unwrap_or_else(|err| panic!("{err}"));
        let mut ed = Editor::from_snapshot(snapshot);
        let before = ed.document().shapes().next().map(|(_, s)| s.clone());
        let undo_len = ed.history.undo_len();
        assert_eq!(ed.selection().len(), 1);

        // Act
        let changed = ed.handle(InputEvent::KeyDown {
            key: Key::BracketRight,
            mods: ALT,
        });

        // Assert: the scale is ignored.
        assert!(!changed);
        assert_eq!(
            ed.document().shapes().next().map(|(_, s)| s.clone()),
            before
        );
        assert_eq!(ed.history.undo_len(), undo_len);
    }

    #[test]
    fn resize_gesture_survives_a_snapshot() {
        // Arrange: stopped in the middle of a resize.
        let mut ed = selected_square(Tool::Select);
        let Some(handles) = ed.selection_handles() else {
            panic!("no handles");
        };
        let at = handles[2];
        down(&mut ed, PointerButton::Left, at.x, at.y);
        move_to(&mut ed, at.x + 30.0, at.y + 10.0);

        // Act
        let text = ed.snapshot().to_text();
        let restored = match crate::core::snapshot::Snapshot::parse(&text) {
            Ok(snapshot) => Editor::from_snapshot(snapshot),
            Err(error) => panic!("{error}"),
        };

        // Assert
        assert_eq!(restored.snapshot().to_text(), text);
        assert_eq!(restored.overlay(), ed.overlay());
        assert!(text.contains("select resize"));
    }

    // ---- T93 coordinate plane from points ---------------------------------

    fn ctrl_p(ed: &mut Editor) -> bool {
        key_with(ed, Key::P, CTRL)
    }

    /// Two points; the layout's own tests count what they draw.
    const PLOT_TEXT: &str = "0 0\n2 1";

    #[test]
    fn plot_from_text_replaces_the_block() {
        // Arrange
        let mut ed = selected_block(PLOT_TEXT);

        // Act
        let changed = ctrl_p(&mut ed);

        // Assert
        assert!(changed);
        assert_eq!(count(&ed, is_ellipse), 2);
        assert!(count(&ed, is_line) >= 2 + 4);
        assert!(count(&ed, is_text) >= 3);
        assert!(
            ed.document()
                .shapes()
                .all(|(_, s)| !matches!(s, Shape::Text { text, .. } if text == PLOT_TEXT)),
            "the block is gone"
        );
    }

    #[test]
    fn plot_from_text_keeps_the_block_place_and_colour() {
        // Arrange
        let red = ColorId::from_key_digit(2).unwrap_or(ColorId::INK);
        let original = Shape::Text {
            origin: Vec2::new(40.0, 60.0),
            text: PLOT_TEXT.to_owned(),
            size: 18.0,
            style: Style {
                color: red,
                width: 0.0,
            },
        };
        let mut ed = shape_text_editor(
            vec![
                rect(0.0, 0.0, 10.0, 10.0),
                original,
                rect(0.0, 0.0, 20.0, 20.0),
            ],
            Tool::Select,
        );
        let (bottom, top) = (ids(&ed)[0], ids(&ed)[2]);
        ed.view.selection = vec![ids(&ed)[1]];

        // Act
        ctrl_p(&mut ed);

        // Assert: between the two rectangles, in the block's colour.
        let now = ids(&ed);
        let last = now.len() - 1;
        assert_eq!((now[0], now[last]), (bottom, top));
        for index in 1..last {
            assert_eq!(shape_at(&ed, index).style().color, red);
        }
        let dot = shape_at(&ed, last - 1);
        assert_eq!(dot.fill(), Some(red));
        assert!(approx_eq(dot.style().width, ed.style().width_px, 1e-4));
    }

    #[test]
    fn plot_from_text_is_one_undo_step() {
        // Arrange
        let mut ed = selected_block(PLOT_TEXT);
        let original = shape_at(&ed, 0).clone();
        let steps = ed.history.undo_len();
        let revision = ed.document_revision();

        // Act
        ctrl_p(&mut ed);
        let len = ed.document().len();

        // Assert
        assert_eq!(ed.history.undo_len(), steps + 1);
        assert!(ed.document_revision() > revision);
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.document().len(), 1);
        assert_eq!(shape_at(&ed, 0), &original);
        assert!(ed.apply(Command::Redo));
        assert_eq!(ed.document().len(), len);
    }

    #[test]
    fn plot_from_text_keeps_the_labels_of_the_points() {
        // Arrange
        let mut ed = selected_block("0 0 A\n2 1 top right");

        // Act
        let changed = ctrl_p(&mut ed);

        // Assert
        assert!(changed);
        assert_eq!(count(&ed, is_ellipse), 2);
        let texts = texts(&ed);
        assert!(texts.iter().any(|t| t == "A"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "top right"), "{texts:?}");
    }

    #[test]
    fn plot_from_text_undoes_a_labelled_plot_in_one_step() {
        // Arrange
        let mut ed = selected_block("0 0 A\n2 1");
        let original = shape_at(&ed, 0).clone();
        let steps = ed.history.undo_len();

        // Act
        ctrl_p(&mut ed);

        // Assert
        assert_eq!(ed.history.undo_len(), steps + 1);
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.document().len(), 1);
        assert_eq!(shape_at(&ed, 0), &original);
    }

    #[test]
    fn plot_from_text_selects_the_result() {
        // Arrange
        let mut ed = selected_block(PLOT_TEXT);

        // Act
        ctrl_p(&mut ed);

        // Assert
        assert_eq!(ed.selection(), ids(&ed));
    }

    #[test]
    fn plot_from_text_cancels_a_gesture() {
        // Arrange: a rectangle drag in progress with the block selected.
        let mut ed = selected_block(PLOT_TEXT);
        ed.apply(Command::SetTool(Tool::Rect));
        down(&mut ed, PointerButton::Left, 400.0, 400.0);
        move_to(&mut ed, 450.0, 450.0);
        assert!(ed.active_gesture().is_some());

        // Act
        ctrl_p(&mut ed);
        up(&mut ed, PointerButton::Left, 450.0, 450.0);

        // Assert
        assert!(ed.active_gesture().is_none());
        assert_eq!(count(&ed, is_ellipse), 2);
    }

    #[test]
    fn plot_from_text_in_open_edit_only_types() {
        // Arrange: Ctrl+P while a block is open is not a binding.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "1 2");

        // Act
        ctrl_p(&mut ed);

        // Assert
        assert_eq!(editing(&ed).as_deref(), Some("1 2"));
        assert!(ed.document().is_empty());
    }

    #[test]
    fn plot_from_text_shapes_are_ordinary() {
        // Arrange
        let mut ed = selected_block(PLOT_TEXT);
        ctrl_p(&mut ed);
        let len = ed.document().len();

        // Act / Assert: selection commands treat them like any shape.
        ed.apply(Command::Duplicate);
        assert_eq!(ed.document().len(), 2 * len);
        ed.apply(Command::DeleteSelection);
        assert_eq!(ed.document().len(), len);
    }

    #[test]
    fn plot_from_text_survives_a_snapshot() {
        // Arrange
        let mut ed = selected_block("-1.5 2\n3 -4.25");
        ctrl_p(&mut ed);

        // Act
        let loaded = Snapshot::parse(&ed.snapshot().to_text());

        // Assert
        match loaded {
            Ok(snapshot) => assert_eq!(Editor::from_snapshot(snapshot), ed),
            Err(err) => panic!("{err}"),
        }
    }

    #[test]
    fn plot_from_text_bad_text_changes_nothing_and_leaves_a_notice() {
        for (text, wanted) in [("1 2\nhello world", "line 2"), ("1 2\n3 inf", "line 2")] {
            // Arrange: a drag in progress must survive a refused key.
            let mut ed = selected_block(text);
            ed.apply(Command::SetTool(Tool::Rect));
            down(&mut ed, PointerButton::Left, 400.0, 400.0);
            move_to(&mut ed, 450.0, 450.0);
            let before = ed.clone();

            // Act
            let changed = ctrl_p(&mut ed);

            // Assert
            assert!(!changed);
            assert_eq!(ed, before);
            let notice = ed.take_notice().unwrap_or_default();
            assert!(notice.contains(wanted), "{notice}");
            assert!(!notice.contains("hello"), "{notice}");
            assert_eq!(ed.take_notice(), None, "taken once");
        }
    }

    #[test]
    fn plot_from_text_too_many_points_changes_nothing_and_leaves_a_notice() {
        // Arrange
        let lines: Vec<String> = (0..=1000).map(|i| format!("{i} {i}")).collect();
        let mut ed = selected_block(&lines.join("\n"));
        let before = ed.clone();

        // Act
        let changed = ctrl_p(&mut ed);

        // Assert
        assert!(!changed);
        assert_eq!(ed, before);
        let notice = ed.take_notice().unwrap_or_default();
        assert!(notice.contains("1001"), "{notice}");
    }

    #[test]
    fn plot_from_text_without_one_text_block_does_nothing() {
        // Arrange: nothing selected, two blocks, a rectangle, blank text.
        let mut none = selected_block("1 2");
        none.view.selection.clear();
        let mut two = shape_text_editor(
            vec![block(0.0, 0.0, "1 2"), block(90.0, 0.0, "3 4")],
            Tool::Select,
        );
        two.apply(Command::SelectAll);
        let mut other = shape_text_editor(vec![rect(0.0, 0.0, 9.0, 9.0)], Tool::Select);
        other.apply(Command::SelectAll);
        let blank = selected_block(" \n ");

        for mut ed in [none, two, other, blank] {
            let before = ed.clone();

            // Act
            let changed = ctrl_p(&mut ed);

            // Assert
            assert!(!changed);
            assert_eq!(ed, before);
            assert_eq!(ed.take_notice(), None);
        }
    }

    // ---- T100 z-order keys -------------------------------------------------

    const CTRL_SHIFT: Modifiers = Modifiers {
        shift: true,
        ctrl: true,
        alt: false,
    };

    /// Editor holding `shapes` with the Select tool, and their ids bottom
    /// first.
    fn stacked(shapes: Vec<Shape>) -> (Editor, Vec<ShapeId>) {
        let mut ed = editor_with(shapes);
        ed.apply(Command::SetTool(Tool::Select));
        let ids = ids(&ed);
        (ed, ids)
    }

    /// Square of side 100 at `(x, x)`.
    fn square(x: f32) -> Shape {
        rect(x, x, 100.0, 100.0)
    }

    /// A small square far from every [`square`] near the origin.
    fn far() -> Shape {
        rect(5_000.0, 5_000.0, 10.0, 10.0)
    }

    #[test]
    fn ctrl_bracket_right_raises_selection_one_step() {
        // Arrange
        let (mut ed, id) = stacked(vec![square(0.0), square(50.0), square(80.0)]);
        ed.view.selection = vec![id[0]];

        // Act
        let changed = key_with(&mut ed, Key::BracketRight, CTRL);

        // Assert
        assert!(changed);
        assert_eq!(ids(&ed), vec![id[1], id[0], id[2]]);
    }

    #[test]
    fn ctrl_bracket_left_lowers_selection_one_step() {
        // Arrange
        let (mut ed, id) = stacked(vec![square(0.0), square(50.0), square(80.0)]);
        ed.view.selection = vec![id[2]];

        // Act
        let changed = key_with(&mut ed, Key::BracketLeft, CTRL);

        // Assert
        assert!(changed);
        assert_eq!(ids(&ed), vec![id[0], id[2], id[1]]);
    }

    #[test]
    fn ctrl_bracket_in_text_edit_resizes_text_not_order() {
        // Arrange: two overlapping squares, the bottom one selected, and a
        // text block open.
        let mut ed = text_editor();
        let tx = tx_insert(&mut ed.doc, [square(0.0), square(50.0)]);
        assert!(ed.history.commit(&mut ed.doc, tx).is_ok());
        let id = ids(&ed);
        place(&mut ed, 600.0, 500.0, "a");
        ed.view.selection = vec![id[0]];
        let size = open_size(&ed);

        // Act
        assert!(key_with(&mut ed, Key::BracketRight, CTRL));

        // Assert
        assert!(open_size(&ed) > size);
        assert!(ed.text_edit().is_some());
        assert_eq!(ids(&ed), id);
    }

    #[test]
    fn raise_passes_only_the_nearest_overlapping_shape() {
        // Arrange: a far shape, then two overlapping ones above the
        // selection.
        let (mut ed, id) = stacked(vec![square(0.0), far(), square(50.0), square(60.0)]);
        ed.view.selection = vec![id[0]];

        // Act
        assert!(ed.apply(Command::RaiseSelection));

        // Assert
        assert_eq!(ids(&ed), vec![id[1], id[2], id[0], id[3]]);
    }

    #[test]
    fn lower_passes_only_the_nearest_overlapping_shape() {
        // Arrange: mirror of the raise case.
        let (mut ed, id) = stacked(vec![square(60.0), square(50.0), far(), square(0.0)]);
        ed.view.selection = vec![id[3]];

        // Act
        assert!(ed.apply(Command::LowerSelection));

        // Assert
        assert_eq!(ids(&ed), vec![id[0], id[3], id[1], id[2]]);
    }

    #[test]
    fn raise_with_no_overlapping_shape_above_adds_no_undo_step() {
        // Arrange
        let (mut ed, id) = stacked(vec![square(60.0), square(0.0), far()]);
        ed.view.selection = vec![id[1]];
        let undo = ed.history.undo_len();

        // Act
        let changed = key_with(&mut ed, Key::BracketRight, CTRL);

        // Assert
        assert!(!changed);
        assert_eq!(ids(&ed), id);
        assert_eq!(ed.history.undo_len(), undo);
    }

    #[test]
    fn lower_with_no_overlapping_shape_below_adds_no_undo_step() {
        // Arrange
        let (mut ed, id) = stacked(vec![far(), square(0.0), square(60.0)]);
        ed.view.selection = vec![id[1]];
        let undo = ed.history.undo_len();

        // Act
        let changed = key_with(&mut ed, Key::BracketLeft, CTRL);

        // Assert
        assert!(!changed);
        assert_eq!(ids(&ed), id);
        assert_eq!(ed.history.undo_len(), undo);
    }

    #[test]
    fn ctrl_shift_bracket_right_moves_selection_to_top_keeping_order() {
        // Arrange
        let (mut ed, id) = stacked(vec![square(0.0), far(), square(20.0), square(30.0)]);
        ed.view.selection = vec![id[2], id[0]];

        // Act
        let changed = key_with(&mut ed, Key::BracketRight, CTRL_SHIFT);

        // Assert
        assert!(changed);
        assert_eq!(ids(&ed), vec![id[1], id[3], id[0], id[2]]);
    }

    #[test]
    fn ctrl_shift_bracket_left_moves_selection_to_bottom_keeping_order() {
        // Arrange
        let (mut ed, id) = stacked(vec![square(0.0), far(), square(20.0), square(30.0)]);
        ed.view.selection = vec![id[3], id[1]];

        // Act
        let changed = key_with(&mut ed, Key::BracketLeft, CTRL_SHIFT);

        // Assert
        assert!(changed);
        assert_eq!(ids(&ed), vec![id[1], id[3], id[0], id[2]]);
    }

    #[test]
    fn to_top_when_already_on_top_adds_no_undo_step() {
        // Arrange
        let (mut ed, id) = stacked(vec![square(0.0), square(20.0), square(30.0)]);
        ed.view.selection = vec![id[2], id[1]];
        let undo = ed.history.undo_len();

        // Act
        let top = ed.apply(Command::SelectionToTop);
        ed.view.selection = vec![id[0]];
        let bottom = ed.apply(Command::SelectionToBottom);

        // Assert
        assert!(!top);
        assert!(!bottom);
        assert_eq!(ids(&ed), id);
        assert_eq!(ed.history.undo_len(), undo);
    }

    #[test]
    fn restack_is_one_undo_step_and_keeps_selection() {
        // Arrange
        let (mut ed, id) = stacked(vec![square(0.0), square(50.0), square(70.0)]);
        ed.view.selection = vec![id[1], id[0]];
        let undo = ed.history.undo_len();
        let revision = ed.document_revision();

        // Act
        assert!(ed.apply(Command::SelectionToTop));

        // Assert
        assert_eq!(ids(&ed), vec![id[2], id[0], id[1]]);
        assert_eq!(ed.history.undo_len(), undo + 1);
        assert_eq!(ed.selection(), &[id[1], id[0]]);
        assert!(ed.document_revision() > revision);
        assert_eq!(ed.document_base_revision(), ed.document_revision());
        assert!(key_with(&mut ed, Key::Z, CTRL));
        assert_eq!(ids(&ed), id);
        assert_eq!(ed.selection(), &[id[1], id[0]]);
        assert!(ed.apply(Command::Redo));
        assert_eq!(ids(&ed), vec![id[2], id[0], id[1]]);
    }

    #[test]
    fn restack_during_gesture_does_nothing() {
        // Arrange: a pen stroke in progress, a square selected.
        let (mut ed, id) = stacked(vec![square(0.0), square(50.0)]);
        ed.apply(Command::SetTool(Tool::Pen));
        ed.view.selection = vec![id[0]];
        down(&mut ed, PointerButton::Left, 700.0, 700.0);
        move_to(&mut ed, 720.0, 730.0);
        assert!(ed.gesture.is_some());
        let undo = ed.history.undo_len();

        for command in [
            Command::RaiseSelection,
            Command::LowerSelection,
            Command::SelectionToTop,
            Command::SelectionToBottom,
        ] {
            // Act
            let changed = ed.apply(command);

            // Assert
            assert!(!changed, "{command:?}");
            assert!(ed.gesture.is_some(), "{command:?}");
            assert_eq!(ids(&ed), id, "{command:?}");
            assert_eq!(ed.history.undo_len(), undo, "{command:?}");
        }
    }

    #[test]
    fn restack_with_empty_selection_does_nothing() {
        // Arrange
        let (mut ed, id) = stacked(vec![square(0.0), square(50.0)]);
        let before = ed.clone();

        for command in [
            Command::RaiseSelection,
            Command::LowerSelection,
            Command::SelectionToTop,
            Command::SelectionToBottom,
        ] {
            // Act
            let changed = ed.apply(command);

            // Assert
            assert!(!changed, "{command:?}");
            assert_eq!(ids(&ed), id, "{command:?}");
        }
        assert_eq!(ed, before);
    }

    // ---- T101 align and distribute -----------------------------------------

    use crate::core::command::{Axis, Side};

    /// Every align and distribute command.
    const ARRANGE_COMMANDS: [Command; 6] = [
        Command::Align(Side::Left),
        Command::Align(Side::Right),
        Command::Align(Side::Top),
        Command::Align(Side::Bottom),
        Command::Distribute(Axis::Horizontal),
        Command::Distribute(Axis::Vertical),
    ];

    /// Tolerance for world coordinates in the T101 tests.
    const ARRANGE_EPS: f32 = 1e-3;

    /// World bounds of the shape `id`; panics if it is missing.
    fn bounds_of(ed: &Editor, id: ShapeId) -> Aabb {
        match ed.document().get(id) {
            Some(shape) => shape.bounds(),
            None => panic!("shape {id:?} missing"),
        }
    }

    /// Every shape of the document, bottom first.
    fn shapes_of(ed: &Editor) -> Vec<Shape> {
        ed.document().shapes().map(|(_, s)| s.clone()).collect()
    }

    /// Editor with the Select tool holding `shapes`, all selected, and
    /// their ids bottom first.
    fn arranged(shapes: Vec<Shape>) -> (Editor, Vec<ShapeId>) {
        let (mut ed, id) = stacked(shapes);
        ed.view.selection = id.clone();
        (ed, id)
    }

    /// Three rectangles of widths 10, 20 and 40 spread unevenly. With the
    /// outline width 1 their bounds are (-0.5, -0.5)–(10.5, 10.5),
    /// (29.5, 49.5)–(50.5, 80.5) and (199.5, 19.5)–(240.5, 25.5).
    fn uneven() -> Vec<Shape> {
        vec![
            rect(0.0, 0.0, 10.0, 10.0),
            rect(30.0, 50.0, 20.0, 30.0),
            rect(200.0, 20.0, 40.0, 5.0),
        ]
    }

    #[test]
    fn alt_arrow_left_aligns_left_edges() {
        // Arrange
        let (mut ed, id) = arranged(uneven());
        let before: Vec<Aabb> = id.iter().map(|&i| bounds_of(&ed, i)).collect();

        // Act
        let changed = key_with(&mut ed, Key::ArrowLeft, ALT);

        // Assert: left edges meet the box's, sizes and `y` kept.
        assert!(changed);
        for (&i, old) in id.iter().zip(before) {
            let b = bounds_of(&ed, i);
            assert!(approx_eq(b.min.x, -0.5, ARRANGE_EPS), "{i:?}: {b:?}");
            assert!(approx_eq(b.min.y, old.min.y, ARRANGE_EPS), "{i:?}");
            assert!(approx_eq(b.width(), old.width(), ARRANGE_EPS), "{i:?}");
            assert!(approx_eq(b.height(), old.height(), ARRANGE_EPS), "{i:?}");
        }
    }

    #[test]
    fn alt_arrows_align_each_side() {
        type Edge = fn(&Aabb) -> f32;
        let cases: [(Key, Edge, f32); 3] = [
            (Key::ArrowRight, |b| b.max.x, 240.5),
            (Key::ArrowUp, |b| b.min.y, -0.5),
            (Key::ArrowDown, |b| b.max.y, 80.5),
        ];
        for (key, edge, expected) in cases {
            // Arrange
            let (mut ed, id) = arranged(uneven());

            // Act
            let changed = key_with(&mut ed, key, ALT);

            // Assert
            assert!(changed, "{key:?}");
            for &i in &id {
                let got = edge(&bounds_of(&ed, i));
                assert!(
                    approx_eq(got, expected, ARRANGE_EPS),
                    "{key:?} {i:?}: {got}"
                );
            }
        }
    }

    #[test]
    fn align_moves_grid_and_text_as_whole_shapes() {
        // Arrange: a grid with index bands and a text block.
        let mut banded = grid(100.0, 100.0, 40.0, 40.0, 2, 2);
        if let Shape::Grid { axes, .. } = &mut banded {
            *axes = true;
        }
        let text = Shape::Text {
            origin: Vec2::new(0.0, 300.0),
            text: "abc".to_owned(),
            size: 20.0,
            style: Style {
                color: ColorId::INK,
                width: 1.0,
            },
        };
        let (mut ed, id) = arranged(vec![banded, text]);
        let before: Vec<Aabb> = id.iter().map(|&i| bounds_of(&ed, i)).collect();
        let left = before[0].min.x.min(before[1].min.x);

        // Act
        assert!(ed.apply(Command::Align(Side::Left)));

        // Assert: bands and text box line up, nothing else changes.
        for (&i, old) in id.iter().zip(&before) {
            let b = bounds_of(&ed, i);
            assert!(approx_eq(b.min.x, left, ARRANGE_EPS), "{i:?}: {b:?}");
            assert!(approx_eq(b.width(), old.width(), ARRANGE_EPS), "{i:?}");
            assert!(approx_eq(b.min.y, old.min.y, ARRANGE_EPS), "{i:?}");
        }
        assert!(matches!(
            ed.document().get(id[0]),
            Some(Shape::Grid {
                cols: 2,
                rows: 2,
                axes: true,
                ..
            })
        ));
        assert!(matches!(
            ed.document().get(id[1]),
            Some(Shape::Text { text, .. }) if text == "abc"
        ));
    }

    #[test]
    fn alt_h_spaces_shapes_with_equal_gaps() {
        // Arrange: gap = 41 / 4 = 10.25; the first shape's centre y is 5.
        let (mut ed, id) = arranged(uneven());
        let first = bounds_of(&ed, id[0]);
        let last = bounds_of(&ed, id[2]);

        // Act
        let changed = key_with(&mut ed, Key::H, ALT);

        // Assert: the first stays, the row is compact, all share y 5.
        assert!(changed);
        assert_eq!(bounds_of(&ed, id[0]), first);
        let middle = bounds_of(&ed, id[1]);
        let moved_last = bounds_of(&ed, id[2]);
        assert!(approx_eq(middle.min.x, 20.75, ARRANGE_EPS), "{middle:?}");
        assert!(approx_eq(middle.min.y, -10.5, ARRANGE_EPS), "{middle:?}");
        assert!(
            approx_eq(moved_last.min.x, 52.0, ARRANGE_EPS),
            "{moved_last:?}"
        );
        assert!(approx_eq(moved_last.width(), last.width(), ARRANGE_EPS));
        assert!(
            approx_eq(moved_last.min.y, 2.0, ARRANGE_EPS),
            "{moved_last:?}"
        );
        assert!(approx_eq(middle.min.x - first.max.x, 10.25, ARRANGE_EPS));
        assert!(approx_eq(
            moved_last.min.x - middle.max.x,
            10.25,
            ARRANGE_EPS
        ));
    }

    #[test]
    fn alt_v_spaces_shapes_with_equal_vertical_gaps() {
        // Arrange: tops -0.5, 299.5 and 29.5; the middle one (by top) is
        // 21 high, the largest is 41 high, so gap = 10.25; the first
        // shape's centre x is 5.
        let (mut ed, id) = arranged(vec![
            rect(0.0, 0.0, 10.0, 10.0),
            rect(50.0, 300.0, 10.0, 40.0),
            rect(20.0, 30.0, 30.0, 20.0),
        ]);
        let first = bounds_of(&ed, id[0]);
        let last = bounds_of(&ed, id[1]);

        // Act
        let changed = key_with(&mut ed, Key::V, ALT);

        // Assert
        assert!(changed);
        assert_eq!(bounds_of(&ed, id[0]), first);
        let moved_last = bounds_of(&ed, id[1]);
        assert!(
            approx_eq(moved_last.min.y, 52.0, ARRANGE_EPS),
            "{moved_last:?}"
        );
        assert!(approx_eq(moved_last.height(), last.height(), ARRANGE_EPS));
        assert!(
            approx_eq(moved_last.min.x, -0.5, ARRANGE_EPS),
            "{moved_last:?}"
        );
        let middle = bounds_of(&ed, id[2]);
        assert!(approx_eq(middle.min.y, 20.75, ARRANGE_EPS), "{middle:?}");
        assert!(approx_eq(middle.min.x, -10.5, ARRANGE_EPS), "{middle:?}");
    }

    #[test]
    fn distribute_overlapping_shapes_grows_the_row() {
        // Arrange: three 101-wide bounds starting at -0.5, 9.5 and 49.5;
        // the gap is 101 / 4 = 25.25, so the row grows.
        let (mut ed, id) = arranged(vec![
            rect(0.0, 0.0, 100.0, 10.0),
            rect(10.0, 20.0, 100.0, 10.0),
            rect(50.0, 40.0, 100.0, 10.0),
        ]);
        let before = bounds_of(&ed, id[0]);

        // Act
        assert!(ed.apply(Command::Distribute(Axis::Horizontal)));

        // Assert: no overlap, one line, the first shape still.
        let [first, middle, last] = [0, 1, 2].map(|k| bounds_of(&ed, id[k]));
        assert_eq!(first, before);
        assert!(approx_eq(middle.min.x, 125.75, ARRANGE_EPS), "{middle:?}");
        assert!(approx_eq(last.min.x, 252.0, ARRANGE_EPS), "{last:?}");
        for b in [middle, last] {
            assert!(approx_eq(b.min.y, -0.5, ARRANGE_EPS), "{b:?}");
        }
    }

    #[test]
    fn distribute_two_overlapping_shapes_separates_them() {
        // Arrange: 41-wide bounds at -0.5 and 9.5 overlap by 31; the gap
        // becomes 41 / 4 = 10.25 and the centres meet at y 20.
        let (mut ed, id) = arranged(vec![
            rect(0.0, 0.0, 40.0, 40.0),
            rect(10.0, 30.0, 40.0, 40.0),
        ]);
        let undo = ed.history.undo_len();

        // Act
        let changed = key_with(&mut ed, Key::H, ALT);

        // Assert
        assert!(changed);
        let second = bounds_of(&ed, id[1]);
        assert!(approx_eq(second.min.x, 50.75, ARRANGE_EPS), "{second:?}");
        assert!(approx_eq(second.min.y, -0.5, ARRANGE_EPS), "{second:?}");
        assert_eq!(ed.history.undo_len(), undo + 1);
    }

    #[test]
    fn align_with_one_shape_does_nothing() {
        // Arrange
        let (mut ed, _) = arranged(vec![rect(10.0, 20.0, 30.0, 40.0)]);
        let before = ed.clone();

        for command in ARRANGE_COMMANDS {
            // Act
            let changed = ed.apply(command);

            // Assert
            assert!(!changed, "{command:?}");
        }
        assert_eq!(ed, before);
    }

    #[test]
    fn distribute_with_one_shape_does_nothing() {
        // Arrange
        let (mut ed, _) = arranged(vec![rect(300.0, 200.0, 50.0, 10.0)]);
        let before = ed.clone();

        // Act
        let horizontal = key_with(&mut ed, Key::H, ALT);
        let vertical = key_with(&mut ed, Key::V, ALT);

        // Assert
        assert!(!horizontal);
        assert!(!vertical);
        assert_eq!(ed, before);
    }

    #[test]
    fn align_when_already_aligned_adds_no_undo_step() {
        // Arrange
        let (mut ed, _) = arranged(vec![
            rect(0.0, 0.0, 10.0, 10.0),
            rect(0.0, 50.0, 30.0, 10.0),
        ]);
        let shapes = shapes_of(&ed);
        let undo = ed.history.undo_len();

        // Act
        let changed = key_with(&mut ed, Key::ArrowLeft, ALT);

        // Assert
        assert!(!changed);
        assert_eq!(shapes_of(&ed), shapes);
        assert_eq!(ed.history.undo_len(), undo);
    }

    #[test]
    fn distribute_twice_adds_one_undo_step() {
        // Arrange
        let (mut ed, _) = arranged(uneven());
        let undo = ed.history.undo_len();

        // Act
        let first = key_with(&mut ed, Key::H, ALT);
        let spaced = shapes_of(&ed);
        let second = key_with(&mut ed, Key::H, ALT);

        // Assert
        assert!(first);
        assert!(!second);
        assert_eq!(shapes_of(&ed), spaced);
        assert_eq!(ed.history.undo_len(), undo + 1);
    }

    #[test]
    fn align_is_one_undo_step_and_keeps_selection() {
        // Arrange
        let (mut ed, id) = arranged(uneven());
        ed.view.selection = vec![id[2], id[0], id[1]];
        let before = shapes_of(&ed);
        let undo = ed.history.undo_len();
        let revision = ed.document_revision();

        // Act
        assert!(key_with(&mut ed, Key::ArrowDown, ALT));
        let after = shapes_of(&ed);

        // Assert
        assert_ne!(after, before);
        assert_eq!(ids(&ed), id);
        assert_eq!(ed.history.undo_len(), undo + 1);
        assert_eq!(ed.selection(), &[id[2], id[0], id[1]]);
        assert!(ed.document_revision() > revision);
        assert!(key_with(&mut ed, Key::Z, CTRL));
        assert_eq!(shapes_of(&ed), before);
        assert_eq!(ed.selection(), &[id[2], id[0], id[1]]);
        assert!(ed.apply(Command::Redo));
        assert_eq!(shapes_of(&ed), after);
    }

    #[test]
    fn align_during_gesture_does_nothing() {
        // Arrange: a pen stroke in progress, three shapes selected.
        let (mut ed, id) = arranged(uneven());
        ed.apply(Command::SetTool(Tool::Pen));
        ed.view.selection = id.clone();
        down(&mut ed, PointerButton::Left, 700.0, 700.0);
        move_to(&mut ed, 720.0, 730.0);
        assert!(ed.gesture.is_some());
        let shapes = shapes_of(&ed);
        let undo = ed.history.undo_len();

        for command in ARRANGE_COMMANDS {
            // Act
            let changed = ed.apply(command);

            // Assert
            assert!(!changed, "{command:?}");
            assert!(ed.gesture.is_some(), "{command:?}");
            assert_eq!(shapes_of(&ed), shapes, "{command:?}");
            assert_eq!(ed.history.undo_len(), undo, "{command:?}");
        }
    }

    #[test]
    fn alt_arrow_in_text_edit_moves_caret_not_shapes() {
        // Arrange: two rectangles selected and a text block open.
        let mut ed = text_editor();
        let tx = tx_insert(
            &mut ed.doc,
            [rect(0.0, 0.0, 10.0, 10.0), rect(40.0, 40.0, 30.0, 10.0)],
        );
        assert!(ed.history.commit(&mut ed.doc, tx).is_ok());
        let id = ids(&ed);
        place(&mut ed, 600.0, 500.0, "ab");
        ed.view.selection = id.clone();
        let rects: Vec<Shape> = id
            .iter()
            .filter_map(|&i| ed.document().get(i).cloned())
            .collect();
        let caret = ed.text_edit().map(TextEdit::caret);

        // Act
        key_with(&mut ed, Key::ArrowLeft, ALT);

        // Assert
        assert!(ed.text_edit().is_some());
        assert_eq!(ed.text_edit().map(TextEdit::caret), caret.map(|c| c - 1));
        let now: Vec<Shape> = id
            .iter()
            .filter_map(|&i| ed.document().get(i).cloned())
            .collect();
        assert_eq!(now, rects);
    }

    // ---- T107 locks -----------------------------------------------------------

    /// The locked ids, bottom first.
    fn locked(ed: &Editor) -> Vec<ShapeId> {
        ids(ed)
            .into_iter()
            .filter(|id| ed.document().is_locked(*id))
            .collect()
    }

    /// Editor with an 800 × 600 viewport holding `shapes`, those at the
    /// positions `lock` locked with `Command::LockSelection`, and `tool`
    /// active.
    fn locked_editor(shapes: Vec<Shape>, lock: &[usize], tool: Tool) -> Editor {
        let mut ed = shape_text_editor(shapes, Tool::Select);
        let all = ids(&ed);
        ed.view.selection = lock.iter().map(|&i| all[i]).collect();
        assert!(ed.apply(Command::LockSelection));
        ed.apply(Command::SetTool(tool));
        ed
    }

    fn three_rects() -> Vec<Shape> {
        vec![
            rect(0.0, 0.0, 50.0, 50.0),
            rect(100.0, 0.0, 50.0, 50.0),
            rect(200.0, 0.0, 50.0, 50.0),
        ]
    }

    #[test]
    fn lock_locks_selection_and_clears_it() {
        // Arrange
        let mut ed = shape_text_editor(three_rects(), Tool::Select);
        let all = ids(&ed);
        ed.view.selection = vec![all[2], all[0]];

        // Act
        let redraw = key_with(&mut ed, Key::K, CTRL);

        // Assert
        assert!(redraw);
        assert_eq!(locked(&ed), vec![all[0], all[2]]);
        assert_eq!(ed.selection(), []);
        assert_eq!(ids(&ed), all);
    }

    #[test]
    fn lock_is_one_undo_step() {
        // Arrange
        let mut ed = locked_editor(three_rects(), &[0, 2], Tool::Select);
        let all = ids(&ed);

        // Act
        let undone = ed.apply(Command::Undo);
        let after_undo = locked(&ed);
        let redone = ed.apply(Command::Redo);

        // Assert
        assert!(undone && redone);
        assert_eq!(after_undo, vec![]);
        assert_eq!(ids(&ed), all);
        assert_eq!(locked(&ed), vec![all[0], all[2]]);
    }

    #[test]
    fn lock_with_empty_selection_records_nothing() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);

        // Act
        let redraw = ed.apply(Command::LockSelection);
        ed.apply(Command::Undo);

        // Assert: the undo took back the insert, not a lock.
        assert!(!redraw);
        assert!(ed.document().is_empty());
    }

    #[test]
    fn unlock_all_is_one_undo_step() {
        // Arrange
        let mut ed = locked_editor(three_rects(), &[0, 1], Tool::Select);
        let all = ids(&ed);

        // Act
        let redraw = key_with(&mut ed, Key::K, CTRL_SHIFT);
        let after = locked(&ed);
        ed.apply(Command::Undo);

        // Assert
        assert!(redraw);
        assert_eq!(after, vec![]);
        assert_eq!(locked(&ed), vec![all[0], all[1]]);
    }

    #[test]
    fn unlock_all_without_locked_shapes_records_nothing() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);

        // Act
        let redraw = ed.apply(Command::UnlockAll);
        ed.apply(Command::Undo);

        // Assert
        assert!(!redraw);
        assert!(ed.document().is_empty());
    }

    #[test]
    fn selection_commands_never_touch_locked_shapes() {
        let commands = [
            Command::DeleteSelection,
            Command::Cut,
            Command::Duplicate,
            Command::ScaleUp,
            Command::ScaleDown,
            Command::Align(Side::Left),
            Command::Align(Side::Bottom),
            Command::Distribute(Axis::Horizontal),
            Command::RaiseSelection,
            Command::LowerSelection,
            Command::SelectionToTop,
            Command::SelectionToBottom,
            Command::GridCols(1),
            Command::GridRows(-1),
        ];
        for command in commands {
            // Arrange: a locked grid under two free rectangles.
            let shapes = vec![
                grid(0.0, 0.0, 400.0, 400.0, 4, 4),
                rect(30.0, 30.0, 40.0, 40.0),
                rect(250.0, 120.0, 60.0, 20.0),
            ];
            let mut ed = locked_editor(shapes, &[0], Tool::Select);
            let all = ids(&ed);
            let before = ed.document().get(all[0]).cloned();

            // Act
            ed.apply(Command::SelectAll);
            let selected = ed.selection().to_vec();
            ed.apply(command);

            // Assert
            assert_eq!(selected, vec![all[1], all[2]], "{command:?}");
            assert_eq!(ed.document().get(all[0]).cloned(), before, "{command:?}");
            assert!(ed.document().is_locked(all[0]), "{command:?}");
        }
    }

    #[test]
    fn clear_all_keeps_locked_shapes() {
        // Arrange
        let mut ed = locked_editor(three_rects(), &[1], Tool::Select);
        let all = ids(&ed);

        // Act
        let redraw = ed.apply(Command::ClearAll);
        let left = ids(&ed);
        ed.apply(Command::Undo);

        // Assert
        assert!(redraw);
        assert_eq!(left, vec![all[1]]);
        assert_eq!(ids(&ed), all);
        assert_eq!(locked(&ed), vec![all[1]]);
    }

    #[test]
    fn clear_all_with_only_locked_shapes_records_nothing() {
        // Arrange
        let mut ed = locked_editor(vec![rect(0.0, 0.0, 10.0, 10.0)], &[0], Tool::Select);
        let all = ids(&ed);

        // Act
        let redraw = ed.apply(Command::ClearAll);
        ed.apply(Command::Undo);

        // Assert: the undo took back the lock.
        assert!(!redraw);
        assert_eq!(ids(&ed), all);
        assert_eq!(locked(&ed), vec![]);
    }

    #[test]
    fn redo_of_lock_drops_it_from_selection() {
        // Arrange
        let mut ed = locked_editor(three_rects(), &[0], Tool::Select);
        let all = ids(&ed);
        ed.apply(Command::Undo);
        ed.view.selection = all.clone();

        // Act
        ed.apply(Command::Redo);

        // Assert
        assert_eq!(ed.selection(), [all[1], all[2]]);
    }

    #[test]
    fn bucket_fills_locked_grid_cell() {
        // Arrange: 4 × 4 cells of 50.
        let mut ed = locked_editor(vec![grid(0.0, 0.0, 200.0, 200.0, 4, 4)], &[0], Tool::Bucket);
        let id = ids(&ed)[0];
        let color = ed.style().color;

        // Act
        click(&mut ed, 60.0, 110.0);

        // Assert
        let fill = ed.document().get(id).and_then(|s| s.cell_fill(1, 2));
        assert_eq!(fill, Some(color));
        assert!(ed.document().is_locked(id));
    }

    #[test]
    fn bucket_fills_locked_rect() {
        // Arrange
        let mut ed = locked_editor(vec![rect(0.0, 0.0, 200.0, 100.0)], &[0], Tool::Bucket);
        let id = ids(&ed)[0];
        let color = ed.style().color;

        // Act
        click(&mut ed, 100.0, 50.0);

        // Assert
        assert_eq!(ed.document().get(id).and_then(Shape::fill), Some(color));
        assert!(ed.document().is_locked(id));
    }

    #[test]
    fn text_tool_types_into_locked_grid_cell() {
        // Arrange: 4 × 4 cells of 50.
        let mut ed = locked_editor(vec![grid(0.0, 0.0, 200.0, 200.0, 4, 4)], &[0], Tool::Text);
        let id = ids(&ed)[0];

        // Act
        place(&mut ed, 60.0, 110.0, "7");
        key(&mut ed, Key::Escape);

        // Assert
        assert_eq!(slot_text(&ed, 0, cell(1, 2)).as_deref(), Some("7"));
        assert!(ed.document().is_locked(id));
    }

    #[test]
    fn emptying_locked_text_block_keeps_it() {
        // Arrange
        let block = Shape::Text {
            origin: Vec2::new(50.0, 40.0),
            text: "abc".to_owned(),
            size: 18.0,
            style: Style {
                color: ColorId::INK,
                width: 0.0,
            },
        };
        let mut ed = locked_editor(vec![block], &[0], Tool::Text);
        let id = ids(&ed)[0];

        // Act
        click(&mut ed, 55.0, 45.0);
        let opened = ed.text_edit().and_then(TextEdit::target);
        for _ in 0..4 {
            key(&mut ed, Key::Delete);
            key(&mut ed, Key::Backspace);
        }
        key(&mut ed, Key::Escape);

        // Assert
        assert_eq!(opened, Some(id));
        assert_eq!(texts(&ed), vec!["abc".to_owned()]);
        assert!(ed.document().is_locked(id));
    }

    // ---- T109 shape recognition --------------------------------------------

    mod recognize_shape {
        use super::*;

        /// An editor with a viewport, on the pen tool.
        fn pen_editor() -> Editor {
            let mut ed = Editor::new();
            ed.handle(InputEvent::Resize {
                size: Vec2::new(1_200.0, 900.0),
            });
            ed.apply(Command::SetTool(Tool::Pen));
            ed
        }

        /// Drags the left button through `points` (screen pixels).
        fn drag_through(ed: &mut Editor, points: &[Vec2]) {
            let (Some(first), Some(last)) = (points.first(), points.last()) else {
                return;
            };
            down(ed, PointerButton::Left, first.x, first.y);
            for p in &points[1..] {
                move_to(ed, p.x, p.y);
            }
            up(ed, PointerButton::Left, last.x, last.y);
        }

        /// A slightly wobbly circle of radius 150 around `(cx, cy)`.
        fn circle_path(cx: f32, cy: f32) -> Vec<Vec2> {
            (0..=72)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 72.0;
                    let r = 150.0 + 3.0 * (5.0 * a).sin();
                    Vec2::new(cx + r * a.cos(), cy + r * a.sin())
                })
                .collect()
        }

        /// A zigzag scribble starting at `(x, y)`.
        fn scribble_path(x: f32, y: f32) -> Vec<Vec2> {
            (0..=12)
                .map(|i| {
                    let dx = if i % 2 == 0 { 0.0 } else { 180.0 };
                    Vec2::new(x + dx, y + i as f32 * 15.0)
                })
                .collect()
        }

        fn shapes_of(ed: &Editor) -> Vec<(ShapeId, Shape)> {
            ed.document()
                .shapes()
                .map(|(id, shape)| (id, shape.clone()))
                .collect()
        }

        #[test]
        fn z_after_a_pen_stroke_replaces_it_with_its_shape() {
            // Arrange
            let mut ed = pen_editor();
            drag_through(&mut ed, &circle_path(400.0, 400.0));
            let drawn = shapes_of(&ed);
            assert!(matches!(drawn.as_slice(), [(_, Shape::Stroke { .. })]));
            let revision = ed.document_revision();

            // Act
            let changed = key(&mut ed, Key::Z);

            // Assert
            assert!(changed);
            let now = shapes_of(&ed);
            assert_eq!(now.len(), 1);
            assert_eq!(now[0].0, drawn[0].0, "same id, same place");
            assert!(matches!(now[0].1, Shape::Ellipse { .. }), "{:?}", now[0].1);
            assert_eq!(now[0].1.style(), drawn[0].1.style());
            assert!(ed.document_revision() > revision);
        }

        #[test]
        fn z_after_another_edit_does_nothing() {
            // A circle, then a rectangle drawn with the tool; a circle, then
            // the selection grown.
            let edits: [fn(&mut Editor); 2] = [
                |ed| {
                    ed.apply(Command::SetTool(Tool::Rect));
                    drag_through(ed, &[Vec2::new(700.0, 100.0), Vec2::new(800.0, 200.0)]);
                },
                |ed| {
                    ed.apply(Command::SelectAll);
                    assert!(ed.apply(Command::ScaleUp));
                },
            ];
            for (case, edit) in edits.into_iter().enumerate() {
                // Arrange
                let mut ed = pen_editor();
                drag_through(&mut ed, &circle_path(400.0, 400.0));
                edit(&mut ed);
                let before = shapes_of(&ed);
                let undo = ed.history.undo_len();

                // Act
                let changed = key(&mut ed, Key::Z);

                // Assert
                assert!(!changed, "case {case}");
                assert_eq!(shapes_of(&ed), before, "case {case}");
                assert_eq!(ed.history.undo_len(), undo, "case {case}");
            }
        }

        #[test]
        fn z_after_undo_does_nothing() {
            // Arrange: two circles, the second undone.
            let mut ed = pen_editor();
            drag_through(&mut ed, &circle_path(300.0, 300.0));
            drag_through(&mut ed, &circle_path(700.0, 500.0));
            assert!(ed.apply(Command::Undo));
            let before = shapes_of(&ed);

            // Act
            let changed = key(&mut ed, Key::Z);

            // Assert
            assert!(!changed);
            assert_eq!(shapes_of(&ed), before);
            assert!(ed.can_redo());
        }

        #[test]
        fn z_during_a_gesture_does_nothing() {
            // Arrange: a circle, then a second stroke still being drawn.
            let mut ed = pen_editor();
            drag_through(&mut ed, &circle_path(300.0, 300.0));
            let before = shapes_of(&ed);
            down(&mut ed, PointerButton::Left, 800.0, 100.0);
            move_to(&mut ed, 850.0, 160.0);
            assert!(ed.gesture.is_some());

            // Act
            let changed = key(&mut ed, Key::Z);

            // Assert
            assert!(!changed);
            assert!(ed.gesture.is_some());
            assert_eq!(shapes_of(&ed), before);
        }

        #[test]
        fn z_in_text_edit_types_z() {
            // Arrange: a circle, then a text block open.
            let mut ed = pen_editor();
            drag_through(&mut ed, &circle_path(300.0, 300.0));
            let circle = shapes_of(&ed);
            ed.apply(Command::SetTool(Tool::Text));
            place(&mut ed, 700.0, 600.0, "a");

            // Act
            ed.handle(InputEvent::Char {
                ch: 'z',
                mods: NONE,
            });
            key(&mut ed, Key::Z);

            // Assert
            assert_eq!(ed.text_edit().map(TextEdit::text), Some("az"));
            assert_eq!(shapes_of(&ed), circle);
        }

        #[test]
        fn z_is_one_undo_step_and_undo_restores_the_stroke() {
            // Arrange
            let mut ed = pen_editor();
            drag_through(&mut ed, &circle_path(400.0, 400.0));
            let drawn = shapes_of(&ed);
            let undo = ed.history.undo_len();

            // Act
            assert!(key(&mut ed, Key::Z));

            // Assert
            assert_eq!(ed.history.undo_len(), undo + 1);
            let shape = shapes_of(&ed);
            assert!(key_with(&mut ed, Key::Z, CTRL));
            assert_eq!(shapes_of(&ed), drawn);
            assert!(ed.apply(Command::Redo));
            assert_eq!(shapes_of(&ed), shape);
        }

        #[test]
        fn z_on_a_scribble_changes_nothing_and_records_no_step() {
            // Arrange
            let mut ed = pen_editor();
            drag_through(&mut ed, &scribble_path(300.0, 300.0));
            let before = ed.clone();
            let revision = ed.document_revision();

            // Act
            let changed = key(&mut ed, Key::Z);

            // Assert
            assert!(!changed);
            assert_eq!(ed, before);
            assert_eq!(ed.document_revision(), revision);
        }

        #[test]
        fn z_twice_acts_once() {
            // Arrange
            let mut ed = pen_editor();
            drag_through(&mut ed, &circle_path(400.0, 400.0));
            assert!(key(&mut ed, Key::Z));
            let once = shapes_of(&ed);
            let undo = ed.history.undo_len();

            // Act
            let again = key(&mut ed, Key::Z);

            // Assert
            assert!(!again);
            assert_eq!(shapes_of(&ed), once);
            assert_eq!(ed.history.undo_len(), undo);
        }

        // ---- T268: scribble to erase ----

        /// [`scribble_path`] with the events of a real pen, about 9 px apart:
        /// with only the turns, the smoothing would halve the sweeps.
        fn scribble_events() -> Vec<Vec2> {
            scribble_path(300.0, 300.0)
                .windows(2)
                .flat_map(|w| (0..=20).map(|k| w[0].lerp(w[1], k as f32 / 20.0)))
                .collect()
        }

        /// A circle and a line with a scribble over them both.
        fn scribbled_out() -> (Editor, Vec<(ShapeId, Shape)>) {
            let mut ed = pen_editor();
            let ring: Vec<Vec2> = circle_path(400.0, 400.0)
                .iter()
                .map(|p| Vec2::new(390.0, 390.0) + (*p - Vec2::new(400.0, 400.0)) * 0.4)
                .collect();
            drag_through(&mut ed, &ring);
            drag_through(&mut ed, &[Vec2::new(340.0, 350.0), Vec2::new(440.0, 430.0)]);
            let drawn = shapes_of(&ed);
            assert_eq!(drawn.len(), 2);
            drag_through(&mut ed, &scribble_events());
            (ed, drawn)
        }

        #[test]
        fn undo_after_a_scribble_gives_the_drawings_back() {
            // Arrange
            let (mut ed, drawn) = scribbled_out();
            assert_eq!(shapes_of(&ed), []);

            // Act / Assert: first the drawings, with the scribble as ink.
            assert!(ed.apply(Command::Undo));
            let back = shapes_of(&ed);
            assert_eq!(back[..2], drawn);
            assert_eq!(back.len(), 3);
            assert!(matches!(back[2].1, Shape::Stroke { .. }));

            // Then without it.
            assert!(ed.apply(Command::Undo));
            assert_eq!(shapes_of(&ed), drawn);
        }

        #[test]
        fn redo_after_a_scribble_erases_again() {
            let (mut ed, _) = scribbled_out();
            assert!(ed.apply(Command::Undo));
            assert!(ed.apply(Command::Undo));

            assert!(ed.apply(Command::Redo));
            assert!(ed.apply(Command::Redo));

            assert_eq!(shapes_of(&ed), []);
            assert!(!ed.can_redo());
        }

        #[test]
        fn z_after_a_scribble_does_nothing() {
            let (mut ed, _) = scribbled_out();
            let undo = ed.history.undo_len();

            assert!(!key(&mut ed, Key::Z));

            assert_eq!(shapes_of(&ed), []);
            assert_eq!(ed.history.undo_len(), undo);
        }

        #[test]
        fn cancelled_scribble_erases_nothing() {
            // Arrange
            let mut ed = pen_editor();
            drag_through(&mut ed, &[Vec2::new(340.0, 350.0), Vec2::new(440.0, 430.0)]);
            let drawn = shapes_of(&ed);
            let path = scribble_events();
            down(&mut ed, PointerButton::Left, path[0].x, path[0].y);
            for p in &path[1..] {
                move_to(&mut ed, p.x, p.y);
            }

            // Act
            ed.apply(Command::Cancel);

            // Assert
            assert_eq!(shapes_of(&ed), drawn);
        }
    }

    // ---- T110: minimap ----------------------------------------------------

    /// Editor with an 800 × 600 viewport and two rectangles far apart, so
    /// the view at the origin lies inside the content.
    fn minimap_editor() -> Editor {
        let mut ed = editor_with(vec![
            rect(0.0, 0.0, 100.0, 100.0),
            rect(3660.0, 2660.0, 100.0, 100.0),
        ]);
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        ed
    }

    fn release_space(ed: &mut Editor) -> bool {
        ed.handle(InputEvent::KeyUp {
            key: Key::Space,
            mods: NONE,
        })
    }

    /// The minimap, which must be showing.
    fn shown(ed: &Editor) -> Minimap {
        let Some(map) = ed.minimap() else {
            panic!("the minimap shows");
        };
        map
    }

    fn view_rect(ed: &Editor) -> Aabb {
        ed.camera().visible_world_rect(ed.viewport())
    }

    fn assert_view_centred(ed: &Editor, world: Vec2) {
        let center = view_rect(ed).center();
        assert!(center.approx_eq(world, 0.05), "{center:?} is not {world:?}");
    }

    #[test]
    fn minimap_shows_while_space_is_held() {
        // Arrange
        let mut ed = minimap_editor();
        let hidden = ed.minimap();

        // Act
        key(&mut ed, Key::Space);
        let held = ed.minimap();
        release_space(&mut ed);

        // Assert
        assert!(hidden.is_none());
        let Some(map) = held else {
            panic!("the minimap shows while Space is held");
        };
        assert_eq!(Some(map.panel()), minimap::panel_rect(ed.viewport()));
        assert!(map.world().min.approx_eq(Vec2::new(-0.5, -0.5), 1e-3));
        assert!(map.world().max.approx_eq(Vec2::new(3760.5, 2760.5), 1e-3));
        assert!(ed.minimap().is_none());
    }

    #[test]
    fn minimap_shows_during_a_middle_pan() {
        // Arrange
        let mut ed = minimap_editor();

        // Act
        down(&mut ed, PointerButton::Middle, 100.0, 100.0);
        let pressed = ed.minimap().is_some();
        move_to(&mut ed, 90.0, 80.0);
        let dragging = ed.minimap().is_some();
        up(&mut ed, PointerButton::Middle, 90.0, 80.0);

        // Assert
        assert!(pressed && dragging);
        assert!(ed.minimap().is_none());
    }

    #[test]
    fn minimap_hidden_for_a_hand_tool_pan() {
        // Arrange
        let mut ed = minimap_editor();
        ed.apply(Command::SetTool(Tool::Hand));

        // Act
        down(&mut ed, PointerButton::Left, 100.0, 100.0);

        // Assert
        assert_eq!(ed.active_gesture(), Some(ActiveGesture::Pan));
        assert!(ed.minimap().is_none());
    }

    #[test]
    fn minimap_space_in_text_edit_shows_nothing() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");

        // Act
        ed.handle(InputEvent::Char {
            ch: ' ',
            mods: NONE,
        });
        key(&mut ed, Key::Space);

        // Assert
        assert!(ed.minimap().is_none());
        assert_eq!(editing(&ed).as_deref(), Some("a "));
    }

    #[test]
    fn minimap_show_and_hide_ask_for_a_redraw() {
        let mut ed = minimap_editor();

        assert!(key(&mut ed, Key::Space), "Space shows it");
        assert!(release_space(&mut ed), "releasing Space hides it");
        assert!(
            down(&mut ed, PointerButton::Middle, 100.0, 100.0),
            "a middle press shows it"
        );
        assert!(
            up(&mut ed, PointerButton::Middle, 100.0, 100.0),
            "its release hides it"
        );
    }

    #[test]
    fn minimap_space_repeat_asks_for_no_redraw() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);

        // Act / Assert: key repeat while held.
        assert!(!key(&mut ed, Key::Space));
        assert!(!key(&mut ed, Key::Space));
        // Without room for the panel nothing shows, so nothing redraws.
        let mut small = Editor::new();
        assert!(!key(&mut small, Key::Space));
        assert!(!release_space(&mut small));
    }

    #[test]
    fn minimap_frame_moves_with_the_pan() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);
        let before = shown(&ed).frame(view_rect(&ed));

        // Act: drag the content 400 px left and 200 px up.
        down(&mut ed, PointerButton::Left, 500.0, 300.0);
        move_to(&mut ed, 100.0, 100.0);
        let map = shown(&ed);
        let after = map.frame(view_rect(&ed));

        // Assert: the frame moved by the pan, at the minimap's scale; the
        // view stayed inside the content, so the world box did not change.
        let step = Vec2::new(400.0, 200.0) * (138.0 / 2761.0);
        assert!(after.min.approx_eq(before.min + step, 0.01), "{after:?}");
        assert!(after.max.approx_eq(before.max + step, 0.01), "{after:?}");
        assert!(map.world().max.approx_eq(Vec2::new(3760.5, 2760.5), 1e-3));
    }

    #[test]
    fn minimap_click_centres_the_view() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);
        let target = shown(&ed).world_at(Vec2::new(700.0, 520.0));

        // Act
        let pressed = down(&mut ed, PointerButton::Left, 700.0, 520.0);
        let gesture = ed.active_gesture();
        up(&mut ed, PointerButton::Left, 700.0, 520.0);

        // Assert
        assert!(pressed);
        assert_eq!(gesture, Some(ActiveGesture::Pan));
        assert_eq!(ed.active_gesture(), None);
        assert_view_centred(&ed, target);
        assert!(approx_eq(ed.camera().zoom(), 1.0, 1e-6));
    }

    #[test]
    fn minimap_drag_moves_the_view_continuously() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);
        let map = shown(&ed);

        // Act / Assert: every step centres the view under the pointer.
        down(&mut ed, PointerButton::Left, 650.0, 500.0);
        assert_view_centred(&ed, map.world_at(Vec2::new(650.0, 500.0)));
        for (x, y) in [(660.0, 505.0), (700.0, 530.0), (720.0, 470.0)] {
            assert!(move_to(&mut ed, x, y));
            assert_view_centred(&ed, map.world_at(Vec2::new(x, y)));
        }
        // Outside the panel the pointer is clamped to the drawing area.
        move_to(&mut ed, 10.0, 10.0);
        assert_view_centred(&ed, map.world_at(map.area().min));
        up(&mut ed, PointerButton::Left, 700.0, 500.0);
        assert_view_centred(&ed, map.world_at(Vec2::new(700.0, 500.0)));
    }

    #[test]
    fn minimap_drag_keeps_the_world_box_of_its_press() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);
        let map = shown(&ed);
        let corner = map.area().max;

        // Act: centring on the content's corner puts the view outside it.
        down(&mut ed, PointerButton::Left, corner.x, corner.y);
        move_to(&mut ed, corner.x, corner.y);
        let during = shown(&ed).world();
        up(&mut ed, PointerButton::Left, corner.x, corner.y);
        let after = shown(&ed).world();

        // Assert: frozen during the drag, live again after it.
        assert_eq!(during, map.world());
        assert!(after.max.x > during.max.x + 100.0, "{after:?}");
        assert_view_centred(&ed, map.world().max);
    }

    #[test]
    fn minimap_click_never_reaches_the_tool() {
        for tool in [
            Tool::Pen,
            Tool::Rect,
            Tool::Select,
            Tool::Eraser,
            Tool::Text,
        ] {
            // Arrange
            let mut ed = minimap_editor();
            ed.apply(Command::SetTool(tool));
            let before = ed.document().clone();
            key(&mut ed, Key::Space);

            // Act
            down(&mut ed, PointerButton::Left, 620.0, 460.0);
            move_to(&mut ed, 700.0, 520.0);
            up(&mut ed, PointerButton::Left, 700.0, 520.0);
            release_space(&mut ed);

            // Assert
            assert_eq!(*ed.document(), before, "{tool:?}");
            assert!(ed.selection().is_empty(), "{tool:?}");
            assert!(ed.text_edit().is_none(), "{tool:?}");
            assert_eq!(ed.document_revision(), 0, "{tool:?}");
            assert_eq!(ed.tool(), tool);
        }
    }

    #[test]
    fn minimap_press_without_space_goes_to_the_tool() {
        // Arrange
        let mut ed = minimap_editor();
        let camera = *ed.camera();

        // Act: a pen drag where the panel would be.
        down(&mut ed, PointerButton::Left, 620.0, 460.0);
        let gesture = ed.active_gesture();
        move_to(&mut ed, 700.0, 520.0);
        up(&mut ed, PointerButton::Left, 700.0, 520.0);

        // Assert
        assert_eq!(gesture, Some(ActiveGesture::Tool(Tool::Pen)));
        assert_eq!(ed.document().len(), 3);
        assert_eq!(*ed.camera(), camera);
    }

    #[test]
    fn space_drag_outside_the_minimap_pans() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);

        // Act: the drag starts outside and ends over the panel.
        down(&mut ed, PointerButton::Left, 100.0, 100.0);
        move_to(&mut ed, 150.0, 130.0);
        move_to(&mut ed, 700.0, 500.0);
        up(&mut ed, PointerButton::Left, 700.0, 500.0);

        // Assert: content moved by the pointer delta.
        assert!(origin_on_screen(&ed).approx_eq(Vec2::new(600.0, 400.0), 1e-3));
        assert_eq!(ed.document().len(), 2);
    }

    #[test]
    fn minimap_drag_ends_after_space_is_released() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);
        let map = shown(&ed);
        down(&mut ed, PointerButton::Left, 650.0, 500.0);

        // Act: Space goes up before the button.
        let released = release_space(&mut ed);
        let still_shown = ed.minimap().is_some();
        move_to(&mut ed, 700.0, 520.0);
        let ended = up(&mut ed, PointerButton::Left, 700.0, 520.0);

        // Assert
        assert!(!released, "nothing changed on screen");
        assert!(still_shown);
        assert!(ended, "the minimap hides with the release");
        assert_view_centred(&ed, map.world_at(Vec2::new(700.0, 520.0)));
        assert!(ed.minimap().is_none());
        assert_eq!(ed.active_gesture(), None);
    }

    #[test]
    fn minimap_drag_survives_a_snapshot_round_trip() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);
        down(&mut ed, PointerButton::Left, 650.0, 500.0);

        // Act
        let text = ed.snapshot().to_text();
        let mut loaded = match Snapshot::parse(&text) {
            Ok(snapshot) => Editor::from_snapshot(snapshot),
            Err(err) => panic!("own snapshot rejected: {err}\n{text}"),
        };

        // Assert: the same state, and the drag goes on the same way.
        assert!(text.contains("gesture minimap left "), "{text}");
        assert_eq!(loaded, ed);
        assert_eq!(loaded.minimap(), ed.minimap());
        move_to(&mut ed, 720.0, 470.0);
        move_to(&mut loaded, 720.0, 470.0);
        assert_eq!(loaded, ed);
        assert_eq!(loaded.camera(), ed.camera());
    }

    #[test]
    fn minimap_drag_is_cancelled_by_undo() {
        // Arrange
        let mut ed = minimap_editor();
        key(&mut ed, Key::Space);
        down(&mut ed, PointerButton::Left, 650.0, 500.0);

        // Act
        key_with(&mut ed, Key::Z, CTRL);
        let camera = *ed.camera();
        move_to(&mut ed, 720.0, 470.0);

        // Assert: the gesture is gone, Space still shows the minimap.
        assert_eq!(ed.active_gesture(), None);
        assert_eq!(*ed.camera(), camera);
        assert!(ed.document().is_empty());
        assert!(shown(&ed).content().is_none());
    }

    #[test]
    fn minimap_hidden_computes_no_content_bounds() {
        // Arrange
        let mut ed = minimap_editor();

        // Act: draw, pan with the hand tool, zoom, undo.
        drag(&mut ed, 100.0, 100.0);
        ed.apply(Command::SetTool(Tool::Hand));
        drag(&mut ed, 200.0, 200.0);
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(10.0, 10.0),
            delta: 1.0,
        });
        key_with(&mut ed, Key::Z, CTRL);

        // Assert
        assert!(ed.minimap().is_none());
        assert!(ed.minimap_content.is_none());
    }

    #[test]
    fn minimap_content_bounds_follow_the_document_revision() {
        // Arrange: one pen stroke.
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        drag(&mut ed, 100.0, 100.0);
        let drawn = ed.document_revision();

        // Act: show, pan, then undo with Space held.
        key(&mut ed, Key::Space);
        let first = ed.minimap_content;
        drag(&mut ed, 300.0, 300.0);
        let panned = ed.minimap_content;
        key_with(&mut ed, Key::Z, CTRL);
        let undone = ed.minimap_content;

        // Assert
        let Some((revision, Some(bounds))) = first else {
            panic!("bounds are computed when the minimap shows: {first:?}");
        };
        assert_eq!(revision, drawn);
        assert_eq!(
            Some(bounds),
            minimap::content_bounds(ed_redone(&ed).document())
        );
        assert_eq!(panned, first, "panning computes nothing");
        assert_eq!(undone, Some((ed.document_revision(), None)));
        assert!(ed.document_revision() > drawn);
        assert!(shown(&ed).content().is_none());
    }

    /// A copy of `ed` with its last undone step redone.
    fn ed_redone(ed: &Editor) -> Editor {
        let mut copy = ed.clone();
        copy.apply(Command::Redo);
        copy
    }

    #[test]
    fn minimap_empty_document_has_no_content() {
        // Arrange
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });

        // Act
        key(&mut ed, Key::Space);
        let map = shown(&ed);

        // Assert: only the view, which fills the drawing area's height.
        assert!(map.content().is_none() && map.content_rect().is_none());
        assert_eq!(map.world(), view_rect(&ed));
        let frame = map.frame(view_rect(&ed));
        assert!(approx_eq(frame.height(), map.area().height(), 1e-3));
    }

    // ---- T111 command palette ----------------------------------------------

    /// Editor with a viewport and the palette open.
    fn palette_editor() -> Editor {
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        assert!(key_with(&mut ed, Key::P, CTRL_SHIFT));
        ed
    }

    /// The descriptions of the palette's rows.
    fn palette_rows(ed: &Editor) -> Vec<&'static str> {
        ed.palette()
            .map_or_default(|p| p.rows().map(|(_, _, description)| description).collect())
    }

    #[test]
    fn palette_ctrl_shift_p_opens() {
        // Arrange
        let mut ed = Editor::new();
        assert!(ed.palette().is_none());

        // Act
        let redraw = key_with(&mut ed, Key::P, CTRL_SHIFT);

        // Assert
        assert!(redraw);
        assert!(ed.palette().is_some());
        assert_eq!(palette_rows(&ed).len(), keymap::BINDINGS.len());
    }

    #[test]
    fn palette_typing_filters_rows() {
        // Arrange
        let mut ed = palette_editor();

        // Act
        typed(&mut ed, "RECT");

        // Assert
        assert_eq!(ed.palette().map(CommandPalette::query), Some("RECT"));
        let rows = palette_rows(&ed);
        assert_eq!(rows.first(), Some(&"Rectangle"));
        assert!(rows.len() < keymap::BINDINGS.len());
        assert!(rows.iter().all(|d| d.to_lowercase().contains('r')));
    }

    #[test]
    fn palette_backspace_widens_the_filter() {
        // Arrange
        let mut ed = palette_editor();
        typed(&mut ed, "rectx");
        assert_eq!(palette_rows(&ed).len(), 0);

        // Act
        key(&mut ed, Key::Backspace);

        // Assert
        assert_eq!(palette_rows(&ed).first(), Some(&"Rectangle"));
    }

    #[test]
    fn palette_arrows_move_the_highlight() {
        // Arrange
        let mut ed = palette_editor();
        let at = |ed: &Editor| ed.palette().map(CommandPalette::selected);
        assert_eq!(at(&ed), Some(0));

        // Act / Assert
        key(&mut ed, Key::ArrowDown);
        key(&mut ed, Key::ArrowDown);
        assert_eq!(at(&ed), Some(2));
        key(&mut ed, Key::ArrowUp);
        assert_eq!(at(&ed), Some(1));
        for _ in 0..3 {
            key(&mut ed, Key::ArrowUp);
        }
        assert_eq!(at(&ed), Some(0));
        for _ in 0..keymap::BINDINGS.len() + 5 {
            key(&mut ed, Key::ArrowDown);
        }
        assert_eq!(at(&ed), Some(keymap::BINDINGS.len() - 1));
    }

    #[test]
    fn palette_enter_runs_the_highlighted_command() {
        // Arrange
        let mut ed = palette_editor();
        typed(&mut ed, "rect");

        // Act
        key(&mut ed, Key::Enter);

        // Assert
        assert!(ed.palette().is_none());
        assert_eq!(ed.tool(), Tool::Rect);
    }

    #[test]
    fn palette_enter_runs_the_row_the_arrows_picked() {
        // Arrange: the second row of the empty query.
        let mut ed = palette_editor();
        key(&mut ed, Key::ArrowDown);

        // Act
        key(&mut ed, Key::Enter);

        // Assert
        assert_eq!(
            Some(Command::SetTool(ed.tool())),
            keymap::BINDINGS.get(1).map(|&(_, command, _)| command)
        );
        assert!(ed.palette().is_none());
    }

    #[test]
    fn palette_enter_without_a_match_just_closes() {
        // Arrange
        let mut ed = palette_editor();
        typed(&mut ed, "zzzz");

        // Act
        key(&mut ed, Key::Enter);

        // Assert
        assert!(ed.palette().is_none());
        assert_eq!(ed.tool(), Tool::Pen);
    }

    #[test]
    fn palette_escape_closes_doing_nothing() {
        // Arrange
        let mut ed = palette_editor();
        typed(&mut ed, "rect");

        // Act
        key(&mut ed, Key::Escape);

        // Assert
        assert!(ed.palette().is_none());
        assert_eq!(ed.tool(), Tool::Pen);
    }

    #[test]
    fn palette_keys_and_pointer_do_not_reach_the_tools() {
        // Arrange
        let mut ed = palette_editor();
        let before = ed.snapshot();

        // Act: tool keys, a space, a drag and a wheel turn.
        for k in [Key::R, Key::Digit3, Key::Tab, Key::Space, Key::Delete] {
            key(&mut ed, k);
        }
        let pos = Vec2::new(100.0, 100.0);
        let end = Vec2::new(200.0, 160.0);
        ed.handle(InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        });
        ed.handle(InputEvent::PointerMove {
            pos: end,
            mods: NONE,
        });
        ed.handle(InputEvent::PointerUp {
            pos: end,
            button: PointerButton::Left,
            mods: NONE,
        });
        ed.handle(InputEvent::Scroll { pos, delta: 3.0 });

        // Assert
        assert!(ed.palette().is_some());
        assert!(ed.document().is_empty());
        assert_eq!(ed.tool(), Tool::Pen);
        assert!(ed.active_gesture().is_none());
        assert!(ed.toolbar_visible());
        assert_eq!(ed.snapshot(), before);
    }

    #[test]
    fn palette_ignores_commands_while_open() {
        // Arrange
        let mut ed = palette_editor();

        // Act: what a toolbar click would send.
        let changed = ed.apply(Command::SetTool(Tool::Rect));

        // Assert
        assert!(!changed);
        assert_eq!(ed.tool(), Tool::Pen);
        assert!(ed.palette().is_some());
    }

    #[test]
    fn palette_open_and_close_record_nothing() {
        // Arrange
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        let before = ed.snapshot();

        // Act
        key_with(&mut ed, Key::P, CTRL_SHIFT);
        typed(&mut ed, "undo");
        key(&mut ed, Key::Escape);
        key_with(&mut ed, Key::P, CTRL_SHIFT);
        key(&mut ed, Key::Escape);

        // Assert
        assert!(!ed.can_undo());
        assert_eq!(ed.snapshot(), before);
    }

    #[test]
    fn palette_opens_while_a_text_block_is_open() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "x");

        // Act
        key_with(&mut ed, Key::P, CTRL_SHIFT);

        // Assert: the block was committed and the palette is open.
        assert!(ed.palette().is_some());
        assert!(ed.text_edit().is_none());
        assert_eq!(texts(&ed), ["x"]);
    }

    #[test]
    fn palette_chord_is_not_a_binding() {
        assert_eq!(keymap::resolve(Key::P, CTRL_SHIFT), None);
    }

    // ---- T116 pages ------------------------------------------------------

    fn go(ed: &mut Editor, page: usize) -> bool {
        ed.apply(Command::GoToPage(page))
    }

    #[test]
    fn new_editor_is_on_page_one() {
        assert_eq!(Editor::new().page(), 0);
    }

    #[test]
    fn going_to_the_current_page_changes_nothing() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        let before = ed.clone();

        // Act
        let redraw = go(&mut ed, 0);

        // Assert
        assert!(!redraw);
        assert_eq!(ed, before);
        assert_eq!(ed.document_revision(), before.document_revision());
    }

    #[test]
    fn pages_grow_up_to_the_limit() {
        // Arrange
        assert_eq!((PAGE_LIMIT, PAGE_BUTTONS), (500, 6));
        let mut ed = Editor::new();
        assert_eq!(ed.page_count(), 1);

        for pages in [1, PAGE_LIMIT] {
            // Act
            go(&mut ed, pages - 1);

            // Assert: past the limit nothing changes.
            assert_eq!((ed.page(), ed.page_count()), (pages - 1, pages));
            let before = ed.clone();
            assert!(!go(&mut ed, PAGE_LIMIT));
            assert!(!go(&mut ed, usize::MAX));
            assert_eq!(ed, before);
        }
    }

    #[test]
    fn go_to_page_adds_the_missing_pages() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);

        // Act / Assert: page 4 adds pages 2 to 4, and they stay.
        assert!(go(&mut ed, 3));
        assert_eq!((ed.page(), ed.page_count()), (3, 4));
        assert!(!ed.can_undo());
        assert!(go(&mut ed, 1));
        assert!(go(&mut ed, 0));
        assert_eq!(ed.page_count(), 4);
        assert_eq!(ed.page_document(3), None, "a blank page takes no slot");

        // The one undo step is the rectangle.
        assert!(ed.apply(Command::Undo));
        assert!(ed.document().is_empty() && !ed.can_undo());
        assert_eq!(ed.page_count(), 4);
    }

    #[test]
    fn pages_past_the_sixth_keep_their_own_state() {
        // Arrange: pages 1 and 8 each with shapes, a selection and a view.
        let near = Camera::new(Vec2::new(40.0, 30.0), 2.0);
        let far = Camera::new(Vec2::new(-7.0, 8.0), 0.5);
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        ed.view.selection = ids(&ed);
        ed.view.camera = near;
        go(&mut ed, 7);
        assert!(ed.document().is_empty() && ed.selection().is_empty());
        assert_eq!(ed.view.camera, Camera::default());
        let tx = tx_insert(
            &mut ed.doc,
            vec![rect(9.0, 9.0, 1.0, 1.0), rect(5.0, 5.0, 1.0, 1.0)],
        );
        assert!(ed.history.commit(&mut ed.doc, tx).is_ok());
        ed.view.selection = ids(&ed);
        ed.view.camera = far;

        // Act / Assert
        for (page, shapes, camera) in [(0, 1, near), (7, 2, far)] {
            go(&mut ed, page);
            assert_eq!(ed.document().len(), shapes);
            assert_eq!(ed.selection(), ids(&ed).as_slice());
            assert_eq!(ed.view.camera, camera);
        }
        assert!(ed.apply(Command::Undo));
        assert!(ed.document().is_empty() && !ed.can_undo());
        go(&mut ed, 0);
        assert_eq!(ed.document().len(), 1);
        assert!(ed.can_undo() && !ed.can_redo());
        assert_eq!(ed.page_count(), 8);
    }

    #[test]
    fn going_to_the_last_page_works() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);

        // Act
        let redraw = go(&mut ed, PAGE_LIMIT - 1);

        // Assert
        assert!(redraw);
        assert_eq!(ed.page(), PAGE_LIMIT - 1);
        assert!(!ed.page_has_shapes(PAGE_LIMIT - 1));
        assert!(ed.page_has_shapes(0));
    }

    #[test]
    fn page_has_shapes_follows_the_documents() {
        // Arrange: a shape on page 1, page 3 untouched.
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);

        // Assert: current page, another page, out of range.
        assert!(ed.page_has_shapes(0));
        assert!(!ed.page_has_shapes(2));
        assert!(!ed.page_has_shapes(PAGE_LIMIT));
        // A page that was left keeps its answer, and an emptied one flips.
        go(&mut ed, 2);
        assert!(ed.page_has_shapes(0));
        assert!(!ed.page_has_shapes(2));
        ed.apply(Command::SetTool(Tool::Rect));
        ed.apply(Command::SelectAll);
        go(&mut ed, 0);
        assert!(ed.page_has_shapes(0));
    }

    #[test]
    fn page_document_reads_any_page() {
        // Arrange: a shape on page 1, page 3 shown, page 5 never visited.
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        let first = ed.document().clone();
        assert_eq!(ed.page_document(0), Some(&first));
        go(&mut ed, 2);
        let before = ed.clone();

        // Act and assert: a stored page, the current one, one never stored
        // and two that do not exist.
        assert_eq!(ed.page_document(0), Some(&first));
        assert_eq!(ed.page_document(2), Some(ed.document()));
        assert_eq!(ed.page_document(4), None);
        assert_eq!(ed.page_document(PAGE_LIMIT), None);
        assert_eq!(ed.page_document(usize::MAX), None);
        assert_eq!(ed, before);
    }

    #[test]
    fn going_to_a_page_out_of_range_changes_nothing() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        let before = ed.clone();

        assert!(!go(&mut ed, PAGE_LIMIT));
        assert_eq!(ed, before);
    }

    #[test]
    fn pages_keep_their_own_shapes_selection_and_view() {
        // Arrange: page 1 has a selected rectangle and a panned, zoomed view.
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        ed.view.selection = ids(&ed);
        ed.view.camera = Camera::new(Vec2::new(40.0, 30.0), 2.0);
        let first = ids(&ed);

        // Act: a new page is empty with the default view and no selection.
        assert!(go(&mut ed, 4));
        let fresh = (ed.document().len(), ed.selection().len(), ed.view.camera);
        let tx = tx_insert(
            &mut ed.doc,
            vec![rect(9.0, 9.0, 1.0, 1.0), rect(5.0, 5.0, 1.0, 1.0)],
        );
        assert!(ed.history.commit(&mut ed.doc, tx).is_ok());
        ed.view.camera = Camera::new(Vec2::new(-7.0, 8.0), 0.5);
        go(&mut ed, 0);

        // Assert
        assert_eq!(ed.page(), 0);
        assert_eq!(fresh, (0, 0, Camera::default()));
        assert_eq!(ids(&ed), first);
        assert_eq!(ed.selection(), first.as_slice());
        assert_eq!(ed.view.camera, Camera::new(Vec2::new(40.0, 30.0), 2.0));
        go(&mut ed, 4);
        assert_eq!(ed.document().len(), 2);
        assert_eq!(ed.view.camera, Camera::new(Vec2::new(-7.0, 8.0), 0.5));
    }

    #[test]
    fn undo_acts_on_the_current_page_only() {
        // Arrange: one rectangle on each of pages 1 and 2.
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        go(&mut ed, 1);
        let tx = tx_insert(&mut ed.doc, vec![rect(5.0, 5.0, 1.0, 1.0)]);
        assert!(ed.history.commit(&mut ed.doc, tx).is_ok());

        // Act: undo on page 2, then on page 1.
        assert!(ed.apply(Command::Undo));
        let second_empty = ed.document().is_empty();
        assert!(!ed.can_undo());
        go(&mut ed, 0);
        let first_kept = ed.document().len();
        assert!(ed.apply(Command::Undo));

        // Assert
        assert!(second_empty);
        assert_eq!(first_kept, 1);
        assert!(ed.document().is_empty());
        go(&mut ed, 1);
        assert!(ed.can_redo());
    }

    #[test]
    fn switching_pages_is_not_an_undo_step() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);

        // Act
        go(&mut ed, 2);
        go(&mut ed, 0);
        ed.apply(Command::Undo);

        // Assert: the one undo took back the rectangle, not a switch.
        assert!(ed.document().is_empty());
        assert!(!ed.can_undo());
        assert_eq!(ed.page(), 0);
    }

    #[test]
    fn switching_pages_cancels_the_gesture() {
        // Arrange
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Rect));
        down(&mut ed, PointerButton::Left, 10.0, 10.0);
        move_to(&mut ed, 60.0, 50.0);

        // Act
        go(&mut ed, 1);
        up(&mut ed, PointerButton::Left, 60.0, 50.0);

        // Assert
        assert_eq!(ed.active_gesture(), None);
        assert!(ed.document().is_empty());
        go(&mut ed, 0);
        assert!(ed.document().is_empty());
    }

    #[test]
    fn switching_pages_commits_the_open_text() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");

        // Act
        go(&mut ed, 1);

        // Assert
        assert!(ed.text_edit().is_none());
        assert_eq!(texts(&ed), Vec::<String>::new());
        go(&mut ed, 0);
        assert_eq!(texts(&ed), vec!["abc".to_owned()]);
    }

    #[test]
    fn switching_pages_bumps_the_document_revision() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        let before = ed.document_revision();

        // Act
        go(&mut ed, 3);

        // Assert: a full re-render, not an append on the cached layer.
        assert!(ed.document_revision() > before);
        assert_eq!(ed.document_base_revision(), ed.document_revision());
    }

    #[test]
    fn clear_all_clears_only_the_current_page() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        go(&mut ed, 1);
        let tx = tx_insert(&mut ed.doc, vec![rect(5.0, 5.0, 1.0, 1.0)]);
        assert!(ed.history.commit(&mut ed.doc, tx).is_ok());

        // Act
        ed.apply(Command::ClearAll);
        go(&mut ed, 0);

        // Assert
        assert_eq!(ed.document().len(), 1);
        go(&mut ed, 1);
        assert!(ed.document().is_empty());
    }

    #[test]
    fn copy_on_one_page_pastes_on_another() {
        // Arrange
        let mut ed = editor_with(vec![rect(0.0, 0.0, 10.0, 10.0)]);
        ed.apply(Command::SelectAll);
        ed.apply(Command::Copy);

        // Act
        go(&mut ed, 2);
        ed.apply(Command::Paste);

        // Assert
        assert_eq!(ed.document().len(), 1);
        go(&mut ed, 0);
        assert_eq!(ed.document().len(), 1);
    }

    #[test]
    fn zero_based_toggled_while_away_keeps_the_counter_above_the_first_number() {
        // Arrange: page 2 is left while zero-based, with its counter at 0.
        let mut ed = Editor::new();
        ed.apply(Command::ToggleZeroBased);
        go(&mut ed, 1);
        ed.apply(Command::ToggleNumbering);
        draw_node_with(&mut ed, Tool::Rect);
        go(&mut ed, 0);

        // Act: back to one-based, then to page 2.
        ed.apply(Command::ToggleZeroBased);
        go(&mut ed, 1);

        // Assert
        assert!(ed.helpers().next_number >= ed.helpers().first_number());
    }

    fn draw_node_with(ed: &mut Editor, tool: Tool) {
        ed.apply(Command::SetTool(tool));
        draw_node(ed, 0.0);
    }

    #[test]
    fn numbering_counts_per_page() {
        // Arrange: two nodes on page 1.
        let mut ed = numbering_editor();
        draw_node(&mut ed, 0.0);
        draw_node(&mut ed, 100.0);

        // Act: a node on page 2, then back to page 1.
        go(&mut ed, 1);
        let fresh_counter = ed.helpers().next_number;
        draw_node(&mut ed, 0.0);
        let on_second = labels(&ed);
        go(&mut ed, 0);

        // Assert
        assert_eq!(fresh_counter, FIRST_NUMBER);
        assert_eq!(on_second, vec![Some(FIRST_NUMBER)]);
        assert_eq!(ed.helpers().next_number, FIRST_NUMBER + 2);
    }

    // ---- T250 page operations --------------------------------------------

    use crate::core::command::PageAction;

    fn act(ed: &mut Editor, action: PageAction, page: Option<usize>) -> bool {
        ed.apply(Command::Page(action, page))
    }

    /// One page per count, each with that many rectangles (one undo step
    /// each), all selected, and a view of its own; `current` is shown.
    fn paged_editor(counts: &[usize], current: usize) -> Editor {
        let mut ed = Editor::new();
        for (page, &count) in counts.iter().enumerate() {
            go(&mut ed, page);
            for n in 0..count {
                let tx = tx_insert(&mut ed.doc, vec![rect(n as f32 * 20.0, 0.0, 9.0, 9.0)]);
                assert!(ed.history.commit(&mut ed.doc, tx).is_ok());
            }
            if count > 0 {
                ed.view.selection = ids(&ed);
                ed.view.camera = view_of(count);
            }
        }
        go(&mut ed, current);
        ed
    }

    /// The view [`paged_editor`] gives a page with `count` rectangles.
    fn view_of(count: usize) -> Camera {
        Camera::new(Vec2::new(count as f32 * 10.0, 5.0), 2.0)
    }

    /// The documents of all pages and the page shown.
    fn pages_of(ed: &Editor) -> (Vec<Document>, usize) {
        let doc = |page| ed.page_document(page).cloned();
        let docs = (0..ed.page_count()).map(|page| doc(page).unwrap_or_else(Document::new));
        (docs.collect(), ed.page())
    }

    /// How many shapes each page has, and the page shown.
    fn counts_of(ed: &Editor) -> (Vec<usize>, usize) {
        let (docs, page) = pages_of(ed);
        (docs.iter().map(Document::len).collect(), page)
    }

    fn draw_rect(ed: &mut Editor) {
        ed.apply(Command::SetTool(Tool::Rect));
        down(ed, PointerButton::Left, 300.0, 300.0);
        move_to(ed, 400.0, 380.0);
        up(ed, PointerButton::Left, 400.0, 380.0);
    }

    #[test]
    fn add_page_after_shows_it() {
        for (page, counts, shown) in [
            (Some(0), [1, 0, 2, 3], 1),
            (Some(1), [1, 2, 0, 3], 2),
            (Some(2), [1, 2, 3, 0], 3),
            (None, [1, 2, 0, 3], 2),
        ] {
            let mut ed = paged_editor(&[1, 2, 3], 1);

            assert!(act(&mut ed, PageAction::Add, page));

            assert_eq!(counts_of(&ed), (counts.to_vec(), shown));
            assert_eq!(ed.view.camera, Camera::default());
            assert!(ed.selection().is_empty() && !ed.history.can_undo());
            // The page that was shown kept its state.
            go(&mut ed, if page == Some(0) { 2 } else { 1 });
            assert_eq!(ed.view.camera, view_of(2));
            assert_eq!(ed.selection().len(), 2);
        }
    }

    #[test]
    fn duplicate_page_copies_shapes_and_view() {
        for (page, source, count) in [
            (None, 1, 2),
            (Some(1), 1, 2),
            (Some(0), 0, 1),
            (Some(2), 2, 0),
        ] {
            let mut ed = paged_editor(&[1, 2, 0], source);
            if count > 0 {
                ed.style.helpers.next_number = 7;
            }
            let number = ed.helpers().next_number;
            go(&mut ed, 1);
            let original = pages_of(&ed).0[source].clone();

            assert!(act(&mut ed, PageAction::Duplicate, page));

            assert_eq!((ed.page(), ed.page_count()), (source + 1, 4));
            assert_eq!(ed.document(), &original);
            let view = if count > 0 {
                view_of(count)
            } else {
                Camera::default()
            };
            assert_eq!(ed.view.camera, view);
            assert_eq!(ed.helpers().next_number, number);
            assert_eq!(ed.selection(), []);
            assert!(!ed.history.can_undo() && !ed.history.can_redo());
            draw_rect(&mut ed);
            assert_eq!(ed.document().len(), count + 1);
            assert_eq!(pages_of(&ed).0[source], original);
        }
    }

    #[test]
    fn add_page_at_the_limit_leaves_a_notice() {
        let mut ed = editor_with(vec![rect(0.0, 0.0, 1.0, 1.0)]);
        go(&mut ed, PAGE_LIMIT - 1);
        let before = ed.clone();
        for action in [PageAction::Add, PageAction::Duplicate] {
            for page in [None, Some(0)] {
                assert!(!act(&mut ed, action, page));
                assert_eq!(ed, before);
                assert!(!ed.can_undo());
                let notice = ed.take_notice();
                let text = "page refused: a drawing has at most 500 pages";
                assert_eq!(notice.as_deref(), Some(text));
            }
            assert!(!act(&mut ed, action, Some(PAGE_LIMIT)));
            assert_eq!(ed.take_notice(), None);
        }
    }

    #[test]
    fn moved_page_keeps_its_state() {
        use PageAction::{MoveEarlier, MoveLater};
        for (current, page, action, counts, shown) in [
            (1, None, MoveEarlier, [2, 1, 3], 0),
            (1, None, MoveLater, [1, 3, 2], 2),
            (0, Some(2), MoveEarlier, [1, 3, 2], 1),
            (2, Some(0), MoveLater, [2, 1, 3], 1),
            (2, Some(1), MoveLater, [1, 3, 2], 2),
        ] {
            let mut ed = paged_editor(&[1, 2, 3], current);

            assert!(act(&mut ed, action, page));

            assert_eq!(counts_of(&ed), (counts.to_vec(), shown));
            let count = counts[shown];
            assert_eq!(ed.view.camera, view_of(count));
            assert_eq!(ed.selection(), ids(&ed).as_slice());
            assert_eq!(ed.history.undo_len(), count);
            assert!(ed.apply(Command::Undo));
            assert_eq!(counts_of(&ed), (vec![1, 2, 3], current));
            go(&mut ed, page.unwrap_or(current));
            assert!(ed.apply(Command::Undo));
            assert_eq!(ed.document().len(), count - 1);
        }
    }

    #[test]
    fn move_page_past_the_ends_does_nothing() {
        let mut ed = paged_editor(&[1, 2], 0);
        let before = ed.clone();
        for (action, page) in [
            (PageAction::MoveEarlier, None),
            (PageAction::MoveEarlier, Some(0)),
            (PageAction::MoveLater, Some(1)),
        ] {
            assert!(!act(&mut ed, action, page));
            assert_eq!(ed, before);
        }
        assert!(ed.apply(Command::Undo));
        assert_eq!(counts_of(&ed), (vec![0, 2], 0));
    }

    #[test]
    fn delete_page_shows_the_neighbour() {
        for current in 0..3 {
            for (deleted, counts) in [(0, [2, 3]), (1, [1, 3]), (2, [1, 2])] {
                let mut ed = paged_editor(&[1, 2, 3], current);
                assert!(act(&mut ed, PageAction::Delete, Some(deleted)));
                let shown = deleted.min(1);
                assert_eq!(counts_of(&ed), (counts.to_vec(), shown));
                assert_eq!(ed.view.camera, view_of(counts[shown]));
            }
        }
    }

    #[test]
    fn delete_only_page_leaves_a_blank_one() {
        let mut ed = paged_editor(&[2], 0);
        let before = ed.clone();
        assert!(act(&mut ed, PageAction::Delete, None));
        assert_eq!(counts_of(&ed), (vec![0], 0));
        assert_eq!(ed.view.camera, Camera::default());
        assert!(!ed.history.can_undo() && ed.can_undo());
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed, before);

        // Already blank: nothing to delete, and its redo stays.
        let mut ed = Editor::new();
        draw_rect(&mut ed);
        ed.apply(Command::Undo);
        for page in [None, Some(0)] {
            assert!(!act(&mut ed, PageAction::Delete, page));
        }
        assert!(!ed.can_undo() && ed.apply(Command::Redo));
        assert_eq!(ed.document().len(), 1);
    }

    #[test]
    fn undo_reverts_the_page_operation() {
        for current in 0..3 {
            for action in PageAction::ALL {
                for page in [None, Some(0), Some(1), Some(2)] {
                    let mut ed = paged_editor(&[1, 2, 3], current);
                    let before = pages_of(&ed);
                    let changed = act(&mut ed, action, page);
                    let after = pages_of(&ed);
                    assert_eq!(changed, after != before, "{action:?} {page:?}");
                    if !changed {
                        continue;
                    }
                    for (command, state) in [
                        (Command::Undo, &before),
                        (Command::Redo, &after),
                        (Command::Undo, &before),
                    ] {
                        assert!(ed.apply(command));
                        assert_eq!(&pages_of(&ed), state, "{action:?} {page:?} {command:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn undo_of_a_deleted_page_brings_its_history_back() {
        let mut ed = paged_editor(&[1, 2, 3], 1);
        assert!(act(&mut ed, PageAction::Delete, None));
        for (command, count) in [(Command::Undo, 2), (Command::Undo, 1), (Command::Redo, 2)] {
            assert!(ed.apply(command));
            assert_eq!(counts_of(&ed), (vec![1, count, 3], 1));
        }
    }

    #[test]
    fn page_operations_are_undone_one_by_one() {
        let mut ed = paged_editor(&[1, 2], 0);
        let mut states = vec![pages_of(&ed)];
        for (action, page) in [
            (PageAction::Add, Some(0)),
            (PageAction::MoveLater, None),
            (PageAction::Delete, Some(0)),
        ] {
            assert!(act(&mut ed, action, page));
            states.push(pages_of(&ed));
        }
        assert_eq!(counts_of(&ed), (vec![2, 0], 0));
        for state in states[..3].iter().rev() {
            assert!(ed.apply(Command::Undo));
            assert_eq!(&pages_of(&ed), state);
        }
        for state in &states[1..] {
            assert!(ed.apply(Command::Redo));
            assert_eq!(&pages_of(&ed), state);
        }
        // A new operation ends the redo.
        ed.apply(Command::Undo);
        assert!(ed.can_redo() && act(&mut ed, PageAction::Add, None));
        assert!(!ed.can_redo());
    }

    #[test]
    fn edit_after_a_page_operation_ends_its_undo() {
        let mut ed = paged_editor(&[1, 2, 3], 1);
        assert!(act(&mut ed, PageAction::Delete, None));
        draw_rect(&mut ed);
        for count in [4, 3, 2] {
            assert_eq!(counts_of(&ed), (vec![1, count], 1));
            assert!(ed.apply(Command::Undo));
        }

        // Neither can an operation be repeated after an edit.
        let mut ed = paged_editor(&[1, 2], 0);
        assert!(act(&mut ed, PageAction::Delete, Some(1)) && ed.apply(Command::Undo));
        draw_rect(&mut ed);
        assert!(!ed.can_redo() && !ed.apply(Command::Redo));
        assert_eq!(counts_of(&ed), (vec![2, 2], 0));
    }

    #[test]
    fn going_to_a_page_keeps_the_page_undo_until_pages_are_added() {
        let mut ed = paged_editor(&[1, 2, 3], 2);
        assert!(act(&mut ed, PageAction::Delete, Some(0)));
        go(&mut ed, 1);
        assert!(ed.apply(Command::Undo));
        assert_eq!(counts_of(&ed), (vec![1, 2, 3], 2));

        assert!(act(&mut ed, PageAction::Delete, Some(0)));
        go(&mut ed, 5);
        assert!(!ed.can_undo() && !ed.apply(Command::Undo));
        assert_eq!(ed.page_count(), 6);
    }

    #[test]
    fn opening_a_file_ends_the_page_undo() {
        let mut ed = paged_editor(&[1, 0], 0);
        assert!(act(&mut ed, PageAction::Delete, None));
        let file = ed.file();
        ed.apply_file(file);
        assert!(!ed.can_undo() && !ed.can_redo());
    }

    // ---- T251 page stamps ----------------------------------------------------

    #[test]
    fn page_stamp_follows_the_content() {
        // Arrange: a rectangle on pages 1 and 2, nothing on page 3.
        let mut ed = Editor::new();
        for page in 0..2 {
            go(&mut ed, page);
            draw_rect(&mut ed);
        }
        go(&mut ed, 2);
        let (first, second) = (ed.page_stamp(0), ed.page_stamp(1));
        assert!(first.is_some() && second.is_some() && first != second);
        assert_eq!((ed.page_stamp(2), ed.page_stamp(9)), (None, None));

        // Act, Assert: a selection, a pan and another page shown are no change.
        go(&mut ed, 0);
        ed.apply(Command::Cancel);
        ed.apply(Command::SelectAll);
        ed.handle(InputEvent::Scroll {
            pos: Vec2::new(10.0, 10.0),
            delta: 3.0,
        });
        assert_eq!((ed.page_stamp(0), ed.page_stamp(1)), (first, second));

        // Act, Assert: the stamp moves with the page, and a copy has the same.
        assert!(act(&mut ed, PageAction::MoveLater, Some(0)));
        assert_eq!((ed.page_stamp(0), ed.page_stamp(1)), (second, first));
        assert!(act(&mut ed, PageAction::Duplicate, Some(0)));
        let stamps = [0, 1, 2, 3].map(|page| ed.page_stamp(page));
        assert_eq!(stamps, [second, second, first, None]);

        // Act, Assert: an edit, its undo and its redo each give a new one.
        go(&mut ed, 1);
        let mut seen = vec![second];
        for command in [None, Some(Command::Undo), Some(Command::Redo)] {
            match command {
                None => draw_rect(&mut ed),
                Some(command) => assert!(ed.apply(command)),
            }
            let stamp = ed.page_stamp(1);
            assert!(stamp.is_some() && !seen.contains(&stamp), "{command:?}");
            seen.push(stamp);
        }
        assert_eq!((ed.page_stamp(0), ed.page_stamp(2)), (second, first));

        // Act, Assert: a clear of another page, and its undo there.
        assert!(act(&mut ed, PageAction::Clear, Some(0)));
        assert_eq!(ed.page_stamp(0), None);
        go(&mut ed, 0);
        assert!(ed.apply(Command::Undo));
        assert!(ed.page_stamp(0).is_some() && ed.page_stamp(0) != second);

        // Act, Assert: a background is content, with shapes or without.
        for page in [2, 3] {
            go(&mut ed, page);
            let before = ed.page_stamp(page);
            let image = background_image(8, 8, Vec2::ZERO, 1.0, [9; 4]);
            assert!(ed.set_background(Some(image)));
            let after = ed.page_stamp(page);
            assert!(after.is_some() && after != before, "{page}");
        }
        assert!(ed.set_background(None));
        assert_eq!(ed.page_stamp(3), None);

        // Act, Assert: an opened file has new pages.
        let old = [0, 1, 2].map(|page| ed.page_stamp(page));
        let file = ed.file();
        ed.apply_file(file);
        for page in 0..3 {
            let stamp = ed.page_stamp(page);
            assert!(stamp.is_some() && !old.contains(&stamp), "{page}");
        }
    }

    #[test]
    fn page_stamp_is_not_compared() {
        // Arrange: the same steps twice; page 1 is stored, page 2 is shown.
        let drawn = || {
            let mut ed = Editor::new();
            for page in 0..2 {
                go(&mut ed, page);
                draw_rect(&mut ed);
            }
            ed
        };
        let (one, other) = (drawn(), drawn());

        // Assert
        for page in 0..2 {
            assert_ne!(one.page_stamp(page), other.page_stamp(page));
        }
        assert_eq!(one, other);
        assert_eq!(one.snapshot(), other.snapshot());
    }

    #[test]
    fn page_undo_is_not_saved() {
        let mut ed = paged_editor(&[1, 0], 0);
        assert!(act(&mut ed, PageAction::Delete, None));
        assert!(ed.can_undo());
        let loaded = Editor::from_snapshot(ed.snapshot());
        assert_eq!(loaded, ed);
        assert!(!loaded.can_undo() && !loaded.can_redo());
    }

    #[test]
    fn can_undo_and_can_redo_see_the_page_log() {
        let mut ed = Editor::new();
        for (command, undo, redo) in [
            (Command::Page(PageAction::Add, None), true, false),
            (Command::Undo, false, true),
            (Command::Redo, true, false),
        ] {
            assert!(ed.apply(command));
            assert_eq!((ed.can_undo(), ed.can_redo()), (undo, redo));
        }
    }

    #[test]
    fn deleted_page_counts_in_history_bytes() {
        let bg = background_image(40, 30, Vec2::ZERO, 1.0, [9, 9, 9, 255]);
        let mut ed = paged_editor(&[1, 0], 0);
        ed.load_background(bg.clone());
        let history = ed.history.bytes();
        assert!(act(&mut ed, PageAction::Delete, None));
        assert!(ed.history_bytes() >= history + bg.heap_bytes());
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.history_bytes(), history);
    }

    #[test]
    fn page_operations_advance_both_revisions() {
        for action in PageAction::ALL {
            for page in [None, Some(0), Some(2)] {
                let mut ed = paged_editor(&[1, 2, 3], 1);
                let command = Command::Page(action, page);
                for command in [command, Command::Undo, Command::Redo] {
                    let before = ed.document_revision();
                    if !ed.apply(command) {
                        assert_eq!(ed.document_revision(), before);
                        break;
                    }
                    assert!(ed.document_revision() > before, "{action:?} {command:?}");
                    assert_eq!(ed.document_base_revision(), ed.document_revision());
                }
            }
        }
    }

    #[test]
    fn clear_other_page_keeps_locked_shapes() {
        let bg = background_image(4, 4, Vec2::ZERO, 1.0, [9, 9, 9, 255]);
        let mut ed = paged_editor(&[3, 1], 0);
        let kept = ids(&ed)[1];
        ed.view.selection = vec![kept];
        ed.apply(Command::LockSelection);
        ed.view.selection = vec![ids(&ed)[0]];
        ed.load_background(bg.clone());
        go(&mut ed, 1);
        let before = pages_of(&ed);

        assert!(act(&mut ed, PageAction::Clear, Some(0)));
        let after = pages_of(&ed);
        assert_eq!(counts_of(&ed), (vec![1, 1], 1));
        assert!(after.0[0].is_locked(kept));
        assert_eq!(after.0[0].background(), Some(&bg));

        // Undone and redone from the other page and from the page itself.
        for page in [1, 0] {
            go(&mut ed, page);
            assert!(ed.apply(Command::Undo));
            assert_eq!(pages_of(&ed), (before.0.clone(), page));
            assert!(ed.apply(Command::Redo));
            assert_eq!(pages_of(&ed), (after.0.clone(), page));
        }
        assert_eq!(ed.selection(), []);
    }

    #[test]
    fn clear_other_page_stays_in_its_history() {
        let mut ed = paged_editor(&[2, 1], 1);
        assert!(act(&mut ed, PageAction::Clear, Some(0)));
        draw_rect(&mut ed);
        assert!(ed.apply(Command::Undo));
        assert_eq!(counts_of(&ed), (vec![0, 1], 1));
        go(&mut ed, 0);
        assert!(ed.apply(Command::Undo));
        assert_eq!(counts_of(&ed), (vec![2, 1], 0));
    }

    #[test]
    fn clear_current_page_is_clear_all() {
        for page in [None, Some(1)] {
            let mut ed = paged_editor(&[1, 2, 3], 1);
            assert!(act(&mut ed, PageAction::Add, Some(2)));
            go(&mut ed, 1);
            let mut other = ed.clone();
            for (one, two) in [
                (Command::Page(PageAction::Clear, page), Command::ClearAll),
                (Command::Undo, Command::Undo),
            ] {
                assert!(ed.apply(one) && other.apply(two));
                assert_eq!(ed, other);
                assert_eq!(ed.document_revision(), other.document_revision());
                assert!(!ed.page_log.can_undo() && !ed.page_log.can_redo());
            }
        }
    }

    #[test]
    fn clear_page_without_unlocked_shapes_does_nothing() {
        let mut ed = paged_editor(&[2, 0], 0);
        ed.apply(Command::LockSelection);
        for current in [0, 1] {
            go(&mut ed, current);
            let before = ed.clone();
            for page in [None, Some(0), Some(1)] {
                assert!(!act(&mut ed, PageAction::Clear, page));
                assert_eq!(ed, before);
                assert!(!ed.page_log.can_undo());
            }
        }
    }

    #[test]
    fn page_operation_on_a_missing_page_does_nothing() {
        let mut ed = paged_editor(&[1, 2, 3], 1);
        let before = ed.clone();
        for action in PageAction::ALL {
            for page in [3, usize::MAX] {
                assert!(!act(&mut ed, action, Some(page)));
                assert_eq!(ed, before);
                assert_eq!(ed.take_notice(), None);
                assert!(!ed.page_log.can_undo());
            }
        }
    }

    #[test]
    fn page_operation_ends_the_gesture_and_the_open_text() {
        let mut ed = Editor::new();
        ed.apply(Command::SetTool(Tool::Rect));
        down(&mut ed, PointerButton::Left, 10.0, 10.0);
        move_to(&mut ed, 60.0, 50.0);
        assert!(act(&mut ed, PageAction::Add, None));
        up(&mut ed, PointerButton::Left, 60.0, 50.0);
        assert_eq!(counts_of(&ed), (vec![0, 0], 1));

        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "abc");
        assert!(act(&mut ed, PageAction::Add, None));
        assert!(ed.text_edit().is_none());
        assert_eq!(counts_of(&ed), (vec![1, 0], 1));
        assert!(ed.apply(Command::Undo));
        assert_eq!(counts_of(&ed), (vec![1], 0));
    }

    // ---- T113 shortcut sheet -------------------------------------------------

    /// Editor with a viewport and the shortcut sheet open.
    fn sheet_editor() -> Editor {
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        typed(&mut ed, "?");
        ed
    }

    #[test]
    fn sheet_question_mark_opens_on_the_first_page() {
        // Arrange
        let mut ed = Editor::new();
        assert!(ed.sheet().is_none());

        // Act
        let redraw = ed.handle(InputEvent::Char {
            ch: '?',
            mods: NONE,
        });

        // Assert
        assert!(redraw);
        assert_eq!(ed.sheet().map(sheet::Sheet::page), Some(0));
    }

    #[test]
    fn sheet_question_mark_and_escape_close() {
        // Arrange
        let mut ed = sheet_editor();

        // Act / Assert
        typed(&mut ed, "?");
        assert!(ed.sheet().is_none());
        typed(&mut ed, "?");
        assert!(ed.sheet().is_some());
        key(&mut ed, Key::Escape);
        assert!(ed.sheet().is_none());
    }

    #[test]
    fn sheet_question_mark_types_in_a_text_block() {
        // Arrange
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "a");

        // Act
        typed(&mut ed, "?");

        // Assert
        assert!(ed.sheet().is_none());
        assert_eq!(
            ed.text_edit().map(|e| e.text().to_owned()),
            Some("a?".to_owned())
        );
    }

    #[test]
    fn sheet_does_not_open_over_the_palette() {
        // Arrange
        let mut ed = palette_editor();

        // Act
        typed(&mut ed, "?");

        // Assert: the `?` went into the palette query.
        assert!(ed.sheet().is_none());
        assert_eq!(ed.palette().map(CommandPalette::query), Some("?"));
    }

    #[test]
    fn sheet_palette_chord_is_ignored_while_open() {
        // Arrange
        let mut ed = sheet_editor();

        // Act
        key_with(&mut ed, Key::P, CTRL_SHIFT);

        // Assert
        assert!(ed.palette().is_none());
        assert!(ed.sheet().is_some());
    }

    #[test]
    fn sheet_arrows_wrap_pages() {
        // Arrange
        let mut ed = sheet_editor();
        let page = |ed: &Editor| ed.sheet().map(sheet::Sheet::page);

        // Act / Assert
        key(&mut ed, Key::ArrowRight);
        assert_eq!(page(&ed), Some(1));
        key(&mut ed, Key::ArrowLeft);
        key(&mut ed, Key::ArrowLeft);
        assert_eq!(page(&ed), Some(sheet::pages().len() - 1));
        key(&mut ed, Key::ArrowRight);
        assert_eq!(page(&ed), Some(0));
    }

    #[test]
    fn sheet_digits_jump_to_a_topic() {
        // Arrange
        let mut ed = sheet_editor();

        // Act
        key(&mut ed, Key::Digit3);

        // Assert
        let topic = ed.sheet().map(|s| s.current().topic);
        assert_eq!(topic, Some(keymap::Topic::Edit));
    }

    #[test]
    fn sheet_digit_without_topic_is_ignored() {
        // Arrange
        let mut ed = sheet_editor();
        key(&mut ed, Key::ArrowRight);

        // Act
        key(&mut ed, Key::Digit9);
        key(&mut ed, Key::Digit0);

        // Assert
        assert_eq!(ed.sheet().map(sheet::Sheet::page), Some(1));
    }

    #[test]
    fn sheet_keys_and_pointer_do_not_reach_the_tools() {
        // Arrange
        let mut ed = sheet_editor();
        let before = ed.snapshot();

        // Act
        for k in [Key::R, Key::Tab, Key::Space, Key::Delete, Key::Enter] {
            key(&mut ed, k);
        }
        let pos = Vec2::new(100.0, 100.0);
        let end = Vec2::new(200.0, 160.0);
        ed.handle(InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        });
        ed.handle(InputEvent::PointerMove {
            pos: end,
            mods: NONE,
        });
        ed.handle(InputEvent::PointerUp {
            pos: end,
            button: PointerButton::Left,
            mods: NONE,
        });
        ed.handle(InputEvent::Scroll { pos, delta: 3.0 });

        // Assert
        assert!(ed.sheet().is_some());
        assert!(ed.document().is_empty());
        assert_eq!(ed.tool(), Tool::Pen);
        assert!(ed.active_gesture().is_none());
        assert!(ed.toolbar_visible());
        assert_eq!(ed.snapshot(), before);
    }

    #[test]
    fn sheet_ignores_commands_while_open() {
        // Arrange
        let mut ed = sheet_editor();

        // Act
        let changed = ed.apply(Command::SetTool(Tool::Rect));

        // Assert
        assert!(!changed);
        assert_eq!(ed.tool(), Tool::Pen);
        assert!(ed.sheet().is_some());
    }

    #[test]
    fn sheet_open_and_close_record_nothing() {
        // Arrange
        let mut ed = Editor::new();
        let before = ed.snapshot();

        // Act
        typed(&mut ed, "?");
        key(&mut ed, Key::ArrowRight);
        key(&mut ed, Key::Digit4);
        key(&mut ed, Key::Escape);

        // Assert
        assert!(!ed.can_undo());
        assert_eq!(ed.snapshot(), before);
    }

    fn background_image(
        width: u32,
        height: u32,
        origin: Vec2,
        scale: f32,
        fill: [u8; 4],
    ) -> crate::core::background::BackgroundImage {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&fill);
        }
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, width, height);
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
        crate::core::background::BackgroundImage::from_png(png, origin, scale)
            .unwrap_or_else(|err| panic!("background: {err}"))
    }

    /// T254 AC-5.
    #[test]
    fn image_pages_join_without_moving_the_user() {
        let image = || background_image(4, 4, Vec2::ZERO, 1.0, [200; 4]);
        let camera = Camera::new(Vec2::new(7.0, 8.0), 1.5);
        // Two pages with shapes, the second shown: before, at and after it.
        for (at, shown) in [(0, 2), (1, 2), (2, 1)] {
            let mut ed = paged_editor(&[1, 2], 1);
            ed.apply(Command::SetTool(Tool::Rect));
            down(&mut ed, PointerButton::Left, 300.0, 300.0);
            move_to(&mut ed, 400.0, 380.0);
            let before = (*ed.camera(), ed.selection().to_vec(), ed.active_gesture());
            assert!(before.2.is_some());
            let revision = ed.document_revision();

            assert!(ed.insert_image_page(at, image(), camera));

            let after = (*ed.camera(), ed.selection().to_vec(), ed.active_gesture());
            assert_eq!(after, before);
            assert_eq!((ed.page(), ed.page_count()), (shown, 3));
            assert!(ed.document_revision() > revision);
            let added = ed.page_document(at).and_then(Document::background);
            assert_eq!(added, Some(&image()));

            // The history is the one of the shapes, and the page has its view.
            up(&mut ed, PointerButton::Left, 400.0, 380.0);
            assert_eq!(ed.document().len(), 3);
            assert!(ed.apply(Command::Undo) && ed.apply(Command::Undo));
            assert_eq!((ed.document().len(), ed.page_count()), (1, 3));
            go(&mut ed, at);
            assert_eq!(*ed.camera(), camera);
            assert!(!ed.can_undo());
        }

        // A blank page, shown or not, takes the image; one with something not.
        for current in [0, 1] {
            let mut ed = paged_editor(&[1, 0], current);
            assert!(!ed.fill_blank_page(0, image(), camera), "it has a shape");
            assert!(!ed.fill_blank_page(2, image(), camera), "no such page");
            let revision = ed.document_revision();
            assert!(ed.fill_blank_page(1, image(), camera));
            assert!(ed.document_revision() > revision);
            assert!(!ed.fill_blank_page(1, image(), camera), "it has an image");
            assert_eq!((ed.page(), ed.page_count()), (current, 2));
            go(&mut ed, 1);
            assert_eq!(ed.background(), Some(&image()));
            // The user has not moved: the blank page shown takes the view too.
            assert_eq!(*ed.camera(), camera);
            assert!(!ed.can_undo());
        }

        // Refused: past the end, and at the limit.
        let mut ed = paged_editor(&[1], 0);
        assert!(!ed.insert_image_page(2, image(), camera));
        go(&mut ed, PAGE_LIMIT - 1);
        assert!(!ed.insert_image_page(0, image(), camera));
        assert_eq!(ed.page_count(), PAGE_LIMIT);
    }

    /// The first shape of the page shown: a locked text that is `heading`.
    fn assert_headed(ed: &Editor, heading: &str) -> Aabb {
        let Some((id, shape)) = ed.document().shapes().next() else {
            panic!("no heading {heading:?}");
        };
        assert!(
            matches!(shape, Shape::Text { text, .. } if text == heading),
            "{shape:?} is not {heading:?}"
        );
        assert!(ed.document().is_locked(id), "{heading:?} is not locked");
        shape.bounds()
    }

    /// T232 AC-3: the heading says which page it is, wherever the page goes.
    #[test]
    fn headed_page_is_found_by_its_heading() {
        // Arrange
        let mut ed = paged_editor(&[1], 0);
        assert_eq!(ed.page_with_heading("Q 1"), None);

        // Act
        let first = ed.add_headed_page("Q 1", None, Camera::default());
        let second = ed.add_headed_page("Q 2", None, Camera::default());

        // Assert: each is a new last page, and it is shown.
        assert_eq!((first, second), (Some(1), Some(2)));
        assert_eq!((ed.page(), ed.page_count()), (2, 3));
        assert_headed(&ed, "Q 2");
        for (heading, page) in [
            ("Q 1", Some(1)),
            ("Q 2", Some(2)),
            // Only the whole heading counts.
            ("Q", None),
            ("q 1", None),
            ("Q 1 ", None),
            ("Q 3", None),
        ] {
            assert_eq!(ed.page_with_heading(heading), page, "{heading:?}");
        }
        assert_eq!(ed.page(), 2, "looking for a page does not turn to it");

        // Act, Assert: the pages change places, and the headings go along.
        assert!(act(&mut ed, PageAction::MoveEarlier, Some(2)));
        assert_eq!(ed.page_with_heading("Q 2"), Some(1));
        assert_eq!(ed.page_with_heading("Q 1"), Some(2));

        // Act, Assert: a text that is not locked is not a heading.
        go(&mut ed, 2);
        assert!(ed.apply(Command::UnlockAll));
        assert_eq!(ed.page_with_heading("Q 1"), None);
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.page_with_heading("Q 1"), Some(2));

        // Act, Assert: of two pages with one heading, the first.
        assert_eq!(
            ed.add_headed_page("Q 1", None, Camera::default()),
            Some(3),
            "adding does not look for the heading"
        );
        assert_eq!(ed.page_with_heading("Q 1"), Some(2));
    }

    /// T232 AC-3: a blank drawing gets no empty first page, and undo leaves
    /// the page and its heading alone.
    #[test]
    fn headed_page_fills_a_blank_drawing_and_is_not_undone() {
        let image = background_image(4, 4, Vec2::new(10.0, 20.0), 1.0, [200; 4]);
        let camera = Camera::new(Vec2::new(7.0, 8.0), 1.5);
        for sheet in [None, Some(image)] {
            // Arrange
            let mut ed = Editor::new();
            let revision = ed.document_revision();

            // Act
            let page = ed.add_headed_page("Q 1", sheet.clone(), camera);

            // Assert
            assert_eq!((page, ed.page_count()), (Some(0), 1));
            assert!(ed.document_revision() > revision);
            assert_eq!(*ed.camera(), camera);
            assert_eq!(ed.background(), sheet.as_ref());
            let heading = assert_headed(&ed, "Q 1");
            if let Some(sheet) = &sheet {
                assert!(
                    heading.max.y <= sheet.bounds().min.y,
                    "{heading:?} is over the page"
                );
            }

            // Assert: undo takes back only what the user drew.
            assert!(!ed.can_undo() && !ed.apply(Command::Undo));
            ed.apply(Command::SetTool(Tool::Rect));
            down(&mut ed, PointerButton::Left, 300.0, 300.0);
            move_to(&mut ed, 400.0, 380.0);
            up(&mut ed, PointerButton::Left, 400.0, 380.0);
            assert_eq!(ed.document().len(), 2);
            assert!(ed.apply(Command::Undo));
            assert!(!ed.can_undo());
            assert_eq!((ed.document().len(), ed.page_count()), (1, 1));
            assert_headed(&ed, "Q 1");
        }

        // A blank page of a drawing with more pages is the user's.
        let mut ed = paged_editor(&[1, 0], 1);
        let page = ed.add_headed_page("Q 1", None, camera);
        assert_eq!((page, ed.page_count()), (Some(2), 3));

        // An open text is kept, so the drawing is not blank.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 50.0, "x");
        assert_eq!(ed.add_headed_page("Q 1", None, camera), Some(1));
        assert!(ed.text_edit().is_none());
        go(&mut ed, 0);
        assert_eq!(texts(&ed), ["x"]);

        // Refused, and nothing changes: no heading, or no room.
        let mut ed = Editor::new();
        for blank in ["", "  "] {
            assert_eq!(ed.add_headed_page(blank, None, camera), None);
        }
        assert!(ed.document().is_empty());
        go(&mut ed, PAGE_LIMIT - 1);
        go(&mut ed, 3);
        assert_eq!(ed.add_headed_page("Q 1", None, camera), None);
        assert_eq!((ed.page(), ed.page_count()), (3, PAGE_LIMIT));
        assert_eq!(ed.page_with_heading("Q 1"), None);
    }

    /// T254 AC-6.
    #[test]
    fn dark_paper_on_all_pages() {
        let image = background_image(4, 4, Vec2::ZERO, 1.0, [200; 4]);
        let mut ed = paged_editor(&[0, 1, 0], 1);
        for page in [0, 2] {
            assert!(ed.fill_blank_page(page, image.clone(), Camera::default()));
        }
        let dark = |ed: &Editor| {
            let is_dark = |page| {
                let image = ed.page_document(page).and_then(Document::background);
                image.map(crate::core::background::BackgroundImage::is_dark)
            };
            [0, 1, 2].map(is_dark)
        };
        assert!(!ed.set_dark_paper_on_all(false), "no change");
        assert!(ed.set_dark_paper_on_all(true));
        assert_eq!(dark(&ed), [Some(true), None, Some(true)]);
        assert_eq!(ed.page(), 1);
        assert!(!ed.set_dark_paper_on_all(true), "no change");

        // A step in the history of its own page.
        go(&mut ed, 2);
        assert!(ed.apply(Command::Undo));
        assert_eq!(dark(&ed), [Some(true), None, Some(false)]);
        assert!(!paged_editor(&[1, 0], 0).set_dark_paper_on_all(true));
    }

    #[test]
    fn editor_set_background_is_undoable_and_bumps_base_revision() {
        // Arrange
        let mut ed = Editor::new();
        let bg = background_image(4, 4, Vec2::ZERO, 1.0, [40, 80, 120, 255]);
        let rev0 = ed.document_revision();

        // Act: undoable set_background
        assert!(ed.set_background(Some(bg.clone())));
        let rev1 = ed.document_revision();

        // Assert: base revision advances with document revision (not append-only)
        assert_eq!(ed.background(), Some(&bg));
        assert!(rev1 > rev0);
        assert_eq!(ed.document_base_revision(), rev1);
        assert!(!ed.set_background(Some(bg.clone())));
        assert_eq!(ed.document_revision(), rev1);

        // Undo & Redo
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.background(), None);
        assert!(ed.document_revision() > rev1);
        assert_eq!(ed.document_base_revision(), ed.document_revision());

        assert!(ed.apply(Command::Redo));
        assert_eq!(ed.background(), Some(&bg));

        // load_background sets initial background without adding an undo entry
        let mut fresh = Editor::new();
        let fresh_rev = fresh.document_revision();
        fresh.load_background(bg.clone());
        assert_eq!(fresh.background(), Some(&bg));
        assert!(!fresh.can_undo());
        assert!(fresh.document_revision() > fresh_rev);
        assert_eq!(fresh.document_base_revision(), fresh.document_revision());
    }

    /// T252 AC-5.
    #[test]
    fn dark_paper_can_be_undone() {
        // Arrange
        let mut ed = Editor::new();
        assert!(!ed.set_dark_paper(true), "no image");
        assert!(!ed.can_undo());
        let light = background_image(4, 4, Vec2::ZERO, 1.0, [255; 4]);
        ed.load_background(light.clone());
        assert!(!ed.set_dark_paper(false), "no change");
        assert!(!ed.can_undo());
        let stamp = ed.page_stamp(0);

        // Act
        assert!(ed.set_dark_paper(true));

        // Assert: one undo entry, and the page looks different.
        assert_eq!(ed.background(), Some(&light.clone().with_dark(true)));
        assert_ne!(ed.page_stamp(0), stamp);
        assert!(!ed.set_dark_paper(true), "no change");
        assert!(ed.apply(Command::Undo));
        assert_eq!(ed.background(), Some(&light));
        assert!(!ed.can_undo());
        assert!(ed.apply(Command::Redo));
        assert!(
            ed.background()
                .is_some_and(crate::core::background::BackgroundImage::is_dark)
        );
        assert!(ed.set_dark_paper(false));
        assert_eq!(ed.background(), Some(&light));
    }

    #[test]
    fn editor_background_is_ignored_by_select_erase_fill_and_clear() {
        // Arrange
        let mut ed = editor_with(vec![rect(100.0, 100.0, 100.0, 100.0)]);
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        let bg = background_image(40, 30, Vec2::ZERO, 10.0, [220, 220, 220, 255]);
        ed.load_background(bg.clone());

        // SelectAll only selects the shape
        ed.apply(Command::SelectAll);
        assert_eq!(ed.selection().len(), 1);

        // Clicking and marquee-dragging over the background hits nothing
        ed.apply(Command::SetTool(Tool::Select));
        down(&mut ed, PointerButton::Left, 20.0, 20.0);
        up(&mut ed, PointerButton::Left, 20.0, 20.0);
        assert_eq!(ed.selection(), []);

        down(&mut ed, PointerButton::Left, 5.0, 5.0);
        move_to(&mut ed, 60.0, 60.0);
        up(&mut ed, PointerButton::Left, 60.0, 60.0);
        assert_eq!(ed.selection(), []);

        // Eraser across background leaves it intact
        ed.apply(Command::SetTool(Tool::Eraser));
        down(&mut ed, PointerButton::Left, 10.0, 10.0);
        move_to(&mut ed, 70.0, 70.0);
        up(&mut ed, PointerButton::Left, 70.0, 70.0);
        assert_eq!(ed.background(), Some(&bg));

        // Bucket fill on background does not alter or remove it
        ed.apply(Command::SetTool(Tool::Bucket));
        down(&mut ed, PointerButton::Left, 30.0, 30.0);
        up(&mut ed, PointerButton::Left, 30.0, 30.0);
        assert_eq!(ed.background(), Some(&bg));

        // ClearAll removes shapes but keeps the background
        ed.apply(Command::ClearAll);
        assert!(ed.document().is_empty());
        assert_eq!(ed.background(), Some(&bg));
    }

    // ---- T255 images ---------------------------------------------------------

    use crate::core::image::testkit::{data, data_of, image_shape};

    /// The shapes, bottom to top, with their ids and locks.
    fn contents(ed: &Editor) -> (Vec<(ShapeId, Shape)>, Vec<ShapeId>) {
        let doc = ed.document();
        (
            doc.shapes()
                .map(|(id, shape)| (id, shape.clone()))
                .collect(),
            doc.locked_ids().collect(),
        )
    }

    #[test]
    fn eraser_leaves_images() {
        for (tool, button) in [
            (Tool::Eraser, PointerButton::Left),
            (Tool::Select, PointerButton::Right),
        ] {
            // Arrange: a stroke on an image.
            let stroke = Shape::Stroke {
                points: vec![Vec2::new(200.0, 120.0), Vec2::new(200.0, 180.0)],
                widths: None,
                style: Style {
                    color: ColorId::INK,
                    width: 3.0,
                },
            };
            let image = image_shape(100.0, 100.0, 200.0, 100.0, &data(4, 2, 100));
            let mut ed = shape_text_editor(vec![image.clone(), stroke], tool);
            let erase = |ed: &mut Editor| {
                down(ed, button, 150.0, 150.0);
                move_to(ed, 200.0, 150.0);
                move_to(ed, 250.0, 150.0);
                up(ed, button, 250.0, 150.0);
            };

            // Act / Assert: only the stroke goes, and then nothing.
            erase(&mut ed);
            assert_eq!(only_shape(&ed), image, "{tool:?}");
            let revision = ed.document_revision();
            erase(&mut ed);
            assert_eq!(only_shape(&ed), image, "{tool:?}");
            assert_eq!(ed.document_revision(), revision, "{tool:?}");
        }
    }

    #[test]
    fn image_is_edited_like_any_shape() {
        // Arrange: a rectangle below an image; both or the image selected.
        let start = |both: bool| {
            let image = image_shape(20.0, 20.0, 40.0, 20.0, &data(4, 2, 100));
            let shapes = vec![rect(300.0, 100.0, 50.0, 50.0), image];
            let mut ed = shape_text_editor(shapes, Tool::Select);
            click(&mut ed, 30.0, 30.0);
            let all = ids(&ed);
            assert_eq!(ed.selection(), [all[1]]);
            if both {
                ed.view.selection = all;
            }
            ed
        };
        let undone = |ed: &mut Editor, before: &(Vec<(ShapeId, Shape)>, Vec<ShapeId>)| {
            let after = contents(ed);
            assert_ne!(after, *before);
            assert!(ed.apply(Command::Undo));
            assert_eq!(contents(ed), *before);
            assert!(ed.apply(Command::Redo));
            assert_eq!(contents(ed), after);
        };

        // Act / Assert: move.
        let mut ed = start(false);
        let before = contents(&ed);
        down(&mut ed, PointerButton::Left, 30.0, 30.0);
        move_to(&mut ed, 60.0, 50.0);
        up(&mut ed, PointerButton::Left, 60.0, 50.0);
        let bounds = contents(&ed).0[1].1.bounds();
        assert!(bounds.min.approx_eq(Vec2::new(50.0, 40.0), 1e-3));
        undone(&mut ed, &before);

        for (command, both, count) in [
            (Command::Align(Side::Left), true, 2),
            (Command::SelectionToBottom, false, 2),
            (Command::Duplicate, false, 3),
            (Command::DeleteSelection, false, 1),
            (Command::LockSelection, false, 2),
        ] {
            let mut ed = start(both);
            let before = contents(&ed);
            assert!(ed.apply(command), "{command:?}");
            assert_eq!(ids(&ed).len(), count, "{command:?}");
            undone(&mut ed, &before);
        }

        // Locked, a click does not reach it until it is unlocked.
        let mut ed = start(false);
        let all = ids(&ed);
        ed.apply(Command::LockSelection);
        click(&mut ed, 30.0, 30.0);
        assert_eq!(ed.selection(), []);
        let before = contents(&ed);
        assert!(ed.apply(Command::UnlockAll));
        undone(&mut ed, &before);
        click(&mut ed, 200.0, 300.0);
        click(&mut ed, 30.0, 30.0);
        assert_eq!(ed.selection(), [all[1]]);
        ed.apply(Command::SelectionToBottom);
        assert_eq!(ids(&ed), [all[1], all[0]]);
    }

    #[test]
    fn colour_width_and_fill_leave_images_alone() {
        // Arrange: an image on a rectangle.
        let image = image_shape(20.0, 20.0, 40.0, 20.0, &data(4, 2, 100));
        let shapes = vec![rect(0.0, 0.0, 100.0, 100.0), image.clone()];
        let mut ed = shape_text_editor(shapes, Tool::Select);
        click(&mut ed, 30.0, 30.0);
        let before = contents(&ed);

        // Act / Assert
        for command in [
            Command::SetColor(ColorId::new(2).unwrap_or(ColorId::INK)),
            Command::WidthUp,
            Command::WidthDown,
        ] {
            ed.apply(command);
            assert_eq!(contents(&ed), before, "{command:?}");
        }
        ed.apply(Command::SetTool(Tool::Bucket));
        click(&mut ed, 30.0, 30.0);
        let after = contents(&ed).0;
        assert!(after[0].1.fill().is_some(), "the rectangle is filled");
        assert_eq!(after[1].1, image);
    }

    #[test]
    fn background_becomes_a_locked_image() {
        use crate::core::background::{BackgroundImage, PageSource};
        let source = PageSource {
            name: "a.pdf".to_owned(),
            page: 3,
        };
        for locked in [true, false] {
            // Arrange: 4 × 3 pixels at scale 10, below a rectangle.
            let png = data(4, 3, 100).png_bytes().to_vec();
            let origin = Vec2::new(10.0, 20.0);
            let page = BackgroundImage::from_png_with_locked(png, origin, 10.0, locked)
                .unwrap_or_else(|err| panic!("{err}"))
                .with_dark(true)
                .with_source(Some(source.clone()));
            let mut ed = editor_with(vec![rect(0.0, 0.0, 50.0, 50.0)]);
            ed.load_background(page.clone());
            let before = contents(&ed);

            // Act
            assert!(ed.background_to_image());

            // Assert: the image is at the back, and nothing else changed.
            assert_eq!(ed.background(), None);
            assert_eq!(ed.document_base_revision(), ed.document_revision());
            let after = contents(&ed);
            assert_eq!(after.0.len(), 2);
            assert_eq!(after.0[1], before.0[0]);
            let (id, image) = &after.0[0];
            assert_eq!(after.1, [*id]);
            assert_eq!(image.bounds(), page.bounds());
            assert!(data_of(image).shares(page.data()));
            let Shape::Image {
                crop,
                dark,
                source: from,
                ..
            } = image
            else {
                panic!("{image:?}");
            };
            assert_eq!(*crop, crate::core::image::Crop::FULL);
            assert!(*dark);
            assert_eq!(from.as_deref(), Some(&source));

            // One step back, and again.
            assert!(ed.apply(Command::Undo));
            assert_eq!(ed.background(), Some(&page));
            assert_eq!(contents(&ed), before);
            assert!(ed.apply(Command::Redo));
            assert_eq!(ed.background(), None);
            assert_eq!(contents(&ed), after);
        }
    }

    // ---- T257 crop, dark paper and unlock --------------------------------------

    fn crop_of(min: (f32, f32), max: (f32, f32)) -> crate::core::image::Crop {
        crate::core::image::Crop::new(Vec2::new(min.0, min.1), Vec2::new(max.0, max.1))
            .unwrap_or_else(|| panic!("{min:?} {max:?}"))
    }

    #[test]
    fn crop_image_keeps_the_scale() {
        // Arrange: a dark image of 40 × 20 with a source, below a rectangle.
        let mut image = image_shape(20.0, 20.0, 40.0, 20.0, &data(4, 2, 100));
        if let Shape::Image { dark, source, .. } = &mut image {
            *dark = true;
            *source = Some(std::sync::Arc::new(crate::core::background::PageSource {
                name: "a.pdf".to_owned(),
                page: 3,
            }));
        }
        let shapes = vec![image, rect(300.0, 100.0, 50.0, 50.0)];
        let mut ed = shape_text_editor(shapes, Tool::Select);
        let id = ids(&ed)[0];

        // The second crop starts from the first one.
        for (crop, min, max) in [
            (
                crop_of((0.25, 0.5), (0.75, 1.0)),
                (30.0, 30.0),
                (50.0, 40.0),
            ),
            (crop_of((0.5, 0.0), (1.0, 0.5)), (40.0, 20.0), (60.0, 30.0)),
        ] {
            let before = contents(&ed);

            // Act
            assert!(ed.crop_image(id, crop));

            // Assert: only the box and the crop changed.
            let after = contents(&ed);
            let bounds = after.0[0].1.bounds();
            assert!(bounds.min.approx_eq(Vec2::new(min.0, min.1), 1e-3));
            assert!(bounds.max.approx_eq(Vec2::new(max.0, max.1), 1e-3));
            let mut expected = before.clone();
            if let Shape::Image {
                a, b, crop: old, ..
            } = &mut expected.0[0].1
            {
                (*a, *b, *old) = (bounds.min, bounds.max, crop);
            }
            assert_eq!(after, expected);

            // One step back, and again.
            assert!(ed.apply(Command::Undo));
            assert_eq!(contents(&ed), before);
            assert!(ed.apply(Command::Redo));
            assert_eq!(contents(&ed), after);

            // The same crop is no change.
            let revision = ed.document_revision();
            assert!(!ed.crop_image(id, crop));
            assert_eq!(ed.document_revision(), revision);
        }

        // Act / Assert: an unknown id, another shape and a locked image.
        let crop = crate::core::image::Crop::FULL;
        let other = ids(&ed)[1];
        ed.view.selection = vec![id];
        assert!(ed.apply(Command::LockSelection));
        let before = contents(&ed);
        for refused in [ShapeId(u64::MAX), other, id] {
            assert!(!ed.crop_image(refused, crop), "{refused:?}");
        }
        assert_eq!(contents(&ed), before);

        // Act / Assert: the whole image would not be finite.
        let mut huge = image_shape(0.0, 0.0, 1e38, 10.0, &data(4, 2, 100));
        if let Shape::Image { crop, .. } = &mut huge {
            *crop = crop_of((0.5, 0.0), (0.51, 1.0));
        }
        let mut ed = editor_with(vec![huge]);
        let before = contents(&ed);
        assert!(!ed.crop_image(ids(&ed)[0], crop));
        assert_eq!(contents(&ed), before);
    }

    #[test]
    fn set_image_dark_is_one_undo() {
        // Arrange
        let image = image_shape(20.0, 20.0, 40.0, 20.0, &data(4, 2, 100));
        let shapes = vec![image, rect(300.0, 100.0, 50.0, 50.0)];
        let mut ed = shape_text_editor(shapes, Tool::Select);
        let all = ids(&ed);
        let is_dark = |ed: &Editor| matches!(contents(ed).0[0].1, Shape::Image { dark: true, .. });
        let light = contents(&ed);

        // Act / Assert: on, back and again.
        assert!(!ed.set_image_dark(all[0], false), "it is light");
        assert!(ed.set_image_dark(all[0], true));
        assert!(is_dark(&ed));
        assert!(!ed.set_image_dark(all[0], true), "it is dark");
        assert!(ed.apply(Command::Undo));
        assert_eq!(contents(&ed), light);
        assert!(ed.apply(Command::Redo));
        assert!(is_dark(&ed));

        // Act / Assert: an unknown id, another shape and a locked image.
        ed.view.selection = vec![all[0]];
        assert!(ed.apply(Command::LockSelection));
        for refused in [ShapeId(u64::MAX), all[1], all[0]] {
            assert!(!ed.set_image_dark(refused, false), "{refused:?}");
        }
        assert!(is_dark(&ed));
    }

    #[test]
    fn unlock_image_selects_it() {
        // Arrange: two images and a rectangle, all locked, and the pen.
        let image = |x| image_shape(x, 20.0, 40.0, 20.0, &data(4, 2, 100));
        let shapes = vec![image(20.0), image(100.0), rect(300.0, 100.0, 50.0, 50.0)];
        let mut ed = shape_text_editor(shapes, Tool::Select);
        let all = ids(&ed);
        ed.view.selection.clone_from(&all);
        assert!(ed.apply(Command::LockSelection));
        ed.apply(Command::SetTool(Tool::Pen));
        let before = contents(&ed);

        // Act / Assert: neither an unknown id nor another shape.
        for refused in [ShapeId(u64::MAX), all[2]] {
            assert!(!ed.unlock_image(refused), "{refused:?}");
        }
        assert_eq!((contents(&ed), ed.tool()), (before.clone(), Tool::Pen));

        // Act
        assert!(ed.unlock_image(all[0]));

        // Assert: only that image is unlocked and selected.
        assert_eq!(ed.tool(), Tool::Select);
        assert_eq!(ed.selection(), [all[0]]);
        assert_eq!(contents(&ed), (before.0.clone(), vec![all[1], all[2]]));
        assert!(!ed.unlock_image(all[0]), "it is unlocked");
        assert!(ed.apply(Command::Undo));
        assert_eq!(contents(&ed), before);
    }

    /// T263 AC-3.
    #[test]
    fn unlock_shape_frees_any_kind_in_one_step() {
        // Arrange: a rectangle and an image locked, a rectangle free.
        let shapes = vec![
            rect(0.0, 0.0, 50.0, 50.0),
            image_shape(100.0, 0.0, 40.0, 20.0, &data(4, 2, 100)),
            rect(200.0, 0.0, 50.0, 50.0),
        ];
        for (freed, kept) in [(0, 1), (1, 0)] {
            let mut ed = locked_editor(shapes.clone(), &[0, 1], Tool::Pen);
            let all = ids(&ed);
            let before = contents(&ed);

            // Act / Assert: an unknown id and a free shape record nothing.
            for refused in [ShapeId(u64::MAX), all[2]] {
                assert!(!ed.unlock_shape(refused), "{refused:?}");
            }
            assert_eq!((contents(&ed), ed.tool()), (before.clone(), Tool::Pen));

            // Act
            assert!(ed.unlock_shape(all[freed]));

            // Assert: only that shape is free and selected; one undo step.
            assert_eq!(ed.tool(), Tool::Select);
            assert_eq!(ed.selection(), [all[freed]]);
            assert_eq!(locked(&ed), vec![all[kept]]);
            assert!(ed.apply(Command::Undo));
            assert_eq!(contents(&ed), before);
        }
    }

    /// T263 AC-3.
    #[test]
    fn paste_at_centres_on_the_point() {
        // The centre of the joint box of the selected shapes.
        let centre = |ed: &Editor| {
            ed.selection()
                .iter()
                .filter_map(|&id| ed.document().get(id).map(Shape::bounds))
                .reduce(|a, b| a.union(&b))
                .map(|bounds| bounds.center())
        };
        let near = |found: Option<Vec2>, at: Vec2| found.is_some_and(|c| c.approx_eq(at, 0.01));

        // Arrange: a view that is moved, so that world and screen differ, and
        // the cursor somewhere else.
        let mut ed = shape_text_editor(three_rects(), Tool::Select);
        ed.view.camera.zoom_at(Vec2::ZERO, 2.0);
        ed.view.camera.pan_by_screen(Vec2::new(120.0, -45.0));
        let cursor = Vec2::new(30.0, 40.0);
        ed.handle(InputEvent::PointerMove {
            pos: cursor,
            mods: Modifiers::NONE,
        });
        let cursor = ed.camera().screen_to_world(cursor);
        let at = Vec2::new(700.0, -300.0);
        assert!(!ed.paste_at(at), "nothing was copied");
        ed.view.selection = ids(&ed)[..2].to_vec();
        ed.apply(Command::Copy);
        let before = contents(&ed);
        assert!(!ed.paste_at(Vec2::new(f32::NAN, 0.0)));
        assert_eq!(contents(&ed), before);

        // Act
        assert!(ed.paste_at(at));

        // Assert: both copies, selected, around the point.
        assert_eq!(ed.document().len(), 5);
        assert_eq!(ed.selection().len(), 2);
        assert!(near(centre(&ed), at), "{:?}", centre(&ed));

        // The cursor did not change: the usual paste still goes there.
        assert!(ed.apply(Command::Paste));
        assert!(near(centre(&ed), cursor), "{:?}", centre(&ed));

        // Each paste is one undo step.
        assert!(ed.apply(Command::Undo));
        assert!(ed.apply(Command::Undo));
        assert_eq!(contents(&ed), before);
    }

    /// T259 AC-5.
    #[test]
    fn insert_image_is_one_undo() {
        use crate::core::geom::Aabb;

        let image = background_image(4, 2, Vec2::ZERO, 1.0, [100; 4]).with_dark(true);
        let (a, b) = (Vec2::new(20.0, 30.0), Vec2::new(60.0, 50.0));
        for locked in [false, true] {
            // Arrange: a selected rectangle, then another one half drawn.
            let shapes = vec![rect(300.0, 100.0, 50.0, 50.0)];
            let mut ed = shape_text_editor(shapes, Tool::Rect);
            down(&mut ed, PointerButton::Left, 400.0, 300.0);
            move_to(&mut ed, 500.0, 400.0);
            assert!(ed.active_gesture().is_some());
            ed.view.selection = ids(&ed);
            let (before, undos) = (contents(&ed), ed.history.undo_len());

            // Act / Assert: a box with no area or no end changes nothing.
            let far = Vec2::new(f32::INFINITY, 50.0);
            for max in [a, Vec2::new(60.0, 30.0), Vec2::new(f32::NAN, 50.0), far] {
                let bounds = Aabb { min: a, max };
                assert_eq!(ed.insert_image(&image, bounds, locked), None, "{max:?}");
            }
            assert_eq!((contents(&ed), ed.tool()), (before.clone(), Tool::Rect));
            assert_eq!(ed.history.undo_len(), undos);
            assert!(ed.active_gesture().is_some());

            // Act
            let bounds = Aabb::from_corners(a, b);
            let Some(id) = ed.insert_image(&image, bounds, locked) else {
                panic!("not inserted, locked {locked}");
            };

            // Assert: on top, and the half drawn rectangle is gone.
            let shape = Shape::Image {
                a,
                b,
                data: image.data().clone(),
                crop: crate::core::image::Crop::FULL,
                dark: true,
                source: None,
            };
            let mut after = before.clone();
            after.0.push((id, shape));
            after.1.extend(locked.then_some(id));
            assert_eq!(contents(&ed), after);
            assert_eq!(ed.active_gesture(), None);
            let (tool, selected) = if locked {
                (Tool::Rect, vec![])
            } else {
                (Tool::Select, vec![id])
            };
            assert_eq!((ed.tool(), ed.selection()), (tool, &selected[..]));

            // Act / Assert: one step back and forth.
            assert_eq!(ed.history.undo_len(), undos + 1);
            assert!(ed.apply(Command::Undo));
            assert_eq!(contents(&ed), before);
            assert!(ed.apply(Command::Redo));
            assert_eq!(contents(&ed), after);
        }
    }

    /// T261 AC-1.
    #[test]
    fn copied_text_joins_text_shapes_in_z_order() {
        let mut ed = shape_text_editor(vec![rect(300.0, 100.0, 50.0, 50.0)], Tool::Select);
        assert_eq!(ed.copied_text(), None);
        ed.apply(Command::SelectAll);
        ed.apply(Command::Copy);
        assert_eq!(ed.copied_text(), None, "no text shape");

        // The order of the page, not the one of the selection.
        for (y, text) in [(400.0, "one\ntwo"), (50.0, "ação")] {
            assert!(ed.insert_text(text, Vec2::new(100.0, y)).is_some());
        }
        ed.view.selection = ids(&ed).into_iter().rev().collect();
        ed.apply(Command::Copy);
        assert_eq!(ed.copied_text().as_deref(), Some("one\ntwo\nação"));
    }

    /// T261 AC-1.
    #[test]
    fn copy_and_cut_report_copied_only_when_something_was_taken() {
        for command in [Command::Copy, Command::Cut] {
            let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 9.0, 9.0)], Tool::Select);
            ed.apply(command);
            assert!(!ed.take_effects().contains(&Effect::Copied));
            ed.apply(Command::SelectAll);
            ed.apply(command);
            assert_eq!(ed.take_effects(), [Effect::Copied], "{command:?}");
        }
    }

    /// T261 AC-1.
    #[test]
    fn inserted_text_is_centred_selected_and_one_undo_step() {
        // Arrange
        let mut ed = shape_text_editor(vec![rect(0.0, 0.0, 9.0, 9.0)], Tool::Pen);
        let (before, undos) = (contents(&ed), ed.history.undo_len());
        let center = Vec2::new(200.0, 150.0);

        // Act / Assert: nothing to insert, or nowhere.
        for (text, at) in [
            ("", center),
            (" \n\t", center),
            ("a", Vec2::new(f32::NAN, 0.0)),
            ("a", Vec2::new(0.0, f32::INFINITY)),
        ] {
            assert_eq!(ed.insert_text(text, at), None, "{text:?} {at:?}");
        }
        assert_eq!((contents(&ed), ed.tool()), (before.clone(), Tool::Pen));

        // Act
        let id = ed.insert_text("one\ntwo", center);

        // Assert
        assert_eq!((id, ed.selection()), (Some(ids(&ed)[1]), &ids(&ed)[1..]));
        assert_eq!(
            (ed.tool(), ed.history.undo_len()),
            (Tool::Select, undos + 1)
        );
        let found = ed.selection_bounds().map(|bounds| bounds.center());
        assert!(
            found.is_some_and(|at| (at - center).length() < 0.5),
            "{found:?}"
        );
        assert!(ed.apply(Command::Undo));
        assert_eq!(contents(&ed), before);

        // Act / Assert: an open text keeps the page as it is.
        let mut ed = text_editor();
        place(&mut ed, 100.0, 100.0, "ab");
        assert_eq!(ed.insert_text("x", center), None);
        assert_eq!(editing(&ed).as_deref(), Some("ab"));
    }

    /// T259 AC-1.
    #[test]
    fn has_copied_follows_the_clipboard() {
        let mut ed = shape_text_editor(vec![rect(300.0, 100.0, 50.0, 50.0)], Tool::Select);
        assert!(!ed.has_copied());
        ed.apply(Command::Copy);
        assert!(!ed.has_copied(), "nothing was selected");
        ed.apply(Command::SelectAll);
        ed.apply(Command::Copy);
        assert!(ed.has_copied());
        ed.apply(Command::DeleteSelection);
        assert!(ed.has_copied(), "the copy outlives the shape");
    }

    #[test]
    fn page_without_background_makes_no_image() {
        let mut ed = Editor::new();
        assert!(!ed.background_to_image());
        assert!(!ed.can_undo());
        assert!(ed.document().is_empty());
    }

    #[test]
    fn snapshot_keeps_an_image_only_in_the_clipboard() {
        let mut ed = Editor::new();
        let image = image_shape(0.0, 0.0, 40.0, 20.0, &data(4, 2, 100));
        ed.clipboard = Clipboard::from_shapes(vec![image.clone(), image]);
        let text = ed.snapshot().to_text();
        assert_eq!(ed.snapshot_version(), 4);
        assert_eq!(text.matches("image-data").count(), 1, "{text}");
        let loaded = crate::core::snapshot::Snapshot::parse(&text);
        assert_eq!(loaded, Ok(ed.snapshot()));
    }

    #[test]
    fn editor_background_is_per_page() {
        // Arrange
        let mut ed = Editor::new();
        let bg0 = background_image(2, 2, Vec2::ZERO, 1.0, [255, 0, 0, 255]);
        let bg1 = background_image(3, 2, Vec2::new(5.0, 5.0), 2.0, [0, 0, 255, 255]);

        // Act
        assert!(ed.set_background(Some(bg0.clone())));
        go(&mut ed, 1);
        assert_eq!(ed.background(), None);
        assert!(ed.set_background(Some(bg1.clone())));

        // Assert
        go(&mut ed, 0);
        assert_eq!(ed.background(), Some(&bg0));
        go(&mut ed, 1);
        assert_eq!(ed.background(), Some(&bg1));
        go(&mut ed, 2);
        assert_eq!(ed.background(), None);
    }

    #[test]
    fn editor_fit_view_and_minimap_include_background_bounds() {
        // Arrange: background only, no shapes
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(800.0, 600.0),
        });
        let bg = background_image(40, 30, Vec2::new(100.0, 200.0), 10.0, [180, 180, 180, 255]);
        ed.load_background(bg.clone());

        // Act / Assert: minimap content_bounds sees the background
        let bg_only = crate::core::minimap::content_bounds(ed.document());
        assert_eq!(bg_only, Some(bg.bounds()));

        // Act / Assert: FitView frames the background bounds
        assert!(ed.apply(Command::FitView));
        let cam = ed.camera();
        let min = cam.world_to_screen(bg.bounds().min);
        let max = cam.world_to_screen(bg.bounds().max);
        assert!(min.x >= 0.0 && min.y >= 0.0, "{min:?}");
        assert!(max.x <= 800.0 && max.y <= 600.0, "{max:?}");
        assert!(((min + max) * 0.5).approx_eq(Vec2::new(400.0, 300.0), 1e-2));

        // Adding a shape outside the background unions both bounds
        let shape = rect(900.0, 100.0, 100.0, 100.0);
        let expected = bg.bounds().union(&shape.bounds());
        let tx = tx_insert(&mut ed.doc, vec![shape]);
        assert!(ed.history.commit(&mut ed.doc, tx).is_ok());
        assert_eq!(
            crate::core::minimap::content_bounds(ed.document()),
            Some(expected)
        );
    }

    // ---- T283 stroke times -------------------------------------------------

    /// A pen stroke through `path`, with the clock at `pressed` for the press
    /// and at `released` for the release, then recording off. Returns the id
    /// of the topmost shape.
    fn timed_path(
        ed: &mut Editor,
        path: &[Vec2],
        pressed: Option<u64>,
        released: Option<u64>,
    ) -> ShapeId {
        let (first, last) = (path[0], path[path.len() - 1]);
        ed.apply(Command::SetTool(Tool::Pen));
        ed.set_wall_clock(pressed);
        down(ed, PointerButton::Left, first.x, first.y);
        for p in path {
            move_to(ed, p.x, p.y);
        }
        ed.set_wall_clock(released);
        up(ed, PointerButton::Left, last.x, last.y);
        ed.set_wall_clock(None);
        ids(ed).last().copied().unwrap_or(ShapeId(u64::MAX))
    }

    /// [`timed_path`] along a level line at `y`, from x 100 to 300.
    fn timed_line(ed: &mut Editor, y: f32, start: u64, end: u64) -> ShapeId {
        let path = [100.0, 200.0, 300.0].map(|x| Vec2::new(x, y));
        timed_path(ed, &path, Some(start), Some(end))
    }

    fn times_of(ed: &Editor, id: ShapeId) -> Option<(u64, u64)> {
        ed.document()
            .stroke_times(id)
            .map(|times| (times.start_ms(), times.end_ms()))
    }

    /// Selects only `id` and removes it.
    fn delete(ed: &mut Editor, id: ShapeId) {
        ed.view.selection = vec![id];
        assert!(ed.apply(Command::DeleteSelection));
    }

    /// AC-1.
    #[test]
    fn stroke_times_only_while_recording() {
        // Off by default.
        let mut ed = Editor::new();
        let path = [Vec2::new(100.0, 50.0), Vec2::new(300.0, 50.0)];
        ed.apply(Command::SetTool(Tool::Pen));
        down(&mut ed, PointerButton::Left, 100.0, 50.0);
        move_to(&mut ed, 300.0, 50.0);
        up(&mut ed, PointerButton::Left, 300.0, 50.0);
        let plain = ids(&ed)[0];
        assert_eq!(times_of(&ed, plain), None);

        // On, then off again.
        let timed = timed_line(&mut ed, 100.0, 1_000, 1_850);
        assert_eq!(times_of(&ed, timed), Some((1_000, 1_850)));
        let later = timed_path(&mut ed, &path, None, None);
        assert_eq!(times_of(&ed, later), None);
        assert_eq!(times_of(&ed, plain), None);
        assert_eq!(ed.document().erased_ms(), 0);

        // A cancelled stroke leaves nothing.
        ed.set_wall_clock(Some(3_000));
        down(&mut ed, PointerButton::Left, 100.0, 150.0);
        move_to(&mut ed, 300.0, 150.0);
        ed.set_wall_clock(Some(4_000));
        assert!(ed.apply(Command::Cancel));
        up(&mut ed, PointerButton::Left, 300.0, 150.0);
        assert_eq!(ids(&ed), [plain, timed, later]);
        assert_eq!(ed.document().erased_ms(), 0);

        // Nor do the other tools.
        for tool in [
            Tool::Line,
            Tool::Arrow,
            Tool::Rect,
            Tool::Ellipse,
            Tool::Grid,
        ] {
            ed.apply(Command::SetTool(tool));
            let before = ids(&ed).len();
            ed.set_wall_clock(Some(5_000));
            down(&mut ed, PointerButton::Left, 400.0, 300.0);
            move_to(&mut ed, 560.0, 420.0);
            ed.set_wall_clock(Some(6_000));
            up(&mut ed, PointerButton::Left, 560.0, 420.0);
            let all = ids(&ed);
            assert_eq!(all.len(), before + 1, "{tool:?}");
            assert_eq!(times_of(&ed, all[before]), None, "{tool:?}");
            assert_eq!(ed.document().erased_ms(), 0, "{tool:?}");
        }
        assert_eq!(times_of(&ed, timed), Some((1_000, 1_850)));
    }

    /// AC-1.
    #[test]
    fn stroke_times_need_both_ends_and_never_go_back() {
        use crate::core::document::MAX_TIME_MS;
        let path = [Vec2::new(100.0, 100.0), Vec2::new(300.0, 100.0)];
        for (pressed, released, expected) in [
            (Some(5_000), Some(5_400), Some((5_000, 5_400))),
            (Some(5_000), Some(5_000), Some((5_000, 5_000))),
            (Some(5_000), Some(4_000), Some((5_000, 5_000))),
            (Some(0), Some(MAX_TIME_MS), Some((0, MAX_TIME_MS))),
            (Some(5_000), None, None),
            (None, Some(5_000), None),
            (Some(5_000), Some(MAX_TIME_MS + 1), None),
            (Some(u64::MAX), Some(u64::MAX), None),
        ] {
            // Act
            let mut ed = Editor::new();
            let id = timed_path(&mut ed, &path, pressed, released);

            // Assert
            let what = format!("{pressed:?} {released:?}");
            assert_eq!(times_of(&ed, id), expected, "{what}");
            delete(&mut ed, id);
            let spent = expected.map_or(0, |(start, end)| end - start);
            assert_eq!(ed.document().erased_ms(), spent, "{what}");
        }
    }

    /// AC-2.
    #[test]
    fn stroke_times_survive_edits_and_undo() {
        // Arrange
        let mut ed = Editor::new();
        let a = timed_line(&mut ed, 100.0, 1_000, 1_400);
        let b = timed_line(&mut ed, 200.0, 2_000, 2_900);
        let kept = |ed: &Editor, what: &str| {
            assert_eq!(times_of(ed, a), Some((1_000, 1_400)), "{what}");
            assert_eq!(times_of(ed, b), Some((2_000, 2_900)), "{what}");
            assert_eq!(ed.document().erased_ms(), 0, "{what}");
        };
        kept(&ed, "drawn");

        // Act / Assert
        let drawn = ed.document().clone();
        ed.apply(Command::SetTool(Tool::Select));
        ed.apply(Command::SelectAll);
        down(&mut ed, PointerButton::Left, 200.0, 100.0);
        move_to(&mut ed, 230.0, 160.0);
        up(&mut ed, PointerButton::Left, 230.0, 160.0);
        assert_ne!(*ed.document(), drawn, "the drag moves them");
        kept(&ed, "moved");
        for command in [Command::ScaleUp, Command::WidthUp] {
            ed.view.selection = vec![a, b];
            assert!(ed.apply(command), "{command:?}");
            kept(&ed, "changed");
        }
        ed.view.selection = vec![b];
        assert!(ed.apply(Command::SelectionToBottom));
        assert_eq!(ids(&ed), [b, a]);
        kept(&ed, "restacked");
        ed.view.selection = vec![a, b];
        assert!(ed.apply(Command::LockSelection));
        kept(&ed, "locked");

        // Undo to the empty page and redo to the end.
        while ed.apply(Command::Undo) {}
        assert!(ed.document().is_empty());
        assert_eq!(times_of(&ed, a), None);
        assert_eq!(ed.document().erased_ms(), 1_300, "undone writing counts");
        while ed.apply(Command::Redo) {}
        assert_eq!(ids(&ed), [b, a]);
        kept(&ed, "redone");
    }

    /// AC-2.
    #[test]
    fn copies_have_no_stroke_times() {
        // Arrange
        let mut ed = Editor::new();
        let a = timed_line(&mut ed, 100.0, 1_000, 1_400);
        let only_a = |ed: &Editor, count: usize, what: &str| {
            let all = ids(ed);
            assert_eq!(all.len(), count, "{what}");
            for id in all {
                let expected = (id == a).then_some((1_000, 1_400));
                assert_eq!(times_of(ed, id), expected, "{what}");
            }
        };

        // Act / Assert: duplicate, copy and paste.
        ed.view.selection = vec![a];
        assert!(ed.apply(Command::Duplicate));
        only_a(&ed, 2, "duplicated");
        ed.view.selection = vec![a];
        ed.apply(Command::Copy);
        assert!(ed.apply(Command::Paste));
        only_a(&ed, 3, "pasted");
        assert_eq!(ed.document().erased_ms(), 0);

        // After a cut the time stays in the total, and is not in the paste.
        ed.view.selection = vec![a];
        assert!(ed.apply(Command::Cut));
        assert_eq!(ed.document().erased_ms(), 400);
        assert!(ed.apply(Command::Paste));
        only_a(&ed, 3, "cut and pasted");
        assert!(!ids(&ed).contains(&a));
        assert_eq!(ed.document().erased_ms(), 400);
        assert!(ed.apply(Command::Undo));
        assert!(ed.apply(Command::Undo));
        only_a(&ed, 3, "cut undone");
        assert_eq!(ed.document().erased_ms(), 0);

        // A duplicated page starts from nothing.
        let b = timed_line(&mut ed, 200.0, 2_000, 2_900);
        delete(&mut ed, b);
        assert!(act(&mut ed, PageAction::Duplicate, None));
        assert_eq!((ed.page(), ids(&ed).len()), (1, 3));
        assert!(ids(&ed).iter().all(|&id| times_of(&ed, id).is_none()));
        assert_eq!(ed.document().erased_ms(), 0);
        go(&mut ed, 0);
        only_a(&ed, 3, "the page it came from");
        assert_eq!(ed.document().erased_ms(), 900);

        // A deleted page takes its times along, and undo brings them back.
        assert!(act(&mut ed, PageAction::Delete, None));
        assert_eq!(ed.document().erased_ms(), 0);
        assert!(ed.apply(Command::Undo));
        only_a(&ed, 3, "page brought back");
        assert_eq!(ed.document().erased_ms(), 900);
    }

    /// AC-4.
    #[test]
    fn erased_strokes_leave_their_writing_time() {
        use crate::core::document::MAX_TIME_MS;
        // Arrange
        let mut ed = Editor::new();
        let a = timed_line(&mut ed, 100.0, 1_000, 1_400);
        let b = timed_line(&mut ed, 200.0, 2_000, 2_900);
        let path = [Vec2::new(100.0, 300.0), Vec2::new(300.0, 300.0)];
        let untimed = timed_path(&mut ed, &path, None, None);

        // Act / Assert: the eraser over the first one.
        ed.apply(Command::SetTool(Tool::Eraser));
        down(&mut ed, PointerButton::Left, 200.0, 60.0);
        move_to(&mut ed, 200.0, 100.0);
        move_to(&mut ed, 200.0, 140.0);
        up(&mut ed, PointerButton::Left, 200.0, 140.0);
        assert_eq!(ids(&ed), [b, untimed]);
        assert_eq!(times_of(&ed, a), None);
        assert_eq!(times_of(&ed, b), Some((2_000, 2_900)));
        assert_eq!(ed.document().erased_ms(), 400);
        assert!(ed.apply(Command::Undo));
        assert_eq!(times_of(&ed, a), Some((1_000, 1_400)));
        assert_eq!(ed.document().erased_ms(), 0);
        assert!(ed.apply(Command::Redo));
        assert_eq!(ed.document().erased_ms(), 400);

        // The rest, and each page has its own total.
        assert!(ed.apply(Command::ClearAll));
        assert_eq!(ed.document().erased_ms(), 1_300);
        go(&mut ed, 1);
        assert_eq!(ed.document().erased_ms(), 0);
        let other = timed_line(&mut ed, 100.0, 10, 60);
        delete(&mut ed, other);
        assert_eq!(ed.document().erased_ms(), 50);
        go(&mut ed, 0);
        assert_eq!(ed.document().erased_ms(), 1_300);

        // The total stops at the largest time.
        let mut ed = Editor::new();
        for y in [100.0, 200.0] {
            timed_line(&mut ed, y, 0, MAX_TIME_MS);
        }
        assert!(ed.apply(Command::ClearAll));
        assert_eq!(ed.document().erased_ms(), MAX_TIME_MS);

        // A scribble that erases was written too. Its events are about 9 px
        // apart, as those of a pen.
        let mut ed = Editor::new();
        let drawn = [Vec2::new(340.0, 350.0), Vec2::new(440.0, 430.0)];
        let line = timed_path(&mut ed, &drawn, Some(1_000), Some(1_400));
        let turns: Vec<Vec2> = (0..=12)
            .map(|i| {
                let dx = if i % 2 == 0 { 0.0 } else { 180.0 };
                Vec2::new(300.0 + dx, 300.0 + i as f32 * 15.0)
            })
            .collect();
        let scribble: Vec<Vec2> = turns
            .windows(2)
            .flat_map(|w| (0..=20).map(|k| w[0].lerp(w[1], k as f32 / 20.0)))
            .collect();
        timed_path(&mut ed, &scribble, Some(2_000), Some(2_700));
        assert!(ed.document().is_empty());
        assert_eq!(ed.document().erased_ms(), 1_100);
        assert!(ed.apply(Command::Undo));
        let back = ids(&ed);
        assert_eq!((back.len(), back[0]), (2, line));
        assert_eq!(times_of(&ed, line), Some((1_000, 1_400)));
        assert_eq!(times_of(&ed, back[1]), Some((2_000, 2_700)));
        assert_eq!(ed.document().erased_ms(), 0);
    }

    /// AC-4.
    #[test]
    fn recognized_stroke_leaves_its_writing_time() {
        // Arrange
        let mut ed = Editor::new();
        let circle: Vec<Vec2> = (0..=48)
            .map(|i| {
                let angle = i as f32 / 48.0 * std::f32::consts::TAU;
                Vec2::new(400.0 + 100.0 * angle.cos(), 300.0 + 100.0 * angle.sin())
            })
            .collect();
        let id = timed_path(&mut ed, &circle, Some(1_000), Some(1_600));
        assert_eq!(times_of(&ed, id), Some((1_000, 1_600)));

        // Act
        assert!(ed.apply(Command::RecognizeShape));

        // Assert: the same id now names a shape without times.
        assert_eq!(ids(&ed), [id]);
        let shape = ed.document().get(id);
        assert!(matches!(shape, Some(Shape::Ellipse { .. })), "{shape:?}");
        assert_eq!(times_of(&ed, id), None);
        assert_eq!(ed.document().erased_ms(), 600);
        assert!(ed.apply(Command::Undo));
        assert_eq!(times_of(&ed, id), Some((1_000, 1_600)));
        assert_eq!(ed.document().erased_ms(), 0);
        assert!(ed.apply(Command::Redo));
        assert_eq!(ed.document().erased_ms(), 600);
    }
}
