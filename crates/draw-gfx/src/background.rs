//! GPU texture cache and textured quad helpers for the per-page background
//! image layer (T228, ADR-T228-1, ADR-T252-1).

use draw_core::core::background::{
    BackgroundError, BackgroundImage, DecodedImage, ImageKey, dark_pixel,
};
use draw_core::core::camera::Camera;
use draw_core::core::document::Document;
use draw_core::core::geom::Aabb;
use draw_core::core::image::ImageData;
use draw_core::core::shape::Shape;

use crate::gpu::{Command, CommandOf, Filter, Geometry, Gpu, GpuError, TextureDesc, Vertex};

/// One image to show: of the background or of an image shape (T256).
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The PNG and its size.
    pub data: ImageData,
    /// Whether it is shown as dark paper.
    pub dark: bool,
}

impl Picture {
    /// The picture of the background of a page.
    #[must_use]
    pub fn of_background(background: &BackgroundImage) -> Self {
        Self {
            data: background.data().clone(),
            dark: background.is_dark(),
        }
    }

    /// The picture of a finite image shape; `None` for any other shape.
    #[must_use]
    pub fn of_shape(shape: &Shape) -> Option<Self> {
        match shape {
            Shape::Image { data, dark, .. } if shape.is_finite() => Some(Self {
                data: data.clone(),
                dark: *dark,
            }),
            _ => None,
        }
    }

    /// What its texture is cached by.
    #[must_use]
    pub fn key(&self) -> ImageKey {
        self.data.key(self.dark)
    }

    /// The pixels, with dark paper applied.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundError`] if the PNG cannot be decoded.
    pub fn decode(&self) -> Result<DecodedImage, BackgroundError> {
        self.data.decode(self.dark)
    }

    /// The colour shown until it is ready: none for an image with holes.
    #[must_use]
    pub fn paper(&self) -> Option<[u8; 4]> {
        let white = [255; 4];
        let paper = if self.dark { dark_pixel(white) } else { white };
        self.data.is_opaque().then_some(paper)
    }
}

/// The pictures of a page: the background, then the images from the bottom;
/// each key once.
#[must_use]
pub fn page_pictures(document: &Document) -> Vec<Picture> {
    let background = document.background().map(Picture::of_background);
    let images = document
        .shapes()
        .filter_map(|(_, shape)| Picture::of_shape(shape));
    let mut found: Vec<Picture> = Vec::new();
    for picture in background.into_iter().chain(images) {
        let key = picture.key();
        if !found.iter().any(|other| other.key() == key) {
            found.push(picture);
        }
    }
    found
}

/// The world-space quad of a finite image shape, with its crop as uv and
/// white vertices; `None` for any other shape.
#[must_use]
pub fn image_quad(shape: &Shape) -> Option<([Vertex; 4], [u32; 6])> {
    let Shape::Image { a, b, crop, .. } = shape else {
        return None;
    };
    if !shape.is_finite() {
        return None;
    }
    let (mut vertices, indices) = quad(Aabb::from_corners(*a, *b))?;
    let (min, max) = (crop.min(), crop.max());
    let corners = [
        [min.x, min.y],
        [max.x, min.y],
        [max.x, max.y],
        [min.x, max.y],
    ];
    for (vertex, uv) in vertices.iter_mut().zip(corners) {
        vertex.uv = uv;
    }
    Some((vertices, indices))
}

/// One uploaded background texture and the key of its image.
struct CachedBackground<G: Gpu> {
    /// Clones of the same background have the same key, so they never
    /// re-upload.
    key: ImageKey,
    /// GPU texture uploaded with [`crate::gpu::Filter::Linear`].
    texture: G::Texture,
}

/// GPU texture cache for the background images of the active page and of the
/// pages nearby (T228, ADR-T228-1, ADR-T252-1).
///
/// Steady-state pan, zoom, stroke and overlay frames perform zero GPU uploads.
/// The pixels are not kept: only the textures are.
pub struct BackgroundLayer<G: Gpu> {
    cached: Vec<CachedBackground<G>>,
    uploads: usize,
}

