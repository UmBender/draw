//! Glyph rasterization, the glyph atlas and glyph quads (ADR-T32-1).
//!
//! [`GlyphAtlas`] is CPU only: it rasterizes each `(char, raster px)` once
//! with fontdue — the rasterizer and settings macroquad uses — packs the
//! bitmap into a page with a [`ShelfPacker`] and queues an [`Upload`].
//! Keys carry a face: the text font or the math font (ADR-T33-1).
//! [`GlyphTextures`] owns one GPU texture per page and applies the queued
//! uploads. [`glyph_quad`] maps an atlas entry to a screen quad. Every page
//! starts with an opaque white block, so shapes drawn with [`WHITE_UV`]
//! share chunks with glyphs (ADR-T32-2).

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use draw_gfx::gpu::{Filter, Gpu, GpuError, TextureDesc};

use crate::core::geom::Vec2;
use crate::core::svg::{Outline, Outlines, number};
use crate::core::tex::Face;

/// Side of one atlas page in texels.
pub const PAGE_SIDE: u16 = 1024;

/// Most atlas pages; at 4 MiB each (RGBA8) the atlas stays within 16 MiB.
pub const MAX_PAGES: usize = 4;

/// Empty texels around every packed rectangle, as in macroquad's atlas, so
/// linear filtering never bleeds between glyphs.
pub const GAP: u16 = 2;

/// Side of the opaque white block at texel `(GAP, GAP)` of every page.
pub const WHITE_SIDE: u16 = 4;

/// UV of the centre of the white block: shapes sample it (ADR-T32-2).
pub const WHITE_UV: [f32; 2] = [
    (GAP as f32 + WHITE_SIDE as f32 / 2.0) / PAGE_SIDE as f32,
    (GAP as f32 + WHITE_SIDE as f32 / 2.0) / PAGE_SIDE as f32,
];

/// Largest em size in physical pixels a glyph is rasterized at; larger text
/// is scaled up from it, so every glyph fits a page.
pub const MAX_RASTER_PX: u16 = 512;

/// A rectangle of texels in a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TexelRect {
    /// Left column.
    pub x: u16,
    /// Top row.
    pub y: u16,
    /// Width in texels.
    pub w: u16,
    /// Height in texels.
    pub h: u16,
}

/// Packs rectangles into a square page row by row ("shelves"), [`GAP`]
/// texels apart and from the edges. Deterministic: the same sizes in the
/// same order land in the same places.
#[derive(Debug, Clone)]
pub struct ShelfPacker {
    /// Side of the page.
    side: u16,
    /// Top of the current shelf.
    shelf_y: u16,
    /// Height of the tallest rectangle on the current shelf.
    shelf_h: u16,
    /// Left of the next rectangle on the current shelf.
    cursor_x: u16,
}

impl ShelfPacker {
    /// An empty page of `side` texels.
    #[must_use]
    pub fn new(side: u16) -> Self {
        Self {
            side,
            shelf_y: GAP,
            shelf_h: 0,
            cursor_x: GAP,
        }
    }

    /// Places a `w × h` rectangle, or `None` if the page has no room left
    /// for it.
    pub fn pack(&mut self, w: u16, h: u16) -> Option<TexelRect> {
        // u32 arithmetic: no overflow for any u16 sizes.
        let (side, gap) = (u32::from(self.side), u32::from(GAP));
        let fits = |x: u16, y: u16| {
            u32::from(x) + u32::from(w) + gap <= side && u32::from(y) + u32::from(h) + gap <= side
        };
        if !fits(self.cursor_x, self.shelf_y) {
            // Next shelf, below the tallest rectangle of this one.
            let next_y = u32::from(self.shelf_y) + u32::from(self.shelf_h) + gap;
            let next_y = u16::try_from(next_y).ok()?;
            if !fits(GAP, next_y) {
                return None;
            }
            (self.shelf_y, self.shelf_h, self.cursor_x) = (next_y, 0, GAP);
        }
        let rect = TexelRect {
            x: self.cursor_x,
            y: self.shelf_y,
            w,
            h,
        };
        // Both stay within `side` by `fits`.
        self.cursor_x = self.cursor_x + w + GAP;
        self.shelf_h = self.shelf_h.max(h);
        Some(rect)
    }

    /// Empties the page.
    pub fn clear(&mut self) {
        *self = Self::new(self.side);
    }
}

/// Where a glyph is in the atlas, with its fontdue metrics in texels of
/// its raster size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasEntry {
    /// Page index.
    pub page: u32,
    /// Bitmap rectangle in the page (empty for blank glyphs).
    pub rect: TexelRect,
    /// Left of the bitmap, right of the pen.
    pub xmin: f32,
    /// Bottom of the bitmap, above the baseline (negative: below).
    pub ymin: f32,
    /// Horizontal advance.
    pub advance: f32,
}

/// A multiply-rotate hasher for the atlas's `(face, char, raster px)` keys: one
/// lookup per glyph per frame, where std's `SipHash` dominated the
/// tessellation time. Not DoS-resistant, which keys from our own text do
/// not need.
#[derive(Debug, Clone, Copy, Default)]
pub struct KeyHasher(u64);

