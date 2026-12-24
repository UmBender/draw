---
id: T247
title: Drawings screen
status: review
wave: 117
branch: task/T247-drawings-screen
depends_on: [T246]
adrs: [ADR-T247-1]
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T247 Drawings screen

## Goal

A screen with a card for each drawing: preview, name, date and pages. From it you open, start, rename, duplicate and delete drawings.

Idea `D2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- It runs on the desktop with `--tablet-ui`. Look: flow *Find or start a drawing* of the prototype.
- A text field already exists in the command palette (`command_palette.rs`).
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

Decisions: [[ADR-T247-1 The drawings screen is a layer of the tablet shell]].
`sc` is `shell::drawings_screen::tests`, `bk` is `shell::back::tests`, `pi` is `shell::page_image::tests`, `ap` is the tests of `shell::app`.

- **AC-1** — **Cards.** A grid that scrolls with the finger, two to four columns by width, newest first; the open drawing is marked.
  *Tests:* `sc::cards_reflow_by_width` — 540, 800, 1280 and 1440 wide give 2, 3, 4 and 4 columns; cards are disjoint, inside the insets, targets of 48 dp; order of the entries;
  `sc::a_drag_scrolls_and_opens_nothing` — clamped to `0..=max_scroll`;
  `sc::the_open_drawing_is_marked`; `sc::an_empty_list_shows_only_new_drawing`; `sc::dates_are_short`
- **AC-2** — **Open and new.** Tapping a card opens it; *New drawing* starts an empty one with the pen ready.
  *Tests:* `sc::tap_opens_the_drawing` — the screen closes, the editor holds the drawing; `sc::new_drawing_has_the_pen_ready` — from the Rectangle tool;
  `sc::a_damaged_drawing_is_refused_with_the_reason` — a failed message, the screen stays;
  `sc::a_cancelled_touch_does_nothing`; `ap::the_drawings_screen_takes_every_touch` — a second finger and a pen do not reach the canvas
- **AC-3** — **Card menu.** `⋯` on a card: rename, duplicate, delete. Delete shows *Undo* in the message.
  *Tests:* `sc::card_menu_runs_the_operation`; `sc::undo_brings_the_deleted_drawing_back`;
  `sc::deleting_the_open_drawing_opens_another` — the newest other one, or a blank one when it was the last; the deleted file does not come back at the next save;
  `sc::a_tap_outside_closes_the_menu`
- **AC-4** — **Rename.** A text field with the keyboard; empty and repeated names are refused in place.
  *Tests:* `sc::rename_refuses_empty_and_repeated_names` — the field stays, with the text of the error, which goes at the next key;
  `sc::rename_of_the_open_drawing_keeps_saving_to_it`; `sc::rename_field_edits_the_name`; `ap::the_keyboard_follows_the_rename_field`
- **AC-5** — **Previews.** Made once, one per frame, kept in the cache folder and made again only when the file changes. Nothing is redrawn while idle.
  *Tests:* `sc::previews_are_made_once` — a second `Previews` over the same folder renders nothing; `sc::a_changed_drawing_gets_a_new_preview`;
  `sc::one_preview_per_step_then_idle`; `sc::a_drawing_without_a_preview_is_not_tried_again` — blank and damaged; `sc::old_previews_are_removed`;
  `pi::thumbnail_fits_the_page_in_the_size`
- **AC-6** — **Back.** On the canvas, Back opens this screen; Back here leaves draw (decision 7).
  *Tests:* `bk::back_goes_to_the_drawings_then_leaves`; `bk::back_closes_the_rename_field_and_the_card_menu_first`.
  The tests of T245 that expect `Leave` on the bare canvas (five in `back.rs`, and `ap::loop_serves_back_and_leaves`) are changed in the tests step to expect `OpenDrawings`, and to leave from the screen.

### `src/shell/drawings_screen.rs` (new; module line in `src/shell/mod.rs`)

```rust
pub const PREVIEW_SIZE: (u32, u32) = (480, 300);
pub const PREVIEWS_DIR: &str = "previews";
pub const TAP_SLOP_DP: f32 = 10.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenRequest {
    Open(PathBuf), New, Rename { path: PathBuf, typed: String },
    Duplicate(PathBuf), Delete(PathBuf), Restore(Trashed),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction { Rename, Duplicate, Delete }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameField { pub path: PathBuf, pub text: String, pub error: Option<String> }

#[derive(Debug, Clone, PartialEq)]
pub struct DrawingsScreen {
    pub entries: Vec<DrawingEntry>,
    pub open: Option<PathBuf>,
    pub scroll: f32,
    pub menu: Option<usize>,
    pub rename: Option<RenameField>,
    press: Option<Press>, // private: start, last position, scrolling
}
impl DrawingsScreen {
    pub fn new(files_dir: &Path, open: Option<&Path>) -> Self;
    /// Reads the list again, closes the menu, keeps the scroll in range.
    pub fn refresh(&mut self, files_dir: &Path, open: Option<&Path>);
    /// Whether anything changed, and what to do. Swallows every event.
    pub fn handle(&mut self, event: &InputEvent, viewport: Vec2, insets: SafeInsets)
        -> (bool, Option<ScreenRequest>);
    /// Forgets the press.
    pub fn cancel_press(&mut self);
    /// Closes the rename field, else the menu. False when neither is open.
    pub fn close_top(&mut self) -> bool;
}

#[derive(Debug, Clone, PartialEq)]
pub struct CardLayout { pub index: usize, pub card: Aabb, pub preview: Aabb, pub more: Aabb, pub open: bool }
#[derive(Debug, Clone, PartialEq)]
pub struct RenameLayout { pub panel: Aabb, pub field: Aabb, pub cancel: Aabb, pub confirm: Aabb }
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenLayout {
    pub new_button: Aabb, pub clip: Aabb, pub columns: usize, pub max_scroll: f32,
    /// Only the cards that meet `clip`.
    pub cards: Vec<CardLayout>,
    pub menu: Option<[(CardAction, Aabb); 3]>,
    pub rename: Option<RenameLayout>,
}
pub fn layout(screen: &DrawingsScreen, viewport: Vec2, insets: SafeInsets) -> ScreenLayout;
pub fn date_label(modified: SystemTime, now: SystemTime) -> String;

/// Does `request` and says how it went through `shell`.
pub fn serve(request: ScreenRequest, shell: &mut TabletShell, store: &mut DrawingStore,
    editor: &mut Editor, files_dir: &Path, unix_secs: u64, now: Instant);

pub struct Previews<G: Gpu> { /* folder, key -> Option<G::Texture>, rendered: u32 */ }
impl<G: Gpu> Previews<G> {
    pub fn new(dir: Option<PathBuf>) -> Self;
    /// Makes or loads at most one missing preview of `cards`; drops the
    /// textures of the others. True when one was missing: draw, then call again.
    pub fn step(&mut self, ctx: &mut RenderCtx<G>, cards: &[&DrawingEntry], samples: u8) -> bool;
    pub fn texture(&self, entry: &DrawingEntry) -> Option<&G::Texture>;
    /// How many were rendered from a drawing, not read from the folder.
    pub fn rendered(&self) -> u32;
    /// Removes the files in the folder that no entry names.
    pub fn prune(&self, entries: &[DrawingEntry]);
}
pub fn preview_file(entry: &DrawingEntry) -> String;
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, screen: &DrawingsScreen, previews: &Previews<G>,
    viewport: Vec2, insets: SafeInsets, now: SystemTime);
