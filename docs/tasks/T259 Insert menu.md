---
id: T259
title: Insert menu
status: review
wave: 129
branch: task/T259-insert-menu
depends_on: [T258]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T259 Insert menu

## Goal

A `+` in the dock brings things in: a photo, the camera, an image file or PDF pages.

Idea `N1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *Write on a photo* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Menu.** *Photo*, *Take a photo*, *Image file*, *PDF*, *Paste*, in this order. The first three
  ask for `ImageSource::Photos`, `Camera` and `File`. *Paste* pastes what draw copied, takes the Select tool
  and leaves the copies selected; with nothing copied it is disabled and a tap does nothing. A choice closes
  the menu, and so does Back.
  *Tests:* `shell::insert_menu::tests::menu_lists_the_sources`,
  `shell::insert_menu::tests::choices_ask_for_their_source`,
  `shell::insert_menu::tests::paste_needs_something_copied`,
  `shell::back::tests::back_closes_the_insert_menu`,
  `core::editor::tests::has_copied_follows_the_clipboard` (draw-core)
- **AC-2** — **Empty page.** A page with no shape and no background. The image is as large as the free view
  allows, in its proportions, centred there, small images too; the camera stays. It is locked, nothing is
  selected and the tool is the pen. The message offers *Move it* (decision 8), which unlocks and selects it.
  *Tests:* `shell::insert_menu::tests::image_on_an_empty_page_is_locked`,
  `shell::insert_menu::tests::move_it_unlocks_the_image`,
  `shell::message::tests::move_it_is_dropped_on_another_page`,
  `shell::insert_menu::tests::image_box_fills_or_takes_a_third`
- **AC-3** — **Page in use.** The image arrives on top, centred in the free view, a third of its width at any
  zoom; a tall image that would not fit takes the height of the free view instead. The tool is Select and only
  the image is selected, so it has its handles. No message.
  *Tests:* `shell::insert_menu::tests::image_on_a_used_page_is_selected`,
  `shell::insert_menu::tests::image_box_fills_or_takes_a_third`
- **AC-4** — **PDF.** Opens the chooser of [[T254 Solve a list in PDF]], with *This drawing* ticked.
  *Test:* `shell::insert_menu::tests::pdf_defaults_to_this_drawing`
- **AC-5** — **Undo and failures.** Inserting is one undo, locked or not. A failure gives its reason in a
  message and leaves the drawing as it was; cancelling says nothing. An image that arrives during a gesture,
  a text, a crop or on the Drawings screen waits for its end; its file is read at once.
  *Tests:* `shell::insert_menu::tests::insert_is_one_undo`,
  `shell::insert_menu::tests::failures_say_why_and_cancelling_is_silent`,
  `shell::insert_menu::tests::an_image_waits_for_the_gesture_and_the_text`,
  `core::editor::tests::insert_image_is_one_undo` (draw-core)
- **AC-6** — **Layout.** The dock with `+` still fits landscape, portrait and split screen, and so does the
  menu. In a window too narrow for all the buttons the `+` goes first, before the tools.
  *Tests:* `shell::tablet_ui::tests::dock_with_insert_fits_every_window`,
  `shell::tablet_ui::tests::insert_menu_fits_every_window`; the lists of
  `dock_has_export_and_one_shapes_button` gain the `+` before *Export*.

### Contract

`crates/draw-core/src/core/editor.rs`, two methods of `Editor`:

```rust
/// Adds `image` on top as an image shape in the box `bounds`, as one undo step, after cancelling the gesture.
/// Unlocked: takes the Select tool and selects only it. Locked: empties the selection and keeps the tool.
/// None, with nothing changed, when `bounds` is not finite or has no area.
pub fn insert_image(&mut self, image: &BackgroundImage, bounds: Aabb, locked: bool) -> Option<ShapeId>
pub fn has_copied(&self) -> bool // !self.clipboard.shapes().is_empty()
```

`insert_image` makes the `Shape::Image` as `background_to_image` does: data, dark flag and source of
`image`, `Crop::FULL`, `a` and `b` the corners of `bounds`. The `Insert` and the `Lock` go in one transaction.

`src/shell/insert_menu.rs` (new):

```rust
pub enum InsertItem { Photo, Camera, File, Pdf, Paste } // Debug Clone Copy PartialEq Eq
impl InsertItem {
    pub const ALL: [Self; 5]
    pub const fn label(self) -> &'static str // Photo, Take a photo, Image file, PDF, Paste
    pub const fn note(self, copied: bool) -> &'static str
        // "From the gallery", "", "PNG, JPEG, WebP, HEIF", "Choose which pages",
        // "Copied shapes" or "Nothing copied"
    pub const fn icon(self) -> Icon          // Photo, Camera, ImageFile, Pdf, Paste
    pub const fn is_enabled(self, copied: bool) -> bool // only Paste depends on it
}
/// Controls local to the popover, and its size: one column of rows 56 dp high, 350 dp wide or `safe`.
pub fn layout(safe: Aabb) -> (Vec2, Vec<DockControl>)
/// Runs a choice; returns whether to draw again.
pub fn choose(item: InsertItem, editor: &mut Editor, shell: &mut TabletShell, effects: &mut Vec<Effect>) -> bool
/// The screen rectangle an image may use: the safe area less MARGIN, and less DOCK_MARGIN on the side of
/// the dock. The safe area when that leaves nothing.
pub fn free_view(viewport: Vec2, insets: SafeInsets, dock: DockEdge) -> Aabb
/// The world box of an image of `size` pixels. None for a size or a view that is not finite and positive.
pub fn image_box(size: Vec2, camera: &Camera, free: Aabb, fill: bool) -> Option<Aabb>
pub fn is_empty_page(editor: &Editor) -> bool
#[derive(Debug)]
pub struct ImageDesk { .. } // the ImagePicker, and a VecDeque of read images that wait for their place
impl ImageDesk {
    pub fn new(files_dir: Option<&Path>) -> Self
    pub fn step<P: Platform>(&mut self, platform: &mut P, shell: &mut TabletShell, editor: &mut Editor,
        now: Instant) -> bool // takes `image_asked`, polls, reads the PNG, places
    pub fn is_working(&self) -> bool // that of the picker
}
```

- `choose`: the images set `shell.image_asked`, *PDF* sets `shell.pdf_asked = Some(PdfEntry::Canvas)`,
  *Paste* applies `SetTool(Select)` and then `Paste`. It also sets `shell.ui.popover` to `None`.
- `step` reads the file when the result comes, for the next request removes it, with
  `BackgroundImage::from_png(bytes, Vec2::ZERO, 1.0)`. It places while `active_gesture()`, `text_edit()`,
  `shell.crop` and `shell.drawings` are all `None`, on the page then shown.
- Texts, where `<what>` is "photo" for `Photos` and `Camera` and "image" for `File`: done on an empty page,
  "The <what> fills the page and is locked. Write on it."; failed, "Could not insert the <what>: <reason>",
  the reason being the `Display` of `ImageRequestError`, `ImageFailure`, `io::Error` or `BackgroundError`,
  or "there is no room" when `image_box` or `insert_image` gives `None`.

`message.rs`: `MessageAction::MoveImage { id: ShapeId, page: usize }`, label "Move it", no command. The tap
in `app.rs` does what `Unlock` does.

`tablet_ui.rs`: `ActivePopover::Insert`, `DockControlKind::Insert(InsertItem)`, `TabletRoute::Insert(InsertItem)`.
The `+` is `OpenPopover(ActivePopover::Insert)`, `Icon::Plus`, group `Menu`, chrome as *Export*, just before
*Export* in the three lists. `Insert(item)` has the icon of the item and the group `Menu`; when enabled its tap
closes the popover and routes `Insert(item)`, else it changes nothing and gives `Swallow`. Rows are drawn as
those of the drawing menu, with the note in the muted colour under the label. In `dock_kinds` the trimming
removes the `+` first.

`ui_shapes.rs`: `Icon::Photo`, `Icon::Camera`, `Icon::ImageFile`. `pdf_chooser.rs`: `MARGIN` and
`DOCK_MARGIN` become `pub(super)`. `back.rs`: nothing unless a `match` asks for it.

`app.rs`: field `pub image_asked: Option<ImageSource>` of `TabletShell`; `ImageDesk` made beside `PdfDesk`
with the same files folder and stepped in `serve_drawings_and_pdf`, which schedules an update while either
works; the route calls `insert_menu::choose`.

## Out of scope

- Pasting from other apps: [[T261 System clipboard on Android]].

## Files owned

- `src/shell/insert_menu.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/image_source.rs`
- `src/shell/pdf_chooser.rs`
- `src/shell/back.rs`
- `src/shell/app.rs` (wiring)
- `src/shell/message.rs`, `crates/draw-core/src/core/editor.rs` (widened in the spec, see *Log*)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T259): …`
- [x] tests — `test(T259): …`
- [x] models — `feat(T259): …`
- [x] behaviour — `feat(T259): …`
- [x] quality — `chore(T259): …`
- [x] docs — `docs(T259): …`