impl KeyHasher {
    /// Mixes one word into the state (the `FxHash` step).
    fn mix(&mut self, word: u64) {
        /// `FxHash`'s multiplier.
        const K: u64 = 0x517c_c1b7_2722_0a95;
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(K);
    }
}

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.mix(u64::from(b));
        }
    }

    fn write_u16(&mut self, n: u16) {
        self.mix(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.mix(u64::from(n));
    }

    // A derived `Hash` of a fieldless enum writes its discriminant so.
    fn write_isize(&mut self, n: isize) {
        self.mix(n as u64);
    }
}

/// Texels to copy into a page texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    /// Page index.
    pub page: u32,
    /// Where they go.
    pub rect: TexelRect,
    /// RGBA8 texels, row by row.
    pub rgba: Vec<u8>,
}

/// The glyph atlas on the CPU side (ADR-T32-1): entries, page packers and
/// pending uploads; no page copies.
pub struct GlyphAtlas {
    /// The text font.
    font: fontdue::Font,
    /// The math font (ADR-T33-1); the text font stands in without it.
    math: Option<fontdue::Font>,
    /// The bold, italic and bold italic text fonts (ADR-T221-1); the text
    /// font stands in for a missing one.
    styles: [Option<fontdue::Font>; 3],
    /// Every prepared `(face, char, raster px)`.
    entries: HashMap<(Face, char, u16), AtlasEntry, BuildHasherDefault<KeyHasher>>,
    /// One packer per page.
    pages: Vec<ShelfPacker>,
    /// Texels not yet on the GPU.
    uploads: Vec<Upload>,
    /// Whether a glyph found no room since the last clear.
    overflowed: bool,
    /// Glyphs rasterized since the last [`GlyphAtlas::take_rasterized`].
    rasterized: usize,
    /// Incremented on every [`GlyphAtlas::clear`], so retained caches drop
    /// stale entries.
    epoch: u64,
}

impl GlyphAtlas {
    /// An empty atlas for the TrueType or OpenType font in `font_bytes`.
    ///
    /// # Errors
    ///
    /// fontdue's message if the font cannot be parsed.
    pub fn new(font_bytes: &[u8]) -> Result<Self, String> {
        let font = fontdue::Font::from_bytes(font_bytes, fontdue::FontSettings::default())?;
        Ok(Self {
            font,
            math: None,
            styles: [None, None, None],
            entries: HashMap::default(),
            pages: Vec::new(),
            uploads: Vec::new(),
            overflowed: false,
            rasterized: 0,
            epoch: 0,
        })
    }

    /// The entry of `ch` at `px` physical pixels, rasterizing and packing
    /// it first if needed. `None` when no page has room
    /// ([`GlyphAtlas::overflowed`] then turns true).
    pub fn prepare(&mut self, ch: char, px: u16) -> Option<AtlasEntry> {
        self.prepare_in(Face::Text, ch, px)
    }

    /// The font that draws `face`.
    fn font(&self, face: Face) -> &fontdue::Font {
        let [bold, italic, bold_italic] = &self.styles;
        let own = match face {
            Face::Text => None,
            Face::TextBold => bold.as_ref(),
            Face::TextItalic => italic.as_ref(),
            Face::TextBoldItalic => bold_italic.as_ref(),
            Face::Math => self.math.as_ref(),
        };
        own.unwrap_or(&self.font)
    }

