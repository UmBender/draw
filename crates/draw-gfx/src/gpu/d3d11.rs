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
    [
        DEVICE_REMOVED,
        DEVICE_HUNG,
        DEVICE_RESET,
        DRIVER_INTERNAL_ERROR,
    ]
    .contains(&hresult)
}

/// The error value of `hresult` returned by `call`.
#[must_use]
pub fn error_of(hresult: i32, call: &str) -> GpuError {
    if is_device_lost(hresult) {
        GpuError::DeviceLost
    } else {
        GpuError::Backend(format!("{call}: HRESULT 0x{:08X}", hresult.cast_unsigned()))
    }
}

/// The constant buffer of a draw: view size, camera origin, camera scale
/// and the y sign (`-1` into a target, `+1` into the window), padded to 32
/// bytes, in the order of `cbuffer Frame` in `vertex.vs.hlsl`.
#[must_use]
pub fn frame_constants(view: View, camera: Camera, target: bool) -> [f32; 8] {
    let flip = if target { -1.0 } else { 1.0 };
    [
        view.width,
        view.height,
        camera.origin[0],
        camera.origin[1],
        camera.scale,
        flip,
        0.0,
        0.0,
    ]
}

/// How to make a `D3d11Gpu` (Windows only).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct D3d11Options {
    /// WARP only, no hardware device.
    pub warp: bool,
    /// Ask for the debug layer; made without it when Windows lacks it.
    pub debug: bool,
}

