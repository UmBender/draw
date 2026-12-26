//! Text tool and the text edit session (ADR-T29-2).
//!
//! A press with the Text tool re-opens the text block under it (caret at
//! the press) or starts a new block whose top-left corner is the press
//! point, snapped like a shape's start point. The block being edited is a
//! [`TextEdit`] held in [`State`]: it is not part of the document until the
//! editor commits it, so typing never touches the history. The editor
//! routes typed characters and editing keys here and decides when an edit
//! ends.

use std::collections::VecDeque;
use std::ops::Range;

use super::select::HIT_TOLERANCE_PX;
use super::{Overlay, Phase, Pointer, ToolCtx, ToolView};
use crate::core::document::{Document, ShapeId};
use crate::core::editor::WIDTH_LADDER_PX;
use crate::core::geom::{Aabb, Vec2};
use crate::core::shape::{Shape, ShapeText, Style, TextSlot};
use crate::core::snapshot::{Reader, Snap, SnapshotError, Writer, check_ids};
use crate::core::{snap, text_layout};
use crate::machine::text::TargetWithHost;
pub use crate::machine::text::{Anchor, Host};

/// On-screen font size, in pixels, of a new block at stroke width 0.
pub const TEXT_BASE_PX: f32 = 12.0;

/// On-screen font size added per pixel of stroke width (`[` / `]`).
pub const TEXT_PX_PER_WIDTH: f32 = 2.0;

/// Spaces typed by `Tab`.
pub const TAB_SPACES: usize = 4;

/// Most bytes one paste inserts (ADR-T83-1).
pub const PASTE_MAX_BYTES: usize = 64 * 1024;

/// `text` as a text block holds it: see [`TextEdit::paste`] (ADR-T83-1).
#[must_use]
pub fn clean_paste(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len().min(PASTE_MAX_BYTES));
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let room = PASTE_MAX_BYTES - cleaned.len();
        match ch {
            '\r' | '\n' if room == 0 => break,
            '\r' => {
                chars.next_if_eq(&'\n');
                cleaned.push('\n');
            }
            '\n' => cleaned.push('\n'),
            '\t' if room < TAB_SPACES => break,
            '\t' => cleaned.extend(std::iter::repeat_n(' ', TAB_SPACES)),
            _ if ch.is_control() => {}
            _ if room < ch.len_utf8() => break,
            _ => cleaned.push(ch),
        }
    }
    cleaned
}

/// On-screen font size in pixels of a new block drawn at stroke width
/// `width_px`.
#[must_use]
pub fn text_size_px(width_px: f32) -> f32 {
    TEXT_BASE_PX + TEXT_PX_PER_WIDTH * width_px
}

/// Where [`TextEdit::go`] takes the caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaretMove {
    /// One `char` back.
    Left,
    /// One `char` forward.
    Right,
    /// To the start of the word before.
    WordLeft,
    /// To the end of the word after.
    WordRight,
    /// To the previous line, same column.
    Up,
    /// To the next line, same column.
    Down,
    /// To the start of the line.
    LineStart,
    /// To the end of the line.
    LineEnd,
    /// To the start of the text.
    TextStart,
    /// To the end of the text.
    TextEnd,
}

/// Most bytes the undo steps of one open text hold (ADR-T280-1).
pub const STEPS_MAX_BYTES: usize = 4 * 1024 * 1024;

/// What undo and redo give back.
#[derive(Debug, Clone, PartialEq)]
struct Moment {
    text: String,
    caret: usize,
    fixed: usize,
    size: f32,
    resized: bool,
}

impl Moment {
    /// Bytes this state counts for against [`STEPS_MAX_BYTES`].
    fn bytes(&self) -> usize {
        self.text.len() + size_of::<Self>()
    }
}

/// A run of changes that joins in one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Typing,
    Backspace,
    Delete,
}

/// The steps of an open text.
#[derive(Debug, Clone, Default, PartialEq)]
struct Steps {
    /// States to take back, the oldest at the front.
    undo: VecDeque<Moment>,
    /// States to bring back, the oldest at the front.
    redo: VecDeque<Moment>,
    /// Bytes of both.
    bytes: usize,
    /// The run the next change may join.
    run: Option<Run>,
}

impl Steps {
    /// Drops the oldest states until both queues fit [`STEPS_MAX_BYTES`].
    fn trim(&mut self) {
        while self.bytes > STEPS_MAX_BYTES {
            let Some(moment) = self.undo.pop_front().or_else(|| self.redo.pop_front()) else {
                break;
            };
            self.bytes -= moment.bytes();
        }
    }
}

/// What a press in an open text selects, and its drag extends by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectBy {
    /// Characters: the press puts the caret.
    #[default]
    Char,
    /// Words, from the one with the character at this byte index.
    Word(usize),
    /// Lines, from the one with the character at this byte index.
    Line(usize),
}

/// One end of a selection, in the order of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEnd {
    /// Where the selected text starts.
    Start,
    /// Where it ends.
    End,
}

/// A text block being edited: its text, caret and placement.
#[derive(Debug, Clone)]
pub struct TextEdit {
    /// Top-left corner of the block, world units.
    pub origin: Vec2,
    /// Font size in world units.
    pub size: f32,
    /// Text colour (`width` unused).
    pub style: Style,
    /// What the block is attached to. For a slot the edit is re-fitted
    /// into the host's frame as it is typed; `size` is then the largest
    /// size.
    anchor: Anchor,
    /// The text.
    text: String,
    /// Byte index of the caret, always on a `char` boundary.
    caret: usize,
    /// The end of the selection that does not move, on a `char` boundary;
    /// equal to `caret` when nothing is selected (ADR-T278-1).
    fixed: usize,
    /// `Ctrl+[` / `Ctrl+]` changed the size during this edit (ADR-T37-1).
    resized: bool,
    /// The undo steps of this edit; not saved and not compared (ADR-T280-1).
    steps: Steps,
}

impl PartialEq for TextEdit {
    /// Compares the saved state: every field but the undo steps.
    fn eq(&self, other: &Self) -> bool {
        let Self {
            origin,
            size,
            style,
            anchor,
            text,
            caret,
            fixed,
            resized,
            steps: _,
        } = self;
        *origin == other.origin
            && *size == other.size
            && *style == other.style
            && *anchor == other.anchor
            && *text == other.text
            && *caret == other.caret
            && *fixed == other.fixed
            && *resized == other.resized
    }
}

impl TextEdit {
    /// A new, empty block at `origin`.
    #[must_use]
    pub fn new(origin: Vec2, size: f32, style: Style) -> Self {
        Self {
            origin,
            size,
            style,
            anchor: Anchor::New,
            text: String::new(),
            caret: 0,
            fixed: 0,
            resized: false,
            steps: Steps::default(),
        }
    }

    /// Opens the text in `slot` of `shape` (document id `id`) with the
    /// caret at its end; an empty slot starts empty at `new_size`. `None`
    /// if `shape` has no such slot.
    #[must_use]
    pub fn open_in(id: ShapeId, shape: &Shape, slot: TextSlot, new_size: f32) -> Option<Self> {
        let frame = shape.text_frame(slot)?;
        let filled = match slot {
            TextSlot::Shape => shape.fill(),
            TextSlot::Cell { col, row } => shape.cell_fill(col, row),
        }
        .is_some();
        let (text, size) = shape
            .slot_text(slot)
            .map_or((String::new(), new_size), |t| (t.text.clone(), t.size));
        Some(Self {
            origin: frame.min,
            size,
            style: Style {
                color: shape.style().color,
                width: 0.0,
            },
            anchor: Anchor::Slot(Host {
                id,
                slot,
                frame,
                filled,
            }),
            caret: text.len(),
            fixed: text.len(),
            text,
            resized: false,
            steps: Steps::default(),
        })
    }

    /// Re-opens the text block `shape` (document id `id`) with the caret
    /// nearest to world point `at`; `None` if `shape` is not a text block.
    #[must_use]
    pub fn open(id: ShapeId, shape: &Shape, at: Vec2) -> Option<Self> {
        let Shape::Text {
            origin,
            text,
            size,
            style,
        } = shape
        else {
            return None;
        };
        let mut edit = Self {
            origin: *origin,
            size: *size,
            style: *style,
            anchor: Anchor::Block(id),
            text: text.clone(),
            caret: 0,
            fixed: 0,
            resized: false,
            steps: Steps::default(),
        };
        edit.set_caret_at(at);
        Some(edit)
    }

    /// The document block being re-edited, `None` for a new block.
    #[must_use]
    pub fn target(&self) -> Option<ShapeId> {
        self.anchor.target()
    }

    /// The shape whose text this is, `None` for a text block.
    #[must_use]
    pub fn host(&self) -> Option<&Host> {
        self.anchor.host()
    }

    /// What the block is attached to.
    #[must_use]
    pub fn anchor(&self) -> &Anchor {
        &self.anchor
    }

    /// The edited text as shape text; `None` when blank.
    #[must_use]
    pub fn shape_text(&self) -> Option<ShapeText> {
        ShapeText::new(self.text.clone(), self.size)
    }

    /// Top-left corner and font size the block is shown at: `origin` and
    /// `size`, or fitted into the host's frame (ADR-T31-1).
    fn placed(&self) -> (Vec2, f32) {
        self.host()
            .and_then(|host| text_layout::fit_source(&self.text, host.frame, self.size))
            .unwrap_or((self.origin, self.size))
    }

