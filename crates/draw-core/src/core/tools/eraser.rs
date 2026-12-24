//! Eraser: removes whole shapes or clears fills (also right drag from any
//! tool).
//!
//! The mode is chosen on `Down` (ADR-T21-2). A press inside a fill or a
//! text — a filled rectangle or ellipse, or a filled grid cell, or one with
//! text (ADR-T31-1) — away from every outline starts a *clear* drag: every
//! fill and text the path passes over is cleared and nothing is removed. Any other press starts a *remove* drag:
//! every shape within [`State::radius`] of the path is marked. The
//! preview hides the affected shapes (showing cleared ones without their
//! fills) and the release applies everything as one undo step. Between two
//! pointer events the path is sampled closely, so fast drags do not skip thin
//! shapes. The radius starts at [`ERASER_TOLERANCE_PX`]; the shell makes it
//! follow the speed of the hand with [`next_radius`] (ADR-T267-1). Locked shapes are left alone in both
//! modes and do not decide the mode (ADR-T107-1).

use std::collections::{HashMap, HashSet};

use super::{Overlay, Phase, Pointer, ToolCtx, ToolView};
use crate::core::document::{Document, ShapeId, Transaction, tx_remove, tx_replace};
use crate::core::geom::Vec2;
use crate::core::shape::{Shape, TextSlot};
use crate::core::snapshot::{Reader, SnapshotError, Writer, check_unlocked_ids};

/// Radius of the eraser at rest, at each press and while clearing fills, in
/// screen pixels.
pub const ERASER_TOLERANCE_PX: f32 = 6.0;

/// Radius of the eraser in a fast wipe, in screen pixels (ADR-T267-1).
pub const ERASER_MAX_RADIUS_PX: f32 = 40.0;

/// Up to this speed the eraser keeps its smallest radius, in px/s.
const SLOW_PX_S: f32 = 200.0;

/// From this speed on the eraser aims at its largest radius, in px/s.
const FAST_PX_S: f32 = 1500.0;

/// Time constant of the growth, in seconds.
const GROW_S: f32 = 0.06;

/// Time constant of the shrinking, in seconds: slower, so that the circle does
/// not flicker.
const SHRINK_S: f32 = 0.25;

/// The longest time one step counts, in seconds: the app sleeps while the
/// pointer rests.
const MAX_STEP_S: f32 = 0.05;

/// Closer than this to the smallest radius, the eraser takes it, so that the
/// shrinking ends.
const SETTLE_PX: f32 = 0.25;

/// The eraser as a circle on the screen (ADR-T267-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EraserArea {
    /// The tip of the pointer, in screen pixels.
    pub center: Vec2,
    /// How far it reaches, in screen pixels.
    pub radius: f32,
    /// Whether it is erasing now, not waiting for a press.
    pub erasing: bool,
}

/// The radius that follows `radius` after the pointer went `travel_px` in
/// `dt_s` seconds. Always from [`ERASER_TOLERANCE_PX`] to
/// [`ERASER_MAX_RADIUS_PX`]; a time or a way that is not usable changes
/// nothing.
#[must_use]
pub fn next_radius(radius: f32, travel_px: f32, dt_s: f32) -> f32 {
    let radius = if radius.is_finite() {
        radius.clamp(ERASER_TOLERANCE_PX, ERASER_MAX_RADIUS_PX)
    } else {
        ERASER_TOLERANCE_PX
    };
    if !travel_px.is_finite() || !dt_s.is_finite() || dt_s <= 0.0 {
        return radius;
    }
    let dt = dt_s.min(MAX_STEP_S);
    // May be infinite; the clamp makes it the fastest.
    let speed = travel_px.abs() / dt;
    let share = ((speed - SLOW_PX_S) / (FAST_PX_S - SLOW_PX_S)).clamp(0.0, 1.0);
    let target = ERASER_TOLERANCE_PX + share * (ERASER_MAX_RADIUS_PX - ERASER_TOLERANCE_PX);
    let time = if target > radius { GROW_S } else { SHRINK_S };
    let next = radius + (target - radius) * (1.0 - (-dt / time).exp());
    if target <= radius && next - ERASER_TOLERANCE_PX < SETTLE_PX {
        return ERASER_TOLERANCE_PX;
    }
    next.clamp(ERASER_TOLERANCE_PX, ERASER_MAX_RADIUS_PX)
}

/// Most samples taken between two pointer events (bounds the work of a huge
/// jump; at 6 px spacing this covers over 6000 px).
const MAX_SAMPLES: usize = 1024;

/// What a drag does, chosen on `Down` (ADR-T21-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    /// Removes every shape the path hits.
    #[default]
    Remove,
    /// Clears the fills the path passes over; removes nothing.
    Clear,
}

