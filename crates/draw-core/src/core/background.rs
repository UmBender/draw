//! Per-page locked background image layer and pure-Rust RFC 4648 base64
//! helpers (T228, ADR-T228-1).

use std::fmt;
use std::sync::Arc;

use crate::core::geom::{Aabb, Vec2};
use crate::core::image::ImageData;

/// Maximum accepted width or height of a background image, in pixels.
pub const MAX_BACKGROUND_SIDE: u32 = 8192;

/// Maximum accepted pixel count (`width * height`) of a background image.
pub const MAX_BACKGROUND_PIXELS: u64 = 16_777_216;

/// Why a background image or its base64 encoding was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundError {
    /// The input bytes are not a valid supported PNG.
    InvalidPng(String),
    /// The PNG declared a zero width or height.
    ZeroSize,
    /// The PNG exceeds [`MAX_BACKGROUND_SIDE`] or [`MAX_BACKGROUND_PIXELS`].
    TooLarge {
        /// Declared width in pixels.
        width: u32,
        /// Declared height in pixels.
        height: u32,
    },
    /// Origin, scale, or derived world bounds are non-finite or non-positive.
    NonFiniteGeometry,
    /// The input string is not valid RFC 4648 base64.
    InvalidBase64(String),
}

impl fmt::Display for BackgroundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPng(msg) => write!(f, "invalid PNG background: {msg}"),
            Self::ZeroSize => write!(f, "background image has zero size"),
            Self::TooLarge { width, height } => write!(
                f,
                "background image {width}x{height} exceeds limit ({MAX_BACKGROUND_SIDE}px side, {MAX_BACKGROUND_PIXELS} pixels)"
            ),
            Self::NonFiniteGeometry => {
                write!(
                    f,
                    "background image has non-finite or non-positive geometry"
                )
            }
            Self::InvalidBase64(msg) => write!(f, "invalid base64 background data: {msg}"),
        }
    }
}

impl std::error::Error for BackgroundError {}

/// The file and the page an image was made from (T252).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageSource {
    /// Name of the source file.
    pub name: String,
    /// Page of the source file, from 1.
    pub page: u32,
}

/// Which pixels an image has: its PNG in memory and the dark paper flag
/// (ADR-T252-1). Equal bytes that were loaded apart have different keys.
#[derive(Debug, Clone)]
pub struct ImageKey {
    png: Arc<[u8]>,
    dark: bool,
}

impl ImageKey {
    /// The key of the image `png`, as dark paper or as it is.
    pub(super) const fn new(png: Arc<[u8]>, dark: bool) -> Self {
        Self { png, dark }
    }
}

impl PartialEq for ImageKey {
    fn eq(&self, other: &Self) -> bool {
        self.dark == other.dark && Arc::ptr_eq(&self.png, &other.png)
    }
}

impl Eq for ImageKey {}

/// The pixels of a [`BackgroundImage`], ready for a texture (T252).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    /// The key of the image.
    pub key: ImageKey,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// 8-bit RGBA pixels in top-down row-major order, with dark paper
    /// applied.
    pub rgba: Vec<u8>,
}

/// The colour of `rgba` on dark paper: lightness inverted, hue and alpha
/// kept.
#[must_use]
pub fn dark_pixel(rgba: [u8; 4]) -> [u8; 4] {
    // The CSS filters `invert(0.9)` and then `hue-rotate(180deg)`.
    let [r, g, b, alpha] = rgba;
    let [r, g, b] = [r, g, b].map(|value| 229.5 - 0.8 * f32::from(value));
    let byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
    [
        byte(-0.574 * r + 1.43 * g + 0.144 * b),
        byte(0.426 * r + 0.43 * g + 0.144 * b),
        byte(0.426 * r + 1.43 * g - 0.856 * b),
        alpha,
    ]
}

/// The pages whose images are kept ready, the most wanted first: `current`,
/// the next and the previous one, of `count` pages.
pub fn nearby_pages(current: usize, count: usize) -> impl Iterator<Item = usize> {
    [
        Some(current),
        current.checked_add(1),
        current.checked_sub(1),
    ]
    .into_iter()
    .flatten()
    .filter(move |&page| page < count)
}

/// A per-page image drawn beneath all shapes (T228, ADR-T228-1).
///
/// It holds the validated PNG bytes and no pixels: [`BackgroundImage::decode`]
/// makes them when they are drawn (ADR-T252-1). The bytes are
/// reference-counted, so cloning a [`crate::core::document::Document`] or an
/// undo transaction is cheap, and [`BackgroundImage::key`] tells the GPU
/// layer which texture is that of the image.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundImage {
    /// Validated PNG, preserved verbatim for canonical `.draw` and SVG
    /// output, with its size (`1..=MAX_BACKGROUND_SIDE` on each side).
    data: ImageData,
    /// Whether the image is shown as dark paper.
    dark: bool,
    /// The file and page the image was made from, if known.
    source: Option<PageSource>,
    /// World-space top-left corner of the image.
    origin: Vec2,
    /// World units per image pixel (strictly positive and finite).
    scale: f32,
    /// Whether the background layer is locked (default `true`).
    locked: bool,
}

