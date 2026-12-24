//! The drawing as an SVG file (ADR-T114-2).
//!
//! [`to_svg`] is pure: it takes the shapes bottom to top and a source of
//! glyph outlines, and returns the text of the file. The world is the SVG's
//! user space (one world unit is one user unit), text and formulas go
//! through the same layout the renderer uses and are written as outlines,
//! each glyph defined once and reused.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use crate::core::background::BackgroundImage;
use crate::core::document::Document;
use crate::core::geom::{Aabb, Vec2};
use crate::core::image::{Crop, ImageData};
use crate::core::palette::{ColorId, Rgba, palette};
use crate::core::shape::{
    GRID_MAX_CELLS, Shape, TextSlot, arrow_head, grid_axis_labels, grid_cell_rect, grid_lines,
};
use crate::core::tex::{Face, Ink};
use crate::core::text_layout::{self, Decoration};
use crate::theme;

/// The outline of one character, as an SVG path.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// Path data in font units, y down, so ink above the baseline has a
    /// negative y.
    pub path: String,
    /// Font units per em.
    pub units_per_em: f32,
    /// Advance width in font units.
    pub advance: f32,
    /// Height of the ink above the baseline in font units.
    pub ink_top: f32,
}

/// Where the glyph outlines come from: the embedded fonts, in the shell.
pub trait Outlines {
    /// The outline of `ch` in `face`; `None` for a character without ink
    /// (a space) or one the font lacks.
    fn outline(&self, face: Face, ch: char) -> Option<Outline>;
}

/// Dark paper: the two steps of [`crate::core::background::dark_pixel`].
const DARK_PAPER: &str = "<filter id=\"dark-paper\" x=\"0\" y=\"0\" width=\"1\" height=\"1\" \
     color-interpolation-filters=\"sRGB\"><feComponentTransfer>\
     <feFuncR type=\"table\" tableValues=\"0.9 0.1\"/>\
     <feFuncG type=\"table\" tableValues=\"0.9 0.1\"/>\
     <feFuncB type=\"table\" tableValues=\"0.9 0.1\"/></feComponentTransfer>\
     <feColorMatrix type=\"hueRotate\" values=\"180\"/></filter>";

/// The attribute of an image with [`DARK_PAPER`].
const DARK_PAPER_USE: &str = " filter=\"url(#dark-paper)\"";

/// `shapes`, bottom to top, as an SVG document on a `background` canvas.
/// Non-finite shapes are skipped, so every number in it is finite.
#[must_use]
pub fn to_svg<'a>(
    shapes: impl IntoIterator<Item = &'a Shape>,
    background: Rgba,
    outlines: &impl Outlines,
) -> String {
    to_svg_with_background(shapes, background, None, outlines)
}

/// `shapes`, bottom to top, with an optional locked `image` underneath them,
/// as an SVG document on a `background` canvas (T228, ADR-T228-1).
#[must_use]
pub fn to_svg_with_background<'a>(
    shapes: impl IntoIterator<Item = &'a Shape>,
    background: Rgba,
    image: Option<&BackgroundImage>,
    outlines: &impl Outlines,
) -> String {
    let mut writer = Writer::new(outlines);
    let image = image.filter(|img| img.is_finite());
    let mut bounds: Option<Aabb> = image.map(BackgroundImage::bounds);
    for shape in shapes {
        if !shape.is_finite() {
            continue;
        }
        let b = shape.bounds();
        bounds = Some(bounds.map_or(b, |all| all.union(&b)));
        writer.shape(shape);
    }
    let view = bounds.map_or(Aabb::from_corners(Vec2::ZERO, Vec2::new(64.0, 64.0)), |b| {
        b.expand(MARGIN)
    });
    let (x, y, w, h) = (view.min.x, view.min.y, view.width(), view.height());
    let mut out = String::new();
    let _ = out.write_fmt(format_args!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"{w}\" height=\"{h}\" viewBox=\"{x} {y} {w} {h}\">\n",
        w = number(w),
        h = number(h),
        x = number(x),
        y = number(y),
    ));
    let dark = image.is_some_and(BackgroundImage::is_dark);
    if dark || writer.dark_images {
        writer.defs.push(DARK_PAPER.to_owned());
    }
    for (id, data) in writer.images.iter().enumerate() {
        writer.defs.push(format!(
            "<image id=\"image{id}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" \
             href=\"data:image/png;base64,{}\"/>",
            data.width(),
            data.height(),
            crate::core::background::encode_base64(data.png_bytes()),
        ));
    }
    if !writer.defs.is_empty() {
        out.push_str("<defs>\n");
        for def in &writer.defs {
            out.push_str(def);
            out.push('\n');
        }
        out.push_str("</defs>\n");
    }
    let _ = out.write_fmt(format_args!(
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>\n",
        number(x),
        number(y),
        number(w),
        number(h),
        hex(background),
    ));
    if let Some(img) = image {
        let img_bounds = img.bounds();
        let encoded = crate::core::background::encode_base64(img.png_bytes());
        let _ = out.write_fmt(format_args!(
            "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" \
             href=\"data:image/png;base64,{}\" preserveAspectRatio=\"none\"{}/>\n",
            number(img_bounds.min.x),
            number(img_bounds.min.y),
            number(img_bounds.width()),
            number(img_bounds.height()),
            encoded,
            if dark { DARK_PAPER_USE } else { "" },
        ));
    }
    out.push_str(&writer.body);
    out.push_str("</svg>\n");
    out
}

/// `doc` (its optional background image and shapes, bottom to top) as an SVG
/// document on a `background` canvas (T228, ADR-T228-1).
#[must_use]
pub fn document_to_svg(doc: &Document, background: Rgba, outlines: &impl Outlines) -> String {
    to_svg_with_background(
        doc.shapes().map(|(_, shape)| shape),
        background,
        doc.background(),
        outlines,
    )
}

/// World units of canvas around the shapes.
const MARGIN: f32 = 24.0;

/// Decimals of a glyph scale, which is far smaller than a world unit.
const SCALE_DECIMALS: i32 = 5;

