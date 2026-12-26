//! Handles and the command bar of the open text in the tablet interface
//! (T282, ADR-T282-1).

use draw_gfx::gpu::Gpu;
use draw_sys::android::lifecycle::SafeInsets;

use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
use crate::core::tools::select::HIT_TOLERANCE_PX;
use crate::core::tools::text::{TextEdit, TextEnd};
use crate::shell::render::hex_color;
use crate::shell::render_ctx::RenderCtx;
use crate::shell::tablet_ui::{
    self, ActivePopover, DOCK_PAD_DP, DockLayout, HANDLE_VISUAL_DP, MIN_GAP_DP, MIN_TARGET_DP,
    SELECTION_CLEARANCE_DP, SelectionBarLayout, SelectionControl, SelectionControlKind,
    TabletRoute, TabletUiState,
};
use crate::shell::ui_shapes;
use crate::theme;

/// The bar of a selection.
const FULL_KINDS: [SelectionControlKind; 4] = [
    SelectionControlKind::Cut,
    SelectionControlKind::Copy,
    SelectionControlKind::Paste,
    SelectionControlKind::SelectAll,
];
/// The bar of the caret.
const SHORT_KINDS: [SelectionControlKind; 2] =
    [SelectionControlKind::Paste, SelectionControlKind::SelectAll];

/// What the tablet interface remembers about the open text.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextTouch {
    /// The finger minus the middle of the held end, in dp, while a handle is
    /// held.
    held: Option<Vec2>,
    /// The start and end of the selection whose bar was closed.
    closed: Option<(usize, usize)>,
    /// The caret and the text length that show the short bar.
    shown: Option<(usize, usize)>,
    /// The caret and the text length at a press on the caret, and whether the
    /// short bar was shown then.
    tapped: Option<((usize, usize), bool)>,
}

impl TextTouch {
    /// Whether a finger or the pen holds a handle.
    #[must_use]
    pub fn is_holding(&self) -> bool {
        self.held.is_some()
    }

    /// Closes the bar that shows: the one of the selection until another
    /// selection or a touch of a handle, or the short one of the caret.
    pub fn close_bar(&mut self, editor: &Editor) {
        match editor.text_edit().and_then(TextEdit::selection) {
            Some(range) => self.closed = Some((range.start, range.end)),
            None => self.shown = None,
        }
    }
}

/// The caret and the text length of the open text with nothing selected.
fn bare_caret(editor: &Editor) -> Option<(usize, usize)> {
    let edit = editor.text_edit()?;
    edit.selection()
        .is_none()
        .then(|| (edit.caret(), edit.text().len()))
}

/// Whether a gesture, the palette or the sheet has the pointer.
fn is_busy(editor: &Editor) -> bool {
    editor.active_gesture().is_some() || editor.palette().is_some() || editor.sheet().is_some()
}

/// A world line on the screen.
fn on_screen(editor: &Editor, line: [Vec2; 2]) -> [Vec2; 2] {
    line.map(|p| editor.camera().world_to_screen(p))
}

/// The buttons of the bar that shows, if one does.
fn bar_kinds(state: &TabletUiState, editor: &Editor) -> Option<&'static [SelectionControlKind]> {
    if is_busy(editor) || state.popover != ActivePopover::None {
        return None;
    }
    if let Some(range) = editor.text_edit()?.selection() {
        return (state.text.closed != Some((range.start, range.end))).then_some(&FULL_KINDS);
    }
    (state.text.shown.is_some() && state.text.shown == bare_caret(editor)).then_some(&SHORT_KINDS)
}

/// Whether the bar of the open text shows.
#[must_use]
pub fn shows_bar(state: &TabletUiState, editor: &Editor) -> bool {
    bar_kinds(state, editor).is_some()
}

