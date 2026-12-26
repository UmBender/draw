//! Draws shapes, previews and selection.
//!
//! Everything is drawn in **screen space**: world points go through
//! [`Camera::world_to_screen`] and widths through `screen_width`
//! (ADR-T07-1). Off-screen shapes are culled by their bounding box
//! (ADR-0006). Shapes are tessellated here into a [`Batch`] and
//! submitted in bounded chunks (ADR-T24-3). Grids and labels follow
//! ADR-T16-1. Text blocks and labels use the embedded monospaced font
//! through the glyph atlas set with [`RenderCtx::set_glyph_atlas`], each glyph a quad
//! in the same batch as the shapes at its
//! [`text_layout`](crate::core::text_layout) cell (ADR-T29-1, ADR-T32-1,
//! ADR-T32-2).

use draw_gfx::gpu::{
    Camera as GfxCamera, Color, Command, CommandList, CommandOf, Geometry, Gpu, Vertex, View,
};
use draw_gfx::tessellate::tessellate_at;
use draw_gfx::text::{GlyphEntry, GlyphSource};

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use crate::core::camera::Camera;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::palette::{ColorId, Rgba, palette};
use crate::core::shape::{
    GRID_MAX_CELLS, Shape, TextSlot, arrow_head, grid_axis_labels, grid_cell_rect, grid_lines,
};
use crate::core::snap::GRID_STEP;
use crate::core::tex::{Face, Ink};
use crate::core::text_layout::{Decoration, bounds, decorations, glyphs, has_markup, typeset};
use crate::core::tools::select;
use crate::shell::glyphs::{
    GlyphAtlas, GlyphQuad, GlyphTextures, PAGE_SIDE, WHITE_UV, glyph_quad, glyph_scale, raster_px,
};
use crate::shell::render_ctx::RenderCtx;
use crate::theme;

/// Most vertices one [`Batch`] chunk holds (ADR-T24-3).
pub const BATCH_MAX_VERTICES: usize = 4_800;

/// Most indices one [`Batch`] chunk holds, a multiple of 6 so whole quads
/// fit (ADR-T24-3).
pub const BATCH_MAX_INDICES: usize = 4_800;

/// Where a [`Batch`] sends finished chunks.
pub trait MeshSink {
    /// Draws (or records) one chunk of triangles bound to atlas `page`
    /// (`None`: no glyphs, untextured), ADR-T32-2. `indices` are triangles
    /// into `vertices`.
    fn draw(&mut self, vertices: &[Vertex], indices: &[u32], page: Option<u32>);
}

/// `draws` wrapped in one pass over `target` (`None`: the window) seen
/// through `view`, cleared to `clear` first if given.
#[must_use]
pub fn wrap_pass<G: Gpu>(
    target: Option<G::Target>,
    view: View,
    clear: Option<Color>,
    draws: Vec<CommandOf<G>>,
) -> CommandList<G> {
    let mut list = CommandList::new();
    list.push(Command::BeginPass {
        target,
        view,
        clear,
    });
    for draw in draws {
        list.push(draw);
    }
    list.push(Command::EndPass);
    list
}

/// The two triangles of `dest` showing a whole texture, tinted `tint`.
/// Rows of the texture run from the bottom when `flip_y` (GL targets).
#[must_use]
pub fn texture_quad(dest: Aabb, flip_y: bool, tint: [u8; 4]) -> ([Vertex; 4], [u32; 6]) {
    let (top, bottom) = if flip_y { (1.0, 0.0) } else { (0.0, 1.0) };
    let corner = |x: f32, y: f32, u: f32, v: f32| Vertex {
        pos: [x, y],
        uv: [u, v],
        color: tint,
    };
    (
        [
            corner(dest.min.x, dest.min.y, 0.0, top),
            corner(dest.max.x, dest.min.y, 1.0, top),
            corner(dest.max.x, dest.max.y, 1.0, bottom),
            corner(dest.min.x, dest.max.y, 0.0, bottom),
        ],
        [0, 1, 2, 0, 2, 3],
    )
}

/// Sends chunks to a [`RenderCtx`], binding the glyph page of each one
/// from the context's textures.
pub struct CtxSink<'c, G: Gpu> {
    /// Where the chunks go.
    pub(crate) ctx: &'c mut RenderCtx<G>,
}

impl<'c, G: Gpu> CtxSink<'c, G> {
    /// A sink drawing through `ctx`.
    pub fn new(ctx: &'c mut RenderCtx<G>) -> Self {
        Self { ctx }
    }
}

impl<G: Gpu> MeshSink for CtxSink<'_, G> {
    fn draw(&mut self, vertices: &[Vertex], indices: &[u32], page: Option<u32>) {
        self.ctx.draw_chunk(vertices, indices, page);
    }
}

/// A [`Batch`] drawing through a [`RenderCtx`].
type CtxBatch<'c, G> = Batch<CtxSink<'c, G>>;

/// Collects chunks as `Command::Draw` of a command list, to submit them
/// to any [`Gpu`] in one pass ([`GpuSink::into_list`]).
pub struct GpuSink<'t, G: Gpu> {
    /// The draws so far.
    list: CommandList<G>,
    /// The alpha-blend pipeline every draw uses.
    pipeline: G::Pipeline,
    /// Page textures, to bind a chunk's page.
    textures: &'t GlyphTextures<G>,
}

impl<'t, G: Gpu> GpuSink<'t, G> {
    /// An empty sink drawing with `pipeline`, binding pages of `textures`.
    pub fn new(pipeline: G::Pipeline, textures: &'t GlyphTextures<G>) -> Self {
        Self {
            list: CommandList::new(),
            pipeline,
            textures,
        }
    }

    /// The draws wrapped in one pass over the screen of `view`, without
    /// clearing it.
    #[must_use]
    pub fn into_list(self, view: View) -> CommandList<G> {
        let mut out = CommandList::new();
        out.push(Command::BeginPass {
            target: None,
            view,
            clear: None,
        });
        for command in self.list.commands() {
            out.push(command.clone());
        }
        out.push(Command::EndPass);
        out
    }
}

impl<G: Gpu> MeshSink for GpuSink<'_, G> {
    fn draw(&mut self, vertices: &[Vertex], indices: &[u32], page: Option<u32>) {
        self.list.push(Command::Draw {
            pipeline: self.pipeline,
            texture: page.and_then(|page| self.textures.get(page).cloned()),
            geometry: Geometry::Inline {
                vertices: vertices.to_vec(),
                indices: indices.to_vec(),
            },
        });
    }
}

/// Collects triangles and glyph quads and submits them in chunks of at
/// most [`BATCH_MAX_VERTICES`] / [`BATCH_MAX_INDICES`] (ADR-T24-3). Shapes
/// sample the white block of the chunk's atlas page, so they share chunks
/// with glyphs; a chunk is bound to one page (ADR-T32-2). Callers
/// [`Batch::flush`] before drawing anything outside the batch.
pub struct Batch<S: MeshSink> {
    /// The chunk being filled.
    mesh: Chunk,
    /// Receives finished chunks.
    sink: S,
    /// Atlas page the chunk's glyphs come from (ADR-T32-2).
    page: Option<u32>,
}

/// The triangles of the chunk being filled.
struct Chunk {
    /// Vertices, in order.
    vertices: Vec<Vertex>,
    /// Triangle indices into `vertices`.
    indices: Vec<u32>,
}

/// The vertex bytes of `color`, as macroquad's `Vertex::new` made them.
fn vertex_at(x: f32, y: f32, u: f32, v: f32, color: Color) -> Vertex {
    Vertex {
        pos: [x, y],
        uv: [u, v],
        color: color.into(),
    }
}

impl<S: MeshSink> Batch<S> {
    /// An empty batch sending chunks to `sink`.
    pub fn new(sink: S) -> Self {
        Self {
            mesh: Chunk {
                vertices: Vec::with_capacity(BATCH_MAX_VERTICES),
                indices: Vec::with_capacity(BATCH_MAX_INDICES),
            },
            sink,
            page: None,
        }
    }

