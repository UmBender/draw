---
id: T266
title: Gesture guide
status: done
wave: 136
branch: task/T266-gesture-guide
depends_on: [T263, T260]
adrs: []
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T266 Gesture guide

## Goal

One screen in the drawing menu shows what the pen and the fingers do.

Idea `O4` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

- **AC-1** — **Screen.** *Gestures* lists each pen and finger gesture with a short sentence; it never opens by itself.
  *Tests:*
  - `shell::gesture_guide::tests::guide_lists_every_gesture` — the rows, their order and their exact words, with and without *Back*
  - `shell::gesture_guide::tests::guide_opens_only_from_its_row` — closed in a new shell; no other row of the drawing menu opens it; *Gestures* opens it, commits an open text and closes the popover
  - `shell::gesture_guide::tests::guide_fits_every_window` — the panel is in the safe area, *Done* is at least 48 dp, rows do not overlap, two columns or one, every word fits its column
  - `shell::gesture_guide::tests::guide_scrolls_with_the_finger` — a drag and the wheel scroll within the limits; a short window reaches the last row; non-finite input changes nothing
  - `shell::gesture_guide::tests::done_outside_and_keys_close_the_guide`
  - `shell::drawing_menu::tests::menu_lists_the_drawing_actions` (updated) — *Gestures* between *Settings* and *All commands*
  - `shell::back::tests::back_closes_the_gesture_guide`
  - `shell::app` tests: `gesture_guide_takes_every_touch` — finger and pen taps reach the guide and never the canvas
  - `shell::canvas_menu::tests::never_opens_over_something_open` (extended) and `shell::app` tests: `received_file_waits_for_the_gesture` (extended), what an arriving file closes
- **AC-2** — **True.** The list is built from the present settings, so that it matches what a finger does now.
  *Tests:*
  - `shell::gesture_guide::tests::guide_follows_the_finger_setting` — the row changes with `finger_draws`, and with the Text tool, where one finger acts as the pen whatever the setting
  - `shell::app` tests: `guide_says_what_one_finger_does` — a finger dragged over the canvas moves the page exactly when the row says so

### Rows

Checked against the code of `main` at `5977530`. `title` then `text`, in this order:

| # | Title | Text | True because |
|---|-------|------|--------------|
| 1 | `Pen` | `Draws with the tool in use` | `TouchRouter::handle_pen` sends the left button |
| 2 | `Pen, held still at the end` | `Pen tool: makes a clean shape` | `pending_hold_deadline_ms` asks for `Tool::Pen` |
| 3 | `Pen, scribbled back and forth` | `Pen tool: erases what it covers` | `scribbled_out` in `tools/pen.rs` (T268) |
| 4 | `Pen button or eraser end` | `Erases` | `handle_pen`: `ToolType::Eraser` or `stylus_primary` |
| 5 | `One finger` | `Moves the page`, or `Draws with the tool in use` when `finger_acts` | `set_finger_draws` in `app.rs` |
| 6 | `Two fingers` | `Move and zoom the page` | `FingerMode::Pinching` |
| 7 | `Two-finger tap` | `Undo` | `on_finger_up`, 2 fingers |
| 8 | `Three-finger tap` | `Redo` | `on_finger_up`, 3 fingers |
| 9 | `Finger, held on the canvas` | `Menu: paste, select all, image` | T263 |
| 10 | `Tap the tool in use` | `Pen, eraser and shape options` | T262; Text and Select have none |
| 11 | `Back` | `Closes what is open` | `back.rs`; only on Android |

### Contract

New file `src/shell/gesture_guide.rs`, modelled on `src/shell/settings.rs`; `pub mod gesture_guide;` in `src/shell/mod.rs`.