    /// Draws the styled text faces with the fonts in `bold`, `italic` and
    /// `bold_italic` (ADR-T221-1).
    ///
    /// # Errors
    ///
    /// fontdue's message if a font cannot be parsed; the atlas is then left
    /// as it was.
    pub fn add_styles(
        &mut self,
        bold: &[u8],
        italic: &[u8],
        bold_italic: &[u8],
    ) -> Result<(), String> {
        let parse = |bytes| fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default());
        self.styles = [
            Some(parse(bold)?),
            Some(parse(italic)?),
            Some(parse(bold_italic)?),
        ];
        // Entries of these faces drawn with the text font are stale.
        self.clear();
        Ok(())
    }

    /// This atlas with `font_bytes` drawing the math face (ADR-T33-1);
    /// without it the text font draws both faces.
    ///
    /// # Errors
    ///
    /// fontdue's message if the font cannot be parsed.
    pub fn with_math(mut self, font_bytes: &[u8]) -> Result<Self, String> {
        let math = fontdue::Font::from_bytes(font_bytes, fontdue::FontSettings::default())?;
        self.math = Some(math);
        // Entries of the math face drawn with the text font are stale.
        self.clear();
        Ok(self)
    }

    /// The entry of `ch` in `face` at `px` physical pixels, rasterizing and
    /// packing it first if needed; see [`GlyphAtlas::prepare`].
    pub fn prepare_in(&mut self, face: Face, ch: char, px: u16) -> Option<AtlasEntry> {
        if let Some(entry) = self.entries.get(&(face, ch, px)) {
            return Some(*entry);
        }
        // Size first, so a glyph that finds no room is never rasterized.
        let metrics = self.font(face).metrics(ch, f32::from(px));
        let (w, h) = (
            u16::try_from(metrics.width).ok()?,
            u16::try_from(metrics.height).ok()?,
        );
        let (page, rect) = if w == 0 || h == 0 {
            (
                0,
                TexelRect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                },
            )
        } else {
            let Some(placed) = self.pack(w, h) else {
                self.overflowed = true;
                return None;
            };
            placed
        };
        if rect.w > 0 {
            let (metrics, coverage) = self.font(face).rasterize(ch, f32::from(px));
            debug_assert_eq!(
                (metrics.width, metrics.height),
                (usize::from(w), usize::from(h))
            );
            self.rasterized += 1;
            self.uploads.push(Upload {
                page,
                rect,
                rgba: coverage.iter().flat_map(|&c| [255, 255, 255, c]).collect(),
            });
        }
        let entry = AtlasEntry {
            page,
            rect,
            xmin: metrics.xmin as f32,
            ymin: metrics.ymin as f32,
            advance: metrics.advance_width,
        };
        self.entries.insert((face, ch, px), entry);
        Some(entry)
    }

    /// Packs a `w × h` bitmap into the first page with room, opening a new
    /// page (white block first) while fewer than [`MAX_PAGES`] exist.
    fn pack(&mut self, w: u16, h: u16) -> Option<(u32, TexelRect)> {
        for (index, packer) in self.pages.iter_mut().enumerate() {
            if let Some(rect) = packer.pack(w, h) {
                return Some((u32::try_from(index).ok()?, rect));
            }
        }
        if self.pages.len() >= MAX_PAGES {
            return None;
        }
        let page = u32::try_from(self.pages.len()).ok()?;
        self.pages.push(ShelfPacker::new(PAGE_SIDE));
        self.reserve_white(page);
        let packer = self.pages.last_mut()?;
        packer.pack(w, h).map(|rect| (page, rect))
    }

    /// Packs and uploads the white block of `page`, which must be empty.
    fn reserve_white(&mut self, page: u32) {
        let Some(packer) = usize::try_from(page)
            .ok()
            .and_then(|i| self.pages.get_mut(i))
        else {
            return;
        };
        if let Some(rect) = packer.pack(WHITE_SIDE, WHITE_SIDE) {
            let texels = usize::from(WHITE_SIDE) * usize::from(WHITE_SIDE);
            self.uploads.push(Upload {
                page,
                rect,
                rgba: vec![255; 4 * texels],
            });
        }
    }

    /// The entry of `ch` in `face` at `px` if it is prepared; never
    /// rasterizes.
    #[must_use]
    pub fn get_in(&self, face: Face, ch: char, px: u16) -> Option<AtlasEntry> {
        self.entries.get(&(face, ch, px)).copied()
    }

    /// The entry of `ch` at `px` if it is prepared; never rasterizes.
    #[must_use]
    pub fn get(&self, ch: char, px: u16) -> Option<AtlasEntry> {
        self.get_in(Face::Text, ch, px)
    }

    /// Pages in use.
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Whether a glyph found no room since the last [`GlyphAtlas::clear`].
    #[must_use]
    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// Number of times [`GlyphAtlas::clear`] has cleared the atlas.
    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Forgets every entry and empties the pages (the page count stays),
    /// reserving the white blocks again.
    pub fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.entries.clear();
        self.overflowed = false;
        for packer in &mut self.pages {
            packer.clear();
        }
        for page in 0..self.pages.len() {
            if let Ok(page) = u32::try_from(page) {
                self.reserve_white(page);
            }
        }
    }

    /// The pending uploads, oldest first.
    pub fn take_uploads(&mut self) -> Vec<Upload> {
        std::mem::take(&mut self.uploads)
    }

    /// Glyphs rasterized since the last call.
    pub fn take_rasterized(&mut self) -> usize {
        std::mem::take(&mut self.rasterized)
    }
}

/// The GPU side of the atlas: one texture per page.
pub struct GlyphTextures<G: Gpu> {
    /// Page textures, by page index.
    pages: Vec<G::Texture>,
}

impl<G: Gpu> Default for GlyphTextures<G> {
    fn default() -> Self {
        Self { pages: Vec::new() }
    }
}

impl<G: Gpu> GlyphTextures<G> {
    /// Creates textures for new pages and applies `atlas`'s pending
    /// uploads through `gpu`.
    ///
    /// # Errors
    ///
    /// The first [`GpuError`] of `gpu`; the uploads not yet applied are
    /// dropped, so their glyphs stay blank.
    pub fn sync(&mut self, gpu: &mut G, atlas: &mut GlyphAtlas) -> Result<(), GpuError> {
        let side = usize::from(PAGE_SIDE);
        let desc = TextureDesc {
            width: u32::from(PAGE_SIDE),
            height: u32::from(PAGE_SIDE),
            filter: Filter::Linear,
        };
        while self.pages.len() < atlas.page_count() {
            // Transparent black, like macroquad's font atlas.
            self.pages
                .push(gpu.create_texture(desc, &vec![0; 4 * side * side])?);
        }
        for upload in atlas.take_uploads() {
            let Some(texture) = self.get(upload.page) else {
                continue;
            };
            let r = upload.rect;
            let rect = [
                u32::from(r.x),
                u32::from(r.y),
                u32::from(r.w),
                u32::from(r.h),
            ];
            gpu.write_texture(texture, rect, &upload.rgba)?;
        }
        Ok(())
    }

    /// The texture of `page`, if it exists.
    #[must_use]
    pub fn get(&self, page: u32) -> Option<&G::Texture> {
        usize::try_from(page).ok().and_then(|i| self.pages.get(i))
    }
}

/// A glyph's screen rectangle and its texture coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphQuad {
    /// Top-left corner, screen pixels.
    pub min: Vec2,
    /// Bottom-right corner, screen pixels.
    pub max: Vec2,
    /// UV of the top-left corner.
    pub uv_min: Vec2,
    /// UV of the bottom-right corner.
    pub uv_max: Vec2,
}