    /// Adds triangle `a b c`.
    pub fn triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        let base = self.reserve(3, 3);
        for p in [a, b, c] {
            self.vertex(p, color);
        }
        self.mesh.indices.extend([base, base + 1, base + 2]);
    }

    /// Adds an axis-aligned rectangle as one quad.
    pub fn rect(&mut self, rect: Aabb, color: Color) {
        let (min, max) = (rect.min, rect.max);
        self.quad(
            [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)],
            color,
        );
    }

    /// Adds segment `a → b` as a quad `width` pixels wide with flat ends,
    /// like macroquad's `draw_line`. A zero-length segment adds nothing.
    pub fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        let d = b - a;
        let len = d.length();
        if !len.is_finite() || len <= 0.0 {
            return;
        }
        let n = Vec2::new(-d.y, d.x) * (width * 0.5 / len);
        self.quad([a + n, b + n, b - n, a - n], color);
    }

    /// Adds a triangle fan around `center`: one triangle per consecutive
    /// pair of `rim` points (pass the first point again at the end to close
    /// the loop).
    pub fn fan(&mut self, center: Vec2, rim: impl ExactSizeIterator<Item = Vec2>, color: Color) {
        let points = rim.len();
        if points < 2 {
            return;
        }
        let base = self.reserve(1 + points, 3 * (points - 1));
        self.vertex(center, color);
        for p in rim {
            self.vertex(p, color);
        }
        for i in 1..points as u32 {
            self.mesh.indices.extend([base, base + i, base + i + 1]);
        }
    }

    /// Adds a strip of quads between consecutive `(outer, inner)` pairs. A
    /// strip longer than a chunk continues in the next one (ADR-T24-4).
    pub fn strip(&mut self, pairs: impl IntoIterator<Item = (Vec2, Vec2)>, color: Color) {
        let mut last = None;
        for pair in pairs {
            last = Some(self.strip_push(last, pair, color));
        }
    }

    /// Adds a polyline of screen `points` `width` pixels wide as one strip
    /// with mitred joins, skipping points closer than
    /// [`STROKE_MIN_STEP_PX`] to the last kept one. Where the mitre would
    /// exceed [`MITER_LIMIT`] half-widths the strip breaks; thick lines
    /// ([`stroke_needs_joints`]) get round discs at breaks and ends. A
    /// single point is a dot (ADR-T24-4).
    pub fn polyline(&mut self, points: impl IntoIterator<Item = Vec2>, width: f32, color: Color) {
        self.polyline_widths(points.into_iter().map(|p| (p, width)), color);
    }

    /// [`Batch::polyline`] with a width per point: each strip pair is
    /// offset by its own point's half-width, and caps and breaks are discs
    /// of that point's width (ADR-T35-2).
    pub fn polyline_widths(&mut self, points: impl IntoIterator<Item = (Vec2, f32)>, color: Color) {
        let mut points = points.into_iter();
        let Some((first, first_width)) = points.next() else {
            return;
        };
        // The previous kept point, its half-width and whether it gets discs.
        let (mut prev, mut h, mut round) =
            (first, first_width * 0.5, stroke_needs_joints(first_width));
        let mut prev_normal = None::<Vec2>;
        let mut last = None;
        for (p, width) in points {
            let d = p - prev;
            let len = d.length();
            // Also skips non-finite steps.
            if !len.is_finite() || len < STROKE_MIN_STEP_PX {
                continue;
            }
            let n = Vec2::new(-d.y, d.x) * (1.0 / len);
            match prev_normal {
                None => {
                    if round {
                        self.disc(prev, h, color);
                    }
                    last = Some(self.strip_push(None, (prev + n * h, prev - n * h), color));
                }
                Some(n0) => {
                    // cos² of half the turn; the mitre is h / cos(turn / 2).
                    let c = n0.dot(n);
                    if f32::midpoint(1.0, c) * MITER_LIMIT * MITER_LIMIT >= 1.0 {
                        let offset = (n0 + n) * (h / (1.0 + c));
                        last = Some(self.strip_push(last, (prev + offset, prev - offset), color));
                    } else {
                        self.strip_push(last, (prev + n0 * h, prev - n0 * h), color);
                        if round {
                            self.disc(prev, h, color);
                        }
                        last = Some(self.strip_push(None, (prev + n * h, prev - n * h), color));
                    }
                }
            }
            (prev, prev_normal) = (p, Some(n));
            (h, round) = (width * 0.5, stroke_needs_joints(width));
        }
        match prev_normal {
            None => self.disc(first, h, color),
            Some(n0) => {
                self.strip_push(last, (prev + n0 * h, prev - n0 * h), color);
                if round {
                    self.disc(prev, h, color);
                }
            }
        }
    }

    /// Adds a filled disc of `radius` pixels centred at `center`.
    pub fn disc(&mut self, center: Vec2, radius: f32, color: Color) {
        let n = circle_segments(radius);
        self.fan(center, unit_circle(n).map(|u| center + u * radius), color);
    }

    /// Sends the current chunk to the sink, if it holds anything.
    pub fn flush(&mut self) {
        if !self.mesh.indices.is_empty() {
            self.sink
                .draw(&self.mesh.vertices, &self.mesh.indices, self.page);
        }
        self.mesh.vertices.clear();
        self.mesh.indices.clear();
    }

    /// Adds a glyph quad from atlas `page`, flushing first if the chunk's
    /// glyphs come from another page (ADR-T32-2).
    pub fn glyph(&mut self, quad: &GlyphQuad, page: u32, color: Color) {
        if self.page.is_some_and(|current| current != page) {
            self.flush();
        }
        self.page = Some(page);
        let base = self.reserve(4, 6);
        let (min, max, uv0, uv1) = (quad.min, quad.max, quad.uv_min, quad.uv_max);
        for (x, y, u, v) in [
            (min.x, min.y, uv0.x, uv0.y),
            (max.x, min.y, uv1.x, uv0.y),
            (max.x, max.y, uv1.x, uv1.y),
            (min.x, max.y, uv0.x, uv1.y),
        ] {
            self.mesh.vertices.push(vertex_at(x, y, u, v, color));
        }
        self.mesh
            .indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// The sink, for work that must happen between two chunks.
    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.sink
    }

    /// Flushes and returns the sink.
    pub fn finish(mut self) -> S {
        self.flush();
        self.sink
    }

    /// Adds a quad with `corners` in order around it.
    fn quad(&mut self, corners: [Vec2; 4], color: Color) {
        let base = self.reserve(4, 6);
        for p in corners {
            self.vertex(p, color);
        }
        self.mesh
            .indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Adds `pair` to a strip whose previous pair is `last` (its first
    /// vertex index in the current chunk, and its points), joined by a quad;
    /// `None` starts a strip. If the quad does not fit, the chunk is flushed
    /// and the previous pair repeated in the next one. Returns the new last.
    fn strip_push(
        &mut self,
        last: Option<(u32, (Vec2, Vec2))>,
        pair: (Vec2, Vec2),
        color: Color,
    ) -> (u32, (Vec2, Vec2)) {
        let Some((mut prev_index, prev)) = last else {
            // Room for the first quad too, so the pair is not stranded.
            let base = self.reserve(4, 6);
            self.vertex(pair.0, color);
            self.vertex(pair.1, color);
            return (base, pair);
        };
        let mesh = &self.mesh;
        if mesh.vertices.len() + 2 > BATCH_MAX_VERTICES
            || mesh.indices.len() + 6 > BATCH_MAX_INDICES
        {
            self.flush();
            prev_index = 0;
            self.vertex(prev.0, color);
            self.vertex(prev.1, color);
        }
        // At most BATCH_MAX_VERTICES, which fits in u32.
        let base = self.mesh.vertices.len() as u32;
        self.vertex(pair.0, color);
        self.vertex(pair.1, color);
        let (o0, i0, o1, i1) = (prev_index, prev_index + 1, base, base + 1);
        self.mesh.indices.extend([o0, o1, i0, i0, o1, i1]);
        (base, pair)
    }

    /// Makes room for `vertices` more vertices and `indices` more indices,
    /// flushing first if they would not fit. Returns the index the first new
    /// vertex gets. A single fan or quad never exceeds a chunk: the largest
    /// is a disc of [`MAX_SEGMENTS`] segments; strips continue across chunks.
    fn reserve(&mut self, vertices: usize, indices: usize) -> u32 {
        let mesh = &self.mesh;
        if mesh.vertices.len() + vertices > BATCH_MAX_VERTICES
            || mesh.indices.len() + indices > BATCH_MAX_INDICES
        {
            self.flush();
        }
        // At most BATCH_MAX_VERTICES, which fits in u32.
        self.mesh.vertices.len() as u32
    }

    /// Appends one untextured vertex at screen point `p`.
    fn vertex(&mut self, p: Vec2, color: Color) {
        self.mesh
            .vertices
            .push(vertex_at(p.x, p.y, WHITE_UV[0], WHITE_UV[1], color));
    }
}

/// Smallest on-screen outline width in pixels (ADR-0013).
pub const MIN_SCREEN_WIDTH_PX: f32 = 1.0;

/// Strokes wider than this many pixels get round joints and caps.
pub const JOINT_THRESHOLD_PX: f32 = 2.0;

/// Polyline points closer than this many pixels to the last kept point are
/// skipped (the chord tolerance, ADR-T24-4).
pub const STROKE_MIN_STEP_PX: f32 = CHORD_TOLERANCE_PX;

/// Longest polyline mitre, in half-widths, before the strip breaks
/// (ADR-T24-4).
pub const MITER_LIMIT: f32 = 1.2;

/// Extra pixels around the viewport kept when culling, covering the
/// overhang of outlines clamped to [`MIN_SCREEN_WIDTH_PX`].
pub const CULL_MARGIN_PX: f32 = 2.0;

/// Largest allowed distance in pixels between a circle and its polygon.
pub const CHORD_TOLERANCE_PX: f32 = 0.25;

/// Fewest segments used for a disc or ellipse.
pub const MIN_SEGMENTS: u16 = 8;

/// Most segments used for a disc or ellipse.
pub const MAX_SEGMENTS: u16 = 256;

/// Width of the selection outline in pixels, independent of zoom.
pub const SELECTION_WIDTH_PX: f32 = 1.0;

/// Gap in pixels between the selected shapes' bounds and the selection outline.
pub const SELECTION_PAD_PX: f32 = select::SELECTION_PAD_PX;

/// Labels smaller than this many pixels on screen are not drawn.
pub const LABEL_MIN_PX: f32 = 8.0;

/// Largest label font size in pixels.
pub const LABEL_MAX_PX: f32 = 256.0;

/// Label font size as a fraction of the label area's height.
pub const LABEL_HEIGHT_RATIO: f32 = 0.6;

/// Fraction of the label area's width the text may use.
pub const LABEL_WIDTH_RATIO: f32 = 0.8;

/// Width of one digit per pixel of font size (an upper bound for the
/// default font's digits).
pub const LABEL_CHAR_ASPECT: f32 = 0.6;

/// Font sizes labels are rasterized at, ascending; other sizes are scaled
/// from the nearest one at or above (or the largest).
pub const LABEL_RASTER_SIZES: [u16; 4] = [16, 32, 64, 128];

/// Smallest distance in pixels between two dots of the snap dot grid.
pub const DOT_GRID_MIN_PX: f32 = 12.0;

/// Side of one dot of the snap dot grid, in pixels.
pub const DOT_SIZE_PX: f32 = 2.0;

/// Most dots drawn in one frame.
pub const DOT_GRID_MAX_DOTS: usize = 100_000;

/// Width of an alignment guide in pixels.
pub const GUIDE_WIDTH_PX: f32 = 1.0;

/// World distance between drawn dots at `zoom`: [`GRID_STEP`] doubled until
/// the dots are at least [`DOT_GRID_MIN_PX`] apart on screen. `None` for a
/// non-finite or non-positive zoom, or one so small no spacing fits.
#[must_use]
pub fn dot_grid_spacing(zoom: f32) -> Option<f32> {
    /// Doublings tried before giving up (2^64 covers any usable zoom).
    const MAX_DOUBLINGS: u8 = 64;
    if !(zoom.is_finite() && zoom > 0.0) {
        return None;
    }
    let mut spacing = GRID_STEP;
    for _ in 0..MAX_DOUBLINGS {
        if spacing * zoom >= DOT_GRID_MIN_PX {
            return Some(spacing);
        }
        spacing *= 2.0;
    }
    None
}

/// The multiples of `spacing` on both axes inside `view`, row by row, at
/// most [`DOT_GRID_MAX_DOTS`]. Empty for a non-finite view or a spacing
/// that is not finite and positive.
pub fn dot_grid_points(view: Aabb, spacing: f32) -> impl Iterator<Item = Vec2> {
    let valid =
        spacing.is_finite() && spacing > 0.0 && view.min.is_finite() && view.max.is_finite();
    // Index range of the multiples of `spacing` in `lo..=hi`; the casts
    // saturate, and the dot cap bounds the work.
    let range = |lo: f32, hi: f32| {
        if valid {
            ((lo / spacing).ceil() as i64, (hi / spacing).floor() as i64)
        } else {
            (0, -1)
        }
    };
    let (x0, x1) = range(view.min.x, view.max.x);
    let (y0, y1) = range(view.min.y, view.max.y);
    let cols = usize::try_from(x1.saturating_sub(x0).saturating_add(1)).unwrap_or(0);
    let rows = usize::try_from(y1.saturating_sub(y0).saturating_add(1)).unwrap_or(0);
    let total = if cols.saturating_mul(rows) > DOT_GRID_MAX_DOTS {
        0
    } else {
        cols * rows
    };
    (0..total).map(move |i| {
        let col = x0.saturating_add(i64::try_from(i % cols).unwrap_or(0));
        let row = y0.saturating_add(i64::try_from(i / cols).unwrap_or(0));
        Vec2::new(col as f32 * spacing, row as f32 * spacing)
    })
}

/// On-screen outline width in pixels for a world-space `world_width`:
/// `world_width * zoom`, at least [`MIN_SCREEN_WIDTH_PX`]. A NaN, infinite or
/// negative product gives [`MIN_SCREEN_WIDTH_PX`].
#[must_use]
pub fn screen_width(world_width: f32, zoom: f32) -> f32 {
    let px = world_width * zoom;
    if px.is_finite() && px >= MIN_SCREEN_WIDTH_PX {
        px
    } else {
        MIN_SCREEN_WIDTH_PX
    }
}

/// `true` if `bounds` overlaps or touches `view`; `false` if either box has a
/// NaN coordinate (every comparison with NaN is false).
#[must_use]
pub fn is_visible(bounds: Aabb, view: Aabb) -> bool {
    bounds.intersects(&view)
}

/// World rectangle used for culling: the area visible through a viewport of
/// `viewport` pixels, grown by [`CULL_MARGIN_PX`] (in world units).
#[must_use]
pub fn cull_rect(camera: &Camera, viewport: Vec2) -> Aabb {
    camera
        .visible_world_rect(viewport)
        .expand(camera.world_len(CULL_MARGIN_PX))
}

/// Converts a palette colour to a GPU colour (channels in `0..=1`).
#[must_use]
pub fn rgba_color(rgba: Rgba) -> Color {
    let [red, green, blue, alpha] = rgba.to_f32();
    Color::rgba(red, green, blue, alpha)
}

/// The GPU colour of an opaque theme colour `0xRRGGBB` (`crate::theme`).
#[must_use]
pub fn hex_color(hex: u32) -> Color {
    rgba_color(Rgba::from_hex(hex))
}

/// The GPU colour of a theme colour `0xRRGGBB` with opacity `alpha`
/// (`crate::theme`).
#[must_use]
pub fn hex_color_alpha(hex: u32, alpha: u8) -> Color {
    rgba_color(Rgba::from_hex_alpha(hex, alpha))
}

/// `true` if a stroke `width_px` wide needs round joints, i.e. it is wider
/// than [`JOINT_THRESHOLD_PX`]. Thinner strokes skip them to stay cheap.
#[must_use]
pub fn stroke_needs_joints(width_px: f32) -> bool {
    width_px > JOINT_THRESHOLD_PX
}

/// Number of segments for a circle of `radius_px` pixels: the fewest whose
/// chord error `r (1 − cos(π/n))` is at most [`CHORD_TOLERANCE_PX`], clamped
/// to [`MIN_SEGMENTS`]`..=`[`MAX_SEGMENTS`]. A non-finite or non-positive
/// radius gives [`MIN_SEGMENTS`].
#[must_use]
pub fn circle_segments(radius_px: f32) -> u16 {
    if !radius_px.is_finite() || radius_px <= 0.0 {
        return MIN_SEGMENTS;
    }
    let ratio = f64::from(CHORD_TOLERANCE_PX) / f64::from(radius_px);
    if ratio >= 1.0 {
        return MIN_SEGMENTS;
    }
    // r (1 − cos(π/n)) ≤ tol  ⇔  π/n ≤ acos(1 − tol/r).
    let n = (std::f64::consts::PI / (1.0 - ratio).acos()).ceil();
    let (lo, hi) = (f64::from(MIN_SEGMENTS), f64::from(MAX_SEGMENTS));
    // Clamped to a u16 range, so the cast is exact.
    n.clamp(lo, hi) as u16
}

/// Screen rectangle of the selection outline: `bounds` mapped to pixels and
/// grown by [`SELECTION_PAD_PX`].
#[must_use]
pub fn selection_rect(bounds: Aabb, camera: &Camera) -> Aabb {
    Aabb::from_corners(
        camera.world_to_screen(bounds.min),
        camera.world_to_screen(bounds.max),
    )
    .expand(SELECTION_PAD_PX)
}

/// Font size in pixels for a label of `chars` characters inside an area of
/// `area` pixels: as tall as [`LABEL_HEIGHT_RATIO`] of the height, narrowed
/// so the text fits [`LABEL_WIDTH_RATIO`] of the width, capped at
/// [`LABEL_MAX_PX`]. `None` (not drawn) below [`LABEL_MIN_PX`] or for a
/// non-finite area.
#[must_use]
pub fn label_size(chars: usize, area: Vec2) -> Option<f32> {
    if !area.is_finite() {
        return None;
    }
    let text_width = chars.max(1) as f32 * LABEL_CHAR_ASPECT;
    let size = (area.y * LABEL_HEIGHT_RATIO)
        .min(area.x * LABEL_WIDTH_RATIO / text_width)
        .min(LABEL_MAX_PX);
    (size >= LABEL_MIN_PX).then_some(size)
}

/// Font size in pixels shared by every axis index of a `cols × rows` grid
/// whose cells are `cell` pixels on screen: [`label_size`] of the longest
/// index, `max(cols, rows) - 1` (ADR-T18-3).
#[must_use]
pub fn axis_label_size(cols: u32, rows: u32, cell: Vec2) -> Option<f32> {
    let longest = cols.max(rows).clamp(1, GRID_MAX_CELLS) - 1;
    label_size(longest.to_string().len(), cell)
}

/// Size in pixels of the area a label may use inside the screen rectangle
/// `rect` of a shape: the rectangle itself, or for an ellipse the largest
/// axis-aligned box inscribed in it (`rect` scaled by `1/√2`).
#[must_use]
pub fn label_area(rect: Aabb, ellipse: bool) -> Vec2 {
    let size = Vec2::new(rect.width(), rect.height());
    if ellipse {
        size * std::f32::consts::FRAC_1_SQRT_2
    } else {
        size
    }
}

/// Raster size and scale for drawing text at `size` pixels: the smallest of
/// [`LABEL_RASTER_SIZES`] at least `size` (else the largest), and the scale
/// mapping it to `size`. A NaN `size` gives the largest raster and a NaN
/// scale; callers pass sizes from [`label_size`], which are finite.
#[must_use]
pub fn label_raster(size: f32) -> (u16, f32) {
    let largest = LABEL_RASTER_SIZES[LABEL_RASTER_SIZES.len() - 1];
    let raster = LABEL_RASTER_SIZES
        .into_iter()
        .find(|&r| f32::from(r) >= size)
        .unwrap_or(largest);
    (raster, size / f32::from(raster))
}

/// Smallest on-screen text size in pixels; smaller text is not drawn
/// (ADR-T29-1).
pub const TEXT_MIN_PX: f32 = 4.0;

/// Font sizes text is rasterized at, ascending; text is drawn from the
/// smallest one at least its on-screen size, scaled down (ADR-T29-1).
pub const TEXT_RASTER_SIZES: [u16; 12] = [12, 16, 20, 24, 32, 40, 48, 64, 96, 128, 192, 256];

/// On-screen size in pixels of text of world size `size` at `zoom`; `None`
/// (not drawn) below [`TEXT_MIN_PX`] or when not finite.
#[must_use]
pub fn text_screen_px(size: f32, zoom: f32) -> Option<f32> {
    let px = size * zoom;
    (px.is_finite() && px >= TEXT_MIN_PX).then_some(px)
}

/// Raster size and scale for text of `px` pixels: the smallest of
/// [`TEXT_RASTER_SIZES`] at least `px` (else the largest), and the scale
/// mapping it to `px`.
#[must_use]
pub fn text_raster(px: f32) -> (u16, f32) {
    let largest = TEXT_RASTER_SIZES[TEXT_RASTER_SIZES.len() - 1];
    let raster = TEXT_RASTER_SIZES
        .into_iter()
        .find(|&r| f32::from(r) >= px)
        .unwrap_or(largest);
    (raster, px / f32::from(raster))
}

/// Text work of one frame, for the frame timer (T32 AC-1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStats {
    /// CPU time spent preparing and tessellating text.
    pub time: Duration,
    /// Glyphs rasterized.
    pub rasterized: usize,
}

thread_local! {
    /// The glyph atlas of text blocks and labels; none until
    /// [`set_glyph_atlas`] is called (ADR-T32-1).
    static ATLAS: RefCell<Option<GlyphAtlas>> = const { RefCell::new(None) };
    /// Text work since the last [`take_text_stats`].
    static STATS: Cell<TextStats> = Cell::new(TextStats::default());
}

