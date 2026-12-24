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
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Segments of the arc of one rounded corner.
const CORNER_SEGMENTS: usize = 5;
/// Segments around a full circle primitive.
const CIRCLE_SEGMENTS: usize = 24;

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
    /// Crop an image.
    Crop,
    /// Dark paper for an image.
    DarkPaper,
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
    /// Export button: an arrow up out of a tray.
    Export,
    /// The name button of the dock without its name (T248).
    Drawing,
    /// All drawings (T248).
    Drawings,
    /// Rename the drawing (T248).
    Rename,
    /// Settings (T248).
    Settings,
    /// The command list (T248).
    Commands,
    /// Clear the active page (T248).
    ClearPage,
    /// The pages of a PDF (T254).
    Pdf,
    /// A photo (T259).
    Photo,
    /// The camera (T259).
    Camera,
    /// An image file (T259).
    ImageFile,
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
        Self::Crop,
        Self::DarkPaper,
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
        Self::Export,
        Self::Drawing,
        Self::Drawings,
        Self::Rename,
        Self::Settings,
        Self::Commands,
        Self::ClearPage,
        Self::Pdf,
        Self::Photo,
        Self::Camera,
        Self::ImageFile,
    ];

    /// Maps an editor [`Tool`] to its corresponding vector [`Icon`].
    #[must_use]
    pub fn from_tool(tool: Tool) -> Self {
        match tool {
            Tool::Pen => Self::Pen,
            Tool::Eraser => Self::Eraser,
            Tool::Line => Self::Line,
            Tool::Arrow => Self::Arrow,
            Tool::Rect => Self::Rect,
            Tool::Ellipse => Self::Ellipse,
            Tool::Grid => Self::Grid,
            Tool::Text => Self::Text,
            Tool::Select => Self::Select,
            Tool::Bucket => Self::Bucket,
            Tool::Hand => Self::Hand,
        }
    }
}

/// Triangles filling a circle centred at `center` with `radius`.
/// Returns empty when `center` is non-finite or `radius` is non-finite or `<= 0`.
#[must_use]
pub fn circle_fill(center: Vec2, radius: f32) -> Vec<Triangle> {
    if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(CIRCLE_SEGMENTS);
    let mut prev = center + Vec2::new(radius, 0.0);
    for i in 1..=CIRCLE_SEGMENTS {
        let angle = TAU * i as f32 / CIRCLE_SEGMENTS as f32;
        let next = center + Vec2::new(radius * angle.cos(), radius * angle.sin());
        out.push([center, prev, next]);
        prev = next;
    }
    out
}

/// Triangles for a circular ring centred at `center` with outer `radius` and
/// stroke thickness `width` extending inward. Returns empty for degenerate or
/// non-finite inputs.
#[must_use]
pub fn circle_ring(center: Vec2, radius: f32, width: f32) -> Vec<Triangle> {
    if !center.is_finite()
        || !radius.is_finite()
        || radius <= 0.0
        || !width.is_finite()
        || width <= 0.0
    {
        return Vec::new();
    }
    let inner = (radius - width).max(0.0);
    if inner <= 1e-4 {
        return circle_fill(center, radius);
    }
    let mut out = Vec::with_capacity(CIRCLE_SEGMENTS * 2);
    let mut prev_out = center + Vec2::new(radius, 0.0);
    let mut prev_in = center + Vec2::new(inner, 0.0);
    for i in 1..=CIRCLE_SEGMENTS {
        let angle = TAU * i as f32 / CIRCLE_SEGMENTS as f32;
        let dir = Vec2::new(angle.cos(), angle.sin());
        let next_out = center + dir * radius;
        let next_in = center + dir * inner;
        out.push([prev_out, next_out, next_in]);
        out.push([prev_out, next_in, prev_in]);
        prev_out = next_out;
        prev_in = next_in;
    }
    out
}

/// Triangles for a single stroked line segment between `a` and `b` with
/// thickness `width`. Returns empty for degenerate or non-finite inputs.
#[must_use]
pub fn stroke_segment(a: Vec2, b: Vec2, width: f32) -> Vec<Triangle> {
    if !a.is_finite() || !b.is_finite() || !width.is_finite() || width <= 0.0 {
        return Vec::new();
    }
    let delta = b - a;
    let len = delta.x.hypot(delta.y);
    if !len.is_finite() || len <= 1e-5 {
        return Vec::new();
    }
    let half = width * 0.5;
    let normal = Vec2::new(-delta.y / len * half, delta.x / len * half);
    let a0 = a + normal;
    let b0 = b + normal;
    let b1 = b - normal;
    let a1 = a - normal;
    vec![[a0, b0, b1], [a0, b1, a1]]
}

