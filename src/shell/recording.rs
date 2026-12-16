//! Recording and null interpreters of [`Gpu`] and [`Platform`]
//! (ADR-T140-1): tests run the shell with them, with no window.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::{Future, Ready, ready};
use std::rc::Rc;

use draw_gfx::gpu::{
    CommandList, CommandOf, Filter, Gpu, GpuError, PipelineDesc, TargetDesc, TextureDesc, Vertex,
};
use draw_sys::platform::{Platform, RawEvent, WindowMetrics};

/// A handle of the recording and null interpreters: a number unique per
/// interpreter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Handle(pub u32);

/// One call made to a [`RecordingGpu`].
#[derive(Debug, Clone, PartialEq)]
pub enum GpuCall {
    /// `create_buffer`.
    CreateBuffer {
        /// The new handle.
        handle: Handle,
        /// The vertices.
        vertices: Vec<Vertex>,
        /// The indices.
        indices: Vec<u32>,
    },
    /// `create_texture`.
    CreateTexture {
        /// The new handle.
        handle: Handle,
        /// The description.
        desc: TextureDesc,
    },
    /// `write_texture`.
    WriteTexture {
        /// The texture written.
        texture: Handle,
        /// `[x, y, width, height]`.
        rect: [u32; 4],
    },
    /// `create_target`.
    CreateTarget {
        /// The new handle.
        handle: Handle,
        /// The description.
        desc: TargetDesc,
    },
    /// `pipeline`.
    Pipeline {
        /// The new handle.
        handle: Handle,
        /// The description.
        desc: PipelineDesc,
    },
    /// `set_filter`.
    SetFilter {
        /// The texture changed.
        texture: Handle,
        /// The new filter.
        filter: Filter,
    },
    /// `read_texture`.
    ReadTexture {
        /// The texture read.
        texture: Handle,
    },
    /// `submit`, with a copy of the list.
    Submit {
        /// The commands, in order.
        commands: Vec<CommandOf<RecordingGpu>>,
    },
}

/// One call about the window made to a [`RecordingGpu`] (ADR-T218-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCall {
    /// `resize_window`, with the size in physical pixels.
    Resize((u32, u32)),
    /// `present`.
    Present,
}

/// The window calls, oldest first, each with the number of [`GpuCall`]s
/// made before it.
pub type WindowCalls = Vec<(usize, WindowCall)>;

/// Hands out handles `0, 1, 2, …`.
#[derive(Debug, Clone, Default)]
struct Handles(u32);

impl Handles {
    fn next(&mut self) -> Handle {
        let handle = Handle(self.0);
        self.0 = self.0.saturating_add(1);
        handle
    }
}

/// Checks `rgba` against the size of `desc`.
fn check_pixels(desc: &TextureDesc, rgba: &[u8]) -> Result<(), GpuError> {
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
    Ok(())
}

/// Checks that `rect` holds `rgba` exactly.
fn check_rect(rect: [u32; 4], rgba: &[u8]) -> Result<(), GpuError> {
    let [_, _, width, height] = rect;
    check_pixels(
        &TextureDesc {
            width,
            height,
            filter: draw_gfx::gpu::Filter::Nearest,
        },
        rgba,
    )
}

/// A [`Gpu`] that keeps every call, in order, and draws nothing.
#[derive(Debug, Clone, Default)]
pub struct RecordingGpu {
    calls: Vec<GpuCall>,
    shared: Rc<RefCell<Vec<GpuCall>>>,
    window_calls: Rc<RefCell<WindowCalls>>,
    handles: Handles,
    /// Size of every texture and target, for `read_texture`.
    sizes: Sizes,
    /// The 1-based number of the `submit` that loses the device.
    lose_at: Option<usize>,
    /// `submit` calls so far.
    submits: usize,
    /// A loss not yet taken by [`Gpu::take_device_lost`].
    lost: bool,
    /// Device losses so far.
    losses: usize,
    /// The latency handle of each device, in order; the last one stays.
    latency_handles: Vec<usize>,
    /// The 1-based number of the `present` that loses the device.
    lose_at_present: Option<usize>,
    /// `present` calls so far.
    presents: usize,
    /// Whether every `present` fails.
    fail_presents: bool,
    /// Whether every `resize_window` fails.
    fail_resizes: bool,
}