impl BackgroundImage {
    /// Decodes a locked background image from `png` at world `origin` and
    /// `scale`.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundError`] if geometry is invalid, dimensions exceed
    /// the limits, or `png` is not a valid supported PNG.
    pub fn from_png(png: Vec<u8>, origin: Vec2, scale: f32) -> Result<Self, BackgroundError> {
        Self::from_png_with_locked(png, origin, scale, true)
    }

    /// Decodes a background image from `png` with an explicit `locked` flag.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundError`] if geometry is invalid, dimensions exceed
    /// the limits, or `png` is not a valid supported PNG.
    pub fn from_png_with_locked(
        png: Vec<u8>,
        origin: Vec2,
        scale: f32,
        locked: bool,
    ) -> Result<Self, BackgroundError> {
        if !valid_place(origin, scale) {
            return Err(BackgroundError::NonFiniteGeometry);
        }
        Self::of_data(ImageData::from_png(png)?, origin, scale, locked)
    }

    /// The background image of a file, checked without decoding it, as
    /// [`ImageData::from_stored`] (ADR-T274-1).
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundError`] if geometry is invalid, dimensions exceed
    /// the limits, or `png` is damaged.
    pub fn from_stored(
        png: Vec<u8>,
        origin: Vec2,
        scale: f32,
        locked: bool,
    ) -> Result<Self, BackgroundError> {
        if !valid_place(origin, scale) {
            return Err(BackgroundError::NonFiniteGeometry);
        }
        Self::of_data(ImageData::from_stored(png)?, origin, scale, locked)
    }

    fn of_data(
        data: ImageData,
        origin: Vec2,
        scale: f32,
        locked: bool,
    ) -> Result<Self, BackgroundError> {
        let max_x = origin.x + (data.width() as f32) * scale;
        let max_y = origin.y + (data.height() as f32) * scale;
        if !(max_x.is_finite()
            && max_y.is_finite()
            && (max_x - origin.x).is_finite()
            && (max_y - origin.y).is_finite())
        {
            return Err(BackgroundError::NonFiniteGeometry);
        }
        Ok(Self {
            data,
            dark: false,
            source: None,
            origin,
            scale,
            locked,
        })
    }

    /// The image itself, which an image shape can share (ADR-T255-1).
    #[must_use]
    pub const fn data(&self) -> &ImageData {
        &self.data
    }

    /// Image width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.data.width()
    }

    /// Image height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.data.height()
    }

    /// World-space top-left corner of the image.
    #[must_use]
    pub const fn origin(&self) -> Vec2 {
        self.origin
    }

    /// World units per image pixel.
    #[must_use]
    pub const fn scale(&self) -> f32 {
        self.scale
    }

    /// Whether the background layer is locked.
    #[must_use]
    pub const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Axis-aligned world bounds covered by the image.
    #[must_use]
    pub fn bounds(&self) -> Aabb {
        let max = Vec2::new(
            self.origin.x + (self.width() as f32) * self.scale,
            self.origin.y + (self.height() as f32) * self.scale,
        );
        Aabb::from_corners(self.origin, max)
    }

    /// Whether `origin`, `scale`, and the resulting world bounds are finite
    /// and `scale` is strictly positive.
    #[must_use]
    pub fn is_finite(&self) -> bool {
        let bounds = self.bounds();
        self.origin.is_finite()
            && self.scale.is_finite()
            && self.scale > 0.0
            && bounds.min.is_finite()
            && bounds.max.is_finite()
            && bounds.width().is_finite()
            && bounds.height().is_finite()
    }

    /// Validated PNG bytes.
    #[must_use]
    pub fn png_bytes(&self) -> &[u8] {
        self.data.png_bytes()
    }

    /// The same image shown as dark paper, or as it is.
    #[must_use]
    pub fn with_dark(self, dark: bool) -> Self {
        Self { dark, ..self }
    }

    /// Whether the image is shown as dark paper.
    #[must_use]
    pub const fn is_dark(&self) -> bool {
        self.dark
    }

    /// The same image made from `source`; a page 0 gives none.
    #[must_use]
    pub fn with_source(self, source: Option<PageSource>) -> Self {
        let source = source.filter(|source| source.page > 0);
        // Such a page was drawn on white paper (ADR-T274-1).
        let data = match source {
            Some(_) => self.data.known_opaque(),
            None => self.data,
        };
        Self {
            data,
            source,
            ..self
        }
    }

    /// The file and page the image was made from, if known.
    #[must_use]
    pub const fn source(&self) -> Option<&PageSource> {
        self.source.as_ref()
    }

    /// The colour of the page while its image is not ready; `None` when the
    /// image has pixels that are not opaque.
    #[must_use]
    pub fn paper(&self) -> Option<[u8; 4]> {
        let white = [255; 4];
        let paper = if self.dark { dark_pixel(white) } else { white };
        self.data.is_opaque().then_some(paper)
    }

    /// Whether the image has a flag or a source, which only the newer file
    /// and snapshot versions hold (ADR-T252-1).
    pub(crate) const fn has_extras(&self) -> bool {
        self.dark || self.source.is_some()
    }

    /// Which pixels the image has.
    #[must_use]
    pub fn key(&self) -> ImageKey {
        self.data.key(self.dark)
    }

    /// The pixels of the image, with dark paper applied.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundError`] if the PNG cannot be decoded, which
    /// [`BackgroundImage::from_png`] has checked.
    pub fn decode(&self) -> Result<DecodedImage, BackgroundError> {
        self.data.decode(self.dark)
    }

    /// Estimated heap bytes held by the PNG and the name of the source.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        let name = self.source.as_ref().map_or(0, |source| source.name.len());
        self.data.png_bytes().len().saturating_add(name)
    }

    /// Test helper to construct a copy with unchecked (e.g. non-finite)
    /// geometry for validation tests.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_geometry_unchecked(&self, origin: Vec2, scale: f32) -> Self {
        Self {
            origin,
            scale,
            ..self.clone()
        }
    }
}

