//! Pure baseline mouse `AMotionEvent` decoder and touch/stylus stub entry
//! point for T230 (T229, ADR-T229-1).

use crate::platform::{RawButton, RawEvent};

/// Primary mouse button (`AMOTION_EVENT_BUTTON_PRIMARY`).
pub const AMOTION_EVENT_BUTTON_PRIMARY: i32 = 1 << 0;
/// Secondary mouse button (`AMOTION_EVENT_BUTTON_SECONDARY`).
pub const AMOTION_EVENT_BUTTON_SECONDARY: i32 = 1 << 1;
/// Tertiary / middle mouse button (`AMOTION_EVENT_BUTTON_TERTIARY`).
pub const AMOTION_EVENT_BUTTON_TERTIARY: i32 = 1 << 2;
/// Back mouse button (`AMOTION_EVENT_BUTTON_BACK`).
pub const AMOTION_EVENT_BUTTON_BACK: i32 = 1 << 3;
/// Forward mouse button (`AMOTION_EVENT_BUTTON_FORWARD`).
pub const AMOTION_EVENT_BUTTON_FORWARD: i32 = 1 << 4;
/// Primary stylus button (`AMOTION_EVENT_BUTTON_STYLUS_PRIMARY`).
pub const AMOTION_EVENT_BUTTON_STYLUS_PRIMARY: i32 = 1 << 5;
/// Secondary stylus button (`AMOTION_EVENT_BUTTON_STYLUS_SECONDARY`).
pub const AMOTION_EVENT_BUTTON_STYLUS_SECONDARY: i32 = 1 << 6;

/// Pointer tool kind reported by `AMotionEvent_getToolType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolType {
    /// Unknown tool (`AMOTION_EVENT_TOOL_TYPE_UNKNOWN`).
    Unknown,
    /// Touch finger (`AMOTION_EVENT_TOOL_TYPE_FINGER`).
    Finger,
    /// Active stylus tip (`AMOTION_EVENT_TOOL_TYPE_STYLUS`).
    Stylus,
    /// Mouse pointer (`AMOTION_EVENT_TOOL_TYPE_MOUSE`).
    Mouse,
    /// Stylus eraser (`AMOTION_EVENT_TOOL_TYPE_ERASER`).
    Eraser,
}

impl ToolType {
    /// Converts a raw NDK `AMOTION_EVENT_TOOL_TYPE_*` constant into [`ToolType`].
    #[must_use]
    pub fn from_ndk(raw: i32) -> Self {
        match raw {
            1 => Self::Finger,
            2 => Self::Stylus,
            3 => Self::Mouse,
            4 => Self::Eraser,
            _ => Self::Unknown,
        }
    }
}

/// Masked action reported by `AMotionEvent_getAction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MotionAction {
    /// Primary pointer down (`AMOTION_EVENT_ACTION_DOWN`).
    Down,
    /// Primary pointer up (`AMOTION_EVENT_ACTION_UP`).
    Up,
    /// Pointer moved (`AMOTION_EVENT_ACTION_MOVE`).
    Move,
    /// Gesture cancelled (`AMOTION_EVENT_ACTION_CANCEL`).
    Cancel,
    /// Pointer hovered (`AMOTION_EVENT_ACTION_HOVER_MOVE`).
    HoverMove,
    /// Scroll wheel (`AMOTION_EVENT_ACTION_SCROLL`).
    Scroll,
    /// Mouse button pressed (`AMOTION_EVENT_ACTION_BUTTON_PRESS`).
    ButtonPress,
    /// Mouse button released (`AMOTION_EVENT_ACTION_BUTTON_RELEASE`).
    ButtonRelease,
    /// Any other masked `AMOTION_EVENT_ACTION_*` value.
    Other(i32),
}

impl MotionAction {
    /// Extracts the masked action from a raw `AMotionEvent_getAction` value.
    #[must_use]
    pub fn from_ndk(raw_action: i32) -> Self {
        const ACTION_MASK: i32 = 0xff;
        match raw_action & ACTION_MASK {
            0 => Self::Down,
            1 => Self::Up,
            2 => Self::Move,
            3 => Self::Cancel,
            7 => Self::HoverMove,
            8 => Self::Scroll,
            11 => Self::ButtonPress,
            12 => Self::ButtonRelease,
            other => Self::Other(other),
        }
    }
}