/// Texel size of the textures an interpreter made, by handle.
type Sizes = HashMap<Handle, (u32, u32)>;

/// The zeroed pixels of the texture `handle`.
fn blank_pixels(sizes: &Sizes, handle: Handle) -> Result<Vec<u8>, GpuError> {
    let &(width, height) = sizes.get(&handle).ok_or(GpuError::UnknownHandle)?;
    let desc = TextureDesc {
        width,
        height,
        filter: Filter::Nearest,
    };
    Ok(vec![0; desc.byte_len().ok_or(GpuError::BadSize)?])
}

impl RecordingGpu {
    /// An interpreter with no call yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The calls made so far, oldest first.
    #[must_use]
    pub fn calls(&self) -> &[GpuCall] {
        &self.calls
    }

    /// Removes and returns the calls made so far.
    pub fn take_calls(&mut self) -> Vec<GpuCall> {
        self.shared.borrow_mut().clear();
        std::mem::take(&mut self.calls)
    }

    /// A shared view of recorded calls (for tests that move `self` into `app::run`).
    #[must_use]
    pub fn calls_handle(&self) -> Rc<RefCell<Vec<GpuCall>>> {
        Rc::clone(&self.shared)
    }

    /// Makes the `n`-th `submit` (1-based) record its list, then return
    /// [`GpuError::DeviceLost`] as a lost device would (ADR-T189-2).
    pub fn lose_device_at_submit(&mut self, n: usize) {
        self.lose_at = Some(n);
    }

    /// Makes the `n`-th `present` (1-based) lose the device.
    pub fn lose_device_at_present(&mut self, n: usize) {
        self.lose_at_present = Some(n);
    }

    /// Sets the latency handle of each device, in order: a device loss
    /// goes to the next one (ADR-T218-1). None by default.
    pub fn set_latency_handles(&mut self, handles: Vec<usize>) {
        self.latency_handles = handles;
    }

    /// Makes every `present` be recorded and fail, with no device loss.
    pub fn fail_presents(&mut self) {
        self.fail_presents = true;
    }

    /// Makes every `resize_window` be recorded and fail, with no device loss.
    pub fn fail_resizes(&mut self) {
        self.fail_resizes = true;
    }

    /// A shared view of the window calls, as [`RecordingGpu::calls_handle`].
    #[must_use]
    pub fn window_calls_handle(&self) -> Rc<RefCell<WindowCalls>> {
        Rc::clone(&self.window_calls)
    }

    fn record_window(&mut self, call: WindowCall) {
        let before = self.shared.borrow().len();
        self.window_calls.borrow_mut().push((before, call));
    }

    /// Goes to the next device, as a lost one is replaced.
    fn lose_device(&mut self) -> GpuError {
        self.lost = true;
        self.losses = self.losses.saturating_add(1);
        GpuError::DeviceLost
    }

    fn record(&mut self, call: GpuCall) {
        self.shared.borrow_mut().push(call.clone());
        self.calls.push(call);
    }
}

impl Gpu for RecordingGpu {
    type Buffer = Handle;
    type Texture = Handle;
    type Target = Handle;
    type Pipeline = Handle;

    fn create_buffer(&mut self, vertices: &[Vertex], indices: &[u32]) -> Result<Handle, GpuError> {
        let handle = self.handles.next();
        self.record(GpuCall::CreateBuffer {
            handle,
            vertices: vertices.to_vec(),
            indices: indices.to_vec(),
        });
        Ok(handle)
    }

    fn create_texture(&mut self, desc: TextureDesc, rgba: &[u8]) -> Result<Handle, GpuError> {
        check_pixels(&desc, rgba)?;
        let handle = self.handles.next();
        self.sizes.insert(handle, (desc.width, desc.height));
        self.record(GpuCall::CreateTexture { handle, desc });
        Ok(handle)
    }

