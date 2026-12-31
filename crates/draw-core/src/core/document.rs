//! Ordered shape store with stable ids and atomic transactions.
//!
//! The [`Document`] is the list of shapes in z-order (index 0 is drawn first,
//! at the bottom). It is only mutated through [`Document::apply`], which takes
//! a [`Transaction`] of [`Edit`]s and either applies all of them or none
//! (ADR-0005, ADR-T06-1). The `tx_*` builders create the common transactions.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::hash::{BuildHasherDefault, Hasher};

use crate::core::background::BackgroundImage;
use crate::core::shape::Shape;
use crate::core::tex::MacroTable;
use crate::core::text_layout::set_macros;

/// Stable identity of a shape in a [`Document`].
///
/// Allocated by [`Document::next_id`]; never reused, even after undo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeId(pub u64);

impl ShapeId {
    /// The raw id value.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Hashes a [`ShapeId`] with one multiplication (Fibonacci hashing). Ids are
/// small sequential integers made by this process, so there is nothing to
/// defend against, and the default `SipHash` showed in the T25 budgets
/// (ADR-T25-2).
#[derive(Debug, Clone, Copy, Default)]
pub struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0 ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

/// Hasher state for maps and sets keyed by [`ShapeId`].
pub type IdBuildHasher = BuildHasherDefault<IdHasher>;

/// A set of shape ids with the cheap [`IdHasher`].
pub type IdSet = HashSet<ShapeId, IdBuildHasher>;

/// The largest time and the largest total of times, in milliseconds: the last
/// one of the year 9999 (ADR-T283-1).
pub const MAX_TIME_MS: u64 = 253_402_300_799_999;

/// When a pen stroke was written, in milliseconds since 1970 UTC
/// (ADR-T283-1). The end is never before the start, and neither is above
/// [`MAX_TIME_MS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrokeTimes {
    /// When the pen went down.
    start_ms: u64,
    /// When the pen went up.
    end_ms: u64,
}

impl StrokeTimes {
    /// The times of a stroke, or `None` if one is above [`MAX_TIME_MS`]. An
    /// end before the start becomes the start: the clock was set back while
    /// the stroke was written.
    #[must_use]
    pub fn new(start_ms: u64, end_ms: u64) -> Option<Self> {
        (start_ms.max(end_ms) <= MAX_TIME_MS).then(|| Self {
            start_ms,
            end_ms: end_ms.max(start_ms),
        })
    }

    /// When the pen went down.
    #[must_use]
    pub const fn start_ms(self) -> u64 {
        self.start_ms
    }

    /// When the pen went up.
    #[must_use]
    pub const fn end_ms(self) -> u64 {
        self.end_ms
    }

    /// How long the stroke took to write.
    #[must_use]
    pub const fn duration_ms(self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }
}

/// One reversible change to a [`Document`].
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// Insert `shape` with `id` so that it ends up at `index` (`0..=len`).
    Insert {
        /// Z-order position after insertion.
        index: usize,
        /// Id of the new shape; must not be present yet.
        id: ShapeId,
        /// The shape to insert; must be finite.
        shape: Shape,
    },
    /// Remove the shape at `index`, which must be exactly `(id, shape)`.
    Remove {
        /// Z-order position of the shape.
        index: usize,
        /// Id expected at `index`.
        id: ShapeId,
        /// Shape expected at `index` (kept so the edit can be inverted).
        shape: Shape,
    },
    /// Replace the shape `id`, which must currently equal `before`, by `after`.
    Replace {
        /// Id of the shape to replace.
        id: ShapeId,
        /// Shape expected before the edit.
        before: Shape,
        /// Shape after the edit; must be finite.
        after: Shape,
    },
    /// Set the lock flag of the shape `id` to `locked`; the flag must
    /// currently be `!locked` (ADR-T107-1).
    Lock {
        /// Id of the shape; must be present.
        id: ShapeId,
        /// The flag after the edit.
        locked: bool,
    },
    /// Replace the page's optional background image layer (T228, ADR-T228-1).
    SetBackground {
        /// Background expected before the edit.
        before: Option<BackgroundImage>,
        /// Background after the edit; must have finite geometry if `Some`.
        after: Option<BackgroundImage>,
    },
}

impl Edit {
    /// The edit that undoes this one.
    #[must_use]
    pub fn inverse(&self) -> Self {
        match self {
            Self::Insert { index, id, shape } => Self::Remove {
                index: *index,
                id: *id,
                shape: shape.clone(),
            },
            Self::Remove { index, id, shape } => Self::Insert {
                index: *index,
                id: *id,
                shape: shape.clone(),
            },
            Self::Replace { id, before, after } => Self::Replace {
                id: *id,
                before: after.clone(),
                after: before.clone(),
            },
            Self::Lock { id, locked } => Self::Lock {
                id: *id,
                locked: !*locked,
            },
            Self::SetBackground { before, after } => Self::SetBackground {
                before: after.clone(),
                after: before.clone(),
            },
        }
    }
}

/// An ordered group of edits applied atomically: one user action.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transaction(pub Vec<Edit>);

impl Transaction {
    /// True if the transaction has no edits.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of edits.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The edits, in application order.
    #[must_use]
    pub fn edits(&self) -> &[Edit] {
        &self.0
    }

    /// Estimated heap bytes this transaction holds: its edit buffer plus
    /// every shape in it (a `Replace` holds two) (ADR-T49-1).
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        let shapes: usize = self
            .0
            .iter()
            .map(|edit| match edit {
                Edit::Insert { shape, .. } | Edit::Remove { shape, .. } => shape.heap_bytes(),
                // The document, or the edit that removed the image, counts
                // the bytes already (ADR-T255-1).
                Edit::Replace { before, after, .. } if before.shares_image(after) => 0,
                Edit::Replace { before, after, .. } => before.heap_bytes() + after.heap_bytes(),
                Edit::Lock { .. } => 0,
                Edit::SetBackground { before, after } => before
                    .as_ref()
                    .map_or(0, BackgroundImage::heap_bytes)
                    .saturating_add(after.as_ref().map_or(0, BackgroundImage::heap_bytes)),
            })
            .sum();
        self.0.capacity() * std::mem::size_of::<Edit>() + shapes
    }

    /// The transaction that undoes this one: inverse edits in reverse order.
    #[must_use]
    pub fn inverse(&self) -> Self {
        Self(self.0.iter().rev().map(Edit::inverse).collect())
    }
}

impl From<Vec<Edit>> for Transaction {
    fn from(edits: Vec<Edit>) -> Self {
        Self(edits)
    }
}

/// Why [`Document::apply`] rejected a transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// An `Insert` or `Remove` index is outside the document.
    IndexOutOfRange {
        /// The offending index.
        index: usize,
        /// Document length when the edit was tried.
        len: usize,
    },
    /// A `Replace` names an id that is not in the document.
    UnknownId(ShapeId),
    /// An `Insert` uses an id that is already in the document.
    DuplicateId(ShapeId),
    /// The document does not hold what a `Remove` or `Replace` expects.
    Mismatch(ShapeId),
    /// An inserted or replacing shape has a non-finite coordinate or width.
    NonFiniteShape(ShapeId),
    /// A `Remove` names a locked shape; unlock it first (ADR-T107-1).
    Locked(ShapeId),
    /// A `SetBackground` edit's `before` does not match the current background.
    BackgroundMismatch,
    /// A `SetBackground` edit carries non-finite or non-positive geometry.
    NonFiniteBackground,
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IndexOutOfRange { index, len } => {
                write!(f, "edit index {index} is out of range for {len} shapes")
            }
            Self::UnknownId(id) => write!(f, "shape {} is not in the document", id.0),
            Self::DuplicateId(id) => write!(f, "shape {} is already in the document", id.0),
            Self::Mismatch(id) => write!(f, "shape {} does not match the edit", id.0),
            Self::NonFiniteShape(id) => write!(f, "shape {} has non-finite geometry", id.0),
            Self::Locked(id) => write!(f, "shape {} is locked", id.0),
            Self::BackgroundMismatch => write!(f, "document background does not match the edit"),
            Self::NonFiniteBackground => {
                write!(
                    f,
                    "background image has non-finite or non-positive geometry"
                )
            }
        }
    }
}

impl std::error::Error for ApplyError {}

/// The ordered shape store.
#[derive(Debug, Clone, Default)]
pub struct Document {
    /// Shapes in z-order, bottom first.
    shapes: Vec<(ShapeId, Shape)>,
    /// Ids currently in `shapes`, for O(1) duplicate checks.
    ids: IdSet,
    /// Next id to hand out; only ever grows.
    next_id: u64,
    /// Ids of the locked shapes, all in `ids` (ADR-T107-1).
    locked: IdSet,
    /// Id → z-order position, built on the first lookup after an insert or
    /// remove (ADR-T25-1).
    positions: OnceCell<HashMap<ShapeId, usize, IdBuildHasher>>,
    /// The macros the text blocks define (ADR-T112-1).
    macros: MacroTable,
    /// Optional per-page locked background image drawn behind all shapes
    /// (T228, ADR-T228-1).
    background: Option<BackgroundImage>,
    /// When each recorded stroke was written. No edit removes an entry: one
    /// whose id is not a stroke of the document counts as erased
    /// (ADR-T283-1).
    times: BTreeMap<ShapeId, StrokeTimes>,
    /// Writing time of strokes erased before the last save, which have no
    /// entry in `times`; at most [`MAX_TIME_MS`] (ADR-T283-1).
    settled_ms: u64,
}

/// Whether `shape` is a text block that may define macros.
fn text_defines_macros(shape: &Shape) -> bool {
    matches!(shape, Shape::Text { text, .. } if text.contains("newcommand"))
}

/// Whether applying `edit` may change the macro table.
fn edit_touches_macros(edit: &Edit) -> bool {
    match edit {
        Edit::Insert { shape, .. } | Edit::Remove { shape, .. } => text_defines_macros(shape),
        Edit::Replace { before, after, .. } => {
            text_defines_macros(before) || text_defines_macros(after)
        }
        Edit::Lock { .. } | Edit::SetBackground { .. } => false,
    }
}

