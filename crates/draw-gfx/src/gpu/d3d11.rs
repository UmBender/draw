//! The [`Gpu`](super::Gpu) over Direct3D 11 (ADR-T187-1, ADR-T189-1).
//!
//! The pure part (shader table, `HRESULT` mapping, pass constants, options)
//! compiles on every OS, so its tests run on Linux; `D3d11Gpu` and its
//! handles need Windows. A pass into a target flips y, so a target stores
//! its rows bottom first, as on GL. Every Direct3D call is in this file
//! (ADR-T127-2).

#![allow(unsafe_code)]

use super::{Camera, GpuError, View};

/// `DXGI_ERROR_DEVICE_REMOVED`.
const DEVICE_REMOVED: i32 = 0x887A_0005_u32.cast_signed();
/// `DXGI_ERROR_DEVICE_HUNG`.
const DEVICE_HUNG: i32 = 0x887A_0006_u32.cast_signed();
/// `DXGI_ERROR_DEVICE_RESET`.
const DEVICE_RESET: i32 = 0x887A_0007_u32.cast_signed();
/// `DXGI_ERROR_DRIVER_INTERNAL_ERROR`.
const DRIVER_INTERNAL_ERROR: i32 = 0x887A_0020_u32.cast_signed();

/// One compiled shader: its source is `shaders/<stem>.hlsl`, its bytecode
/// `shaders/<stem>.dxbc` (ADR-T189-1).
#[derive(Debug, Clone, Copy)]
pub struct Shader {
    /// File name without the extension: `<name>.<stage>`.
    pub stem: &'static str,
    /// The DXBC `fxc` made of the source.
    pub bytecode: &'static [u8],
}

/// The vertex shader of every pipeline.
pub const VERTEX_SHADER: Shader = Shader {
    stem: "vertex.vs",
    bytecode: include_bytes!("../../shaders/vertex.vs.dxbc"),
};

/// The pixel shader of the alpha and opaque pipelines.
pub const PLAIN_SHADER: Shader = Shader {
    stem: "plain.ps",
    bytecode: include_bytes!("../../shaders/plain.ps.dxbc"),
};

/// The pixel shader of the feathered pipeline (ADR-T173-1).
pub const FEATHERED_SHADER: Shader = Shader {
    stem: "feathered.ps",
    bytecode: include_bytes!("../../shaders/feathered.ps.dxbc"),
};

/// Every shader.
pub const SHADERS: [Shader; 3] = [VERTEX_SHADER, PLAIN_SHADER, FEATHERED_SHADER];

/// Whether `hresult` says the device is gone: removed, hung, reset or a
/// driver failure (ADR-T189-2).
#[must_use]
pub fn is_device_lost(hresult: i32) -> bool {
    let _ = (hresult, DEVICE_REMOVED, DEVICE_HUNG, DEVICE_RESET, DRIVER_INTERNAL_ERROR);
    todo!()
}

/// The error value of `hresult` returned by `call`.
#[must_use]
pub fn error_of(hresult: i32, call: &str) -> GpuError {
    let _ = (hresult, call);
    todo!()
}

/// The constant buffer of a draw: view size, camera origin, camera scale
/// and the y sign (`-1` into a target, `+1` into the window), padded to 32
/// bytes, in the order of `cbuffer Frame` in `vertex.vs.hlsl`.
#[must_use]
pub fn frame_constants(view: View, camera: Camera, target: bool) -> [f32; 8] {
    let _ = (view, camera, target);
    todo!()
}

/// How to make a [`D3d11Gpu`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct D3d11Options {
    /// WARP only, no hardware device.
    pub warp: bool,
    /// Ask for the debug layer; made without it when Windows lacks it.
    pub debug: bool,
}

/// The kind of device a [`D3d11Gpu`] runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adapter {
    /// A GPU driver.
    Hardware,
    /// Microsoft's software rasteriser.
    Warp,
}

#[cfg(windows)]
pub use imp::{D3d11Buffer, D3d11Gpu, D3d11Pipeline, D3d11Target, D3d11Texture};

/// The Windows part: the device, the handles and the interpreter.
#[cfg(windows)]
mod imp {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use windows::Win32::Graphics::Direct3D11::{
        ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11InputLayout,
        ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState,
        ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    };
    use windows::Win32::Graphics::Dxgi::IDXGISwapChain2;

    use super::{Adapter, D3d11Options};
    use crate::gpu::{
        Blend, CommandList, Filter, Gpu, GpuError, PipelineDesc, TargetDesc, TextureDesc, Vertex,
    };

