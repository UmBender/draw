---
id: T263
title: Canvas menu on a long press
status: done
wave: 133
branch: task/T263-canvas-menu-on-a-long-press
depends_on: [T261]
adrs: [ADR-T263-1]
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T263 Canvas menu on a long press

## Goal

Holding a finger on the canvas opens a small menu there: paste here, select all, insert image; on a locked shape, unlock this one.

Idea `N3` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts

- The meaning of a finger is a setting: [[ADR-T230-1 Android touch and pen input arbitration]] and the touch router (`touch.rs`).
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.
- A still finger sends no samples, and `TouchRouter::tick_hold` runs only when samples arrive. The menu needs a real timer: `tick_store` gives the waits of the loop to `Platform::wake_within` (as `HoldSnap::wake_in` does).
- `sync_ime` serves `paste_asked` in the frame of the choice; an image of the clipboard arrives frames later, through `ImageDesk`.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

### AC-1 — Opens

After 500 ms without moving, for one finger only; a moving finger pans as before.

- The finger opens it at `down + 500 ms`, not 1 ms before, once per touch, at the present position of the finger.
- Slop: a finger that pans, pans from 4 dp (`pan_slop_dp`) and then never opens it. A finger that draws may drift up to 12 dp (`tap_slop_dp`); past that it never opens it, also after coming back.
- A finger that draws: `Command::Cancel` comes before the menu, so no shape and no undo step stay.
- A second finger ends the wait for good, also after one of the two lifts.
- After it opens, moving or lifting that finger gives no action; the next touch works as always.
- When the shell refuses (`can_open` is false) nothing is cancelled and it does not ask again for that touch.
- The loop sleeps until the deadline: no `schedule_update` for this hold.

*Tests:* `shell::touch::tests::`
`hold_opens_the_canvas_menu`,
`hold_of_a_moving_finger_pans`,
`hold_of_a_drawing_finger_cancels_its_dot`,
`hold_with_a_second_finger_never_opens`,
`hold_refused_by_the_shell_leaves_the_finger_alone`,
`lifting_after_the_menu_does_nothing`;
`shell::app::tests::`
`canvas_hold_wakes_the_loop_once`,
`canvas_hold_opens_the_menu_without_new_samples`

### AC-2 — Resting hand

A palm, or any touch while the pen is near, never opens it.

- Never for: the pen; `ToolType::Palm`; a finger as large as a palm, at the start or later; a finger that lands while the pen hovers, draws, or in the 350 ms after it; a finger during whose wait the pen comes near, also if it leaves again; a finger that lands while a rejected contact is down, or that sees one land.

*Tests:* `shell::touch::tests::`
`palm_never_opens_the_menu`,
`pen_near_never_opens_the_menu`,
`finger_beside_a_palm_never_opens_the_menu`

### AC-3 — Actions

Paste goes where the finger is; *Unlock* frees only that shape.

- Rows, in order: *Unlock this shape* or *Unlock this image* (only when the topmost shape under the finger is locked), *Paste here*, *Select all*, *Insert image*.
- *Unlock*: one undo step, the Select tool, only that shape selected; other locked shapes stay locked.
- *Paste here* follows [[ADR-T261-1 The clipboard is described first and read on paste]] with its centre at the finger. It is dim, and a tap on it does nothing, when nothing can be pasted.
- *Select all* takes the Select tool. *Insert image* asks for `ImageSource::Photos`.

*Tests:* `shell::canvas_menu::tests::`
`unlock_frees_one_shape`,
`unlock_row_only_for_a_locked_topmost_shape`,
`rows_and_labels_follow_the_order`,
`select_all_takes_the_select_tool`,
`insert_image_asks_for_photos`,
`paste_row_is_dim_with_nothing_to_paste`;
`core::editor::tests::`
`unlock_shape_frees_any_kind_in_one_step`,
`paste_at_centres_on_the_point`;
`shell::app::tests::`
`paste_here_puts_shapes_and_text_at_the_finger`;
`shell::insert_menu::tests::`
`pasted_image_is_centred_at_the_finger`