/// A stretch of a transaction that [`Document::apply`] handles in one go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    /// `Remove`s with strictly decreasing indices.
    Removes(usize),
    /// `Insert`s with strictly increasing indices.
    Inserts(usize),
    /// One edit applied on its own.
    Single,
}

impl Run {
    /// The run that starts at `edits[0]`.
    fn at(edits: &[Edit]) -> Self {
        let remove_index = |edit: &Edit| match edit {
            Edit::Remove { index, .. } => Some(*index),
            Edit::Insert { .. }
            | Edit::Replace { .. }
            | Edit::Lock { .. }
            | Edit::SetBackground { .. } => None,
        };
        let insert_index = |edit: &Edit| match edit {
            Edit::Insert { index, .. } => Some(*index),
            Edit::Remove { .. }
            | Edit::Replace { .. }
            | Edit::Lock { .. }
            | Edit::SetBackground { .. } => None,
        };
        let removes = run_length(edits, remove_index, |prev, next| next < prev);
        if removes > 1 {
            return Self::Removes(removes);
        }
        let inserts = run_length(edits, insert_index, |prev, next| next > prev);
        if inserts > 1 {
            return Self::Inserts(inserts);
        }
        Self::Single
    }

    /// Number of edits the run covers.
    fn len(self) -> usize {
        match self {
            Self::Removes(n) | Self::Inserts(n) => n,
            Self::Single => 1,
        }
    }
}

/// How many leading edits of `edits` have an index (`index_of` is `Some`)
/// with each consecutive pair `ordered`.
fn run_length(
    edits: &[Edit],
    index_of: impl Fn(&Edit) -> Option<usize>,
    ordered: impl Fn(usize, usize) -> bool,
) -> usize {
    let mut indices = edits.iter().map(index_of);
    let Some(Some(mut prev)) = indices.next() else {
        return 0;
    };
    let mut len = 1;
    for index in indices {
        match index {
            Some(next) if ordered(prev, next) => {
                prev = next;
                len += 1;
            }
            _ => break,
        }
    }
    len
}

/// Same shapes in the same order with the same ids, the same locked ids,
/// the same next id and the same stroke times; the lookup cache does not
/// count.
impl PartialEq for Document {
    fn eq(&self, other: &Self) -> bool {
        self.next_id == other.next_id
            && self.shapes == other.shapes
            && self.locked == other.locked
            && self.background == other.background
            && self.times == other.times
            && self.settled_ms == other.settled_ms
    }
}