/// Whether an image can be at `origin` with `scale`.
fn valid_place(origin: Vec2, scale: f32) -> bool {
    origin.is_finite() && scale.is_finite() && scale > 0.0
}

/// The CRC-32 tables of PNG for eight bytes at a time.
const CRC_TABLES: [[u32; 256]; 8] = {
    let mut tables = [[0_u32; 256]; 8];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            bit += 1;
        }
        tables[0][byte] = crc;
        byte += 1;
    }
    let mut table = 1;
    while table < 8 {
        let mut byte = 0;
        while byte < 256 {
            let before = tables[table - 1][byte];
            tables[table][byte] = (before >> 8) ^ tables[0][(before & 0xff) as usize];
            byte += 1;
        }
        table += 1;
    }
    tables
};

/// The CRC-32 of `bytes`, as in a chunk of a PNG.
fn crc32(bytes: &[u8]) -> u32 {
    let step =
        |crc: u32, byte: u8| (crc >> 8) ^ CRC_TABLES[0][usize::from(crc.to_le_bytes()[0] ^ byte)];
    let (chunks, rest) = bytes.as_chunks::<8>();
    let crc = chunks.iter().fold(u32::MAX, |crc, chunk| {
        let mixed = u64::from_le_bytes(*chunk) ^ u64::from(crc);
        let bytes = mixed.to_le_bytes();
        bytes
            .iter()
            .zip(CRC_TABLES.iter().rev())
            .fold(0, |sum, (&byte, table)| sum ^ table[usize::from(byte)])
    });
    !rest.iter().fold(crc, |crc, &byte| step(crc, byte))
}

/// Checks the header and the sum of every chunk of `png` without decoding
/// it: its width, its height and whether it has no transparency.
pub(super) fn check_png(png: &[u8]) -> Result<(u32, u32, bool), BackgroundError> {
    let bad = |what: &str| BackgroundError::InvalidPng(what.to_owned());
    let mut rest = png
        .strip_prefix(b"\x89PNG\r\n\x1a\n")
        .ok_or_else(|| bad("no signature"))?;
    let mut head = None;
    let (mut has_data, mut has_holes) = (false, false);
    loop {
        let (length, after) = rest
            .split_first_chunk::<4>()
            .ok_or_else(|| bad("cut short"))?;
        let length = u32::from_be_bytes(*length) as usize;
        let (body, after) = length
            .checked_add(4)
            .and_then(|end| after.split_at_checked(end))
            .ok_or_else(|| bad("cut short"))?;
        let (sum, after) = after
            .split_first_chunk::<4>()
            .ok_or_else(|| bad("cut short"))?;
        if crc32(body) != u32::from_be_bytes(*sum) {
            return Err(bad("a wrong checksum"));
        }
        rest = after;
        let (kind, data) = body
            .split_first_chunk::<4>()
            .ok_or_else(|| bad("cut short"))?;
        match (kind, head) {
            (b"IHDR", None) => head = Some(check_header(data)?),
            (b"IHDR", Some(_)) | (_, None) => return Err(bad("a misplaced header")),
            (b"IDAT", _) => has_data = true,
            (b"tRNS", _) => has_holes = true,
            (b"IEND", Some((width, height, opaque))) => {
                return if has_data {
                    Ok((width, height, opaque && !has_holes))
                } else {
                    Err(bad("no image data"))
                };
            }
            _ => {}
        }
    }
}

/// Reads the header of a PNG: its width, its height and whether its kind has
/// no alpha channel.
fn check_header(data: &[u8]) -> Result<(u32, u32, bool), BackgroundError> {
    let bad = || BackgroundError::InvalidPng("an unknown header".to_owned());
    let &[
        w0,
        w1,
        w2,
        w3,
        h0,
        h1,
        h2,
        h3,
        depth,
        color,
        0,
        0,
        interlace,
    ] = data
    else {
        return Err(bad());
    };
    let known = match color {
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        3 => matches!(depth, 1 | 2 | 4 | 8),
        2 | 4 | 6 => matches!(depth, 8 | 16),
        _ => false,
    };
    if !known || interlace > 1 {
        return Err(bad());
    }
    let width = u32::from_be_bytes([w0, w1, w2, w3]);
    let height = u32::from_be_bytes([h0, h1, h2, h3]);
    check_size(width, height)?;
    Ok((width, height, matches!(color, 0 | 2 | 3)))
}