/// A label's height as a fraction of its area's height (the renderer's
/// `LABEL_HEIGHT_RATIO`).
const LABEL_HEIGHT_RATIO: f32 = 0.6;

/// A label's width as a fraction of its area's width (the renderer's
/// `LABEL_WIDTH_RATIO`).
const LABEL_WIDTH_RATIO: f32 = 0.8;

/// Width of one label character per unit of size (the renderer's
/// `LABEL_CHAR_ASPECT`).
const LABEL_CHAR_ASPECT: f32 = 0.6;

/// `#rrggbb` of `color`.
fn hex(color: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

/// The colour of a shape's own ink.
fn ink(id: ColorId) -> Rgba {
    palette(id)
}

/// The colour of text on a shape with this `fill`: the outline colour, or
/// the dark text colour on a filled shape (the renderer's `label_color`).
fn text_color(fill: Option<ColorId>, outline: Rgba) -> Rgba {
    if fill.is_some() {
        Rgba::from_hex(theme::TEXT_ON_FILL)
    } else {
        outline
    }
}

/// The colour of formula source outside the subset (the renderer's
/// `warn_color`).
fn warn_color(color: Rgba) -> Rgba {
    let source = Rgba::from_hex(theme::FORMULA_SOURCE);
    if color.r == source.r && color.g == source.g && color.b == source.b {
        Rgba::from_hex(theme::FORMULA_SOURCE_ALT)
    } else {
        source
    }
}

/// Builds the body of the document and the glyph definitions it uses.
struct Writer<'o, O: Outlines> {
    /// Where the glyph outlines come from.
    outlines: &'o O,
    /// The `<path>` of each defined glyph, in definition order.
    defs: Vec<String>,
    /// The glyphs seen so far: their definition, or `None` without ink.
    glyphs: HashMap<(Face, char), Option<(usize, Outline)>>,
    /// The shapes written so far.
    body: String,
    /// The image of each `image<n>` definition, stored once.
    images: Vec<ImageData>,
    /// Whether an image shape is shown as dark paper.
    dark_images: bool,
}

impl<'o, O: Outlines> Writer<'o, O> {
    /// Appends formatted text to the body; writing to a `String` cannot
    /// fail.
    fn emit(&mut self, args: std::fmt::Arguments<'_>) {
        let _ = self.body.write_fmt(args);
    }

    fn new(outlines: &'o O) -> Self {
        Self {
            outlines,
            defs: Vec::new(),
            glyphs: HashMap::new(),
            body: String::new(),
            images: Vec::new(),
            dark_images: false,
        }
    }

    /// The definition number and outline of `ch`, defining it on first use.
    fn glyph(&mut self, face: Face, ch: char) -> Option<(usize, Outline)> {
        if let Some(known) = self.glyphs.get(&(face, ch)) {
            return known.clone();
        }
        let found = self.outlines.outline(face, ch).and_then(|outline| {
            let valid = outline.units_per_em.is_finite()
                && outline.units_per_em > 0.0
                && outline.advance.is_finite()
                && outline.ink_top.is_finite();
            valid.then(|| {
                let id = self.defs.len();
                self.defs
                    .push(format!("<path id=\"g{id}\" d=\"{}\"/>", outline.path));
                (id, outline)
            })
        });
        self.glyphs.insert((face, ch), found.clone());
        found
    }

    /// One glyph with the left end of its baseline at `pos`, `size` world
    /// units per em. Returns its advance in world units.
    fn put_glyph(&mut self, face: Face, ch: char, pos: Vec2, size: f32, color: Rgba) -> f32 {
        let Some((id, outline)) = self.glyph(face, ch) else {
            return 0.0;
        };
        let scale = size / outline.units_per_em;
        self.emit(format_args!(
            "<use xlink:href=\"#g{id}\" transform=\"translate({} {}) scale({})\" fill=\"{}\"/>\n",
            number(pos.x),
            number(pos.y),
            fixed(scale, SCALE_DECIMALS),
            hex(color),
        ));
        outline.advance * scale
    }