impl Document {
    /// An empty document.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Estimated heap bytes of the shapes, the background and the stroke
    /// times.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        let shapes: usize = self.shapes.iter().map(|(_, s)| s.heap_bytes()).sum();
        let background = self.background.as_ref();
        self.shapes.capacity() * std::mem::size_of::<(ShapeId, Shape)>()
            + shapes
            + background.map_or(0, BackgroundImage::heap_bytes)
            + self.times.len() * std::mem::size_of::<(ShapeId, StrokeTimes)>()
    }

    /// The id [`Document::next_id`] hands out next, without taking it
    /// (snapshots, ADR-T74-1).
    #[must_use]
    pub(crate) fn peek_next_id(&self) -> u64 {
        self.next_id
    }

    /// A document holding `shapes` in z-order with the shapes `locked`
    /// locked. The caller checks that the ids are unique and below
    /// `next_id`, and that every locked id is one of them (snapshots,
    /// ADR-T74-1, ADR-T107-1).
    #[must_use]
    pub(crate) fn from_parts(shapes: Vec<(ShapeId, Shape)>, locked: IdSet, next_id: u64) -> Self {
        let ids = shapes.iter().map(|(id, _)| *id).collect();
        let mut doc = Self {
            shapes,
            ids,
            next_id,
            locked,
            positions: OnceCell::new(),
            macros: MacroTable::default(),
            background: None,
            times: BTreeMap::new(),
            settled_ms: 0,
        };
        doc.macros = doc.build_macros();
        set_macros(doc.macros.clone());
        doc
    }

    /// Attaches `background` to this document during snapshot/file loading
    /// (T228, ADR-T228-1).
    #[must_use]
    pub(crate) fn with_background(mut self, background: Option<BackgroundImage>) -> Self {
        self.background = background;
        self
    }

    /// Replaces the background image directly without recording an undo edit
    /// (used for initial CLI load, T228, ADR-T228-1).
    pub(crate) fn set_background_direct(&mut self, background: Option<BackgroundImage>) {
        self.background = background;
    }

    /// Attaches the stroke times and the settled total read from a snapshot
    /// or a file. The caller checks that the ids are below the next id and
    /// that `settled_ms` is at most [`MAX_TIME_MS`] (ADR-T283-1).
    #[must_use]
    pub(crate) fn with_times(
        mut self,
        times: BTreeMap<ShapeId, StrokeTimes>,
        settled_ms: u64,
    ) -> Self {
        self.times = times;
        self.settled_ms = settled_ms;
        self
    }

    /// Every entry of the table in growing order of the id, those of erased
    /// strokes too (ADR-T283-1).
    pub(crate) fn time_entries(&self) -> impl Iterator<Item = (ShapeId, StrokeTimes)> + '_ {
        self.times.iter().map(|(id, times)| (*id, *times))
    }

    /// The part of [`Document::erased_ms`] that has no entry in the table
    /// (ADR-T283-1).
    pub(crate) fn settled_ms(&self) -> u64 {
        self.settled_ms
    }

    /// Keeps when the stroke `id` was written (ADR-T283-1).
    pub(crate) fn record_times(&mut self, id: ShapeId, times: StrokeTimes) {
        self.times.insert(id, times);
    }

    /// Whether there is any stroke time or erased total to save
    /// (ADR-T283-1).
    pub(crate) fn has_times(&self) -> bool {
        !self.times.is_empty() || self.settled_ms > 0
    }

    /// Adds the entries of the erased strokes to the settled total and drops
    /// them, for a save. Undo cannot give them back afterwards, so this is
    /// for a copy of the document (ADR-T283-1).
    pub(crate) fn settle_times(&mut self) {
        self.settled_ms = self.erased_ms();
        let mut times = std::mem::take(&mut self.times);
        times.retain(|id, _| self.has_stroke(*id));
        self.times = times;
    }

    /// Forgets every stroke time and the total, for a duplicated page
    /// (ADR-T283-1).
    pub(crate) fn clear_times(&mut self) {
        self.times.clear();
        self.settled_ms = 0;
    }

    /// Whether `id` is a stroke of this document now.
    fn has_stroke(&self, id: ShapeId) -> bool {
        matches!(self.get(id), Some(Shape::Stroke { .. }))
    }

    /// When the stroke `id` was written: `None` if it was not recorded, or
    /// if `id` is not a stroke of this document now (ADR-T283-1).
    #[must_use]
    pub fn stroke_times(&self, id: ShapeId) -> Option<StrokeTimes> {
        self.times.get(&id).copied().filter(|_| self.has_stroke(id))
    }

    /// Total writing time of the recorded strokes that are no longer here,
    /// at most [`MAX_TIME_MS`]. Goes over the whole table: not for every
    /// frame (ADR-T283-1).
    #[must_use]
    pub fn erased_ms(&self) -> u64 {
        self.times
            .iter()
            .filter(|(id, _)| !self.has_stroke(**id))
            .fold(self.settled_ms, |total, (_, times)| {
                total.saturating_add(times.duration_ms()).min(MAX_TIME_MS)
            })
    }

    /// The table of the text blocks, bottom of the stacking order first.
    fn build_macros(&self) -> MacroTable {
        MacroTable::from_texts(self.shapes.iter().filter_map(|(_, shape)| match shape {
            Shape::Text { text, .. } => Some(text.as_str()),
            Shape::Stroke { .. }
            | Shape::Line { .. }
            | Shape::Arrow { .. }
            | Shape::Rect { .. }
            | Shape::Ellipse { .. }
            | Shape::Grid { .. }
            | Shape::Image { .. } => None,
        }))
    }

    /// Rebuilds the table after a change and, when it differs, hands it
    /// to the layout cache.
    fn refresh_macros(&mut self) {
        let table = self.build_macros();
        if table != self.macros {
            set_macros(table.clone());
            self.macros = table;
        }
    }

    /// Whether the shape `id` is locked; `false` for an unknown id
    /// (ADR-T107-1).
    #[must_use]
    pub fn is_locked(&self, id: ShapeId) -> bool {
        self.locked.contains(&id)
    }

    /// The locked ids, bottom to top (ADR-T107-1).
    pub fn locked_ids(&self) -> impl Iterator<Item = ShapeId> + '_ {
        self.shapes()
            .map(|(id, _)| id)
            .filter(|id| self.is_locked(*id))
    }

    /// The macros the text blocks of this document define (ADR-T112-1).
    #[must_use]
    pub fn macros(&self) -> &MacroTable {
        &self.macros
    }

    /// The page's optional locked background image (T228, ADR-T228-1).
    #[must_use]
    pub fn background(&self) -> Option<&BackgroundImage> {
        self.background.as_ref()
    }

    /// Allocate a fresh id, larger than every id handed out or inserted so far.
    ///
    /// The counter saturates at `u64::MAX`, which is unreachable in practice.
    pub fn next_id(&mut self) -> ShapeId {
        let id = ShapeId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Shapes with their ids, bottom to top.
    pub fn shapes(
        &self,
    ) -> impl DoubleEndedIterator<Item = (ShapeId, &Shape)> + ExactSizeIterator + '_ {
        self.shapes.iter().map(|(id, shape)| (*id, shape))
    }

    /// The shape with `id`, if present.
    #[must_use]
    pub fn get(&self, id: ShapeId) -> Option<&Shape> {
        self.index_of(id).map(|index| &self.shapes[index].1)
    }

    /// Z-order position of `id`, if present.
    #[must_use]
    pub fn index_of(&self, id: ShapeId) -> Option<usize> {
        self.positions().get(&id).copied()
    }

    /// Number of shapes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.shapes.len()
    }

    /// True if there are no shapes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    /// The topmost shape satisfying `pred`, searching from the top down.
    pub fn topmost_where(&self, mut pred: impl FnMut(&Shape) -> bool) -> Option<ShapeId> {
        self.shapes
            .iter()
            .rev()
            .find(|(_, shape)| pred(shape))
            .map(|(id, _)| *id)
    }

    /// The topmost unlocked shape satisfying `pred`, searching from the
    /// top down: what a click can select (ADR-T107-1).
    pub fn topmost_unlocked_where(&self, mut pred: impl FnMut(&Shape) -> bool) -> Option<ShapeId> {
        self.shapes
            .iter()
            .rev()
            .find(|(id, shape)| !self.is_locked(*id) && pred(shape))
            .map(|(id, _)| *id)
    }

    /// Apply every edit of `tx` in order, or none of them.
    ///
    /// # Errors
    ///
    /// Returns the [`ApplyError`] of the first invalid edit; the document
    /// (shapes and id counter) is then unchanged.
    pub fn apply(&mut self, tx: &Transaction) -> Result<(), ApplyError> {
        let saved_next_id = self.next_id;
        if let Err((done, err)) = self.apply_runs(&tx.0) {
            self.roll_back(&tx.0[..done]);
            self.next_id = saved_next_id;
            return Err(err);
        }
        if tx.0.iter().any(edit_touches_macros) {
            self.refresh_macros();
        }
        Ok(())
    }

    /// Applies `edits` run by run ([`Run`], ADR-T25-1). On error returns
    /// how many edits were applied before the failing run, which itself
    /// changed nothing.
    fn apply_runs(&mut self, edits: &[Edit]) -> Result<(), (usize, ApplyError)> {
        let mut done = 0;
        while done < edits.len() {
            let rest = &edits[done..];
            let run = Run::at(rest);
            let result = match run {
                Run::Removes(n) => self.apply_remove_run(&rest[..n]),
                Run::Inserts(n) => self.apply_insert_run(&rest[..n]),
                Run::Single => self.apply_edit(&rest[0]),
            };
            result.map_err(|err| (done, err))?;
            done += run.len();
        }
        Ok(())
    }

    /// The id → position index, built on first use.
    fn positions(&self) -> &HashMap<ShapeId, usize, IdBuildHasher> {
        self.positions.get_or_init(|| {
            self.shapes
                .iter()
                .enumerate()
                .map(|(index, (id, _))| (*id, index))
                .collect()
        })
    }

    /// Checks a [`Run::Removes`] run against the current shapes, in edit
    /// order, then removes all of it in one pass; on error nothing changes.
    ///
    /// Indices strictly decrease, so each one still names its shape in the
    /// document before the run, and only the first can be out of range.
    fn apply_remove_run(&mut self, run: &[Edit]) -> Result<(), ApplyError> {
        let len = self.shapes.len();
        let mut doomed = vec![false; len];
        let edits = run.iter().filter_map(|edit| match edit {
            Edit::Remove { index, id, shape } => Some((index, id, shape)),
            Edit::Insert { .. }
            | Edit::Replace { .. }
            | Edit::Lock { .. }
            | Edit::SetBackground { .. } => None,
        });
        for (done, (index, id, shape)) in edits.enumerate() {
            let Some((stored_id, stored)) = self.shapes.get(*index) else {
                return Err(ApplyError::IndexOutOfRange {
                    index: *index,
                    len: len - done,
                });
            };
            if stored_id != id || stored != shape {
                return Err(ApplyError::Mismatch(*id));
            }
            if self.is_locked(*id) {
                return Err(ApplyError::Locked(*id));
            }
            doomed[*index] = true;
        }
        let mut position = 0;
        self.shapes.retain(|_| {
            let keep = !doomed[position];
            position += 1;
            keep
        });
        for edit in run {
            if let Edit::Remove { id, .. } = edit {
                self.ids.remove(id);
            }
        }
        self.positions.take();
        Ok(())
    }

    /// Checks a [`Run::Inserts`] run, in edit order, then merges all of it
    /// in one pass; on error nothing changes.
    ///
    /// Indices strictly increase, so each one is the shape's final position.
    fn apply_insert_run(&mut self, run: &[Edit]) -> Result<(), ApplyError> {
        let len = self.shapes.len();
        let mut new_ids = IdSet::with_capacity_and_hasher(run.len(), IdBuildHasher::default());
        let mut inserts = Vec::with_capacity(run.len());
        let edits = run.iter().filter_map(|edit| match edit {
            Edit::Insert { index, id, shape } => Some((index, id, shape)),
            Edit::Remove { .. }
            | Edit::Replace { .. }
            | Edit::Lock { .. }
            | Edit::SetBackground { .. } => None,
        });
        for (done, (index, id, shape)) in edits.enumerate() {
            let current = len + done;
            if *index > current {
                return Err(ApplyError::IndexOutOfRange {
                    index: *index,
                    len: current,
                });
            }
            if !shape.is_finite() {
                return Err(ApplyError::NonFiniteShape(*id));
            }
            if self.ids.contains(id) || !new_ids.insert(*id) {
                return Err(ApplyError::DuplicateId(*id));
            }
            inserts.push((*index, *id, shape));
        }
        let total = len + inserts.len();
        let mut old = std::mem::take(&mut self.shapes).into_iter();
        let mut inserts = inserts.into_iter().peekable();
        let mut merged = Vec::with_capacity(total);
        while merged.len() < total {
            let next = match inserts.next_if(|(index, _, _)| *index == merged.len()) {
                Some((_, id, shape)) => Some((id, shape.clone())),
                None => old.next(),
            };
            let Some(next) = next else {
                break;
            };
            merged.push(next);
        }
        self.shapes = merged;
        for id in new_ids {
            self.ids.insert(id);
            self.next_id = self.next_id.max(id.0.saturating_add(1));
        }
        self.positions.take();
        Ok(())
    }

    /// Undo `applied` (edits that just succeeded) with their inverses, last
    /// first, through the same runs.
    fn roll_back(&mut self, applied: &[Edit]) {
        let undo: Vec<Edit> = applied.iter().rev().map(Edit::inverse).collect();
        // The inverse of an edit that just succeeded is valid by
        // construction (ADR-T06-1), so this cannot fail.
        let undone = self.apply_runs(&undo);
        debug_assert!(undone.is_ok(), "rollback failed: {undone:?}");
    }

    /// Check and apply a single edit; on error nothing changes.
    fn apply_edit(&mut self, edit: &Edit) -> Result<(), ApplyError> {
        let len = self.shapes.len();
        match edit {
            Edit::Insert { index, id, shape } => {
                let (index, id) = (*index, *id);
                if index > len {
                    return Err(ApplyError::IndexOutOfRange { index, len });
                }
                if !shape.is_finite() {
                    return Err(ApplyError::NonFiniteShape(id));
                }
                if !self.ids.insert(id) {
                    return Err(ApplyError::DuplicateId(id));
                }
                self.shapes.insert(index, (id, shape.clone()));
                self.next_id = self.next_id.max(id.0.saturating_add(1));
                self.positions.take();
            }
            Edit::Remove { index, id, shape } => {
                let index = *index;
                let Some((stored_id, stored)) = self.shapes.get(index) else {
                    return Err(ApplyError::IndexOutOfRange { index, len });
                };
                if stored_id != id || stored != shape {
                    return Err(ApplyError::Mismatch(*id));
                }
                if self.is_locked(*id) {
                    return Err(ApplyError::Locked(*id));
                }
                self.shapes.remove(index);
                self.ids.remove(id);
                self.positions.take();
            }
            Edit::Replace { id, before, after } => {
                let index = self.index_of(*id).ok_or(ApplyError::UnknownId(*id))?;
                if !after.is_finite() {
                    return Err(ApplyError::NonFiniteShape(*id));
                }
                let slot = &mut self.shapes[index].1;
                if *slot != *before {
                    return Err(ApplyError::Mismatch(*id));
                }
                slot.clone_from(after);
            }
            Edit::Lock { id, locked } => {
                if !self.ids.contains(id) {
                    return Err(ApplyError::UnknownId(*id));
                }
                if self.locked.contains(id) == *locked {
                    return Err(ApplyError::Mismatch(*id));
                }
                if *locked {
                    self.locked.insert(*id);
                } else {
                    self.locked.remove(id);
                }
            }
            Edit::SetBackground { before, after } => {
                if let Some(bg) = after
                    && !bg.is_finite()
                {
                    return Err(ApplyError::NonFiniteBackground);
                }
                if self.background != *before {
                    return Err(ApplyError::BackgroundMismatch);
                }
                self.background.clone_from(after);
            }
        }
        Ok(())
    }
}

/// Transaction locking the unlocked shapes among `ids`, each once, in
/// z-order; unknown ids are skipped. Empty when there is nothing to lock
/// (ADR-T107-1).
#[must_use]
pub fn tx_lock(doc: &Document, ids: &[ShapeId]) -> Transaction {
    let wanted: IdSet = ids.iter().copied().collect();
    doc.shapes
        .iter()
        .filter(|(id, _)| wanted.contains(id) && !doc.is_locked(*id))
        .map(|(id, _)| Edit::Lock {
            id: *id,
            locked: true,
        })
        .collect::<Vec<_>>()
        .into()
}

/// Transaction unlocking every locked shape, in z-order. Empty when no
/// shape is locked (ADR-T107-1).
#[must_use]
pub fn tx_unlock_all(doc: &Document) -> Transaction {
    doc.locked_ids()
        .map(|id| Edit::Lock { id, locked: false })
        .collect::<Vec<_>>()
        .into()
}

/// Transaction inserting `shapes` on top, in order, with freshly allocated ids.
///
/// Only allocates ids; the shape list is unchanged until the transaction is
/// applied.
pub fn tx_insert(doc: &mut Document, shapes: impl IntoIterator<Item = Shape>) -> Transaction {
    let base = doc.len();
    shapes
        .into_iter()
        .enumerate()
        .map(|(offset, shape)| Edit::Insert {
            index: base + offset,
            id: doc.next_id(),
            shape,
        })
        .collect::<Vec<_>>()
        .into()
}

/// Transaction removing the shapes `ids`; unknown, repeated and locked ids
/// are skipped (ADR-T107-1).
///
/// Edits are ordered by descending index so each index stays valid.
#[must_use]
pub fn tx_remove(doc: &Document, ids: &[ShapeId]) -> Transaction {
    let wanted: IdSet = ids.iter().copied().collect();
    removals_top_down(doc, |id| wanted.contains(&id))
}

