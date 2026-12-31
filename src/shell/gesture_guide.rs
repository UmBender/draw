//! The gesture guide of the tablet interface: what the pen and the fingers do
//! (T266).

use draw_core::machine::Effect;
use draw_gfx::gpu::Gpu;
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::InputEvent;
use crate::shell::app::TabletShell;
use crate::shell::render_ctx::RenderCtx;

/// What the rows depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuideFacts {
    /// One finger works with the tool in use instead of moving the page.
    pub finger_acts: bool,
    /// The device has a Back key or gesture.
    pub back: bool,
}

impl GuideFacts {
    /// The facts of the present settings, on this device.
    #[must_use]
    pub fn of(editor: &Editor, shell: &TabletShell) -> Self {
        todo!()
    }
}

/// One gesture and what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuideRow {
    /// The gesture.
    pub title: &'static str,
    /// What it does.
    pub text: &'static str,
}

/// The rows of the guide, in order; *Back* only with `facts.back`.
#[must_use]
pub fn rows(facts: GuideFacts) -> Vec<GuideRow> {
    todo!()
}

/// The open guide. `Default` is at the top with no finger down.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GestureGuide {
    /// How far the rows are scrolled, in dp.
    pub scroll: f32,
    /// The finger that is down on the rows.
    press: Option<Press>,
}

/// A finger down on the rows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    /// Where it landed.
    origin: Vec2,
    /// The scroll at that moment.
    scroll: f32,
    /// Whether it has travelled far enough to scroll.
    dragging: bool,
}

/// Where the parts of the panel are, in dp.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideLayout {
    /// The panel.
    pub frame: Aabb,
    /// The title.
    pub title: Aabb,
    /// Where the rows show.
    pub clip: Aabb,
    /// The rows that meet `clip`, already scrolled; their rectangles are not
    /// cut.
    pub rows: Vec<(GuideRow, Aabb)>,
    /// The farthest the rows scroll.
    pub max_scroll: f32,
    /// The *Done* button.
    pub done: Aabb,
}

/// The panel centred in the safe area of `viewport`, scrolled by `scroll`.
#[must_use]
pub fn layout(viewport: Vec2, insets: SafeInsets, facts: GuideFacts, scroll: f32) -> GuideLayout {
    todo!()
}

/// Commits an open text, closes the popover and opens the guide.
pub fn open(editor: &mut Editor, shell: &mut TabletShell, effects: &mut Vec<Effect>) -> bool {
    todo!()
}

/// Gives `event` to the open guide. Returns whether the view needs a redraw.
pub fn handle(editor: &Editor, shell: &mut TabletShell, event: &InputEvent) -> bool {
    todo!()
}

/// Draws the guide.
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, layout: &GuideLayout) {
    todo!()
}

#[cfg(test)]
mod tests {
    use draw_sys::android::lifecycle::SafeInsets;