/// Adds an outer bevel join triangle at vertex `b` between segments `a -> b`
/// and `b -> c` so polyline bends stay crisp without gaps or overdraw.
fn push_bevel_join(out: &mut Vec<Triangle>, a: Vec2, b: Vec2, c: Vec2, width: f32) {
    let d0 = b - a;
    let d1 = c - b;
    let l0 = d0.x.hypot(d0.y);
    let l1 = d1.x.hypot(d1.y);
    if l0 <= 1e-5 || l1 <= 1e-5 {
        return;
    }
    let u0 = Vec2::new(d0.x / l0, d0.y / l0);
    let u1 = Vec2::new(d1.x / l1, d1.y / l1);
    let cross = u0.x * u1.y - u0.y * u1.x;
    if cross.abs() <= 1e-3 {
        return;
    }
    let half = width * 0.5;
    let sign = if cross > 0.0 { -1.0 } else { 1.0 };
    let n0 = Vec2::new(-u0.y, u0.x) * (sign * half);
    let n1 = Vec2::new(-u1.y, u1.x) * (sign * half);
    out.push([b, b + n0, b + n1]);
}

/// Triangles for a stroked polyline across `points` with thickness `width`,
/// optionally closing the loop from the last point back to the first.
/// Returns empty when fewer than two points or any input is non-finite.
#[must_use]
pub fn stroke_polyline(points: &[Vec2], width: f32, closed: bool) -> Vec<Triangle> {
    if points.len() < 2
        || !width.is_finite()
        || width <= 0.0
        || points.iter().any(|p| !p.is_finite())
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for pair in points.windows(2) {
        out.extend(stroke_segment(pair[0], pair[1], width));
    }
    if closed {
        out.extend(stroke_segment(points[points.len() - 1], points[0], width));
    }
    for triple in points.windows(3) {
        push_bevel_join(&mut out, triple[0], triple[1], triple[2], width);
    }
    if closed && points.len() >= 3 {
        let last = points.len() - 1;
        push_bevel_join(&mut out, points[last - 1], points[last], points[0], width);
        push_bevel_join(&mut out, points[last], points[0], points[1], width);
    }
    out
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
    if !center.is_finite()
        || !radius.is_finite()
        || radius <= 0.0
        || !start_angle.is_finite()
        || !sweep.is_finite()
        || sweep.abs() <= 1e-4
        || !width.is_finite()
        || width <= 0.0
    {
        return Vec::new();
    }
    let clamped_sweep = sweep.clamp(-TAU, TAU);
    let half = width * 0.5;
    let r_out = radius + half;
    let r_in = (radius - half).max(0.0);
    let segments = ((clamped_sweep.abs() / (PI / 12.0)).ceil() as usize).clamp(4, 32);
    let mut out = Vec::with_capacity(segments * 2);
    let mut prev_dir = Vec2::new(start_angle.cos(), start_angle.sin());
    for i in 1..=segments {
        let angle = start_angle + clamped_sweep * (i as f32 / segments as f32);
        let next_dir = Vec2::new(angle.cos(), angle.sin());
        let p0 = center + prev_dir * r_out;
        let p1 = center + next_dir * r_out;
        let p2 = center + next_dir * r_in;
        let p3 = center + prev_dir * r_in;
        out.push([p0, p1, p2]);
        out.push([p0, p2, p3]);
        prev_dir = next_dir;
    }
    out
}

/// Normalized `24 x 24` design-space canvas fitted strictly inside `bounds`
/// with a `stroke_width * 0.5` inset so stroked geometry never escapes `bounds`.
#[derive(Clone, Copy)]
struct IconCanvas {
    origin: Vec2,
    scale: f32,
    sw: f32,
}

impl IconCanvas {
    fn new(bounds: Aabb, stroke_width: f32) -> Self {
        let side = bounds.width().min(bounds.height());
        let sw = stroke_width.min(side * 0.22);
        let usable = (side - sw).max(side * 0.5);
        let origin = bounds.center() - Vec2::new(usable * 0.5, usable * 0.5);
        Self {
            origin,
            scale: usable / 24.0,
            sw,
        }
    }

    fn pt(self, x: f32, y: f32) -> Vec2 {
        Vec2::new(
            self.origin.x + x * self.scale,
            self.origin.y + y * self.scale,
        )
    }

    fn len(self, v: f32) -> f32 {
        v * self.scale
    }

    fn seg(self, out: &mut Vec<Triangle>, a: (f32, f32), b: (f32, f32)) {
        out.extend(stroke_segment(
            self.pt(a.0, a.1),
            self.pt(b.0, b.1),
            self.sw,
        ));
    }

    fn poly(self, out: &mut Vec<Triangle>, pts: &[(f32, f32)], closed: bool) {
        let mapped: Vec<Vec2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        out.extend(stroke_polyline(&mapped, self.sw, closed));
    }

    fn rect_ring(self, out: &mut Vec<Triangle>, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
        let rect = Aabb::from_corners(self.pt(x0, y0), self.pt(x1, y1));
        out.extend(rounded_ring(rect, self.len(r), self.sw));
    }

    fn rect_fill(self, out: &mut Vec<Triangle>, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
        let rect = Aabb::from_corners(self.pt(x0, y0), self.pt(x1, y1));
        out.extend(rounded_fill(rect, self.len(r)));
    }