    fn write_texture(
        &mut self,
        texture: &Handle,
        rect: [u32; 4],
        rgba: &[u8],
    ) -> Result<(), GpuError> {
        check_rect(rect, rgba)?;
        self.record(GpuCall::WriteTexture {
            texture: *texture,
            rect,
        });
        Ok(())
    }

    fn create_target(&mut self, desc: TargetDesc) -> Result<Handle, GpuError> {
        if desc.width == 0 || desc.height == 0 || desc.samples == 0 {
            return Err(GpuError::BadSize);
        }
        let handle = self.handles.next();
        self.sizes.insert(handle, (desc.width, desc.height));
        self.record(GpuCall::CreateTarget { handle, desc });
        Ok(handle)
    }

    fn set_filter(&mut self, texture: &Handle, filter: Filter) -> Result<(), GpuError> {
        if !self.sizes.contains_key(texture) {
            return Err(GpuError::UnknownHandle);
        }
        self.record(GpuCall::SetFilter {
            texture: *texture,
            filter,
        });
        Ok(())
    }

    fn read_texture(&mut self, texture: &Handle) -> Result<Vec<u8>, GpuError> {
        let pixels = blank_pixels(&self.sizes, *texture)?;
        self.record(GpuCall::ReadTexture { texture: *texture });
        Ok(pixels)
    }

    fn target_texture(&self, target: &Handle) -> Handle {
        *target
    }

    fn pipeline(&mut self, desc: PipelineDesc) -> Handle {
        let handle = self.handles.next();
        self.record(GpuCall::Pipeline { handle, desc });
        handle
    }

    fn submit(&mut self, list: &CommandList<Self>) -> Result<(), GpuError> {
        self.record(GpuCall::Submit {
            commands: list.commands().to_vec(),
        });
        self.submits = self.submits.saturating_add(1);
        if self.lose_at == Some(self.submits) {
            return Err(self.lose_device());
        }
        Ok(())
    }

    fn resize_window(&mut self, size: (u32, u32)) -> Result<(), GpuError> {
        self.record_window(WindowCall::Resize(size));
        if size.0 == 0 || size.1 == 0 {
            return Err(GpuError::BadSize);
        }
        if self.fail_resizes {
            return Err(GpuError::Backend("resize refused".into()));
        }
        Ok(())
    }

    fn present(&mut self) -> Result<(), GpuError> {
        self.record_window(WindowCall::Present);
        self.presents = self.presents.saturating_add(1);
        if self.lose_at_present == Some(self.presents) {
            return Err(self.lose_device());
        }
        if self.fail_presents {
            return Err(GpuError::Backend("present refused".into()));
        }
        Ok(())
    }

    fn frame_latency_handle(&self) -> Option<usize> {
        self.latency_handles
            .get(self.losses)
            .or(self.latency_handles.last())
            .copied()
    }

    fn take_device_lost(&mut self) -> bool {
        std::mem::take(&mut self.lost)
    }
}

/// A [`Gpu`] that checks its arguments and does nothing else.
#[derive(Debug, Clone, Default)]
pub struct NullGpu {
    handles: Handles,
    sizes: Sizes,
}

impl Gpu for NullGpu {
    type Buffer = Handle;
    type Texture = Handle;
    type Target = Handle;
    type Pipeline = Handle;

    fn create_buffer(&mut self, _: &[Vertex], _: &[u32]) -> Result<Handle, GpuError> {
        Ok(self.handles.next())
    }

    fn create_texture(&mut self, desc: TextureDesc, rgba: &[u8]) -> Result<Handle, GpuError> {
        check_pixels(&desc, rgba)?;
        let handle = self.handles.next();
        self.sizes.insert(handle, (desc.width, desc.height));
        Ok(handle)
    }

    fn write_texture(&mut self, _: &Handle, rect: [u32; 4], rgba: &[u8]) -> Result<(), GpuError> {
        check_rect(rect, rgba)
    }

