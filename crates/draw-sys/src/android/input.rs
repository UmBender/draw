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

/// Motion event flag indicating a cancelled pointer (`AMOTION_EVENT_FLAG_CANCELED`).
pub const AMOTION_EVENT_FLAG_CANCELED: i32 = 0x20;
/// Contact pressure axis (`AMOTION_EVENT_AXIS_PRESSURE`).
pub const AMOTION_EVENT_AXIS_PRESSURE: i32 = 2;
/// Normalized contact size axis (`AMOTION_EVENT_AXIS_SIZE`).
pub const AMOTION_EVENT_AXIS_SIZE: i32 = 3;
/// Major contact ellipse axis in pixels (`AMOTION_EVENT_AXIS_TOUCH_MAJOR`).
pub const AMOTION_EVENT_AXIS_TOUCH_MAJOR: i32 = 4;
/// Minor contact ellipse axis in pixels (`AMOTION_EVENT_AXIS_TOUCH_MINOR`).
pub const AMOTION_EVENT_AXIS_TOUCH_MINOR: i32 = 5;
/// Stylus or ellipse orientation angle in radians (`AMOTION_EVENT_AXIS_ORIENTATION`).
pub const AMOTION_EVENT_AXIS_ORIENTATION: i32 = 8;
/// Stylus tilt angle from surface normal in radians (`AMOTION_EVENT_AXIS_TILT`).
pub const AMOTION_EVENT_AXIS_TILT: i32 = 25;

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
    /// Resting palm contact (`AMOTION_EVENT_TOOL_TYPE_PALM`).
    Palm,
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
            5 => Self::Palm,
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
    /// Secondary pointer down (`AMOTION_EVENT_ACTION_POINTER_DOWN`).
    PointerDown,
    /// Secondary pointer up (`AMOTION_EVENT_ACTION_POINTER_UP`).
    PointerUp,
    /// Pointer hovered (`AMOTION_EVENT_ACTION_HOVER_MOVE`).
    HoverMove,
    /// Scroll wheel (`AMOTION_EVENT_ACTION_SCROLL`).
    Scroll,
    /// Pointer entered hover proximity (`AMOTION_EVENT_ACTION_HOVER_ENTER`).
    HoverEnter,
    /// Pointer exited hover proximity (`AMOTION_EVENT_ACTION_HOVER_EXIT`).
    HoverExit,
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
            5 => Self::PointerDown,
            6 => Self::PointerUp,
            7 => Self::HoverMove,
            8 => Self::Scroll,
            9 => Self::HoverEnter,
            10 => Self::HoverExit,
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
        ToolType::Finger | ToolType::Stylus | ToolType::Eraser | ToolType::Palm => {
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
        MotionAction::Cancel
        | MotionAction::PointerDown
        | MotionAction::PointerUp
        | MotionAction::HoverEnter
        | MotionAction::HoverExit
        | MotionAction::Other(_) => MotionDisposition::Ignored,
    }
}

/// Raw per-pointer snapshot from one frame of an Android `AMotionEvent` (T230, ADR-T230-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerSample {
    /// Stable Android pointer id (`AMotionEvent_getPointerId`).
    pub pointer_id: i32,
    /// Pointer tool type (`AMotionEvent_getToolType`).
    pub tool: ToolType,
    /// Physical x coordinate in window pixels.
    pub x: f32,
    /// Physical y coordinate in window pixels.
    pub y: f32,
    /// Contact pressure (`AMOTION_EVENT_AXIS_PRESSURE`).
    pub pressure: f32,
    /// Normalized contact size (`AMOTION_EVENT_AXIS_SIZE`).
    pub size: f32,
    /// Major contact ellipse axis in physical pixels (`AMOTION_EVENT_AXIS_TOUCH_MAJOR`).
    pub touch_major: f32,
    /// Minor contact ellipse axis in physical pixels (`AMOTION_EVENT_AXIS_TOUCH_MINOR`).
    pub touch_minor: f32,
    /// Stylus tilt angle from surface normal in radians (`AMOTION_EVENT_AXIS_TILT`).
    pub tilt: f32,
    /// Stylus orientation angle in radians (`AMOTION_EVENT_AXIS_ORIENTATION`).
    pub orientation: f32,
}

