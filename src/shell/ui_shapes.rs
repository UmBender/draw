//! Rounded rectangles and rings for the menus (ADR-T126-1).
//!
//! These are built from triangles that never overlap, so a translucent
//! fill shows no seams where parts meet. The geometry is pure
//! ([`rounded_fill`], [`rounded_ring`]); [`fill`] and [`ring`] draw the
//! triangles through a [`RenderCtx`].

use crate::core::command::Tool;
use crate::core::geom::{Aabb, Vec2};
use crate::shell::render::{Batch, CtxSink, MeshSink};
use crate::shell::render_ctx::RenderCtx;
use draw_gfx::gpu::{Color, Gpu};
use std::f32::consts::FRAC_PI_2;

/// Segments of the arc of one rounded corner.
const CORNER_SEGMENTS: usize = 5;

/// A triangle in screen pixels.
pub type Triangle = [Vec2; 3];

/// The radius to use for `rect`: at most half its shorter side, never
/// negative and never not-a-number.
fn clamp_radius(rect: Aabb, radius: f32) -> f32 {
    let limit = rect.width().min(rect.height()) * 0.5;
    if radius.is_finite() {
        radius.clamp(0.0, limit.max(0.0))
    } else {
        0.0
    }
}

/// Whether `rect` has an area worth drawing.
fn drawable(rect: Aabb) -> bool {
    rect.min.is_finite() && rect.max.is_finite() && rect.width() > 0.0 && rect.height() > 0.0
}

/// The two triangles of the rectangle `min`–`max`.
fn quad(min: Vec2, max: Vec2) -> [Triangle; 2] {
    let (right_top, left_bottom) = (Vec2::new(max.x, min.y), Vec2::new(min.x, max.y));
    [[min, right_top, max], [min, max, left_bottom]]
}

/// The points of the quarter circle of radius `radius` about `centre`,
/// from the angle `start` for a quarter turn.
fn arc(centre: Vec2, radius: f32, start: f32) -> Vec<Vec2> {
    (0..=CORNER_SEGMENTS)
        .map(|i| {
            let angle = start + FRAC_PI_2 * i as f32 / CORNER_SEGMENTS as f32;
            centre + Vec2::new(radius * angle.cos(), radius * angle.sin())
        })
        .collect()
}

/// The corners of `rect` with the angle at which each arc starts:
/// top-left, top-right, bottom-right, bottom-left.
fn corners(rect: Aabb, radius: f32) -> [(Vec2, f32); 4] {
    let (min, max) = (rect.min, rect.max);
    [
        (Vec2::new(min.x + radius, min.y + radius), 2.0 * FRAC_PI_2),
        (Vec2::new(max.x - radius, min.y + radius), 3.0 * FRAC_PI_2),
        (Vec2::new(max.x - radius, max.y - radius), 0.0),
        (Vec2::new(min.x + radius, max.y - radius), FRAC_PI_2),
    ]
}

/// The triangles of `rect` with corners of `radius` (clamped to half the
/// shorter side). Empty for a rectangle without area.
#[must_use]
pub fn rounded_fill(rect: Aabb, radius: f32) -> Vec<Triangle> {
    if !drawable(rect) {
        return Vec::new();
    }
    let r = clamp_radius(rect, radius);
    let (min, max) = (rect.min, rect.max);
    if r <= 0.0 {
        return quad(min, max).to_vec();
    }
    // The full-height middle, then the two side pieces between the arcs.
    let mut out: Vec<Triangle> = Vec::new();
    out.extend(quad(
        Vec2::new(min.x + r, min.y),
        Vec2::new(max.x - r, max.y),
    ));
    out.extend(quad(
        Vec2::new(min.x, min.y + r),
        Vec2::new(min.x + r, max.y - r),
    ));
    out.extend(quad(
        Vec2::new(max.x - r, min.y + r),
        Vec2::new(max.x, max.y - r),
    ));
    for (centre, start) in corners(rect, r) {
        let points = arc(centre, r, start);
        out.extend(points.windows(2).map(|pair| [centre, pair[0], pair[1]]));
    }
    out
}