/// `pos`, or the middle of the caret for a point outside the text and near
/// the caret, so that a finger does not miss the box of a short text.
fn to_caret(editor: &Editor, pos: Vec2) -> Vec2 {
    let Some(edit) = editor.text_edit() else {
        return pos;
    };
    let camera = editor.camera();
    let tol = camera.world_len(HIT_TOLERANCE_PX);
    let inside = edit
        .bounds()
        .expand(tol)
        .contains(camera.screen_to_world(pos));
    if inside || !near_caret(editor, pos) {
        return pos;
    }
    let [top, bottom] = on_screen(editor, edit.caret_line());
    (top + bottom) * 0.5
}

/// Whether `pos` is within 24 dp of the caret.
fn near_caret(editor: &Editor, pos: Vec2) -> bool {
    editor.text_edit().is_some_and(|edit| {
        let [top, bottom] = on_screen(editor, edit.caret_line());
        let dy = (top.y - pos.y).max(pos.y - bottom.y).max(0.0);
        (pos.x - top.x).hypot(dy) <= MIN_TARGET_DP * 0.5
    })
}

/// The handle at one end of the selection of the open text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextHandle {
    /// The end it moves.
    pub end: TextEnd,
    /// Where it touches the line of its end, in logical dp.
    pub tip: Vec2,
    /// The area to touch, 48 dp on each side.
    pub touch: Aabb,
    /// Whether it stands over its line, for want of room below.
    pub over: bool,
}

/// The view inside the safe area, over the soft keyboard, the TeX bar and its
/// symbols.
#[must_use]
pub fn free_area(
    viewport: Vec2,
    insets: SafeInsets,
    state: &TabletUiState,
    editor: &Editor,
) -> Aabb {
    let mut free = tablet_ui::safe_rect(viewport, insets);
    let mut bottom = free.max.y.min(viewport.y - f32::from(state.ime_bottom_dp));
    if let Some(bar) = tablet_ui::layout_tex_bar(viewport, insets, state, editor) {
        bottom = bottom.min(bar.frame.min.y);
        if let Some((symbols, _)) = bar.popover {
            bottom = bottom.min(symbols.min.y);
        }
    }
    free.max.y = bottom.max(free.min.y);
    free
}

/// The handles of the selection in the order of the text: two, or one at the
/// caret while a drag has the ends together, or none.
#[must_use]
pub fn handles(editor: &Editor, free: Aabb) -> Vec<TextHandle> {
    let Some(edit) = editor.text_edit() else {
        return Vec::new();
    };
    let handle = |end, line| {
        let [top, bottom] = on_screen(editor, line);
        let over = bottom.y + MIN_TARGET_DP > free.max.y;
        let tip = if over { top } else { bottom };
        let side = match end {
            TextEnd::Start => -HANDLE_VISUAL_DP * 0.5,
            TextEnd::End => HANDLE_VISUAL_DP * 0.5,
        };
        let rise = if over { MIN_TARGET_DP } else { 0.0 };
        let min = tip + Vec2::new(side - MIN_TARGET_DP * 0.5, -rise);
        let touch = Aabb::from_corners(min, min + Vec2::new(MIN_TARGET_DP, MIN_TARGET_DP));
        TextHandle {
            end,
            tip,
            touch,
            over,
        }
    };
    match edit.selection_ends() {
        Some([start, end]) => vec![handle(TextEnd::Start, start), handle(TextEnd::End, end)],
        None if editor.active_gesture().is_some() => {
            vec![handle(TextEnd::End, edit.caret_line())]
        }
        None => Vec::new(),
    }
}

/// The handle that a press at `pos` takes; none while something else has the
/// pointer.
#[must_use]
pub fn handle_at(editor: &Editor, free: Aabb, pos: Vec2) -> Option<TextHandle> {
    if is_busy(editor) {
        return None;
    }
    hit_handle(&handles(editor, free), pos)
}

/// The handle whose area holds `pos`; the one with the nearest centre where
/// two overlap.
#[must_use]
pub fn hit_handle(handles: &[TextHandle], pos: Vec2) -> Option<TextHandle> {
    let distance = |handle: &TextHandle| {
        let off = pos - handle.touch.center();
        off.x.hypot(off.y)
    };
    handles
        .iter()
        .filter(|handle| handle.touch.contains(pos))
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .copied()
}

