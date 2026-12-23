//! The `Gpu` trait: what the shell needs from a graphics backend, written
//! against Vulkan's model (ADR-T140-1).
//!
//! Resources are typed handles (associated types), nothing is drawn outside
//! one recorded [`CommandList`] per frame, and every parameter (view, render
//! target, clear colour, blend mode) is in the list or in a description: an
//! interpreter keeps no state between lists. All 2D primitives are
//! tessellated by the caller into [`Vertex`] triangles.

use std::fmt;

pub mod d3d11;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod gl;

/// A colour with channels in `0..=1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
    /// Opacity.
    pub a: f32,
}

impl Color {
    /// A colour from its channels.
    #[must_use]
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// A colour from its channels.
    #[must_use]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self::rgba(r, g, b, a)
    }

    /// A colour from 8-bit channels.
    #[must_use]
    pub fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::rgba(
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            f32::from(a) / 255.0,
        )
    }
}

impl From<[u8; 4]> for Color {
    fn from(val: [u8; 4]) -> Self {
        Self::from_rgba(val[0], val[1], val[2], val[3])
    }
}

impl From<Color> for [u8; 4] {
    fn from(val: Color) -> Self {
        [
            (val.r * 255.0) as u8,
            (val.g * 255.0) as u8,
            (val.b * 255.0) as u8,
            (val.a * 255.0) as u8,
        ]
    }
}

/// One mesh vertex: position in logical pixels, texture coordinate and
/// straight (non-premultiplied) colour bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    /// Position in the view's pixels, origin at the top left.
    pub pos: [f32; 2],
    /// Texture coordinate in `0..=1`.
    pub uv: [f32; 2],
    /// Red, green, blue and alpha bytes.
    pub color: [u8; 4],
}

/// How a texture is sampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Nearest texel.
    Nearest,
    /// Bilinear.
    Linear,
}

/// How a draw blends into its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    /// Straight alpha over what is there.
    Alpha,
    /// Replaces what is there.
    Opaque,
    /// Straight alpha, multiplied by the coverage of the fragment's edge
    /// distance `uv[0]` (world units, positive inside): a feather of about
    /// one pixel at any zoom (ADR-T173-1).
    AlphaFeathered,
}

/// Maps world points to view pixels as `(p - origin) * scale` (ADR-T173-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// The world point at the view's top left.
    pub origin: [f32; 2],
    /// View pixels per world unit.
    pub scale: f32,
}

impl Camera {
    /// No pan, no zoom.
    pub const IDENTITY: Self = Self {
        origin: [0.0, 0.0],
        scale: 1.0,
    };

    /// The view position of the world point `p`.
    #[must_use]
    pub fn apply(&self, p: [f32; 2]) -> [f32; 2] {
        [
            (p[0] - self.origin[0]) * self.scale,
            (p[1] - self.origin[1]) * self.scale,
        ]
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// A texture to create: RGBA8, `width × height` texels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureDesc {
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// Sampling filter.
    pub filter: Filter,
}

impl TextureDesc {
    /// Bytes an RGBA8 image of this size takes, `None` on overflow.
    #[must_use]
    pub fn byte_len(&self) -> Option<usize> {
        let texels = usize::try_from(self.width)
            .ok()?
            .checked_mul(usize::try_from(self.height).ok()?)?;
        texels.checked_mul(4)
    }
}

/// A render target to create: an RGBA8 image that can be drawn to and then
/// sampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetDesc {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Samples per pixel; `1` is no multisampling.
    pub samples: u8,
    /// Filter of the texture the target resolves to (ADR-T159-1).
    pub filter: Filter,
}

/// A pipeline to create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipelineDesc {
    /// Blend mode of every draw with this pipeline.
    pub blend: Blend,
}

/// The area a pass draws to: `width × height` logical pixels map to the
/// whole target (origin top left, y down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Width in pixels.
    pub width: f32,
    /// Height in pixels.
    pub height: f32,
}

/// Where the triangles of a draw come from.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry<B> {
    /// Vertices and indices carried by the command.
    Inline {
        /// The vertices.
        vertices: Vec<Vertex>,
        /// Triangle list indices into `vertices`.
        indices: Vec<u32>,
    },
    /// A range of the indices of a buffer.
    Buffer {
        /// The buffer.
        buffer: B,
        /// First index.
        first: u32,
        /// Number of indices.
        count: u32,
    },
}

