//! Android EGL surface state machine, config selection plan, and
//! `ANativeWindow` EGL context (T229, ADR-T229-1).

#![cfg_attr(target_os = "android", allow(unsafe_code))]

/// EGL error code `EGL_BAD_SURFACE` (`0x300D`).
pub const EGL_BAD_SURFACE: i32 = 0x300D;

/// EGL error code `EGL_CONTEXT_LOST` (`0x300E`).
pub const EGL_CONTEXT_LOST: i32 = 0x300E;

/// Why the Android EGL surface or context was marked as lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceLossReason {
    /// The `ANativeWindow` surface was destroyed and later recreated.
    Recreated,
    /// EGL reported `EGL_CONTEXT_LOST` (`0x300E`).
    ContextLost,
    /// EGL reported `EGL_BAD_SURFACE` (`0x300D`).
    BadSurface,
}

/// Pure EGL surface lifecycle and sticky device-loss state machine.
#[derive(Debug, Clone, Default)]
pub struct SurfaceState {
    has_surface: bool,
    generation: u64,
    device_lost: bool,
    last_loss_reason: Option<SurfaceLossReason>,
}

impl SurfaceState {
    /// Creates an unattached surface state at generation `0`.
    #[must_use]
    pub fn new() -> Self {
        todo!("T229 behaviour step")
    }

    /// Whether a native window surface is currently attached.
    #[must_use]
    pub fn has_surface(&self) -> bool {
        let _ = (
            self.has_surface,
            self.generation,
            self.device_lost,
            self.last_loss_reason,
        );
        todo!("T229 behaviour step")
    }

    /// Number of surface generations created so far.
    #[must_use]
    pub fn generation(&self) -> u64 {
        todo!("T229 behaviour step")
    }

    /// Records `APP_CMD_INIT_WINDOW`, returning the new surface generation.
    ///
    /// Recreating a surface after a previous generation marks `device_lost`
    /// with [`SurfaceLossReason::Recreated`].
    pub fn on_init_window(&mut self) -> u64 {
        todo!("T229 behaviour step")
    }

    /// Records `APP_CMD_TERM_WINDOW`, marking the surface as detached.
    pub fn on_term_window(&mut self) {
        todo!("T229 behaviour step")
    }

    /// Inspects an EGL error code from `eglSwapBuffers` or `eglMakeCurrent`.
    ///
    /// Marks `device_lost` and returns `true` for [`EGL_CONTEXT_LOST`] and
    /// [`EGL_BAD_SURFACE`]; returns `false` for other codes.
    pub fn on_egl_error(&mut self, error: i32) -> bool {
        let _ = error;
        todo!("T229 behaviour step")
    }

    /// Takes and clears the sticky device-loss flag (ADR-T189-2).
    pub fn take_device_lost(&mut self) -> bool {
        todo!("T229 behaviour step")
    }

    /// Most recent surface-loss reason, if any.
    #[must_use]
    pub fn last_loss_reason(&self) -> Option<SurfaceLossReason> {
        todo!("T229 behaviour step")
    }
}

/// One candidate EGL framebuffer configuration requested on Android.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EglConfigPlan {
    /// Requested MSAA sample count (`0` disables MSAA).
    pub samples: i32,
    /// Requested alpha channel bits (`0` for opaque, `8` for RGBA8).
    pub alpha_bits: i32,
    /// Whether `EGL_OPENGL_ES3_BIT` is required.
    pub es3_bit: bool,
    /// Whether `EGL_WINDOW_BIT` is required.
    pub window_bit: bool,
}

impl EglConfigPlan {
    /// Ordered EGL config candidates: 4× MSAA opaque, non-MSAA opaque,
    /// then plain RGBA8 (all OpenGL ES 3.0 window configs).
    #[must_use]
    pub fn candidates() -> [Self; 3] {
        todo!("T229 behaviour step")
    }
}

