//! The options of the tool in use, in a popover beside its dock button (T262).

use crate::core::command::Tool;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::input::InputEvent;
use crate::core::smoothing::SmoothingLevel;
use crate::shell::tablet_ui::{
    ActivePopover, DockControl, DockControlKind, MIN_GAP_DP, MIN_TARGET_DP, POPOVER_PAD_DP,
    WIDTH_STRIP_DP,
};

const PEN_WIDTH_DP: f32 = 352.0;
const ERASER_WIDTH_DP: f32 = 300.0;
const SHAPES_WIDTH_DP: f32 = 464.0;
const MARGIN_DP: f32 = 8.0;
const TITLE_DP: f32 = 32.0;
const LABEL_DP: f32 = 24.0;
/// The shapes, then Text and Select.
const SHAPES: [Tool; 8] = [
    Tool::Line,
    Tool::Arrow,
    Tool::Rect,
    Tool::Ellipse,
    Tool::Grid,
    Tool::Bucket,
    Tool::Text,
    Tool::Select,
];

/// The parts of a panel, from its own corner.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionsLayout {
    /// The size of the panel.
    pub size: Vec2,
    /// The titles, labels, hints and grid values, with their places.
    pub labels: Vec<(String, Aabb)>,
    /// The controls of the panel.
    pub controls: Vec<DockControl>,
}

/// The panel of `tool`; `None` for Text, Select and Hand.
#[must_use]
pub const fn panel_of(tool: Tool) -> Option<ActivePopover> {
    match tool {
        Tool::Pen => Some(ActivePopover::Pen),
        Tool::Eraser => Some(ActivePopover::Eraser),
        Tool::Line | Tool::Arrow | Tool::Rect | Tool::Ellipse | Tool::Grid | Tool::Bucket => {
            Some(ActivePopover::Shapes)
        }
        Tool::Text | Tool::Select | Tool::Hand => None,
    }
}

/// The parts of `panel` in the safe area `safe`. `extra_tools` adds Text and
/// Select to the shapes. `None` for a popover of another kind.
#[must_use]
pub fn layout(
    panel: ActivePopover,
    safe: Aabb,
    editor: &Editor,
    extra_tools: bool,
) -> Option<OptionsLayout> {
    let rows_of = |wanted: f32| Rows::new(wanted.min(safe.width() - 2.0 * MARGIN_DP).max(0.0));
    let rows = match panel {
        ActivePopover::Pen => {
            let mut rows = rows_of(PEN_WIDTH_DP);
            pen_rows(&mut rows);
            rows
        }
        ActivePopover::Eraser => {
            let mut rows = rows_of(ERASER_WIDTH_DP);
            eraser_rows(&mut rows);
            rows
        }
        ActivePopover::Shapes => {
            let mut rows = rows_of(SHAPES_WIDTH_DP);
            shape_rows(&mut rows, editor, extra_tools);
            rows
        }
        ActivePopover::None
        | ActivePopover::Style
        | ActivePopover::Zoom
        | ActivePopover::Export
        | ActivePopover::Insert
        | ActivePopover::Drawing => return None,
    };
    Some(rows.finish())
}

/// A panel filled from the top down.
struct Rows {
    width: f32,
    content: f32,
    y: f32,
    labels: Vec<(String, Aabb)>,
    controls: Vec<DockControl>,
}

impl Rows {
    fn new(width: f32) -> Self {
        Self {
            width,
            content: (width - 2.0 * POPOVER_PAD_DP).max(0.0),
            y: POPOVER_PAD_DP,
            labels: Vec::new(),
            controls: Vec::new(),
        }
    }

    /// A title, label or hint of `height`, with no gap after it.
    fn text(&mut self, text: &str, height: f32) {
        let rect = area(POPOVER_PAD_DP, self.y, self.content, height);
        self.labels.push((text.to_owned(), rect));
        self.y += height;
    }

    fn control(&mut self, kind: DockControlKind, x: f32, width: f32) {
        let rect = area(x, self.y, width, MIN_TARGET_DP);
        self.controls.push(DockControl { kind, rect });
    }

    /// Buttons in `columns` equal columns, and the gap after the last row.
    fn grid(&mut self, kinds: &[DockControlKind], columns: usize) {
        let count = columns as f32;
        let each = ((self.content - (count - 1.0) * MIN_GAP_DP) / count).max(0.0);
        for row in kinds.chunks(columns) {
            let mut x = POPOVER_PAD_DP;
            for &kind in row {
                self.control(kind, x, each);
                x += each + MIN_GAP_DP;
            }
            self.y += MIN_TARGET_DP + MIN_GAP_DP;
        }
    }

    /// The steppers of the width, with room for the strip between them.
    fn width_row(&mut self) {
        self.text("Width", LABEL_DP);
        self.control(DockControlKind::WidthDown, POPOVER_PAD_DP, MIN_TARGET_DP);
        let up = POPOVER_PAD_DP + MIN_TARGET_DP + WIDTH_STRIP_DP + 2.0 * MIN_GAP_DP;
        self.control(DockControlKind::WidthUp, up, MIN_TARGET_DP);
        self.y += MIN_TARGET_DP + MIN_GAP_DP;
    }

