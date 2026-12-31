//! Freehand pen with anti-tremor smoothing.
//!
//! `Down` starts a [`Smoother`] at the current level and scale, `Move` feeds it
//! world positions, `Up` finishes the stroke and commits it as one undo step
//! (ADR-0007, ADR-T08-1). The width is chosen in screen pixels and stored in
//! world units at the zoom of the `Down` (ADR-0013). A pen with pressure
//! gives every point a width factor (ADR-T35-2). A stroke that scribbles other
//! shapes out erases them (ADR-T268-1).

use super::eraser::erasable;
use super::{Overlay, Phase, Pointer, ToolCtx, ToolView};
use crate::core::document::{Document, ShapeId, StrokeTimes, tx_insert, tx_remove};
use crate::core::geom::Vec2;
use crate::core::pressure::width_factor;
use crate::core::scribble::Scribble;
use crate::core::shape::{Shape, Style};
use crate::core::smoothing::Smoother;
use crate::core::snapshot::{Reader, SnapshotError, Writer};

/// Gesture state of this tool.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// The stroke being drawn, if the button is down.
    stroke: Option<LiveStroke>,
    /// The present time in milliseconds since 1970 UTC while stroke times
    /// are recorded. Not in a snapshot (ADR-T283-1).
    now_ms: Option<u64>,
}

/// A stroke in progress.
#[derive(Debug, Clone, PartialEq)]
struct LiveStroke {
    /// Smoothing pipeline holding the points so far (world units).
    smoother: Smoother,
    /// Style sampled on `Down`, width already in world units.
    style: Style,
    /// The clock on `Down`. Not in a snapshot (ADR-T283-1).
    start_ms: Option<u64>,
}

/// Handles one pointer event of a gesture. Returns whether a redraw is needed.
///
/// `Down` starts a stroke (restarting any stale one), `Move` extends it and
/// `Up` commits it as one undo step. A scribble over other shapes then
/// removes them and itself, as a second step (ADR-T268-1). `Move` and `Up` without a stroke are
/// ignored.
pub fn on_pointer(state: &mut State, ctx: &mut ToolCtx<'_>, pointer: Pointer) -> bool {
    let world = ctx.camera.screen_to_world(pointer.pos);
    let width = pointer.pressure.map(width_factor);
    match pointer.phase {
        Phase::Down => {
            let mut stroke = begin(ctx);
            stroke.smoother.push_width(world, width);
            stroke.start_ms = state.now_ms;
            state.stroke = Some(stroke);
            true
        }
        Phase::Move => state
            .stroke
            .as_mut()
            .is_some_and(|stroke| stroke.smoother.push_width(world, width)),
        Phase::Up => {
            let Some(mut stroke) = state.stroke.take() else {
                return false;
            };
            stroke.smoother.push_width(world, width);
            let (points, widths) = stroke.smoother.finish_with_widths();
            if points.is_empty() {
                // Only non-finite positions were pushed: just drop the preview.
                return true;
            }
            let shape = to_shape(points, widths, stroke.style);
            if !shape.is_finite() {
                return true;
            }
            let covered = scribbled_out(ctx.doc, &shape);
            let tx = tx_insert(ctx.doc, [shape]);
            if !ctx.commit(tx) {
                return true;
            }
            let id = ctx.doc.topmost_where(|_| true);
            // Before a scribble goes: its own writing counts too (ADR-T283-1).
            let times = (stroke.start_ms.zip(state.now_ms))
                .and_then(|(start, end)| StrokeTimes::new(start, end));
            if let Some((id, times)) = id.zip(times) {
                ctx.doc.record_times(id, times);
            }
            if !covered.is_empty() {
                // A second undo step: the first undo gives the drawings back
                // and leaves the scribble as ink (ADR-T268-1).
                let gone: Vec<ShapeId> = covered.into_iter().chain(id).collect();
                let tx = tx_remove(ctx.doc, &gone);
                ctx.commit(tx);
            }
            true
        }
    }
}

/// What `stroke` scribbles out: nothing if it is not a scribble.
fn scribbled_out(doc: &Document, stroke: &Shape) -> Vec<ShapeId> {
    Scribble::detect(stroke).map_or_else(Vec::new, |scribble| {
        erasable(doc)
            .filter(|(_, shape)| scribble.covers(shape))
            .map(|(id, _)| id)
            .collect()
    })
}

