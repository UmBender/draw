//! Snapping of dragged points (T17, ADR-T17-1).
//!
//! Smart snap (round shapes, matching sizes, alignment) and grid snap are
//! switched by [`Helpers`] flags, which tools read from
//! [`ToolView::style`] (ADR-T16-3). Alignment guides go to
//! [`Overlay::guides`](crate::core::tools::Overlay::guides).
//!
//! The moving end of a drag goes grid → size → align → round
//! ([`snap_drag`]); the start point goes grid → align ([`snap_point`]).
//! Tolerances are screen pixels converted with the camera. Every function
//! is pure and total: a step whose result would not be finite is skipped.

use crate::core::camera::Camera;
use crate::core::document::Document;
use crate::core::editor::Helpers;
use crate::core::geom::Vec2;
use crate::core::input::Modifiers;
use crate::core::shape::{GRID_MAX_CELLS, Shape, grid_lines};
use crate::core::tools::ToolView;

/// A box drag snaps to round when `min(|w|,|h|) / max(|w|,|h|)` is at least
/// `1 - ROUND_TOLERANCE`.
pub const ROUND_TOLERANCE: f32 = 0.1;

/// How close, in screen pixels, a dragged size must be to a target size.
pub const SIZE_TOLERANCE_PX: f32 = 6.0;

/// How close, in screen pixels, a dragged line must be to a target line.
pub const ALIGN_TOLERANCE_PX: f32 = 6.0;

/// Largest integer multiple of a target size a drag snaps to.
pub const MAX_SIZE_MULTIPLE: u8 = 8;

/// Distance between grid lines in world units.
pub const GRID_STEP: f32 = 20.0;

/// How close, in screen pixels, a dragged point must be to a shape's
/// outline (beyond the stroke offset) to snap onto it (ADR-T20-1).
pub const OUTLINE_TOLERANCE_PX: f32 = 8.0;

/// Size, in screen pixels per axis, of the × marking an outline snap.
pub const OUTLINE_MARK_PX: f32 = 8.0;

/// What a drag spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DragKind {
    /// Two free points: lines and arrows. Only grid and align apply.
    Point,
    /// A box with corners at the two points: rectangles and ellipses.
    Box,
}

/// Which snaps are active for one event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Snaps {
    /// Snap to the world grid.
    pub grid: bool,
    /// Snap sizes, alignment and round shapes.
    pub smart: bool,
}

impl Snaps {
    /// No snapping.
    pub const NONE: Self = Self {
        grid: false,
        smart: false,
    };

    /// The snaps `helpers` switch on: none while `Alt` is held, only grid
    /// snap while `Shift` is held (its constraint must hold exactly).
    #[must_use]
    pub fn new(helpers: Helpers, mods: Modifiers) -> Self {
        Self {
            grid: helpers.grid_snap && !mods.alt,
            smart: helpers.smart_snap && !mods.alt && !mods.shift,
        }
    }
}

/// A line a dragged coordinate can align with: `value` on one axis, from
/// `lo` to `hi` on the other (used to draw the guide).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    /// Coordinate of the line.
    pub value: f32,
    /// Smallest extent of the target along the line.
    pub lo: f32,
    /// Largest extent of the target along the line.
    pub hi: f32,
}

/// What a drag can snap to, collected from shapes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Targets {
    /// Vertical lines (`x = value`).
    pub xs: Vec<Anchor>,
    /// Horizontal lines (`y = value`).
    pub ys: Vec<Anchor>,
    /// Box widths and heights, grid cell sizes; all finite and positive.
    pub sizes: Vec<f32>,
    /// Outlines of rectangles, ellipses and grids (ADR-T20-1).
    pub outlines: Vec<Outline>,
}

/// Which outline an [`Outline`] traces in its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutlineKind {
    /// The four sides of the box.
    Rect,
    /// The ellipse inscribed in the box.
    Ellipse,
    /// Every line of a `cols × rows` grid (clamped like
    /// [`grid_lines`]).
    Grid {
        /// Number of columns.
        cols: u32,
        /// Number of rows.
        rows: u32,
    },
}

/// The outline of a shape, a target for outline snapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
    /// What is traced.
    pub kind: OutlineKind,
    /// One corner of the box.
    pub a: Vec2,
    /// The opposite corner.
    pub b: Vec2,
    /// Stroke width in world units.
    pub width: f32,
}

/// The point of an outline nearest to a query point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nearest {
    /// The point on the outline.
    pub point: Vec2,
    /// Unit normal of the outline at `point`, pointing out of the shape
    /// (away from the box centre for grid lines).
    pub normal: Vec2,
}

impl Outline {
    /// The point of this outline nearest to `p`, with its normal. Finite
    /// for finite inputs, also for degenerate boxes.
    #[must_use]
    pub fn nearest(&self, p: Vec2) -> Nearest {
        let lo = Vec2::new(self.a.x.min(self.b.x), self.a.y.min(self.b.y));
        let hi = Vec2::new(self.a.x.max(self.b.x), self.a.y.max(self.b.y));
        let centre = P64::new(
            midpoint64(lo.x.into(), hi.x.into()),
            midpoint64(lo.y.into(), hi.y.into()),
        );
        let p64 = P64::from(p);
        let (point, normal) = match self.kind {
            OutlineKind::Rect => nearest_on_segments(p64, centre, box_sides(lo, hi)),
            OutlineKind::Grid { cols, rows } => {
                let lines = grid_lines(lo, hi, cols, rows)
                    .filter(|[a, b]| a.is_finite() && b.is_finite())
                    .map(|[a, b]| [P64::from(a), P64::from(b)]);
                nearest_on_segments(p64, centre, lines.chain(box_sides(lo, hi)))
            }
            OutlineKind::Ellipse => {
                let semi = P64::new(
                    (f64::from(hi.x) - f64::from(lo.x)) * 0.5,
                    (f64::from(hi.y) - f64::from(lo.y)) * 0.5,
                );
                nearest_on_ellipse(p64, centre, semi)
            }
        };
        // Clamping into the box keeps f64 → f32 rounding from leaving it.
        let point = Vec2::new(
            (point.x as f32).clamp(lo.x, hi.x),
            (point.y as f32).clamp(lo.y, hi.y),
        );
        let normal = Vec2::new(normal.x as f32, normal.y as f32);
        if point.is_finite() && normal.is_finite() {
            Nearest { point, normal }
        } else {
            Nearest {
                point: Vec2::new(p.x.clamp(lo.x, hi.x), p.y.clamp(lo.y, hi.y)),
                normal: FALLBACK_NORMAL,
            }
        }
    }
}

/// Normal used when the outline gives none (a point-sized box).
const FALLBACK_NORMAL: Vec2 = Vec2::new(0.0, -1.0);

/// Iteration cap of the ellipse root search; bisection in `f64` needs far
/// fewer for any sane ellipse, the cap only bounds absurd eccentricities.
const ELLIPSE_MAX_ITERATIONS: u32 = 160;

/// A point in `f64`, so outline geometry of extreme `f32` boxes neither
/// overflows nor loses the precision Eberly's root search needs.
#[derive(Debug, Clone, Copy, PartialEq)]
struct P64 {
    x: f64,
    y: f64,
}

impl P64 {
    const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }

    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }

    fn scale(self, k: f64) -> Self {
        Self::new(self.x * k, self.y * k)
    }

    fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y
    }

    fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    /// `self` scaled to length 1, or `None` if it has no direction.
    fn unit(self) -> Option<Self> {
        let len = self.length();
        (len > 0.0 && len.is_finite()).then(|| self.scale(1.0 / len))
    }
}

impl From<Vec2> for P64 {
    fn from(v: Vec2) -> Self {
        Self::new(v.x.into(), v.y.into())
    }
}

/// [`midpoint`] in `f64`.
fn midpoint64(a: f64, b: f64) -> f64 {
    a * 0.5 + b * 0.5
}

/// The four sides of the box from `lo` to `hi`.
fn box_sides(lo: Vec2, hi: Vec2) -> [[P64; 2]; 4] {
    let (x0, y0, x1, y1) = (lo.x.into(), lo.y.into(), hi.x.into(), hi.y.into());
    [
        [P64::new(x0, y0), P64::new(x1, y0)],
        [P64::new(x1, y0), P64::new(x1, y1)],
        [P64::new(x1, y1), P64::new(x0, y1)],
        [P64::new(x0, y1), P64::new(x0, y0)],
    ]
}