    fn dot(self, out: &mut Vec<Triangle>, cx: f32, cy: f32, r: f32) {
        out.extend(circle_fill(self.pt(cx, cy), self.len(r)));
    }

    fn ring(self, out: &mut Vec<Triangle>, cx: f32, cy: f32, r: f32) {
        out.extend(circle_ring(self.pt(cx, cy), self.len(r), self.sw));
    }

    fn arc(self, out: &mut Vec<Triangle>, cx: f32, cy: f32, r: f32, start: f32, sweep: f32) {
        out.extend(arc_stroke(
            self.pt(cx, cy),
            self.len(r),
            start,
            sweep,
            self.sw,
        ));
    }

    fn tri(self, out: &mut Vec<Triangle>, a: (f32, f32), b: (f32, f32), c: (f32, f32)) {
        out.push([self.pt(a.0, a.1), self.pt(b.0, b.1), self.pt(c.0, c.1)]);
    }
}

/// Draws the diagonal pencil icon.
fn build_pen(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.poly(
        out,
        &[
            (3.5, 20.5),
            (5.5, 14.5),
            (16.0, 4.0),
            (20.0, 8.0),
            (9.5, 18.5),
        ],
        true,
    );
    c.seg(out, (13.5, 6.5), (17.5, 10.5));
}

/// Draws the angled eraser block icon.
fn build_eraser(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.poly(
        out,
        &[
            (3.5, 15.0),
            (12.5, 5.0),
            (20.0, 11.5),
            (12.5, 19.5),
            (7.0, 19.5),
        ],
        true,
    );
    c.seg(out, (8.5, 9.5), (15.5, 16.0));
    c.seg(out, (12.5, 19.5), (20.5, 19.5));
}

/// Draws the straight line with endpoints icon.
fn build_line(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.seg(out, (4.5, 19.5), (19.5, 4.5));
    c.dot(out, 4.5, 19.5, 2.0);
    c.dot(out, 19.5, 4.5, 2.0);
}

/// Draws the diagonal arrow icon.
fn build_arrow(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.seg(out, (4.5, 19.5), (18.5, 5.5));
    c.poly(out, &[(11.0, 5.5), (18.5, 5.5), (18.5, 13.0)], false);
}

/// Draws the oval ellipse outline icon.
fn build_ellipse(c: IconCanvas, out: &mut Vec<Triangle>) {
    let pts: Vec<(f32, f32)> = (0..CIRCLE_SEGMENTS)
        .map(|i| {
            let a = TAU * i as f32 / CIRCLE_SEGMENTS as f32;
            (12.0 + 9.0 * a.cos(), 12.0 + 6.5 * a.sin())
        })
        .collect();
    c.poly(out, &pts, true);
}

/// Draws the 3x3 grid icon.
fn build_grid(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 3.0, 3.0, 21.0, 21.0, 2.0);
    c.seg(out, (9.0, 3.5), (9.0, 20.5));
    c.seg(out, (15.0, 3.5), (15.0, 20.5));
    c.seg(out, (3.5, 9.0), (20.5, 9.0));
    c.seg(out, (3.5, 15.0), (20.5, 15.0));
}

/// Draws the serif `T` text tool icon.
fn build_text(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.seg(out, (4.5, 5.0), (19.5, 5.0));
    c.seg(out, (4.5, 5.0), (4.5, 8.0));
    c.seg(out, (19.5, 5.0), (19.5, 8.0));
    c.seg(out, (12.0, 5.0), (12.0, 19.0));
    c.seg(out, (8.0, 19.0), (16.0, 19.0));
}

/// Draws the selection pointer arrow icon.
fn build_select(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.poly(
        out,
        &[
            (6.0, 3.5),
            (6.0, 18.5),
            (10.0, 14.5),
            (13.5, 20.5),
            (16.0, 19.0),
            (12.5, 13.0),
            (18.5, 12.5),
        ],
        true,
    );
}

/// Draws the paint bucket and droplet icon.
fn build_bucket(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.poly(
        out,
        &[(3.5, 12.0), (11.0, 4.5), (18.5, 12.0), (11.0, 19.5)],
        true,
    );
    c.dot(out, 19.0, 17.5, 2.3);
    c.tri(out, (19.0, 13.0), (16.8, 17.0), (21.2, 17.0));
}

/// Draws the open hand pan tool icon.
fn build_hand(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 7.0, 11.5, 17.5, 20.5, 3.5);
    c.seg(out, (8.0, 12.0), (8.0, 6.0));
    c.seg(out, (11.0, 11.5), (11.0, 4.0));
    c.seg(out, (14.0, 11.5), (14.0, 5.0));
    c.seg(out, (17.0, 12.5), (17.0, 7.5));
    c.seg(out, (7.0, 16.5), (4.0, 12.5));
}

/// Draws the grouped shapes square + circle + corner caret icon.
fn build_shapes(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 3.0, 3.0, 13.0, 13.0, 1.8);
    c.ring(out, 15.0, 15.0, 5.5);
    c.tri(out, (18.5, 21.5), (21.5, 21.5), (21.5, 18.5));
}