impl<G: Gpu> RenderCtx<G> {
    /// Makes `atlas` the glyph atlas of text blocks and labels; until then
    /// they are not drawn (ADR-T32-1). Main thread only.
    pub fn set_glyph_atlas(&mut self, mut atlas: GlyphAtlas) {
        // Opens the first page now: creating a page texture takes ~25 ms on
        // the target, too long for the first frame with text.
        atlas.prepare('0', raster_px(TEXT_RASTER_SIZES[0], self.dpi()));
        self.sync_textures(&mut atlas);
        atlas.take_rasterized();
        ATLAS.with(|cell| *cell.borrow_mut() = Some(atlas));
    }
}

/// Starts a frame's text work: clears an atlas that overflowed in an
/// earlier frame (ADR-T32-1). Returns whether it was cleared.
#[must_use]
pub fn begin_text_frame() -> bool {
    ATLAS.with(|cell| match cell.borrow_mut().as_mut() {
        Some(atlas) if atlas.overflowed() => {
            atlas.clear();
            true
        }
        _ => false,
    })
}

/// Whether a glyph found no room in the atlas since the last clear.
#[must_use]
pub fn text_overflowed() -> bool {
    ATLAS.with(|cell| cell.borrow().as_ref().is_some_and(GlyphAtlas::overflowed))
}

/// The text work since the last call.
pub fn take_text_stats() -> TextStats {
    STATS.with(Cell::take)
}

/// Exposes the shell's [`GlyphAtlas`] as a `draw-gfx` [`GlyphSource`].
pub struct AtlasSource<'a>(pub &'a GlyphAtlas);

impl GlyphSource for AtlasSource<'_> {
    fn page_side(&self) -> u16 {
        PAGE_SIDE
    }

    fn glyph(&self, face: Face, ch: char, rpx: u16) -> Option<GlyphEntry> {
        let entry = self.0.get_in(face, ch, rpx)?;
        Some(GlyphEntry {
            page: entry.page,
            x: entry.rect.x,
            y: entry.rect.y,
            w: entry.rect.w,
            h: entry.rect.h,
            xmin: entry.xmin,
            ymin: entry.ymin,
            advance: entry.advance,
        })
    }
}

/// Current clear epoch of the canvas glyph atlas, `None` before
/// [`RenderCtx::set_glyph_atlas`] has been called.
#[must_use]
pub fn atlas_epoch() -> Option<u64> {
    ATLAS.with(|cell| cell.borrow().as_ref().map(GlyphAtlas::epoch))
}

/// Runs `prepare` on the canvas [`GlyphAtlas`], syncs its pages on `ctx`,
/// then passes an [`AtlasSource`] and the atlas epoch to `use_source`,
/// folding the elapsed time and rasterizations into [`take_text_stats`].
/// Does nothing if no atlas has been set.
pub fn with_atlas<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    prepare: impl FnOnce(&mut GlyphAtlas),
    use_source: impl FnOnce(&AtlasSource<'_>, u64),
) {
    let started = Instant::now();
    let rasterized = ATLAS.with(|cell| {
        let (rasterized, epoch) = {
            let mut guard = cell.borrow_mut();
            if let Some(atlas) = guard.as_mut() {
                prepare(atlas);
                ctx.sync_textures(atlas);
                (atlas.take_rasterized(), Some(atlas.epoch()))
            } else {
                (0, None)
            }
        };
        if let Some(epoch) = epoch
            && let Some(atlas) = cell.borrow().as_ref()
        {
            use_source(&AtlasSource(atlas), epoch);
        }
        rasterized
    });
    STATS.with(|stats| {
        let mut sum = stats.get();
        sum.time += started.elapsed();
        sum.rasterized += rasterized;
        stats.set(sum);
    });
}

/// Rasterization size and scale of a text block of world `size` through
/// `camera` at `dpi`: physical raster px and logical px per texel. `None`
/// when it is too small to draw.
fn block_raster(size: f32, camera: &Camera, dpi: f32) -> Option<(u16, f32)> {
    let px = text_screen_px(size, camera.zoom())?;
    let (raster, _) = text_raster(px);
    let rpx = raster_px(raster, dpi);
    Some((rpx, glyph_scale(px, rpx)))
}

/// Rasterization size and scale of a label of `size` logical pixels at
/// `dpi`.
fn label_glyph_raster(size: f32, dpi: f32) -> (u16, f32) {
    let (raster, _) = label_raster(size);
    let rpx = raster_px(raster, dpi);
    (rpx, glyph_scale(size, rpx))
}

/// Whether `ch` has ink to draw.
fn drawable(ch: char) -> bool {
    !(ch.is_whitespace() || ch.is_control())
}

/// Puts every glyph of a text block of world `size` seen through `camera`
/// at `dpi` into `atlas`: typeset glyphs at their scales when the text has
/// formulas (ADR-T30-1).
pub fn prepare_text_block(
    atlas: &mut GlyphAtlas,
    text: &str,
    size: f32,
    camera: &Camera,
    dpi: f32,
) {
    if !has_markup(text) {
        prepare_text_source(atlas, text, size, camera, dpi);
        return;
    }
    for ink in &typeset(text).ink {
        if let Ink::Glyph {
            ch, face, scale, ..
        } = *ink
            && let Some((rpx, _)) = block_raster(size * scale, camera, dpi)
            && drawable(ch)
        {
            atlas.prepare_in(face, ch, rpx);
        }
    }
}

/// Adds the glyphs of a text block of world `size` at world `origin` to
/// `batch`: each at its layout cell (ADR-T29-1), or typeset with its
/// rules when the text has formulas, literal source in [`warn_color`]
/// (ADR-T30-1). Glyphs missing from `atlas`, whitespace and text below
/// [`TEXT_MIN_PX`] are skipped.
#[allow(clippy::too_many_arguments)]
pub fn push_text_block<S: MeshSink>(
    batch: &mut Batch<S>,
    atlas: &GlyphAtlas,
    origin: Vec2,
    text: &str,
    size: f32,
    camera: &Camera,
    dpi: f32,
    color: Color,
) {
    if !has_markup(text) {
        push_text_source(batch, atlas, origin, text, size, camera, dpi, color);
        return;
    }
    let warn = warn_color(color);
    let at = |p: Vec2| camera.world_to_screen(origin + p * size);
    let visible = text_screen_px(size, camera.zoom()).is_some();
    let decorations = if visible {
        decorations(text)
    } else {
        Vec::new()
    };
    // Bands go under the glyphs, strikes over them (ADR-T221-1).
    for decoration in &decorations {
        if let Decoration::CodeBand { min, max } = *decoration {
            let mid = f32::midpoint(min.y, max.y);
            let px = screen_width((max.y - min.y) * size, camera.zoom());
            let band = Color::new(color.r, color.g, color.b, color.a * 0.12);
            batch.line(
                at(Vec2::new(min.x, mid)),
                at(Vec2::new(max.x, mid)),
                px,
                band,
            );
        }
    }
    for ink in &typeset(text).ink {
        match *ink {
            Ink::Glyph {
                ch,
                face,
                pos,
                scale,
                warn: warned,
            } => {
                let Some((rpx, glyph_scale)) = block_raster(size * scale, camera, dpi) else {
                    continue;
                };
                let Some(entry) = atlas.get_in(face, ch, rpx).filter(|_| drawable(ch)) else {
                    continue;
                };
                if let Some(quad) = glyph_quad(at(pos), &entry, glyph_scale) {
                    batch.glyph(&quad, entry.page, if warned { warn } else { color });
                }
            }
            Ink::Rule { a, b, width } => {
                if text_screen_px(size, camera.zoom()).is_some() {
                    let px = screen_width(width * size, camera.zoom());
                    batch.line(at(a), at(b), px, color);
                }
            }
        }
    }
    for decoration in &decorations {
        if let Decoration::Strike { a, b, width } = *decoration {
            let px = screen_width(width * size, camera.zoom());
            batch.line(at(a), at(b), px, color);
        }
    }
}

/// Colour of literal source in a formula drawn in `color`:
/// `theme::FORMULA_SOURCE`, or `theme::FORMULA_SOURCE_ALT` when `color` is
/// already that colour (ADR-T30-1, ADR-T51-1).
#[must_use]
pub fn warn_color(color: Color) -> Color {
    let source = hex_color(theme::FORMULA_SOURCE);
    let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
    if close(color.r, source.r) && close(color.g, source.g) && close(color.b, source.b) {
        hex_color(theme::FORMULA_SOURCE_ALT)
    } else {
        source
    }
}

/// [`warn_color`] as straight RGBA bytes.
#[must_use]
pub fn warn_color_rgba(color: [u8; 4]) -> [u8; 4] {
    warn_color(Color::from_rgba(color[0], color[1], color[2], color[3])).into()
}

/// Puts every glyph of a text block drawn as typed (formulas as source)
/// into `atlas`.
pub fn prepare_text_source(
    atlas: &mut GlyphAtlas,
    text: &str,
    size: f32,
    camera: &Camera,
    dpi: f32,
) {
    let Some((rpx, _)) = block_raster(size, camera, dpi) else {
        return;
    };
    for ch in text.chars().filter(|&ch| drawable(ch)) {
        atlas.prepare(ch, rpx);
    }
}

/// Adds the glyphs of a text block as typed, formulas as source, each at
/// its cell (ADR-T29-1): how the open block is drawn.
#[allow(clippy::too_many_arguments)]
pub fn push_text_source<S: MeshSink>(
    batch: &mut Batch<S>,
    atlas: &GlyphAtlas,
    origin: Vec2,
    text: &str,
    size: f32,
    camera: &Camera,
    dpi: f32,
    color: Color,
) {
    let Some((rpx, scale)) = block_raster(size, camera, dpi) else {
        return;
    };
    for glyph in glyphs(origin, text, size) {
        if !drawable(glyph.ch) {
            continue;
        }
        let Some(entry) = atlas.get(glyph.ch, rpx) else {
            continue;
        };
        if let Some(quad) = glyph_quad(camera.world_to_screen(glyph.pos), &entry, scale) {
            batch.glyph(&quad, entry.page, color);
        }
    }
}

/// Puts every glyph of a label of `size` logical pixels at `dpi` into
/// `atlas`.
pub fn prepare_text_centered(atlas: &mut GlyphAtlas, text: &str, size: f32, dpi: f32) {
    let (rpx, _) = label_glyph_raster(size, dpi);
    for ch in text.chars() {
        atlas.prepare(ch, rpx);
    }
}

/// Adds a label of `size` logical pixels to `batch`, its advance box
/// centred horizontally and its ink vertically in the screen rectangle
/// `rect`, as macroquad's `measure_text` centring did.
pub fn push_text_centered<S: MeshSink>(
    batch: &mut Batch<S>,
    atlas: &GlyphAtlas,
    text: &str,
    rect: Aabb,
    size: f32,
    dpi: f32,
    color: Color,
) {
    let (rpx, scale) = label_glyph_raster(size, dpi);
    let entries = || text.chars().filter_map(|ch| atlas.get(ch, rpx));
    let width: f32 = entries().map(|e| e.advance * scale).sum();
    let ink = entries()
        .map(|e| (e.ymin + f32::from(e.rect.h)) * scale)
        .fold(0.0, f32::max);
    let c = rect.center();
    let mut pen = Vec2::new(c.x - width * 0.5, c.y + ink * 0.5);
    for entry in entries() {
        if let Some(quad) = glyph_quad(pen, &entry, scale) {
            batch.glyph(&quad, entry.page, color);
        }
        pen.x += entry.advance * scale;
    }
}