/// The point of `segments` nearest to `p` and its normal, turned away from
/// `centre`. The first segment wins ties; `segments` must not be empty for
/// a meaningful result (the box sides always follow).
fn nearest_on_segments(
    p: P64,
    centre: P64,
    segments: impl IntoIterator<Item = [P64; 2]>,
) -> (P64, P64) {
    let mut best: Option<(f64, P64, P64)> = None;
    for [from, to] in segments {
        let along = to.sub(from);
        let len_sq = along.dot(along);
        let t = if len_sq > 0.0 {
            (p.sub(from).dot(along) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let foot = from.add(along.scale(t));
        let dist = p.sub(foot).dot(p.sub(foot));
        if best.is_none_or(|(best_dist, ..)| dist < best_dist) {
            best = Some((dist, foot, along));
        }
    }
    let Some((_, foot, along)) = best else {
        return (p, P64::from(FALLBACK_NORMAL));
    };
    let outward = foot.sub(centre);
    let normal = match P64::new(-along.y, along.x).unit() {
        Some(n) if n.dot(outward) < 0.0 => n.scale(-1.0),
        Some(n) => n,
        None => outward.unit().unwrap_or(P64::from(FALLBACK_NORMAL)),
    };
    (foot, normal)
}

/// The point of the ellipse with centre `c` and semi-axes `semi` nearest
/// to `p`, with its outward normal. Circles project radially; a flat
/// ellipse is its major-axis segment; others use [`ellipse_quadrant`].
fn nearest_on_ellipse(p: P64, c: P64, semi: P64) -> (P64, P64) {
    if !(semi.x > 0.0 && semi.y > 0.0) {
        let segment = [c.sub(semi), c.add(semi)];
        return nearest_on_segments(p, c, [segment]);
    }
    let d = p.sub(c);
    // Equal up to rounding: a circle, projected exactly.
    if (semi.x - semi.y).abs() <= f64::EPSILON * semi.x {
        let dir = d.unit().unwrap_or(P64::new(1.0, 0.0));
        return (c.add(dir.scale(semi.x)), dir);
    }
    // Solve in the first quadrant with the major axis first, then map back.
    let swap = semi.y > semi.x;
    let (e0, e1, y0, y1) = if swap {
        (semi.y, semi.x, d.y.abs(), d.x.abs())
    } else {
        (semi.x, semi.y, d.x.abs(), d.y.abs())
    };
    let (x0, x1) = ellipse_quadrant(e0, e1, y0, y1);
    let (x0, x1) = (x0.clamp(0.0, e0), x1.clamp(0.0, e1));
    let (qx, qy) = if swap { (x1, x0) } else { (x0, x1) };
    let q = P64::new(qx.copysign(d.x), qy.copysign(d.y));
    let normal = P64::new(q.x / (semi.x * semi.x), q.y / (semi.y * semi.y))
        .unit()
        .unwrap_or(P64::from(FALLBACK_NORMAL));
    (c.add(q), normal)
}

/// Nearest point of the ellipse `(x/e0)² + (y/e1)² = 1` to `(y0, y1)`,
/// for `e0 ≥ e1 > 0` and `y0, y1 ≥ 0` (Eberly, "Distance from a point to
/// an ellipse"). Inside points and points on an axis are handled exactly.
fn ellipse_quadrant(e0: f64, e1: f64, y0: f64, y1: f64) -> (f64, f64) {
    if y1 > 0.0 {
        if y0 > 0.0 {
            let (z0, z1) = (y0 / e0, y1 / e1);
            let g = z0 * z0 + z1 * z1 - 1.0;
            if g == 0.0 {
                return (y0, y1);
            }
            let r0 = (e0 / e1) * (e0 / e1);
            let s = ellipse_root(r0, z0, z1, g);
            (r0 * y0 / (s + r0), y1 / (s + 1.0))
        } else {
            (0.0, e1)
        }
    } else {
        let numer = e0 * y0;
        let denom = e0 * e0 - e1 * e1;
        if numer < denom {
            let xde0 = numer / denom;
            (e0 * xde0, e1 * (1.0 - xde0 * xde0).max(0.0).sqrt())
        } else {
            (e0, 0.0)
        }
    }
}

/// Root `s` of `(r0·z0/(s + r0))² + (z1/(s + 1))² = 1` by bisection on
/// its bracket; `g` is the value at `s = 0`.
fn ellipse_root(r0: f64, z0: f64, z1: f64, g: f64) -> f64 {
    let n0 = r0 * z0;
    let mut s0 = z1 - 1.0;
    let mut s1 = if g < 0.0 { 0.0 } else { n0.hypot(z1) - 1.0 };
    let mut s = s0;
    for _ in 0..ELLIPSE_MAX_ITERATIONS {
        s = midpoint64(s0, s1);
        // The bracket cannot shrink any further.
        if s <= s0 || s >= s1 {
            break;
        }
        let (ratio0, ratio1) = (n0 / (s + r0), z1 / (s + 1.0));
        let g = ratio0 * ratio0 + ratio1 * ratio1 - 1.0;
        if g > 0.0 {
            s0 = s;
        } else if g < 0.0 {
            s1 = s;
        } else {
            break;
        }
    }
    s
}

/// `p` moved next to the nearest outline within `tolerance` (world units,
/// beyond the stroke offset), so that a stroke `width` wide centred on the
/// result touches the outline's stroke without overlapping it. `None` if
/// no outline is that close or the result would not be finite.
#[must_use]
pub fn snap_outline(p: Vec2, outlines: &[Outline], tolerance: f32, width: f32) -> Option<Vec2> {
    if !(tolerance.is_finite() && tolerance >= 0.0) {
        return None;
    }
    let scale = p.x.abs().max(p.y.abs()).max(1.0);
    let mut best: Option<(f32, Vec2)> = None;
    for outline in outlines {
        let near = outline.nearest(p);
        let offset = half_width(outline.width) + half_width(width);
        let dist = p.distance(near.point);
        let within = dist <= tolerance + offset;
        if !within || best.is_some_and(|(d, _)| d <= dist) {
            continue;
        }
        // On the outline (up to rounding) the side is the shape's outside.
        let dir = if dist > ON_OUTLINE_EPS * scale {
            (p - near.point) * (1.0 / dist)
        } else {
            near.normal
        };
        let next = near.point + dir * offset;
        if next.is_finite() {
            best = Some((dist, next));
        }
    }
    best.map(|(_, next)| next)
}

/// Relative distance below which a point counts as lying on an outline.
const ON_OUTLINE_EPS: f32 = 1e-6;

/// Half of a stroke `width`; 0 for non-finite or negative widths.
fn half_width(width: f32) -> f32 {
    if width.is_finite() && width > 0.0 {
        width * 0.5
    } else {
        0.0
    }
}

/// The × marking an outline snap at `p`: two diagonals spanning `size` on
/// each axis. Empty if not finite.
fn outline_mark(p: Vec2, size: f32) -> Vec<[Vec2; 2]> {
    let h = size * 0.5;
    [
        [p - Vec2::new(h, h), p + Vec2::new(h, h)],
        [p - Vec2::new(h, -h), p + Vec2::new(h, -h)],
    ]
    .into_iter()
    .filter(|[a, b]| a.is_finite() && b.is_finite())
    .collect()
}

impl Targets {
    /// Targets of `shapes`: edges and centres of rectangle, ellipse, grid
    /// and text boxes, line and arrow endpoints, box and grid cell sizes.
    /// Strokes and non-finite values are skipped.
    #[must_use]
    pub fn from_shapes<'a>(shapes: impl IntoIterator<Item = &'a Shape>) -> Self {
        let mut targets = Self::default();
        for shape in shapes {
            match *shape {
                Shape::Rect { a, b, style, .. } => {
                    targets.add_box(a, b);
                    targets.add_outline(OutlineKind::Rect, a, b, style.width);
                }
                Shape::Ellipse { a, b, style, .. } => {
                    targets.add_box(a, b);
                    targets.add_outline(OutlineKind::Ellipse, a, b, style.width);
                }
                Shape::Grid {
                    a,
                    b,
                    cols,
                    rows,
                    style,
                    ..
                } => {
                    targets.add_box(a, b);
                    targets.add_outline(OutlineKind::Grid { cols, rows }, a, b, style.width);
                    let cols = cols.clamp(1, GRID_MAX_CELLS) as f32;
                    let rows = rows.clamp(1, GRID_MAX_CELLS) as f32;
                    targets.add_size((b.x - a.x).abs() / cols);
                    targets.add_size((b.y - a.y).abs() / rows);
                }
                Shape::Line { a, b, .. } | Shape::Arrow { a, b, .. } => {
                    for p in [a, b] {
                        add_anchor(&mut targets.xs, p.x, p.y, p.y);
                        add_anchor(&mut targets.ys, p.y, p.x, p.x);
                    }
                }
                Shape::Stroke { .. } => {}
                // Edges and centre only: a text box is no size to match.
                Shape::Text { .. } | Shape::Image { .. } => {
                    let bounds = shape.bounds();
                    let (x0, x1, y0, y1) = (bounds.min.x, bounds.max.x, bounds.min.y, bounds.max.y);
                    for x in [x0, x1, midpoint(x0, x1)] {
                        add_anchor(&mut targets.xs, x, y0, y1);
                    }
                    for y in [y0, y1, midpoint(y0, y1)] {
                        add_anchor(&mut targets.ys, y, x0, x1);
                    }
                }
            }
        }
        targets
    }

    /// Targets of every shape in `doc`.
    #[must_use]
    pub fn from_document(doc: &Document) -> Self {
        Self::from_shapes(doc.shapes().map(|(_, shape)| shape))
    }

    /// Adds the edges, centre and sides of the box spanned by `a` and `b`.
    fn add_box(&mut self, a: Vec2, b: Vec2) {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        for x in [x0, x1, midpoint(x0, x1)] {
            add_anchor(&mut self.xs, x, y0, y1);
        }
        for y in [y0, y1, midpoint(y0, y1)] {
            add_anchor(&mut self.ys, y, x0, x1);
        }
        self.add_size(x1 - x0);
        self.add_size(y1 - y0);
    }

    /// Adds the outline of the box spanned by `a` and `b` if both corners
    /// are finite; a non-finite or negative `width` counts as 0.
    fn add_outline(&mut self, kind: OutlineKind, a: Vec2, b: Vec2, width: f32) {
        if a.is_finite() && b.is_finite() {
            let width = if width.is_finite() {
                width.max(0.0)
            } else {
                0.0
            };
            self.outlines.push(Outline { kind, a, b, width });
        }
    }

    /// Adds `size` if it is finite and positive.
    fn add_size(&mut self, size: f32) {
        if size.is_finite() && size > 0.0 {
            self.sizes.push(size);
        }
    }
}

/// Pushes an anchor if all its numbers are finite.
fn add_anchor(anchors: &mut Vec<Anchor>, value: f32, lo: f32, hi: f32) {
    if value.is_finite() && lo.is_finite() && hi.is_finite() {
        anchors.push(Anchor { value, lo, hi });
    }
}

/// Midpoint of `a` and `b` that does not overflow for finite inputs.
fn midpoint(a: f32, b: f32) -> f32 {
    a * 0.5 + b * 0.5
}

/// `next` if it is finite, else `current`: a step that would leave the
/// finite range is skipped.
fn finite_or(next: Vec2, current: Vec2) -> Vec2 {
    if next.is_finite() { next } else { current }
}

/// A snapped point and the guides that explain it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapped {
    /// The point after snapping, in world coordinates.
    pub point: Vec2,
    /// Alignment guides as world-space segments.
    pub guides: Vec<[Vec2; 2]>,
}

