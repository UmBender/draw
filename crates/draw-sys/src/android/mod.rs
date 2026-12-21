//! Android `Platform` implementation and host-testable platform primitives
//! (T229, ADR-T229-1).

#![cfg_attr(target_os = "android", allow(unsafe_code))]

use std::collections::VecDeque;
use std::future::Future;

use crate::platform::{CloseState, Platform, RawEvent, WindowMetrics};

pub mod egl;
#[cfg(target_os = "android")]
pub mod ffi;
pub mod input;
pub mod keymap;
pub mod lifecycle;
pub mod storage;

use self::egl::SurfaceState;
use self::input::{MotionDisposition, MotionSample};
use self::lifecycle::{AppCmd, LifecycleEffects, LifecycleState, SafeInsets};
use self::storage::{AndroidPaths, SafQueue};

/// Android implementation of [`crate::platform::Platform`] with a pure,
/// host-testable command/event harness.
#[derive(Debug, Default)]
pub struct AndroidPlatform {
    lifecycle: LifecycleState,
    surface: SurfaceState,
    events: VecDeque<RawEvent>,
    clipboard_text: Option<String>,
    clipboard_png: Vec<u8>,
    update_scheduled: bool,
    paths: Option<AndroidPaths>,
    saf_queue: SafQueue,
}

impl AndroidPlatform {
    /// Creates an inactive Android platform waiting for `Create` and
    /// `InitWindow` lifecycle commands.
    #[must_use]
    pub fn new() -> Self {
        todo!("T229 behaviour step")
    }

    /// Applies one lifecycle [`AppCmd`], updates surface-loss state, queues
    /// any resulting [`RawEvent`]s, and returns the [`LifecycleEffects`].
    pub fn push_cmd(&mut self, cmd: AppCmd) -> LifecycleEffects {
        let _ = (
            cmd,
            &self.lifecycle,
            &self.surface,
            &self.events,
            &self.clipboard_text,
            &self.clipboard_png,
            self.update_scheduled,
            &self.paths,
            &self.saf_queue,
        );
        todo!("T229 behaviour step")
    }

    /// Decodes a baseline mouse [`MotionSample`] into queued [`RawEvent`]s.
    pub fn push_motion(&mut self, sample: MotionSample) -> MotionDisposition {
        let _ = sample;
        todo!("T229 behaviour step")
    }

    /// Decodes an Android key event into queued [`RawEvent`]s.
    pub fn push_key(&mut self, action: i32, keycode: i32, meta_state: i32, repeat_count: i32) {
        let _ = (action, keycode, meta_state, repeat_count);
        todo!("T229 behaviour step")
    }

    /// Current safe-area insets in logical dp (ready for T231).
    #[must_use]
    pub fn safe_insets(&self) -> SafeInsets {
        todo!("T229 behaviour step")
    }

    /// Takes and clears the sticky EGL surface/device-loss flag (ADR-T189-2).
    pub fn take_device_lost(&mut self) -> bool {
        todo!("T229 behaviour step")
    }

    /// Resolved app-private storage directories, if initialized.
    #[must_use]
    pub fn paths(&self) -> Option<&AndroidPaths> {
        todo!("T229 behaviour step")
    }

    /// Sets the resolved app-private storage directories.
    pub fn set_paths(&mut self, paths: AndroidPaths) {
        let _ = paths;
        todo!("T229 behaviour step")
    }

    /// Shared reference to the Storage Access Framework request/result queue.
    #[must_use]
    pub fn saf_queue(&self) -> &SafQueue {
        todo!("T229 behaviour step")
    }

    /// Mutable reference to the Storage Access Framework request/result queue.
    pub fn saf_queue_mut(&mut self) -> &mut SafQueue {
        todo!("T229 behaviour step")
    }
}

impl Platform for AndroidPlatform {
    fn poll(&mut self, out: &mut Vec<RawEvent>) {
        let _ = out;
        todo!("T229 behaviour step")
    }

    fn window(&mut self) -> WindowMetrics {
        todo!("T229 behaviour step")
    }

    fn clipboard_text(&mut self) -> Option<String> {
        todo!("T229 behaviour step")
    }

    fn set_clipboard_text(&mut self, text: &str) {
        let _ = text;
        todo!("T229 behaviour step")
    }

    fn set_clipboard_png(&mut self, png: &[u8]) {
        let _ = png;
        todo!("T229 behaviour step")
    }

    fn schedule_update(&mut self) {
        todo!("T229 behaviour step")
    }

    fn skips_idle_swap(&self) -> bool {
        true
    }

    fn paused(&self) -> bool {
        todo!("T229 behaviour step")
    }

    fn close_state(&self) -> CloseState {
        todo!("T229 behaviour step")
    }