/// The bar of the selection, or the short one of the caret; `None` when
/// neither shows.
#[must_use]
pub fn layout_text_bar(
    viewport: Vec2,
    insets: SafeInsets,
    dock: &DockLayout,
    state: &TabletUiState,
    editor: &Editor,
) -> Option<SelectionBarLayout> {
    let kinds = bar_kinds(state, editor)?;
    let edit = editor.text_edit()?;
    let free = free_area(viewport, insets, state, editor);
    let caret = edit.caret_line();
    let [start, end] = edit.selection_ends().unwrap_or([caret, caret]);
    let ([top, _], [_, bottom]) = (on_screen(editor, start), on_screen(editor, end));
    if !top.is_finite() || !bottom.is_finite() {
        return None;
    }
    let target = Aabb::from_corners(top, bottom);
    let handles = handles(editor, free);
    let gap = |over| {
        if handles.iter().any(|handle| handle.over == over) {
            MIN_TARGET_DP + MIN_GAP_DP
        } else {
            SELECTION_CLEARANCE_DP
        }
    };
    let step = MIN_TARGET_DP + MIN_GAP_DP;
    let size = Vec2::new(
        kinds.len() as f32 * step - MIN_GAP_DP + 2.0 * DOCK_PAD_DP,
        MIN_TARGET_DP + 2.0 * DOCK_PAD_DP,
    );
    let frame = tablet_ui::place_bar(target, gap(true), gap(false), size, free, dock);
    let controls = kinds
        .iter()
        .enumerate()
        .map(|(i, &kind)| {
            let min = frame.min + Vec2::new(DOCK_PAD_DP + i as f32 * step, DOCK_PAD_DP);
            let rect = Aabb::from_corners(min, min + Vec2::new(MIN_TARGET_DP, MIN_TARGET_DP));
            SelectionControl { kind, rect }
        })
        .collect();
    Some(SelectionBarLayout {
        frame,
        controls,
        sub_frame: None,
        sub_controls: Vec::new(),
    })
}

/// Routes a press at `pos` on the bar; `None` beside it.
pub fn route_text_bar(
    bar: &SelectionBarLayout,
    state: &mut TabletUiState,
    editor: &Editor,
    pos: Vec2,
) -> Option<TabletRoute> {
    if !bar.frame.contains(pos) {
        return None;
    }
    let Some(control) = bar.controls.iter().find(|c| c.rect.contains(pos)) else {
        return Some(TabletRoute::Swallow);
    };
    let chord = |key| {
        let mods = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        TabletRoute::Forward(InputEvent::KeyDown { key, mods })
    };
    if control.kind == SelectionControlKind::Copy {
        state.text.close_bar(editor);
        return Some(chord(Key::C));
    }
    state.text.shown = None;
    Some(if control.kind == SelectionControlKind::Cut {
        chord(Key::X)
    } else if control.kind == SelectionControlKind::SelectAll {
        chord(Key::A)
    } else {
        TabletRoute::PasteClipboard
    })
}

/// Routes the moves and the release of a held handle, before the other
/// surfaces see them; `None` when no handle is held.
pub fn route_held(
    touch: &mut TextTouch,
    editor: &Editor,
    event: &InputEvent,
) -> Option<TabletRoute> {
    let off = touch.held?;
    if editor.active_gesture().is_none() {
        touch.held = None;
        return None;
    }
    Some(match *event {
        InputEvent::PointerMove { pos, mods } => {
            let pos = pos - off;
            TabletRoute::Forward(InputEvent::PointerMove { pos, mods })
        }
        InputEvent::PointerUp {
            pos,
            button: button @ PointerButton::Left,
            mods,
        } => {
            touch.held = None;
            let pos = pos - off;
            TabletRoute::Forward(InputEvent::PointerUp { pos, button, mods })
        }
        InputEvent::PointerDown { .. } => TabletRoute::Swallow,
        InputEvent::PointerUp { .. }
        | InputEvent::Scroll { .. }
        | InputEvent::KeyDown { .. }
        | InputEvent::KeyUp { .. }
        | InputEvent::Char { .. }
        | InputEvent::Pressure { .. }
        | InputEvent::Paste(_)
        | InputEvent::PasteGrid(_)
        | InputEvent::Resize { .. } => TabletRoute::Forward(event.clone()),
    })
}