/// Draws the three-row style sliders icon.
fn build_style(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.seg(out, (3.0, 6.0), (21.0, 6.0));
    c.seg(out, (3.0, 12.0), (21.0, 12.0));
    c.seg(out, (3.0, 18.0), (21.0, 18.0));
    c.dot(out, 8.5, 6.0, 2.4);
    c.dot(out, 15.5, 12.0, 2.4);
    c.dot(out, 10.5, 18.0, 2.4);
}

/// Draws a curved Undo (`redo = false`) or Redo (`redo = true`) arrow.
fn build_history_arrow(c: IconCanvas, out: &mut Vec<Triangle>, redo: bool) {
    if redo {
        c.seg(out, (18.5, 9.5), (10.5, 9.5));
        c.arc(out, 10.5, 14.5, 5.0, -FRAC_PI_2, -PI);
        c.seg(out, (14.5, 19.5), (10.5, 19.5));
        c.poly(out, &[(14.5, 5.5), (19.0, 9.5), (14.5, 13.5)], false);
    } else {
        c.seg(out, (5.5, 9.5), (13.5, 9.5));
        c.arc(out, 13.5, 14.5, 5.0, -FRAC_PI_2, PI);
        c.seg(out, (9.5, 19.5), (13.5, 19.5));
        c.poly(out, &[(9.5, 5.5), (5.0, 9.5), (9.5, 13.5)], false);
    }
}

/// Draws a grid of dots (`xs × ys`) with radius `r`.
fn build_dot_matrix(c: IconCanvas, out: &mut Vec<Triangle>, xs: &[f32], ys: &[f32], r: f32) {
    for &x in xs {
        for &y in ys {
            c.dot(out, x, y, r);
        }
    }
}

/// Draws Copy (`with_plus = false`) or Duplicate (`with_plus = true`).
fn build_copy_sheets(c: IconCanvas, out: &mut Vec<Triangle>, with_plus: bool) {
    c.poly(out, &[(4.0, 15.5), (4.0, 4.0), (15.5, 4.0)], false);
    c.rect_ring(out, 8.5, 8.5, 20.5, 20.5, 1.8);
    if with_plus {
        c.seg(out, (11.8, 14.5), (17.2, 14.5));
        c.seg(out, (14.5, 11.8), (14.5, 17.2));
    }
}

/// Draws the scissors cut icon.
fn build_cut(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.ring(out, 6.5, 7.0, 2.8);
    c.ring(out, 6.5, 17.0, 2.8);
    c.seg(out, (8.8, 8.5), (20.0, 17.5));
    c.seg(out, (8.8, 15.5), (20.0, 6.5));
}

/// Draws the closed or open padlock icon.
fn build_padlock(c: IconCanvas, out: &mut Vec<Triangle>, locked: bool) {
    c.rect_ring(out, 5.0, 11.0, 19.0, 20.5, 2.0);
    c.seg(out, (8.0, 11.0), (8.0, 8.0));
    if locked {
        c.seg(out, (16.0, 11.0), (16.0, 8.0));
        c.arc(out, 12.0, 8.0, 4.0, PI, PI);
    } else {
        c.arc(out, 12.0, 8.0, 4.0, PI, PI * 0.65);
    }
    c.dot(out, 12.0, 15.8, 1.5);
}

/// Draws the crop icon: two crossed corners.
fn build_crop(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.poly(out, &[(7.0, 3.0), (7.0, 17.0), (21.0, 17.0)], false);
    c.poly(out, &[(3.0, 7.0), (17.0, 7.0), (17.0, 21.0)], false);
}

/// Draws the dark paper icon: a sheet with a filled moon.
fn build_dark_paper(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 4.0, 4.0, 20.0, 20.0, 3.0);
    c.dot(out, 12.0, 12.0, 4.0);
}

/// Draws the trash-can delete icon.
fn build_delete(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.seg(out, (4.0, 6.5), (20.0, 6.5));
    c.poly(
        out,
        &[(9.0, 6.5), (9.0, 3.8), (15.0, 3.8), (15.0, 6.5)],
        false,
    );
    c.poly(
        out,
        &[(6.0, 6.5), (7.5, 20.5), (16.5, 20.5), (18.0, 6.5)],
        false,
    );
    c.seg(out, (10.0, 10.0), (10.5, 17.0));
    c.seg(out, (14.0, 10.0), (13.5, 17.0));
}

/// Draws the clipboard paste icon.
fn build_paste(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 5.0, 5.5, 19.0, 20.5, 2.0);
    c.rect_fill(out, 8.5, 3.2, 15.5, 6.8, 1.2);
    c.seg(out, (8.5, 12.0), (15.5, 12.0));
    c.seg(out, (8.5, 16.0), (13.5, 16.0));
}

