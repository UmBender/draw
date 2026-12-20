//! Per-page locked background image layer and pure-Rust RFC 4648 base64
//! helpers (T228, ADR-T228-1).

use std::fmt;
use std::sync::Arc;

use crate::core::geom::{Aabb, Vec2};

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
                write!(f, "background image has non-finite or non-positive geometry")
            }
            Self::InvalidBase64(msg) => write!(f, "invalid base64 background data: {msg}"),
        }
    }
}

impl std::error::Error for BackgroundError {}

/// A per-page image drawn beneath all shapes (T228, ADR-T228-1).
///
/// Both the original validated PNG bytes and the decoded RGBA8 pixels are
/// reference-counted so cloning a [`crate::core::document::Document`] or an
/// undo transaction is O(1) and the GPU layer can cache textures by
/// [`Arc::ptr_eq`].
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundImage {
    /// Validated PNG bytes, preserved verbatim for canonical `.draw` and SVG
    /// output.
    png: Arc<[u8]>,
    /// Decoded 8-bit RGBA pixels in top-down row-major order
    /// (`width * height * 4` bytes).
    rgba: Arc<[u8]>,
    /// Image width in pixels (`1..=MAX_BACKGROUND_SIDE`).
    width: u32,
    /// Image height in pixels (`1..=MAX_BACKGROUND_SIDE`).
    height: u32,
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
        _png: Vec<u8>,
        _origin: Vec2,
        _scale: f32,
        _locked: bool,
    ) -> Result<Self, BackgroundError> {
        todo!("T228: BackgroundImage::from_png_with_locked")
    }

    /// Image width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Image height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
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
        todo!("T228: BackgroundImage::bounds")
    }

    /// Whether `origin`, `scale`, and the resulting world bounds are finite
    /// and `scale` is strictly positive.
    #[must_use]
    pub fn is_finite(&self) -> bool {
        todo!("T228: BackgroundImage::is_finite")
    }

    /// Validated PNG bytes.
    #[must_use]
    pub fn png_bytes(&self) -> &[u8] {
        &self.png
    }

    /// Decoded 8-bit RGBA pixels in top-down row-major order.
    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Shared handle to the decoded RGBA pixels for `Arc::ptr_eq` texture
    /// cache keys.
    #[must_use]
    pub fn rgba_arc(&self) -> Arc<[u8]> {
        Arc::clone(&self.rgba)
    }

    /// Estimated heap bytes held by the PNG and RGBA buffers.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.png.len().saturating_add(self.rgba.len())
    }

    /// Test helper to construct a copy with unchecked (e.g. non-finite)
    /// geometry for validation tests.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_geometry_unchecked(&self, origin: Vec2, scale: f32) -> Self {
        Self {
            png: Arc::clone(&self.png),
            rgba: Arc::clone(&self.rgba),
            width: self.width,
            height: self.height,
            origin,
            scale,
            locked: self.locked,
        }
    }
}

/// Encodes `bytes` as standard RFC 4648 base64 (`A-Za-z0-9+/=`, no line
/// breaks).
#[must_use]
pub fn encode_base64(_bytes: &[u8]) -> String {
    todo!("T228: encode_base64")
}

/// Decodes standard RFC 4648 base64 (`A-Za-z0-9+/=`, strict padding, no
/// whitespace).
///
/// # Errors
///
/// Returns [`BackgroundError::InvalidBase64`] on bad length, invalid
/// characters, misplaced padding, or non-zero trailing pad bits.
pub fn decode_base64(_input: &str) -> Result<Vec<u8>, BackgroundError> {
    todo!("T228: decode_base64")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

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

    fn crc32(bytes: &[u8]) -> u32 {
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
        let crc = crc32(&chunk[4..]);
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
        assert_eq!(rgba_bg.rgba(), &rgba_pixels);
        assert_eq!(rgba_bg.png_bytes(), rgba_png.as_slice());
        assert!(rgba_bg.origin().approx_eq(Vec2::new(5.0, -3.0), EPS));
        assert!(approx_eq(rgba_bg.scale(), 2.0, EPS));
        assert!(rgba_bg.is_locked());
        assert!(rgba_bg.is_finite());
        assert!(rgba_bg.heap_bytes() >= rgba_png.len() + rgba_pixels.len());
        assert!(Arc::ptr_eq(
            &rgba_bg.rgba_arc(),
            &rgba_bg.clone().rgba_arc()
        ));

        // Arrange / Act: RGB8 2x1
        let rgb_png = encode_png(2, 1, png::ColorType::Rgb, &[12, 34, 56, 78, 90, 112]);
        let rgb_bg = BackgroundImage::from_png_with_locked(rgb_png, Vec2::ZERO, 1.0, false)
            .unwrap_or_else(|err| panic!("rgb decode: {err}"));
        assert_eq!(rgb_bg.width(), 2);
        assert_eq!(rgb_bg.height(), 1);
        assert_eq!(rgb_bg.rgba(), &[12, 34, 56, 255, 78, 90, 112, 255]);
        assert!(!rgb_bg.is_locked());

        // Arrange / Act: Grayscale8 2x1
        let gray_png = encode_png(2, 1, png::ColorType::Grayscale, &[40, 200]);
        let gray_bg = BackgroundImage::from_png(gray_png, Vec2::ZERO, 1.0)
            .unwrap_or_else(|err| panic!("gray decode: {err}"));
        assert_eq!(gray_bg.width(), 2);
        assert_eq!(gray_bg.height(), 1);
        assert_eq!(gray_bg.rgba(), &[40, 40, 40, 255, 200, 200, 200, 255]);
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
