---
id: T257
title: Resize and crop images
status: review
wave: 127
branch: task/T257-resize-and-crop-images
depends_on: [T256]
adrs: ["[[ADR-T257-1 Cropping is a mode of the shell]]"]
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T257 Resize and crop images

## Goal

With an image selected you resize it by the corners, crop it with a handle on each side, lock it, and switch dark paper.

Idea `I1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *Write on a photo* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.
- The corner handles exist since T231: `tablet_ui::route` moves a press within 48 dp to the centre of the handle, and `draw_enlarged_handles` draws them with 18 dp. The select tool keeps the proportions of an image (T255). Only fingers do not reach them: `hits_ui` does not know them.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

Decisions: [[ADR-T257-1 Cropping is a mode of the shell]].

- **AC-1** — **Handles.** Four corner handles with 48 dp of touch area; dragging one resizes with the opposite corner fixed. One drag is one undo.
  *Tests:*
  - `shell::image_edit::tests::corner_drag_keeps_the_opposite_corner` — each corner, pressed 20 dp off its centre: the opposite corner stays, the proportions too, one undo gives back the same shape.
  - `shell::app::tests::finger_takes_the_corner_of_an_image` — with `finger_draws` off, a finger on a corner of a selected image resizes it; on a corner of a selected rectangle nothing changes from before.
- **AC-2** — **Crop.** *Crop* shows the whole image dimmed and four side handles; *Done* applies, *Whole image* resets, *Cancel* and Back leave it as it was.
  *Tests* (`shell::image_edit::tests` unless named):
  - `crop_applies_on_done_only` — dragging a side changes no revision; *Done* is one undo step; *Cancel* and `Escape` leave the document as it was; *Done* without a change makes no undo step.
  - `whole_image_resets_the_crop` — it sets the pending crop to `Crop::FULL`, and only *Done* applies it.
  - `crop_sides_stop_at_the_image_and_at_each_other` — each side, far out and far in; also from a crop already narrower than `MIN_CROP`, which never panics nor grows by itself.
  - `crop_side_does_not_jump_to_the_finger` — a press 20 dp off the handle, without a move, changes nothing.
  - `crop_layout_fits_the_safe_area` — bar and buttons inside the safe area at 1440 × 900, 800 × 1280 and 540 × 900, with 48 dp buttons that do not overlap.
  - `crop_takes_every_press` — a press beside the handles draws nothing, selects nothing and stays in the mode; `Scroll` still moves the view.
  - `crop_closes_when_its_image_is_gone` — deleted, locked, or another page shown.
  - `shell::back::tests::back_cancels_the_crop` — closes only the crop, the image stays selected; during a drag of a side Back is ignored.
  - `shell::app::tests::finger_drags_a_side_of_the_crop` — with `finger_draws` off.
- **AC-3** — **Crop keeps the scale.** What stays visible does not move or change size, and can be recovered by cropping again.
  *Tests:*
  - `shell::image_edit::tests::crop_can_be_reopened` — crop, open again, *Whole image*, *Done*: the first box within `approx_eq`.
  - `core::image::tests::whole_box_and_shown_box_are_inverse`
  - `core::editor::tests::crop_image_keeps_the_scale` — a point of the picture stays at the same place in the world; data, dark flag, source, id and order stay; one undo; `false` for an unknown id, a locked image, another shape, the same crop and a result that is not finite.
- **AC-4** — **Selection bar.** For an image it offers *Crop*, *Lock*, *Dark paper*, duplicate and delete instead of colour and width.
  *Tests:*
  - `shell::tablet_ui::tests::image_selection_bar_has_its_own_actions` — the exact list below for one image; the ordinary list for a rectangle, for two images and for an image with a rectangle; each routes as below; every button has an icon.
  - `core::editor::tests::set_image_dark_is_one_undo`
  - `shell::app::tests::dark_paper_button_switches_the_image` — on, then off; the button is on while the image is dark.
- **AC-5** — **Unlock.** Tapping a locked image with the select tool says it is locked, with *Unlock*; drawing over it just draws.
  *Tests:*
  - `shell::app::tests::locked_image_offers_unlock` — a tap shows the message; *Unlock* unlocks that image only, selects it, and is one undo.
  - `shell::app::tests::locked_image_stays_quiet` — no message for the pen (which draws a stroke), for a drag that starts on the image, for a tap that selects an unlocked shape above or below it, and for a locked rectangle.
  - `shell::message::tests::unlock_message_is_dropped_on_another_page`
  - `core::editor::tests::unlock_image_selects_it`

### Types and signatures

`crates/draw-core/src/core/image.rs` (`impl Crop`):

```rust
/// Box of the whole image, when `shown` is the box of this crop.
pub fn whole_box(self, shown: Aabb) -> Aabb;
/// Box of this crop, when `whole` is the box of the whole image.
pub fn shown_box(self, whole: Aabb) -> Aabb;
```

`crates/draw-core/src/core/editor.rs` (`impl Editor`; methods, not `Command`s, as
`background_to_image`). Each works on the page shown, is one undo step, and returns
`false` with nothing recorded when nothing changes:

```rust
/// New crop at the same scale: b.. = crop.shown_box(old.whole_box(box)).
pub fn crop_image(&mut self, id: ShapeId, crop: Crop) -> bool;   // unlocked images
pub fn set_image_dark(&mut self, id: ShapeId, dark: bool) -> bool; // unlocked images
/// Unlocks one locked image, takes the Select tool and selects only it.
pub fn unlock_image(&mut self, id: ShapeId) -> bool;
```

`src/shell/image_edit.rs` (new; `pub mod image_edit;` in `mod.rs`):

```rust
/// Least part of a side that a drag leaves, as a fraction of the whole image.
pub const MIN_CROP: f32 = 0.08;