    use super::{GestureGuide, GuideFacts, GuideLayout, GuideRow, handle, layout, open, rows};
    use crate::core::command::{Command, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::shell::app::TabletShell;
    use crate::shell::drawing_menu::{self, DrawingMenuAction};
    use crate::shell::tablet_ui::{ActivePopover, safe_rect};
    use crate::shell::ui_text;

    const NONE: Modifiers = Modifiers::NONE;
    /// Two columns, nothing to scroll.
    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    /// One column of ten rows, 560 high, in 256: 304 to scroll.
    const SHORT: Vec2 = Vec2::new(640.0, 400.0);
    const SHORT_MAX: f32 = 304.0;
    const MOVES: &str = "Moves the page";
    const DRAWS: &str = "Draws with the tool in use";

    fn facts(finger_acts: bool, back: bool) -> GuideFacts {
        GuideFacts { finger_acts, back }
    }

    fn rig(viewport: Vec2) -> (Editor, TabletShell) {
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: viewport });
        (editor, TabletShell::new(true))
    }

    /// The guide open over an empty canvas, and where its parts are.
    fn open_rig(viewport: Vec2) -> (Editor, TabletShell, GuideLayout) {
        let (mut editor, mut shell) = rig(viewport);
        assert!(open(&mut editor, &mut shell, &mut Vec::new()));
        assert_eq!(shell.gesture_guide, Some(GestureGuide::default()));
        let guide = layout(viewport, shell.insets, GuideFacts::of(&editor, &shell), 0.0);
        (editor, shell, guide)
    }

    fn scroll_of(shell: &TabletShell) -> f32 {
        let Some(guide) = shell.gesture_guide else {
            panic!("the guide is closed");
        };
        guide.scroll
    }

    fn press(pos: Vec2, button: PointerButton) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button,
            mods: NONE,
        }
    }

    fn move_to(pos: Vec2) -> InputEvent {
        InputEvent::PointerMove { pos, mods: NONE }
    }

    fn lift(pos: Vec2) -> InputEvent {
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn key(key: Key) -> InputEvent {
        InputEvent::KeyDown { key, mods: NONE }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.1
    }

    fn inside(outer: Aabb, inner: Aabb) -> bool {
        inner.min.x >= outer.min.x - 0.1
            && inner.min.y >= outer.min.y - 0.1
            && inner.max.x <= outer.max.x + 0.1
            && inner.max.y <= outer.max.y + 0.1
    }

    /// Whether the two share more than an edge.
    fn overlap(a: Aabb, b: Aabb) -> bool {
        a.min.x + 0.1 < b.max.x
            && b.min.x + 0.1 < a.max.x
            && a.min.y + 0.1 < b.max.y
            && b.min.y + 0.1 < a.max.y
    }

    // ---- AC-1 screen ---------------------------------------------------------

    #[test]
    fn guide_lists_every_gesture() {
        for (finger_acts, finger) in [(false, MOVES), (true, DRAWS)] {
            // Arrange
            let expected = [
                ("Pen", DRAWS),
                (
                    "Pen, held still at the end",
                    "With the pen tool, makes a clean shape",
                ),
                (
                    "Pen, scribbled back and forth",
                    "With the pen tool, erases what it covers",
                ),
                ("Pen button or eraser end", "Erases"),
                ("One finger", finger),
                ("Two fingers", "Move and zoom the page"),
                ("Two-finger tap", "Undo"),
                ("Three-finger tap", "Redo"),
                (
                    "Finger, held on the canvas",
                    "Opens a menu: paste, select all, image",
                ),
                (
                    "Tap the tool in use",
                    "Options of the pen, eraser and shapes",
                ),
                ("Back", "Closes what is open"),
            ]
            .map(|(title, text)| GuideRow { title, text });

            // Act, Assert: *Back* is the last one, and only where it exists.
            assert_eq!(rows(facts(finger_acts, true)), expected);
            assert_eq!(rows(facts(finger_acts, false)), expected[..10]);
        }
    }

    #[test]
    fn guide_opens_only_from_its_row() {
        // Assert: closed in a new shell, with and without the interface.
        for enabled in [false, true] {
            assert_eq!(TabletShell::new(enabled).gesture_guide, None);
        }

        for action in DrawingMenuAction::ALL {
            // Arrange: an open text, and the menu.
            let (mut editor, mut shell) = rig(VIEW);
            let at = Vec2::new(600.0, 400.0);
            editor.apply(Command::SetTool(Tool::Text));
            editor.handle(press(at, PointerButton::Left));
            editor.handle(lift(at));
            editor.handle(InputEvent::Char {
                ch: 'a',
                mods: NONE,
            });
            assert!(editor.text_edit().is_some());
            shell.ui.popover = ActivePopover::Drawing;

            // Act
            let _ = drawing_menu::choose(action, &mut editor, &mut shell, &mut Vec::new());

            // Assert
            if action == DrawingMenuAction::Gestures {
                assert_eq!(shell.gesture_guide, Some(GestureGuide::default()));
                assert_eq!(shell.ui.popover, ActivePopover::None);
                assert!(editor.text_edit().is_none());
                assert_eq!(editor.document().len(), 1);
                assert!(!shell.settings_open && editor.palette().is_none());
            } else {
                assert_eq!(shell.gesture_guide, None, "{action:?}");
            }
        }
    }

    #[test]
    fn guide_fits_every_window() {
        let bars = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 12.0,
            right: 20.0,
        };
        // 664 is the narrowest safe area with two columns.
        for (width, height, wide) in [
            (1280.0, 800.0, true),
            (800.0, 1280.0, true),
            (664.0, 900.0, true),
            (663.0, 900.0, false),
            (540.0, 900.0, false),
            (640.0, 400.0, false),
            (360.0, 640.0, false),
            (900.0, 360.0, true),
        ] {
            for (insets, back) in [(SafeInsets::default(), false), (bars, true)] {
                for finger_acts in [false, true] {
                    // Arrange: a viewport whose safe area is the given one.
                    let extra = Vec2::new(insets.left + insets.right, insets.top + insets.bottom);
                    let viewport = Vec2::new(width, height) + extra;
                    let safe = safe_rect(viewport, insets);
                    let facts = facts(finger_acts, back);
                    let all = rows(facts);

                    // Act
                    let guide = layout(viewport, insets, facts, 0.0);

                    // Assert: the frame, centred, as high as it needs.
                    let frame = guide.frame;
                    let columns = if wide { 2 } else { 1 };
                    let per_column = all.len().div_ceil(columns);
                    let content = per_column as f32 * 56.0;
                    let high = (content + 128.0).min(height - 16.0);
                    assert!(inside(safe, frame), "{viewport:?} {frame:?}");
                    assert!(near(frame.width(), (width - 16.0).min(680.0)));
                    assert!(near(frame.height(), high), "{viewport:?} {frame:?}");
                    assert!(near(frame.center().x, safe.center().x));
                    assert!(near(frame.center().y, safe.center().y));

                    // Assert: the title, the rows and *Done*, from top to bottom.
                    let (left, right) = (frame.min.x + 16.0, frame.max.x - 16.0);
                    assert!(near(guide.title.min.x, left) && near(guide.title.max.x, right));
                    assert!(near(guide.title.min.y, frame.min.y + 16.0));
                    assert!(near(guide.title.height(), 40.0));
                    assert!(near(guide.clip.min.x, left) && near(guide.clip.max.x, right));
                    assert!(near(guide.clip.min.y, guide.title.max.y));
                    assert!(near(guide.clip.max.y, guide.done.min.y - 8.0));
                    assert!(near(guide.done.width(), 96.0) && near(guide.done.height(), 48.0));
                    assert!(near(guide.done.max.x, right));
                    assert!(near(guide.done.max.y, frame.max.y - 16.0));
                    let hidden = (content - guide.clip.height()).max(0.0);
                    assert!(near(guide.max_scroll, hidden), "{viewport:?}");

                    // Assert: each row that shows is in its place, in order.
                    let inner = right - left;
                    let column = if wide { (inner - 16.0) * 0.5 } else { inner };
                    let place = |index: usize| {
                        let x = left + (index / per_column) as f32 * (column + 16.0);
                        let y = guide.clip.min.y + (index % per_column) as f32 * 56.0;
                        Aabb::from_corners(Vec2::new(x, y), Vec2::new(x + column, y + 56.0))
                    };
                    let shown: Vec<_> = (0..all.len())
                        .filter(|&index| overlap(place(index), guide.clip))
                        .collect();
                    let listed: Vec<_> = guide
                        .rows
                        .iter()
                        .filter(|row| overlap(row.1, guide.clip))
                        .collect();
                    assert_eq!(listed.len(), shown.len(), "{viewport:?}");
                    for (&&(row, rect), &index) in listed.iter().zip(&shown) {
                        assert_eq!(row, all[index]);
                        let same = inside(place(index), rect) && inside(rect, place(index));
                        assert!(same, "{viewport:?} {index} {rect:?}");
                    }
                    if hidden < 0.1 {
                        assert_eq!(shown.len(), all.len(), "{viewport:?}");
                    }
                    for (index, a) in guide.rows.iter().enumerate() {
                        for b in &guide.rows[index + 1..] {
                            assert!(!overlap(a.1, b.1), "{a:?} {b:?}");
                        }
                    }

                    // Assert: the words fit the column.
                    for row in &all {
                        for words in [row.title, row.text] {
                            let width = ui_text::measure(words, 14).width;
                            assert!(width <= column, "{words}: {width} in {column}");
                        }
                    }
                }
            }
        }

        // Act, Assert: a tiny or broken window gives no broken rectangle.
        for viewport in [
            Vec2::ZERO,
            Vec2::new(20.0, 20.0),
            Vec2::new(100.0, 100.0),
            Vec2::new(f32::NAN, f32::INFINITY),
        ] {
            let guide = layout(viewport, SafeInsets::default(), facts(false, false), 0.0);
            let parts = [guide.frame, guide.title, guide.clip, guide.done];
            let rects = guide.rows.iter().map(|row| row.1).chain(parts);
            for rect in rects {
                assert!(rect.min.is_finite() && rect.max.is_finite(), "{rect:?}");
                assert!(rect.width() >= 0.0 && rect.height() >= 0.0, "{rect:?}");
            }
            assert!(near(guide.clip.height(), 0.0), "{viewport:?}");
            assert!(near(guide.max_scroll, 560.0), "{viewport:?}");
        }
    }

    #[test]
    fn guide_scrolls_with_the_finger() {
        // Assert: the layout keeps the scroll within its limits.
        let none = SafeInsets::default();
        let at = |scroll| layout(SHORT, none, facts(false, false), scroll);
        let (top, end) = (at(0.0), at(SHORT_MAX));
        assert!(near(top.max_scroll, SHORT_MAX) && near(end.max_scroll, SHORT_MAX));
        for scroll in [-50.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(at(scroll), top, "{scroll}");
        }
        assert_eq!(at(9_000.0), end);

        // Assert: the end shows the last row whole, and not the first.
        let all = rows(facts(false, false));
        let Some(&(last, rect)) = end.rows.last() else {
            panic!("no rows");
        };
        assert_eq!(Some(&last), all.last());
        assert!(inside(end.clip, rect) && near(rect.max.y, end.clip.max.y));
        assert!(end.rows.iter().all(|row| row.0 != all[0]));
        assert_eq!(top.rows[0].0, all[0]);
        let row_at = |guide: &GuideLayout, row| {
            let found = guide.rows.iter().find(|shown| shown.0 == row);
            found.map(|shown| shown.1.min.y)
        };
        let (before, after) = (row_at(&top, all[2]), row_at(&at(30.0), all[2]));
        let (Some(before), Some(after)) = (before, after) else {
            panic!("the third row does not show");
        };
        assert!(near(before - after, 30.0));

        // Act, Assert: a finger, from the press: up to 8 dp nothing moves, and
        // from there on it follows, back below 8 dp too.
        let (editor, mut shell, guide) = open_rig(SHORT);
        let from = guide.clip.center();
        let by = |y: f32| from + Vec2::new(0.0, y);
        assert!(!handle(&editor, &mut shell, &move_to(by(-60.0))), "hover");
        assert!(!handle(
            &editor,
            &mut shell,
            &press(from, PointerButton::Left)
        ));
        let sideways = move_to(from + Vec2::new(90.0, 0.0));
        assert!(!handle(&editor, &mut shell, &sideways));
        for (y, scroll, redraw) in [
            (-7.5, 0.0, false),
            (-9.0, 9.0, true),
            (-9.0, 9.0, false),
            (-3.0, 3.0, true),
            (-120.0, 120.0, true),
            (-2_000.0, SHORT_MAX, true),
            (-3_000.0, SHORT_MAX, false),
            (2_000.0, 0.0, true),
            (-50.0, 50.0, true),
        ] {
            assert_eq!(handle(&editor, &mut shell, &move_to(by(y))), redraw, "{y}");
            assert!(near(scroll_of(&shell), scroll), "{y}");
        }

        // Act, Assert: the lift ends it, outside the panel too.
        assert!(!handle(&editor, &mut shell, &lift(Vec2::new(1.0, 1.0))));
        assert!(!handle(&editor, &mut shell, &move_to(by(-100.0))));
        assert!(near(scroll_of(&shell), 50.0));

        // Act, Assert: the next finger starts from there.
        let _ = handle(&editor, &mut shell, &press(from, PointerButton::Left));
        assert!(handle(&editor, &mut shell, &move_to(by(-30.0))));
        assert!(near(scroll_of(&shell), 80.0));

        // Act, Assert: what is not a number changes nothing.
        let held = shell.gesture_guide;
        let broken = Vec2::new(f32::NAN, 10.0);
        let wheel = |pos, delta| InputEvent::Scroll { pos, delta };
        for event in [
            move_to(broken),
            move_to(Vec2::new(10.0, f32::INFINITY)),
            press(broken, PointerButton::Left),
            lift(broken),
            wheel(from, f32::NAN),
            wheel(from, f32::NEG_INFINITY),
            wheel(broken, -1.0),
        ] {
            assert!(!handle(&editor, &mut shell, &event), "{event:?}");
            assert_eq!(shell.gesture_guide, held, "{event:?}");
        }

        // Act, Assert: only a left press on the rows takes the finger.
        for (pos, button) in [
            (from, PointerButton::Right),
            (guide.title.center(), PointerButton::Left),
        ] {
            let (editor, mut shell, _) = open_rig(SHORT);
            assert!(!handle(&editor, &mut shell, &press(pos, button)));
            let away = pos - Vec2::new(0.0, 60.0);
            assert!(!handle(&editor, &mut shell, &move_to(away)));
            assert!(near(scroll_of(&shell), 0.0));
        }

        // Act, Assert: the wheel, a row for each notch.
        let (editor, mut shell, _) = open_rig(SHORT);
        for (delta, scroll, redraw) in [
            (1.0, 0.0, false),
            (-1.0, 56.0, true),
            (-0.5, 84.0, true),
            (-100.0, SHORT_MAX, true),
            (-1.0, SHORT_MAX, false),
            (1.0, SHORT_MAX - 56.0, true),
            (100.0, 0.0, true),
        ] {
            let event = wheel(from, delta);
            assert_eq!(handle(&editor, &mut shell, &event), redraw, "{delta}");
            assert!(near(scroll_of(&shell), scroll), "{delta}");
        }

        // Act, Assert: nothing to scroll in a tall window.
        let (editor, mut shell, guide) = open_rig(VIEW);
        let from = guide.clip.center();
        let away = from - Vec2::new(0.0, 60.0);
        for event in [
            press(from, PointerButton::Left),
            move_to(away),
            lift(away),
            wheel(from, -3.0),
        ] {
            assert!(!handle(&editor, &mut shell, &event), "{event:?}");
            assert!(near(scroll_of(&shell), 0.0));
        }
    }

    #[test]
    fn done_outside_and_keys_close_the_guide() {
        for viewport in [VIEW, SHORT] {
            let (_, _, guide) = open_rig(viewport);
            let outside = guide.frame.min - Vec2::new(4.0, 4.0);

            // Act, Assert: what closes it.
            for event in [
                press(guide.done.center(), PointerButton::Left),
                press(outside, PointerButton::Left),
                key(Key::Escape),
                key(Key::Enter),
            ] {
                let (editor, mut shell, _) = open_rig(viewport);
                assert!(handle(&editor, &mut shell, &event), "{event:?}");
                assert_eq!(shell.gesture_guide, None, "{event:?}");
            }

            // Act, Assert: what does nothing.
            let (editor, mut shell, _) = open_rig(viewport);
            for event in [
                press(guide.frame.min + Vec2::new(4.0, 4.0), PointerButton::Left),
                press(guide.title.center(), PointerButton::Left),
                press(guide.done.center(), PointerButton::Right),
                press(outside, PointerButton::Right),
                lift(guide.done.center()),
                lift(outside),
                move_to(outside),
                key(Key::Backspace),
                InputEvent::Char {
                    ch: 'r',
                    mods: NONE,
                },
            ] {
                assert!(!handle(&editor, &mut shell, &event), "{event:?}");
                let still = Some(GestureGuide::default());
                assert_eq!(shell.gesture_guide, still, "{event:?}");
            }
        }
    }

    // ---- AC-2 true -----------------------------------------------------------

    #[test]
    fn guide_follows_the_finger_setting() {
        let (mut editor, mut shell) = rig(VIEW);
        for (tool, finger_draws, words) in [
            (Tool::Pen, false, MOVES),
            (Tool::Pen, true, DRAWS),
            (Tool::Select, false, MOVES),
            (Tool::Text, false, DRAWS),
            (Tool::Text, true, DRAWS),
            (Tool::Eraser, false, MOVES),
        ] {
            // Act
            editor.apply(Command::SetTool(tool));
            shell.finger_draws = finger_draws;
            let facts = GuideFacts::of(&editor, &shell);

            // Assert
            let acts = words == DRAWS;
            assert_eq!(shell.finger_acts(&editor), acts, "{tool:?} {finger_draws}");
            assert_eq!(facts.finger_acts, acts, "{tool:?} {finger_draws}");
            assert_eq!(facts.back, cfg!(target_os = "android"));
            let finger = GuideRow {
                title: "One finger",
                text: words,
            };
            assert_eq!(rows(facts)[4], finger, "{tool:?} {finger_draws}");

            // Assert: the open guide shows it.
            let guide = layout(VIEW, shell.insets, facts, 0.0);
            assert!(guide.rows.iter().any(|row| row.0 == finger), "{tool:?}");
        }
    }
}
