//! Vector shapes with bounds, hit-testing and translation.
//!
//! The document is an ordered list of [`Shape`]s in world coordinates
//! (ADR-0004, amended by ADR-T16-1 with grids and labels, by ADR-T29-1
//! with text blocks and by ADR-T31-1 with text in shapes and grid cells). Widths are world units (ADR-0013). Every query here is total:
//! non-finite input never panics, a non-finite query point never hits and is
//! never contained.

use std::sync::Arc;

use crate::core::background::PageSource;
use crate::core::geom::{Aabb, Vec2, distance_to_segment};
use crate::core::image::{Crop, ImageData};
use crate::core::palette::ColorId;
use crate::core::snapshot::MAX_TEXT_SIZE;
use crate::core::text_layout;

/// Arrow head length per unit of stroke width. The head has no absolute
/// minimum, so it keeps its proportion to the shaft at any zoom.
pub const ARROW_HEAD_LENGTH_PER_WIDTH: f32 = 4.0;

/// Half the width of the arrow head base, as a fraction of the head length.
pub const ARROW_HEAD_HALF_WIDTH_RATIO: f32 = 0.5;

/// Most columns or rows a [`Shape::Grid`] can have.
pub const GRID_MAX_CELLS: u32 = 64;

/// Fraction of a shape's or cell's box (an ellipse's inscribed rectangle)
/// that its text may use, per axis, about the centre (ADR-T31-1).
pub const SHAPE_TEXT_FILL: f32 = 0.8;

/// Smallest size, in world units, that a resize leaves a shape (ADR-T91-1).
pub const MIN_SCALED_SIZE: f32 = 4.0;

/// Outline style shared by every shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Outline colour.
    pub color: ColorId,
    /// Outline width in world units.
    pub width: f32,
}

/// A vector shape in world coordinates.
///
/// For [`Shape::Rect`], [`Shape::Ellipse`] and [`Shape::Grid`], `a` and `b`
/// are opposite corners of the bounding box, in any order.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Freehand polyline.
    Stroke {
        /// Polyline vertices in drawing order.
        points: Vec<Vec2>,
        /// Width factor of each point, multiplying `style.width`; `None`
        /// for a stroke drawn without pressure (ADR-T35-2).
        widths: Option<Vec<f32>>,
        /// Outline style.
        style: Style,
    },
    /// Straight segment from `a` to `b`.
    Line {
        /// Start point.
        a: Vec2,
        /// End point.
        b: Vec2,
        /// Outline style.
        style: Style,
    },
    /// Segment from `a` to `b` with a filled head at `b`.
    Arrow {
        /// Tail.
        a: Vec2,
        /// Tip (where the head is drawn).
        b: Vec2,
        /// Outline style.
        style: Style,
    },
    /// Axis-aligned rectangle.
    Rect {
        /// One corner.
        a: Vec2,
        /// The opposite corner.
        b: Vec2,
        /// Outline style.
        style: Style,
        /// Interior colour, if filled.
        fill: Option<ColorId>,
        /// Number drawn centred inside, if any.
        label: Option<u32>,
        /// Text drawn centred inside instead of the label (ADR-T31-1).
        text: Option<ShapeText>,
    },
    /// Axis-aligned ellipse inscribed in the box spanned by `a` and `b`.
    Ellipse {
        /// One corner of the bounding box.
        a: Vec2,
        /// The opposite corner of the bounding box.
        b: Vec2,
        /// Outline style.
        style: Style,
        /// Interior colour, if filled.
        fill: Option<ColorId>,
        /// Number drawn centred inside, if any.
        label: Option<u32>,
        /// Text drawn centred inside instead of the label (ADR-T31-1).
        text: Option<ShapeText>,
    },
    /// `cols × rows` uniform cells in the box spanned by `a` and `b`.
    ///
    /// An open shape: it has no interior and is never filled.
    Grid {
        /// One corner.
        a: Vec2,
        /// The opposite corner.
        b: Vec2,
        /// Number of columns, in `1..=GRID_MAX_CELLS`.
        cols: u32,
        /// Number of rows, in `1..=GRID_MAX_CELLS`.
        rows: u32,
        /// Outline style.
        style: Style,
        /// Draws 0-based column and row indices outside the grid, starting
        /// at corner `a` (ADR-T18-3).
        axes: bool,
        /// Filled cells, sorted by `(row, col)`, at most one per cell, all
        /// inside `cols × rows` (ADR-T21-1).
        fills: Vec<CellFill>,
        /// Cell texts, sorted by `(row, col)`, at most one per cell, all
        /// inside `cols × rows` (ADR-T31-1).
        texts: Vec<CellText>,
    },
    /// A block of text, laid out on a monospaced grid by
    /// [`text_layout`] (ADR-T29-1).
    ///
    /// An open shape: it is never filled, and it is hit anywhere inside its
    /// box.
    Text {
        /// Top-left corner of the block.
        origin: Vec2,
        /// The text; lines are separated by `\n`.
        text: String,
        /// Font size (em height) in world units.
        size: f32,
        /// `color` is the text colour; `width` is unused (0).
        style: Style,
    },
    /// An image in a box (ADR-T255-1).
    ///
    /// An open shape: it has no outline, fill, number or text, and it is hit
    /// anywhere inside its box.
    Image {
        /// Top-left corner of the box.
        a: Vec2,
        /// Bottom-right corner of the box.
        b: Vec2,
        /// The image, shared by the copies of the shape.
        data: ImageData,
        /// The part of the image that fills the box.
        crop: Crop,
        /// Whether the image is shown as dark paper.
        dark: bool,
        /// The file and page the image was made from, if known.
        source: Option<Arc<PageSource>>,
    },
}

/// The fill of one grid cell; cells are counted from corner `a` toward `b`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellFill {
    /// 0-based column.
    pub col: u32,
    /// 0-based row.
    pub row: u32,
    /// Fill colour.
    pub color: ColorId,
}

/// Text inside a rectangle, an ellipse or a grid cell (ADR-T31-1): never
/// blank, drawn centred in the shape's text frame at `size`, or smaller
/// when it does not fit.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeText {
    /// The text: lines split on `\n`, `$…$` formulas typeset.
    pub text: String,
    /// Largest font size (em height) in world units; finite and positive.
    pub size: f32,
}

impl ShapeText {
    /// `text` at `size`; `None` if `text` is blank (empty or whitespace)
    /// or `size` is not finite and positive.
    #[must_use]
    pub fn new(text: String, size: f32) -> Option<Self> {
        let sized = size.is_finite() && size > 0.0;
        (sized && !text.trim().is_empty()).then_some(Self { text, size })
    }
}

/// The text of one grid cell; cells are counted from corner `a` toward
/// `b`.
#[derive(Debug, Clone, PartialEq)]
pub struct CellText {
    /// 0-based column.
    pub col: u32,
    /// 0-based row.
    pub row: u32,
    /// The text.
    pub content: ShapeText,
}

/// Where a shape holds text: its own interior or one grid cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextSlot {
    /// The interior of a rectangle or an ellipse.
    Shape,
    /// Cell `(col, row)` of a grid.
    Cell {
        /// 0-based column.
        col: u32,
        /// 0-based row.
        row: u32,
    },
}

/// A move between the cells of a grid, as seen on screen (ADR-T31-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellStep {
    /// The next cell in reading order (left to right, top to bottom),
    /// wrapping from the last cell to the first.
    Next,
    /// The previous cell in reading order, wrapping from the first cell to
    /// the last.
    Prev,
    /// The cell below; none from the bottom row.
    Down,
    /// The cell above; none from the top row.
    Up,
}

/// Text of a shape placed for drawing: a text block at `origin` and `size`
/// fitted into its frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedText<'a> {
    /// Top-left corner of the laid-out block, world units.
    pub origin: Vec2,
    /// The text.
    pub text: &'a str,
    /// Font size it is drawn at, world units.
    pub size: f32,
}

/// One axis index of a grid with [`Shape::Grid::axes`]: the 0-based column
/// or row `index` and the world box it is drawn centred in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisLabel {
    /// 0-based column or row index.
    pub index: u32,
    /// World box outside the grid, one cell in size.
    pub rect: Aabb,
}