### AC-4 — Place and closing

- The menu is inside the safe area for every position of the finger; rows are 56 dp high.
- A tap on a row runs it and closes the menu. A tap outside closes it and does nothing else. A tap on the padding changes nothing.
- Back and `Esc` close it and nothing else. Another key, or a new window size, closes it and then does its usual work.
- It does not open over: an open text, a crop, a panel, a popover, the palette, the sheet, the drawings screen, the rename field, the settings, the PDF chooser, the menu itself, or a handle of the selection. Nor with the tablet interface off, nor while a finger is on the interface.

*Tests:* `shell::canvas_menu::tests::`
`menu_stays_in_the_safe_area`,
`tap_outside_only_closes_it`,
`keys_and_resize_close_it`,
`never_opens_over_something_open`;
`shell::back::tests::back_closes_the_canvas_menu`

## Out of scope

- Anything the criteria do not name. The *Dark paper* row of the prototype is left out.

## Contract for the implementation

`crates/draw-core/src/core/editor.rs` (no new `Command`):

- `pub fn unlock_shape(&mut self, id: ShapeId) -> bool` — the body of `unlock_image` for any locked shape; `false`, nothing recorded, for an unlocked or missing id. `unlock_image` keeps its check for an image and calls it.
- `pub fn paste_at(&mut self, at: Vec2) -> bool` — like `Command::Paste`, with the joint bounds centred at the **world** point `at`; the cursor does not change. `false` with nothing copied or a non-finite `at`.

`src/shell/touch.rs`:

- `pub const DEFAULT_MENU_HOLD_MS: u64 = 500;` and `TouchConfig::menu_hold_ms: u64`.
- `TouchAction::OpenCanvasMenu { pos: Vec2 }` (logical pixels).
- `ActiveFinger` gains `down_ms: u64` and `menu_spent: bool`. It is spent by a rejected contact (before or during), a pen that hovers, a second finger, a refusal, or the menu itself.
- `pub fn menu_hold_deadline_ms(&self) -> Option<u64>` — `Some(down_ms + menu_hold_ms)` while the one finger can still open it, else `None`.
- `pub fn tick_menu_hold<F: FnOnce(Vec2) -> bool>(&mut self, now_ms: u64, can_open: F, out: &mut Vec<TouchAction>) -> bool` — at or after the deadline asks `can_open(pos)` once; when true pushes `Command::Cancel` if the finger draws, then `OpenCanvasMenu`, sets `FingerMode::Suppressed` and returns `true`.

`src/shell/canvas_menu.rs` (new; `pub mod canvas_menu;` in `mod.rs`):

- `pub enum CanvasMenuItem { UnlockShape, UnlockImage, Paste, SelectAll, InsertImage }` with `label(self) -> &'static str`, `icon(self) -> Icon` (`Unlock`, `Unlock`, `Paste`, `SelectAll`, `Photo`), `is_enabled(self, PasteKind) -> bool`.
- `pub struct LockedShape { pub id: ShapeId, pub image: bool }`
- `pub struct CanvasMenu { pub at: Vec2, pub locked: Option<LockedShape>, pub clip: Option<ClipInfo> }` — `Debug, Clone, Copy, PartialEq`; `at` in logical pixels.
- `CanvasMenu::open(editor: &Editor, at: Vec2) -> Self` (`clip` is `None`); `CanvasMenu::items(&self) -> Vec<CanvasMenuItem>`.
- The shape under the finger is `Document::topmost_where` with `Shape::hit` at the world point and the tolerance of the Select tool (`tools::select::HIT_TOLERANCE_PX` through `Camera::world_len`): the empty inside of a shape without a fill is no hit.
- *Paste here* is enabled by `shell.ui.paste_kind_of(menu.clip, editor)`.
- `CanvasMenuItem` and `LockedShape` are `Debug, Clone, Copy, PartialEq, Eq`; `CanvasMenuLayout` is `Debug, Clone, PartialEq`.
- `pub struct CanvasMenuLayout { pub frame: Aabb, pub rows: Vec<(CanvasMenuItem, Aabb)> }` and `pub fn layout(menu: &CanvasMenu, safe: Aabb) -> CanvasMenuLayout` — 270 dp wide or as wide as `safe`, rows 56 dp, padding 8 dp; centred on the finger, 8 dp below it, or 8 dp above when it does not fit below, then clamped to `safe`.
- `pub fn may_open(editor: &Editor, shell: &TabletShell, pos: Vec2, touching: bool) -> bool`
- `pub fn handle(editor: &mut Editor, shell: &mut TabletShell, event: &InputEvent, effects: &mut Vec<Effect>) -> Option<bool>` — `Some(redraw)` when the menu took the event, `None` when the event goes on (no menu; another key or a resize, after closing). It acts on `PointerDown` with the left button; other pointer events and scrolls give `Some(false)`.
- `pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, menu: &CanvasMenu, safe: Aabb, paste: PasteKind)`

