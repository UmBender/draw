//! The gesture guide of the tablet interface: what the pen and the fingers do
//! (T266).

use draw_core::machine::Effect;
use draw_gfx::gpu::{Color, Gpu};
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::command::Command;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, Key, PointerButton};
use crate::shell::app::{TabletShell, apply_editor};
use crate::shell::render::{hex_color, hex_color_alpha};
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::{ActivePopover, safe_rect};
use crate::shell::{ui_shapes, ui_text};
use crate::theme;

// The sizes of the panel, in dp.
const MARGIN_DP: f32 = 8.0;
const MAX_WIDTH_DP: f32 = 680.0;
const PAD_DP: f32 = 16.0;
const GAP_DP: f32 = 8.0;
const COLUMN_GAP_DP: f32 = 16.0;
const TITLE_DP: f32 = 40.0;
const ROW_DP: f32 = 56.0;
const DONE_WIDTH_DP: f32 = 96.0;
const DONE_HEIGHT_DP: f32 = 48.0;
/// The narrowest inside of the panel with two columns.
const TWO_COLUMNS_DP: f32 = 616.0;
/// The vertical travel past which a finger scrolls.
const DRAG_DP: f32 = 8.0;
const PANEL_RADIUS_DP: f32 = 16.0;
const CONTROL_RADIUS_DP: f32 = 10.0;
const TITLE_PX: u16 = 20;
const TEXT_PX: u16 = 14;

/// The text of *One finger* when it moves the page.
const MOVES: &str = "Moves the page";
/// What the pen does, and one finger when it acts as the pen.
const DRAWS: &str = "Draws with the tool in use";
/// The place of *One finger* among the rows.
const FINGER_ROW: usize = 4;

/// The rows with a finger that moves the page; *Back* is the last one.
const ROWS: [GuideRow; 11] = [
    row("Pen", DRAWS),
    row(
        "Pen, held still at the end",
        "Pen tool: makes a clean shape",
    ),
    row(
        "Pen, scribbled back and forth",
        "Pen tool: erases what it covers",
    ),
    row("Pen button or eraser end", "Erases"),
    row("One finger", MOVES),
    row("Two fingers", "Move and zoom the page"),
    row("Two-finger tap", "Undo"),
    row("Three-finger tap", "Redo"),
    row(
        "Finger, held on the canvas",
        "Menu: paste, select all, image",
    ),
    row("Tap the tool in use", "Pen, eraser and shape options"),
    row("Back", "Closes what is open"),
];

/// The row of `title` and `text`.
const fn row(title: &'static str, text: &'static str) -> GuideRow {
    GuideRow { title, text }
}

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
        Self {
            finger_acts: shell.finger_acts(editor),
            back: cfg!(target_os = "android"),
        }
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
    let mut rows = ROWS.to_vec();
    if facts.finger_acts {
        rows[FINGER_ROW].text = DRAWS;
    }
    if !facts.back {
        rows.pop();
    }
    rows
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
    let safe = safe_rect(viewport, insets);
    let center = safe.center();
    let center = if center.is_finite() {
        center
    } else {
        Vec2::ZERO
    };
    // `max` and `min` drop a size that is not a number.
    let width = MAX_WIDTH_DP.min((safe.width() - 2.0 * MARGIN_DP).max(0.0));
    let inner = (width - 2.0 * PAD_DP).max(0.0);
    let columns = if inner >= TWO_COLUMNS_DP { 2 } else { 1 };
    let all = rows(facts);
    let per_column = all.len().div_ceil(columns);
    let content = per_column as f32 * ROW_DP;
    let chrome = 2.0 * PAD_DP + TITLE_DP + GAP_DP + DONE_HEIGHT_DP;
    let room = (safe.height() - 2.0 * MARGIN_DP).max(0.0);
    let height = (content + chrome).min(room);

    let min = center - Vec2::new(width, height) * 0.5;
    let frame = area(min.x, min.y, width, height);
    let left = min.x + PAD_DP;
    let title = area(left, min.y + PAD_DP, inner, TITLE_DP);
    let done = area(
        frame.max.x - PAD_DP - DONE_WIDTH_DP,
        frame.max.y - PAD_DP - DONE_HEIGHT_DP,
        DONE_WIDTH_DP,
        DONE_HEIGHT_DP,
    );
    let shown = (done.min.y - GAP_DP - title.max.y).max(0.0);
    let clip = area(left, title.max.y, inner, shown);
    let max_scroll = (content - shown).max(0.0);
    let scroll = if scroll.is_finite() {
        scroll.clamp(0.0, max_scroll)
    } else {
        0.0
    };

    let column = if columns == 2 {
        (inner - COLUMN_GAP_DP) * 0.5
    } else {
        inner
    };
    let rows = all
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let x = left + (index / per_column) as f32 * (column + COLUMN_GAP_DP);
            let y = clip.min.y + (index % per_column) as f32 * ROW_DP - scroll;
            (row, area(x, y, column, ROW_DP))
        })
        .filter(|(_, rect)| rect.max.y > clip.min.y && rect.min.y < clip.max.y)
        .collect();
    GuideLayout {
        frame,
        title,
        clip,
        rows,
        max_scroll,
        done,
    }
}

/// The rectangle of `width` by `height` at `x`, `y`.
fn area(x: f32, y: f32, width: f32, height: f32) -> Aabb {
    Aabb::from_corners(Vec2::new(x, y), Vec2::new(x + width, y + height))
}

/// Commits an open text, closes the popover and opens the guide.
pub fn open(editor: &mut Editor, shell: &mut TabletShell, effects: &mut Vec<Effect>) -> bool {
    // Commits an open text, as the settings do.
    let stay = Command::GoToPage(editor.page());
    apply_editor(editor, stay, effects);
    shell.ui.popover = ActivePopover::None;
    shell.gesture_guide = Some(GestureGuide::default());
    true
}