/// Routes what no other surface took: a press on a handle, a tap on the caret,
/// and the input that hides the short bar.
pub fn route_text(
    state: &mut TabletUiState,
    editor: &Editor,
    free: Aabb,
    mut event: InputEvent,
) -> TabletRoute {
    let touch = &mut state.text;
    match &mut event {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            ..
        } => {
            let was = touch.shown.take();
            touch.tapped = None;
            touch.closed = None;
            if let Some(handle) = handle_at(editor, free, *pos)
                && let Some([start, end]) = editor.text_edit().and_then(TextEdit::selection_ends)
            {
                let line = match handle.end {
                    TextEnd::Start => start,
                    TextEnd::End => end,
                };
                let [top, bottom] = on_screen(editor, line);
                touch.held = Some(*pos - (top + bottom) * 0.5);
                return TabletRoute::GrabText(handle.end);
            }
            if let Some(caret) = bare_caret(editor).filter(|_| !is_busy(editor)) {
                touch.tapped = Some((caret, was == Some(caret)));
                *pos = to_caret(editor, *pos);
            }
        }
        // A finger that rolls a little beside the caret selects nothing.
        InputEvent::PointerMove { pos, .. } => {
            if touch.tapped.is_some() && bare_caret(editor).is_some() {
                *pos = to_caret(editor, *pos);
            }
        }
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            ..
        } => {
            if let Some((caret, was)) = touch.tapped.take()
                && bare_caret(editor) == Some(caret)
            {
                *pos = to_caret(editor, *pos);
                touch.shown = (!was).then_some(caret);
            }
        }
        InputEvent::KeyDown { .. }
        | InputEvent::Char { .. }
        | InputEvent::Paste(_)
        | InputEvent::PasteGrid(_) => {
            touch.shown = None;
            touch.tapped = None;
        }
        InputEvent::PointerDown { .. }
        | InputEvent::PointerUp { .. }
        | InputEvent::Scroll { .. }
        | InputEvent::KeyUp { .. }
        | InputEvent::Pressure { .. }
        | InputEvent::Resize { .. } => {}
    }
    TabletRoute::Forward(event)
}