/// `p` moved to the nearest multiple of `step` on each axis. Unchanged if
/// `step` is not finite and positive or the result would not be finite.
#[must_use]
pub fn snap_to_grid(p: Vec2, step: f32) -> Vec2 {
    if !(step.is_finite() && step > 0.0) {
        return p;
    }
    let snap = |c: f32| (c / step).round() * step;
    finite_or(Vec2::new(snap(p.x), snap(p.y)), p)
}

/// `end` moved so the box from `start` is square when it is within
/// [`ROUND_TOLERANCE`] of square: both sides take the larger length, the
/// drag direction is kept.
#[must_use]
pub fn snap_round(start: Vec2, end: Vec2) -> Vec2 {
    let d = end - start;
    let (w, h) = (d.x.abs(), d.y.abs());
    let side = w.max(h);
    if side > 0.0 && w.min(h) >= (1.0 - ROUND_TOLERANCE) * side {
        let next = start + Vec2::new(side.copysign(d.x), side.copysign(d.y));
        finite_or(next, end)
    } else {
        end
    }
}

/// `end` moved so each side of the box from `start` is `k · c` for a size
/// `c` in `sizes` and `k` in `1..=MAX_SIZE_MULTIPLE`, when within
/// `tolerance` (world units). The nearest wins, the smaller `k` on ties.
#[must_use]
pub fn snap_size(start: Vec2, end: Vec2, sizes: &[f32], tolerance: f32) -> Vec2 {
    let d = end - start;
    let next = start
        + Vec2::new(
            snap_len(d.x, sizes, tolerance),
            snap_len(d.y, sizes, tolerance),
        );
    finite_or(next, end)
}

/// The signed length `d` with its magnitude snapped to the nearest
/// multiple of a size within `tolerance`. Multiples not longer than the
/// tolerance are ignored, so a degenerate side never grows.
fn snap_len(d: f32, sizes: &[f32], tolerance: f32) -> f32 {
    let len = d.abs();
    let mut best: Option<(f32, f32)> = None;
    for &size in sizes {
        for k in 1..=MAX_SIZE_MULTIPLE {
            let target = size * f32::from(k);
            let dist = (len - target).abs();
            let closer = best.is_none_or(|(best_dist, _)| dist < best_dist);
            if target > tolerance && dist <= tolerance && closer {
                best = Some((dist, target));
            }
        }
    }
    best.map_or(d, |(_, target)| target.copysign(d))
}