#[cfg(target_os = "android")]
mod native {
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void};

    use super::{EglConfigPlan, SurfaceState};
    use crate::android::ffi::{ANativeWindow, AndroidLib};
    use crate::egl::{ContextError, GlContext};
    use crate::loader::Library;

    type EglPtr = *mut c_void;
    type EglInt = i32;

    /// Loaded `libEGL.so` function table for Android window surfaces.
    #[derive(Debug)]
    struct AndroidEglApi {
        // TEST: egl_surface_init_creates_first_generation_without_device_loss
        get_proc_address: unsafe extern "C" fn(*const c_char) -> *const c_void,
        get_error: unsafe extern "C" fn() -> EglInt,
        get_display: unsafe extern "C" fn(EglPtr) -> EglPtr,
        initialize: unsafe extern "C" fn(EglPtr, *mut EglInt, *mut EglInt) -> u32,
        bind_api: unsafe extern "C" fn(u32) -> u32,
        // TEST: egl_config_candidates_prefer_msaa_then_opaque_then_rgba8
        choose_config: unsafe extern "C" fn(EglPtr, *const EglInt, *mut EglPtr, EglInt, *mut EglInt) -> u32,
        get_config_attrib: unsafe extern "C" fn(EglPtr, EglPtr, EglInt, *mut EglInt) -> u32,
        create_context: unsafe extern "C" fn(EglPtr, EglPtr, EglPtr, *const EglInt) -> EglPtr,
        destroy_context: unsafe extern "C" fn(EglPtr, EglPtr) -> u32,
        // TEST: egl_surface_term_and_reinit_marks_device_lost_once
        create_window_surface: unsafe extern "C" fn(EglPtr, EglPtr, EglPtr, *const EglInt) -> EglPtr,
        destroy_surface: unsafe extern "C" fn(EglPtr, EglPtr) -> u32,
        make_current: unsafe extern "C" fn(EglPtr, EglPtr, EglPtr, EglPtr) -> u32,
        // TEST: egl_surface_swap_error_context_lost_or_bad_surface_marks_device_lost
        swap_buffers: unsafe extern "C" fn(EglPtr, EglPtr) -> u32,
        terminate: unsafe extern "C" fn(EglPtr) -> u32,
        _library: Library,
    }

    /// Android EGL/OpenGL ES 3.0 context bound to an `ANativeWindow` surface.
    #[derive(Debug)]
    pub struct AndroidEglContext {
        api: AndroidEglApi,
        display: EglPtr,
        config: EglPtr,
        native_visual_id: EglInt,
        context: EglPtr,
        surface: EglPtr,
        state: RefCell<SurfaceState>,
    }

    impl AndroidEglContext {
        /// Opens `libEGL.so`, initializes `EGL_DEFAULT_DISPLAY`, selects a
        /// config from [`EglConfigPlan::candidates`], and creates an OpenGL ES
        /// 3.0 context.
        ///
        /// # Errors
        /// Returns [`ContextError`] if `libEGL.so` cannot be loaded or no
        /// OpenGL ES 3.0 config/context can be created.
        pub fn new() -> Result<Self, ContextError> {
            let _ = EglConfigPlan::candidates;
            todo!("T229 behaviour step")
        }

        /// Configures the `ANativeWindow` buffer geometry and creates an
        /// `EGLSurface` for it.
        ///
        /// # Errors
        /// Returns [`ContextError`] if surface creation or `eglMakeCurrent`
        /// fails.
        ///
        /// # Safety
        /// `window` must be a live, non-null `ANativeWindow` pointer from
        /// `onNativeWindowCreated` that remains valid until
        /// [`Self::detach_window`] is called.
        // TEST: egl_surface_term_and_reinit_marks_device_lost_once
        pub unsafe fn attach_window(
            &mut self,
            window: *mut ANativeWindow,
            android: &AndroidLib,
        ) -> Result<(), ContextError> {
            let _ = (
                window,
                android,
                &self.api,
                self.display,
                self.config,
                self.native_visual_id,
                self.context,
                self.surface,
                &self.state,
            );
            todo!("T229 behaviour step")
        }

        /// Destroys the current `EGLSurface`, unbinds it from the thread, and
        /// marks the surface detached.
        pub fn detach_window(&mut self) {
            let _ = (
                self.api.get_proc_address,
                self.api.get_error,
                self.api.get_display,
                self.api.initialize,
                self.api.bind_api,
                self.api.choose_config,
                self.api.get_config_attrib,
                self.api.create_context,
                self.api.destroy_context,
                self.api.create_window_surface,
                self.api.destroy_surface,
                self.api.make_current,
                self.api.swap_buffers,
                self.api.terminate,
                &self.api._library,
            );
            todo!("T229 behaviour step")
        }

        /// Whether an `EGLSurface` is currently attached.
        #[must_use]
        pub fn has_surface(&self) -> bool {
            todo!("T229 behaviour step")
        }

        /// Takes and clears the sticky surface/device-loss flag (ADR-T189-2).
        pub fn take_surface_lost(&self) -> bool {
            todo!("T229 behaviour step")
        }
    }

    impl GlContext for AndroidEglContext {
        fn make_current(&self) -> Result<(), ContextError> {
            todo!("T229 behaviour step")
        }

        fn swap_buffers(&self) -> Result<(), ContextError> {
            todo!("T229 behaviour step")
        }

        fn proc_address(&self, name: &str) -> Option<*const c_void> {
            let _ = name;
            todo!("T229 behaviour step")
        }
    }

    impl Drop for AndroidEglContext {
        fn drop(&mut self) {
            self.detach_window();
        }
    }
}