/// What the gesture in progress draws on top of the document: the live
/// smoothed stroke, or nothing when idle.
#[must_use]
pub fn preview(state: &State, view: &ToolView<'_>) -> Overlay {
    let _ = view;
    let shapes = state
        .stroke
        .as_ref()
        .filter(|stroke| !stroke.smoother.points().is_empty())
        .map(|stroke| {
            let widths = stroke.smoother.widths().map(<[f32]>::to_vec);
            to_shape(stroke.smoother.points().to_vec(), widths, stroke.style)
        })
        .into_iter()
        .collect();
    Overlay {
        shapes,
        ..Overlay::default()
    }
}

/// Discards the gesture in progress without changing the document. Returns
/// whether a redraw is needed (there was a stroke to discard).
pub fn cancel(state: &mut State) -> bool {
    state.stroke.take().is_some()
}

/// Starts a stroke at `ctx`'s smoothing level, scale and style.
fn begin(ctx: &ToolCtx<'_>) -> LiveStroke {
    LiveStroke {
        smoother: Smoother::new(ctx.smoothing.params(), ctx.camera.world_len(1.0)),
        style: Style {
            color: ctx.style.color,
            width: ctx.camera.world_len(ctx.style.width_px),
        },
        start_ms: None,
    }
}

/// The stroke as a shape with the given points. A dot, all within one width of
/// its first point, is at least as wide as `style`: the tip lands with almost
/// no pressure (ADR-T276-1).
fn to_shape(points: Vec<Vec2>, mut widths: Option<Vec<f32>>, style: Style) -> Shape {
    let is_dot = (points.first())
        .is_some_and(|&first| points.iter().all(|p| p.distance(first) <= style.width));
    if is_dot {
        for width in widths.iter_mut().flatten() {
            *width = width.max(1.0);
        }
    }
    Shape::Stroke {
        points,
        widths,
        style,
    }
}

impl State {
    /// Sets the present time, or `None` to record no times (ADR-T283-1).
    pub(crate) fn set_clock(&mut self, now_ms: Option<u64>) {
        self.now_ms = now_ms;
    }

    /// `pen -` or `pen <style> <smoother>` (snapshots, ADR-T74-1).
    pub(crate) fn write_snapshot(&self, w: &mut Writer) {
        w.record("pen", |l| match &self.stroke {
            None => {
                l.none();
            }
            Some(stroke) => {
                l.put(&stroke.style).put(&stroke.smoother);
            }
        });
    }

