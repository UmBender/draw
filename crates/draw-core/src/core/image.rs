//! Images that are shapes of a page: shared data and the crop (T255,
//! ADR-T255-1).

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
    use crate::core::geom::Vec2;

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
}