/// One historical sample frame inside an `AMotionEvent` batch (T230, ADR-T230-1).
#[derive(Debug, Clone, PartialEq)]
pub struct HistoricalFrame {
    /// Historical event timestamp in milliseconds.
    pub time_ms: u64,
    /// Pointer samples captured at [`Self::time_ms`].
    pub pointers: Vec<PointerSample>,
}

/// Multi-pointer `AMotionEvent` batch including chronological historical frames (T230, ADR-T230-1).
#[derive(Debug, Clone, PartialEq)]
pub struct MotionBatch {
    /// Masked action (`AMotionEvent_getAction & 0xff`).
    pub action: MotionAction,
    /// Pointer index targeted by [`MotionAction::PointerDown`] or [`MotionAction::PointerUp`].
    pub action_index: usize,
    /// Raw `AMotionEvent_getFlags` bitmask.
    pub flags: i32,
    /// Raw `AMotionEvent_getButtonState` bitmask.
    pub button_state: i32,
    /// Current event timestamp in milliseconds.
    pub time_ms: u64,
    /// Chronological historical frames preceding [`Self::current`].
    pub history: Vec<HistoricalFrame>,
    /// Pointer samples at [`Self::time_ms`].
    pub current: Vec<PointerSample>,
}

/// Normalized touch or hover lifecycle phase for a single pointer (T230, ADR-T230-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TouchPhase {
    /// Contact began.
    Down,
    /// Contact moved.
    Move,
    /// Contact lifted normally.
    Up,
    /// Contact was cancelled (`ACTION_CANCEL` or `AMOTION_EVENT_FLAG_CANCELED`).
    Cancel,
    /// Stylus entered hover proximity.
    HoverEnter,
    /// Stylus moved while hovering.
    HoverMove,
    /// Stylus exited hover proximity.
    HoverExit,
}

/// Sanitized, per-pointer sample emitted by [`decode_motion_batch`] (T230, ADR-T230-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchSample {
    /// Stable Android pointer id.
    pub pointer_id: i32,
    /// Pointer tool type.
    pub tool: ToolType,
    /// Normalized touch or hover phase.
    pub phase: TouchPhase,
    /// Finite physical x coordinate in window pixels.
    pub x: f32,
    /// Finite physical y coordinate in window pixels.
    pub y: f32,
    /// Sanitized contact pressure clamped to `0.0..=1.0`.
    pub pressure: f32,
    /// Sanitized normalized contact size (`>= 0.0`).
    pub size: f32,
    /// Sanitized major contact axis in physical pixels (`>= 0.0`).
    pub touch_major: f32,
    /// Sanitized minor contact axis in physical pixels (`>= 0.0`).
    pub touch_minor: f32,
    /// Sanitized stylus tilt angle clamped to `0.0..=FRAC_PI_2` radians.
    pub tilt: f32,
    /// Sanitized stylus orientation angle in radians.
    pub orientation: f32,
    /// Whether `AMOTION_EVENT_BUTTON_STYLUS_PRIMARY` is held.
    pub stylus_primary: bool,
    /// Whether this pointer sample was cancelled (`ACTION_CANCEL` or `FLAG_CANCELED`).
    pub canceled: bool,
    /// Whether this sample was unpacked from [`MotionBatch::history`].
    pub historical: bool,
    /// Sample timestamp in milliseconds.
    pub time_ms: u64,
}

fn sanitize_pressure(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn sanitize_non_negative(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

fn sanitize_tilt(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, std::f32::consts::FRAC_PI_2)
    } else {
        0.0
    }
}

fn sanitize_finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn sanitize_pointer(
    p: &PointerSample,
    phase: TouchPhase,
    stylus_primary: bool,
    canceled: bool,
    historical: bool,
    time_ms: u64,
) -> Option<TouchSample> {
    if !p.x.is_finite() || !p.y.is_finite() {
        return None;
    }
    Some(TouchSample {
        pointer_id: p.pointer_id,
        tool: p.tool,
        phase,
        x: p.x,
        y: p.y,
        pressure: sanitize_pressure(p.pressure),
        size: sanitize_non_negative(p.size),
        touch_major: sanitize_non_negative(p.touch_major),
        touch_minor: sanitize_non_negative(p.touch_minor),
        tilt: sanitize_tilt(p.tilt),
        orientation: sanitize_finite(p.orientation),
        stylus_primary,
        canceled,
        historical,
        time_ms,
    })
}