/// Transaction replacing shape `id` by `new`; empty if `id` is unknown.
#[must_use]
pub fn tx_replace(doc: &Document, id: ShapeId, new: Shape) -> Transaction {
    doc.get(id)
        .map_or_default(|before| {
            vec![Edit::Replace {
                id,
                before: before.clone(),
                after: new,
            }]
        })
        .into()
}

/// Transaction moving the shapes `ids` (unknown, repeated and locked ids
/// skipped, ADR-T107-1) into one block, in their current relative order,
/// with exactly `below` of the other shapes under it (clamped to their
/// number); the other shapes keep their order (ADR-T100-1).
///
/// The moved shapes are removed top down, then inserted bottom up, so the
/// inverse restores the order exactly. Empty when the order would not
/// change.
#[must_use]
pub fn tx_restack(doc: &Document, ids: &[ShapeId], below: usize) -> Transaction {
    let wanted: IdSet = ids.iter().copied().collect();
    let moved: Vec<(usize, ShapeId, &Shape)> = doc
        .shapes
        .iter()
        .enumerate()
        .filter(|(_, (id, _))| wanted.contains(id) && !doc.is_locked(*id))
        .map(|(index, (id, shape))| (index, *id, shape))
        .collect();
    let at = below.min(doc.len() - moved.len());
    let in_place = moved
        .iter()
        .enumerate()
        .all(|(offset, (index, _, _))| *index == at + offset);
    if in_place {
        return Transaction::default();
    }
    let removes = moved.iter().rev().map(|&(index, id, shape)| Edit::Remove {
        index,
        id,
        shape: shape.clone(),
    });
    let inserts = moved
        .iter()
        .enumerate()
        .map(|(offset, &(_, id, shape))| Edit::Insert {
            index: at + offset,
            id,
            shape: shape.clone(),
        });
    removes.chain(inserts).collect::<Vec<_>>().into()
}

/// Transaction removing every unlocked shape, top down (ADR-T107-1).
#[must_use]
pub fn tx_clear(doc: &Document) -> Transaction {
    removals_top_down(doc, |_| true)
}

/// Transaction replacing `doc`'s background image with `after` (T228,
/// ADR-T228-1). Empty when the background would not change.
#[must_use]
pub fn tx_set_background(doc: &Document, after: Option<BackgroundImage>) -> Transaction {
    if doc.background == after {
        return Transaction::default();
    }
    Transaction(vec![Edit::SetBackground {
        before: doc.background.clone(),
        after,
    }])
}