/// Runs `prepare` on the glyph atlas, puts new glyphs on the GPU, then
/// runs `draw` with the atlas, adding the time and rasterizations to the
/// frame's [`TextStats`]. Nothing runs without an atlas.
fn with_glyphs<G: Gpu>(
    batch: &mut CtxBatch<'_, G>,
    prepare: impl FnOnce(&mut GlyphAtlas),
    draw: impl FnOnce(&mut CtxBatch<'_, G>, &GlyphAtlas),
) {
    let started = Instant::now();
    let rasterized = ATLAS.with(|cell| {
        let rasterized = {
            let mut guard = cell.borrow_mut();
            let Some(atlas) = guard.as_mut() else {
                return 0;
            };
            prepare(atlas);
            batch.sink_mut().ctx.sync_textures(atlas);
            atlas.take_rasterized()
        };
        if let Some(atlas) = cell.borrow().as_ref() {
            draw(batch, atlas);
        }
        rasterized
    });
    STATS.with(|stats| {
        let mut sum = stats.get();
        sum.time += started.elapsed();
        sum.rasterized += rasterized;
        stats.set(sum);
    });
}

impl<G: Gpu> RenderCtx<G> {
    /// Draws what lies under the shapes: the snap dot grid while grid snap
    /// is on (ADR-T17-1), as seen through `camera` in a viewport of
    /// `viewport` pixels. Nothing is drawn when the view has too many dots.
    pub fn draw_underlay(&mut self, editor: &Editor, camera: &Camera, viewport: Vec2) {
        if !editor.helpers().grid_snap {
            return;
        }
        let Some(spacing) = dot_grid_spacing(camera.zoom()) else {
            return;
        };
        let color = hex_color_alpha(theme::DOT_GRID, theme::DOT_GRID_ALPHA);
        let half = Vec2::new(DOT_SIZE_PX / 2.0, DOT_SIZE_PX / 2.0);
        let mut batch = Batch::new(CtxSink::new(self));
        for dot in dot_grid_points(camera.visible_world_rect(viewport), spacing) {
            let p = camera.world_to_screen(dot);
            batch.rect(Aabb::from_corners(p - half, p + half), color);
        }
        batch.finish();
    }

    /// Draws alignment guides, world-space segments, on top of the overlay,
    /// [`GUIDE_WIDTH_PX`] wide in `theme::GUIDE`.
    pub fn draw_guides(&mut self, guides: &[[Vec2; 2]], camera: &Camera) {
        let mut batch = Batch::new(CtxSink::new(self));
        push_guides(&mut batch, guides, camera);
        batch.finish();
    }

    /// Draws every shape whose bounds are visible through `camera` in a
    /// viewport of `viewport` pixels, in iteration order (later shapes on
    /// top).
    pub fn draw_shapes<'a>(
        &mut self,
        shapes: impl IntoIterator<Item = &'a Shape>,
        camera: &Camera,
        viewport: Vec2,
    ) {
        let view = cull_rect(camera, viewport);
        let mut batch = Batch::new(CtxSink::new(self));
        for shape in shapes {
            if is_visible(shape.bounds(), view) {
                draw_shape(&mut batch, shape, camera);
            }
        }
        batch.finish();
    }

    /// Draws the shape being created, without culling.
    pub fn draw_preview(&mut self, shape: &Shape, camera: &Camera) {
        let mut batch = Batch::new(CtxSink::new(self));
        draw_shape(&mut batch, shape, camera);
        batch.finish();
    }

    /// Draws the shape being created with feathered anti-aliased edges,
    /// falling back to [`Self::draw_preview`] for text blocks and images.
    pub fn draw_feathered_preview(&mut self, shape: &Shape, camera: &Camera) {
        if !shape.is_finite() {
            return;
        }
        if matches!(shape, Shape::Text { .. } | Shape::Image { .. }) {
            self.draw_preview(shape, camera);
            return;
        }
        let mesh = tessellate_at(shape, camera.zoom());
        let gfx_camera = GfxCamera {
            origin: [camera.offset().x, camera.offset().y],
            scale: camera.zoom(),
        };
        self.draw_world(gfx_camera, &[&mesh]);
        draw_shape_annotations(self, shape, camera);
    }

    /// Draws the text block being edited as typed, formulas as source
    /// (ADR-T30-1), in the background colour when it sits `on_fill` of a
    /// shape or cell (ADR-T31-1); any other shape as
    /// [`RenderCtx::draw_preview`] does.
    pub fn draw_source_preview(&mut self, shape: &Shape, camera: &Camera, on_fill: bool) {
        let Shape::Text {
            origin,
            text,
            size,
            style,
        } = shape
        else {
            self.draw_preview(shape, camera);
            return;
        };
        if !shape.is_finite() {
            return;
        }
        let dpi = self.dpi();
        if block_raster(*size, camera, dpi).is_none() {
            return;
        }
        let color = label_color(on_fill.then_some(style.color), color_of(style.color));
        let mut batch = Batch::new(CtxSink::new(self));
        with_glyphs(
            &mut batch,
            |atlas| prepare_text_source(atlas, text, *size, camera, dpi),
            |batch, atlas| push_text_source(batch, atlas, *origin, text, *size, camera, dpi, color),
        );
        batch.finish();
    }

    /// Draws the band behind the selected characters of the open text, one
    /// filled box for each of `bands`, weaker `on_fill` of a shape or cell.
    pub fn draw_text_selection(&mut self, bands: &[Aabb], camera: &Camera, on_fill: bool) {
        let alpha = if on_fill {
            theme::TEXT_SELECTION_ON_FILL_ALPHA
        } else {
            theme::TEXT_SELECTION_ALPHA
        };
        let color = hex_color_alpha(theme::TEXT_SELECTION_FILL, alpha);
        let mut batch = Batch::new(CtxSink::new(self));
        for band in bands {
            let [min, max] = [band.min, band.max].map(|p| camera.world_to_screen(p));
            batch.rect(Aabb::from_corners(min, max), color);
        }
        batch.finish();
    }

    /// Draws the selection outline around world `bounds`,
    /// [`SELECTION_WIDTH_PX`] wide in `theme::SELECTION_OUTLINE`.
    pub fn draw_selection(&mut self, bounds: Aabb, camera: &Camera) {
        let rect = selection_rect(bounds, camera);
        let mut batch = Batch::new(CtxSink::new(self));
        draw_rect_outline(
            &mut batch,
            rect,
            SELECTION_WIDTH_PX,
            hex_color(theme::SELECTION_OUTLINE),
        );
        batch.finish();
    }

    /// Draws the resize handles at the screen `centers`: filled squares in
    /// the canvas colour with a selection-coloured outline.
    pub fn draw_selection_handles(&mut self, centers: &[Vec2; 4]) {
        let mut batch = Batch::new(CtxSink::new(self));
        for center in centers {
            let rect = selection_handle_rect(*center);
            batch.rect(rect, hex_color(theme::CANVAS));
            draw_rect_outline(
                &mut batch,
                rect,
                SELECTION_WIDTH_PX,
                hex_color(theme::SELECTION_OUTLINE),
            );
        }
        batch.finish();
    }
}

/// Adds each guide as one quad [`GUIDE_WIDTH_PX`] wide in `theme::GUIDE`.
pub fn push_guides<S: MeshSink>(batch: &mut Batch<S>, guides: &[[Vec2; 2]], camera: &Camera) {
    let color = hex_color(theme::GUIDE);
    for [a, b] in guides {
        let (a, b) = (camera.world_to_screen(*a), camera.world_to_screen(*b));
        batch.line(a, b, GUIDE_WIDTH_PX, color);
    }
}

/// The square of the resize handle centred at screen `center`, the same
/// size at every zoom (ADR-T91-1).
#[must_use]
pub fn selection_handle_rect(center: Vec2) -> Aabb {
    Aabb::from_corners(center, center).expand(select::HANDLE_SIZE_PX * 0.5)
}

/// Adds one shape to `batch` (its labels are drawn right away, after a
/// flush); non-finite shapes are skipped.
/// Draws labels, cell texts and grid axes on top of a feathered preview
/// when the shape carries any.
fn draw_shape_annotations<G: Gpu>(ctx: &mut RenderCtx<G>, shape: &Shape, camera: &Camera) {
    let style = shape.style();
    let color = color_of(style.color);
    let to_screen = |p: Vec2| camera.world_to_screen(p);
    match shape {
        Shape::Rect { a, b, fill, .. } | Shape::Ellipse { a, b, fill, .. } => {
            let label = shown_label(shape);
            if label.is_none() && shape.placed_texts().is_empty() {
                return;
            }
            let rect = Aabb::from_corners(to_screen(*a), to_screen(*b));
            let ellipse = matches!(shape, Shape::Ellipse { .. });
            let mut batch = Batch::new(CtxSink::new(ctx));
            draw_label(&mut batch, label, rect, ellipse, label_color(*fill, color));
            draw_shape_texts(&mut batch, shape, camera, |_| label_color(*fill, color));
            batch.finish();
        }
        Shape::Grid {
            a,
            b,
            cols,
            rows,
            axes,
            ..
        } => {
            if !*axes && shape.placed_texts().is_empty() {
                return;
            }
            let (a, b) = (to_screen(*a), to_screen(*b));
            let mut batch = Batch::new(CtxSink::new(ctx));
            if *axes {
                draw_axis_labels(&mut batch, a, b, *cols, *rows, color);
            }
            let cell_color = |p: Vec2| {
                let filled = shape
                    .grid_cell_at(p)
                    .and_then(|(col, row)| shape.cell_fill(col, row));
                label_color(filled, color)
            };
            draw_shape_texts(&mut batch, shape, camera, cell_color);
            batch.finish();
        }
        Shape::Stroke { .. }
        | Shape::Line { .. }
        | Shape::Arrow { .. }
        | Shape::Text { .. }
        | Shape::Image { .. } => {}
    }
}

fn draw_shape<G: Gpu>(batch: &mut CtxBatch<'_, G>, shape: &Shape, camera: &Camera) {
    if !shape.is_finite() {
        return;
    }
    let style = shape.style();
    let width = screen_width(style.width, camera.zoom());
    let color = color_of(style.color);
    let to_screen = |p: Vec2| camera.world_to_screen(p);
    match shape {
        Shape::Stroke {
            points,
            widths: Some(widths),
            style,
        } => batch.polyline_widths(
            points.iter().zip(widths).map(|(p, factor)| {
                let width = stroke_point_width(style.width, *factor, camera.zoom());
                (camera.world_to_screen(*p), width)
            }),
            color,
        ),
        Shape::Stroke { points, .. } => draw_polyline(batch, points, camera, width, color),
        Shape::Line { a, b, .. } => {
            draw_segment(batch, to_screen(*a), to_screen(*b), width, color);
        }
        Shape::Arrow { a, b, style } => {
            let [tip, left, right] = arrow_head(*a, *b, style.width).map(to_screen);
            let base = left.lerp(right, 0.5);
            draw_segment(batch, to_screen(*a), base, width, color);
            batch.triangle(tip, left, right, color);
        }
        Shape::Rect { a, b, fill, .. } => {
            let rect = Aabb::from_corners(to_screen(*a), to_screen(*b));
            if let Some(fill) = fill {
                batch.rect(rect, color_of(*fill));
            }
            draw_rect_outline(batch, rect, width, color);
            draw_label(
                batch,
                shown_label(shape),
                rect,
                false,
                label_color(*fill, color),
            );
            draw_shape_texts(batch, shape, camera, |_| label_color(*fill, color));
        }
        Shape::Ellipse { a, b, fill, .. } => {
            let rect = Aabb::from_corners(to_screen(*a), to_screen(*b));
            let center = rect.center();
            let radii = Vec2::new(rect.width() * 0.5, rect.height() * 0.5);
            if let Some(fill) = fill {
                draw_ellipse_fill(batch, center, radii, color_of(*fill));
            }
            draw_ellipse_ring(batch, center, radii, width, color);
            draw_label(
                batch,
                shown_label(shape),
                rect,
                true,
                label_color(*fill, color),
            );
            draw_shape_texts(batch, shape, camera, |_| label_color(*fill, color));
        }
        Shape::Grid {
            a,
            b,
            cols,
            rows,
            axes,
            fills,
            ..
        } => {
            // The camera only scales and offsets, so grid lines, cells and
            // index boxes map to those of the mapped corners.
            let (a, b) = (to_screen(*a), to_screen(*b));
            // Cell fills first, so the lines stay on top (ADR-T21-1).
            for fill in fills {
                let cell = grid_cell_rect(a, b, *cols, *rows, fill.col, fill.row);
                batch.rect(cell, color_of(fill.color));
            }
            for [start, end] in grid_lines(a, b, *cols, *rows) {
                draw_band(batch, start, end, width, color);
            }
            if *axes {
                draw_axis_labels(batch, a, b, *cols, *rows, color);
            }
            // On a filled cell the text takes the background colour, like
            // a label on a filled shape.
            let cell_color = |p: Vec2| {
                let filled = shape
                    .grid_cell_at(p)
                    .and_then(|(col, row)| shape.cell_fill(col, row));
                label_color(filled, color)
            };
            draw_shape_texts(batch, shape, camera, cell_color);
        }
        Shape::Text {
            origin, text, size, ..
        } => draw_text_block(batch, *origin, text, *size, camera, color),
        Shape::Image { .. } => {
            // What is batched so far lies below the image.
            batch.flush();
            batch.sink_mut().ctx.draw_image(shape, camera);
        }
    }
}

/// The label to draw on `shape`: its label, unless the shape has text,
/// which is drawn instead (ADR-T31-1).
#[must_use]
pub fn shown_label(shape: &Shape) -> Option<u32> {
    shape
        .label()
        .filter(|_| shape.slot_text(TextSlot::Shape).is_none())
}

/// Text colour of a label: the outline colour, or `theme::TEXT_ON_FILL` on a
/// filled shape so the number stays readable.
fn label_color(fill: Option<ColorId>, outline: Color) -> Color {
    if fill.is_some() {
        hex_color(theme::TEXT_ON_FILL)
    } else {
        outline
    }
}

/// Adds `label` centred in the screen rectangle `rect` of a rectangle or
/// (`ellipse`) an ellipse, if it is big enough on screen, on top of the
/// shape (ADR-T32-2).
fn draw_label<G: Gpu>(
    batch: &mut CtxBatch<'_, G>,
    label: Option<u32>,
    rect: Aabb,
    ellipse: bool,
    color: Color,
) {
    let Some(label) = label else {
        return;
    };
    let text = label.to_string();
    let Some(size) = label_size(text.len(), label_area(rect, ellipse)) else {
        return;
    };
    let dpi = batch.sink_mut().ctx.dpi();
    with_glyphs(
        batch,
        |atlas| prepare_text_centered(atlas, &text, size, dpi),
        |batch, atlas| push_text_centered(batch, atlas, &text, rect, size, dpi, color),
    );
}

/// Adds every text of a rectangle, ellipse or grid (ADR-T31-1), each a
/// text block fitted into its frame, in the colour `color_at` gives for
/// the world centre of its block.
fn draw_shape_texts<G: Gpu>(
    batch: &mut CtxBatch<'_, G>,
    shape: &Shape,
    camera: &Camera,
    color_at: impl Fn(Vec2) -> Color,
) {
    for placed in shape.placed_texts() {
        let center = bounds(placed.origin, placed.text, placed.size).center();
        let color = color_at(center);
        draw_text_block(
            batch,
            placed.origin,
            placed.text,
            placed.size,
            camera,
            color,
        );
    }
}

/// Adds the axis indices of a grid with screen corners `a` (drag start) and
/// `b`, all at one size, if the cells are big enough on screen.
fn draw_axis_labels<G: Gpu>(
    batch: &mut CtxBatch<'_, G>,
    a: Vec2,
    b: Vec2,
    cols: u32,
    rows: u32,
    color: Color,
) {
    let Some(first) = grid_axis_labels(a, b, cols, rows).next() else {
        return;
    };
    let cell = Vec2::new(first.rect.width(), first.rect.height());
    let Some(size) = axis_label_size(cols, rows, cell) else {
        return;
    };
    let dpi = batch.sink_mut().ctx.dpi();
    let labels: Vec<(String, Aabb)> = grid_axis_labels(a, b, cols, rows)
        .map(|label| (label.index.to_string(), label.rect))
        .collect();
    with_glyphs(
        batch,
        |atlas| {
            for (text, _) in &labels {
                prepare_text_centered(atlas, text, size, dpi);
            }
        },
        |batch, atlas| {
            for (text, rect) in &labels {
                push_text_centered(batch, atlas, text, *rect, size, dpi, color);
            }
        },
    );
}

/// Adds a text block of world `size` at world `origin`, each glyph at its
/// layout cell (ADR-T29-1), if it is big enough on screen.
fn draw_text_block<G: Gpu>(
    batch: &mut CtxBatch<'_, G>,
    origin: Vec2,
    text: &str,
    size: f32,
    camera: &Camera,
    color: Color,
) {
    let dpi = batch.sink_mut().ctx.dpi();
    if block_raster(size, camera, dpi).is_none() {
        return;
    }
    with_glyphs(
        batch,
        |atlas| prepare_text_block(atlas, text, size, camera, dpi),
        |batch, atlas| push_text_block(batch, atlas, origin, text, size, camera, dpi, color),
    );
}

/// Draws an axis-aligned screen segment as a band `width` pixels wide that
/// overhangs both ends by half the width, so crossing bands meet with square
/// corners.
fn draw_band<S: MeshSink>(batch: &mut Batch<S>, start: Vec2, end: Vec2, width: f32, color: Color) {
    batch.rect(Aabb::from_corners(start, end).expand(width * 0.5), color);
}

/// The GPU colour of a palette entry.
fn color_of(id: ColorId) -> Color {
    rgba_color(palette(id))
}

/// Draws a polyline of world `points` (ADR-T24-4). A single point is a
/// dot; an empty polyline draws nothing.
fn draw_polyline<S: MeshSink>(
    batch: &mut Batch<S>,
    points: &[Vec2],
    camera: &Camera,
    width: f32,
    color: Color,
) {
    batch.polyline(
        points.iter().map(|p| camera.world_to_screen(*p)),
        width,
        color,
    );
}

/// Screen width in pixels of a stroke point: [`screen_width`] of the
/// stroke's world width times the point's factor (ADR-T35-2).
#[must_use]
pub fn stroke_point_width(world_width: f32, factor: f32, zoom: f32) -> f32 {
    screen_width(world_width * factor, zoom)
}