/// Draws four corner brackets around an inset centre square.
fn build_corner_brackets(c: IconCanvas, out: &mut Vec<Triangle>, inset_sq: f32) {
    c.poly(out, &[(3.5, 8.5), (3.5, 3.5), (8.5, 3.5)], false);
    c.poly(out, &[(15.5, 3.5), (20.5, 3.5), (20.5, 8.5)], false);
    c.poly(out, &[(20.5, 15.5), (20.5, 20.5), (15.5, 20.5)], false);
    c.poly(out, &[(8.5, 20.5), (3.5, 20.5), (3.5, 15.5)], false);
    let lo = 12.0 - inset_sq * 0.5;
    let hi = 12.0 + inset_sq * 0.5;
    c.rect_fill(out, lo, lo, hi, hi, 1.2);
}

/// Draws a z-order arrow (`up` = raise/to-top, `extreme` adds end stop bar).
fn build_zorder(c: IconCanvas, out: &mut Vec<Triangle>, up: bool, extreme: bool) {
    match (up, extreme) {
        (true, false) => {
            c.seg(out, (12.0, 19.0), (12.0, 5.0));
            c.poly(out, &[(7.0, 10.0), (12.0, 5.0), (17.0, 10.0)], false);
        }
        (false, false) => {
            c.seg(out, (12.0, 5.0), (12.0, 19.0));
            c.poly(out, &[(7.0, 14.0), (12.0, 19.0), (17.0, 14.0)], false);
        }
        (true, true) => {
            c.seg(out, (5.0, 4.2), (19.0, 4.2));
            c.seg(out, (12.0, 20.0), (12.0, 8.0));
            c.poly(out, &[(7.0, 13.0), (12.0, 8.0), (17.0, 13.0)], false);
        }
        (false, true) => {
            c.seg(out, (5.0, 19.8), (19.0, 19.8));
            c.seg(out, (12.0, 4.0), (12.0, 16.0));
            c.poly(out, &[(7.0, 11.0), (12.0, 16.0), (17.0, 11.0)], false);
        }
    }
}

/// Draws horizontal alignment (`right = false` for left, `true` for right).
fn build_align_horizontal(c: IconCanvas, out: &mut Vec<Triangle>, right: bool) {
    if right {
        c.seg(out, (20.0, 3.5), (20.0, 20.5));
        c.rect_fill(out, 4.5, 6.0, 16.5, 10.0, 1.0);
        c.rect_fill(out, 9.0, 14.0, 16.5, 18.0, 1.0);
    } else {
        c.seg(out, (4.0, 3.5), (4.0, 20.5));
        c.rect_fill(out, 7.5, 6.0, 19.5, 10.0, 1.0);
        c.rect_fill(out, 7.5, 14.0, 15.0, 18.0, 1.0);
    }
}

/// Draws vertical alignment (`bottom = false` for top, `true` for bottom).
fn build_align_vertical(c: IconCanvas, out: &mut Vec<Triangle>, bottom: bool) {
    if bottom {
        c.seg(out, (3.5, 20.0), (20.5, 20.0));
        c.rect_fill(out, 6.0, 4.5, 10.0, 16.5, 1.0);
        c.rect_fill(out, 14.0, 9.0, 18.0, 16.5, 1.0);
    } else {
        c.seg(out, (3.5, 4.0), (20.5, 4.0));
        c.rect_fill(out, 6.0, 7.5, 10.0, 19.5, 1.0);
        c.rect_fill(out, 14.0, 7.5, 18.0, 15.0, 1.0);
    }
}

/// Draws horizontal or vertical distribute guides.
fn build_distribute(c: IconCanvas, out: &mut Vec<Triangle>, vertical: bool) {
    if vertical {
        c.seg(out, (4.0, 4.0), (20.0, 4.0));
        c.seg(out, (4.0, 20.0), (20.0, 20.0));
        c.rect_fill(out, 6.0, 9.8, 18.0, 14.2, 1.2);
    } else {
        c.seg(out, (4.0, 4.0), (4.0, 20.0));
        c.seg(out, (20.0, 4.0), (20.0, 20.0));
        c.rect_fill(out, 9.8, 6.0, 14.2, 18.0, 1.2);
    }
}

/// Draws the U-magnet smart-snap icon.
fn build_smart_snap(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.seg(out, (6.0, 4.5), (6.0, 13.0));
    c.seg(out, (18.0, 4.5), (18.0, 13.0));
    c.arc(out, 12.0, 13.0, 6.0, 0.0, PI);
    c.seg(out, (4.2, 8.0), (7.8, 8.0));
    c.seg(out, (16.2, 8.0), (19.8, 8.0));
}

/// Draws the `#` numbering icon.
fn build_numbering(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.seg(out, (9.5, 4.0), (8.0, 20.0));
    c.seg(out, (16.0, 4.0), (14.5, 20.0));
    c.seg(out, (4.0, 9.0), (20.0, 9.0));
    c.seg(out, (4.0, 15.0), (20.0, 15.0));
}

/// Draws the circular reset-view arrow icon.
fn build_reset_view(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.arc(out, 12.0, 12.0, 6.8, -FRAC_PI_2, PI * 1.5);
    c.poly(out, &[(9.0, 3.0), (12.5, 5.2), (9.5, 8.0)], false);
}