    /// A text block at `origin`, laid out as the renderer lays it out.
    fn text_block(&mut self, origin: Vec2, text: &str, size: f32, color: Rgba) {
        if !(size.is_finite() && size > 0.0) || text.trim().is_empty() {
            return;
        }
        let layout = text_layout::typeset(text);
        let warn = warn_color(color);
        let decorations = text_layout::decorations(text);
        // Bands go under the glyphs, strikes over them (ADR-T221-1).
        for decoration in &decorations {
            if let Decoration::CodeBand { min, max } = *decoration {
                let at = origin + min * size;
                let span = (max - min) * size;
                self.emit(format_args!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\" \
                     fill-opacity=\"0.12\"/>\n",
                    number(at.x),
                    number(at.y),
                    number(span.x),
                    number(span.y),
                    hex(color),
                ));
            }
        }
        for item in &layout.ink {
            match *item {
                Ink::Glyph {
                    ch,
                    face,
                    pos,
                    scale,
                    warn: warned,
                } => {
                    let at = origin + pos * size;
                    let glyph_color = if warned { warn } else { color };
                    self.put_glyph(face, ch, at, size * scale, glyph_color);
                }
                Ink::Rule { a, b, width } => {
                    self.line(
                        origin + a * size,
                        origin + b * size,
                        width * size,
                        color,
                        "butt",
                    );
                }
            }
        }
        for decoration in &decorations {
            if let Decoration::Strike { a, b, width } = *decoration {
                self.line(
                    origin + a * size,
                    origin + b * size,
                    width * size,
                    color,
                    "butt",
                );
            }
        }
    }

    /// A text of the text face centred in `rect`: its advance box
    /// horizontally and its ink vertically.
    fn centered(&mut self, text: &str, rect: Aabb, size: f32, color: Rgba) {
        let faces: Vec<Option<(usize, Outline)>> =
            text.chars().map(|ch| self.glyph(Face::Text, ch)).collect();
        let advance = |entry: &Outline| entry.advance / entry.units_per_em * size;
        let width: f32 = faces.iter().flatten().map(|(_, o)| advance(o)).sum();
        let top = faces
            .iter()
            .flatten()
            .map(|(_, o)| o.ink_top / o.units_per_em * size)
            .fold(0.0, f32::max);
        let c = rect.center();
        let mut pen = Vec2::new(c.x - width * 0.5, c.y + top * 0.5);
        for ch in text.chars() {
            pen.x += self.put_glyph(Face::Text, ch, pen, size, color);
        }
    }

    /// The label or axis index `text` of `size` in `rect`.
    fn label(&mut self, text: &str, rect: Aabb, ellipse: bool, color: Rgba) {
        let mut area = Vec2::new(rect.width(), rect.height());
        if ellipse {
            area = area * std::f32::consts::FRAC_1_SQRT_2;
        }
        if let Some(size) = label_size(text.len(), area) {
            self.centered(text, rect, size, color);
        }
    }

    fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: Rgba, cap: &str) {
        self.emit(format_args!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\" \
             stroke-linecap=\"{cap}\"/>\n",
            number(a.x),
            number(a.y),
            number(b.x),
            number(b.y),
            hex(color),
            number(width),
        ));
    }

    fn shape(&mut self, shape: &Shape) {
        let style = shape.style();
        let width = style.width;
        let color = ink(style.color);
        match shape {
            Shape::Stroke { points, widths, .. } => {
                self.stroke(points, widths.as_deref(), width, color);
            }
            Shape::Line { a, b, .. } => self.line(*a, *b, width, color, "round"),
            Shape::Arrow { a, b, .. } => {
                let [tip, left, right] = arrow_head(*a, *b, width);
                self.line(*a, left.lerp(right, 0.5), width, color, "round");
                self.emit(format_args!(
                    "<polygon points=\"{},{} {},{} {},{}\" fill=\"{}\"/>\n",
                    number(tip.x),
                    number(tip.y),
                    number(left.x),
                    number(left.y),
                    number(right.x),
                    number(right.y),
                    hex(color),
                ));
            }
            Shape::Rect { a, b, fill, .. } => {
                let rect = Aabb::from_corners(*a, *b);
                self.emit(format_args!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\" \
                     stroke=\"{}\" stroke-width=\"{}\"/>\n",
                    number(rect.min.x),
                    number(rect.min.y),
                    number(rect.width()),
                    number(rect.height()),
                    fill_attr(*fill),
                    hex(color),
                    number(width),
                ));
                let on = text_color(*fill, color);
                self.shown_label(shape, rect, false, on);
                self.shape_texts(shape, |_| on);
            }
            Shape::Ellipse { a, b, fill, .. } => {
                let rect = Aabb::from_corners(*a, *b);
                let c = rect.center();
                self.emit(format_args!(
                    "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{}\" \
                     stroke=\"{}\" stroke-width=\"{}\"/>\n",
                    number(c.x),
                    number(c.y),
                    number(rect.width() * 0.5),
                    number(rect.height() * 0.5),
                    fill_attr(*fill),
                    hex(color),
                    number(width),
                ));
                let on = text_color(*fill, color);
                self.shown_label(shape, rect, true, on);
                self.shape_texts(shape, |_| on);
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
                // Cell fills first, so the lines stay on top.
                for fill in fills {
                    let cell = grid_cell_rect(*a, *b, *cols, *rows, fill.col, fill.row);
                    self.emit(format_args!(
                        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>\n",
                        number(cell.min.x),
                        number(cell.min.y),
                        number(cell.width()),
                        number(cell.height()),
                        hex(ink(fill.color)),
                    ));
                }
                for [start, end] in grid_lines(*a, *b, *cols, *rows) {
                    self.line(start, end, width, color, "square");
                }
                if *axes {
                    self.axis_labels(*a, *b, *cols, *rows, color);
                }
                self.shape_texts(shape, |p| {
                    let filled = shape
                        .grid_cell_at(p)
                        .and_then(|(col, row)| shape.cell_fill(col, row));
                    text_color(filled, color)
                });
            }
            Shape::Text {
                origin, text, size, ..
            } => self.text_block(*origin, text, *size, color),
            Shape::Image {
                a,
                b,
                data,
                crop,
                dark,
                ..
            } => self.image(Aabb::from_corners(*a, *b), data, *crop, *dark),
        }
    }

    /// The `crop` of the image `data` stretched over `rect`.
    fn image(&mut self, rect: Aabb, data: &ImageData, crop: Crop, dark: bool) {
        let stored = self
            .images
            .iter()
            .position(|other| other.png_bytes() == data.png_bytes());
        let id = stored.unwrap_or_else(|| {
            self.images.push(data.clone());
            self.images.len() - 1
        });
        self.dark_images |= dark;
        // The view box is the crop in pixels of the image.
        let size = Vec2::new(data.width() as f32, data.height() as f32);
        let (min, max) = (crop.min(), crop.max());
        self.emit(format_args!(
            "<svg x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\" \
             preserveAspectRatio=\"none\"><use xlink:href=\"#image{id}\"{}/></svg>\n",
            number(rect.min.x),
            number(rect.min.y),
            number(rect.width()),
            number(rect.height()),
            fixed(min.x * size.x, 4),
            fixed(min.y * size.y, 4),
            fixed((max.x - min.x) * size.x, 4),
            fixed((max.y - min.y) * size.y, 4),
            if dark { DARK_PAPER_USE } else { "" },
        ));
    }

    /// A stroke: a round polyline, or one segment per pair of points when
    /// the pen had pressure.
    fn stroke(&mut self, points: &[Vec2], widths: Option<&[f32]>, width: f32, color: Rgba) {
        let factor = |i: usize| widths.and_then(|w| w.get(i)).copied().unwrap_or(1.0);
        match points {
            [] => {}
            [p] => self.emit(format_args!(
                "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"{}\"/>\n",
                number(p.x),
                number(p.y),
                number(width * factor(0) * 0.5),
                hex(color),
            )),
            _ if widths.is_some() => {
                for (i, pair) in points.windows(2).enumerate() {
                    let mean = width * (factor(i) + factor(i + 1)) * 0.5;
                    self.line(pair[0], pair[1], mean, color, "round");
                }
            }
            _ => {
                let list: Vec<String> = points
                    .iter()
                    .map(|p| format!("{},{}", number(p.x), number(p.y)))
                    .collect();
                self.emit(format_args!(
                    "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" \
                     stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n",
                    list.join(" "),
                    hex(color),
                    number(width),
                ));
            }
        }
    }

    /// The label of `shape` unless it has text, which is drawn instead.
    fn shown_label(&mut self, shape: &Shape, rect: Aabb, ellipse: bool, color: Rgba) {
        if shape.slot_text(TextSlot::Shape).is_some() {
            return;
        }
        if let Some(label) = shape.label() {
            self.label(&label.to_string(), rect, ellipse, color);
        }
    }

    /// Every text of a rectangle, ellipse or grid, in the colour
    /// `color_at` gives for the world centre of its block.
    fn shape_texts(&mut self, shape: &Shape, color_at: impl Fn(Vec2) -> Rgba) {
        for placed in shape.placed_texts() {
            let center = text_layout::bounds(placed.origin, placed.text, placed.size).center();
            self.text_block(placed.origin, placed.text, placed.size, color_at(center));
        }
    }

    /// The axis indices of a grid, all at one size.
    fn axis_labels(&mut self, a: Vec2, b: Vec2, cols: u32, rows: u32, color: Rgba) {
        let Some(first) = grid_axis_labels(a, b, cols, rows).next() else {
            return;
        };
        let longest = cols.max(rows).clamp(1, GRID_MAX_CELLS) - 1;
        let cell = Vec2::new(first.rect.width(), first.rect.height());
        let Some(size) = label_size(longest.to_string().len(), cell) else {
            return;
        };
        for label in grid_axis_labels(a, b, cols, rows) {
            self.centered(&label.index.to_string(), label.rect, size, color);
        }
    }
}