`src/shell/app.rs`:

- `TabletShell` gains `pub canvas_menu: Option<CanvasMenu>`, `pub paste_at: Option<Vec2>` and `pub image_at: Option<Vec2>` (both world).
- *Paste here* takes the Select tool, sets `paste_asked` and `paste_at`. `paste_newest` takes `paste_at`: shapes use `Editor::paste_at`, text uses it as its centre, an image moves it to `image_at`. Without it everything is as today.
- `InputState::touch_clock: Option<(u64, Instant)>` — time of the last sample and when it was read; the present touch time is the first plus what passed since the second.
- `fn menu_wake_in(state: &InputState, now: Instant) -> Option<Duration>` — joined in `tick_store` with `earliest_wake`; zero when due.
- `fn open_held_menu(editor: &mut Editor, state: &mut InputState, now: Instant) -> bool` — calls `tick_menu_hold` with `may_open(.., state.ui_finger_id.is_some())`; `process_android_motion_batches` calls it after the samples, and also when no batch came but a deadline is armed. An opened menu counts as input.
- `apply_touch_action`: `OpenCanvasMenu` sets `canvas_menu`. `try_route_finger_to_tablet_ui`: an open menu is part of `on_ui`.
- `dispatch_with_shell`: `canvas_menu::handle` first, before the palette and the messages.
- `sync_ime`: fills `clip` of an open menu once, from `platform.clip_info()`, as for the insert menu.
- `draw_tablet_chrome`: draws the menu last.

`src/shell/insert_menu.rs`: `ImageDesk` takes `shell.image_at` with the request and keeps it when the request was accepted; the next `Clipboard` result uses it as the centre of its box on a page with content.

`src/shell/tablet_ui.rs`: the row drawing of `draw_insert_row` becomes a `pub(crate)` helper that the menu shares.

`src/shell/back.rs`: an open menu is `BackLayer::Menu`, tested before the palette; Back sets it to `None`.

## Files owned

