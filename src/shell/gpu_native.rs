//! The `Gpu` and the window wrapper of the native runs (T178, T171,
//! ADR-T178-1, ADR-T171-1): the OpenGL ES `GlGpu` of `draw-gfx` over the
//! shared GL handle of `X11Platform` or `WaylandPlatform`.
//!
//! `GlGpu` fixes the size of the default framebuffer when it is made, and
//! the platform swaps the buffers; so [`SizedGpu`] reads the window's current
//! size from the handle before each `submit` and never swaps.

use draw_gfx::gpu::gl::GlGpu;
use draw_gfx::gpu::{
    CommandList, Filter, Gpu, GpuError, PipelineDesc, TargetDesc, TextureDesc, Vertex,
};
use draw_sys::egl::GlContext;
#[cfg(target_os = "linux")]
use draw_sys::platform::Platform;

#[cfg(target_os = "linux")]
use crate::shell::diag::{self, Level};

/// A shared GL handle that knows the current size of its window in pixels.
pub trait WindowSize: GlContext + Clone {
    /// The size of the window in physical pixels.
    fn window_size(&self) -> (u32, u32);

    /// Whether the underlying EGL surface/context was lost since the last call.
    fn take_device_lost(&self) -> bool {
        false
    }

    /// Presents the drawn frame when the GPU owns buffer swapping (Android);
    /// desktop platforms swap in `Platform::next_frame`.
    ///
    /// # Errors
    /// [`GpuError::DeviceLost`] or [`GpuError::Backend`] if swapping fails.
    fn present_surface(&self) -> Result<(), GpuError> {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
impl WindowSize for draw_sys::x11::SharedGl {
    fn window_size(&self) -> (u32, u32) {
        Self::window_size(self)
    }
}

#[cfg(target_os = "linux")]
impl WindowSize for draw_sys::wayland::SharedGl {
    fn window_size(&self) -> (u32, u32) {
        Self::window_size(self)
    }
}

#[cfg(target_os = "android")]
impl WindowSize for draw_sys::android::egl::SharedGl {
    fn window_size(&self) -> (u32, u32) {
        Self::window_size(self)
    }

    fn take_device_lost(&self) -> bool {
        Self::take_surface_lost(self)
    }

    fn present_surface(&self) -> Result<(), GpuError> {
        if !self.has_surface() {
            return Ok(());
        }
        self.swap_buffers().map_err(|err| {
            if self.is_surface_lost() {
                GpuError::DeviceLost
            } else {
                GpuError::Backend(err.to_string())
            }
        })
    }
}

/// The OpenGL ES Gpu over the X11 window.
#[cfg(target_os = "linux")]
pub type X11Gpu = SizedGpu<draw_sys::x11::SharedGl>;
/// The OpenGL ES Gpu over the Wayland window.
#[cfg(target_os = "linux")]
pub type WaylandGpu = SizedGpu<draw_sys::wayland::SharedGl>;
/// The OpenGL ES Gpu over the Android `ANativeWindow` EGL surface.
#[cfg(target_os = "android")]
pub type AndroidGpu = SizedGpu<draw_sys::android::egl::SharedGl>;

/// A [`GlGpu`] that follows the size of its window.
#[derive(Debug)]
pub struct SizedGpu<C: WindowSize> {
    inner: GlGpu<C>,
    shared: C,
    window_size: (u32, u32),
}

impl<C: WindowSize> SizedGpu<C> {
    /// Makes the context current and builds the programs.
    ///
    /// # Errors
    /// [`GpuError::Backend`] if the context or a shader fails.
    pub fn new(shared: C) -> Result<Self, GpuError> {
        let window_size = shared.window_size();
        let inner = GlGpu::new(shared.clone(), window_size)?;
        Ok(Self {
            inner,
            shared,
            window_size,
        })
    }

    /// Current physical window size tracked by this GPU wrapper.
    #[must_use]
    pub fn window_size(&self) -> (u32, u32) {
        self.window_size
    }
}

impl<C: WindowSize> Gpu for SizedGpu<C> {
    type Buffer = <GlGpu<C> as Gpu>::Buffer;
    type Texture = <GlGpu<C> as Gpu>::Texture;
    type Target = <GlGpu<C> as Gpu>::Target;
    type Pipeline = <GlGpu<C> as Gpu>::Pipeline;

    fn create_buffer(
        &mut self,
        vertices: &[Vertex],
        indices: &[u32],
    ) -> Result<Self::Buffer, GpuError> {
        self.inner.create_buffer(vertices, indices)
    }

    fn create_texture(
        &mut self,
        desc: TextureDesc,
        rgba: &[u8],
    ) -> Result<Self::Texture, GpuError> {
        self.inner.create_texture(desc, rgba)
    }

    fn write_texture(
        &mut self,
        texture: &Self::Texture,
        rect: [u32; 4],
        rgba: &[u8],
    ) -> Result<(), GpuError> {
        self.inner.write_texture(texture, rect, rgba)
    }

    fn create_target(&mut self, desc: TargetDesc) -> Result<Self::Target, GpuError> {
        self.inner.create_target(desc)
    }

    fn target_texture(&self, target: &Self::Target) -> Self::Texture {
        self.inner.target_texture(target)
    }

    fn set_filter(&mut self, texture: &Self::Texture, filter: Filter) -> Result<(), GpuError> {
        self.inner.set_filter(texture, filter)
    }

    fn read_texture(&mut self, texture: &Self::Texture) -> Result<Vec<u8>, GpuError> {
        self.inner.read_texture(texture)
    }

    fn pipeline(&mut self, desc: PipelineDesc) -> Self::Pipeline {
        self.inner.pipeline(desc)
    }

    fn submit(&mut self, list: &CommandList<Self>) -> Result<(), GpuError> {
        let live = self.shared.window_size();
        if live.0 > 0 && live.1 > 0 {
            self.window_size = live;
            self.inner.set_window_size(live);
        }
        // The list is typed by this wrapper and the inner Gpu takes its own
        // type with the same handles: the commands are copied over.
        let mut inner_list: CommandList<GlGpu<C>> = CommandList::new();
        for command in list.commands() {
            inner_list.push(command.clone());
        }
        self.inner.submit(&inner_list)
    }

    fn take_device_lost(&mut self) -> bool {
        self.shared.take_device_lost()
    }

    fn resize_window(&mut self, size: (u32, u32)) -> Result<(), GpuError> {
        if size.0 == 0 || size.1 == 0 {
            return Err(GpuError::BadSize);
        }
        let live = self.shared.window_size();
        let effective = if live.0 > 0 && live.1 > 0 { live } else { size };
        self.window_size = effective;
        self.inner.set_window_size(effective);
        Ok(())
    }

    fn present(&mut self) -> Result<(), GpuError> {
        self.shared.present_surface()
    }
}

/// A native platform that can say its window was asked to close.
#[cfg(target_os = "linux")]
pub trait CloseRequest: Platform {
    /// Whether the window manager or compositor asked the window to close.
    fn close_requested(&self) -> bool;

    /// Pops the next backend debug line for the diagnostics log, if any.
    fn take_debug_log(&mut self) -> Option<String> {
        None
    }
}

#[cfg(target_os = "linux")]
impl CloseRequest for draw_sys::x11::X11Platform {
    fn close_requested(&self) -> bool {
        Self::close_requested(self)
    }

    fn take_debug_log(&mut self) -> Option<String> {
        Self::take_debug_log(self)
    }
}

#[cfg(target_os = "linux")]
impl CloseRequest for draw_sys::wayland::WaylandPlatform {
    fn close_requested(&self) -> bool {
        Self::close_requested(self)
    }
}

/// The `X11Platform` of the native run, ending the process in order.
#[cfg(target_os = "linux")]
pub type ClosingX11 = Closing<draw_sys::x11::X11Platform>;
/// The `WaylandPlatform` of the native run, ending the process in order.
#[cfg(target_os = "linux")]
pub type ClosingWayland = Closing<draw_sys::wayland::WaylandPlatform>;

/// A native platform ending the process in order when the window is closed
/// or a quit signal arrives: the frame loop of the app has no exit of its
/// own. The signal flag is the one of [`draw_sys::signal`].
#[cfg(target_os = "linux")]
pub struct Closing<P: CloseRequest> {
    /// The wrapped platform.
    inner: P,
    /// Called once with the quit signal's number (if any) after the frame
    /// that saw the close; it ends the process.
    on_close: fn(Option<i32>),
}

#[cfg(target_os = "linux")]
impl<P: CloseRequest> Closing<P> {
    /// Wraps `inner`; `on_close` ends the process.
    #[must_use]
    pub fn new(mut inner: P, on_close: fn(Option<i32>)) -> Self {
        while let Some(line) = CloseRequest::take_debug_log(&mut inner) {
            diag::log(Level::Debug, &line);
        }
        Self { inner, on_close }
    }
}

#[cfg(target_os = "linux")]
impl<P: CloseRequest> draw_sys::platform::Platform for Closing<P> {
    fn poll(&mut self, out: &mut Vec<draw_sys::platform::RawEvent>) {
        self.inner.poll(out);
        while let Some(line) = CloseRequest::take_debug_log(&mut self.inner) {
            diag::log(Level::Debug, &line);
        }
    }

    fn window(&mut self) -> draw_sys::platform::WindowMetrics {
        self.inner.window()
    }

    fn clip_info(&mut self) -> Option<draw_sys::android::clipboard::ClipInfo> {
        self.inner.clip_info()
    }

    fn clipboard_text(&mut self) -> Option<String> {
        self.inner.clipboard_text()
    }

    fn set_clipboard_text(&mut self, text: &str) {
        self.inner.set_clipboard_text(text);
    }

    fn set_clipboard_png(&mut self, png: &[u8]) {
        self.inner.set_clipboard_png(png);
    }

    fn schedule_update(&mut self) {
        self.inner.schedule_update();
    }

    fn skips_idle_swap(&self) -> bool {
        self.inner.skips_idle_swap()
    }

    fn paused(&self) -> bool {
        self.inner.paused()
    }

    fn wake_within(&mut self, wait: Option<std::time::Duration>) {
        self.inner.wake_within(wait);
    }

    async fn next_frame(&mut self) {
        self.inner.next_frame().await;
        if self.inner.close_requested() || draw_sys::signal::peek().is_some() {
            (self.on_close)(draw_sys::signal::take());
        }
    }

    async fn next_idle(&mut self) {
        self.inner.next_idle().await;
        if self.inner.close_requested() || draw_sys::signal::peek().is_some() {
            (self.on_close)(draw_sys::signal::take());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::rc::Rc;

    use draw_gfx::gpu::{Gpu, GpuError};
    use draw_sys::egl::{ContextError, EglContext, GlContext};

    use super::{SizedGpu, WindowSize};

    #[derive(Clone)]
    struct TestSharedGl {
        ctx: Rc<EglContext>,
        size: Rc<Cell<(u32, u32)>>,
        queries: Rc<Cell<usize>>,
    }

    impl TestSharedGl {
        fn new(ctx: EglContext, initial: (u32, u32)) -> Self {
            Self {
                ctx: Rc::new(ctx),
                size: Rc::new(Cell::new(initial)),
                queries: Rc::new(Cell::new(0)),
            }
        }

        fn set_size(&self, size: (u32, u32)) {
            self.size.set(size);
        }

        fn queries(&self) -> usize {
            self.queries.get()
        }
    }

    impl GlContext for TestSharedGl {
        fn make_current(&self) -> Result<(), ContextError> {
            self.ctx.make_current()
        }

        fn swap_buffers(&self) -> Result<(), ContextError> {
            self.ctx.swap_buffers()
        }

        fn proc_address(&self, name: &str) -> Option<*const c_void> {
            self.ctx.proc_address(name)
        }
    }

    impl WindowSize for TestSharedGl {
        fn window_size(&self) -> (u32, u32) {
            self.queries.set(self.queries.get().saturating_add(1));
            self.size.get()
        }
    }

    #[test]
    fn sized_gpu_resize_window_syncs_shared_size() {
        // Arrange: headless EGL context wrapped in a shared size handle.
        let ctx = EglContext::headless(64, 64)
            .unwrap_or_else(|err| panic!("headless EGL context required for test: {err}"));
        let shared = TestSharedGl::new(ctx, (1920, 1200));
        let mut gpu = SizedGpu::new(shared.clone())
            .unwrap_or_else(|err| panic!("SizedGpu::new failed: {err}"));
        assert_eq!(gpu.window_size(), (1920, 1200));

        // Act / Assert: zero dimensions are rejected with BadSize.
        assert_eq!(gpu.resize_window((0, 1200)), Err(GpuError::BadSize));
        assert_eq!(gpu.resize_window((1920, 0)), Err(GpuError::BadSize));
        assert_eq!(gpu.window_size(), (1920, 1200));

        // Act / Assert: rotation updates shared size; resize_window queries it and syncs GlGpu.
        shared.set_size((1200, 1920));
        let queries_before = shared.queries();
        assert_eq!(gpu.resize_window((1200, 1920)), Ok(()));
        assert!(shared.queries() > queries_before);
        assert_eq!(gpu.window_size(), (1200, 1920));

        // Act / Assert: prefers authoritative live shared physical size over rounded logical size.
        shared.set_size((1920, 1200));
        assert_eq!(gpu.resize_window((1921, 1200)), Ok(()));
        assert_eq!(gpu.window_size(), (1920, 1200));

        // Act / Assert: falls back to requested size if shared reports transitional zero.
        shared.set_size((0, 0));
        assert_eq!(gpu.resize_window((1200, 1920)), Ok(()));
        assert_eq!(gpu.window_size(), (1200, 1920));
    }

    /// A platform that keeps the last limit it was given.
    #[cfg(target_os = "linux")]
    #[derive(Default)]
    struct Waits(Option<std::time::Duration>);

    #[cfg(target_os = "linux")]
    impl super::CloseRequest for Waits {
        fn close_requested(&self) -> bool {
            false
        }
    }

    #[cfg(target_os = "linux")]
    impl draw_sys::platform::Platform for Waits {
        fn poll(&mut self, _out: &mut Vec<draw_sys::platform::RawEvent>) {}

        fn window(&mut self) -> draw_sys::platform::WindowMetrics {
            draw_sys::platform::WindowMetrics {
                width: 1.0,
                height: 1.0,
                scale: 1.0,
            }
        }

        fn clipboard_text(&mut self) -> Option<String> {
            None
        }

        fn set_clipboard_text(&mut self, _text: &str) {}

        fn set_clipboard_png(&mut self, _png: &[u8]) {}

        fn schedule_update(&mut self) {}

        fn next_frame(&mut self) -> impl std::future::Future<Output = ()> {
            std::future::ready(())
        }

        fn wake_within(&mut self, wait: Option<std::time::Duration>) {
            self.0 = wait;
        }
    }

    /// The wrapper dropped the limit, so the loop slept until the next input.
    #[cfg(target_os = "linux")]
    #[test]
    fn regression_t275_closing_passes_the_wake_on() {
        use draw_sys::platform::Platform;

        // Arrange
        let wait = Some(std::time::Duration::from_millis(350));
        let mut platform = super::Closing::new(Waits::default(), |_| {});

        // Act
        platform.wake_within(wait);

        // Assert
        assert_eq!(platform.inner.0, wait);
    }
}
