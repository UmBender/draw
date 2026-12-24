//! Holding the mouse or the pen still at the end of a stroke turns it into a
//! line, a rectangle or an ellipse (T275, ADR-T275-1).
//!
//! The Android router has its own copy of the rule for its touches
//! (`touch.rs`); both share the limits.

use std::time::{Duration, Instant};

use crate::core::command::Tool;
use crate::core::geom::Vec2;
use crate::core::input::{InputEvent, PointerButton};
use crate::shell::touch::{
    DEFAULT_HOLD_DWELL_MS, DEFAULT_HOLD_MIN_TRAVEL_DP, DEFAULT_HOLD_RADIUS_DP,
};

/// How long the pointer rests before the stroke is looked at.
pub const DWELL: Duration = Duration::from_millis(DEFAULT_HOLD_DWELL_MS);

/// A pen stroke with the button down.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    last: Vec2,
    /// How far the pointer has gone since the press.
    travel: f32,
    /// Where the rest started, and when.
    anchor: Vec2,
    since: Instant,
    /// Whether this rest was already looked at.
    checked: bool,
}

/// Follows a stroke and tells when the pointer rests at its end.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HoldSnap {
    press: Option<Press>,
}

impl HoldSnap {
    /// Follows `event`, which arrived at `now` while `tool` was in use.
    pub fn observe(&mut self, event: &InputEvent, tool: Tool, now: Instant) {
        match *event {
            InputEvent::PointerDown {
                pos,
                button: PointerButton::Left,
                ..
            } => {
                self.press = (tool == Tool::Pen && pos.is_finite()).then_some(Press {
                    last: pos,
                    travel: 0.0,
                    anchor: pos,
                    since: now,
                    checked: false,
                });
            }
            InputEvent::PointerMove { pos, .. } => {
                let Some(press) = self.press.as_mut().filter(|_| pos.is_finite()) else {
                    return;
                };
                press.travel += (pos - press.last).length();
                press.last = pos;
                if (pos - press.anchor).length() > DEFAULT_HOLD_RADIUS_DP {
                    press.anchor = pos;
                    press.since = now;
                    press.checked = false;
                }
            }
            // Another button or a lost stroke ends it too.
            InputEvent::PointerDown { .. } | InputEvent::PointerUp { .. } => self.press = None,
            InputEvent::Scroll { .. }
            | InputEvent::KeyDown { .. }
            | InputEvent::KeyUp { .. }
            | InputEvent::Char { .. }
            | InputEvent::Pressure { .. }
            | InputEvent::Paste(_)
            | InputEvent::PasteGrid(_)
            | InputEvent::Resize { .. } => {}
        }
    }

    /// How soon after `now` the rest has to be looked at; `None` for never.
    #[must_use]
    pub fn wake_in(&self, now: Instant) -> Option<Duration> {
        let press = self.press.as_ref()?;
        let armed = !press.checked && press.travel >= DEFAULT_HOLD_MIN_TRAVEL_DP;
        armed.then(|| DWELL.saturating_sub(now.saturating_duration_since(press.since)))
    }

    /// Where the pointer rests, once for a rest that lasted [`DWELL`] on a
    /// stroke that `is_shape`. The stroke is then done: the rest of the press
    /// is nothing to follow.
    pub fn take_due(&mut self, now: Instant, is_shape: impl FnOnce() -> bool) -> Option<Vec2> {
        if self.wake_in(now) != Some(Duration::ZERO) {
            return None;
        }
        let press = self.press.as_mut()?;
        press.checked = true;
        if !is_shape() {
            return None;
        }
        self.press.take().map(|press| press.last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::input::Modifiers;

    const NONE: Modifiers = Modifiers::NONE;

    fn down(x: f32) -> InputEvent {
        InputEvent::PointerDown {
            pos: Vec2::new(x, 0.0),
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn moved(x: f32) -> InputEvent {
        InputEvent::PointerMove {
            pos: Vec2::new(x, 0.0),
            mods: NONE,
        }
    }

    fn up(x: f32) -> InputEvent {
        InputEvent::PointerUp {
            pos: Vec2::new(x, 0.0),
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    /// A stroke to x = 100 that rests there from 10 ms after `start`.
    fn stroke(tool: Tool, start: Instant) -> HoldSnap {
        let mut hold = HoldSnap::default();
        hold.observe(&down(0.0), tool, start);
        hold.observe(&moved(100.0), tool, start + ms(10));
        hold
    }

    #[test]
    fn rest_at_the_end_is_due_once() {
        // Arrange
        let start = Instant::now();
        let mut hold = stroke(Tool::Pen, start);

        // Act, Assert: a hand that trembles still rests.
        hold.observe(&moved(104.0), Tool::Pen, start + ms(200));
        assert_eq!(hold.wake_in(start + ms(110)), Some(ms(250)));
        assert_eq!(hold.take_due(start + ms(359), || true), None);
        let due = hold.take_due(start + ms(360), || true);
        assert_eq!(due, Some(Vec2::new(104.0, 0.0)));

        // Assert: the rest of the press does nothing.
        hold.observe(&moved(300.0), Tool::Pen, start + ms(400));
        assert_eq!(hold.wake_in(start + ms(900)), None);
        assert_eq!(hold.take_due(start + ms(900), || true), None);
    }

    #[test]
    fn a_stroke_that_is_no_shape_is_looked_at_once_per_rest() {
        // Arrange
        let start = Instant::now();
        let mut hold = stroke(Tool::Pen, start);

        // Act, Assert: the loop may sleep again after it.
        assert_eq!(hold.take_due(start + ms(400), || false), None);
        assert_eq!(hold.wake_in(start + ms(400)), None);

        // Act, Assert: a new rest is looked at again.
        hold.observe(&moved(200.0), Tool::Pen, start + ms(500));
        assert_eq!(hold.wake_in(start + ms(500)), Some(DWELL));
        assert!(hold.take_due(start + ms(850), || true).is_some());
    }

    #[test]
    fn nothing_is_due_for_a_tap_a_lift_or_another_tool() {
        let start = Instant::now();
        let later = start + ms(5_000);

        // A press that goes nowhere: a dot stays a dot.
        let mut tap = HoldSnap::default();
        tap.observe(&down(0.0), Tool::Pen, start);
        tap.observe(&moved(5.0), Tool::Pen, start + ms(10));
        assert_eq!(tap.wake_in(later), None);

        let mut lifted = stroke(Tool::Pen, start);
        lifted.observe(&up(100.0), Tool::Pen, start + ms(100));
        assert_eq!(lifted.take_due(later, || true), None);

        for tool in [Tool::Select, Tool::Eraser, Tool::Rect] {
            assert_eq!(
                stroke(tool, start).take_due(later, || true),
                None,
                "{tool:?}"
            );
        }

        // A position that is no number changes nothing.
        let mut hold = stroke(Tool::Pen, start);
        let before = hold;
        hold.observe(&moved(f32::NAN), Tool::Pen, start + ms(50));
        assert_eq!(hold, before);
        hold.observe(&down(f32::INFINITY), Tool::Pen, start + ms(60));
        assert_eq!(hold.wake_in(later), None);
    }
}