    /// The text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Byte index of the caret; always on a `char` boundary.
    #[must_use]
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Whether the text is empty or only whitespace (such a block is
    /// discarded on commit).
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// The block as a document shape.
    #[must_use]
    pub fn shape(&self) -> Shape {
        let (origin, size) = self.placed();
        Shape::Text {
            origin,
            text: self.text.clone(),
            size,
            style: self.style,
        }
    }

    /// World box of the block as typed: formulas show their source while
    /// edited (ADR-T30-1).
    #[must_use]
    pub fn bounds(&self) -> Aabb {
        let (origin, size) = self.placed();
        text_layout::source_bounds(origin, &self.text, size)
    }

    /// The caret as a world segment, top to bottom of its line.
    #[must_use]
    pub fn caret_line(&self) -> [Vec2; 2] {
        self.line_at(self.caret)
    }

    /// The caret line of byte `index`.
    fn line_at(&self, index: usize) -> [Vec2; 2] {
        let (origin, size) = self.placed();
        let top = text_layout::caret_point(origin, &self.text, size, index);
        [top, top + Vec2::new(0.0, text_layout::line_height(size))]
    }

    /// Moves the caret to byte `index`, snapped back to a `char` boundary
    /// and clamped to the text.
    pub fn set_caret(&mut self, index: usize) {
        let before = (self.caret, self.fixed);
        self.caret = text_layout::floor_boundary(&self.text, index);
        self.fixed = self.caret;
        self.end_run_if_moved(before);
    }

    /// Moves the caret to the cell boundary nearest to world point `p`.
    pub fn set_caret_at(&mut self, p: Vec2) {
        let before = (self.caret, self.fixed);
        self.extend_to(p);
        self.fixed = self.caret;
        self.end_run_if_moved(before);
    }

    /// The selected bytes, in order; `None` when nothing is selected.
    #[must_use]
    pub fn selection(&self) -> Option<Range<usize>> {
        (self.fixed != self.caret).then(|| self.fixed.min(self.caret)..self.fixed.max(self.caret))
    }

    /// Where the selection starts and ends, each as a world segment from the
    /// top to the bottom of its line; `None` when nothing is selected.
    #[must_use]
    pub fn selection_ends(&self) -> Option<[[Vec2; 2]; 2]> {
        self.selection()
            .map(|range| [self.line_at(range.start), self.line_at(range.end)])
    }

    /// Puts the caret at `end` of the selection and the fixed end at the
    /// other, so that a drag moves that end. Returns false, and changes
    /// nothing, when nothing is selected.
    pub fn hold_end(&mut self, end: TextEnd) -> bool {
        let Some(range) = self.selection() else {
            return false;
        };
        let before = (self.caret, self.fixed);
        (self.caret, self.fixed) = match end {
            TextEnd::Start => (range.start, range.end),
            TextEnd::End => (range.end, range.start),
        };
        self.end_run_if_moved(before);
        true
    }

    /// The selected part of the text, as typed; `None` when nothing is selected.
    #[must_use]
    pub fn selected_text(&self) -> Option<&str> {
        self.selection().and_then(|range| self.text.get(range))
    }

    /// World boxes of the selection, placed as the glyphs are.
    #[must_use]
    pub fn selection_bands(&self) -> Vec<Aabb> {
        let (origin, size) = self.placed();
        self.selection().map_or_else(Vec::new, |range| {
            text_layout::selection_bands(origin, &self.text, size, range)
        })
    }

    /// Moves the caret; with `extend` the fixed end stays, so the selection
    /// grows or shrinks. Returns whether either end changed.
    pub fn go(&mut self, to: CaretMove, extend: bool) -> bool {
        let before = (self.caret, self.fixed);
        self.caret = match (to, self.selection()) {
            // Without `extend`, `←` and `→` only collapse a selection.
            (CaretMove::Left, Some(range)) if !extend => range.start,
            (CaretMove::Right, Some(range)) if !extend => range.end,
            _ => self.target_of(to),
        };
        if !extend {
            self.fixed = self.caret;
        }
        self.end_run_if_moved(before)
    }

    /// Where the caret lands after `to`; where it is if it cannot move.
    fn target_of(&self, to: CaretMove) -> usize {
        let (text, caret) = (self.text.as_str(), self.caret);
        let (line, col) = text_layout::line_col(text, caret);
        match to {
            CaretMove::Left => text[..caret]
                .chars()
                .next_back()
                .map_or(caret, |ch| caret - ch.len_utf8()),
            CaretMove::Right => text[caret..]
                .chars()
                .next()
                .map_or(caret, |ch| caret + ch.len_utf8()),
            CaretMove::WordLeft => text_layout::word_start_before(text, caret),
            CaretMove::WordRight => text_layout::word_end_after(text, caret),
            CaretMove::Up if line == 0 => caret,
            CaretMove::Up => text_layout::caret_index(text, line - 1, col),
            CaretMove::Down if line + 1 >= text_layout::extent(text).1 => caret,
            CaretMove::Down => text_layout::caret_index(text, line + 1, col),
            CaretMove::LineStart => text_layout::caret_index(text, line, 0),
            CaretMove::LineEnd => text_layout::caret_index(text, line, usize::MAX),
            CaretMove::TextStart => 0,
            CaretMove::TextEnd => text.len(),
        }
    }

    /// Selects the whole text, with the caret at its end. Returns whether
    /// either end changed.
    pub fn select_all(&mut self) -> bool {
        let before = (self.caret, self.fixed);
        (self.fixed, self.caret) = (0, self.text.len());
        self.end_run_if_moved(before)
    }

    /// Takes the caret to the cell boundary nearest to world point `p` and
    /// leaves the fixed end. Returns whether the caret moved.
    pub fn extend_to(&mut self, p: Vec2) -> bool {
        let (origin, size) = self.placed();
        let caret = text_layout::caret_from_point(origin, &self.text, size, p);
        let before = (self.caret, self.fixed);
        self.caret = caret;
        self.end_run_if_moved(before)
    }

    /// The press at world point `p` that is the `clicks`-th of a row: 2
    /// selects the word under `p`, 3 its line, and any other count puts the
    /// caret there. Returns what a drag from here selects by.
    pub fn press_at(&mut self, p: Vec2, clicks: u8) -> SelectBy {
        let at = self.char_at(p);
        let by = match clicks {
            2 => SelectBy::Word(at),
            3 => SelectBy::Line(at),
            _ => {
                self.set_caret_at(p);
                return SelectBy::Char;
            }
        };
        if let Some(unit) = self.unit_at(by, at) {
            let before = (self.caret, self.fixed);
            (self.fixed, self.caret) = (unit.start, unit.end);
            self.end_run_if_moved(before);
        }
        by
    }

    /// Extends the selection to world point `p` by the units of `by`, and
    /// keeps the word or line of the press selected. Returns whether an end
    /// changed.
    pub fn drag_to(&mut self, p: Vec2, by: SelectBy) -> bool {
        let (SelectBy::Word(at) | SelectBy::Line(at)) = by else {
            return self.extend_to(p);
        };
        let (Some(from), Some(to)) = (self.unit_at(by, at), self.unit_at(by, self.char_at(p)))
        else {
            return false;
        };
        let before = (self.caret, self.fixed);
        (self.fixed, self.caret) = if to.start < from.start {
            (from.end, to.start)
        } else {
            (from.start, from.end.max(to.end))
        };
        self.end_run_if_moved(before)
    }

    /// Byte index of the character under world point `p`, placed as the
    /// glyphs are.
    fn char_at(&self, p: Vec2) -> usize {
        let (origin, size) = self.placed();
        text_layout::char_from_point(origin, &self.text, size, p)
    }

    /// The word or line of `by` that holds byte `index`; `None` by
    /// characters.
    fn unit_at(&self, by: SelectBy, index: usize) -> Option<Range<usize>> {
        match by {
            SelectBy::Char => None,
            SelectBy::Word(_) => Some(text_layout::word_at(&self.text, index)),
            SelectBy::Line(_) => Some(text_layout::line_at(&self.text, index)),
        }
    }

    /// Ends the open run when the caret or the fixed end is not where
    /// `before` has them. Returns whether that is so.
    fn end_run_if_moved(&mut self, before: (usize, usize)) -> bool {
        let moved = (self.caret, self.fixed) != before;
        if moved {
            self.steps.run = None;
        }
        moved
    }

    /// Removes the selection, or else up to the word bound after
    /// (`forward`) or before the caret. Returns whether anything was
    /// removed.
    pub fn delete_word(&mut self, forward: bool) -> bool {
        if self.selection().is_some() {
            self.record(None);
            return self.remove_selection();
        }
        let range = if forward {
            self.caret..text_layout::word_end_after(&self.text, self.caret)
        } else {
            text_layout::word_start_before(&self.text, self.caret)..self.caret
        };
        self.remove_as(range, None)
    }

    /// [`TextEdit::remove`] as a change that can be taken back, joining
    /// `run`.
    fn remove_as(&mut self, range: Range<usize>, run: Option<Run>) -> bool {
        if range.is_empty() {
            return false;
        }
        self.record(run);
        self.remove(range)
    }

    /// Takes the bytes `range`, on `char` boundaries, out of the text and
    /// leaves the caret there. Returns whether there were any.
    fn remove(&mut self, range: Range<usize>) -> bool {
        if range.is_empty() {
            return false;
        }
        self.caret = range.start;
        self.fixed = range.start;
        self.text.replace_range(range, "");
        true
    }

    /// Removes what is selected. Returns whether anything was.
    fn remove_selection(&mut self) -> bool {
        self.selection().is_some_and(|range| self.remove(range))
    }

    /// Puts `new` in place of the selection, or at the caret, and moves past
    /// it.
    fn type_str(&mut self, new: &str) {
        self.remove_selection();
        self.text.insert_str(self.caret, new);
        self.caret += new.len();
        self.fixed = self.caret;
    }

    /// Inserts `ch` in place of the selection, or at the caret, and moves
    /// past it. Returns `true`.
    pub fn insert(&mut self, ch: char) -> bool {
        self.record(Some(Run::Typing));
        self.type_str(ch.encode_utf8(&mut [0; 4]));
        if ch.is_whitespace() {
            self.steps.run = None;
        }
        true
    }

    /// Inserts [`TAB_SPACES`] spaces as [`TextEdit::insert`] does. Returns
    /// `true`.
    pub fn tab(&mut self) -> bool {
        self.record(Some(Run::Typing));
        self.type_str(&" ".repeat(TAB_SPACES));
        self.steps.run = None;
        true
    }

    /// Inserts clipboard text as [`TextEdit::insert`] does: `\r\n` and
    /// `\r` become line breaks, other control characters are dropped, a
    /// tab is the `Tab` key's spaces, and at most [`PASTE_MAX_BYTES`] are
    /// inserted. Returns whether anything was; if not, the selection stays
    /// (ADR-T83-1).
    pub fn paste(&mut self, text: &str) -> bool {
        let cleaned = clean_paste(text);
        if cleaned.is_empty() {
            return false;
        }
        self.record(None);
        self.type_str(&cleaned);
        true
    }

    /// Removes the selection, or else the `char` before the caret. Returns
    /// whether anything was removed.
    pub fn backspace(&mut self) -> bool {
        if self.selection().is_some() {
            self.record(None);
            return self.remove_selection();
        }
        let range = self.target_of(CaretMove::Left)..self.caret;
        self.remove_as(range, Some(Run::Backspace))
    }

    /// Removes the selection, or else the `char` after the caret. Returns
    /// whether anything was removed.
    pub fn delete(&mut self) -> bool {
        if self.selection().is_some() {
            self.record(None);
            return self.remove_selection();
        }
        let range = self.caret..self.target_of(CaretMove::Right);
        self.remove_as(range, Some(Run::Delete))
    }

    /// Moves the caret one `char` back. Returns whether anything changed.
    pub fn left(&mut self) -> bool {
        self.go(CaretMove::Left, false)
    }

    /// Moves the caret one `char` forward. Returns whether anything changed.
    pub fn right(&mut self) -> bool {
        self.go(CaretMove::Right, false)
    }

    /// Moves the caret to the previous line, same column (clamped).
    /// Returns whether anything changed.
    pub fn up(&mut self) -> bool {
        self.go(CaretMove::Up, false)
    }

    /// Moves the caret to the next line, same column (clamped). Returns
    /// whether anything changed.
    pub fn down(&mut self) -> bool {
        self.go(CaretMove::Down, false)
    }

    /// Moves the caret to the start of its line. Returns whether anything
    /// changed.
    pub fn home(&mut self) -> bool {
        self.go(CaretMove::LineStart, false)
    }

    /// Moves the caret to the end of its line. Returns whether anything
    /// changed.
    pub fn end(&mut self) -> bool {
        self.go(CaretMove::LineEnd, false)
    }

    /// Steps the font size to the next rung of the on-screen text ladder
    /// ([`text_size_px`] of every [`WIDTH_LADDER_PX`] entry) above
    /// (`grow`) or below its size at `zoom` (ADR-T29-3). Returns whether
    /// it changed; at either end, or for a non-finite size or zoom, it does
    /// not.
    pub fn step_size(&mut self, grow: bool, zoom: f32) -> bool {
        let px = self.size * zoom;
        let valid_zoom = zoom.is_finite() && zoom > 0.0;
        if !valid_zoom || !px.is_finite() {
            return false;
        }
        // Sizes within rounding of a rung count as that rung.
        let eps = 1e-3 * px.max(1.0);
        let mut ladder = WIDTH_LADDER_PX.into_iter().map(text_size_px);
        let next = if grow {
            ladder.find(|&rung| rung > px + eps)
        } else {
            ladder.rev().find(|&rung| rung < px - eps)
        };
        next.is_some_and(|rung| {
            self.record(None);
            self.size = rung / zoom;
            self.resized = true;
            true
        })
    }

    /// Whether [`TextEdit::step_size`] changed the size during this edit.
    #[must_use]
    pub fn resized(&self) -> bool {
        self.resized
    }

    /// Takes back the last change. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.walk(false)
    }