impl<G: Gpu> Default for BackgroundLayer<G> {
    fn default() -> Self {
        Self::new()
    }
}

impl<G: Gpu> BackgroundLayer<G> {
    /// An empty texture cache with zero uploads.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cached: Vec::new(),
            uploads: 0,
        }
    }

    /// Ensures `background` is uploaded to `gpu`, decoding it when its key has
    /// no texture yet, and drops every other texture.
    ///
    /// # Errors
    ///
    /// Propagates any [`GpuError`] returned by [`Gpu::create_texture`], and
    /// answers [`GpuError::Backend`] when the image cannot be decoded.
    pub fn sync(
        &mut self,
        gpu: &mut G,
        background: Option<&BackgroundImage>,
    ) -> Result<Option<&G::Texture>, GpuError> {
        let Some(bg) = background else {
            self.clear();
            return Ok(None);
        };
        let key = bg.key();
        if self.get(&key).is_none() {
            let image = bg
                .decode()
                .map_err(|err| GpuError::Backend(err.to_string()))?;
            self.put(gpu, &image)?;
        }
        self.cached.retain(|entry| entry.key == key);
        Ok(self.get(&key))
    }

    /// The texture of `picture`, decoded and uploaded if it is missing.
    /// Drops nothing.
    ///
    /// # Errors
    ///
    /// Propagates any [`GpuError`] returned by [`Gpu::create_texture`], and
    /// answers [`GpuError::Backend`] when the image cannot be decoded.
    pub fn load(&mut self, gpu: &mut G, picture: &Picture) -> Result<&G::Texture, GpuError> {
        let key = picture.key();
        if self.get(&key).is_none() {
            let image = picture
                .decode()
                .map_err(|err| GpuError::Backend(err.to_string()))?;
            self.put(gpu, &image)?;
        }
        self.get(&key)
            .ok_or_else(|| GpuError::Backend("the image has no texture".to_owned()))
    }

    /// The texture of the image with `key`, if it is there.
    #[must_use]
    pub fn get(&self, key: &ImageKey) -> Option<&G::Texture> {
        self.cached
            .iter()
            .find(|entry| entry.key == *key)
            .map(|entry| &entry.texture)
    }

    /// Uploads `image` and keeps its texture; nothing when it is there.
    ///
    /// # Errors
    ///
    /// Propagates any [`GpuError`] returned by [`Gpu::create_texture`].
    pub fn put(&mut self, gpu: &mut G, image: &DecodedImage) -> Result<(), GpuError> {
        if self.get(&image.key).is_some() {
            return Ok(());
        }
        let desc = TextureDesc {
            width: image.width,
            height: image.height,
            filter: Filter::Linear,
        };
        let texture = gpu.create_texture(desc, &image.rgba)?;
        self.uploads += 1;
        self.cached.push(CachedBackground {
            key: image.key.clone(),
            texture,
        });
        Ok(())
    }

    /// Drops the textures of the images that are not among `keys`.
    pub fn retain(&mut self, keys: &[ImageKey]) {
        self.cached.retain(|entry| keys.contains(&entry.key));
    }

    /// Drops every texture.
    pub fn clear(&mut self) {
        self.cached.clear();
    }

    /// How many textures are kept.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.cached.len()
    }

    /// Whether no texture is kept.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.cached.is_empty()
    }

    /// Number of textures uploaded since this cache was created.
    #[must_use]
    pub const fn uploads(&self) -> usize {
        self.uploads
    }
}