    /// A device and what every draw on it shares.
    #[derive(Debug)]
    struct Device {
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        adapter: Adapter,
        debug: bool,
        max_side: u32,
        vertex: ID3D11VertexShader,
        plain: ID3D11PixelShader,
        feathered: ID3D11PixelShader,
        layout: ID3D11InputLayout,
        constants: ID3D11Buffer,
        alpha: ID3D11BlendState,
        opaque: ID3D11BlendState,
        rasterizer: ID3D11RasterizerState,
        nearest: ID3D11SamplerState,
        linear: ID3D11SamplerState,
        white: ID3D11ShaderResourceView,
        scratch: RefCell<Scratch>,
    }

    /// The dynamic buffers of inline geometry, grown as needed.
    #[derive(Debug, Default)]
    struct Scratch {
        vertices: Option<(ID3D11Buffer, usize)>,
        indices: Option<(ID3D11Buffer, usize)>,
        bytes: Vec<u8>,
    }

    /// A flip-model swap chain and its frame-latency handle, closed on
    /// drop.
    #[derive(Debug)]
    struct SwapChain {
        hwnd: usize,
        chain: IDXGISwapChain2,
        latency: usize,
    }

    /// What `BeginPass { target: None }` draws to: the swap chain's back
    /// buffer, or an off-screen image without a window.
    #[derive(Debug)]
    struct WindowImage {
        texture: ID3D11Texture2D,
        view: ID3D11RenderTargetView,
        size: (u32, u32),
        chain: Option<SwapChain>,
    }

    #[derive(Debug)]
    struct TextureInner {
        owner: u64,
        texture: ID3D11Texture2D,
        view: ID3D11ShaderResourceView,
        width: u32,
        height: u32,
        filter: Cell<Filter>,
    }

    #[derive(Debug)]
    struct BufferInner {
        owner: u64,
        vertices: Option<ID3D11Buffer>,
        indices: Option<ID3D11Buffer>,
        count: u32,
    }

    #[derive(Debug)]
    struct TargetInner {
        owner: u64,
        texture: D3d11Texture,
        view: ID3D11RenderTargetView,
        msaa: Option<(ID3D11Texture2D, ID3D11RenderTargetView)>,
    }

    /// Vertices and indices on the GPU.
    #[derive(Debug, Clone)]
    pub struct D3d11Buffer(Rc<BufferInner>);

    /// A sampled RGBA8 image.
    #[derive(Debug, Clone)]
    pub struct D3d11Texture(Rc<TextureInner>);

    /// A render target.
    #[derive(Debug, Clone)]
    pub struct D3d11Target(Rc<TargetInner>);

    /// A blend state with its pixel shader.
    #[derive(Debug, Clone, Copy)]
    pub struct D3d11Pipeline {
        owner: u64,
        blend: Blend,
    }

    /// The interpreter of the [`Gpu`] trait over Direct3D 11.
    #[derive(Debug)]
    pub struct D3d11Gpu {
        options: D3d11Options,
        id: u64,
        device: Device,
        window: WindowImage,
        lost: bool,
        simulated_loss: bool,
    }

    impl D3d11Gpu {
        /// A device with no window: `BeginPass { target: None }` draws to
        /// an off-screen image of [`D3d11Gpu::window_size`].
        ///
        /// # Errors
        /// [`GpuError::Backend`] if no device can be made.
        pub fn new(options: D3d11Options) -> Result<Self, GpuError> {
            let _ = options;
            todo!()
        }

        /// A device presenting to the window `hwnd` (the raw `HWND` of
        /// `Win32Platform::handle`) of `size` physical pixels.
        ///
        /// # Errors
        /// [`GpuError::Backend`] if the device or the swap chain fails.
        pub fn for_window(hwnd: usize, size: (u32, u32), options: D3d11Options) -> Result<Self, GpuError> {
            let _ = (hwnd, size, options);
            todo!()
        }

        /// The kind of device.
        #[must_use]
        pub fn adapter(&self) -> Adapter {
            todo!()
        }

        /// Whether the debug layer is on.
        #[must_use]
        pub fn debug_layer(&self) -> bool {
            todo!()
        }

        /// The errors the debug layer stored since the last call; none
        /// without the debug layer.
        pub fn debug_errors(&mut self) -> Vec<String> {
            todo!()
        }

        /// The window's size in physical pixels.
        #[must_use]
        pub fn window_size(&self) -> (u32, u32) {
            todo!()
        }

        /// Resizes the swap chain (or the off-screen window) to `size`.
        ///
        /// # Errors
        /// [`GpuError::BadSize`] for a zero size, [`GpuError::DeviceLost`]
        /// or [`GpuError::Backend`] if Direct3D fails.
        pub fn set_window_size(&mut self, size: (u32, u32)) -> Result<(), GpuError> {
            let _ = size;
            todo!()
        }

        /// Reads the window's image back, rows from the top.
        ///
        /// # Errors
        /// [`GpuError::DeviceLost`] or [`GpuError::Backend`].
        pub fn read_window(&mut self) -> Result<Vec<u8>, GpuError> {
            todo!()
        }