/// One step of a frame. `B`, `T`, `R` and `P` are the buffer, texture,
/// target and pipeline handles of a [`Gpu`].
#[derive(Debug, Clone, PartialEq)]
pub enum Command<B, T, R, P> {
    /// Starts drawing to `target` (`None`: the window), optionally clearing it.
    BeginPass {
        /// The render target, or the window.
        target: Option<R>,
        /// The pixel area the pass draws in.
        view: View,
        /// Clear colour, `None` keeps the contents.
        clear: Option<Color>,
    },
    /// Sets the camera of the draws that follow in this pass; a pass starts
    /// with [`Camera::IDENTITY`].
    SetCamera(Camera),
    /// Draws triangles with `pipeline`, sampling `texture` if given.
    Draw {
        /// How to blend.
        pipeline: P,
        /// The sampled texture, `None` for untextured.
        texture: Option<T>,
        /// The triangles.
        geometry: Geometry<B>,
    },
    /// Ends the current pass.
    EndPass,
}

/// The command type of a [`Gpu`].
pub type CommandOf<G> =
    Command<<G as Gpu>::Buffer, <G as Gpu>::Texture, <G as Gpu>::Target, <G as Gpu>::Pipeline>;

/// The commands of one frame, in order.
pub struct CommandList<G: Gpu> {
    commands: Vec<CommandOf<G>>,
}

impl<G: Gpu> fmt::Debug for CommandList<G> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandList")
            .field("commands", &self.commands.len())
            .finish()
    }
}

impl<G: Gpu> Default for CommandList<G> {
    fn default() -> Self {
        Self::new()
    }
}

impl<G: Gpu> CommandList<G> {
    /// An empty list.
    #[must_use]
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
        }
    }

    /// Appends `command`.
    pub fn push(&mut self, command: CommandOf<G>) {
        self.commands.push(command);
    }

    /// The commands, oldest first.
    #[must_use]
    pub fn commands(&self) -> &[CommandOf<G>] {
        &self.commands
    }

    /// Number of commands.
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// Whether the list has no command.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Room for commands without reallocating.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.commands.capacity()
    }

    /// Removes every command, keeping the allocation for the next frame.
    pub fn clear(&mut self) {
        self.commands.clear();
    }
}

/// Why a [`Gpu`] call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuError {
    /// The pixel data does not match the size in the description.
    BadPixelData {
        /// Bytes the description asks for.
        expected: usize,
        /// Bytes given.
        got: usize,
    },
    /// A size is zero or too large.
    BadSize,
    /// A command named a handle the interpreter does not know.
    UnknownHandle,
    /// The backend failed; the text is for the log.
    Backend(String),
    /// The device was removed or reset (ADR-T189-2): every handle made
    /// before is unknown now, the calls after this one use a new device.
    DeviceLost,
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadPixelData { expected, got } => {
                write!(f, "pixel data has {got} bytes, expected {expected}")
            }
            Self::BadSize => f.write_str("size is zero or too large"),
            Self::UnknownHandle => f.write_str("unknown resource handle"),
            Self::Backend(text) => write!(f, "gpu backend: {text}"),
            Self::DeviceLost => f.write_str("gpu device lost (removed or reset)"),
        }
    }
}

impl std::error::Error for GpuError {}

/// A graphics backend (ADR-T140-1). The shell is generic over it
/// (`fn run<P: Platform, G: Gpu>`): no trait objects.
pub trait Gpu {
    /// Vertices and indices that live on the GPU.
    type Buffer: Clone;
    /// A sampled RGBA8 image.
    type Texture: Clone;
    /// An image that can be drawn to, then sampled.
    type Target: Clone;
    /// Blend state and shaders.
    type Pipeline: Copy;

    /// Uploads `vertices` and `indices`.
    ///
    /// # Errors
    /// [`GpuError`] if the backend cannot allocate.
    fn create_buffer(
        &mut self,
        vertices: &[Vertex],
        indices: &[u32],
    ) -> Result<Self::Buffer, GpuError>;