```rust
/// What the rows depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuideFacts {
    /// One finger works with the tool in use instead of moving the page.
    pub finger_acts: bool,
    /// The device has a Back key or gesture.
    pub back: bool,
}
impl GuideFacts {
    /// `shell.finger_acts(editor)` and `cfg!(target_os = "android")`.
    #[must_use]
    pub fn of(editor: &Editor, shell: &TabletShell) -> Self;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuideRow { pub title: &'static str, pub text: &'static str }

/// The rows of the table above, in order; row 11 only with `facts.back`.
#[must_use]
pub fn rows(facts: GuideFacts) -> Vec<GuideRow>;

/// The open guide. `Default` is at the top with no finger down.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GestureGuide {
    /// How far the rows are scrolled, in dp.
    pub scroll: f32,
    /// The finger that is down on the rows.
    press: Option<Press>, // private: origin: Vec2, scroll: f32 at the press, dragging: bool
}

#[derive(Debug, Clone, PartialEq)]
pub struct GuideLayout {
    pub frame: Aabb,
    pub title: Aabb,
    /// Where the rows show.
    pub clip: Aabb,
    /// The rows that meet `clip`, already scrolled; their rectangles are not cut.
    pub rows: Vec<(GuideRow, Aabb)>,
    pub max_scroll: f32,
    pub done: Aabb,
}
#[must_use]
pub fn layout(viewport: Vec2, insets: SafeInsets, facts: GuideFacts, scroll: f32) -> GuideLayout;

/// As `settings::open`: commits an open text, closes the popover, opens the guide.
pub fn open(editor: &mut Editor, shell: &mut TabletShell, effects: &mut Vec<Effect>) -> bool;
/// Gives `event` to the open guide; whether the view needs a redraw.
pub fn handle(editor: &Editor, shell: &mut TabletShell, event: &InputEvent) -> bool;
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, layout: &GuideLayout);
```

**Layout**, in dp. Margin 8 on each side of the safe area, width at most 680, padding 16. Title 40 high at the top, *Done* 96 × 48 in the bottom right corner, a gap of 8 above it. Rows are 56 high. With an inner width (width less the padding) of 616 or more there are two columns, 16 apart, filled top to bottom and then left to right (`rows.len().div_ceil(2)` in the first); else one. The frame is centred in the safe area and as high as its content, but never higher than the safe area less the margins; `clip` takes what the title and *Done* leave. `max_scroll` is the height of the rows less that of `clip`, not below 0; `scroll` is clamped to `0..=max_scroll`, and a non-finite one counts as 0. No size is negative in a tiny window.

**Events** (`handle`):

- `Escape`, `Enter`, or a left press on *Done* or outside `frame`: closes (`shell.gesture_guide = None`), `true`.
- A left press in `clip`: remembers the finger; `false`. Any other press in the frame: `false`.
- A move with that finger down: nothing up to 8 dp of vertical travel; past it, and from then on until the finger lifts, `scroll` = scroll at the press + origin `y` − present `y`, clamped. `true` only when `scroll` changed.
- A left release: forgets the finger; `false`. It never closes the guide.
- `Scroll { delta, .. }`: `scroll` − `delta` × 56, clamped; `true` only when it changed.
- Everything else, and every non-finite position or delta: `false`, nothing changes.

**Drawing.** Colours, radii and text sizes of `settings::draw`. The title is `Gestures`. In a row, `title` is written in the text colour in the upper half and `text` in the dim colour in the lower half, both from the left edge at 14 px. A line is written only when its half is wholly inside `clip`, so nothing crosses the title or *Done* (there is no scissor).

**Other files:**

- `src/shell/drawing_menu.rs`: `DrawingMenuAction::Gestures` between `Settings` and `AllCommands` (`ALL` has 9), label `Gestures`, icon `Icon::Hand` (it exists; `ui_shapes.rs` does not change); `choose` calls `gesture_guide::open`. The one-column menu is now 464 high; the two-column one stays 272.
- `src/shell/app.rs`:
  - `TabletShell::gesture_guide: Option<GestureGuide>`, `None` in `new`. Only `gesture_guide::open` sets it.
  - `pub fn finger_acts(&self, editor: &Editor) -> bool` on `TabletShell`: `self.finger_draws || editor.tool() == Tool::Text || editor.text_edit().is_some()`. The call of `set_finger_draws` uses it, so the guide and the router cannot differ.
  - `try_route_finger_to_tablet_ui`: the guide counts in `screen`, as `settings_open` does.
  - `dispatch_with_shell`: right after the settings, every event but `Resize` goes to `gesture_guide::handle`.
  - Drawn right after the settings.