## Learning path

No tutorial: the menu and the desk repeat the patterns of T248 and T254.

## Log

- 2026-12-24 — Spec written. Files owned widened, as in T254: `editor.rs`, because no public method adds an
  image shape in one undo step or tells whether something was copied, and `message.rs`, for *Move it*.
- 2026-12-24 — UNATTENDED CHOICE: in a window under 404 dp the `+` is the first button to go, so the
  pen and the eraser stay. *Add PDF pages* is still in the drawing menu there; the images are not.
- 2026-12-24 — UNATTENDED CHOICE: a page whose only content is a background is in use, so an image inserted
  there is not locked.
- 2026-12-24 — UNATTENDED CHOICE: a tall image on a page in use is limited by the height of the view, so its
  handles can be reached. "A third" is of the view free of the dock and the insets.
- 2026-12-24 — UNATTENDED CHOICE: *Paste* takes the Select tool, as in the prototype. The menu has no
  heading, so it fits a window 400 dp high.
- 2026-12-24 — UNATTENDED CHOICE: the PNG is read on the main thread. It happens once, on the way back from
  another app, and T258 limits it to 2560 px a side. Not measured on the tablet.
- 2026-12-24 — Tests written; they fail because the items of the contract do not exist yet. Added to the
  spec: `shell::message::tests::move_it_is_dropped_on_another_page` (AC-2), so `drop_stale` treats
  `MoveImage` as `Unlock`. The Compact dock may have 8 controls now.