/// Gesture state of this tool.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// Last pointer position (screen) of the drag, `None` when idle.
    last: Option<Vec2>,
    /// What this drag does.
    mode: Mode,
    /// How much the radius is over [`ERASER_TOLERANCE_PX`]. Not in snapshots
    /// (ADR-T267-1).
    extra_radius: f32,
    /// Shapes marked for removal, in the order they were touched.
    marked: Vec<ShapeId>,
    /// The ids in `marked`, for O(1) membership checks (ADR-T25-1).
    marked_ids: HashSet<ShapeId>,
    /// Shapes whose fills this drag cleared, with their new versions, in
    /// the order they were touched.
    cleared: Vec<(ShapeId, Shape)>,
    /// Position in `cleared` of each id it holds.
    cleared_at: HashMap<ShapeId, usize>,
}

/// `shape` with the fill and the text under the world point `p` cleared:
/// its own fill and text if `p` is inside a closed shape, or those of the
/// grid cell under `p` (ADR-T21-1, ADR-T31-1). `None` (and no clone) if
/// there is neither at `p`.
fn clear_at(shape: &Shape, p: Vec2) -> Option<Shape> {
    let slot = shape.text_slot_at(p)?;
    let fill = match slot {
        TextSlot::Shape => shape.fill(),
        TextSlot::Cell { col, row } => shape.cell_fill(col, row),
    };
    if fill.is_none() && shape.slot_text(slot).is_none() {
        return None;
    }
    let cleared = match slot {
        TextSlot::Shape => shape.clone().with_fill(None),
        TextSlot::Cell { col, row } => shape.clone().with_cell_fill(col, row, None),
    };
    Some(cleared.with_slot_text(slot, None))
}

/// The unlocked shapes of `doc`, bottom first: the only ones the eraser
/// and a scribble touch (ADR-T107-1). It never touches an image (ADR-T255-1).
pub(super) fn erasable(doc: &Document) -> impl Iterator<Item = (ShapeId, &Shape)> {
    doc.shapes()
        .filter(|(id, shape)| !shape.is_image() && !doc.is_locked(*id))
}

/// The mode of a drag pressed at the world point `p`: [`Mode::Clear`] if
/// no unlocked outline is within `tol` of `p` and some unlocked fill lies
/// under it.
fn mode_at(ctx: &ToolCtx<'_>, p: Vec2, tol: f32) -> Mode {
    let on_outline = erasable(ctx.doc).any(|(_, shape)| shape.hit_outline(p, tol));
    if !on_outline && erasable(ctx.doc).any(|(_, shape)| clear_at(shape, p).is_some()) {
        Mode::Clear
    } else {
        Mode::Remove
    }
}

/// Applies the drag's mode to every shape touched by the segment
/// `from → to` (screen). Returns whether anything new was marked or cleared.
fn mark_along(state: &mut State, ctx: &ToolCtx<'_>, from: Vec2, to: Vec2) -> bool {
    let radius = state.radius();
    let tol = ctx.camera.world_len(radius);
    // Half a radius apart, the union of the circles is as good as the band.
    let spacing = (radius * 0.5).max(ERASER_TOLERANCE_PX);
    // `as` saturates (NaN becomes 0), and the clamp keeps at least one step.
    let steps = ((from.distance(to) / spacing).ceil() as usize).clamp(1, MAX_SAMPLES);
    let mut changed = false;
    for step in 0..=steps {
        let world = ctx
            .camera
            .screen_to_world(from.lerp(to, step as f32 / steps as f32));
        for (id, shape) in erasable(ctx.doc) {
            match state.mode {
                Mode::Remove => {
                    if !state.marked_ids.contains(&id) && shape.hit(world, tol) {
                        state.marked.push(id);
                        state.marked_ids.insert(id);
                        changed = true;
                    }
                }
                Mode::Clear => changed |= clear_into(state, id, shape, world),
            }
        }
    }
    changed
}

/// Clears the fill at `p` of shape `id` (its cleared version so far, or
/// `shape`) into `state.cleared`. Returns whether a fill was cleared.
fn clear_into(state: &mut State, id: ShapeId, shape: &Shape, p: Vec2) -> bool {
    let slot = state.cleared_at.get(&id).copied();
    let current = slot.map_or(shape, |i| &state.cleared[i].1);
    let Some(next) = clear_at(current, p) else {
        return false;
    };
    if let Some(i) = slot {
        state.cleared[i].1 = next;
    } else {
        state.cleared_at.insert(id, state.cleared.len());
        state.cleared.push((id, next));
    }
    true
}