/// Whether an image of this size is within the limits.
fn check_size(width: u32, height: u32) -> Result<(), BackgroundError> {
    if width == 0 || height == 0 {
        return Err(BackgroundError::ZeroSize);
    }
    if width > MAX_BACKGROUND_SIDE
        || height > MAX_BACKGROUND_SIDE
        || u64::from(width).saturating_mul(u64::from(height)) > MAX_BACKGROUND_PIXELS
    {
        return Err(BackgroundError::TooLarge { width, height });
    }
    Ok(())
}

/// Whether every pixel of `rgba` is opaque.
pub(super) fn is_opaque(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255)
}

/// Decodes `png` within the limits: its width, height and RGBA8 pixels.
pub(super) fn decode_png(png: &[u8]) -> Result<(u32, u32, Vec<u8>), BackgroundError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_limits(png::Limits {
        bytes: 128 * 1024 * 1024,
    });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|err| BackgroundError::InvalidPng(err.to_string()))?;
    let info = reader.info();
    let width = info.width;
    let height = info.height;
    check_size(width, height)?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|err| BackgroundError::InvalidPng(err.to_string()))?;
    if frame.bit_depth != png::BitDepth::Eight {
        return Err(BackgroundError::InvalidPng(format!(
            "unsupported bit depth {:?}",
            frame.bit_depth
        )));
    }
    let rgba = expand_to_rgba(&buf[..frame.buffer_size()], frame.color_type, width, height)?;
    Ok((width, height, rgba))
}