/// The triangles of the border of `rect`: a ring `width` thick, inside the
/// rectangle, with corners of outer radius `radius`.
#[must_use]
pub fn rounded_ring(rect: Aabb, radius: f32, width: f32) -> Vec<Triangle> {
    if !drawable(rect) || !width.is_finite() || width <= 0.0 {
        return Vec::new();
    }
    let width = width.min(rect.width().min(rect.height()) * 0.5);
    let r = clamp_radius(rect, radius);
    let (min, max) = (rect.min, rect.max);
    let mut out: Vec<Triangle> = Vec::new();
    // Square corners: top and bottom bars across, side bars between them.
    // Rounded corners: every bar stops where the arcs start.
    let across = if r <= 0.0 { 0.0 } else { r };
    let between = if r <= 0.0 { width } else { r };
    out.extend(quad(
        Vec2::new(min.x + across, min.y),
        Vec2::new(max.x - across, min.y + width),
    ));
    out.extend(quad(
        Vec2::new(min.x + across, max.y - width),
        Vec2::new(max.x - across, max.y),
    ));
    out.extend(quad(
        Vec2::new(min.x, min.y + between),
        Vec2::new(min.x + width, max.y - between),
    ));
    out.extend(quad(
        Vec2::new(max.x - width, min.y + between),
        Vec2::new(max.x, max.y - between),
    ));
    if r <= 0.0 {
        return out;
    }
    let inner = (r - width).max(0.0);
    for (centre, start) in corners(rect, r) {
        let outside = arc(centre, r, start);
        let inside = arc(centre, inner, start);
        for i in 0..CORNER_SEGMENTS {
            out.push([outside[i], outside[i + 1], inside[i + 1]]);
            out.push([outside[i], inside[i + 1], inside[i]]);
        }
    }
    out
}

/// Adds `triangles` in `color` to `batch`.
fn push_all<S: MeshSink>(batch: &mut Batch<S>, triangles: &[Triangle], color: Color) {
    for [a, b, c] in triangles {
        batch.triangle(*a, *b, *c, color);
    }
}

/// Adds the fill of `rect` with rounded corners to `batch`.
pub fn push_fill<S: MeshSink>(batch: &mut Batch<S>, rect: Aabb, radius: f32, color: Color) {
    push_all(batch, &rounded_fill(rect, radius), color);
}

/// Adds the `width` px border of `rect` with rounded corners to `batch`.
pub fn push_ring<S: MeshSink>(
    batch: &mut Batch<S>,
    rect: Aabb,
    radius: f32,
    width: f32,
    color: Color,
) {
    push_all(batch, &rounded_ring(rect, radius, width), color);
}

/// Fills the axis-aligned rectangle at (`x`, `y`) of `w` × `h` pixels.
pub fn rect_xywh<G: Gpu>(ctx: &mut RenderCtx<G>, x: f32, y: f32, w: f32, h: f32, color: Color) {
    let mut batch = Batch::new(CtxSink::new(ctx));
    batch.rect(
        Aabb::from_corners(Vec2::new(x, y), Vec2::new(x + w, y + h)),
        color,
    );
    batch.finish();
}

/// Fills `rect` with rounded corners.
pub fn fill<G: Gpu>(ctx: &mut RenderCtx<G>, rect: Aabb, radius: f32, color: Color) {
    let mut batch = Batch::new(CtxSink::new(ctx));
    push_fill(&mut batch, rect, radius, color);
    batch.finish();
}

/// Draws the `width` px border of `rect` with rounded corners.
pub fn ring<G: Gpu>(ctx: &mut RenderCtx<G>, rect: Aabb, radius: f32, width: f32, color: Color) {
    let mut batch = Batch::new(CtxSink::new(ctx));
    push_ring(&mut batch, rect, radius, width, color);
    batch.finish();
}

