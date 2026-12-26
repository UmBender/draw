---
id: T262
title: Tool options on a second tap
status: review
wave: 132
branch: task/T262-tool-options-on-a-second-tap
depends_on: [T259]
adrs: [ADR-T262-1]
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T262 Tool options on a second tap

## Goal

Tapping the tool in use opens its options beside it.

Idea `O3` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.
- (2026-12-25) `Command::Page(PageAction::Clear, None)` clears the unlocked shapes of the current page; `app::apply_and_report` runs the commands of `TabletRoute::Apply`.
- (2026-12-25) In the Medium dock, *Text* and *Select* are only in the Shapes popover. The Compact dock has neither them nor a Shapes button.

## Spec

The spec step may rename or add tests; it may not drop a criterion.
Tests are in `shell::tool_options::tests` unless another module is named.

- **AC-1** — **Pen.** Width and smoothing.
  *Tests:*
  - `pen_has_width_and_smoothing`: the second tap on Pen opens the panel with the controls of *Panels*; the chosen level follows the editor; each level can be reached from each other one, and the panel stays open.
  - `second_tap_opens_and_third_closes`: Pen, Eraser and the landscape Shapes button; the first tap on a tool not in use only selects it.
  - `text_and_select_have_no_options`: a second tap changes neither the editor nor the popover.
  - `panels_open_beside_their_button`: each panel on the top, left and right edge, in 1280×800, 800×1280 and 640×400, with and without insets: the frame is inside the safe area and does not cover the dock; targets are at least 48 dp, 8 dp apart, inside the frame.
- **AC-2** — **Shapes.** The shapes with names, fill, *Keep proportions*, *Number the shapes*, and rows and columns for the grid.
  *Tests:*
  - `grid_has_rows_and_columns`: the four steppers and the labels `3 columns` and `3 rows` with the present values, singular for 1; only with the Grid tool.
  - `shapes_have_names_that_fit`: the order and names of *Panels*, each measured inside its button; *Text* and *Select* only when the dock has no Text button.
  - `choosing_a_shape_keeps_the_panel_open`: *Text* and *Select* close it.
  - `switches_show_for_rectangle_and_ellipse`: both switches, only with those tools; numbering is `Command::ToggleNumbering`.
  - `keep_proportions_acts_as_shift`: a drag of 100×40 with the switch gives the same shape as with `Shift`, for Rectangle and Ellipse; switch and `Shift` together give that shape too; Line, Pen and an off switch are unchanged. Through `app::dispatch_with_shell`.
- **AC-3** — **Eraser.** *Clear the ink on this page*, with *Undo*.
  *Tests:*
  - `eraser_offers_clear`: the row clears the current page only, closes the panel and shows the message with *Undo*, which brings the shapes back.
  - `clear_needs_an_unlocked_shape`: disabled on an empty page and on one with only locked shapes, where a tap is swallowed; locked shapes stay.
- **AC-4** — **Style panel.** Keeps only colours; nothing it had is lost.
  *Tests:*
  - `every_style_control_has_a_place`: the panel has only the colours of the palette, and each old control is where *Places* says.
  - `shell::settings::tests::panel_shows_every_setting`, `panel_fits_every_window`, `settings_round_trip` (192 combinations), `file_text_is_pinned`, `changes_made_elsewhere_are_saved`: extended with *Snap to other shapes*.
  - `shell::settings::tests::file_without_snap_gives_off`: a file written by T260 keeps its other values.
  - `shell::back::tests::back_closes_the_tool_options`: one Back closes only the panel, for the three panels.

### Panels

Sizes in dp: padding 12, gap 8, button 48, title 32, label or hint 24. A panel is as wide as the table says, or the safe width − 16 when that is less. Rows go down in this order; equal columns share the width.

| Panel | Width | Rows |
|---|---|---|
| `Pen` | 352 | title `Pen`; label `Width`, then `WidthDown`, the present width strip, `WidthUp`; label `Anti-tremor`, then `Off`, `Low`, `Medium`, `High` |
| `Eraser` | 300 | title `Eraser`; `Clear the ink on this page`; hint `Locked shapes stay.` |
| `Shapes` | 464 | shapes; then by tool, as below |

