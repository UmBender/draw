//! Android EGL surface state machine, config selection plan, and
//! `ANativeWindow` EGL context (T229, ADR-T229-1).

#![cfg_attr(target_os = "android", allow(unsafe_code))]

/// EGL error code `EGL_BAD_SURFACE` (`0x300D`).
pub const EGL_BAD_SURFACE: i32 = 0x300D;

/// EGL error code `EGL_CONTEXT_LOST` (`0x300E`).
pub const EGL_CONTEXT_LOST: i32 = 0x300E;

/// Maximum frames to wait for `eglQuerySurface` to catch up with `ANativeWindow`
/// via `eglSwapBuffers` before recreating the `EGLSurface` (ADR-T234-1).
pub const MAX_SURFACE_LAG_FRAMES: u8 = 2;

/// Maximum in-place `EGLSurface` recreation attempts per distinct target size
/// before stopping retries (ADR-T234-1).
pub const MAX_SURFACE_RECREATE_ATTEMPTS: u8 = 1;

/// Action returned by [`SurfaceResizeState::reconcile`] when synchronizing
/// `ANativeWindow` dimensions with the currently dequeued `EGLSurface`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceSyncAction {
    /// Window and `EGLSurface` dimensions match and no redraw is pending.
    Steady,
    /// Present using the currently dequeued `EGLSurface` dimensions.
    Present {
        /// Physical `(width, height)` of the active backbuffer to render into.
        size: (u32, u32),
        /// Whether the settled surface size changed or an explicit redraw was requested.
        size_changed: bool,
        /// Whether a follow-up frame must be scheduled immediately to dequeue a resized buffer.
        schedule_redraw: bool,
    },
    /// Recreate the `EGLSurface` in-place (preserving `EGLContext`) for `target_size`.
    RecreateSurface {
        /// Physical `(width, height)` reported by `ANativeWindow`.
        target_size: (u32, u32),
    },
}

/// Pure, host-testable state machine reconciling `ANativeWindow` dimensions
/// against `eglQuerySurface` backbuffer lag on Mali-G52 and similar GPUs
/// (ADR-T234-1).
#[derive(Debug, Clone, Default)]
pub struct SurfaceResizeState {
    settled_size: Option<(u32, u32)>,
    pending_target: Option<(u32, u32)>,
    lag_frames: u8,
    recreate_attempts: u8,
    redraw_needed: bool,
}

impl SurfaceResizeState {
    /// Creates an empty surface resize reconciliation state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Last settled physical `(width, height)` where window and EGL agreed.
    #[must_use]
    pub fn settled_size(&self) -> Option<(u32, u32)> {
        self.settled_size
    }

    /// Records an explicit redraw request (`onNativeWindowRedrawNeeded`).
    pub fn mark_redraw_needed(&mut self) {
        self.redraw_needed = true;
    }

    /// Clears settled and pending tracking when the `EGLSurface` is detached.
    pub fn on_surface_detached(&mut self) {
        self.settled_size = None;
        self.pending_target = None;
        self.lag_frames = 0;
        self.recreate_attempts = 0;
        self.redraw_needed = false;
    }

    /// Records the result of an in-place `EGLSurface` recreation.
    pub fn on_surface_recreated(&mut self, queried_size: Option<(u32, u32)>) {
        self.recreate_attempts = self.recreate_attempts.saturating_add(1);
        self.redraw_needed = true;
        if queried_size.is_some_and(|(w, h)| w > 0 && h > 0) && queried_size == self.pending_target
        {
            self.lag_frames = 0;
        }
    }