/// Handles one pointer event of a gesture. Returns whether a redraw is needed.
pub fn on_pointer(state: &mut State, ctx: &mut ToolCtx<'_>, pointer: Pointer) -> bool {
    if pointer.phase == Phase::Down {
        *state = State::default();
        let tol = ctx.camera.world_len(ERASER_TOLERANCE_PX);
        state.mode = mode_at(ctx, ctx.camera.screen_to_world(pointer.pos), tol);
    }
    let from = state.last.unwrap_or(pointer.pos);
    let marked_more = mark_along(state, ctx, from, pointer.pos);
    match pointer.phase {
        Phase::Down | Phase::Move => {
            state.last = Some(pointer.pos);
            marked_more
        }
        Phase::Up => {
            // A rejected edit still needs a redraw to unhide the marks.
            let State {
                marked, cleared, ..
            } = std::mem::take(state);
            let touched = !marked.is_empty() || !cleared.is_empty();
            let mut edits = Vec::new();
            for (id, shape) in cleared {
                edits.extend(tx_replace(ctx.doc, id, shape).0);
            }
            edits.extend(tx_remove(ctx.doc, &marked).0);
            ctx.commit(Transaction(edits)) || touched
        }
    }
}

/// What the gesture in progress draws on top of the document.
#[must_use]
pub fn preview(state: &State, view: &ToolView<'_>) -> Overlay {
    let _ = view;
    Overlay {
        shapes: state
            .cleared
            .iter()
            .map(|(_, shape)| shape.clone())
            .collect(),
        hidden: (state.marked.iter().copied())
            .chain(state.cleared.iter().map(|(id, _)| *id))
            .collect(),
        ..Overlay::default()
    }
}

/// Discards the gesture in progress without changing the document. Returns
/// whether a redraw is needed.
pub fn cancel(state: &mut State) -> bool {
    let active = state.last.is_some() || !state.marked.is_empty() || !state.cleared.is_empty();
    *state = State::default();
    active
}

impl State {
    /// How far the eraser reaches, in screen pixels.
    #[must_use]
    pub fn radius(&self) -> f32 {
        ERASER_TOLERANCE_PX + self.extra_radius
    }

    /// Makes the drag in progress reach `radius` screen pixels from its next
    /// event on. Returns whether that changed; it never does between drags
    /// or while clearing fills, which act on the point under the tip.
    pub fn set_radius(&mut self, radius: f32) -> bool {
        if self.last.is_none() || self.mode == Mode::Clear || !radius.is_finite() {
            return false;
        }
        let extra = radius.clamp(ERASER_TOLERANCE_PX, ERASER_MAX_RADIUS_PX) - ERASER_TOLERANCE_PX;
        let changed = extra.to_bits() != self.extra_radius.to_bits();
        self.extra_radius = extra;
        changed
    }

    /// `eraser <last> remove|clear <marked ids>`, then one `eraser-cleared
    /// <id> <shape>` per cleared shape (snapshots, ADR-T74-1).
    pub(crate) fn write_snapshot(&self, w: &mut Writer) {
        w.record("eraser", |l| {
            let mode = match self.mode {
                Mode::Remove => "remove",
                Mode::Clear => "clear",
            };
            l.opt(self.last.as_ref()).word(mode).put(&self.marked);
        });
        for (id, shape) in &self.cleared {
            w.record("eraser-cleared", |l| {
                l.put(id).put(shape);
            });
        }
    }