/// Draws the crossed-out image background-clear icon.
fn build_clear_background(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 3.0, 5.0, 21.0, 19.0, 2.0);
    c.poly(
        out,
        &[
            (5.0, 17.0),
            (9.5, 11.5),
            (13.5, 15.0),
            (16.5, 12.0),
            (19.0, 17.0),
        ],
        false,
    );
    c.seg(out, (4.0, 4.0), (20.0, 20.0));
}

/// A sheet with a folded corner.
fn build_drawing(c: IconCanvas, out: &mut Vec<Triangle>) {
    let sheet = [
        (6.0, 3.5),
        (14.5, 3.5),
        (18.5, 7.5),
        (18.5, 20.5),
        (6.0, 20.5),
    ];
    c.poly(out, &sheet, true);
    c.poly(out, &[(14.0, 3.5), (14.0, 8.0), (18.5, 8.0)], false);
}

/// Four cards.
fn build_drawings(c: IconCanvas, out: &mut Vec<Triangle>) {
    for (x, y) in [(3.5, 3.5), (13.5, 3.5), (3.5, 13.5), (13.5, 13.5)] {
        c.rect_ring(out, x, y, x + 7.0, y + 7.0, 1.5);
    }
}

/// A pencil over a line.
fn build_rename(c: IconCanvas, out: &mut Vec<Triangle>) {
    let pencil = [
        (5.0, 16.0),
        (5.0, 13.0),
        (15.0, 3.0),
        (18.0, 6.0),
        (8.0, 16.0),
    ];
    c.poly(out, &pencil, true);
    c.seg(out, (4.0, 20.5), (20.0, 20.5));
}

/// Three sliders.
fn build_settings(c: IconCanvas, out: &mut Vec<Triangle>) {
    for (y, x) in [(6.0, 15.0), (12.0, 8.0), (18.0, 13.0)] {
        c.seg(out, (4.0, y), (20.0, y));
        c.ring(out, x, y, 2.2);
    }
}

/// A list with its bullets.
fn build_commands(c: IconCanvas, out: &mut Vec<Triangle>) {
    for y in [6.0, 12.0, 18.0] {
        c.seg(out, (4.0, y), (5.0, y));
        c.seg(out, (9.5, y), (20.0, y));
    }
}

/// A page with a cross.
fn build_clear_page(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 5.0, 3.5, 19.0, 20.5, 2.0);
    c.seg(out, (9.0, 9.0), (15.0, 15.0));
    c.seg(out, (15.0, 9.0), (9.0, 15.0));
}

/// A picture with a sun and two hills.
fn build_photo(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 3.0, 4.0, 21.0, 20.0, 2.0);
    c.dot(out, 8.5, 9.0, 1.8);
    c.poly(out, &[(4.0, 18.0), (9.5, 12.5), (15.0, 20.0)], false);
    c.poly(out, &[(13.0, 17.0), (16.5, 13.5), (21.0, 18.0)], false);
}

/// A camera body, its hump and its lens.
fn build_camera(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.rect_ring(out, 3.0, 7.0, 21.0, 20.0, 2.0);
    c.poly(
        out,
        &[(8.0, 7.0), (9.5, 4.0), (14.5, 4.0), (16.0, 7.0)],
        false,
    );
    c.ring(out, 12.0, 13.5, 3.5);
}

/// A file with a folded corner and a small picture.
fn build_image_file(c: IconCanvas, out: &mut Vec<Triangle>) {
    c.poly(
        out,
        &[
            (14.0, 3.0),
            (5.0, 3.0),
            (5.0, 21.0),
            (19.0, 21.0),
            (19.0, 8.0),
        ],
        true,
    );
    c.poly(out, &[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)], false);
    c.poly(out, &[(7.5, 18.0), (11.0, 13.5), (16.5, 18.0)], false);
    c.dot(out, 14.5, 12.5, 1.4);
}