- `src/shell/canvas_menu.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/touch.rs`
- `src/shell/tablet_ui.rs`
- `src/shell/back.rs`
- `src/shell/insert_menu.rs` (centre of a pasted image)
- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/core/command.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T263): …`
- [x] tests — `test(T263): …`
- [x] models — `feat(T263): …`
- [x] behaviour — `feat(T263): …`
- [x] quality — `chore(T263): …`
- [x] docs — `docs(T263): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-30 — Spec refined. AC-4 collects the closing and placing rules of the plan.
- 2026-12-30 — UNATTENDED CHOICE: the defaults of the batch plan (500 ms, the present slops, the four rows, no *Dark paper*, one undo step for *Unlock*) were taken as they are.
- 2026-12-30 — UNATTENDED CHOICE: a finger that lands beside a resting palm never opens the menu, even if the palm lifts first.
- 2026-12-30 — UNATTENDED CHOICE: an image pasted here on an **empty** page still fills it and is locked (T261); only on a page with content is it centred at the finger.
- 2026-12-30 — UNATTENDED CHOICE: *Insert image* places the photo as the insert menu does, not at the finger.
- 2026-12-30 — UNATTENDED CHOICE: the timer is a wake-up of the loop, not the `schedule_update` of the pen hold ([[ADR-T263-1 Finger hold timer]]).
- 2026-12-30 — Files owned widened by `insert_menu.rs`: the image of the clipboard is placed there.
- 2026-12-30 — The tests step has two commits. Part 1: `touch.rs`, `canvas_menu.rs`, `back.rs`, `insert_menu.rs`, `editor.rs`; written, not compiled yet. **Left for part 2**, before any code:
  - `app.rs`: `canvas_hold_wakes_the_loop_once` (`menu_wake_in` is 500, 300 and 0 ms for a clock set by hand; `ImePlatform` counts `schedule_update` and keeps the waits of `wake_within`, read after `tick_store`), `canvas_hold_opens_the_menu_without_new_samples` (`ImeRig`, move `touch_clock` 500 ms back, a frame with no batch; `clip` is filled once; the lift does nothing) and `paste_here_puts_shapes_and_text_at_the_finger` (`clip_rig`).
  - `canvas_menu.rs`, `never_opens_over_something_open`: add the palette, the sheet, the pages panel and the PDF chooser (set up as in the tests of `back.rs`). `unlock_frees_one_shape` presses the inside of an unfilled rectangle: check that it is hit there, else use its edge (300, 350).
  - Run `cargo test --no-run` and check that only the missing items of the contract are errors.
- 2026-12-30 — Part 2 of the tests is done: the list above is closed. The only compile errors left are missing items of the contract; the borrow checker has not seen the tests yet, because it runs after those errors.
- 2026-12-30 — BLOCKED (batch): the behaviour is committed and every test passes but one, `tests/no_dyn.rs::guard_finds_no_dyn_outside_allow_list`. It flags the `&dyn Fn(&mut TabletShell)` array of the committed test `shell::canvas_menu::tests::never_opens_over_something_open` (ADR-T131-1). The fix is in that test, which the implementation may not change, and the guard's allow-list is not in *Files owned*. Recommended: the owner allows this one test edit — replace the array of closures with a loop over the names and a `match` that sets up the shell, same cases and assertions. Still to do after that: quality (clippy and `scripts/check.sh` were not run) and docs.
- 2026-12-31 — RESOLVED, the block of 2026-12-30: the owner authorised this one test edit. `never_opens_over_something_open` loops over the names and a `match` sets up the shell, in place of the array of `&dyn Fn` that [[ADR-T131-1 No dyn outside an allow-list]] forbids. The seven cases, the assertions and the failure messages are the same; the guard and its allow-list are not touched.
- 2026-12-31 — `main` merged into this branch, because `insert_menu.rs` was in conflict with T264. Both sides stay: `place` is `pub(super)` (T264) and takes the point `at` (T263); `ImageDesk` keeps `at` and `received`; an image of another app goes to `received`, never to the point of the finger. Files owned widened by `src/shell/incoming.rs`, forced by the merge: its call of `place` gives no point, and `close_layers` also closes the canvas menu, or the menu would stay over the new drawing and *Unlock* would hold a shape id of the old one (no test covers that line yet).
- 2026-12-31 — Left for quality: clippy `match_same_arms` in `src/shell/app.rs` (the arms `TouchAction::Notice(_)` and `TouchAction::OpenCanvasMenu { .. }`), the only lint left with every target checked on Linux, Windows and the `pdf` feature; then the rest of `scripts/check.sh` and `scripts/android.sh check`.
- 2026-12-31 — Quality: the two empty arms are one; `scripts/check.sh` and `scripts/android.sh check` pass.
- 2026-12-31 — Docs: the canvas menu is in the feature note [[Touch interface]]. No tutorial.
- Manual check for the owner: rest the hand while writing for some minutes; the menu never opens.