impl Shape {
    /// Estimated heap bytes this shape holds, by capacity: stroke points
    /// and widths, texts, grid fills and cell texts. The inline size of the
    /// shape itself is not included (ADR-T49-1).
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        let text = |t: &Option<ShapeText>| t.as_ref().map_or(0, |t| t.text.capacity());
        match self {
            Self::Stroke { points, widths, .. } => {
                points.capacity() * size_of::<Vec2>()
                    + widths
                        .as_ref()
                        .map_or(0, |w| w.capacity() * size_of::<f32>())
            }
            Self::Line { .. } | Self::Arrow { .. } => 0,
            Self::Rect { text: t, .. } | Self::Ellipse { text: t, .. } => text(t),
            Self::Grid { fills, texts, .. } => {
                fills.capacity() * size_of::<CellFill>()
                    + texts.capacity() * size_of::<CellText>()
                    + texts
                        .iter()
                        .map(|cell| cell.content.text.capacity())
                        .sum::<usize>()
            }
            Self::Text { text, .. } => text.capacity(),
            Self::Image { data, source, .. } => {
                let name = source.as_ref().map_or(0, |source| source.name.len());
                data.png_bytes().len() + name
            }
        }
    }

    /// The outline style.
    #[must_use]
    pub fn style(&self) -> Style {
        match self {
            Self::Stroke { style, .. }
            | Self::Line { style, .. }
            | Self::Arrow { style, .. }
            | Self::Rect { style, .. }
            | Self::Ellipse { style, .. }
            | Self::Grid { style, .. }
            | Self::Text { style, .. } => *style,
            // Nothing is drawn with it.
            Self::Image { .. } => Style {
                color: ColorId::INK,
                width: 0.0,
            },
        }
    }

    /// The fill colour; always `None` for open shapes.
    #[must_use]
    pub fn fill(&self) -> Option<ColorId> {
        match self {
            Self::Rect { fill, .. } | Self::Ellipse { fill, .. } => *fill,
            Self::Stroke { .. }
            | Self::Line { .. }
            | Self::Arrow { .. }
            | Self::Grid { .. }
            | Self::Text { .. }
            | Self::Image { .. } => None,
        }
    }

    /// The label; always `None` for shapes other than [`Shape::Rect`] and
    /// [`Shape::Ellipse`].
    #[must_use]
    pub fn label(&self) -> Option<u32> {
        match self {
            Self::Rect { label, .. } | Self::Ellipse { label, .. } => *label,
            Self::Stroke { .. }
            | Self::Line { .. }
            | Self::Arrow { .. }
            | Self::Grid { .. }
            | Self::Text { .. }
            | Self::Image { .. } => None,
        }
    }

    /// The largest width factor of a stroke with widths; `1` for every
    /// other shape (ADR-T35-2).
    #[must_use]
    pub fn max_width_factor(&self) -> f32 {
        let Self::Stroke {
            widths: Some(widths),
            ..
        } = self
        else {
            return 1.0;
        };
        let max = widths.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        if max.is_finite() && max > 0.0 {
            max
        } else {
            1.0
        }
    }

    /// `true` for shapes with an interior ([`Shape::Rect`], [`Shape::Ellipse`]).
    #[must_use]
    pub fn is_closed(&self) -> bool {
        matches!(self, Self::Rect { .. } | Self::Ellipse { .. })
    }

    /// Bounding box including half the outline width (and the arrow head).
    /// A text block's box is its layout box (ADR-T29-1).
    ///
    /// A stroke with no finite point gives the zero-size box at the origin.
    #[must_use]
    pub fn bounds(&self) -> Aabb {
        let geometry = match self {
            Self::Text {
                origin, text, size, ..
            } => return text_layout::bounds(*origin, text, *size),
            Self::Stroke { points, .. } => match Aabb::from_points(points) {
                Some(b) => b,
                None => return Aabb::from_corners(Vec2::ZERO, Vec2::ZERO),
            },
            Self::Arrow { a, b, style } => {
                let [tip, left, right] = arrow_head(*a, *b, style.width);
                Aabb::from_corners(*a, *b)
                    .union(&Aabb::from_corners(left, right))
                    .union(&Aabb::from_corners(tip, tip))
            }
            Self::Line { a, b, .. }
            | Self::Rect { a, b, .. }
            | Self::Ellipse { a, b, .. }
            | Self::Image { a, b, .. }
            | Self::Grid {
                a, b, axes: false, ..
            } => Aabb::from_corners(*a, *b),
            // The index bands lie one cell beyond `a`, away from `b`.
            Self::Grid {
                a,
                b,
                cols,
                rows,
                axes: true,
                ..
            } => {
                let (cols, rows) = (clamp_cells(*cols) as f32, clamp_cells(*rows) as f32);
                let cell = Vec2::new((b.x - a.x) / cols, (b.y - a.y) / rows);
                Aabb::from_corners(*a, *b).union(&Aabb::from_corners(*a - cell, *a - cell))
            }
        };
        geometry.expand(half_width(self.style().width * self.max_width_factor()))
    }

    /// Whether this is an image.
    #[must_use]
    pub const fn is_image(&self) -> bool {
        matches!(self, Self::Image { .. })
    }

    /// Whether both are images with the same buffer in memory.
    #[must_use]
    pub fn shares_image(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Image { data, .. }, Self::Image { data: other, .. }) => data.shares(other),
            _ => false,
        }
    }

    /// `true` if `p` is within `tol + width / 2` of the outline, or inside a
    /// filled closed shape.
    ///
    /// Ellipse outlines use the gradient-normalised distance estimate, exact on
    /// the axes and on the outline itself.
    #[must_use]
    pub fn hit(&self, p: Vec2, tol: f32) -> bool {
        self.hit_outline(p, tol) || (self.fill().is_some() && self.contains(p))
    }

    /// [`Shape::hit`] without the filled-interior rule: only the outline
    /// counts.
    #[must_use]
    pub fn hit_outline(&self, p: Vec2, tol: f32) -> bool {
        let reach = tol + half_width(self.style().width * self.max_width_factor());
        if !p.is_finite() || !reach.is_finite() || !self.bounds().expand(tol).contains(p) {
            return false;
        }
        match self {
            Self::Stroke { points, .. } => match points.as_slice() {
                [] => false,
                [only] => p.distance(*only) <= reach,
                _ => points
                    .windows(2)
                    .any(|w| distance_to_segment(p, w[0], w[1]) <= reach),
            },
            Self::Line { a, b, .. } => distance_to_segment(p, *a, *b) <= reach,
            Self::Arrow { a, b, style } => {
                let head = arrow_head(*a, *b, style.width);
                distance_to_segment(p, *a, *b) <= reach
                    || point_in_triangle(p, head)
                    || polygon_edge_distance(p, &head) <= reach
            }
            Self::Rect { a, b, .. } => {
                let r = Aabb::from_corners(*a, *b);
                let corners = [
                    r.min,
                    Vec2::new(r.max.x, r.min.y),
                    r.max,
                    Vec2::new(r.min.x, r.max.y),
                ];
                polygon_edge_distance(p, &corners) <= reach
            }
            Self::Ellipse { a, b, .. } => ellipse_outline_distance(p, *a, *b) <= reach,
            Self::Grid {
                a, b, cols, rows, ..
            } => grid_lines(*a, *b, *cols, *rows)
                .any(|[start, end]| distance_to_segment(p, start, end) <= reach),
            // Already inside the box grown by `tol`: text and images are solid.
            Self::Text { .. } | Self::Image { .. } => true,
        }
    }

    /// `true` if `p` lies inside the geometry of a closed shape (boundary
    /// inclusive, outline width and fill ignored). Open shapes contain nothing.
    #[must_use]
    pub fn contains(&self, p: Vec2) -> bool {
        if !p.is_finite() {
            return false;
        }
        match self {
            Self::Rect { a, b, .. } => Aabb::from_corners(*a, *b).contains(p),
            Self::Ellipse { a, b, .. } => {
                let (center, radii) = ellipse_frame(*a, *b);
                if radii.x <= 0.0 || radii.y <= 0.0 {
                    return false;
                }
                let q = p - center;
                let (u, w) = (q.x / radii.x, q.y / radii.y);
                u * u + w * w <= 1.0
            }
            Self::Stroke { .. }
            | Self::Line { .. }
            | Self::Arrow { .. }
            | Self::Grid { .. }
            | Self::Text { .. }
            | Self::Image { .. } => false,
        }
    }

    /// Moves every point by `delta`.
    pub fn translate(&mut self, delta: Vec2) {
        match self {
            Self::Stroke { points, .. } => {
                for point in points {
                    *point += delta;
                }
            }
            Self::Line { a, b, .. }
            | Self::Arrow { a, b, .. }
            | Self::Rect { a, b, .. }
            | Self::Ellipse { a, b, .. }
            | Self::Grid { a, b, .. }
            | Self::Image { a, b, .. } => {
                *a += delta;
                *b += delta;
            }
            Self::Text { origin, .. } => *origin += delta,
        }
    }

    /// The box a resize scales: the shape's own points and corners, leaving
    /// out the outline, arrow heads and grid index bands; the layout box
    /// of a text block (ADR-T91-1).
    #[must_use]
    pub fn geometry_bounds(&self) -> Aabb {
        match self {
            Self::Text { .. } => self.bounds(),
            Self::Stroke { points, .. } => Aabb::from_points(points)
                .unwrap_or_else(|| Aabb::from_corners(Vec2::ZERO, Vec2::ZERO)),
            Self::Line { a, b, .. }
            | Self::Arrow { a, b, .. }
            | Self::Rect { a, b, .. }
            | Self::Ellipse { a, b, .. }
            | Self::Grid { a, b, .. }
            | Self::Image { a, b, .. } => Aabb::from_corners(*a, *b),
        }
    }

    /// The smallest factor per axis that a resize may apply to this shape
    /// so that it does not become smaller than [`MIN_SCALED_SIZE`]; `0` on
    /// an axis that sets no limit, `1` on one that cannot shrink
    /// (ADR-T91-1).
    #[must_use]
    pub fn min_scale(&self) -> Vec2 {
        let geometry = self.geometry_bounds();
        let (w, h) = (geometry.width(), geometry.height());
        match self {
            Self::Text { size, .. } => {
                let floor = side_floor(*size);
                Vec2::new(floor, floor)
            }
            Self::Stroke { .. } | Self::Line { .. } | Self::Arrow { .. } if w >= h => {
                Vec2::new(side_floor(w), 0.0)
            }
            Self::Stroke { .. } | Self::Line { .. } | Self::Arrow { .. } => {
                Vec2::new(0.0, side_floor(h))
            }
            Self::Rect { .. } | Self::Ellipse { .. } | Self::Grid { .. } => {
                Vec2::new(side_floor(w), side_floor(h))
            }
            // Both sides take the same factor.
            Self::Image { .. } => {
                let floor = side_floor(w.min(h));
                Vec2::new(floor, floor)
            }
        }
    }

    /// A copy scaled about `pivot` by `sx` and `sy`: points and box corners
    /// follow, and the size of text and both sides of an image take the
    /// smaller factor. Stroke widths do not change. `None` if a factor is not finite and positive or the
    /// result would not be finite (ADR-T91-1).
    #[must_use]
    pub fn scaled_about(&self, pivot: Vec2, sx: f32, sy: f32) -> Option<Self> {
        let usable = |s: f32| s.is_finite() && s > 0.0;
        if !usable(sx) || !usable(sy) || !pivot.is_finite() {
            return None;
        }
        let factor = sx.min(sy);
        // An image is never stretched.
        let (sx, sy) = if matches!(self, Self::Image { .. }) {
            (factor, factor)
        } else {
            (sx, sy)
        };
        let map = |p: Vec2| {
            Vec2::new(
                pivot.x + (p.x - pivot.x) * sx,
                pivot.y + (p.y - pivot.y) * sy,
            )
        };
        let mut out = self.clone();
        match &mut out {
            Self::Stroke { points, .. } => {
                for point in points {
                    *point = map(*point);
                }
            }
            Self::Line { a, b, .. } | Self::Arrow { a, b, .. } | Self::Image { a, b, .. } => {
                *a = map(*a);
                *b = map(*b);
            }
            Self::Rect { a, b, text, .. } | Self::Ellipse { a, b, text, .. } => {
                *a = map(*a);
                *b = map(*b);
                if let Some(text) = text {
                    text.size = scaled_text_size(text.size, factor);
                }
            }
            Self::Grid { a, b, texts, .. } => {
                *a = map(*a);
                *b = map(*b);
                for cell in texts {
                    cell.content.size = scaled_text_size(cell.content.size, factor);
                }
            }
            Self::Text { origin, size, .. } => {
                *origin = map(*origin);
                *size = scaled_text_size(*size, factor);
            }
        }
        out.is_finite().then_some(out)
    }

    /// Returns the shape with its fill set to `fill`; open shapes are
    /// returned unchanged.
    #[must_use]
    pub fn with_fill(mut self, fill: Option<ColorId>) -> Self {
        if let Self::Rect { fill: f, .. } | Self::Ellipse { fill: f, .. } = &mut self {
            *f = fill;
        }
        self
    }

    /// Returns the shape with its label set to `label`; shapes other than
    /// [`Shape::Rect`] and [`Shape::Ellipse`] are returned unchanged. A
    /// shape holding text is never numbered: text wins (ADR-T52-1).
    #[must_use]
    pub fn with_label(mut self, label: Option<u32>) -> Self {
        if let Self::Rect { label: l, text, .. } | Self::Ellipse { label: l, text, .. } = &mut self
            && (label.is_none() || text.is_none())
        {
            *l = label;
        }
        self
    }

    /// The cell `(col, row)` of a grid that `p` lies in (box boundary
    /// inclusive), counted from `a`; `None` outside, for a non-finite `p` or
    /// for other shapes.
    #[must_use]
    pub fn grid_cell_at(&self, p: Vec2) -> Option<(u32, u32)> {
        let Self::Grid {
            a, b, cols, rows, ..
        } = *self
        else {
            return None;
        };
        if !p.is_finite() || !Aabb::from_corners(a, b).contains(p) {
            return None;
        }
        // Fraction of the way from `a` to `b`, in 0..=1 inside the box.
        // A zero-size side gives 0 / 0: treat it as the first cell.
        let along = |p: f32, a: f32, b: f32| {
            let t = (p - a) / (b - a);
            if t.is_finite() { t } else { 0.0 }
        };
        let index = |t: f32, n: u32| ((t * n as f32) as u32).min(n - 1);
        let (cols, rows) = (clamp_cells(cols), clamp_cells(rows));
        Some((
            index(along(p.x, a.x, b.x), cols),
            index(along(p.y, a.y, b.y), rows),
        ))
    }

    /// This grid with `cols` columns and `rows` rows added (negative:
    /// removed), the size clamped to `1..=GRID_MAX_CELLS`.
    ///
    /// The cell size stays and the box changes at its right and bottom
    /// edges; the remaining cells keep their place in the world and the
    /// cells past the new edges are dropped (ADR-T85-1). `None` for other
    /// shapes, when the size would not change, or when a coordinate would
    /// stop being finite.
    #[must_use]
    pub fn grid_stepped(&self, cols: i32, rows: i32) -> Option<Self> {
        let Self::Grid {
            cols: old_cols,
            rows: old_rows,
            ..
        } = *self
        else {
            return None;
        };
        let (new_cols, new_rows) = (stepped_cells(old_cols, cols), stepped_cells(old_rows, rows));
        if (new_cols, new_rows) == (old_cols, old_rows) {
            return None;
        }
        let mut stepped = self.clone();
        if let Self::Grid {
            a,
            b,
            cols,
            rows,
            fills,
            texts,
            ..
        } = &mut stepped
        {
            let shift_col = step_axis(&mut a.x, &mut b.x, old_cols, new_cols);
            let shift_row = step_axis(&mut a.y, &mut b.y, old_rows, new_rows);
            (*cols, *rows) = (new_cols, new_rows);
            let keep = |col: &mut u32, row: &mut u32| {
                move_cell(col, shift_col, new_cols) && move_cell(row, shift_row, new_rows)
            };
            fills.retain_mut(|f| keep(&mut f.col, &mut f.row));
            texts.retain_mut(|t| keep(&mut t.col, &mut t.row));
        }
        let bounds = stepped.bounds();
        (stepped.is_finite() && bounds.min.is_finite() && bounds.max.is_finite()).then_some(stepped)
    }

    /// The cell fills of a grid, sorted by `(row, col)`; empty for other
    /// shapes.
    #[must_use]
    pub fn cell_fills(&self) -> &[CellFill] {
        match self {
            Self::Grid { fills, .. } => fills,
            Self::Stroke { .. }
            | Self::Line { .. }
            | Self::Arrow { .. }
            | Self::Rect { .. }
            | Self::Ellipse { .. }
            | Self::Text { .. }
            | Self::Image { .. } => &[],
        }
    }

    /// The fill colour of cell `(col, row)` of a grid, if any.
    #[must_use]
    pub fn cell_fill(&self, col: u32, row: u32) -> Option<ColorId> {
        let fills = self.cell_fills();
        fills
            .binary_search_by_key(&(row, col), |f| (f.row, f.col))
            .ok()
            .map(|i| fills[i].color)
    }

    /// Returns the shape with cell `(col, row)` filled with `fill`, or
    /// cleared for `None`. Other shapes and cells outside the grid are
    /// returned unchanged.
    #[must_use]
    pub fn with_cell_fill(mut self, col: u32, row: u32, fill: Option<ColorId>) -> Self {
        let Self::Grid {
            cols, rows, fills, ..
        } = &mut self
        else {
            return self;
        };
        if col >= clamp_cells(*cols) || row >= clamp_cells(*rows) {
            return self;
        }
        match (
            fills.binary_search_by_key(&(row, col), |f| (f.row, f.col)),
            fill,
        ) {
            (Ok(i), Some(color)) => fills[i].color = color,
            (Ok(i), None) => {
                fills.remove(i);
            }
            (Err(i), Some(color)) => fills.insert(i, CellFill { col, row, color }),
            (Err(_), None) => {}
        }
        self
    }

    /// The slot of this shape that holds text at world point `p`: the
    /// interior of a rectangle or an ellipse, or the grid cell under `p`;
    /// `None` elsewhere and for other shapes.
    #[must_use]
    pub fn text_slot_at(&self, p: Vec2) -> Option<TextSlot> {
        match self {
            Self::Rect { .. } | Self::Ellipse { .. } => self.contains(p).then_some(TextSlot::Shape),
            Self::Grid { .. } => self
                .grid_cell_at(p)
                .map(|(col, row)| TextSlot::Cell { col, row }),
            Self::Stroke { .. }
            | Self::Line { .. }
            | Self::Arrow { .. }
            | Self::Text { .. }
            | Self::Image { .. } => None,
        }
    }

    /// The slot at world point `p` that may take text: [`Self::text_slot_at`],
    /// except `None` for a numbered rectangle or ellipse, whose number is
    /// its content (ADR-T52-1).
    #[must_use]
    pub fn text_host_at(&self, p: Vec2) -> Option<TextSlot> {
        if self.label().is_some() {
            return None;
        }
        self.text_slot_at(p)
    }

    /// The text in `slot`, if any.
    #[must_use]
    pub fn slot_text(&self, slot: TextSlot) -> Option<&ShapeText> {
        match (self, slot) {
            (Self::Rect { text, .. } | Self::Ellipse { text, .. }, TextSlot::Shape) => {
                text.as_ref()
            }
            (Self::Grid { texts, .. }, TextSlot::Cell { col, row }) => texts
                .binary_search_by_key(&(row, col), |t| (t.row, t.col))
                .ok()
                .map(|i| &texts[i].content),
            _ => None,
        }
    }

    /// Returns the shape with the text in `slot` set to `text`, or cleared
    /// for `None`. A slot the shape does not have (a cell outside the grid,
    /// a cell of a rectangle, the interior of a grid) leaves it unchanged,
    /// and so does text for a numbered rectangle or ellipse (ADR-T52-1).
    #[must_use]
    pub fn with_slot_text(mut self, slot: TextSlot, text: Option<ShapeText>) -> Self {
        match (&mut self, slot) {
            (
                Self::Rect { text: t, label, .. } | Self::Ellipse { text: t, label, .. },
                TextSlot::Shape,
            ) if label.is_none() || text.is_none() => {
                *t = text;
            }
            (
                Self::Grid {
                    cols, rows, texts, ..
                },
                TextSlot::Cell { col, row },
            ) if col < clamp_cells(*cols) && row < clamp_cells(*rows) => {
                match (
                    texts.binary_search_by_key(&(row, col), |t| (t.row, t.col)),
                    text,
                ) {
                    (Ok(i), Some(content)) => texts[i].content = content,
                    (Ok(i), None) => {
                        texts.remove(i);
                    }
                    (Err(i), Some(content)) => texts.insert(i, CellText { col, row, content }),
                    (Err(_), None) => {}
                }
            }
            _ => {}
        }
        self
    }

    /// The cell texts of a grid, sorted by `(row, col)`; empty for other
    /// shapes.
    #[must_use]
    pub fn cell_texts(&self) -> &[CellText] {
        match self {
            Self::Grid { texts, .. } => texts,
            Self::Stroke { .. }
            | Self::Line { .. }
            | Self::Arrow { .. }
            | Self::Rect { .. }
            | Self::Ellipse { .. }
            | Self::Text { .. }
            | Self::Image { .. } => &[],
        }
    }

    /// The world box the text in `slot` is fitted into: the box of a
    /// rectangle, the inscribed rectangle of an ellipse or the grid cell,
    /// scaled by [`SHAPE_TEXT_FILL`] about its centre. `None` for a slot
    /// the shape does not have.
    #[must_use]
    pub fn text_frame(&self, slot: TextSlot) -> Option<Aabb> {
        let area = match (self, slot) {
            (Self::Rect { a, b, .. }, TextSlot::Shape) => Aabb::from_corners(*a, *b),
            (Self::Ellipse { a, b, .. }, TextSlot::Shape) => {
                let (center, radii) = ellipse_frame(*a, *b);
                let half = radii * std::f32::consts::FRAC_1_SQRT_2;
                Aabb::from_corners(center - half, center + half)
            }
            (
                Self::Grid {
                    a, b, cols, rows, ..
                },
                TextSlot::Cell { col, row },
            ) if col < clamp_cells(*cols) && row < clamp_cells(*rows) => {
                grid_cell_rect(*a, *b, *cols, *rows, col, row)
            }
            _ => return None,
        };
        let half = Vec2::new(area.width(), area.height()) * (0.5 * SHAPE_TEXT_FILL);
        let center = area.center();
        Some(Aabb::from_corners(center - half, center + half))
    }

    /// Every text of the shape placed for drawing, fitted and centred in
    /// its frame: the shape's own text, then cell texts in `(row, col)`
    /// order.
    #[must_use]
    pub fn placed_texts(&self) -> Vec<PlacedText<'_>> {
        let own = self
            .slot_text(TextSlot::Shape)
            .map(|t| (TextSlot::Shape, t));
        let cells = self.cell_texts().iter().map(|c| {
            (
                TextSlot::Cell {
                    col: c.col,
                    row: c.row,
                },
                &c.content,
            )
        });
        own.into_iter()
            .chain(cells)
            .filter_map(|(slot, content)| {
                let frame = self.text_frame(slot)?;
                let (origin, size) = text_layout::fit(&content.text, frame, content.size)?;
                Some(PlacedText {
                    origin,
                    text: &content.text,
                    size,
                })
            })
            .collect()
    }

    /// The cell one `step` away from cell `(col, row)` of a grid, in screen
    /// order whatever the corner `a`; `None` when there is none, for a cell
    /// outside the grid or for other shapes.
    #[must_use]
    pub fn grid_cell_step(&self, col: u32, row: u32, step: CellStep) -> Option<(u32, u32)> {
        let Self::Grid {
            a, b, cols, rows, ..
        } = *self
        else {
            return None;
        };
        let (cols, rows) = (clamp_cells(cols), clamp_cells(rows));
        if col >= cols || row >= rows {
            return None;
        }
        // Screen column and row: counted from the left and the top. The
        // mapping is its own inverse.
        let x = |c: u32| if a.x <= b.x { c } else { cols - 1 - c };
        let y = |r: u32| if a.y <= b.y { r } else { rows - 1 - r };
        let (sx, sy) = (x(col), y(row));
        let (sx, sy) = match step {
            CellStep::Next | CellStep::Prev => {
                let n = cols * rows;
                let index = sy * cols + sx;
                let index = if step == CellStep::Next {
                    (index + 1) % n
                } else {
                    (index + n - 1) % n
                };
                (index % cols, index / cols)
            }
            CellStep::Down => (sx, (sy + 1 < rows).then_some(sy + 1)?),
            CellStep::Up => (sx, sy.checked_sub(1)?),
        };
        Some((x(sx), y(sy)))
    }

    /// The axis indices to draw: those of a grid with `axes` on (see
    /// [`grid_axis_labels`]), empty for every other shape.
    #[must_use]
    pub fn axis_labels(&self) -> Vec<AxisLabel> {
        match *self {
            Self::Grid {
                a,
                b,
                cols,
                rows,
                axes: true,
                ..
            } => grid_axis_labels(a, b, cols, rows).collect(),
            Self::Stroke { .. }
            | Self::Line { .. }
            | Self::Arrow { .. }
            | Self::Rect { .. }
            | Self::Ellipse { .. }
            | Self::Grid { .. }
            | Self::Text { .. }
            | Self::Image { .. } => Vec::new(),
        }
    }

    /// `true` iff every coordinate and the width are finite, and so are the
    /// sides of a two-corner shape and the bounds of a grid, whose index
    /// band reaches past its corners (ADR-T199-1). The box of an image must
    /// also have an area, with `a` above and to the left of `b`.
    #[must_use]
    pub fn is_finite(&self) -> bool {
        self.style().width.is_finite()
            && match self {
                Self::Stroke { points, widths, .. } => {
                    points.iter().all(|p| p.is_finite())
                        && widths.as_ref().is_none_or(|widths| {
                            widths.len() == points.len()
                                && widths.iter().all(|w| w.is_finite() && *w > 0.0)
                        })
                }
                Self::Line { a, b, .. }
                | Self::Arrow { a, b, .. }
                | Self::Rect { a, b, .. }
                | Self::Ellipse { a, b, .. } => {
                    a.is_finite() && b.is_finite() && sides_are_finite(*a, *b)
                }
                Self::Grid { a, b, .. } => {
                    a.is_finite()
                        && b.is_finite()
                        && sides_are_finite(*a, *b)
                        && aabb_is_finite(&self.bounds())
                }
                Self::Text { origin, size, .. } => origin.is_finite() && size.is_finite(),
                Self::Image { a, b, .. } => {
                    a.is_finite()
                        && b.is_finite()
                        && sides_are_finite(*a, *b)
                        && a.x < b.x
                        && a.y < b.y
                }
            }
    }
}