/// Crisp vector icons built from pure triangle geometry (zero external icon/SVG
/// dependencies, ADR-0014).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// Freehand pen tool.
    Pen,
    /// Eraser tool.
    Eraser,
    /// Straight line tool.
    Line,
    /// Arrow tool.
    Arrow,
    /// Rectangle tool.
    Rect,
    /// Ellipse tool.
    Ellipse,
    /// Grid tool.
    Grid,
    /// Text tool.
    Text,
    /// Selection pointer tool.
    Select,
    /// Flood-fill bucket tool.
    Bucket,
    /// Hand pan tool.
    Hand,
    /// Grouped shapes popover button.
    Shapes,
    /// Style / stroke-sliders popover button.
    Style,
    /// Curved undo arrow.
    Undo,
    /// Curved redo arrow.
    Redo,
    /// Drag-handle grip dots.
    Grip,
    /// Horizontal ellipsis overflow menu (`...`).
    Overflow,
    /// Upward chevron.
    ChevronUp,
    /// Downward chevron.
    ChevronDown,
    /// Leftward chevron.
    ChevronLeft,
    /// Rightward chevron.
    ChevronRight,
    /// Duplicate selection action.
    Duplicate,
    /// Copy to clipboard action.
    Copy,
    /// Cut selection action.
    Cut,
    /// Lock selection action.
    Lock,
    /// Unlock selection action.
    Unlock,
    /// Delete / trash action.
    Delete,
    /// Paste from clipboard action.
    Paste,
    /// Select-all action.
    SelectAll,
    /// Raise z-order by one step.
    Raise,
    /// Lower z-order by one step.
    Lower,
    /// Bring selection to top of z-order.
    ToTop,
    /// Send selection to bottom of z-order.
    ToBottom,
    /// Align selected shapes to the left edge.
    AlignLeft,
    /// Align selected shapes to the right edge.
    AlignRight,
    /// Align selected shapes to the top edge.
    AlignTop,
    /// Align selected shapes to the bottom edge.
    AlignBottom,
    /// Distribute selected shapes horizontally.
    DistributeHorizontal,
    /// Distribute selected shapes vertically.
    DistributeVertical,
    /// Decrement / minus icon.
    Minus,
    /// Increment / plus icon.
    Plus,
    /// Smart snap / magnet toggle icon.
    SmartSnap,
    /// Grid snap / dot-grid toggle icon.
    GridSnap,
    /// Auto-numbering toggle icon.
    Numbering,
    /// Reset camera zoom to 100%.
    ResetView,
    /// Fit all drawing content inside the viewport.
    FitView,
    /// Minimap overlay toggle icon.
    Minimap,
    /// Clear active page background image icon.
    ClearBackground,
}

impl Icon {
    /// Every [`Icon`] variant in canonical order.
    pub const ALL: &'static [Self] = &[
        Self::Pen,
        Self::Eraser,
        Self::Line,
        Self::Arrow,
        Self::Rect,
        Self::Ellipse,
        Self::Grid,
        Self::Text,
        Self::Select,
        Self::Bucket,
        Self::Hand,
        Self::Shapes,
        Self::Style,
        Self::Undo,
        Self::Redo,
        Self::Grip,
        Self::Overflow,
        Self::ChevronUp,
        Self::ChevronDown,
        Self::ChevronLeft,
        Self::ChevronRight,
        Self::Duplicate,
        Self::Copy,
        Self::Cut,
        Self::Lock,
        Self::Unlock,
        Self::Delete,
        Self::Paste,
        Self::SelectAll,
        Self::Raise,
        Self::Lower,
        Self::ToTop,
        Self::ToBottom,
        Self::AlignLeft,
        Self::AlignRight,
        Self::AlignTop,
        Self::AlignBottom,
        Self::DistributeHorizontal,
        Self::DistributeVertical,
        Self::Minus,
        Self::Plus,
        Self::SmartSnap,
        Self::GridSnap,
        Self::Numbering,
        Self::ResetView,
        Self::FitView,
        Self::Minimap,
        Self::ClearBackground,
    ];

    /// Maps an editor [`Tool`] to its corresponding vector [`Icon`].
    #[must_use]
    pub fn from_tool(tool: Tool) -> Self {
        let _ = tool;
        todo!("T235: map Tool to Icon")
    }
}

/// Triangles filling a circle centred at `center` with `radius`.
/// Returns empty when `center` is non-finite or `radius` is non-finite or `<= 0`.
#[must_use]
pub fn circle_fill(center: Vec2, radius: f32) -> Vec<Triangle> {
    let _ = (center, radius);
    todo!("T235: circle_fill")
}

/// Triangles for a circular ring centred at `center` with outer `radius` and
/// stroke thickness `width` extending inward. Returns empty for degenerate or
/// non-finite inputs.
#[must_use]
pub fn circle_ring(center: Vec2, radius: f32, width: f32) -> Vec<Triangle> {
    let _ = (center, radius, width);
    todo!("T235: circle_ring")
}