    /// Creates a texture from `rgba` (`desc.byte_len()` bytes).
    ///
    /// # Errors
    /// [`GpuError::BadPixelData`] if `rgba` has the wrong length,
    /// [`GpuError::BadSize`] for a zero size.
    fn create_texture(&mut self, desc: TextureDesc, rgba: &[u8])
    -> Result<Self::Texture, GpuError>;

    /// Overwrites the texels of `texture` in `rect`
    /// (`[x, y, width, height]`) with `rgba`.
    ///
    /// # Errors
    /// [`GpuError`] if `rect` does not fit or `rgba` has the wrong length.
    fn write_texture(
        &mut self,
        texture: &Self::Texture,
        rect: [u32; 4],
        rgba: &[u8],
    ) -> Result<(), GpuError>;

    /// Creates a render target.
    ///
    /// # Errors
    /// [`GpuError::BadSize`] for a zero size.
    fn create_target(&mut self, desc: TargetDesc) -> Result<Self::Target, GpuError>;

    /// The texture a later pass samples to read what `target` holds.
    fn target_texture(&self, target: &Self::Target) -> Self::Texture;

    /// Changes the sampling filter of `texture` (a texture of a target
    /// too), ADR-T159-1.
    ///
    /// # Errors
    /// [`GpuError::UnknownHandle`] if the interpreter does not know `texture`.
    fn set_filter(&mut self, texture: &Self::Texture, filter: Filter) -> Result<(), GpuError>;

    /// Reads back the RGBA8 texels of `texture` (`width * height * 4`
    /// bytes) in the order the backend stores them, ADR-T159-1.
    ///
    /// # Errors
    /// [`GpuError::UnknownHandle`] if the interpreter does not know
    /// `texture`; [`GpuError::Backend`] if the read fails.
    fn read_texture(&mut self, texture: &Self::Texture) -> Result<Vec<u8>, GpuError>;

    /// Creates a pipeline.
    fn pipeline(&mut self, desc: PipelineDesc) -> Self::Pipeline;

    /// Executes `list` in order. Nothing of the list survives the call.
    ///
    /// # Errors
    /// [`GpuError`] for an unknown handle or a backend failure.
    fn submit(&mut self, list: &CommandList<Self>) -> Result<(), GpuError>
    where
        Self: Sized;

    /// Whether the device was lost since the last call, which clears it
    /// (ADR-T189-2). The caller then drops every handle it keeps and makes
    /// them again. An interpreter that cannot lose its device keeps the
    /// default, `false`.
    fn take_device_lost(&mut self) -> bool {
        false
    }

    /// Makes the window's image `size` physical pixels large, before the
    /// frame is drawn (ADR-T218-1). An interpreter whose platform owns the
    /// window's surface keeps the default, which does nothing.
    ///
    /// # Errors
    /// [`GpuError::BadSize`] for a zero size, [`GpuError::DeviceLost`] or
    /// [`GpuError::Backend`] if the backend fails.
    fn resize_window(&mut self, _size: (u32, u32)) -> Result<(), GpuError> {
        Ok(())
    }

    /// Shows the drawn frame in the window (ADR-T218-1). An interpreter
    /// whose platform swaps the buffers keeps the default, which does
    /// nothing.
    ///
    /// # Errors
    /// [`GpuError::DeviceLost`] or [`GpuError::Backend`].
    fn present(&mut self) -> Result<(), GpuError> {
        Ok(())
    }

    /// The raw handle that is signalled when the next frame may be drawn
    /// (ADR-T218-1), for the platform to wait on. A device loss changes it.
    /// `None`, the default, if there is none.
    fn frame_latency_handle(&self) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_default_is_identity() {
        assert_eq!(Camera::default(), Camera::IDENTITY);
        assert_eq!(Camera::IDENTITY.apply([3.0, -4.0]), [3.0, -4.0]);
    }

    #[test]
    fn camera_maps_world_to_view_pixels() {
        let camera = Camera {
            origin: [10.0, 20.0],
            scale: 2.0,
        };

        let at = camera.apply([11.0, 25.0]);

        assert!((at[0] - 2.0).abs() < 1e-6);
        assert!((at[1] - 10.0).abs() < 1e-6);
    }

    #[test]
    fn device_lost_displays_its_cause() {
        let text = GpuError::DeviceLost.to_string();

        assert_eq!(text, "gpu device lost (removed or reset)");
    }
}