    /// The panel, padded below its lowest part.
    fn finish(self) -> OptionsLayout {
        let below = self
            .controls
            .iter()
            .map(|control| control.rect.max.y)
            .chain(self.labels.iter().map(|(_, rect)| rect.max.y))
            .fold(POPOVER_PAD_DP, f32::max);
        OptionsLayout {
            size: Vec2::new(self.width, below + POPOVER_PAD_DP),
            labels: self.labels,
            controls: self.controls,
        }
    }
}

/// The rectangle of `width` by `height` at `x`, `y`.
fn area(x: f32, y: f32, width: f32, height: f32) -> Aabb {
    Aabb::from_corners(Vec2::new(x, y), Vec2::new(x + width, y + height))
}

fn pen_rows(rows: &mut Rows) {
    rows.text("Pen", TITLE_DP);
    rows.width_row();
    rows.text("Anti-tremor", LABEL_DP);
    let levels = [
        SmoothingLevel::Off,
        SmoothingLevel::Low,
        SmoothingLevel::Medium,
        SmoothingLevel::High,
    ]
    .map(DockControlKind::Smoothing);
    rows.grid(&levels, levels.len());
}

fn eraser_rows(rows: &mut Rows) {
    rows.text("Eraser", TITLE_DP);
    rows.grid(&[DockControlKind::ClearInk], 1);
    rows.text("Locked shapes stay.", LABEL_DP);
}

fn shape_rows(rows: &mut Rows, editor: &Editor, extra_tools: bool) {
    let (count, columns) = if extra_tools {
        (SHAPES.len(), 4)
    } else {
        (SHAPES.len() - 2, 3)
    };
    let shapes: Vec<_> = SHAPES
        .into_iter()
        .take(count)
        .map(DockControlKind::ShapeOption)
        .collect();
    rows.grid(&shapes, columns);
    match editor.tool() {
        Tool::Line | Tool::Arrow => rows.width_row(),
        Tool::Rect | Tool::Ellipse => {
            rows.width_row();
            let switches = [DockControlKind::KeepProportions, DockControlKind::Numbering];
            rows.grid(&switches, switches.len());
        }
        Tool::Grid => {
            grid_size_row(rows, editor);
            rows.width_row();
        }
        Tool::Bucket => rows.text("Tap a shape to fill it with the current colour.", LABEL_DP),
        Tool::Pen | Tool::Eraser | Tool::Text | Tool::Select | Tool::Hand => {}
    }
}

/// The steppers of the columns and of the rows, each pair around its value.
fn grid_size_row(rows: &mut Rows, editor: &Editor) {
    rows.text("Grid size", LABEL_DP);
    let helpers = editor.helpers();
    let half = ((rows.content - MIN_GAP_DP) * 0.5).max(0.0);
    let steppers = [
        (
            [DockControlKind::GridCols(-1), DockControlKind::GridCols(1)],
            helpers.grid_cols,
            "column",
        ),
        (
            [DockControlKind::GridRows(-1), DockControlKind::GridRows(1)],
            helpers.grid_rows,
            "row",
        ),
    ];
    let mut x = POPOVER_PAD_DP;
    for ([less, more], value, unit) in steppers {
        let plus = x + half - MIN_TARGET_DP;
        rows.control(less, x, MIN_TARGET_DP);
        rows.control(more, plus, MIN_TARGET_DP);
        let left = x + MIN_TARGET_DP + MIN_GAP_DP;
        let width = (plus - MIN_GAP_DP - left).max(0.0);
        let many = if value == 1 { "" } else { "s" };
        let text = format!("{value} {unit}{many}");
        rows.labels
            .push((text, area(left, rows.y, width, MIN_TARGET_DP)));
        x += half + MIN_GAP_DP;
    }
    rows.y += MIN_TARGET_DP + MIN_GAP_DP;
}

/// The name on a shape or tool button.
#[must_use]
pub const fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Pen => "Pen",
        Tool::Eraser => "Eraser",
        Tool::Line => "Line",
        Tool::Arrow => "Arrow",
        Tool::Rect => "Rectangle",
        Tool::Ellipse => "Ellipse",
        Tool::Grid => "Grid",
        Tool::Bucket => "Fill",
        Tool::Text => "Text",
        Tool::Select => "Select",
        Tool::Hand => "Hand",
    }
}

/// Whether the current page has an unlocked shape.
#[must_use]
pub fn can_clear(editor: &Editor) -> bool {
    let document = editor.document();
    document.shapes().any(|(id, _)| !document.is_locked(id))
}