    /// Brings back the last change taken back. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.walk(true)
    }

    /// Restores the newest state of one queue (`redo` picks the one to bring
    /// back) and keeps the present one in the other. Returns whether there
    /// was a state.
    fn walk(&mut self, redo: bool) -> bool {
        let from = if redo {
            &mut self.steps.redo
        } else {
            &mut self.steps.undo
        };
        let Some(then) = from.pop_back() else {
            return false;
        };
        let now = self.moment();
        self.steps.bytes = self.steps.bytes - then.bytes() + now.bytes();
        let to = if redo {
            &mut self.steps.undo
        } else {
            &mut self.steps.redo
        };
        to.push_back(now);
        let Moment {
            text,
            caret,
            fixed,
            size,
            resized,
        } = then;
        self.text = text;
        self.caret = caret;
        self.fixed = fixed;
        self.size = size;
        self.resized = resized;
        self.steps.run = None;
        self.steps.trim();
        true
    }

    /// Whether there is a change to take back.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.steps.undo.is_empty()
    }

    /// Whether there is a change to bring back.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.steps.redo.is_empty()
    }

    /// Bytes the steps hold: each text and `size_of::<Moment>()`.
    #[must_use]
    pub fn steps_bytes(&self) -> usize {
        self.steps.bytes
    }

    /// What undo and redo would give back now.
    fn moment(&self) -> Moment {
        Moment {
            text: self.text.clone(),
            caret: self.caret,
            fixed: self.fixed,
            size: self.size,
            resized: self.resized,
        }
    }

    /// Keeps the state before a change, unless the change joins the open
    /// run.
    fn record(&mut self, run: Option<Run>) {
        let joins = run.is_some() && run == self.steps.run && self.selection().is_none();
        if !joins {
            let now = self.moment();
            let dropped: usize = self.steps.redo.drain(..).map(|moment| moment.bytes()).sum();
            self.steps.bytes = self.steps.bytes - dropped + now.bytes();
            self.steps.undo.push_back(now);
            self.steps.trim();
        }
        self.steps.run = run;
    }
}

/// State of the Text tool: the block being edited, if any, and the
/// remembered size of new blocks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// The edit session; it outlives pointer gestures.
    pub edit: Option<TextEdit>,
    /// On-screen font size in pixels of the last resized edit, which new
    /// blocks start at; `None` follows the stroke width (ADR-T37-1).
    pub size_px: Option<f32>,
}

impl State {
    /// On-screen font size in pixels of a new block or empty shape slot:
    /// the remembered size, else [`text_size_px`] of `width_px`.
    #[must_use]
    pub fn new_size_px(&self, width_px: f32) -> f32 {
        self.size_px.unwrap_or_else(|| text_size_px(width_px))
    }
}

/// Handles one pointer event of a Text-tool gesture: a `Down` opens the
/// block under the pointer or a new one, at the remembered size
/// (ADR-T37-1) (the editor has already committed any previous edit). Returns whether a redraw is needed.
pub fn on_pointer(state: &mut State, ctx: &mut ToolCtx<'_>, pointer: Pointer) -> bool {
    if pointer.phase != Phase::Down {
        return false;
    }
    let world = ctx.camera.screen_to_world(pointer.pos);
    let tol = ctx.camera.world_len(HIT_TOLERANCE_PX);
    let view = ctx.view();
    let size = ctx.camera.world_len(state.new_size_px(view.style.width_px));
    // The interior of a rectangle or an ellipse and a grid cell hold text
    // too, except a numbered rectangle or ellipse (ADR-T31-1, ADR-T52-1).
    let opened = view
        .doc
        .topmost_where(|shape| {
            let block = matches!(shape, Shape::Text { .. }) && shape.hit(world, tol);
            block || shape.text_host_at(world).is_some()
        })
        .and_then(|id| {
            let shape = view.doc.get(id)?;
            match shape.text_host_at(world) {
                Some(slot) => TextEdit::open_in(id, shape, slot, size),
                None => TextEdit::open(id, shape, world),
            }
        });
    state.edit = Some(opened.unwrap_or_else(|| {
        let origin = snap::snap_start(world, pointer.mods, &view);
        let style = Style {
            color: view.style.color,
            width: 0.0,
        };
        TextEdit::new(origin, size, style)
    }));
    true
}

/// What the edit session draws: the edited block, with the original
/// hidden while re-editing. Editing a shape's text hides the shape and
/// draws it without that text, under the block (ADR-T31-1).
#[must_use]
pub fn preview(state: &State, view: &ToolView<'_>) -> Overlay {
    let Some(edit) = &state.edit else {
        return Overlay::default();
    };
    let host = edit.host().and_then(|host| {
        let shape = view.doc.get(host.id)?.clone();
        Some((host.id, shape.with_slot_text(host.slot, None)))
    });
    let (hidden, mut shapes): (Vec<ShapeId>, Vec<Shape>) = host.into_iter().unzip();
    shapes.push(edit.shape());
    Overlay {
        shapes,
        hidden: edit.target().into_iter().chain(hidden).collect(),
        ..Overlay::default()
    }
}

/// Ends the gesture. The edit session is not part of the gesture and
/// stays open; returns `false`.
pub fn cancel(_state: &mut State) -> bool {
    false
}

/// `<id> <slot> <frame> <filled>` (snapshots, ADR-T74-1).
impl Snap for Host {
    fn write(&self, line: &mut crate::core::snapshot::Line<'_>) {
        line.put(&self.id)
            .put(&self.slot)
            .put(&self.frame)
            .bool(self.filled);
    }

    fn read(tokens: &mut crate::core::snapshot::Tokens<'_>) -> Result<Self, SnapshotError> {
        Ok(Self {
            id: tokens.get()?,
            slot: tokens.get()?,
            frame: tokens.get()?,
            filled: tokens.bool("filled")?,
        })
    }
}

impl State {
    /// `text-size -|<px>`, then `text -` or `text <origin> <size> <style>
    /// <target> <host> "<text>" <caret> <resized>` (snapshots,
    /// ADR-T74-1).
    pub(crate) fn write_snapshot(&self, w: &mut Writer) {
        w.record("text-size", |l| {
            l.opt(self.size_px.as_ref());
        });
        w.record("text", |l| match &self.edit {
            None => {
                l.none();
            }
            Some(edit) => {
                l.put(&edit.origin)
                    .f32(edit.size)
                    .put(&edit.style)
                    .opt(edit.anchor.target().as_ref())
                    .opt(edit.anchor.host())
                    .string(&edit.text)
                    .word(edit.caret)
                    .bool(edit.resized);
                if edit.fixed != edit.caret {
                    l.word(edit.fixed);
                }
            }
        });
    }