/// Builds pure screen-space triangles for `icon` fitted strictly inside
/// `bounds` using `stroke_width`. Returns empty for degenerate or non-finite
/// inputs.
#[must_use]
pub fn icon_triangles(icon: Icon, bounds: Aabb, stroke_width: f32) -> Vec<Triangle> {
    if !drawable(bounds) || !stroke_width.is_finite() || stroke_width <= 0.0 {
        return Vec::new();
    }
    let c = IconCanvas::new(bounds, stroke_width);
    let mut out = Vec::new();
    match icon {
        Icon::Pen => build_pen(c, &mut out),
        Icon::Eraser => build_eraser(c, &mut out),
        Icon::Line => build_line(c, &mut out),
        Icon::Arrow => build_arrow(c, &mut out),
        Icon::Rect => c.rect_ring(&mut out, 3.0, 5.0, 21.0, 19.0, 2.0),
        Icon::Ellipse => build_ellipse(c, &mut out),
        Icon::Grid => build_grid(c, &mut out),
        Icon::Text => build_text(c, &mut out),
        Icon::Select => build_select(c, &mut out),
        Icon::Bucket => build_bucket(c, &mut out),
        Icon::Hand => build_hand(c, &mut out),
        Icon::Shapes => build_shapes(c, &mut out),
        Icon::Style => build_style(c, &mut out),
        Icon::Undo => build_history_arrow(c, &mut out, false),
        Icon::Redo => build_history_arrow(c, &mut out, true),
        Icon::Grip => build_dot_matrix(c, &mut out, &[8.5, 15.5], &[6.0, 12.0, 18.0], 1.7),
        Icon::Overflow => build_dot_matrix(c, &mut out, &[5.5, 12.0, 18.5], &[12.0], 2.0),
        Icon::ChevronUp => c.poly(&mut out, &[(5.5, 15.0), (12.0, 8.5), (18.5, 15.0)], false),
        Icon::ChevronDown => c.poly(&mut out, &[(5.5, 9.0), (12.0, 15.5), (18.5, 9.0)], false),
        Icon::ChevronLeft => c.poly(&mut out, &[(15.0, 5.5), (8.5, 12.0), (15.0, 18.5)], false),
        Icon::ChevronRight => c.poly(&mut out, &[(9.0, 5.5), (15.5, 12.0), (9.0, 18.5)], false),
        Icon::Duplicate => build_copy_sheets(c, &mut out, true),
        Icon::Copy => build_copy_sheets(c, &mut out, false),
        Icon::Cut => build_cut(c, &mut out),
        Icon::Lock => build_padlock(c, &mut out, true),
        Icon::Unlock => build_padlock(c, &mut out, false),
        Icon::Crop => build_crop(c, &mut out),
        Icon::DarkPaper => build_dark_paper(c, &mut out),
        Icon::Delete => build_delete(c, &mut out),
        Icon::Paste => build_paste(c, &mut out),
        Icon::SelectAll => build_corner_brackets(c, &mut out, 7.0),
        Icon::Raise => build_zorder(c, &mut out, true, false),
        Icon::Lower => build_zorder(c, &mut out, false, false),
        Icon::ToTop => build_zorder(c, &mut out, true, true),
        Icon::ToBottom => build_zorder(c, &mut out, false, true),
        Icon::AlignLeft => build_align_horizontal(c, &mut out, false),
        Icon::AlignRight => build_align_horizontal(c, &mut out, true),
        Icon::AlignTop => build_align_vertical(c, &mut out, false),
        Icon::AlignBottom => build_align_vertical(c, &mut out, true),
        Icon::DistributeHorizontal => build_distribute(c, &mut out, false),
        Icon::DistributeVertical => build_distribute(c, &mut out, true),
        Icon::Photo => build_photo(c, &mut out),
        Icon::Camera => build_camera(c, &mut out),
        Icon::ImageFile => build_image_file(c, &mut out),
        Icon::Export => {
            c.seg(&mut out, (12.0, 15.0), (12.0, 4.0));
            c.poly(&mut out, &[(7.5, 8.5), (12.0, 4.0), (16.5, 8.5)], false);
            c.poly(
                &mut out,
                &[(5.0, 13.0), (5.0, 19.5), (19.0, 19.5), (19.0, 13.0)],
                false,
            );
        }
        Icon::Minus => c.seg(&mut out, (5.0, 12.0), (19.0, 12.0)),
        Icon::Plus => {
            c.seg(&mut out, (5.0, 12.0), (19.0, 12.0));
            c.seg(&mut out, (12.0, 5.0), (12.0, 19.0));
        }
        Icon::SmartSnap => build_smart_snap(c, &mut out),
        Icon::GridSnap => {
            build_dot_matrix(c, &mut out, &[5.5, 12.0, 18.5], &[5.5, 12.0, 18.5], 1.7);
        }
        Icon::Numbering => build_numbering(c, &mut out),
        Icon::ResetView => build_reset_view(c, &mut out),
        Icon::FitView => build_corner_brackets(c, &mut out, 5.0),
        Icon::Minimap => {
            c.rect_ring(&mut out, 3.0, 5.0, 21.0, 19.0, 2.0);
            c.rect_fill(&mut out, 13.0, 11.5, 18.5, 16.5, 1.0);
        }
        Icon::ClearBackground => build_clear_background(c, &mut out),
        Icon::Drawing => build_drawing(c, &mut out),
        Icon::Drawings => build_drawings(c, &mut out),
        Icon::Rename => build_rename(c, &mut out),
        Icon::Settings => build_settings(c, &mut out),
        Icon::Commands => build_commands(c, &mut out),
        Icon::ClearPage => build_clear_page(c, &mut out),
        Icon::Pdf => {
            c.rect_ring(&mut out, 5.0, 3.0, 19.0, 21.0, 2.0);
            c.seg(&mut out, (8.5, 9.0), (15.5, 9.0));
            c.seg(&mut out, (8.5, 13.0), (15.5, 13.0));
            c.seg(&mut out, (8.5, 17.0), (12.5, 17.0));
        }
    }
    out
}