#[derive(Debug, Clone, PartialEq)]
pub struct CropEdit { /* id, page, crop: Crop, drag: Option<(Side, f32)> */ }
impl CropEdit {
    /// For the one selected image; `None` for any other selection, or when
    /// its whole box is not finite.
    pub fn open(editor: &Editor) -> Option<Self>;
    pub const fn id(&self) -> ShapeId;
    pub const fn crop(&self) -> Crop;          // the pending one
    pub const fn is_dragging(&self) -> bool;
    /// The page or the image is gone, or the image is locked.
    pub fn is_stale(&self, editor: &Editor) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropButton { Cancel, WholeImage, Done }  // "Cancel", "Whole image", "Done"

#[derive(Debug, Clone, PartialEq)]
pub struct CropLayout {
    pub whole: Aabb,                           // on screen, in dp
    pub shown: Aabb,                           // the pending crop, on screen
    pub handles: [Vec2; 4],                    // Left, Right, Top, Bottom
    pub bar: Aabb,
    pub buttons: [(CropButton, Aabb); 3],      // in the order of CropButton
}
/// `None` when the edit is stale or the box is not finite on screen.
pub fn layout(edit: &CropEdit, editor: &Editor, viewport: Vec2, insets: SafeInsets)
    -> Option<CropLayout>;
/// The one selected shape, when it is an image.
pub fn selected_image(editor: &Editor) -> Option<ShapeId>;
/// Closes a stale edit. Returns whether it did.
pub fn drop_stale(crop: &mut Option<CropEdit>, editor: &Editor) -> bool;
/// Whether a finger at `pos` is for the crop: its bar or a handle.
pub fn hits(edit: &CropEdit, editor: &Editor, insets: SafeInsets, metrics: TouchMetrics,
            pos: Vec2) -> bool;
/// Serves one event other than `Resize` and `Scroll`. Returns whether to redraw.
pub fn handle(crop: &mut Option<CropEdit>, editor: &mut Editor, insets: SafeInsets,
              metrics: TouchMetrics, event: &InputEvent) -> bool;
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, edit: &CropEdit, editor: &Editor,
                    viewport: Vec2, insets: SafeInsets);
```

- `Side` is the one of `core::command`. `drag` keeps the side and the distance from the
  pointer to the handle along its axis in dp, so a press never moves the side.
- A side goes from its end of the image to `MIN_CROP` from the opposite side; the gap is
  the smaller of `MIN_CROP` and what the crop has at the press.
- `handle`: a left press looks at the buttons, then the bar (swallowed), then the handles
  with `tablet_ui::hit_selection_handle`. A press elsewhere does nothing. `Escape` is
  *Cancel*, `Enter` is *Done*; other keys do nothing. *Done* calls `crop_image` and closes.
- `draw`: the whole image with `Crop::FULL` by `ctx.draw_image`, four rectangles of
  `#0a0909` at 0.72 around `shown`, its outline, handles of `HANDLE_VISUAL_DP`, and the bar
  20 dp above the bottom of the safe area, centred, with *Done* as the main button.

`src/shell/tablet_ui.rs` and `ui_shapes.rs`:

- `SelectionControlKind::Crop` and `DarkPaper`, `TabletRoute::CropImage` and
  `ToggleDarkPaper`, `Icon::Crop` and `Icon::DarkPaper`.
- The bar of one selected image is `Duplicate, Copy, Crop, DarkPaper, Lock, Delete,
  ToggleOverflow`: as many buttons as the ordinary bar. A tap on `Crop` or `DarkPaper`
  closes the sub-popover. Dark paper is drawn as on, by
  `pub fn selection_control_is_active(kind: SelectionControlKind, state: &TabletUiState, editor: &Editor) -> bool`,
  which also takes over the two cases of `draw_selection_bar_overlay`.

`src/shell/message.rs`: `MessageAction::Unlock { id: ShapeId, page: usize }`, label
*Unlock*, no command; `Message::image_locked(id: ShapeId, page: usize) -> Self` with the
text `It is locked.`; `drop_stale` closes it when the page is another.