/// The screen quad of a glyph whose pen sits at screen point `baseline`,
/// its bitmap scaled by `scale` logical pixels per texel. `None` for an
/// empty bitmap, a non-finite point or a scale that is not finite and
/// positive.
#[must_use]
pub fn glyph_quad(baseline: Vec2, entry: &AtlasEntry, scale: f32) -> Option<GlyphQuad> {
    let r = entry.rect;
    if r.w == 0 || r.h == 0 || !baseline.is_finite() || !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let (w, h) = (f32::from(r.w), f32::from(r.h));
    let min = Vec2::new(
        baseline.x + entry.xmin * scale,
        baseline.y - (entry.ymin + h) * scale,
    );
    let max = Vec2::new(min.x + w * scale, min.y + h * scale);
    let side = f32::from(PAGE_SIDE);
    let uv_min = Vec2::new(f32::from(r.x) / side, f32::from(r.y) / side);
    let uv_max = Vec2::new((f32::from(r.x) + w) / side, (f32::from(r.y) + h) / side);
    Some(GlyphQuad {
        min,
        max,
        uv_min,
        uv_max,
    })
}

/// Physical em size a raster size is rasterized at: `ceil(raster × dpi)`,
/// in `1..=MAX_RASTER_PX`. A DPI that is not finite and positive counts
/// as 1.
#[must_use]
pub fn raster_px(raster: u16, dpi: f32) -> u16 {
    let dpi = if dpi.is_finite() && dpi > 0.0 {
        dpi
    } else {
        1.0
    };
    let px = (f32::from(raster) * dpi).ceil();
    // Clamped into the u16 range first, so the cast is exact.
    px.clamp(1.0, f32::from(MAX_RASTER_PX)) as u16
}

/// Logical pixels per texel for text of `px` logical pixels drawn from a
/// `raster_px` raster.
#[must_use]
pub fn glyph_scale(px: f32, raster_px: u16) -> f32 {
    px / f32::from(raster_px.max(1))
}

/// Glyph outlines of the embedded text and math fonts, read with
/// ttf-parser for the SVG export (ADR-T114-1, ADR-T114-2).
pub struct FontOutlines<'a> {
    /// The text font.
    text: ttf_parser::Face<'a>,
    /// The math font; the text font stands in without it.
    math: ttf_parser::Face<'a>,
    /// The bold, italic and bold italic text fonts; the text font stands in
    /// for a missing one.
    styles: [Option<ttf_parser::Face<'a>>; 3],
}

impl<'a> FontOutlines<'a> {
    /// The outlines of the fonts in `text` and `math`.
    ///
    /// # Errors
    ///
    /// The parser's message if either font cannot be parsed.
    pub fn new(text: &'a [u8], math: &'a [u8]) -> Result<Self, String> {
        let parse = |bytes| ttf_parser::Face::parse(bytes, 0).map_err(|err| err.to_string());
        Ok(Self {
            text: parse(text)?,
            math: parse(math)?,
            styles: [None, None, None],
        })
    }

    /// These outlines with `bold`, `italic` and `bold_italic` drawing the
    /// styled text faces (ADR-T221-1).
    ///
    /// # Errors
    ///
    /// The parser's message if a font cannot be parsed.
    pub fn with_styles(
        mut self,
        bold: &'a [u8],
        italic: &'a [u8],
        bold_italic: &'a [u8],
    ) -> Result<Self, String> {
        let parse = |bytes| ttf_parser::Face::parse(bytes, 0).map_err(|err| err.to_string());
        self.styles = [
            Some(parse(bold)?),
            Some(parse(italic)?),
            Some(parse(bold_italic)?),
        ];
        Ok(self)
    }
}

/// Collects an outline as SVG path data with y flipped (font units are y
/// up, SVG is y down).
struct PathBuilder(String);

impl PathBuilder {
    /// Appends command `op` with the points `coords`, as `x y` pairs.
    fn push(&mut self, op: char, coords: &[(f32, f32)]) {
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        self.0.push(op);
        for (i, (x, y)) in coords.iter().enumerate() {
            if i > 0 {
                self.0.push(' ');
            }
            self.0.push_str(&number(*x));
            self.0.push(' ');
            self.0.push_str(&number(-*y));
        }
    }
}

impl ttf_parser::OutlineBuilder for PathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.push('M', &[(x, y)]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.push('L', &[(x, y)]);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.push('Q', &[(x1, y1), (x, y)]);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.push('C', &[(x1, y1), (x2, y2), (x, y)]);
    }

    fn close(&mut self) {
        self.push('Z', &[]);
    }
}