/// Adds the triangles for `icon` inside `bounds` to `batch`.
pub fn push_icon<S: MeshSink>(
    batch: &mut Batch<S>,
    icon: Icon,
    bounds: Aabb,
    stroke_width: f32,
    color: Color,
) {
    push_all(batch, &icon_triangles(icon, bounds, stroke_width), color);
}

/// Draws `icon` fitted inside `bounds` through `ctx`.
pub fn icon<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    icon: Icon,
    bounds: Aabb,
    stroke_width: f32,
    color: Color,
) {
    let mut batch = Batch::new(CtxSink::new(ctx));
    push_icon(&mut batch, icon, bounds, stroke_width, color);
    batch.finish();
}

/// Adds a filled circle at `center` with `radius` to `batch`.
pub fn push_circle<S: MeshSink>(batch: &mut Batch<S>, center: Vec2, radius: f32, color: Color) {
    push_all(batch, &circle_fill(center, radius), color);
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
    push_all(batch, &circle_ring(center, radius, width), color);
}

/// Draws a filled circle at `center` with `radius` through `ctx`.
pub fn draw_circle<G: Gpu>(ctx: &mut RenderCtx<G>, center: Vec2, radius: f32, color: Color) {
    let mut batch = Batch::new(CtxSink::new(ctx));
    push_circle(&mut batch, center, radius, color);
    batch.finish();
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
    let mut batch = Batch::new(CtxSink::new(ctx));
    push_circle_ring(&mut batch, center, radius, width, color);
    batch.finish();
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
        const NONE: [Triangle; 0] = [];

        // Arrange
        let valid = rect(24.0, 24.0);
        let flat_w = Aabb::from_corners(Vec2::new(10.0, 10.0), Vec2::new(10.0, 30.0));
        let flat_h = Aabb::from_corners(Vec2::new(10.0, 10.0), Vec2::new(30.0, 10.0));
        let nan_box = Aabb::from_corners(Vec2::new(f32::NAN, 10.0), Vec2::new(30.0, 30.0));
        let inf_box = Aabb::from_corners(Vec2::new(10.0, 10.0), Vec2::new(f32::INFINITY, 30.0));

        // Act / Assert
        for &ic in Icon::ALL {
            assert_eq!(icon_triangles(ic, flat_w, 1.8), NONE);
            assert_eq!(icon_triangles(ic, flat_h, 1.8), NONE);
            assert_eq!(icon_triangles(ic, nan_box, 1.8), NONE);
            assert_eq!(icon_triangles(ic, inf_box, 1.8), NONE);
            assert_eq!(icon_triangles(ic, valid, 0.0), NONE);
            assert_eq!(icon_triangles(ic, valid, -1.0), NONE);
            assert_eq!(icon_triangles(ic, valid, f32::NAN), NONE);
            assert_eq!(icon_triangles(ic, valid, f32::INFINITY), NONE);
        }

        assert_eq!(circle_fill(Vec2::new(0.0, 0.0), 0.0), NONE);
        assert_eq!(circle_fill(Vec2::new(0.0, 0.0), -3.0), NONE);
        assert_eq!(circle_fill(Vec2::new(f32::NAN, 0.0), 5.0), NONE);
        assert_eq!(circle_fill(Vec2::new(0.0, 0.0), f32::INFINITY), NONE);

        assert_eq!(circle_ring(Vec2::new(0.0, 0.0), 8.0, 0.0), NONE);
        assert_eq!(circle_ring(Vec2::new(0.0, 0.0), 0.0, 2.0), NONE);
        assert_eq!(circle_ring(Vec2::new(0.0, 0.0), 8.0, f32::NAN), NONE);

        assert_eq!(
            stroke_segment(Vec2::new(5.0, 5.0), Vec2::new(5.0, 5.0), 2.0),
            NONE
        );
        assert_eq!(
            stroke_segment(Vec2::new(f32::NAN, 0.0), Vec2::new(5.0, 5.0), 2.0),
            NONE
        );
        assert_eq!(
            stroke_segment(Vec2::new(0.0, 0.0), Vec2::new(5.0, 5.0), 0.0),
            NONE
        );

        assert_eq!(stroke_polyline(&[], 2.0, false), NONE);
        assert_eq!(stroke_polyline(&[Vec2::new(1.0, 1.0)], 2.0, false), NONE);
        assert_eq!(
            stroke_polyline(&[Vec2::new(0.0, 0.0), Vec2::new(f32::NAN, 1.0)], 2.0, false),
            NONE
        );

        assert_eq!(arc_stroke(Vec2::new(0.0, 0.0), 8.0, 0.0, 0.0, 2.0), NONE);
        assert_eq!(arc_stroke(Vec2::new(0.0, 0.0), 0.0, 0.0, PI, 2.0), NONE);
        assert_eq!(
            arc_stroke(Vec2::new(0.0, 0.0), 8.0, f32::NAN, PI, 2.0),
            NONE
        );
        assert_eq!(arc_stroke(Vec2::new(0.0, 0.0), 8.0, 0.0, PI, -1.0), NONE);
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