#[cfg(target_os = "android")]
pub use native::AndroidEglContext;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egl_surface_init_creates_first_generation_without_device_loss() {
        // Arrange
        let mut state = SurfaceState::new();
        assert!(!state.has_surface());
        assert_eq!(state.generation(), 0);
        assert!(!state.take_device_lost());

        // Act
        let generation = state.on_init_window();

        // Assert
        assert_eq!(generation, 1);
        assert!(state.has_surface());
        assert_eq!(state.generation(), 1);
        assert!(!state.take_device_lost());
        assert_eq!(state.last_loss_reason(), None);
    }

    #[test]
    fn egl_surface_term_and_reinit_marks_device_lost_once() {
        // Arrange
        let mut state = SurfaceState::new();
        let _ = state.on_init_window();
        state.on_term_window();
        assert!(!state.has_surface());

        // Act
        let generation = state.on_init_window();

        // Assert
        assert_eq!(generation, 2);
        assert!(state.has_surface());
        assert_eq!(state.last_loss_reason(), Some(SurfaceLossReason::Recreated));
        assert!(state.take_device_lost());
        assert!(!state.take_device_lost());
    }

    #[test]
    fn egl_surface_swap_error_context_lost_or_bad_surface_marks_device_lost() {
        // Arrange
        let mut state = SurfaceState::new();
        let _ = state.on_init_window();

        // Act / Assert: unrelated EGL code does not trigger device loss.
        assert!(!state.on_egl_error(0x3000));
        assert!(!state.take_device_lost());

        // Act / Assert: EGL_CONTEXT_LOST triggers sticky device loss once.
        assert!(state.on_egl_error(EGL_CONTEXT_LOST));
        assert_eq!(
            state.last_loss_reason(),
            Some(SurfaceLossReason::ContextLost)
        );
        assert!(state.take_device_lost());
        assert!(!state.take_device_lost());

        // Act / Assert: EGL_BAD_SURFACE triggers sticky device loss once.
        assert!(state.on_egl_error(EGL_BAD_SURFACE));
        assert_eq!(
            state.last_loss_reason(),
            Some(SurfaceLossReason::BadSurface)
        );
        assert!(state.take_device_lost());
        assert!(!state.take_device_lost());
    }

    #[test]
    fn egl_config_candidates_prefer_msaa_then_opaque_then_rgba8() {
        // Arrange / Act
        let plans = EglConfigPlan::candidates();

        // Assert
        assert_eq!(plans.len(), 3);
        assert_eq!(plans[0].samples, 4);
        assert_eq!(plans[0].alpha_bits, 0);
        assert!(plans[0].es3_bit);
        assert!(plans[0].window_bit);

        assert_eq!(plans[1].samples, 0);
        assert_eq!(plans[1].alpha_bits, 0);
        assert!(plans[1].es3_bit);
        assert!(plans[1].window_bit);

        assert_eq!(plans[2].samples, 0);
        assert_eq!(plans[2].alpha_bits, 8);
        assert!(plans[2].es3_bit);
        assert!(plans[2].window_bit);
    }
}