/// The kind of device a `D3d11Gpu` runs on.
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
    use std::ffi::c_void;
    use std::ptr::from_ref;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE, HMODULE, HWND};
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
        D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_FLAG, D3D11_BIND_INDEX_BUFFER,
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_VERTEX_BUFFER,
        D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
        D3D11_BLEND_SRC_ALPHA, D3D11_BOX, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL,
        D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_READ, D3D11_CPU_ACCESS_WRITE,
        D3D11_CREATE_DEVICE_DEBUG, D3D11_CREATE_DEVICE_FLAG, D3D11_CULL_NONE, D3D11_FILL_SOLID,
        D3D11_FILTER, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_FILTER_MIN_MAG_MIP_POINT,
        D3D11_INPUT_ELEMENT_DESC, D3D11_INPUT_PER_VERTEX_DATA, D3D11_MAP_READ,
        D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_MESSAGE,
        D3D11_MESSAGE_SEVERITY_CORRUPTION, D3D11_MESSAGE_SEVERITY_ERROR, D3D11_RASTERIZER_DESC,
        D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
        D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_USAGE_IMMUTABLE, D3D11_USAGE_STAGING,
        D3D11_VIEWPORT, D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device,
        ID3D11DeviceContext, ID3D11InfoQueue, ID3D11InputLayout, ID3D11PixelShader,
        ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState,
        ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_ALPHA_MODE_UNSPECIFIED, DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32_UINT,
        DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
    };
    use windows::Win32::Graphics::Dxgi::{
        DXGI_MWA_NO_ALT_ENTER, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
        DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_DISCARD,
        DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISwapChain2,
    };
    use windows::core::{Interface, PCSTR, s};

    use super::{
        Adapter, D3d11Options, FEATHERED_SHADER, PLAIN_SHADER, VERTEX_SHADER, error_of,
        frame_constants, is_device_lost,
    };
    use crate::gpu::{
        Blend, Camera, Color, Command, CommandList, Filter, Geometry, Gpu, GpuError, PipelineDesc,
        TargetDesc, TextureDesc, Vertex, View,
    };

    /// The format of every texture, target and back buffer.
    const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

    /// Bytes of one vertex: position, uv, colour (as `gl.rs`).
    const STRIDE: u32 = 20;

    static NEXT_ID: AtomicU64 = AtomicU64::new(1);

    fn next_id() -> u64 {
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    }

    /// Why a step failed: an error value of the trait, or a Direct3D call.
    #[derive(Debug)]
    enum Fault {
        Gpu(GpuError),
        Call(&'static str, windows::core::Error),
    }

    impl From<GpuError> for Fault {
        fn from(error: GpuError) -> Self {
            Self::Gpu(error)
        }
    }

    type Done<T> = Result<T, Fault>;

    /// Names the Direct3D call of an error.
    fn at(call: &'static str) -> impl FnOnce(windows::core::Error) -> Fault {
        move |error| Fault::Call(call, error)
    }

    /// The value a call left in its out-parameter.
    fn made<T>(value: Option<T>, call: &'static str) -> Done<T> {
        value.ok_or_else(|| Fault::Call(call, E_FAIL.into()))
    }

    /// A fault as an error value, with no device to make again.
    fn plain(fault: Fault) -> GpuError {
        match fault {
            Fault::Gpu(error) => error,
            Fault::Call(call, error) => error_of(error.code().0, call),
        }
    }

    fn bind(flags: &[D3D11_BIND_FLAG]) -> u32 {
        flags
            .iter()
            .fold(0, |all, flag| all | flag.0.cast_unsigned())
    }

    fn hwnd_from(raw: usize) -> HWND {
        HWND(std::ptr::with_exposed_provenance_mut::<c_void>(raw))
    }

    fn handle_from(raw: usize) -> HANDLE {
        HANDLE(std::ptr::with_exposed_provenance_mut::<c_void>(raw))
    }

    /// The vertices as the bytes of the vertex buffer: two `f32` position,
    /// two `f32` uv, four colour bytes, native endian.
    fn encode_vertices(vertices: &[Vertex], out: &mut Vec<u8>) {
        out.clear();
        out.reserve(vertices.len() * STRIDE as usize);
        for v in vertices {
            for value in [v.pos[0], v.pos[1], v.uv[0], v.uv[1]] {
                out.extend_from_slice(&value.to_ne_bytes());
            }
            out.extend_from_slice(&v.color);
        }
    }

    fn encode_indices(indices: &[u32], out: &mut Vec<u8>) {
        out.clear();
        out.reserve(indices.len() * 4);
        for index in indices {
            out.extend_from_slice(&index.to_ne_bytes());
        }
    }

    fn indices_in_range(indices: &[u32], vertices: usize) -> bool {
        indices
            .iter()
            .all(|&i| usize::try_from(i).is_ok_and(|i| i < vertices))
    }

    fn byte_width(len: usize) -> Done<u32> {
        u32::try_from(len).map_err(|_| Fault::Gpu(GpuError::BadSize))
    }

    fn create_device(
        kind: D3D_DRIVER_TYPE,
        debug: bool,
    ) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
        let levels = [
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_10_1,
            D3D_FEATURE_LEVEL_10_0,
        ];
        let flags = if debug {
            D3D11_CREATE_DEVICE_DEBUG
        } else {
            D3D11_CREATE_DEVICE_FLAG(0)
        };
        let mut device = None;
        let mut context = None;
        // TEST: d3d11_creates_a_device_or_warp
        // SAFETY: the feature levels and the out-parameters are live locals
        // for the whole call; no adapter and no software module are given.
        unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )
        }?;
        match (device, context) {
            (Some(device), Some(context)) => Ok((device, context)),
            _ => Err(E_FAIL.into()),
        }
    }

    fn new_buffer(
        device: &ID3D11Device,
        desc: &D3D11_BUFFER_DESC,
        data: Option<&[u8]>,
    ) -> Done<ID3D11Buffer> {
        let init = data.map(|bytes| D3D11_SUBRESOURCE_DATA {
            pSysMem: bytes.as_ptr().cast(),
            SysMemPitch: 0,
            SysMemSlicePitch: 0,
        });
        let mut buffer = None;
        // TEST: d3d11_buffer_geometry_matches_inline
        // SAFETY: `desc`, the initial data (whose bytes outlive the call
        // and hold `ByteWidth` bytes) and the out-parameter are live.
        unsafe { device.CreateBuffer(desc, init.as_ref().map(from_ref), Some(&raw mut buffer)) }
            .map_err(at("CreateBuffer"))?;
        made(buffer, "CreateBuffer")
    }

    /// An RGBA8 texture of `samples` per pixel, filled with `data` (rows
    /// of `width * 4` bytes) when given.
    fn new_texture(
        device: &ID3D11Device,
        size: (u32, u32),
        samples: u32,
        bind_flags: u32,
        data: Option<&[u8]>,
    ) -> Done<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: samples,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind_flags,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = data.map(|bytes| D3D11_SUBRESOURCE_DATA {
            pSysMem: bytes.as_ptr().cast(),
            SysMemPitch: size.0 * 4,
            SysMemSlicePitch: 0,
        });
        let mut texture = None;
        // TEST: d3d11_texture_write_and_read_back_round_trip
        // SAFETY: `desc`, the initial data (whose bytes outlive the call and
        // hold `height` rows of `width * 4` bytes, checked by the caller)
        // and the out-parameter are live.
        unsafe {
            device.CreateTexture2D(
                &raw const desc,
                init.as_ref().map(from_ref),
                Some(&raw mut texture),
            )
        }
        .map_err(at("CreateTexture2D"))?;
        made(texture, "CreateTexture2D")
    }

    fn shader_view(
        device: &ID3D11Device,
        texture: &ID3D11Texture2D,
    ) -> Done<ID3D11ShaderResourceView> {
        let mut view = None;
        // TEST: d3d11_texture_write_and_read_back_round_trip
        // SAFETY: `texture` is a live texture of `device`; the out-parameter
        // is a live local.
        unsafe { device.CreateShaderResourceView(texture, None, Some(&raw mut view)) }
            .map_err(at("CreateShaderResourceView"))?;
        made(view, "CreateShaderResourceView")
    }

    fn target_view(
        device: &ID3D11Device,
        texture: &ID3D11Texture2D,
    ) -> Done<ID3D11RenderTargetView> {
        let mut view = None;
        // TEST: d3d11_target_texture_reads_what_was_drawn
        // SAFETY: `texture` is a live render-target texture of `device`;
        // the out-parameter is a live local.
        unsafe { device.CreateRenderTargetView(texture, None, Some(&raw mut view)) }
            .map_err(at("CreateRenderTargetView"))?;
        made(view, "CreateRenderTargetView")
    }

    fn blend_state(device: &ID3D11Device, enable: bool) -> Done<ID3D11BlendState> {
        let mut desc = D3D11_BLEND_DESC::default();
        desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: enable.into(),
            SrcBlend: D3D11_BLEND_SRC_ALPHA,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let mut state = None;
        // TEST: d3d11_target_texture_reads_what_was_drawn
        // SAFETY: `desc` and the out-parameter are live locals.
        unsafe { device.CreateBlendState(&raw const desc, Some(&raw mut state)) }
            .map_err(at("CreateBlendState"))?;
        made(state, "CreateBlendState")
    }

    fn sampler(device: &ID3D11Device, filter: D3D11_FILTER) -> Done<ID3D11SamplerState> {
        let desc = D3D11_SAMPLER_DESC {
            Filter: filter,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MipLODBias: 0.0,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            BorderColor: [0.0; 4],
            MinLOD: 0.0,
            MaxLOD: f32::MAX,
        };
        let mut state = None;
        // TEST: d3d11_target_texture_reads_what_was_drawn
        // SAFETY: `desc` and the out-parameter are live locals.
        unsafe { device.CreateSamplerState(&raw const desc, Some(&raw mut state)) }
            .map_err(at("CreateSamplerState"))?;
        made(state, "CreateSamplerState")
    }

    fn element(name: PCSTR, format: DXGI_FORMAT, offset: u32) -> D3D11_INPUT_ELEMENT_DESC {
        D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            SemanticIndex: 0,
            Format: format,
            InputSlot: 0,
            AlignedByteOffset: offset,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            InstanceDataStepRate: 0,
        }
    }

    /// A device and what every draw on it shares.
    #[derive(Debug)]
    struct Device {
        d3d: ID3D11Device,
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

    impl Device {
        /// Hardware first, then WARP (WARP only when asked); with the debug
        /// layer when asked and Windows has it.
        fn new(options: D3d11Options) -> Result<Self, GpuError> {
            let kinds: &[(D3D_DRIVER_TYPE, Adapter)] = if options.warp {
                &[(D3D_DRIVER_TYPE_WARP, Adapter::Warp)]
            } else {
                &[
                    (D3D_DRIVER_TYPE_HARDWARE, Adapter::Hardware),
                    (D3D_DRIVER_TYPE_WARP, Adapter::Warp),
                ]
            };
            let layers: &[bool] = if options.debug {
                &[true, false]
            } else {
                &[false]
            };
            let mut last = None;
            for &(kind, adapter) in kinds {
                for &debug in layers {
                    match create_device(kind, debug) {
                        Ok((device, context)) => {
                            return Self::with(device, context, adapter, debug).map_err(plain);
                        }
                        Err(error) => last = Some(error),
                    }
                }
            }
            Err(GpuError::Backend(format!(
                "D3D11CreateDevice: {}",
                last.map_or_else(String::new, |e| e.to_string())
            )))
        }

        fn with(
            device: ID3D11Device,
            context: ID3D11DeviceContext,
            adapter: Adapter,
            debug: bool,
        ) -> Done<Self> {
            // TEST: d3d11_creates_a_device_or_warp
            // SAFETY: a plain query of a live device.
            let level = unsafe { device.GetFeatureLevel() };
            let max_side = if level.0 >= D3D_FEATURE_LEVEL_11_0.0 {
                16_384
            } else {
                8_192
            };
            let elements = [
                element(s!("POSITION"), DXGI_FORMAT_R32G32_FLOAT, 0),
                element(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 8),
                element(s!("COLOR"), FORMAT, 16),
            ];
            let (mut vertex, mut plain, mut feathered, mut layout) = (None, None, None, None);
            // TEST: d3d11_target_texture_reads_what_was_drawn
            // SAFETY: the bytecode is DXBC made by fxc from the sources
            // (checked by hlsl_bytecode_matches_the_sources); the element
            // names are static strings; the out-parameters are live locals.
            unsafe {
                device
                    .CreateVertexShader(VERTEX_SHADER.bytecode, None, Some(&raw mut vertex))
                    .map_err(at("CreateVertexShader"))?;
                device
                    .CreatePixelShader(PLAIN_SHADER.bytecode, None, Some(&raw mut plain))
                    .map_err(at("CreatePixelShader"))?;
                device
                    .CreatePixelShader(FEATHERED_SHADER.bytecode, None, Some(&raw mut feathered))
                    .map_err(at("CreatePixelShader"))?;
                device
                    .CreateInputLayout(&elements, VERTEX_SHADER.bytecode, Some(&raw mut layout))
                    .map_err(at("CreateInputLayout"))?;
            }
            let constants = new_buffer(
                &device,
                &D3D11_BUFFER_DESC {
                    ByteWidth: 32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: bind(&[D3D11_BIND_CONSTANT_BUFFER]),
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                    StructureByteStride: 0,
                },
                None,
            )?;
            let raster = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                FrontCounterClockwise: false.into(),
                DepthBias: 0,
                DepthBiasClamp: 0.0,
                SlopeScaledDepthBias: 0.0,
                DepthClipEnable: true.into(),
                ScissorEnable: false.into(),
                MultisampleEnable: false.into(),
                AntialiasedLineEnable: false.into(),
            };
            let mut rasterizer = None;
            // TEST: d3d11_target_texture_reads_what_was_drawn
            // SAFETY: `raster` and the out-parameter are live locals.
            unsafe { device.CreateRasterizerState(&raw const raster, Some(&raw mut rasterizer)) }
                .map_err(at("CreateRasterizerState"))?;
            let white = new_texture(
                &device,
                (1, 1),
                1,
                bind(&[D3D11_BIND_SHADER_RESOURCE]),
                Some(&[255; 4]),
            )?;
            Ok(Self {
                alpha: blend_state(&device, true)?,
                opaque: blend_state(&device, false)?,
                nearest: sampler(&device, D3D11_FILTER_MIN_MAG_MIP_POINT)?,
                linear: sampler(&device, D3D11_FILTER_MIN_MAG_MIP_LINEAR)?,
                white: shader_view(&device, &white)?,
                vertex: made(vertex, "CreateVertexShader")?,
                plain: made(plain, "CreatePixelShader")?,
                feathered: made(feathered, "CreatePixelShader")?,
                layout: made(layout, "CreateInputLayout")?,
                rasterizer: made(rasterizer, "CreateRasterizerState")?,
                constants,
                d3d: device,
                context,
                adapter,
                debug,
                max_side,
                scratch: RefCell::new(Scratch::default()),
            })
        }

        /// Writes `bytes` into the dynamic buffer of `slot`, made or grown
        /// as needed.
        fn upload(
            &self,
            slot: &mut Option<(ID3D11Buffer, usize)>,
            flag: D3D11_BIND_FLAG,
            bytes: &[u8],
        ) -> Done<ID3D11Buffer> {
            let need = bytes.len().max(4);
            let buffer = if let Some((buffer, _)) = slot.as_ref().filter(|(_, room)| *room >= need)
            {
                buffer.clone()
            } else {
                let room = need.next_power_of_two();
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: byte_width(room)?,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: bind(&[flag]),
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0.cast_unsigned(),
                    MiscFlags: 0,
                    StructureByteStride: 0,
                };
                let buffer = new_buffer(&self.d3d, &desc, None)?;
                *slot = Some((buffer.clone(), room));
                buffer
            };
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // TEST: d3d11_buffer_geometry_matches_inline
            // SAFETY: `buffer` is a dynamic buffer of this device with room
            // for `bytes`; the mapping is written once and unmapped before
            // any other use of the buffer.
            unsafe {
                self.context
                    .Map(
                        &buffer,
                        0,
                        D3D11_MAP_WRITE_DISCARD,
                        0,
                        Some(&raw mut mapped),
                    )
                    .map_err(at("Map"))?;
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    mapped.pData.cast::<u8>(),
                    bytes.len(),
                );
                self.context.Unmap(&buffer, 0);
            }
            Ok(buffer)
        }

        /// The texels of `texture` (`size`, one sample) in the order it
        /// stores them, through a staging copy.
        fn read(&self, texture: &ID3D11Texture2D, size: (u32, u32)) -> Done<Vec<u8>> {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0.cast_unsigned(),
                MiscFlags: 0,
            };
            let mut staging = None;
            // TEST: d3d11_texture_write_and_read_back_round_trip
            // SAFETY: `desc` and the out-parameter are live locals.
            unsafe {
                self.d3d
                    .CreateTexture2D(&raw const desc, None, Some(&raw mut staging))
            }
            .map_err(at("CreateTexture2D"))?;
            let staging = made(staging, "CreateTexture2D")?;
            let row = size.0 as usize * 4;
            let mut out = Vec::with_capacity(row * size.1 as usize);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // TEST: d3d11_texture_write_and_read_back_round_trip
            // SAFETY: both textures have the same size and format; the
            // mapping holds `height` rows of `RowPitch >= width * 4` bytes
            // and is read only before `Unmap`.
            unsafe {
                self.context.CopyResource(&staging, texture);
                self.context
                    .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
                    .map_err(at("Map"))?;
                let base = mapped.pData.cast::<u8>().cast_const();
                for y in 0..size.1 as usize {
                    let line =
                        std::slice::from_raw_parts(base.add(y * mapped.RowPitch as usize), row);
                    out.extend_from_slice(line);
                }
                self.context.Unmap(&staging, 0);
            }
            Ok(out)
        }

        /// The largest sample count up to `asked` the device supports.
        fn samples(&self, asked: u8) -> u32 {
            let mut samples = u32::from(asked.max(1));
            while samples > 1 {
                // TEST: d3d11_msaa_target_resolves
                // SAFETY: a plain query of a live device.
                let levels = unsafe { self.d3d.CheckMultisampleQualityLevels(FORMAT, samples) };
                if levels.is_ok_and(|levels| levels > 0) {
                    break;
                }
                samples -= 1;
            }
            samples
        }

        /// Drops every binding, so no view is held by the context.
        fn unbind(&self) {
            // TEST: d3d11_target_texture_reads_what_was_drawn
            // SAFETY: clearing bindings of a live context.
            unsafe {
                self.context.OMSetRenderTargets(None, None);
                self.context.PSSetShaderResources(0, Some(&[None]));
            }
        }
    }

    /// A flip-model swap chain and its frame-latency handle, closed on
    /// drop.
    #[derive(Debug)]
    struct SwapChain {
        hwnd: usize,
        chain: IDXGISwapChain2,
        latency: usize,
    }

    impl SwapChain {
        fn new(device: &Device, hwnd: usize, size: (u32, u32)) -> Done<Self> {
            let dxgi: IDXGIDevice = device.d3d.cast().map_err(at("IDXGIDevice"))?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: FORMAT,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_UNSPECIFIED,
                Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
                    .0
                    .cast_unsigned(),
            };
            let window = hwnd_from(hwnd);
            // TEST: d3d11_swap_chain_presents_and_resizes
            // SAFETY: `window` is the caller's live window; `desc` is a live
            // local; the objects are of this device.
            let chain = unsafe {
                let adapter = dxgi.GetAdapter().map_err(at("GetAdapter"))?;
                let factory: IDXGIFactory2 = adapter.GetParent().map_err(at("GetParent"))?;
                let chain = factory
                    .CreateSwapChainForHwnd(&device.d3d, window, &raw const desc, None, None)
                    .map_err(at("CreateSwapChainForHwnd"))?;
                let _ = factory.MakeWindowAssociation(window, DXGI_MWA_NO_ALT_ENTER);
                chain
            };
            let chain: IDXGISwapChain2 = chain.cast().map_err(at("IDXGISwapChain2"))?;
            // TEST: d3d11_frame_latency_wait_paces_frames
            // SAFETY: the swap chain was made with the waitable flag; the
            // handle returned is owned by the `SwapChain` and closed once.
            let latency = unsafe {
                chain
                    .SetMaximumFrameLatency(1)
                    .map_err(at("SetMaximumFrameLatency"))?;
                chain.GetFrameLatencyWaitableObject()
            };
            Ok(Self {
                hwnd,
                chain,
                latency: latency.0.expose_provenance(),
            })
        }

        fn back_buffer(&self, device: &Device) -> Done<(ID3D11Texture2D, ID3D11RenderTargetView)> {
            // TEST: d3d11_swap_chain_presents_and_resizes
            // SAFETY: buffer 0 of a flip-model chain is its back buffer.
            let texture: ID3D11Texture2D =
                unsafe { self.chain.GetBuffer(0) }.map_err(at("GetBuffer"))?;
            let view = target_view(&device.d3d, &texture)?;
            Ok((texture, view))
        }
    }

    impl Drop for SwapChain {
        fn drop(&mut self) {
            // TEST: d3d11_frame_latency_wait_paces_frames
            // SAFETY: the handle came from `GetFrameLatencyWaitableObject`,
            // is owned by `self` and is closed exactly once.
            let _ = unsafe { CloseHandle(handle_from(self.latency)) };
        }
    }

    /// What `BeginPass { target: None }` draws to: the swap chain's back
    /// buffer, or an off-screen image without a window.
    #[derive(Debug)]
    struct WindowImage {
        image: Option<(ID3D11Texture2D, ID3D11RenderTargetView)>,
        size: (u32, u32),
        chain: Option<SwapChain>,
    }

    impl WindowImage {
        fn offscreen(device: &Device, size: (u32, u32)) -> Done<Self> {
            let mut window = Self {
                image: None,
                size,
                chain: None,
            };
            window.resize(device, size)?;
            Ok(window)
        }

        fn swap(device: &Device, hwnd: usize, size: (u32, u32)) -> Done<Self> {
            let chain = SwapChain::new(device, hwnd, size)?;
            let image = chain.back_buffer(device)?;
            Ok(Self {
                image: Some(image),
                size,
                chain: Some(chain),
            })
        }

        fn image(&self) -> Done<&(ID3D11Texture2D, ID3D11RenderTargetView)> {
            self.image
                .as_ref()
                .ok_or_else(|| Fault::Gpu(GpuError::Backend("the window has no image".to_owned())))
        }

        fn resize(&mut self, device: &Device, size: (u32, u32)) -> Done<()> {
            self.image = None;
            device.unbind();
            if let Some(chain) = &self.chain {
                // TEST: d3d11_swap_chain_presents_and_resizes
                // SAFETY: no view of the back buffers is held: the image
                // was dropped and the context's bindings cleared.
                unsafe {
                    device.context.ClearState();
                    device.context.Flush();
                    chain
                        .chain
                        .ResizeBuffers(
                            0,
                            size.0,
                            size.1,
                            DXGI_FORMAT_UNKNOWN,
                            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                        )
                        .map_err(at("ResizeBuffers"))?;
                }
                self.image = Some(chain.back_buffer(device)?);
            } else {
                let texture = new_texture(
                    &device.d3d,
                    size,
                    1,
                    bind(&[D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE]),
                    None,
                )?;
                let view = target_view(&device.d3d, &texture)?;
                self.image = Some((texture, view));
            }
            self.size = size;
            Ok(())
        }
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

    /// The open pass of a list.
    struct Pass {
        target: Option<D3d11Target>,
        view: View,
        camera: Camera,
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
            let device = Device::new(options)?;
            let window = WindowImage::offscreen(&device, (1, 1)).map_err(plain)?;
            Ok(Self {
                options,
                id: next_id(),
                device,
                window,
                lost: false,
                simulated_loss: false,
            })
        }

        /// A device presenting to the window `hwnd` (the raw `HWND` of
        /// `Win32Platform::handle`) of `size` physical pixels.
        ///
        /// # Errors
        /// [`GpuError::BadSize`] for a zero size, [`GpuError::Backend`] if
        /// the device or the swap chain fails.
        pub fn for_window(
            hwnd: usize,
            size: (u32, u32),
            options: D3d11Options,
        ) -> Result<Self, GpuError> {
            if size.0 == 0 || size.1 == 0 {
                return Err(GpuError::BadSize);
            }
            let device = Device::new(options)?;
            let window = WindowImage::swap(&device, hwnd, size).map_err(plain)?;
            Ok(Self {
                options,
                id: next_id(),
                device,
                window,
                lost: false,
                simulated_loss: false,
            })
        }

        /// The kind of device.
        #[must_use]
        pub fn adapter(&self) -> Adapter {
            self.device.adapter
        }

        /// Whether the debug layer is on.
        #[must_use]
        pub fn debug_layer(&self) -> bool {
            self.device.debug
        }

        /// The errors the debug layer stored since the last call; none
        /// without the debug layer.
        pub fn debug_errors(&mut self) -> Vec<String> {
            if !self.device.debug {
                return Vec::new();
            }
            let Ok(queue) = self.device.d3d.cast::<ID3D11InfoQueue>() else {
                return Vec::new();
            };
            let mut found = Vec::new();
            // TEST: d3d11_debug_layer_finds_no_errors
            // SAFETY: a plain query of the device's live info queue.
            let count = unsafe { queue.GetNumStoredMessages() };
            for index in 0..count {
                let mut length = 0usize;
                // TEST: d3d11_debug_layer_finds_no_errors
                // SAFETY: asks only for the size; `length` is a live local.
                if unsafe { queue.GetMessage(index, None, &raw mut length) }.is_err() {
                    continue;
                }
                // `u64` storage keeps the message aligned for its pointers.
                let mut storage = vec![0u64; length.div_ceil(8).max(1)];
                let message = storage.as_mut_ptr().cast::<D3D11_MESSAGE>();
                // TEST: d3d11_debug_layer_finds_no_errors
                // SAFETY: `storage` holds at least `length` bytes, aligned
                // for `D3D11_MESSAGE`; the description points into it and is
                // read while `storage` lives.
                let text = unsafe {
                    if queue
                        .GetMessage(index, Some(message), &raw mut length)
                        .is_err()
                    {
                        continue;
                    }
                    let message = &*message;
                    let severe = message.Severity == D3D11_MESSAGE_SEVERITY_ERROR
                        || message.Severity == D3D11_MESSAGE_SEVERITY_CORRUPTION;
                    severe.then(|| {
                        let bytes = std::slice::from_raw_parts(
                            message.pDescription.cast::<u8>(),
                            message.DescriptionByteLength,
                        );
                        String::from_utf8_lossy(bytes)
                            .trim_end_matches('\0')
                            .to_owned()
                    })
                };
                found.extend(text);
            }
            // TEST: d3d11_debug_layer_finds_no_errors
            // SAFETY: clears the live queue's messages.
            unsafe { queue.ClearStoredMessages() };
            found
        }

        /// The window's size in physical pixels.
        #[must_use]
        pub fn window_size(&self) -> (u32, u32) {
            self.window.size
        }

        /// Resizes the swap chain (or the off-screen window) to `size`.
        ///
        /// # Errors
        /// [`GpuError::BadSize`] for a zero size, [`GpuError::DeviceLost`]
        /// or [`GpuError::Backend`] if Direct3D fails.
        pub fn set_window_size(&mut self, size: (u32, u32)) -> Result<(), GpuError> {
            self.check_loss()?;
            if size.0 == 0 || size.1 == 0 {
                return Err(GpuError::BadSize);
            }
            if size == self.window.size && self.window.image.is_some() {
                return Ok(());
            }
            let result = self.window.resize(&self.device, size);
            self.settle(result)
        }

        /// Reads the window's image back, rows from the top.
        ///
        /// # Errors
        /// [`GpuError::DeviceLost`] or [`GpuError::Backend`].
        pub fn read_window(&mut self) -> Result<Vec<u8>, GpuError> {
            self.check_loss()?;
            let result = self
                .window
                .image()
                .and_then(|(texture, _)| self.device.read(texture, self.window.size));
            self.settle(result)
        }

        /// Presents the window's image; nothing without a window.
        ///
        /// # Errors
        /// [`GpuError::DeviceLost`] or [`GpuError::Backend`].
        pub fn present(&mut self) -> Result<(), GpuError> {
            self.check_loss()?;
            let Some(chain) = &self.window.chain else {
                return Ok(());
            };
            // TEST: d3d11_swap_chain_presents_and_resizes
            // SAFETY: presents a live swap chain of this device.
            let result = unsafe { chain.chain.Present(1, DXGI_PRESENT(0)) }
                .ok()
                .map_err(at("Present"));
            self.settle(result)
        }

        /// The swap chain's frame-latency waitable object, as its raw
        /// `HANDLE` value, valid while `self` lives and until a device
        /// loss (ask again after one); `None` without a window.
        #[must_use]
        pub fn frame_latency_handle(&self) -> Option<usize> {
            self.window.chain.as_ref().map(|chain| chain.latency)
        }

        /// The swap chain's maximum frame latency; `None` without a window.
        #[must_use]
        pub fn maximum_frame_latency(&self) -> Option<u32> {
            let chain = self.window.chain.as_ref()?;
            // TEST: d3d11_frame_latency_wait_paces_frames
            // SAFETY: a plain query of a live swap chain.
            unsafe { chain.chain.GetMaximumFrameLatency() }.ok()
        }

        /// Makes the next call go through the device-loss path, for tests:
        /// Windows has no call that removes a Direct3D 11 device.
        pub fn simulate_device_loss(&mut self) {
            self.simulated_loss = true;
        }

        /// Goes through the device-loss path if a test asked for it.
        fn check_loss(&mut self) -> Result<(), GpuError> {
            if std::mem::take(&mut self.simulated_loss) {
                return Err(self.recover());
            }
            Ok(())
        }

        /// Makes a new device (and swap chain) after a loss; every handle
        /// made before is unknown from now on (ADR-T189-2).
        fn recover(&mut self) -> GpuError {
            let hwnd = self.window.chain.as_ref().map(|chain| chain.hwnd);
            let size = self.window.size;
            // The window may have one swap chain only: let go of the old
            // one before making the new one.
            self.window.image = None;
            self.window.chain = None;
            // TEST: d3d11_device_loss_recreates_the_device
            // SAFETY: clearing the state of the old, live context.
            unsafe {
                self.device.context.ClearState();
                self.device.context.Flush();
            }
            let made = Device::new(self.options).and_then(|device| {
                let window = match hwnd {
                    Some(hwnd) => WindowImage::swap(&device, hwnd, size),
                    None => WindowImage::offscreen(&device, size),
                }
                .map_err(plain)?;
                Ok((device, window))
            });
            match made {
                Ok((device, window)) => {
                    self.device = device;
                    self.window = window;
                    self.id = next_id();
                    self.lost = true;
                    GpuError::DeviceLost
                }
                Err(error) => GpuError::Backend(format!("device lost and not made again: {error}")),
            }
        }

        /// The error value of `result`, after making a new device if the
        /// old one is gone.
        fn settle<T>(&mut self, result: Done<T>) -> Result<T, GpuError> {
            match result {
                Ok(value) => Ok(value),
                Err(Fault::Gpu(error)) => Err(error),
                Err(Fault::Call(call, error)) => {
                    let code = error.code().0;
                    // TEST: d3d11_device_loss_recreates_the_device
                    // SAFETY: a plain query of a live device.
                    let removed = unsafe { self.device.d3d.GetDeviceRemovedReason() }.is_err();
                    if is_device_lost(code) || removed {
                        Err(self.recover())
                    } else {
                        Err(error_of(code, call))
                    }
                }
            }
        }

        fn owned(&self, owner: u64) -> Done<()> {
            if owner == self.id {
                Ok(())
            } else {
                Err(Fault::Gpu(GpuError::UnknownHandle))
            }
        }

        fn side(&self, value: u32) -> Result<u32, GpuError> {
            if value == 0 || value > self.device.max_side {
                return Err(GpuError::BadSize);
            }
            Ok(value)
        }

        fn texture_handle(
            &self,
            size: (u32, u32),
            filter: Filter,
            rgba: Option<&[u8]>,
            flags: u32,
        ) -> Done<D3d11Texture> {
            let texture = new_texture(&self.device.d3d, size, 1, flags, rgba)?;
            let view = shader_view(&self.device.d3d, &texture)?;
            Ok(D3d11Texture(Rc::new(TextureInner {
                owner: self.id,
                texture,
                view,
                width: size.0,
                height: size.1,
                filter: Cell::new(filter),
            })))
        }

        fn make_buffer(&self, vertices: &[Vertex], indices: &[u32]) -> Done<D3d11Buffer> {
            let count = u32::try_from(indices.len()).map_err(|_| GpuError::BadSize)?;
            let immutable = |bytes: &[u8], flag: D3D11_BIND_FLAG| -> Done<Option<ID3D11Buffer>> {
                if bytes.is_empty() {
                    return Ok(None);
                }
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: byte_width(bytes.len())?,
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: bind(&[flag]),
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                    StructureByteStride: 0,
                };
                new_buffer(&self.device.d3d, &desc, Some(bytes)).map(Some)
            };
            let mut bytes = Vec::new();
            encode_vertices(vertices, &mut bytes);
            let vertex_buffer = immutable(&bytes, D3D11_BIND_VERTEX_BUFFER)?;
            encode_indices(indices, &mut bytes);
            let index_buffer = immutable(&bytes, D3D11_BIND_INDEX_BUFFER)?;
            Ok(D3d11Buffer(Rc::new(BufferInner {
                owner: self.id,
                vertices: vertex_buffer,
                indices: index_buffer,
                count,
            })))
        }

        fn make_target(&self, desc: TargetDesc, size: (u32, u32)) -> Done<D3d11Target> {
            let samples = self.device.samples(desc.samples);
            let texture = self.texture_handle(
                size,
                desc.filter,
                None,
                bind(&[D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE]),
            )?;
            let view = target_view(&self.device.d3d, &texture.0.texture)?;
            let msaa = if samples > 1 {
                let msaa = new_texture(
                    &self.device.d3d,
                    size,
                    samples,
                    bind(&[D3D11_BIND_RENDER_TARGET]),
                    None,
                )?;
                let view = target_view(&self.device.d3d, &msaa)?;
                Some((msaa, view))
            } else {
                None
            };
            Ok(D3d11Target(Rc::new(TargetInner {
                owner: self.id,
                texture,
                view,
                msaa,
            })))
        }

        /// Executes `list` (see [`Gpu::submit`]).
        fn run(&self, list: &CommandList<Self>) -> Done<()> {
            let mut pass: Option<Pass> = None;
            for command in list.commands() {
                match command {
                    Command::BeginPass {
                        target,
                        view,
                        clear,
                    } => {
                        if pass.is_some() {
                            return Err(
                                GpuError::Backend("BeginPass inside a pass".to_owned()).into()
                            );
                        }
                        self.begin_pass(target.as_ref(), *clear)?;
                        pass = Some(Pass {
                            target: target.clone(),
                            view: *view,
                            camera: Camera::IDENTITY,
                        });
                    }
                    Command::SetCamera(camera) => {
                        let Some(open) = pass.as_mut() else {
                            return Err(
                                GpuError::Backend("SetCamera outside a pass".to_owned()).into()
                            );
                        };
                        open.camera = *camera;
                    }
                    Command::Draw {
                        pipeline,
                        texture,
                        geometry,
                    } => {
                        let Some(open) = pass.as_ref() else {
                            return Err(GpuError::Backend("Draw outside a pass".to_owned()).into());
                        };
                        self.owned(pipeline.owner)?;
                        let (view, filter) = match texture {
                            Some(texture) => {
                                self.owned(texture.0.owner)?;
                                (texture.0.view.clone(), texture.0.filter.get())
                            }
                            None => (self.device.white.clone(), Filter::Nearest),
                        };
                        let constants =
                            frame_constants(open.view, open.camera, open.target.is_some());
                        self.draw(&constants, pipeline.blend, &view, filter, geometry)?;
                    }
                    Command::EndPass => {
                        let Some(open) = pass.take() else {
                            return Err(
                                GpuError::Backend("EndPass outside a pass".to_owned()).into()
                            );
                        };
                        self.end_pass(open.target.as_ref());
                    }
                }
            }
            if let Some(open) = pass {
                self.end_pass(open.target.as_ref());
                return Err(GpuError::Backend("the list ended inside a pass".to_owned()).into());
            }
            Ok(())
        }

        fn begin_pass(&self, target: Option<&D3d11Target>, clear: Option<Color>) -> Done<()> {
            let (view, size) = match target {
                Some(target) => {
                    self.owned(target.0.owner)?;
                    let view = target
                        .0
                        .msaa
                        .as_ref()
                        .map_or(&target.0.view, |(_, view)| view);
                    let texture = &target.0.texture.0;
                    (view.clone(), (texture.width, texture.height))
                }
                None => (self.window.image()?.1.clone(), self.window.size),
            };
            let viewport = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: size.0 as f32,
                Height: size.1 as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            // TEST: d3d11_target_texture_reads_what_was_drawn
            // SAFETY: the view and viewport are live; the view is of this
            // device (checked by `owned` or the window's own).
            unsafe {
                self.device.context.PSSetShaderResources(0, Some(&[None]));
                self.device
                    .context
                    .OMSetRenderTargets(Some(&[Some(view.clone())]), None);
                self.device.context.RSSetViewports(Some(&[viewport]));
                if let Some(color) = clear {
                    self.device
                        .context
                        .ClearRenderTargetView(&view, &[color.r, color.g, color.b, color.a]);
                }
            }
            if clear.is_none()
                && let Some(target) = target
                && target.0.msaa.is_some()
            {
                self.copy_back(target, size)?;
            }
            Ok(())
        }

        /// Draws a multisampled target's resolved texture back into it, so
        /// a pass that keeps the contents draws over them (as GL's blit).
        fn copy_back(&self, target: &D3d11Target, size: (u32, u32)) -> Done<()> {
            let (width, height) = (size.0 as f32, size.1 as f32);
            let white = [255; 4];
            let corner = |x: f32, y: f32, u: f32, v: f32| Vertex {
                pos: [x, y],
                uv: [u, v],
                color: white,
            };
            // Rows bottom first: the view's top samples v = 1.
            let geometry = Geometry::Inline {
                vertices: vec![
                    corner(0.0, 0.0, 0.0, 1.0),
                    corner(width, 0.0, 1.0, 1.0),
                    corner(width, height, 1.0, 0.0),
                    corner(0.0, height, 0.0, 0.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
            };
            let view = View { width, height };
            let constants = frame_constants(view, Camera::IDENTITY, true);
            self.draw(
                &constants,
                Blend::Opaque,
                &target.0.texture.0.view,
                Filter::Nearest,
                &geometry,
            )
        }

        fn draw(
            &self,
            constants: &[f32; 8],
            blend: Blend,
            texture: &ID3D11ShaderResourceView,
            filter: Filter,
            geometry: &Geometry<D3d11Buffer>,
        ) -> Done<()> {
            let device = &self.device;
            let (vertices, indices, first, count) = match geometry {
                Geometry::Inline { vertices, indices } => {
                    if !indices_in_range(indices, vertices.len()) {
                        return Err(GpuError::BadSize.into());
                    }
                    let count = u32::try_from(indices.len()).map_err(|_| GpuError::BadSize)?;
                    if count == 0 {
                        return Ok(());
                    }
                    let mut scratch = device.scratch.borrow_mut();
                    let Scratch {
                        vertices: vertex_slot,
                        indices: index_slot,
                        bytes,
                    } = &mut *scratch;
                    encode_vertices(vertices, bytes);
                    let vertex_buffer =
                        device.upload(vertex_slot, D3D11_BIND_VERTEX_BUFFER, bytes)?;
                    encode_indices(indices, bytes);
                    let index_buffer = device.upload(index_slot, D3D11_BIND_INDEX_BUFFER, bytes)?;
                    (vertex_buffer, index_buffer, 0, count)
                }
                Geometry::Buffer {
                    buffer,
                    first,
                    count,
                } => {
                    self.owned(buffer.0.owner)?;
                    let end = first.checked_add(*count).ok_or(GpuError::BadSize)?;
                    if end > buffer.0.count {
                        return Err(GpuError::BadSize.into());
                    }
                    if *count == 0 {
                        return Ok(());
                    }
                    let vertex_buffer = made(buffer.0.vertices.clone(), "CreateBuffer")?;
                    let index_buffer = made(buffer.0.indices.clone(), "CreateBuffer")?;
                    (vertex_buffer, index_buffer, *first, *count)
                }
            };
            let (pixel, state) = match blend {
                Blend::Alpha => (&device.plain, &device.alpha),
                Blend::Opaque => (&device.plain, &device.opaque),
                Blend::AlphaFeathered => (&device.feathered, &device.alpha),
            };
            let sampler = match filter {
                Filter::Nearest => &device.nearest,
                Filter::Linear => &device.linear,
            };
            let vertex_buffers = [Some(vertices)];
            let stride = STRIDE;
            let offset = 0u32;
            let context = &device.context;
            // TEST: d3d11_target_texture_reads_what_was_drawn
            // SAFETY: every object is of this device and live for the call;
            // `constants` holds the 32 bytes of the constant buffer; the
            // index range was checked against the buffer.
            unsafe {
                context.UpdateSubresource(
                    &device.constants,
                    0,
                    None,
                    constants.as_ptr().cast(),
                    0,
                    0,
                );
                context.IASetInputLayout(&device.layout);
                context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                context.IASetVertexBuffers(
                    0,
                    1,
                    Some(vertex_buffers.as_ptr()),
                    Some(&raw const stride),
                    Some(&raw const offset),
                );
                context.IASetIndexBuffer(&indices, DXGI_FORMAT_R32_UINT, 0);
                context.VSSetShader(&device.vertex, None);
                context.VSSetConstantBuffers(0, Some(&[Some(device.constants.clone())]));
                context.PSSetShader(pixel, None);
                context.PSSetShaderResources(0, Some(&[Some(texture.clone())]));
                context.PSSetSamplers(0, Some(&[Some(sampler.clone())]));
                context.OMSetBlendState(state, None, u32::MAX);
                context.RSSetState(&device.rasterizer);
                context.DrawIndexed(count, first, 0);
            }
            Ok(())
        }

        /// Resolves a multisampled target and drops the pass's bindings.
        fn end_pass(&self, target: Option<&D3d11Target>) {
            if let Some(target) = target
                && let Some((msaa, _)) = &target.0.msaa
            {
                // TEST: d3d11_msaa_target_resolves
                // SAFETY: both textures are of this target: same size and
                // format, one sample and `samples`.
                unsafe {
                    self.device.context.ResolveSubresource(
                        &target.0.texture.0.texture,
                        0,
                        msaa,
                        0,
                        FORMAT,
                    );
                }
            }
            self.device.unbind();
        }
    }

    impl Gpu for D3d11Gpu {
        type Buffer = D3d11Buffer;
        type Texture = D3d11Texture;
        type Target = D3d11Target;
        type Pipeline = D3d11Pipeline;

        fn create_buffer(
            &mut self,
            vertices: &[Vertex],
            indices: &[u32],
        ) -> Result<D3d11Buffer, GpuError> {
            self.check_loss()?;
            if !indices_in_range(indices, vertices.len()) {
                return Err(GpuError::BadSize);
            }
            let result = self.make_buffer(vertices, indices);
            self.settle(result)
        }

        fn create_texture(
            &mut self,
            desc: TextureDesc,
            rgba: &[u8],
        ) -> Result<D3d11Texture, GpuError> {
            self.check_loss()?;
            let size = (self.side(desc.width)?, self.side(desc.height)?);
            let expected = desc.byte_len().ok_or(GpuError::BadSize)?;
            if rgba.len() != expected {
                return Err(GpuError::BadPixelData {
                    expected,
                    got: rgba.len(),
                });
            }
            let result = self.texture_handle(
                size,
                desc.filter,
                Some(rgba),
                bind(&[D3D11_BIND_SHADER_RESOURCE]),
            );
            self.settle(result)
        }

        fn write_texture(
            &mut self,
            texture: &D3d11Texture,
            rect: [u32; 4],
            rgba: &[u8],
        ) -> Result<(), GpuError> {
            self.check_loss()?;
            self.owned(texture.0.owner).map_err(plain)?;
            let [x, y, width, height] = rect;
            let fits = x
                .checked_add(width)
                .is_some_and(|end| end <= texture.0.width)
                && y.checked_add(height)
                    .is_some_and(|end| end <= texture.0.height);
            if !fits {
                return Err(GpuError::BadSize);
            }
            let expected = TextureDesc {
                width,
                height,
                filter: Filter::Nearest,
            }
            .byte_len()
            .ok_or(GpuError::BadSize)?;
            if rgba.len() != expected {
                return Err(GpuError::BadPixelData {
                    expected,
                    got: rgba.len(),
                });
            }
            if expected == 0 {
                return Ok(());
            }
            let area = D3D11_BOX {
                left: x,
                top: y,
                front: 0,
                right: x + width,
                bottom: y + height,
                back: 1,
            };
            // TEST: d3d11_texture_write_and_read_back_round_trip
            // SAFETY: the box lies inside the texture (checked above) and
            // `rgba` holds its `height` rows of `width * 4` bytes.
            unsafe {
                self.device.context.UpdateSubresource(
                    &texture.0.texture,
                    0,
                    Some(&raw const area),
                    rgba.as_ptr().cast(),
                    width * 4,
                    0,
                );
            }
            Ok(())
        }

        fn create_target(&mut self, desc: TargetDesc) -> Result<D3d11Target, GpuError> {
            self.check_loss()?;
            let size = (self.side(desc.width)?, self.side(desc.height)?);
            let result = self.make_target(desc, size);
            self.settle(result)
        }

        fn target_texture(&self, target: &D3d11Target) -> D3d11Texture {
            target.0.texture.clone()
        }

        fn set_filter(&mut self, texture: &D3d11Texture, filter: Filter) -> Result<(), GpuError> {
            self.check_loss()?;
            self.owned(texture.0.owner).map_err(plain)?;
            texture.0.filter.set(filter);
            Ok(())
        }

        fn read_texture(&mut self, texture: &D3d11Texture) -> Result<Vec<u8>, GpuError> {
            self.check_loss()?;
            self.owned(texture.0.owner).map_err(plain)?;
            let result = self
                .device
                .read(&texture.0.texture, (texture.0.width, texture.0.height));
            self.settle(result)
        }

        fn pipeline(&mut self, desc: PipelineDesc) -> D3d11Pipeline {
            // A loss asked for by a test is taken here too; the pipeline is
            // then of the new device.
            let _ = self.check_loss();
            D3d11Pipeline {
                owner: self.id,
                blend: desc.blend,
            }
        }

        fn submit(&mut self, list: &CommandList<Self>) -> Result<(), GpuError> {
            self.check_loss()?;
            let result = self.run(list);
            self.device.unbind();
            self.settle(result)
        }

        fn take_device_lost(&mut self) -> bool {
            std::mem::take(&mut self.lost)
        }

        fn resize_window(&mut self, size: (u32, u32)) -> Result<(), GpuError> {
            self.set_window_size(size)
        }

        fn present(&mut self) -> Result<(), GpuError> {
            // The inherent method, which wins over this one.
            D3d11Gpu::present(self)
        }

        fn frame_latency_handle(&self) -> Option<usize> {
            D3d11Gpu::frame_latency_handle(self)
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

        assert!(close(&constants, &[8.0, 4.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0]));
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
            assert!(
                bytecode.is_file(),
                "{} is not checked in",
                bytecode.display()
            );
        }
    }
}
