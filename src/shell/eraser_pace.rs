//! The size and the circle of the eraser (T267, ADR-T267-1).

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
