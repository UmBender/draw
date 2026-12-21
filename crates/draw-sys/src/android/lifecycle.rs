//! Pure Android activity lifecycle state machine and safe-area inset math
//! (T229, ADR-T229-1).

use crate::platform::{CloseState, WindowMetrics};

/// Android baseline density (`160 dpi` = `1.0` logical scale).
pub const BASELINE_DPI: f32 = 160.0;

/// Content rectangle reported by `onContentRectChanged`, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContentRect {
    /// Left edge of the usable content area, in physical pixels.
    pub left: i32,
    /// Top edge of the usable content area, in physical pixels.
    pub top: i32,
    /// Right edge of the usable content area, in physical pixels.
    pub right: i32,
    /// Bottom edge of the usable content area, in physical pixels.
    pub bottom: i32,
}

/// Safe-area insets (system bars, cutouts, and gesture zones) in logical dp.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SafeInsets {
    /// Inset from the top edge, in logical dp.
    pub top: f32,
    /// Inset from the bottom edge, in logical dp.
    pub bottom: f32,
    /// Inset from the left edge, in logical dp.
    pub left: f32,
    /// Inset from the right edge, in logical dp.
    pub right: f32,
}

impl SafeInsets {
    /// Computes clamped, non-negative logical insets from a physical window
    /// size, a [`ContentRect`], and a logical `scale` factor.
    ///
    /// Returns all-zero insets if `scale` is non-finite or non-positive.
    #[must_use]
    pub fn from_content_rect(
        width_px: u32,
        height_px: u32,
        rect: ContentRect,
        scale: f32,
    ) -> Self {
        if !scale.is_finite() || scale <= 0.0 {
            return Self::default();
        }
        let width = i64::from(width_px);
        let height = i64::from(height_px);
        let left_px = i64::from(rect.left).clamp(0, width);
        let top_px = i64::from(rect.top).clamp(0, height);
        let right_edge = i64::from(rect.right).clamp(0, width);
        let bottom_edge = i64::from(rect.bottom).clamp(0, height);
        let right_px = (width - right_edge).max(0);
        let bottom_px = (height - bottom_edge).max(0);

        let to_dp = |px: i64| -> f32 {
            let dp = (px as f32) / scale;
            if dp.is_finite() && dp >= 0.0 { dp } else { 0.0 }
        };

        Self {
            top: to_dp(top_px),
            bottom: to_dp(bottom_px),
            left: to_dp(left_px),
            right: to_dp(right_px),
        }
    }
}

/// EGL window surface action triggered by a lifecycle command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SurfaceAction {
    /// Keep the current EGL window surface unchanged.
    #[default]
    None,
    /// Attach or recreate the EGL surface on the new `ANativeWindow`.
    Create,
    /// Detach and destroy the current EGL window surface.
    Destroy,
}

/// Lifecycle commands delivered from `ANativeActivity` callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCmd {
    /// `ANativeActivity_onCreate`.
    Create,
    /// `onStart`.
    Start,
    /// `onResume`.
    Resume,
    /// `onPause`.
    Pause,
    /// `onStop`.
    Stop,
    /// `onDestroy`.
    Destroy,
    /// `onNativeWindowCreated` with initial surface size and screen density.
    InitWindow {
        /// Surface width in physical pixels.
        width_px: u32,
        /// Surface height in physical pixels.
        height_px: u32,
        /// Screen density in DPI (`AConfiguration_getDensity`).
        density_dpi: u32,
    },
    /// `onNativeWindowDestroyed`.
    TermWindow,
    /// `onNativeWindowResized` with updated surface size.
    WindowResized {
        /// Surface width in physical pixels.
        width_px: u32,
        /// Surface height in physical pixels.
        height_px: u32,
    },
    /// `onContentRectChanged` with the visible content rectangle.
    ContentRectChanged(ContentRect),
    /// `onWindowFocusChanged(true)`.
    GainedFocus,
    /// `onWindowFocusChanged(false)`.
    LostFocus,
    /// `onLowMemory`.
    LowMemory,
    /// `onConfigurationChanged` (e.g. rotation or display density change).
    ConfigChanged {
        /// Surface width in physical pixels.
        width_px: u32,
        /// Surface height in physical pixels.
        height_px: u32,
        /// Screen density in DPI.
        density_dpi: u32,
    },
    /// `onSaveInstanceState`.
    SaveState,
}