    /// Reads what [`State::write_snapshot`] wrote: the caret on a
    /// character boundary, the target and host in `doc`, a host only
    /// with text in shapes on.
    pub(crate) fn read_snapshot(r: &mut Reader<'_>, doc: &Document) -> Result<Self, SnapshotError> {
        let mut t = r.record("text-size")?;
        let size_px: Option<f32> = t.opt()?;
        t.end()?;
        if size_px.is_some_and(|px| px <= 0.0 || px > crate::core::snapshot::MAX_TEXT_SIZE_PX) {
            return Err(t.error("text size out of range"));
        }
        let mut t = r.record("text")?;
        let edit = if t.none() {
            None
        } else {
            // Like a drag position, an open block's origin may be off the
            // finite range; committing drops such a block.
            let origin = t.loose_vec2()?;
            let size = t.f32("text size")?;
            let style = t.get()?;
            let target: Option<ShapeId> = t.opt()?;
            let host: Option<Host> = t.opt()?;
            let text = t.string("text")?;
            let caret: usize = t.number("caret")?;
            let resized = t.bool("resized")?;
            let fixed: usize = if t.at_end() {
                caret
            } else {
                t.number("selection end")?
            };
            // A bad caret without a selection is reported as the caret, below.
            if fixed != caret && (fixed > text.len() || !text.is_char_boundary(fixed)) {
                return Err(t.error(format!(
                    "selection end {fixed} is not on a character boundary"
                )));
            }
            if !crate::core::snapshot::text_size_ok(size) {
                return Err(t.error(format!("text size {size} out of range")));
            }
            if caret > text.len() || !text.is_char_boundary(caret) {
                return Err(t.error(format!("caret {caret} is not on a character boundary")));
            }
            let anchor = Anchor::from_parts(target, host)
                .map_err(|TargetWithHost| t.error("text block has both a target and a host"))?;
            check_ids(&t, doc, target.as_slice())?;
            if let Some(host) = &host {
                check_ids(&t, doc, &[host.id])?;
                if !t.shape_text() {
                    return Err(t.error("text in a shape while the shape-text switch is off"));
                }
                if doc
                    .get(host.id)
                    .and_then(|s| s.text_frame(host.slot))
                    .is_none()
                {
                    return Err(t.error("host shape has no such text slot"));
                }
            }
            Some(TextEdit {
                origin,
                size,
                style,
                anchor,
                text,
                caret,
                fixed,
                resized,
                steps: Steps::default(),
            })
        };
        t.end()?;
        Ok(Self { edit, size_px })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::editor::Editor;
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::palette::ColorId;
    use crate::core::shape::{Shape, ShapeText, Style, TextSlot};
    use crate::core::snapshot::{MAX_TEXT_SIZE_PX, Snapshot};
    use proptest::prelude::*;

    const STYLE: Style = Style {
        color: ColorId::INK,
        width: 0.0,
    };

    /// An edit of `text` with the caret at byte `caret`.
    fn edit(text: &str, caret: usize) -> TextEdit {
        let mut e = TextEdit::new(Vec2::ZERO, 10.0, STYLE);
        for ch in text.chars() {
            e.insert(ch);
        }
        e.set_caret(caret);
        e
    }

    #[test]
    fn read_snapshot_rejects_size_past_the_ladder() {
        // Arrange: a remembered size just past the limit, and the one the
        // bug wrote (ADR-T76-1).
        let text = Editor::new().snapshot().to_text();
        for px in [MAX_TEXT_SIZE_PX + 1.0, 320.0] {
            let bad = text.replace("text-size -", &format!("text-size {px}"));
            assert_ne!(bad, text, "record not found");

            // Act
            let result = Snapshot::parse(&bad);

            // Assert
            let err = result.err().unwrap_or_else(|| panic!("{px} accepted"));
            assert!(err.message.contains("text size out of range"), "{err}");
        }
    }

    #[test]
    fn text_size_px_follows_width_ladder() {
        assert!(approx_eq(text_size_px(3.0), 18.0, 1e-6));
        assert!(approx_eq(text_size_px(1.0), 14.0, 1e-6));
        assert!(approx_eq(text_size_px(32.0), 76.0, 1e-6));
    }

    #[test]
    fn text_edit_bounds_are_the_source_cells() {
        // Act: a formula that typesets far narrower than its source.
        let b = edit("$\\frac{a}{b}$", 0).bounds();

        // Assert: 13 cells of 6, one line of 12.5 (ADR-T30-1).
        assert!(b.max.approx_eq(Vec2::new(78.0, 12.5), 1e-4), "{b:?}");
    }

    #[test]
    fn edit_new_is_empty_with_caret_at_start() {
        let e = TextEdit::new(Vec2::new(1.0, 2.0), 10.0, STYLE);

        assert_eq!(e.text(), "");
        assert_eq!(e.caret(), 0);
        assert!(e.is_blank());
        assert_eq!(e.target(), None);
    }

    #[test]
    fn edit_insert_places_char_at_caret() {
        // Arrange
        let mut e = edit("ac", 1);

        // Act
        let changed = e.insert('β');

        // Assert
        assert!(changed);
        assert_eq!(e.text(), "aβc");
        assert_eq!(e.caret(), 3);
    }

    #[test]
    fn edit_backspace_removes_multibyte_char() {
        let mut e = edit("aβ∑", "aβ∑".len());

        assert!(e.backspace());
        assert_eq!(e.text(), "aβ");
        assert!(e.backspace());
        assert_eq!(e.text(), "a");
        assert_eq!(e.caret(), 1);
    }

    #[test]
    fn edit_delete_removes_char_after_caret() {
        let mut e = edit("aβc", 1);

        assert!(e.delete());

        assert_eq!(e.text(), "ac");
        assert_eq!(e.caret(), 1);
    }

    #[test]
    fn edit_left_right_step_over_multibyte_chars() {
        let mut e = edit("a∑b", 0);

        assert!(e.right());
        assert_eq!(e.caret(), 1);
        assert!(e.right());
        assert_eq!(e.caret(), 4);
        assert!(e.left());
        assert_eq!(e.caret(), 1);
    }

    #[test]
    fn edit_home_end_go_to_line_bounds() {
        // "ab\ncde": the caret after 'd' is byte 5.
        let mut e = edit("ab\ncde", 5);

        assert!(e.home());
        assert_eq!(e.caret(), 3);
        assert!(e.end());
        assert_eq!(e.caret(), 6);
        assert!(!e.end());
    }

    #[test]
    fn edit_up_down_keep_column_clamped() {
        // Arrange: caret at column 3 of "abcd".
        let mut e = edit("abcd\nx\nwxyz", 3);

        // Act / Assert: down to the short line clamps to its end.
        assert!(e.down());
        assert_eq!(e.caret(), 6);
        assert!(e.down());
        assert_eq!(e.caret(), 8);
        assert!(e.up());
        assert_eq!(e.caret(), 6);
        assert!(e.up());
        assert_eq!(e.caret(), 1);
    }

    #[test]
    fn edit_enter_inserts_newline() {
        let mut e = edit("ab", 1);

        assert!(e.insert('\n'));

        assert_eq!(e.text(), "a\nb");
        assert_eq!(e.caret(), 2);
    }

    #[test]
    fn edit_tab_inserts_spaces() {
        let mut e = edit("ab", 1);

        assert!(e.tab());

        assert_eq!(e.text(), format!("a{}b", " ".repeat(TAB_SPACES)));
        assert_eq!(e.caret(), 1 + TAB_SPACES);
    }

    #[test]
    fn edit_ends_of_text_are_noops() {
        let mut start = edit("ab", 0);
        let mut end = edit("ab", 2);

        assert!(!start.left() && !start.backspace() && !start.up());
        assert!(!end.right() && !end.delete() && !end.down());
        assert_eq!(start.text(), "ab");
        assert_eq!(end.text(), "ab");
    }

    #[test]
    fn edit_set_caret_snaps_into_text() {
        let mut e = edit("aβ", 0);

        // Byte 2 is inside 'β' (bytes 1..3): it snaps back to 1.
        e.set_caret(2);
        assert_eq!(e.caret(), 1);
        e.set_caret(99);
        assert_eq!(e.caret(), 3);
    }

    #[test]
    fn edit_step_size_walks_text_ladder() {
        // Arrange: 18 px at zoom 1.
        let mut e = TextEdit::new(Vec2::ZERO, 18.0, STYLE);

        // Act / Assert
        assert!(e.step_size(true, 1.0));
        assert!(approx_eq(e.size, 20.0, 1e-4));
        assert!(e.step_size(false, 1.0) && e.step_size(false, 1.0));
        assert!(approx_eq(e.size, 16.0, 1e-4));

        // Between rungs: 17 px goes to 18 up, 16 down.
        e.size = 17.0;
        assert!(e.step_size(true, 1.0));
        assert!(approx_eq(e.size, 18.0, 1e-4));

        // Ends of the ladder clamp.
        e.size = 76.0;
        assert!(!e.step_size(true, 1.0));
        e.size = 14.0;
        assert!(!e.step_size(false, 1.0));

        // On-screen size: 9 world units at zoom 2 are 18 px.
        e.size = 9.0;
        assert!(e.step_size(true, 2.0));
        assert!(approx_eq(e.size, 10.0, 1e-4));
        assert!(!e.step_size(true, f32::NAN));
    }

    #[test]
    fn edit_is_blank_for_whitespace_only() {
        assert!(edit(" \n\t ", 0).is_blank());
        assert!(!edit(" x ", 0).is_blank());
    }

    #[test]
    fn edit_shape_is_text_at_origin() {
        // Arrange
        let mut e = TextEdit::new(Vec2::new(5.0, 6.0), 12.0, STYLE);
        e.insert('x');

        // Act
        let shape = e.shape();

        // Assert
        assert_eq!(
            shape,
            Shape::Text {
                origin: Vec2::new(5.0, 6.0),
                text: "x".to_owned(),
                size: 12.0,
                style: STYLE,
            }
        );
    }

    #[test]
    fn edit_open_reads_text_shape_and_places_caret() {
        // Arrange
        let shape = Shape::Text {
            origin: Vec2::ZERO,
            text: "abcd".to_owned(),
            size: 10.0,
            style: STYLE,
        };
        let id = crate::core::document::ShapeId(7);

        // Act: column boundary 2 lies at x = 12.
        let Some(e) = TextEdit::open(id, &shape, Vec2::new(12.5, 4.0)) else {
            panic!("a text shape opens");
        };

        // Assert
        assert_eq!(e.target(), Some(id));
        assert_eq!(e.text(), "abcd");
        assert_eq!(e.caret(), 2);
        assert!(approx_eq(e.size, 10.0, 1e-6));
    }

    #[test]
    fn edit_open_rejects_other_shapes() {
        let line = Shape::Line {
            a: Vec2::ZERO,
            b: Vec2::new(1.0, 1.0),
            style: STYLE,
        };

        assert!(TextEdit::open(crate::core::document::ShapeId(1), &line, Vec2::ZERO).is_none());
    }

    #[test]
    fn edit_caret_line_spans_one_line() {
        let e = edit("ab\nc", 3);

        let [top, bottom] = e.caret_line();

        assert!(top.approx_eq(Vec2::new(0.0, 12.5), 1e-4));
        assert!(bottom.approx_eq(Vec2::new(0.0, 25.0), 1e-4));
    }

    /// One random editing operation.
    #[derive(Debug, Clone)]
    enum Op {
        Insert(char),
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        Home,
        End,
        Tab,
        Caret(usize),
        Click(f32, f32),
    }

    fn arb_op() -> impl Strategy<Value = Op> {
        prop_oneof![
            4 => prop_oneof![Just('a'), Just('\n'), Just('β'), Just('∑'), Just('𝔸'), any::<char>()]
                .prop_map(Op::Insert),
            1 => Just(Op::Backspace),
            1 => Just(Op::Delete),
            1 => Just(Op::Left),
            1 => Just(Op::Right),
            1 => Just(Op::Up),
            1 => Just(Op::Down),
            1 => Just(Op::Home),
            1 => Just(Op::End),
            1 => Just(Op::Tab),
            1 => (0usize..200).prop_map(Op::Caret),
            1 => (-50.0f32..300.0, -50.0f32..300.0).prop_map(|(x, y)| Op::Click(x, y)),
        ]
    }

    proptest! {
        #[test]
        fn edit_random_operations_keep_caret_on_boundary(
            ops in prop::collection::vec(arb_op(), 0..80),
        ) {
            // Arrange
            let mut e = TextEdit::new(Vec2::ZERO, 10.0, STYLE);

            // Act
            for op in ops {
                match op {
                    Op::Insert(ch) => { e.insert(ch); }
                    Op::Backspace => { e.backspace(); }
                    Op::Delete => { e.delete(); }
                    Op::Left => { e.left(); }
                    Op::Right => { e.right(); }
                    Op::Up => { e.up(); }
                    Op::Down => { e.down(); }
                    Op::Home => { e.home(); }
                    Op::End => { e.end(); }
                    Op::Tab => { e.tab(); }
                    Op::Caret(i) => e.set_caret(i),
                    Op::Click(x, y) => e.set_caret_at(Vec2::new(x, y)),
                }

                // Assert
                prop_assert!(e.caret() <= e.text().len());
                prop_assert!(e.text().is_char_boundary(e.caret()));
            }
        }
    }
    // ---- T31 text in shapes and cells -------------------------------------

    fn host_rect() -> Shape {
        Shape::Rect {
            a: Vec2::ZERO,
            b: Vec2::new(100.0, 50.0),
            style: Style {
                color: ColorId::new(2).unwrap_or(ColorId::INK),
                width: 1.0,
            },
            fill: None,
            label: None,
            text: None,
        }
    }

    #[test]
    fn hosted_edit_refits_as_text_is_typed() {
        // Arrange: the rectangle's text frame is (10, 5)-(90, 45).
        let id = crate::core::document::ShapeId(4);
        let Some(mut e) = TextEdit::open_in(id, &host_rect(), TextSlot::Shape, 10.0) else {
            panic!("a rectangle hosts text");
        };
        assert_eq!(e.text(), "");
        assert_eq!(e.target(), None, "not a text block");
        let host = e.host().copied();
        assert_eq!(host.map(|h| (h.id, h.slot)), Some((id, TextSlot::Shape)));
        assert_eq!(e.style.color, host_rect().style().color);

        // Act: "ab" at 10 fits.
        e.insert('a');
        e.insert('b');

        // Assert: the edit is a text block centred in the frame.
        let Shape::Text { origin, size, .. } = e.shape() else {
            panic!("an edit is drawn as a text block");
        };
        assert!(approx_eq(size, 10.0, 1e-4));
        assert!(origin.approx_eq(Vec2::new(44.0, 18.75), 1e-4), "{origin:?}");
        assert!(e.bounds().center().approx_eq(Vec2::new(50.0, 25.0), 1e-4));
        let [top, _] = e.caret_line();
        assert!(top.approx_eq(Vec2::new(56.0, 18.75), 1e-4), "{top:?}");

        // Typing past the frame shrinks it; the stored size stays 10.
        for ch in "cdefghijklmn".chars() {
            e.insert(ch);
        }
        let Shape::Text { size: shown, .. } = e.shape() else {
            panic!("an edit is drawn as a text block");
        };
        assert!(approx_eq(shown, 80.0 / (14.0 * 0.6), 1e-3));
        assert_eq!(
            e.shape_text(),
            ShapeText::new("abcdefghijklmn".to_owned(), 10.0)
        );
    }

    #[test]
    fn hosted_edit_opens_existing_text_with_caret_at_end() {
        // Arrange
        let shape =
            host_rect().with_slot_text(TextSlot::Shape, ShapeText::new("xy".to_owned(), 7.0));

        // Act
        let Some(e) = TextEdit::open_in(
            crate::core::document::ShapeId(1),
            &shape,
            TextSlot::Shape,
            10.0,
        ) else {
            panic!("a rectangle hosts text");
        };

        // Assert: its own size, not the new-text size.
        assert_eq!(e.text(), "xy");
        assert_eq!(e.caret(), 2);
        assert!(approx_eq(e.size, 7.0, 1e-6));
    }

    #[test]
    fn hosted_edit_blank_text_is_none_and_wrong_slots_do_not_open() {
        let id = crate::core::document::ShapeId(1);
        let Some(mut e) = TextEdit::open_in(id, &host_rect(), TextSlot::Shape, 10.0) else {
            panic!("a rectangle hosts text");
        };
        e.insert(' ');
        assert_eq!(e.shape_text(), None);

        let cell = TextSlot::Cell { col: 0, row: 0 };
        assert!(TextEdit::open_in(id, &host_rect(), cell, 10.0).is_none());
        let line = Shape::Line {
            a: Vec2::ZERO,
            b: Vec2::new(1.0, 1.0),
            style: STYLE,
        };
        assert!(TextEdit::open_in(id, &line, TextSlot::Shape, 10.0).is_none());
    }

    // ---- T37 remembered text size ------------------------------------------

    #[test]
    fn edit_step_size_marks_edit_resized() {
        // Arrange: 18 px at zoom 1; the top of the ladder is 76 px.
        let mut e = TextEdit::new(Vec2::ZERO, 18.0, STYLE);
        let mut top = TextEdit::new(Vec2::ZERO, 76.0, STYLE);
        assert!(!e.resized());

        // Act
        let stepped = e.step_size(true, 1.0);
        let clamped = top.step_size(true, 1.0);

        // Assert: only a step that changed the size counts.
        assert!(stepped && e.resized());
        assert!(!clamped && !top.resized());
    }

    #[test]
    fn state_new_size_px_prefers_remembered_size() {
        // Arrange
        let fresh = State::default();
        let remembered = State {
            size_px: Some(30.0),
            ..State::default()
        };

        // Act / Assert: the width rule, then the remembered size.
        assert!(approx_eq(fresh.new_size_px(3.0), 18.0, 1e-6));
        assert!(approx_eq(remembered.new_size_px(3.0), 30.0, 1e-6));
    }

    proptest! {
        #[test]
        fn edit_random_steps_keep_size_finite_and_flag_resized(
            start in 0.1f32..200.0,
            steps in prop::collection::vec((any::<bool>(), 0.05f32..20.0), 0..40),
        ) {
            // Arrange
            let mut e = TextEdit::new(Vec2::ZERO, start, STYLE);
            let mut any_step = false;

            // Act
            for (grow, zoom) in steps {
                any_step |= e.step_size(grow, zoom);

                // Assert
                prop_assert!(e.size.is_finite() && e.size > 0.0);
                prop_assert_eq!(e.resized(), any_step);
            }
        }
    }

    // ---- T83 paste text ----------------------------------------------------

    #[test]
    fn clean_paste_normalises_line_breaks() {
        assert_eq!(clean_paste("a\r\nb\rc\nd"), "a\nb\nc\nd");
        assert_eq!(clean_paste("\r\r\n"), "\n\n");
    }

    #[test]
    fn clean_paste_drops_control_characters() {
        assert_eq!(
            clean_paste("a\u{0}b\u{7}c\u{1b}[0m\u{7f}\u{85}d"),
            "abc[0md"
        );
    }

    #[test]
    fn clean_paste_tab_is_the_tab_key_spaces() {
        assert_eq!(clean_paste("a\tb"), format!("a{}b", " ".repeat(TAB_SPACES)));
    }

    #[test]
    fn clean_paste_cuts_at_the_limit() {
        // Arrange
        let long = "a".repeat(PASTE_MAX_BYTES + 10);

        // Act
        let cleaned = clean_paste(&long);

        // Assert
        assert_eq!(cleaned.len(), PASTE_MAX_BYTES);
    }

    #[test]
    fn clean_paste_cuts_on_a_char_boundary() {
        // Arrange: one byte, then two-byte characters past the limit, so
        // the limit falls inside one of them.
        let long = format!("a{}", "β".repeat(PASTE_MAX_BYTES));

        // Act
        let cleaned = clean_paste(&long);

        // Assert
        assert_eq!(cleaned.len(), PASTE_MAX_BYTES - 1);
        assert!(cleaned.ends_with('β'));
    }

    #[test]
    fn clean_paste_limit_counts_expanded_tabs() {
        // Arrange: a tab's spaces do not fit in the two bytes left.
        let long = format!("{}\tb", "a".repeat(PASTE_MAX_BYTES - 2));

        // Act
        let cleaned = clean_paste(&long);

        // Assert
        assert_eq!(cleaned.len(), PASTE_MAX_BYTES - 2);
        assert!(cleaned.ends_with('a'));
    }

    proptest! {
        #[test]
        fn clean_paste_any_text_is_bounded_and_clean(
            chars in prop::collection::vec(any::<char>(), 0..200),
        ) {
            // Arrange
            let text: String = chars.into_iter().collect();

            // Act
            let cleaned = clean_paste(&text);

            // Assert
            prop_assert!(cleaned.len() <= PASTE_MAX_BYTES);
            prop_assert!(cleaned.chars().all(|c| c == '\n' || !c.is_control()));
        }
    }

    #[test]
    fn edit_paste_inserts_at_caret_and_moves_past_it() {
        // Arrange
        let mut e = edit("ac", 1);

        // Act
        let changed = e.paste("xβ\ny");

        // Assert
        assert!(changed);
        assert_eq!(e.text(), "axβ\nyc");
        assert_eq!(e.caret(), 1 + "xβ\ny".len());
    }

    #[test]
    fn edit_paste_cleans_the_text() {
        let mut e = edit("", 0);

        assert!(e.paste("a\r\n\u{7}b"));

        assert_eq!(e.text(), "a\nb");
        assert_eq!(e.caret(), 3);
    }

    #[test]
    fn edit_paste_of_nothing_changes_nothing() {
        for text in ["", "\u{7}\u{0}"] {
            // Arrange
            let mut e = edit("ab", 1);

            // Act
            let changed = e.paste(text);

            // Assert
            assert!(!changed, "{text:?}");
            assert_eq!(e.text(), "ab");
            assert_eq!(e.caret(), 1);
        }
    }

    // ---- T278 select text in a block ---------------------------------------

    /// An edit of `text` with the selection from `fixed` to `caret`.
    fn selecting(text: &str, fixed: usize, caret: usize) -> TextEdit {
        let mut e = edit(text, caret);
        e.fixed = fixed;
        e
    }

    /// Lines at bytes 0, 8 and 19; 22 bytes.
    const LINES: &str = "one two\nthree four\nsix";

    #[test]
    fn go_with_extend_keeps_the_fixed_end() {
        // From 13, after "three".
        for (to, want) in [
            (CaretMove::Left, 12),
            (CaretMove::Right, 14),
            (CaretMove::WordLeft, 8),
            (CaretMove::WordRight, 18),
            (CaretMove::Up, 5),
            (CaretMove::Down, 22),
            (CaretMove::LineStart, 8),
            (CaretMove::LineEnd, 18),
            (CaretMove::TextStart, 0),
            (CaretMove::TextEnd, 22),
        ] {
            // Arrange
            let mut extended = edit(LINES, 13);
            let mut moved = edit(LINES, 13);

            // Act / Assert
            assert!(extended.go(to, true), "{to:?}");
            assert_eq!(extended.caret(), want, "{to:?}");
            let range = want.min(13)..want.max(13);
            assert_eq!(extended.selection(), Some(range), "{to:?}");
            assert!(moved.go(to, false), "{to:?}");
            assert_eq!((moved.caret(), moved.selection()), (want, None), "{to:?}");
        }
    }

    #[test]
    fn go_back_to_the_fixed_end_selects_nothing() {
        let mut e = edit("aβc", 1);

        assert!(e.go(CaretMove::Right, true));
        assert_eq!(e.selection(), Some(1..3));
        assert!(e.go(CaretMove::Left, true));
        assert_eq!((e.caret(), e.selection()), (1, None));
    }

    #[test]
    fn go_left_and_right_with_a_selection_go_to_its_ends() {
        for (fixed, caret) in [(2, 4), (4, 2)] {
            for (to, want) in [(CaretMove::Left, 2), (CaretMove::Right, 4)] {
                let mut e = selecting("abcdef", fixed, caret);

                assert!(e.go(to, false), "{to:?} from {fixed}, {caret}");

                assert_eq!((e.caret(), e.selection()), (want, None), "{to:?}");
            }
        }
    }

    #[test]
    fn go_up_and_down_with_a_selection_move_from_the_caret() {
        for (fixed, caret, to, want) in [
            (8, 13, CaretMove::Down, 22),
            (8, 13, CaretMove::Up, 5),
            (13, 8, CaretMove::Down, 19),
            (13, 8, CaretMove::Up, 0),
        ] {
            let mut e = selecting(LINES, fixed, caret);
            assert!(e.go(to, false), "{to:?} from {caret}");
            assert_eq!((e.caret(), e.selection()), (want, None), "{to:?}");
        }

        // On the first line only the selection goes away.
        let mut e = selecting(LINES, 5, 2);
        assert!(e.go(CaretMove::Up, false));
        assert_eq!((e.caret(), e.selection()), (2, None));
        assert!(!e.go(CaretMove::Up, false));
    }

    #[test]
    fn select_all_puts_the_caret_at_the_end() {
        let mut e = edit("aβ\nc", 1);

        assert!(e.select_all());
        assert_eq!((e.caret(), e.selection()), (5, Some(0..5)));
        assert!(!e.select_all(), "all is selected already");
        assert!(!edit("", 0).select_all());
    }

    #[test]
    fn edits_replace_the_selection() {
        type Act = fn(&mut TextEdit) -> bool;
        let cases: [(Act, &str, usize); 4] = [
            (|e| e.insert('β'), "aβd", 3),
            (|e| e.insert('\n'), "a\nd", 2),
            (TextEdit::tab, "a    d", 5),
            (|e| e.paste("xy\r\nz"), "axy\nzd", 5),
        ];
        for (act, want, caret) in cases {
            for (fixed, at) in [(1, 3), (3, 1)] {
                let mut e = selecting("abcd", fixed, at);

                assert!(act(&mut e), "{want:?}");

                assert_eq!(e.text(), want);
                assert_eq!((e.caret(), e.selection()), (caret, None), "{want:?}");
            }
        }
    }

    /// T279 AC-1.
    #[test]
    fn selected_text_is_the_source_between_the_ends() {
        // "ação" is bytes 0 to 6, the formula 7 to 20.
        const SOURCE: &str = "ação\n$\\frac{1}{2}$ b";
        for (from, to, want) in [
            (0, 6, "ação"),
            (1, 3, "ç"),
            (3, 8, "ão\n$"),
            (7, 20, "$\\frac{1}{2}$"),
            (20, 22, " b"),
            (0, 22, SOURCE),
        ] {
            for (fixed, caret) in [(from, to), (to, from)] {
                let e = selecting(SOURCE, fixed, caret);
                assert_eq!(e.selected_text(), Some(want), "{fixed} to {caret}");
            }
        }

        // Nothing is selected.
        assert_eq!(edit(SOURCE, 3).selected_text(), None);
        assert_eq!(edit("", 0).selected_text(), None);
    }

    #[test]
    fn backspace_and_delete_remove_only_the_selection() {
        type Act = fn(&mut TextEdit) -> bool;
        let acts: [Act; 4] = [
            TextEdit::backspace,
            TextEdit::delete,
            |e| e.delete_word(false),
            |e| e.delete_word(true),
        ];
        for act in acts {
            for (fixed, at) in [(1, 3), (3, 1)] {
                let mut e = selecting("abcd", fixed, at);

                assert!(act(&mut e));

                assert_eq!(e.text(), "ad");
                assert_eq!((e.caret(), e.selection()), (1, None));
            }
        }
    }

    #[test]
    fn empty_paste_keeps_the_selection() {
        for text in ["", "\u{7}"] {
            let mut e = selecting("abcd", 1, 3);

            assert!(!e.paste(text), "{text:?}");

            assert_eq!(e.text(), "abcd");
            assert_eq!((e.caret(), e.selection()), (3, Some(1..3)));
        }

        // A new size keeps it too.
        let mut e = selecting("abcd", 1, 3);
        assert!(e.step_size(true, 1.0));
        assert_eq!(e.selection(), Some(1..3));
    }

    #[test]
    fn delete_word_removes_to_the_word_bound() {
        for (caret, forward, want, at) in [
            (7, false, "one   ", 4),
            (9, false, "one ", 4),
            (3, true, "one  ", 3),
            (7, true, "one two", 7),
        ] {
            let mut e = edit("one two  ", caret);

            assert!(e.delete_word(forward), "{caret} {forward}");

            assert_eq!(e.text(), want, "{caret} {forward}");
            assert_eq!((e.caret(), e.selection()), (at, None));
        }
        assert!(!edit("ab", 0).delete_word(false));
        assert!(!edit("ab", 2).delete_word(true));
    }

    /// A text as characters, and both ends as character indices.
    #[derive(Debug, Default)]
    struct Model {
        chars: Vec<char>,
        caret: usize,
        fixed: usize,
    }

    impl Model {
        fn text(&self) -> String {
            self.chars.iter().collect()
        }

        fn byte(&self, index: usize) -> usize {
            self.chars[..index].iter().map(|c| c.len_utf8()).sum()
        }

        /// Start and end of every line.
        fn lines(&self) -> Vec<(usize, usize)> {
            let mut lines = Vec::new();
            let mut start = 0;
            for (i, &ch) in self.chars.iter().enumerate() {
                if ch == '\n' {
                    lines.push((start, i));
                    start = i + 1;
                }
            }
            lines.push((start, self.chars.len()));
            lines
        }

        /// The caret at `line` and `col`, both clamped.
        fn at(&self, line: usize, col: usize) -> usize {
            let lines = self.lines();
            let (start, end) = lines[line.min(lines.len() - 1)];
            (start + col).min(end)
        }

        fn is_word(&self, index: usize) -> bool {
            self.chars[index].is_alphanumeric() || self.chars[index] == '_'
        }

        fn word_left(&self) -> usize {
            let mut i = self.caret;
            while i > 0 && !self.is_word(i - 1) {
                i -= 1;
            }
            while i > 0 && self.is_word(i - 1) {
                i -= 1;
            }
            i
        }

        fn word_right(&self) -> usize {
            let mut i = self.caret;
            while i < self.chars.len() && !self.is_word(i) {
                i += 1;
            }
            while i < self.chars.len() && self.is_word(i) {
                i += 1;
            }
            i
        }

        fn target(&self, to: CaretMove, extend: bool) -> usize {
            let lines = self.lines();
            let line = lines
                .iter()
                .filter(|(start, _)| *start <= self.caret)
                .count()
                - 1;
            let col = self.caret - lines[line].0;
            let jumps = !extend && self.caret != self.fixed;
            match to {
                CaretMove::Left if jumps => self.caret.min(self.fixed),
                CaretMove::Right if jumps => self.caret.max(self.fixed),
                CaretMove::Left => self.caret.saturating_sub(1),
                CaretMove::Right => (self.caret + 1).min(self.chars.len()),
                CaretMove::WordLeft => self.word_left(),
                CaretMove::WordRight => self.word_right(),
                CaretMove::Up if line == 0 => self.caret,
                CaretMove::Up => self.at(line - 1, col),
                CaretMove::Down if line + 1 == lines.len() => self.caret,
                CaretMove::Down => self.at(line + 1, col),
                CaretMove::LineStart => lines[line].0,
                CaretMove::LineEnd => lines[line].1,
                CaretMove::TextStart => 0,
                CaretMove::TextEnd => self.chars.len(),
            }
        }

        /// Puts `with` in place of the characters from `a` to `b`.
        fn replace(&mut self, a: usize, b: usize, with: &str) {
            let (from, to) = (a.min(b), a.max(b));
            self.chars.splice(from..to, with.chars());
            self.caret = from + with.chars().count();
            self.fixed = self.caret;
        }

        /// Removes the selection, or up to `to` when there is none.
        fn remove(&mut self, to: usize) {
            let end = if self.caret == self.fixed {
                to
            } else {
                self.fixed
            };
            self.replace(self.caret, end, "");
        }
    }

    #[derive(Debug, Clone)]
    enum SelectOp {
        Insert(char),
        Tab,
        Paste(String),
        Backspace,
        Delete,
        DeleteWord(bool),
        Go(CaretMove, bool),
        All,
        /// A press or, with `true`, a drag to a line and a column.
        Point(u8, u8, bool),
    }

    fn arb_select_op() -> impl Strategy<Value = SelectOp> {
        let ch = || prop::sample::select(vec!['a', '7', '_', ' ', '-', '\n', 'β', 'é', '∑', '𝔸']);
        let moves = prop::sample::select(vec![
            CaretMove::Left,
            CaretMove::Right,
            CaretMove::WordLeft,
            CaretMove::WordRight,
            CaretMove::Up,
            CaretMove::Down,
            CaretMove::LineStart,
            CaretMove::LineEnd,
            CaretMove::TextStart,
            CaretMove::TextEnd,
        ]);
        prop_oneof![
            6 => ch().prop_map(SelectOp::Insert),
            1 => Just(SelectOp::Tab),
            2 => prop::collection::vec(prop_oneof![4 => ch(), 1 => Just('\r'), 1 => Just('\t')], 0..6)
                .prop_map(|chars| SelectOp::Paste(chars.into_iter().collect())),
            1 => Just(SelectOp::Backspace),
            1 => Just(SelectOp::Delete),
            1 => any::<bool>().prop_map(SelectOp::DeleteWord),
            8 => (moves, any::<bool>()).prop_map(|(to, extend)| SelectOp::Go(to, extend)),
            1 => Just(SelectOp::All),
            3 => (0u8..6, 0u8..12, any::<bool>())
                .prop_map(|(line, col, drag)| SelectOp::Point(line, col, drag)),
        ]
    }

    proptest! {
        #[test]
        fn edit_random_operations_match_a_simple_model(
            ops in prop::collection::vec(arb_select_op(), 0..80),
        ) {
            // Arrange
            let mut e = TextEdit::new(Vec2::ZERO, 10.0, STYLE);
            let mut m = Model::default();

            for op in ops {
                // Act
                let before = (m.text(), m.caret, m.fixed);
                let changed = match &op {
                    SelectOp::Insert(ch) => {
                        m.replace(m.caret, m.fixed, &ch.to_string());
                        e.insert(*ch)
                    }
                    SelectOp::Tab => {
                        m.replace(m.caret, m.fixed, &" ".repeat(TAB_SPACES));
                        e.tab()
                    }
                    SelectOp::Paste(text) => {
                        let cleaned = clean_paste(text);
                        if !cleaned.is_empty() {
                            m.replace(m.caret, m.fixed, &cleaned);
                        }
                        // The same text over itself still counts.
                        prop_assert_eq!(e.paste(text), !cleaned.is_empty());
                        before != (m.text(), m.caret, m.fixed)
                    }
                    SelectOp::Backspace => {
                        m.remove(m.caret.saturating_sub(1));
                        e.backspace()
                    }
                    SelectOp::Delete => {
                        m.remove((m.caret + 1).min(m.chars.len()));
                        e.delete()
                    }
                    SelectOp::DeleteWord(forward) => {
                        m.remove(if *forward { m.word_right() } else { m.word_left() });
                        e.delete_word(*forward)
                    }
                    SelectOp::Go(to, extend) => {
                        m.caret = m.target(*to, *extend);
                        if !extend {
                            m.fixed = m.caret;
                        }
                        e.go(*to, *extend)
                    }
                    SelectOp::All => {
                        m.fixed = 0;
                        m.caret = m.chars.len();
                        e.select_all()
                    }
                    SelectOp::Point(line, col, drag) => {
                        // Cells of 6 by 12.5: on a column, inside a line.
                        let p = Vec2::new(f32::from(*col) * 6.0, f32::from(*line) * 12.5 + 6.0);
                        m.caret = m.at(usize::from(*line), usize::from(*col));
                        if *drag {
                            e.extend_to(p)
                        } else {
                            m.fixed = m.caret;
                            e.set_caret_at(p);
                            before != (m.text(), m.caret, m.fixed)
                        }
                    }
                };

                // Assert
                prop_assert_eq!(e.text(), m.text(), "{:?}", op);
                prop_assert_eq!(e.caret(), m.byte(m.caret), "{:?}", op);
                prop_assert_eq!(e.fixed, m.byte(m.fixed), "{:?}", op);
                prop_assert!(e.text().is_char_boundary(e.caret()));
                prop_assert!(e.text().is_char_boundary(e.fixed));
                let after = (m.text(), m.caret, m.fixed);
                let types = matches!(op, SelectOp::Insert(_) | SelectOp::Tab);
                prop_assert_eq!(changed, types || before != after, "{:?}", op);
            }
        }
    }

    // ---- T280 undo and redo while typing -----------------------------------

    /// `text` opened with the selection from `fixed` to `caret`, no steps.
    fn opened(text: &str, fixed: usize, caret: usize) -> TextEdit {
        let shape = Shape::Text {
            origin: Vec2::ZERO,
            text: text.to_owned(),
            size: 10.0,
            style: STYLE,
        };
        let Some(mut e) = TextEdit::open(ShapeId(1), &shape, Vec2::ZERO) else {
            panic!("a text shape opens");
        };
        e.set_caret(caret);
        e.fixed = fixed;
        e
    }

    fn type_in(e: &mut TextEdit, text: &str) {
        for ch in text.chars() {
            e.insert(ch);
        }
    }

    /// All that a step gives back.
    fn seen(e: &TextEdit) -> (String, usize, usize, f32, bool) {
        (e.text.clone(), e.caret, e.fixed, e.size, e.resized)
    }

    /// Takes back every step and checks the text after each.
    fn assert_undo_texts(e: &mut TextEdit, texts: &[&str]) {
        for want in texts {
            assert!(e.undo(), "a step back to {want:?}");
            assert_eq!(e.text(), *want);
        }
        assert!(!e.can_undo() && !e.undo(), "steps left after {texts:?}");
    }

    // AC-1

    #[test]
    fn undo_restores_text_caret_and_selection() {
        // Arrange
        let mut e = opened("one two", 4, 7);
        let before = seen(&e);

        // Act / Assert: a paste over the selection.
        assert!(e.paste("x") && e.can_undo());
        assert_eq!(e.text(), "one x");
        assert!(e.undo());
        assert_eq!(seen(&e), before);

        // Act / Assert: a size, and whether it was changed.
        assert!(e.step_size(true, 1.0) && e.resized());
        assert!(e.undo());
        assert_eq!(seen(&e), before);
    }

    #[test]
    fn undo_then_redo_gives_back_the_state_before_undo() {
        // Arrange: the caret moved after the change.
        let mut e = opened("ab", 2, 2);
        e.insert('c');
        e.go(CaretMove::Left, true);
        let last = seen(&e);

        // Act / Assert
        assert!(e.undo() && e.can_redo());
        assert_eq!(e.text(), "ab");
        assert!(e.redo() && !e.can_redo() && e.can_undo());
        assert_eq!(seen(&e), last);
    }

    #[test]
    fn steps_are_not_part_of_equality() {
        // A loaded snapshot has no steps and equals the saved editor.
        let mut e = opened("ab", 2, 2);
        e.insert('c');

        assert_eq!(e, opened("abc", 3, 3));
        assert_ne!(e, opened("abc", 2, 3));
    }

    proptest! {
        #[test]
        fn edit_random_changes_undo_and_redo_as_a_list_of_states(
            ops in prop::collection::vec((arb_select_op(), 0u8..12), 0..60),
        ) {
            // Arrange
            let mut e = TextEdit::new(Vec2::ZERO, 10.0, STYLE);
            let start = seen(&e);
            for (op, other) in ops {
                match (other, op) {
                    (0, _) => { e.undo(); }
                    (1, _) => { e.redo(); }
                    (2, _) => { e.step_size(true, 1.0); }
                    (_, SelectOp::Insert(ch)) => { e.insert(ch); }
                    (_, SelectOp::Tab) => { e.tab(); }
                    (_, SelectOp::Paste(text)) => { e.paste(&text); }
                    (_, SelectOp::Backspace) => { e.backspace(); }
                    (_, SelectOp::Delete) => { e.delete(); }
                    (_, SelectOp::DeleteWord(forward)) => { e.delete_word(forward); }
                    (_, SelectOp::Go(to, extend)) => { e.go(to, extend); }
                    (_, SelectOp::All) => { e.select_all(); }
                    (_, SelectOp::Point(line, col, drag)) => {
                        let p = Vec2::new(f32::from(col) * 6.0, f32::from(line) * 12.5 + 6.0);
                        if drag { e.extend_to(p); } else { e.set_caret_at(p); }
                    }
                }
            }
            while e.redo() {}

            // Act
            let mut back = vec![seen(&e)];
            while e.undo() {
                back.push(seen(&e));
            }
            let mut forth = vec![seen(&e)];
            while e.redo() {
                forth.push(seen(&e));
            }

            // Assert
            prop_assert_eq!(back.last(), Some(&start));
            forth.reverse();
            prop_assert_eq!(forth, back);
        }
    }

    // AC-2

    #[test]
    fn typed_characters_are_one_step_up_to_a_space() {
        let mut e = opened("", 0, 0);
        type_in(&mut e, "one two");
        assert_undo_texts(&mut e, &["one ", ""]);

        // A second space is a step.
        let mut e = opened("", 0, 0);
        type_in(&mut e, "a  b");
        assert_undo_texts(&mut e, &["a  ", "a ", ""]);
    }

    #[test]
    fn line_break_and_tab_end_the_step() {
        let mut e = opened("", 0, 0);
        type_in(&mut e, "a\nb");
        e.tab();
        e.insert('c');
        assert_undo_texts(&mut e, &["a\nb    ", "a\n", ""]);
    }

    #[test]
    fn caret_move_ends_the_step() {
        type Move = fn(&mut TextEdit);
        let moves: [(&str, Move); 21] = [
            ("left", |e| assert!(e.left())),
            ("right", |e| assert!(e.right())),
            ("up", |e| assert!(e.up())),
            ("down", |e| assert!(e.down())),
            ("home", |e| assert!(e.home())),
            ("end", |e| assert!(e.end())),
            ("word left", |e| assert!(e.go(CaretMove::WordLeft, false))),
            ("word right", |e| assert!(e.go(CaretMove::WordRight, false))),
            ("start", |e| assert!(e.go(CaretMove::TextStart, false))),
            ("text end", |e| assert!(e.go(CaretMove::TextEnd, false))),
            ("extend", |e| assert!(e.go(CaretMove::Left, true))),
            ("all", |e| assert!(e.select_all())),
            ("caret", |e| e.set_caret(0)),
            ("point", |e| e.set_caret_at(Vec2::ZERO)),
            ("extend to", |e| assert!(e.extend_to(Vec2::ZERO))),
            // There and back: the caret is where it was.
            ("left right", |e| assert!(e.left() && e.right())),
            ("up down", |e| assert!(e.up() && e.down())),
            ("extend back", |e| {
                assert!(e.go(CaretMove::Left, true) && e.go(CaretMove::Right, true));
            }),
            ("caret back", |e| {
                e.set_caret(0);
                e.set_caret(5);
            }),
            ("point back", |e| {
                e.set_caret_at(Vec2::ZERO);
                e.set_caret(5);
            }),
            ("extend to back", |e| {
                e.extend_to(Vec2::ZERO);
                e.set_caret(5);
            }),
        ];
        for (name, go) in moves {
            // Arrange: "x" typed between "c" and "d", the caret at 5.
            let mut e = opened("ab\ncd\nef", 4, 4);
            let start = seen(&e);
            e.insert('x');
            go(&mut e);
            let after_go = seen(&e);

            // Act
            e.insert('y');

            // Assert
            assert!(e.undo(), "{name}");
            assert_eq!(seen(&e), after_go, "{name}");
            assert!(e.undo(), "{name}");
            assert_eq!(seen(&e), start, "{name}");
            assert!(!e.can_undo(), "{name}");
        }
    }

    #[test]
    fn caret_move_that_goes_nowhere_keeps_the_step() {
        // Arrange
        let mut e = opened("", 0, 0);
        let end = Vec2::new(1000.0, 0.0);
        e.insert('a');

        // Act: the caret is at the end already.
        assert!(!e.right() && !e.end() && !e.down() && !e.extend_to(end));
        e.set_caret(1);
        e.set_caret_at(end);
        e.insert('b');

        // Assert
        assert_undo_texts(&mut e, &[""]);
    }

    #[test]
    fn typing_over_a_selection_is_one_step_with_the_next_characters() {
        // Arrange
        let mut e = opened("one two", 0, 3);
        let start = seen(&e);

        // Act
        type_in(&mut e, "xy");

        // Assert
        assert_eq!(e.text(), "xy two");
        assert_undo_texts(&mut e, &["one two"]);
        assert_eq!(seen(&e), start);
    }

    #[test]
    fn backspaces_in_a_row_are_one_step() {
        // Backspaces, then deletes.
        let mut e = opened("abcd", 2, 2);
        assert!(e.backspace() && e.backspace() && e.delete() && e.delete());
        assert_eq!(e.text(), "");
        assert_undo_texts(&mut e, &["cd", "abcd"]);
        assert_eq!((e.caret, e.fixed), (2, 2));

        // Typing is another kind of change.
        let mut e = opened("", 0, 0);
        type_in(&mut e, "ab");
        e.backspace();
        e.insert('c');
        assert_undo_texts(&mut e, &["a", "ab", ""]);
    }

    #[test]
    fn paste_removed_selection_removed_word_and_size_are_one_step_each() {
        // Arrange
        type Before = fn(&mut TextEdit);
        type Change = fn(&mut TextEdit) -> bool;
        let select: Before = |e| assert!(e.go(CaretMove::Left, true));
        let stay: Before = |_| {};
        let changes: [(Before, Change); 8] = [
            (stay, |e| e.paste("p")),
            (stay, |e| e.paste("q")),
            (stay, |e| e.step_size(true, 1.0)),
            (stay, |e| e.step_size(true, 1.0)),
            (stay, |e| e.delete_word(false)),
            (stay, |e| e.delete_word(false)),
            (select, TextEdit::backspace),
            (select, TextEdit::delete),
        ];
        let mut e = opened("aa bb cc dd", 11, 11);
        let mut states = Vec::new();

        // Act
        for (before, change) in changes {
            before(&mut e);
            states.push(seen(&e));
            assert!(change(&mut e));
        }
        states.push(seen(&e));

        // Assert
        for state in states.iter().rev().skip(1) {
            assert!(e.undo());
            assert_eq!(&seen(&e), state);
        }
        assert!(!e.can_undo());
        for state in states.iter().skip(1) {
            assert!(e.redo());
            assert_eq!(&seen(&e), state);
        }
        assert!(!e.can_redo());

        // Typing does not join a paste, before or after it.
        let mut e = opened("", 0, 0);
        e.insert('a');
        e.paste("b");
        e.insert('c');
        assert_undo_texts(&mut e, &["ab", "a", ""]);
    }

    // AC-3

    #[test]
    fn undo_and_redo_without_a_step_change_nothing() {
        let mut e = opened("ab", 0, 1);
        let before = seen(&e);

        assert!(!e.can_undo() && !e.can_redo());
        assert!(!e.undo() && !e.redo());
        assert_eq!((seen(&e), e.steps_bytes()), (before, 0));
    }

    #[test]
    fn new_change_drops_the_steps_to_bring_back() {
        // Arrange
        let mut e = opened("", 0, 0);
        type_in(&mut e, "a b");
        assert!(e.undo());

        // Act / Assert: a move of the caret keeps them.
        assert!(e.left() && e.can_redo() && e.redo());
        assert_eq!(e.text(), "a b");

        // Act / Assert: a change does not. The caret is where it was moved.
        assert!(e.undo() && e.can_redo());
        e.insert('c');
        assert_eq!(e.text(), "ac ");
        assert!(!e.can_redo() && !e.redo());
        assert_undo_texts(&mut e, &["a ", ""]);
    }

    #[test]
    fn change_that_does_nothing_is_no_step() {
        // Arrange: a step to bring back, the caret at the start.
        let mut e = opened("ab", 0, 0);
        e.insert('x');
        assert!(e.undo());

        // Act / Assert
        assert!(!e.backspace() && !e.delete_word(false));
        assert!(!e.paste("") && !e.paste("\u{7}"));
        assert!(!e.step_size(true, f32::NAN));
        e.set_caret(2);
        assert!(!e.delete() && !e.delete_word(true));
        e.size = 76.0;
        assert!(!e.step_size(true, 1.0));
        assert!(!e.can_undo() && e.can_redo());

        // Nor does it end the step being typed.
        let mut e = opened("", 0, 0);
        e.insert('a');
        assert!(!e.delete() && !e.paste(""));
        e.insert('b');
        assert_undo_texts(&mut e, &[""]);
    }

    // AC-5

    #[test]
    fn steps_stay_under_the_limit_and_the_oldest_go_first() {
        const UNIT: usize = PASTE_MAX_BYTES;

        // One step holds its text and the struct.
        let mut e = opened("ab", 2, 2);
        e.insert('c');
        assert_eq!(e.steps_bytes(), 2 + size_of::<Moment>());

        // Arrange: 20 pastes, each on a text one unit longer. A limit of 64
        // units holds the texts of 19, 18 and 17.
        let mut e = opened("", 0, 0);
        for _ in 0..20 {
            assert!(e.paste(&"x".repeat(UNIT)));
            assert!(e.steps_bytes() <= STEPS_MAX_BYTES);
        }

        // Act / Assert
        for units in [19, 18, 17] {
            assert!(e.undo() && e.steps_bytes() <= STEPS_MAX_BYTES);
            assert_eq!(e.text().len(), units * UNIT);
        }
        assert!(!e.can_undo());
        for units in [18, 19, 20] {
            assert!(e.redo() && e.steps_bytes() <= STEPS_MAX_BYTES);
            assert_eq!(e.text().len(), units * UNIT);
        }

        // Arrange: a step of 30 units, a small one, and 40 units on screen.
        let mut e = opened(&"a".repeat(30 * UNIT), 0, 30 * UNIT);
        assert!(e.delete());
        e.insert('b');
        e.text = "c".repeat(40 * UNIT);

        // Act / Assert: the step back needs room, so the oldest goes.
        assert!(e.undo());
        assert!(e.text().is_empty() && !e.can_undo());
        assert!(e.steps_bytes() <= STEPS_MAX_BYTES);
        assert!(e.redo());
        assert_eq!(e.text().len(), 40 * UNIT);
    }

    #[test]
    fn text_over_the_limit_keeps_no_step() {
        // A change of a text that is too long is done, but not kept.
        let mut e = opened(&"a".repeat(STEPS_MAX_BYTES), 0, 0);
        e.insert('b');
        assert_eq!(e.text().len(), STEPS_MAX_BYTES + 1);
        assert!(!e.can_undo());
        assert_eq!(e.steps_bytes(), 0);

        // Nor is one that was taken back.
        let mut e = opened("", 0, 0);
        e.insert('b');
        e.text = "c".repeat(STEPS_MAX_BYTES);
        assert!(e.undo());
        assert!(e.text().is_empty() && !e.can_redo());
        assert_eq!(e.steps_bytes(), 0);
    }

    // ---- T281 select words and lines by clicks -----------------------------

    /// A point in the right half of the cell at `(line, col)` of a text at the
    /// origin, size 10: the character is `col`, the nearest caret `col + 1`.
    fn in_cell(line: u8, col: u8) -> Vec2 {
        Vec2::new(
            (f32::from(col) + 0.75) * 6.0,
            (f32::from(line) + 0.5) * 12.5,
        )
    }

    /// The fixed end and the caret.
    fn ends(e: &TextEdit) -> (usize, usize) {
        (e.fixed, e.caret)
    }

    /// Drags on to each `(line, col)` and checks whether an end changed and
    /// where the ends are.
    #[expect(clippy::type_complexity, reason = "a table of rows, written in place")]
    fn assert_drags(e: &mut TextEdit, by: SelectBy, drags: &[((u8, u8), bool, (usize, usize))]) {
        for &((line, col), changed, want) in drags {
            let moved = e.drag_to(in_cell(line, col), by);
            assert_eq!((moved, ends(e)), (changed, want), "to {line}, {col}");
        }
    }

    #[test]
    fn press_at_selects_by_the_count() {
        for (clicks, (line, col), by, want) in [
            // Inside "three", 8..13.
            (1, (1, 2), SelectBy::Char, (11, 11)),
            (2, (1, 2), SelectBy::Word(10), (8, 13)),
            (3, (1, 2), SelectBy::Line(10), (8, 18)),
            (0, (1, 2), SelectBy::Char, (11, 11)),
            (4, (1, 2), SelectBy::Char, (11, 11)),
            // A space, and right of the last line.
            (2, (0, 3), SelectBy::Word(3), (3, 4)),
            (2, (2, 40), SelectBy::Word(21), (19, 22)),
        ] {
            // Arrange: the selection there was goes away.
            let mut e = selecting(LINES, 1, 5);

            // Act / Assert
            assert_eq!(e.press_at(in_cell(line, col), clicks), by, "{clicks}");
            assert_eq!(ends(&e), want, "{clicks} at {line}, {col}");
            assert_eq!(e.text(), LINES);
        }

        // An empty line has nothing to select.
        for (clicks, by) in [(2, SelectBy::Word(2)), (3, SelectBy::Line(2))] {
            let mut e = edit("a\n\nb", 0);
            assert_eq!(e.press_at(in_cell(1, 5), clicks), by);
            assert_eq!((e.caret(), e.selection()), (2, None));
        }
        assert_eq!(SelectBy::default(), SelectBy::Char);
    }

    #[test]
    fn drag_to_extends_by_words_both_ways() {
        // Arrange: "three" is selected.
        let mut e = edit(LINES, 0);
        let by = e.press_at(in_cell(1, 2), 2);

        // Act / Assert: right, then left of the word of the press, and back.
        assert_drags(
            &mut e,
            by,
            &[
                ((1, 3), false, (8, 13)),
                ((1, 7), true, (8, 18)),
                ((1, 5), true, (8, 14)),
                ((2, 0), true, (8, 22)),
                ((0, 5), true, (13, 4)),
                ((0, 30), false, (13, 4)),
                ((0, 3), true, (13, 3)),
                ((0, 0), true, (13, 0)),
                ((1, 0), true, (8, 13)),
                ((1, 4), false, (8, 13)),
            ],
        );

        // Over an empty line, and from one.
        let mut e = edit("ab cd\n\nef", 0);
        let by = e.press_at(in_cell(2, 0), 2);
        assert_drags(&mut e, by, &[((1, 3), true, (9, 6))]);
        let by = e.press_at(in_cell(1, 0), 2);
        assert_drags(
            &mut e,
            by,
            &[((2, 0), true, (6, 9)), ((0, 0), true, (6, 0))],
        );

        // An index past the text, as a snapshot may have, is its end.
        let mut e = edit(LINES, 0);
        assert_drags(&mut e, SelectBy::Word(99), &[((0, 0), true, (22, 0))]);
    }

    #[test]
    fn drag_to_extends_by_lines_both_ways() {
        // Arrange: "three four" is selected.
        let mut e = edit(LINES, 0);
        let by = e.press_at(in_cell(1, 2), 3);

        // Act / Assert
        assert_drags(
            &mut e,
            by,
            &[
                ((1, 9), false, (8, 18)),
                ((2, 0), true, (8, 22)),
                ((0, 6), true, (18, 0)),
                ((0, 1), false, (18, 0)),
                ((1, 0), true, (8, 18)),
            ],
        );
    }

    #[test]
    fn drag_to_by_characters_is_extend_to() {
        let mut dragged = edit(LINES, 10);
        let mut extended = edit(LINES, 10);

        for (line, col) in [(1, 6), (1, 6), (0, 2), (2, 40), (1, 1)] {
            let p = in_cell(line, col);
            assert_eq!(dragged.drag_to(p, SelectBy::Char), extended.extend_to(p));
            assert_eq!(ends(&dragged), ends(&extended), "to {line}, {col}");
        }
    }

    proptest! {
        #[test]
        fn random_drags_select_whole_words_and_lines(
            chars in prop::collection::vec(
                prop::sample::select(vec!['a', '_', ' ', '+', 'β', '𝔸', '\n']),
                0..24,
            ),
            clicks in 2u8..=3,
            press in (0u8..5, 0u8..12),
            drags in prop::collection::vec((0u8..5, 0u8..12), 0..8),
        ) {
            // Arrange
            let text: String = chars.into_iter().collect();
            let unit = if clicks == 2 { text_layout::word_at } else { text_layout::line_at };
            let under = |(line, col)| {
                let p = in_cell(line, col);
                unit(&text, text_layout::char_from_point(Vec2::ZERO, &text, 10.0, p))
            };
            let mut e = opened(&text, 0, 0);
            let from = under(press);

            // Act
            let by = e.press_at(in_cell(press.0, press.1), clicks);

            // Assert
            prop_assert_eq!(ends(&e), (from.start, from.end));
            for drag in drags {
                let before = ends(&e);
                let changed = e.drag_to(in_cell(drag.0, drag.1), by);
                prop_assert_eq!(changed, ends(&e) != before);

                // The units of the press and of the pointer are inside.
                let (start, end) = (e.fixed.min(e.caret), e.fixed.max(e.caret));
                let to = under(drag);
                prop_assert!(start <= from.start && from.end <= end);
                prop_assert!(start <= to.start && to.end <= end);
                // Neither end cuts a unit.
                prop_assert_eq!(unit(&text, start).start, start);
                let at_end = unit(&text, end);
                prop_assert!(at_end.start == end || at_end.end == end);
                prop_assert_eq!(e.text(), text.as_str());
            }
        }
    }

    // ---- T282 select text by touch -----------------------------------------

    #[test]
    fn selection_ends_are_the_lines_of_both_ends() {
        // The line of the caret at `index` of the same text.
        let line_at = |index| edit(LINES, index).caret_line();

        // In the order of the text, whichever end the caret is.
        for (fixed, caret) in [(4, 10), (10, 4)] {
            let e = selecting(LINES, fixed, caret);
            assert_eq!(e.selection_ends(), Some([line_at(4), line_at(10)]));
        }
        assert_eq!(edit(LINES, 4).selection_ends(), None);

        // In a shape the text is placed in its frame.
        let Some(mut e) = TextEdit::open_in(ShapeId(1), &host_rect(), TextSlot::Shape, 10.0) else {
            panic!("a rectangle has a text slot");
        };
        type_in(&mut e, "abc");
        e.select_all();
        let end = e.caret_line();
        let Some(ends) = e.selection_ends() else {
            panic!("the text is selected");
        };
        assert_eq!(ends[1], end);
        e.set_caret(0);
        assert_eq!(ends[0], e.caret_line());
    }

    #[test]
    fn hold_end_puts_the_caret_at_that_end() {
        for (fixed, caret) in [(4, 10), (10, 4)] {
            let mut e = selecting(LINES, fixed, caret);

            assert!(e.hold_end(TextEnd::Start));
            assert_eq!(ends(&e), (10, 4));
            assert!(e.hold_end(TextEnd::End));
            assert_eq!(ends(&e), (4, 10));
            // The end that is held already.
            assert!(e.hold_end(TextEnd::End));
            assert_eq!(ends(&e), (4, 10));
            assert_eq!(e.text(), LINES);
        }

        let mut e = edit(LINES, 4);
        for end in [TextEnd::Start, TextEnd::End] {
            assert!(!e.hold_end(end));
            assert_eq!(ends(&e), (4, 4));
        }
    }

    // ---- T153 the anchor of an edit ----------------------------------------

    #[test]
    fn edit_new_builds_new_anchor() {
        let e = edit("", 0);

        assert_eq!(e.anchor(), &Anchor::New);
    }

    #[test]
    fn edit_open_builds_block_anchor() {
        // Arrange
        let id = crate::core::document::ShapeId(2);
        let block = Shape::Text {
            origin: Vec2::ZERO,
            text: "hi".to_owned(),
            size: 10.0,
            style: STYLE,
        };

        // Act
        let e = TextEdit::open(id, &block, Vec2::ZERO);

        // Assert
        assert_eq!(e.map(|e| *e.anchor()), Some(Anchor::Block(id)));
    }

    #[test]
    fn edit_open_in_builds_slot_anchor() {
        // Arrange
        let id = crate::core::document::ShapeId(4);

        // Act
        let e = TextEdit::open_in(id, &host_rect(), TextSlot::Shape, 10.0);

        // Assert
        let anchor = e.map(|e| *e.anchor());
        assert!(
            matches!(anchor, Some(Anchor::Slot(h)) if h.id == id && h.slot == TextSlot::Shape),
            "{anchor:?}"
        );
    }

    #[test]
    fn edit_resize_keeps_the_anchor() {
        // Arrange
        let mut e = edit("ab", 1);
        let before = *e.anchor();

        // Act
        let stepped = e.step_size(true, 1.0);

        // Assert
        assert!(stepped && e.resized());
        assert_eq!(e.anchor(), &before);
    }
}