/// Draws the handles of the selection.
pub fn draw_handles<G: Gpu>(ctx: &mut RenderCtx<G>, editor: &Editor, free: Aabb) {
    let color = hex_color(theme::TOOLBAR_ACTIVE);
    let radius = HANDLE_VISUAL_DP * 0.5;
    for handle in handles(editor, free) {
        // A drop: a circle with a square corner at the tip.
        let down = if handle.over { -radius } else { radius };
        let center = Vec2::new(handle.touch.center().x, handle.tip.y + down);
        let corner = Aabb::from_corners(handle.tip, center);
        ui_shapes::draw_circle(ctx, center, radius, color);
        ui_shapes::rect_xywh(ctx, corner.min.x, corner.min.y, radius, radius, color);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        TextHandle, TextTouch, free_area, handles, hit_handle, layout_text_bar, route_held,
        route_text,
    };
    use crate::core::command::{Command, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::core::tools::text::{TextEdit, TextEnd};
    use crate::shell::tablet_ui::{
        self, ActivePopover, DockEdge, SelectionBarLayout, SelectionControlKind, TabletRoute,
        TabletUiState,
    };
    use draw_sys::android::lifecycle::SafeInsets;

    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ctrl: false,
        alt: false,
    };
    const VIEW: Vec2 = Vec2::new(1280.0, 800.0);
    const NONE: Modifiers = Modifiers::NONE;
    const NO_INSETS: SafeInsets = SafeInsets {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };
    const FULL_BAR: [SelectionControlKind; 4] = [
        SelectionControlKind::Cut,
        SelectionControlKind::Copy,
        SelectionControlKind::Paste,
        SelectionControlKind::SelectAll,
    ];

    fn down(pos: Vec2) -> InputEvent {
        InputEvent::PointerDown {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn up(pos: Vec2) -> InputEvent {
        InputEvent::PointerUp {
            pos,
            button: PointerButton::Left,
            mods: NONE,
        }
    }

    fn key(editor: &mut Editor, key: Key, mods: Modifiers) {
        editor.handle(InputEvent::KeyDown { key, mods });
    }

    /// `text` open in a window of `view`, from a click at `pos`; the caret is
    /// at its end.
    fn open(view: Vec2, pos: Vec2, text: &str) -> Editor {
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: view });
        editor.apply(Command::SetTool(Tool::Text));
        editor.handle(down(pos));
        editor.handle(up(pos));
        for ch in text.chars() {
            editor.handle(InputEvent::Char { ch, mods: NONE });
        }
        assert!(editor.text_edit().is_some_and(|edit| edit.text() == text));
        editor
    }

    /// Selects the last `count` characters, with the caret at their start.
    fn select_last(editor: &mut Editor, count: usize) {
        for _ in 0..count {
            key(editor, Key::ArrowLeft, SHIFT);
        }
        assert!(editor.text_edit().is_some_and(|e| e.selection().is_some()));
    }

    /// "hello world" at `pos` with "world" selected.
    fn world_at(pos: Vec2) -> Editor {
        let mut editor = open(VIEW, pos, "hello world");
        select_last(&mut editor, 5);
        editor
    }

    /// The lines of the two ends of the selection on the screen.
    fn end_lines(editor: &Editor) -> [[Vec2; 2]; 2] {
        let Some(ends) = editor.text_edit().and_then(TextEdit::selection_ends) else {
            panic!("a text is selected");
        };
        ends.map(|line| line.map(|p| editor.camera().world_to_screen(p)))
    }

    fn free(state: &TabletUiState, editor: &Editor) -> Aabb {
        free_area(editor.viewport(), NO_INSETS, state, editor)
    }

    fn both(state: &TabletUiState, editor: &Editor) -> [TextHandle; 2] {
        match <[TextHandle; 2]>::try_from(handles(editor, free(state, editor))) {
            Ok(pair) => pair,
            Err(other) => panic!("{} handles", other.len()),
        }
    }

    fn bar(state: &TabletUiState, editor: &Editor) -> Option<SelectionBarLayout> {
        let view = editor.viewport();
        let dock = tablet_ui::layout_dock(view, NO_INSETS, state, editor);
        layout_text_bar(view, NO_INSETS, &dock, state, editor)
    }

    fn kinds(bar: Option<SelectionBarLayout>) -> Vec<SelectionControlKind> {
        bar.map_or_else(Vec::new, |b| b.controls.iter().map(|c| c.kind).collect())
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    fn inside(inner: Aabb, outer: Aabb) -> bool {
        inner.min.x >= outer.min.x - 0.01
            && inner.min.y >= outer.min.y - 0.01
            && inner.max.x <= outer.max.x + 0.01
            && inner.max.y <= outer.max.y + 0.01
    }

    // ---- AC-1 handles -------------------------------------------------------

    #[test]
    fn handles_hang_under_the_ends_and_are_48_dp() {
        let state = TabletUiState::default();
        let editor = world_at(Vec2::new(640.0, 400.0));
        let lines = end_lines(&editor);

        let pair = both(&state, &editor);

        assert_eq!(
            pair.each_ref().map(|h| h.end),
            [TextEnd::Start, TextEnd::End]
        );
        for ((handle, [_, bottom]), side) in pair.iter().zip(lines).zip([-9.0, 9.0]) {
            let touch = handle.touch;
            assert!(!handle.over);
            assert!(near(handle.tip.x, bottom.x) && near(handle.tip.y, bottom.y));
            assert!(near(touch.max.x - touch.min.x, 48.0));
            assert!(near(touch.max.y - touch.min.y, 48.0));
            assert!(near(touch.min.y, bottom.y));
            assert!(near(touch.center().x, bottom.x + side));
        }

        // Nothing selected, and no text at all.
        let mut editor = open(VIEW, Vec2::new(640.0, 400.0), "abc");
        assert_eq!(handles(&editor, free(&state, &editor)), []);
        key(&mut editor, Key::Escape, NONE);
        assert_eq!(handles(&editor, free(&state, &editor)), []);
    }

    #[test]
    fn handle_with_no_room_below_goes_over_its_line() {
        let state = TabletUiState::default();
        let bottom = free(&state, &world_at(Vec2::new(640.0, 400.0))).max.y;
        assert!(bottom < VIEW.y, "the TeX bar is under it");

        let editor = world_at(Vec2::new(640.0, bottom - 40.0));

        for (handle, [top, _]) in both(&state, &editor).iter().zip(end_lines(&editor)) {
            assert!(handle.over);
            assert!(near(handle.tip.x, top.x) && near(handle.tip.y, top.y));
            assert!(near(handle.touch.max.y, top.y));
            assert!(near(handle.touch.min.y, top.y - 48.0));
        }

        // The keyboard takes the room too.
        let editor = world_at(Vec2::new(640.0, 400.0));
        let keyboard = TabletUiState {
            ime_bottom_dp: 320,
            ..TabletUiState::default()
        };
        assert!(!both(&state, &editor)[0].over);
        assert!(both(&keyboard, &editor)[0].over);
    }

    #[test]
    fn nearest_handle_wins_where_two_overlap() {
        // Arrange: one character, so the two areas overlap.
        let mut editor = open(VIEW, Vec2::new(640.0, 400.0), "abc");
        select_last(&mut editor, 1);
        let pair = both(&TabletUiState::default(), &editor);
        let [start, end] = pair.each_ref().map(|h| h.touch.center());
        assert!(pair[0].touch.max.x > pair[1].touch.min.x);
        let middle = (start + end) * 0.5;
        let hit = |pos| hit_handle(&pair, pos).map(|h| h.end);

        // Act / Assert
        for (pos, want) in [
            (start, Some(TextEnd::Start)),
            (middle - Vec2::new(1.0, 0.0), Some(TextEnd::Start)),
            (middle + Vec2::new(1.0, 0.0), Some(TextEnd::End)),
            (end, Some(TextEnd::End)),
            (end + Vec2::new(25.0, 0.0), None),
            (start + Vec2::new(0.0, 25.0), None),
            (Vec2::new(f32::NAN, 400.0), None),
        ] {
            assert_eq!(hit(pos), want, "{pos:?}");
        }
        assert!(hit_handle(&[], start).is_none());
    }

    #[test]
    fn handle_never_covers_its_own_line() {
        let state = TabletUiState::default();
        for y in [120.0, 400.0, 600.0, 680.0, 720.0] {
            let editor = world_at(Vec2::new(640.0, y));
            let pair = both(&state, &editor);

            for (handle, [top, bottom]) in pair.iter().zip(end_lines(&editor)) {
                let touch = handle.touch;
                assert!(touch.min.y >= bottom.y - 0.01 || touch.max.y <= top.y + 0.01);
                assert!(hit_handle(&pair, (top + bottom) * 0.5).is_none(), "{y}");
            }
        }
    }

    // ---- AC-2 bar -----------------------------------------------------------

    #[test]
    fn text_bar_is_over_the_selection_or_under_it() {
        let state = TabletUiState::default();

        // Over it, 16 dp from the line: the handles are on the other side.
        let editor = world_at(Vec2::new(640.0, 400.0));
        let Some(over) = bar(&state, &editor) else {
            panic!("a bar over the selection");
        };
        let [[top, _], _] = end_lines(&editor);
        assert!(near(over.frame.max.y, top.y - 16.0), "{:?}", over.frame);
        assert!(over.sub_frame.is_none() && over.sub_controls.is_empty());
        for control in &over.controls {
            assert!(inside(control.rect, over.frame));
            assert!(control.rect.max.x - control.rect.min.x >= 47.99);
            assert!(control.rect.max.y - control.rect.min.y >= 47.99);
        }
        assert_eq!(kinds(Some(over)), FULL_BAR);

        // Under it and under the handles, with no room above.
        let editor = world_at(Vec2::new(640.0, 20.0));
        let Some(under) = bar(&state, &editor) else {
            panic!("a bar under the selection");
        };
        let [[_, bottom], _] = end_lines(&editor);
        assert!(under.frame.min.y >= bottom.y + 55.99, "{:?}", under.frame);

        // Over the handles, where they stand over the line.
        let low = free(&state, &editor).max.y - 40.0;
        let editor = world_at(Vec2::new(640.0, low));
        let Some(high) = bar(&state, &editor) else {
            panic!("a bar over the handles");
        };
        let [[top, _], _] = end_lines(&editor);
        assert!(near(high.frame.max.y, top.y - 56.0), "{:?}", high.frame);
    }

    #[test]
    fn text_bar_stays_in_the_free_area() {
        let insets = SafeInsets {
            left: 12.0,
            top: 32.0,
            right: 12.0,
            bottom: 24.0,
        };
        for view in [
            (1440.0, 900.0),
            (1280.0, 800.0),
            (800.0, 1280.0),
            (540.0, 900.0),
        ] {
            let view = Vec2::new(view.0, view.1);
            for dock_edge in [DockEdge::Top, DockEdge::Left, DockEdge::Right] {
                for (ime_bottom_dp, tex_symbols_open) in
                    [(0, false), (300, false), (0, true), (300, true)]
                {
                    let state = TabletUiState {
                        dock_edge,
                        ime_bottom_dp,
                        tex_symbols_open,
                        ..TabletUiState::default()
                    };
                    for (x, y) in [(0.02, 0.05), (0.5, 0.4), (0.95, 0.6), (0.5, 0.95)] {
                        // Arrange
                        let pos = Vec2::new(view.x * x, view.y * y);
                        let mut editor = open(view, pos, "hello world");
                        select_last(&mut editor, 11);
                        let label = format!("{view:?} {state:?} {pos:?}");
                        let free = free_area(view, insets, &state, &editor);
                        let dock = tablet_ui::layout_dock(view, insets, &state, &editor);

                        // Act
                        let layout = layout_text_bar(view, insets, &dock, &state, &editor);

                        // Assert
                        let Some(layout) = layout else {
                            panic!("no bar: {label}");
                        };
                        assert!(inside(layout.frame, free), "{label}");
                        assert!(free.min.x >= 12.0 && free.min.y >= 32.0, "{label}");
                        assert!(free.max.x <= view.x - 12.0, "{label}");
                        assert!(free.max.y <= view.y - 24.0, "{label}");
                        assert!(free.max.y <= view.y - f32::from(ime_bottom_dp), "{label}");
                        let Some(tex) = tablet_ui::layout_tex_bar(view, insets, &state, &editor)
                        else {
                            panic!("no TeX bar: {label}");
                        };
                        assert!(free.max.y <= tex.frame.min.y + 0.01, "{label}");
                        if let Some((symbols, _)) = tex.popover {
                            assert!(free.max.y <= symbols.min.y + 0.01, "{label}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn text_bar_hides_during_a_drag_and_under_a_popover() {
        let state = TabletUiState::default();
        let mut editor = world_at(Vec2::new(640.0, 400.0));
        let [[top, bottom], _] = end_lines(&editor);

        // A drag of a handle.
        assert!(editor.grab_text_end(TextEnd::Start));
        assert_eq!(bar(&state, &editor), None);
        editor.handle(up((top + bottom) * 0.5));
        assert_eq!(kinds(bar(&state, &editor)), FULL_BAR);

        // A menu of the dock.
        let menu = TabletUiState {
            popover: ActivePopover::Export,
            ..TabletUiState::default()
        };
        assert_eq!(bar(&menu, &editor), None);

        // The palette, and the sheet, whose key is a letter in an open text.
        let mut editor = world_at(Vec2::new(640.0, 400.0));
        key(
            &mut editor,
            Key::P,
            Modifiers {
                ctrl: true,
                ..SHIFT
            },
        );
        assert!(editor.palette().is_some());
        assert_eq!(bar(&state, &editor), None);
        let mut editor = world_at(Vec2::new(640.0, 400.0));
        key(&mut editor, Key::Escape, NONE);
        editor.handle(InputEvent::Char {
            ch: '?',
            mods: NONE,
        });
        assert!(editor.sheet().is_some());
        assert_eq!(bar(&state, &editor), None);
    }

    #[test]
    fn caret_bar_goes_when_the_text_or_caret_changes() {
        let short = [SelectionControlKind::Paste, SelectionControlKind::SelectAll];
        let shown = || TabletUiState {
            text: TextTouch {
                shown: Some((3, 3)),
                ..TextTouch::default()
            },
            ..TabletUiState::default()
        };
        let abc = || open(VIEW, Vec2::new(640.0, 400.0), "abc");
        assert_eq!(kinds(bar(&TabletUiState::default(), &abc())), []);
        assert_eq!(kinds(bar(&shown(), &abc())), short);

        // The caret, the text, and a selection, which has its own bar.
        let mut editor = abc();
        key(&mut editor, Key::ArrowLeft, NONE);
        assert_eq!(bar(&shown(), &editor), None);
        let mut editor = abc();
        editor.handle(InputEvent::Char {
            ch: 'd',
            mods: NONE,
        });
        assert_eq!(bar(&shown(), &editor), None);
        let mut editor = abc();
        select_last(&mut editor, 1);
        assert_eq!(kinds(bar(&shown(), &editor)), FULL_BAR);

        // A key or a character hides it for good, even one that does nothing.
        let editor = abc();
        for event in [
            InputEvent::KeyDown {
                key: Key::ArrowRight,
                mods: NONE,
            },
            InputEvent::Char {
                ch: 'd',
                mods: NONE,
            },
        ] {
            let mut state = shown();
            let area = free(&state, &editor);
            let _ = route_text(&mut state, &editor, area, event);
            assert_eq!(bar(&state, &editor), None);
        }
    }

    // ---- AC-4 Back ----------------------------------------------------------

    #[test]
    fn closed_bar_comes_back_with_another_selection_or_a_handle() {
        // Arrange
        let mut state = TabletUiState::default();
        let mut editor = world_at(Vec2::new(640.0, 400.0));

        // Act / Assert: closed, and then another selection.
        state.text.close_bar(&editor);
        assert_eq!(bar(&state, &editor), None);
        assert_eq!(handles(&editor, free(&state, &editor)).len(), 2);
        select_last(&mut editor, 1);
        assert_eq!(kinds(bar(&state, &editor)), FULL_BAR);

        // Closed, and then a touch of a handle that moves nothing.
        state.text.close_bar(&editor);
        assert_eq!(bar(&state, &editor), None);
        let selection = editor.text_edit().and_then(TextEdit::selection);
        let pos = both(&state, &editor)[0].touch.center();
        let area = free(&state, &editor);
        let route = route_text(&mut state, &editor, area, down(pos));
        assert_eq!(route, TabletRoute::GrabText(TextEnd::Start));
        assert!(editor.grab_text_end(TextEnd::Start));
        assert!(state.text.is_holding());
        let Some(TabletRoute::Forward(release)) = route_held(&mut state.text, &editor, &up(pos))
        else {
            panic!("the release goes on to the text");
        };
        editor.handle(release);
        assert_eq!(editor.text_edit().and_then(TextEdit::selection), selection);
        assert_eq!(kinds(bar(&state, &editor)), FULL_BAR);

        // The next event is nobody's: the handle is free.
        assert_eq!(route_held(&mut state.text, &editor, &down(pos)), None);
        assert!(!state.text.is_holding());
    }
}