/// The font size of a label of `chars` characters in `area`: as tall as
/// [`LABEL_HEIGHT_RATIO`] of its height, narrowed to fit
/// [`LABEL_WIDTH_RATIO`] of its width. `None` unless it is finite and
/// positive.
fn label_size(chars: usize, area: Vec2) -> Option<f32> {
    if !area.is_finite() {
        return None;
    }
    let text_width = chars.max(1) as f32 * LABEL_CHAR_ASPECT;
    let size = (area.y * LABEL_HEIGHT_RATIO).min(area.x * LABEL_WIDTH_RATIO / text_width);
    (size.is_finite() && size > 0.0).then_some(size)
}

/// The `fill` attribute value of a shape.
fn fill_attr(fill: Option<ColorId>) -> String {
    fill.map_or_else(|| "none".to_owned(), |id| hex(ink(id)))
}

/// `value` rounded to `decimals` places, without trailing zeros; `0` when
/// not finite.
fn fixed(value: f32, decimals: i32) -> String {
    let value = f64::from(value);
    if !value.is_finite() {
        return "0".to_owned();
    }
    let factor = 10f64.powi(decimals);
    let rounded = (value * factor).round() / factor;
    if rounded == 0.0 || !rounded.is_finite() {
        "0".to_owned()
    } else {
        format!("{rounded}")
    }
}

/// `value` with at most 2 decimals and no trailing zeros; 0 when it is not
/// finite or rounds to zero.
#[must_use]
pub fn number(value: f32) -> String {
    fixed(value, 2)
}

/// Whether `xml` is one well-formed element tree: balanced and matching
/// tags, quoted and unique attributes. A small check for tests; it knows
/// no entities or comments beyond `<?…?>` declarations.
#[must_use]
pub fn is_well_formed(xml: &str) -> bool {
    let mut cursor = Cursor {
        rest: xml,
        stack: Vec::new(),
        roots: 0,
    };
    cursor.run()
}

/// A position in the markup being checked.
struct Cursor<'a> {
    /// What is left to read.
    rest: &'a str,
    /// The open elements.
    stack: Vec<&'a str>,
    /// The elements that were opened at the top level.
    roots: usize,
}

/// Whether `c` may be in a tag or attribute name.
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.')
}