/// `Remove` edits for every unlocked shape whose id satisfies `keep`, top
/// down.
fn removals_top_down(doc: &Document, mut keep: impl FnMut(ShapeId) -> bool) -> Transaction {
    doc.shapes
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, (id, _))| !doc.is_locked(*id) && keep(*id))
        .map(|(index, (id, shape))| Edit::Remove {
            index,
            id: *id,
            shape: shape.clone(),
        })
        .collect::<Vec<_>>()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::Vec2;
    use crate::core::palette::ColorId;
    use crate::core::shape::{Shape, Style};
    use proptest::prelude::*;

    fn line(x: f32) -> Shape {
        Shape::Line {
            a: Vec2::new(x, 0.0),
            b: Vec2::new(x, 10.0),
            style: Style {
                color: ColorId::INK,
                width: 2.0,
            },
        }
    }

    fn nan_line() -> Shape {
        line(f32::NAN)
    }

    /// Document with shapes `line(0)`, `line(1)`, … inserted bottom to top.
    fn doc_with(n: usize) -> (Document, Vec<ShapeId>) {
        let mut doc = Document::new();
        let tx = tx_insert(&mut doc, (0..n).map(|i| line(i as f32)));
        assert!(doc.apply(&tx).is_ok());
        let ids = doc.shapes().map(|(id, _)| id).collect();
        (doc, ids)
    }

    fn text_block(content: &str) -> Shape {
        Shape::Text {
            origin: Vec2::new(0.0, 0.0),
            text: content.to_owned(),
            size: 20.0,
            style: Style {
                color: ColorId::INK,
                width: 0.0,
            },
        }
    }

    fn macro_body(doc: &Document, name: &str) -> Option<String> {
        doc.macros().get(name).map(|m| m.body.clone())
    }

    #[test]
    fn macros_follow_stacking_order() {
        let mut doc = Document::new();
        let tx = tx_insert(
            &mut doc,
            [
                text_block("$\\newcommand{\\a}{1}$"),
                text_block("$\\newcommand{\\a}{2}$"),
            ],
        );
        assert!(doc.apply(&tx).is_ok());
        assert_eq!(macro_body(&doc, "a").as_deref(), Some("2"));
    }

    #[test]
    fn macros_change_with_undo() {
        let mut doc = Document::new();
        let tx = tx_insert(&mut doc, [text_block("$\\newcommand{\\a}{1}$")]);
        assert!(doc.apply(&tx).is_ok());
        assert_eq!(macro_body(&doc, "a").as_deref(), Some("1"));
        let Some((id, _)) = doc.shapes().next() else {
            panic!("a text block was inserted");
        };
        let edit = tx_replace(&doc, id, text_block("$\\newcommand{\\a}{7}$"));
        assert!(doc.apply(&edit).is_ok());
        assert_eq!(macro_body(&doc, "a").as_deref(), Some("7"));
        assert!(doc.apply(&edit.inverse()).is_ok());
        assert_eq!(macro_body(&doc, "a").as_deref(), Some("1"));
        assert!(doc.apply(&tx.inverse()).is_ok());
        assert!(doc.macros().is_empty());
    }

    #[test]
    fn failed_transaction_leaves_macros_unchanged() {
        let mut doc = Document::new();
        let tx = tx_insert(&mut doc, [text_block("$\\newcommand{\\a}{1}$")]);
        assert!(doc.apply(&tx).is_ok());
        assert!(doc.apply(&tx).is_err());
        assert_eq!(macro_body(&doc, "a").as_deref(), Some("1"));
    }

    #[test]
    fn from_parts_builds_macros_from_block_text() {
        let doc = Document::from_parts(
            vec![(ShapeId(0), text_block("$\\newcommand{\\a}[2]{#2#1}$"))],
            IdSet::default(),
            1,
        );
        assert_eq!(macro_body(&doc, "a").as_deref(), Some("#2#1"));
        assert_eq!(doc.macros().get("a").map(|m| m.params), Some(2));
    }

    fn snapshot(doc: &Document) -> Vec<(ShapeId, Shape)> {
        doc.shapes().map(|(id, s)| (id, s.clone())).collect()
    }

    // ---- AC-1: ids ----

    #[test]
    fn ids_are_strictly_increasing() {
        let mut doc = Document::new();

        let a = doc.next_id();
        let b = doc.next_id();
        let c = doc.next_id();

        assert!(a < b && b < c);
    }

    #[test]
    fn ids_never_reused() {
        let mut doc = Document::new();
        let tx = tx_insert(&mut doc, [line(0.0)]);
        assert!(doc.apply(&tx).is_ok());
        let first = doc.shapes().map(|(id, _)| id).next();

        assert!(doc.apply(&tx.inverse()).is_ok());
        let next = doc.next_id();

        assert!(doc.is_empty());
        assert!(first.is_some_and(|f| next > f));
    }

    #[test]
    fn insert_with_foreign_id_bumps_counter() {
        let mut doc = Document::new();
        let foreign = ShapeId(41);
        let tx = Transaction(vec![Edit::Insert {
            index: 0,
            id: foreign,
            shape: line(0.0),
        }]);

        assert!(doc.apply(&tx).is_ok());

        assert!(doc.next_id() > foreign);
        assert_eq!(foreign.get(), 41);
    }

    // ---- AC-2: queries ----

    #[test]
    fn new_document_is_empty() {
        let doc = Document::default();

        assert!(doc.is_empty());
        assert_eq!(doc.len(), 0);
        assert_eq!(doc.shapes().count(), 0);
    }

    #[test]
    fn shapes_iterates_bottom_to_top() {
        let (doc, ids) = doc_with(3);

        let got: Vec<_> = doc.shapes().map(|(_, s)| s.clone()).collect();

        assert_eq!(doc.len(), 3);
        assert_eq!(ids.len(), 3);
        assert_eq!(got, vec![line(0.0), line(1.0), line(2.0)]);
        assert_eq!(doc.shapes().next_back().map(|(id, _)| id), Some(ids[2]));
    }

    #[test]
    fn get_known_id_returns_shape() {
        let (doc, ids) = doc_with(3);

        assert_eq!(doc.get(ids[1]), Some(&line(1.0)));
    }

    #[test]
    fn get_unknown_id_is_none() {
        let (doc, _) = doc_with(2);

        assert_eq!(doc.get(ShapeId(9_999)), None);
        assert_eq!(doc.index_of(ShapeId(9_999)), None);
    }

    #[test]
    fn index_of_reports_z_order() {
        let (doc, ids) = doc_with(3);

        assert_eq!(doc.index_of(ids[0]), Some(0));
        assert_eq!(doc.index_of(ids[2]), Some(2));
    }

    #[test]
    fn topmost_where_returns_highest_match() {
        let (doc, ids) = doc_with(4);

        let hit = doc.topmost_where(|s| matches!(s, Shape::Line { a, .. } if a.x < 2.5));

        assert_eq!(hit, Some(ids[2]));
    }

    #[test]
    fn topmost_where_no_match_is_none() {
        let (doc, _) = doc_with(3);

        assert_eq!(doc.topmost_where(Shape::is_closed), None);
    }

    // ---- AC-3: inverses ----

    #[test]
    fn edit_inverse_insert_is_remove() {
        let edit = Edit::Insert {
            index: 2,
            id: ShapeId(7),
            shape: line(1.0),
        };

        let expected = Edit::Remove {
            index: 2,
            id: ShapeId(7),
            shape: line(1.0),
        };
        assert_eq!(edit.inverse(), expected);
    }

    #[test]
    fn edit_inverse_remove_is_insert() {
        let edit = Edit::Remove {
            index: 0,
            id: ShapeId(3),
            shape: line(4.0),
        };

        let expected = Edit::Insert {
            index: 0,
            id: ShapeId(3),
            shape: line(4.0),
        };
        assert_eq!(edit.inverse(), expected);
    }

    #[test]
    fn edit_inverse_replace_swaps_before_after() {
        let edit = Edit::Replace {
            id: ShapeId(1),
            before: line(1.0),
            after: line(2.0),
        };

        let expected = Edit::Replace {
            id: ShapeId(1),
            before: line(2.0),
            after: line(1.0),
        };
        assert_eq!(edit.inverse(), expected);
    }

    #[test]
    fn edit_inverse_is_involution() {
        let edits = [
            Edit::Insert {
                index: 1,
                id: ShapeId(2),
                shape: line(0.0),
            },
            Edit::Remove {
                index: 0,
                id: ShapeId(5),
                shape: line(3.0),
            },
            Edit::Replace {
                id: ShapeId(9),
                before: line(1.0),
                after: line(6.0),
            },
        ];

        for edit in edits {
            assert_eq!(edit.inverse().inverse(), edit);
        }
    }

    #[test]
    fn transaction_inverse_reverses_order() {
        let a = Edit::Insert {
            index: 0,
            id: ShapeId(1),
            shape: line(0.0),
        };
        let b = Edit::Replace {
            id: ShapeId(1),
            before: line(0.0),
            after: line(1.0),
        };
        let tx = Transaction(vec![a.clone(), b.clone()]);

        let inv = tx.inverse();

        assert_eq!(tx.len(), 2);
        assert!(!tx.is_empty());
        assert!(Transaction::default().is_empty());
        assert_eq!(inv.edits(), &[b.inverse(), a.inverse()]);
    }

    // ---- AC-4: apply ----

    #[test]
    fn apply_insert_remove_replace() {
        let (mut doc, ids) = doc_with(2);
        let new_id = doc.next_id();
        let tx = Transaction(vec![
            Edit::Insert {
                index: 1,
                id: new_id,
                shape: line(9.0),
            },
            Edit::Remove {
                index: 0,
                id: ids[0],
                shape: line(0.0),
            },
            Edit::Replace {
                id: ids[1],
                before: line(1.0),
                after: line(5.0),
            },
        ]);

        assert_eq!(doc.apply(&tx), Ok(()));

        assert_eq!(
            snapshot(&doc),
            vec![(new_id, line(9.0)), (ids[1], line(5.0))]
        );
    }

    #[test]
    fn apply_is_atomic_on_error() {
        let (mut doc, ids) = doc_with(3);
        let before = snapshot(&doc);
        let new_id = doc.next_id();
        let tx = Transaction(vec![
            Edit::Replace {
                id: ids[0],
                before: line(0.0),
                after: line(7.0),
            },
            Edit::Remove {
                index: 2,
                id: ids[2],
                shape: line(2.0),
            },
            Edit::Insert {
                index: 0,
                id: new_id,
                shape: line(8.0),
            },
            Edit::Remove {
                index: 10,
                id: ids[1],
                shape: line(1.0),
            },
        ]);

        let result = doc.apply(&tx);

        assert_eq!(
            result,
            Err(ApplyError::IndexOutOfRange { index: 10, len: 3 })
        );
        assert_eq!(snapshot(&doc), before);
        assert!(doc.next_id() > new_id);
    }

    #[test]
    fn apply_rejects_non_finite_shape() {
        let (mut doc, ids) = doc_with(1);
        let before = snapshot(&doc);
        let new_id = doc.next_id();
        let insert = Transaction(vec![Edit::Insert {
            index: 1,
            id: new_id,
            shape: nan_line(),
        }]);
        let replace = Transaction(vec![Edit::Replace {
            id: ids[0],
            before: line(0.0),
            after: nan_line(),
        }]);

        assert_eq!(doc.apply(&insert), Err(ApplyError::NonFiniteShape(new_id)));
        assert_eq!(doc.apply(&replace), Err(ApplyError::NonFiniteShape(ids[0])));
        assert_eq!(snapshot(&doc), before);
    }

    #[test]
    fn apply_rejects_bad_index() {
        let (mut doc, _) = doc_with(1);
        let id = doc.next_id();
        let tx = Transaction(vec![Edit::Insert {
            index: 2,
            id,
            shape: line(0.0),
        }]);

        assert_eq!(
            doc.apply(&tx),
            Err(ApplyError::IndexOutOfRange { index: 2, len: 1 })
        );
        assert_eq!(doc.len(), 1);
    }

    #[test]
    fn apply_rejects_duplicate_id() {
        let (mut doc, ids) = doc_with(1);
        let tx = Transaction(vec![Edit::Insert {
            index: 0,
            id: ids[0],
            shape: line(3.0),
        }]);

        assert_eq!(doc.apply(&tx), Err(ApplyError::DuplicateId(ids[0])));
        assert_eq!(doc.len(), 1);
    }

    #[test]
    fn apply_rejects_unknown_id() {
        let (mut doc, _) = doc_with(1);
        let tx = Transaction(vec![Edit::Replace {
            id: ShapeId(500),
            before: line(0.0),
            after: line(1.0),
        }]);

        assert_eq!(doc.apply(&tx), Err(ApplyError::UnknownId(ShapeId(500))));
    }

    #[test]
    fn apply_rejects_mismatch() {
        let (mut doc, ids) = doc_with(2);
        let before = snapshot(&doc);
        let wrong_id = Transaction(vec![Edit::Remove {
            index: 0,
            id: ids[1],
            shape: line(1.0),
        }]);
        let wrong_shape = Transaction(vec![Edit::Remove {
            index: 0,
            id: ids[0],
            shape: line(1.0),
        }]);
        let stale_replace = Transaction(vec![Edit::Replace {
            id: ids[1],
            before: line(0.0),
            after: line(3.0),
        }]);

        assert_eq!(doc.apply(&wrong_id), Err(ApplyError::Mismatch(ids[1])));
        assert_eq!(doc.apply(&wrong_shape), Err(ApplyError::Mismatch(ids[0])));
        assert_eq!(doc.apply(&stale_replace), Err(ApplyError::Mismatch(ids[1])));
        assert_eq!(snapshot(&doc), before);
    }

    #[test]
    fn apply_then_inverse_restores_document() {
        let (mut doc, ids) = doc_with(4);
        let before = snapshot(&doc);
        let tx = tx_remove(&doc, &[ids[1], ids[3]]);

        assert!(doc.apply(&tx).is_ok());
        assert!(doc.apply(&tx.inverse()).is_ok());

        assert_eq!(snapshot(&doc), before);
    }

    #[test]
    fn apply_error_displays_message() {
        let err = ApplyError::UnknownId(ShapeId(3));

        assert_ne!(err.to_string().len(), 0);
    }

    // ---- AC-6: builders ----

    #[test]
    fn tx_builders_insert_appends_on_top() {
        let (mut doc, ids) = doc_with(1);

        let tx = tx_insert(&mut doc, [line(5.0), line(6.0)]);
        let len_before_apply = doc.len();
        assert!(doc.apply(&tx).is_ok());

        assert_eq!(len_before_apply, 1);
        let got = snapshot(&doc);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].0, ids[0]);
        assert_eq!(got[1].1, line(5.0));
        assert_eq!(got[2].1, line(6.0));
        assert!(got[0].0 < got[1].0 && got[1].0 < got[2].0);
    }

    #[test]
    fn tx_builders_remove_skips_unknown_and_duplicates() {
        let (mut doc, ids) = doc_with(3);

        let tx = tx_remove(&doc, &[ids[0], ShapeId(777), ids[0]]);
        assert!(doc.apply(&tx).is_ok());

        assert_eq!(tx.len(), 1);
        assert_eq!(doc.len(), 2);
        assert_eq!(doc.get(ids[0]), None);
    }

    #[test]
    fn tx_builders_remove_keeps_order_of_rest() {
        let (mut doc, ids) = doc_with(5);

        let tx = tx_remove(&doc, &[ids[1], ids[3], ids[0]]);
        assert!(doc.apply(&tx).is_ok());

        let left: Vec<_> = doc.shapes().map(|(id, _)| id).collect();
        assert_eq!(left, vec![ids[2], ids[4]]);
    }

    #[test]
    fn tx_builders_replace_swaps_shape() {
        let (mut doc, ids) = doc_with(2);

        let tx = tx_replace(&doc, ids[0], line(9.0));
        assert!(doc.apply(&tx).is_ok());

        assert_eq!(doc.get(ids[0]), Some(&line(9.0)));
        assert_eq!(doc.index_of(ids[0]), Some(0));
    }

    #[test]
    fn tx_builders_replace_unknown_is_empty() {
        let (doc, _) = doc_with(2);

        assert!(tx_replace(&doc, ShapeId(404), line(1.0)).is_empty());
    }

    #[test]
    fn tx_builders_clear_empties_document() {
        let (mut doc, _) = doc_with(4);
        let before = snapshot(&doc);

        let tx = tx_clear(&doc);
        assert!(doc.apply(&tx).is_ok());
        assert!(doc.is_empty());

        assert!(doc.apply(&tx.inverse()).is_ok());
        assert_eq!(snapshot(&doc), before);
    }

    // ---- T25 AC-1: O(1) lookup ----

    /// Asserts that `get` and `index_of` agree with a scan of `doc`, and that
    /// ids `0..probe` missing from it are not found.
    fn assert_lookups_match_scan(doc: &Document, probe: u64) {
        let shapes = snapshot(doc);
        for (pos, (id, shape)) in shapes.iter().enumerate() {
            assert_eq!(doc.index_of(*id), Some(pos), "{id:?}");
            assert_eq!(doc.get(*id), Some(shape), "{id:?}");
        }
        for raw in 0..probe {
            let id = ShapeId(raw);
            if shapes.iter().all(|(stored, _)| *stored != id) {
                assert_eq!(doc.index_of(id), None, "{id:?}");
                assert!(doc.get(id).is_none(), "{id:?}");
            }
        }
    }

    #[test]
    fn index_of_after_middle_remove_is_shifted() {
        // Arrange: look up once so the index exists.
        let (mut doc, ids) = doc_with(4);
        assert_eq!(doc.index_of(ids[2]), Some(2));

        // Act
        assert!(doc.apply(&tx_remove(&doc, &[ids[1]])).is_ok());

        // Assert
        assert_eq!(doc.index_of(ids[1]), None);
        assert_eq!(doc.index_of(ids[2]), Some(1));
        assert_eq!(doc.index_of(ids[3]), Some(2));
    }

    #[test]
    fn index_of_after_middle_insert_is_shifted() {
        // Arrange
        let (mut doc, ids) = doc_with(3);
        assert_eq!(doc.index_of(ids[1]), Some(1));
        let id = doc.next_id();
        let tx = Transaction(vec![Edit::Insert {
            index: 1,
            id,
            shape: line(9.0),
        }]);

        // Act
        assert!(doc.apply(&tx).is_ok());

        // Assert
        assert_eq!(doc.index_of(id), Some(1));
        assert_eq!(doc.index_of(ids[1]), Some(2));
        assert_eq!(doc.get(id), Some(&line(9.0)));
    }

    #[test]
    fn get_after_replace_returns_new_shape() {
        // Arrange
        let (mut doc, ids) = doc_with(3);
        assert_eq!(doc.get(ids[1]), Some(&line(1.0)));

        // Act
        assert!(doc.apply(&tx_replace(&doc, ids[1], line(7.0))).is_ok());

        // Assert
        assert_eq!(doc.get(ids[1]), Some(&line(7.0)));
        assert_eq!(doc.index_of(ids[1]), Some(1));
    }

    #[test]
    fn failed_transaction_keeps_lookups() {
        // Arrange: a valid removal followed by an invalid replace.
        let (mut doc, ids) = doc_with(4);
        assert_lookups_match_scan(&doc, 8);
        let before = snapshot(&doc);
        let mut edits = tx_remove(&doc, &[ids[0], ids[2]]).0;
        edits.push(Edit::Replace {
            id: ids[3],
            before: line(42.0),
            after: line(1.0),
        });

        // Act
        let result = doc.apply(&Transaction(edits));

        // Assert
        assert_eq!(result, Err(ApplyError::Mismatch(ids[3])));
        assert_eq!(snapshot(&doc), before);
        assert_lookups_match_scan(&doc, 8);
    }

    // ---- T25 AC-2: linear transactions ----

    /// Reference semantics: applies `tx`'s edits one by one to a plain list
    /// with the documented checks, in their documented order.
    fn model_apply(
        shapes: &[(ShapeId, Shape)],
        tx: &Transaction,
    ) -> Result<Vec<(ShapeId, Shape)>, ApplyError> {
        let mut shapes = shapes.to_vec();
        for edit in tx.edits() {
            let len = shapes.len();
            match edit {
                Edit::Insert { index, id, shape } => {
                    if *index > len {
                        return Err(ApplyError::IndexOutOfRange { index: *index, len });
                    }
                    if !shape.is_finite() {
                        return Err(ApplyError::NonFiniteShape(*id));
                    }
                    if shapes.iter().any(|(stored, _)| stored == id) {
                        return Err(ApplyError::DuplicateId(*id));
                    }
                    shapes.insert(*index, (*id, shape.clone()));
                }
                Edit::Remove { index, id, shape } => {
                    let Some((stored_id, stored)) = shapes.get(*index) else {
                        return Err(ApplyError::IndexOutOfRange { index: *index, len });
                    };
                    if stored_id != id || stored != shape {
                        return Err(ApplyError::Mismatch(*id));
                    }
                    shapes.remove(*index);
                }
                Edit::Replace { id, before, after } => {
                    let Some(pos) = shapes.iter().position(|(stored, _)| stored == id) else {
                        return Err(ApplyError::UnknownId(*id));
                    };
                    if !after.is_finite() {
                        return Err(ApplyError::NonFiniteShape(*id));
                    }
                    if shapes[pos].1 != *before {
                        return Err(ApplyError::Mismatch(*id));
                    }
                    shapes[pos].1 = after.clone();
                }
                // The model keeps no locks: the edit strategy never makes
                // lock edits, which have their own tests (T107).
                Edit::Lock { id, .. } => return Err(ApplyError::Mismatch(*id)),
                Edit::SetBackground { .. } => return Err(ApplyError::BackgroundMismatch),
            }
        }
        Ok(shapes)
    }

    /// An edit from small random numbers: often valid against
    /// [`doc_with`], often not.
    fn raw_edit((kind, index, id, x): (u8, usize, u64, u8)) -> Edit {
        let shape = if x == 13 {
            nan_line()
        } else {
            line(f32::from(x))
        };
        match kind {
            0 => Edit::Insert {
                index,
                id: ShapeId(id),
                shape,
            },
            1 => Edit::Remove {
                index,
                id: ShapeId(id),
                shape,
            },
            _ => Edit::Replace {
                id: ShapeId(id),
                before: line(f32::from(x)),
                after: line(f32::from(x) + 0.5),
            },
        }
    }

    #[test]
    fn apply_remove_run_with_mismatch_changes_nothing() {
        // Arrange: a top-down removal run whose middle edit is stale.
        let (mut doc, ids) = doc_with(5);
        let before = snapshot(&doc);
        let mut tx = tx_remove(&doc, &[ids[0], ids[2], ids[4]]);
        if let Edit::Remove { shape, .. } = &mut tx.0[1] {
            *shape = line(99.0);
        }

        // Act
        let result = doc.apply(&tx);

        // Assert
        assert_eq!(result, Err(ApplyError::Mismatch(ids[2])));
        assert_eq!(snapshot(&doc), before);
        assert_lookups_match_scan(&doc, 8);
    }

    #[test]
    fn apply_insert_run_with_duplicate_id_changes_nothing() {
        // Arrange: undo of a removal run, with its last insert reusing an id
        // that is still in the document.
        let (mut doc, ids) = doc_with(5);
        let removal = tx_remove(&doc, &[ids[0], ids[2], ids[4]]);
        assert!(doc.apply(&removal).is_ok());
        let before = snapshot(&doc);
        let mut undo = removal.inverse();
        if let Some(Edit::Insert { id, .. }) = undo.0.last_mut() {
            *id = ids[1];
        }

        // Act
        let result = doc.apply(&undo);

        // Assert
        assert_eq!(result, Err(ApplyError::DuplicateId(ids[1])));
        assert_eq!(snapshot(&doc), before);
        assert_lookups_match_scan(&doc, 8);
    }

    proptest! {
        #[test]
        fn apply_matches_edit_by_edit_application(
            n in 0usize..12,
            mask in prop::collection::vec(any::<bool>(), 12),
            removes_first in any::<bool>(),
            raw in prop::collection::vec((0u8..3, 0usize..14, 0u64..16, 0u8..14), 0..8),
        ) {
            // Arrange: optionally a valid removal run, then random edits.
            let (doc, ids) = doc_with(n);
            let mut edits = Vec::new();
            if removes_first {
                let chosen: Vec<ShapeId> = ids
                    .iter()
                    .zip(&mask)
                    .filter(|(_, keep)| **keep)
                    .map(|(id, _)| *id)
                    .collect();
                edits.extend(tx_remove(&doc, &chosen).0);
            }
            edits.extend(raw.into_iter().map(raw_edit));
            let tx = Transaction(edits);
            let expected = model_apply(&snapshot(&doc), &tx);

            // Act
            let mut actual = doc.clone();
            let result = actual.apply(&tx);

            // Assert
            match expected {
                Ok(shapes) => {
                    prop_assert_eq!(result, Ok(()));
                    prop_assert_eq!(snapshot(&actual), shapes);
                    // Undo restores the original, like the model says.
                    prop_assert_eq!(actual.apply(&tx.inverse()), Ok(()));
                    prop_assert_eq!(snapshot(&actual), snapshot(&doc));
                }
                Err(err) => {
                    prop_assert_eq!(result, Err(err));
                    prop_assert_eq!(snapshot(&actual), snapshot(&doc));
                }
            }
            assert_lookups_match_scan(&actual, 20);
        }

        #[test]
        fn lookups_match_a_scan_after_random_transactions(
            steps in prop::collection::vec((0u8..4, prop::collection::vec(any::<bool>(), 16)), 1..12),
        ) {
            // Arrange
            let (mut doc, _) = doc_with(6);
            let mut undo: Vec<Transaction> = Vec::new();

            for (kind, mask) in steps {
                let ids: Vec<ShapeId> = doc.shapes().map(|(id, _)| id).collect();
                let chosen: Vec<ShapeId> = ids
                    .iter()
                    .zip(&mask)
                    .filter(|(_, keep)| **keep)
                    .map(|(id, _)| *id)
                    .collect();

                // Act
                let tx = match kind {
                    0 => tx_insert(&mut doc, (0..3u8).map(|i| line(f32::from(i)))),
                    1 => tx_remove(&doc, &chosen),
                    2 => chosen
                        .first()
                        .map_or_default(|id| tx_replace(&doc, *id, line(5.5))),
                    _ => undo.pop().map_or_default(|tx| tx.inverse()),
                };
                prop_assert_eq!(doc.apply(&tx), Ok(()));
                if kind != 3 {
                    undo.push(tx);
                }

                // Assert
                assert_lookups_match_scan(&doc, 64);
            }
        }
    }

    // ---- T100 restack ------------------------------------------------------

    fn order(doc: &Document) -> Vec<ShapeId> {
        doc.shapes().map(|(id, _)| id).collect()
    }

    #[test]
    fn tx_restack_moves_block_keeping_its_order() {
        // Arrange: 0 1 2 3 4, move {3, 1} above one other shape.
        let (mut doc, ids) = doc_with(5);

        // Act
        let tx = tx_restack(&doc, &[ids[3], ids[1]], 1);
        assert!(doc.apply(&tx).is_ok());

        // Assert: others 0 2 4, block 1 3 after the first of them.
        assert_eq!(order(&doc), vec![ids[0], ids[1], ids[3], ids[2], ids[4]]);
        assert_eq!(doc.get(ids[3]), Some(&line(3.0)));
        assert_lookups_match_scan(&doc, 8);
    }

    #[test]
    fn tx_restack_same_order_is_empty() {
        // Arrange
        let (doc, ids) = doc_with(4);

        // Act / Assert: already on top, already at the bottom, already there.
        assert!(tx_restack(&doc, &[ids[2], ids[3]], 2).is_empty());
        assert!(tx_restack(&doc, &[ids[0]], 0).is_empty());
        assert!(tx_restack(&doc, &[ids[1], ids[2]], 1).is_empty());
        assert!(tx_restack(&doc, &[], 0).is_empty());
    }

    #[test]
    fn tx_restack_clamps_below_and_skips_unknown_ids() {
        // Arrange
        let (mut doc, ids) = doc_with(4);

        // Act: `below` past the others means the top.
        let tx = tx_restack(&doc, &[ids[0], ShapeId(999), ids[0]], 50);
        assert!(doc.apply(&tx).is_ok());

        // Assert
        assert_eq!(order(&doc), vec![ids[1], ids[2], ids[3], ids[0]]);
        assert_eq!(doc.len(), 4);
    }

    #[test]
    fn tx_restack_inverse_restores_order_exactly() {
        // Arrange
        let (mut doc, ids) = doc_with(6);
        let before = snapshot(&doc);
        let tx = tx_restack(&doc, &[ids[4], ids[0], ids[2]], 2);
        assert!(doc.apply(&tx).is_ok());
        assert_ne!(snapshot(&doc), before);

        // Act
        assert!(doc.apply(&tx.inverse()).is_ok());

        // Assert
        assert_eq!(snapshot(&doc), before);
        assert_lookups_match_scan(&doc, 8);
    }

    proptest! {
        #[test]
        fn tx_restack_keeps_a_permutation_and_undoes_exactly(
            n in 0usize..10,
            mask in prop::collection::vec(any::<bool>(), 10),
            below in 0usize..12,
        ) {
            // Arrange
            let (mut doc, ids) = doc_with(n);
            let before = snapshot(&doc);
            let chosen: Vec<ShapeId> = ids
                .iter()
                .zip(&mask)
                .filter(|(_, keep)| **keep)
                .map(|(id, _)| *id)
                .collect();

            // Act
            let tx = tx_restack(&doc, &chosen, below);
            prop_assert_eq!(doc.apply(&tx), Ok(()));

            // Assert: a permutation, the block in order at its place.
            let mut sorted = order(&doc);
            sorted.sort();
            prop_assert_eq!(sorted, ids.clone());
            let rest: Vec<ShapeId> = ids.iter().copied().filter(|id| !chosen.contains(id)).collect();
            let at = below.min(rest.len());
            let mut expected = rest[..at].to_vec();
            expected.extend(&chosen);
            expected.extend(&rest[at..]);
            prop_assert_eq!(order(&doc), expected);
            assert_lookups_match_scan(&doc, 12);
            prop_assert_eq!(doc.apply(&tx.inverse()), Ok(()));
            prop_assert_eq!(snapshot(&doc), before);
        }
    }

    // ---- T49 AC-1 heap estimate --------------------------------------------

    #[test]
    fn transaction_heap_bytes_sums_edit_buffer_and_shapes() {
        // Arrange
        let stroke = |n: usize| Shape::Stroke {
            points: vec![Vec2::ZERO; n],
            widths: None,
            style: Style {
                color: ColorId::INK,
                width: 2.0,
            },
        };
        let (a, b, c) = (stroke(4), stroke(8), stroke(16));
        let shapes = a.heap_bytes() + b.heap_bytes() + c.heap_bytes();
        let tx = Transaction(vec![
            Edit::Insert {
                index: 0,
                id: ShapeId(1),
                shape: a,
            },
            Edit::Replace {
                id: ShapeId(1),
                before: b,
                after: c,
            },
        ]);
        let buffer = tx.0.capacity() * std::mem::size_of::<Edit>();

        // Act
        let bytes = tx.heap_bytes();

        // Assert
        assert_eq!(bytes, buffer + shapes);
        assert!(shapes > 0);
    }

    /// T255 AC-6.
    #[test]
    fn moved_image_counts_no_image_bytes() {
        use crate::core::image::testkit::{data, image_shape};

        // Arrange: what one edit counts above its own size.
        let counted = |edit: Edit| {
            let tx = Transaction(vec![edit]);
            tx.heap_bytes() - tx.0.capacity() * std::mem::size_of::<Edit>()
        };
        let id = ShapeId(1);
        let (one, other) = (data(4, 2, 100), data(9, 9, 7));
        let (len, other_len) = (one.png_bytes().len(), other.png_bytes().len());
        let shape = image_shape(0.0, 0.0, 40.0, 20.0, &one);
        let mut moved = shape.clone();
        moved.translate(Vec2::new(5.0, 5.0));

        // Act / Assert
        assert_eq!(shape.heap_bytes(), len);
        assert_eq!(
            counted(Edit::Insert {
                index: 0,
                id,
                shape: shape.clone(),
            }),
            len
        );
        assert_eq!(
            counted(Edit::Remove {
                index: 0,
                id,
                shape: shape.clone(),
            }),
            len
        );
        assert_eq!(
            counted(Edit::Replace {
                id,
                before: shape.clone(),
                after: moved,
            }),
            0
        );
        assert_eq!(
            counted(Edit::Replace {
                id,
                before: shape,
                after: image_shape(0.0, 0.0, 40.0, 20.0, &other),
            }),
            len + other_len
        );
    }

    // ---- T107 locks ----------------------------------------------------------

    /// `doc_with(n)` with the shapes at `locked` (positions) locked.
    fn locked_doc(n: usize, locked: &[usize]) -> (Document, Vec<ShapeId>) {
        let (mut doc, ids) = doc_with(n);
        let wanted: Vec<ShapeId> = locked.iter().map(|&i| ids[i]).collect();
        let tx = tx_lock(&doc, &wanted);
        assert_eq!(doc.apply(&tx), Ok(()));
        (doc, ids)
    }

    #[test]
    fn lock_edit_sets_the_flag_and_its_inverse_clears_it() {
        // Arrange
        let (mut doc, ids) = doc_with(2);
        let tx = Transaction(vec![Edit::Lock {
            id: ids[1],
            locked: true,
        }]);

        // Act
        let locked = doc.apply(&tx);
        let was_locked = doc.is_locked(ids[1]);
        let unlocked = doc.apply(&tx.inverse());

        // Assert
        assert_eq!(locked, Ok(()));
        assert!(was_locked);
        assert!(!doc.is_locked(ids[0]));
        assert_eq!(unlocked, Ok(()));
        assert!(!doc.is_locked(ids[1]));
    }

    #[test]
    fn lock_edit_that_changes_nothing_is_a_mismatch() {
        // Arrange
        let (mut doc, ids) = locked_doc(2, &[0]);
        let relock = Transaction(vec![Edit::Lock {
            id: ids[0],
            locked: true,
        }]);
        let unlock_free = Transaction(vec![Edit::Lock {
            id: ids[1],
            locked: false,
        }]);

        // Act / Assert
        assert_eq!(doc.apply(&relock), Err(ApplyError::Mismatch(ids[0])));
        assert_eq!(doc.apply(&unlock_free), Err(ApplyError::Mismatch(ids[1])));
        assert!(doc.is_locked(ids[0]));
        assert!(!doc.is_locked(ids[1]));
    }

    #[test]
    fn lock_edit_on_unknown_id_is_rejected() {
        // Arrange
        let (mut doc, _) = doc_with(1);
        let tx = Transaction(vec![Edit::Lock {
            id: ShapeId(99),
            locked: true,
        }]);

        // Act / Assert
        assert_eq!(doc.apply(&tx), Err(ApplyError::UnknownId(ShapeId(99))));
        assert!(!doc.is_locked(ShapeId(99)));
    }

    #[test]
    fn remove_of_locked_shape_is_rejected() {
        // Arrange
        let (mut doc, ids) = locked_doc(2, &[1]);
        let before = doc.clone();
        let tx = Transaction(vec![Edit::Remove {
            index: 1,
            id: ids[1],
            shape: line(1.0),
        }]);

        // Act
        let result = doc.apply(&tx);

        // Assert
        assert_eq!(result, Err(ApplyError::Locked(ids[1])));
        assert_eq!(doc, before);
    }

    #[test]
    fn remove_after_unlock_in_one_transaction_succeeds_and_undoes() {
        // Arrange
        let (mut doc, ids) = locked_doc(2, &[1]);
        let before = doc.clone();
        let tx = Transaction(vec![
            Edit::Lock {
                id: ids[1],
                locked: false,
            },
            Edit::Remove {
                index: 1,
                id: ids[1],
                shape: line(1.0),
            },
        ]);

        // Act
        let removed = doc.apply(&tx);
        let len = doc.len();
        let undone = doc.apply(&tx.inverse());

        // Assert
        assert_eq!(removed, Ok(()));
        assert_eq!(len, 1);
        assert_eq!(undone, Ok(()));
        assert_eq!(doc, before);
        assert!(doc.is_locked(ids[1]));
    }

    #[test]
    fn tx_lock_skips_locked_unknown_and_repeated_ids() {
        // Arrange
        let (doc, ids) = locked_doc(3, &[0]);

        // Act
        let tx = tx_lock(&doc, &[ids[2], ids[0], ShapeId(77), ids[2], ids[1]]);

        // Assert
        assert_eq!(
            tx.edits(),
            &[
                Edit::Lock {
                    id: ids[1],
                    locked: true
                },
                Edit::Lock {
                    id: ids[2],
                    locked: true
                },
            ]
        );
        assert!(tx_lock(&doc, &[ids[0]]).is_empty());
    }

    #[test]
    fn tx_unlock_all_unlocks_every_locked_shape() {
        // Arrange
        let (mut doc, ids) = locked_doc(3, &[0, 2]);

        // Act
        let tx = tx_unlock_all(&doc);
        let applied = doc.apply(&tx);

        // Assert
        assert_eq!(
            tx.edits(),
            &[
                Edit::Lock {
                    id: ids[0],
                    locked: false
                },
                Edit::Lock {
                    id: ids[2],
                    locked: false
                },
            ]
        );
        assert_eq!(applied, Ok(()));
        assert!(ids.iter().all(|id| !doc.is_locked(*id)));
        assert!(tx_unlock_all(&doc).is_empty());
    }

    #[test]
    fn equality_counts_the_lock_flag() {
        // Arrange
        let (plain, _) = doc_with(2);
        let (locked, _) = locked_doc(2, &[1]);

        // Act / Assert
        assert_ne!(plain, locked);
        assert_eq!(locked.clone(), locked);
    }

    #[test]
    fn lock_edit_heap_bytes_is_the_edit_only() {
        // Arrange
        let tx = Transaction(vec![Edit::Lock {
            id: ShapeId(1),
            locked: true,
        }]);

        // Act / Assert
        assert_eq!(
            tx.heap_bytes(),
            tx.0.capacity() * std::mem::size_of::<Edit>()
        );
    }

    #[test]
    fn topmost_unlocked_where_skips_locked_shapes() {
        // Arrange
        let (doc, ids) = locked_doc(3, &[2]);

        // Act
        let hit = doc.topmost_unlocked_where(|_| true);
        let none = doc.topmost_unlocked_where(|s| matches!(s, Shape::Line { a, .. } if a.x > 1.5));

        // Assert
        assert_eq!(hit, Some(ids[1]));
        assert_eq!(none, None);
        assert_eq!(doc.topmost_where(|_| true), Some(ids[2]));
    }

    #[test]
    fn tx_remove_and_tx_clear_skip_locked_shapes() {
        // Arrange
        let (mut doc, ids) = locked_doc(3, &[1]);

        // Act
        let remove = tx_remove(&doc, &[ids[1], ids[2]]);
        let clear = tx_clear(&doc);
        let cleared = doc.apply(&clear);

        // Assert
        assert_eq!(remove.len(), 1);
        assert!(matches!(remove.edits()[0], Edit::Remove { id, .. } if id == ids[2]));
        assert_eq!(clear.len(), 2);
        assert_eq!(cleared, Ok(()));
        assert_eq!(snapshot(&doc), vec![(ids[1], line(1.0))]);
        assert!(doc.is_locked(ids[1]));
    }

    #[test]
    fn tx_restack_leaves_locked_shapes_in_place() {
        // Arrange
        let (mut doc, ids) = locked_doc(3, &[1]);

        // Act
        let locked_only = tx_restack(&doc, &[ids[1]], usize::MAX);
        let mixed = tx_restack(&doc, &[ids[0], ids[1]], usize::MAX);
        let applied = doc.apply(&mixed);

        // Assert
        assert!(locked_only.is_empty());
        assert_eq!(applied, Ok(()));
        let order: Vec<ShapeId> = doc.shapes().map(|(id, _)| id).collect();
        assert_eq!(order, vec![ids[1], ids[2], ids[0]]);
        assert!(doc.is_locked(ids[1]));
    }

    #[test]
    fn snap_targets_include_locked_shapes() {
        // Arrange
        let (plain, _) = doc_with(3);
        let (locked, _) = locked_doc(3, &[0, 1, 2]);

        // Act
        let free = crate::core::snap::Targets::from_document(&plain);
        let held = crate::core::snap::Targets::from_document(&locked);

        // Assert
        assert_eq!(held, free);
        assert_ne!(held, crate::core::snap::Targets::default());
    }

    fn test_background(
        width: u32,
        height: u32,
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
        crate::core::background::BackgroundImage::from_png(png, Vec2::ZERO, 1.0)
            .unwrap_or_else(|err| panic!("background: {err}"))
    }

    #[test]
    fn document_set_background_applies_and_inverts_in_history() {
        // Arrange
        let mut doc = Document::new();
        let mut history = crate::core::history::History::new();
        let bg1 = test_background(2, 2, [20, 40, 60, 255]);
        let bg2 = test_background(1, 3, [200, 100, 50, 255]);

        assert_eq!(doc.background(), None);
        assert!(tx_set_background(&doc, None).is_empty());

        // Act: set bg1, replace with bg2, clear to None
        let tx1 = tx_set_background(&doc, Some(bg1.clone()));
        assert!(!tx1.is_empty());
        assert!(tx1.heap_bytes() >= bg1.heap_bytes());
        assert_eq!(history.commit(&mut doc, tx1), Ok(()));
        assert_eq!(doc.background(), Some(&bg1));
        assert!(tx_set_background(&doc, Some(bg1.clone())).is_empty());

        let tx2 = tx_set_background(&doc, Some(bg2.clone()));
        assert_eq!(history.commit(&mut doc, tx2), Ok(()));
        assert_eq!(doc.background(), Some(&bg2));

        let tx3 = tx_set_background(&doc, None);
        assert_eq!(history.commit(&mut doc, tx3), Ok(()));
        assert_eq!(doc.background(), None);

        // Assert: undo / redo round-trip
        assert!(history.undo(&mut doc));
        assert_eq!(doc.background(), Some(&bg2));
        assert!(history.undo(&mut doc));
        assert_eq!(doc.background(), Some(&bg1));
        assert!(history.undo(&mut doc));
        assert_eq!(doc.background(), None);

        assert!(history.redo(&mut doc));
        assert_eq!(doc.background(), Some(&bg1));
        assert!(history.redo(&mut doc));
        assert_eq!(doc.background(), Some(&bg2));
        assert!(history.redo(&mut doc));
        assert_eq!(doc.background(), None);
    }

    #[test]
    fn document_set_background_rejects_mismatch_and_non_finite() {
        // Arrange
        let mut doc = Document::new();
        let bg = test_background(2, 2, [10, 20, 30, 255]);
        let mismatch = Transaction(vec![Edit::SetBackground {
            before: Some(bg.clone()),
            after: None,
        }]);
        let non_finite = Transaction(vec![Edit::SetBackground {
            before: None,
            after: Some(bg.with_geometry_unchecked(Vec2::new(f32::NAN, 0.0), 1.0)),
        }]);

        // Act / Assert
        assert_eq!(doc.apply(&mismatch), Err(ApplyError::BackgroundMismatch));
        assert_eq!(doc.background(), None);
        assert_eq!(doc.apply(&non_finite), Err(ApplyError::NonFiniteBackground));
        assert_eq!(doc.background(), None);
    }

    /// T283 AC-1 and AC-4.
    #[test]
    fn stroke_times_stay_in_range() {
        // A pair of times.
        for (start, end, expected) in [
            (0, 0, Some((0, 0, 0))),
            (1_000, 1_850, Some((1_000, 1_850, 850))),
            (1_850, 1_000, Some((1_850, 1_850, 0))),
            (
                MAX_TIME_MS,
                MAX_TIME_MS,
                Some((MAX_TIME_MS, MAX_TIME_MS, 0)),
            ),
            (0, MAX_TIME_MS + 1, None),
            (MAX_TIME_MS + 1, 0, None),
            (u64::MAX, u64::MAX, None),
        ] {
            let times = StrokeTimes::new(start, end);
            assert_eq!(
                times.map(|t| (t.start_ms(), t.end_ms(), t.duration_ms())),
                expected,
                "{start} {end}"
            );
        }

        // Arrange: two strokes and a line, all with an entry.
        let times = |start, end| {
            StrokeTimes::new(start, end).unwrap_or_else(|| panic!("{start} {end} in range"))
        };
        let stroke = |y: f32| Shape::Stroke {
            points: vec![Vec2::new(0.0, y), Vec2::new(50.0, y)],
            widths: None,
            style: Style {
                color: ColorId::INK,
                width: 1.0,
            },
        };
        let (mut doc, line_ids) = doc_with(1);
        let tx = tx_insert(&mut doc, [stroke(10.0), stroke(20.0)]);
        assert_eq!(doc.apply(&tx), Ok(()));
        let ids: Vec<ShapeId> = doc.shapes().map(|(id, _)| id).collect();
        assert!(!doc.has_times());
        let (plain, bytes) = (doc.clone(), doc.heap_bytes());
        doc.record_times(line_ids[0], times(0, 7));
        doc.record_times(ids[1], times(100, 200));
        doc.record_times(ids[2], times(300, 600));

        // Assert: only a stroke has times; the rest is erased time.
        assert!(doc.has_times() && doc.heap_bytes() > bytes);
        assert_ne!(doc, plain, "times count in equality");
        assert_eq!(doc.stroke_times(ids[0]), None);
        assert_eq!(doc.stroke_times(ids[1]), Some(times(100, 200)));
        assert_eq!(doc.stroke_times(ShapeId(99)), None);
        assert_eq!(doc.erased_ms(), 7);
        let tx = tx_remove(&doc, &[ids[2]]);
        assert_eq!(doc.apply(&tx), Ok(()));
        assert_eq!((doc.stroke_times(ids[2]), doc.erased_ms()), (None, 307));

        // Settled, the total is a number and the entries behind it are gone.
        let mut settled = doc.clone();
        settled.settle_times();
        assert_eq!(settled.erased_ms(), 307);
        assert_eq!(settled.stroke_times(ids[1]), Some(times(100, 200)));
        let again = {
            let mut again = settled.clone();
            again.settle_times();
            again
        };
        assert_eq!(again, settled);
        assert_eq!(settled.apply(&tx.inverse()), Ok(()));
        assert_eq!(settled.stroke_times(ids[2]), None);
        assert_eq!(settled.erased_ms(), 307);

        // The number counts as times, and never passes the largest time.
        let mut full = doc.clone();
        full.record_times(ShapeId(50), times(0, MAX_TIME_MS));
        assert_eq!(full.erased_ms(), MAX_TIME_MS);
        full.settle_times();
        full.record_times(ShapeId(51), times(0, MAX_TIME_MS));
        assert_eq!(full.erased_ms(), MAX_TIME_MS);
        let tx = tx_clear(&full);
        assert_eq!(full.apply(&tx), Ok(()));
        full.settle_times();
        assert!(full.has_times());
        assert_eq!(full.erased_ms(), MAX_TIME_MS);

        // A duplicated page starts from nothing.
        doc.clear_times();
        assert!(!doc.has_times());
        assert_eq!((doc.stroke_times(ids[1]), doc.erased_ms()), (None, 0));
    }
}