impl Outlines for FontOutlines<'_> {
    fn outline(&self, face: Face, ch: char) -> Option<Outline> {
        let [bold, italic, bold_italic] = &self.styles;
        let font = match face {
            Face::Text => &self.text,
            Face::TextBold => bold.as_ref().unwrap_or(&self.text),
            Face::TextItalic => italic.as_ref().unwrap_or(&self.text),
            Face::TextBoldItalic => bold_italic.as_ref().unwrap_or(&self.text),
            Face::Math => &self.math,
        };
        let id = font.glyph_index(ch)?;
        let mut builder = PathBuilder(String::new());
        let bounds = font.outline_glyph(id, &mut builder)?;
        let units = f32::from(font.units_per_em());
        let advance = f32::from(font.glyph_hor_advance(id).unwrap_or(0));
        (units > 0.0 && !builder.0.is_empty()).then(|| Outline {
            path: builder.0,
            units_per_em: units,
            advance,
            ink_top: f32::from(bounds.y_max),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::math_metrics;
    use crate::core::tex::Face;
    use crate::shell::app::{MATH_FONT, TEXT_FONT};
    use crate::shell::recording::{GpuCall, RecordingGpu};
    use proptest::prelude::*;

    const EPS: f32 = 1e-4;

    fn atlas() -> GlyphAtlas {
        match GlyphAtlas::new(TEXT_FONT) {
            Ok(atlas) => atlas,
            Err(err) => panic!("embedded font loads: {err}"),
        }
    }

    fn entry(xmin: f32, ymin: f32, w: u16, h: u16) -> AtlasEntry {
        AtlasEntry {
            page: 0,
            rect: TexelRect {
                x: 100,
                y: 200,
                w,
                h,
            },
            xmin,
            ymin,
            advance: 12.0,
        }
    }

    fn overlaps(a: TexelRect, b: TexelRect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    // ---- AC-2 glyph quads --------------------------------------------------

    #[test]
    fn glyph_quad_sits_on_baseline_after_bearing() {
        // Arrange: bitmap 10×20 texels, 2 right of the pen, bottom 3 below
        // the baseline.
        let e = entry(2.0, -3.0, 10, 20);

        // Act
        let quad = glyph_quad(Vec2::new(50.0, 100.0), &e, 1.0);

        // Assert
        let Some(quad) = quad else {
            panic!("a non-empty bitmap has a quad");
        };
        assert!(quad.min.approx_eq(Vec2::new(52.0, 83.0), EPS), "{quad:?}");
        assert!(quad.max.approx_eq(Vec2::new(62.0, 103.0), EPS), "{quad:?}");
    }

    #[test]
    fn glyph_quad_scales_bitmap_by_scale() {
        // Arrange
        let e = entry(2.0, -3.0, 10, 20);

        // Act
        let quad = glyph_quad(Vec2::new(50.0, 100.0), &e, 0.5);

        // Assert: bearing and size both halve.
        let Some(quad) = quad else {
            panic!("a non-empty bitmap has a quad");
        };
        assert!(quad.min.approx_eq(Vec2::new(51.0, 91.5), EPS), "{quad:?}");
        assert!(quad.max.approx_eq(Vec2::new(56.0, 101.5), EPS), "{quad:?}");
    }

    #[test]
    fn glyph_quad_uvs_cover_entry_texels() {
        // Arrange
        let e = entry(0.0, 0.0, 10, 20);
        let side = f32::from(PAGE_SIDE);

        // Act
        let quad = glyph_quad(Vec2::ZERO, &e, 1.0);

        // Assert
        let Some(quad) = quad else {
            panic!("a non-empty bitmap has a quad");
        };
        assert!(
            quad.uv_min
                .approx_eq(Vec2::new(100.0 / side, 200.0 / side), EPS)
        );
        assert!(
            quad.uv_max
                .approx_eq(Vec2::new(110.0 / side, 220.0 / side), EPS)
        );
    }

    #[test]
    fn glyph_quad_empty_bitmap_is_none() {
        assert!(glyph_quad(Vec2::ZERO, &entry(0.0, 0.0, 0, 0), 1.0).is_none());
        assert!(glyph_quad(Vec2::ZERO, &entry(0.0, 0.0, 5, 0), 1.0).is_none());
    }

    #[test]
    fn glyph_quad_non_finite_is_none() {
        let e = entry(0.0, 0.0, 10, 20);

        assert!(glyph_quad(Vec2::new(f32::NAN, 0.0), &e, 1.0).is_none());
        assert!(glyph_quad(Vec2::ZERO, &e, f32::INFINITY).is_none());
        assert!(glyph_quad(Vec2::ZERO, &e, f32::NAN).is_none());
        assert!(glyph_quad(Vec2::ZERO, &e, 0.0).is_none());
    }

    #[test]
    fn raster_px_scales_by_dpi_and_clamps() {
        assert_eq!(raster_px(20, 1.0), 20);
        assert_eq!(raster_px(20, 1.5), 30);
        assert_eq!(raster_px(20, 1.25), 25);
        assert_eq!(raster_px(12, 1.1), 14, "rounded up, like macroquad");
        assert_eq!(raster_px(256, 4.0), MAX_RASTER_PX);
        assert_eq!(raster_px(20, f32::NAN), 20, "bad DPI counts as 1");
        assert_eq!(raster_px(20, -2.0), 20);
        assert_eq!(raster_px(0, 1.0), 1);
    }

    #[test]
    fn glyph_scale_at_dpi_two_keeps_logical_size() {
        // Arrange: 30 px text from the 32 px raster, at DPI 2.
        let rpx = raster_px(32, 2.0);

        // Act
        let scale = glyph_scale(30.0, rpx);

        // Assert: one em of texels covers 30 logical pixels.
        assert_eq!(rpx, 64);
        assert!(approx_eq(scale * f32::from(rpx), 30.0, EPS));
    }

    // ---- AC-3 packer -------------------------------------------------------

    #[test]
    fn packer_first_rect_is_at_gap() {
        let mut packer = ShelfPacker::new(64);

        let rect = packer.pack(10, 8);

        assert_eq!(
            rect,
            Some(TexelRect {
                x: GAP,
                y: GAP,
                w: 10,
                h: 8
            })
        );
    }

    #[test]
    fn packer_rejects_rect_larger_than_page() {
        let mut packer = ShelfPacker::new(64);

        assert_eq!(packer.pack(64, 4), None);
        assert_eq!(packer.pack(4, 64 - 2 * GAP + 1), None);
        assert!(packer.pack(64 - 2 * GAP, 64 - 2 * GAP).is_some());
    }

    #[test]
    fn packer_full_page_returns_none() {
        // Arrange: 32-texel cells with gaps, 64-texel page: one per page.
        let mut packer = ShelfPacker::new(64);
        assert!(packer.pack(32, 32).is_some());

        // Act
        let next = packer.pack(32, 32);

        // Assert
        assert_eq!(next, None);
        packer.clear();
        assert!(packer.pack(32, 32).is_some(), "clear empties the page");
    }

    proptest! {
        #[test]
        fn packer_never_overlaps_or_leaves_page(
            sizes in prop::collection::vec((0u16..300, 0u16..300), 1..200),
        ) {
            let side = 1024;
            let mut packer = ShelfPacker::new(side);
            let mut placed: Vec<TexelRect> = Vec::new();
            for (w, h) in sizes {
                if let Some(r) = packer.pack(w, h) {
                    prop_assert_eq!((r.w, r.h), (w, h));
                    prop_assert!(r.x >= GAP && r.y >= GAP);
                    prop_assert!(u32::from(r.x) + u32::from(w) + u32::from(GAP) <= u32::from(side));
                    prop_assert!(u32::from(r.y) + u32::from(h) + u32::from(GAP) <= u32::from(side));
                    let grown = |t: TexelRect| TexelRect {
                        x: t.x - GAP / 2, y: t.y - GAP / 2, w: t.w + GAP, h: t.h + GAP,
                    };
                    for other in &placed {
                        prop_assert!(
                            r.w == 0 || r.h == 0 || other.w == 0 || other.h == 0
                                || !overlaps(grown(r), grown(*other)),
                            "{:?} overlaps {:?}", r, other
                        );
                    }
                    placed.push(r);
                }
            }
        }

        #[test]
        fn packer_is_deterministic(
            sizes in prop::collection::vec((0u16..300, 0u16..300), 1..100),
        ) {
            let run = || {
                let mut packer = ShelfPacker::new(1024);
                sizes.iter().map(|&(w, h)| packer.pack(w, h)).collect::<Vec<_>>()
            };
            prop_assert_eq!(run(), run());
        }
    }

    // ---- AC-3 atlas --------------------------------------------------------

    #[test]
    fn atlas_embedded_font_loads() {
        assert!(GlyphAtlas::new(TEXT_FONT).is_ok());
        assert!(GlyphAtlas::new(b"not a font").is_err());
    }

    #[test]
    fn atlas_rasterizes_each_key_once() {
        // Arrange
        let mut atlas = atlas();

        // Act
        let first = atlas.prepare('a', 20);
        let again = atlas.prepare('a', 20);
        let other_size = atlas.prepare('a', 24);

        // Assert
        assert!(first.is_some());
        assert_eq!(first, again);
        assert_eq!(atlas.get('a', 20), first);
        assert_ne!(other_size, first);
        assert_eq!(atlas.take_rasterized(), 2);
        assert_eq!(atlas.take_rasterized(), 0);
        assert_eq!(atlas.get('b', 20), None, "get never rasterizes");
    }

    #[test]
    fn atlas_space_has_no_bitmap() {
        let mut atlas = atlas();

        let space = atlas.prepare(' ', 20);

        let Some(space) = space else {
            panic!("a space has an entry, so it is not looked up again");
        };
        assert_eq!((space.rect.w, space.rect.h), (0, 0));
        assert!(space.advance > 0.0);
    }

    #[test]
    fn atlas_new_page_starts_with_white_block() {
        // Arrange
        let mut atlas = atlas();

        // Act
        atlas.prepare('a', 20);
        let uploads = atlas.take_uploads();

        // Assert: the white block goes up first, opaque white.
        assert_eq!(atlas.page_count(), 1);
        let Some(white) = uploads.first() else {
            panic!("a new page uploads its white block");
        };
        assert_eq!(white.page, 0);
        assert_eq!(
            white.rect,
            TexelRect {
                x: GAP,
                y: GAP,
                w: WHITE_SIDE,
                h: WHITE_SIDE
            }
        );
        assert!(white.rgba.iter().all(|&b| b == 255));
        let centre = f32::from(GAP) + f32::from(WHITE_SIDE) / 2.0;
        let side = f32::from(PAGE_SIDE);
        assert!(approx_eq(WHITE_UV[0], centre / side, EPS));
        assert!(approx_eq(WHITE_UV[1], centre / side, EPS));
    }

    #[test]
    fn atlas_bitmap_matches_fontdue() {
        // Arrange
        let mut atlas = atlas();
        let font = match fontdue::Font::from_bytes(TEXT_FONT, fontdue::FontSettings::default()) {
            Ok(font) => font,
            Err(err) => panic!("font parses: {err}"),
        };
        let (metrics, coverage) = font.rasterize('g', 32.0);

        // Act
        let entry = atlas.prepare('g', 32);
        let uploads = atlas.take_uploads();

        // Assert: same bitmap and metrics as macroquad would draw.
        let Some(entry) = entry else {
            panic!("'g' is in the font");
        };
        assert_eq!(usize::from(entry.rect.w), metrics.width);
        assert_eq!(usize::from(entry.rect.h), metrics.height);
        assert!(approx_eq(entry.xmin, metrics.xmin as f32, EPS));
        assert!(approx_eq(entry.ymin, metrics.ymin as f32, EPS));
        assert!(approx_eq(entry.advance, metrics.advance_width, EPS));
        let Some(glyph) = uploads.iter().find(|u| u.rect == entry.rect) else {
            panic!("the glyph is uploaded");
        };
        let expected: Vec<u8> = coverage.iter().flat_map(|&c| [255, 255, 255, c]).collect();
        assert_eq!(glyph.rgba, expected);
    }

    #[test]
    fn atlas_full_reports_overflow_not_growth() {
        // Arrange: glyphs at the largest raster fill the pages quickly.
        let mut atlas = atlas();

        // Act
        for ch in ('A'..='Z').chain('a'..='z') {
            atlas.prepare(ch, MAX_RASTER_PX);
        }

        // Assert
        assert!(atlas.overflowed());
        assert_eq!(atlas.page_count(), MAX_PAGES);
    }

    #[test]
    fn atlas_clear_resets_entries_and_overflow() {
        // Arrange
        let mut atlas = atlas();
        for ch in ('A'..='Z').chain('a'..='z') {
            atlas.prepare(ch, MAX_RASTER_PX);
        }
        atlas.take_uploads();

        // Act
        atlas.clear();

        // Assert: pages stay, entries go, the white block is reserved again.
        assert!(!atlas.overflowed());
        assert_eq!(atlas.get('A', MAX_RASTER_PX), None);
        assert_eq!(atlas.page_count(), MAX_PAGES);
        let Some(entry) = atlas.prepare('A', 20) else {
            panic!("room again after a clear");
        };
        assert_eq!(entry.page, 0);
        let white = TexelRect {
            x: GAP,
            y: GAP,
            w: WHITE_SIDE,
            h: WHITE_SIDE,
        };
        assert!(!overlaps(entry.rect, white));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(16))]

        #[test]
        fn atlas_entries_stay_inside_their_page(
            keys in prop::collection::vec((0usize..60, 0usize..12), 1..80),
        ) {
            let chars: Vec<char> = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456αβ∑≤"
                .chars()
                .collect();
            let sizes = [12u16, 16, 20, 24, 32, 40, 48, 64, 96, 128, 192, 256];
            let mut atlas = atlas();
            let mut placed: Vec<AtlasEntry> = Vec::new();
            for (c, s) in keys {
                let Some(e) = atlas.prepare(chars[c % chars.len()], sizes[s]) else {
                    continue;
                };
                let r = e.rect;
                prop_assert!((e.page as usize) < atlas.page_count());
                prop_assert!(u32::from(r.x) + u32::from(r.w) <= u32::from(PAGE_SIDE));
                prop_assert!(u32::from(r.y) + u32::from(r.h) <= u32::from(PAGE_SIDE));
                if r.w > 0 && r.h > 0 && !placed.contains(&e) {
                    for other in &placed {
                        prop_assert!(
                            other.page != e.page || other.rect.w == 0 || !overlaps(r, other.rect)
                        );
                    }
                    placed.push(e);
                }
            }
            for upload in atlas.take_uploads() {
                let r = upload.rect;
                prop_assert_eq!(upload.rgba.len(), 4 * usize::from(r.w) * usize::from(r.h));
            }
        }
    }

    // ---- T33 faces ----------------------------------------------------------

    fn math_atlas() -> GlyphAtlas {
        match atlas().with_math(MATH_FONT) {
            Ok(atlas) => atlas,
            Err(err) => panic!("embedded math font loads: {err}"),
        }
    }

    #[test]
    fn atlas_keeps_faces_apart() {
        // Arrange
        let mut atlas = math_atlas();

        // Act
        let text = atlas.prepare_in(Face::Text, 'a', 40);
        let math = atlas.prepare_in(Face::Math, 'a', 40);

        // Assert: two entries with each font's own advance.
        let (Some(text), Some(math)) = (text, math) else {
            panic!("both faces have an 'a'");
        };
        assert_ne!(text.rect, math.rect);
        assert!(approx_eq(text.advance, 0.6 * 40.0, 0.5), "{text:?}");
        let lm = math_metrics::get('a').map_or(0.0, |m| m.advance);
        assert!(approx_eq(math.advance, lm * 40.0, 0.5), "{math:?}");
        assert_eq!(
            atlas.get('a', 40),
            Some(text),
            "the text face is the default"
        );
        assert_eq!(atlas.get_in(Face::Math, 'a', 40), Some(math));
        assert_eq!(atlas.take_rasterized(), 2);
        assert!(atlas.with_math(b"not a font").is_err());
    }

    #[test]
    fn atlas_without_math_font_draws_math_with_the_text_font() {
        // Arrange
        let mut atlas = atlas();

        // Act
        let math = atlas.prepare_in(Face::Math, 'a', 40);

        // Assert
        let Some(math) = math else {
            panic!("the text font stands in");
        };
        assert!(approx_eq(math.advance, 0.6 * 40.0, 0.5), "{math:?}");
    }

    #[test]
    fn math_metrics_match_the_embedded_font() {
        // Arrange
        let font = match fontdue::Font::from_bytes(MATH_FONT, fontdue::FontSettings::default()) {
            Ok(font) => font,
            Err(err) => panic!("math font parses: {err}"),
        };
        let px = 1000.0;
        // fontdue measures flattened curves: up to 0.0032 em off the exact
        // ink box of the table.
        let tol = 0.005;

        for (ch, m) in math_metrics::TABLE {
            // Act
            assert_ne!(font.lookup_glyph_index(*ch), 0, "{ch:?} is in the font");
            let got = font.metrics(*ch, px);

            // Assert
            assert!(approx_eq(got.advance_width / px, m.advance, tol), "{ch:?}");
            if got.width == 0 {
                continue;
            }
            let b = got.bounds;
            assert!(approx_eq(b.xmin / px, m.x_min, tol), "{ch:?} {b:?} {m:?}");
            assert!(approx_eq((b.xmin + b.width) / px, m.x_max, tol), "{ch:?}");
            assert!(approx_eq(b.ymin / px, m.y_min, tol), "{ch:?}");
            assert!(approx_eq((b.ymin + b.height) / px, m.y_max, tol), "{ch:?}");
        }
    }

    // ---- T114 outlines -------------------------------------------------

    fn outlines() -> FontOutlines<'static> {
        FontOutlines::new(TEXT_FONT, MATH_FONT).unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn outline_of_a_letter_is_a_closed_path_in_font_units() {
        let outline = outlines().outline(Face::Text, 'a');

        let Some(outline) = outline else {
            panic!("the text font has an 'a'");
        };
        assert!(outline.path.starts_with('M'), "{}", outline.path);
        assert!(outline.path.contains('Z'), "{}", outline.path);
        assert!(outline.units_per_em > 0.0);
        assert!(approx_eq(outline.advance / outline.units_per_em, 0.6, 1e-3));
        assert!(outline.ink_top > 0.0);
    }

    #[test]
    fn outline_path_is_y_down_so_ink_sits_above_the_baseline() {
        let Some(outline) = outlines().outline(Face::Text, 'l') else {
            panic!("the text font has an 'l'");
        };

        // The tallest ink point has the most negative y.
        let lowest = outline
            .path
            .split(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.'))
            .filter_map(|n| n.parse::<f32>().ok())
            .fold(f32::MAX, f32::min);
        assert!(lowest < 0.0, "{}", outline.path);
    }

    #[test]
    fn outline_of_a_space_or_a_missing_character_is_none() {
        let outlines = outlines();

        assert!(outlines.outline(Face::Text, ' ').is_none());
        assert!(outlines.outline(Face::Text, '\u{10FFFF}').is_none());
    }

    #[test]
    fn outline_of_a_math_character_comes_from_the_math_font() {
        let outlines = outlines();
        let ch = '\u{2211}';
        assert!(math_metrics::get(ch).is_some(), "the subset has a sum sign");

        let math = outlines.outline(Face::Math, ch);

        assert!(math.is_some_and(|o| !o.path.is_empty()));
    }

    #[test]
    fn outline_numbers_are_finite() {
        let outlines = outlines();
        for (ch, _) in math_metrics::TABLE.iter().take(40) {
            if let Some(o) = outlines.outline(Face::Math, *ch) {
                assert!(!o.path.contains("NaN") && !o.path.contains("inf"), "{ch:?}");
                assert!(o.units_per_em.is_finite() && o.advance.is_finite());
            }
        }
    }

    // ---- T158 AC-3 textures over Gpu handles --------------------------------

    fn synced() -> (RecordingGpu, GlyphTextures<RecordingGpu>, GlyphAtlas) {
        let mut gpu = RecordingGpu::new();
        let mut textures = GlyphTextures::<RecordingGpu>::default();
        let mut atlas = atlas();
        atlas.prepare('A', 20);
        assert!(textures.sync(&mut gpu, &mut atlas).is_ok());
        (gpu, textures, atlas)
    }

    #[test]
    fn glyph_textures_sync_creates_one_texture_per_page() {
        // Act
        let (gpu, textures, atlas) = synced();

        // Assert
        let created = gpu
            .calls()
            .iter()
            .filter(|call| matches!(call, GpuCall::CreateTexture { .. }))
            .count();
        assert_eq!(created, atlas.page_count());
        assert!(textures.get(0).is_some());
        assert!(
            textures
                .get(u32::try_from(atlas.page_count()).unwrap_or(u32::MAX))
                .is_none()
        );
    }

    #[test]
    fn glyph_textures_sync_writes_pending_uploads() {
        // Act
        let (gpu, textures, _) = synced();

        // Assert: the glyph was written into the page texture.
        let Some(page) = textures.get(0) else {
            panic!("page 0 exists");
        };
        assert!(
            gpu.calls().iter().any(
                |call| matches!(call, GpuCall::WriteTexture { texture, .. } if texture == page)
            )
        );
    }

    #[test]
    fn font_outlines_new_rejects_garbage() {
        assert!(FontOutlines::new(b"not a font", MATH_FONT).is_err());
        assert!(FontOutlines::new(TEXT_FONT, b"not a font").is_err());
    }
}
