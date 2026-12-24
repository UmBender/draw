//! Images that are shapes of a page: shared data and the crop (T255,
//! ADR-T255-1).

use std::sync::Arc;

use crate::core::background::{
    BackgroundError, DecodedImage, ImageKey, check_png, dark_pixel, decode_png, is_opaque,
};
use crate::core::geom::{Aabb, Vec2};

/// A checked PNG and its size, without its pixels (ADR-T252-1).
///
/// The bytes are reference-counted: a clone shares them. Two images are equal
/// when their bytes are, also when they were loaded apart.
#[derive(Debug, Clone)]
pub struct ImageData {
    /// The PNG as it was given, never changed.
    png: Arc<[u8]>,
    /// Width in pixels, at least 1.
    width: u32,
    /// Height in pixels, at least 1.
    height: u32,
    /// Whether every pixel is opaque.
    opaque: bool,
}

impl PartialEq for ImageData {
    fn eq(&self, other: &Self) -> bool {
        // The size and the opacity follow from the bytes.
        self.shares(other) || self.png == other.png
    }
}

impl Eq for ImageData {}

impl ImageData {
    /// Checks `png` and keeps it.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundError`] if `png` is not a valid supported PNG or
    /// is over the limits of a background.
    pub fn from_png(png: Vec<u8>) -> Result<Self, BackgroundError> {
        let (width, height, rgba) = decode_png(&png)?;
        Ok(Self {
            png: Arc::from(png),
            width,
            height,
            opaque: is_opaque(&rgba),
        })
    }

    /// Keeps `png`, which a file holds, without decoding it: its header and
    /// the sum of every chunk are checked (ADR-T274-1). An image with an
    /// alpha channel does not count as opaque.
    ///
    /// # Errors
    ///
    /// As [`ImageData::from_png`], except that image data with valid sums
    /// that do not decode are only found by [`ImageData::decode`].
    pub fn from_stored(png: Vec<u8>) -> Result<Self, BackgroundError> {
        let (width, height, opaque) = check_png(&png)?;
        Ok(Self {
            png: Arc::from(png),
            width,
            height,
            opaque,
        })
    }

    /// The same image, known to have no pixel that is not opaque.
    pub(super) fn known_opaque(self) -> Self {
        Self {
            opaque: true,
            ..self
        }
    }

    /// Width in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Whether every pixel is opaque.
    #[must_use]
    pub const fn is_opaque(&self) -> bool {
        self.opaque
    }

    /// The bytes of the PNG.
    #[must_use]
    pub fn png_bytes(&self) -> &[u8] {
        &self.png
    }

    /// Whether both are the same buffer in memory, not only equal bytes.
    #[must_use]
    pub fn shares(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.png, &other.png)
    }

    /// Which pixels the image has, as dark paper or as it is.
    #[must_use]
    pub fn key(&self, dark: bool) -> ImageKey {
        ImageKey::new(Arc::clone(&self.png), dark)
    }

    /// The pixels of the image, as dark paper or as it is.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundError`] if the PNG cannot be decoded, which
    /// [`ImageData::from_png`] has checked.
    pub fn decode(&self, dark: bool) -> Result<DecodedImage, BackgroundError> {
        let (width, height, mut rgba) = decode_png(&self.png)?;
        if dark {
            // A page has long runs of one colour.
            let (mut light, mut dark) = ([0; 4], dark_pixel([0; 4]));
            for pixel in rgba.as_chunks_mut::<4>().0 {
                if *pixel != light {
                    light = *pixel;
                    dark = dark_pixel(light);
                }
                *pixel = dark;
            }
        }
        Ok(DecodedImage {
            key: self.key(dark),
            width,
            height,
            rgba,
        })
    }
}

/// The part of an image that is shown, as fractions of its width and height
/// from the top-left corner. It always has an area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crop {
    /// Top-left corner, from 0 to 1 on each axis.
    min: Vec2,
    /// Bottom-right corner, after `min` on each axis, at most 1.
    max: Vec2,
}

impl Default for Crop {
    fn default() -> Self {
        Self::FULL
    }
}

impl Crop {
    /// The whole image.
    pub const FULL: Self = Self {
        min: Vec2::ZERO,
        max: Vec2::new(1.0, 1.0),
    };

    /// The part from `min` to `max`; `None` unless both are within 0 to 1
    /// and `min` is before `max` on each axis.
    #[must_use]
    pub fn new(min: Vec2, max: Vec2) -> Option<Self> {
        // A comparison with NaN is false.
        let ordered = |min: f32, max: f32| 0.0 <= min && min < max && max <= 1.0;
        (ordered(min.x, max.x) && ordered(min.y, max.y)).then_some(Self { min, max })
    }

    /// Top-left corner of the part.
    #[must_use]
    pub const fn min(&self) -> Vec2 {
        self.min
    }

    /// Bottom-right corner of the part.
    #[must_use]
    pub const fn max(&self) -> Vec2 {
        self.max
    }

