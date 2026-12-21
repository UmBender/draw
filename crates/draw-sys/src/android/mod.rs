//! Android `Platform` implementation and host-testable platform primitives
//! (T229, ADR-T229-1).

pub mod egl;
pub mod input;
pub mod keymap;
pub mod lifecycle;
pub mod storage;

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
