//! Android NDK C ABI definitions and `libandroid.so` dynamic symbol table
//! (T229, ADR-T229-1).
//!
//! All items here compile only on `target_os = "android"` and wrap the NDK
//! symbols loaded through [`crate::loader::Library`] (`dlopen`/`dlsym`).

#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_void};

use crate::loader::{Library, LoadError};

/// `ALOOPER_PREPARE_ALLOW_NON_CALLBACKS` (`<android/looper.h>`).
pub const ALOOPER_PREPARE_ALLOW_NON_CALLBACKS: c_int = 1;
/// `AINPUT_EVENT_TYPE_KEY` (`<android/input.h>`).
pub const AINPUT_EVENT_TYPE_KEY: i32 = 1;
/// `AINPUT_EVENT_TYPE_MOTION` (`<android/input.h>`).
pub const AINPUT_EVENT_TYPE_MOTION: i32 = 2;
/// `AMOTION_EVENT_AXIS_VSCROLL` (`<android/input.h>`).
pub const AMOTION_EVENT_AXIS_VSCROLL: i32 = 9;
/// `AMOTION_EVENT_AXIS_HSCROLL` (`<android/input.h>`).
pub const AMOTION_EVENT_AXIS_HSCROLL: i32 = 10;
/// `ACONFIGURATION_DENSITY_DEFAULT` (`<android/configuration.h>`).
pub const ACONFIGURATION_DENSITY_DEFAULT: i32 = 0;
/// `ACONFIGURATION_DENSITY_NONE` (`<android/configuration.h>`).
pub const ACONFIGURATION_DENSITY_NONE: i32 = 0xffff;

/// Opaque NDK `ANativeWindow` handle.
#[repr(C)]
pub struct ANativeWindow {
    _private: [u8; 0],
}

/// Opaque NDK `AInputQueue` handle.
#[repr(C)]
pub struct AInputQueue {
    _private: [u8; 0],
}

/// Opaque NDK `AInputEvent` handle.
#[repr(C)]
pub struct AInputEvent {
    _private: [u8; 0],
}

/// Opaque NDK `ALooper` handle.
#[repr(C)]
pub struct ALooper {
    _private: [u8; 0],
}

/// Opaque NDK `AConfiguration` handle.
#[repr(C)]
pub struct AConfiguration {
    _private: [u8; 0],
}

/// Opaque NDK `AAssetManager` handle.
#[repr(C)]
pub struct AAssetManager {
    _private: [u8; 0],
}

/// Opaque JNI `JavaVM` handle.
#[repr(C)]
pub struct JavaVM {
    _private: [u8; 0],
}

/// Opaque JNI `JNIEnv` handle.
#[repr(C)]
pub struct JNIEnv {
    _private: [u8; 0],
}

/// NDK `ARect` (`<android/rect.h>`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ARect {
    /// Left coordinate in pixels.
    pub left: i32,
    /// Top coordinate in pixels.
    pub top: i32,
    /// Right coordinate in pixels.
    pub right: i32,
    /// Bottom coordinate in pixels.
    pub bottom: i32,
}

/// NDK `ANativeActivity` (`<android/native_activity.h>`).
#[repr(C)]
pub struct ANativeActivity {
    /// Callback table populated during `ANativeActivity_onCreate`.
    pub callbacks: *mut ANativeActivityCallbacks,
    /// Process `JavaVM` pointer.
    pub vm: *mut JavaVM,
    /// Main thread `JNIEnv` pointer.
    pub env: *mut JNIEnv,
    /// Java `NativeActivity` object reference (`jobject`).
    pub clazz: *mut c_void,
    /// Internal app-private files directory (`UTF-8` C string).
    pub internal_data_path: *const c_char,
    /// External app-private files directory (`UTF-8` C string, may be null).
    pub external_data_path: *const c_char,
    /// Android platform API level (`Build.VERSION.SDK_INT`).
    pub sdk_version: i32,
    /// User-owned opaque pointer set during `ANativeActivity_onCreate`.
    pub instance: *mut c_void,
    /// Activity `AAssetManager` pointer.
    pub asset_manager: *mut AAssetManager,
    /// OBB storage directory path (`UTF-8` C string, may be null).
    pub obb_path: *const c_char,
}

