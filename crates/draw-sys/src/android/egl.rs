//! Android EGL surface state machine, config selection plan, and
//! `ANativeWindow` EGL context (T229, ADR-T229-1).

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