/// Builds a two-triangle textured quad covering `bounds` with top-down UVs
/// (`v = 0` top, `v = 1` bottom). Returns `None` if `bounds` is non-finite or
/// empty.
#[must_use]
pub fn quad(bounds: Aabb) -> Option<([Vertex; 4], [u32; 6])> {
    let valid = bounds.min.is_finite()
        && bounds.max.is_finite()
        && bounds.width().is_finite()
        && bounds.height().is_finite()
        && bounds.width() > 0.0
        && bounds.height() > 0.0;
    if !valid {
        return None;
    }
    let corner = |x: f32, y: f32, u: f32, v: f32| Vertex {
        pos: [x, y],
        uv: [u, v],
        color: [255; 4],
    };
    Some((
        [
            corner(bounds.min.x, bounds.min.y, 0.0, 0.0),
            corner(bounds.max.x, bounds.min.y, 1.0, 0.0),
            corner(bounds.max.x, bounds.max.y, 1.0, 1.0),
            corner(bounds.min.x, bounds.max.y, 0.0, 1.0),
        ],
        [0, 1, 2, 0, 2, 3],
    ))
}

/// Builds the screen-space textured quad for `bg` mapped through `camera`.
#[must_use]
pub fn screen_quad(bg: &BackgroundImage, camera: &Camera) -> Option<([Vertex; 4], [u32; 6])> {
    if !bg.is_finite() {
        return None;
    }
    let world = bg.bounds();
    let min = camera.world_to_screen(world.min);
    let max = camera.world_to_screen(world.max);
    quad(Aabb::from_corners(min, max))
}

/// Builds the world-space textured quad for `bg` at its world bounds.
#[must_use]
pub fn world_quad(bg: &BackgroundImage) -> Option<([Vertex; 4], [u32; 6])> {
    if !bg.is_finite() {
        return None;
    }
    quad(bg.bounds())
}