    /// Reconciles live `ANativeWindow` and `eglQuerySurface` sizes into a
    /// [`SurfaceSyncAction`].
    pub fn reconcile(
        &mut self,
        window_size: Option<(u32, u32)>,
        egl_size: Option<(u32, u32)>,
    ) -> SurfaceSyncAction {
        let has_zero = |size: Option<(u32, u32)>| size.is_some_and(|(w, h)| w == 0 || h == 0);
        if has_zero(window_size) || has_zero(egl_size) {
            return SurfaceSyncAction::Steady;
        }
        let (win, egl) = match (window_size, egl_size) {
            (Some(win), Some(egl)) => (win, egl),
            (Some(win), None) => (win, win),
            (None, Some(egl)) => (egl, egl),
            (None, None) => return SurfaceSyncAction::Steady,
        };

        if win == egl {
            self.pending_target = None;
            self.lag_frames = 0;
            self.recreate_attempts = 0;
            let forced = std::mem::take(&mut self.redraw_needed);
            let size_changed = self.settled_size != Some(win) || forced;
            self.settled_size = Some(win);
            return if size_changed {
                SurfaceSyncAction::Present {
                    size: win,
                    size_changed: true,
                    schedule_redraw: false,
                }
            } else {
                SurfaceSyncAction::Steady
            };
        }

        if self.pending_target != Some(win) {
            self.pending_target = Some(win);
            self.lag_frames = 0;
            self.recreate_attempts = 0;
        }

        if self.lag_frames < MAX_SURFACE_LAG_FRAMES {
            self.lag_frames = self.lag_frames.saturating_add(1);
            let forced = std::mem::take(&mut self.redraw_needed);
            let size_changed = self.settled_size != Some(egl) || forced;
            self.settled_size = Some(egl);
            return SurfaceSyncAction::Present {
                size: egl,
                size_changed,
                schedule_redraw: true,
            };
        }

        if self.recreate_attempts < MAX_SURFACE_RECREATE_ATTEMPTS {
            return SurfaceSyncAction::RecreateSurface { target_size: win };
        }

        let forced = std::mem::take(&mut self.redraw_needed);
        let size_changed = self.settled_size != Some(egl) || forced;
        self.settled_size = Some(egl);
        if size_changed {
            SurfaceSyncAction::Present {
                size: egl,
                size_changed: true,
                schedule_redraw: false,
            }
        } else {
            SurfaceSyncAction::Steady
        }
    }
}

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
        Self::default()
    }

    /// Whether a native window surface is currently attached.
    #[must_use]
    pub fn has_surface(&self) -> bool {
        self.has_surface
    }

    /// Number of surface generations created so far.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Records `APP_CMD_INIT_WINDOW`, returning the new surface generation.
    ///
    /// Recreating a surface after a previous generation marks `device_lost`
    /// with [`SurfaceLossReason::Recreated`].
    pub fn on_init_window(&mut self) -> u64 {
        if self.generation > 0 {
            self.device_lost = true;
            self.last_loss_reason = Some(SurfaceLossReason::Recreated);
        }
        self.generation = self.generation.saturating_add(1);
        self.has_surface = true;
        self.generation
    }

    /// Records `APP_CMD_TERM_WINDOW`, marking the surface as detached.
    pub fn on_term_window(&mut self) {
        self.has_surface = false;
    }

    /// Inspects an EGL error code from `eglSwapBuffers` or `eglMakeCurrent`.
    ///
    /// Marks `device_lost` and returns `true` for [`EGL_CONTEXT_LOST`] and
    /// [`EGL_BAD_SURFACE`]; returns `false` for other codes.
    pub fn on_egl_error(&mut self, error: i32) -> bool {
        match error {
            EGL_CONTEXT_LOST => {
                self.device_lost = true;
                self.last_loss_reason = Some(SurfaceLossReason::ContextLost);
                true
            }
            EGL_BAD_SURFACE => {
                self.device_lost = true;
                self.last_loss_reason = Some(SurfaceLossReason::BadSurface);
                true
            }
            _ => false,
        }
    }

    /// Non-destructively peeks the sticky device-loss flag (ADR-T234-1).
    #[must_use]
    pub fn is_device_lost(&self) -> bool {
        self.device_lost
    }

    /// Takes and clears the sticky device-loss flag (ADR-T189-2).
    pub fn take_device_lost(&mut self) -> bool {
        std::mem::replace(&mut self.device_lost, false)
    }

    /// Most recent surface-loss reason, if any.
    #[must_use]
    pub fn last_loss_reason(&self) -> Option<SurfaceLossReason> {
        self.last_loss_reason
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
        [
            Self {
                samples: 4,
                alpha_bits: 0,
                es3_bit: true,
                window_bit: true,
            },
            Self {
                samples: 0,
                alpha_bits: 0,
                es3_bit: true,
                window_bit: true,
            },
            Self {
                samples: 0,
                alpha_bits: 8,
                es3_bit: true,
                window_bit: true,
            },
        ]
    }
}

#[cfg(target_os = "android")]
mod native {
    use std::cell::RefCell;
    use std::ffi::{CString, c_char, c_void};
    use std::ptr::{null, null_mut};

    use super::{EGL_BAD_SURFACE, EglConfigPlan, SurfaceState};
    use crate::android::ffi::{ANativeWindow, AndroidLib};
    use crate::egl::{ContextError, GlContext};
    use crate::loader::Library;

    type EglPtr = *mut c_void;
    type EglInt = i32;

