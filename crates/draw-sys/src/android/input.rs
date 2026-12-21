//! Pure baseline mouse `AMotionEvent` decoder and touch/stylus stub entry
//! point for T230 (T229, ADR-T229-1).

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{RawButton, RawEvent};

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn mouse_sample(action: MotionAction, x: f32, y: f32) -> MotionSample {
        MotionSample {
            action,
            tool: ToolType::Mouse,
            x,
            y,
            button_state: 0,
            action_button: 0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            pressure: 1.0,
        }
    }

    #[test]
    fn input_mouse_move_and_buttons_map_to_raw_pointer_and_button_events() {
        // Arrange
        let mut events = Vec::new();
        let hover = mouse_sample(MotionAction::HoverMove, 120.0, 240.0);
        let mut press = mouse_sample(MotionAction::ButtonPress, 120.0, 240.0);
        press.action_button = AMOTION_EVENT_BUTTON_SECONDARY;
        let drag = mouse_sample(MotionAction::Move, 145.5, 260.25);
        let mut release = mouse_sample(MotionAction::ButtonRelease, 145.5, 260.25);
        release.action_button = AMOTION_EVENT_BUTTON_SECONDARY;

        // Act
        assert_eq!(
            decode_motion_sample(hover, &mut events),
            MotionDisposition::Handled
        );
        assert_eq!(
            decode_motion_sample(press, &mut events),
            MotionDisposition::Handled
        );
        assert_eq!(
            decode_motion_sample(drag, &mut events),
            MotionDisposition::Handled
        );
        assert_eq!(
            decode_motion_sample(release, &mut events),
            MotionDisposition::Handled
        );

        // Assert
        assert_eq!(events.len(), 4);
        match events[0] {
            RawEvent::PointerMove { x, y } => {
                assert!(approx_eq(x, 120.0));
                assert!(approx_eq(y, 240.0));
            }
            other => panic!("expected PointerMove, got {other:?}"),
        }
        match events[1] {
            RawEvent::Button { button, x, y, down } => {
                assert_eq!(button, RawButton::Right);
                assert!(approx_eq(x, 120.0));
                assert!(approx_eq(y, 240.0));
                assert!(down);
            }
            other => panic!("expected Button down, got {other:?}"),
        }
        match events[2] {
            RawEvent::PointerMove { x, y } => {
                assert!(approx_eq(x, 145.5));
                assert!(approx_eq(y, 260.25));
            }
            other => panic!("expected drag PointerMove, got {other:?}"),
        }
        match events[3] {
            RawEvent::Button { button, x, y, down } => {
                assert_eq!(button, RawButton::Right);
                assert!(approx_eq(x, 145.5));
                assert!(approx_eq(y, 260.25));
                assert!(!down);
            }
            other => panic!("expected Button up, got {other:?}"),
        }
    }

    #[test]
    fn input_mouse_scroll_maps_to_raw_wheel_event() {
        // Arrange
        let mut events = Vec::new();
        let mut sample = mouse_sample(MotionAction::Scroll, 300.0, 400.0);
        sample.scroll_x = -0.5;
        sample.scroll_y = 2.0;

        // Act
        let disposition = decode_motion_sample(sample, &mut events);

        // Assert
        assert_eq!(disposition, MotionDisposition::Handled);
        assert_eq!(events.len(), 1);
        match events[0] {
            RawEvent::Wheel { dx, dy } => {
                assert!(approx_eq(dx, -0.5));
                assert!(approx_eq(dy, 2.0));
            }
            other => panic!("expected Wheel, got {other:?}"),
        }
    }

    #[test]
    fn input_non_finite_mouse_coords_are_ignored() {
        // Arrange
        let mut events = Vec::new();
        let nan_move = mouse_sample(MotionAction::Move, f32::NAN, 10.0);
        let inf_move = mouse_sample(MotionAction::Move, 10.0, f32::INFINITY);
        let mut nan_scroll = mouse_sample(MotionAction::Scroll, 10.0, 20.0);
        nan_scroll.scroll_y = f32::NAN;

        // Act / Assert
        assert_eq!(
            decode_motion_sample(nan_move, &mut events),
            MotionDisposition::Ignored
        );
        assert_eq!(
            decode_motion_sample(inf_move, &mut events),
            MotionDisposition::Ignored
        );
        assert_eq!(
            decode_motion_sample(nan_scroll, &mut events),
            MotionDisposition::Ignored
        );
        assert!(events.is_empty());
    }

    #[test]
    fn input_stylus_and_finger_events_are_deferred_to_t230_stub() {
        // Arrange
        let mut events = Vec::new();
        for tool in [ToolType::Finger, ToolType::Stylus, ToolType::Eraser] {
            let sample = MotionSample {
                action: MotionAction::Down,
                tool,
                x: 50.0,
                y: 60.0,
                button_state: 0,
                action_button: 0,
                scroll_x: 0.0,
                scroll_y: 0.0,
                pressure: 0.75,
            };

            // Act
            let disposition = decode_motion_sample(sample, &mut events);

            // Assert
            assert_eq!(disposition, MotionDisposition::DeferredToT230);
        }
        assert!(events.is_empty());
    }
}