    fn create_target(&mut self, desc: TargetDesc) -> Result<Handle, GpuError> {
        if desc.width == 0 || desc.height == 0 || desc.samples == 0 {
            return Err(GpuError::BadSize);
        }
        let handle = self.handles.next();
        self.sizes.insert(handle, (desc.width, desc.height));
        Ok(handle)
    }

    fn target_texture(&self, target: &Handle) -> Handle {
        *target
    }

    fn set_filter(&mut self, texture: &Handle, _: Filter) -> Result<(), GpuError> {
        if self.sizes.contains_key(texture) {
            Ok(())
        } else {
            Err(GpuError::UnknownHandle)
        }
    }

    fn read_texture(&mut self, texture: &Handle) -> Result<Vec<u8>, GpuError> {
        blank_pixels(&self.sizes, *texture)
    }

    fn pipeline(&mut self, _: PipelineDesc) -> Handle {
        self.handles.next()
    }

    fn submit(&mut self, _: &CommandList<Self>) -> Result<(), GpuError> {
        Ok(())
    }
}

/// One call made to a [`RecordingPlatform`] (polls are not logged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformCall {
    /// `window`.
    Window,
    /// `clipboard_text`.
    ClipboardText,
    /// `set_clipboard_text`.
    SetClipboardText(String),
    /// `set_clipboard_png`.
    SetClipboardPng {
        /// Size of the image.
        bytes: usize,
    },
    /// `schedule_update`.
    ScheduleUpdate,
    /// `next_frame`.
    NextFrame,
    /// `next_idle`.
    NextIdle,
}

/// A [`Platform`] fed by the test: it replays queued events and keeps every
/// other call, in order.
#[derive(Debug, Clone)]
pub struct RecordingPlatform {
    metrics: WindowMetrics,
    events: VecDeque<RawEvent>,
    clipboard: Option<String>,
    calls: Vec<PlatformCall>,
    skips_idle_swap: bool,
    paused: bool,
}

impl RecordingPlatform {
    /// A window of `metrics` with no event and an empty clipboard.
    #[must_use]
    pub fn new(metrics: WindowMetrics) -> Self {
        Self {
            metrics,
            events: VecDeque::new(),
            clipboard: None,
            calls: Vec::new(),
            skips_idle_swap: false,
            paused: false,
        }
    }

    /// Configures whether [`Platform::skips_idle_swap`] returns `true`.
    pub fn set_skips_idle_swap(&mut self, skip: bool) {
        self.skips_idle_swap = skip;
    }

    /// Configures whether [`Platform::paused`] returns `true`.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Queues `event` for the next poll.
    pub fn queue(&mut self, event: RawEvent) {
        if let RawEvent::Resize(metrics) = event {
            self.metrics = metrics;
        }
        self.events.push_back(event);
    }

    /// The calls made so far, oldest first.
    #[must_use]
    pub fn calls(&self) -> &[PlatformCall] {
        &self.calls
    }

    /// Removes and returns the calls made so far.
    pub fn take_calls(&mut self) -> Vec<PlatformCall> {
        std::mem::take(&mut self.calls)
    }
}

impl Platform for RecordingPlatform {
    fn poll(&mut self, out: &mut Vec<RawEvent>) {
        out.extend(self.events.drain(..));
    }

    fn window(&mut self) -> WindowMetrics {
        self.calls.push(PlatformCall::Window);
        self.metrics
    }

    fn clipboard_text(&mut self) -> Option<String> {
        self.calls.push(PlatformCall::ClipboardText);
        self.clipboard.clone()
    }

    fn set_clipboard_text(&mut self, text: &str) {
        self.calls
            .push(PlatformCall::SetClipboardText(text.to_owned()));
        self.clipboard = Some(text.to_owned());
    }

    fn set_clipboard_png(&mut self, png: &[u8]) {
        self.calls
            .push(PlatformCall::SetClipboardPng { bytes: png.len() });
    }