        /// Presents the window's image; nothing without a window.
        ///
        /// # Errors
        /// [`GpuError::DeviceLost`] or [`GpuError::Backend`].
        pub fn present(&mut self) -> Result<(), GpuError> {
            todo!()
        }

        /// The swap chain's frame-latency waitable object, as its raw
        /// `HANDLE` value, valid while `self` lives and until a device
        /// loss (ask again after one); `None` without a window.
        #[must_use]
        pub fn frame_latency_handle(&self) -> Option<usize> {
            todo!()
        }

        /// The swap chain's maximum frame latency; `None` without a window.
        #[must_use]
        pub fn maximum_frame_latency(&self) -> Option<u32> {
            todo!()
        }

        /// Makes the next call go through the device-loss path, for tests:
        /// Windows has no call that removes a Direct3D 11 device.
        pub fn simulate_device_loss(&mut self) {
            self.simulated_loss = true;
        }
    }

    impl Gpu for D3d11Gpu {
        type Buffer = D3d11Buffer;
        type Texture = D3d11Texture;
        type Target = D3d11Target;
        type Pipeline = D3d11Pipeline;

        fn create_buffer(&mut self, vertices: &[Vertex], indices: &[u32]) -> Result<D3d11Buffer, GpuError> {
            let _ = (vertices, indices);
            todo!()
        }

        fn create_texture(&mut self, desc: TextureDesc, rgba: &[u8]) -> Result<D3d11Texture, GpuError> {
            let _ = (desc, rgba);
            todo!()
        }

        fn write_texture(&mut self, texture: &D3d11Texture, rect: [u32; 4], rgba: &[u8]) -> Result<(), GpuError> {
            let _ = (texture, rect, rgba);
            todo!()
        }

        fn create_target(&mut self, desc: TargetDesc) -> Result<D3d11Target, GpuError> {
            let _ = desc;
            todo!()
        }

        fn target_texture(&self, target: &D3d11Target) -> D3d11Texture {
            target.0.texture.clone()
        }

        fn set_filter(&mut self, texture: &D3d11Texture, filter: Filter) -> Result<(), GpuError> {
            let _ = (texture, filter);
            todo!()
        }

        fn read_texture(&mut self, texture: &D3d11Texture) -> Result<Vec<u8>, GpuError> {
            let _ = texture;
            todo!()
        }

        fn pipeline(&mut self, desc: PipelineDesc) -> D3d11Pipeline {
            let _ = desc;
            todo!()
        }

        fn submit(&mut self, list: &CommandList<Self>) -> Result<(), GpuError> {
            let _ = list;
            todo!()
        }

        fn take_device_lost(&mut self) -> bool {
            std::mem::take(&mut self.lost)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{Camera, GpuError, View};

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn device_removed_hresults_map_to_device_lost() {
        let lost = [0x887A_0005_u32, 0x887A_0006, 0x887A_0007, 0x887A_0020];
        let out_of_memory = 0x8007_000E_u32.cast_signed();

        for code in lost.map(u32::cast_signed) {
            assert!(is_device_lost(code), "{code:#x}");
            assert_eq!(error_of(code, "Present"), GpuError::DeviceLost);
        }
        assert!(!is_device_lost(out_of_memory));
        assert_eq!(
            error_of(out_of_memory, "CreateTexture2D"),
            GpuError::Backend("CreateTexture2D: HRESULT 0x8007000E".to_owned())
        );
    }

    #[test]
    fn target_passes_flip_y() {
        let view = View {
            width: 8.0,
            height: 4.0,
        };
        let camera = Camera {
            origin: [1.0, 2.0],
            scale: 3.0,
        };

        let constants = frame_constants(view, camera, true);

        assert!(close(
            &constants,
            &[8.0, 4.0, 1.0, 2.0, 3.0, -1.0, 0.0, 0.0]
        ));
    }

    #[test]
    fn window_passes_do_not_flip() {
        let view = View {
            width: 8.0,
            height: 4.0,
        };

        let constants = frame_constants(view, Camera::IDENTITY, false);

        assert!(close(
            &constants,
            &[8.0, 4.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0]
        ));
    }

    #[test]
    fn shader_table_names_every_hlsl_file() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_suffix(".hlsl").map(str::to_owned)
            })
            .collect();
        on_disk.sort();

        let mut named: Vec<String> = SHADERS.iter().map(|s| s.stem.to_owned()).collect();
        named.sort();

        assert_eq!(named, on_disk);
        for shader in SHADERS {
            let bytecode = dir.join(format!("{}.dxbc", shader.stem));
            assert!(bytecode.is_file(), "{} is not checked in", bytecode.display());
        }
    }
}