/// Expands a decoded 8-bit PNG frame into tightly packed RGBA8 pixels.
fn expand_to_rgba(
    raw: &[u8],
    color_type: png::ColorType,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, BackgroundError> {
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or(BackgroundError::TooLarge { width, height })?;
    let rgba_len = pixel_count
        .checked_mul(4)
        .ok_or(BackgroundError::TooLarge { width, height })?;
    match color_type {
        png::ColorType::Rgba => {
            if raw.len() != rgba_len {
                return Err(BackgroundError::InvalidPng(
                    "unexpected RGBA buffer length".to_owned(),
                ));
            }
            Ok(raw.to_vec())
        }
        png::ColorType::Rgb => {
            if raw.len() != pixel_count * 3 {
                return Err(BackgroundError::InvalidPng(
                    "unexpected RGB buffer length".to_owned(),
                ));
            }
            let mut out = Vec::with_capacity(rgba_len);
            for &[r, g, b] in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            Ok(out)
        }
        png::ColorType::Grayscale => {
            if raw.len() != pixel_count {
                return Err(BackgroundError::InvalidPng(
                    "unexpected grayscale buffer length".to_owned(),
                ));
            }
            let mut out = Vec::with_capacity(rgba_len);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            Ok(out)
        }
        png::ColorType::GrayscaleAlpha => {
            if raw.len() != pixel_count * 2 {
                return Err(BackgroundError::InvalidPng(
                    "unexpected grayscale-alpha buffer length".to_owned(),
                ));
            }
            let mut out = Vec::with_capacity(rgba_len);
            for &[g, a] in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            Ok(out)
        }
        png::ColorType::Indexed => Err(BackgroundError::InvalidPng(
            "unexpanded indexed PNG".to_owned(),
        )),
    }
}

/// Standard RFC 4648 base64 alphabet.
const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Decodes one non-padding RFC 4648 base64 ASCII byte into `0..64`.
const fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Encodes `bytes` as standard RFC 4648 base64 (`A-Za-z0-9+/=`, no line
/// breaks).
#[must_use]
pub fn encode_base64(bytes: &[u8]) -> String {
    let digit = |n: u32| BASE64_TABLE[(n & 0x3f) as usize];
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    let (chunks, remainder) = bytes.as_chunks::<3>();
    for &[b0, b1, b2] in chunks {
        let n = u32::from_be_bytes([0, b0, b1, b2]);
        out.extend_from_slice(&[digit(n >> 18), digit(n >> 12), digit(n >> 6), digit(n)]);
    }
    match *remainder {
        [b0] => {
            let n = u32::from_be_bytes([0, b0, 0, 0]);
            out.extend_from_slice(&[digit(n >> 18), digit(n >> 12), b'=', b'=']);
        }
        [b0, b1] => {
            let n = u32::from_be_bytes([0, b0, b1, 0]);
            out.extend_from_slice(&[digit(n >> 18), digit(n >> 12), digit(n >> 6), b'=']);
        }
        _ => {}
    }
    // Only ASCII was written.
    String::from_utf8(out).unwrap_or_default()
}

/// The value of each base64 byte, and `0xff` for any other.
const BASE64_VALUES: [u8; 256] = {
    let mut values = [0xff; 256];
    let mut value = 0;
    while value < 64 {
        values[BASE64_TABLE[value] as usize] = value as u8;
        value += 1;
    }
    values
};

/// The bytes of `chunks` with no padding, `None` when a character is not
/// base64.
fn decode_whole_chunks(chunks: &[[u8; 4]]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((chunks.len() + 1) * 3);
    let mut seen = 0;
    for chunk in chunks {
        let [v0, v1, v2, v3] = chunk.map(|byte| BASE64_VALUES[usize::from(byte)]);
        seen |= v0 | v1 | v2 | v3;
        out.extend_from_slice(&[(v0 << 2) | (v1 >> 4), (v1 << 4) | (v2 >> 2), (v2 << 6) | v3]);
    }
    (seen < 64).then_some(out)
}

/// Decodes standard RFC 4648 base64 (`A-Za-z0-9+/=`, strict padding, no
/// whitespace).
///
/// # Errors
///
/// Returns [`BackgroundError::InvalidBase64`] on bad length, invalid
/// characters, misplaced padding, or non-zero trailing pad bits.
pub fn decode_base64(input: &str) -> Result<Vec<u8>, BackgroundError> {
    // All but the last chunk at once; what is wrong is found chunk by chunk.
    if let (chunks, []) = input.as_bytes().as_chunks::<4>()
        && let Some((last, whole)) = chunks.split_last()
        && let Some(mut out) = decode_whole_chunks(whole)
        && let Ok(tail) = std::str::from_utf8(last)
        && let Ok(tail) = decode_base64_slowly(tail)
    {
        out.extend_from_slice(&tail);
        return Ok(out);
    }
    decode_base64_slowly(input)
}

/// [`decode_base64`], naming the character that is wrong.
fn decode_base64_slowly(input: &str) -> Result<Vec<u8>, BackgroundError> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(BackgroundError::InvalidBase64(
            "length must be a multiple of 4".to_owned(),
        ));
    }
    let chunk_count = bytes.len() / 4;
    let mut out = Vec::with_capacity(chunk_count * 3);
    for (idx, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let is_last = idx + 1 == chunk_count;
        let v0 = base64_value(chunk[0]).ok_or_else(|| {
            BackgroundError::InvalidBase64(format!("invalid character at offset {}", idx * 4))
        })?;
        let v1 = base64_value(chunk[1]).ok_or_else(|| {
            BackgroundError::InvalidBase64(format!("invalid character at offset {}", idx * 4 + 1))
        })?;
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' {
                return Err(BackgroundError::InvalidBase64(
                    "invalid base64 padding".to_owned(),
                ));
            }
            if v1 & 0x0f != 0 {
                return Err(BackgroundError::InvalidBase64(
                    "non-zero trailing pad bits".to_owned(),
                ));
            }
            out.push((v0 << 2) | (v1 >> 4));
        } else if chunk[3] == b'=' {
            if !is_last {
                return Err(BackgroundError::InvalidBase64(
                    "padding before end of base64 stream".to_owned(),
                ));
            }
            let v2 = base64_value(chunk[2]).ok_or_else(|| {
                BackgroundError::InvalidBase64(format!(
                    "invalid character at offset {}",
                    idx * 4 + 2
                ))
            })?;
            if v2 & 0x03 != 0 {
                return Err(BackgroundError::InvalidBase64(
                    "non-zero trailing pad bits".to_owned(),
                ));
            }
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
        } else {
            let v2 = base64_value(chunk[2]).ok_or_else(|| {
                BackgroundError::InvalidBase64(format!(
                    "invalid character at offset {}",
                    idx * 4 + 2
                ))
            })?;
            let v3 = base64_value(chunk[3]).ok_or_else(|| {
                BackgroundError::InvalidBase64(format!(
                    "invalid character at offset {}",
                    idx * 4 + 3
                ))
            })?;
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
            out.push((v2 << 6) | v3);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::{Aabb, Vec2, approx_eq};

    const EPS: f32 = 1e-4;

    fn encode_png(width: u32, height: u32, color: png::ColorType, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(color);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .unwrap_or_else(|err| panic!("png header: {err}"));
            writer
                .write_image_data(pixels)
                .unwrap_or_else(|err| panic!("png data: {err}"));
            writer
                .finish()
                .unwrap_or_else(|err| panic!("png finish: {err}"));
        }
        out
    }

    fn slow_crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    fn png_chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::with_capacity(12 + data.len());
        let len = u32::try_from(data.len()).unwrap_or_else(|err| panic!("{err}"));
        chunk.extend_from_slice(&len.to_be_bytes());
        chunk.extend_from_slice(&kind);
        chunk.extend_from_slice(data);
        let crc = slow_crc32(&chunk[4..]);
        assert_eq!(crc, crc32(&chunk[4..]));
        chunk.extend_from_slice(&crc.to_be_bytes());
        chunk
    }

    fn synthetic_header_png(width: u32, height: u32) -> Vec<u8> {
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        png.extend_from_slice(&png_chunk(*b"IHDR", &ihdr));
        png.extend_from_slice(&png_chunk(*b"IDAT", &[]));
        png.extend_from_slice(&png_chunk(*b"IEND", &[]));
        png
    }

    #[test]
    fn background_from_png_decodes_rgba_rgb_and_grayscale() {
        // Arrange: RGBA8 2x2
        let rgba_pixels = [
            255, 0, 0, 255, 0, 255, 0, 128, // row 0
            0, 0, 255, 64, 10, 20, 30, 0, // row 1
        ];
        let rgba_png = encode_png(2, 2, png::ColorType::Rgba, &rgba_pixels);

        // Act
        let rgba_bg = BackgroundImage::from_png(rgba_png.clone(), Vec2::new(5.0, -3.0), 2.0)
            .unwrap_or_else(|err| panic!("rgba decode: {err}"));

        // Assert
        assert_eq!(rgba_bg.width(), 2);
        assert_eq!(rgba_bg.height(), 2);
        assert_eq!(decoded(&rgba_bg).rgba, rgba_pixels);
        assert_eq!(rgba_bg.png_bytes(), rgba_png.as_slice());
        assert!(rgba_bg.origin().approx_eq(Vec2::new(5.0, -3.0), EPS));
        assert!(approx_eq(rgba_bg.scale(), 2.0, EPS));
        assert!(rgba_bg.is_locked());
        assert!(rgba_bg.is_finite());
        assert_eq!(rgba_bg.heap_bytes(), rgba_png.len());
        assert_eq!(rgba_bg.key(), rgba_bg.clone().key());

        // Arrange / Act: RGB8 2x1
        let three_channel_png = encode_png(2, 1, png::ColorType::Rgb, &[12, 34, 56, 78, 90, 112]);
        let three_channel_bg =
            BackgroundImage::from_png_with_locked(three_channel_png, Vec2::ZERO, 1.0, false)
                .unwrap_or_else(|err| panic!("rgb decode: {err}"));
        assert_eq!(three_channel_bg.width(), 2);
        assert_eq!(three_channel_bg.height(), 1);
        assert_eq!(
            decoded(&three_channel_bg).rgba,
            [12, 34, 56, 255, 78, 90, 112, 255]
        );
        assert!(!three_channel_bg.is_locked());

        // Arrange / Act: Grayscale8 2x1
        let gray_png = encode_png(2, 1, png::ColorType::Grayscale, &[40, 200]);
        let gray_bg = BackgroundImage::from_png(gray_png, Vec2::ZERO, 1.0)
            .unwrap_or_else(|err| panic!("gray decode: {err}"));
        assert_eq!(gray_bg.width(), 2);
        assert_eq!(gray_bg.height(), 1);
        assert_eq!(
            decoded(&gray_bg).rgba,
            [40, 40, 40, 255, 200, 200, 200, 255]
        );
    }

    #[test]
    fn background_from_png_rejects_corrupt_or_empty_bytes() {
        // Empty and non-PNG bytes
        assert!(matches!(
            BackgroundImage::from_png(Vec::new(), Vec2::ZERO, 1.0),
            Err(BackgroundError::InvalidPng(_))
        ));
        assert!(matches!(
            BackgroundImage::from_png(b"not a png at all".to_vec(), Vec2::ZERO, 1.0),
            Err(BackgroundError::InvalidPng(_))
        ));

        // Truncated valid PNG
        let valid = encode_png(2, 2, png::ColorType::Rgba, &[255; 16]);
        assert!(matches!(
            BackgroundImage::from_png(valid[..valid.len() / 2].to_vec(), Vec2::ZERO, 1.0),
            Err(BackgroundError::InvalidPng(_))
        ));

        // Oversized side (> MAX_BACKGROUND_SIDE) and pixel count (> MAX_BACKGROUND_PIXELS)
        let too_wide = synthetic_header_png(MAX_BACKGROUND_SIDE + 1, 1);
        assert_eq!(
            BackgroundImage::from_png(too_wide, Vec2::ZERO, 1.0),
            Err(BackgroundError::TooLarge {
                width: MAX_BACKGROUND_SIDE + 1,
                height: 1,
            })
        );
        let too_many_pixels = synthetic_header_png(4097, 4097);
        assert_eq!(
            BackgroundImage::from_png(too_many_pixels, Vec2::ZERO, 1.0),
            Err(BackgroundError::TooLarge {
                width: 4097,
                height: 4097,
            })
        );
        assert_eq!(MAX_BACKGROUND_SIDE, 8192);
        assert_eq!(MAX_BACKGROUND_PIXELS, 16_777_216);

        // Zero-sized header is rejected cleanly
        let zero = synthetic_header_png(0, 4);
        assert!(matches!(
            BackgroundImage::from_png(zero, Vec2::ZERO, 1.0),
            Err(BackgroundError::ZeroSize | BackgroundError::InvalidPng(_))
        ));
    }

    /// A PNG with noise in it, and where its image data starts and ends.
    fn noisy_png() -> (Vec<u8>, std::ops::Range<usize>) {
        let pixels: Vec<u8> = (0u32..32 * 32 * 4)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let png = encode_png(32, 32, png::ColorType::Rgba, &pixels);
        let Some(kind) = png.windows(4).position(|kind| kind == b"IDAT") else {
            panic!("a PNG has image data");
        };
        let len = u32::from_be_bytes([png[kind - 4], png[kind - 3], png[kind - 2], png[kind - 1]]);
        let start = kind + 4;
        (png, start..start + len as usize)
    }

    #[test]
    fn damaged_image_is_refused_at_load() {
        // Arrange: the same image with its data cut short, and with one byte
        // of the data changed.
        let (whole, data) = noisy_png();
        let cut = whole[..data.start + data.len() / 2].to_vec();
        let mut changed = whole.clone();
        changed[data.start + data.len() / 2] ^= 0x55;

        for (what, png) in [("cut", cut), ("changed", changed)] {
            // Act
            let image = BackgroundImage::from_png(png.clone(), Vec2::ZERO, 1.0);
            let text = format!(
                "draw-file 1\n[pages]\ncurrent 0\ncount 1\n[page]\nindex 0\ncamera 0.0 0.0 1.0\n\
                 number 1\n[document]\nnext-id 0\nbackground 0.0 0.0 1.0 1 {}\n",
                encode_base64(&png)
            );
            let file = crate::core::file::DocFile::parse(&text);

            // Assert
            assert!(
                matches!(image, Err(BackgroundError::InvalidPng(_))),
                "{what}: {image:?}"
            );
            let Err(err) = file else {
                panic!("{what}: the file must be refused");
            };
            assert_eq!(err.line, 11, "{what}: {err:?}");
            assert!(err.to_string().contains("PNG"), "{what}: {err}");
        }
        assert!(BackgroundImage::from_png(whole, Vec2::ZERO, 1.0).is_ok());
    }

    // ---- T252 images near the current page, dark paper -----------------------

    /// A 2 × 1 image with these two pixels.
    fn two_pixels(first: [u8; 4], second: [u8; 4]) -> BackgroundImage {
        let png = encode_png(2, 1, png::ColorType::Rgba, &[first, second].concat());
        BackgroundImage::from_png(png, Vec2::ZERO, 1.0).unwrap_or_else(|err| panic!("{err}"))
    }

    fn decoded(image: &BackgroundImage) -> DecodedImage {
        image.decode().unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn nearby_pages_stop_at_the_ends() {
        for (current, count, pages) in [
            (0, 1, vec![0]),
            (0, 2, vec![0, 1]),
            (1, 2, vec![1, 0]),
            (0, 40, vec![0, 1]),
            (20, 40, vec![20, 21, 19]),
            (39, 40, vec![39, 38]),
        ] {
            let found: Vec<usize> = nearby_pages(current, count).collect();
            assert_eq!(found, pages, "page {current} of {count}");
        }
    }

    #[test]
    fn background_holds_no_pixels() {
        // Arrange: many pixels in a small PNG.
        let png = encode_png(300, 200, png::ColorType::Rgba, &vec![255; 300 * 200 * 4]);
        let size = png.len();
        assert!(size < 300 * 200);

        // Act
        let image =
            BackgroundImage::from_png(png, Vec2::ZERO, 1.0).unwrap_or_else(|err| panic!("{err}"));

        // Assert
        assert_eq!(image.heap_bytes(), size);
        assert_eq!(image.clone().with_dark(true).heap_bytes(), size);
        let named = image.with_source(Some(PageSource {
            name: "list.pdf".to_owned(),
            page: 3,
        }));
        assert_eq!(named.heap_bytes(), size + "list.pdf".len());
    }

    #[test]
    fn page_source_needs_a_page_from_one() {
        let image = two_pixels([255; 4], [255; 4]);
        assert_eq!(image.source(), None);
        for (page, kept) in [(0, false), (1, true), (u32::MAX, true)] {
            let source = PageSource {
                name: "a.pdf".to_owned(),
                page,
            };
            let image = image.clone().with_source(Some(source.clone()));
            assert_eq!(image.source(), kept.then_some(&source), "{page}");
            assert_eq!(image.with_source(None).source(), None);
        }
    }

    #[test]
    fn dark_paper_keeps_the_original_bytes() {
        // Arrange
        let light = two_pixels([255, 255, 255, 255], [139, 0, 0, 90]);
        assert!(!light.is_dark());

        // Act
        let dark = light.clone().with_dark(true);
        let back = dark.clone().with_dark(false);

        // Assert: the same bytes, other pixels.
        assert!(dark.is_dark());
        assert_eq!(dark.png_bytes(), light.png_bytes());
        assert_ne!(dark, light);
        assert_ne!(dark.key(), light.key());
        let (before, after) = (decoded(&light), decoded(&dark));
        assert_eq!(before.rgba, [255, 255, 255, 255, 139, 0, 0, 90]);
        assert_eq!(
            after.rgba,
            [dark_pixel([255; 4]), dark_pixel([139, 0, 0, 90])].concat()
        );
        assert_eq!((after.width, after.height), (2, 1));
        assert_eq!((&before.key, &after.key), (&light.key(), &dark.key()));

        // Assert: switching back gives the first image.
        assert_eq!(back, light);
        assert_eq!(back.key(), light.key());
        assert_eq!(decoded(&back), before);
    }

    #[test]
    fn image_key_is_that_of_the_png_in_memory() {
        let image = two_pixels([1; 4], [2; 4]);
        assert_eq!(image.key(), image.clone().key());
        // Where it is and where it came from do not change the pixels.
        let named = image.clone().with_source(Some(PageSource {
            name: "a.pdf".to_owned(),
            page: 1,
        }));
        assert_eq!(named.key(), image.key());
        // Equal bytes loaded apart are two images.
        assert_ne!(two_pixels([1; 4], [2; 4]).key(), image.key());
    }

    #[test]
    fn dark_pixel_inverts_lightness_and_keeps_hue() {
        let near = |got: u8, wanted: u8| got.abs_diff(wanted) <= 1;

        // White and black, with their alpha.
        for (from, to) in [(255, 26), (0, 230), (128, 127)] {
            for alpha in [0, 77, 255] {
                let [r, g, b, a] = dark_pixel([from, from, from, alpha]);
                assert!(near(r, to) && near(g, to) && near(b, to), "{from}: {r}");
                assert_eq!(a, alpha);
            }
        }

        // Greys stay grey, and a lighter one gets darker.
        let mut last = u8::MAX;
        for grey in 0..=255 {
            let [r, g, b, _] = dark_pixel([grey, grey, grey, 255]);
            assert!(near(r, g) && near(g, b) && near(r, b), "{grey}");
            assert!(r <= last, "{grey}");
            last = r;
        }

        // Dark colours keep their hue and get light.
        let [r, g, b, _] = dark_pixel([139, 0, 0, 255]);
        assert!(r > g && r > b && near(g, b), "red: {r} {g} {b}");
        assert!(r > 200, "red: {r}");
        let [r, g, b, _] = dark_pixel([0, 0, 139, 255]);
        assert!(b > r && b > g && near(r, g), "blue: {r} {g} {b}");
        let [r, g, b, _] = dark_pixel([0, 100, 0, 255]);
        assert!(g > r && g > b && near(r, b), "green: {r} {g} {b}");
    }

    #[test]
    fn paper_colour_follows_the_flag() {
        let white = two_pixels([255; 4], [0, 0, 0, 255]);
        assert_eq!(white.paper(), Some([255; 4]));
        assert_eq!(white.with_dark(true).paper(), Some(dark_pixel([255; 4])));

        // One pixel that is not opaque: there may be no paper at all.
        let clear = two_pixels([255; 4], [255, 255, 255, 254]);
        assert_eq!(clear.paper(), None);
        assert_eq!(clear.clone().with_dark(true).paper(), None);

        // T274: a page of a PDF was drawn on white paper.
        let source = PageSource {
            name: "Lista.pdf".to_owned(),
            page: 1,
        };
        assert_eq!(clear.with_source(Some(source)).paper(), Some([255; 4]));

        // A PNG with no alpha is opaque.
        let grey = encode_png(2, 1, png::ColorType::Grayscale, &[40, 200]);
        let grey =
            BackgroundImage::from_png(grey, Vec2::ZERO, 1.0).unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(grey.paper(), Some([255; 4]));
    }

    #[test]
    fn background_from_png_rejects_non_finite_or_non_positive_geometry() {
        let png = encode_png(2, 2, png::ColorType::Rgba, &[255; 16]);
        let bad_cases = [
            (Vec2::new(f32::NAN, 0.0), 1.0),
            (Vec2::new(0.0, f32::INFINITY), 1.0),
            (Vec2::new(f32::NEG_INFINITY, 0.0), 1.0),
            (Vec2::ZERO, 0.0),
            (Vec2::ZERO, -1.0),
            (Vec2::ZERO, f32::NAN),
            (Vec2::ZERO, f32::INFINITY),
            (Vec2::new(f32::MAX, 0.0), f32::MAX),
        ];

        for (origin, scale) in bad_cases {
            assert_eq!(
                BackgroundImage::from_png(png.clone(), origin, scale),
                Err(BackgroundError::NonFiniteGeometry),
                "origin={origin:?}, scale={scale}"
            );
        }
    }

    #[test]
    fn background_bounds_match_origin_and_scaled_dimensions() {
        // Arrange
        let png = encode_png(4, 3, png::ColorType::Rgba, &[255; 4 * 3 * 4]);
        let bg = BackgroundImage::from_png(png, Vec2::new(10.0, -5.0), 2.5)
            .unwrap_or_else(|err| panic!("decode: {err}"));

        // Act
        let bounds = bg.bounds();

        // Assert
        let expected = Aabb::from_corners(Vec2::new(10.0, -5.0), Vec2::new(20.0, 2.5));
        assert!(bounds.min.approx_eq(expected.min, EPS), "{bounds:?}");
        assert!(bounds.max.approx_eq(expected.max, EPS), "{bounds:?}");
    }

    #[test]
    fn base64_round_trip_and_fuzz_bytes() {
        // RFC 4648 section 10 test vectors
        let vectors: [(&[u8], &str); 7] = [
            (b"", ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ];
        for (raw, encoded) in vectors {
            assert_eq!(encode_base64(raw), encoded);
            assert_eq!(decode_base64(encoded), Ok(raw.to_vec()));
        }

        // All 256 byte values
        let all_bytes: Vec<u8> = (0u8..=255).collect();
        let all_encoded = encode_base64(&all_bytes);
        assert_eq!(decode_base64(&all_encoded), Ok(all_bytes));

        // Sweep every length 0..=128 with varied bit patterns
        for len in 0usize..=128 {
            let input: Vec<u8> = (0..len)
                .map(|i| ((i * 37 + len * 13) & 0xff) as u8)
                .collect();
            let encoded = encode_base64(&input);
            assert_eq!(encoded.len() % 4, 0);
            assert_eq!(decode_base64(&encoded), Ok(input));
        }
    }

    #[test]
    fn base64_decode_rejects_bad_length_chars_and_padding() {
        let bad_inputs = [
            "A", "AB", "ABC", "AAAAA", "Zm9!", "Zm 9", "Zm9\n", "Zm-9", "Zm_9", "====", "A===",
            "Zm=8", "Zg=a", "Zg= ", "Zg==Zg==",
        ];
        for input in bad_inputs {
            assert!(
                matches!(decode_base64(input), Err(BackgroundError::InvalidBase64(_))),
                "expected InvalidBase64 for {input:?}"
            );
        }
    }
}