    /// Reads what [`State::write_snapshot`] wrote: ids in `doc`, each
    /// once, none locked.
    pub(crate) fn read_snapshot(r: &mut Reader<'_>, doc: &Document) -> Result<Self, SnapshotError> {
        let mut t = r.record("eraser")?;
        let last = t.opt()?;
        let mode = match t.word("eraser mode")? {
            "remove" => Mode::Remove,
            "clear" => Mode::Clear,
            other => return Err(t.error(format!("unknown eraser mode `{other}`"))),
        };
        let marked: Vec<ShapeId> = t.get()?;
        t.end()?;
        check_unlocked_ids(&t, doc, &marked)?;
        let mut cleared = Vec::new();
        let mut cleared_at = HashMap::new();
        while r.peek_key() == Some("eraser-cleared") {
            let mut t = r.record("eraser-cleared")?;
            let id: ShapeId = t.get()?;
            let shape = t.get()?;
            t.end()?;
            check_unlocked_ids(&t, doc, &[id])?;
            if cleared_at.insert(id, cleared.len()).is_some() {
                return Err(t.error(format!("id {} cleared twice", id.get())));
            }
            cleared.push((id, shape));
        }
        Ok(Self {
            last,
            mode,
            extra_radius: 0.0,
            marked_ids: marked.iter().copied().collect(),
            marked,
            cleared,
            cleared_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::Camera;
    use crate::core::clipboard::testkit::{Fixture, ellipse, filled_rect, line, ptr, rect};
    use crate::core::command::Tool;
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::palette::ColorId;
    use crate::core::shape::{Shape, ShapeText, Style, TextSlot};
    use crate::core::tools::Phase;

    /// Unfilled `cols × rows` grid dragged from `(x, y)` to `(x + w, y + h)`.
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

    fn send(state: &mut State, fx: &mut Fixture, phase: Phase, x: f32, y: f32) -> bool {
        on_pointer(state, &mut fx.ctx(Tool::Eraser), ptr(phase, x, y))
    }

    fn three_lines() -> (Fixture, Vec<crate::core::document::ShapeId>) {
        Fixture::new(vec![
            line(0.0, 0.0, 100.0, 0.0),
            line(0.0, 50.0, 100.0, 50.0),
            line(0.0, 200.0, 100.0, 200.0),
        ])
    }

    #[test]
    fn down_on_shape_marks_it_hidden() {
        // Arrange
        let (mut fx, ids) = three_lines();
        let mut state = State::default();

        // Act
        let redraw = send(&mut state, &mut fx, Phase::Down, 50.0, 3.0);

        // Assert
        assert!(redraw);
        let overlay = preview(&state, &fx.view(Tool::Eraser));
        assert_eq!(overlay.hidden, vec![ids[0]]);
        assert_eq!(overlay.shapes, []);
        assert_eq!(fx.doc.len(), 3);
    }

    #[test]
    fn long_drag_marks_each_shape_once() {
        // Arrange
        let (mut fx, ids) = three_lines();
        let mut state = State::default();

        // Act: sweep back and forth across the first two lines.
        send(&mut state, &mut fx, Phase::Down, 10.0, 0.0);
        for i in 0..20u8 {
            let y = if i % 2 == 0 { 50.0 } else { 0.0 };
            send(&mut state, &mut fx, Phase::Move, 10.0 + f32::from(i), y);
        }

        // Assert: marked in touch order, without repeats.
        let hidden = preview(&state, &fx.view(Tool::Eraser)).hidden;
        assert_eq!(hidden, vec![ids[0], ids[1]]);
        let changed = send(&mut state, &mut fx, Phase::Up, 30.0, 0.0);
        assert!(changed);
        assert_eq!(fx.doc.len(), 1);
    }

    #[test]
    fn drag_marks_every_shape_touched() {
        let (mut fx, ids) = three_lines();
        let mut state = State::default();

        send(&mut state, &mut fx, Phase::Down, 10.0, 0.0);
        send(&mut state, &mut fx, Phase::Move, 10.0, 50.0);

        let hidden = preview(&state, &fx.view(Tool::Eraser)).hidden;
        assert_eq!(hidden.len(), 2);
        assert!(hidden.contains(&ids[0]) && hidden.contains(&ids[1]));
    }

    #[test]
    fn fast_drag_samples_between_events() {
        // Arrange: a vertical line between two far-apart pointer events.
        let (mut fx, ids) = Fixture::new(vec![line(50.0, 0.0, 50.0, 100.0)]);
        let mut state = State::default();

        // Act
        send(&mut state, &mut fx, Phase::Down, 0.0, 50.0);
        send(&mut state, &mut fx, Phase::Move, 100.0, 50.0);

        // Assert
        assert_eq!(preview(&state, &fx.view(Tool::Eraser)).hidden, ids);
    }

    #[test]
    fn release_removes_marked_as_one_step() {
        let (mut fx, ids) = three_lines();
        let mut state = State::default();

        send(&mut state, &mut fx, Phase::Down, 10.0, 0.0);
        send(&mut state, &mut fx, Phase::Move, 10.0, 50.0);
        let changed = send(&mut state, &mut fx, Phase::Up, 10.0, 50.0);

        assert!(changed);
        assert_eq!(fx.ids(), vec![ids[2]]);
        assert_eq!(fx.history.undo_len(), 1);
        assert!(preview(&state, &fx.view(Tool::Eraser)).is_empty());
        assert!(fx.history.undo(&mut fx.doc));
        assert_eq!(fx.ids(), ids);
    }

    #[test]
    fn drag_over_nothing_records_no_step() {
        let (mut fx, _) = three_lines();
        let mut state = State::default();

        send(&mut state, &mut fx, Phase::Down, 10.0, 100.0);
        send(&mut state, &mut fx, Phase::Move, 90.0, 120.0);
        let changed = send(&mut state, &mut fx, Phase::Up, 90.0, 120.0);

        assert!(!changed);
        assert_eq!(fx.doc.len(), 3);
        assert_eq!(fx.history.undo_len(), 0);
    }

    #[test]
    fn cancel_drops_marks_and_keeps_document() {
        let (mut fx, _) = three_lines();
        let mut state = State::default();
        send(&mut state, &mut fx, Phase::Down, 50.0, 0.0);

        let redraw = cancel(&mut state);

        assert!(redraw);
        assert!(preview(&state, &fx.view(Tool::Eraser)).is_empty());
        assert_eq!(fx.doc.len(), 3);
        assert_eq!(fx.history.undo_len(), 0);
    }

    #[test]
    fn cancel_when_idle_needs_no_redraw() {
        let mut state = State::default();

        assert!(!cancel(&mut state));
    }

    #[test]
    fn tolerance_is_in_screen_pixels() {
        // Arrange: at zoom 2 the tolerance is 3 world units; the line's
        // half width adds 0.5, so the reach is 3.5 world = 7 px.
        let (mut fx, ids) = Fixture::new(vec![line(0.0, 0.0, 100.0, 0.0)]);
        fx.camera = Camera::new(Vec2::ZERO, 2.0);
        let (mut near, mut far) = (State::default(), State::default());

        // Act
        send(&mut near, &mut fx, Phase::Down, 50.0, ERASER_TOLERANCE_PX);
        send(
            &mut far,
            &mut fx,
            Phase::Down,
            50.0,
            ERASER_TOLERANCE_PX + 3.0,
        );

        // Assert
        assert_eq!(preview(&near, &fx.view(Tool::Eraser)).hidden, ids);
        assert_eq!(preview(&far, &fx.view(Tool::Eraser)).hidden, []);
    }

    // ---- T21 clearing fills -------------------------------------------------

    fn red() -> ColorId {
        ColorId::new(2).unwrap_or(ColorId::INK)
    }

    /// 4 × 4 grid of 25-unit cells with the given cells filled red.
    fn filled_grid(cells: &[(u32, u32)]) -> Shape {
        cells
            .iter()
            .fold(grid(0.0, 0.0, 100.0, 100.0, 4, 4), |g, &(c, r)| {
                g.with_cell_fill(c, r, Some(red()))
            })
    }

    /// A full erase gesture through `points` (screen).
    fn rub(fx: &mut Fixture, points: &[(f32, f32)]) -> bool {
        let mut state = State::default();
        let mut changed = false;
        for (i, &(x, y)) in points.iter().enumerate() {
            let phase = if i == 0 { Phase::Down } else { Phase::Move };
            changed |= send(&mut state, fx, phase, x, y);
        }
        if let Some(&(x, y)) = points.last() {
            changed |= send(&mut state, fx, Phase::Up, x, y);
        }
        changed
    }

    #[test]
    fn inside_filled_rect_clears_fill() {
        // Arrange
        let (mut fx, ids) = Fixture::new(vec![filled_rect(0.0, 0.0, 100.0, 100.0)]);

        // Act
        let changed = rub(&mut fx, &[(50.0, 50.0)]);

        // Assert
        assert!(changed);
        assert_eq!(fx.doc.len(), 1, "the rectangle stays");
        assert_eq!(fx.shape(ids[0]).fill(), None);
        assert_eq!(fx.history.undo_len(), 1);
    }

    #[test]
    fn inside_filled_ellipse_clears_fill() {
        let filled = ellipse(0.0, 0.0, 100.0, 100.0).with_fill(Some(red()));
        let (mut fx, ids) = Fixture::new(vec![filled]);

        assert!(rub(&mut fx, &[(50.0, 50.0)]));

        assert_eq!(fx.doc.len(), 1);
        assert_eq!(fx.shape(ids[0]).fill(), None);
    }

    #[test]
    fn press_on_outline_removes_filled_rect() {
        let (mut fx, _) = Fixture::new(vec![filled_rect(0.0, 0.0, 100.0, 100.0)]);

        assert!(rub(&mut fx, &[(0.0, 50.0)]));

        assert!(fx.doc.is_empty());
    }

    #[test]
    fn unfilled_inside_is_untouched() {
        let (mut fx, ids) = Fixture::new(vec![rect(0.0, 0.0, 100.0, 100.0)]);

        assert!(!rub(&mut fx, &[(50.0, 50.0), (60.0, 60.0)]));

        assert_eq!(fx.shape(ids[0]), rect(0.0, 0.0, 100.0, 100.0));
        assert_eq!(fx.history.undo_len(), 0);
    }

    #[test]
    fn filled_cell_clears_only_that_cell() {
        // Arrange
        let (mut fx, ids) = Fixture::new(vec![filled_grid(&[(1, 1), (2, 1)])]);

        // Act: the centre of cell (1, 1), 12.5 from every line.
        rub(&mut fx, &[(37.5, 37.5)]);

        // Assert
        let g = fx.shape(ids[0]);
        assert_eq!(g.cell_fill(1, 1), None);
        assert_eq!(g.cell_fill(2, 1), Some(red()));
    }

    #[test]
    fn clear_drag_crosses_lines_without_removing() {
        // Arrange: row 0 filled in cells 0..3.
        let (mut fx, ids) = Fixture::new(vec![filled_grid(&[(0, 0), (1, 0), (2, 0), (3, 0)])]);

        // Act: start in cell 0, cross two lines, stop in cell 2.
        rub(&mut fx, &[(12.0, 12.0), (40.0, 12.0), (62.0, 12.0)]);

        // Assert
        assert_eq!(fx.doc.len(), 1, "the grid stays");
        let g = fx.shape(ids[0]);
        let left: Vec<(u32, u32)> = g.cell_fills().iter().map(|f| (f.col, f.row)).collect();
        assert_eq!(left, [(3, 0)]);
    }

    #[test]
    fn clear_drag_also_clears_shape_fills() {
        // Arrange: a filled cell and, to its right, a filled rectangle.
        let (mut fx, ids) = Fixture::new(vec![
            filled_grid(&[(3, 0)]),
            filled_rect(120.0, 0.0, 60.0, 30.0),
        ]);

        // Act: from the cell into the rectangle, across its outline.
        rub(&mut fx, &[(90.0, 12.0), (150.0, 12.0)]);

        // Assert: both fills gone, both shapes kept.
        assert_eq!(fx.doc.len(), 2);
        assert_eq!(fx.shape(ids[0]).cell_fills(), []);
        assert_eq!(fx.shape(ids[1]).fill(), None);
    }

    #[test]
    fn remove_drag_into_filled_rect_removes_it() {
        let (mut fx, _) = Fixture::new(vec![filled_rect(100.0, 0.0, 100.0, 100.0)]);

        rub(&mut fx, &[(50.0, 50.0), (150.0, 50.0)]);

        assert!(fx.doc.is_empty(), "pre-T21 behaviour off a fill");
    }

    #[test]
    fn preview_shows_cleared_fill() {
        // Arrange
        let (mut fx, ids) = Fixture::new(vec![filled_rect(0.0, 0.0, 100.0, 100.0)]);
        let mut state = State::default();

        // Act
        send(&mut state, &mut fx, Phase::Down, 50.0, 50.0);
        let overlay = preview(&state, &fx.view(Tool::Eraser));

        // Assert: original hidden, an unfilled copy drawn, document intact.
        assert_eq!(overlay.hidden, vec![ids[0]]);
        assert_eq!(overlay.shapes, vec![fx.shape(ids[0]).with_fill(None)]);
        assert_eq!(fx.shape(ids[0]).fill(), Some(ColorId::INK));
    }

    #[test]
    fn erase_fill_is_one_undo_step() {
        // Arrange
        let before = filled_grid(&[(0, 0), (1, 0)]);
        let (mut fx, ids) = Fixture::new(vec![before.clone()]);

        // Act
        rub(&mut fx, &[(12.0, 12.0), (37.0, 12.0)]);
        assert_eq!(fx.history.undo_len(), 1);
        assert!(fx.history.undo(&mut fx.doc));

        // Assert
        assert_eq!(fx.shape(ids[0]), before);
    }
    // ---- T31 shape text ---------------------------------------------------

    fn text(s: &str) -> Option<ShapeText> {
        ShapeText::new(s.to_owned(), 10.0)
    }

    #[test]
    fn clear_drag_clears_shape_and_cell_text() {
        // Arrange: a filled rectangle with text, a grid with a filled cell
        // and a text-only cell.
        let cell = |col, row| TextSlot::Cell { col, row };
        let r = filled_rect(0.0, 0.0, 100.0, 100.0).with_slot_text(TextSlot::Shape, text("r"));
        let g = grid(200.0, 0.0, 100.0, 100.0, 2, 2)
            .with_cell_fill(0, 0, Some(ColorId::INK))
            .with_slot_text(cell(0, 0), text("a"))
            .with_slot_text(cell(1, 0), text("b"))
            .with_slot_text(cell(1, 1), text("c"));
        let (mut fx, ids) = Fixture::new(vec![r, g]);
        let mut state = State::default();

        // Act: from inside the rectangle across the top row of the grid.
        send(&mut state, &mut fx, Phase::Down, 50.0, 50.0);
        send(&mut state, &mut fx, Phase::Move, 290.0, 25.0);
        let changed = send(&mut state, &mut fx, Phase::Up, 290.0, 25.0);

        // Assert: fill and text gone, one undo step, nothing removed.
        assert!(changed);
        assert_eq!(fx.ids(), ids);
        let Some(r) = fx.doc.get(ids[0]) else {
            panic!("kept");
        };
        assert_eq!((r.fill(), r.slot_text(TextSlot::Shape)), (None, None));
        let Some(g) = fx.doc.get(ids[1]) else {
            panic!("kept");
        };
        assert_eq!(g.cell_fill(0, 0), None);
        assert_eq!(g.slot_text(cell(0, 0)), None);
        assert_eq!(g.slot_text(cell(1, 0)), None);
        assert_eq!(g.slot_text(cell(1, 1)), text("c").as_ref(), "not touched");
        assert_eq!(fx.history.undo_len(), 1);
    }

    #[test]
    fn press_inside_text_only_shape_starts_clear_drag() {
        // Arrange: an unfilled ellipse with text.
        let e = ellipse(0.0, 0.0, 100.0, 100.0).with_slot_text(TextSlot::Shape, text("e"));
        let (mut fx, ids) = Fixture::new(vec![e]);
        let mut state = State::default();

        // Act
        send(&mut state, &mut fx, Phase::Down, 50.0, 50.0);

        // Assert: the preview shows it without text; nothing is hidden for removal.
        let overlay = preview(&state, &fx.view(Tool::Eraser));
        assert_eq!(overlay.hidden, ids);
        assert_eq!(overlay.shapes.len(), 1);
        assert_eq!(overlay.shapes[0].slot_text(TextSlot::Shape), None);
        assert!(send(&mut state, &mut fx, Phase::Up, 50.0, 50.0));
        assert_eq!(fx.ids(), ids, "the ellipse stays");
    }

    // ---- T107 locks ---------------------------------------------------------

    /// Locks `ids` in the fixture's document (not in the history).
    fn lock(fx: &mut Fixture, ids: &[ShapeId]) {
        let tx = crate::core::document::tx_lock(&fx.doc, ids);
        assert!(fx.doc.apply(&tx).is_ok());
    }

    #[test]
    fn remove_drag_skips_locked_shapes() {
        // Arrange: three lines, the middle one locked.
        let (mut fx, ids) = three_lines();
        lock(&mut fx, &[ids[1]]);
        let mut state = State::default();

        // Act: a vertical drag across the first two lines.
        send(&mut state, &mut fx, Phase::Down, 50.0, -10.0);
        send(&mut state, &mut fx, Phase::Move, 50.0, 30.0);
        let hidden = preview(&state, &fx.view(Tool::Eraser)).hidden;
        send(&mut state, &mut fx, Phase::Move, 50.0, 60.0);
        send(&mut state, &mut fx, Phase::Up, 50.0, 60.0);

        // Assert
        assert_eq!(hidden, vec![ids[0]]);
        assert_eq!(fx.ids(), vec![ids[1], ids[2]]);
        assert!(fx.doc.is_locked(ids[1]));
    }

    #[test]
    fn clear_drag_skips_locked_fills() {
        // Arrange: a locked filled rectangle with a free filled one beside.
        let (mut fx, ids) = Fixture::new(vec![
            filled_rect(0.0, 0.0, 100.0, 100.0),
            filled_rect(200.0, 0.0, 100.0, 100.0),
        ]);
        lock(&mut fx, &[ids[0]]);
        let before = fx.shape(ids[0]);

        // Act: rub inside each.
        rub(&mut fx, &[(50.0, 50.0)]);
        rub(&mut fx, &[(250.0, 50.0)]);

        // Assert
        assert_eq!(fx.shape(ids[0]), before);
        assert_eq!(fx.shape(ids[1]).fill(), None);
    }

    #[test]
    fn press_inside_locked_fill_removes_free_ink_on_top() {
        // Arrange: a free line across a locked filled rectangle.
        let (mut fx, ids) = Fixture::new(vec![
            filled_rect(0.0, 0.0, 100.0, 100.0),
            line(0.0, 50.0, 100.0, 50.0),
        ]);
        lock(&mut fx, &[ids[0]]);
        let before = fx.shape(ids[0]);

        // Act: the locked fill does not make this a clear drag.
        rub(&mut fx, &[(50.0, 20.0), (50.0, 80.0)]);

        // Assert
        assert_eq!(fx.ids(), vec![ids[0]]);
        assert_eq!(fx.shape(ids[0]), before);
    }

    // ---- T267 area ----------------------------------------------------------

    /// One 60 Hz turn, in seconds.
    const TURN: f32 = 1.0 / 60.0;

    /// The radius after `turns` turns at `speed` px/s, from `radius`.
    fn after(radius: f32, speed: f32, turns: usize) -> f32 {
        (0..turns).fold(radius, |r, _| next_radius(r, speed * TURN, TURN))
    }

    #[test]
    fn fast_motion_grows_the_radius() {
        // A quarter of a second of a fast wipe.
        let radius = after(ERASER_TOLERANCE_PX, 3000.0, 15);

        assert!(radius > 0.9 * ERASER_MAX_RADIUS_PX, "{radius}");
    }

    #[test]
    fn slow_motion_keeps_the_base_radius() {
        let radius = after(ERASER_TOLERANCE_PX, 100.0, 120);

        assert!(approx_eq(radius, ERASER_TOLERANCE_PX, 1e-4), "{radius}");
    }

    #[test]
    fn stillness_shrinks_back_to_the_base() {
        // Arrange
        let wide = after(ERASER_TOLERANCE_PX, 3000.0, 30);

        // Act
        let soon = after(wide, 0.0, 3);
        let later = after(wide, 0.0, 120);

        // Assert: smoothly, and exactly to the base, so the app can sleep.
        assert!(soon < wide && soon > 0.5 * wide, "{soon} of {wide}");
        assert!(later <= ERASER_TOLERANCE_PX, "{later}");
    }

    #[test]
    fn faster_motion_gives_a_larger_radius() {
        let radii = [300.0, 600.0, 900.0, 1200.0].map(|v| after(ERASER_TOLERANCE_PX, v, 60));

        assert!(radii.is_sorted_by(|a, b| a < b), "{radii:?}");
    }

    proptest::proptest! {
        #[test]
        fn next_radius_is_always_in_range(
            radius in proptest::num::f32::ANY,
            travel in proptest::num::f32::ANY,
            dt in proptest::num::f32::ANY,
        ) {
            let next = next_radius(radius, travel, dt);

            proptest::prop_assert!(
                (ERASER_TOLERANCE_PX..=ERASER_MAX_RADIUS_PX).contains(&next),
                "{next}"
            );
        }
    }

    #[test]
    fn wide_radius_reaches_further() {
        for zoom in [0.5, 1.0, 2.0] {
            // Arrange: a line 30 screen pixels below the path.
            let y = 30.0 / zoom;
            let (mut fx, ids) = Fixture::new(vec![line(0.0, y, 400.0, y)]);
            fx.camera = Camera::new(Vec2::ZERO, zoom);
            let mut state = State::default();

            // Act
            send(&mut state, &mut fx, Phase::Down, 50.0, 0.0);
            send(&mut state, &mut fx, Phase::Move, 60.0, 0.0);
            let narrow = preview(&state, &fx.view(Tool::Eraser)).hidden;
            state.set_radius(35.0);
            send(&mut state, &mut fx, Phase::Move, 70.0, 0.0);
            let wide = preview(&state, &fx.view(Tool::Eraser)).hidden;

            // Assert
            assert_eq!(narrow, [], "zoom {zoom}");
            assert_eq!(wide, ids, "zoom {zoom}");
        }
    }

    #[test]
    fn wide_fast_drag_leaves_no_gap() {
        // Arrange: short lines along the path, near the edge of the circle.
        let marks = (0..60u8).map(|i| {
            let x = 100.0 + f32::from(i) * 7.0;
            line(x, 38.0, x, 60.0)
        });
        let (mut fx, ids) = Fixture::new(marks.collect());
        let mut state = State::default();

        // Act: one jump over all of them.
        send(&mut state, &mut fx, Phase::Down, 0.0, 0.0);
        state.set_radius(ERASER_MAX_RADIUS_PX);
        send(&mut state, &mut fx, Phase::Move, 600.0, 0.0);

        // Assert
        let hidden = preview(&state, &fx.view(Tool::Eraser)).hidden;
        assert_eq!(hidden.len(), ids.len());
    }

    #[test]
    fn changing_the_radius_marks_nothing() {
        // Arrange
        let (mut fx, _) = Fixture::new(vec![line(0.0, 20.0, 100.0, 20.0)]);
        let mut state = State::default();
        send(&mut state, &mut fx, Phase::Down, 50.0, 0.0);

        // Act
        let changed = state.set_radius(ERASER_MAX_RADIUS_PX);

        // Assert
        assert!(changed);
        assert_eq!(preview(&state, &fx.view(Tool::Eraser)).hidden, []);
    }

    #[test]
    fn press_starts_at_the_base_radius() {
        // Arrange: a drag that ended wide.
        let (mut fx, _) = three_lines();
        let mut state = State::default();
        send(&mut state, &mut fx, Phase::Down, 10.0, 100.0);
        state.set_radius(ERASER_MAX_RADIUS_PX);
        send(&mut state, &mut fx, Phase::Up, 10.0, 100.0);

        // Act: 25 px from the nearest line.
        send(&mut state, &mut fx, Phase::Down, 10.0, 75.0);

        // Assert
        assert!(approx_eq(state.radius(), ERASER_TOLERANCE_PX, 1e-6));
        assert_eq!(preview(&state, &fx.view(Tool::Eraser)).hidden, []);
    }

    #[test]
    fn clear_drag_keeps_the_base_radius() {
        // Arrange
        let (mut fx, _) = Fixture::new(vec![filled_rect(0.0, 0.0, 100.0, 100.0)]);
        let mut state = State::default();
        send(&mut state, &mut fx, Phase::Down, 50.0, 50.0);

        // Act
        let changed = state.set_radius(ERASER_MAX_RADIUS_PX);

        // Assert
        assert!(!changed);
        assert!(approx_eq(state.radius(), ERASER_TOLERANCE_PX, 1e-6));
    }
}