    const EGL_NONE: EglInt = 0x3038;
    const EGL_SURFACE_TYPE: EglInt = 0x3033;
    const EGL_RENDERABLE_TYPE: EglInt = 0x3040;
    const EGL_WINDOW_BIT: EglInt = 0x4;
    const EGL_OPENGL_ES3_BIT: EglInt = 0x40;
    const EGL_RED_SIZE: EglInt = 0x3022;
    const EGL_GREEN_SIZE: EglInt = 0x3023;
    const EGL_BLUE_SIZE: EglInt = 0x3024;
    const EGL_ALPHA_SIZE: EglInt = 0x3021;
    const EGL_SAMPLES: EglInt = 0x3031;
    const EGL_NATIVE_VISUAL_ID: EglInt = 0x302E;
    const EGL_CONTEXT_MAJOR_VERSION: EglInt = 0x3098;
    const EGL_CONTEXT_MINOR_VERSION: EglInt = 0x30FB;
    const EGL_OPENGL_ES_API: u32 = 0x30A0;
    const EGL_WIDTH: EglInt = 0x3057;
    const EGL_HEIGHT: EglInt = 0x3058;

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
        choose_config:
            unsafe extern "C" fn(EglPtr, *const EglInt, *mut EglPtr, EglInt, *mut EglInt) -> u32,
        get_config_attrib: unsafe extern "C" fn(EglPtr, EglPtr, EglInt, *mut EglInt) -> u32,
        query_surface: unsafe extern "C" fn(EglPtr, EglPtr, EglInt, *mut EglInt) -> u32,
        create_context: unsafe extern "C" fn(EglPtr, EglPtr, EglPtr, *const EglInt) -> EglPtr,
        destroy_context: unsafe extern "C" fn(EglPtr, EglPtr) -> u32,
        // TEST: egl_surface_term_and_reinit_marks_device_lost_once
        create_window_surface:
            unsafe extern "C" fn(EglPtr, EglPtr, EglPtr, *const EglInt) -> EglPtr,
        destroy_surface: unsafe extern "C" fn(EglPtr, EglPtr) -> u32,
        make_current: unsafe extern "C" fn(EglPtr, EglPtr, EglPtr, EglPtr) -> u32,
        // TEST: egl_surface_swap_error_context_lost_or_bad_surface_marks_device_lost
        swap_buffers: unsafe extern "C" fn(EglPtr, EglPtr) -> u32,
        terminate: unsafe extern "C" fn(EglPtr) -> u32,
        _library: Library,
    }

    impl AndroidEglApi {
        fn load() -> Result<Self, ContextError> {
            let lib = Library::open("libEGL.so")?;
            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: each symbol signature matches the standard Android EGL 1.5 C ABI,
            // and `_library` keeps `libEGL.so` open for as long as the function pointers live.
            let api = unsafe {
                Self {
                    get_proc_address: *lib.symbol("eglGetProcAddress")?,
                    get_error: *lib.symbol("eglGetError")?,
                    get_display: *lib.symbol("eglGetDisplay")?,
                    initialize: *lib.symbol("eglInitialize")?,
                    bind_api: *lib.symbol("eglBindAPI")?,
                    choose_config: *lib.symbol("eglChooseConfig")?,
                    get_config_attrib: *lib.symbol("eglGetConfigAttrib")?,
                    query_surface: *lib.symbol("eglQuerySurface")?,
                    create_context: *lib.symbol("eglCreateContext")?,
                    destroy_context: *lib.symbol("eglDestroyContext")?,
                    create_window_surface: *lib.symbol("eglCreateWindowSurface")?,
                    destroy_surface: *lib.symbol("eglDestroySurface")?,
                    make_current: *lib.symbol("eglMakeCurrent")?,
                    swap_buffers: *lib.symbol("eglSwapBuffers")?,
                    terminate: *lib.symbol("eglTerminate")?,
                    _library: Library::open("libEGL.so")?,
                }
            };
            drop(lib);
            Ok(api)
        }

        fn last_error(&self) -> EglInt {
            // TEST: egl_surface_swap_error_context_lost_or_bad_surface_marks_device_lost
            // SAFETY: `eglGetError` takes no arguments and is always safe to call.
            unsafe { (self.get_error)() }
        }

        fn failed(&self, call: &'static str) -> ContextError {
            ContextError::Call {
                call,
                code: self.last_error(),
            }
        }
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
            let api = AndroidEglApi::load()?;
            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: `null_mut()` requests `EGL_DEFAULT_DISPLAY`.
            let display = unsafe { (api.get_display)(null_mut()) };
            if display.is_null() {
                return Err(ContextError::NoDisplay);
            }

            let mut major = 0;
            let mut minor = 0;
            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: `display` came from `eglGetDisplay` and `major`/`minor` are valid out pointers.
            if unsafe { (api.initialize)(display, &raw mut major, &raw mut minor) } == 0 {
                return Err(api.failed("eglInitialize"));
            }

            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: `EGL_OPENGL_ES_API` is a valid EGL client API constant.
            if unsafe { (api.bind_api)(EGL_OPENGL_ES_API) } == 0 {
                let err = api.failed("eglBindAPI");
                // TEST: egl_surface_init_creates_first_generation_without_device_loss
                // SAFETY: `display` was initialized above and no contexts/surfaces exist yet.
                let _ = unsafe { (api.terminate)(display) };
                return Err(err);
            }

            let mut chosen_config: EglPtr = null_mut();
            for plan in EglConfigPlan::candidates() {
                let mut attrs = Vec::with_capacity(16);
                if plan.window_bit {
                    attrs.extend_from_slice(&[EGL_SURFACE_TYPE, EGL_WINDOW_BIT]);
                }
                if plan.es3_bit {
                    attrs.extend_from_slice(&[EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT]);
                }
                attrs.extend_from_slice(&[
                    EGL_RED_SIZE,
                    8,
                    EGL_GREEN_SIZE,
                    8,
                    EGL_BLUE_SIZE,
                    8,
                    EGL_ALPHA_SIZE,
                    plan.alpha_bits,
                ]);
                if plan.samples > 0 {
                    attrs.extend_from_slice(&[EGL_SAMPLES, plan.samples]);
                }
                attrs.push(EGL_NONE);

                let mut config: EglPtr = null_mut();
                let mut count: EglInt = 0;
                // TEST: egl_config_candidates_prefer_msaa_then_opaque_then_rgba8
                // SAFETY: `attrs` is `EGL_NONE`-terminated, `config` holds 1 slot, and `count` is a valid out pointer.
                let ok = unsafe {
                    (api.choose_config)(display, attrs.as_ptr(), &raw mut config, 1, &raw mut count)
                };
                if ok != 0 && count >= 1 && !config.is_null() {
                    chosen_config = config;
                    break;
                }
            }

            if chosen_config.is_null() {
                // TEST: egl_config_candidates_prefer_msaa_then_opaque_then_rgba8
                // SAFETY: `display` was initialized above and has no live resources.
                let _ = unsafe { (api.terminate)(display) };
                return Err(ContextError::Unsupported("an RGBA8 OpenGL ES 3 config"));
            }

            let mut native_visual_id: EglInt = 0;
            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: `display` and `chosen_config` came from EGL and `native_visual_id` is a valid out pointer.
            if unsafe {
                (api.get_config_attrib)(
                    display,
                    chosen_config,
                    EGL_NATIVE_VISUAL_ID,
                    &raw mut native_visual_id,
                )
            } == 0
            {
                let err = api.failed("eglGetConfigAttrib");
                // TEST: egl_surface_init_creates_first_generation_without_device_loss
                // SAFETY: `display` was initialized above and has no live contexts/surfaces.
                let _ = unsafe { (api.terminate)(display) };
                return Err(err);
            }

            let ctx_attrs = [
                EGL_CONTEXT_MAJOR_VERSION,
                3,
                EGL_CONTEXT_MINOR_VERSION,
                0,
                EGL_NONE,
            ];
            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: `display` and `chosen_config` came from EGL, and `ctx_attrs` is `EGL_NONE`-terminated.
            let context = unsafe {
                (api.create_context)(display, chosen_config, null_mut(), ctx_attrs.as_ptr())
            };
            if context.is_null() {
                let err = api.failed("eglCreateContext");
                // TEST: egl_surface_init_creates_first_generation_without_device_loss
                // SAFETY: `display` was initialized above and context creation failed.
                let _ = unsafe { (api.terminate)(display) };
                return Err(err);
            }

            Ok(Self {
                api,
                display,
                config: chosen_config,
                native_visual_id,
                context,
                surface: null_mut(),
                state: RefCell::new(SurfaceState::new()),
            })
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
            if window.is_null() {
                return Err(ContextError::NoDisplay);
            }
            if !self.surface.is_null() {
                self.detach_window();
            }

            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: caller guarantees `window` is a valid, live `ANativeWindow` pointer.
            let _ =
                unsafe { android.window_set_buffers_geometry(window, 0, 0, self.native_visual_id) };

            // TEST: egl_surface_term_and_reinit_marks_device_lost_once
            // SAFETY: `self.display` and `self.config` are valid EGL handles and `window` is a valid `ANativeWindow*`.
            let surface = unsafe {
                (self.api.create_window_surface)(self.display, self.config, window.cast(), null())
            };
            if surface.is_null() {
                let code = self.api.last_error();
                let _ = self.state.borrow_mut().on_egl_error(code);
                return Err(ContextError::Call {
                    call: "eglCreateWindowSurface",
                    code,
                });
            }

            self.surface = surface;
            if let Err(err) = self.make_current() {
                // TEST: egl_surface_term_and_reinit_marks_device_lost_once
                // SAFETY: `self.surface` was created above and failed to bind.
                let _ = unsafe { (self.api.destroy_surface)(self.display, self.surface) };
                self.surface = null_mut();
                return Err(err);
            }

            let _ = self.state.borrow_mut().on_init_window();
            Ok(())
        }

        /// Destroys the current `EGLSurface`, unbinds it from the thread, and
        /// marks the surface detached.
        pub fn detach_window(&mut self) {
            // TEST: egl_surface_term_and_reinit_marks_device_lost_once
            // SAFETY: unbinding the current thread's EGL context with null handles is valid on a live display.
            let _ = unsafe {
                (self.api.make_current)(self.display, null_mut(), null_mut(), null_mut())
            };
            if !self.surface.is_null() {
                // TEST: egl_surface_term_and_reinit_marks_device_lost_once
                // SAFETY: `self.surface` belongs to `self.display` and is no longer current.
                let _ = unsafe { (self.api.destroy_surface)(self.display, self.surface) };
                self.surface = null_mut();
            }
            self.state.borrow_mut().on_term_window();
        }

        /// Whether an `EGLSurface` is currently attached.
        #[must_use]
        pub fn has_surface(&self) -> bool {
            !self.surface.is_null() && self.state.borrow().has_surface()
        }

        /// Queries the live physical `(width, height)` of the attached
        /// `EGLSurface` via `eglQuerySurface`.
        #[must_use]
        pub fn query_surface_size(&self) -> Option<(u32, u32)> {
            if self.surface.is_null() {
                return None;
            }
            let mut width: EglInt = 0;
            let mut height: EglInt = 0;
            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: `display` and `surface` are live EGL handles owned by `self`, and out pointers are valid.
            let ok_w = unsafe {
                (self.api.query_surface)(self.display, self.surface, EGL_WIDTH, &raw mut width)
            };
            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: `display` and `surface` are live EGL handles owned by `self`, and out pointers are valid.
            let ok_h = unsafe {
                (self.api.query_surface)(self.display, self.surface, EGL_HEIGHT, &raw mut height)
            };
            if ok_w != 0 && ok_h != 0 && width > 0 && height > 0 {
                Some((width as u32, height as u32))
            } else {
                None
            }
        }

        /// Recreates only the `EGLSurface` for an in-place resize without
        /// destroying `EGLContext` or raising `device_lost` (ADR-T234-1).
        ///
        /// # Errors
        /// Returns [`ContextError`] if surface creation or `eglMakeCurrent`
        /// fails.
        ///
        /// # Safety
        /// `window` must be a live, non-null `ANativeWindow` pointer that
        /// remains valid until [`Self::detach_window`] is called.
        // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
        pub unsafe fn recreate_window_surface(
            &mut self,
            window: *mut ANativeWindow,
            android: &AndroidLib,
        ) -> Result<Option<(u32, u32)>, ContextError> {
            if window.is_null() {
                return Err(ContextError::NoDisplay);
            }
            // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
            // SAFETY: unbinding the current thread's EGL context with null handles is valid on a live display.
            let _ = unsafe {
                (self.api.make_current)(self.display, null_mut(), null_mut(), null_mut())
            };
            if !self.surface.is_null() {
                // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
                // SAFETY: `self.surface` belongs to `self.display` and was just unbound.
                let _ = unsafe { (self.api.destroy_surface)(self.display, self.surface) };
                self.surface = null_mut();
            }

            // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
            // SAFETY: caller guarantees `window` is a valid, live `ANativeWindow` pointer.
            let _ =
                unsafe { android.window_set_buffers_geometry(window, 0, 0, self.native_visual_id) };

            // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
            // SAFETY: `self.display` and `self.config` are valid EGL handles and `window` is a valid `ANativeWindow*`.
            let surface = unsafe {
                (self.api.create_window_surface)(self.display, self.config, window.cast(), null())
            };
            if surface.is_null() {
                let code = self.api.last_error();
                let mut state = self.state.borrow_mut();
                let _ = state.on_egl_error(code);
                state.on_term_window();
                return Err(ContextError::Call {
                    call: "eglCreateWindowSurface",
                    code,
                });
            }

            self.surface = surface;
            if let Err(err) = self.make_current() {
                // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
                // SAFETY: `self.surface` was created above and failed to bind.
                let _ = unsafe { (self.api.destroy_surface)(self.display, self.surface) };
                self.surface = null_mut();
                self.state.borrow_mut().on_term_window();
                return Err(err);
            }

            Ok(self.query_surface_size())
        }

        /// Non-destructively checks whether the sticky surface/device-loss flag
        /// is currently set (ADR-T234-1).
        #[must_use]
        pub fn is_surface_lost(&self) -> bool {
            self.state.borrow().is_device_lost()
        }

        /// Takes and clears the sticky surface/device-loss flag (ADR-T189-2).
        pub fn take_surface_lost(&self) -> bool {
            self.state.borrow_mut().take_device_lost()
        }
    }

    impl GlContext for AndroidEglContext {
        fn make_current(&self) -> Result<(), ContextError> {
            if self.surface.is_null() {
                let _ = self.state.borrow_mut().on_egl_error(EGL_BAD_SURFACE);
                return Err(ContextError::Call {
                    call: "eglMakeCurrent",
                    code: EGL_BAD_SURFACE,
                });
            }
            // TEST: egl_surface_swap_error_context_lost_or_bad_surface_marks_device_lost
            // SAFETY: `display`, `surface`, and `context` are live EGL handles owned by `self`.
            let ok = unsafe {
                (self.api.make_current)(self.display, self.surface, self.surface, self.context)
            };
            if ok == 0 {
                let code = self.api.last_error();
                let _ = self.state.borrow_mut().on_egl_error(code);
                return Err(ContextError::Call {
                    call: "eglMakeCurrent",
                    code,
                });
            }
            Ok(())
        }

        fn swap_buffers(&self) -> Result<(), ContextError> {
            if self.surface.is_null() {
                let _ = self.state.borrow_mut().on_egl_error(EGL_BAD_SURFACE);
                return Err(ContextError::Call {
                    call: "eglSwapBuffers",
                    code: EGL_BAD_SURFACE,
                });
            }
            // TEST: egl_surface_swap_error_context_lost_or_bad_surface_marks_device_lost
            // SAFETY: `display` and `surface` are live EGL handles owned by `self`.
            let ok = unsafe { (self.api.swap_buffers)(self.display, self.surface) };
            if ok == 0 {
                let code = self.api.last_error();
                let _ = self.state.borrow_mut().on_egl_error(code);
                return Err(ContextError::Call {
                    call: "eglSwapBuffers",
                    code,
                });
            }
            Ok(())
        }

        fn proc_address(&self, name: &str) -> Option<*const c_void> {
            let c_name = CString::new(name).ok()?;
            // TEST: egl_surface_init_creates_first_generation_without_device_loss
            // SAFETY: `c_name` is a valid NUL-terminated ASCII/UTF-8 symbol name.
            let ptr = unsafe { (self.api.get_proc_address)(c_name.as_ptr()) };
            (!ptr.is_null()).then_some(ptr)
        }
    }

    impl Drop for AndroidEglContext {
        fn drop(&mut self) {
            self.detach_window();
            if !self.context.is_null() {
                // TEST: egl_surface_term_and_reinit_marks_device_lost_once
                // SAFETY: `self.context` belongs to `self.display` and was unbound by `detach_window`.
                let _ = unsafe { (self.api.destroy_context)(self.display, self.context) };
                self.context = null_mut();
            }
            if !self.display.is_null() {
                // TEST: egl_surface_term_and_reinit_marks_device_lost_once
                // SAFETY: surface and context have already been destroyed on `self.display`.
                let _ = unsafe { (self.api.terminate)(self.display) };
                self.display = null_mut();
            }
        }
    }

    /// Cloneable handle to the active [`AndroidEglContext`] and its current
    /// physical pixel size, shared between [`crate::android::AndroidPlatform`]
    /// and the shell's `GlGpu`.
    #[derive(Clone)]
    pub struct SharedGl {
        ctx: std::rc::Rc<RefCell<AndroidEglContext>>,
        size: std::rc::Rc<std::cell::Cell<(u32, u32)>>,
    }

    impl std::fmt::Debug for SharedGl {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("SharedGl")
                .field("size", &self.size.get())
                .finish_non_exhaustive()
        }
    }

    impl SharedGl {
        /// Wraps an initialized [`AndroidEglContext`] and its initial physical
        /// window size.
        #[must_use]
        pub fn new(ctx: AndroidEglContext, size: (u32, u32)) -> Self {
            Self {
                ctx: std::rc::Rc::new(RefCell::new(ctx)),
                size: std::rc::Rc::new(std::cell::Cell::new(size)),
            }
        }

        /// Updates the tracked physical window size in pixels.
        pub fn set_window_size(&self, size: (u32, u32)) {
            self.size.set(size);
        }

        /// Current physical window size in pixels.
        #[must_use]
        pub fn window_size(&self) -> (u32, u32) {
            self.size.get()
        }

        /// Attaches a new `ANativeWindow` surface to the shared EGL context.
        ///
        /// # Errors
        /// Propagates [`ContextError`] from [`AndroidEglContext::attach_window`].
        ///
        /// # Safety
        /// `window` must be a valid, live `ANativeWindow` pointer until
        /// [`Self::detach_window`] is called.
        // TEST: egl_surface_term_and_reinit_marks_device_lost_once
        pub unsafe fn attach_window(
            &self,
            window: *mut ANativeWindow,
            android: &AndroidLib,
        ) -> Result<(), ContextError> {
            // TEST: egl_surface_term_and_reinit_marks_device_lost_once
            // SAFETY: caller guarantees `window` is a valid, live `ANativeWindow` pointer.
            unsafe { self.ctx.borrow_mut().attach_window(window, android) }
        }

        /// Detaches the current `EGLSurface`.
        pub fn detach_window(&self) {
            self.ctx.borrow_mut().detach_window();
        }

        /// Whether an `EGLSurface` is currently attached.
        #[must_use]
        pub fn has_surface(&self) -> bool {
            self.ctx.borrow().has_surface()
        }

        /// Queries the live physical `(width, height)` of the attached
        /// `EGLSurface` via `eglQuerySurface`.
        #[must_use]
        pub fn query_surface_size(&self) -> Option<(u32, u32)> {
            self.ctx.borrow().query_surface_size()
        }

        /// Recreates only the `EGLSurface` in-place without marking
        /// `device_lost` (ADR-T234-1).
        ///
        /// # Errors
        /// Propagates [`ContextError`] from
        /// [`AndroidEglContext::recreate_window_surface`].
        ///
        /// # Safety
        /// `window` must be a valid, live `ANativeWindow` pointer until
        /// [`Self::detach_window`] is called.
        // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
        pub unsafe fn recreate_window_surface(
            &self,
            window: *mut ANativeWindow,
            android: &AndroidLib,
        ) -> Result<Option<(u32, u32)>, ContextError> {
            // TEST: regression_t234_repeated_rotations_recreate_surface_bounded_without_seam
            // SAFETY: caller guarantees `window` is a valid, live `ANativeWindow` pointer.
            unsafe {
                self.ctx
                    .borrow_mut()
                    .recreate_window_surface(window, android)
            }
        }

        /// Non-destructively checks whether the sticky surface/device-loss flag
        /// is currently set.
        #[must_use]
        pub fn is_surface_lost(&self) -> bool {
            self.ctx.borrow().is_surface_lost()
        }

        /// Takes and clears the sticky surface/device-loss flag.
        #[must_use]
        pub fn take_surface_lost(&self) -> bool {
            self.ctx.borrow().take_surface_lost()
        }
    }

    impl GlContext for SharedGl {
        fn make_current(&self) -> Result<(), ContextError> {
            self.ctx.borrow().make_current()
        }

        fn swap_buffers(&self) -> Result<(), ContextError> {
            self.ctx.borrow().swap_buffers()
        }

        fn proc_address(&self, name: &str) -> Option<*const c_void> {
            self.ctx.borrow().proc_address(name)
        }
    }
}