/// NDK `ANativeActivityCallbacks` (`<android/native_activity.h>`).
#[repr(C)]
pub struct ANativeActivityCallbacks {
    // TEST: android_platform_pure_harness_implements_platform_trait
    /// Called on `Activity.onStart()`.
    pub on_start: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    /// Called on `Activity.onResume()`.
    pub on_resume: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    /// Called on `Activity.onSaveInstanceState()`.
    pub on_save_instance_state:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut usize) -> *mut c_void>,
    // TEST: lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering
    /// Called on `Activity.onPause()`.
    pub on_pause: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    /// Called on `Activity.onStop()`.
    pub on_stop: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    /// Called on `Activity.onDestroy()`.
    pub on_destroy: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    // TEST: lifecycle_focus_changes_emit_focus_events_without_destroying_surface
    /// Called on `Activity.onWindowFocusChanged()`.
    pub on_window_focus_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, c_int)>,
    // TEST: lifecycle_create_start_resume_init_window_becomes_active
    /// Called when the `ANativeWindow` surface is created.
    pub on_native_window_created:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>,
    /// Called when the `ANativeWindow` surface is resized.
    pub on_native_window_resized:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>,
    // TEST: lifecycle_create_start_resume_init_window_becomes_active
    /// Called when the `ANativeWindow` surface needs redrawing.
    pub on_native_window_redraw_needed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>,
    // TEST: egl_surface_term_and_reinit_marks_device_lost_once
    /// Called before the `ANativeWindow` surface is destroyed.
    pub on_native_window_destroyed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>,
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    /// Called when the `AInputQueue` is created.
    pub on_input_queue_created:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>,
    /// Called before the `AInputQueue` is destroyed.
    pub on_input_queue_destroyed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>,
    // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
    /// Called when the visible content rectangle changes.
    pub on_content_rect_changed:
        Option<unsafe extern "C" fn(*mut ANativeActivity, *const ARect)>,
    /// Called on `Activity.onConfigurationChanged()`.
    pub on_configuration_changed: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
    /// Called on `Activity.onLowMemory()`.
    pub on_low_memory: Option<unsafe extern "C" fn(*mut ANativeActivity)>,
}

/// Dynamically loaded `libandroid.so` symbols used by the Android backend.
#[derive(Debug)]
pub struct AndroidLib {
    // TEST: android_platform_pure_harness_implements_platform_trait
    window_get_width: unsafe extern "C" fn(*mut ANativeWindow) -> i32,
    window_get_height: unsafe extern "C" fn(*mut ANativeWindow) -> i32,
    window_set_buffers_geometry: unsafe extern "C" fn(*mut ANativeWindow, i32, i32, i32) -> i32,
    looper_prepare: unsafe extern "C" fn(c_int) -> *mut ALooper,
    // TEST: android_platform_pure_harness_implements_platform_trait
    looper_poll_once: unsafe extern "C" fn(c_int, *mut c_int, *mut c_int, *mut *mut c_void) -> c_int,
    looper_wake: unsafe extern "C" fn(*mut ALooper),
    input_queue_attach_looper: unsafe extern "C" fn(
        *mut AInputQueue,
        *mut ALooper,
        c_int,
        Option<unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int>,
        *mut c_void,
    ),
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    input_queue_detach_looper: unsafe extern "C" fn(*mut AInputQueue),
    input_queue_get_event: unsafe extern "C" fn(*mut AInputQueue, *mut *mut AInputEvent) -> i32,
    input_queue_pre_dispatch_event: unsafe extern "C" fn(*mut AInputQueue, *mut AInputEvent) -> i32,
    input_queue_finish_event: unsafe extern "C" fn(*mut AInputQueue, *mut AInputEvent, c_int),
    // TEST: keymap_letters_digits_and_editing_keys_map_to_raw_keys
    input_event_get_type: unsafe extern "C" fn(*const AInputEvent) -> i32,
    key_event_get_action: unsafe extern "C" fn(*const AInputEvent) -> i32,
    key_event_get_key_code: unsafe extern "C" fn(*const AInputEvent) -> i32,
    key_event_get_meta_state: unsafe extern "C" fn(*const AInputEvent) -> i32,
    key_event_get_repeat_count: unsafe extern "C" fn(*const AInputEvent) -> i32,
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    motion_event_get_action: unsafe extern "C" fn(*const AInputEvent) -> i32,
    motion_event_get_tool_type: unsafe extern "C" fn(*const AInputEvent, usize) -> i32,
    motion_event_get_x: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    motion_event_get_y: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    // TEST: input_mouse_scroll_maps_to_raw_wheel_event
    motion_event_get_button_state: unsafe extern "C" fn(*const AInputEvent) -> i32,
    motion_event_get_action_button: unsafe extern "C" fn(*const AInputEvent) -> i32,
    motion_event_get_axis_value: unsafe extern "C" fn(*const AInputEvent, i32, usize) -> f32,
    motion_event_get_pressure: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
    configuration_new: unsafe extern "C" fn() -> *mut AConfiguration,
    configuration_from_asset_manager:
        unsafe extern "C" fn(*mut AConfiguration, *mut AAssetManager),
    configuration_get_density: unsafe extern "C" fn(*mut AConfiguration) -> i32,
    configuration_delete: unsafe extern "C" fn(*mut AConfiguration),
    _library: Library,
}