/// Unpacks a multi-pointer [`MotionBatch`] — historical frames first, then
/// `current` — into sanitized [`TouchSample`] values (T230, ADR-T230-1).
pub fn decode_motion_batch(batch: &MotionBatch, out: &mut Vec<TouchSample>) {
    match batch.action {
        MotionAction::Scroll
        | MotionAction::ButtonPress
        | MotionAction::ButtonRelease
        | MotionAction::Other(_) => return,
        MotionAction::Down
        | MotionAction::Up
        | MotionAction::Move
        | MotionAction::Cancel
        | MotionAction::PointerDown
        | MotionAction::PointerUp
        | MotionAction::HoverEnter
        | MotionAction::HoverMove
        | MotionAction::HoverExit => {}
    }

    let stylus_primary = (batch.button_state & AMOTION_EVENT_BUTTON_STYLUS_PRIMARY) != 0;
    let flag_canceled = (batch.flags & AMOTION_EVENT_FLAG_CANCELED) != 0;
    let hist_phase = match batch.action {
        MotionAction::HoverEnter | MotionAction::HoverMove | MotionAction::HoverExit => {
            TouchPhase::HoverMove
        }
        MotionAction::Down
        | MotionAction::Up
        | MotionAction::Move
        | MotionAction::Cancel
        | MotionAction::PointerDown
        | MotionAction::PointerUp
        | MotionAction::Scroll
        | MotionAction::ButtonPress
        | MotionAction::ButtonRelease
        | MotionAction::Other(_) => TouchPhase::Move,
    };

    for frame in &batch.history {
        for p in &frame.pointers {
            if let Some(sample) =
                sanitize_pointer(p, hist_phase, stylus_primary, false, true, frame.time_ms)
            {
                out.push(sample);
            }
        }
    }

    for (idx, p) in batch.current.iter().enumerate() {
        let (phase, canceled) = match batch.action {
            MotionAction::Down | MotionAction::PointerDown => {
                if idx == batch.action_index {
                    (TouchPhase::Down, false)
                } else {
                    (TouchPhase::Move, false)
                }
            }
            MotionAction::Up => {
                if flag_canceled {
                    (TouchPhase::Cancel, true)
                } else {
                    (TouchPhase::Up, false)
                }
            }
            MotionAction::Move => (TouchPhase::Move, false),
            MotionAction::Cancel => (TouchPhase::Cancel, true),
            MotionAction::PointerUp => {
                if idx == batch.action_index {
                    if flag_canceled {
                        (TouchPhase::Cancel, true)
                    } else {
                        (TouchPhase::Up, false)
                    }
                } else {
                    (TouchPhase::Move, false)
                }
            }
            MotionAction::HoverEnter => (TouchPhase::HoverEnter, false),
            MotionAction::HoverMove => (TouchPhase::HoverMove, false),
            MotionAction::HoverExit => (TouchPhase::HoverExit, false),
            MotionAction::Scroll
            | MotionAction::ButtonPress
            | MotionAction::ButtonRelease
            | MotionAction::Other(_) => continue,
        };
        if let Some(sample) =
            sanitize_pointer(p, phase, stylus_primary, canceled, false, batch.time_ms)
        {
            out.push(sample);
        }
    }
}