impl Cursor<'_> {
    /// Reads the whole text; true if it is one well-formed element.
    fn run(&mut self) -> bool {
        loop {
            let Some(at) = self.rest.find('<') else {
                // Only blanks may follow the last tag, and the tree is whole.
                return self.rest.trim().is_empty() && self.stack.is_empty() && self.roots == 1;
            };
            let (text, tag) = self.rest.split_at(at);
            if self.stack.is_empty() && !text.trim().is_empty() {
                return false;
            }
            if text.contains('>') {
                return false;
            }
            self.rest = tag;
            if !self.tag() {
                return false;
            }
        }
    }

    /// Reads one tag at the start of the rest.
    fn tag(&mut self) -> bool {
        if let Some(after) = self.rest.strip_prefix("<?") {
            let Some(end) = after.find("?>") else {
                return false;
            };
            self.rest = &after[end + 2..];
            return true;
        }
        if let Some(after) = self.rest.strip_prefix("</") {
            let Some(end) = after.find('>') else {
                return false;
            };
            let name = after[..end].trim_end();
            self.rest = &after[end + 1..];
            return self.stack.pop() == Some(name) && !name.is_empty();
        }
        self.rest = &self.rest[1..];
        let name_len = self
            .rest
            .find(|c| !is_name_char(c))
            .unwrap_or(self.rest.len());
        let (name, after) = self.rest.split_at(name_len);
        if name.is_empty() {
            return false;
        }
        self.rest = after;
        let Some(self_closing) = self.attributes() else {
            return false;
        };
        if self.stack.is_empty() {
            self.roots += 1;
            if self.roots > 1 {
                return false;
            }
        }
        if !self_closing {
            self.stack.push(name);
        }
        true
    }

    /// Reads the attributes up to the end of the tag. `Some(true)` for
    /// `/>`, `Some(false)` for `>`, `None` when they are malformed.
    fn attributes(&mut self) -> Option<bool> {
        let mut seen = HashSet::new();
        loop {
            let trimmed = self.rest.trim_start();
            let blank = trimmed.len() != self.rest.len();
            self.rest = trimmed;
            if let Some(after) = self.rest.strip_prefix("/>") {
                self.rest = after;
                return Some(true);
            }
            if let Some(after) = self.rest.strip_prefix('>') {
                self.rest = after;
                return Some(false);
            }
            // An attribute needs a blank before it.
            if !blank {
                return None;
            }
            let name_len = self.rest.find(|c| !is_name_char(c))?;
            let (name, after) = self.rest.split_at(name_len);
            let after = after.strip_prefix('=')?;
            let quote = after.chars().next().filter(|q| matches!(q, '"' | '\''))?;
            let value = &after[1..];
            let end = value.find(quote)?;
            if name.is_empty() || value[..end].contains('<') || !seen.insert(name) {
                return None;
            }
            self.rest = &value[end + 1..];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::palette::ColorId;
    use crate::core::shape::{CellFill, ShapeText, Style};
    use crate::theme;

    /// A square glyph, 1000 units per em.
    struct Squares;

    impl Outlines for Squares {
        fn outline(&self, _face: Face, ch: char) -> Option<Outline> {
            (!ch.is_whitespace()).then(|| Outline {
                path: "M0 0L500 0L500 -700L0 -700Z".to_owned(),
                units_per_em: 1000.0,
                advance: 600.0,
                ink_top: 700.0,
            })
        }
    }

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    fn style(width: f32) -> Style {
        Style {
            color: ColorId::INK,
            width,
        }
    }

    fn render(shapes: &[Shape]) -> String {
        to_svg(shapes, Rgba::from_hex(theme::CANVAS), &Squares)
    }

    fn count(svg: &str, pattern: &str) -> usize {
        svg.matches(pattern).count()
    }

    fn text(origin: Vec2, content: &str) -> Shape {
        Shape::Text {
            origin,
            text: content.to_owned(),
            size: 20.0,
            style: style(0.0),
        }
    }

    fn rect(label: Option<u32>, fill: Option<ColorId>) -> Shape {
        Shape::Rect {
            a: v(0.0, 0.0),
            b: v(100.0, 60.0),
            style: style(2.0),
            fill,
            label,
            text: None,
        }
    }

    // ---- AC-4: the file ------------------------------------------------

    #[test]
    fn empty_document_is_valid_svg() {
        let svg = render(&[]);

        assert!(svg.starts_with("<svg"), "{svg}");
        assert!(svg.trim_end().ends_with("</svg>"), "{svg}");
        assert!(is_well_formed(&svg), "{svg}");
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
    }

    #[test]
    fn to_svg_has_canvas_background_and_viewbox_of_all_shapes() {
        let shapes = [
            Shape::Line {
                a: v(0.0, 0.0),
                b: v(100.0, 50.0),
                style: style(2.0),
            },
            Shape::Line {
                a: v(-200.0, 10.0),
                b: v(10.0, 400.0),
                style: style(2.0),
            },
        ];

        let svg = render(&shapes);

        assert!(svg.contains("#181616"), "background colour: {svg}");
        let view = svg
            .split("viewBox=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default();
        let n: Vec<f32> = view.split(' ').filter_map(|s| s.parse().ok()).collect();
        assert_eq!(n.len(), 4, "viewBox {view}");
        assert!(n[0] <= -200.0 && n[1] <= 0.0, "origin {view}");
        assert!(
            n[0] + n[2] >= 100.0 && n[1] + n[3] >= 400.0,
            "extent {view}"
        );
    }

    #[test]
    fn non_finite_shapes_are_skipped() {
        let shapes = [
            Shape::Line {
                a: v(f32::NAN, 0.0),
                b: v(1.0, f32::INFINITY),
                style: style(2.0),
            },
            Shape::Line {
                a: v(0.0, 0.0),
                b: v(10.0, 10.0),
                style: style(2.0),
            },
        ];

        let svg = render(&shapes);

        assert_eq!(count(&svg, "<line"), 1, "{svg}");
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
        assert!(is_well_formed(&svg));
    }

    #[test]
    fn numbers_have_two_decimals_and_no_trailing_zeros() {
        assert_eq!(number(1.0), "1");
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(1.234), "1.23");
        assert_eq!(number(-2.5), "-2.5");
        assert_eq!(number(-0.001), "0");
        assert_eq!(number(f32::NAN), "0");
    }

    #[test]
    fn is_well_formed_accepts_and_rejects() {
        assert!(is_well_formed("<a b=\"1\"><c/></a>"));
        assert!(is_well_formed("<?xml version=\"1.0\"?>\n<a>\n</a>\n"));
        assert!(!is_well_formed("<a><b></a></b>"));
        assert!(!is_well_formed("<a>"));
        assert!(!is_well_formed("<a b=1/>"));
        assert!(!is_well_formed("<a/><b/>"));
        assert!(!is_well_formed("<a x=\"1\" x=\"2\"/>"));
        assert!(!is_well_formed(""));
    }

    // ---- AC-2: shapes --------------------------------------------------

    #[test]
    fn line_has_colour_width_and_round_caps() {
        let svg = render(&[Shape::Line {
            a: v(0.0, 0.0),
            b: v(100.0, 50.0),
            style: style(2.0),
        }]);

        assert!(
            svg.contains("<line x1=\"0\" y1=\"0\" x2=\"100\" y2=\"50\""),
            "{svg}"
        );
        assert!(svg.contains("stroke=\"#c5c9c5\""), "{svg}");
        assert!(svg.contains("stroke-width=\"2\""), "{svg}");
        assert!(svg.contains("stroke-linecap=\"round\""), "{svg}");
    }

    #[test]
    fn arrow_has_a_shaft_and_a_filled_head() {
        let svg = render(&[Shape::Arrow {
            a: v(0.0, 0.0),
            b: v(100.0, 0.0),
            style: style(2.0),
        }]);

        assert_eq!(count(&svg, "<line"), 1, "{svg}");
        assert_eq!(count(&svg, "<polygon"), 1, "{svg}");
        assert!(is_well_formed(&svg));
    }

    #[test]
    fn rect_has_outline_and_fill() {
        let red = ColorId::new(1);
        let svg = render(&[rect(None, red)]);

        assert!(
            svg.contains("<rect x=\"0\" y=\"0\" width=\"100\" height=\"60\""),
            "{svg}"
        );
        assert!(svg.contains("fill=\"#d16961\""), "{svg}");
        assert!(svg.contains("stroke=\"#c5c9c5\""), "{svg}");
    }

    #[test]
    fn rect_without_fill_has_fill_none() {
        let svg = render(&[rect(None, None)]);

        assert!(svg.contains("fill=\"none\""), "{svg}");
    }

    #[test]
    fn ellipse_has_centre_and_radii() {
        let svg = render(&[Shape::Ellipse {
            a: v(0.0, 0.0),
            b: v(100.0, 60.0),
            style: style(2.0),
            fill: None,
            label: None,
            text: None,
        }]);

        assert!(
            svg.contains("<ellipse cx=\"50\" cy=\"30\" rx=\"50\" ry=\"30\""),
            "{svg}"
        );
    }

    #[test]
    fn label_on_a_rect_is_drawn_as_glyphs() {
        let svg = render(&[rect(Some(12), None)]);

        assert_eq!(count(&svg, "<use"), 2, "two digits: {svg}");
    }

    #[test]
    fn grid_has_lines_cell_fills_and_index_bands() {
        let grid = Shape::Grid {
            a: v(0.0, 0.0),
            b: v(300.0, 200.0),
            cols: 3,
            rows: 2,
            style: style(2.0),
            axes: true,
            fills: vec![CellFill {
                col: 1,
                row: 0,
                color: ColorId::INK,
            }],
            texts: Vec::new(),
        };

        let svg = render(&[grid]);

        assert_eq!(count(&svg, "<line"), (3 + 1) + (2 + 1), "{svg}");
        assert_eq!(
            count(&svg, "<rect"),
            2,
            "background and one filled cell: {svg}"
        );
        // 0, 1, 2 over the columns and 0, 1 beside the rows.
        assert_eq!(count(&svg, "<use"), 5, "{svg}");
    }

    #[test]
    fn grid_cell_text_is_drawn() {
        let content = ShapeText::new("ab".to_owned(), 20.0);
        let grid = Shape::Grid {
            a: v(0.0, 0.0),
            b: v(200.0, 100.0),
            cols: 2,
            rows: 1,
            style: style(2.0),
            axes: false,
            fills: Vec::new(),
            texts: content
                .map(|content| crate::core::shape::CellText {
                    col: 1,
                    row: 0,
                    content,
                })
                .into_iter()
                .collect(),
        };

        let svg = render(&[grid]);

        assert_eq!(count(&svg, "<use"), 2, "{svg}");
    }

    #[test]
    fn stroke_is_a_round_polyline() {
        let svg = render(&[Shape::Stroke {
            points: vec![v(0.0, 0.0), v(10.0, 5.0), v(20.0, 0.0)],
            widths: None,
            style: style(3.0),
        }]);

        assert!(svg.contains("<polyline points=\"0,0 10,5 20,0\""), "{svg}");
        assert!(svg.contains("stroke-linejoin=\"round\""), "{svg}");
        assert!(svg.contains("fill=\"none\""), "{svg}");
    }

    #[test]
    fn single_point_stroke_is_a_dot() {
        let svg = render(&[Shape::Stroke {
            points: vec![v(4.0, 5.0)],
            widths: None,
            style: style(3.0),
        }]);

        assert!(svg.contains("<circle cx=\"4\" cy=\"5\" r=\"1.5\""), "{svg}");
    }

    #[test]
    fn pressure_stroke_is_one_line_per_segment() {
        let svg = render(&[Shape::Stroke {
            points: vec![v(0.0, 0.0), v(10.0, 0.0), v(20.0, 0.0)],
            widths: Some(vec![0.5, 1.0, 1.5]),
            style: style(2.0),
        }]);

        assert_eq!(count(&svg, "<line"), 2, "{svg}");
        assert!(
            svg.contains("stroke-width=\"1.5\""),
            "mean of 0.5 and 1.0: {svg}"
        );
    }

    // ---- AC-3: glyph outlines ------------------------------------------

    #[test]
    fn text_glyphs_are_defined_once_and_reused() {
        let svg = render(&[text(v(0.0, 0.0), "aaa")]);

        assert_eq!(count(&svg, "<path id="), 1, "{svg}");
        assert_eq!(count(&svg, "<use"), 3, "{svg}");
        assert!(svg.contains("<defs>"), "{svg}");
        assert!(is_well_formed(&svg));
    }

    #[test]
    fn text_with_different_characters_defines_each_once() {
        let svg = render(&[text(v(0.0, 0.0), "ab\nba")]);

        assert_eq!(count(&svg, "<path id="), 2, "{svg}");
        assert_eq!(count(&svg, "<use"), 4, "{svg}");
    }

    #[test]
    fn exports_inline_styles() {
        // Arrange
        let plain = render(&[text(v(0.0, 0.0), "a a a a ab ab")]);

        // Act: regular, bold, italic, bold italic `a`; a code span; a strike.
        let svg = render(&[text(v(0.0, 0.0), "a **a** *a* ***a*** `ab` ~~ab~~")]);

        // Assert: one glyph def per (face, char), markers draw nothing.
        assert!(is_well_formed(&svg), "{svg}");
        assert_eq!(count(&plain, "<path id="), 2, "{plain}");
        assert_eq!(count(&svg, "<path id="), 5, "{svg}");
        assert_eq!(count(&svg, "<use"), count(&plain, "<use"), "{svg}");
        // One band before the glyphs, one strike after them.
        assert_eq!(count(&svg, "<rect"), count(&plain, "<rect") + 1, "{svg}");
        assert_eq!(count(&svg, "<line"), count(&plain, "<line") + 1, "{svg}");
        assert!(svg.contains("fill-opacity=\"0.12\""), "{svg}");
        let band = svg.rfind("fill-opacity=\"0.12\"").unwrap_or(0);
        let strike = svg.rfind("<line").unwrap_or(0);
        let first_use = svg.find("<use").unwrap_or(0);
        let last_use = svg.rfind("<use").unwrap_or(0);
        assert!(band < first_use && strike > last_use, "{svg}");
        // `STRIKE_WIDTH` × size 20.
        let width = number(text_layout::STRIKE_WIDTH * 20.0);
        assert!(svg.contains(&format!("stroke-width=\"{width}\"")), "{svg}");
    }

    #[test]
    fn exports_code_blocks() {
        // Arrange
        let plain = render(&[text(v(0.0, 0.0), "ab\ncd")]);

        // Act
        let svg = render(&[text(v(0.0, 0.0), "```\nab\ncd\n```")]);

        // Assert: one box before the glyphs; the fences draw nothing.
        assert!(is_well_formed(&svg), "{svg}");
        assert_eq!(count(&svg, "<rect"), count(&plain, "<rect") + 1, "{svg}");
        assert_eq!(count(&svg, "<use"), count(&plain, "<use"), "{svg}");
        let band = svg.find("fill-opacity=\"0.12\"");
        assert!(band.is_some() && band < svg.find("<use"), "{svg}");
    }

    #[test]
    fn text_spaces_draw_nothing() {
        let svg = render(&[text(v(0.0, 0.0), "a b")]);

        assert_eq!(count(&svg, "<use"), 2, "{svg}");
    }

    #[test]
    fn text_glyph_is_placed_at_its_baseline_and_scaled_to_the_size() {
        // Size 20, 1000 units per em: scale 0.02; baseline at 1.0 em.
        let svg = render(&[text(v(10.0, 100.0), "a")]);

        assert!(
            svg.contains("transform=\"translate(10 120) scale(0.02)\""),
            "{svg}"
        );
    }

    #[test]
    fn formula_fraction_bar_is_a_line() {
        let svg = render(&[text(v(0.0, 0.0), "$\\frac{a}{b}$")]);

        assert!(count(&svg, "<line") >= 1, "{svg}");
        assert!(count(&svg, "<use") >= 2, "{svg}");
        assert!(is_well_formed(&svg));
    }

    #[test]
    fn shape_text_is_drawn_inside_the_shape() {
        let shape = Shape::Rect {
            a: v(0.0, 0.0),
            b: v(200.0, 100.0),
            style: style(2.0),
            fill: None,
            label: None,
            text: ShapeText::new("hi".to_owned(), 30.0),
        };

        let svg = render(&[shape]);

        assert_eq!(count(&svg, "<use"), 2, "{svg}");
    }

    #[test]
    fn text_on_a_filled_shape_takes_the_background_colour() {
        let shape = Shape::Rect {
            a: v(0.0, 0.0),
            b: v(200.0, 100.0),
            style: style(2.0),
            fill: ColorId::new(1),
            label: None,
            text: ShapeText::new("hi".to_owned(), 30.0),
        };

        let svg = render(&[shape]);

        assert!(svg.contains("fill=\"#181616\""), "{svg}");
    }

    #[test]
    fn shapes_keep_their_stacking_order() {
        let svg = render(&[
            Shape::Line {
                a: v(0.0, 0.0),
                b: v(1.0, 1.0),
                style: style(2.0),
            },
            rect(None, None),
        ]);

        let line = svg.find("<line");
        let rect = svg.rfind("<rect");
        assert!(line < rect, "{svg}");
    }

    // ---- T256 AC-4: images ---------------------------------------------------

    /// `data` in the box (10, 20) to (50, 50), cropped to its middle half.
    fn cropped(data: &crate::core::image::ImageData, dark: bool) -> Shape {
        Shape::Image {
            a: v(10.0, 20.0),
            b: v(50.0, 50.0),
            data: data.clone(),
            crop: crate::core::image::Crop::new(v(0.25, 0.0), v(0.75, 1.0))
                .unwrap_or_else(|| panic!("crop")),
            dark,
            source: None,
        }
    }

    #[test]
    fn image_is_cropped_in_svg() {
        // Arrange
        let data = crate::core::image::testkit::data(4, 3, 200);
        let b64 = crate::core::background::encode_base64(data.png_bytes());

        for (dark, filter) in [(false, ""), (true, DARK_PAPER_USE)] {
            // Act
            let svg = render(&[cropped(&data, dark)]);

            // Assert
            let stored = format!(
                "<image id=\"image0\" width=\"4\" height=\"3\" preserveAspectRatio=\"none\" \
                 href=\"data:image/png;base64,{b64}\"/>\n"
            );
            let shown = format!(
                "<svg x=\"10\" y=\"20\" width=\"40\" height=\"30\" viewBox=\"1 0 2 3\" \
                 preserveAspectRatio=\"none\"><use xlink:href=\"#image0\"{filter}/></svg>\n"
            );
            assert!(is_well_formed(&svg), "{svg}");
            assert_eq!((count(&svg, &stored), count(&svg, &shown)), (1, 1), "{svg}");
            assert!(svg.find(&stored) < svg.find("</defs>"), "{svg}");
            assert!(svg.find("</defs>") < svg.find(&shown), "{svg}");
            assert!(svg.contains("viewBox=\"-14 -4 88 78\""), "{svg}");
            assert_eq!(count(&svg, "<filter "), usize::from(dark), "{svg}");
        }
    }

    #[test]
    fn repeated_image_is_stored_once_in_svg() {
        use crate::core::image::testkit::{data, image_shape};

        // Arrange: equal bytes loaded apart, and another image.
        let shapes = [
            image_shape(0.0, 0.0, 40.0, 30.0, &data(4, 3, 200)),
            cropped(&data(4, 3, 200), true),
            image_shape(0.0, 0.0, 20.0, 20.0, &data(2, 2, 90)),
        ];

        // Act, Assert
        let svg = render(&shapes[..2]);
        assert_eq!((count(&svg, "<image "), count(&svg, "<use ")), (1, 2));
        let svg = render(&shapes);
        assert_eq!((count(&svg, "<image "), count(&svg, "<use ")), (2, 3));
        assert_eq!(count(&svg, "<use xlink:href=\"#image1\"/>"), 1, "{svg}");

        // Act, Assert: a dark background and a dark image share the filter.
        let dark = sample_background().with_dark(true);
        let canvas = Rgba::from_hex(theme::CANVAS);
        let svg = to_svg_with_background(&shapes, canvas, Some(&dark), &Squares);
        assert!(is_well_formed(&svg), "{svg}");
        assert_eq!(count(&svg, "<filter "), 1, "{svg}");
        assert_eq!(count(&svg, DARK_PAPER_USE), 2, "{svg}");
    }

    #[test]
    fn image_keeps_its_place_in_svg() {
        // Arrange
        let below = Shape::Line {
            a: v(0.0, 0.0),
            b: v(60.0, 60.0),
            style: style(2.0),
        };
        let image = cropped(&crate::core::image::testkit::data(4, 3, 200), false);

        // Act
        let svg = render(&[below, image, rect(None, None)]);

        // Assert
        let (line, shown) = (svg.find("<line"), svg.find("xlink:href=\"#image0\""));
        assert!(line.is_some() && line < shown, "{svg}");
        assert!(shown < svg.rfind("<rect"), "{svg}");
    }

    fn sample_background() -> crate::core::background::BackgroundImage {
        let pixels = vec![255u8; 4 * 3 * 4];
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 4, 3);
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
        crate::core::background::BackgroundImage::from_png(png, v(10.0, 20.0), 10.0)
            .unwrap_or_else(|err| panic!("background: {err}"))
    }

    #[test]
    fn to_svg_with_background_embeds_data_uri_under_shapes_and_expands_viewbox() {
        // Arrange: background (10,20)..(50,50) surrounds the line (15,25)..(30,35)
        let bg = sample_background();
        let shape = Shape::Line {
            a: v(15.0, 25.0),
            b: v(30.0, 35.0),
            style: style(2.0),
        };
        let canvas = Rgba::from_hex(theme::CANVAS);
        let b64 = crate::core::background::encode_base64(bg.png_bytes());

        // Act
        let svg = to_svg_with_background(std::slice::from_ref(&shape), canvas, Some(&bg), &Squares);

        // Also check document_to_svg matches
        let mut doc = crate::core::document::Document::new();
        let tx_bg = crate::core::document::tx_set_background(&doc, Some(bg.clone()));
        assert_eq!(doc.apply(&tx_bg), Ok(()));
        let tx_shape = crate::core::document::tx_insert(&mut doc, vec![shape.clone()]);
        assert_eq!(doc.apply(&tx_shape), Ok(()));
        assert_eq!(document_to_svg(&doc, canvas, &Squares), svg);

        // Without background matches to_svg byte-for-byte
        assert_eq!(
            to_svg_with_background(std::slice::from_ref(&shape), canvas, None, &Squares),
            to_svg(std::slice::from_ref(&shape), canvas, &Squares)
        );

        // Assert: well-formed, expanded viewBox (-14 -4 88 78), data URI <image> between canvas <rect> and <line>
        assert!(is_well_formed(&svg), "{svg}");
        assert!(svg.contains("viewBox=\"-14 -4 88 78\""), "{svg}");
        assert!(
            svg.contains(&format!(
                "<image x=\"10\" y=\"20\" width=\"40\" height=\"30\" href=\"data:image/png;base64,{b64}\" preserveAspectRatio=\"none\"/>"
            )),
            "{svg}"
        );
        let rect_pos = svg.find("<rect");
        let image_pos = svg.find("<image");
        let line_pos = svg.find("<line");
        assert!(rect_pos < image_pos && image_pos < line_pos, "{svg}");
    }

    /// T252 AC-5.
    #[test]
    fn dark_paper_is_a_filter_in_svg() {
        // Arrange
        let light = sample_background();
        let canvas = Rgba::from_hex(theme::CANVAS);
        let uri = format!(
            "data:image/png;base64,{}",
            crate::core::background::encode_base64(light.png_bytes())
        );

        // Act
        let before = to_svg_with_background(&[], canvas, Some(&light), &Squares);
        let dark = to_svg_with_background(&[], canvas, Some(&light.with_dark(true)), &Squares);

        // Assert: the same PNG, one filter, used by the image alone.
        assert!(is_well_formed(&dark), "{dark}");
        assert_eq!(dark.matches(&uri).count(), 1, "{dark}");
        assert_eq!(dark.matches("<filter ").count(), 1, "{dark}");
        assert_eq!(dark.matches("filter=\"url(#").count(), 1, "{dark}");
        let image = dark
            .split_once("<image ")
            .and_then(|(_, rest)| rest.split_once('>'))
            .map(|(image, _)| image);
        assert!(
            image.is_some_and(|image| image.contains("filter=\"url(#")),
            "{dark}"
        );
        assert!(dark.contains("hueRotate"), "{dark}");
        // The two steps are of the sRGB values, as in the decoded pixels.
        assert!(
            dark.contains("color-interpolation-filters=\"sRGB\""),
            "{dark}"
        );

        // Assert: without the flag there is no filter.
        assert!(!before.contains("filter"), "{before}");
        assert_eq!(before.matches(&uri).count(), 1, "{before}");
    }

    #[test]
    fn to_svg_with_background_only_frames_background_and_is_well_formed() {
        // Arrange
        let bg = sample_background();
        let canvas = Rgba::from_hex(theme::CANVAS);

        // Act
        let svg = to_svg_with_background(std::iter::empty(), canvas, Some(&bg), &Squares);

        // Assert
        assert!(is_well_formed(&svg), "{svg}");
        assert!(svg.contains("viewBox=\"-14 -4 88 78\""), "{svg}");
        assert!(svg.contains("<image "), "{svg}");
        assert!(svg.contains("href=\"data:image/png;base64,"), "{svg}");
    }
}