/// Smallest factor that keeps a side of length `side` at
/// [`MIN_SCALED_SIZE`]: `0` for a side with no length, `1` for one that is
/// already at or under the minimum.
fn side_floor(side: f32) -> f32 {
    if side <= 0.0 || !side.is_finite() {
        0.0
    } else {
        (MIN_SCALED_SIZE / side).min(1.0)
    }
}

/// `size` times `factor`, at most [`MAX_TEXT_SIZE`]; `size` itself if that
/// is not positive (ADR-T91-2).
fn scaled_text_size(size: f32, factor: f32) -> f32 {
    let scaled = (size * factor).min(MAX_TEXT_SIZE);
    if scaled > 0.0 { scaled } else { size }
}

/// Whether the distance from `a` to `b` is finite on both axes.
fn sides_are_finite(a: Vec2, b: Vec2) -> bool {
    (b - a).is_finite()
}

/// Whether both corners of `b` are finite.
fn aabb_is_finite(b: &Aabb) -> bool {
    b.min.is_finite() && b.max.is_finite()
}

/// The lines of a `cols × rows` grid in the box `a`–`b`: `cols + 1`
/// vertical lines left to right, then `rows + 1` horizontal lines top to
/// bottom, each as `[start, end]`. Dimensions are clamped to
/// `1..=GRID_MAX_CELLS`, so at most `2 * (GRID_MAX_CELLS + 1)` lines.
pub fn grid_lines(a: Vec2, b: Vec2, cols: u32, rows: u32) -> impl Iterator<Item = [Vec2; 2]> {
    let r = Aabb::from_corners(a, b);
    let (cols, rows) = (clamp_cells(cols), clamp_cells(rows));
    let (dx, dy) = (r.width() / cols as f32, r.height() / rows as f32);
    // The last line sits exactly on the far edge, free of rounding drift.
    let at = |min: f32, max: f32, step: f32, n: u32, i: u32| {
        if i == n { max } else { min + step * i as f32 }
    };
    let vertical = (0..=cols).map(move |i| {
        let x = at(r.min.x, r.max.x, dx, cols, i);
        [Vec2::new(x, r.min.y), Vec2::new(x, r.max.y)]
    });
    let horizontal = (0..=rows).map(move |j| {
        let y = at(r.min.y, r.max.y, dy, rows, j);
        [Vec2::new(r.min.x, y), Vec2::new(r.max.x, y)]
    });
    vertical.chain(horizontal)
}

/// The axis indices of a `cols × rows` grid dragged from `a` to `b`:
/// columns `0..cols` counted from `a.x` toward `b.x`, in boxes one cell tall
/// just outside the edge `y = a.y`, then rows `0..rows` counted from `a.y`
/// toward `b.y`, in boxes one cell wide just outside `x = a.x`
/// (ADR-T18-3). Dimensions are clamped like [`grid_lines`].
pub fn grid_axis_labels(a: Vec2, b: Vec2, cols: u32, rows: u32) -> impl Iterator<Item = AxisLabel> {
    let (cols, rows) = (clamp_cells(cols), clamp_cells(rows));
    // Signed cell size: negative when the drag went left or up.
    let cell = Vec2::new((b.x - a.x) / cols as f32, (b.y - a.y) / rows as f32);
    let columns = (0..cols).map(move |i| AxisLabel {
        index: i,
        rect: Aabb::from_corners(
            Vec2::new(a.x + cell.x * i as f32, a.y),
            Vec2::new(a.x + cell.x * (i + 1) as f32, a.y - cell.y),
        ),
    });
    let rows = (0..rows).map(move |j| AxisLabel {
        index: j,
        rect: Aabb::from_corners(
            Vec2::new(a.x, a.y + cell.y * j as f32),
            Vec2::new(a.x - cell.x, a.y + cell.y * (j + 1) as f32),
        ),
    });
    columns.chain(rows)
}

/// The world box of cell `(col, row)` of a `cols × rows` grid dragged from
/// `a` to `b`, counted from `a` like [`grid_axis_labels`]. Dimensions are
/// clamped like [`grid_lines`].
#[must_use]
pub fn grid_cell_rect(a: Vec2, b: Vec2, cols: u32, rows: u32, col: u32, row: u32) -> Aabb {
    let (cols, rows) = (clamp_cells(cols), clamp_cells(rows));
    // Signed cell size: negative when the drag went left or up.
    let cell = Vec2::new((b.x - a.x) / cols as f32, (b.y - a.y) / rows as f32);
    let at = |col: u32, row: u32| a + Vec2::new(cell.x * col as f32, cell.y * row as f32);
    Aabb::from_corners(at(col, row), at(col + 1, row + 1))
}

/// `n` clamped to the valid grid dimension range `1..=GRID_MAX_CELLS`.
fn clamp_cells(n: u32) -> u32 {
    n.clamp(1, GRID_MAX_CELLS)
}

/// The grid dimension `cells` plus `delta`, clamped to
/// `1..=GRID_MAX_CELLS`.
pub(crate) fn stepped_cells(cells: u32, delta: i32) -> u32 {
    let stepped = (i64::from(cells) + i64::from(delta)).clamp(1, i64::from(GRID_MAX_CELLS));
    u32::try_from(stepped).unwrap_or(GRID_MAX_CELLS)
}

/// Changes one axis of a grid from `old` to `new` cells of the same size,
/// moving the end with the larger coordinate (right or bottom). Returns how
/// far the cell indices along this axis shift, which is non-zero only when
/// that end is the one indices count from, `start`.
fn step_axis(start: &mut f32, end: &mut f32, old: u32, new: u32) -> i64 {
    if old == new {
        return 0;
    }
    let (low, high) = (start.min(*end), start.max(*end));
    let moved = low + (high - low) / old as f32 * new as f32;
    if *start > *end {
        *start = moved;
        i64::from(new) - i64::from(old)
    } else {
        *end = moved;
        0
    }
}

/// Shifts the cell index `index` by `shift`. Returns whether it is still
/// one of the `cells` cells of its axis.
fn move_cell(index: &mut u32, shift: i64, cells: u32) -> bool {
    match u32::try_from(i64::from(*index) + shift) {
        Ok(moved) if moved < cells => {
            *index = moved;
            true
        }
        _ => false,
    }
}

/// Arrow head triangle `[tip, left, right]` for an arrow from `a` to `b`.
///
/// The tip is `b`; the base lies `ARROW_HEAD_LENGTH_PER_WIDTH * width` back
/// along the shaft (negative or NaN widths count as 0) and is
/// `2 * ARROW_HEAD_HALF_WIDTH_RATIO` times that length wide. "Left" is the
/// side reached by turning the shaft direction a quarter turn towards +y.
/// A degenerate arrow (`a` ≈ `b`) gives `[b, b, b]`.
#[must_use]
pub fn arrow_head(a: Vec2, b: Vec2, width: f32) -> [Vec2; 3] {
    let shaft = b - a;
    let len = shaft.length();
    if len.is_nan() || len <= f32::EPSILON {
        return [b, b, b];
    }
    let dir = shaft / len;
    let head_len = ARROW_HEAD_LENGTH_PER_WIDTH * width.max(0.0);
    let base = b - dir * head_len;
    let side = Vec2::new(-dir.y, dir.x) * (ARROW_HEAD_HALF_WIDTH_RATIO * head_len);
    [b, base + side, base - side]
}

/// Half of `width`, treating negative and NaN widths as 0.
fn half_width(width: f32) -> f32 {
    width.max(0.0) * 0.5
}

/// Centre and (non-negative) radii of the ellipse inscribed in the box `a`–`b`.
fn ellipse_frame(a: Vec2, b: Vec2) -> (Vec2, Vec2) {
    let r = Aabb::from_corners(a, b);
    (r.center(), Vec2::new(r.width() * 0.5, r.height() * 0.5))
}

/// Approximate distance from `p` to the outline of the ellipse in box `a`–`b`.
///
/// Uses `k0 (k0 − 1) / k1` with `k0 = |q / r|`, `k1 = |q / r²|`: the implicit
/// function divided by its gradient length. Exact on the axes and zero on the
/// outline. A zero radius collapses the ellipse to a segment.
fn ellipse_outline_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (center, radii) = ellipse_frame(a, b);
    if radii.x <= 0.0 || radii.y <= 0.0 {
        return distance_to_segment(p, center - radii, center + radii);
    }
    let offset = p - center;
    let k0 = Vec2::new(offset.x / radii.x, offset.y / radii.y).length();
    let k1 = Vec2::new(
        offset.x / (radii.x * radii.x),
        offset.y / (radii.y * radii.y),
    )
    .length();
    if k1.is_nan() || k1 <= 0.0 {
        // At the centre the gradient vanishes; the nearest outline point is
        // the end of the shorter axis.
        return radii.x.min(radii.y);
    }
    (k0 * (k0 - 1.0) / k1).abs()
}

/// Smallest distance from `p` to the edges of the closed polygon `vertices`.
fn polygon_edge_distance(p: Vec2, vertices: &[Vec2]) -> f32 {
    let n = vertices.len();
    (0..n)
        .map(|i| distance_to_segment(p, vertices[i], vertices[(i + 1) % n]))
        .fold(f32::INFINITY, f32::min)
}

/// `true` if `p` is inside or on the triangle, for either winding.
/// A degenerate (zero-area or non-finite) triangle contains nothing.
fn point_in_triangle(p: Vec2, [t0, t1, t2]: [Vec2; 3]) -> bool {
    let area = cross(t1 - t0, t2 - t0).abs();
    if area.is_nan() || area <= f32::EPSILON {
        return false;
    }
    let d0 = cross(t1 - t0, p - t0);
    let d1 = cross(t2 - t1, p - t1);
    let d2 = cross(t0 - t2, p - t2);
    let has_neg = d0 < 0.0 || d1 < 0.0 || d2 < 0.0;
    let has_pos = d0 > 0.0 || d1 > 0.0 || d2 > 0.0;
    !(has_neg && has_pos)
}