/// Emits [`RawEvent::Tablet`] and paired pointer/button [`RawEvent`]s for every
/// stylus and eraser sample in arrival order (T230, ADR-T162-1, ADR-T230-1).
pub fn emit_pen_raw_events(samples: &[TouchSample], out: &mut Vec<RawEvent>) {
    for sample in samples {
        if !matches!(sample.tool, ToolType::Stylus | ToolType::Eraser) {
            continue;
        }
        if !sample.x.is_finite() || !sample.y.is_finite() {
            continue;
        }
        let pressure = sanitize_pressure(sample.pressure);
        let button = if sample.tool == ToolType::Eraser || sample.stylus_primary {
            RawButton::Right
        } else {
            RawButton::Left
        };
        match sample.phase {
            TouchPhase::Down => {
                out.push(RawEvent::Tablet {
                    x: sample.x,
                    y: sample.y,
                    pressure,
                });
                out.push(RawEvent::Button {
                    button,
                    x: sample.x,
                    y: sample.y,
                    down: true,
                });
            }
            TouchPhase::Move => {
                out.push(RawEvent::Tablet {
                    x: sample.x,
                    y: sample.y,
                    pressure,
                });
                out.push(RawEvent::PointerMove {
                    x: sample.x,
                    y: sample.y,
                });
            }
            TouchPhase::Up | TouchPhase::Cancel => {
                out.push(RawEvent::Tablet {
                    x: sample.x,
                    y: sample.y,
                    pressure,
                });
                out.push(RawEvent::Button {
                    button,
                    x: sample.x,
                    y: sample.y,
                    down: false,
                });
            }
            TouchPhase::HoverEnter | TouchPhase::HoverMove | TouchPhase::HoverExit => {}
        }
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
        let RawEvent::PointerMove { x, y } = events[0] else {
            panic!("expected PointerMove, got {:?}", events[0]);
        };
        assert!(approx_eq(x, 120.0));
        assert!(approx_eq(y, 240.0));

        let RawEvent::Button { button, x, y, down } = events[1] else {
            panic!("expected Button down, got {:?}", events[1]);
        };
        assert_eq!(button, RawButton::Right);
        assert!(approx_eq(x, 120.0));
        assert!(approx_eq(y, 240.0));
        assert!(down);

        let RawEvent::PointerMove { x, y } = events[2] else {
            panic!("expected drag PointerMove, got {:?}", events[2]);
        };
        assert!(approx_eq(x, 145.5));
        assert!(approx_eq(y, 260.25));

        let RawEvent::Button { button, x, y, down } = events[3] else {
            panic!("expected Button up, got {:?}", events[3]);
        };
        assert_eq!(button, RawButton::Right);
        assert!(approx_eq(x, 145.5));
        assert!(approx_eq(y, 260.25));
        assert!(!down);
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
        let RawEvent::Wheel { dx, dy } = events[0] else {
            panic!("expected Wheel, got {:?}", events[0]);
        };
        assert!(approx_eq(dx, -0.5));
        assert!(approx_eq(dy, 2.0));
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
        assert_eq!(events, Vec::new());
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
        assert_eq!(events, Vec::new());
    }

    fn pointer_sample(id: i32, tool: ToolType, x: f32, y: f32, pressure: f32) -> PointerSample {
        PointerSample {
            pointer_id: id,
            tool,
            x,
            y,
            pressure,
            size: 0.05,
            touch_major: 10.0,
            touch_minor: 10.0,
            tilt: 0.0,
            orientation: 0.0,
        }
    }

    #[test]
    fn input_batch_decodes_stylus_primary_button_and_eraser_tool() {
        // Arrange
        let barrel_batch = MotionBatch {
            action: MotionAction::Down,
            action_index: 0,
            flags: 0,
            button_state: AMOTION_EVENT_BUTTON_STYLUS_PRIMARY,
            time_ms: 10,
            history: Vec::new(),
            current: vec![pointer_sample(7, ToolType::Stylus, 100.0, 200.0, 0.7)],
        };
        let eraser_batch = MotionBatch {
            action: MotionAction::Down,
            action_index: 0,
            flags: 0,
            button_state: 0,
            time_ms: 20,
            history: Vec::new(),
            current: vec![pointer_sample(8, ToolType::from_ndk(4), 150.0, 250.0, 0.5)],
        };
        let mut samples = Vec::new();
        let mut raw = Vec::new();

        // Act
        decode_motion_batch(&barrel_batch, &mut samples);
        decode_motion_batch(&eraser_batch, &mut samples);
        emit_pen_raw_events(&samples, &mut raw);

        // Assert
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].tool, ToolType::Stylus);
        assert_eq!(samples[0].phase, TouchPhase::Down);
        assert!(samples[0].stylus_primary);
        assert!(!samples[0].canceled);
        assert!(approx_eq(samples[0].pressure, 0.7));

        assert_eq!(samples[1].tool, ToolType::Eraser);
        assert_eq!(samples[1].phase, TouchPhase::Down);
        assert!(!samples[1].stylus_primary);
        assert!(approx_eq(samples[1].pressure, 0.5));

        assert_eq!(raw.len(), 4);
        assert!(matches!(
            raw[0],
            RawEvent::Tablet { x, y, pressure }
                if approx_eq(x, 100.0) && approx_eq(y, 200.0) && approx_eq(pressure, 0.7)
        ));
        assert!(matches!(
            raw[1],
            RawEvent::Button {
                button: RawButton::Right,
                down: true,
                ..
            }
        ));
        assert!(matches!(
            raw[2],
            RawEvent::Tablet { x, y, pressure }
                if approx_eq(x, 150.0) && approx_eq(y, 250.0) && approx_eq(pressure, 0.5)
        ));
        assert!(matches!(
            raw[3],
            RawEvent::Button {
                button: RawButton::Right,
                down: true,
                ..
            }
        ));
    }

    #[test]
    fn input_batch_maps_action_cancel_and_flag_canceled_and_palm_tool() {
        // Arrange
        assert_eq!(ToolType::from_ndk(5), ToolType::Palm);
        assert_eq!(MotionAction::from_ndk(5), MotionAction::PointerDown);
        assert_eq!(MotionAction::from_ndk(6), MotionAction::PointerUp);
        assert_eq!(MotionAction::from_ndk(9), MotionAction::HoverEnter);
        assert_eq!(MotionAction::from_ndk(10), MotionAction::HoverExit);

        let action_cancel = MotionBatch {
            action: MotionAction::Cancel,
            action_index: 0,
            flags: 0,
            button_state: 0,
            time_ms: 50,
            history: Vec::new(),
            current: vec![
                pointer_sample(0, ToolType::Finger, 10.0, 20.0, 1.0),
                pointer_sample(1, ToolType::Finger, 30.0, 40.0, 1.0),
            ],
        };
        let flag_cancel = MotionBatch {
            action: MotionAction::PointerUp,
            action_index: 1,
            flags: AMOTION_EVENT_FLAG_CANCELED,
            button_state: 0,
            time_ms: 60,
            history: Vec::new(),
            current: vec![
                pointer_sample(0, ToolType::Finger, 10.0, 20.0, 1.0),
                pointer_sample(1, ToolType::Palm, 80.0, 90.0, 1.0),
            ],
        };
        let mut cancel_out = Vec::new();
        let mut flag_out = Vec::new();

        // Act
        decode_motion_batch(&action_cancel, &mut cancel_out);
        decode_motion_batch(&flag_cancel, &mut flag_out);

        // Assert
        assert_eq!(cancel_out.len(), 2);
        assert!(
            cancel_out
                .iter()
                .all(|s| s.phase == TouchPhase::Cancel && s.canceled)
        );
        assert_eq!(flag_out.len(), 2);
        assert_eq!(flag_out[0].phase, TouchPhase::Move);
        assert!(!flag_out[0].canceled);
        assert_eq!(flag_out[1].phase, TouchPhase::Cancel);
        assert!(flag_out[1].canceled);
        assert_eq!(flag_out[1].tool, ToolType::Palm);
    }

    #[test]
    fn input_batch_unpacks_historical_samples_with_pressure_tilt_and_orientation() {
        // Arrange
        let mut h0 = pointer_sample(1, ToolType::Stylus, 10.0, 20.0, 0.2);
        h0.tilt = 0.3;
        h0.orientation = 0.5;
        let mut h1 = pointer_sample(1, ToolType::Stylus, 15.0, 25.0, 0.5);
        h1.tilt = 0.35;
        h1.orientation = 0.6;
        let mut cur = pointer_sample(1, ToolType::Stylus, 20.0, 30.0, 0.8);
        cur.tilt = 0.4;
        cur.orientation = 0.7;

        let batch = MotionBatch {
            action: MotionAction::Move,
            action_index: 0,
            flags: 0,
            button_state: 0,
            time_ms: 116,
            history: vec![
                HistoricalFrame {
                    time_ms: 100,
                    pointers: vec![h0],
                },
                HistoricalFrame {
                    time_ms: 108,
                    pointers: vec![h1],
                },
            ],
            current: vec![cur],
        };
        let mut samples = Vec::new();
        let mut raw = Vec::new();

        // Act
        decode_motion_batch(&batch, &mut samples);
        emit_pen_raw_events(&samples, &mut raw);

        // Assert
        assert_eq!(samples.len(), 3);
        assert_eq!(
            samples.iter().map(|s| s.time_ms).collect::<Vec<_>>(),
            vec![100, 108, 116]
        );
        assert!(samples[0].historical);
        assert!(samples[1].historical);
        assert!(!samples[2].historical);
        assert!(approx_eq(samples[0].pressure, 0.2));
        assert!(approx_eq(samples[0].tilt, 0.3));
        assert!(approx_eq(samples[0].orientation, 0.5));
        assert!(approx_eq(samples[1].pressure, 0.5));
        assert!(approx_eq(samples[1].tilt, 0.35));
        assert!(approx_eq(samples[1].orientation, 0.6));
        assert!(approx_eq(samples[2].pressure, 0.8));
        assert!(approx_eq(samples[2].tilt, 0.4));
        assert!(approx_eq(samples[2].orientation, 0.7));

        assert_eq!(raw.len(), 6);
        assert!(matches!(raw[0], RawEvent::Tablet { x, .. } if approx_eq(x, 10.0)));
        assert!(matches!(raw[1], RawEvent::PointerMove { x, .. } if approx_eq(x, 10.0)));
        assert!(matches!(raw[2], RawEvent::Tablet { x, .. } if approx_eq(x, 15.0)));
        assert!(matches!(raw[3], RawEvent::PointerMove { x, .. } if approx_eq(x, 15.0)));
        assert!(matches!(raw[4], RawEvent::Tablet { x, .. } if approx_eq(x, 20.0)));
        assert!(matches!(raw[5], RawEvent::PointerMove { x, .. } if approx_eq(x, 20.0)));
    }

    #[test]
    fn input_batch_sanitizes_non_finite_coords_and_axes() {
        // Arrange
        let nan_x = pointer_sample(0, ToolType::Stylus, f32::NAN, 10.0, 0.5);
        let inf_y = pointer_sample(1, ToolType::Stylus, 10.0, f32::INFINITY, 0.5);
        let dirty = PointerSample {
            pointer_id: 2,
            tool: ToolType::Stylus,
            x: 30.0,
            y: 40.0,
            pressure: 1.8,
            size: f32::NAN,
            touch_major: -5.0,
            touch_minor: f32::NEG_INFINITY,
            tilt: 5.0,
            orientation: f32::NAN,
        };
        let nan_pressure = PointerSample {
            pointer_id: 3,
            tool: ToolType::Stylus,
            x: 50.0,
            y: 60.0,
            pressure: f32::NAN,
            size: -0.2,
            touch_major: f32::INFINITY,
            touch_minor: -1.0,
            tilt: -0.5,
            orientation: f32::INFINITY,
        };
        let batch = MotionBatch {
            action: MotionAction::Move,
            action_index: 0,
            flags: 0,
            button_state: 0,
            time_ms: 200,
            history: Vec::new(),
            current: vec![nan_x, inf_y, dirty, nan_pressure],
        };
        let mut samples = Vec::new();

        // Act
        decode_motion_batch(&batch, &mut samples);

        // Assert
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].pointer_id, 2);
        assert!(approx_eq(samples[0].pressure, 1.0));
        assert!(approx_eq(samples[0].size, 0.0));
        assert!(approx_eq(samples[0].touch_major, 0.0));
        assert!(approx_eq(samples[0].touch_minor, 0.0));
        assert!(approx_eq(samples[0].tilt, std::f32::consts::FRAC_PI_2));
        assert!(approx_eq(samples[0].orientation, 0.0));

        assert_eq!(samples[1].pointer_id, 3);
        assert!(approx_eq(samples[1].pressure, 0.0));
        assert!(approx_eq(samples[1].size, 0.0));
        assert!(approx_eq(samples[1].touch_major, 0.0));
        assert!(approx_eq(samples[1].touch_minor, 0.0));
        assert!(approx_eq(samples[1].tilt, 0.0));
        assert!(approx_eq(samples[1].orientation, 0.0));
    }
}
