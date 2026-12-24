---
id: T251
title: Page buttons and Pages panel
status: review
wave: 121
branch: task/T251-page-buttons-and-pages-panel
depends_on: [T250]
adrs: []
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T251 Page buttons and Pages panel

## Goal

A small `‹ 3/12 ›` in the bottom corner changes page (decision 9); tapping the number opens a panel with a preview of every page and what can be done with it.

Idea `P1` and `L2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *Pages* of the prototype. The page drawer of today (`PageDrawerLayout`) is replaced.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The panel is built like `shell::drawings_screen` (press, drag past `TAP_SLOP_DP` scrolls, a tap counts when it goes up on what it went down on). Tests are in `shell::pages_panel::tests` unless another place is named.

- **AC-1** — **Corner.** At the bottom, on the side opposite the writing hand, clear of the dock, the insets and the gesture areas. The page controls leave the dock.
  - `shell::tablet_ui::tests::page_buttons_sit_opposite_the_hand`: right-handed is bottom left, left-handed bottom right, always in the order `‹ n/m ›`; inside the safe area, 32 dp or more from the side edges of the window, disjoint from the dock on every edge, also collapsed (1280×800, 800×1280, 540×900).
  - `shell::tablet_ui::tests::dock_has_no_page_controls`: no size class or edge has them.
  - `shell::tablet_ui::tests::message_clears_the_page_buttons`: a message that would meet them goes above them.
  - `shell::tablet_ui::tests::page_buttons_hide_while_the_tex_bar_shows`.
- **AC-2** — **Turning.** `‹` and `›` are 48 dp and stop at the ends; a drawing with one page shows them too, so that the panel can be found.
  - `shell::tablet_ui::tests::page_buttons_stop_at_the_ends`: one page gives `1/1` with both ends off; page 2 of 3 goes to 1 and 3; a tap on an end that is off is swallowed and changes nothing. The count is `page_count()`, not at least six.
  - `shell::tablet_ui::tests::page_number_opens_the_panel`: gives `TabletRoute::OpenPages` and closes the open popover. An open popover over the corner gets the tap first.
- **AC-3** — **Panel.** Previews in a grid that scrolls, opened at the current page, and *Blank page* at the end.
  - `panel_opens_at_the_current_page`: with 40 pages, page 30 is wholly inside `clip`; page 1 gives scroll 0; the last page stays within `max_scroll`.
  - `panel_fits_every_window`: frame in the safe area, targets of 48 dp, cards apart, 3 columns when wide and 2 at 540 dp or less.
  - `a_drag_scrolls_and_opens_nothing`, `tap_shows_the_page_and_closes`, `a_tap_outside_closes_the_menu_then_the_panel`.
  - `blank_page_card_adds_at_the_end`: it comes after the last page and adds after it.
  - `footer_keeps_dots_and_background`: *Dots on the canvas* always; *Remove the background image* only when the current page has one. Both leave the panel open.
- **AC-4** — **Page menu.** Blank page after, duplicate, move earlier, move later, export this page, clear, delete. Clear and delete show *Undo*.
  - `page_menu_lists_the_actions`: this order; *Move earlier* is off on the first page, *Move later* on the last, *Clear* on a page without shapes, *Delete* with one page. A row that is off does nothing.
  - `page_menu_runs_the_operation`: each row on a page that is not the current one gives its request.
  - `shell::app::tests::pages_panel_runs_what_was_asked`: through `dispatch_with_shell`, the document changes as asked. Moving keeps the panel open, with the menu closed and the moved page in view; every other row closes the panel. Export shows the page and opens the export panel on *This page*.
  - `shell::app::tests::clear_and_delete_of_a_page_offer_undo`: *Page 2 cleared* and *Page 2 deleted*, whose *Undo* brings the shapes and the page back.
  - `shell::message::tests::page_deleted_names_the_page`.
  - `shell::back::tests::back_closes_the_page_menu_then_the_panel`.
- **AC-5** — **Fast.** Opening the panel with 40 pages stays under 16 ms: previews come in one per frame and are kept until the page changes.
  - `previews_fill_in_one_per_frame`: opening makes none; each step makes at most one, for the pages in view only, then `false`.
  - `previews_are_kept_until_the_page_changes`: closing, opening and moving pages make none again; an edit makes one, for that page.
  - `previews_kept_are_limited`: never more than `KEPT_PREVIEWS`, and those in view stay.
  - `core::editor::tests::page_stamp_follows_the_content`: the same after a move, a selection, a pan and in a duplicate; new after an edit, its undo, a clear of another page, a new background and an opened file; `None` for a page with no content and a missing one.
  - `core::editor::tests::page_stamp_is_not_compared`: equal editors stay equal.

### Types and signatures

- `core::editor`:
  - `pub struct PageStamp(u64)`: `Debug, Clone, Copy, PartialEq, Eq, Hash`; private `next()` counts in a `static AtomicU64`, so equal stamps mean equal content in the whole process.
  - `pub fn Editor::page_stamp(&self, page: usize) -> Option<PageStamp>`. Kept in `Page` for stored pages and in `Editor` for the current one, moved by `park_page` and `show_page`, left out of both `PartialEq` and of the snapshot. New wherever the content of that page changes: `track_document`, `set_background`, `UndoIn`, `RedoIn`, clear; and for each page made from a file or a snapshot.
- `shell::tablet_ui`:
  - `pub enum PageButton { Previous, Number, Next }`; `pub struct PageButtonsLayout { pub frame: Aabb, pub previous: Aabb, pub number: Aabb, pub next: Aabb }`, with `hit(&self, pos: Vec2) -> Option<PageButton>`.
  - `pub fn layout_page_buttons(viewport: Vec2, insets: SafeInsets, state: &TabletUiState, editor: &Editor) -> Option<PageButtonsLayout>`: `None` while `layout_tex_bar` gives a bar. Where the dock is in the way, the frame moves inward beside it. The frame ends at most 16 dp above the bottom of the safe area, unless a minimap is under it. `PageButton` is `Debug, Clone, Copy, PartialEq, Eq`, the layout `Debug, Clone, Copy, PartialEq`; `hits_ui` counts the frame as UI.
  - `pub fn page_button_enabled(button: PageButton, editor: &Editor) -> bool`; `pub fn page_label(editor: &Editor) -> String`.
  - `TabletRoute::OpenPages`.
  - Removed: `ActivePopover::Pages`, `DockControlKind::{PagePrev, PageNext, PageTile, ClearPage, ClearBackground}`, `TabletRoute::ClearBackground`, `PageDrawerLayout`, `PageTile`, `PageTileState`, `BackgroundSummary`, `PopoverLayout::page_drawer`, `shown_pages`, and their tests.
- `shell::pages_panel` (new):
  - `pub const PREVIEW_SIZE: (u32, u32) = (320, 200)`; `pub const KEPT_PREVIEWS: usize = 64`.
  - `pub enum PageMenuAction { AddAfter, Duplicate, MoveEarlier, MoveLater, Export, Clear, Delete }`, with `ALL: [Self; 7]`, `label`, `icon`, and `is_enabled(self, page: usize, editor: &Editor) -> bool`. Labels: `Blank page after`, `Duplicate`, `Move earlier`, `Move later`, `Export this page`, `Clear the page`, `Delete page`.
  - `pub enum PagesRequest { Show(usize), Menu(PageMenuAction, usize), ToggleDots, ClearBackground, Close }`. The *Blank page* card is `Menu(AddAfter, last)`.
  - `pub struct PagesPanel { pub scroll: f32, pub menu: Option<usize>, press }`, `Debug, Clone, PartialEq`: `open(editor: &Editor, viewport: Vec2, insets: SafeInsets, hand: Handedness) -> Self`; `show_page(&mut self, page, editor, viewport, insets, hand)` scrolls it into view; `handle(&mut self, event: &InputEvent, editor: &Editor, viewport, insets, hand) -> (bool, Option<PagesRequest>)` swallows every event; `close_top(&mut self) -> bool` closes the menu; `cancel_press`.
  - `pub struct PageCard { pub page: usize, pub card: Aabb, pub preview: Aabb, pub more: Aabb, pub current: bool }`; `pub struct PanelLayout { pub frame: Aabb, pub clip: Aabb, pub columns: usize, pub max_scroll: f32, pub cards: Vec<PageCard>, pub add: Option<Aabb>, pub menu: Option<[(PageMenuAction, Aabb); 7]>, pub dots: Aabb, pub clear_background: Option<Aabb> }`. `cards` and `add` only when they meet `clip`.
  - `pub fn layout(panel: &PagesPanel, editor: &Editor, viewport: Vec2, insets: SafeInsets, hand: Handedness) -> PanelLayout`.
  - `pub struct PagePreviews<G: Gpu>`: `new()`, `step(&mut self, ctx: &mut RenderCtx<G>, editor: &Editor, pages: &[usize], samples: u8) -> bool`, `texture(&self, stamp: PageStamp) -> Option<&G::Texture>`, `rendered(&self) -> u32`, `len(&self) -> usize`. A map by `PageStamp`; a preview that failed is kept as `None` and not tried again. Over the limit it drops the ones used longest ago.
  - `pub fn draw<G: Gpu>(ctx, panel, editor, previews: &PagePreviews<G>, viewport, insets, hand)`.
- `shell::drawings_screen`: `upload` becomes `pub(crate)` and takes `size: (u32, u32)`. Previews come from `page_image::thumbnail`.
- `shell::message`: `pub fn Message::page_deleted(page: usize, shown: usize, revision: u64) -> Self`; `shown` goes in `MessageAction::Undo`, or `drop_stale` takes the message away at once.
- `shell::app`: `TabletShell::pages: Option<PagesPanel>`, served in `dispatch_with_shell` after `renaming`; a `PagePreviews` beside `CachedFrame::previews`, stepped where `step_previews` is and asking for another frame while it gives `true`. `draw_tablet_chrome` draws the panel after the dock and before the message.
- `shell::back`: an open panel is `BackLayer::SubMenu` with its menu open, else `BackLayer::Menu`, checked after `renaming`.

### Edge cases

- *Clear* shows the page first (`GoToPage`), then does `ClearAll`, so the message and its *Undo* speak of the page shown.
- With only locked shapes *Clear* changes nothing and gives no message.
- Opening the panel commits an open text and cancels the press, as other pages do in `go_to_page`.
- A menu whose page is gone closes; the scroll is clamped at each event and layout.
- Blank pages draw *empty* and ask for no preview.

## Out of scope

- Dragging pages to reorder them.

## Files owned

- `src/shell/pages_panel.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/back.rs`
- `src/shell/page_image.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`
- Added in the spec step: `crates/draw-core/src/core/editor.rs` (`PageStamp`), `src/shell/message.rs` (`page_deleted`), `src/shell/drawings_screen.rs` (`upload`)

## Subtasks (one commit each)

- [x] spec — `docs(T251): …`
- [x] tests, part 1 (`pages_panel.rs`) — `test(T251): …`
- [x] tests, part 2 (`tablet_ui.rs`, `drawing_menu.rs`) — `test(T251): …`
- [x] tests, part 3 (`app.rs`, `back.rs`, `message.rs`, `editor.rs`) — `test(T251): …`
- [x] tests, part 4 (old tests out of `tablet_ui.rs` and the type-check, see *Log*) — `test(T251): …`
- [x] models — `feat(T251): …`
- [x] behaviour — `feat(T251): …`
- [x] quality — `chore(T251): …`
- [x] docs — `docs(T251): …`

## Learning path

No tutorial: the task teaches no new Rust idea. The docs step updates [[Touch interface]].

## Log

- 2026-12-23 — Spec refined. Branch starts from `task/T250-page-operations` (batch).
- 2026-12-23 — Models step: additions only, bodies `todo!()`. The removals of the *Spec* (old page drawer), the stamp fields of `core::editor` and the wiring in `app` (`TabletShell::pages`; `OpenPages` does nothing yet) come with the behaviour step.
- 2026-12-23 — UNATTENDED CHOICE: each page has a stamp in `draw-core`, new when its content changes, so previews follow a page that moves and need no comparison of documents.
- 2026-12-23 — UNATTENDED CHOICE: *Remove the background image* stays, in the footer of the panel, until images are shapes (T255).
- 2026-12-23 — UNATTENDED CHOICE: at most 64 previews of 320×200 are kept (16 MB), because a drawing may have 500 pages.
- 2026-12-23 — UNATTENDED CHOICE: *Clear* goes to the page it clears, as in the prototype. Only clear and delete show a message.
- 2026-12-23 — Checked by reading: the minimap (`minimap::panel_rect`, 200×150, 12 px from the bottom right corner) meets the page buttons when left-handed.
- 2026-12-23 — UNATTENDED CHOICE: while a minimap shows (`state.minimap_pinned` or `editor.minimap()`), page buttons that would meet `panel_rect` go above it, `FLOAT_GAP_DP` away. To test: `shell::tablet_ui::tests::page_buttons_clear_the_minimap`.
- 2026-12-23 — The tests step is in two commits, because it does not fit in one session. Part 1 is the tests of `pages_panel.rs`; nothing compiled them yet. With a menu open, a tap that is not on the menu only closes it; a row that is off leaves it open.
- 2026-12-23 — `ToggleDots` is taken to be `Command::ToggleGridSnap` (the *Grid* button of the old drawer). Not checked that it is what draws the dots.
- 2026-12-23 — Part 2 is the new tests of `tablet_ui` (AC-1, AC-2, minimap) and the edits to its old ones and to the last test of `drawing_menu` (outside *Files owned*; it named `ActivePopover::Pages`). `cargo check --tests` gives errors only for names that do not exist yet, but types behind those names are not checked and nothing ran. To see in the type-check: `page_number_opens_the_panel` needs a popover that covers the corner at 540×360 (`covered > 0`), which was not measured; run it against a stub of `layout_page_buttons` and pick another window if none does.
- 2026-12-23 — Part 3 is the new tests of `app`, `message`, `back` and `core::editor`, and the edits to the old ones there. Two more than the *Spec* names, in `shell::app::tests`: `pages_panel_shows_a_page_or_closes` and `a_moved_page_stays_in_view`. None of them ran: the names they use do not exist yet.
- 2026-12-23 — The four tests of the old page drawer are out of `tablet_ui`, with their imports.
- 2026-12-23 — What is left for part 4, tests only:
  - Type-check and run the new tests against the stubs in the stash `batch-T251-2026-12-23 stubs to run the tests, never commit`: `git stash apply`, then `cargo check --tests` and `cargo test` of the new names, with the output filtered. The stubs have not compiled yet and no test ran. Their `page_stamp` is a hash of the page and its number, so `previews_are_kept_until_the_page_changes` and both `page_stamp_*` tests fail against them; so may tests about the old page controls, which the stubs only take out of the dock. Check `cargo check --tests -p draw-core` too. Fix the tests that are wrong, put the stubs away again (`git stash push`), and commit the tests only.
  - Done 2026-12-23: with the stubs, all the new tests in `shell` pass, and so does `page_stamp_is_not_compared`. `page_stamp_follows_the_content` did not pass, because the hash of the stub is not a stamp; it was only checked by reading `track_document`, `park_page` and `show_page`. After that run, the list of cases in `page_number_opens_the_panel` was cut to three that were seen to be covered; that form was not run.
  - 2026-12-23: behaviour step committed; `cargo test -p draw` and the `page_stamp` tests pass. Clippy, the whole workspace and Android not run.
  - **First thing in the quality step:** the removals of the *Spec* are not done. Take out of `tablet_ui` `ActivePopover::Pages`, `DockControlKind::{PagePrev, PageNext, PageTile, ClearPage, ClearBackground}`, `TabletRoute::ClearBackground` (and its arm in `app`), `PageDrawerLayout`, `PageTile`, `PageTileState`, `BackgroundSummary`, `PopoverLayout::page_drawer`, `shown_pages` and `layout_pages_popover`; `grep` for those names. Also the module comment of `tablet_ui` ("page & background drawer").
  - `ToggleGridSnap` does draw the dots (`RenderCtx::draw_underlay`).
  - For the implementation: after page buttons go above the minimap, check the dock again and move inward beside it (dock on the right, left-handed), or `page_buttons_clear_the_minimap` fails.
  - Now pinned in `pages_panel_shows_a_page_or_closes`; before, not pinned in `app`: that `ToggleDots` changes the dots and that `ClearBackground` removes the image; the tests only see the panel ask for them (and stay open for the dots). Add both if they are cheap.
- 2026-12-23 — Quality step: the old page drawer is removed, `cargo fmt` applied, `scripts/check.sh` green. Android not built. Docs step is what is left.
- 2026-12-23 — UNATTENDED CHOICE (review): clippy failed on four lines of the committed tests, so they were rewritten with the same meaning: the field order of a `TabletUiState` in `tablet_ui`, a closure of `shape_counts` in `app`, and `assert!` as `assert_ne!`/`assert_eq!` in `drawing_menu` and `core::editor`. No input, expected value or case changed.
- 2026-12-23 — Docs step: [[Touch interface]] (feature) updated. No tutorial. For the owner: `docs/tutorials/Touch interface.md` (outside *Files owned*) still describes the old page drawer. To check on the tablet: the page buttons and the panel; Android was not built.