/// Draws a screen-space segment with round caps when thick.
fn draw_segment<S: MeshSink>(batch: &mut Batch<S>, a: Vec2, b: Vec2, width: f32, color: Color) {
    batch.line(a, b, width, color);
    if stroke_needs_joints(width) {
        let radius = width * 0.5;
        draw_disc(batch, a, radius, color);
        draw_disc(batch, b, radius, color);
    }
}

/// Draws the outline of a screen rectangle as four opaque bands of `width`
/// pixels centred on its edges (square corners).
fn draw_rect_outline<S: MeshSink>(batch: &mut Batch<S>, rect: Aabb, width: f32, color: Color) {
    let h = width * 0.5;
    let (x0, y0, x1, y1) = (
        rect.min.x - h,
        rect.min.y - h,
        rect.max.x + h,
        rect.max.y + h,
    );
    let band = |ax: f32, ay: f32, bx: f32, by: f32| {
        Aabb::from_corners(Vec2::new(ax, ay), Vec2::new(bx, by))
    };
    batch.rect(band(x0, y0, x1, y0 + width), color);
    batch.rect(band(x0, y1 - width, x1, y1), color);
    batch.rect(band(x0, y0, x0 + width, y1), color);
    batch.rect(band(x1 - width, y0, x1, y1), color);
}

/// Unit vectors around a circle in `n` equal steps, starting at `(1, 0)`,
/// generated by repeated rotation (no trig per vertex). Yields `n + 1`
/// items, the last equal to the first, so consecutive pairs close the loop.
fn unit_circle(n: u16) -> impl ExactSizeIterator<Item = Vec2> {
    let step = std::f32::consts::TAU / f32::from(n);
    let (sin, cos) = step.sin_cos();
    let mut current = Vec2::new(1.0, 0.0);
    (0..=n).map(move |i| {
        let out = if i == n { Vec2::new(1.0, 0.0) } else { current };
        current = Vec2::new(
            current.x * cos - current.y * sin,
            current.x * sin + current.y * cos,
        );
        out
    })
}

/// Scales a unit vector by per-axis radii.
fn scale(u: Vec2, radii: Vec2) -> Vec2 {
    Vec2::new(u.x * radii.x, u.y * radii.y)
}

/// Draws a filled disc of `radius` pixels centred at screen `center`.
fn draw_disc<S: MeshSink>(batch: &mut Batch<S>, center: Vec2, radius: f32, color: Color) {
    batch.disc(center, radius, color);
}

/// Adds a filled axis-aligned ellipse (screen space) as a triangle fan.
fn draw_ellipse_fill<S: MeshSink>(batch: &mut Batch<S>, center: Vec2, radii: Vec2, color: Color) {
    let n = circle_segments(radii.x.max(radii.y));
    let rim = unit_circle(n).map(|u| center + scale(u, radii));
    batch.fan(center, rim, color);
}