    fn schedule_update(&mut self) {
        self.calls.push(PlatformCall::ScheduleUpdate);
    }

    fn skips_idle_swap(&self) -> bool {
        self.skips_idle_swap
    }

    fn paused(&self) -> bool {
        self.paused
    }

    fn next_frame(&mut self) -> impl Future<Output = ()> {
        self.calls.push(PlatformCall::NextFrame);
        let done: Ready<()> = ready(());
        done
    }

    fn next_idle(&mut self) -> impl Future<Output = ()> {
        self.calls.push(PlatformCall::NextIdle);
        let done: Ready<()> = ready(());
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_platform_replays_queued_events() {
        // Arrange
        let metrics = WindowMetrics {
            width: 800.0,
            height: 600.0,
            scale: 1.0,
        };
        let mut platform = RecordingPlatform::new(metrics);
        platform.queue(RawEvent::PointerMove { x: 1.0, y: 2.0 });
        platform.queue(RawEvent::Wheel { dx: 0.0, dy: 1.0 });

        // Act
        let mut out = Vec::new();
        platform.poll(&mut out);
        let mut again = Vec::new();
        platform.poll(&mut again);

        // Assert
        assert_eq!(
            out,
            [
                RawEvent::PointerMove { x: 1.0, y: 2.0 },
                RawEvent::Wheel { dx: 0.0, dy: 1.0 },
            ]
        );
        assert_eq!(again, []);
    }

    #[test]
    fn take_device_lost_defaults_to_false() {
        let mut gpu = NullGpu::default();
        let list = CommandList::<NullGpu>::new();

        let submitted = gpu.submit(&list);

        assert_eq!(submitted, Ok(()));
        assert!(!gpu.take_device_lost());
    }

    #[test]
    fn recording_gpu_loses_the_device_at_the_asked_submit() {
        // Arrange: the second submit loses the device (ADR-T189-2).
        let mut gpu = RecordingGpu::new();
        gpu.lose_device_at_submit(2);
        let list = CommandList::<RecordingGpu>::new();

        // Act
        let first = gpu.submit(&list);
        let told_early = gpu.take_device_lost();
        let second = gpu.submit(&list);
        let told = gpu.take_device_lost();
        let told_twice = gpu.take_device_lost();
        let third = gpu.submit(&list);

        // Assert
        assert_eq!(first, Ok(()));
        assert!(!told_early);
        assert_eq!(second, Err(GpuError::DeviceLost));
        assert!(told);
        assert!(!told_twice);
        assert_eq!(third, Ok(()));
        assert_eq!(gpu.calls().len(), 3);
    }

    #[test]
    fn present_resize_and_pacing_default_to_nothing() {
        // Act: an interpreter that implements none of them (ADR-T218-1).
        let mut gpu = NullGpu::default();
        let mut platform = RecordingPlatform::new(WindowMetrics {
            width: 8.0,
            height: 8.0,
            scale: 1.0,
        });
        platform.pace_frames(Some(7));

        // Assert
        assert_eq!(gpu.resize_window((8, 4)), Ok(()));
        assert_eq!(gpu.present(), Ok(()));
        assert_eq!(gpu.frame_latency_handle(), None);
        assert_eq!(platform.calls(), []);
    }

    #[test]
    fn recording_gpu_changes_its_latency_handle_with_the_device() {
        // Arrange: the second present loses the device (ADR-T218-1).
        let mut gpu = RecordingGpu::new();
        gpu.set_latency_handles(vec![11, 22]);
        gpu.lose_device_at_present(2);

        // Act
        let first = (gpu.present(), gpu.frame_latency_handle());
        let second = (gpu.present(), gpu.frame_latency_handle());

        // Assert
        assert_eq!(first, (Ok(()), Some(11)));
        assert_eq!(second, (Err(GpuError::DeviceLost), Some(22)));
        assert!(gpu.take_device_lost());
        assert_eq!(
            *gpu.window_calls_handle().borrow(),
            [(0, WindowCall::Present), (0, WindowCall::Present)]
        );
    }
}
