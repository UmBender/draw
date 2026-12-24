//! Android NDK C ABI definitions and `libandroid.so` dynamic symbol table
//! (T229, ADR-T229-1).
//!
//! All items here compile only on `target_os = "android"` and wrap the NDK
//! symbols loaded through [`crate::loader::Library`] (`dlopen`/`dlsym`).

#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_void};
use std::ptr::null_mut;

use crate::android::input::{
    AMOTION_EVENT_AXIS_ORIENTATION, AMOTION_EVENT_AXIS_SIZE, AMOTION_EVENT_AXIS_TILT,
    AMOTION_EVENT_AXIS_TOUCH_MAJOR, AMOTION_EVENT_AXIS_TOUCH_MINOR, HistoricalFrame, MotionAction,
    MotionBatch, MotionDisposition, MotionSample, PointerSample, ToolType, decode_motion_sample,
};
use crate::android::keymap::{BackKey, decode_key_event};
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
    pub on_content_rect_changed: Option<unsafe extern "C" fn(*mut ANativeActivity, *const ARect)>,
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
    looper_poll_once:
        unsafe extern "C" fn(c_int, *mut c_int, *mut c_int, *mut *mut c_void) -> c_int,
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
    key_event_get_flags: unsafe extern "C" fn(*const AInputEvent) -> i32,
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    motion_event_get_action: unsafe extern "C" fn(*const AInputEvent) -> i32,
    motion_event_get_flags: unsafe extern "C" fn(*const AInputEvent) -> i32,
    motion_event_get_event_time: unsafe extern "C" fn(*const AInputEvent) -> i64,
    motion_event_get_pointer_count: unsafe extern "C" fn(*const AInputEvent) -> usize,
    motion_event_get_pointer_id: unsafe extern "C" fn(*const AInputEvent, usize) -> i32,
    motion_event_get_tool_type: unsafe extern "C" fn(*const AInputEvent, usize) -> i32,
    motion_event_get_x: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    motion_event_get_y: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    // TEST: input_mouse_scroll_maps_to_raw_wheel_event
    motion_event_get_button_state: unsafe extern "C" fn(*const AInputEvent) -> i32,
    motion_event_get_action_button: Option<unsafe extern "C" fn(*const AInputEvent) -> i32>,
    motion_event_get_axis_value: unsafe extern "C" fn(*const AInputEvent, i32, usize) -> f32,
    motion_event_get_pressure: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
    motion_event_get_size: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    motion_event_get_touch_major: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    motion_event_get_touch_minor: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    motion_event_get_orientation: unsafe extern "C" fn(*const AInputEvent, usize) -> f32,
    motion_event_get_history_size: unsafe extern "C" fn(*const AInputEvent) -> usize,
    motion_event_get_historical_event_time: unsafe extern "C" fn(*const AInputEvent, usize) -> i64,
    motion_event_get_historical_x: unsafe extern "C" fn(*const AInputEvent, usize, usize) -> f32,
    motion_event_get_historical_y: unsafe extern "C" fn(*const AInputEvent, usize, usize) -> f32,
    // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
    motion_event_get_historical_pressure:
        unsafe extern "C" fn(*const AInputEvent, usize, usize) -> f32,
    motion_event_get_historical_axis_value:
        unsafe extern "C" fn(*const AInputEvent, i32, usize, usize) -> f32,
    // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
    configuration_new: unsafe extern "C" fn() -> *mut AConfiguration,
    configuration_from_asset_manager: unsafe extern "C" fn(*mut AConfiguration, *mut AAssetManager),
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
        let lib = Library::open("libandroid.so")?;
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: each symbol signature matches the Android NDK C ABI in
        // `<android/native_window.h>`, `<android/looper.h>`, `<android/input.h>`,
        // and `<android/configuration.h>`, and `_library` keeps `libandroid.so` loaded.
        let loaded = unsafe {
            Self {
                window_get_width: *lib.symbol("ANativeWindow_getWidth")?,
                window_get_height: *lib.symbol("ANativeWindow_getHeight")?,
                window_set_buffers_geometry: *lib.symbol("ANativeWindow_setBuffersGeometry")?,
                looper_prepare: *lib.symbol("ALooper_prepare")?,
                looper_poll_once: *lib.symbol("ALooper_pollOnce")?,
                looper_wake: *lib.symbol("ALooper_wake")?,
                input_queue_attach_looper: *lib.symbol("AInputQueue_attachLooper")?,
                input_queue_detach_looper: *lib.symbol("AInputQueue_detachLooper")?,
                input_queue_get_event: *lib.symbol("AInputQueue_getEvent")?,
                input_queue_pre_dispatch_event: *lib.symbol("AInputQueue_preDispatchEvent")?,
                input_queue_finish_event: *lib.symbol("AInputQueue_finishEvent")?,
                input_event_get_type: *lib.symbol("AInputEvent_getType")?,
                key_event_get_action: *lib.symbol("AKeyEvent_getAction")?,
                key_event_get_key_code: *lib.symbol("AKeyEvent_getKeyCode")?,
                key_event_get_meta_state: *lib.symbol("AKeyEvent_getMetaState")?,
                key_event_get_repeat_count: *lib.symbol("AKeyEvent_getRepeatCount")?,
                key_event_get_flags: *lib.symbol("AKeyEvent_getFlags")?,
                motion_event_get_action: *lib.symbol("AMotionEvent_getAction")?,
                motion_event_get_flags: *lib.symbol("AMotionEvent_getFlags")?,
                motion_event_get_event_time: *lib.symbol("AMotionEvent_getEventTime")?,
                motion_event_get_pointer_count: *lib.symbol("AMotionEvent_getPointerCount")?,
                motion_event_get_pointer_id: *lib.symbol("AMotionEvent_getPointerId")?,
                motion_event_get_tool_type: *lib.symbol("AMotionEvent_getToolType")?,
                motion_event_get_x: *lib.symbol("AMotionEvent_getX")?,
                motion_event_get_y: *lib.symbol("AMotionEvent_getY")?,
                motion_event_get_button_state: *lib.symbol("AMotionEvent_getButtonState")?,
                motion_event_get_action_button: lib
                    .symbol("AMotionEvent_getActionButton")
                    .ok()
                    .map(|sym| *sym),
                motion_event_get_axis_value: *lib.symbol("AMotionEvent_getAxisValue")?,
                motion_event_get_pressure: *lib.symbol("AMotionEvent_getPressure")?,
                motion_event_get_size: *lib.symbol("AMotionEvent_getSize")?,
                motion_event_get_touch_major: *lib.symbol("AMotionEvent_getTouchMajor")?,
                motion_event_get_touch_minor: *lib.symbol("AMotionEvent_getTouchMinor")?,
                motion_event_get_orientation: *lib.symbol("AMotionEvent_getOrientation")?,
                motion_event_get_history_size: *lib.symbol("AMotionEvent_getHistorySize")?,
                motion_event_get_historical_event_time: *lib
                    .symbol("AMotionEvent_getHistoricalEventTime")?,
                motion_event_get_historical_x: *lib.symbol("AMotionEvent_getHistoricalX")?,
                motion_event_get_historical_y: *lib.symbol("AMotionEvent_getHistoricalY")?,
                motion_event_get_historical_pressure: *lib
                    .symbol("AMotionEvent_getHistoricalPressure")?,
                motion_event_get_historical_axis_value: *lib
                    .symbol("AMotionEvent_getHistoricalAxisValue")?,
                configuration_new: *lib.symbol("AConfiguration_new")?,
                configuration_from_asset_manager: *lib.symbol("AConfiguration_fromAssetManager")?,
                configuration_get_density: *lib.symbol("AConfiguration_getDensity")?,
                configuration_delete: *lib.symbol("AConfiguration_delete")?,
                _library: Library::open("libandroid.so")?,
            }
        };
        drop(lib);
        Ok(loaded)
    }

    /// Raw `ALooper_wake` function pointer for waking the looper from the UI thread.
    // TEST: android_platform_pure_harness_implements_platform_trait
    #[must_use]
    pub(crate) fn looper_wake_fn(&self) -> unsafe extern "C" fn(*mut ALooper) {
        self.looper_wake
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
        // TEST: egl_surface_init_creates_first_generation_without_device_loss
        // SAFETY: caller guarantees `window` is a valid, live `ANativeWindow` pointer.
        unsafe { (self.window_set_buffers_geometry)(window, width, height, format) }
    }

    /// Returns the window's physical `(width, height)` in pixels.
    ///
    /// # Safety
    /// `window` must be a live, non-null `ANativeWindow` pointer.
    // TEST: lifecycle_create_start_resume_init_window_becomes_active
    pub unsafe fn window_size(&self, window: *mut ANativeWindow) -> (u32, u32) {
        // TEST: lifecycle_create_start_resume_init_window_becomes_active
        // SAFETY: caller guarantees `window` is a valid, live `ANativeWindow` pointer.
        let width = unsafe { (self.window_get_width)(window) };
        // TEST: lifecycle_create_start_resume_init_window_becomes_active
        // SAFETY: caller guarantees `window` is a valid, live `ANativeWindow` pointer.
        let height = unsafe { (self.window_get_height)(window) };
        (
            u32::try_from(width).unwrap_or(0),
            u32::try_from(height).unwrap_or(0),
        )
    }

    /// Queries the current screen density in DPI from `asset_manager`.
    ///
    /// # Safety
    /// `asset_manager` must be a valid, non-null `AAssetManager` pointer.
    // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
    pub unsafe fn density_dpi(&self, asset_manager: *mut AAssetManager) -> u32 {
        if asset_manager.is_null() {
            return 160;
        }
        // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
        // SAFETY: `AConfiguration_new` allocates a fresh configuration object.
        let config = unsafe { (self.configuration_new)() };
        if config.is_null() {
            return 160;
        }
        // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
        // SAFETY: `config` is non-null from `AConfiguration_new` and caller guarantees `asset_manager` is valid.
        unsafe { (self.configuration_from_asset_manager)(config, asset_manager) };
        // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
        // SAFETY: `config` is initialized above.
        let density = unsafe { (self.configuration_get_density)(config) };
        // TEST: lifecycle_config_change_and_resize_emit_resize_with_dpi_scale
        // SAFETY: `config` was allocated by `AConfiguration_new` and is deleted once here.
        unsafe { (self.configuration_delete)(config) };

        if density == ACONFIGURATION_DENSITY_DEFAULT || density == ACONFIGURATION_DENSITY_NONE {
            160
        } else {
            u32::try_from(density).unwrap_or(160)
        }
    }

    /// Prepares the thread-local `ALooper`.
    pub fn looper_prepare(&self) -> *mut ALooper {
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: `ALOOPER_PREPARE_ALLOW_NON_CALLBACKS` is a valid flag for `ALooper_prepare`.
        unsafe { (self.looper_prepare)(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS) }
    }

    /// Polls the thread-local `ALooper` once (`timeout_ms = -1` blocks).
    pub fn looper_poll_once(&self, timeout_ms: i32) -> i32 {
        // TEST: android_platform_pure_harness_implements_platform_trait
        // SAFETY: passing null out-pointers tells `ALooper_pollOnce` to omit fd/events/data.
        unsafe { (self.looper_poll_once)(timeout_ms, null_mut(), null_mut(), null_mut()) }
    }

    /// Wakes a blocked `ALooper`.
    ///
    /// # Safety
    /// `looper` must be a valid `ALooper` pointer that outlives the call.
    // TEST: android_platform_pure_harness_implements_platform_trait
    pub unsafe fn looper_wake(&self, looper: *mut ALooper) {
        if !looper.is_null() {
            // TEST: android_platform_pure_harness_implements_platform_trait
            // SAFETY: caller guarantees `looper` is a valid, live `ALooper` pointer.
            unsafe { (self.looper_wake)(looper) };
        }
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
        // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
        // SAFETY: caller guarantees `queue` and `looper` are live, non-null NDK handles.
        unsafe { (self.input_queue_attach_looper)(queue, looper, ident, None, null_mut()) };
    }

    /// Detaches an `AInputQueue` from its looper.
    ///
    /// # Safety
    /// `queue` must be a live, non-null `AInputQueue` pointer.
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    pub unsafe fn detach_input_queue(&self, queue: *mut AInputQueue) {
        // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
        // SAFETY: caller guarantees `queue` is a live, non-null `AInputQueue` pointer.
        unsafe { (self.input_queue_detach_looper)(queue) };
    }

    /// Reads a multi-pointer [`MotionBatch`] (including historical frames)
    /// from an `AINPUT_EVENT_TYPE_MOTION` event.
    ///
    /// # Safety
    /// `event` must be a valid `AInputEvent` of type `AINPUT_EVENT_TYPE_MOTION`.
    // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
    unsafe fn read_motion_batch(&self, event: *const AInputEvent) -> MotionBatch {
        // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
        // SAFETY: caller guarantees `event` is a valid `AMotionEvent`.
        let raw_action = unsafe { (self.motion_event_get_action)(event) };
        let action = MotionAction::from_ndk(raw_action);
        let action_index = usize::try_from((raw_action >> 8) & 0xff).unwrap_or(0);
        // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
        // SAFETY: caller guarantees `event` is a valid `AMotionEvent`.
        let (flags, button_state, event_time_ns, pointer_count, history_size) = unsafe {
            (
                (self.motion_event_get_flags)(event),
                (self.motion_event_get_button_state)(event),
                (self.motion_event_get_event_time)(event),
                (self.motion_event_get_pointer_count)(event),
                (self.motion_event_get_history_size)(event),
            )
        };
        let time_ms = u64::try_from(event_time_ns.max(0) / 1_000_000).unwrap_or(0);

        let mut history = Vec::with_capacity(history_size);
        for h in 0..history_size {
            // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
            // SAFETY: `h < history_size` is in bounds for `event`.
            let h_ns = unsafe { (self.motion_event_get_historical_event_time)(event, h) };
            let h_ms = u64::try_from(h_ns.max(0) / 1_000_000).unwrap_or(0);
            let mut pointers = Vec::with_capacity(pointer_count);
            for p in 0..pointer_count {
                // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
                // SAFETY: `p < pointer_count` and `h < history_size` are in bounds for `event`.
                let sample = unsafe {
                    PointerSample {
                        pointer_id: (self.motion_event_get_pointer_id)(event, p),
                        tool: ToolType::from_ndk((self.motion_event_get_tool_type)(event, p)),
                        x: (self.motion_event_get_historical_x)(event, p, h),
                        y: (self.motion_event_get_historical_y)(event, p, h),
                        pressure: (self.motion_event_get_historical_pressure)(event, p, h),
                        size: (self.motion_event_get_historical_axis_value)(
                            event,
                            AMOTION_EVENT_AXIS_SIZE,
                            p,
                            h,
                        ),
                        touch_major: (self.motion_event_get_historical_axis_value)(
                            event,
                            AMOTION_EVENT_AXIS_TOUCH_MAJOR,
                            p,
                            h,
                        ),
                        touch_minor: (self.motion_event_get_historical_axis_value)(
                            event,
                            AMOTION_EVENT_AXIS_TOUCH_MINOR,
                            p,
                            h,
                        ),
                        tilt: (self.motion_event_get_historical_axis_value)(
                            event,
                            AMOTION_EVENT_AXIS_TILT,
                            p,
                            h,
                        ),
                        orientation: (self.motion_event_get_historical_axis_value)(
                            event,
                            AMOTION_EVENT_AXIS_ORIENTATION,
                            p,
                            h,
                        ),
                    }
                };
                pointers.push(sample);
            }
            history.push(HistoricalFrame {
                time_ms: h_ms,
                pointers,
            });
        }

        let mut current = Vec::with_capacity(pointer_count);
        for p in 0..pointer_count {
            // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
            // SAFETY: `p < pointer_count` is in bounds for `event`.
            let sample = unsafe {
                PointerSample {
                    pointer_id: (self.motion_event_get_pointer_id)(event, p),
                    tool: ToolType::from_ndk((self.motion_event_get_tool_type)(event, p)),
                    x: (self.motion_event_get_x)(event, p),
                    y: (self.motion_event_get_y)(event, p),
                    pressure: (self.motion_event_get_pressure)(event, p),
                    size: (self.motion_event_get_size)(event, p),
                    touch_major: (self.motion_event_get_touch_major)(event, p),
                    touch_minor: (self.motion_event_get_touch_minor)(event, p),
                    tilt: (self.motion_event_get_axis_value)(event, AMOTION_EVENT_AXIS_TILT, p),
                    orientation: (self.motion_event_get_orientation)(event, p),
                }
            };
            current.push(sample);
        }

        MotionBatch {
            action,
            action_index,
            flags,
            button_state,
            time_ms,
            history,
            current,
        }
    }

    /// Drains pending events from `queue`, decoding keys and mouse samples into
    /// `out` and touch/stylus batches into `batches`.
    ///
    /// # Safety
    /// `queue` must be a live, non-null `AInputQueue` pointer attached to the
    /// calling thread's looper.
    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
    pub unsafe fn drain_input_queue(
        &self,
        queue: *mut AInputQueue,
        out: &mut Vec<crate::platform::RawEvent>,
        batches: &mut Vec<MotionBatch>,
        back: &mut BackKey,
    ) {
        let mut event: *mut AInputEvent = null_mut();
        // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
        // SAFETY: `queue` is a valid `AInputQueue` and `event` is a valid out pointer.
        while unsafe { (self.input_queue_get_event)(queue, &raw mut event) } >= 0 {
            if event.is_null() {
                continue;
            }
            // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
            // SAFETY: `event` was just returned by `AInputQueue_getEvent` for `queue`.
            if unsafe { (self.input_queue_pre_dispatch_event)(queue, event) } != 0 {
                continue;
            }

            // TEST: keymap_letters_digits_and_editing_keys_map_to_raw_keys
            // SAFETY: `event` is a valid `AInputEvent` owned by this queue iteration until finished.
            let event_type = unsafe { (self.input_event_get_type)(event) };
            let handled = match event_type {
                AINPUT_EVENT_TYPE_KEY => {
                    // TEST: keymap_letters_digits_and_editing_keys_map_to_raw_keys
                    // SAFETY: `event_type == AINPUT_EVENT_TYPE_KEY`, so `AKeyEvent_*` accessors are valid.
                    let (action, keycode, meta_state, repeat_count, flags) = unsafe {
                        (
                            (self.key_event_get_action)(event),
                            (self.key_event_get_key_code)(event),
                            (self.key_event_get_meta_state)(event),
                            (self.key_event_get_repeat_count)(event),
                            (self.key_event_get_flags)(event),
                        )
                    };
                    if !back.apply(action, keycode, flags) {
                        decode_key_event(action, keycode, meta_state, repeat_count, out);
                    }
                    // Handled, or the system would close the activity on Back.
                    1
                }
                AINPUT_EVENT_TYPE_MOTION => {
                    // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
                    // SAFETY: `event_type == AINPUT_EVENT_TYPE_MOTION`, so `AMotionEvent_*` accessors are valid.
                    let pointer_count = unsafe { (self.motion_event_get_pointer_count)(event) };
                    if pointer_count == 0 {
                        0
                    } else {
                        // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
                        // SAFETY: `pointer_count >= 1`, so pointer index 0 is valid.
                        let tool0 = ToolType::from_ndk(unsafe {
                            (self.motion_event_get_tool_type)(event, 0)
                        });
                        if tool0 == ToolType::Mouse {
                            // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
                            // SAFETY: `event_type == AINPUT_EVENT_TYPE_MOTION` and pointer index 0 is valid.
                            let sample = unsafe {
                                let action_button = self
                                    .motion_event_get_action_button
                                    .map_or(0, |getter| getter(event));
                                MotionSample {
                                    action: MotionAction::from_ndk((self.motion_event_get_action)(
                                        event,
                                    )),
                                    tool: tool0,
                                    x: (self.motion_event_get_x)(event, 0),
                                    y: (self.motion_event_get_y)(event, 0),
                                    button_state: (self.motion_event_get_button_state)(event),
                                    action_button,
                                    scroll_x: (self.motion_event_get_axis_value)(
                                        event,
                                        AMOTION_EVENT_AXIS_HSCROLL,
                                        0,
                                    ),
                                    scroll_y: (self.motion_event_get_axis_value)(
                                        event,
                                        AMOTION_EVENT_AXIS_VSCROLL,
                                        0,
                                    ),
                                    pressure: (self.motion_event_get_pressure)(event, 0),
                                }
                            };
                            c_int::from(
                                decode_motion_sample(sample, out) == MotionDisposition::Handled,
                            )
                        } else {
                            // TEST: input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation
                            // SAFETY: `event_type == AINPUT_EVENT_TYPE_MOTION` is valid for `read_motion_batch`.
                            let batch = unsafe { self.read_motion_batch(event) };
                            batches.push(batch);
                            1
                        }
                    }
                }
                _ => 0,
            };

            // TEST: input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events
            // SAFETY: `event` was not pre-dispatched and must be finished exactly once.
            unsafe { (self.input_queue_finish_event)(queue, event, handled) };
            event = null_mut();
        }
    }
}