/// Gives `event` to the open guide. Returns whether the view needs a redraw.
pub fn handle(editor: &Editor, shell: &mut TabletShell, event: &InputEvent) -> bool {
    let facts = GuideFacts::of(editor, shell);
    let insets = shell.insets;
    let Some(guide) = &mut shell.gesture_guide else {
        return false;
    };
    let panel = layout(editor.viewport(), insets, facts, guide.scroll);
    match *event {
        InputEvent::KeyDown {
            key: Key::Escape | Key::Enter,
            ..
        } => {
            shell.gesture_guide = None;
            true
        }
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            ..
        } if pos.is_finite() => {
            if panel.done.contains(pos) || !panel.frame.contains(pos) {
                shell.gesture_guide = None;
                return true;
            }
            if panel.clip.contains(pos) {
                guide.press = Some(Press {
                    origin: pos,
                    scroll: guide.scroll.min(panel.max_scroll),
                    dragging: false,
                });
            }
            false
        }
        InputEvent::PointerMove { pos, .. } if pos.is_finite() => {
            let Some(press) = &mut guide.press else {
                return false;
            };
            let travel = press.origin.y - pos.y;
            press.dragging |= travel.abs() > DRAG_DP;
            if !press.dragging {
                return false;
            }
            let to = press.scroll + travel;
            scroll_to(&mut guide.scroll, to, panel.max_scroll)
        }
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            ..
        } if pos.is_finite() => {
            guide.press = None;
            false
        }
        InputEvent::Scroll { pos, delta } if pos.is_finite() && delta.is_finite() => {
            let to = guide.scroll - delta * ROW_DP;
            scroll_to(&mut guide.scroll, to, panel.max_scroll)
        }
        InputEvent::PointerDown { .. }
        | InputEvent::PointerMove { .. }
        | InputEvent::PointerUp { .. }
        | InputEvent::Scroll { .. }
        | InputEvent::KeyDown { .. }
        | InputEvent::KeyUp { .. }
        | InputEvent::Char { .. }
        | InputEvent::Pressure { .. }
        | InputEvent::Paste(_)
        | InputEvent::PasteGrid(_)
        | InputEvent::Resize { .. } => false,
    }
}

/// Moves `scroll` to `to`, within the limits. Returns whether it changed.
fn scroll_to(scroll: &mut f32, to: f32, max: f32) -> bool {
    let next = to.clamp(0.0, max);
    let changed = next.to_bits() != scroll.to_bits();
    *scroll = next;
    changed
}

/// Draws the guide.
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, layout: &GuideLayout) {
    let accent = hex_color(theme::TOOLBAR_ACTIVE);
    let edge = hex_color_alpha(theme::MENU_BORDER, theme::MENU_BORDER_ALPHA);
    let text = hex_color(theme::TOOLBAR_TEXT);
    let dim = hex_color(theme::MENU_DIM_TEXT);
    ui_shapes::fill(
        ctx,
        layout.frame,
        PANEL_RADIUS_DP,
        hex_color_alpha(theme::MENU_ISLAND, theme::MENU_PANEL_ALPHA),
    );
    ui_shapes::ring(ctx, layout.frame, PANEL_RADIUS_DP, 1.5, accent);
    let title = layout.title;
    write(ctx, "Gestures", title.min.x, title, TITLE_PX, text);

    // There is no scissor: a line shows only when its half is wholly inside.
    let clip = layout.clip;
    for &(row, rect) in &layout.rows {
        let middle = rect.center().y;
        let upper = area(rect.min.x, rect.min.y, rect.width(), middle - rect.min.y);
        let lower = area(rect.min.x, middle, rect.width(), rect.max.y - middle);
        for (words, half, color) in [(row.title, upper, text), (row.text, lower, dim)] {
            if half.min.y >= clip.min.y && half.max.y <= clip.max.y {
                write(ctx, words, half.min.x, half, TEXT_PX, color);
            }
        }
    }

    let done = layout.done;
    ui_shapes::fill(
        ctx,
        done,
        CONTROL_RADIUS_DP,
        hex_color(theme::MENU_KEY_FILL),
    );
    ui_shapes::ring(ctx, done, CONTROL_RADIUS_DP, 1.0, edge);
    let x = done.center().x - ui_text::measure("Done", TEXT_PX).width * 0.5;
    write(ctx, "Done", x, done, TEXT_PX, text);
}

/// Writes `label` from `x`, centred on the height of `rect`.
fn write<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    label: &str,
    x: f32,
    rect: Aabb,
    size_px: u16,
    color: Color,
) {
    let size = ui_text::measure(label, size_px);
    let y = rect.center().y + size.offset_y * 0.5;
    ctx.draw_menu_label(label, x, y, size_px, color);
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
                    "Pen tool: makes a clean shape",
                ),
                (
                    "Pen, scribbled back and forth",
                    "Pen tool: erases what it covers",
                ),
                ("Pen button or eraser end", "Erases"),
                ("One finger", finger),
                ("Two fingers", "Move and zoom the page"),
                ("Two-finger tap", "Undo"),
                ("Three-finger tap", "Redo"),
                (
                    "Finger, held on the canvas",
                    "Menu: paste, select all, image",
                ),
                ("Tap the tool in use", "Pen, eraser and shape options"),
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
                        let coincides = inside(place(index), rect) && inside(rect, place(index));
                        assert!(coincides, "{viewport:?} {index} {rect:?}");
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
    #[expect(
        clippy::too_many_lines,
        reason = "one walk through the drags and the wheel, each on the state of the last"
    )]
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