/// Triangles for a single stroked line segment between `a` and `b` with
/// thickness `width`. Returns empty for degenerate or non-finite inputs.
#[must_use]
pub fn stroke_segment(a: Vec2, b: Vec2, width: f32) -> Vec<Triangle> {
    let _ = (a, b, width);
    todo!("T235: stroke_segment")
}

/// Triangles for a stroked polyline across `points` with thickness `width`,
/// optionally closing the loop from the last point back to the first.
/// Returns empty when fewer than two points or any input is non-finite.
#[must_use]
pub fn stroke_polyline(points: &[Vec2], width: f32, closed: bool) -> Vec<Triangle> {
    let _ = (points, width, closed);
    todo!("T235: stroke_polyline")
}

/// Triangles for a circular arc centred at `center` with `radius`, starting at
/// `start_angle` radians and sweeping `sweep` radians with thickness `width`.
/// Returns empty for degenerate or non-finite inputs.
#[must_use]
pub fn arc_stroke(
    center: Vec2,
    radius: f32,
    start_angle: f32,
    sweep: f32,
    width: f32,
) -> Vec<Triangle> {
    let _ = (center, radius, start_angle, sweep, width);
    todo!("T235: arc_stroke")
}

/// Builds pure screen-space triangles for `icon` fitted strictly inside
/// `bounds` using `stroke_width`. Returns empty for degenerate or non-finite
/// inputs.
#[must_use]
pub fn icon_triangles(icon: Icon, bounds: Aabb, stroke_width: f32) -> Vec<Triangle> {
    let _ = (icon, bounds, stroke_width);
    todo!("T235: icon_triangles")
}

/// Adds the triangles for `icon` inside `bounds` to `batch`.
pub fn push_icon<S: MeshSink>(
    batch: &mut Batch<S>,
    icon: Icon,
    bounds: Aabb,
    stroke_width: f32,
    color: Color,
) {
    let _ = (batch, icon, bounds, stroke_width, color);
    todo!("T235: push_icon")
}

/// Draws `icon` fitted inside `bounds` through `ctx`.
pub fn icon<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    icon: Icon,
    bounds: Aabb,
    stroke_width: f32,
    color: Color,
) {
    let _ = (ctx, icon, bounds, stroke_width, color);
    todo!("T235: icon")
}

/// Adds a filled circle at `center` with `radius` to `batch`.
pub fn push_circle<S: MeshSink>(batch: &mut Batch<S>, center: Vec2, radius: f32, color: Color) {
    let _ = (batch, center, radius, color);
    todo!("T235: push_circle")
}

/// Adds a circular ring at `center` with outer `radius` and thickness `width`
/// to `batch`.
pub fn push_circle_ring<S: MeshSink>(
    batch: &mut Batch<S>,
    center: Vec2,
    radius: f32,
    width: f32,
    color: Color,
) {
    let _ = (batch, center, radius, width, color);
    todo!("T235: push_circle_ring")
}

/// Draws a filled circle at `center` with `radius` through `ctx`.
pub fn draw_circle<G: Gpu>(ctx: &mut RenderCtx<G>, center: Vec2, radius: f32, color: Color) {
    let _ = (ctx, center, radius, color);
    todo!("T235: draw_circle")
}