/// Side effects requested by applying one [`AppCmd`] to [`LifecycleState`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LifecycleEffects {
    /// EGL surface action to execute.
    pub surface: SurfaceAction,
    /// New window metrics to emit as [`crate::platform::RawEvent::Resize`].
    pub resize: Option<WindowMetrics>,
    /// Focus change to emit as [`crate::platform::RawEvent::Focus`].
    pub focus: Option<bool>,
    /// Whether the shell must flush autosave before yielding.
    pub flush_autosave: bool,
    /// Whether the shell should trim non-essential caches (`onLowMemory`).
    pub trim_caches: bool,
}

/// Converts an Android DPI value into a logical scale factor (`dpi / 160.0`),
/// falling back to `1.0` for zero or invalid values.
#[must_use]
pub fn dpi_scale(density_dpi: u32) -> f32 {
    if density_dpi == 0 || density_dpi == 0xffff {
        return 1.0;
    }
    let scale = (density_dpi as f32) / BASELINE_DPI;
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Pure Android activity lifecycle state machine.
#[derive(Debug, Clone)]
pub struct LifecycleState {
    resumed: bool,
    has_window: bool,
    focused: bool,
    close_state: CloseState,
    width_px: u32,
    height_px: u32,
    scale: f32,
    content_rect: Option<ContentRect>,
    insets: SafeInsets,
}

impl Default for LifecycleState {
    fn default() -> Self {
        Self::new()
    }
}

impl LifecycleState {
    /// Creates an initial lifecycle state before `Create` / `InitWindow`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            resumed: false,
            has_window: false,
            focused: false,
            close_state: CloseState::Open,
            width_px: 0,
            height_px: 0,
            scale: 1.0,
            content_rect: None,
            insets: SafeInsets::default(),
        }
    }

    /// Recomputes safe-area insets when a content rectangle has been reported.
    fn recompute_insets(&mut self) {
        if let Some(rect) = self.content_rect {
            self.insets =
                SafeInsets::from_content_rect(self.width_px, self.height_px, rect, self.scale);
        }
    }

    /// Applies one [`AppCmd`] transition and returns its side effects.
    pub fn apply(&mut self, cmd: AppCmd) -> LifecycleEffects {
        let mut effects = LifecycleEffects::default();
        match cmd {
            AppCmd::Create | AppCmd::Start => {}
            AppCmd::Resume => {
                self.resumed = true;
            }
            AppCmd::Pause | AppCmd::Stop => {
                self.resumed = false;
                effects.flush_autosave = true;
            }
            AppCmd::SaveState => {
                effects.flush_autosave = true;
            }
            AppCmd::Destroy => {
                self.resumed = false;
                if self.has_window {
                    self.has_window = false;
                    effects.surface = SurfaceAction::Destroy;
                }
                self.focused = false;
                self.close_state = CloseState::SessionEnding;
                effects.flush_autosave = true;
            }
            AppCmd::InitWindow {
                width_px,
                height_px,
                density_dpi,
            } => {
                self.has_window = true;
                self.width_px = width_px;
                self.height_px = height_px;
                self.scale = dpi_scale(density_dpi);
                self.recompute_insets();
                effects.surface = SurfaceAction::Create;
                effects.resize = Some(self.window_metrics());
            }
            AppCmd::TermWindow => {
                self.has_window = false;
                effects.surface = SurfaceAction::Destroy;
            }
            AppCmd::WindowResized {
                width_px,
                height_px,
            } => {
                let changed = self.width_px != width_px || self.height_px != height_px;
                self.width_px = width_px;
                self.height_px = height_px;
                self.recompute_insets();
                if changed {
                    effects.resize = Some(self.window_metrics());
                }
            }
            AppCmd::ConfigChanged {
                width_px,
                height_px,
                density_dpi,
            } => {
                let new_scale = dpi_scale(density_dpi);
                let changed = self.width_px != width_px
                    || self.height_px != height_px
                    || (self.scale - new_scale).abs() > f32::EPSILON;
                self.width_px = width_px;
                self.height_px = height_px;
                self.scale = new_scale;
                self.recompute_insets();
                if changed {
                    effects.resize = Some(self.window_metrics());
                }
            }
            AppCmd::ContentRectChanged(rect) => {
                self.content_rect = Some(rect);
                self.recompute_insets();
            }
            AppCmd::GainedFocus => {
                self.focused = true;
                effects.focus = Some(true);
            }
            AppCmd::LostFocus => {
                self.focused = false;
                effects.focus = Some(false);
            }
            AppCmd::LowMemory => {
                effects.trim_caches = true;
            }
        }
        effects
    }

    /// Whether rendering should be paused (activity not resumed, no window,
    /// or session ending).
    #[must_use]
    pub fn paused(&self) -> bool {
        !self.resumed || !self.has_window || self.close_state != CloseState::Open
    }

    /// Whether a native window surface is currently attached.
    #[must_use]
    pub fn has_window(&self) -> bool {
        self.has_window
    }

    /// Whether the activity is in the resumed state.
    #[must_use]
    pub fn resumed(&self) -> bool {
        self.resumed
    }

    /// Whether the activity window currently has input focus.
    #[must_use]
    pub fn focused(&self) -> bool {
        self.focused
    }

    /// Current close state (`Open` until `Destroy` sets `SessionEnding`).
    #[must_use]
    pub fn close_state(&self) -> CloseState {
        self.close_state
    }

    /// Current logical window metrics.
    #[must_use]
    pub fn window_metrics(&self) -> WindowMetrics {
        let scale = if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        };
        WindowMetrics {
            width: (self.width_px as f32) / scale,
            height: (self.height_px as f32) / scale,
            scale,
        }
    }

    /// Current safe-area insets in logical dp.
    #[must_use]
    pub fn safe_insets(&self) -> SafeInsets {
        self.insets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::CloseState;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn active_state() -> LifecycleState {
        let mut state = LifecycleState::new();
        let _ = state.apply(AppCmd::Create);
        let _ = state.apply(AppCmd::Start);
        let _ = state.apply(AppCmd::Resume);
        let _ = state.apply(AppCmd::InitWindow {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });
        state
    }

    #[test]
    fn lifecycle_create_start_resume_init_window_becomes_active() {
        // Arrange
        let mut state = LifecycleState::new();
        assert!(state.paused());
        assert!(!state.has_window());
        assert!(!state.resumed());
        assert_eq!(state.close_state(), CloseState::Open);

        // Act
        let create = state.apply(AppCmd::Create);
        let start = state.apply(AppCmd::Start);
        let resume = state.apply(AppCmd::Resume);
        let paused_before_window = state.paused();
        let init = state.apply(AppCmd::InitWindow {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });

        // Assert
        assert_eq!(create.surface, SurfaceAction::None);
        assert_eq!(start.surface, SurfaceAction::None);
        assert_eq!(resume.surface, SurfaceAction::None);
        assert!(paused_before_window);
        assert_eq!(init.surface, SurfaceAction::Create);
        assert!(state.resumed());
        assert!(state.has_window());
        assert!(!state.paused());
        let Some(metrics) = init.resize else {
            panic!("expected resize metrics on InitWindow");
        };
        assert!(approx_eq(metrics.scale, 1.5));
        assert!(approx_eq(metrics.width, 1280.0));
        assert!(approx_eq(metrics.height, 800.0));
    }

    #[test]
    fn lifecycle_focus_changes_emit_focus_events_without_destroying_surface() {
        // Arrange
        let mut state = active_state();

        // Act
        let gained = state.apply(AppCmd::GainedFocus);
        let focused_after_gain = state.focused();
        let lost = state.apply(AppCmd::LostFocus);

        // Assert
        assert_eq!(gained.focus, Some(true));
        assert_eq!(gained.surface, SurfaceAction::None);
        assert!(!gained.flush_autosave);
        assert!(focused_after_gain);

        assert_eq!(lost.focus, Some(false));
        assert_eq!(lost.surface, SurfaceAction::None);
        assert!(!lost.flush_autosave);
        assert!(!state.focused());
        assert!(state.has_window());
        assert!(!state.paused());
    }

    #[test]
    fn lifecycle_safe_insets_from_content_rect_scales_and_clamps() {
        // Arrange: 1920x1200 at 2.0 scale (320 dpi) with system bars & cutout.
        let normal = ContentRect {
            left: 20,
            top: 48,
            right: 1920,
            bottom: 1104,
        };
        let out_of_bounds = ContentRect {
            left: -40,
            top: -16,
            right: 2500,
            bottom: 1600,
        };

        // Act
        let scaled = SafeInsets::from_content_rect(1920, 1200, normal, 2.0);
        let clamped = SafeInsets::from_content_rect(1920, 1200, out_of_bounds, 2.0);

        // Assert
        assert!(approx_eq(scaled.left, 10.0));
        assert!(approx_eq(scaled.top, 24.0));
        assert!(approx_eq(scaled.right, 0.0));
        assert!(approx_eq(scaled.bottom, 48.0));

        assert!(approx_eq(clamped.left, 0.0));
        assert!(approx_eq(clamped.top, 0.0));
        assert!(approx_eq(clamped.right, 0.0));
        assert!(approx_eq(clamped.bottom, 0.0));
    }

    #[test]
    fn lifecycle_safe_insets_rejects_non_finite_or_zero_scale() {
        // Arrange
        let rect = ContentRect {
            left: 10,
            top: 20,
            right: 1900,
            bottom: 1150,
        };

        // Act / Assert
        for bad_scale in [0.0, -2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let insets = SafeInsets::from_content_rect(1920, 1200, rect, bad_scale);
            assert!(insets.top.is_finite());
            assert!(insets.bottom.is_finite());
            assert!(insets.left.is_finite());
            assert!(insets.right.is_finite());
            assert!(approx_eq(insets.top, 0.0));
            assert!(approx_eq(insets.bottom, 0.0));
            assert!(approx_eq(insets.left, 0.0));
            assert!(approx_eq(insets.right, 0.0));
        }
    }

    #[test]
    fn lifecycle_pause_and_stop_request_autosave_flush_and_pause_rendering() {
        // Arrange
        let mut state = active_state();
        assert!(!state.paused());

        // Act
        let pause = state.apply(AppCmd::Pause);
        let paused_after_pause = state.paused();
        let stop = state.apply(AppCmd::Stop);
        let paused_after_stop = state.paused();
        let save = state.apply(AppCmd::SaveState);

        // Assert
        assert!(pause.flush_autosave);
        assert!(paused_after_pause);
        assert!(stop.flush_autosave);
        assert!(paused_after_stop);
        assert!(save.flush_autosave);
        assert!(state.paused());
        assert_eq!(state.close_state(), CloseState::Open);
    }

    #[test]
    fn lifecycle_low_memory_requests_cache_trim_only() {
        // Arrange
        let mut state = active_state();

        // Act
        let effects = state.apply(AppCmd::LowMemory);

        // Assert
        assert!(effects.trim_caches);
        assert!(!effects.flush_autosave);
        assert_eq!(effects.surface, SurfaceAction::None);
        assert_eq!(effects.resize, None);
        assert_eq!(effects.focus, None);
        assert!(!state.paused());
        assert!(state.has_window());
        assert_eq!(state.close_state(), CloseState::Open);
    }

    #[test]
    fn lifecycle_config_change_and_resize_emit_resize_with_dpi_scale() {
        // Arrange
        let mut state = active_state();

        // Act: rotate and change density, then resize and update content rect.
        let rotated = state.apply(AppCmd::ConfigChanged {
            width_px: 1200,
            height_px: 1920,
            density_dpi: 320,
        });
        let resized = state.apply(AppCmd::WindowResized {
            width_px: 1200,
            height_px: 1800,
        });
        let _ = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 48,
            right: 1200,
            bottom: 1752,
        }));

        // Assert
        let Some(rot_metrics) = rotated.resize else {
            panic!("expected resize metrics on ConfigChanged");
        };
        assert!(approx_eq(rot_metrics.scale, 2.0));
        assert!(approx_eq(rot_metrics.width, 600.0));
        assert!(approx_eq(rot_metrics.height, 960.0));

        let Some(res_metrics) = resized.resize else {
            panic!("expected resize metrics on WindowResized");
        };
        assert!(approx_eq(res_metrics.scale, 2.0));
        assert!(approx_eq(res_metrics.width, 600.0));
        assert!(approx_eq(res_metrics.height, 900.0));

        let insets = state.safe_insets();
        assert!(approx_eq(insets.top, 24.0));
        assert!(approx_eq(insets.bottom, 24.0));
        assert!(approx_eq(insets.left, 0.0));
        assert!(approx_eq(insets.right, 0.0));
    }

    #[test]
    fn lifecycle_destroy_sets_session_ending_and_flushes_autosave() {
        // Arrange
        let mut state = active_state();

        // Act
        let destroy = state.apply(AppCmd::Destroy);

        // Assert
        assert!(destroy.flush_autosave);
        assert!(state.paused());
        assert_eq!(state.close_state(), CloseState::SessionEnding);
    }
}