    fn next_frame(&mut self) -> impl Future<Output = ()> {
        async { todo!("T229 behaviour step") }
    }

    fn next_idle(&mut self) -> impl Future<Output = ()> {
        async { todo!("T229 behaviour step") }
    }
}

#[cfg(target_os = "android")]
mod native_entry {
    use std::ffi::c_void;

    use super::ffi::ANativeActivity;

    /// Entry point invoked by `android.app.NativeActivity` when `libdraw.so` is
    /// loaded.
    ///
    /// # Safety
    /// Called by Android's `NativeActivity` C glue with a valid, non-null
    /// `activity` pointer whose `callbacks` field is writable for the lifetime
    /// of the activity.
    // TEST: android_platform_pure_harness_implements_platform_trait
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn ANativeActivity_onCreate(
        activity: *mut ANativeActivity,
        saved_state: *mut c_void,
        saved_state_size: usize,
    ) {
        let _ = (activity, saved_state, saved_state_size);
        todo!("T229 behaviour step")
    }
}

#[cfg(target_os = "android")]
pub use native_entry::ANativeActivity_onCreate;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::lifecycle::{AppCmd, ContentRect, SafeInsets, SurfaceAction};
    use super::*;
    use crate::platform::{CloseState, Platform, RawEvent};

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn assert_implements_platform<P: Platform>(_platform: &P) {}

    #[test]
    fn adr_t229_1_exists_and_records_platform_contract() {
        // Arrange
        let adr_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/decisions/ADR-T229-1 Android Platform backend and lifecycle.md");

        // Act
        let text = fs::read_to_string(&adr_path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", adr_path.display()));

        // Assert
        assert!(text.contains("id: ADR-T229-1"));
        assert!(text.contains("status: accepted"));
        assert!(text.contains("NativeActivity"));
        assert!(text.contains("libandroid.so"));
        assert!(text.contains("libEGL.so"));
        assert!(text.contains("GlContext"));
        assert!(text.contains("take_device_lost"));
        assert!(text.contains("Storage Access Framework"));
        assert!(text.contains("// SAFETY:"));
        assert!(text.contains("// TEST:"));
    }

    #[test]
    fn android_platform_pure_harness_implements_platform_trait() {
        // Arrange
        let mut platform = AndroidPlatform::new();
        assert_implements_platform(&platform);
        assert!(platform.paused());
        assert_eq!(platform.close_state(), CloseState::Open);

        // Act: bring the activity up with a window, insets, and focus.
        let _ = platform.push_cmd(AppCmd::Create);
        let _ = platform.push_cmd(AppCmd::Start);
        let _ = platform.push_cmd(AppCmd::Resume);
        let init = platform.push_cmd(AppCmd::InitWindow {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });
        let _ = platform.push_cmd(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 36,
            right: 1920,
            bottom: 1128,
        }));
        let _ = platform.push_cmd(AppCmd::GainedFocus);

        let mut events = Vec::new();
        platform.poll(&mut events);

        // Assert: active, metrics computed, events queued in order, clipboard works.
        assert_eq!(init.surface, SurfaceAction::Create);
        assert!(!platform.paused());
        assert!(!platform.take_device_lost());
        let metrics = platform.window();
        assert!(approx_eq(metrics.scale, 1.5));
        assert!(approx_eq(metrics.width, 1280.0));
        assert!(approx_eq(metrics.height, 800.0));

        let insets: SafeInsets = platform.safe_insets();
        assert!(approx_eq(insets.top, 24.0));
        assert!(approx_eq(insets.bottom, 48.0));
        assert!(approx_eq(insets.left, 0.0));
        assert!(approx_eq(insets.right, 0.0));

        assert_eq!(events.len(), 2);
        assert!(matches!(events[0], RawEvent::Resize(_)));
        assert_eq!(events[1], RawEvent::Focus(true));

        platform.set_clipboard_text("x^2 + y^2");
        assert_eq!(platform.clipboard_text().as_deref(), Some("x^2 + y^2"));

        // Act: pause, destroy window, re-init window, then destroy session.
        let pause = platform.push_cmd(AppCmd::Pause);
        let term = platform.push_cmd(AppCmd::TermWindow);
        let _ = platform.push_cmd(AppCmd::Resume);
        let _ = platform.push_cmd(AppCmd::InitWindow {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });
        assert!(pause.flush_autosave);
        assert_eq!(term.surface, SurfaceAction::Destroy);
        assert!(platform.take_device_lost());
        assert!(!platform.take_device_lost());

        let destroy = platform.push_cmd(AppCmd::Destroy);
        assert!(destroy.flush_autosave);
        assert!(platform.paused());
        assert_eq!(platform.close_state(), CloseState::SessionEnding);
    }
}