/// Adds an ellipse outline `width` pixels wide, centred on the ellipse
/// (screen space), as a ring of quads between the inner and outer ellipses.
fn draw_ellipse_ring<S: MeshSink>(
    batch: &mut Batch<S>,
    center: Vec2,
    radii: Vec2,
    width: f32,
    color: Color,
) {
    let h = width * 0.5;
    let outer = Vec2::new(radii.x + h, radii.y + h);
    let inner = Vec2::new((radii.x - h).max(0.0), (radii.y - h).max(0.0));
    let n = circle_segments(outer.x.max(outer.y));
    let pairs = unit_circle(n).map(|u| (center + scale(u, outer), center + scale(u, inner)));
    batch.strip(pairs, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::Camera;
    use crate::core::geom::{Aabb, Vec2, approx_eq};
    use crate::core::math_metrics;
    use crate::core::palette::{ColorId, Rgba, palette};
    use crate::core::tex::{ACCENTS, Face, MINUS, Mark, SYMBOLS, calligraphic, italic};
    use crate::shell::recording::RecordingGpu;
    use crate::theme;
    use draw_gfx::gpu::{Blend, Command, CommandList, Geometry, Gpu, PipelineDesc, Vertex, View};
    use proptest::prelude::*;

    const EPS: f32 = 1e-4;

    fn aabb(x0: f32, y0: f32, x1: f32, y1: f32) -> Aabb {
        Aabb::from_corners(Vec2::new(x0, y0), Vec2::new(x1, y1))
    }

    fn aabb_approx_eq(a: Aabb, b: Aabb) -> bool {
        a.min.approx_eq(b.min, EPS) && a.max.approx_eq(b.max, EPS)
    }

    // ---- T24 AC-3a batching ------------------------------------------------

    /// Records every chunk a batch submits.
    #[derive(Default)]
    struct Recorder {
        chunks: Vec<(Vec<Vertex>, Vec<u32>)>,
        /// The atlas page each chunk was bound to.
        pages: Vec<Option<u32>>,
    }

    impl MeshSink for Recorder {
        fn draw(&mut self, vertices: &[Vertex], indices: &[u32], page: Option<u32>) {
            self.chunks.push((vertices.to_vec(), indices.to_vec()));
            self.pages.push(page);
        }
    }

    // ---- T158 AC-1..AC-4 over the Gpu trait ----------------------------------

    fn page_textures(gpu: &mut RecordingGpu) -> GlyphTextures<RecordingGpu> {
        let mut textures = GlyphTextures::<RecordingGpu>::default();
        let mut atlas = atlas();
        atlas.prepare('A', 20);
        assert!(textures.sync(gpu, &mut atlas).is_ok());
        textures
    }

    fn draw_counts(list: &CommandList<RecordingGpu>) -> Vec<usize> {
        list.commands()
            .iter()
            .filter_map(|command| match command {
                Command::Draw {
                    geometry: Geometry::Inline { indices, .. },
                    ..
                } => Some(indices.len()),
                _ => None,
            })
            .collect()
    }

    // ---- T159 AC-3 / AC-4: quads and passes ------------------------------------

    #[test]
    fn texture_quad_unflipped_maps_top_left_to_origin() {
        // Arrange / Act
        let (vertices, indices) = texture_quad(aabb(10.0, 20.0, 50.0, 60.0), false, [255; 4]);

        // Assert: corners clockwise from the top left, uv from the top.
        assert_eq!(vertices[0].pos, [10.0, 20.0]);
        assert_eq!(vertices[2].pos, [50.0, 60.0]);
        assert_eq!(vertices[0].uv, [0.0, 0.0]);
        assert_eq!(vertices[1].uv, [1.0, 0.0]);
        assert_eq!(vertices[2].uv, [1.0, 1.0]);
        assert_eq!(vertices[3].uv, [0.0, 1.0]);
        assert_eq!(indices, [0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn texture_quad_flipped_swaps_the_rows() {
        // Arrange / Act
        let (vertices, _) = texture_quad(aabb(0.0, 0.0, 4.0, 4.0), true, [255; 4]);

        // Assert
        assert_eq!(vertices[0].uv, [0.0, 1.0]);
        assert_eq!(vertices[2].uv, [1.0, 0.0]);
        assert!(vertices.iter().all(|v| v.color == [255; 4]));
    }

    #[test]
    fn scope_list_wraps_draws_in_one_pass_with_clear() {
        // Arrange
        let mut gpu = RecordingGpu::new();
        let pipeline = gpu.pipeline(PipelineDesc {
            blend: Blend::Alpha,
        });
        let draw = Command::Draw {
            pipeline,
            texture: None,
            geometry: Geometry::Inline {
                vertices: Vec::new(),
                indices: Vec::new(),
            },
        };
        let view = View {
            width: 8.0,
            height: 8.0,
        };
        let clear = Some(draw_gfx::gpu::Color::rgba(0.0, 0.0, 0.0, 1.0));

        // Act
        let list = wrap_pass::<RecordingGpu>(None, view, clear, vec![draw.clone(), draw]);

        // Assert
        let commands = list.commands();
        assert_eq!(commands.len(), 4);
        assert!(matches!(
            commands[0],
            Command::BeginPass {
                target: None,
                clear: Some(_),
                ..
            }
        ));
        assert!(matches!(commands[3], Command::EndPass));
    }

    #[test]
    fn batch_over_recording_gpu_splits_chunks_at_the_limits() {
        // Arrange: 2 000 quads, 800 per chunk by the index limit.
        let mut gpu = RecordingGpu::new();
        let textures = page_textures(&mut gpu);
        let pipeline = gpu.pipeline(PipelineDesc {
            blend: Blend::Alpha,
        });
        let mut batch = Batch::new(GpuSink::new(pipeline, &textures));

        // Act
        for i in 0..2_000_u16 {
            let x = f32::from(i);
            batch.rect(aabb(x, 0.0, x + 1.0, 1.0), RED);
        }
        let list = batch.finish().into_list(View {
            width: 100.0,
            height: 100.0,
        });

        // Assert
        let counts = draw_counts(&list);
        assert_eq!(counts, vec![4_800, 4_800, 2_400]);
        assert!(counts.iter().all(|&n| n <= BATCH_MAX_INDICES));
    }

    #[test]
    fn scene_over_recording_gpu_emits_begin_draws_end() {
        // Arrange: a shape chunk, then a glyph chunk bound to page 0.
        let mut gpu = RecordingGpu::new();
        let textures = page_textures(&mut gpu);
        let pipeline = gpu.pipeline(PipelineDesc {
            blend: Blend::Alpha,
        });
        let view = View {
            width: 640.0,
            height: 480.0,
        };
        let mut batch = Batch::new(GpuSink::new(pipeline, &textures));

        // Act
        batch.rect(aabb(0.0, 0.0, 4.0, 2.0), RED);
        batch.flush();
        batch.glyph(&quad(), 0, RED);
        let list = batch.finish().into_list(view);

        // Assert
        let page = textures.get(0).copied();
        let commands = list.commands();
        assert_eq!(commands.len(), 4);
        assert_eq!(
            commands[0],
            Command::BeginPass {
                target: None,
                view,
                clear: None
            }
        );
        assert!(matches!(&commands[1], Command::Draw { texture: None, .. }));
        assert!(matches!(&commands[2], Command::Draw { texture, .. } if *texture == page));
        assert_eq!(commands[3], Command::EndPass);
    }

    #[test]
    fn gpu_sink_binds_the_page_texture() {
        // Arrange
        let mut gpu = RecordingGpu::new();
        let textures = page_textures(&mut gpu);
        let pipeline = gpu.pipeline(PipelineDesc {
            blend: Blend::Alpha,
        });
        let mut batch = Batch::new(GpuSink::new(pipeline, &textures));

        // Act: a glyph alone in the batch, then an empty batch.
        batch.glyph(&quad(), 0, RED);
        let list = batch.finish().into_list(View {
            width: 1.0,
            height: 1.0,
        });
        let empty = Batch::new(GpuSink::new(pipeline, &textures))
            .finish()
            .into_list(View {
                width: 1.0,
                height: 1.0,
            });

        // Assert
        assert!(matches!(
            &list.commands()[1],
            Command::Draw { pipeline: p, texture: Some(_), .. } if *p == pipeline
        ));
        assert_eq!(empty.len(), 2, "only the pass, no draw");
    }

    #[test]
    fn push_guides_emits_one_quad_per_guide() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let guides = [
            [Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)],
            [Vec2::new(0.0, 5.0), Vec2::new(0.0, 9.0)],
        ];

        // Act
        push_guides(&mut batch, &guides, &Camera::default());
        let rec = batch.finish();

        // Assert
        let (vertices, indices) = only_chunk(&rec);
        assert_eq!(vertices.len(), 8);
        assert_eq!(indices.len(), 12);
        let want = vertex_bytes(hex_color(theme::GUIDE));
        assert!(vertices.iter().all(|v| v.color == want));
    }

    const RED: Color = Color::new(1.0, 0.0, 0.0, 1.0);

    fn position(v: &Vertex) -> Vec2 {
        Vec2::new(v.pos[0], v.pos[1])
    }

    #[test]
    fn batch_triangle_adds_three_vertices() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.triangle(Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), RED);
        let rec = batch.finish();

        // Assert
        assert_eq!(rec.chunks.len(), 1);
        let (vertices, indices) = &rec.chunks[0];
        assert_eq!(vertices.len(), 3);
        assert_eq!(indices, &[0, 1, 2]);
    }

    #[test]
    fn batch_quad_shares_four_vertices() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.rect(aabb(0.0, 0.0, 4.0, 2.0), RED);
        let rec = batch.finish();

        // Assert
        let (vertices, indices) = &rec.chunks[0];
        assert_eq!(vertices.len(), 4);
        assert_eq!(indices.len(), 6);
        let corners: Vec<Vec2> = vertices.iter().map(position).collect();
        for corner in [
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 2.0),
            Vec2::new(0.0, 2.0),
        ] {
            assert!(
                corners.iter().any(|c| c.approx_eq(corner, EPS)),
                "{corner:?}"
            );
        }
    }

    #[test]
    fn batch_fan_shares_the_center() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let rim: Vec<Vec2> = unit_circle(8).collect();

        // Act: 9 rim points close the loop, so 8 triangles.
        batch.fan(Vec2::ZERO, rim.into_iter(), RED);
        let rec = batch.finish();

        // Assert
        let (vertices, indices) = &rec.chunks[0];
        assert_eq!(vertices.len(), 1 + 9);
        assert_eq!(indices.len(), 3 * 8);
        assert!(indices.chunks(3).all(|t| t[0] == 0));
    }

    #[test]
    fn batch_line_is_a_width_wide_quad() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.line(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 4.0, RED);
        let rec = batch.finish();

        // Assert
        let (vertices, indices) = &rec.chunks[0];
        assert_eq!((vertices.len(), indices.len()), (4, 6));
        for v in vertices {
            let p = position(v);
            assert!(approx_eq(p.y.abs(), 2.0, EPS), "{p:?}");
            assert!(
                approx_eq(p.x, 0.0, EPS) || approx_eq(p.x, 10.0, EPS),
                "{p:?}"
            );
        }
    }

    #[test]
    fn batch_line_of_zero_length_draws_nothing() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.line(Vec2::new(3.0, 3.0), Vec2::new(3.0, 3.0), 4.0, RED);
        let rec = batch.finish();

        // Assert
        assert_eq!(rec.chunks.len(), 0);
    }

    #[test]
    fn batch_flushes_before_exceeding_limits() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let quads = BATCH_MAX_INDICES; // far more than one chunk holds

        // Act
        for i in 0..quads {
            let x = i as f32;
            batch.rect(aabb(x, 0.0, x + 1.0, 1.0), RED);
        }
        let rec = batch.finish();

        // Assert
        assert!(rec.chunks.len() > 1);
        let total: usize = rec.chunks.iter().map(|(_, i)| i.len()).sum();
        assert_eq!(total, quads * 6);
        for (vertices, indices) in &rec.chunks {
            assert!(vertices.len() <= BATCH_MAX_VERTICES);
            assert!(indices.len() <= BATCH_MAX_INDICES);
        }
    }

    #[test]
    fn batch_finish_draws_the_rest_once() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        batch.rect(aabb(0.0, 0.0, 1.0, 1.0), RED);
        batch.flush();
        batch.flush();

        // Act
        batch.rect(aabb(2.0, 0.0, 3.0, 1.0), RED);
        let rec = batch.finish();

        // Assert: one chunk per non-empty flush, none for empty ones.
        assert_eq!(rec.chunks.len(), 2);
    }

    #[test]
    fn batch_limits_fit_bounded_chunks() {
        const {
            assert!(BATCH_MAX_VERTICES < 10_000);
            assert!(BATCH_MAX_INDICES < 5_000);
            assert!(BATCH_MAX_INDICES.is_multiple_of(6));
        }
    }

    // AC-3d

    /// Vertices and indices of one disc of `radius` pixels.
    fn disc_size(radius: f32) -> (usize, usize) {
        let n = usize::from(circle_segments(radius));
        (n + 2, 3 * n)
    }

    /// The single chunk a batch drew.
    fn only_chunk(rec: &Recorder) -> &(Vec<Vertex>, Vec<u32>) {
        assert_eq!(rec.chunks.len(), 1);
        &rec.chunks[0]
    }

    fn points(xy: &[(f32, f32)]) -> Vec<Vec2> {
        xy.iter().map(|&(x, y)| Vec2::new(x, y)).collect()
    }

    #[test]
    fn batch_polyline_empty_draws_nothing() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.polyline(Vec::new(), 4.0, RED);
        let rec = batch.finish();

        // Assert
        assert_eq!(rec.chunks.len(), 0);
    }

    #[test]
    fn batch_polyline_single_point_is_a_dot() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let center = Vec2::new(5.0, 5.0);

        // Act
        batch.polyline(vec![center], 4.0, RED);
        let rec = batch.finish();

        // Assert
        let (vertices, indices) = only_chunk(&rec);
        assert_eq!((vertices.len(), indices.len()), disc_size(2.0));
        for v in vertices {
            assert!(position(v).distance(center) <= 2.0 + EPS);
        }
    }

    #[test]
    fn batch_polyline_coincident_points_are_a_dot() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.polyline(points(&[(5.0, 5.0); 3]), 4.0, RED);
        let rec = batch.finish();

        // Assert
        let (vertices, indices) = only_chunk(&rec);
        assert_eq!((vertices.len(), indices.len()), disc_size(2.0));
    }

    #[test]
    fn batch_polyline_thin_shares_two_vertices_per_point() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let line = points(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0)]);

        // Act
        batch.polyline(line, 1.0, RED);
        let rec = batch.finish();

        // Assert: one strip of 3 quads, no caps.
        let (vertices, indices) = only_chunk(&rec);
        assert_eq!((vertices.len(), indices.len()), (8, 18));
        for v in vertices {
            assert!(approx_eq(position(v).y.abs(), 0.5, EPS), "{v:?}");
        }
    }

    #[test]
    fn batch_polyline_thick_adds_round_caps_only_at_ends() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let line = points(&[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0)]);

        // Act
        batch.polyline(line, 4.0, RED);
        let rec = batch.finish();

        // Assert: the strip plus one disc per end.
        let (vertices, indices) = only_chunk(&rec);
        let (dv, di) = disc_size(2.0);
        assert_eq!((vertices.len(), indices.len()), (8 + 2 * dv, 18 + 2 * di));
    }

    #[test]
    fn batch_polyline_gentle_turn_is_mitred() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let corner = Vec2::new(10.0, 0.0);
        let line = vec![Vec2::ZERO, corner, Vec2::new(20.0, 5.0)];
        let half_turn = 0.5_f32.atan() / 2.0;

        // Act: 2 px is not thick, so no caps.
        batch.polyline(line, 2.0, RED);
        let rec = batch.finish();

        // Assert: the corner pair sits on the mitre, on both sides.
        let (vertices, indices) = only_chunk(&rec);
        assert_eq!((vertices.len(), indices.len()), (6, 12));
        let mitre = 1.0 / half_turn.cos();
        let (a, b) = (position(&vertices[2]), position(&vertices[3]));
        assert!(approx_eq(a.distance(corner), mitre, EPS), "{a:?}");
        assert!(approx_eq(b.distance(corner), mitre, EPS), "{b:?}");
        assert!(a.lerp(b, 0.5).approx_eq(corner, EPS));
    }

    #[test]
    fn batch_polyline_sharp_turn_breaks_with_round_join() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let line = points(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);

        // Act: a right angle needs a mitre of √2 half-widths.
        batch.polyline(line, 4.0, RED);
        let rec = batch.finish();

        // Assert: two one-quad strips, two caps and one join.
        let (vertices, indices) = only_chunk(&rec);
        let (dv, di) = disc_size(2.0);
        assert_eq!((vertices.len(), indices.len()), (8 + 3 * dv, 12 + 3 * di));
    }

    #[test]
    fn batch_polyline_skips_points_closer_than_min_step() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let step = STROKE_MIN_STEP_PX * 0.4;
        let line = points(&[(0.0, 0.0), (step, 0.0), (2.0 * step, 0.0), (10.0, 0.0)]);

        // Act
        batch.polyline(line, 1.0, RED);
        let rec = batch.finish();

        // Assert: one quad from the first to the last point.
        let (vertices, indices) = only_chunk(&rec);
        assert_eq!((vertices.len(), indices.len()), (4, 6));
    }

    // ---- T35 per-point widths -------------------------------------------

    proptest! {
        #[test]
        fn polyline_widths_with_constant_width_matches_polyline(
            xy in prop::collection::vec((-200.0f32..200.0, -200.0f32..200.0), 0..40),
            width in 0.5f32..12.0,
        ) {
            let line = xy.iter().map(|&(x, y)| Vec2::new(x, y)).collect::<Vec<_>>();
            let mut plain = Batch::new(Recorder::default());
            let mut varying = Batch::new(Recorder::default());

            plain.polyline(line.iter().copied(), width, RED);
            varying.polyline_widths(line.iter().map(|&p| (p, width)), RED);
            let (plain, varying) = (plain.finish(), varying.finish());

            prop_assert_eq!(plain.chunks.len(), varying.chunks.len());
            for ((pv, pi), (vv, vi)) in plain.chunks.iter().zip(&varying.chunks) {
                prop_assert_eq!(pi, vi);
                prop_assert_eq!(pv.len(), vv.len());
                for (a, b) in pv.iter().zip(vv) {
                    prop_assert!(position(a).approx_eq(position(b), 0.0));
                }
            }
        }
    }

    #[test]
    fn polyline_widths_offsets_each_point_by_its_half_width() {
        // Arrange: a straight thin line, 1 px wide at the start, 2 px at the end.
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.polyline_widths(
            [(Vec2::new(0.0, 0.0), 1.0), (Vec2::new(10.0, 0.0), 2.0)],
            RED,
        );
        let rec = batch.finish();

        // Assert: one quad, ±0.5 at x = 0 and ±1 at x = 10.
        let (vertices, indices) = only_chunk(&rec);
        assert_eq!((vertices.len(), indices.len()), (4, 6));
        let ys = |x: f32| {
            let mut ys: Vec<f32> = vertices
                .iter()
                .map(position)
                .filter(|p| approx_eq(p.x, x, EPS))
                .map(|p| p.y)
                .collect();
            ys.sort_by(f32::total_cmp);
            ys
        };
        let (start, end) = (ys(0.0), ys(10.0));
        assert!(
            approx_eq(start[0], -0.5, EPS) && approx_eq(start[1], 0.5, EPS),
            "{start:?}"
        );
        assert!(
            approx_eq(end[0], -1.0, EPS) && approx_eq(end[1], 1.0, EPS),
            "{end:?}"
        );
    }

    #[test]
    fn stroke_screen_widths_scale_by_factor_and_clamp() {
        assert!(approx_eq(stroke_point_width(2.0, 1.5, 2.0), 6.0, EPS));
        assert!(approx_eq(
            stroke_point_width(2.0, 0.25, 1.0),
            MIN_SCREEN_WIDTH_PX,
            EPS
        ));
        assert!(approx_eq(
            stroke_point_width(2.0, f32::NAN, 1.0),
            MIN_SCREEN_WIDTH_PX,
            EPS
        ));
        assert!(approx_eq(
            stroke_point_width(3.0, 1.0, 2.5),
            screen_width(3.0, 2.5),
            EPS
        ));
    }

    #[test]
    fn batch_strip_longer_than_a_chunk_continues() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());
        let pairs = BATCH_MAX_VERTICES; // twice what one chunk holds

        // Act
        batch.strip(
            (0..pairs).map(|i| {
                let x = i as f32;
                (Vec2::new(x, 0.0), Vec2::new(x, 1.0))
            }),
            RED,
        );
        let rec = batch.finish();

        // Assert: every quad drawn once, each chunk starting where the
        // previous one ended.
        assert!(rec.chunks.len() > 1);
        let total: usize = rec.chunks.iter().map(|(_, i)| i.len()).sum();
        assert_eq!(total, 6 * (pairs - 1));
        for pair in rec.chunks.windows(2) {
            let (prev, next) = (&pair[0].0, &pair[1].0);
            let tail = &prev[prev.len() - 2..];
            assert!(position(&next[0]).approx_eq(position(&tail[0]), EPS));
            assert!(position(&next[1]).approx_eq(position(&tail[1]), EPS));
        }
    }

    proptest! {
        #[test]
        fn batch_indices_stay_inside_their_chunk(
            shapes in prop::collection::vec((0u8..4, 0u16..300), 1..120),
        ) {
            let mut batch = Batch::new(Recorder::default());
            for (kind, n) in shapes {
                let p = Vec2::new(f32::from(n), 1.0);
                match kind {
                    0 => batch.triangle(Vec2::ZERO, p, Vec2::new(0.0, 5.0), RED),
                    1 => batch.rect(aabb(0.0, 0.0, f32::from(n) + 1.0, 2.0), RED),
                    2 => batch.line(Vec2::ZERO, p, 3.0, RED),
                    _ => batch.fan(p, unit_circle(n.max(3))
                        .map(|u| p + u * 10.0), RED),
                }
            }
            let rec = batch.finish();
            for (vertices, indices) in &rec.chunks {
                prop_assert!(!indices.is_empty());
                prop_assert_eq!(indices.len() % 3, 0);
                prop_assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
                prop_assert!(vertices.len() <= BATCH_MAX_VERTICES);
                prop_assert!(indices.len() <= BATCH_MAX_INDICES);
            }
        }

        #[test]
        fn batch_polyline_indices_stay_inside_their_chunk(
            xy in prop::collection::vec((-500.0_f32..500.0, -500.0_f32..500.0), 0..3_000),
            width in 0.5_f32..40.0,
        ) {
            let mut batch = Batch::new(Recorder::default());
            batch.polyline(xy.iter().map(|&(x, y)| Vec2::new(x, y)), width, RED);
            let rec = batch.finish();
            for (vertices, indices) in &rec.chunks {
                prop_assert!(!indices.is_empty());
                prop_assert_eq!(indices.len() % 3, 0);
                prop_assert!(indices.iter().all(|&i| (i as usize) < vertices.len()));
                prop_assert!(vertices.len() <= BATCH_MAX_VERTICES);
                prop_assert!(indices.len() <= BATCH_MAX_INDICES);
                prop_assert!(vertices.iter().all(|v| position(v).is_finite()));
            }
        }
    }

    // AC-1

    #[test]
    fn screen_width_scales_with_zoom() {
        // Arrange
        let (world, zoom) = (3.0, 2.5);
        // Act
        let px = screen_width(world, zoom);
        // Assert
        assert!(approx_eq(px, 7.5, EPS));
    }

    #[test]
    fn screen_width_clamps_to_one_pixel() {
        assert!(approx_eq(screen_width(1.0, 0.05), MIN_SCREEN_WIDTH_PX, EPS));
        assert!(approx_eq(screen_width(0.0, 4.0), MIN_SCREEN_WIDTH_PX, EPS));
    }

    #[test]
    fn screen_width_non_finite_or_negative_is_one_pixel() {
        for (w, z) in [
            (f32::NAN, 1.0),
            (1.0, f32::NAN),
            (f32::INFINITY, 1.0),
            (f32::MAX, 20.0),
            (-5.0, 2.0),
            (f32::NEG_INFINITY, 1.0),
        ] {
            assert!(
                approx_eq(screen_width(w, z), MIN_SCREEN_WIDTH_PX, EPS),
                "width {w}, zoom {z}"
            );
        }
    }

    proptest! {
        #[test]
        fn screen_width_is_at_least_one_pixel_and_finite(w in any::<f32>(), z in any::<f32>()) {
            let px = screen_width(w, z);
            prop_assert!(px.is_finite());
            prop_assert!(px >= MIN_SCREEN_WIDTH_PX);
        }
    }

    // AC-2

    #[test]
    fn is_visible_overlapping_is_true() {
        assert!(is_visible(
            aabb(5.0, 5.0, 15.0, 15.0),
            aabb(0.0, 0.0, 10.0, 10.0)
        ));
    }

    #[test]
    fn is_visible_touching_edge_is_true() {
        assert!(is_visible(
            aabb(10.0, 0.0, 20.0, 5.0),
            aabb(0.0, 0.0, 10.0, 10.0)
        ));
    }

    #[test]
    fn is_visible_disjoint_is_false() {
        let view = aabb(0.0, 0.0, 10.0, 10.0);
        assert!(!is_visible(aabb(11.0, 0.0, 20.0, 5.0), view));
        assert!(!is_visible(aabb(0.0, -9.0, 5.0, -1.0), view));
    }

    #[test]
    fn is_visible_bounds_containing_view_is_true() {
        assert!(is_visible(
            aabb(-100.0, -100.0, 100.0, 100.0),
            aabb(0.0, 0.0, 10.0, 10.0)
        ));
    }

    #[test]
    fn is_visible_nan_bounds_is_false() {
        let view = aabb(0.0, 0.0, 10.0, 10.0);
        let nan = Aabb {
            min: Vec2::new(f32::NAN, 0.0),
            max: Vec2::new(5.0, 5.0),
        };
        assert!(!is_visible(nan, view));
        assert!(!is_visible(view, nan));
    }

    #[test]
    fn cull_rect_is_view_grown_by_margin() {
        // Arrange
        let camera = Camera::new(Vec2::new(10.0, 20.0), 2.0);
        let viewport = Vec2::new(200.0, 100.0);
        // Act
        let rect = cull_rect(&camera, viewport);
        // Assert
        let m = CULL_MARGIN_PX / 2.0;
        assert!(aabb_approx_eq(
            rect,
            aabb(10.0 - m, 20.0 - m, 110.0 + m, 70.0 + m)
        ));
    }

    // AC-3

    #[test]
    fn conversion_color_scales_channels() {
        let c = rgba_color(Rgba {
            r: 255,
            g: 0,
            b: 51,
            a: 102,
        });
        assert!(approx_eq(c.r, 1.0, EPS));
        assert!(approx_eq(c.g, 0.0, EPS));
        assert!(approx_eq(c.b, 0.2, EPS));
        assert!(approx_eq(c.a, 0.4, EPS));
    }

    #[test]
    fn conversion_palette_ink_is_opaque() {
        let c = rgba_color(palette(ColorId::INK));
        assert!(approx_eq(c.a, 1.0, EPS));
    }

    // AC-4

    #[test]
    fn joints_threshold() {
        assert!(!stroke_needs_joints(1.0));
        assert!(!stroke_needs_joints(JOINT_THRESHOLD_PX));
        assert!(stroke_needs_joints(JOINT_THRESHOLD_PX + 0.01));
        assert!(stroke_needs_joints(12.0));
        assert!(!stroke_needs_joints(f32::NAN));
    }

    // AC-8

    #[test]
    fn circle_segments_small_radius_is_minimum() {
        assert_eq!(circle_segments(0.5), MIN_SEGMENTS);
        assert_eq!(circle_segments(1.0), MIN_SEGMENTS);
    }

    #[test]
    fn circle_segments_grows_with_radius() {
        let small = circle_segments(20.0);
        let large = circle_segments(400.0);
        assert!(small > MIN_SEGMENTS);
        assert!(large > small);
        assert!(large < MAX_SEGMENTS);
    }

    #[test]
    fn circle_segments_huge_radius_is_capped() {
        assert_eq!(circle_segments(1.0e6), MAX_SEGMENTS);
        assert_eq!(circle_segments(f32::MAX), MAX_SEGMENTS);
    }

    #[test]
    fn circle_segments_non_finite_is_minimum() {
        for r in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -3.0] {
            assert_eq!(circle_segments(r), MIN_SEGMENTS, "radius {r}");
        }
    }

    proptest! {
        #[test]
        fn circle_segments_chord_error_within_tolerance(r in 0.01_f32..10_000.0) {
            let n = circle_segments(r);
            prop_assert!((MIN_SEGMENTS..=MAX_SEGMENTS).contains(&n));
            if n < MAX_SEGMENTS {
                let err = r * (1.0 - (std::f32::consts::PI / f32::from(n)).cos());
                prop_assert!(err <= CHORD_TOLERANCE_PX + EPS, "r {r}, n {n}, err {err}");
            }
        }
    }

    // AC-9

    #[test]
    fn selection_rect_pads_screen_bounds() {
        // Arrange
        let camera = Camera::new(Vec2::new(-10.0, 0.0), 1.0);
        let bounds = aabb(0.0, 0.0, 30.0, 20.0);
        // Act
        let rect = selection_rect(bounds, &camera);
        // Assert
        let p = SELECTION_PAD_PX;
        assert!(aabb_approx_eq(rect, aabb(10.0 - p, -p, 40.0 + p, 20.0 + p)));
    }

    #[test]
    fn selection_rect_padding_is_independent_of_zoom() {
        // Arrange
        let camera = Camera::new(Vec2::ZERO, 4.0);
        let bounds = aabb(1.0, 2.0, 3.0, 5.0);
        // Act
        let rect = selection_rect(bounds, &camera);
        // Assert
        let p = SELECTION_PAD_PX;
        assert!(aabb_approx_eq(
            rect,
            aabb(4.0 - p, 8.0 - p, 12.0 + p, 20.0 + p)
        ));
    }

    // T18 AC-7: axis indices

    #[test]
    fn axis_label_size_fits_longest_index() {
        // Arrange: 12 columns → indices up to "11", two characters.
        let cell = Vec2::new(40.0, 40.0);

        // Act
        let wide = axis_label_size(12, 3, cell);
        let narrow = axis_label_size(3, 10, cell);

        // Assert
        assert_eq!(wide, label_size(2, cell));
        assert_eq!(narrow, label_size(1, cell), "index 9 is one digit");
        assert_eq!(axis_label_size(1, 1, Vec2::new(2.0, 2.0)), None);
    }

    // T16 AC-2: labels

    #[test]
    fn label_size_fits_box() {
        // Arrange
        let area = Vec2::new(100.0, 100.0);
        // Act
        let size = label_size(1, area);
        // Assert: limited by the height, and the text fits the width.
        let Some(size) = size else {
            panic!("a 100 px box shows its label");
        };
        assert!(approx_eq(size, 100.0 * LABEL_HEIGHT_RATIO, EPS));
        assert!(size * LABEL_CHAR_ASPECT <= area.x * LABEL_WIDTH_RATIO + EPS);
    }

    #[test]
    fn label_size_shrinks_with_more_digits() {
        let area = Vec2::new(100.0, 100.0);

        let (Some(one), Some(three)) = (label_size(1, area), label_size(3, area)) else {
            panic!("both labels fit");
        };

        assert!(three < one);
        assert!(3.0 * three * LABEL_CHAR_ASPECT <= area.x * LABEL_WIDTH_RATIO + EPS);
    }

    #[test]
    fn label_size_hidden_when_too_small() {
        assert_eq!(label_size(1, Vec2::new(10.0, 10.0)), None);
        assert_eq!(label_size(5, Vec2::new(25.0, 400.0)), None);
        assert_eq!(label_size(1, Vec2::new(-50.0, 50.0)), None);
    }

    #[test]
    fn label_size_is_capped() {
        let size = label_size(1, Vec2::new(1.0e5, 1.0e5));

        assert!(
            size.is_some_and(|s| approx_eq(s, LABEL_MAX_PX, EPS)),
            "{size:?}"
        );
    }

    #[test]
    fn label_size_non_finite_is_none() {
        for area in [
            Vec2::new(f32::NAN, 100.0),
            Vec2::new(100.0, f32::INFINITY),
            Vec2::new(f32::NEG_INFINITY, f32::NAN),
        ] {
            assert_eq!(label_size(1, area), None, "{area:?}");
        }
    }

    #[test]
    fn label_area_ellipse_is_inscribed_box() {
        let rect = aabb(0.0, 0.0, 100.0, 50.0);

        let boxed = label_area(rect, false);
        let round = label_area(rect, true);

        assert!(boxed.approx_eq(Vec2::new(100.0, 50.0), EPS));
        let k = std::f32::consts::FRAC_1_SQRT_2;
        assert!(round.approx_eq(Vec2::new(100.0 * k, 50.0 * k), EPS));
    }

    #[test]
    fn label_raster_quantizes() {
        let cases = [
            (10.0, 16, 10.0 / 16.0),
            (16.0, 16, 1.0),
            (17.0, 32, 17.0 / 32.0),
            (100.0, 128, 100.0 / 128.0),
            (200.0, 128, 200.0 / 128.0),
        ];
        for (size, raster, scale) in cases {
            let (got_raster, got_scale) = label_raster(size);
            assert_eq!(got_raster, raster, "size {size}");
            assert!(approx_eq(got_scale, scale, EPS), "size {size}: {got_scale}");
        }
    }

    #[test]
    fn dot_grid_spacing_at_unit_zoom_is_grid_step() {
        let spacing = dot_grid_spacing(1.0);

        assert!(spacing.is_some_and(|s| approx_eq(s, GRID_STEP, EPS)));
    }

    #[test]
    fn dot_grid_spacing_coarsens_when_zoomed_out() {
        // Arrange: at zoom 0.05 a grid step is 1 px on screen.
        let zoom = 0.05;

        // Act
        let spacing = dot_grid_spacing(zoom);

        // Assert: a power-of-two multiple of the step, the first at least
        // DOT_GRID_MIN_PX apart on screen.
        let Some(spacing) = spacing else {
            panic!("finite zoom has a spacing");
        };
        let ratio = spacing / GRID_STEP;
        assert!(
            approx_eq(ratio.log2().round().exp2(), ratio, EPS),
            "{ratio}"
        );
        assert!(spacing * zoom >= DOT_GRID_MIN_PX);
        assert!(spacing * zoom / 2.0 < DOT_GRID_MIN_PX);
    }

    #[test]
    fn dot_grid_spacing_non_finite_is_none() {
        assert!(dot_grid_spacing(f32::NAN).is_none());
        assert!(dot_grid_spacing(f32::INFINITY).is_none());
        assert!(dot_grid_spacing(0.0).is_none());
        assert!(dot_grid_spacing(-1.0).is_none());
        assert!(dot_grid_spacing(1e-30).is_none());
    }

    #[test]
    fn dot_grid_points_cover_view_on_multiples() {
        // Arrange
        let view = aabb(-25.0, -5.0, 45.0, 30.0);

        // Act
        let points: Vec<Vec2> = dot_grid_points(view, 20.0).collect();

        // Assert: x in {-20, 0, 20, 40}, y in {0, 20}.
        assert_eq!(points.len(), 8, "{points:?}");
        for p in &points {
            assert!(view.contains(*p), "{p:?}");
            assert!(approx_eq(p.x / 20.0, (p.x / 20.0).round(), EPS));
            assert!(approx_eq(p.y / 20.0, (p.y / 20.0).round(), EPS));
        }
    }

    #[test]
    fn dot_grid_points_are_capped_and_total() {
        let huge = aabb(-1.0e30, -1.0e30, 1.0e30, 1.0e30);
        let nan = Aabb {
            min: Vec2::new(f32::NAN, 0.0),
            max: Vec2::new(10.0, 10.0),
        };

        assert!(dot_grid_points(huge, 20.0).count() <= DOT_GRID_MAX_DOTS);
        assert_eq!(dot_grid_points(nan, 20.0).count(), 0);
        assert_eq!(dot_grid_points(aabb(0.0, 0.0, 10.0, 10.0), 0.0).count(), 0);
    }

    // ---- T29 text blocks ---------------------------------------------------

    #[test]
    fn text_screen_px_scales_with_zoom() {
        let Some(px) = text_screen_px(18.0, 2.0) else {
            panic!("36 px text is drawn");
        };

        assert!(approx_eq(px, 36.0, EPS));
    }

    #[test]
    fn text_screen_px_hidden_below_min() {
        assert_eq!(text_screen_px(18.0, 0.05), None, "0.9 px");
        assert_eq!(text_screen_px(f32::NAN, 1.0), None);
        assert_eq!(text_screen_px(18.0, f32::INFINITY), None);
        assert!(text_screen_px(TEXT_MIN_PX, 1.0).is_some());
    }

    #[test]
    fn text_raster_picks_size_at_or_above() {
        // Arrange / Act
        let (raster, scale) = text_raster(30.0);

        // Assert: rasterized at 32 and scaled down to 30.
        assert_eq!(raster, 32);
        assert!(approx_eq(scale, 30.0 / 32.0, EPS));
        assert!(TEXT_RASTER_SIZES.windows(2).all(|w| w[0] < w[1]));
        for px in [4.0, 12.0, 17.0, 100.0, 255.0] {
            let (raster, scale) = text_raster(px);
            assert!(f32::from(raster) >= px && scale <= 1.0, "{px}");
        }
    }

    #[test]
    fn text_raster_caps_at_largest() {
        let largest = TEXT_RASTER_SIZES[TEXT_RASTER_SIZES.len() - 1];

        let (raster, scale) = text_raster(1024.0);

        assert_eq!(raster, largest);
        assert!(approx_eq(scale, 1024.0 / f32::from(largest), EPS));
    }

    // ---- T32 glyph batching ------------------------------------------------

    use crate::shell::app::{MATH_FONT, TEXT_FONT};
    use crate::shell::glyphs::{GlyphAtlas, GlyphQuad, WHITE_UV};

    fn atlas() -> GlyphAtlas {
        match GlyphAtlas::new(TEXT_FONT).and_then(|atlas| atlas.with_math(MATH_FONT)) {
            Ok(atlas) => atlas,
            Err(err) => panic!("embedded fonts load: {err}"),
        }
    }

    fn uv(v: &Vertex) -> Vec2 {
        Vec2::new(v.uv[0], v.uv[1])
    }

    fn is_white(v: &Vertex) -> bool {
        uv(v).approx_eq(Vec2::new(WHITE_UV[0], WHITE_UV[1]), EPS)
    }

    fn quad() -> GlyphQuad {
        GlyphQuad {
            min: Vec2::new(0.0, 0.0),
            max: Vec2::new(10.0, 20.0),
            uv_min: Vec2::new(0.1, 0.2),
            uv_max: Vec2::new(0.3, 0.4),
        }
    }

    /// The chunks of a text block of `size` world units at the origin,
    /// prepared in a fresh atlas and pushed through `camera` at DPI 1.
    fn pushed(text: &str, size: f32, camera: &Camera) -> Recorder {
        let mut atlas = atlas();
        prepare_text_block(&mut atlas, text, size, camera, 1.0);
        let mut batch = Batch::new(Recorder::default());
        push_text_block(&mut batch, &atlas, Vec2::ZERO, text, size, camera, 1.0, RED);
        batch.finish()
    }

    #[test]
    fn batch_shape_vertices_use_white_uv() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.rect(aabb(0.0, 0.0, 4.0, 2.0), RED);
        batch.triangle(Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), RED);
        batch.polyline(points(&[(0.0, 0.0), (10.0, 0.0)]), 4.0, RED);
        let rec = batch.finish();

        // Assert: shapes alone are not bound to a page.
        let (vertices, _) = only_chunk(&rec);
        assert!(vertices.iter().all(is_white));
        assert_eq!(rec.pages, vec![None]);
    }

    #[test]
    fn batch_glyphs_and_shapes_share_a_chunk() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act: shape, glyph, shape, glyph on one page.
        batch.rect(aabb(0.0, 0.0, 4.0, 2.0), RED);
        batch.glyph(&quad(), 0, RED);
        batch.rect(aabb(5.0, 0.0, 9.0, 2.0), RED);
        batch.glyph(&quad(), 0, RED);
        let rec = batch.finish();

        // Assert: one draw call, in the order added.
        let (vertices, indices) = only_chunk(&rec);
        assert_eq!((vertices.len(), indices.len()), (16, 24));
        assert_eq!(rec.pages, vec![Some(0)]);
        let white: Vec<bool> = vertices.iter().map(is_white).collect();
        assert!(white[..4].iter().all(|&w| w));
        assert!(white[4..8].iter().all(|&w| !w));
        assert!(white[8..12].iter().all(|&w| w));
        assert!(uv(&vertices[4]).approx_eq(Vec2::new(0.1, 0.2), EPS));
    }

    #[test]
    fn batch_glyph_on_other_page_flushes() {
        // Arrange
        let mut batch = Batch::new(Recorder::default());

        // Act
        batch.glyph(&quad(), 0, RED);
        batch.rect(aabb(0.0, 0.0, 4.0, 2.0), RED);
        batch.glyph(&quad(), 1, RED);
        batch.glyph(&quad(), 1, RED);
        let rec = batch.finish();

        // Assert: the shape stays with the chunk it was added to.
        assert_eq!(rec.pages, vec![Some(0), Some(1)]);
        assert_eq!(rec.chunks[0].0.len(), 8);
        assert_eq!(rec.chunks[1].0.len(), 8);
    }

    #[test]
    fn push_text_block_10k_glyphs_fill_whole_chunks() {
        // Arrange: 100 lines of 100 letters.
        let line: String = (0..100)
            .map(|i| char::from(b'a' + (i % 26) as u8))
            .collect();
        let text = vec![line; 100].join("\n");
        let camera = Camera::default();

        // Act
        let rec = pushed(&text, 18.0, &camera);

        // Assert: one quad per glyph, as few chunks as the limits allow.
        let quads: usize = rec.chunks.iter().map(|(_, i)| i.len()).sum::<usize>() / 6;
        assert_eq!(quads, 10_000);
        assert_eq!(
            rec.chunks.len(),
            (10_000 * 6usize).div_ceil(BATCH_MAX_INDICES)
        );
        assert!(rec.pages.iter().all(|&p| p == Some(0)));
    }

    #[test]
    fn push_text_block_keeps_z_order_with_shapes() {
        // Arrange
        let mut atlas = atlas();
        let camera = Camera::default();
        prepare_text_block(&mut atlas, "ab", 18.0, &camera, 1.0);
        let mut batch = Batch::new(Recorder::default());

        // Act: shape, text, shape.
        batch.rect(aabb(0.0, 0.0, 4.0, 2.0), RED);
        push_text_block(
            &mut batch,
            &atlas,
            Vec2::ZERO,
            "ab",
            18.0,
            &camera,
            1.0,
            RED,
        );
        batch.rect(aabb(5.0, 0.0, 9.0, 2.0), RED);
        let rec = batch.finish();

        // Assert
        let (vertices, _) = only_chunk(&rec);
        let white: Vec<bool> = vertices.iter().map(is_white).collect();
        assert_eq!(white.len(), 16);
        assert!(white[..4].iter().all(|&w| w));
        assert!(white[4..12].iter().all(|&w| !w));
        assert!(white[12..].iter().all(|&w| w));
    }

    #[test]
    fn push_text_block_skips_whitespace_and_tiny_text() {
        // Arrange
        let camera = Camera::default();
        let zoomed_out = Camera::new(Vec2::ZERO, 0.05);

        // Act
        let spaced = pushed("a b\n c\t", 18.0, &camera);
        let tiny = pushed("abc", 18.0, &zoomed_out);

        // Assert
        let quads: usize = spaced.chunks.iter().map(|(_, i)| i.len()).sum::<usize>() / 6;
        assert_eq!(quads, 3);
        assert!(tiny.chunks.is_empty(), "0.9 px text is not drawn");
    }

    #[test]
    fn push_text_block_places_glyphs_at_their_cells() {
        // Arrange: 20 px text at zoom 1 is rasterized at 20 px, scale 1.
        let mut atlas = atlas();
        let camera = Camera::default();
        prepare_text_block(&mut atlas, "ab", 20.0, &camera, 1.0);
        let Some(b) = atlas.get('b', 20) else {
            panic!("'b' is prepared");
        };
        let mut batch = Batch::new(Recorder::default());

        // Act
        push_text_block(
            &mut batch,
            &atlas,
            Vec2::new(10.0, 30.0),
            "ab",
            20.0,
            &camera,
            1.0,
            RED,
        );
        let rec = batch.finish();

        // Assert: 'b' starts one advance (0.6 em) right, on the baseline
        // one em below the top.
        let (vertices, _) = only_chunk(&rec);
        let left = vertices[4..8]
            .iter()
            .map(|v| v.pos[0])
            .fold(f32::INFINITY, f32::min);
        let bottom = vertices[4..8]
            .iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(approx_eq(left, 10.0 + 12.0 + b.xmin, EPS), "{left}");
        assert!(approx_eq(bottom, 30.0 + 20.0 - b.ymin, EPS), "{bottom}");
    }

    #[test]
    fn push_text_centered_centres_on_rect() {
        // Arrange: a 32 px label, rasterized at 32 px, scale 1.
        let mut atlas = atlas();
        prepare_text_centered(&mut atlas, "7", 32.0, 1.0);
        let Some(seven) = atlas.get('7', 32) else {
            panic!("'7' is prepared");
        };
        let rect = aabb(0.0, 0.0, 100.0, 60.0);
        let mut batch = Batch::new(Recorder::default());

        // Act
        push_text_centered(&mut batch, &atlas, "7", rect, 32.0, 1.0, RED);
        let rec = batch.finish();

        // Assert: the advance box is centred horizontally, the ink
        // vertically (as macroquad's measure_text centring did).
        let (vertices, _) = only_chunk(&rec);
        let xs = vertices.iter().map(|v| v.pos[0]);
        let ys: Vec<f32> = vertices.iter().map(|v| v.pos[1]).collect();
        let left = xs.fold(f32::INFINITY, f32::min);
        assert!(
            approx_eq(left, 50.0 - seven.advance / 2.0 + seven.xmin, EPS),
            "{left}"
        );
        let top = ys.iter().copied().fold(f32::INFINITY, f32::min);
        let ink = seven.ymin + f32::from(seven.rect.h);
        assert!(approx_eq(top, 30.0 - ink / 2.0, EPS), "{top}");
    }

    // ---- T30 formulas ------------------------------------------------------

    /// Every vertex `rec` submitted.
    fn vertices(rec: &Recorder) -> Vec<Vertex> {
        rec.chunks
            .iter()
            .flat_map(|(v, _)| v.iter().copied())
            .collect()
    }

    fn same_color(a: Color, b: Color) -> bool {
        [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a]
            .iter()
            .all(|d| d.abs() < EPS)
    }

    fn vertex_color(v: &Vertex) -> Color {
        Color::from_rgba(v.color[0], v.color[1], v.color[2], v.color[3])
    }

    #[test]
    fn push_text_block_formula_draws_glyphs_and_rules() {
        // Act
        let rec = pushed("$\\frac{a}{b}$", 20.0, &Camera::default());

        // Assert: two glyph quads and the fraction bar, untextured.
        let all = vertices(&rec);
        let bar = all.iter().filter(|v| is_white(v)).count();
        assert_eq!(bar, 4, "one rule quad");
        assert_eq!(all.len() - bar, 2 * 4, "two glyph quads");
    }

    #[test]
    fn push_text_block_literal_uses_the_warning_colour() {
        // Act
        let rec = pushed("$\\foo$", 20.0, &Camera::default());

        // Assert
        let warn = warn_color(RED);
        assert!(!same_color(warn, RED));
        let all = vertices(&rec);
        assert_eq!(all.len(), 4 * 4);
        assert!(all.iter().all(|v| same_color(vertex_color(v), warn)));
        // A block already in the warning colour warns in another one.
        assert!(!same_color(warn_color(warn), warn));
    }

    // ---- T51 AC-5 same pixels, AC-6 derived rules ---------------------------

    /// The vertex bytes for `color`.
    fn vertex_bytes(color: Color) -> [u8; 4] {
        color.into()
    }

    /// `hex` with its alpha scaled by `factor`, as before T51.
    fn old_faded(hex: u32, factor: f32) -> Color {
        let mut color = rgba_color(Rgba::from_hex(hex));
        color.a *= factor;
        color
    }

    #[test]
    fn theme_alphas_give_previous_vertex_bytes() {
        // Arrange: (theme colour, theme alpha, old token, old factor).
        let cases = [
            (
                theme::MARQUEE_FILL,
                theme::MARQUEE_FILL_ALPHA,
                0x002d_4f67,
                0.25,
            ),
            (theme::DOT_GRID, theme::DOT_GRID_ALPHA, 0x00a6_a69c, 0.35),
        ];

        for (hex, alpha, old_hex, factor) in cases {
            // Act
            let new = hex_color_alpha(hex, alpha);

            // Assert
            assert_eq!(
                vertex_bytes(new),
                vertex_bytes(old_faded(old_hex, factor)),
                "{hex:06x} at {alpha}"
            );
        }
    }

    #[test]
    fn faded_text_gives_previous_vertex_bytes() {
        // Arrange: the old toolbar faded `THEME.text` by 0.3.
        let old = old_faded(0x00c5_c9c5, 0.3);

        // Act
        let new =
            rgba_color(Rgba::from_hex(theme::TOOLBAR_TEXT).faded(theme::TOOLBAR_DISABLED_ALPHA));

        // Assert
        assert_eq!(vertex_bytes(new), vertex_bytes(old));
    }

    #[test]
    fn hex_color_is_opaque_theme_colour() {
        let c = hex_color(theme::CANVAS);
        assert!(same_color(c, rgba_color(Rgba::from_hex(0x0018_1616))));
    }

    #[test]
    fn label_color_on_fill_is_text_on_fill() {
        // Act
        let c = label_color(Some(ColorId::INK), RED);

        // Assert
        assert!(same_color(c, hex_color(theme::TEXT_ON_FILL)));
    }

    #[test]
    fn label_color_without_fill_is_outline() {
        assert!(same_color(label_color(None, RED), RED));
    }

    #[test]
    fn warn_color_uses_theme_formula_source() {
        // Arrange
        let source = hex_color(theme::FORMULA_SOURCE);

        // Act / Assert
        assert!(same_color(warn_color(hex_color(theme::INK)), source));
        assert!(same_color(
            warn_color(source),
            hex_color(theme::FORMULA_SOURCE_ALT)
        ));
    }

    #[test]
    fn push_text_source_draws_formulas_as_typed() {
        // Arrange
        let text = "$x^2$";
        let camera = Camera::default();
        let mut atlas = atlas();
        prepare_text_source(&mut atlas, text, 20.0, &camera, 1.0);
        let mut batch = Batch::new(Recorder::default());

        // Act
        push_text_source(
            &mut batch,
            &atlas,
            Vec2::ZERO,
            text,
            20.0,
            &camera,
            1.0,
            RED,
        );
        let rec = batch.finish();

        // Assert: one quad per typed character, all in the text colour.
        let all = vertices(&rec);
        assert_eq!(all.len(), 5 * 4);
        assert!(all.iter().all(|v| same_color(vertex_color(v), RED)));
    }

    #[test]
    fn push_text_block_formula_uses_the_math_face() {
        // Arrange
        let camera = Camera::default();
        let mut atlas = atlas();
        let Some((rpx, _)) = block_raster(20.0, &camera, 1.0) else {
            panic!("20 px text is drawn");
        };

        // Act
        prepare_text_block(&mut atlas, "b $a$", 20.0, &camera, 1.0);

        // Assert: the formula's italic a from the math font, the plain b
        // from the text font, nothing else.
        let a = italic('a');
        assert!(atlas.get_in(Face::Math, a, rpx).is_some());
        assert!(atlas.get_in(Face::Text, a, rpx).is_none());
        assert!(atlas.get_in(Face::Text, 'b', rpx).is_some());
        assert!(atlas.get_in(Face::Math, 'b', rpx).is_none());
        assert!(atlas.get_in(Face::Text, 'a', rpx).is_none());
    }

    #[test]
    fn tex_symbols_all_have_glyphs_in_the_math_font() {
        // Arrange
        let font = match fontdue::Font::from_bytes(MATH_FONT, fontdue::FontSettings::default()) {
            Ok(font) => font,
            Err(err) => panic!("embedded math font loads: {err}"),
        };
        let letters = ('a'..='z').chain('A'..='Z');

        // Act: every character the layout puts in the math face.
        let missing: Vec<char> = SYMBOLS
            .iter()
            .flat_map(|s| s.text.chars())
            .chain([MINUS, '(', ')'])
            .map(italic)
            .chain(ACCENTS.iter().filter_map(|a| match a.mark {
                Mark::Glyph(ch, _) => Some(ch),
                Mark::Bar | Mark::Overline => None,
            }))
            .chain(letters.clone().map(italic))
            .chain(letters.map(calligraphic))
            .filter(|&ch| font.lookup_glyph_index(ch) == 0 || math_metrics::get(ch).is_none())
            .collect();

        // Assert
        assert!(missing.is_empty(), "missing glyphs: {missing:?}");
    }
    // ---- T31 shape text -----------------------------------------------------

    #[test]
    fn numbered_shape_shows_its_label() {
        // Arrange
        let numbered = Shape::Rect {
            a: Vec2::ZERO,
            b: Vec2::new(100.0, 100.0),
            style: crate::core::shape::Style {
                color: ColorId::INK,
                width: 1.0,
            },
            fill: None,
            label: Some(4),
            text: None,
        };
        let text = crate::core::shape::ShapeText::new("A".to_owned(), 10.0);
        let named = numbered
            .clone()
            .with_slot_text(crate::core::shape::TextSlot::Shape, text);

        // Act / Assert: T52, a numbered shape takes no text and always
        // shows its number.
        assert_eq!(named, numbered);
        assert_eq!(shown_label(&numbered), Some(4));
        assert_eq!(shown_label(&named), Some(4));
    }

    #[test]
    fn number_zero_is_shown_like_any_label() {
        // Arrange
        let node = Shape::Ellipse {
            a: Vec2::ZERO,
            b: Vec2::new(100.0, 100.0),
            style: crate::core::shape::Style {
                color: ColorId::INK,
                width: 1.0,
            },
            fill: None,
            label: Some(0),
            text: None,
        };
        let area = Vec2::new(100.0, 100.0);

        // Act / Assert: T86, zero is a number, not an absent label.
        assert_eq!(shown_label(&node), Some(0));
        assert!(label_size("0".len(), area).is_some());
        assert_eq!(label_size("0".len(), area), label_size("7".len(), area));
    }

    // T91

    #[test]
    fn selection_handle_rect_has_constant_screen_size() {
        // Arrange
        let center = Vec2::new(30.0, 40.0);

        // Act
        let rect = selection_handle_rect(center);

        // Assert
        assert!(approx_eq(rect.width(), select::HANDLE_SIZE_PX, EPS));
        assert!(approx_eq(rect.height(), select::HANDLE_SIZE_PX, EPS));
        assert!(rect.center().approx_eq(center, EPS));
    }

    #[test]
    fn handle_centers_are_the_selection_rect_corners() {
        // Arrange
        let square = Shape::Rect {
            a: Vec2::new(0.0, 0.0),
            b: Vec2::new(10.0, 20.0),
            style: crate::core::shape::Style {
                color: ColorId::INK,
                width: 1.0,
            },
            fill: None,
            label: None,
            text: None,
        };
        let mut doc = crate::core::document::Document::default();
        let tx = crate::core::document::tx_insert(&mut doc, vec![square.clone()]);
        assert!(doc.apply(&tx).is_ok());
        let ids: Vec<_> = doc.shapes().map(|(id, _)| id).collect();
        let camera = Camera::new(Vec2::new(-10.0, 5.0), 3.0);

        // Act
        let rect = selection_rect(square.bounds(), &camera);
        let centers = select::handle_centers(&doc, &ids, &camera);

        // Assert
        let Some(centers) = centers else {
            panic!("the square has no handles");
        };
        assert!(centers[0].approx_eq(rect.min, EPS));
        assert!(centers[2].approx_eq(rect.max, EPS));
        assert!(centers[1].approx_eq(Vec2::new(rect.max.x, rect.min.y), EPS));
        assert!(centers[3].approx_eq(Vec2::new(rect.min.x, rect.max.y), EPS));
    }
}