`src/shell/app.rs`:

- `TabletShell` gains `pub crop: Option<CropEdit>` and a private
  `lock_press: Option<(ShapeId, Vec2)>`.
- `dispatch_with_shell` calls `drop_stale` at its start. While `crop` is open every event
  but `Resize` and `Scroll` goes to `image_edit::handle`, after the messages and before
  the panel of pages; those two go to the editor.
- `CropImage` sets `crop` to `CropEdit::open`; `ToggleDarkPaper` calls `set_image_dark`.
- `lock_press` is set when a left press without modifiers is forwarded with the Select
  tool and no text open, no unlocked shape is hit (`Shape::hit` with `HIT_TOLERANCE_PX`
  over the zoom) and the topmost locked shape hit is an image. A move of more than
  `HIT_TOLERANCE_PX` clears it. The release takes it and shows `image_locked`.
- `tap_message` does `Unlock` with `unlock_image`, only on its page.
- `try_route_finger_to_tablet_ui` also takes a finger on `image_edit::hits`, or, without
  a crop, on a corner handle of `selected_image`.
- While a crop is open, `image_edit::draw` replaces `tablet_ui::draw`, and `draw_overlay`
  leaves out the outline and handles of the selection.

`src/shell/back.rs`: `topmost` is `Gesture` while a side is dragged and `Menu` while a
crop is open, right after `renaming`; `back` drops a stale crop first, then closes it.

## Out of scope

- Rotating. The desktop, except through `--tablet-ui`.

## Files owned

- `src/shell/image_edit.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/back.rs`
- `src/shell/message.rs` (the *Unlock* message)
- `crates/draw-core/src/machine/`
- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/core/command.rs`
- `crates/draw-core/src/core/image.rs` (the two boxes of `Crop`)
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T257): …`
- [x] tests — `test(T257): …`
- [x] models — `feat(T257): …`
- [x] behaviour — `feat(T257): …`
- [x] quality — `chore(T257): …`
- [x] docs — `docs(T257): …`

## Learning path

No tutorial: modes of the shell and shared images were already taught.

## Log

- 2026-12-24 — Spec written, [[ADR-T257-1 Cropping is a mode of the shell]].
- 2026-12-24 — Files owned widened to `src/shell/message.rs`, whose `match`es need the
  new action, and to `crates/draw-core/src/core/image.rs`, so that the editor and the
  shell share the geometry of a crop.
- 2026-12-24 — UNATTENDED CHOICE: the bar of an image has no *Cut*, as in the prototype,
  and has *Dark paper* on it, as AC-4 says (the prototype has it under *More*). Several
  selected images get the ordinary bar.
- 2026-12-24 — UNATTENDED CHOICE: the dock, the page buttons and the selection bar are
  hidden while cropping. Two fingers still pan and zoom.
- 2026-12-24 — UNATTENDED CHOICE: a finger takes the corners of a selected image also
  when fingers do not draw. The handles of other shapes stay as they were.
- 2026-12-24 — UNATTENDED CHOICE: the message is only for images. A locked shape of
  another kind stays silent until [[T263 Canvas menu on a long press]].
- 2026-12-24 — Tests, part 1: `image.rs`, `editor.rs`, `message.rs` and
  `image_edit.rs`, whose `testkit` makes images for the other modules. They were never
  compiled. What is left of the step: the tests of `back.rs`, `tablet_ui.rs` and `app.rs`
  named in the spec, and a check that all of them compile but for the missing types.
- 2026-12-24 — Tests, part 2: `back.rs`, `tablet_ui.rs` and `app.rs`. The compiler
  reports only the missing names of the spec; the borrow checker has not run on them.
- 2026-12-24 — Models: types and signatures with `todo!()`; every test target compiles.
  `todo!()` is also in the new `match` arms (icons in `ui_shapes.rs`, the two routes in
  `tablet_ui.rs` and `app.rs`). `back.rs` has no new signature.
- 2026-12-24 — Behaviour: all tests green. `CropEdit` has one more private field,
  `gap`, the least side of the drag, fixed at the press. Left for the quality
  step: fmt, clippy and `scripts/check.sh`.
- 2026-12-24 — Quality: `scripts/check.sh` green. `dispatch_with_shell` hands the route
  to `serve_route`. Two clippy lints inside the tests stopped the gate, fixed without
  touching an assertion: a needless `clone` of a `Command` in `image_edit.rs`, and an
  `expect(clippy::too_many_lines)` on the table of the image bar in `tablet_ui.rs`.
- 2026-12-24 — Docs: [[Touch interface]] updated, status `review`. To check by hand on
  the tablet: resize and crop an image with pen and finger (also with *Finger draws*
  off), Back while cropping, the look of the dimmed image, and *Unlock* on a locked one.