- Shapes, without a title: `Line`, `Arrow`, `Rectangle`, `Ellipse`, `Grid`, `Fill` in 3 columns; with `Text` and `Select` after them, 8 in 4 columns.
- Line, Arrow, Rectangle, Ellipse, Grid: label `Width` and its row.
- Grid, before the width: label `Grid size`, then `−`, `3 columns`, `+`, `−`, `3 rows`, `+` in one row.
- Rectangle and Ellipse, after the width: `Keep proportions` and `Number the shapes` side by side.
- Fill: only the hint `Tap a shape to fill it with the current colour.`
- Another tool in use (Medium dock): only the shapes.

There is a gap of 8 between a row of buttons and what follows it, and none between a label or title and its row.

### Places

| Old control | New place |
|---|---|
| Colours | Style |
| Width | `Pen`, `Shapes` |
| Smoothing | `Pen` (and the settings) |
| Smart Snap | Settings, *Snap to other shapes* |
| Dots | Settings and the Pages panel, as today |
| Numbering, grid size | `Shapes` |

### Types and signatures

`src/shell/tool_options.rs` (new; module line in `src/shell/mod.rs`):

```rust
/// The parts of a panel, from its own corner.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionsLayout {
    pub size: Vec2,
    pub labels: Vec<(String, Aabb)>, // titles, labels, hints, grid values
    pub controls: Vec<DockControl>,
}
/// The panel of `tool`; `None` for Text, Select and Hand.
pub const fn panel_of(tool: Tool) -> Option<ActivePopover>;
/// `extra_tools`: Text and Select too. `None` for a popover of another kind.
pub fn layout(panel: ActivePopover, safe: Aabb, editor: &Editor,
    extra_tools: bool) -> Option<OptionsLayout>;
/// The name on a shape or tool button.
pub const fn tool_name(tool: Tool) -> &'static str;
/// Whether the current page has an unlocked shape.
pub fn can_clear(editor: &Editor) -> bool;
/// `event` with `shift` on a pointer event, while `keep` is on and the tool
/// is Rectangle or Ellipse; else `event` as it is.
pub fn keep_proportions(event: InputEvent, keep: bool, tool: Tool) -> InputEvent;
```

`src/shell/tablet_ui.rs`:

- `ActivePopover` gets `Pen` and `Eraser`. `TabletUiState` gets `pub keep_proportions: bool` (off at start, not saved). `PopoverLayout` gets `pub labels: Vec<(String, Aabb)>`, empty for the other popovers.
- `DockControlKind` gets `ShapeOption(Tool)`, `Smoothing(SmoothingLevel)`, `KeepProportions`, `ClearInk`; it loses `CycleSmoothing`, `SmartSnap`, `GridSnap`. `WidthDown`, `WidthUp`, `Numbering`, `GridCols`, `GridRows` stay.
- `TabletRoute` gets `Smoothing(SmoothingLevel)`; `app::serve_route` applies it with `Settings::of(…).with(SettingChoice::Smoothing(level)).apply(…)`.
- `anchor_popover_origin`: `Pen` and `Eraser` anchor at `Tool(Pen)` and `Tool(Eraser)`.
- `route_dock_control`:
  - `Tool(t)` not in use: as today. In use: toggles `panel_of(t)`; without a panel, closes an open popover (`Redraw`) or gives `Swallow`.
  - `Shape(t)` and `OpenPopover(Shapes)`: as today.
  - `ShapeOption(t)`: `Apply(SetTool(t))`, or `Swallow` for the tool in use. Closes the popover only for Text and Select, also when in use (then `Redraw`).
  - `KeepProportions`: flips the flag, `Redraw`. `ClearInk`: `Swallow` when `can_clear` is false; else closes the popover and gives `Apply(Page(Clear, None))`.
- `layout_shapes_popover` goes; the Style popover is one row of colours. The width strip is drawn in `Pen` and `Shapes`. Switches and the chosen level use the active look.

`src/shell/app.rs`: `serve_route` passes the event of `TabletRoute::Forward` through `keep_proportions` before anything else.

`src/shell/settings.rs`: `Settings` gets `pub snap: bool` (`helpers().smart_snap`, changed with `ToggleSmartSnap`), `SettingChoice::Snap` (flips, label `Snap to other shapes`) comes last. The file gets a last line `snap off` or `snap on`. Panel: tall, the two switches share the row equally; short, the two switches share what *Done* leaves of its row, with gaps of 8. The heights do not change.

`src/shell/back.rs`: the new popovers are closed like the others.

## Out of scope

- Anything the criteria do not name.
- A Shapes button in the Compact dock.

## Files owned