```

- **Layout.** Padding 24 and gap 16. The header is 48 high at the top padding, *New drawing* at its right end; `clip` starts 16 below it and ends at the bottom inset. The menu is three rows of 48. `columns = floor((width + 16) / (240 + 16))` clamped to `2..=4`, `width` being the safe width less 48. The header has the title *Drawings* and *New drawing* (`Icon::Plus`) and does not scroll. Preview 16:10, below it a footer of 64 with the name (cut with `…`), `<date> · <n> page(s)` or `Damaged`, and `⋯` (`Icon::Overflow`, 48 × 48). The open card has an accent ring. The menu is anchored to `⋯` and the rename panel centred at the top; both stay in the insets.
- **Input.** Things happen on the left `PointerUp`, when it and the `PointerDown` hit the same target and the pointer never left `TAP_SLOP_DP`; past that a drag scrolls, and so does the wheel: 60 for each notch of `delta`, a positive one towards the top. With the menu or the field open, a tap outside closes it and does nothing else. In the field: `Char` adds at the end (no control characters, at most `MAX_NAME_CHARS`), Backspace removes the last, Enter confirms, Escape closes; each edit clears `error`. Escape closes the menu. On the bare screen Escape does nothing.
- **`date_label`.** `Today`, `Yesterday`, `18 Dec`, or `18 Dec 2025` in another year; UTC, as `default_name`. A date in the future is `Today`.
- **`serve`.** `Open`: `switch(Some)`, then the screen closes. `New`: `switch(None)`, `SetTool(Pen)`, then it closes. `Rename`: `rename_open` for the open drawing, else `drawings::rename`; an error goes to `RenameField::error` and the field stays. `Duplicate`: the open drawing is flushed first, and a failed flush stops it. `Delete`: for the open drawing first `switch` to the newest other that is not damaged, else to a blank one; then `drawings::delete`, `shell.trashed = Some(..)` and `Message::done("<name> deleted")` with `MessageAction::RestoreDrawing`. `Restore`: `drawings::restore`. Other errors: `Message::failed(error)`, and the screen stays as it was. After each one the list is read again if the screen is open.
- **`Previews`.** The first page with content, over the canvas colour, by `page_image::thumbnail`. `preview_file` is `<hash>.png` of path, date and size. No content, a damaged file or a failed render: remembered as `None` and not tried again. With no folder, or one that cannot be written, previews live in memory only. A PNG that does not decode is made again.

### Other files

- `page_image.rs`: `pub fn thumbnail<G: Gpu>(ctx: &mut RenderCtx<G>, editor: &Editor, page: usize, size: (u32, u32), samples: u8) -> Result<PageImage, ExportError>` — exactly `size`, content and margin centred and never above `PIXELS_PER_UNIT`; shares its body with `render`.
- `message.rs` (widened: a `match` on a new variant): `MessageAction::RestoreDrawing`, label `Undo`, `command()` is `None`.
- `back.rs`: `BackLayer::Drawings` and `BackOutcome::OpenDrawings`; `BackTurn::open_drawings: bool`. With the screen open: field or menu is `Menu`, then `Message`, then `Drawings`, which leaves. After `Leave` or `OpenDrawings` the other Backs of the turn are dropped.
- `app.rs`: `TabletShell` gets `pub drawings: Option<DrawingsScreen>`, `pub trashed: Option<Trashed>` and `pub drawing_asked: Option<ScreenRequest>`. `dispatch_with_shell` gives an event to the message first, then to the screen, before the palette and the dock. `try_route_finger_to_tablet_ui` takes every sample, of any tool, while the screen is open; only the pointer that came down first (`ui_finger_id`) sends events to it, the others are swallowed, and `Cancel` calls `cancel_press` with no `PointerUp`. `Gathered` gets `open_drawings: bool`, from `BackTurn`. `RestoreDrawing` moves `trashed` into `drawing_asked` as `Restore`. `sync_ime` counts an open field as editing. The loop opens the screen (after `store.flush`, with `prune`), serves `drawing_asked`, and steps the previews, with `schedule_update` while `step` is true. `CachedFrame` holds the `Previews`, so a lost device drops them. The screen is drawn in place of the dock, under the message.
- `ui_shapes.rs`: no new icon.

## Out of scope

- Searching and sorting. The desktop interface.

## Files owned

- `src/shell/drawings_screen.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/drawings.rs`
- `src/shell/back.rs`
- `src/shell/page_image.rs` (previews)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/app.rs` (wiring)
- `src/shell/message.rs` (one action)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T247): …`
- [x] tests — `test(T247): …`
- [x] models — `feat(T247): …`
- [x] behaviour — `feat(T247): …`
- [x] quality — `chore(T247): …`
- [x] docs — `docs(T247): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-23 — Spec written, with ADR-T247-1. `src/shell/message.rs` is added to the files for one variant.
- 2026-12-23 — UNATTENDED CHOICE: the previews are in `<state folder>/previews`, not in the cache folder of Android, which `paths.rs` does not give yet.
- 2026-12-23 — UNATTENDED CHOICE: previews are made one per frame on the main thread, since only it has the GPU.
- 2026-12-23 — UNATTENDED CHOICE: on the desktop with `--tablet-ui` there is no Back key, so nothing opens the screen until *All drawings* of T248. The tests drive it.
- 2026-12-23 — UNATTENDED CHOICE: the last drawing can be deleted; a blank one opens.
- 2026-12-23 — UNATTENDED CHOICE: the rename field follows the palette's key handling but keeps its own text, since the palette belongs to the editor.
- 2026-12-23 — Tests written. They were compiled once against empty stubs of the signatures above, which are not committed; without them the crate's tests do not compile.
- 2026-12-23 — Behaviour written; the tests of `drawings_screen`, `back`, `page_image` and `app` pass. The whole gate runs in the quality step.
- 2026-12-23 — UNATTENDED CHOICE: with no folder for drawings, Back on the canvas leaves draw, as before this task.
- 2026-12-23 — Quality: `scripts/check.sh` is green. Three lints were in the committed tests, so they were rewritten with the same meaning (a `Copy` value no longer cloned, an empty list compared with `assert_eq!`, the `.png` check done on the extension); no assertion was removed or weakened.
- 2026-12-23 — Docs: feature note updated; no tutorial. `scripts/android.sh check` is green. Not checked on a device: the look of the screen and of the previews, touch scrolling, the rename field with the soft keyboard, and Back on the tablet.
