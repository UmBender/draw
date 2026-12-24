//! The size and the circle of the eraser (T267, ADR-T267-1).
//!
//! The core has no clock, so the shell measures once per turn how fast the
//! eraser moves and sets its radius. [`ring`] is the circle to draw: what is
//! inside it is what the next events erase.

use std::time::Instant;

use crate::core::editor::Editor;
use crate::core::geom::Vec2;
use crate::core::tools::eraser::{ERASER_TOLERANCE_PX, EraserArea, next_radius};
use crate::shell::toolbar;

/// Where the eraser was in the last turn of the drag in progress.
#[derive(Debug, Clone, Copy, Default)]
pub struct EraserPace {
    last: Option<(Vec2, Instant)>,
}

impl EraserPace {
    /// Sets the radius from the motion since the last turn; to be called once
    /// per turn, after its events. Returns whether the next turn must come
    /// without an event: only while the eraser is larger than at rest.
    pub fn step(&mut self, editor: &mut Editor, now: Instant) -> bool {
        let Some(area) = editor.eraser_area().filter(|area| area.erasing) else {
            self.last = None;
            return false;
        };
        let mut radius = area.radius;
        if let Some((from, at)) = self.last.replace((area.center, now)) {
            let dt = now.saturating_duration_since(at).as_secs_f32();
            radius = next_radius(radius, from.distance(area.center), dt);
            if !editor.set_eraser_radius(radius) {
                radius = area.radius;
            }
        }
        radius > ERASER_TOLERANCE_PX
    }
}

/// The circle to draw, if any: always while erasing. Before a press only with
/// a `mouse`, which is still there when no button is held, and not over the
/// desktop toolbar or under a menu.
#[must_use]
pub fn ring(editor: &Editor, mouse: bool) -> Option<EraserArea> {
    let area = editor.eraser_area()?;
    let covered = editor.sheet().is_some()
        || editor.palette().is_some()
        || (editor.toolbar_visible() && toolbar::panel(editor.viewport()).contains(area.center));
    (area.erasing || (mouse && !covered)).then_some(area)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::core::command::{Command, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::input::{InputEvent, Modifiers, PointerButton};
    use crate::core::tools::eraser::ERASER_TOLERANCE_PX;

    const TURN: Duration = Duration::from_millis(16);
    const NONE: Modifiers = Modifiers::NONE;

    fn eraser() -> Editor {
        let mut ed = Editor::new();
        ed.handle(InputEvent::Resize {
            size: Vec2::new(1280.0, 800.0),
        });
        ed.apply(Command::SetTool(Tool::Eraser));
        ed
    }

    fn down(ed: &mut Editor, x: f32) {
        ed.handle(InputEvent::PointerDown {
            pos: Vec2::new(x, 300.0),
            button: PointerButton::Left,
            mods: NONE,
        });
    }

    fn move_to(ed: &mut Editor, x: f32, y: f32) {
        ed.handle(InputEvent::PointerMove {
            pos: Vec2::new(x, y),
            mods: NONE,
        });
    }

    fn up(ed: &mut Editor, x: f32) {
        ed.handle(InputEvent::PointerUp {
            pos: Vec2::new(x, 300.0),
            button: PointerButton::Left,
            mods: NONE,
        });
    }

    fn radius(ed: &Editor) -> f32 {
        ed.eraser_area().map_or(0.0, |area| area.radius)
    }

    /// Presses and wipes 40 px a turn for ten turns; the time at the end.
    fn wipe(pace: &mut EraserPace, ed: &mut Editor, start: Instant) -> Instant {
        let mut now = start;
        down(ed, 100.0);
        pace.step(ed, now);
        for i in 1..=10u8 {
            now += TURN;
            move_to(ed, 100.0 + 40.0 * f32::from(i), 300.0);
            assert!(pace.step(ed, now), "a wide eraser needs the next turn");
        }
        now
    }

    #[test]
    fn fast_drag_grows_and_rest_shrinks() {
        // Arrange
        let (mut ed, mut pace) = (eraser(), EraserPace::default());

        // Act
        let mut now = wipe(&mut pace, &mut ed, Instant::now());
        let wide = radius(&ed);
        let mut turns = 0;
        loop {
            now += TURN;
            turns += 1;
            if !pace.step(&mut ed, now) || turns > 200 {
                break;
            }
        }

        // Assert: it is small again within about two seconds, then sleeps.
        assert!(wide > 25.0, "{wide}");
        assert!(turns < 125, "{turns}");
        assert!(approx_eq(radius(&ed), ERASER_TOLERANCE_PX, 1e-4));
    }

    #[test]
    fn idle_eraser_asks_for_no_turns() {
        // Arrange
        let (mut ed, mut pace) = (eraser(), EraserPace::default());
        let now = Instant::now();

        // Act: waiting, moving without a press, pressed at rest, released.
        let waiting = pace.step(&mut ed, now);
        move_to(&mut ed, 900.0, 300.0);
        let hovering = pace.step(&mut ed, now + TURN);
        down(&mut ed, 900.0);
        let pressed = pace.step(&mut ed, now + 2 * TURN);
        let held = pace.step(&mut ed, now + 3 * TURN);
        up(&mut ed, 900.0);
        let released = pace.step(&mut ed, now + 4 * TURN);

        // Assert
        assert_eq!([waiting, hovering, pressed, held, released], [false; 5]);
    }

    #[test]
    fn a_new_press_does_not_count_the_way_to_it() {
        // Arrange: a drag that ended at the left.
        let (mut ed, mut pace) = (eraser(), EraserPace::default());
        let now = wipe(&mut pace, &mut ed, Instant::now());
        up(&mut ed, 500.0);
        pace.step(&mut ed, now + TURN);

        // Act: a press far away in the next turn.
        down(&mut ed, 1200.0);
        let more = pace.step(&mut ed, now + 2 * TURN);

        // Assert
        assert!(!more);
        assert!(approx_eq(radius(&ed), ERASER_TOLERANCE_PX, 1e-4));
    }

    #[test]
    fn ring_has_the_radius_that_erases() {
        for mouse in [true, false] {
            let (mut ed, mut pace) = (eraser(), EraserPace::default());

            wipe(&mut pace, &mut ed, Instant::now());

            let shown = ring(&ed, mouse);
            assert!(shown.is_some_and(|area| area.erasing), "mouse {mouse}");
            assert_eq!(shown, ed.eraser_area());
        }
    }

    #[test]
    fn ring_waits_for_the_mouse_on_the_canvas() {
        // Arrange
        let mut ed = eraser();

        // Act
        move_to(&mut ed, 600.0, 300.0);
        let canvas = ring(&ed, true);
        move_to(&mut ed, 5.0, 300.0);
        let toolbar = ring(&ed, true);
        move_to(&mut ed, 600.0, 300.0);
        ed.handle(InputEvent::Char {
            ch: '?',
            mods: NONE,
        });
        let sheet = ring(&ed, true);

        // Assert
        assert_eq!(
            canvas.map(|area| area.center),
            Some(Vec2::new(600.0, 300.0))
        );
        assert_eq!(toolbar, None);
        assert!(ed.sheet().is_some());
        assert_eq!(sheet, None);
    }

    #[test]
    fn ring_goes_when_a_touch_ends() {
        // Arrange
        let mut ed = eraser();
        down(&mut ed, 600.0);
        assert!(ring(&ed, false).is_some());

        // Act
        up(&mut ed, 600.0);

        // Assert
        assert_eq!(ring(&ed, false), None);
    }
}