- `src/shell/tool_options.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/back.rs`
- `src/shell/app.rs` (wiring)
- `src/shell/settings.rs` (*Snap to other shapes*; widened by the batch plan)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T262): …`
- [x] tests — `test(T262): …`
- [x] models — `feat(T262): …`
- [x] behaviour — `feat(T262): …`
- [x] quality — `chore(T262): …`
- [x] docs — `docs(T262): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-25 — UNATTENDED CHOICE: one popover per tool, *Keep proportions* as `shift` set by the shell, and `snap` in the settings file ([[ADR-T262-1 Tool options in dock popovers]]).
- 2026-12-25 — UNATTENDED CHOICE: the Shapes button of the Medium dock opens the panel on the first tap, as today, and keeps *Text* and *Select* there, since that dock has no other button for them.
- 2026-12-25 — UNATTENDED CHOICE: the Compact dock gets no Shapes button. Numbering and the grid size, which its Style panel had, are there only in the command list.
- 2026-12-25 — UNATTENDED CHOICE: the width keeps its steppers instead of the chips of the prototype, and both switches show for Rectangle and Ellipse, which are the shapes that numbering numbers.
- 2026-12-25 — Left for the tests step: check that the command list has numbering and the grid size, how to read the lock of a shape for `can_clear`, and that the names fit at the label size. Update the tests that pin the old Style panel, the Shapes popover (`tablet_ui.rs`, near `must(layout_popover(…), "Style popover")` and the icon table) and the counts in `settings.rs`, with a line here for each.
- 2026-12-25 — Tests written; they do not compile until the types of *Types and signatures* exist. Checked: the command list has numbering and the grid size (`keymap.rs`), and the lock of a shape is `Document::is_locked`.
- 2026-12-25 — Old tests changed: `style_popover_routes_six_colours` (was `…_width_smoothing_helpers_and_grid_steppers`) routes only colours; the icon table of `popover_controls_dispatch_icons_and_stroke_width_tiers` has the new controls; `settings.rs` has 13 choices, 192 combinations and a sixth line in the file. New in `tablet_ui.rs`: `tool_option_controls_show_their_state`.
- 2026-12-25 — For the models step: `SmoothingLevel` is in `core::smoothing`. `KeepProportions` and `Smoothing` have no icon, `ClearInk` has `Icon::Delete`, `ShapeOption` the icon of its tool. A button with a name draws it at 13 px after an icon of 18 and a gap of 6.
- 2026-12-25 — Models committed (`cargo build` passes). Behaviour left: `todo!()` in `tool_options.rs` (`layout`, `can_clear`, `keep_proportions`) and in `tablet_ui.rs` (`layout_popover` for Pen and Eraser, the four new arms of `route_dock_control`, the second tap on `Tool(t)`); Shapes popover through `tool_options::layout`, labels drawn; `anchor_popover_origin`; `serve_route` passes `Forward` through `keep_proportions`; remove `CycleSmoothing`, `SmartSnap`, `GridSnap` and `layout_shapes_popover`, one colour row in Style; `snap` in `Settings::apply`, `to_text`, `parse`, panel layout and `SettingsFile` changes; `back.rs` if needed.
- 2026-12-25 — BLOCKED (batch): two committed tests cannot pass with code that follows the spec. (1) `shell::settings::tests::tap_applies_the_choice_at_once` flips only `Dots` as a switch; for `Snap` from `OTHER` (`snap: true`) the tap turns it off, and the test then asserts `is_chosen`, which is false. Recommended fix: `if matches!(choice, SettingChoice::Dots | SettingChoice::Snap)`, asserting `now.snap == !from.snap` for `Snap`. (2) `shell::tool_options::tests::shapes_have_names_that_fit`: with *Text* and *Select* the four columns of the 456 dp panel are 102 dp wide, which leaves 70 dp for a name, and `Rectangle` at 13 px in the menu font is wider. Recommended fix: a panel of 464 dp for *Shapes* in *Panels* and in the tests that pin 456 (columns of 104 dp), after checking that 72 dp is enough; or a margin of 3 dp at each side in the helper `fits`. The behaviour is written and stashed as `batch-T262-2026-12-25`: with it, the other 1056 library tests pass and only these two fail (clippy, fmt and `scripts/check.sh` not run). Run `git stash pop` on this branch after the fix.
- 2026-12-25 — Unblocked. The test of the settings treats *Snap to other shapes* as a switch, like *Dots*. The *Shapes* panel is 464 dp wide, so `Rectangle` fits in a column of 104 dp; the positions that the tests pin for the grid steppers and the two switches moved with it.
- 2026-12-25 — To check on the tablet: the panel beside each tool, with the dock on top, left and right.