/// Decoded single-pointer `AMotionEvent` sample for pure event translation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSample {
    /// Masked motion action.
    pub action: MotionAction,
    /// Pointer tool type (mouse, finger, stylus, eraser).
    pub tool: ToolType,
    /// Physical x coordinate in window pixels.
    pub x: f32,
    /// Physical y coordinate in window pixels.
    pub y: f32,
    /// Bitmask of currently pressed buttons (`AMotionEvent_getButtonState`).
    pub button_state: i32,
    /// Button that changed on `ButtonPress` / `ButtonRelease`.
    pub action_button: i32,
    /// Horizontal scroll axis (`AMOTION_EVENT_AXIS_HSCROLL`).
    pub scroll_x: f32,
    /// Vertical scroll axis (`AMOTION_EVENT_AXIS_VSCROLL`).
    pub scroll_y: f32,
    /// Contact pressure in `0.0..=1.0` (used by T230).
    pub pressure: f32,
}

/// Outcome of decoding a [`MotionSample`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionDisposition {
    /// Sample was translated into one or more [`RawEvent`] values.
    Handled,
    /// Sample was ignored (non-finite coordinates or unsupported action).
    Ignored,
    /// Touch or stylus sample deferred to T230's gesture/pen pipeline.
    DeferredToT230,
}

fn map_mouse_button(mask: i32) -> RawButton {
    if (mask & AMOTION_EVENT_BUTTON_PRIMARY) != 0 {
        RawButton::Left
    } else if (mask & AMOTION_EVENT_BUTTON_SECONDARY) != 0 {
        RawButton::Right
    } else if (mask & AMOTION_EVENT_BUTTON_TERTIARY) != 0 {
        RawButton::Middle
    } else {
        RawButton::Other
    }
}

/// Decodes a baseline mouse [`MotionSample`] into [`RawEvent`] values.
///
/// Touch (`Finger`) and pen (`Stylus` / `Eraser`) samples return
/// [`MotionDisposition::DeferredToT230`] so T230 can hook in without altering
/// the mouse baseline.
pub fn decode_motion_sample(sample: MotionSample, out: &mut Vec<RawEvent>) -> MotionDisposition {
    match sample.tool {
        ToolType::Finger | ToolType::Stylus | ToolType::Eraser => {
            return MotionDisposition::DeferredToT230;
        }
        ToolType::Unknown => return MotionDisposition::Ignored,
        ToolType::Mouse => {}
    }

    if !sample.x.is_finite() || !sample.y.is_finite() {
        return MotionDisposition::Ignored;
    }

    match sample.action {
        MotionAction::Move | MotionAction::HoverMove => {
            out.push(RawEvent::PointerMove {
                x: sample.x,
                y: sample.y,
            });
            MotionDisposition::Handled
        }
        MotionAction::ButtonPress => {
            let mask = if sample.action_button != 0 {
                sample.action_button
            } else {
                sample.button_state
            };
            out.push(RawEvent::Button {
                button: map_mouse_button(mask),
                x: sample.x,
                y: sample.y,
                down: true,
            });
            MotionDisposition::Handled
        }
        MotionAction::ButtonRelease => {
            let mask = if sample.action_button != 0 {
                sample.action_button
            } else {
                sample.button_state
            };
            out.push(RawEvent::Button {
                button: map_mouse_button(mask),
                x: sample.x,
                y: sample.y,
                down: false,
            });
            MotionDisposition::Handled
        }
        MotionAction::Down => {
            let button = if sample.action_button != 0 {
                map_mouse_button(sample.action_button)
            } else if sample.button_state != 0 {
                map_mouse_button(sample.button_state)
            } else {
                RawButton::Left
            };
            out.push(RawEvent::Button {
                button,
                x: sample.x,
                y: sample.y,
                down: true,
            });
            MotionDisposition::Handled
        }
        MotionAction::Up => {
            let button = if sample.action_button != 0 {
                map_mouse_button(sample.action_button)
            } else if sample.button_state != 0 {
                map_mouse_button(sample.button_state)
            } else {
                RawButton::Left
            };
            out.push(RawEvent::Button {
                button,
                x: sample.x,
                y: sample.y,
                down: false,
            });
            MotionDisposition::Handled
        }
        MotionAction::Scroll => {
            if !sample.scroll_x.is_finite() || !sample.scroll_y.is_finite() {
                return MotionDisposition::Ignored;
            }
            out.push(RawEvent::Wheel {
                dx: sample.scroll_x,
                dy: sample.scroll_y,
            });
            MotionDisposition::Handled
        }
        MotionAction::Cancel | MotionAction::Other(_) => MotionDisposition::Ignored,
    }
}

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