/// Builds a single inline [`crate::gpu::Command::Draw`] command for a
/// background quad; without a texture it has the colour of its vertices.
#[must_use]
pub fn draw_command<G: Gpu>(
    pipeline: G::Pipeline,
    texture: Option<G::Texture>,
    vertices: [Vertex; 4],
    indices: [u32; 6],
) -> CommandOf<G> {
    Command::Draw {
        pipeline,
        texture,
        geometry: Geometry::Inline {
            vertices: vertices.to_vec(),
            indices: indices.to_vec(),
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use draw_core::core::background::BackgroundImage;
    use draw_core::core::camera::Camera;
    use draw_core::core::geom::{Aabb, Vec2, approx_eq};

    use super::*;
    use crate::gpu::{
        Command, CommandList, Filter, Geometry, Gpu, GpuError, PipelineDesc, TargetDesc,
        TextureDesc, Vertex,
    };

    const EPS: f32 = 1e-4;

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

    fn adler32(bytes: &[u8]) -> u32 {
        let mut s1 = 1u32;
        let mut s2 = 0u32;
        for &byte in bytes {
            s1 = (s1 + u32::from(byte)) % 65_521;
            s2 = (s2 + s1) % 65_521;
        }
        (s2 << 16) | s1
    }

    fn png_chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + data.len());
        let len = u32::try_from(data.len()).unwrap_or_else(|err| panic!("{err}"));
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(&out[4..]).to_be_bytes());
        out
    }

    /// Minimal valid RGBA8 PNG using an uncompressed stored deflate block.
    pub(crate) fn stored_rgba_png(width: u32, height: u32, fill: [u8; 4]) -> Vec<u8> {
        let mut row = Vec::with_capacity(1 + (width as usize) * 4);
        row.push(0); // filter type None
        for _ in 0..width {
            row.extend_from_slice(&fill);
        }
        let mut raw = Vec::with_capacity(row.len() * (height as usize));
        for _ in 0..height {
            raw.extend_from_slice(&row);
        }
        let len = u16::try_from(raw.len()).unwrap_or_else(|err| panic!("{err}"));
        let nlen = !len;
        let mut zlib = Vec::with_capacity(2 + 5 + raw.len() + 4);
        zlib.extend_from_slice(&[0x78, 0x01]);
        zlib.push(0x01); // final stored block
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&nlen.to_le_bytes());
        zlib.extend_from_slice(&raw);
        zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);

        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&png_chunk(*b"IHDR", &ihdr));
        png.extend_from_slice(&png_chunk(*b"IDAT", &zlib));
        png.extend_from_slice(&png_chunk(*b"IEND", &[]));
        png
    }

    fn sample_bg(
        width: u32,
        height: u32,
        origin: Vec2,
        scale: f32,
        fill: [u8; 4],
    ) -> BackgroundImage {
        BackgroundImage::from_png(stored_rgba_png(width, height, fill), origin, scale)
            .unwrap_or_else(|err| panic!("sample bg: {err}"))
    }

    #[derive(Debug)]
    struct TextureInner {
        id: u32,
        live: Rc<Cell<usize>>,
    }

    impl Drop for TextureInner {
        fn drop(&mut self) {
            self.live.set(self.live.get().saturating_sub(1));
        }
    }

    #[derive(Debug, Clone)]
    struct MockTex(Rc<TextureInner>);

    impl MockTex {
        fn id(&self) -> u32 {
            self.0.id
        }
    }

    struct CountingGpu {
        next_id: u32,
        creates: usize,
        live: Rc<Cell<usize>>,
        last_desc: Option<TextureDesc>,
    }

    impl CountingGpu {
        fn new() -> Self {
            Self {
                next_id: 1,
                creates: 0,
                live: Rc::new(Cell::new(0)),
                last_desc: None,
            }
        }

        fn live_textures(&self) -> usize {
            self.live.get()
        }
    }

    impl Gpu for CountingGpu {
        type Buffer = u32;
        type Texture = MockTex;
        type Target = u32;
        type Pipeline = u32;

        fn create_buffer(
            &mut self,
            _vertices: &[Vertex],
            _indices: &[u32],
        ) -> Result<Self::Buffer, GpuError> {
            Ok(0)
        }

        fn create_texture(
            &mut self,
            desc: TextureDesc,
            rgba: &[u8],
        ) -> Result<Self::Texture, GpuError> {
            let expected = desc.byte_len().ok_or(GpuError::BadSize)?;
            if expected == 0 {
                return Err(GpuError::BadSize);
            }
            if rgba.len() != expected {
                return Err(GpuError::BadPixelData {
                    expected,
                    got: rgba.len(),
                });
            }
            let id = self.next_id;
            self.next_id += 1;
            self.creates += 1;
            self.live.set(self.live.get() + 1);
            self.last_desc = Some(desc);
            Ok(MockTex(Rc::new(TextureInner {
                id,
                live: Rc::clone(&self.live),
            })))
        }

        fn write_texture(
            &mut self,
            _texture: &Self::Texture,
            _rect: [u32; 4],
            _rgba: &[u8],
        ) -> Result<(), GpuError> {
            Ok(())
        }

        fn create_target(&mut self, _desc: TargetDesc) -> Result<Self::Target, GpuError> {
            Ok(0)
        }

        fn target_texture(&self, _target: &Self::Target) -> Self::Texture {
            MockTex(Rc::new(TextureInner {
                id: 0,
                live: Rc::clone(&self.live),
            }))
        }

        fn set_filter(
            &mut self,
            _texture: &Self::Texture,
            _filter: Filter,
        ) -> Result<(), GpuError> {
            Ok(())
        }

        fn read_texture(&mut self, _texture: &Self::Texture) -> Result<Vec<u8>, GpuError> {
            Ok(Vec::new())
        }

        fn pipeline(&mut self, _desc: PipelineDesc) -> Self::Pipeline {
            1
        }

        fn submit(&mut self, _list: &CommandList<Self>) -> Result<(), GpuError> {
            Ok(())
        }
    }

    #[test]
    fn background_quad_has_expected_corners_and_top_down_uvs() {
        // Arrange
        let bounds = Aabb::from_corners(Vec2::new(10.0, 20.0), Vec2::new(50.0, 80.0));

        // Act
        let Some((verts, indices)) = quad(bounds) else {
            panic!("finite non-empty bounds must build a quad");
        };

        // Assert
        let expected_pos = [[10.0, 20.0], [50.0, 20.0], [50.0, 80.0], [10.0, 80.0]];
        let expected_uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for i in 0..4 {
            assert!(approx_eq(verts[i].pos[0], expected_pos[i][0], EPS));
            assert!(approx_eq(verts[i].pos[1], expected_pos[i][1], EPS));
            assert!(approx_eq(verts[i].uv[0], expected_uv[i][0], EPS));
            assert!(approx_eq(verts[i].uv[1], expected_uv[i][1], EPS));
            assert_eq!(verts[i].color, [255, 255, 255, 255]);
        }
        assert_eq!(indices, [0, 1, 2, 0, 2, 3]);

        // Non-finite or degenerate bounds return None
        assert!(
            quad(Aabb::from_corners(
                Vec2::new(f32::NAN, 0.0),
                Vec2::new(10.0, 10.0)
            ))
            .is_none()
        );
        assert!(
            quad(Aabb::from_corners(
                Vec2::new(5.0, 5.0),
                Vec2::new(5.0, 10.0)
            ))
            .is_none()
        );
    }

    #[test]
    fn background_screen_quad_maps_through_camera() {
        // Arrange: 4x2 image at origin (10, 20), scale 2.0 -> world (10, 20)..(18, 24)
        let bg = sample_bg(4, 2, Vec2::new(10.0, 20.0), 2.0, [255, 0, 0, 255]);
        let camera = Camera::new(Vec2::new(5.0, 10.0), 3.0);

        // Act
        let Some((screen_verts, screen_indices)) = screen_quad(&bg, &camera) else {
            panic!("screen_quad must succeed");
        };
        let Some((world_verts, world_indices)) = world_quad(&bg) else {
            panic!("world_quad must succeed");
        };

        // Assert: screen = (world - (5, 10)) * 3 => (15, 30)..(39, 42)
        let expected_screen = [[15.0, 30.0], [39.0, 30.0], [39.0, 42.0], [15.0, 42.0]];
        let expected_world = [[10.0, 20.0], [18.0, 20.0], [18.0, 24.0], [10.0, 24.0]];
        for i in 0..4 {
            assert!(approx_eq(
                screen_verts[i].pos[0],
                expected_screen[i][0],
                EPS
            ));
            assert!(approx_eq(
                screen_verts[i].pos[1],
                expected_screen[i][1],
                EPS
            ));
            assert!(approx_eq(world_verts[i].pos[0], expected_world[i][0], EPS));
            assert!(approx_eq(world_verts[i].pos[1], expected_world[i][1], EPS));
        }
        assert_eq!(screen_indices, [0, 1, 2, 0, 2, 3]);
        assert_eq!(world_indices, [0, 1, 2, 0, 2, 3]);
    }

    #[test]
    fn background_layer_uploads_once_and_reuses_texture_across_frames() {
        // Arrange
        let mut gpu = CountingGpu::new();
        let mut layer = BackgroundLayer::<CountingGpu>::new();
        let bg = sample_bg(3, 2, Vec2::ZERO, 1.0, [10, 20, 30, 255]);

        // Act / Assert: None uploads nothing
        let none = layer
            .sync(&mut gpu, None)
            .unwrap_or_else(|err| panic!("sync none: {err}"));
        assert!(none.is_none());
        assert_eq!(layer.uploads(), 0);
        assert_eq!(gpu.creates, 0);

        // First sync uploads once with Filter::Linear
        let first_id = layer
            .sync(&mut gpu, Some(&bg))
            .unwrap_or_else(|err| panic!("sync first: {err}"))
            .map(MockTex::id);
        assert_eq!(first_id, Some(1));
        assert_eq!(layer.uploads(), 1);
        assert_eq!(gpu.creates, 1);
        assert_eq!(
            gpu.last_desc,
            Some(TextureDesc {
                width: 3,
                height: 2,
                filter: Filter::Linear,
            })
        );

        // Subsequent frames (including clones sharing the Arc) perform zero uploads
        let cloned = bg.clone();
        for _ in 0..5 {
            let id = layer
                .sync(&mut gpu, Some(&cloned))
                .unwrap_or_else(|err| panic!("sync reuse: {err}"))
                .map(MockTex::id);
            assert_eq!(id, first_id);
        }
        assert_eq!(layer.uploads(), 1);
        assert_eq!(gpu.creates, 1);
        assert_eq!(gpu.live_textures(), 1);
    }

    #[test]
    fn background_layer_replaces_and_releases_texture_on_change_or_clear() {
        // Arrange
        let mut gpu = CountingGpu::new();
        let mut layer = BackgroundLayer::<CountingGpu>::new();
        let bg1 = sample_bg(2, 2, Vec2::ZERO, 1.0, [255, 0, 0, 255]);
        let bg2 = sample_bg(2, 2, Vec2::ZERO, 1.0, [0, 255, 0, 255]);

        // Act: upload bg1
        let id1 = layer
            .sync(&mut gpu, Some(&bg1))
            .unwrap_or_else(|err| panic!("{err}"))
            .map(MockTex::id);
        assert_eq!(id1, Some(1));
        assert_eq!(gpu.live_textures(), 1);

        // Replace with bg2 -> uploads new texture and drops the old one
        let tex2 = layer
            .sync(&mut gpu, Some(&bg2))
            .unwrap_or_else(|err| panic!("{err}"))
            .cloned()
            .unwrap_or_else(|| panic!("expected texture"));
        assert_eq!(tex2.id(), 2);
        assert_eq!(layer.uploads(), 2);
        assert_eq!(gpu.creates, 2);

        // Verify draw_command constructs a textured inline draw
        let Some((verts, indices)) = world_quad(&bg2) else {
            panic!("world_quad");
        };
        let cmd = draw_command::<CountingGpu>(7, Some(tex2), verts, indices);
        assert!(matches!(
            cmd,
            Command::Draw {
                pipeline: 7,
                texture: Some(_),
                geometry: Geometry::Inline { .. }
            }
        ));
        drop(cmd);
        assert_eq!(gpu.live_textures(), 1);

        // Sync None drops the cached texture
        assert!(
            layer
                .sync(&mut gpu, None)
                .unwrap_or_else(|err| panic!("{err}"))
                .is_none()
        );
        assert_eq!(gpu.live_textures(), 0);

        // Re-upload and clear() drops it again
        assert!(
            layer
                .sync(&mut gpu, Some(&bg1))
                .unwrap_or_else(|err| panic!("{err}"))
                .is_some()
        );
        assert_eq!(layer.uploads(), 3);
        assert_eq!(gpu.live_textures(), 1);
        layer.clear();
        assert_eq!(gpu.live_textures(), 0);
    }

    // ---- T252 textures of the pages nearby -----------------------------------

    #[test]
    fn retain_drops_the_other_textures() {
        // Arrange: four images put in, two of them twice.
        let mut gpu = CountingGpu::new();
        let mut layer = BackgroundLayer::<CountingGpu>::new();
        assert!(layer.is_empty());
        let images: Vec<BackgroundImage> = (0u8..4)
            .map(|i| sample_bg(2, 2, Vec2::ZERO, 1.0, [i, 0, 0, 255]))
            .collect();
        for image in images.iter().chain(&images[..2]) {
            let decoded = image.decode().unwrap_or_else(|err| panic!("{err}"));
            layer
                .put(&mut gpu, &decoded)
                .unwrap_or_else(|err| panic!("{err}"));
        }
        assert_eq!((layer.len(), gpu.live_textures()), (4, 4));
        let kept = layer.get(&images[2].key()).map(MockTex::id);
        assert!(kept.is_some());

        // Act: keep the third and one that is not there.
        let other = sample_bg(2, 2, Vec2::ZERO, 1.0, [9, 0, 0, 255]);
        layer.retain(&[images[2].key(), other.key()]);

        // Assert
        assert_eq!((layer.len(), gpu.live_textures()), (1, 1));
        assert_eq!(layer.get(&images[2].key()).map(MockTex::id), kept);
        assert!(layer.get(&images[0].key()).is_none());
        assert!(layer.get(&other.key()).is_none());

        // The flag of dark paper makes another texture.
        assert!(
            layer
                .get(&images[2].clone().with_dark(true).key())
                .is_none()
        );

        // `sync` takes a texture that was put, and keeps only its own.
        let uploads = layer.uploads();
        layer
            .put(
                &mut gpu,
                &images[0].decode().unwrap_or_else(|err| panic!("{err}")),
            )
            .unwrap_or_else(|err| panic!("{err}"));
        let id = layer
            .sync(&mut gpu, Some(&images[2]))
            .unwrap_or_else(|err| panic!("{err}"))
            .map(MockTex::id);
        assert_eq!(id, kept);
        assert_eq!(layer.uploads(), uploads + 1);
        assert_eq!((layer.len(), gpu.live_textures()), (1, 1));

        layer.retain(&[]);
        assert!(layer.is_empty());
        assert_eq!(gpu.live_textures(), 0);
    }

    // ---- T256 images ---------------------------------------------------------

    #[test]
    fn image_quad_has_the_crop_as_uv() {
        use draw_core::core::image::{Crop, ImageData};
        use draw_core::core::palette::ColorId;
        use draw_core::core::shape::{Shape, Style};

        // Arrange
        let data = ImageData::from_png(stored_rgba_png(4, 2, [1, 2, 3, 255]))
            .unwrap_or_else(|err| panic!("{err}"));
        let crop = Crop::new(Vec2::new(0.25, 0.5), Vec2::new(0.75, 1.0));
        let image = |b: Vec2| Shape::Image {
            a: Vec2::new(10.0, 20.0),
            b,
            data: data.clone(),
            crop: crop.unwrap_or_else(|| panic!("crop")),
            dark: true,
            source: None,
        };

        // Act
        let shape = image(Vec2::new(50.0, 80.0));
        let Some((vertices, indices)) = image_quad(&shape) else {
            panic!("a finite image has a quad");
        };

        // Assert
        let pos = [[10.0, 20.0], [50.0, 20.0], [50.0, 80.0], [10.0, 80.0]];
        let uv = [[0.25, 0.5], [0.75, 0.5], [0.75, 1.0], [0.25, 1.0]];
        for (i, vertex) in vertices.iter().enumerate() {
            for axis in 0..2 {
                assert!(approx_eq(vertex.pos[axis], pos[i][axis], EPS));
                assert!(approx_eq(vertex.uv[axis], uv[i][axis], EPS));
            }
            assert_eq!(vertex.color, [255; 4]);
        }
        assert_eq!(indices, [0, 1, 2, 0, 2, 3]);
        let picture = Picture::of_shape(&shape).map(|picture| picture.key());
        assert_eq!(picture, Some(data.key(true)));

        // Assert: nothing for the other shapes.
        let line = Shape::Line {
            a: Vec2::ZERO,
            b: Vec2::new(5.0, 5.0),
            style: Style {
                color: ColorId::INK,
                width: 2.0,
            },
        };
        for other in [line, image(Vec2::new(f32::NAN, 80.0))] {
            assert!(image_quad(&other).is_none());
            assert!(Picture::of_shape(&other).is_none());
        }
    }
}