- 2026-12-24 — A scratch implementation passed the two new tests of `draw-core` and all the `shell::` tests, so
  no test contradicts another. It is in the stash `batch-T259-2026-12-24` for reference, not to commit: it has no
  real icons, no drawing of the rows, no wiring of `ImageDesk` in the loop and no docs. `Effect` is
  `draw_core::machine::Effect`. `choose` needs `app::apply_editor`, which becomes `pub(super)`.
- 2026-12-24 — Models written: the build and `cargo test --no-run` pass, the new bodies are `todo!()`.
  Next step: behaviour. Left: the bodies of `insert_menu.rs` and of `Editor::{has_copied, insert_image}`,
  `MoveImage` in `drop_stale`, the `+` in the three dock lists and its trimming in `dock_kinds`, the rows of
  the menu, the three icons (also in `Icon::ALL`; their arm is `todo!()`), and `ImageDesk` in
  `serve_drawings_and_pdf`.
- 2026-12-24 — Behaviour written; `cargo test --workspace` passes. The two desks are one `Desks` in
  `app.rs`, so `serve_drawings_and_pdf` keeps its number of arguments. Next step: quality. Left, from
  clippy: `is_empty` in `is_empty_page`, two equal match arms in `dock_control_icon` and `icon_triangles`
  over 100 lines. The icons and the rows of the menu have not been looked at on a screen.
- 2026-12-24 — Quality: the three clippy findings are fixed and `scripts/check.sh` passes. Next step: docs.
- 2026-12-24 — Docs: [[Touch interface]] updated; no tutorial; no ADR. `scripts/android.sh check` passes.
  To check by hand on the tablet: the icons of *Photo*, *Take a photo* and *Image file*; the rows of the menu;
  each source, *PDF* and *Paste*; *Move it*; the time to read a large photo.
