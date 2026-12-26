//! Counts the left presses that follow each other in one place, so that a
//! double click selects a word and a triple click a line (T281, ADR-T281-1).

use crate::core::geom::Vec2;
use crate::core::input::{InputEvent, PointerButton};

/// The longest time from one press of a row to the next, in milliseconds.
pub const ROW_MAX_MS: u64 = 400;

/// How far, in screen pixels, a mouse may be from the last press and still be
/// at the same place.
pub const ROW_SLOP_PX: f32 = 8.0;

/// The left presses that follow each other in one place.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClickRow {
    /// The last left press of the open row.
    last: Option<Press>,
}

/// One press of a row.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    /// Screen position.
    pos: Vec2,
    /// When it came, on the caller's clock.
    at_ms: u64,
    /// Which one of its row it is, 1 to 3.
    count: u8,
}

impl ClickRow {
    /// The count of a left press, 1 to 3; `None` for every other event.
    ///
    /// `at_ms` is when the event came and `slop` how far apart two presses of
    /// a row may be. A move further than that, a press of another button, a
    /// key or a scroll ends the row.
    pub fn observe(&mut self, event: &InputEvent, at_ms: u64, slop: f32) -> Option<u8> {
        match *event {
            InputEvent::PointerDown {
                pos,
                button: PointerButton::Left,
                ..
            } => {
                let count = self
                    .last
                    .filter(|last| {
                        at_ms.saturating_sub(last.at_ms) <= ROW_MAX_MS
                            && last.pos.distance(pos) <= slop
                    })
                    .map_or(1, |last| last.count % 3 + 1);
                // A bad position starts no row.
                self.last = pos.is_finite().then_some(Press { pos, at_ms, count });
                Some(count)
            }
            InputEvent::PointerMove { pos, .. } => {
                self.last = self.last.filter(|last| last.pos.distance(pos) <= slop);
                None
            }
            InputEvent::PointerDown { .. }
            | InputEvent::KeyDown { .. }
            | InputEvent::Scroll { .. } => {
                self.last = None;
                None
            }
            InputEvent::PointerUp { .. }
            | InputEvent::KeyUp { .. }
            | InputEvent::Char { .. }
            | InputEvent::Pressure { .. }
            | InputEvent::Paste(_)
            | InputEvent::PasteGrid(_)
            | InputEvent::Resize { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ClickRow, ROW_MAX_MS, ROW_SLOP_PX};
    use crate::core::geom::Vec2;
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};

    const NONE: Modifiers = Modifiers::NONE;

    fn down(button: PointerButton, x: f32) -> InputEvent {
        InputEvent::PointerDown {
            pos: Vec2::new(x, 20.0),
            button,
            mods: NONE,
        }
    }

    fn moved(x: f32) -> InputEvent {
        InputEvent::PointerMove {
            pos: Vec2::new(x, 20.0),
            mods: NONE,
        }
    }

    /// The count of a left press at `x`.
    fn press(row: &mut ClickRow, x: f32, at_ms: u64) -> Option<u8> {
        row.observe(&down(PointerButton::Left, x), at_ms, ROW_SLOP_PX)
    }

    #[test]
    fn presses_in_a_row_count_to_three_and_start_again() {
        let mut row = ClickRow::default();

        for (at_ms, want) in [(0, 1), (200, 2), (400, 3), (600, 1), (800, 2), (1_000, 3)] {
            assert_eq!(press(&mut row, 50.0, at_ms), Some(want), "at {at_ms} ms");
        }
    }

    #[test]
    fn limits_of_time_and_distance_are_inclusive() {
        // From one press to the next, not from the first one.
        let mut row = ClickRow::default();
        assert_eq!(press(&mut row, 50.0, 1_000), Some(1));
        assert_eq!(press(&mut row, 58.0, 1_000 + ROW_MAX_MS), Some(2));
        assert_eq!(press(&mut row, 66.0, 1_000 + 2 * ROW_MAX_MS), Some(3));

        let mut late = ClickRow::default();
        assert_eq!(press(&mut late, 50.0, 1_000), Some(1));
        assert_eq!(press(&mut late, 50.0, 1_001 + ROW_MAX_MS), Some(1));
        assert_eq!(press(&mut late, 50.0, 1_100 + ROW_MAX_MS), Some(2));

        let mut far = ClickRow::default();
        assert_eq!(press(&mut far, 50.0, 1_000), Some(1));
        assert_eq!(press(&mut far, 58.5, 1_100), Some(1));
        assert_eq!(press(&mut far, 58.5, 1_200), Some(2));

        // The caller gives the distance; a clock that goes back counts as 0 ms.
        let mut touch = ClickRow::default();
        let event = |x| down(PointerButton::Left, x);
        assert_eq!(touch.observe(&event(50.0), 1_000, 12.0), Some(1));
        assert_eq!(touch.observe(&event(62.0), 900, 12.0), Some(2));
    }

    #[test]
    fn leaving_the_place_ends_the_row() {
        // A hand that trembles does not leave it.
        let mut row = ClickRow::default();
        press(&mut row, 50.0, 0);
        assert_eq!(row.observe(&moved(58.0), 50, ROW_SLOP_PX), None);
        assert_eq!(press(&mut row, 50.0, 100), Some(2));

        // Away and back.
        assert_eq!(row.observe(&moved(59.0), 150, ROW_SLOP_PX), None);
        row.observe(&moved(50.0), 160, ROW_SLOP_PX);
        assert_eq!(press(&mut row, 50.0, 200), Some(1));
    }

    #[test]
    fn other_button_key_and_scroll_end_the_row() {
        for event in [
            down(PointerButton::Right, 50.0),
            down(PointerButton::Middle, 50.0),
            InputEvent::KeyDown {
                key: Key::ArrowLeft,
                mods: NONE,
            },
            InputEvent::Scroll {
                pos: Vec2::new(50.0, 20.0),
                delta: 1.0,
            },
        ] {
            let mut row = ClickRow::default();
            press(&mut row, 50.0, 0);

            assert_eq!(row.observe(&event, 50, ROW_SLOP_PX), None, "{event:?}");

            assert_eq!(press(&mut row, 50.0, 100), Some(1), "{event:?}");
        }
    }

    #[test]
    fn events_that_are_no_press_give_no_count() {
        // None of these ends the row either.
        let mut row = ClickRow::default();
        press(&mut row, 50.0, 0);
        for event in [
            moved(51.0),
            InputEvent::PointerUp {
                pos: Vec2::new(50.0, 20.0),
                button: PointerButton::Left,
                mods: NONE,
            },
            InputEvent::KeyUp {
                key: Key::ArrowLeft,
                mods: NONE,
            },
            InputEvent::Pressure {
                pressure: Some(0.5),
            },
            InputEvent::Resize {
                size: Vec2::new(800.0, 600.0),
            },
        ] {
            assert_eq!(row.observe(&event, 50, ROW_SLOP_PX), None, "{event:?}");
        }

        assert_eq!(press(&mut row, 50.0, 100), Some(2));
    }

    #[test]
    fn press_at_a_bad_position_is_a_first_click() {
        for bad in [f32::NAN, f32::INFINITY] {
            let mut row = ClickRow::default();
            press(&mut row, 50.0, 0);

            assert_eq!(press(&mut row, bad, 100), Some(1), "{bad}");
            assert_eq!(press(&mut row, bad, 150), Some(1), "{bad}");
            assert_eq!(press(&mut row, 50.0, 200), Some(1), "{bad}");
        }
    }
}