    /// Box of the whole image, when `shown` is the box of this crop.
    #[must_use]
    pub fn whole_box(self, shown: Aabb) -> Aabb {
        let size = Vec2::new(
            (shown.max.x - shown.min.x) / (self.max.x - self.min.x),
            (shown.max.y - shown.min.y) / (self.max.y - self.min.y),
        );
        let min = Vec2::new(
            shown.min.x - size.x * self.min.x,
            shown.min.y - size.y * self.min.y,
        );
        Aabb {
            min,
            max: Vec2::new(min.x + size.x, min.y + size.y),
        }
    }

    /// Box of this crop, when `whole` is the box of the whole image.
    #[must_use]
    pub fn shown_box(self, whole: Aabb) -> Aabb {
        let size = Vec2::new(whole.max.x - whole.min.x, whole.max.y - whole.min.y);
        let at =
            |part: Vec2| Vec2::new(whole.min.x + size.x * part.x, whole.min.y + size.y * part.y);
        Aabb {
            min: at(self.min),
            max: at(self.max),
        }
    }
}

/// Images for the tests of every module.
#[cfg(test)]
pub(crate) mod testkit {
    use super::{Crop, ImageData};
    use crate::core::geom::Vec2;
    use crate::core::shape::Shape;

    /// The PNG of a `width` × `height` image of one `grey`.
    pub(crate) fn grey_png(width: u32, height: u32, grey: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels = vec![grey; (width * height) as usize];
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&pixels))
            .unwrap_or_else(|err| panic!("{err}"));
        out
    }

    /// An image with its own buffer.
    pub(crate) fn data(width: u32, height: u32, grey: u8) -> ImageData {
        ImageData::from_png(grey_png(width, height, grey)).unwrap_or_else(|err| panic!("{err}"))
    }

    /// `data` in the box from `(x, y)`, `w` wide and `h` high, not cropped.
    pub(crate) fn image_shape(x: f32, y: f32, w: f32, h: f32, data: &ImageData) -> Shape {
        Shape::Image {
            a: Vec2::new(x, y),
            b: Vec2::new(x + w, y + h),
            data: data.clone(),
            crop: Crop::FULL,
            dark: false,
            source: None,
        }
    }

    /// The image data of `shape`, which must be an image.
    pub(crate) fn data_of(shape: &Shape) -> &ImageData {
        match shape {
            Shape::Image { data, .. } => data,
            other => panic!("expected an image, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::{data, grey_png};
    use super::*;
    use crate::core::background::{BackgroundError, MAX_BACKGROUND_SIDE};
    use crate::core::geom::{Aabb, Vec2};

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn crop_takes_ordered_fractions_only() {
        // Arrange / Act / Assert: what is taken is kept as it is.
        for (min, max) in [
            (v(0.0, 0.0), v(1.0, 1.0)),
            (v(0.25, 0.5), v(0.75, 0.625)),
            (v(0.0, 0.875), v(0.125, 1.0)),
        ] {
            let crop = Crop::new(min, max).unwrap_or_else(|| panic!("{min:?} {max:?}"));
            assert!(crop.min().approx_eq(min, 0.0), "{crop:?}");
            assert!(crop.max().approx_eq(max, 0.0), "{crop:?}");
        }

        for (min, max) in [
            // Not a number, or not finite.
            (v(f32::NAN, 0.0), v(1.0, 1.0)),
            (v(0.0, f32::NAN), v(1.0, 1.0)),
            (v(0.0, 0.0), v(f32::NAN, 1.0)),
            (v(0.0, 0.0), v(1.0, f32::INFINITY)),
            // Outside the image.
            (v(-0.1, 0.0), v(1.0, 1.0)),
            (v(0.0, -0.1), v(1.0, 1.0)),
            (v(0.0, 0.0), v(1.1, 1.0)),
            (v(0.0, 0.0), v(1.0, 1.1)),
            // Nothing left, or the wrong way round.
            (v(0.5, 0.0), v(0.5, 1.0)),
            (v(0.0, 0.5), v(1.0, 0.5)),
            (v(0.75, 0.0), v(0.25, 1.0)),
            (v(0.0, 0.75), v(1.0, 0.25)),
        ] {
            assert_eq!(Crop::new(min, max), None, "{min:?} {max:?}");
        }

        assert_eq!(Crop::new(v(0.0, 0.0), v(1.0, 1.0)), Some(Crop::FULL));
        assert_eq!(Crop::default(), Crop::FULL);
    }

    /// T257 AC-3.
    #[test]
    fn whole_box_and_shown_box_are_inverse() {
        // Arrange: a whole image of 400 × 200.
        let whole = Aabb::from_corners(v(-100.0, 50.0), v(300.0, 250.0));
        for (min, max, shown_min, shown_max) in [
            (v(0.0, 0.0), v(1.0, 1.0), whole.min, whole.max),
            (v(0.25, 0.5), v(0.75, 1.0), v(0.0, 150.0), v(200.0, 250.0)),
            (
                v(0.0, 0.0),
                v(0.125, 0.25),
                v(-100.0, 50.0),
                v(-50.0, 100.0),
            ),
        ] {
            let crop = Crop::new(min, max).unwrap_or_else(|| panic!("{min:?} {max:?}"));

            // Act
            let shown = crop.shown_box(whole);
            let back = crop.whole_box(shown);

            // Assert
            assert!(shown.min.approx_eq(shown_min, 1e-3), "{crop:?} {shown:?}");
            assert!(shown.max.approx_eq(shown_max, 1e-3), "{crop:?} {shown:?}");
            assert!(back.min.approx_eq(whole.min, 1e-2), "{crop:?} {back:?}");
            assert!(back.max.approx_eq(whole.max, 1e-2), "{crop:?} {back:?}");
        }
    }

    #[test]
    fn image_data_equality_is_by_bytes() {
        // Arrange
        let image = data(3, 2, 200);
        let again = data(3, 2, 200);

        // Assert: size and bytes.
        assert_eq!((image.width(), image.height()), (3, 2));
        assert!(image.is_opaque());
        assert_eq!(image.png_bytes(), grey_png(3, 2, 200));

        // Equal bytes are equal images, but only a clone is shared.
        assert_eq!(image, again);
        assert!(!image.shares(&again));
        assert!(image.shares(&image.clone()));
        assert_eq!(image, image.clone());
        assert_ne!(image, data(3, 2, 201));
        assert_ne!(image, data(2, 3, 200));

        // The pixels come from the bytes, dark or not.
        for dark in [false, true] {
            let decoded = image.decode(dark).unwrap_or_else(|err| panic!("{err}"));
            assert_eq!((decoded.width, decoded.height), (3, 2));
            assert_eq!(decoded.key, image.key(dark));
        }
        assert_ne!(image.key(false), image.key(true));
    }

    #[test]
    fn image_data_refuses_bad_images() {
        for bad in [
            Vec::new(),
            b"not a png".to_vec(),
            grey_png(3, 2, 200)[..40].to_vec(),
        ] {
            assert!(ImageData::from_png(bad.clone()).is_err(), "{bad:?}");
        }

        // The same limits as a background.
        let widest = grey_png(MAX_BACKGROUND_SIDE, 1, 0);
        assert!(ImageData::from_png(widest).is_ok());
        for (width, height) in [(MAX_BACKGROUND_SIDE + 1, 1), (1, MAX_BACKGROUND_SIDE + 1)] {
            let refused: Result<ImageData, BackgroundError> =
                ImageData::from_png(grey_png(width, height, 0));
            assert!(refused.is_err(), "{width} x {height}");
        }
    }

    // ---- T274 images of a file ----------------------------------------------

    fn png(color: png::ColorType, width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(pixels))
            .unwrap_or_else(|err| panic!("{err}"));
        out
    }

    #[test]
    fn stored_image_is_checked_without_decoding() {
        // Arrange, Act, Assert: the same image, and opaque without alpha.
        let pixels = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
        for (color, bytes, opaque) in [
            (png::ColorType::Grayscale, 1, true),
            (png::ColorType::Rgb, 3, true),
            (png::ColorType::GrayscaleAlpha, 2, false),
            (png::ColorType::Rgba, 4, false),
        ] {
            let png = png(color, 3, 1, &pixels[..3 * bytes]);
            let stored = ImageData::from_stored(png.clone())
                .unwrap_or_else(|err| panic!("{color:?}: {err}"));
            assert_eq!(ImageData::from_png(png), Ok(stored.clone()));
            assert_eq!((stored.width(), stored.height()), (3, 1), "{color:?}");
            assert_eq!(stored.is_opaque(), opaque, "{color:?}");
        }

        // Act, Assert: any changed byte and any missing end are found.
        let whole = grey_png(3, 2, 200);
        for at in 0..whole.len() {
            let mut changed = whole.clone();
            changed[at] ^= 0x10;
            assert!(ImageData::from_stored(changed).is_err(), "byte {at}");
            let cut = whole[..at].to_vec();
            assert!(ImageData::from_stored(cut).is_err(), "cut at {at}");
        }

        // Act, Assert: the limits are those of a decoded one.
        for (width, height) in [(MAX_BACKGROUND_SIDE + 1, 1), (1, MAX_BACKGROUND_SIDE + 1)] {
            let refused = ImageData::from_stored(grey_png(width, height, 0));
            assert!(
                matches!(refused, Err(BackgroundError::TooLarge { .. })),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn dark_image_equals_dark_pixels() {
        // Arrange: runs of a colour, and colours that change each pixel.
        let mut pixels = Vec::new();
        for i in 0..64_u8 {
            pixels.extend([i / 8 * 30, 255 - i, i * 3, 255 - i / 16]);
        }
        let image = ImageData::from_png(png(png::ColorType::Rgba, 16, 4, &pixels))
            .unwrap_or_else(|err| panic!("{err}"));

        // Act
        let dark = image.decode(true).unwrap_or_else(|err| panic!("{err}"));

        // Assert
        let wanted: Vec<u8> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&pixel| dark_pixel(pixel))
            .collect();
        assert_eq!(dark.rgba, wanted);
    }
}