/// `event` with `shift` on a pointer event, while `keep` is on and the tool
/// is Rectangle or Ellipse; else `event` as it is.
#[must_use]
pub fn keep_proportions(mut event: InputEvent, keep: bool, tool: Tool) -> InputEvent {
    if keep
        && matches!(tool, Tool::Rect | Tool::Ellipse)
        && let InputEvent::PointerDown { mods, .. }
        | InputEvent::PointerMove { mods, .. }
        | InputEvent::PointerUp { mods, .. } = &mut event
    {
        mods.shift = true;
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;

    use draw_sys::android::lifecycle::SafeInsets;

    use crate::core::command::{Command, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use crate::core::palette::{ColorId, PALETTE_LEN};
    use crate::core::smoothing::SmoothingLevel;
    use crate::shell::app::{TabletShell, dispatch_with_shell};
    use crate::shell::message::Message;
    use crate::shell::settings::{self, SettingChoice};
    use crate::shell::tablet_ui::{
        ActivePopover, DockControlKind, DockEdge, PopoverLayout, TabletUiState, layout_dock,
        layout_popover, safe_rect,
    };
    use crate::shell::ui_text;

    /// A window with the Expanded dock, and one with the Medium dock.
    const LANDSCAPE: Vec2 = Vec2::new(1280.0, 800.0);
    const PORTRAIT: Vec2 = Vec2::new(800.0, 1280.0);
    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    const TOOLS: [Tool; 11] = [
        Tool::Pen,
        Tool::Eraser,
        Tool::Line,
        Tool::Arrow,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Grid,
        Tool::Bucket,
        Tool::Text,
        Tool::Select,
        Tool::Hand,
    ];
    const LEVELS: [SmoothingLevel; 4] = [
        SmoothingLevel::Off,
        SmoothingLevel::Low,
        SmoothingLevel::Medium,
        SmoothingLevel::High,
    ];

    fn must<T>(found: Option<T>, what: &str) -> T {
        let Some(value) = found else {
            panic!("no {what}");
        };
        value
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

    /// Whether `gap` dp or more are between the two, on one of the axes.
    fn apart(a: Aabb, b: Aabb, gap: f32) -> bool {
        let gap = gap - 0.1;
        a.max.x + gap <= b.min.x
            || b.max.x + gap <= a.min.x
            || a.max.y + gap <= b.min.y
            || b.max.y + gap <= a.min.y
    }

    fn rig(viewport: Vec2, tool: Tool) -> (Editor, TabletShell) {
        let mut editor = Editor::new();
        editor.handle(InputEvent::Resize { size: viewport });
        editor.apply(Command::SetTool(tool));
        (editor, TabletShell::new(true))
    }

    fn send(editor: &mut Editor, shell: &mut TabletShell, event: InputEvent) {
        let _ = dispatch_with_shell(editor, shell, event, &mut Vec::new());
    }

    fn drag(editor: &mut Editor, shell: &mut TabletShell, from: Vec2, to: Vec2, mods: Modifiers) {
        let button = PointerButton::Left;
        let down = InputEvent::PointerDown {
            pos: from,
            button,
            mods,
        };
        send(editor, shell, down);
        send(editor, shell, InputEvent::PointerMove { pos: to, mods });
        let up = InputEvent::PointerUp {
            pos: to,
            button,
            mods,
        };
        send(editor, shell, up);
    }

    fn popover(editor: &Editor, shell: &TabletShell) -> Option<PopoverLayout> {
        let dock = layout_dock(editor.viewport(), shell.insets, &shell.ui, editor);
        layout_popover(&dock, &shell.ui, editor)
    }

    /// Taps `kind` in the open popover or, if it is not there, in the dock.
    fn tap(editor: &mut Editor, shell: &mut TabletShell, kind: DockControlKind) {
        let dock = layout_dock(editor.viewport(), shell.insets, &shell.ui, editor);
        let open = layout_popover(&dock, &shell.ui, editor);
        let in_popover = open.iter().flat_map(|popover| &popover.controls);
        let pos = in_popover
            .chain(&dock.controls)
            .find(|control| control.kind == kind)
            .unwrap_or_else(|| panic!("no control {kind:?}"))
            .rect
            .center();
        drag(editor, shell, pos, pos, Modifiers::NONE);
    }

    /// The shapes of the page shown, as text.
    fn shapes(editor: &Editor) -> String {
        format!("{:?}", editor.document().shapes().collect::<Vec<_>>())
    }

    fn draw_rect(editor: &mut Editor, shell: &mut TabletShell) {
        let tool = editor.tool();
        editor.apply(Command::SetTool(Tool::Rect));
        let (from, to) = (Vec2::new(400.0, 400.0), Vec2::new(500.0, 440.0));
        drag(editor, shell, from, to, Modifiers::NONE);
        editor.apply(Command::SetTool(tool));
    }

    fn lock_all(editor: &mut Editor) {
        editor.apply(Command::SelectAll);
        assert!(editor.apply(Command::LockSelection));
    }

    /// The panel of `tool` over a window of 1280×800.
    fn panel(tool: Tool, extra_tools: bool) -> OptionsLayout {
        let (editor, shell) = rig(LANDSCAPE, tool);
        let safe = safe_rect(LANDSCAPE, shell.insets);
        let kind = panel_of(tool).unwrap_or(ActivePopover::Shapes);
        must(layout(kind, safe, &editor, extra_tools), "panel")
    }

    fn kinds(panel: &OptionsLayout) -> Vec<DockControlKind> {
        panel.controls.iter().map(|control| control.kind).collect()
    }

    fn rect_of(panel: &OptionsLayout, kind: DockControlKind) -> Aabb {
        let found = panel.controls.iter().find(|control| control.kind == kind);
        must(found, "control").rect
    }

    // ---- AC-1 pen ------------------------------------------------------------

    #[test]
    fn pen_has_width_and_smoothing() {
        // Assert: the rows of the panel.
        let pen = panel(Tool::Pen, false);
        assert!(near(pen.size.x, 352.0) && near(pen.size.y, 208.0));
        let mut expected = vec![DockControlKind::WidthDown, DockControlKind::WidthUp];
        expected.extend(LEVELS.map(DockControlKind::Smoothing));
        assert_eq!(kinds(&pen), expected);
        let rows: Vec<_> = pen
            .labels
            .iter()
            .map(|(text, rect)| (text.as_str(), rect.min.y.round(), rect.max.y.round()))
            .collect();
        assert_eq!(
            rows,
            [
                ("Pen", 12.0, 44.0),
                ("Width", 44.0, 68.0),
                ("Anti-tremor", 124.0, 148.0),
            ]
        );

        // Assert: the strip of 88 dp is between the two steppers.
        let down = rect_of(&pen, DockControlKind::WidthDown);
        let up = rect_of(&pen, DockControlKind::WidthUp);
        assert!(near(down.min.x, 12.0) && near(down.min.y, 68.0));
        assert!(near(up.min.x, 164.0) && near(up.min.y, 68.0));
        for level in LEVELS {
            let rect = rect_of(&pen, DockControlKind::Smoothing(level));
            assert!(near(rect.min.y, 148.0) && near(rect.width(), 76.0));
        }

        // Act, Assert: from each level to each other one, with the panel open.
        let (mut editor, mut shell) = rig(LANDSCAPE, Tool::Pen);
        tap(&mut editor, &mut shell, DockControlKind::Tool(Tool::Pen));
        for from in LEVELS {
            for to in LEVELS {
                for level in [from, to] {
                    let kind = DockControlKind::Smoothing(level);
                    tap(&mut editor, &mut shell, kind);
                    assert_eq!(editor.smoothing(), level, "{from:?} {to:?}");
                    assert_eq!(shell.ui.popover, ActivePopover::Pen);
                }
            }
        }

        // Act, Assert: the steppers change the width and keep the panel open.
        let before = editor.style().width_px;
        tap(&mut editor, &mut shell, DockControlKind::WidthUp);
        assert!(editor.style().width_px > before);
        tap(&mut editor, &mut shell, DockControlKind::WidthDown);
        assert!(near(editor.style().width_px, before));
        assert_eq!(shell.ui.popover, ActivePopover::Pen);
    }

    #[test]
    fn second_tap_opens_and_third_closes() {
        for (tool, button, panel) in [
            (
                Tool::Pen,
                DockControlKind::Tool(Tool::Pen),
                ActivePopover::Pen,
            ),
            (
                Tool::Eraser,
                DockControlKind::Tool(Tool::Eraser),
                ActivePopover::Eraser,
            ),
            (
                Tool::Line,
                DockControlKind::Shape(Tool::Line),
                ActivePopover::Shapes,
            ),
        ] {
            assert_eq!(panel_of(tool), Some(panel));
            let (mut editor, mut shell) = rig(LANDSCAPE, Tool::Select);
            for expected in [
                ActivePopover::None,
                panel,
                ActivePopover::None,
                panel,
                ActivePopover::None,
            ] {
                tap(&mut editor, &mut shell, button);
                assert_eq!(editor.tool(), tool);
                assert_eq!(shell.ui.popover, expected, "{tool:?}");
            }
        }

        // Act, Assert: another tool closes the panel and only selects.
        let (mut editor, mut shell) = rig(LANDSCAPE, Tool::Pen);
        tap(&mut editor, &mut shell, DockControlKind::Tool(Tool::Pen));
        tap(&mut editor, &mut shell, DockControlKind::Tool(Tool::Eraser));
        assert_eq!(editor.tool(), Tool::Eraser);
        assert_eq!(shell.ui.popover, ActivePopover::None);
    }

    #[test]
    fn text_and_select_have_no_options() {
        for tool in [Tool::Text, Tool::Select] {
            assert_eq!(panel_of(tool), None);
            let button = DockControlKind::Tool(tool);
            let (mut editor, mut shell) = rig(LANDSCAPE, tool);
            let revision = editor.document_revision();

            // Act, Assert: nothing opens and nothing changes.
            tap(&mut editor, &mut shell, button);
            assert_eq!(shell.ui.popover, ActivePopover::None);
            assert_eq!(editor.tool(), tool);
            assert_eq!(editor.document_revision(), revision);

            // Act, Assert: an open popover closes, as with any other button.
            shell.ui.popover = ActivePopover::Zoom;
            tap(&mut editor, &mut shell, button);
            assert_eq!(shell.ui.popover, ActivePopover::None);
            assert_eq!(editor.tool(), tool);
        }
        assert_eq!(panel_of(Tool::Hand), None);
    }

    #[test]
    fn panels_open_beside_their_button() {
        let bars = SafeInsets {
            top: 24.0,
            bottom: 16.0,
            left: 12.0,
            right: 20.0,
        };
        let compact = Vec2::new(640.0, 400.0);
        for viewport in [LANDSCAPE, PORTRAIT, compact] {
            for insets in [SafeInsets::default(), bars] {
                for dock_edge in [DockEdge::Top, DockEdge::Left, DockEdge::Right] {
                    for tool in TOOLS {
                        let Some(kind) = panel_of(tool) else {
                            continue;
                        };
                        let (editor, _) = rig(viewport, tool);
                        let state = TabletUiState {
                            dock_edge,
                            popover: kind,
                            ..TabletUiState::default()
                        };
                        let label = format!("{viewport:?} {insets:?} {dock_edge:?} {tool:?}");
                        let dock = layout_dock(viewport, insets, &state, &editor);
                        let button = dock.controls.iter().find(|control| match control.kind {
                            DockControlKind::Tool(found) => found == tool,
                            DockControlKind::Shape(_)
                            | DockControlKind::OpenPopover(ActivePopover::Shapes) => {
                                kind == ActivePopover::Shapes
                            }
                            _ => false,
                        });
                        let Some(button) = button else {
                            // The Compact dock has no Shapes button.
                            assert!(viewport == compact && kind == ActivePopover::Shapes);
                            continue;
                        };

                        // Act
                        let open = must(layout_popover(&dock, &state, &editor), &label);

                        // Assert: inside the safe area, next to the dock, by the button.
                        let (frame, at) = (open.frame, button.rect.center());
                        assert_eq!(open.kind, kind);
                        assert!(inside(safe_rect(viewport, insets), frame), "{label}");
                        assert!(apart(frame, dock.frame, 8.0), "{label}");
                        let beside = if dock_edge == DockEdge::Top {
                            frame.min.x <= at.x && at.x <= frame.max.x
                        } else {
                            frame.min.y <= at.y && at.y <= frame.max.y
                        };
                        assert!(beside, "{label}");

                        // Assert: the targets, and the texts beside them.
                        for (index, control) in open.controls.iter().enumerate() {
                            let rect = control.rect;
                            assert!(inside(frame, rect), "{label} {control:?}");
                            assert!(rect.width() >= 47.9 && rect.height() >= 47.9, "{label}");
                            for other in &open.controls[index + 1..] {
                                assert!(apart(rect, other.rect, 8.0), "{label} {other:?}");
                            }
                            for (text, area) in &open.labels {
                                assert!(apart(rect, *area, 0.0), "{label} {text}");
                            }
                        }
                        assert!(!open.labels.is_empty(), "{label}");
                        for (text, area) in &open.labels {
                            assert!(inside(frame, *area), "{label} {text}");
                        }
                    }
                }
            }
        }
    }

    // ---- AC-2 shapes ---------------------------------------------------------

    #[test]
    fn grid_has_rows_and_columns() {
        const STEPPERS: [DockControlKind; 4] = [
            DockControlKind::GridCols(-1),
            DockControlKind::GridCols(1),
            DockControlKind::GridRows(-1),
            DockControlKind::GridRows(1),
        ];
        let counted = |count: u32, one: &str| {
            if count == 1 {
                format!("1 {one}")
            } else {
                format!("{count} {one}s")
            }
        };
        let texts = |editor: &Editor, shell: &TabletShell| -> Vec<String> {
            let open = must(popover(editor, shell), "Shapes panel");
            open.labels.into_iter().map(|(text, _)| text).collect()
        };

        // Assert: only the Grid tool has them, all in one row.
        for tool in TOOLS {
            let found = panel(tool, false);
            for stepper in STEPPERS {
                let has = kinds(&found).contains(&stepper);
                assert_eq!(has, tool == Tool::Grid, "{tool:?} {stepper:?}");
            }
        }
        let grid = panel(Tool::Grid, false);
        assert!(near(grid.size.y, 288.0));
        for (stepper, x) in STEPPERS.into_iter().zip([12.0, 180.0, 236.0, 404.0]) {
            let rect = rect_of(&grid, stepper);
            assert!(near(rect.min.x, x) && near(rect.min.y, 148.0), "{rect:?}");
            assert!(near(rect.width(), 48.0) && near(rect.height(), 48.0));
        }

        // Act, Assert: each stepper changes its own value and the label.
        let (mut editor, mut shell) = rig(LANDSCAPE, Tool::Grid);
        shell.ui.popover = ActivePopover::Shapes;
        let start = (editor.helpers().grid_cols, editor.helpers().grid_rows);
        for (stepper, cols, rows) in [
            (STEPPERS[1], start.0 + 1, start.1),
            (STEPPERS[3], start.0 + 1, start.1 + 1),
            (STEPPERS[0], start.0, start.1 + 1),
            (STEPPERS[2], start.0, start.1),
        ] {
            tap(&mut editor, &mut shell, stepper);
            let helpers = editor.helpers();
            assert_eq!((helpers.grid_cols, helpers.grid_rows), (cols, rows));
            assert_eq!(shell.ui.popover, ActivePopover::Shapes);
            assert_eq!(
                texts(&editor, &shell),
                [
                    "Grid size".to_owned(),
                    counted(cols, "column"),
                    counted(rows, "row"),
                    "Width".to_owned(),
                ]
            );
        }

        // Act, Assert: one column and one row.
        while editor.helpers().grid_cols > 1 {
            editor.apply(Command::GridCols(-1));
        }
        while editor.helpers().grid_rows > 1 {
            editor.apply(Command::GridRows(-1));
        }
        assert_eq!(texts(&editor, &shell)[1..3], ["1 column", "1 row"]);
    }

    #[test]
    fn shapes_have_names_that_fit() {
        let named = [
            (Tool::Line, "Line"),
            (Tool::Arrow, "Arrow"),
            (Tool::Rect, "Rectangle"),
            (Tool::Ellipse, "Ellipse"),
            (Tool::Grid, "Grid"),
            (Tool::Bucket, "Fill"),
            (Tool::Text, "Text"),
            (Tool::Select, "Select"),
        ];
        // The text of a button at 13 px, after an icon of 18 and a gap of 6,
        // with 4 at each side.
        let fits = |text: &str, rect: Aabb| {
            let width = ui_text::measure(text, 13).width;
            assert!(width + 32.0 <= rect.width(), "{text} {width} {rect:?}");
        };

        for (tool, name) in named {
            assert_eq!(tool_name(tool), name);
        }
        for (tool, name) in [
            (Tool::Pen, "Pen"),
            (Tool::Eraser, "Eraser"),
            (Tool::Hand, "Hand"),
        ] {
            assert_eq!(tool_name(tool), name);
        }

        // Assert: the order, the columns and the names, for each tool.
        for (extra, count, columns) in [(false, 6, 3), (true, 8, 4)] {
            for (tool, _) in named {
                let (editor, shell) = rig(LANDSCAPE, tool);
                let safe = safe_rect(LANDSCAPE, shell.insets);
                let found = layout(ActivePopover::Shapes, safe, &editor, extra);
                let found = must(found, "Shapes panel");
                assert!(near(found.size.x, 464.0));
                let width = (440.0 - 8.0 * (columns as f32 - 1.0)) / columns as f32;
                for (index, (shape, name)) in named.into_iter().take(count).enumerate() {
                    let control = found.controls[index];
                    assert_eq!(control.kind, DockControlKind::ShapeOption(shape));
                    let (column, row) = (index % columns, index / columns);
                    assert!(near(
                        control.rect.min.x,
                        12.0 + column as f32 * (width + 8.0)
                    ));
                    assert!(near(control.rect.min.y, 12.0 + row as f32 * 56.0));
                    assert!(near(control.rect.width(), width));
                    fits(name, control.rect);
                }
                let options = found.controls.iter();
                let options = options.filter(|c| matches!(c.kind, DockControlKind::ShapeOption(_)));
                assert_eq!(options.count(), count);
            }
        }

        // Assert: the height and the texts by tool, and that these fit.
        for (tool, height, texts) in [
            (Tool::Line, 208.0, vec!["Width"]),
            (Tool::Arrow, 208.0, vec!["Width"]),
            (Tool::Rect, 264.0, vec!["Width"]),
            (Tool::Ellipse, 264.0, vec!["Width"]),
            (
                Tool::Bucket,
                160.0,
                vec!["Tap a shape to fill it with the current colour."],
            ),
            (Tool::Select, 128.0, vec![]),
        ] {
            let found = panel(tool, false);
            assert!(near(found.size.y, height), "{tool:?} {:?}", found.size);
            let listed: Vec<_> = found.labels.iter().map(|(text, _)| text.as_str()).collect();
            assert_eq!(listed, texts, "{tool:?}");
        }
        for tool in [Tool::Pen, Tool::Eraser, Tool::Grid, Tool::Bucket] {
            for (text, rect) in panel(tool, false).labels {
                assert!(
                    ui_text::measure(&text, 13).width <= rect.width(),
                    "{text} {rect:?}"
                );
            }
        }
        let rect = panel(Tool::Rect, false);
        fits(
            "Keep proportions",
            rect_of(&rect, DockControlKind::KeepProportions),
        );
        fits(
            "Number the shapes",
            rect_of(&rect, DockControlKind::Numbering),
        );

        // Assert: Text and Select show only where the dock has no Text button.
        for (viewport, dock_edge, extra) in [
            (LANDSCAPE, DockEdge::Top, false),
            (LANDSCAPE, DockEdge::Left, true),
            (LANDSCAPE, DockEdge::Right, true),
            (PORTRAIT, DockEdge::Top, true),
        ] {
            let (editor, mut shell) = rig(viewport, Tool::Line);
            shell.ui.dock_edge = dock_edge;
            shell.ui.popover = ActivePopover::Shapes;
            let open = must(popover(&editor, &shell), "Shapes panel");
            for tool in [Tool::Text, Tool::Select] {
                let kind = DockControlKind::ShapeOption(tool);
                let has = open.controls.iter().any(|control| control.kind == kind);
                assert_eq!(has, extra, "{viewport:?} {dock_edge:?} {tool:?}");
            }
        }
    }

    #[test]
    fn choosing_a_shape_keeps_the_panel_open() {
        let (mut editor, mut shell) = rig(PORTRAIT, Tool::Pen);
        let button = DockControlKind::OpenPopover(ActivePopover::Shapes);
        tap(&mut editor, &mut shell, button);

        // Act, Assert: each shape, and the shape in use once more.
        for tool in [
            Tool::Line,
            Tool::Arrow,
            Tool::Rect,
            Tool::Ellipse,
            Tool::Grid,
            Tool::Bucket,
        ] {
            for _ in 0..2 {
                tap(&mut editor, &mut shell, DockControlKind::ShapeOption(tool));
                assert_eq!(editor.tool(), tool);
                assert_eq!(shell.ui.popover, ActivePopover::Shapes, "{tool:?}");
            }
        }

        // Act, Assert: Text and Select close it, also when in use.
        for tool in [Tool::Text, Tool::Select] {
            for _ in 0..2 {
                shell.ui.popover = ActivePopover::Shapes;
                tap(&mut editor, &mut shell, DockControlKind::ShapeOption(tool));
                assert_eq!(editor.tool(), tool);
                assert_eq!(shell.ui.popover, ActivePopover::None, "{tool:?}");
            }
        }
    }

    #[test]
    fn switches_show_for_rectangle_and_ellipse() {
        const SWITCHES: [DockControlKind; 2] =
            [DockControlKind::KeepProportions, DockControlKind::Numbering];
        for tool in TOOLS {
            let found = panel(tool, true);
            let closed = matches!(tool, Tool::Rect | Tool::Ellipse);
            for switch in SWITCHES {
                assert_eq!(kinds(&found).contains(&switch), closed, "{tool:?}");
            }
            if closed {
                let [keep, number] = SWITCHES.map(|switch| rect_of(&found, switch));
                assert!(near(keep.min.x, 12.0) && near(keep.width(), 216.0));
                assert!(near(number.min.x, 236.0) && near(number.width(), 216.0));
                assert!(near(keep.min.y, 204.0) && near(number.min.y, 204.0));
            }
        }

        // Act, Assert: each tap flips its own switch; the panel stays open.
        let (mut editor, mut shell) = rig(LANDSCAPE, Tool::Rect);
        shell.ui.popover = ActivePopover::Shapes;
        assert!(!shell.ui.keep_proportions);
        let numbering = editor.helpers().numbering;
        for turn in [true, false] {
            tap(&mut editor, &mut shell, SWITCHES[0]);
            assert_eq!(shell.ui.keep_proportions, turn);
            tap(&mut editor, &mut shell, SWITCHES[1]);
            assert_eq!(editor.helpers().numbering, numbering != turn);
            assert_eq!(shell.ui.popover, ActivePopover::Shapes);
        }
    }

    #[test]
    fn keep_proportions_acts_as_shift() {
        // The shapes after a drag of 100×40.
        let drawn = |tool: Tool, keep: bool, mods: Modifiers| {
            let (mut editor, mut shell) = rig(LANDSCAPE, tool);
            shell.ui.keep_proportions = keep;
            let (from, to) = (Vec2::new(400.0, 400.0), Vec2::new(500.0, 440.0));
            drag(&mut editor, &mut shell, from, to, mods);
            assert!(!editor.document().is_empty(), "{tool:?}");
            shapes(&editor)
        };

        for tool in [Tool::Rect, Tool::Ellipse] {
            let shift = drawn(tool, false, SHIFT);
            assert_ne!(shift, drawn(tool, false, Modifiers::NONE), "{tool:?}");
            assert_eq!(drawn(tool, true, Modifiers::NONE), shift, "{tool:?}");
            assert_eq!(drawn(tool, true, SHIFT), shift, "{tool:?}");
        }
        for tool in [Tool::Line, Tool::Pen] {
            for mods in [Modifiers::NONE, SHIFT] {
                let plain = drawn(tool, false, mods);
                assert_eq!(drawn(tool, true, mods), plain, "{tool:?}");
            }
        }

        // Assert: only the pointer events change, and only for the two tools.
        let pos = Vec2::new(1.0, 2.0);
        let moved = |mods| InputEvent::PointerMove { pos, mods };
        let plain = Modifiers::NONE;
        assert_eq!(
            keep_proportions(moved(plain), true, Tool::Rect),
            moved(SHIFT)
        );
        assert_eq!(
            keep_proportions(moved(plain), false, Tool::Rect),
            moved(plain)
        );
        assert_eq!(
            keep_proportions(moved(plain), true, Tool::Grid),
            moved(plain)
        );
        let key = InputEvent::KeyDown {
            key: Key::Z,
            mods: plain,
        };
        assert_eq!(keep_proportions(key.clone(), true, Tool::Rect), key);
    }

    // ---- AC-3 eraser ---------------------------------------------------------

    #[test]
    fn eraser_offers_clear() {
        // Assert: the rows of the panel.
        let eraser = panel(Tool::Eraser, false);
        assert!(near(eraser.size.x, 300.0) && near(eraser.size.y, 136.0));
        assert_eq!(kinds(&eraser), [DockControlKind::ClearInk]);
        let row = rect_of(&eraser, DockControlKind::ClearInk);
        assert!(near(row.min.y, 44.0) && near(row.width(), 276.0));
        let width = ui_text::measure("Clear the ink on this page", 13).width;
        assert!(width + 32.0 <= row.width());
        let texts: Vec<_> = eraser
            .labels
            .iter()
            .map(|(text, _)| text.as_str())
            .collect();
        assert_eq!(texts, ["Eraser", "Locked shapes stay."]);

        // Arrange: a shape on each of two pages.
        let (mut editor, mut shell) = rig(LANDSCAPE, Tool::Eraser);
        draw_rect(&mut editor, &mut shell);
        editor.apply(Command::GoToPage(1));
        draw_rect(&mut editor, &mut shell);
        let before = shapes(&editor);

        // Act
        tap(&mut editor, &mut shell, DockControlKind::Tool(Tool::Eraser));
        assert_eq!(shell.ui.popover, ActivePopover::Eraser);
        tap(&mut editor, &mut shell, DockControlKind::ClearInk);

        // Assert: only this page is empty, and the message has *Undo*.
        assert_eq!(shell.ui.popover, ActivePopover::None);
        assert_eq!(editor.tool(), Tool::Eraser);
        assert!(!editor.page_has_shapes(1) && editor.page_has_shapes(0));
        let cleared = Message::page_cleared(1, false, editor.document_revision());
        assert_eq!(shell.messages.message(), Some(&cleared));

        // Act, Assert: one undo step brings the shapes back.
        editor.apply(Command::Undo);
        assert_eq!(shapes(&editor), before);
    }

    #[test]
    fn clear_needs_an_unlocked_shape() {
        // Arrange: an empty page, then one with only a locked shape.
        let (mut editor, mut shell) = rig(LANDSCAPE, Tool::Eraser);
        for locked in [false, true] {
            if locked {
                draw_rect(&mut editor, &mut shell);
                assert!(can_clear(&editor));
                lock_all(&mut editor);
                editor.apply(Command::SetTool(Tool::Eraser));
            }
            let (before, revision) = (shapes(&editor), editor.document_revision());

            // Act, Assert: the tap does nothing, and the panel stays.
            assert!(!can_clear(&editor));
            shell.ui.popover = ActivePopover::Eraser;
            tap(&mut editor, &mut shell, DockControlKind::ClearInk);
            assert_eq!(shell.ui.popover, ActivePopover::Eraser);
            assert_eq!(editor.document_revision(), revision);
            assert_eq!(shapes(&editor), before);
            assert_eq!(shell.messages.message(), None);
            shell.ui.popover = ActivePopover::None;
        }

        // Act, Assert: beside an unlocked shape, only the locked one stays.
        let locked = shapes(&editor);
        draw_rect(&mut editor, &mut shell);
        assert!(can_clear(&editor));
        shell.ui.popover = ActivePopover::Eraser;
        tap(&mut editor, &mut shell, DockControlKind::ClearInk);
        assert_eq!(shapes(&editor), locked);
        let cleared = Message::page_cleared(0, true, editor.document_revision());
        assert_eq!(shell.messages.message(), Some(&cleared));
    }

    // ---- AC-4 style panel ----------------------------------------------------

    #[test]
    fn every_style_control_has_a_place() {
        // Assert: Style has only the colours, in one row, for every tool.
        let colours: Vec<_> = (0..PALETTE_LEN)
            .filter_map(|id| ColorId::new(u8::try_from(id).ok()?))
            .map(DockControlKind::ColorDot)
            .collect();
        for tool in TOOLS {
            let (editor, mut shell) = rig(LANDSCAPE, tool);
            shell.ui.popover = ActivePopover::Style;
            let style = must(popover(&editor, &shell), "Style panel");
            let listed: Vec<_> = style.controls.iter().map(|control| control.kind).collect();
            assert_eq!(listed, colours, "{tool:?}");
            assert!(near(style.frame.height(), 72.0));
            assert_eq!(style.labels, Vec::new());
        }

        // Assert: the other controls, by the panel that has them now.
        for (tool, control) in [
            (Tool::Pen, DockControlKind::WidthDown),
            (Tool::Pen, DockControlKind::WidthUp),
            (Tool::Pen, DockControlKind::Smoothing(SmoothingLevel::Off)),
            (Tool::Line, DockControlKind::WidthDown),
            (Tool::Line, DockControlKind::WidthUp),
            (Tool::Arrow, DockControlKind::WidthUp),
            (Tool::Rect, DockControlKind::WidthUp),
            (Tool::Ellipse, DockControlKind::WidthUp),
            (Tool::Grid, DockControlKind::WidthUp),
            (Tool::Rect, DockControlKind::Numbering),
            (Tool::Ellipse, DockControlKind::Numbering),
            (Tool::Grid, DockControlKind::GridCols(1)),
            (Tool::Grid, DockControlKind::GridRows(1)),
        ] {
            assert!(kinds(&panel(tool, false)).contains(&control), "{control:?}");
        }
        let settings = settings::layout(LANDSCAPE, SafeInsets::default());
        for choice in [
            SettingChoice::Snap,
            SettingChoice::Dots,
            SettingChoice::Smoothing(SmoothingLevel::Off),
        ] {
            let has = settings.choices.iter().any(|&(found, _)| found == choice);
            assert!(has, "{choice:?}");
        }

        // Assert: a popover of another kind has no layout here.
        let (editor, _) = rig(LANDSCAPE, Tool::Pen);
        let safe = safe_rect(LANDSCAPE, SafeInsets::default());
        for kind in [
            ActivePopover::None,
            ActivePopover::Style,
            ActivePopover::Zoom,
            ActivePopover::Export,
            ActivePopover::Drawing,
            ActivePopover::Insert,
        ] {
            assert_eq!(layout(kind, safe, &editor, false), None, "{kind:?}");
        }
    }
}
