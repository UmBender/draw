//! Pure Android activity lifecycle state machine and safe-area inset math
//! (T229, ADR-T229-1).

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