/// The value of the anchor nearest `c` within `tolerance`, as
/// `(distance, value)`.
fn nearest(anchors: &[Anchor], c: f32, tolerance: f32) -> Option<(f32, f32)> {
    anchors
        .iter()
        .map(|anchor| ((c - anchor.value).abs(), anchor.value))
        .filter(|&(dist, _)| dist <= tolerance)
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// `p` moved per axis onto the nearest target line within `tolerance`.
#[must_use]
pub fn align_point(p: Vec2, targets: &Targets, tolerance: f32) -> Vec2 {
    align_point_matched(p, targets, tolerance).0
}

/// [`align_point`] and whether an anchor matched on either axis.
fn align_point_matched(p: Vec2, targets: &Targets, tolerance: f32) -> (Vec2, bool) {
    let x = nearest(&targets.xs, p.x, tolerance).map(|(_, v)| v);
    let y = nearest(&targets.ys, p.y, tolerance).map(|(_, v)| v);
    let matched = x.is_some() || y.is_some();
    (Vec2::new(x.unwrap_or(p.x), y.unwrap_or(p.y)), matched)
}

/// `end` moved per axis onto the nearest target line within `tolerance`;
/// for a [`DragKind::Box`] the box centre may land on the line instead.
#[must_use]
pub fn align_end(
    start: Vec2,
    end: Vec2,
    kind: DragKind,
    targets: &Targets,
    tolerance: f32,
) -> Vec2 {
    align_end_matched(start, end, kind, targets, tolerance).0
}

/// [`align_end`] and whether an anchor matched on either axis.
fn align_end_matched(
    start: Vec2,
    end: Vec2,
    kind: DragKind,
    targets: &Targets,
    tolerance: f32,
) -> (Vec2, bool) {
    let axis = |anchors: &[Anchor], s: f32, e: f32| {
        let edge = nearest(anchors, e, tolerance);
        let centre = match kind {
            DragKind::Point => None,
            DragKind::Box => nearest(anchors, midpoint(s, e), tolerance)
                .map(|(dist, v)| (dist, 2.0 * v - s))
                .filter(|(_, e)| e.is_finite()),
        };
        match (edge, centre) {
            (Some(edge), Some(centre)) if centre.0 < edge.0 => Some(centre.1),
            (Some((_, v)), _) | (None, Some((_, v))) => Some(v),
            (None, None) => None,
        }
    };
    let x = axis(&targets.xs, start.x, end.x);
    let y = axis(&targets.ys, start.y, end.y);
    let matched = x.is_some() || y.is_some();
    let next = Vec2::new(x.unwrap_or(end.x), y.unwrap_or(end.y));
    (finite_or(next, end), matched)
}

/// One guide for each x/y line of the drag (box edges and centre, or the
/// two points) lying on a target line, spanning the target and the drag.
#[must_use]
pub fn guides(start: Vec2, end: Vec2, kind: DragKind, targets: &Targets) -> Vec<[Vec2; 2]> {
    let lines = |s: f32, e: f32| -> Vec<f32> {
        let mut lines = vec![s, e];
        if kind == DragKind::Box {
            lines.push(midpoint(s, e));
        }
        lines.retain(|c| c.is_finite());
        lines.sort_by(f32::total_cmp);
        lines.dedup_by(|a, b| on_line(*a, *b));
        lines
    };
    let span = |s: f32, e: f32| (s.min(e), s.max(e));
    let mut out = Vec::new();
    for x in lines(start.x, end.x) {
        if let Some((lo, hi)) = guide_span(&targets.xs, x, span(start.y, end.y)) {
            out.push([Vec2::new(x, lo), Vec2::new(x, hi)]);
        }
    }
    for y in lines(start.y, end.y) {
        if let Some((lo, hi)) = guide_span(&targets.ys, y, span(start.x, end.x)) {
            out.push([Vec2::new(lo, y), Vec2::new(hi, y)]);
        }
    }
    out
}

/// Whether two coordinates are the same line, up to rounding.
fn on_line(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-4 * a.abs().max(b.abs()).max(1.0)
}

/// The extent of a guide at `c`: the union of `drag` and every anchor
/// lying on `c`, or `None` if no anchor does.
fn guide_span(anchors: &[Anchor], c: f32, drag: (f32, f32)) -> Option<(f32, f32)> {
    anchors
        .iter()
        .filter(|anchor| on_line(anchor.value, c))
        .fold(None, |span: Option<(f32, f32)>, anchor| {
            let (lo, hi) = span.unwrap_or(drag);
            Some((lo.min(anchor.lo), hi.max(anchor.hi)))
        })
}

/// Snaps a drag's start point: grid, alignment, then outline if nothing
/// aligned. `width` is the dragged stroke width in world units. No guides.
#[must_use]
pub fn snap_point(p: Vec2, snaps: Snaps, targets: &Targets, camera: &Camera, width: f32) -> Vec2 {
    let mut p = p;
    if snaps.grid {
        p = snap_to_grid(p, GRID_STEP);
    }
    if snaps.smart {
        let tolerance = camera.world_len(ALIGN_TOLERANCE_PX);
        let (aligned, matched) = align_point_matched(p, targets, tolerance);
        p = finite_or(aligned, p);
        if !matched {
            let tolerance = camera.world_len(OUTLINE_TOLERANCE_PX);
            p = snap_outline(p, &targets.outlines, tolerance, width).unwrap_or(p);
        }
    }
    p
}

/// Snaps the moving `end` of a drag from `start`: grid, size, align,
/// outline (only if nothing aligned), round (only if no outline snap);
/// size and round only for boxes. `width` is the dragged stroke width in
/// world units. Guides and the outline mark when smart snap is on.
#[must_use]
pub fn snap_drag(
    start: Vec2,
    end: Vec2,
    kind: DragKind,
    snaps: Snaps,
    targets: &Targets,
    camera: &Camera,
    width: f32,
) -> Snapped {
    let mut point = end;
    if snaps.grid {
        point = snap_to_grid(point, GRID_STEP);
    }
    if !snaps.smart {
        return Snapped {
            point,
            guides: Vec::new(),
        };
    }
    if kind == DragKind::Box {
        point = snap_size(
            start,
            point,
            &targets.sizes,
            camera.world_len(SIZE_TOLERANCE_PX),
        );
    }
    let (aligned, matched) = align_end_matched(
        start,
        point,
        kind,
        targets,
        camera.world_len(ALIGN_TOLERANCE_PX),
    );
    point = aligned;
    let outline = if matched {
        None
    } else {
        let tolerance = camera.world_len(OUTLINE_TOLERANCE_PX);
        snap_outline(point, &targets.outlines, tolerance, width)
    };
    match outline {
        Some(snapped) => point = snapped,
        None if kind == DragKind::Box => point = snap_round(start, point),
        None => {}
    }
    let mut guides = guides(start, point, kind, targets);
    if outline.is_some() {
        guides.extend(outline_mark(point, camera.world_len(OUTLINE_MARK_PX)));
    }
    Snapped { point, guides }
}

/// [`snap_point`] with the helpers, document and camera of `view`.
#[must_use]
pub fn snap_start(p: Vec2, mods: Modifiers, view: &ToolView<'_>) -> Vec2 {
    let snaps = Snaps::new(view.style.helpers, mods);
    if snaps == Snaps::NONE {
        return p;
    }
    snap_point(
        p,
        snaps,
        &Targets::from_document(view.doc),
        view.camera,
        view.camera.world_len(view.style.width_px),
    )
}

/// [`snap_drag`] with the helpers, document and camera of `view`.
#[must_use]
pub fn snap_end(
    start: Vec2,
    end: Vec2,
    kind: DragKind,
    mods: Modifiers,
    view: &ToolView<'_>,
) -> Snapped {
    let snaps = Snaps::new(view.style.helpers, mods);
    let targets = if snaps.smart {
        Targets::from_document(view.doc)
    } else {
        Targets::default()
    };
    snap_drag(
        start,
        end,
        kind,
        snaps,
        &targets,
        view.camera,
        view.camera.world_len(view.style.width_px),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::{Camera, ZOOM_MAX, ZOOM_MIN};
    use crate::core::command::Tool;
    use crate::core::document::{Document, tx_insert};
    use crate::core::editor::DrawStyle;
    use crate::core::geom::approx_eq;
    use crate::core::history::History;
    use crate::core::input::Modifiers;
    use crate::core::shape::{Shape, Style};
    use crate::core::smoothing::SmoothingLevel;
    use proptest::prelude::*;

    const EPS: f32 = 1e-4;

    const STYLE: Style = Style {
        color: crate::core::palette::ColorId::INK,
        width: 1.0,
    };

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    fn rect(a: Vec2, b: Vec2) -> Shape {
        Shape::Rect {
            a,
            b,
            style: STYLE,
            fill: None,
            label: None,
            text: None,
        }
    }

    fn line(a: Vec2, b: Vec2) -> Shape {
        Shape::Line { a, b, style: STYLE }
    }

    fn targets(shapes: &[Shape]) -> Targets {
        Targets::from_shapes(shapes)
    }

    const SMART: Snaps = Snaps {
        grid: false,
        smart: true,
    };

    const GRID: Snaps = Snaps {
        grid: true,
        smart: false,
    };

    const BOTH: Snaps = Snaps {
        grid: true,
        smart: true,
    };

    // AC-1

    #[test]
    fn near_circle_becomes_circle() {
        // Arrange: 95/100 is within 10 % of round.
        let (start, end) = (Vec2::ZERO, v(100.0, 95.0));

        // Act
        let round = snap_round(start, end);
        let snapped = snap_drag(
            start,
            v(100.0, 93.0),
            DragKind::Box,
            SMART,
            &Targets::default(),
            &Camera::default(),
            1.0,
        );

        // Assert
        assert!(round.approx_eq(v(100.0, 100.0), EPS), "{round:?}");
        assert!(snapped.point.approx_eq(v(100.0, 100.0), EPS));
    }

    #[test]
    fn far_from_round_is_unchanged() {
        let end = v(100.0, 80.0);

        assert!(snap_round(Vec2::ZERO, end).approx_eq(end, EPS));
        assert!(snap_round(Vec2::ZERO, v(100.0, 0.0)).approx_eq(v(100.0, 0.0), EPS));
    }

    #[test]
    fn round_keeps_drag_direction() {
        let start = v(10.0, 10.0);

        let round = snap_round(start, v(-90.0, 105.0));

        assert!(round.approx_eq(v(-90.0, 110.0), EPS), "{round:?}");
    }

    // AC-2

    #[test]
    fn size_snaps_to_existing_shape() {
        // Arrange: a 50 × 30 box far away, so nothing aligns.
        let t = targets(&[rect(v(500.0, 500.0), v(550.0, 530.0))]);

        // Act
        let end = snap_size(Vec2::ZERO, v(53.0, 28.0), &t.sizes, 6.0);

        // Assert
        assert!(end.approx_eq(v(50.0, 30.0), EPS), "{end:?}");
    }

    #[test]
    fn size_snaps_to_multiple() {
        let t = targets(&[rect(v(500.0, 500.0), v(540.0, 525.0))]);

        let end = snap_size(Vec2::ZERO, v(-118.0, 300.0), &t.sizes, 6.0);

        assert!(end.approx_eq(v(-120.0, 300.0), EPS), "{end:?}");
    }

    #[test]
    fn size_snaps_to_grid_cell() {
        // Arrange: 90 × 60 grid of 3 × 2 cells of 30 × 30.
        let grid = Shape::Grid {
            a: v(1000.0, 1000.0),
            b: v(1090.0, 1060.0),
            cols: 3,
            rows: 2,
            style: STYLE,
            axes: false,
            fills: Vec::new(),
            texts: Vec::new(),
        };
        let t = targets(&[grid]);

        // Act
        let end = snap_size(Vec2::ZERO, v(31.0, 200.0), &t.sizes, 6.0);

        // Assert
        assert!(approx_eq(end.x, 30.0, EPS), "{end:?}");
        assert!(approx_eq(end.y, 200.0, EPS), "{end:?}");
    }

    #[test]
    fn size_out_of_tolerance_is_unchanged() {
        let t = targets(&[rect(v(500.0, 500.0), v(550.0, 530.0))]);
        let end = v(70.0, 75.0);

        assert!(snap_size(Vec2::ZERO, end, &t.sizes, 6.0).approx_eq(end, EPS));
    }

    // AC-3

    #[test]
    fn edge_aligns_to_neighbour() {
        // Arrange
        let t = targets(&[rect(v(100.0, 0.0), v(200.0, 50.0))]);
        let start = v(0.0, 100.0);

        // Act
        let end = align_end(start, v(97.0, 163.0), DragKind::Box, &t, 6.0);
        let lines = guides(start, end, DragKind::Box, &t);

        // Assert: the right edge lands on x = 100; one vertical guide spans
        // the neighbour and the dragged box.
        assert!(end.approx_eq(v(100.0, 163.0), EPS), "{end:?}");
        assert_eq!(lines.len(), 1, "{lines:?}");
        let [a, b] = lines[0];
        assert!(approx_eq(a.x, 100.0, EPS) && approx_eq(b.x, 100.0, EPS));
        assert!(approx_eq(a.y.min(b.y), 0.0, EPS));
        assert!(approx_eq(a.y.max(b.y), 163.0, EPS));
    }

    #[test]
    fn centre_aligns() {
        // Arrange: the neighbour's centre is x = 150.
        let t = targets(&[rect(v(100.0, 0.0), v(200.0, 50.0))]);
        let start = v(120.0, 100.0);

        // Act: the dragged box's centre is at 149.
        let end = align_end(start, v(178.0, 140.0), DragKind::Box, &t, 6.0);

        // Assert
        assert!(end.approx_eq(v(180.0, 140.0), EPS), "{end:?}");
        let lines = guides(start, end, DragKind::Box, &t);
        assert!(
            lines
                .iter()
                .any(|[a, b]| approx_eq(a.x, 150.0, EPS) && approx_eq(b.x, 150.0, EPS)),
            "{lines:?}"
        );
    }

    #[test]
    fn line_end_aligns_to_endpoint() {
        let t = targets(&[line(Vec2::ZERO, v(100.0, 40.0))]);

        let end = align_end(v(300.0, 300.0), v(304.0, 43.0), DragKind::Point, &t, 6.0);
        // A point drag has no centre: x 196 stays although (0 + 196) / 2 is
        // near the endpoint x = 100.
        let free = align_end(v(0.0, 300.0), v(196.0, 500.0), DragKind::Point, &t, 6.0);

        assert!(end.approx_eq(v(304.0, 40.0), EPS), "{end:?}");
        assert!(free.approx_eq(v(196.0, 500.0), EPS), "{free:?}");
    }

    #[test]
    fn align_out_of_tolerance_is_unchanged() {
        let t = targets(&[rect(v(100.0, 0.0), v(200.0, 50.0))]);
        let end = v(90.0, 70.0);

        let snapped = align_end(v(-300.0, 300.0), end, DragKind::Box, &t, 6.0);
        let start = align_point(v(-300.0, 58.0), &t, 6.0);

        assert!(snapped.approx_eq(end, EPS));
        assert!(start.approx_eq(v(-300.0, 58.0), EPS));
    }

    #[test]
    fn start_point_aligns() {
        let t = targets(&[rect(v(100.0, 0.0), v(200.0, 50.0))]);

        let start = align_point(v(-300.0, 52.0), &t, 6.0);

        assert!(start.approx_eq(v(-300.0, 50.0), EPS), "{start:?}");
    }

    #[test]
    fn guides_listed_in_overlay() {
        // Arrange: a document with a neighbour, smart snap on.
        let mut doc = Document::new();
        let mut history = History::new();
        let tx = tx_insert(&mut doc, [rect(v(100.0, 0.0), v(200.0, 50.0))]);
        assert!(history.commit(&mut doc, tx).is_ok());
        let camera = Camera::default();
        let mut style = DrawStyle::default();
        style.helpers.smart_snap = true;
        let view = ToolView {
            doc: &doc,
            camera: &camera,
            selection: &[],
            tool: Tool::Rect,
            style,
            smoothing: SmoothingLevel::Medium,
            cursor: Vec2::ZERO,
        };

        // Act
        let start = snap_start(v(-300.0, 2.0), Modifiers::NONE, &view);
        let snapped = snap_end(
            start,
            v(-250.0, 300.0),
            DragKind::Box,
            Modifiers::NONE,
            &view,
        );
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let raw = snap_end(start, v(-250.0, 300.0), DragKind::Box, alt, &view);

        // Assert: the top edge sits on y = 0 and a horizontal guide says so.
        assert!(start.approx_eq(v(-300.0, 0.0), EPS), "{start:?}");
        assert!(
            snapped
                .guides
                .iter()
                .any(|[a, b]| approx_eq(a.y, 0.0, EPS) && approx_eq(b.y, 0.0, EPS)),
            "{snapped:?}"
        );
        assert_eq!(raw.guides, Vec::<[Vec2; 2]>::new());
        assert!(raw.point.approx_eq(v(-250.0, 300.0), EPS));
    }

    #[test]
    fn snaps_follow_helpers_and_alt() {
        let mut style = DrawStyle::default();
        style.helpers.grid_snap = true;
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };

        assert_eq!(Snaps::new(style.helpers, Modifiers::NONE), GRID);
        assert_eq!(Snaps::new(style.helpers, alt), Snaps::NONE);
        assert_eq!(
            Snaps::new(DrawStyle::default().helpers, Modifiers::NONE),
            Snaps::NONE
        );
    }

    // AC-4

    #[test]
    fn point_snaps_to_grid() {
        let p = snap_to_grid(v(29.0, -11.0), GRID_STEP);
        let end = snap_drag(
            Vec2::ZERO,
            v(52.0, 68.0),
            DragKind::Point,
            GRID,
            &Targets::default(),
            &Camera::default(),
            1.0,
        );
        let start = snap_point(
            v(11.0, 9.0),
            GRID,
            &Targets::default(),
            &Camera::default(),
            1.0,
        );

        assert!(approx_eq(GRID_STEP, 20.0, EPS));
        assert!(p.approx_eq(v(20.0, -20.0), EPS), "{p:?}");
        assert!(end.point.approx_eq(v(60.0, 60.0), EPS));
        assert_eq!(end.guides, Vec::<[Vec2; 2]>::new());
        assert!(start.approx_eq(v(20.0, 0.0), EPS), "{start:?}");
    }

    #[test]
    fn grid_snap_with_bad_step_is_unchanged() {
        let p = v(29.0, -11.0);

        assert!(snap_to_grid(p, 0.0).approx_eq(p, EPS));
        assert!(snap_to_grid(p, f32::NAN).approx_eq(p, EPS));
        assert!(snap_to_grid(p, -20.0).approx_eq(p, EPS));
    }

    #[test]
    fn grid_runs_before_smart_snaps() {
        // Arrange: a 45-wide box; grid snap alone would give x = 40.
        let t = targets(&[rect(v(500.0, 500.0), v(545.0, 530.0))]);

        // Act
        let snapped = snap_drag(
            Vec2::ZERO,
            v(47.0, 200.0),
            DragKind::Box,
            BOTH,
            &t,
            &Camera::default(),
            1.0,
        );

        // Assert: grid took 47 to 40, then size matched 45.
        assert!(snapped.point.approx_eq(v(45.0, 200.0), EPS), "{snapped:?}");
    }

    #[test]
    fn tolerance_is_in_screen_pixels() {
        // At zoom 4, 6 px is 1.5 world units: a 3-unit gap does not align.
        let t = targets(&[rect(v(100.0, 0.0), v(200.0, 50.0))]);
        let zoomed = Camera::new(Vec2::ZERO, 4.0);
        let end = v(97.0, 163.0);

        let snapped = snap_drag(v(0.0, 300.0), end, DragKind::Point, SMART, &t, &zoomed, 1.0);

        assert!(snapped.point.approx_eq(end, EPS));
    }

    // T20 — outline snapping

    fn ellipse(a: Vec2, b: Vec2) -> Shape {
        Shape::Ellipse {
            a,
            b,
            style: STYLE,
            fill: None,
            label: None,
            text: None,
        }
    }

    fn outline(kind: OutlineKind, a: Vec2, b: Vec2, width: f32) -> Outline {
        Outline { kind, a, b, width }
    }

    /// A circle of radius `r` centred on `c`, stroke width `width`.
    fn circle_outline(c: Vec2, r: f32, width: f32) -> Outline {
        outline(OutlineKind::Ellipse, c - v(r, r), c + v(r, r), width)
    }

    fn on_ellipse(q: Vec2, a: f32, b: f32) -> f32 {
        (q.x / a).powi(2) + (q.y / b).powi(2)
    }

    // T20 AC-1

    #[test]
    fn outline_rect_nearest_side() {
        let o = outline(OutlineKind::Rect, v(100.0, 50.0), v(0.0, 0.0), 1.0);

        let top = o.nearest(v(40.0, -10.0));
        let right = o.nearest(v(110.0, 20.0));
        let corner = o.nearest(v(-5.0, 60.0));

        assert!(top.point.approx_eq(v(40.0, 0.0), EPS), "{top:?}");
        assert!(top.normal.approx_eq(v(0.0, -1.0), EPS), "{top:?}");
        assert!(right.point.approx_eq(v(100.0, 20.0), EPS), "{right:?}");
        assert!(corner.point.approx_eq(v(0.0, 50.0), EPS), "{corner:?}");
    }

    #[test]
    fn outline_rect_inside_point() {
        let o = outline(OutlineKind::Rect, v(0.0, 0.0), v(100.0, 50.0), 1.0);

        let q = o.nearest(v(95.0, 25.0));

        assert!(q.point.approx_eq(v(100.0, 25.0), EPS), "{q:?}");
        assert!(q.normal.approx_eq(v(1.0, 0.0), EPS), "{q:?}");
    }

    #[test]
    fn outline_circle_exact() {
        let c = v(50.0, 50.0);
        let o = circle_outline(c, 50.0, 1.0);

        let q = o.nearest(c + v(60.0, 80.0));
        let inside = o.nearest(c + v(-3.0, 4.0));

        assert!(q.point.approx_eq(v(80.0, 90.0), EPS), "{q:?}");
        assert!(q.normal.approx_eq(v(0.6, 0.8), EPS), "{q:?}");
        assert!(
            inside.point.approx_eq(c + v(-30.0, 40.0), EPS),
            "{inside:?}"
        );
    }

    #[test]
    fn outline_circle_centre_is_on_circle() {
        let c = v(50.0, 50.0);
        let o = circle_outline(c, 50.0, 1.0);

        let q = o.nearest(c);

        assert!(approx_eq(q.point.distance(c), 50.0, EPS), "{q:?}");
        assert!(approx_eq(q.normal.length(), 1.0, EPS), "{q:?}");
    }

    #[test]
    fn outline_ellipse_axis_points() {
        let o = outline(OutlineKind::Ellipse, v(-100.0, -50.0), v(100.0, 50.0), 1.0);

        let right = o.nearest(v(150.0, 0.0));
        let below = o.nearest(v(0.0, 80.0));
        let above = o.nearest(v(0.0, -80.0));
        let near_tip = o.nearest(v(90.0, 0.0));

        assert!(right.point.approx_eq(v(100.0, 0.0), EPS), "{right:?}");
        assert!(right.normal.approx_eq(v(1.0, 0.0), EPS), "{right:?}");
        assert!(below.point.approx_eq(v(0.0, 50.0), EPS), "{below:?}");
        assert!(above.point.approx_eq(v(0.0, -50.0), EPS), "{above:?}");
        // Inside, beyond the centre of curvature of the tip: the tip.
        assert!(near_tip.point.approx_eq(v(100.0, 0.0), EPS), "{near_tip:?}");
    }

    #[test]
    fn outline_ellipse_inside_and_centre() {
        // Arrange: semi-axes 100 × 50 centred on the origin.
        let o = outline(OutlineKind::Ellipse, v(-100.0, -50.0), v(100.0, 50.0), 1.0);

        // Act
        let centre = o.nearest(Vec2::ZERO);
        let inside = o.nearest(v(30.0, 0.0));
        let off_axis = o.nearest(v(40.0, 30.0));

        // Assert: from the centre the nearest points are the minor-axis
        // ends; from (30, 0) it is x = 100² · 30 / (100² − 50²) = 40.
        assert!(approx_eq(centre.point.x, 0.0, 1e-3), "{centre:?}");
        assert!(approx_eq(centre.point.y.abs(), 50.0, 1e-3), "{centre:?}");
        assert!(approx_eq(inside.point.x, 40.0, 1e-2), "{inside:?}");
        assert!(
            approx_eq(inside.point.y.abs(), 50.0 * (1.0_f32 - 0.16).sqrt(), 1e-2),
            "{inside:?}"
        );
        assert!(approx_eq(
            on_ellipse(off_axis.point, 100.0, 50.0),
            1.0,
            1e-4
        ));
        assert!(
            off_axis.point.x > 40.0 && off_axis.point.y > 30.0,
            "{off_axis:?}"
        );
    }

    #[test]
    fn outline_ellipse_flat_is_segment() {
        let o = outline(OutlineKind::Ellipse, v(0.0, 0.0), v(100.0, 0.0), 1.0);
        let dot = outline(OutlineKind::Ellipse, v(7.0, 7.0), v(7.0, 7.0), 1.0);

        let q = o.nearest(v(30.0, 10.0));
        let beyond = o.nearest(v(130.0, 10.0));
        let d = dot.nearest(v(20.0, 7.0));

        assert!(q.point.approx_eq(v(30.0, 0.0), EPS), "{q:?}");
        assert!(beyond.point.approx_eq(v(100.0, 0.0), EPS), "{beyond:?}");
        assert!(d.point.approx_eq(v(7.0, 7.0), EPS), "{d:?}");
        assert!(approx_eq(d.normal.length(), 1.0, EPS), "{d:?}");
    }

    #[test]
    fn outline_grid_inner_line() {
        let o = outline(
            OutlineKind::Grid { cols: 3, rows: 2 },
            v(0.0, 0.0),
            v(90.0, 60.0),
            1.0,
        );

        let q = o.nearest(v(32.0, 20.0));
        let h = o.nearest(v(50.0, 28.0));

        assert!(q.point.approx_eq(v(30.0, 20.0), EPS), "{q:?}");
        assert!(h.point.approx_eq(v(50.0, 30.0), EPS), "{h:?}");
    }

    #[test]
    fn targets_collect_outlines() {
        let wide = Style {
            width: 4.0,
            ..STYLE
        };
        let shapes = [
            Shape::Rect {
                a: v(0.0, 0.0),
                b: v(10.0, 10.0),
                style: wide,
                fill: None,
                label: None,
                text: None,
            },
            ellipse(v(20.0, 0.0), v(30.0, 10.0)),
            Shape::Grid {
                a: v(40.0, 0.0),
                b: v(70.0, 30.0),
                cols: 3,
                rows: 3,
                style: STYLE,
                axes: false,
                fills: Vec::new(),
                texts: Vec::new(),
            },
            line(v(0.0, 50.0), v(10.0, 60.0)),
            Shape::Stroke {
                points: vec![v(0.0, 70.0), v(10.0, 80.0)],
                widths: None,
                style: STYLE,
            },
        ];

        let t = targets(&shapes);

        assert_eq!(t.outlines.len(), 3, "{t:?}");
        assert_eq!(t.outlines[0].kind, OutlineKind::Rect);
        assert!(approx_eq(t.outlines[0].width, 4.0, EPS));
        assert_eq!(t.outlines[1].kind, OutlineKind::Ellipse);
        assert_eq!(t.outlines[2].kind, OutlineKind::Grid { cols: 3, rows: 3 });
    }

    // T29 AC-6

    #[test]
    fn targets_include_text_block_edges() {
        // Arrange: "abc" at size 10 spans x 100..118, y 0..12.5.
        let shapes = [Shape::Text {
            origin: v(100.0, 0.0),
            text: "abc".to_owned(),
            size: 10.0,
            style: STYLE,
        }];

        // Act
        let t = targets(&shapes);

        // Assert: edges and centre on both axes, no sizes, no outline.
        let xs: Vec<f32> = t.xs.iter().map(|a| a.value).collect();
        let ys: Vec<f32> = t.ys.iter().map(|a| a.value).collect();
        for x in [100.0, 118.0, 109.0] {
            assert!(xs.iter().any(|&got| approx_eq(got, x, EPS)), "{xs:?}");
        }
        for y in [0.0, 12.5, 6.25] {
            assert!(ys.iter().any(|&got| approx_eq(got, y, EPS)), "{ys:?}");
        }
        assert!(t.sizes.is_empty(), "{t:?}");
        assert!(t.outlines.is_empty(), "{t:?}");
    }

    // T20 AC-2

    #[test]
    fn outline_offset_outside() {
        // Arrange: radius 50, target stroke 4, dragged stroke 2 → offset 3.
        let o = [circle_outline(Vec2::ZERO, 50.0, 4.0)];

        // Act
        let p = snap_outline(v(56.0, 0.0), &o, 8.0, 2.0);

        // Assert: centre line of the dragged stroke at 53, so the strokes
        // meet at 52 without overlapping.
        assert!(p.is_some_and(|p| p.approx_eq(v(53.0, 0.0), EPS)), "{p:?}");
    }

    #[test]
    fn outline_offset_inside() {
        let o = [circle_outline(Vec2::ZERO, 50.0, 4.0)];

        let p = snap_outline(v(0.0, -45.0), &o, 8.0, 2.0);

        assert!(p.is_some_and(|p| p.approx_eq(v(0.0, -47.0), EPS)), "{p:?}");
    }

    #[test]
    fn outline_on_line_goes_outward() {
        let o = [outline(OutlineKind::Rect, v(0.0, 0.0), v(100.0, 50.0), 4.0)];

        let p = snap_outline(v(40.0, 0.0), &o, 8.0, 2.0);

        assert!(p.is_some_and(|p| p.approx_eq(v(40.0, -3.0), EPS)), "{p:?}");
    }

    #[test]
    fn outline_out_of_tolerance_is_none() {
        let o = [circle_outline(Vec2::ZERO, 50.0, 4.0)];

        // 20 from the outline: beyond tolerance 8 + offset 3.
        assert_eq!(snap_outline(v(70.0, 0.0), &o, 8.0, 2.0), None);
        assert_eq!(snap_outline(v(70.0, 0.0), &[], 8.0, 2.0), None);
    }

    // T20 AC-3

    /// Circle of radius 50 centred on (150, 150): anchors at 100, 150, 200.
    fn node() -> Targets {
        targets(&[ellipse(v(100.0, 100.0), v(200.0, 200.0))])
    }

    /// Where a point `p` near the node lands: on the radius 50 + 1 (half
    /// of each 1-unit stroke) through `p`.
    fn on_node(p: Vec2) -> Vec2 {
        let c = v(150.0, 150.0);
        let d = p - c;
        c + d * (51.0 / d.length())
    }

    #[test]
    fn alignment_beats_outline() {
        // Arrange: x = 103 is 3 from the node's left anchor x = 100 and
        // within outline reach of the circle.
        let t = node();

        // Act
        let snapped = snap_drag(
            v(-300.0, 400.0),
            v(103.0, 130.0),
            DragKind::Point,
            SMART,
            &t,
            &Camera::default(),
            1.0,
        );

        // Assert: x aligned, the outline did not pull the point.
        assert!(snapped.point.approx_eq(v(100.0, 130.0), EPS), "{snapped:?}");
    }

    #[test]
    fn outline_beats_round() {
        // Arrange: a 112 × 113 box, round would make it 113 × 113.
        let t = node();
        let end = v(112.0, 113.0);

        // Act
        let snapped = snap_drag(
            Vec2::ZERO,
            end,
            DragKind::Box,
            SMART,
            &t,
            &Camera::default(),
            1.0,
        );

        // Assert
        assert!(
            snapped.point.approx_eq(on_node(end), EPS),
            "{snapped:?} vs {:?}",
            on_node(end)
        );
    }

    #[test]
    fn outline_snaps_line_end_to_circle() {
        let t = node();
        let end = v(190.0, 190.0);

        let snapped = snap_drag(
            v(400.0, 300.0),
            end,
            DragKind::Point,
            SMART,
            &t,
            &Camera::default(),
            1.0,
        );

        assert!(snapped.point.approx_eq(on_node(end), EPS), "{snapped:?}");
    }

    #[test]
    fn outline_snaps_box_corner() {
        // Arrange: x = 93 is 7 from the side x = 100 (no alignment, within
        // 8 + 1), y = 40 is far from 0, 25 and 50.
        let t = targets(&[rect(v(100.0, 0.0), v(200.0, 50.0))]);

        // Act
        let snapped = snap_drag(
            v(-100.0, 200.0),
            v(93.0, 40.0),
            DragKind::Box,
            SMART,
            &t,
            &Camera::default(),
            1.0,
        );

        // Assert: the corner sits just left of the side.
        assert!(snapped.point.approx_eq(v(99.0, 40.0), EPS), "{snapped:?}");
    }

    #[test]
    fn outline_snaps_start_point() {
        let t = node();
        let p = v(190.0, 190.0);

        let start = snap_point(p, SMART, &t, &Camera::default(), 1.0);
        let gridded = snap_point(p, GRID, &t, &Camera::default(), 1.0);

        assert!(start.approx_eq(on_node(p), EPS), "{start:?}");
        assert!(
            gridded.approx_eq(snap_to_grid(p, GRID_STEP), EPS),
            "{gridded:?}"
        );
    }

    // T20 AC-4

    #[test]
    fn outline_snap_marks_point() {
        // Arrange: zoom 2, so the 8 px mark is 4 world units per axis.
        let t = node();
        let camera = Camera::new(Vec2::ZERO, 2.0);
        let end = v(188.0, 188.0);

        // Act
        let snapped = snap_drag(
            v(400.0, 300.0),
            end,
            DragKind::Point,
            SMART,
            &t,
            &camera,
            1.0,
        );
        let missed = snap_drag(
            v(400.0, 300.0),
            v(260.0, 260.0),
            DragKind::Point,
            SMART,
            &t,
            &camera,
            1.0,
        );

        // Assert: an × of two diagonals through the point.
        let p = snapped.point;
        let h = v(2.0, 2.0);
        let mirrored = v(2.0, -2.0);
        let has = |a: Vec2, b: Vec2| {
            snapped.guides.iter().any(|&[ga, gb]| {
                (ga.approx_eq(a, EPS) && gb.approx_eq(b, EPS))
                    || (ga.approx_eq(b, EPS) && gb.approx_eq(a, EPS))
            })
        };
        assert!(p.distance(v(150.0, 150.0)) > 50.0, "{snapped:?}");
        assert!(has(p - h, p + h), "{snapped:?}");
        assert!(has(p - mirrored, p + mirrored), "{snapped:?}");
        assert!(missed.guides.is_empty(), "{missed:?}");
    }

    // T20 AC-5

    #[test]
    fn outline_respects_overrides() {
        // Arrange: a node in the document, smart snap on.
        let mut doc = Document::new();
        let mut history = History::new();
        let tx = tx_insert(&mut doc, [ellipse(v(100.0, 100.0), v(200.0, 200.0))]);
        assert!(history.commit(&mut doc, tx).is_ok());
        let camera = Camera::default();
        let mut style = DrawStyle::default();
        style.helpers.smart_snap = true;
        style.width_px = 1.0;
        let view = ToolView {
            doc: &doc,
            camera: &camera,
            selection: &[],
            tool: Tool::Arrow,
            style,
            smoothing: SmoothingLevel::Medium,
            cursor: Vec2::ZERO,
        };
        let p = v(190.0, 190.0);
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let shift = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        let start = v(400.0, 300.0);

        // Act
        let snapped = snap_end(start, p, DragKind::Point, Modifiers::NONE, &view);
        let raw = snap_end(start, p, DragKind::Point, alt, &view);
        let constrained = snap_end(start, p, DragKind::Point, shift, &view);

        // Assert
        assert!(snapped.point.approx_eq(on_node(p), EPS), "{snapped:?}");
        assert!(snap_start(p, Modifiers::NONE, &view).approx_eq(on_node(p), EPS));
        assert!(raw.point.approx_eq(p, EPS) && raw.guides.is_empty());
        assert!(constrained.point.approx_eq(p, EPS) && constrained.guides.is_empty());
        assert!(snap_start(p, alt, &view).approx_eq(p, EPS));
        assert!(snap_start(p, shift, &view).approx_eq(p, EPS));
    }

    // T20 AC-1 (properties) and AC-6

    fn any_kind() -> impl Strategy<Value = OutlineKind> {
        prop_oneof![
            Just(OutlineKind::Rect),
            Just(OutlineKind::Ellipse),
            (0_u32..70, 0_u32..70).prop_map(|(cols, rows)| OutlineKind::Grid { cols, rows }),
        ]
    }

    // AC-6

    fn any_coord() -> impl Strategy<Value = f32> {
        prop_oneof![
            -1.0e4_f32..1.0e4,
            prop::num::f32::NORMAL,
            Just(f32::MAX),
            Just(f32::MIN),
            Just(0.0),
        ]
    }

    fn any_point() -> impl Strategy<Value = Vec2> {
        (any_coord(), any_coord()).prop_map(|(x, y)| Vec2::new(x, y))
    }

    fn any_shape() -> impl Strategy<Value = Shape> {
        (
            any_point(),
            any_point(),
            0_u8..4,
            1_u32..70,
            1_u32..70,
            any_coord(),
        )
            .prop_map(|(a, b, kind, cols, rows, width)| {
                let style = Style { width, ..STYLE };
                match kind {
                    0 => Shape::Rect {
                        a,
                        b,
                        style,
                        fill: None,
                        label: None,
                        text: None,
                    },
                    1 => line(a, b),
                    2 => Shape::Ellipse {
                        a,
                        b,
                        style,
                        fill: None,
                        label: None,
                        text: None,
                    },
                    _ => Shape::Grid {
                        a,
                        b,
                        cols,
                        rows,
                        style,
                        axes: false,
                        fills: Vec::new(),
                        texts: Vec::new(),
                    },
                }
            })
    }

    fn any_snaps() -> impl Strategy<Value = Snaps> {
        (any::<bool>(), any::<bool>()).prop_map(|(grid, smart)| Snaps { grid, smart })
    }

    proptest! {
        #[test]
        fn snap_is_finite_for_any_input(
            start in any_point(),
            end in any_point(),
            shapes in proptest::collection::vec(any_shape(), 0..6),
            snaps in any_snaps(),
            boxed in any::<bool>(),
            zoom in ZOOM_MIN..ZOOM_MAX,
            width in any_coord(),
        ) {
            let t = Targets::from_shapes(&shapes);
            let camera = Camera::new(Vec2::ZERO, zoom);
            let kind = if boxed { DragKind::Box } else { DragKind::Point };

            let s = snap_point(start, snaps, &t, &camera, width);
            let snapped = snap_drag(s, end, kind, snaps, &t, &camera, width);

            prop_assert!(s.is_finite(), "{s:?}");
            prop_assert!(snapped.point.is_finite(), "{snapped:?}");
            prop_assert!(snapped.guides.iter().all(|[a, b]| a.is_finite() && b.is_finite()));
            if !snaps.grid && !snaps.smart {
                prop_assert_eq!(s, start);
                prop_assert_eq!(snapped.point, end);
            }
        }

        #[test]
        fn outline_ellipse_point_lies_on_ellipse(
            a in 1.0_f32..500.0,
            b in 1.0_f32..500.0,
            x in -1000.0_f32..1000.0,
            y in -1000.0_f32..1000.0,
        ) {
            let o = outline(OutlineKind::Ellipse, v(-a, -b), v(a, b), 1.0);

            let q = o.nearest(v(x, y));

            prop_assert!((on_ellipse(q.point, a, b) - 1.0).abs() <= 1e-3, "{q:?}");
            prop_assert!((q.normal.length() - 1.0).abs() <= 1e-3, "{q:?}");
        }

        #[test]
        fn outline_ellipse_is_nearest_sampled_point(
            a in 1.0_f32..500.0,
            b in 1.0_f32..500.0,
            x in -1000.0_f32..1000.0,
            y in -1000.0_f32..1000.0,
        ) {
            let o = outline(OutlineKind::Ellipse, v(-a, -b), v(a, b), 1.0);
            let p = v(x, y);

            let d = o.nearest(p).point.distance(p);

            let best = (0..360)
                .map(|i| {
                    let t = (i as f32).to_radians();
                    v(a * t.cos(), b * t.sin()).distance(p)
                })
                .fold(f32::INFINITY, f32::min);
            prop_assert!(d <= best + 1e-3 * a.max(b), "{d} > {best}");
        }

        #[test]
        fn outline_is_finite_for_any_input(
            kind in any_kind(),
            a in any_point(),
            b in any_point(),
            p in any_point(),
            width in any_coord(),
            drag_width in any_coord(),
        ) {
            let o = outline(kind, a, b, width);

            let q = o.nearest(p);
            let snapped = snap_outline(p, &[o], 8.0, drag_width);

            prop_assert!(q.point.is_finite() && q.normal.is_finite(), "{q:?}");
            prop_assert!(snapped.is_none_or(Vec2::is_finite), "{snapped:?}");
        }

        #[test]
        fn grid_snap_is_finite_for_any_input(p in any_point(), step in any::<f32>()) {
            let snapped = snap_to_grid(p, step);

            prop_assert!(snapped.is_finite());
        }

        #[test]
        fn grid_snap_moves_at_most_half_a_step(x in -1.0e4_f32..1.0e4, y in -1.0e4_f32..1.0e4) {
            let p = Vec2::new(x, y);

            let snapped = snap_to_grid(p, GRID_STEP);

            prop_assert!((snapped.x - x).abs() <= GRID_STEP / 2.0 + EPS);
            prop_assert!((snapped.y - y).abs() <= GRID_STEP / 2.0 + EPS);
        }
    }
}