/// Draws a circular ring at `center` with outer `radius` and thickness `width`
/// through `ctx`.
pub fn draw_circle_ring<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    center: Vec2,
    radius: f32,
    width: f32,
    color: Color,
) {
    let _ = (ctx, center, radius, width, color);
    todo!("T235: draw_circle_ring")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::approx_eq;
    use proptest::prelude::*;
    use std::f32::consts::PI;

    const EPS: f32 = 1e-2;

    use crate::shell::render::{Batch, MeshSink};
    use draw_gfx::gpu::Vertex;

    /// A sink that counts the triangles sent to it.
    #[derive(Default)]
    struct Counter {
        triangles: usize,
    }

    impl MeshSink for Counter {
        fn draw(&mut self, _vertices: &[Vertex], indices: &[u32], _page: Option<u32>) {
            self.triangles += indices.len() / 3;
        }
    }

    #[test]
    fn push_fill_emits_the_triangles_of_the_fill() {
        // Arrange
        let r = rect(80.0, 40.0);
        let expected = rounded_fill(r, 8.0).len();
        let mut batch = Batch::new(Counter::default());

        // Act
        push_fill(&mut batch, r, 8.0, Color::new(1.0, 0.0, 0.0, 1.0));
        let sink = batch.finish();

        // Assert
        assert!(expected > 0);
        assert_eq!(sink.triangles, expected);
    }

    #[test]
    fn push_ring_emits_the_triangles_of_the_ring() {
        // Arrange
        let r = rect(80.0, 40.0);
        let expected = rounded_ring(r, 8.0, 2.0).len();
        let mut batch = Batch::new(Counter::default());

        // Act
        push_ring(&mut batch, r, 8.0, 2.0, Color::new(0.0, 1.0, 0.0, 1.0));
        let sink = batch.finish();

        // Assert
        assert!(expected > 0);
        assert_eq!(sink.triangles, expected);
    }

    #[test]
    fn toolbar_and_menus_use_no_macroquad_draw_calls() {
        // Arrange: the code of the four files, without their test modules.
        let code = |source: &'static str| source.split("#[cfg(test)]").next().unwrap_or("");
        let files = [
            ("toolbar.rs", code(include_str!("toolbar.rs"))),
            ("sheet.rs", code(include_str!("sheet.rs"))),
            (
                "command_palette.rs",
                code(include_str!("command_palette.rs")),
            ),
            ("ui_shapes.rs", code(include_str!("ui_shapes.rs"))),
        ];
        let forbidden = [
            "draw_rectangle(",
            "draw_triangle(",
            "draw_line(",
            "draw_mesh(",
            "draw_texture_ex(",
        ];

        // Act / Assert
        for (name, source) in files {
            for call in forbidden {
                assert!(!source.contains(call), "{name} uses {call}");
            }
        }
    }

    fn rect(w: f32, h: f32) -> Aabb {
        Aabb::from_corners(Vec2::new(10.0, 20.0), Vec2::new(10.0 + w, 20.0 + h))
    }

    /// The area of a triangle.
    fn area(t: &Triangle) -> f32 {
        let (a, b, c) = (t[0], t[1], t[2]);
        ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() * 0.5
    }

    fn total(triangles: &[Triangle]) -> f32 {
        triangles.iter().map(area).sum()
    }

    /// Whether two triangles share area: a point inside both, found by
    /// sampling the first one's interior.
    fn overlap(first: &Triangle, second: &Triangle) -> bool {
        let inside = |t: &Triangle, point: Vec2| {
            let sign = |p1: Vec2, p2: Vec2, p3: Vec2| {
                (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y)
            };
            let (d1, d2, d3) = (
                sign(point, t[0], t[1]),
                sign(point, t[1], t[2]),
                sign(point, t[2], t[0]),
            );
            let neg = d1 < -1e-3 || d2 < -1e-3 || d3 < -1e-3;
            let pos = d1 > 1e-3 || d2 > 1e-3 || d3 > 1e-3;
            !(neg && pos)
        };
        // Barycentric samples well inside `first`.
        let steps = 6;
        (1..steps).any(|i| {
            (1..steps - i).any(|j| {
                let (across, down) = (i as f32 / steps as f32, j as f32 / steps as f32);
                let point = first[0] * (1.0 - across - down) + first[1] * across + first[2] * down;
                inside(second, point)
            })
        })
    }

    #[test]
    fn rounded_fill_covers_the_rounded_rectangle() {
        // Arrange
        let (w, h, r) = (120.0, 60.0, 10.0);

        // Act
        let triangles = rounded_fill(rect(w, h), r);

        // Assert: the rectangle minus the four corner gaps (the arcs are
        // polygons, so a hair less than the circle).
        let expected = w * h - (4.0 - PI) * r * r;
        assert!(
            (total(&triangles) - expected).abs() < 0.01 * expected,
            "{}",
            total(&triangles)
        );
        let bounds = rect(w, h);
        for t in &triangles {
            for p in t {
                assert!(p.x >= bounds.min.x - EPS && p.x <= bounds.max.x + EPS);
                assert!(p.y >= bounds.min.y - EPS && p.y <= bounds.max.y + EPS);
            }
        }
    }

    #[test]
    fn rounded_fill_never_overlaps_itself() {
        let triangles = rounded_fill(rect(80.0, 40.0), 8.0);
        for (i, a) in triangles.iter().enumerate() {
            for b in &triangles[i + 1..] {
                assert!(!overlap(a, b), "{a:?} / {b:?}");
            }
        }
    }

    #[test]
    fn rounded_ring_covers_the_border() {
        // Arrange
        let (w, h, r, width) = (100.0, 50.0, 8.0, 2.0);

        // Act
        let ring = rounded_ring(rect(w, h), r, width);

        // Assert: the outer rounded area minus the inner one.
        let outer = w * h - (4.0 - PI) * r * r;
        let (iw, ih, ir) = (w - 2.0 * width, h - 2.0 * width, r - width);
        let inner = iw * ih - (4.0 - PI) * ir * ir;
        let expected = outer - inner;
        assert!(
            (total(&ring) - expected).abs() < 0.02 * expected,
            "{}",
            total(&ring)
        );
        for (i, a) in ring.iter().enumerate() {
            for b in &ring[i + 1..] {
                assert!(!overlap(a, b), "{a:?} / {b:?}");
            }
        }
    }

    #[test]
    fn radius_is_clamped_and_zero_is_a_rectangle() {
        // Arrange
        let square = rect(40.0, 20.0);

        // Act / Assert: no radius, a plain rectangle.
        assert!(approx_eq(total(&rounded_fill(square, 0.0)), 800.0, EPS));
        assert!(approx_eq(total(&rounded_fill(square, -5.0)), 800.0, EPS));
        assert!(approx_eq(
            total(&rounded_fill(square, f32::NAN)),
            800.0,
            EPS
        ));
        // A huge radius becomes half the shorter side: a stadium.
        let stadium = rounded_fill(square, 1e6);
        let expected = 800.0 - (4.0 - PI) * 100.0;
        assert!((total(&stadium) - expected).abs() < 0.01 * expected);
        // A zero-radius ring is four plain bars.
        let bars = rounded_ring(square, 0.0, 1.0);
        assert!(approx_eq(total(&bars), 40.0 * 20.0 - 38.0 * 18.0, EPS));
    }

    #[test]
    fn degenerate_rectangles_give_no_triangles() {
        let flat = Aabb::from_corners(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0));
        assert_eq!(rounded_fill(flat, 3.0).len(), 0);
        assert_eq!(rounded_ring(flat, 3.0, 1.0).len(), 0);
        assert_eq!(rounded_ring(rect(10.0, 10.0), 3.0, 0.0).len(), 0);
        assert_eq!(rounded_ring(rect(10.0, 10.0), 3.0, f32::NAN).len(), 0);
        let wild = Aabb::from_corners(Vec2::new(f32::NAN, 0.0), Vec2::new(10.0, 10.0));
        assert_eq!(rounded_fill(wild, 3.0).len(), 0);
    }

    proptest! {
        #[test]
        fn shapes_are_finite_for_any_input(
            w in 0.0_f32..400.0,
            h in 0.0_f32..400.0,
            radius in -10.0_f32..300.0,
            width in -2.0_f32..20.0,
        ) {
            for t in rounded_fill(rect(w, h), radius).iter().chain(&rounded_ring(rect(w, h), radius, width)) {
                prop_assert!(t.iter().all(|p| p.is_finite()));
            }
        }
    }

    #[test]
    fn icon_triangles_cover_every_icon_inside_bounds_with_finite_vertices() {
        use std::collections::HashSet;

        // Arrange
        let bounds = rect(24.0, 24.0);
        let stroke = 1.8;

        // Act / Assert: every icon variant is listed once and renders non-empty,
        // finite triangles inside `bounds`.
        assert!(
            Icon::ALL.len() >= 48,
            "expected at least 48 icons, got {}",
            Icon::ALL.len()
        );
        let unique: HashSet<Icon> = Icon::ALL.iter().copied().collect();
        assert_eq!(unique.len(), Icon::ALL.len(), "duplicate icon in Icon::ALL");

        for &ic in Icon::ALL {
            let tris = icon_triangles(ic, bounds, stroke);
            assert!(!tris.is_empty(), "icon {ic:?} produced no triangles");
            assert!(total(&tris) > 0.0, "icon {ic:?} has zero area");
            for t in &tris {
                for p in t {
                    assert!(p.is_finite(), "icon {ic:?} emitted non-finite vertex {p:?}");
                    assert!(
                        p.x >= bounds.min.x - EPS
                            && p.x <= bounds.max.x + EPS
                            && p.y >= bounds.min.y - EPS
                            && p.y <= bounds.max.y + EPS,
                        "icon {ic:?} vertex {p:?} outside {bounds:?}"
                    );
                }
            }
        }

        // Pure vector primitives also produce non-empty finite geometry.
        let center = Vec2::new(20.0, 20.0);
        let disk = circle_fill(center, 8.0);
        assert!(!disk.is_empty() && total(&disk) > 0.0);
        for t in &disk {
            for p in t {
                assert!(p.is_finite());
                assert!((p.x - center.x).hypot(p.y - center.y) <= 8.0 + EPS);
            }
        }

        let ring = circle_ring(center, 8.0, 2.0);
        assert!(!ring.is_empty() && total(&ring) > 0.0);
        for t in &ring {
            for p in t {
                assert!(p.is_finite());
                assert!((p.x - center.x).hypot(p.y - center.y) <= 8.0 + EPS);
            }
        }

        let seg = stroke_segment(Vec2::new(10.0, 10.0), Vec2::new(30.0, 20.0), 2.0);
        assert!(!seg.is_empty() && seg.iter().flatten().all(|p| p.is_finite()));

        let poly_open = stroke_polyline(
            &[
                Vec2::new(10.0, 10.0),
                Vec2::new(20.0, 10.0),
                Vec2::new(20.0, 20.0),
            ],
            2.0,
            false,
        );
        let poly_closed = stroke_polyline(
            &[
                Vec2::new(10.0, 10.0),
                Vec2::new(20.0, 10.0),
                Vec2::new(20.0, 20.0),
            ],
            2.0,
            true,
        );
        assert!(!poly_open.is_empty() && poly_open.iter().flatten().all(|p| p.is_finite()));
        assert!(!poly_closed.is_empty() && poly_closed.iter().flatten().all(|p| p.is_finite()));

        let arc_tris = arc_stroke(center, 8.0, 0.0, PI, 2.0);
        assert!(!arc_tris.is_empty() && arc_tris.iter().flatten().all(|p| p.is_finite()));
    }

    #[test]
    fn icon_triangles_degenerate_or_non_finite_bounds_returns_empty() {
        // Arrange
        let valid = rect(24.0, 24.0);
        let flat_w = Aabb::from_corners(Vec2::new(10.0, 10.0), Vec2::new(10.0, 30.0));
        let flat_h = Aabb::from_corners(Vec2::new(10.0, 10.0), Vec2::new(30.0, 10.0));
        let nan_box = Aabb::from_corners(Vec2::new(f32::NAN, 10.0), Vec2::new(30.0, 30.0));
        let inf_box = Aabb::from_corners(Vec2::new(10.0, 10.0), Vec2::new(f32::INFINITY, 30.0));

        // Act / Assert
        for &ic in Icon::ALL {
            assert!(icon_triangles(ic, flat_w, 1.8).is_empty());
            assert!(icon_triangles(ic, flat_h, 1.8).is_empty());
            assert!(icon_triangles(ic, nan_box, 1.8).is_empty());
            assert!(icon_triangles(ic, inf_box, 1.8).is_empty());
            assert!(icon_triangles(ic, valid, 0.0).is_empty());
            assert!(icon_triangles(ic, valid, -1.0).is_empty());
            assert!(icon_triangles(ic, valid, f32::NAN).is_empty());
            assert!(icon_triangles(ic, valid, f32::INFINITY).is_empty());
        }

        assert!(circle_fill(Vec2::new(0.0, 0.0), 0.0).is_empty());
        assert!(circle_fill(Vec2::new(0.0, 0.0), -3.0).is_empty());
        assert!(circle_fill(Vec2::new(f32::NAN, 0.0), 5.0).is_empty());
        assert!(circle_fill(Vec2::new(0.0, 0.0), f32::INFINITY).is_empty());

        assert!(circle_ring(Vec2::new(0.0, 0.0), 8.0, 0.0).is_empty());
        assert!(circle_ring(Vec2::new(0.0, 0.0), 0.0, 2.0).is_empty());
        assert!(circle_ring(Vec2::new(0.0, 0.0), 8.0, f32::NAN).is_empty());

        assert!(stroke_segment(Vec2::new(5.0, 5.0), Vec2::new(5.0, 5.0), 2.0).is_empty());
        assert!(stroke_segment(Vec2::new(f32::NAN, 0.0), Vec2::new(5.0, 5.0), 2.0).is_empty());
        assert!(stroke_segment(Vec2::new(0.0, 0.0), Vec2::new(5.0, 5.0), 0.0).is_empty());

        assert!(stroke_polyline(&[], 2.0, false).is_empty());
        assert!(stroke_polyline(&[Vec2::new(1.0, 1.0)], 2.0, false).is_empty());
        assert!(
            stroke_polyline(&[Vec2::new(0.0, 0.0), Vec2::new(f32::NAN, 1.0)], 2.0, false)
                .is_empty()
        );

        assert!(arc_stroke(Vec2::new(0.0, 0.0), 8.0, 0.0, 0.0, 2.0).is_empty());
        assert!(arc_stroke(Vec2::new(0.0, 0.0), 0.0, 0.0, PI, 2.0).is_empty());
        assert!(arc_stroke(Vec2::new(0.0, 0.0), 8.0, f32::NAN, PI, 2.0).is_empty());
        assert!(arc_stroke(Vec2::new(0.0, 0.0), 8.0, 0.0, PI, -1.0).is_empty());
    }

    #[test]
    fn icon_from_tool_maps_every_tool_to_distinct_icon() {
        use crate::core::command::Tool;
        use std::collections::HashSet;

        // Arrange / Act
        let mapped: Vec<Icon> = Tool::ALL.into_iter().map(Icon::from_tool).collect();
        let unique: HashSet<Icon> = mapped.iter().copied().collect();

        // Assert
        assert_eq!(unique.len(), Tool::ALL.len());
        assert_eq!(Icon::from_tool(Tool::Pen), Icon::Pen);
        assert_eq!(Icon::from_tool(Tool::Eraser), Icon::Eraser);
        assert_eq!(Icon::from_tool(Tool::Line), Icon::Line);
        assert_eq!(Icon::from_tool(Tool::Arrow), Icon::Arrow);
        assert_eq!(Icon::from_tool(Tool::Rect), Icon::Rect);
        assert_eq!(Icon::from_tool(Tool::Ellipse), Icon::Ellipse);
        assert_eq!(Icon::from_tool(Tool::Grid), Icon::Grid);
        assert_eq!(Icon::from_tool(Tool::Text), Icon::Text);
        assert_eq!(Icon::from_tool(Tool::Select), Icon::Select);
        assert_eq!(Icon::from_tool(Tool::Bucket), Icon::Bucket);
        assert_eq!(Icon::from_tool(Tool::Hand), Icon::Hand);
        for ic in mapped {
            assert!(Icon::ALL.contains(&ic), "{ic:?} missing from Icon::ALL");
        }
    }

    #[test]
    fn push_icon_emits_triangles_for_every_icon_without_macroquad_calls() {
        // Arrange
        let bounds = rect(24.0, 24.0);
        let stroke = 1.8;
        let color = Color::new(1.0, 1.0, 1.0, 1.0);

        // Act / Assert
        for &ic in Icon::ALL {
            let expected = icon_triangles(ic, bounds, stroke).len();
            let mut batch = Batch::new(Counter::default());
            push_icon(&mut batch, ic, bounds, stroke, color);
            let sink = batch.finish();
            assert!(expected > 0);
            assert_eq!(sink.triangles, expected, "push_icon mismatch for {ic:?}");
        }

        let center = Vec2::new(20.0, 20.0);
        let expected_circle = circle_fill(center, 10.0).len();
        let mut circle_batch = Batch::new(Counter::default());
        push_circle(&mut circle_batch, center, 10.0, color);
        assert_eq!(circle_batch.finish().triangles, expected_circle);

        let expected_ring = circle_ring(center, 10.0, 2.0).len();
        let mut ring_batch = Batch::new(Counter::default());
        push_circle_ring(&mut ring_batch, center, 10.0, 2.0, color);
        assert_eq!(ring_batch.finish().triangles, expected_ring);
    }
}