impl AndroidLib {
    /// Loads `libandroid.so` and resolves all NDK symbols used by `draw-sys`.
    ///
    /// # Errors
    /// Returns [`LoadError`] if `libandroid.so` or any required symbol is
    /// unavailable.
    pub fn load() -> Result<Self, LoadError> {
        todo!("T229 behaviour step")
    }

    /// Configures `ANativeWindow` buffer geometry (`ANativeWindow_setBuffersGeometry`).
    ///
    /// # Safety
    /// `window` must be a live, non-null `ANativeWindow` pointer.
    // TEST: egl_surface_init_creates_first_generation_without_device_loss
    pub unsafe fn window_set_buffers_geometry(
        &self,
        window: *mut ANativeWindow,
        width: i32,
        height: i32,
        format: i32,
    ) -> i32 {
        let _ = (
            window,
            width,
            height,
            format,
            self.window_get_width,
            self.window_get_height,
            self.window_set_buffers_geometry,
            self.looper_prepare,
            self.looper_poll_once,
            self.looper_wake,
            self.input_queue_attach_looper,
            self.input_queue_detach_looper,
            self.input_queue_get_event,
            self.input_queue_pre_dispatch_event,
            self.input_queue_finish_event,
            self.input_event_get_type,
            self.key_event_get_action,
            self.key_event_get_key_code,
            self.key_event_get_meta_state,
            self.key_event_get_repeat_count,
            self.motion_event_get_action,
            self.motion_event_get_tool_type,
            self.motion_event_get_x,
            self.motion_event_get_y,
            self.motion_event_get_button_state,
            self.motion_event_get_action_button,
            self.motion_event_get_axis_value,
            self.motion_event_get_pressure,
            self.configuration_new,
            self.configuration_from_asset_manager,
            self.configuration_get_density,
            self.configuration_delete,
            &self._library,
        );
        todo!("T229 behaviour step")
    }

    /// Returns the window's physical `(width, height)` in pixels.
    ///
    /// # Safety
    /// `window` must be a live, non-null `ANativeWindow` pointer.
    // TEST: lifecycle_create_start_resume_init_window_becomes_active
    pub unsafe fn window_size(&self, window: *mut ANativeWindow) -> (u32, u32) {
        let _ = window;
        todo!("T229 behaviour step")
    }

    /// Queries the current screen density in DPI from `asset_manager`.
    ///
    /// # Safety
    /// `asset_manager` must be a valid, non-null `AAssetManager` pointer.
    // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
    pub unsafe fn density_dpi(&self, asset_manager: *mut AAssetManager) -> u32 {
        let _ = asset_manager;
        todo!("T229 behaviour step")
    }

    /// Prepares the thread-local `ALooper`.
    pub fn looper_prepare(&self) -> *mut ALooper {
        todo!("T229 behaviour step")
    }

    /// Polls the thread-local `ALooper` once (`timeout_ms = -1` blocks).
    pub fn looper_poll_once(&self, timeout_ms: i32) -> i32 {
        let _ = timeout_ms;
        todo!("T229 behaviour step")
    }

    /// Wakes a blocked `ALooper`.
    ///
    /// # Safety
    /// `looper` must be a valid `ALooper` pointer that outlives the call.
    // TEST: android_platform_pure_harness_implements_platform_trait
    pub unsafe fn looper_wake(&self, looper: *mut ALooper) {
        let _ = looper;
        todo!("T229 behaviour step")
    }

    /// Attaches an `AInputQueue` to `looper` with identifier `ident`.
    ///
    /// # Safety
    /// Both `queue` and `looper` must be live, non-null NDK handles.
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    pub unsafe fn attach_input_queue(
        &self,
        queue: *mut AInputQueue,
        looper: *mut ALooper,
        ident: c_int,
    ) {
        let _ = (queue, looper, ident);
        todo!("T229 behaviour step")
    }

    /// Detaches an `AInputQueue` from its looper.
    ///
    /// # Safety
    /// `queue` must be a live, non-null `AInputQueue` pointer.
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    pub unsafe fn detach_input_queue(&self, queue: *mut AInputQueue) {
        let _ = queue;
        todo!("T229 behaviour step")
    }

    /// Drains pending events from `queue`, decoding keys and baseline mouse
    /// samples into `out`.
    ///
    /// # Safety
    /// `queue` must be a live, non-null `AInputQueue` pointer attached to the
    /// calling thread's looper.
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    pub unsafe fn drain_input_queue(
        &self,
        queue: *mut AInputQueue,
        out: &mut Vec<crate::platform::RawEvent>,
    ) {
        let _ = (queue, out);
        todo!("T229 behaviour step")
    }
}
