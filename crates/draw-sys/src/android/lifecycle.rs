//! Pure Android activity lifecycle state machine and safe-area inset math
//! (T229, ADR-T229-1).

use crate::platform::{CloseState, WindowMetrics};

/// Android baseline density (`160 dpi` = `1.0` logical scale).
pub const BASELINE_DPI: f32 = 160.0;

/// Minimum top safe-area clearance (status bar) in logical dp on Android 15
/// edge-to-edge displays (ADR-T234-1).
pub const ANDROID_MIN_TOP_INSET_DP: f32 = 28.0;

/// Minimum bottom safe-area clearance (gesture/navigation bar) in logical dp
/// on Android 15 edge-to-edge displays (ADR-T234-1).
pub const ANDROID_MIN_BOTTOM_INSET_DP: f32 = 16.0;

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
    pub fn from_content_rect(width_px: u32, height_px: u32, rect: ContentRect, scale: f32) -> Self {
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

    /// Sanitizes non-finite/negative insets and enforces the Android 15
    /// edge-to-edge status/navigation bar minimum floor (ADR-T234-1).
    #[must_use]
    pub fn with_android_edge_to_edge_floor(self) -> Self {
        let clean = |v: f32| if v.is_finite() && v > 0.0 { v } else { 0.0 };
        Self {
            top: clean(self.top).max(ANDROID_MIN_TOP_INSET_DP),
            bottom: clean(self.bottom).max(ANDROID_MIN_BOTTOM_INSET_DP),
            left: clean(self.left),
            right: clean(self.right),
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
    /// `onNativeWindowRedrawNeeded`.
    RedrawNeeded,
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
// Four independent boolean side-effect flags (autosave flush, cache trim,
// explicit redraw request, and inset change) can fire in any combination on a
// single lifecycle command and are part of the public ADR-T234-1 contract.
#[allow(clippy::struct_excessive_bools)]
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
    /// Whether the native window requested an explicit redraw (`RedrawNeeded`).
    pub redraw_needed: bool,
    /// Whether safe-area insets changed during this transition.
    pub insets_changed: bool,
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

    /// Clears a cached content rectangle from a previous window size so stale
    /// coordinates are never recomputed against rotated dimensions (ADR-T234-1).
    fn clear_stale_insets(&mut self) -> bool {
        self.content_rect = None;
        let prev = self.insets;
        self.insets = SafeInsets::default();
        insets_differ(prev, self.insets)
    }

    fn apply_init_window(
        &mut self,
        width_px: u32,
        height_px: u32,
        density_dpi: u32,
        effects: &mut LifecycleEffects,
    ) {
        let size_changed = self.width_px != width_px || self.height_px != height_px;
        self.has_window = true;
        self.width_px = width_px;
        self.height_px = height_px;
        self.scale = dpi_scale(density_dpi);
        if size_changed {
            effects.insets_changed = self.clear_stale_insets();
        } else {
            let prev = self.insets;
            self.recompute_insets();
            effects.insets_changed = insets_differ(prev, self.insets);
        }
        effects.surface = SurfaceAction::Create;
        effects.resize = Some(self.window_metrics());
    }

    fn apply_config_changed(
        &mut self,
        width_px: u32,
        height_px: u32,
        density_dpi: u32,
        effects: &mut LifecycleEffects,
    ) {
        let new_scale = dpi_scale(density_dpi);
        let scale_changed = (self.scale - new_scale).abs() > f32::EPSILON;
        let has_valid_size = width_px > 0 && height_px > 0;
        let size_changed =
            has_valid_size && (self.width_px != width_px || self.height_px != height_px);
        if size_changed {
            self.width_px = width_px;
            self.height_px = height_px;
            self.scale = new_scale;
            effects.insets_changed = self.clear_stale_insets();
            effects.resize = Some(self.window_metrics());
        } else if scale_changed {
            self.scale = new_scale;
            let prev = self.insets;
            self.recompute_insets();
            effects.insets_changed = insets_differ(prev, self.insets);
            effects.resize = Some(self.window_metrics());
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
            } => self.apply_init_window(width_px, height_px, density_dpi, &mut effects),
            AppCmd::TermWindow => {
                self.has_window = false;
                effects.surface = SurfaceAction::Destroy;
            }
            AppCmd::WindowResized {
                width_px,
                height_px,
            } => {
                if width_px == 0 || height_px == 0 {
                    return effects;
                }
                if self.width_px != width_px || self.height_px != height_px {
                    self.width_px = width_px;
                    self.height_px = height_px;
                    effects.insets_changed = self.clear_stale_insets();
                    effects.resize = Some(self.window_metrics());
                }
            }
            AppCmd::ConfigChanged {
                width_px,
                height_px,
                density_dpi,
            } => self.apply_config_changed(width_px, height_px, density_dpi, &mut effects),
            AppCmd::ContentRectChanged(rect) => {
                if is_transposed_content_rect(self.width_px, self.height_px, rect) {
                    return effects;
                }
                self.content_rect = Some(rect);
                let prev = self.insets;
                self.recompute_insets();
                effects.insets_changed = insets_differ(prev, self.insets);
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
            AppCmd::RedrawNeeded => {
                effects.redraw_needed = true;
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

    /// Current physical window dimensions `(width_px, height_px)`.
    #[must_use]
    pub fn physical_size(&self) -> (u32, u32) {
        (self.width_px, self.height_px)
    }

    /// Current safe-area insets in logical dp.
    #[must_use]
    pub fn safe_insets(&self) -> SafeInsets {
        self.insets
    }
}

/// Returns whether two [`SafeInsets`] differ meaningfully along any edge.
fn insets_differ(prev: SafeInsets, next: SafeInsets) -> bool {
    (prev.top - next.top).abs() > f32::EPSILON
        || (prev.bottom - next.bottom).abs() > f32::EPSILON
        || (prev.left - next.left).abs() > f32::EPSILON
        || (prev.right - next.right).abs() > f32::EPSILON
}

/// Detects an out-of-order `ContentRect` from the previous orientation: one
/// axis overflows the current window while the orthogonal axis falls short
/// (ADR-T234-1).
fn is_transposed_content_rect(width_px: u32, height_px: u32, rect: ContentRect) -> bool {
    if width_px == 0 || height_px == 0 || width_px == height_px {
        return false;
    }
    let w = i64::from(width_px);
    let h = i64::from(height_px);
    let right = i64::from(rect.right);
    let bottom = i64::from(rect.bottom);
    (right > w && bottom < h) || (bottom > h && right < w)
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

    #[test]
    fn lifecycle_config_changed_with_zero_size_preserves_window_dimensions() {
        // Arrange: active 1920x1200 window at 240 dpi (scale 1.5).
        let mut state = active_state();
        assert_eq!(state.physical_size(), (1920, 1200));

        // Act: ConfigChanged with (0, 0) and unchanged DPI preserves size and emits no resize.
        let same_dpi = state.apply(AppCmd::ConfigChanged {
            width_px: 0,
            height_px: 0,
            density_dpi: 240,
        });

        // Assert
        assert_eq!(state.physical_size(), (1920, 1200));
        assert_eq!(same_dpi.resize, None);

        // Act: ConfigChanged with (0, 0) and new DPI preserves physical pixels and rescales metrics.
        let new_dpi = state.apply(AppCmd::ConfigChanged {
            width_px: 0,
            height_px: 0,
            density_dpi: 320,
        });

        // Assert
        assert_eq!(state.physical_size(), (1920, 1200));
        let Some(metrics) = new_dpi.resize else {
            panic!("expected resize metrics when density changes");
        };
        assert!(approx_eq(metrics.scale, 2.0));
        assert!(approx_eq(metrics.width, 960.0));
        assert!(approx_eq(metrics.height, 600.0));

        // Act: WindowResized with a zero axis is ignored.
        let zero_resize = state.apply(AppCmd::WindowResized {
            width_px: 0,
            height_px: 1920,
        });
        assert_eq!(zero_resize.resize, None);
        assert_eq!(state.physical_size(), (1920, 1200));
    }

    #[test]
    fn lifecycle_redraw_needed_sets_redraw_flag_without_touching_surface() {
        // Arrange
        let mut state = active_state();

        // Act
        let effects = state.apply(AppCmd::RedrawNeeded);

        // Assert
        assert!(effects.redraw_needed);
        assert_eq!(effects.surface, SurfaceAction::None);
        assert_eq!(effects.resize, None);
        assert_eq!(effects.focus, None);
        assert!(!effects.flush_autosave);
        assert!(!effects.trim_caches);
        assert!(!effects.insets_changed);
        assert!(state.has_window());
        assert!(!state.paused());
    }

    #[test]
    fn lifecycle_rapid_rotations_and_out_of_order_events_settle_cleanly() {
        // Arrange
        let mut state = active_state();

        // Act: rapid L -> P -> L -> P -> L with transient zeroes, RedrawNeeded,
        // and late out-of-order ContentRectChanged callbacks.
        let _ = state.apply(AppCmd::ConfigChanged {
            width_px: 0,
            height_px: 0,
            density_dpi: 240,
        });
        let to_portrait = state.apply(AppCmd::WindowResized {
            width_px: 1200,
            height_px: 1920,
        });
        let redraw = state.apply(AppCmd::RedrawNeeded);
        // Late landscape rect arrives after rotation to portrait: must be ignored.
        let stale_landscape = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 42,
            right: 1920,
            bottom: 1176,
        }));
        let valid_portrait = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 42,
            right: 1200,
            bottom: 1896,
        }));
        let back_landscape = state.apply(AppCmd::WindowResized {
            width_px: 1920,
            height_px: 1200,
        });
        let dup_config = state.apply(AppCmd::ConfigChanged {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });
        let _ = state.apply(AppCmd::WindowResized {
            width_px: 1200,
            height_px: 1920,
        });
        let final_landscape = state.apply(AppCmd::WindowResized {
            width_px: 1920,
            height_px: 1200,
        });
        let final_rect = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 42,
            right: 1920,
            bottom: 1176,
        }));

        // Assert
        assert!(to_portrait.resize.is_some());
        assert!(redraw.redraw_needed);
        assert!(!stale_landscape.insets_changed);
        assert!(valid_portrait.insets_changed);
        assert!(back_landscape.resize.is_some());
        assert_eq!(dup_config.resize, None);
        assert!(final_landscape.resize.is_some());
        assert!(final_rect.insets_changed);

        assert_eq!(state.physical_size(), (1920, 1200));
        let metrics = state.window_metrics();
        assert!(approx_eq(metrics.width, 1280.0));
        assert!(approx_eq(metrics.height, 800.0));
        assert!(approx_eq(metrics.scale, 1.5));

        let insets = state.safe_insets();
        assert!(approx_eq(insets.top, 28.0));
        assert!(approx_eq(insets.bottom, 16.0));
        assert!(approx_eq(insets.left, 0.0));
        assert!(approx_eq(insets.right, 0.0));
    }

    #[test]
    fn lifecycle_rotation_clears_stale_content_rect_from_previous_orientation() {
        // Arrange: landscape 1920x1200 @ 240 dpi with landscape system bar rect.
        let mut state = active_state();
        let rect_fx = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 36,
            right: 1920,
            bottom: 1152,
        }));
        assert!(rect_fx.insets_changed);
        assert!(approx_eq(state.safe_insets().top, 24.0));
        assert!(approx_eq(state.safe_insets().bottom, 32.0));

        // Act: rotate to portrait via WindowResized; old landscape ContentRect
        // must be cleared rather than recomputed into a huge 512 dp bottom inset.
        let to_portrait = state.apply(AppCmd::WindowResized {
            width_px: 1200,
            height_px: 1920,
        });

        // Assert
        assert!(to_portrait.insets_changed);
        let portrait_insets = state.safe_insets();
        assert!(approx_eq(portrait_insets.top, 0.0));
        assert!(approx_eq(portrait_insets.bottom, 0.0));
        assert!(approx_eq(portrait_insets.left, 0.0));
        assert!(approx_eq(portrait_insets.right, 0.0));

        // Act: apply portrait ContentRect, then rotate back via ConfigChanged;
        // old portrait ContentRect must be cleared rather than creating a 480 dp right inset.
        let _ = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 36,
            right: 1200,
            bottom: 1872,
        }));
        let to_landscape = state.apply(AppCmd::ConfigChanged {
            width_px: 1920,
            height_px: 1200,
            density_dpi: 240,
        });

        // Assert
        assert!(to_landscape.insets_changed);
        let landscape_insets = state.safe_insets();
        assert!(approx_eq(landscape_insets.top, 0.0));
        assert!(approx_eq(landscape_insets.bottom, 0.0));
        assert!(approx_eq(landscape_insets.left, 0.0));
        assert!(approx_eq(landscape_insets.right, 0.0));
    }

    #[test]
    fn lifecycle_stale_transposed_content_rect_is_ignored() {
        // Arrange: portrait 1200x1920 @ 240 dpi with valid portrait insets.
        let mut state = active_state();
        let _ = state.apply(AppCmd::WindowResized {
            width_px: 1200,
            height_px: 1920,
        });
        let _ = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 42,
            right: 1200,
            bottom: 1896,
        }));

        // Act: stale landscape ContentRect arrives out of order.
        let stale_landscape = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 42,
            right: 1920,
            bottom: 1176,
        }));

        // Assert: ignored, preserving valid portrait insets.
        assert!(!stale_landscape.insets_changed);
        assert!(approx_eq(state.safe_insets().top, 28.0));
        assert!(approx_eq(state.safe_insets().bottom, 16.0));
        assert!(approx_eq(state.safe_insets().left, 0.0));
        assert!(approx_eq(state.safe_insets().right, 0.0));

        // Arrange: rotate back to landscape 1920x1200 with valid landscape insets.
        let _ = state.apply(AppCmd::WindowResized {
            width_px: 1920,
            height_px: 1200,
        });
        let _ = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 42,
            right: 1920,
            bottom: 1176,
        }));

        // Act: stale portrait ContentRect arrives out of order.
        let stale_portrait = state.apply(AppCmd::ContentRectChanged(ContentRect {
            left: 0,
            top: 42,
            right: 1200,
            bottom: 1896,
        }));

        // Assert: ignored, preserving valid landscape insets.
        assert!(!stale_portrait.insets_changed);
        assert!(approx_eq(state.safe_insets().top, 28.0));
        assert!(approx_eq(state.safe_insets().bottom, 16.0));
        assert!(approx_eq(state.safe_insets().left, 0.0));
        assert!(approx_eq(state.safe_insets().right, 0.0));
    }

    #[test]
    fn safe_insets_android_edge_to_edge_floor_enforces_status_and_nav_clearance() {
        // Arrange
        let zero = SafeInsets::default();
        let larger = SafeInsets {
            top: 40.0,
            bottom: 32.0,
            left: 12.0,
            right: 8.0,
        };
        let invalid = SafeInsets {
            top: f32::NAN,
            bottom: -5.0,
            left: f32::INFINITY,
            right: -1.0,
        };

        // Act
        let floored_zero = zero.with_android_edge_to_edge_floor();
        let floored_larger = larger.with_android_edge_to_edge_floor();
        let floored_invalid = invalid.with_android_edge_to_edge_floor();

        // Assert
        assert!(approx_eq(floored_zero.top, ANDROID_MIN_TOP_INSET_DP));
        assert!(approx_eq(floored_zero.bottom, ANDROID_MIN_BOTTOM_INSET_DP));
        assert!(approx_eq(floored_zero.left, 0.0));
        assert!(approx_eq(floored_zero.right, 0.0));

        assert!(approx_eq(floored_larger.top, 40.0));
        assert!(approx_eq(floored_larger.bottom, 32.0));
        assert!(approx_eq(floored_larger.left, 12.0));
        assert!(approx_eq(floored_larger.right, 8.0));

        assert!(floored_invalid.top.is_finite());
        assert!(floored_invalid.bottom.is_finite());
        assert!(floored_invalid.left.is_finite());
        assert!(floored_invalid.right.is_finite());
        assert!(approx_eq(floored_invalid.top, ANDROID_MIN_TOP_INSET_DP));
        assert!(approx_eq(
            floored_invalid.bottom,
            ANDROID_MIN_BOTTOM_INSET_DP
        ));
        assert!(approx_eq(floored_invalid.left, 0.0));
        assert!(approx_eq(floored_invalid.right, 0.0));
    }
}