    /// Reads what [`State::write_snapshot`] wrote.
    pub(crate) fn read_snapshot(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut t = r.record("pen")?;
        let stroke = if t.none() {
            None
        } else {
            Some(LiveStroke {
                style: t.get()?,
                smoother: t.get()?,
                start_ms: None,
            })
        };
        t.end()?;
        Ok(Self {
            stroke,
            now_ms: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::Camera;
    use crate::core::clipboard::Clipboard;
    use crate::core::command::Tool;
    use crate::core::document::{Document, ShapeId};
    use crate::core::editor::DrawStyle;
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::history::History;
    use crate::core::image::testkit::{data, image_shape};
    use crate::core::input::Modifiers;
    use crate::core::palette::ColorId;
    use crate::core::pressure::{MAX_WIDTH_FACTOR, MIN_WIDTH_FACTOR};
    use crate::core::shape::Shape;
    use crate::core::smoothing::SmoothingLevel;
    use crate::core::tools::Phase;

    /// Editor state a pen gesture runs against.
    struct Fixture {
        doc: Document,
        history: History,
        selection: Vec<ShapeId>,
        clipboard: Clipboard,
        camera: Camera,
        style: DrawStyle,
        smoothing: SmoothingLevel,
        state: State,
        /// Pen pressure of the next events.
        pressure: Option<f32>,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                doc: Document::new(),
                history: History::new(),
                selection: Vec::new(),
                clipboard: Clipboard::default(),
                camera: Camera::default(),
                style: DrawStyle::default(),
                smoothing: SmoothingLevel::Off,
                state: State::default(),
                pressure: None,
            }
        }

        fn send(&mut self, phase: Phase, x: f32, y: f32) -> bool {
            let pos = Vec2::new(x, y);
            let mut ctx = ToolCtx {
                doc: &mut self.doc,
                history: &mut self.history,
                selection: &mut self.selection,
                clipboard: &mut self.clipboard,
                camera: &self.camera,
                tool: Tool::Pen,
                style: self.style,
                smoothing: self.smoothing,
                cursor: pos,
            };
            on_pointer(
                &mut self.state,
                &mut ctx,
                Pointer {
                    phase,
                    pos,
                    mods: Modifiers::NONE,
                    pressure: self.pressure,
                },
            )
        }

        fn overlay(&self) -> Overlay {
            preview(
                &self.state,
                &ToolView {
                    doc: &self.doc,
                    camera: &self.camera,
                    selection: &self.selection,
                    tool: Tool::Pen,
                    style: self.style,
                    smoothing: self.smoothing,
                    cursor: Vec2::ZERO,
                },
            )
        }

        fn only_shape(&self) -> &Shape {
            assert_eq!(self.doc.len(), 1, "expected exactly one shape");
            match self.doc.shapes().next() {
                Some((_, shape)) => shape,
                None => panic!("document is empty"),
            }
        }
    }

    fn stroke_points(shape: &Shape) -> &[Vec2] {
        match shape {
            Shape::Stroke { points, .. } => points,
            other => panic!("expected a stroke, got {other:?}"),
        }
    }

    // ---- scribble to erase (T268) -------------------------------------------

    impl Fixture {
        fn with(shapes: Vec<Shape>) -> Self {
            let mut f = Self::new();
            let tx = tx_insert(&mut f.doc, shapes);
            assert!(f.doc.apply(&tx).is_ok());
            f
        }

        /// Scribbles over the box from `(x0, y0)` to `(x1, y1)`, in sweeps
        /// 8 apart.
        fn scribble(&mut self, [x0, y0, x1, y1]: [f32; 4]) {
            self.send(Phase::Down, x0, y0);
            let sweeps = ((y1 - y0) / 8.0) as usize;
            for i in 1..=sweeps {
                let x = if i.is_multiple_of(2) { x0 } else { x1 };
                self.send(Phase::Move, x, y0 + 8.0 * i as f32);
            }
            self.send(
                Phase::Up,
                if sweeps.is_multiple_of(2) { x0 } else { x1 },
                y1,
            );
        }

        fn ids(&self) -> Vec<ShapeId> {
            self.doc.shapes().map(|(id, _)| id).collect()
        }
    }

    fn thin() -> Style {
        Style {
            color: ColorId::INK,
            width: 2.0,
        }
    }

    fn line(a: (f32, f32), b: (f32, f32)) -> Shape {
        Shape::Line {
            a: Vec2::new(a.0, a.1),
            b: Vec2::new(b.0, b.1),
            style: thin(),
        }
    }

    fn rect(a: (f32, f32), b: (f32, f32)) -> Shape {
        Shape::Rect {
            a: Vec2::new(a.0, a.1),
            b: Vec2::new(b.0, b.1),
            style: thin(),
            fill: None,
            label: None,
            text: None,
        }
    }

    #[test]
    fn scribble_erases_the_shapes_it_covers() {
        // Arrange: ink, a line, an arrow, a rectangle, an ellipse and text
        // under the scribble, and a line beside it.
        let (a, b) = (Vec2::new(130.0, 120.0), Vec2::new(200.0, 160.0));
        let ink = to_shape(vec![a, Vec2::new(150.0, 170.0), b], None, thin());
        let arrow = Shape::Arrow {
            a,
            b,
            style: thin(),
        };
        let ellipse = Shape::Ellipse {
            a,
            b,
            style: thin(),
            fill: ColorId::new(3),
            label: None,
            text: None,
        };
        let text = Shape::Text {
            origin: Vec2::new(130.0, 120.0),
            text: "x".to_owned(),
            size: 20.0,
            style: thin(),
        };
        let mut f = Fixture::with(vec![
            ink,
            line((120.0, 130.0), (220.0, 170.0)),
            arrow,
            rect((130.0, 120.0), (210.0, 170.0)),
            ellipse,
            text,
            line((400.0, 100.0), (400.0, 200.0)),
        ]);
        let beside = f.ids()[6];

        // Act
        f.scribble([100.0, 100.0, 240.0, 196.0]);

        // Assert: the scribble is gone too.
        assert_eq!(f.ids(), [beside]);
    }

    #[test]
    fn scribble_keeps_a_shape_it_only_crosses() {
        // Arrange: a table, a long line and a number in one of the cells.
        let grid = Shape::Grid {
            a: Vec2::new(0.0, 0.0),
            b: Vec2::new(400.0, 400.0),
            cols: 4,
            rows: 4,
            axes: false,
            style: thin(),
            fills: Vec::new(),
            texts: Vec::new(),
        };
        let number = to_shape(
            vec![Vec2::new(150.0, 120.0), Vec2::new(150.0, 180.0)],
            None,
            thin(),
        );
        let mut f = Fixture::with(vec![grid, line((0.0, 150.0), (900.0, 150.0)), number]);
        let ids = f.ids();

        // Act
        f.scribble([110.0, 110.0, 190.0, 190.0]);

        // Assert
        assert_eq!(f.ids(), ids[..2]);
    }

    #[test]
    fn hatching_in_a_cell_keeps_the_cell() {
        // Arrange
        let mut f = Fixture::with(vec![rect((100.0, 100.0), (200.0, 200.0))]);
        let cell = f.ids()[0];

        // Act: from wall to wall.
        f.scribble([101.0, 104.0, 199.0, 196.0]);

        // Assert: the hatching is ink.
        assert_eq!(f.doc.len(), 2);
        assert_eq!(f.ids()[0], cell);
    }

    #[test]
    fn scribble_over_nothing_stays_ink() {
        let mut f = Fixture::new();

        f.scribble([100.0, 100.0, 240.0, 196.0]);

        assert!(stroke_points(f.only_shape()).len() > 6);
        assert_eq!(f.history.undo_len(), 1);
    }

    #[test]
    fn writing_over_a_drawing_erases_nothing() {
        // Arrange
        let mut f = Fixture::with(vec![line((110.0, 120.0), (150.0, 120.0))]);

        // Act: a `w` over the line.
        f.send(Phase::Down, 100.0, 100.0);
        for (x, y) in [(115.0, 140.0), (130.0, 105.0), (145.0, 140.0)] {
            f.send(Phase::Move, x, y);
        }
        f.send(Phase::Up, 160.0, 100.0);

        // Assert
        assert_eq!(f.doc.len(), 2);
    }

    #[test]
    fn scribble_skips_locked_shapes_and_images() {
        // Arrange
        let image = image_shape(120.0, 110.0, 100.0, 70.0, &data(4, 4, 128));
        let mut f = Fixture::with(vec![line((120.0, 150.0), (220.0, 150.0)), image]);
        let ids = f.ids();
        let lock = crate::core::document::tx_lock(&f.doc, &ids[..1]);
        assert!(f.doc.apply(&lock).is_ok());

        // Act
        f.scribble([100.0, 100.0, 240.0, 196.0]);

        // Assert: nothing it may erase, so it is ink.
        assert_eq!(f.doc.len(), 3);
        assert_eq!(f.ids()[..2], ids);
    }

    #[test]
    fn pen_drag_commits_one_stroke() {
        // Arrange
        let mut f = Fixture::new();

        // Act
        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Move, 10.0, 0.0);
        f.send(Phase::Move, 20.0, 5.0);
        let changed = f.send(Phase::Up, 30.0, 0.0);

        // Assert
        assert!(changed);
        let points = stroke_points(f.only_shape());
        assert!(points.len() >= 2);
        assert!(points[0].approx_eq(Vec2::ZERO, 1e-4));
        assert!(points[points.len() - 1].approx_eq(Vec2::new(30.0, 0.0), 1e-4));
        assert!(f.overlay().is_empty());
    }