- `src/shell/back.rs`: the guide is `BackLayer::Menu`, beside `settings_open`; Back closes it.
- `src/shell/canvas_menu.rs`: `may_open` is false with the guide open.
- `src/shell/incoming.rs`: an arriving file closes the guide, beside `settings_open`.

## Out of scope

- Anything the criteria do not name.

## Files owned

- `src/shell/gesture_guide.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/drawing_menu.rs`
- `src/shell/tablet_ui.rs` (only if the compiler asks for it)
- `src/shell/back.rs`
- `src/shell/app.rs`, `src/shell/canvas_menu.rs`, `src/shell/incoming.rs` (added by the spec: the lines the contract names)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T266): …`
- [x] tests — `test(T266): …`
- [x] models — `feat(T266): …`
- [x] behaviour — `feat(T266): …`
- [x] quality — `chore(T266): …`
- [x] docs — `docs(T266): …`

## Learning path

No tutorial: the panel repeats the pattern of the settings (T260).

## Log

- 2026-12-31 — Spec. Each row was checked against the code. Found: with the Text tool one finger acts as the pen whatever the setting, so the finger row follows what the router is told, not only `finger_draws`.
- 2026-12-31 — UNATTENDED CHOICE: eleven rows. The ten of the prototype, plus the scribble (T268). The words of rows 2, 3, 4, 6, 9 and 10 changed to what the code does: the hold and the scribble need the pen tool, the eraser end erases too, and Text and Select have no options.
- 2026-12-31 — UNATTENDED CHOICE: the guide covers the gestures on the canvas and the tool buttons. Those inside an open text or on a selection (handles, double tap) are left out: they are not in the prototype and belong to their own bars.
- 2026-12-31 — UNATTENDED CHOICE: *Gestures* uses the existing hand icon, as in the prototype. No ADR: the panel follows [[ADR-T260-1 Settings file and panel]].
- 2026-12-31 — Tests. The crate does not compile until the models step, so they were read against the contract but never compiled or run. A test that does not compile, or that contradicts a criterion, may be fixed with a line here; none may be weakened. Updated on purpose: `menu_lists_the_drawing_actions` (nine rows, 464 high). The test of an arriving file is `received_file_waits_for_the_gesture` in `app.rs`.
- 2026-12-31 — Files owned widened to `app.rs`, `canvas_menu.rs` and `incoming.rs`: they hold the state of the shell and what looks at open panels.
- 2026-12-31 — Behaviour. Test fixed: `menu_has_no_save_button` still counted eight rows (nine with *Try again*); AC-1 makes it nine (ten).
- 2026-12-31 — UNATTENDED CHOICE: four texts were wider than their column (up to 336 px; columns are 300 to 316), so AC-1's "every word fits its column" could not hold with them. Shortened in the table and in `guide_lists_every_gesture`; the fit assertion and the panel sizes did not change. Before: `With the pen tool, makes a clean shape`, `With the pen tool, erases what it covers`, `Opens a menu: paste, select all, image`, `Options of the pen, eraser and shapes`.
- 2026-12-31 — Quality. `scripts/check.sh` green. Lint fixes in the tests, no input or assertion changed: a binding renamed (`same` → `coincides`) and `too_many_lines` expected on `guide_scrolls_with_the_finger`. In the layout, the width is capped in a form clippy accepts, with the same result.
- 2026-12-31 — Docs. Feature note [[Touch interface]] updated; no limit of it is removed. No tutorial. `scripts/check.sh` and `scripts/android.sh check` green. To check on the tablet: read the guide and try each row.