/// 2D cross product (z component of the 3D cross product).
fn cross(u: Vec2, w: Vec2) -> f32 {
    u.x * w.y - u.y * w.x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::{Aabb, Vec2, approx_eq};
    use crate::core::palette::ColorId;
    use proptest::prelude::*;

    const EPS: f32 = 1e-4;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    fn color(index: u8) -> ColorId {
        ColorId::new(index).unwrap_or(ColorId::INK)
    }

    fn style(width: f32) -> Style {
        Style {
            color: ColorId::INK,
            width,
        }
    }

    fn assert_vec_eq(actual: Vec2, expected: Vec2) {
        assert!(
            actual.approx_eq(expected, EPS),
            "expected {expected:?}, got {actual:?}"
        );
    }

    fn assert_aabb_eq(actual: Aabb, min: Vec2, max: Vec2) {
        assert_vec_eq(actual.min, min);
        assert_vec_eq(actual.max, max);
    }

    fn rect(a: Vec2, b: Vec2, width: f32, fill: Option<ColorId>) -> Shape {
        Shape::Rect {
            a,
            b,
            style: style(width),
            fill,
            label: None,
            text: None,
        }
    }

    fn ellipse(a: Vec2, b: Vec2, width: f32, fill: Option<ColorId>) -> Shape {
        Shape::Ellipse {
            a,
            b,
            style: style(width),
            fill,
            label: None,
            text: None,
        }
    }

    fn grid(a: Vec2, b: Vec2, cols: u32, rows: u32, width: f32) -> Shape {
        Shape::Grid {
            a,
            b,
            cols,
            rows,
            style: style(width),
            axes: false,
            fills: Vec::new(),
            texts: Vec::new(),
        }
    }

    fn grid_with_axes(a: Vec2, b: Vec2, cols: u32, rows: u32) -> Shape {
        Shape::Grid {
            a,
            b,
            cols,
            rows,
            style: style(0.0),
            axes: true,
            fills: Vec::new(),
            texts: Vec::new(),
        }
    }

    fn stroke(points: &[Vec2], width: f32) -> Shape {
        Shape::Stroke {
            points: points.to_vec(),
            widths: None,
            style: style(width),
        }
    }

    fn pressed_stroke(points: &[Vec2], widths: &[f32], width: f32) -> Shape {
        Shape::Stroke {
            points: points.to_vec(),
            widths: Some(widths.to_vec()),
            style: style(width),
        }
    }

    // ---- T199: sides further apart than an f32 holds ----

    #[test]
    fn two_corner_shapes_with_overflowing_sides_are_not_finite() {
        // Arrange: finite corners whose y side is below -f32::MAX.
        let (a, b) = (v(0.0, 2.0e38), v(10.0, -2.0e38));
        let line = Shape::Line {
            a,
            b,
            style: style(1.0),
        };
        let arrow = Shape::Arrow {
            a,
            b,
            style: style(1.0),
        };
        let shapes = [
            line,
            arrow,
            rect(a, b, 1.0, None),
            ellipse(a, b, 1.0, None),
            grid(a, b, 4, 4, 1.0),
        ];

        // Act, Assert
        for shape in shapes {
            assert!(!shape.is_finite(), "{shape:?}");
        }
    }

    #[test]
    fn grid_with_overflowing_index_band_is_not_finite() {
        // Arrange: finite sides, but the row indices one cell to the left
        // of `a.x` are past -f32::MAX.
        let (a, b) = (v(-3.0e38, 0.0), v(0.0, 10.0));

        // Act, Assert
        assert!(grid(a, b, 4, 4, 1.0).is_finite());
        assert!(!grid_with_axes(a, b, 1, 4).is_finite());
    }

    // ---- T35: per-point widths ----

    #[test]
    fn stroke_max_width_factor_without_widths_is_one() {
        let s = stroke(&[v(0.0, 0.0), v(10.0, 0.0)], 2.0);

        assert!(approx_eq(s.max_width_factor(), 1.0, EPS));
        let r = rect(v(0.0, 0.0), v(1.0, 1.0), 1.0, None);
        assert!(approx_eq(r.max_width_factor(), 1.0, EPS));
    }

    #[test]
    fn stroke_bounds_grow_with_the_widest_point() {
        // Arrange: width 2, widest factor 3 → half-width 3.
        let s = pressed_stroke(&[v(0.0, 0.0), v(10.0, 0.0)], &[0.5, 3.0], 2.0);

        // Act
        let b = s.bounds();

        // Assert
        assert!(approx_eq(s.max_width_factor(), 3.0, EPS));
        assert_vec_eq(b.min, v(-3.0, -3.0));
        assert_vec_eq(b.max, v(13.0, 3.0));
    }

    #[test]
    fn stroke_hit_reaches_a_thick_point() {
        // Arrange: half-width 3 with the factor, 1 without.
        let thick = pressed_stroke(&[v(0.0, 0.0), v(10.0, 0.0)], &[3.0, 3.0], 2.0);
        let plain = stroke(&[v(0.0, 0.0), v(10.0, 0.0)], 2.0);

        // Act / Assert
        assert!(thick.hit(v(5.0, 2.5), 0.0));
        assert!(!plain.hit(v(5.0, 2.5), 0.0));
    }

    #[test]
    fn stroke_with_bad_widths_is_not_finite() {
        let points = [v(0.0, 0.0), v(10.0, 0.0)];

        assert!(pressed_stroke(&points, &[1.0, 2.0], 1.0).is_finite());
        assert!(!pressed_stroke(&points, &[1.0], 1.0).is_finite());
        assert!(!pressed_stroke(&points, &[1.0, f32::NAN], 1.0).is_finite());
        assert!(!pressed_stroke(&points, &[1.0, 0.0], 1.0).is_finite());
        assert!(!pressed_stroke(&points, &[1.0, -1.0], 1.0).is_finite());
    }

    // ---- AC-1: construction and accessors ----

    #[test]
    fn construct_stroke_keeps_points_and_style() {
        let s = Shape::Stroke {
            points: vec![v(0.0, 0.0), v(1.0, 2.0)],
            widths: None,
            style: Style {
                color: color(2),
                width: 3.0,
            },
        };

        let Shape::Stroke { points, style, .. } = s else {
            panic!("expected Stroke");
        };
        assert_eq!(points.len(), 2);
        assert_vec_eq(points[1], v(1.0, 2.0));
        assert_eq!(style.color, color(2));
        assert!(approx_eq(style.width, 3.0, EPS));
    }

    #[test]
    fn construct_line_and_arrow_keep_endpoints() {
        let line = Shape::Line {
            a: v(1.0, 1.0),
            b: v(4.0, 5.0),
            style: style(2.0),
        };
        let arrow = Shape::Arrow {
            a: v(-1.0, 0.0),
            b: v(0.0, 7.0),
            style: style(2.0),
        };

        let Shape::Line { a, b, .. } = line else {
            panic!("expected Line");
        };
        assert_vec_eq(a, v(1.0, 1.0));
        assert_vec_eq(b, v(4.0, 5.0));
        let Shape::Arrow { a, b, .. } = arrow else {
            panic!("expected Arrow");
        };
        assert_vec_eq(a, v(-1.0, 0.0));
        assert_vec_eq(b, v(0.0, 7.0));
    }

    #[test]
    fn construct_rect_and_ellipse_keep_corners_and_fill() {
        let r = rect(v(0.0, 0.0), v(2.0, 3.0), 1.0, Some(color(3)));
        let e = ellipse(v(5.0, 5.0), v(1.0, 1.0), 1.0, None);

        let Shape::Rect { a, b, fill, .. } = r else {
            panic!("expected Rect");
        };
        assert_vec_eq(a, v(0.0, 0.0));
        assert_vec_eq(b, v(2.0, 3.0));
        assert_eq!(fill, Some(color(3)));
        let Shape::Ellipse { a, b, fill, .. } = e else {
            panic!("expected Ellipse");
        };
        assert_vec_eq(a, v(5.0, 5.0));
        assert_vec_eq(b, v(1.0, 1.0));
        assert_eq!(fill, None);
    }

    #[test]
    fn accessors_report_style_fill_and_closedness() {
        let line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(1.0, 0.0),
            style: Style {
                color: color(1),
                width: 4.0,
            },
        };
        let filled = rect(v(0.0, 0.0), v(1.0, 1.0), 2.0, Some(color(4)));
        let hollow = ellipse(v(0.0, 0.0), v(1.0, 1.0), 2.0, None);

        assert_eq!(line.style().color, color(1));
        assert!(approx_eq(line.style().width, 4.0, EPS));
        assert_eq!(line.fill(), None);
        assert!(!line.is_closed());
        assert!(!stroke(&[v(0.0, 0.0)], 1.0).is_closed());
        assert_eq!(filled.fill(), Some(color(4)));
        assert!(filled.is_closed());
        assert_eq!(hollow.fill(), None);
        assert!(hollow.is_closed());
    }

    // ---- AC-2: bounds ----

    #[test]
    fn bounds_stroke_includes_half_width() {
        let s = stroke(&[v(0.0, 0.0), v(4.0, -2.0), v(1.0, 3.0)], 2.0);

        assert_aabb_eq(s.bounds(), v(-1.0, -3.0), v(5.0, 4.0));
    }

    #[test]
    fn bounds_empty_stroke_is_point_at_origin() {
        let empty = stroke(&[], 2.0);
        let all_nan = stroke(&[v(f32::NAN, 1.0)], 2.0);

        assert_aabb_eq(empty.bounds(), Vec2::ZERO, Vec2::ZERO);
        assert_aabb_eq(all_nan.bounds(), Vec2::ZERO, Vec2::ZERO);
    }

    #[test]
    fn bounds_line_includes_half_width() {
        let line = Shape::Line {
            a: v(3.0, 1.0),
            b: v(-1.0, 2.0),
            style: style(1.0),
        };

        assert_aabb_eq(line.bounds(), v(-1.5, 0.5), v(3.5, 2.5));
    }

    #[test]
    fn bounds_arrow_includes_head() {
        let (a, b, width) = (v(0.0, 0.0), v(100.0, 0.0), 2.0);
        let arrow = Shape::Arrow {
            a,
            b,
            style: style(width),
        };
        let head = arrow_head(a, b, width);

        let bounds = arrow.bounds();

        let half_head = ARROW_HEAD_HALF_WIDTH_RATIO * ARROW_HEAD_LENGTH_PER_WIDTH * width;
        assert!(half_head > 1.0, "head must stick out past the half width");
        assert_aabb_eq(bounds, v(-1.0, -half_head - 1.0), v(101.0, half_head + 1.0));
        for p in head {
            assert!(bounds.contains(p), "{p:?} outside {bounds:?}");
        }
    }

    #[test]
    fn bounds_rect_is_corner_order_independent() {
        let r1 = rect(v(0.0, 0.0), v(4.0, 2.0), 2.0, None);
        let r2 = rect(v(4.0, 0.0), v(0.0, 2.0), 2.0, None);

        assert_aabb_eq(r1.bounds(), v(-1.0, -1.0), v(5.0, 3.0));
        assert_aabb_eq(r2.bounds(), v(-1.0, -1.0), v(5.0, 3.0));
    }

    #[test]
    fn bounds_ellipse_matches_bounding_box() {
        let e = ellipse(v(10.0, 4.0), v(2.0, -4.0), 4.0, Some(color(1)));

        assert_aabb_eq(e.bounds(), v(0.0, -6.0), v(12.0, 6.0));
    }

    // ---- AC-3: hit ----

    #[test]
    fn hit_stroke_near_segment_is_true() {
        let s = stroke(&[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)], 2.0);

        // reach = tol 1 + half width 1 = 2
        assert!(s.hit(v(5.0, 1.9), 1.0));
        assert!(s.hit(v(11.9, 5.0), 1.0));
        assert!(s.hit(v(10.0, 10.0), 0.0));
    }

    #[test]
    fn hit_stroke_far_is_false() {
        let s = stroke(&[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)], 2.0);

        assert!(!s.hit(v(5.0, 2.1), 1.0));
        assert!(!s.hit(v(5.0, 5.0), 1.0));
        assert!(!s.hit(v(-3.0, 0.0), 1.0));
    }

    #[test]
    fn hit_single_point_stroke_uses_distance_to_point() {
        let dot = stroke(&[v(3.0, 4.0)], 2.0);

        assert!(dot.hit(v(3.0, 4.0), 0.0));
        assert!(dot.hit(v(3.0, 5.9), 1.0));
        assert!(!dot.hit(v(3.0, 6.1), 1.0));
    }

    #[test]
    fn hit_empty_stroke_is_false() {
        let empty = stroke(&[], 2.0);

        assert!(!empty.hit(Vec2::ZERO, 100.0));
    }

    #[test]
    fn hit_line_edge_within_tolerance_plus_half_width() {
        let line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(10.0, 0.0),
            style: style(4.0),
        };

        // reach = 0.5 + 2 = 2.5
        assert!(line.hit(v(5.0, 2.4), 0.5));
        assert!(line.hit(v(5.0, -2.4), 0.5));
        assert!(!line.hit(v(5.0, 2.6), 0.5));
        assert!(line.hit(v(12.4, 0.0), 0.5));
        assert!(!line.hit(v(12.6, 0.0), 0.5));
    }

    #[test]
    fn hit_arrow_shaft_and_head() {
        let (a, b, width) = (v(0.0, 0.0), v(100.0, 0.0), 1.0);
        let arrow = Shape::Arrow {
            a,
            b,
            style: style(width),
        };
        let [_, left, _] = arrow_head(a, b, width);

        assert!(arrow.hit(v(50.0, 0.4), 0.0), "shaft");
        assert!(!arrow.hit(v(50.0, 2.0), 0.0), "beside shaft");
        assert!(arrow.hit(left, 0.0), "head corner");
        let inside_head = v(
            100.0 - ARROW_HEAD_LENGTH_PER_WIDTH * width * 0.5,
            left.y * 0.4,
        );
        assert!(arrow.hit(inside_head, 0.0), "inside head");
        assert!(!arrow.hit(v(104.0, 0.0), 0.0), "beyond tip");
    }

    #[test]
    fn hit_rect_outline_inside_outside() {
        let r = rect(v(0.0, 0.0), v(10.0, 10.0), 2.0, None);

        assert!(r.hit(v(0.0, 5.0), 0.0), "on edge");
        assert!(r.hit(v(11.5, 5.0), 0.5), "just outside, within reach");
        assert!(r.hit(v(5.0, 8.5), 0.5), "just inside, within reach");
        assert!(!r.hit(v(5.0, 5.0), 0.5), "hollow interior");
        assert!(!r.hit(v(12.0, 5.0), 0.5), "outside");
    }

    #[test]
    fn hit_filled_rect_interior_is_true() {
        let r = rect(v(0.0, 0.0), v(10.0, 10.0), 2.0, Some(color(2)));

        assert!(r.hit(v(5.0, 5.0), 0.0));
        assert!(!r.hit(v(12.0, 5.0), 0.5));
    }

    #[test]
    fn hit_ellipse_outline_inside_outside() {
        // centre (0, 0), rx = 10, ry = 5
        let e = ellipse(v(-10.0, -5.0), v(10.0, 5.0), 2.0, None);
        let on_outline = v(10.0 * 0.6, 5.0 * 0.8);

        assert!(e.hit(on_outline, 0.0), "on outline");
        assert!(e.hit(v(11.9, 0.0), 1.0), "outside on x axis, within reach");
        assert!(e.hit(v(0.0, 3.1), 1.0), "inside on y axis, within reach");
        assert!(!e.hit(v(12.1, 0.0), 1.0), "outside on x axis");
        assert!(!e.hit(v(0.0, 2.9), 1.0), "inside on y axis");
        assert!(!e.hit(Vec2::ZERO, 1.0), "hollow centre");
        assert!(!e.hit(v(10.0, 5.0), 1.0), "box corner");
    }

    #[test]
    fn hit_filled_ellipse_interior_is_true() {
        let e = ellipse(v(-10.0, -5.0), v(10.0, 5.0), 2.0, Some(color(5)));

        assert!(e.hit(Vec2::ZERO, 0.0));
        assert!(!e.hit(v(10.0, 5.0), 1.0), "box corner is outside");
    }

    #[test]
    fn hit_degenerate_ellipse_is_segment() {
        let flat = ellipse(v(0.0, 2.0), v(10.0, 2.0), 2.0, None);

        assert!(flat.hit(v(5.0, 3.5), 0.5));
        assert!(!flat.hit(v(5.0, 4.0), 0.5));
        assert!(!flat.hit(v(11.6, 2.0), 0.5));
    }

    #[test]
    fn hit_non_finite_point_is_false() {
        let filled = rect(v(0.0, 0.0), v(10.0, 10.0), 2.0, Some(color(1)));
        let s = stroke(&[v(0.0, 0.0), v(1.0, 1.0)], 1.0);

        for p in [
            v(f32::NAN, 5.0),
            v(5.0, f32::INFINITY),
            v(f32::NEG_INFINITY, 0.0),
        ] {
            assert!(!filled.hit(p, 1.0), "{p:?}");
            assert!(!s.hit(p, f32::MAX), "{p:?}");
        }
        assert!(!s.hit(v(0.0, 0.0), f32::NAN));
    }

    // ---- AC-4: contains ----

    #[test]
    fn contains_rect_inside_and_boundary() {
        let r = rect(v(10.0, 10.0), v(0.0, 0.0), 2.0, None);

        assert!(r.contains(v(5.0, 5.0)));
        assert!(r.contains(v(0.0, 0.0)));
        assert!(r.contains(v(10.0, 3.0)));
    }

    #[test]
    fn contains_rect_outside_is_false() {
        let r = rect(v(0.0, 0.0), v(10.0, 10.0), 2.0, None);

        assert!(
            !r.contains(v(10.5, 5.0)),
            "within stroke but outside geometry"
        );
        assert!(!r.contains(v(-1.0, -1.0)));
        assert!(!r.contains(v(f32::NAN, 5.0)));
    }

    #[test]
    fn contains_ellipse_inside_and_outside() {
        let e = ellipse(v(-10.0, -5.0), v(10.0, 5.0), 2.0, None);

        assert!(e.contains(Vec2::ZERO));
        assert!(e.contains(v(9.9, 0.0)));
        assert!(e.contains(v(0.0, -4.9)));
        assert!(!e.contains(v(10.1, 0.0)));
        assert!(!e.contains(v(9.0, 4.0)), "inside box, outside ellipse");
        assert!(!e.contains(v(0.0, f32::NAN)));
    }

    #[test]
    fn contains_degenerate_ellipse_is_false() {
        let flat = ellipse(v(0.0, 0.0), v(10.0, 0.0), 2.0, Some(color(1)));
        let point = ellipse(v(3.0, 3.0), v(3.0, 3.0), 2.0, Some(color(1)));

        assert!(!flat.contains(v(5.0, 0.0)));
        assert!(!point.contains(v(3.0, 3.0)));
    }

    #[test]
    fn contains_open_shapes_is_false() {
        let line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(10.0, 10.0),
            style: style(2.0),
        };
        let arrow = Shape::Arrow {
            a: v(0.0, 0.0),
            b: v(10.0, 10.0),
            style: style(2.0),
        };
        let s = stroke(
            &[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 0.0)],
            2.0,
        );

        assert!(!line.contains(v(5.0, 5.0)));
        assert!(!arrow.contains(v(5.0, 5.0)));
        assert!(!s.contains(v(7.0, 3.0)));
    }

    // ---- AC-5: translate and with_fill ----

    #[test]
    fn translate_moves_every_point() {
        let d = v(3.0, -2.0);
        let mut s = stroke(&[v(0.0, 0.0), v(1.0, 1.0)], 2.0);
        let mut line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(1.0, 0.0),
            style: style(2.0),
        };
        let mut arrow = Shape::Arrow {
            a: v(0.0, 0.0),
            b: v(1.0, 0.0),
            style: style(2.0),
        };
        let mut r = rect(v(0.0, 0.0), v(2.0, 2.0), 2.0, Some(color(2)));
        let mut e = ellipse(v(0.0, 0.0), v(2.0, 2.0), 2.0, None);

        for shape in [&mut s, &mut line, &mut arrow, &mut r, &mut e] {
            shape.translate(d);
        }

        assert_eq!(
            s,
            stroke(&[v(3.0, -2.0), v(4.0, -1.0)], 2.0),
            "stroke points move"
        );
        let Shape::Line { a, b, .. } = line else {
            panic!("expected Line");
        };
        assert_vec_eq(a, v(3.0, -2.0));
        assert_vec_eq(b, v(4.0, -2.0));
        let Shape::Arrow { a, b, .. } = arrow else {
            panic!("expected Arrow");
        };
        assert_vec_eq(a, v(3.0, -2.0));
        assert_vec_eq(b, v(4.0, -2.0));
        assert_eq!(r, rect(v(3.0, -2.0), v(5.0, 0.0), 2.0, Some(color(2))));
        assert_eq!(e, ellipse(v(3.0, -2.0), v(5.0, 0.0), 2.0, None));
    }

    #[test]
    fn with_fill_sets_and_clears_fill_on_closed_shapes() {
        let r = rect(v(0.0, 0.0), v(1.0, 1.0), 1.0, None);
        let e = ellipse(v(0.0, 0.0), v(1.0, 1.0), 1.0, Some(color(1)));

        let filled = r.with_fill(Some(color(3)));
        let cleared = e.with_fill(None);

        assert_eq!(filled.fill(), Some(color(3)));
        assert_eq!(filled, rect(v(0.0, 0.0), v(1.0, 1.0), 1.0, Some(color(3))));
        assert_eq!(cleared.fill(), None);
        assert_eq!(cleared, ellipse(v(0.0, 0.0), v(1.0, 1.0), 1.0, None));
    }

    #[test]
    fn with_fill_on_open_shape_is_noop() {
        let line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(1.0, 0.0),
            style: style(1.0),
        };
        let s = stroke(&[v(0.0, 0.0)], 1.0);

        assert_eq!(line.clone().with_fill(Some(color(2))), line);
        assert_eq!(s.clone().with_fill(Some(color(2))), s);
    }

    // ---- AC-6: arrow_head ----

    #[test]
    fn arrow_head_tip_is_at_b() {
        let [tip, _, _] = arrow_head(v(0.0, 0.0), v(30.0, 40.0), 2.0);

        assert_vec_eq(tip, v(30.0, 40.0));
    }

    #[test]
    fn arrow_head_length_scales_with_width() {
        let width = 10.0;
        let length = ARROW_HEAD_LENGTH_PER_WIDTH * width;

        let [_, left, right] = arrow_head(v(0.0, 0.0), v(100.0, 0.0), width);

        let half = ARROW_HEAD_HALF_WIDTH_RATIO * length;
        assert_vec_eq(left, v(100.0 - length, half));
        assert_vec_eq(right, v(100.0 - length, -half));
    }

    #[test]
    fn arrow_head_scales_with_thin_width() {
        // An arrow drawn zoomed in has a thin world width; its head must
        // shrink with it, not stay at an absolute size.
        let width = 0.25;
        let length = ARROW_HEAD_LENGTH_PER_WIDTH * width;

        let [tip, left, right] = arrow_head(v(0.0, 0.0), v(0.0, 50.0), width);

        let base_mid = left.lerp(right, 0.5);
        assert!(approx_eq(tip.distance(base_mid), length, EPS));
        assert!(approx_eq(
            left.distance(right),
            2.0 * ARROW_HEAD_HALF_WIDTH_RATIO * length,
            EPS
        ));
    }

    proptest! {
        #[test]
        fn arrow_head_is_scale_invariant(
            (bx, by) in (-1e3f32..1e3, -1e3f32..1e3),
            width in 0.01f32..50.0,
            scale in 0.05f32..20.0,
        ) {
            let b = v(bx, by);
            prop_assume!(b.length() > 1.0);
            let head = arrow_head(Vec2::ZERO, b, width);
            let scaled = arrow_head(Vec2::ZERO, b * scale, width * scale);
            for (p, q) in head.iter().zip(scaled) {
                let tol = 1e-3 * (1.0 + (*p * scale).length());
                prop_assert!((*p * scale).approx_eq(q, tol), "{p:?} * {scale} != {q:?}");
            }
        }
    }

    #[test]
    fn arrow_head_is_symmetric_about_shaft() {
        let (a, b) = (v(-3.0, 7.0), v(20.0, -11.0));

        let [tip, left, right] = arrow_head(a, b, 3.0);

        assert!(approx_eq(tip.distance(left), tip.distance(right), EPS));
        let base_mid = left.lerp(right, 0.5);
        let shaft = b - a;
        let base = right - left;
        assert!(approx_eq(base.dot(shaft), 0.0, 1e-2), "base ⟂ shaft");
        let to_mid = base_mid - a;
        let cross = shaft.x * to_mid.y - shaft.y * to_mid.x;
        assert!(approx_eq(cross, 0.0, 1e-2), "base midpoint on shaft");
    }

    #[test]
    fn arrow_head_degenerate_collapses_to_tip() {
        let b = v(4.0, 4.0);

        for p in arrow_head(b, b, 2.0) {
            assert_vec_eq(p, b);
        }
    }

    // ---- AC-7: is_finite ----

    #[test]
    fn is_finite_true_for_finite_shapes() {
        assert!(stroke(&[], 1.0).is_finite());
        assert!(stroke(&[v(0.0, 0.0), v(1.0, 1.0)], 1.0).is_finite());
        assert!(rect(v(0.0, 0.0), v(1.0, 1.0), 1.0, Some(color(1))).is_finite());
        assert!(
            Shape::Arrow {
                a: v(0.0, 0.0),
                b: v(-1.0, 1.0),
                style: style(2.0)
            }
            .is_finite()
        );
    }

    #[test]
    fn is_finite_false_for_nan_or_inf_coordinate() {
        assert!(!stroke(&[v(0.0, 0.0), v(f32::NAN, 1.0)], 1.0).is_finite());
        assert!(
            !Shape::Line {
                a: v(0.0, f32::INFINITY),
                b: v(1.0, 1.0),
                style: style(1.0)
            }
            .is_finite()
        );
        assert!(!ellipse(v(0.0, 0.0), v(f32::NEG_INFINITY, 1.0), 1.0, None).is_finite());
    }

    #[test]
    fn is_finite_false_for_non_finite_width() {
        assert!(!stroke(&[v(0.0, 0.0)], f32::NAN).is_finite());
        assert!(!rect(v(0.0, 0.0), v(1.0, 1.0), f32::INFINITY, None).is_finite());
    }

    // ---- T16 AC-1: grid ----

    #[test]
    fn grid_bounds_include_half_width() {
        let g = grid(v(30.0, 20.0), v(0.0, 0.0), 3, 2, 2.0);

        assert_aabb_eq(g.bounds(), v(-1.0, -1.0), v(31.0, 21.0));
    }

    #[test]
    fn grid_hit_on_inner_line() {
        // 3 × 2 cells of 10 × 10; width 2 gives reach 1 at tol 0.
        let g = grid(v(0.0, 0.0), v(30.0, 20.0), 3, 2, 2.0);

        assert!(g.hit(v(10.0, 5.0), 0.0), "inner vertical line");
        assert!(g.hit(v(20.9, 15.0), 0.0), "within reach of x = 20");
        assert!(g.hit(v(5.0, 10.0), 0.0), "inner horizontal line");
        assert!(g.hit(v(30.0, 3.0), 0.0), "outer edge");
    }

    #[test]
    fn grid_hit_between_lines_is_false() {
        let g = grid(v(0.0, 0.0), v(30.0, 20.0), 3, 2, 2.0);

        assert!(!g.hit(v(15.0, 5.0), 0.0), "cell centre");
        assert!(!g.hit(v(12.5, 15.0), 0.5), "beyond reach");
        assert!(!g.hit(v(40.0, 5.0), 0.5), "outside");
        assert!(!g.hit(v(f32::NAN, 5.0), 1.0), "non-finite");
    }

    #[test]
    fn grid_contains_nothing_and_is_open() {
        let g = grid(v(0.0, 0.0), v(30.0, 20.0), 3, 2, 2.0);

        assert!(!g.contains(v(15.0, 5.0)));
        assert!(!g.is_closed());
        assert_eq!(g.fill(), None);
        assert_eq!(g.label(), None);
    }

    #[test]
    fn grid_with_fill_is_noop() {
        let g = grid(v(0.0, 0.0), v(30.0, 20.0), 3, 2, 2.0);

        assert_eq!(g.clone().with_fill(Some(color(2))), g);
    }

    #[test]
    fn grid_translate_moves_corners() {
        let mut g = grid(v(0.0, 0.0), v(30.0, 20.0), 3, 2, 2.0);

        g.translate(v(5.0, -5.0));

        assert_eq!(g, grid(v(5.0, -5.0), v(35.0, 15.0), 3, 2, 2.0));
    }

    #[test]
    fn grid_is_finite_checks_corners() {
        assert!(grid(v(0.0, 0.0), v(1.0, 1.0), 4, 4, 1.0).is_finite());
        assert!(!grid(v(f32::NAN, 0.0), v(1.0, 1.0), 4, 4, 1.0).is_finite());
        assert!(!grid(v(0.0, 0.0), v(1.0, f32::INFINITY), 4, 4, 1.0).is_finite());
        assert!(!grid(v(0.0, 0.0), v(1.0, 1.0), 4, 4, f32::NAN).is_finite());
    }

    #[test]
    fn grid_lines_count_and_positions() {
        // Corners in reverse order: lines follow the normalised box.
        let lines: Vec<[Vec2; 2]> = grid_lines(v(30.0, 20.0), v(0.0, 0.0), 3, 2).collect();

        assert_eq!(lines.len(), 4 + 3, "cols + 1 vertical, rows + 1 horizontal");
        for (i, [p, q]) in lines[..4].iter().enumerate() {
            let x = 10.0 * i as f32;
            assert_vec_eq(*p, v(x, 0.0));
            assert_vec_eq(*q, v(x, 20.0));
        }
        for (j, [p, q]) in lines[4..].iter().enumerate() {
            let y = 10.0 * j as f32;
            assert_vec_eq(*p, v(0.0, y));
            assert_vec_eq(*q, v(30.0, y));
        }
    }

    #[test]
    fn grid_lines_clamps_dims() {
        let (a, b) = (v(0.0, 0.0), v(10.0, 10.0));

        assert_eq!(grid_lines(a, b, 0, 0).count(), 2 + 2);
        assert_eq!(
            grid_lines(a, b, u32::MAX, 1000).count(),
            2 * (GRID_MAX_CELLS as usize + 1)
        );
    }

    // ---- T16 AC-1: labels ----

    #[test]
    fn label_accessor_and_with_label() {
        let r = rect(v(0.0, 0.0), v(10.0, 10.0), 1.0, None);
        let e = ellipse(v(0.0, 0.0), v(10.0, 10.0), 1.0, None);

        assert_eq!(r.label(), None);
        let r7 = r.with_label(Some(7));
        let e3 = e.with_label(Some(3));

        assert_eq!(r7.label(), Some(7));
        assert_eq!(e3.label(), Some(3));
        assert!(matches!(r7, Shape::Rect { label: Some(7), .. }));
        assert_eq!(e3.with_label(None).label(), None);
    }

    #[test]
    fn label_with_label_on_open_shape_is_noop() {
        let line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(1.0, 0.0),
            style: style(1.0),
        };
        let g = grid(v(0.0, 0.0), v(10.0, 10.0), 2, 2, 1.0);
        let s = stroke(&[v(0.0, 0.0)], 1.0);

        for shape in [line, g, s] {
            assert_eq!(shape.clone().with_label(Some(4)), shape);
            assert_eq!(shape.label(), None);
        }
    }

    #[test]
    fn label_survives_translate_and_with_fill() {
        let mut r = rect(v(0.0, 0.0), v(10.0, 10.0), 1.0, None).with_label(Some(2));
        let e = ellipse(v(0.0, 0.0), v(10.0, 10.0), 1.0, None).with_label(Some(9));

        r.translate(v(1.0, 1.0));
        let filled = e.with_fill(Some(color(4)));

        assert_eq!(r.label(), Some(2));
        assert_eq!(filled.label(), Some(9));
        assert_eq!(filled.fill(), Some(color(4)));
    }

    #[test]
    fn label_zero_behaves_like_any_label() {
        // Arrange
        let plain = [
            rect(v(0.0, 0.0), v(40.0, 40.0), 2.0, None),
            ellipse(v(0.0, 0.0), v(40.0, 40.0), 2.0, None),
        ];
        let points = [v(0.0, 20.0), v(20.0, 20.0), v(100.0, 100.0)];

        for shape in plain {
            // Act
            let zero = shape.clone().with_label(Some(0));
            let seven = shape.with_label(Some(7));

            // Assert
            assert_eq!(zero.label(), Some(0));
            assert_eq!(zero.text_host_at(v(20.0, 20.0)), None, "number is content");
            assert!(zero.bounds().min.approx_eq(seven.bounds().min, 1e-6));
            assert!(zero.bounds().max.approx_eq(seven.bounds().max, 1e-6));
            for p in points {
                assert_eq!(zero.hit(p, 1.0), seven.hit(p, 1.0), "{p:?}");
                assert_eq!(zero.contains(p), seven.contains(p), "{p:?}");
            }
        }
    }

    // ---- properties ----

    fn coord() -> impl Strategy<Value = f32> {
        -1.0e3_f32..1.0e3_f32
    }

    fn point() -> impl Strategy<Value = Vec2> {
        (coord(), coord()).prop_map(|(x, y)| Vec2::new(x, y))
    }

    fn label() -> impl Strategy<Value = Option<u32>> {
        prop::option::of(1_u32..1000)
    }

    fn any_shape() -> impl Strategy<Value = Shape> {
        let width = 0.0_f32..20.0;
        prop_oneof![
            (prop::collection::vec(point(), 1..16), width.clone()).prop_map(|(points, w)| {
                Shape::Stroke {
                    points,
                    widths: None,
                    style: style(w),
                }
            }),
            (point(), point(), width.clone()).prop_map(|(a, b, w)| Shape::Line {
                a,
                b,
                style: style(w)
            }),
            (point(), point(), width.clone()).prop_map(|(a, b, w)| Shape::Arrow {
                a,
                b,
                style: style(w)
            }),
            (point(), point(), width.clone(), label())
                .prop_map(|(a, b, w, l)| rect(a, b, w, None).with_label(l)),
            (point(), point(), width.clone(), label())
                .prop_map(|(a, b, w, l)| ellipse(a, b, w, None).with_label(l)),
            (
                point(),
                point(),
                1..=GRID_MAX_CELLS,
                1..=GRID_MAX_CELLS,
                width
            )
                .prop_map(|(a, b, cols, rows, w)| grid(a, b, cols, rows, w)),
        ]
    }

    proptest! {
        #[test]
        fn translate_moves_bounds_by_delta(shape in any_shape(), delta in point()) {
            let before = shape.bounds();
            let mut moved = shape;

            let label = moved.label();
            moved.translate(delta);

            prop_assert_eq!(moved.label(), label);
            let expected = before.translate(delta);
            let after = moved.bounds();
            // Coordinates up to 2e3 in f32: rounding stays well below 1e-2.
            prop_assert!(after.min.approx_eq(expected.min, 1e-2), "{after:?} vs {expected:?}");
            prop_assert!(after.max.approx_eq(expected.max, 1e-2), "{after:?} vs {expected:?}");
        }
    }

    // ---- T18 AC-7 axis indices --------------------------------------------

    /// `(index, rect)` of each axis label of `shape`, columns then rows.
    fn axis(shape: &Shape) -> Vec<(u32, Aabb)> {
        shape
            .axis_labels()
            .into_iter()
            .map(|l| (l.index, l.rect))
            .collect()
    }

    fn rect_eq(got: Aabb, min: (f32, f32), max: (f32, f32)) -> bool {
        got.min.approx_eq(Vec2::new(min.0, min.1), 1e-4)
            && got.max.approx_eq(Vec2::new(max.0, max.1), 1e-4)
    }

    #[test]
    fn grid_axis_labels_top_left_drag() {
        // Arrange: 3 × 2 cells of 10 × 20, dragged from (0, 0) to (30, 40).
        let shape = grid_with_axes(Vec2::ZERO, Vec2::new(30.0, 40.0), 3, 2);

        // Act
        let labels = axis(&shape);

        // Assert: columns 0..3 above the top edge, rows 0..2 left of it.
        assert_eq!(labels.len(), 5);
        let indices: Vec<u32> = labels.iter().map(|l| l.0).collect();
        assert_eq!(indices, [0, 1, 2, 0, 1]);
        assert!(
            rect_eq(labels[0].1, (0.0, -20.0), (10.0, 0.0)),
            "{:?}",
            labels[0]
        );
        assert!(
            rect_eq(labels[2].1, (20.0, -20.0), (30.0, 0.0)),
            "{:?}",
            labels[2]
        );
        assert!(
            rect_eq(labels[3].1, (-10.0, 0.0), (0.0, 20.0)),
            "{:?}",
            labels[3]
        );
        assert!(
            rect_eq(labels[4].1, (-10.0, 20.0), (0.0, 40.0)),
            "{:?}",
            labels[4]
        );
    }

    #[test]
    fn grid_axis_labels_follow_drag_direction() {
        // Arrange: dragged from the bottom-right (30, 40) to the top-left.
        let shape = grid_with_axes(Vec2::new(30.0, 40.0), Vec2::ZERO, 3, 2);

        // Act
        let labels = axis(&shape);

        // Assert: column 0 is the rightmost, below the bottom edge; row 0 is
        // the bottom row, right of the right edge.
        assert!(
            rect_eq(labels[0].1, (20.0, 40.0), (30.0, 60.0)),
            "{:?}",
            labels[0]
        );
        assert!(
            rect_eq(labels[2].1, (0.0, 40.0), (10.0, 60.0)),
            "{:?}",
            labels[2]
        );
        assert!(
            rect_eq(labels[3].1, (30.0, 20.0), (40.0, 40.0)),
            "{:?}",
            labels[3]
        );
        assert!(
            rect_eq(labels[4].1, (30.0, 0.0), (40.0, 20.0)),
            "{:?}",
            labels[4]
        );
        let indices: Vec<u32> = labels.iter().map(|l| l.0).collect();
        assert_eq!(indices, [0, 1, 2, 0, 1]);
    }

    #[test]
    fn grid_axis_labels_none_without_axes() {
        let plain = grid(Vec2::ZERO, Vec2::new(30.0, 40.0), 3, 2, 1.0);
        let other = rect(Vec2::ZERO, Vec2::new(30.0, 40.0), 1.0, None);

        assert_eq!(plain.axis_labels(), []);
        assert_eq!(other.axis_labels(), []);
    }

    #[test]
    fn grid_bounds_include_axis_labels() {
        // Arrange
        let shape = grid_with_axes(Vec2::ZERO, Vec2::new(30.0, 40.0), 3, 2);

        // Act
        let bounds = shape.bounds();

        // Assert: one cell height above, one cell width to the left.
        assert!(rect_eq(bounds, (-10.0, -20.0), (30.0, 40.0)), "{bounds:?}");
        for (_, r) in axis(&shape) {
            assert!(bounds.contains(r.min) && bounds.contains(r.max));
        }
    }

    #[test]
    fn grid_axes_survive_translate() {
        // Arrange
        let mut shape = grid_with_axes(Vec2::new(30.0, 40.0), Vec2::ZERO, 3, 2);
        let before = axis(&shape);

        // Act
        shape.translate(Vec2::new(5.0, -7.0));

        // Assert: same orientation, moved by the delta.
        let after = axis(&shape);
        assert_eq!(before.len(), after.len());
        for ((i, r0), (j, r1)) in before.iter().zip(&after) {
            assert_eq!(i, j);
            assert!(r1.min.approx_eq(r0.min + Vec2::new(5.0, -7.0), 1e-4));
        }
    }

    // ---- T21 cell fills -----------------------------------------------------

    fn red() -> ColorId {
        ColorId::new(2).unwrap_or(ColorId::INK)
    }

    fn green() -> ColorId {
        ColorId::new(3).unwrap_or(ColorId::INK)
    }

    /// 4 × 2 cells of 10 × 10 dragged from (0, 0) to (40, 20).
    fn grid_4x2() -> Shape {
        grid(Vec2::ZERO, Vec2::new(40.0, 20.0), 4, 2, 1.0)
    }

    fn cells(shape: &Shape) -> Vec<(u32, u32)> {
        shape.cell_fills().iter().map(|f| (f.col, f.row)).collect()
    }

    #[test]
    fn grid_cell_at_counts_from_start_corner() {
        let g = grid_4x2();

        assert_eq!(g.grid_cell_at(Vec2::new(15.0, 5.0)), Some((1, 0)));
        assert_eq!(g.grid_cell_at(Vec2::new(35.0, 15.0)), Some((3, 1)));
        assert_eq!(
            g.grid_cell_at(Vec2::new(40.0, 20.0)),
            Some((3, 1)),
            "far edge"
        );
        assert_eq!(g.grid_cell_at(Vec2::ZERO), Some((0, 0)));
    }

    #[test]
    fn grid_cell_at_reversed_drag() {
        // Dragged from (40, 20) to the origin: cell (0, 0) is bottom-right.
        let g = grid(Vec2::new(40.0, 20.0), Vec2::ZERO, 4, 2, 1.0);

        assert_eq!(g.grid_cell_at(Vec2::new(35.0, 15.0)), Some((0, 0)));
        assert_eq!(g.grid_cell_at(Vec2::new(5.0, 5.0)), Some((3, 1)));
    }

    #[test]
    fn grid_cell_at_outside_is_none() {
        let g = grid_4x2();

        assert_eq!(g.grid_cell_at(Vec2::new(50.0, 5.0)), None);
        assert_eq!(g.grid_cell_at(Vec2::new(-1.0, 5.0)), None);
        assert_eq!(g.grid_cell_at(Vec2::new(f32::NAN, 5.0)), None);
        let other = rect(Vec2::ZERO, Vec2::new(40.0, 20.0), 1.0, None);
        assert_eq!(other.grid_cell_at(Vec2::new(5.0, 5.0)), None);
    }

    // ---- T85 resizing a committed grid -------------------------------------

    /// `cols × rows` grid from `a` to `b` with a fill and a text in each of
    /// `cells`, given as `(col, row)` sorted by `(row, col)`.
    fn filled_grid(a: Vec2, b: Vec2, cols: u32, rows: u32, cells: &[(u32, u32)]) -> Shape {
        let fills = cells
            .iter()
            .map(|&(col, row)| CellFill {
                col,
                row,
                color: color(1),
            })
            .collect();
        let texts = cells
            .iter()
            .map(|&(col, row)| CellText {
                col,
                row,
                content: ShapeText {
                    text: format!("{col},{row}"),
                    size: 5.0,
                },
            })
            .collect();
        Shape::Grid {
            a,
            b,
            cols,
            rows,
            style: style(1.0),
            axes: false,
            fills,
            texts,
        }
    }

    /// `(a, b, cols, rows)` of a grid; panics on other shapes.
    fn grid_parts(shape: &Shape) -> (Vec2, Vec2, u32, u32) {
        match *shape {
            Shape::Grid {
                a, b, cols, rows, ..
            } => (a, b, cols, rows),
            _ => panic!("not a grid: {shape:?}"),
        }
    }

    /// The `(col, row)` of every fill, after checking that the texts sit in
    /// the same cells and still say where they started.
    fn filled_cells(shape: &Shape) -> Vec<(u32, u32)> {
        let fills: Vec<_> = shape.cell_fills().iter().map(|f| (f.col, f.row)).collect();
        let texts: Vec<_> = shape.cell_texts().iter().map(|t| (t.col, t.row)).collect();
        assert_eq!(fills, texts);
        fills
    }

    #[test]
    fn grid_stepped_moves_right_and_bottom_edges() {
        // Arrange: 4 × 2 cells of 10 × 10.
        let shape = grid(v(10.0, 20.0), v(50.0, 40.0), 4, 2, 1.0);

        // Act
        let wider = shape.grid_stepped(1, 0).map(|s| grid_parts(&s));
        let shorter = shape.grid_stepped(0, -1).map(|s| grid_parts(&s));

        // Assert
        let Some((a, b, cols, rows)) = wider else {
            panic!("the column was not added");
        };
        assert_vec_eq(a, v(10.0, 20.0));
        assert_vec_eq(b, v(60.0, 40.0));
        assert_eq!((cols, rows), (5, 2));
        let Some((a, b, cols, rows)) = shorter else {
            panic!("the row was not removed");
        };
        assert_vec_eq(a, v(10.0, 20.0));
        assert_vec_eq(b, v(50.0, 30.0));
        assert_eq!((cols, rows), (4, 1));
    }

    #[test]
    fn grid_stepped_reversed_grid_moves_right_and_bottom_edges() {
        // Arrange: drawn up and to the left, so `a` is the bottom-right.
        let shape = grid(v(50.0, 40.0), v(10.0, 20.0), 4, 2, 1.0);

        // Act
        let wider = shape.grid_stepped(1, 0).map(|s| grid_parts(&s));
        let shorter = shape.grid_stepped(0, -1).map(|s| grid_parts(&s));

        // Assert: the right and bottom edges moved, left and top did not.
        let Some((a, b, cols, _)) = wider else {
            panic!("the column was not added");
        };
        assert_vec_eq(a, v(60.0, 40.0));
        assert_vec_eq(b, v(10.0, 20.0));
        assert_eq!(cols, 5);
        let Some((a, b, _, rows)) = shorter else {
            panic!("the row was not removed");
        };
        assert_vec_eq(a, v(50.0, 30.0));
        assert_vec_eq(b, v(10.0, 20.0));
        assert_eq!(rows, 1);
    }

    #[test]
    fn grid_stepped_clamps_large_deltas() {
        // Arrange
        let shape = grid(v(0.0, 0.0), v(40.0, 40.0), 4, 4, 1.0);

        // Act
        let most = shape.grid_stepped(i32::MAX, 0).map(|s| grid_parts(&s));
        let least = shape.grid_stepped(i32::MIN, 0).map(|s| grid_parts(&s));

        // Assert
        let Some((_, b, cols, _)) = most else {
            panic!("the grid did not grow");
        };
        assert_eq!(cols, GRID_MAX_CELLS);
        assert_vec_eq(b, v(10.0 * GRID_MAX_CELLS as f32, 40.0));
        let Some((_, b, cols, _)) = least else {
            panic!("the grid did not shrink");
        };
        assert_eq!(cols, 1);
        assert_vec_eq(b, v(10.0, 40.0));
    }

    #[test]
    fn grid_stepped_without_a_change_is_none() {
        // Arrange
        let smallest = grid(v(0.0, 0.0), v(10.0, 10.0), 1, 1, 1.0);
        let largest = grid(v(0.0, 0.0), v(64.0, 64.0), 64, 64, 1.0);
        let other = rect(v(0.0, 0.0), v(10.0, 10.0), 1.0, None);

        // Act / Assert
        assert_eq!(smallest.grid_stepped(-1, 0), None);
        assert_eq!(smallest.grid_stepped(0, -1), None);
        assert_eq!(largest.grid_stepped(1, 0), None);
        assert_eq!(largest.grid_stepped(0, 1), None);
        assert_eq!(smallest.grid_stepped(0, 0), None);
        assert_eq!(other.grid_stepped(1, 0), None);
    }

    #[test]
    fn grid_stepped_keeps_remaining_cells_drops_removed() {
        // Arrange: 3 × 2 with cells in the last column and the last row.
        let cells = [(0, 0), (2, 0), (1, 1), (2, 1)];
        let shape = filled_grid(v(0.0, 0.0), v(30.0, 20.0), 3, 2, &cells);

        // Act
        let fewer_cols = shape.grid_stepped(-1, 0);
        let fewer_rows = shape.grid_stepped(0, -1);
        let more_cols = shape.grid_stepped(1, 0);

        // Assert
        let cells_of = |s: Option<Shape>| s.map(|s| filled_cells(&s));
        assert_eq!(cells_of(fewer_cols), Some(vec![(0, 0), (1, 1)]));
        assert_eq!(cells_of(fewer_rows), Some(vec![(0, 0), (2, 0)]));
        assert_eq!(cells_of(more_cols), Some(cells.to_vec()));
    }

    #[test]
    fn grid_stepped_reversed_grid_keeps_cells_in_place() {
        // Arrange: drawn leftwards, so column 0 is the right-hand one.
        let (a, b) = (v(30.0, 0.0), v(0.0, 20.0));
        let cells = [(0, 0), (2, 0), (1, 1)];
        let shape = filled_grid(a, b, 3, 2, &cells);
        let world = |col, row| grid_cell_rect(a, b, 3, 2, col, row);

        // Act
        let fewer = shape.grid_stepped(-1, 0);
        let more = shape.grid_stepped(1, 0);

        // Assert: the right-hand column went, the others did not move.
        let Some(fewer) = fewer else {
            panic!("the column was not removed");
        };
        assert_eq!(filled_cells(&fewer), vec![(1, 0), (0, 1)]);
        let (a2, b2, cols, rows) = grid_parts(&fewer);
        let rect = grid_cell_rect(a2, b2, cols, rows, 1, 0);
        assert_aabb_eq(rect, world(2, 0).min, world(2, 0).max);

        // A new right-hand column shifts every index by one.
        let Some(more) = more else {
            panic!("the column was not added");
        };
        assert_eq!(filled_cells(&more), vec![(1, 0), (3, 0), (2, 1)]);
        let (a2, b2, cols, rows) = grid_parts(&more);
        let rect = grid_cell_rect(a2, b2, cols, rows, 3, 0);
        assert_aabb_eq(rect, world(2, 0).min, world(2, 0).max);
    }

    #[test]
    fn grid_stepped_refuses_non_finite_result() {
        // Arrange: one more cell would go past `f32::MAX`.
        let forward = grid(v(0.0, 0.0), v(3e38, 10.0), 1, 1, 1.0);
        let reversed = grid(v(3e38, 0.0), v(0.0, 10.0), 1, 1, 1.0);

        // Act / Assert
        assert_eq!(forward.grid_stepped(1, 0), None);
        assert_eq!(reversed.grid_stepped(1, 0), None);
    }

    proptest! {
        /// T85 AC-2, AC-3: any step leaves a valid grid of the same cell
        /// size.
        #[test]
        fn grid_stepped_stays_valid(
            (ax, ay, bx, by) in (-1000.0f32..1000.0, -1000.0f32..1000.0, -1000.0f32..1000.0, -1000.0f32..1000.0),
            (cols, rows) in (1..=GRID_MAX_CELLS, 1..=GRID_MAX_CELLS),
            (dcols, drows) in (-70i32..70, -70i32..70),
            picked in prop::collection::btree_set((0u32..64, 0u32..64), 0..30),
        ) {
            // Arrange: `picked` holds `(row, col)`, so it iterates sorted.
            let cells: Vec<(u32, u32)> = picked
                .into_iter()
                .filter(|&(row, col)| col < cols && row < rows)
                .map(|(row, col)| (col, row))
                .collect();
            let (a, b) = (v(ax, ay), v(bx, by));
            let shape = filled_grid(a, b, cols, rows, &cells);

            // Act
            let stepped = shape.grid_stepped(dcols, drows);

            // Assert
            let Some(stepped) = stepped else {
                let same_cols = i64::from(cols) + i64::from(dcols);
                let same_rows = i64::from(rows) + i64::from(drows);
                let range = 1..=i64::from(GRID_MAX_CELLS);
                prop_assert!(
                    same_cols.clamp(*range.start(), *range.end()) == i64::from(cols)
                        && same_rows.clamp(*range.start(), *range.end()) == i64::from(rows)
                );
                return Ok(());
            };
            let (a2, b2, cols2, rows2) = grid_parts(&stepped);
            prop_assert!((1..=GRID_MAX_CELLS).contains(&cols2));
            prop_assert!((1..=GRID_MAX_CELLS).contains(&rows2));
            prop_assert!(approx_eq((b2.x - a2.x) / cols2 as f32, (b.x - a.x) / cols as f32, 1e-2));
            prop_assert!(approx_eq((b2.y - a2.y) / rows2 as f32, (b.y - a.y) / rows as f32, 1e-2));
            let kept = filled_cells(&stepped);
            prop_assert!(kept.iter().all(|&(col, row)| col < cols2 && row < rows2));
            prop_assert!(kept.windows(2).all(|w| (w[0].1, w[0].0) < (w[1].1, w[1].0)));
        }
    }

    #[test]
    fn grid_cell_rect_matches_lines() {
        let a = Vec2::ZERO;
        let b = Vec2::new(40.0, 20.0);

        let cell = grid_cell_rect(a, b, 4, 2, 1, 0);
        let reversed = grid_cell_rect(b, a, 4, 2, 0, 0);

        assert!(rect_eq(cell, (10.0, 0.0), (20.0, 10.0)), "{cell:?}");
        assert!(
            rect_eq(reversed, (30.0, 10.0), (40.0, 20.0)),
            "{reversed:?}"
        );
        // Every cell edge lies on a grid line.
        let xs: Vec<f32> = grid_lines(a, b, 4, 2).take(5).map(|l| l[0].x).collect();
        assert!(xs.iter().any(|x| approx_eq(*x, cell.min.x, 1e-4)));
        assert!(xs.iter().any(|x| approx_eq(*x, cell.max.x, 1e-4)));
    }

    #[test]
    fn with_cell_fill_sets_and_replaces() {
        let g = grid_4x2().with_cell_fill(1, 0, Some(red()));
        assert_eq!(g.cell_fill(1, 0), Some(red()));
        assert_eq!(g.cell_fill(0, 0), None);

        let g = g.with_cell_fill(1, 0, Some(green()));

        assert_eq!(g.cell_fill(1, 0), Some(green()));
        assert_eq!(g.cell_fills().len(), 1);
    }

    #[test]
    fn with_cell_fill_none_clears() {
        let g = grid_4x2()
            .with_cell_fill(1, 0, Some(red()))
            .with_cell_fill(2, 1, Some(red()));

        let g = g.with_cell_fill(1, 0, None);

        assert_eq!(g.cell_fill(1, 0), None);
        assert_eq!(cells(&g), [(2, 1)]);
    }

    #[test]
    fn with_cell_fill_out_of_range_is_noop() {
        let g = grid_4x2();
        assert_eq!(g.clone().with_cell_fill(4, 0, Some(red())), g);
        assert_eq!(g.clone().with_cell_fill(0, 2, Some(red())), g);

        let r = rect(Vec2::ZERO, Vec2::new(10.0, 10.0), 1.0, None);
        assert_eq!(r.clone().with_cell_fill(0, 0, Some(red())), r);
        assert_eq!(r.cell_fills(), []);
    }

    #[test]
    fn with_cell_fill_keeps_sorted_unique() {
        let g = grid_4x2()
            .with_cell_fill(3, 1, Some(red()))
            .with_cell_fill(0, 1, Some(red()))
            .with_cell_fill(2, 0, Some(red()))
            .with_cell_fill(0, 1, Some(green()));

        assert_eq!(cells(&g), [(2, 0), (0, 1), (3, 1)]);
        assert_eq!(g.cell_fill(0, 1), Some(green()));
    }

    #[test]
    fn grid_fills_survive_translate() {
        let mut g = grid_4x2().with_cell_fill(1, 1, Some(red()));

        g.translate(Vec2::new(100.0, 50.0));

        assert_eq!(g.cell_fill(1, 1), Some(red()));
        assert_eq!(g.grid_cell_at(Vec2::new(115.0, 65.0)), Some((1, 1)));
    }

    #[test]
    fn hit_outline_ignores_fill() {
        let filled = rect(Vec2::ZERO, Vec2::new(100.0, 100.0), 1.0, Some(red()));
        let inside = Vec2::new(50.0, 50.0);
        let edge = Vec2::new(0.0, 50.0);

        assert!(filled.hit(inside, 1.0));
        assert!(!filled.hit_outline(inside, 1.0));
        assert!(filled.hit_outline(edge, 1.0));
    }

    // ---- T29 text blocks ---------------------------------------------------

    fn text(origin: Vec2, content: &str, size: f32) -> Shape {
        Shape::Text {
            origin,
            text: content.to_owned(),
            size,
            style: style(0.0),
        }
    }

    #[test]
    fn text_bounds_follow_layout() {
        // Arrange: 3 columns × 2 lines at size 10 (cells 6 × 12.5).
        let shape = text(v(10.0, 20.0), "abc\nd", 10.0);

        // Act / Assert
        assert_aabb_eq(shape.bounds(), v(10.0, 20.0), v(28.0, 45.0));
    }

    #[test]
    fn text_hit_inside_box() {
        let shape = text(v(0.0, 0.0), "abcd", 10.0);

        assert!(shape.hit(v(12.0, 6.0), 0.0));
        assert!(shape.hit_outline(v(12.0, 6.0), 0.0));
        assert!(shape.hit(v(25.0, 6.0), 2.0), "within tolerance of the box");
        assert!(!shape.hit(v(40.0, 6.0), 2.0));
        assert!(!shape.hit(v(f32::NAN, 6.0), 2.0));
    }

    #[test]
    fn text_is_open_and_never_filled() {
        let shape = text(v(0.0, 0.0), "abcd", 10.0);

        assert!(!shape.is_closed());
        assert!(!shape.contains(v(5.0, 5.0)));
        assert_eq!(shape.clone().with_fill(Some(red())), shape);
        assert_eq!(shape.fill(), None);
    }

    #[test]
    fn text_has_no_label() {
        let shape = text(v(0.0, 0.0), "7", 10.0);

        assert_eq!(shape.label(), None);
        assert_eq!(shape.clone().with_label(Some(3)), shape);
    }

    #[test]
    fn text_translate_moves_origin() {
        let mut shape = text(v(1.0, 2.0), "x", 10.0);

        shape.translate(v(10.0, -5.0));

        assert_eq!(shape, text(v(11.0, -3.0), "x", 10.0));
    }

    #[test]
    fn text_is_finite_checks_origin_and_size() {
        assert!(text(v(1.0, 2.0), "x", 10.0).is_finite());
        assert!(!text(v(f32::NAN, 2.0), "x", 10.0).is_finite());
        assert!(!text(v(1.0, 2.0), "x", f32::INFINITY).is_finite());
        assert_eq!(text(v(1.0, 2.0), "x", 10.0).style(), style(0.0));
    }

    proptest! {
        #[test]
        fn cell_fills_stay_valid(
            cols in 1_u32..8,
            rows in 1_u32..8,
            ops in prop::collection::vec((0_u32..10, 0_u32..10, any::<bool>()), 0..40),
        ) {
            let mut g = grid(Vec2::ZERO, Vec2::new(80.0, 80.0), cols, rows, 1.0);
            for (col, row, set) in ops {
                g = g.with_cell_fill(col, row, set.then(red));
            }

            let keys: Vec<(u32, u32)> = g.cell_fills().iter().map(|f| (f.row, f.col)).collect();
            prop_assert!(keys.windows(2).all(|w| w[0] < w[1]), "{keys:?}");
            prop_assert!(g.cell_fills().iter().all(|f| f.col < cols && f.row < rows));
        }
    }
    // ---- T31 shape text ---------------------------------------------------

    fn st(text: &str, size: f32) -> Option<ShapeText> {
        ShapeText::new(text.to_owned(), size)
    }

    fn cell_texts_of(shape: &Shape) -> Vec<(u32, u32, String)> {
        shape
            .cell_texts()
            .iter()
            .map(|c| (c.col, c.row, c.content.text.clone()))
            .collect()
    }

    #[test]
    fn shape_text_new_rejects_blank_text_and_bad_sizes() {
        assert!(st("a", 10.0).is_some());
        assert!(st("", 10.0).is_none());
        assert!(st(" \n ", 10.0).is_none());
        assert!(st("a", 0.0).is_none());
        assert!(st("a", -1.0).is_none());
        assert!(st("a", f32::NAN).is_none());
        assert!(st("a", f32::INFINITY).is_none());
    }

    #[test]
    fn with_shape_text_sets_and_clears_rect_and_ellipse_text() {
        for shape in [
            rect(v(0.0, 0.0), v(10.0, 10.0), 1.0, None),
            ellipse(v(0.0, 0.0), v(10.0, 10.0), 1.0, None),
        ] {
            // Act
            let with = shape.clone().with_slot_text(TextSlot::Shape, st("ab", 5.0));

            // Assert
            assert_eq!(with.slot_text(TextSlot::Shape), st("ab", 5.0).as_ref());
            let cleared = with.with_slot_text(TextSlot::Shape, None);
            assert_eq!(cleared, shape);
        }
        // Other shapes and slots are left alone.
        let g = grid(v(0.0, 0.0), v(10.0, 10.0), 2, 2, 1.0);
        assert_eq!(g.clone().with_slot_text(TextSlot::Shape, st("a", 1.0)), g);
        let r = rect(v(0.0, 0.0), v(10.0, 10.0), 1.0, None);
        let cell = TextSlot::Cell { col: 0, row: 0 };
        assert_eq!(r.clone().with_slot_text(cell, st("a", 1.0)), r);
        assert_eq!(r.slot_text(cell), None);
    }

    #[test]
    fn with_slot_text_never_fills_a_numbered_shape() {
        for shape in [
            rect(v(0.0, 0.0), v(10.0, 10.0), 1.0, None),
            ellipse(v(0.0, 0.0), v(10.0, 10.0), 1.0, None),
        ] {
            // Arrange
            let numbered = shape.with_label(Some(2));

            // Act
            let with = numbered
                .clone()
                .with_slot_text(TextSlot::Shape, st("ab", 5.0));

            // Assert: unchanged, number kept, no text.
            assert_eq!(with, numbered);
            assert_eq!(with.label(), Some(2));
            assert_eq!(with.slot_text(TextSlot::Shape), None);
        }
    }

    #[test]
    fn with_label_keeps_a_shape_with_text_unnumbered() {
        for shape in [
            rect(v(0.0, 0.0), v(10.0, 10.0), 1.0, None),
            ellipse(v(0.0, 0.0), v(10.0, 10.0), 1.0, None),
        ] {
            // Arrange
            let named = shape.with_slot_text(TextSlot::Shape, st("ab", 5.0));

            // Act
            let numbered = named.clone().with_label(Some(4));

            // Assert: text wins; clearing a label is always allowed.
            assert_eq!(numbered, named);
            assert_eq!(numbered.label(), None);
            assert_eq!(numbered.slot_text(TextSlot::Shape), st("ab", 5.0).as_ref());
            assert_eq!(named.clone().with_label(None), named);
        }
    }

    #[test]
    fn text_host_at_skips_numbered_shapes() {
        // Arrange
        let r = rect(v(0.0, 0.0), v(100.0, 50.0), 1.0, None);
        let e = ellipse(v(0.0, 0.0), v(100.0, 100.0), 1.0, None);
        let g = grid(v(0.0, 0.0), v(100.0, 100.0), 4, 4, 1.0);
        let inside = v(50.0, 25.0);

        // Act / Assert: plain shapes host text where text_slot_at says …
        assert_eq!(r.text_host_at(inside), Some(TextSlot::Shape));
        assert_eq!(e.text_host_at(inside), Some(TextSlot::Shape));
        assert_eq!(g.text_host_at(inside), g.text_slot_at(inside));
        assert_eq!(r.text_host_at(v(500.0, 500.0)), None);
        // … numbered rectangles and ellipses never do, but keep their slot.
        for shape in [r, e] {
            let numbered = shape.with_label(Some(1));
            assert_eq!(numbered.text_host_at(inside), None);
            assert_eq!(numbered.text_slot_at(inside), Some(TextSlot::Shape));
        }
    }

    #[test]
    fn with_cell_text_keeps_cells_sorted_unique_and_in_range() {
        // Arrange
        let cell = |col, row| TextSlot::Cell { col, row };
        let g = grid(v(0.0, 0.0), v(30.0, 30.0), 3, 3, 1.0);

        // Act
        let g = g
            .with_slot_text(cell(2, 1), st("c", 1.0))
            .with_slot_text(cell(0, 0), st("a", 1.0))
            .with_slot_text(cell(1, 1), st("b", 1.0))
            .with_slot_text(cell(0, 0), st("A", 2.0))
            .with_slot_text(cell(3, 0), st("x", 1.0))
            .with_slot_text(cell(0, 9), st("x", 1.0));

        // Assert: sorted by (row, col), one per cell, in range.
        assert_eq!(
            cell_texts_of(&g),
            [
                (0, 0, "A".to_owned()),
                (1, 1, "b".to_owned()),
                (2, 1, "c".to_owned())
            ]
        );
        assert_eq!(g.slot_text(cell(0, 0)), st("A", 2.0).as_ref());
        let g = g.with_slot_text(cell(1, 1), None);
        assert_eq!(cell_texts_of(&g).len(), 2);
        assert_eq!(g.slot_text(cell(1, 1)), None);
    }

    #[test]
    fn text_slot_at_finds_interior_or_cell() {
        let r = rect(v(0.0, 0.0), v(100.0, 50.0), 1.0, None);
        let e = ellipse(v(0.0, 0.0), v(100.0, 100.0), 1.0, None);
        let g = grid(v(0.0, 0.0), v(100.0, 100.0), 4, 4, 1.0);
        let line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(10.0, 10.0),
            style: style(1.0),
        };

        assert_eq!(r.text_slot_at(v(50.0, 25.0)), Some(TextSlot::Shape));
        assert_eq!(r.text_slot_at(v(150.0, 25.0)), None);
        assert_eq!(e.text_slot_at(v(50.0, 50.0)), Some(TextSlot::Shape));
        assert_eq!(e.text_slot_at(v(2.0, 2.0)), None, "outside the ellipse");
        assert_eq!(
            g.text_slot_at(v(30.0, 60.0)),
            Some(TextSlot::Cell { col: 1, row: 2 })
        );
        assert_eq!(line.text_slot_at(v(5.0, 5.0)), None);
        assert_eq!(r.text_slot_at(v(f32::NAN, 0.0)), None);
    }

    #[test]
    fn text_frame_is_scaled_box_inscribed_rect_or_cell() {
        // Rectangle: its box scaled by SHAPE_TEXT_FILL about the centre.
        let r = rect(v(0.0, 0.0), v(100.0, 50.0), 1.0, None);
        let Some(frame) = r.text_frame(TextSlot::Shape) else {
            panic!("a rectangle has a text frame");
        };
        assert!(approx_eq(SHAPE_TEXT_FILL, 0.8, 1e-6));
        assert_aabb_eq(frame, v(10.0, 5.0), v(90.0, 45.0));

        // Ellipse: the inscribed rectangle (box / sqrt 2), scaled.
        let e = ellipse(v(0.0, 0.0), v(100.0, 100.0), 1.0, None);
        let Some(frame) = e.text_frame(TextSlot::Shape) else {
            panic!("an ellipse has a text frame");
        };
        let half = 50.0 / 2.0_f32.sqrt() * 0.8;
        assert_aabb_eq(
            frame,
            v(50.0 - half, 50.0 - half),
            v(50.0 + half, 50.0 + half),
        );

        // Grid cell (1, 2) of a 4 × 4 grid over 100 × 100.
        let g = grid(v(0.0, 0.0), v(100.0, 100.0), 4, 4, 1.0);
        let Some(frame) = g.text_frame(TextSlot::Cell { col: 1, row: 2 }) else {
            panic!("a grid cell has a text frame");
        };
        assert_aabb_eq(frame, v(27.5, 52.5), v(47.5, 72.5));

        // Corner `a` at the bottom right: cell (0, 0) is there.
        let flipped = grid(v(100.0, 100.0), v(0.0, 0.0), 4, 4, 1.0);
        let Some(frame) = flipped.text_frame(TextSlot::Cell { col: 0, row: 0 }) else {
            panic!("a grid cell has a text frame");
        };
        assert_aabb_eq(frame, v(77.5, 77.5), v(97.5, 97.5));

        // No frame for a missing cell, a wrong slot or another shape.
        assert!(g.text_frame(TextSlot::Cell { col: 4, row: 0 }).is_none());
        assert!(g.text_frame(TextSlot::Shape).is_none());
        assert!(r.text_frame(TextSlot::Cell { col: 0, row: 0 }).is_none());
    }

    #[test]
    fn shape_texts_are_centred_and_fitted_in_their_frames() {
        // Arrange: "ab" at size 10 is 12 × 12.5 and fits the 80 × 40 frame.
        let r = rect(v(0.0, 0.0), v(100.0, 50.0), 1.0, None)
            .with_slot_text(TextSlot::Shape, st("ab", 10.0));

        // Act
        let placed = r.placed_texts();

        // Assert
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].text, "ab");
        assert!(approx_eq(placed[0].size, 10.0, EPS));
        assert_vec_eq(placed[0].origin, v(44.0, 18.75));

        // Too wide: ten cells at size 20 shrink to 80 / 6.
        let wide = rect(v(0.0, 0.0), v(100.0, 50.0), 1.0, None)
            .with_slot_text(TextSlot::Shape, st("abcdefghij", 20.0));
        let placed = wide.placed_texts();
        assert!(approx_eq(placed[0].size, 80.0 / 6.0, 1e-3));
        assert_vec_eq(placed[0].origin, v(10.0, 25.0 - 1.25 * 40.0 / 6.0));

        // Grid cells, in (row, col) order.
        let g = grid(v(0.0, 0.0), v(100.0, 100.0), 4, 4, 1.0)
            .with_slot_text(TextSlot::Cell { col: 1, row: 1 }, st("b", 4.0))
            .with_slot_text(TextSlot::Cell { col: 0, row: 0 }, st("a", 4.0));
        let placed = g.placed_texts();
        assert_eq!(placed.len(), 2);
        assert_eq!(placed[0].text, "a");
        assert_vec_eq(placed[0].origin, v(12.5 - 1.2, 12.5 - 2.5));
        assert_eq!(placed[1].text, "b");

        // A shape without text places nothing.
        assert_eq!(rect(v(0.0, 0.0), v(9.0, 9.0), 1.0, None).placed_texts(), []);
    }

    #[test]
    fn grid_cell_step_follows_reading_order_on_screen() {
        // Arrange: 3 × 2, `a` top-left.
        let g = grid(v(0.0, 0.0), v(30.0, 20.0), 3, 2, 1.0);

        // Act / Assert
        assert_eq!(g.grid_cell_step(0, 0, CellStep::Next), Some((1, 0)));
        assert_eq!(g.grid_cell_step(2, 0, CellStep::Next), Some((0, 1)));
        assert_eq!(
            g.grid_cell_step(2, 1, CellStep::Next),
            Some((0, 0)),
            "wraps"
        );
        assert_eq!(
            g.grid_cell_step(0, 0, CellStep::Prev),
            Some((2, 1)),
            "wraps"
        );
        assert_eq!(g.grid_cell_step(0, 1, CellStep::Prev), Some((2, 0)));
        assert_eq!(g.grid_cell_step(1, 0, CellStep::Down), Some((1, 1)));
        assert_eq!(g.grid_cell_step(1, 1, CellStep::Down), None, "bottom row");
        assert_eq!(g.grid_cell_step(1, 1, CellStep::Up), Some((1, 0)));
        assert_eq!(g.grid_cell_step(1, 0, CellStep::Up), None, "top row");

        // `a` bottom-right: col 0 is the right column, row 0 the bottom row.
        let flipped = grid(v(30.0, 20.0), v(0.0, 0.0), 3, 2, 1.0);
        assert_eq!(flipped.grid_cell_step(2, 1, CellStep::Next), Some((1, 1)));
        assert_eq!(flipped.grid_cell_step(0, 1, CellStep::Next), Some((2, 0)));
        assert_eq!(flipped.grid_cell_step(2, 1, CellStep::Down), Some((2, 0)));
        assert_eq!(flipped.grid_cell_step(2, 0, CellStep::Down), None);

        // Out of range or not a grid.
        assert_eq!(g.grid_cell_step(3, 0, CellStep::Next), None);
        let r = rect(v(0.0, 0.0), v(9.0, 9.0), 1.0, None);
        assert_eq!(r.grid_cell_step(0, 0, CellStep::Next), None);
    }

    #[test]
    fn translate_keeps_shape_and_cell_text() {
        // Arrange
        let mut r = rect(v(0.0, 0.0), v(100.0, 50.0), 1.0, None)
            .with_slot_text(TextSlot::Shape, st("ab", 10.0));
        let mut g = grid(v(0.0, 0.0), v(100.0, 100.0), 4, 4, 1.0)
            .with_slot_text(TextSlot::Cell { col: 1, row: 1 }, st("b", 4.0));
        let (r0, g0) = (r.placed_texts()[0].origin, g.placed_texts()[0].origin);

        // Act
        r.translate(v(5.0, -3.0));
        g.translate(v(5.0, -3.0));

        // Assert
        assert_eq!(r.slot_text(TextSlot::Shape), st("ab", 10.0).as_ref());
        assert_vec_eq(r.placed_texts()[0].origin, r0 + v(5.0, -3.0));
        assert_vec_eq(g.placed_texts()[0].origin, g0 + v(5.0, -3.0));
    }

    // ---- T49 AC-1 heap estimate --------------------------------------------

    #[test]
    fn shape_heap_bytes_counts_points_widths_and_text() {
        // Arrange
        let points = vec![v(0.0, 0.0); 10];
        let widths = vec![1.0_f32; 10];
        let stroke_bytes = points.capacity() * std::mem::size_of::<Vec2>()
            + widths.capacity() * std::mem::size_of::<f32>();
        let stroke = Shape::Stroke {
            points,
            widths: Some(widths),
            style: style(2.0),
        };
        let words = String::from("hello");
        let words_bytes = words.capacity();
        let text = Shape::Text {
            origin: v(0.0, 0.0),
            text: words,
            size: 10.0,
            style: style(1.0),
        };
        let label = ShapeText::new(String::from("abc"), 12.0);
        let label_bytes = label.as_ref().map_or(0, |t| t.text.capacity());
        let rect = Shape::Rect {
            a: v(0.0, 0.0),
            b: v(10.0, 10.0),
            style: style(1.0),
            fill: None,
            label: None,
            text: label,
        };
        let fills = vec![
            CellFill {
                col: 0,
                row: 0,
                color: color(1),
            };
            2
        ];
        let cell = ShapeText::new(String::from("ab"), 12.0);
        let cell_bytes = cell.as_ref().map_or(0, |t| t.text.capacity());
        let texts: Vec<CellText> = cell
            .into_iter()
            .map(|content| CellText {
                col: 1,
                row: 0,
                content,
            })
            .collect();
        let grid_bytes = fills.capacity() * std::mem::size_of::<CellFill>()
            + texts.capacity() * std::mem::size_of::<CellText>()
            + cell_bytes;
        let grid = Shape::Grid {
            a: v(0.0, 0.0),
            b: v(20.0, 10.0),
            cols: 2,
            rows: 1,
            style: style(1.0),
            axes: false,
            fills,
            texts,
        };

        // Act / Assert
        assert_eq!(stroke.heap_bytes(), stroke_bytes);
        assert_eq!(text.heap_bytes(), words_bytes);
        assert_eq!(rect.heap_bytes(), label_bytes);
        assert_eq!(grid.heap_bytes(), grid_bytes);
        assert!(label_bytes > 0 && cell_bytes > 0);
    }

    #[test]
    fn shape_heap_bytes_of_plain_shapes_is_zero() {
        // Arrange
        let shapes = [
            Shape::Line {
                a: v(0.0, 0.0),
                b: v(1.0, 1.0),
                style: style(1.0),
            },
            Shape::Arrow {
                a: v(0.0, 0.0),
                b: v(1.0, 1.0),
                style: style(1.0),
            },
            Shape::Ellipse {
                a: v(0.0, 0.0),
                b: v(1.0, 1.0),
                style: style(1.0),
                fill: Some(color(1)),
                label: Some(3),
                text: None,
            },
            Shape::Stroke {
                points: Vec::new(),
                widths: None,
                style: style(1.0),
            },
        ];

        // Act / Assert
        for shape in &shapes {
            assert_eq!(shape.heap_bytes(), 0, "{shape:?}");
        }
    }

    // ---- T91 scaling ------------------------------------------------------

    fn scaled(shape: &Shape, sx: f32, sy: f32) -> Shape {
        match shape.scaled_about(v(0.0, 0.0), sx, sy) {
            Some(shape) => shape,
            None => panic!("{shape:?} did not scale by ({sx}, {sy})"),
        }
    }

    fn box_shape(a: Vec2, b: Vec2) -> Shape {
        Shape::Rect {
            a,
            b,
            style: style(2.0),
            fill: None,
            label: None,
            text: None,
        }
    }

    fn straight(a: Vec2, b: Vec2) -> Shape {
        Shape::Line {
            a,
            b,
            style: style(2.0),
        }
    }

    fn block(origin: Vec2, text: &str, size: f32) -> Shape {
        Shape::Text {
            origin,
            text: text.to_owned(),
            size,
            style: style(0.0),
        }
    }

    fn grid_shape(a: Vec2, b: Vec2, axes: bool) -> Shape {
        Shape::Grid {
            a,
            b,
            cols: 4,
            rows: 2,
            style: style(2.0),
            axes,
            fills: Vec::new(),
            texts: Vec::new(),
        }
    }

    #[test]
    fn scaled_about_moves_stroke_points_and_keeps_widths() {
        // Arrange
        let stroke = Shape::Stroke {
            points: vec![v(10.0, 20.0), v(30.0, 40.0)],
            widths: Some(vec![0.5, 2.0]),
            style: style(3.0),
        };

        // Act
        let Some(result) = stroke.scaled_about(v(10.0, 20.0), 2.0, 0.5) else {
            panic!("the stroke did not scale");
        };

        // Assert: the pivot stays put, points scale, widths do not.
        let Shape::Stroke {
            points,
            widths,
            style: got,
        } = result
        else {
            panic!("the kind changed");
        };
        assert!(points[0].approx_eq(v(10.0, 20.0), EPS));
        assert!(points[1].approx_eq(v(50.0, 30.0), EPS));
        assert_eq!(widths, Some(vec![0.5, 2.0]));
        assert!(approx_eq(got.width, 3.0, EPS));
    }

    #[test]
    fn scaled_about_moves_line_and_arrow_ends() {
        // Arrange
        let line = straight(v(1.0, 2.0), v(3.0, 4.0));
        let arrow = Shape::Arrow {
            a: v(1.0, 2.0),
            b: v(3.0, 4.0),
            style: style(2.0),
        };

        // Act / Assert
        for shape in [line, arrow] {
            match scaled(&shape, 2.0, 3.0) {
                Shape::Line { a, b, style } | Shape::Arrow { a, b, style } => {
                    assert!(a.approx_eq(v(2.0, 6.0), EPS));
                    assert!(b.approx_eq(v(6.0, 12.0), EPS));
                    assert!(approx_eq(style.width, 2.0, EPS));
                }
                other => panic!("the kind changed: {other:?}"),
            }
        }
    }

    #[test]
    fn scaled_about_moves_boxes_and_keeps_cells() {
        // Arrange
        let filled =
            grid_shape(v(1.0, 1.0), v(5.0, 3.0), true).with_cell_fill(1, 1, Some(ColorId::INK));

        // Act
        let result = scaled(&filled, 2.0, 4.0);

        // Assert
        let Shape::Grid {
            a,
            b,
            cols,
            rows,
            axes,
            ..
        } = result.clone()
        else {
            panic!("the kind changed");
        };
        assert!(a.approx_eq(v(2.0, 4.0), EPS) && b.approx_eq(v(10.0, 12.0), EPS));
        assert_eq!((cols, rows), (4, 2));
        assert!(axes);
        assert_eq!(result.cell_fill(1, 1), Some(ColorId::INK));

        let ellipse = Shape::Ellipse {
            a: v(1.0, 1.0),
            b: v(2.0, 3.0),
            style: style(1.0),
            fill: None,
            label: Some(3),
            text: None,
        };
        match scaled(&ellipse, 3.0, 2.0) {
            Shape::Ellipse { a, b, label, .. } => {
                assert!(a.approx_eq(v(3.0, 2.0), EPS) && b.approx_eq(v(6.0, 6.0), EPS));
                assert_eq!(label, Some(3));
            }
            other => panic!("the kind changed: {other:?}"),
        }
    }

    #[test]
    fn scaled_about_scales_text_block_origin_and_size() {
        // Act
        let result = scaled(&block(v(10.0, 20.0), "ab", 8.0), 2.0, 2.0);

        // Assert
        match result {
            Shape::Text { origin, size, .. } => {
                assert!(origin.approx_eq(v(20.0, 40.0), EPS));
                assert!(approx_eq(size, 16.0, EPS));
            }
            other => panic!("the kind changed: {other:?}"),
        }
    }

    #[test]
    fn scaled_about_scales_shape_and_cell_text() {
        // Arrange
        let host =
            box_shape(v(0.0, 0.0), v(100.0, 100.0)).with_slot_text(TextSlot::Shape, st("a", 10.0));
        let table = grid_shape(v(0.0, 0.0), v(100.0, 100.0), false)
            .with_slot_text(TextSlot::Cell { col: 1, row: 0 }, st("b", 20.0));

        // Act
        let host = scaled(&host, 3.0, 3.0);
        let table = scaled(&table, 0.5, 0.5);

        // Assert
        let size = |shape: &Shape, slot| shape.slot_text(slot).map(|t: &ShapeText| t.size);
        assert!(size(&host, TextSlot::Shape).is_some_and(|s| approx_eq(s, 30.0, EPS)));
        assert!(
            size(&table, TextSlot::Cell { col: 1, row: 0 })
                .is_some_and(|s| approx_eq(s, 10.0, EPS))
        );
    }

    #[test]
    fn scaled_about_uneven_text_follows_smaller_factor() {
        // Act: x doubles, y grows only by half.
        let result = scaled(&block(v(10.0, 10.0), "ab", 8.0), 2.0, 1.5);

        // Assert: the size follows 1.5, the origin each axis.
        match result {
            Shape::Text { origin, size, .. } => {
                assert!(origin.approx_eq(v(20.0, 15.0), EPS));
                assert!(approx_eq(size, 12.0, EPS));
            }
            other => panic!("the kind changed: {other:?}"),
        }
    }

    #[test]
    fn geometry_bounds_leave_out_outline_and_axes() {
        // Arrange: a wide outline and a band of grid indices.
        let wide = box_shape(v(0.0, 0.0), v(10.0, 20.0));
        let indexed = grid_shape(v(0.0, 0.0), v(40.0, 20.0), true);
        let arrow = Shape::Arrow {
            a: v(0.0, 0.0),
            b: v(10.0, 0.0),
            style: style(4.0),
        };

        // Act / Assert
        for (shape, far) in [
            (wide, v(10.0, 20.0)),
            (indexed, v(40.0, 20.0)),
            (arrow, v(10.0, 0.0)),
        ] {
            let g = shape.geometry_bounds();
            assert!(g.min.approx_eq(v(0.0, 0.0), EPS), "{shape:?}: {g:?}");
            assert!(g.max.approx_eq(far, EPS), "{shape:?}: {g:?}");
        }
        let text = block(v(5.0, 5.0), "ab", 10.0);
        assert_eq!(text.geometry_bounds(), text.bounds());
    }

    #[test]
    fn min_scale_limits_each_side_of_a_box() {
        // Act / Assert
        assert!(
            box_shape(v(0.0, 0.0), v(100.0, 50.0))
                .min_scale()
                .approx_eq(v(0.04, 0.08), EPS)
        );
        assert!(
            box_shape(v(0.0, 0.0), v(100.0, 0.0))
                .min_scale()
                .approx_eq(v(0.04, 0.0), EPS)
        );
    }

    #[test]
    fn min_scale_limits_only_the_longest_side_of_a_line() {
        // Act / Assert
        assert!(
            straight(v(0.0, 0.0), v(100.0, 10.0))
                .min_scale()
                .approx_eq(v(0.04, 0.0), EPS)
        );
        assert!(
            straight(v(0.0, 0.0), v(10.0, 100.0))
                .min_scale()
                .approx_eq(v(0.0, 0.04), EPS)
        );
    }

    #[test]
    fn min_scale_limits_the_size_of_text() {
        // Act / Assert
        assert!(
            block(v(0.0, 0.0), "ab", 20.0)
                .min_scale()
                .approx_eq(v(0.2, 0.2), EPS)
        );
    }

    #[test]
    fn min_scale_keeps_small_shapes_from_shrinking() {
        // Act / Assert
        assert!(
            box_shape(v(0.0, 0.0), v(2.0, 100.0))
                .min_scale()
                .approx_eq(v(1.0, 0.04), EPS)
        );
        assert!(
            straight(v(0.0, 0.0), v(2.0, 1.0))
                .min_scale()
                .approx_eq(v(1.0, 0.0), EPS)
        );
        assert!(
            block(v(0.0, 0.0), "ab", 3.0)
                .min_scale()
                .approx_eq(v(1.0, 1.0), EPS)
        );
    }

    #[test]
    fn scaled_about_rejects_bad_factors() {
        // Arrange
        let shape = box_shape(v(1.0, 1.0), v(2.0, 2.0));

        // Act / Assert
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
            assert!(shape.scaled_about(v(0.0, 0.0), bad, 1.0).is_none(), "{bad}");
            assert!(shape.scaled_about(v(0.0, 0.0), 1.0, bad).is_none(), "{bad}");
        }
        assert!(shape.scaled_about(v(f32::NAN, 0.0), 2.0, 2.0).is_none());
    }

    #[test]
    fn scaled_about_rejects_overflow() {
        // Arrange: results beyond the finite range.
        let far = box_shape(v(1e38, 0.0), v(3e38, 1.0));
        let far_text = block(v(3e38, 0.0), "ab", 8.0);

        // Act / Assert
        assert!(far.scaled_about(v(0.0, 0.0), 2.0, 1.0).is_none());
        assert!(far_text.scaled_about(v(0.0, 0.0), 2.0, 2.0).is_none());
    }

    #[test]
    fn scaled_about_rejects_a_side_longer_than_a_float() {
        // Arrange: both corners stay finite, their distance does not.
        let (a, b) = (v(0.0, -1.7e38), v(1.0, 1.0e38));

        // Act / Assert
        for shape in [box_shape(a, b), straight(a, b)] {
            assert!(
                shape.scaled_about(v(0.0, 0.0), 1.0, 1.7).is_none(),
                "{shape:?}"
            );
        }
    }

    #[test]
    fn scaled_about_caps_text_at_the_largest_size() {
        // Arrange: already close to the limit, in a block and in a shape.
        let near = MAX_TEXT_SIZE * 0.9;
        let text = block(v(0.0, 0.0), "ab", near);
        let host =
            box_shape(v(0.0, 0.0), v(10.0, 10.0)).with_slot_text(TextSlot::Shape, st("a", near));

        // Act
        let text = scaled(&text, 2.0, 2.0);
        let host = scaled(&host, 2.0, 2.0);

        // Assert
        let Shape::Text { size, .. } = text else {
            panic!("the kind changed");
        };
        assert!(approx_eq(size, MAX_TEXT_SIZE, EPS));
        let hosted = host.slot_text(TextSlot::Shape).map(|t| t.size);
        assert!(hosted.is_some_and(|s| approx_eq(s, MAX_TEXT_SIZE, EPS)));
    }

    // ---- T255 images ---------------------------------------------------------

    use crate::core::image::testkit::{data, data_of, image_shape};
    use crate::core::image::{Crop, ImageData};

    /// The left half of `image`, in the box from `a` to `b`.
    fn left_half(a: Vec2, b: Vec2, image: &ImageData) -> Shape {
        Shape::Image {
            a,
            b,
            data: image.clone(),
            crop: Crop::new(v(0.0, 0.0), v(0.5, 1.0)).unwrap_or_else(|| panic!("a good crop")),
            dark: true,
            source: None,
        }
    }

    #[test]
    fn image_clone_shares_the_data() {
        // Arrange
        let image = data(4, 2, 100);
        let shape = image_shape(10.0, 20.0, 40.0, 20.0, &image);

        // Act
        let copy = shape.clone();
        let mut moved = shape.clone();
        moved.translate(v(5.0, -5.0));
        let grown = scaled(&shape, 2.0, 2.0);

        // Assert
        assert_eq!(copy, shape);
        for other in [&copy, &moved, &grown] {
            assert!(data_of(other).shares(&image), "{other:?}");
        }
        assert_aabb_eq(moved.bounds(), v(15.0, 15.0), v(55.0, 35.0));
    }

    #[test]
    fn image_hit_and_bounds_are_the_box() {
        // Arrange
        let shape = image_shape(10.0, 20.0, 40.0, 20.0, &data(4, 2, 100));

        // Assert: no outline around the box.
        assert_aabb_eq(shape.bounds(), v(10.0, 20.0), v(50.0, 40.0));
        assert_aabb_eq(shape.geometry_bounds(), v(10.0, 20.0), v(50.0, 40.0));

        for inside in [v(30.0, 30.0), v(11.0, 21.0), v(49.0, 39.0), v(12.0, 38.0)] {
            assert!(shape.hit(inside, 0.0), "{inside:?}");
            assert!(shape.hit_outline(inside, 0.0), "{inside:?}");
            assert!(!shape.contains(inside), "{inside:?}");
            assert_eq!(shape.text_slot_at(inside), None);
            assert_eq!(shape.text_host_at(inside), None);
        }
        for outside in [v(7.0, 30.0), v(53.0, 30.0), v(30.0, 17.0), v(30.0, 43.0)] {
            assert!(!shape.hit(outside, 2.0), "{outside:?}");
            assert!(!shape.hit_outline(outside, 2.0), "{outside:?}");
            assert!(shape.hit(outside, 4.0), "{outside:?}");
        }
        assert!(!shape.hit(v(f32::NAN, 30.0), 2.0));

        // It is not a host of anything.
        assert!(!shape.is_closed());
        assert_eq!((shape.fill(), shape.label()), (None, None));
        assert_eq!(shape.placed_texts(), Vec::new());
        assert_eq!(shape.clone().with_fill(Some(red())), shape);
        assert_eq!(shape.clone().with_label(Some(1)), shape);
        assert_eq!(
            shape.clone().with_slot_text(TextSlot::Shape, st("a", 20.0)),
            shape
        );
    }

    #[test]
    fn image_with_bad_box_is_not_finite() {
        // Arrange
        let image = data(4, 2, 100);
        let with = |a: Vec2, b: Vec2| left_half(a, b, &image);
        assert!(with(v(0.0, 0.0), v(10.0, 10.0)).is_finite());

        // Act / Assert
        for (a, b) in [
            (v(f32::NAN, 0.0), v(10.0, 10.0)),
            (v(0.0, 0.0), v(10.0, f32::INFINITY)),
            // Without area, or the wrong way round.
            (v(0.0, 0.0), v(0.0, 10.0)),
            (v(0.0, 0.0), v(10.0, 0.0)),
            (v(10.0, 0.0), v(0.0, 10.0)),
            (v(0.0, 10.0), v(10.0, 0.0)),
            // A side longer than a float.
            (v(-3e38, 0.0), v(3e38, 10.0)),
        ] {
            assert!(!with(a, b).is_finite(), "{a:?} {b:?}");
        }
    }

    #[test]
    fn image_resize_keeps_proportions() {
        // Arrange: whole, and the left half, which is a square.
        let image = data(4, 2, 100);
        let whole = image_shape(0.0, 0.0, 40.0, 20.0, &image);
        let half = left_half(v(0.0, 0.0), v(20.0, 20.0), &image);

        for (shape, w, h) in [(whole, 40.0, 20.0), (half, 20.0, 20.0)] {
            for (sx, sy, factor) in [
                (3.0, 2.0, 2.0),
                (1.5, 4.0, 1.5),
                (0.5, 1.0, 0.5),
                (2.0, 0.75, 0.75),
                (2.0, 2.0, 2.0),
            ] {
                // Act: about its top-left corner.
                let out = shape
                    .scaled_about(v(0.0, 0.0), sx, sy)
                    .unwrap_or_else(|| panic!("{sx} {sy}"));

                // Assert
                assert_aabb_eq(out.bounds(), v(0.0, 0.0), v(w * factor, h * factor));
            }
            assert_eq!(shape.scaled_about(v(0.0, 0.0), 0.0, 1.0), None);
        }
    }

    #[test]
    fn image_min_scale_limits_the_shorter_side() {
        let image = data(4, 2, 100);
        for (w, h) in [(200.0, 50.0), (50.0, 200.0)] {
            // Act
            let floor = image_shape(0.0, 0.0, w, h, &image).min_scale();

            // Assert
            assert_vec_eq(floor, v(MIN_SCALED_SIZE / 50.0, MIN_SCALED_SIZE / 50.0));
        }

        // One that is already smaller does not shrink.
        let small = image_shape(0.0, 0.0, 100.0, MIN_SCALED_SIZE / 2.0, &image);
        assert_vec_eq(small.min_scale(), v(1.0, 1.0));
    }
}