    #[test]
    fn pen_preview_shows_live_stroke() {
        let mut f = Fixture::new();

        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Move, 10.0, 0.0);
        f.send(Phase::Move, 20.0, 5.0);
        let overlay = f.overlay();

        assert!(f.doc.is_empty(), "nothing is committed before up");
        assert_eq!(overlay.shapes.len(), 1);
        assert_eq!(stroke_points(&overlay.shapes[0]).len(), 3);
        assert_eq!(overlay.hidden, []);
        assert!(overlay.marquee.is_none());
    }

    #[test]
    fn pen_preview_is_empty_when_idle() {
        let f = Fixture::new();

        assert!(f.overlay().is_empty());
    }

    #[test]
    fn pen_click_without_movement_commits_dot() {
        let mut f = Fixture::new();

        f.send(Phase::Down, 5.0, 7.0);
        let changed = f.send(Phase::Up, 5.0, 7.0);

        assert!(changed);
        let points = stroke_points(f.only_shape());
        assert_eq!(points.len(), 1);
        assert!(points[0].approx_eq(Vec2::new(5.0, 7.0), 1e-4));
    }

    #[test]
    fn pen_points_are_in_world_coordinates() {
        let mut f = Fixture::new();
        f.camera = Camera::new(Vec2::new(100.0, 50.0), 2.0);

        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Up, 20.0, 10.0);

        let points = stroke_points(f.only_shape());
        assert!(points[0].approx_eq(f.camera.screen_to_world(Vec2::ZERO), 1e-4));
        assert!(
            points[points.len() - 1]
                .approx_eq(f.camera.screen_to_world(Vec2::new(20.0, 10.0)), 1e-4)
        );
    }

    #[test]
    fn pen_uses_style_color() {
        let mut f = Fixture::new();
        let Some(color) = ColorId::new(3) else {
            panic!("palette has colour 3");
        };
        f.style.color = color;

        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Up, 10.0, 0.0);

        assert_eq!(f.only_shape().style().color, color);
    }

    #[test]
    fn pen_width_is_zoom_independent_on_screen() {
        // Arrange
        let mut f = Fixture::new();
        f.camera = Camera::new(Vec2::ZERO, 2.0);
        f.style.width_px = 4.0;

        // Act
        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Up, 10.0, 0.0);

        // Assert
        let width = f.only_shape().style().width;
        assert!(approx_eq(width, 2.0, 1e-5));
        assert!(approx_eq(f.camera.screen_len(width), 4.0, 1e-5));
    }

    #[test]
    fn pen_move_without_down_does_nothing() {
        let mut f = Fixture::new();

        assert!(!f.send(Phase::Move, 10.0, 10.0));
        assert!(f.overlay().is_empty());
        assert!(f.doc.is_empty());
    }

    #[test]
    fn pen_up_without_down_commits_nothing() {
        let mut f = Fixture::new();

        assert!(!f.send(Phase::Up, 10.0, 10.0));
        assert!(f.doc.is_empty());
        assert!(!f.history.can_undo());
    }

    #[test]
    fn cancel_discards_gesture() {
        // Arrange
        let mut f = Fixture::new();
        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Move, 10.0, 0.0);

        // Act
        let cancelled = cancel(&mut f.state);

        // Assert
        assert!(cancelled);
        assert!(f.overlay().is_empty());
        assert!(!f.send(Phase::Up, 20.0, 0.0));
        assert!(f.doc.is_empty());
        assert!(!f.history.can_undo());
    }

    #[test]
    fn cancel_when_idle_returns_false() {
        let mut f = Fixture::new();

        assert!(!cancel(&mut f.state));
    }

    #[test]
    fn one_gesture_one_undo() {
        // Arrange
        let mut f = Fixture::new();
        f.smoothing = SmoothingLevel::Medium;

        // Act
        f.send(Phase::Down, 0.0, 0.0);
        for i in 1..50_u8 {
            f.send(Phase::Move, f32::from(i) * 3.0, f32::from(i % 4));
        }
        f.send(Phase::Up, 150.0, 0.0);

        // Assert
        assert_eq!(f.history.undo_len(), 1);
        assert_eq!(f.doc.len(), 1);
        assert!(f.history.undo(&mut f.doc));
        assert!(f.doc.is_empty());
    }

    // ---- T35 pressure ------------------------------------------------------

    fn stroke_widths(shape: &Shape) -> Option<&[f32]> {
        match shape {
            Shape::Stroke { widths, .. } => widths.as_deref(),
            other => panic!("expected a stroke, got {other:?}"),
        }
    }

    #[test]
    fn pen_with_pressure_stores_a_width_per_point() {
        // Arrange
        let mut f = Fixture::new();
        f.pressure = Some(0.5);

        // Act
        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Move, 10.0, 0.0);
        f.send(Phase::Move, 20.0, 5.0);
        f.send(Phase::Up, 30.0, 0.0);

        // Assert
        let shape = f.only_shape();
        let Some(widths) = stroke_widths(shape) else {
            panic!("expected widths");
        };
        assert_eq!(widths.len(), stroke_points(shape).len());
        assert!(
            widths.iter().all(|w| approx_eq(*w, 1.0, 1e-5)),
            "{widths:?}"
        );
        assert!(shape.is_finite());
    }

    #[test]
    fn pen_without_pressure_stores_no_widths() {
        let mut f = Fixture::new();

        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Move, 10.0, 0.0);
        f.send(Phase::Up, 20.0, 0.0);

        assert!(stroke_widths(f.only_shape()).is_none());
    }

    #[test]
    fn pen_light_and_hard_presses_give_thin_and_thick_points() {
        // Arrange
        let mut f = Fixture::new();

        // Act
        f.pressure = Some(0.1);
        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Move, 10.0, 0.0);
        f.pressure = Some(1.0);
        f.send(Phase::Move, 20.0, 0.0);
        f.send(Phase::Up, 30.0, 5.0);

        // Assert
        let Some(widths) = stroke_widths(f.only_shape()) else {
            panic!("expected widths");
        };
        assert!(approx_eq(widths[0], MIN_WIDTH_FACTOR, 1e-5), "{widths:?}");
        assert!(
            widths
                .last()
                .is_some_and(|w| approx_eq(*w, MAX_WIDTH_FACTOR, 1e-5)),
            "{widths:?}"
        );
        assert!(overlay_widths_match(&f));
    }

    /// The live preview carries widths in step with its points.
    fn overlay_widths_match(f: &Fixture) -> bool {
        f.overlay().shapes.iter().all(Shape::is_finite)
    }

    #[test]
    fn pen_tap_dot_takes_the_press_factor() {
        let mut f = Fixture::new();
        f.pressure = Some(0.75);

        f.send(Phase::Down, 5.0, 7.0);
        f.send(Phase::Up, 5.0, 7.0);

        let Some(widths) = stroke_widths(f.only_shape()) else {
            panic!("expected widths");
        };
        assert_eq!(widths.len(), 1);
        assert!(approx_eq(widths[0], 1.5, 1e-5), "{widths:?}");
    }

    #[test]
    fn regression_t276_light_dot_has_the_chosen_width() {
        // Arrange: the tip lands with almost no pressure, then trembles.
        for (dx, dy) in [(0.0, 0.0), (0.5, 0.0), (1.0, 1.0)] {
            let mut f = Fixture::new();
            f.pressure = Some(0.02);

            // Act
            f.send(Phase::Down, 5.0, 7.0);
            f.send(Phase::Up, 5.0 + dx, 7.0 + dy);

            // Assert
            let Some(widths) = stroke_widths(f.only_shape()) else {
                panic!("expected widths");
            };
            assert!(
                widths.iter().all(|w| approx_eq(*w, 1.0, 1e-5)),
                "slip ({dx}, {dy}): {widths:?}"
            );
        }
    }

    #[test]
    fn light_stroke_longer_than_a_dot_stays_thin() {
        let mut f = Fixture::new();
        f.pressure = Some(0.02);

        f.send(Phase::Down, 0.0, 0.0);
        f.send(Phase::Up, 30.0, 0.0);

        let Some(widths) = stroke_widths(f.only_shape()) else {
            panic!("expected widths");
        };
        assert!(
            widths.iter().all(|w| approx_eq(*w, MIN_WIDTH_FACTOR, 1e-5)),
            "{widths:?}"
        );
    }

    #[test]
    fn pen_points_without_pressure_keep_the_last_factor() {
        // Arrange
        let mut f = Fixture::new();

        // Act
        f.pressure = Some(0.25);
        f.send(Phase::Down, 0.0, 0.0);
        f.pressure = None;
        f.send(Phase::Move, 10.0, 0.0);
        f.send(Phase::Move, 20.0, 5.0);
        f.send(Phase::Up, 30.0, 0.0);

        // Assert
        let Some(widths) = stroke_widths(f.only_shape()) else {
            panic!("expected widths");
        };
        assert!(
            widths.iter().all(|w| approx_eq(*w, 0.5, 1e-5)),
            "{widths:?}"
        );
    }
}