#[cfg(target_os = "android")]
pub use native::{AndroidEglContext, SharedGl};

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

    #[test]
    fn regression_t234_stuck_portrait_viewport_after_landscape_portrait_landscape() {
        // Arrange: Mali-G52 bug #1 — L -> P -> L where EGL lags portrait by one
        // frame after rotating back to landscape.
        let mut resize = SurfaceResizeState::new();

        // Act / Assert: initial landscape settles cleanly.
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1920, 1200))),
            SurfaceSyncAction::Present {
                size: (1920, 1200),
                size_changed: true,
                schedule_redraw: false,
            }
        );
        assert_eq!(resize.settled_size(), Some((1920, 1200)));
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1920, 1200))),
            SurfaceSyncAction::Steady
        );

        // Rotate to portrait (1200x1920) and settle.
        assert_eq!(
            resize.reconcile(Some((1200, 1920)), Some((1200, 1920))),
            SurfaceSyncAction::Present {
                size: (1200, 1920),
                size_changed: true,
                schedule_redraw: false,
            }
        );
        assert_eq!(resize.settled_size(), Some((1200, 1920)));

        // Rotate back to landscape while EGL still reports portrait for one frame:
        // must draw at actual backbuffer size (1200x1920) and wake a follow-up frame.
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1200, 1920))),
            SurfaceSyncAction::Present {
                size: (1200, 1920),
                size_changed: false,
                schedule_redraw: true,
            }
        );

        // Next swap dequeues the 1920x1200 landscape buffer: settles immediately.
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1920, 1200))),
            SurfaceSyncAction::Present {
                size: (1920, 1200),
                size_changed: true,
                schedule_redraw: false,
            }
        );
        assert_eq!(resize.settled_size(), Some((1920, 1200)));
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1920, 1200))),
            SurfaceSyncAction::Steady
        );
    }

    #[test]
    fn regression_t234_egl_query_lag_schedules_followup_and_settles_on_swap() {
        // Arrange: Mali-G52 bug #2 — eglQuerySurface lags behind ANativeWindow
        // until eglSwapBuffers dequeues the resized buffer.
        let mut resize = SurfaceResizeState::new();
        let _ = resize.reconcile(Some((1920, 1200)), Some((1920, 1200)));

        // Act: rotate L -> P with 1-frame EGL lag, then swap dequeues portrait.
        let lag = resize.reconcile(Some((1200, 1920)), Some((1920, 1200)));
        let settled = resize.reconcile(Some((1200, 1920)), Some((1200, 1920)));
        let steady = resize.reconcile(Some((1200, 1920)), Some((1200, 1920)));

        // Assert: lag frame schedules redraw at real EGL size; next frame settles.
        assert_eq!(
            lag,
            SurfaceSyncAction::Present {
                size: (1920, 1200),
                size_changed: false,
                schedule_redraw: true,
            }
        );
        assert_eq!(
            settled,
            SurfaceSyncAction::Present {
                size: (1200, 1920),
                size_changed: true,
                schedule_redraw: false,
            }
        );
        assert_eq!(steady, SurfaceSyncAction::Steady);
        assert_eq!(resize.settled_size(), Some((1200, 1920)));

        // Act: if EGL stays stuck past MAX_SURFACE_LAG_FRAMES, escalate to RecreateSurface.
        for _ in 0..MAX_SURFACE_LAG_FRAMES {
            assert_eq!(
                resize.reconcile(Some((1920, 1200)), Some((1200, 1920))),
                SurfaceSyncAction::Present {
                    size: (1200, 1920),
                    size_changed: false,
                    schedule_redraw: true,
                }
            );
        }
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1200, 1920))),
            SurfaceSyncAction::RecreateSurface {
                target_size: (1920, 1200),
            }
        );
    }

    #[test]
    fn regression_t234_repeated_rotations_recreate_surface_bounded_without_seam() {
        // Arrange: Mali-G52 bug #3 — 12 consecutive rotations where EGL requires
        // bounded surface recreation on every orientation change.
        let mut resize = SurfaceResizeState::new();
        let mut current = (1920_u32, 1200_u32);
        let _ = resize.reconcile(Some(current), Some(current));

        // Act / Assert: 12 consecutive rotations each reset their retry budget and
        // never issue a mismatched viewport onto the old backbuffer.
        for step in 0..12_u32 {
            let next = if step % 2 == 0 {
                (1200, 1920)
            } else {
                (1920, 1200)
            };
            for _ in 0..MAX_SURFACE_LAG_FRAMES {
                let action = resize.reconcile(Some(next), Some(current));
                assert_eq!(
                    action,
                    SurfaceSyncAction::Present {
                        size: current,
                        size_changed: false,
                        schedule_redraw: true,
                    }
                );
            }
            assert_eq!(
                resize.reconcile(Some(next), Some(current)),
                SurfaceSyncAction::RecreateSurface { target_size: next }
            );
            resize.on_surface_recreated(Some(next));
            assert_eq!(
                resize.reconcile(Some(next), Some(next)),
                SurfaceSyncAction::Present {
                    size: next,
                    size_changed: true,
                    schedule_redraw: false,
                }
            );
            assert_eq!(resize.settled_size(), Some(next));
            current = next;
        }

        // Assert: recreation attempts are bounded per target size so a permanently
        // mismatched driver never loops forever on RecreateSurface.
        let stuck_target = (1200, 1920);
        for _ in 0..MAX_SURFACE_LAG_FRAMES {
            let _ = resize.reconcile(Some(stuck_target), Some(current));
        }
        assert_eq!(
            resize.reconcile(Some(stuck_target), Some(current)),
            SurfaceSyncAction::RecreateSurface {
                target_size: stuck_target,
            }
        );
        for _ in 0..MAX_SURFACE_RECREATE_ATTEMPTS {
            resize.on_surface_recreated(Some(current));
        }
        let after_cap = resize.reconcile(Some(stuck_target), Some(current));
        assert!(
            !matches!(after_cap, SurfaceSyncAction::RecreateSurface { .. }),
            "expected bounded recreation, got {after_cap:?}"
        );
    }

    #[test]
    fn surface_resize_ignores_zero_dimensions_and_honors_redraw_needed() {
        // Arrange
        let mut resize = SurfaceResizeState::new();

        // Act / Assert: zero and missing sizes are ignored as transitional.
        assert_eq!(resize.reconcile(None, None), SurfaceSyncAction::Steady);
        assert_eq!(
            resize.reconcile(Some((0, 1200)), Some((0, 0))),
            SurfaceSyncAction::Steady
        );
        assert_eq!(
            resize.reconcile(Some((1920, 0)), None),
            SurfaceSyncAction::Steady
        );
        assert_eq!(resize.settled_size(), None);

        // Settle at landscape, then feed zero dimensions: settled size preserved.
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1920, 1200))),
            SurfaceSyncAction::Present {
                size: (1920, 1200),
                size_changed: true,
                schedule_redraw: false,
            }
        );
        assert_eq!(
            resize.reconcile(Some((0, 0)), Some((0, 1200))),
            SurfaceSyncAction::Steady
        );
        assert_eq!(resize.settled_size(), Some((1920, 1200)));

        // Explicit redraw_needed forces one Present with size_changed = true.
        resize.mark_redraw_needed();
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1920, 1200))),
            SurfaceSyncAction::Present {
                size: (1920, 1200),
                size_changed: true,
                schedule_redraw: false,
            }
        );
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1920, 1200))),
            SurfaceSyncAction::Steady
        );

        // Detaching clears settled size so the next attach presents cleanly.
        resize.on_surface_detached();
        assert_eq!(resize.settled_size(), None);
        assert_eq!(
            resize.reconcile(Some((1920, 1200)), Some((1920, 1200))),
            SurfaceSyncAction::Present {
                size: (1920, 1200),
                size_changed: true,
                schedule_redraw: false,
            }
        );
    }
}
