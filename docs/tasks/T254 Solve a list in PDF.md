---
id: T254
title: Solve a list in PDF
status: review
wave: 124
branch: task/T254-solve-a-list-in-pdf
depends_on: [T253]
adrs: ["[[ADR-T254-1 PDF pages join a drawing without an undo step]]"]
feature: "[[PDF lists]]"
tutorial: ""
tags: [task, android, ui]
---

# T254 Solve a list in PDF

## Goal

Open a PDF, choose its pages and write on them: each PDF page becomes a page of the drawing, with free space around it for the working.

Idea `L1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *Solve a list in PDF* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The design is [[ADR-T254-1 PDF pages join a drawing without an undo step]]. Tests are
in the `tests` module of the file named, `pdf_chooser` when none is.

- **AC-1** — **Where.** *Open PDF* on the Drawings screen, and *Add PDF pages* in the drawing menu.
  - `entry_points_open_the_picker` — the button gives `ScreenRequest::OpenPdf` and the menu row does the same as a request; both end in `shell.pdf_asked` (`Drawings`, `Canvas`), and the driver then opens the picker once. While a PDF is open or loading, a second request shows the text of `PdfError::Busy` and changes nothing.
  - `failed_or_cancelled_opening_goes_back` — cancelled: idle, no message; failed or refused: idle, a failed message with the reason.
  - `drawings_screen::an_empty_list_shows_only_new_drawing` — changed: *Open PDF* sits beside *New drawing*, 48 dp high, 8 dp or more apart, inside every window.
  - `drawing_menu::menu_lists_the_drawing_actions` — changed: `AddPdf` comes after `AllDrawings`.
- **AC-2** — **Chooser.** Previews of all pages, all ticked, with *All* and *None*; they fill in as they arrive.
  - `all_pages_start_ticked` — also that a tap on a page unticks it, and what *None* and *All* do; with none ticked the confirm button does nothing.
  - `chooser_fits_every_window` — 1280 × 800, 800 × 1280, 540 × 900: targets of 48 dp, inside the safe area, apart; 60 pages scroll, and a drag ticks nothing.
  - `previews_fill_in_as_they_arrive` — previews are asked in page order; one is uploaded a frame; a failed one keeps its number and stays ticked.
- **AC-3** — **New drawing.** By default the pages go to a new drawing named after the file (decision 10); *This drawing* adds them after the current page.
  - `pages_go_to_a_new_drawing` — from the Drawings screen the default is `NewDrawing`; `Lista 3.pdf` gives the drawing `Lista 3`, and `Lista 3 (2)`-style numbering of `free_path` when taken; the old drawing is saved and unchanged.
  - `pages_go_after_the_current_page` — from the menu the default is `ThisDrawing` (as in the prototype); a blank current page is used first.
  - `more_pages_than_fit_are_cut_with_a_message` — the first that fit `PAGE_LIMIT` go in and a message has both numbers.
- **AC-4** — **The page.** Each page is a locked background in dark paper (decision 11), with its origin. In landscape there is room beside it; in portrait it fills the width.
  - `pdf_page_view_leaves_room_in_landscape` — landscape: the whole page shows, clear of the dock, and at least 35 % of the safe width is free on its right, also for a page of slides; portrait: the page takes the safe width less the margins, its top in view. Zero or non-finite sizes give the default camera.
  - `pdf_page_is_locked_dark_and_has_its_source` — `is_locked`, `is_dark`, `PageSource { name: "Lista 3.pdf", page: 1.. }`, 480 world units wide, origin at zero.
- **AC-5** — **Progress.** Pages are added in order while the rest loads; the first can be written on at once. Cancelling keeps the pages that arrived.
  - `writing_starts_before_the_last_page` — with 1 of 3 pages in, a stroke lands on page 1; the page shown and the stroke stay when the others arrive; *Undo* removes the stroke, not a page.
  - `a_page_waits_for_the_gesture_and_the_text` — nothing is placed while either is open; it is placed after.
  - `stopping_keeps_the_pages_that_arrived` — *Stop* closes the document and leaves no hole; a late result is ignored.
  - `a_failed_page_is_skipped_and_named` — the others keep their order; the last message names the page.
  - `opening_another_drawing_stops_the_import` — `Open`, `New` and a `Delete` of the open drawing stop it; renaming does not.
  - `pages_follow_the_last_one_when_the_user_moves_it` — the next page goes after the last placed, found by its source; without it, at the remembered place.
  - `editor::image_pages_join_without_moving_the_user` (core) — before, at and after the current page; the shown page, camera, selection, gesture and history stay; the revision grows; `false` at `PAGE_LIMIT`, for a place past the end and for a page that is not blank.
  - `message::pdf_progress_stays_and_stops` — `Page 2 of 12`, action `StopPdf` labelled *Stop*, no lifetime.
  - `back::back_closes_the_chooser` — the chooser is a `Menu` layer above the drawings screen; Back closes the document and adds nothing.
- **AC-6** — **Paper switch.** The Pages panel has *Dark paper* for a page with an image and for all of them.
  - `pages_panel::dark_paper_switch_can_apply_to_all` — a second footer row, only when some page has an image: *Dark paper* when the current page has one, *On all pages* always; the values asked are the opposite of the present ones; all targets 48 dp and apart at 540 dp.
  - `editor::dark_paper_on_all_pages` (core) — pages without an image stay; the page shown stays; each change is a step in the history of its page; `false` when nothing changed.

### Types

`src/shell/pdf_chooser.rs`:

```rust
pub const PAGE_WIDTH: f32 = 480.0;             // world units
pub enum PdfEntry { Drawings, Canvas }         // Debug, Clone, Copy, PartialEq, Eq; so are the next two
pub enum PdfTarget { NewDrawing, ThisDrawing }
pub enum ChooserRequest { Confirm, Cancel }

pub struct PdfChooser {                        // Debug, Clone, PartialEq
    pub doc: PdfId, pub info: PdfInfo, pub ticked: Vec<bool>,
    pub target: PdfTarget, pub scroll: f32, /* press */
}
impl PdfChooser {
    pub fn new(doc: PdfId, info: PdfInfo, entry: PdfEntry) -> Self;
    pub fn chosen(&self) -> Vec<usize>;        // pages from 0, in order
    pub fn handle(&mut self, event: &InputEvent, viewport: Vec2, insets: SafeInsets) -> (bool, Option<ChooserRequest>);
    pub fn cancel_press(&mut self);
}
pub struct ChooserLayout {                     // Debug, Clone, PartialEq
    pub frame: Aabb, pub clip: Aabb, pub max_scroll: f32,
    pub cards: Vec<(usize, Aabb)>,             // those that meet `clip`
    pub all: Aabb, pub none: Aabb, pub new_drawing: Aabb, pub this_drawing: Aabb,
    pub cancel: Aabb, pub confirm: Aabb,
}
pub fn layout(chooser: &PdfChooser, viewport: Vec2, insets: SafeInsets) -> ChooserLayout;

pub struct PdfImport {                         // Debug, Clone, PartialEq
    pub doc: PdfId, pub name: String, pub pages: Vec<usize>,
    pub done: usize, pub failed: Vec<usize>, pub next_at: usize,
}
pub enum PdfFlow { Idle, Opening(PdfId, PdfEntry), Choosing(PdfChooser), Importing(PdfImport) } // Default: Idle
impl PdfFlow { pub fn stop(&mut self) -> Option<PdfId> } // to Idle; the document to close

pub fn pages_that_fit(chosen: &[usize], editor: &Editor, target: PdfTarget) -> (Vec<usize>, Option<String>);
pub fn pdf_page_view(page: Aabb, viewport: Vec2, insets: SafeInsets, dock: DockEdge) -> Camera;
pub fn pdf_page_image(png: Vec<u8>, name: &str, page: usize) -> Result<BackgroundImage, BackgroundError>;
pub fn place(editor: &mut Editor, import: &mut PdfImport, image: BackgroundImage, camera: Camera) -> bool;

pub struct PdfDesk { /* PdfSource, the worker and its channels, files that wait */ }
impl PdfDesk {
    pub fn new(files_dir: Option<&Path>) -> Self;
    pub fn step<P: Platform>(&mut self, platform: &mut P, shell: &mut TabletShell, store: Option<&mut DrawingStore>,
        editor: &mut Editor, files_dir: Option<&Path>, now: Instant) -> bool; // draw again
    pub fn is_working(&self) -> bool;          // the loop has to come back
}
pub struct PdfPreviews<G: Gpu> { /* textures by page, of one document */ } // new(), len(), step(ctx, ready) -> bool
pub fn draw<G: Gpu>(ctx: &mut RenderCtx<G>, chooser: &PdfChooser, previews: &PdfPreviews<G>, editor: &Editor, insets: SafeInsets);
```

Other files:

- `app.rs`, `TabletShell`: `pub pdf: PdfFlow`, `pub pdf_asked: Option<PdfEntry>`, `pub pdf_closing: Option<PdfId>` (what `step` closes next). The loop owns a `PdfDesk` and calls `step` each turn; an open chooser takes every event before the drawings screen and the canvas.
- `drawings_screen.rs`: `ScreenRequest::OpenPdf`, `ScreenLayout::pdf_button: Aabb`. `serve` stops the flow when the store changes drawing, except for the two renames.
- `drawing_menu.rs`: `DrawingMenuAction::AddPdf`, *Add PDF pages*; `ALL` has 8 rows. `ui_shapes.rs`: `Icon::Pdf`, for both entries.
- `pages_panel.rs`: `PanelLayout::{dark_page, dark_all}: Option<Aabb>`, `PagesRequest::{DarkPaper(bool), DarkPaperAll(bool)}`.
- `message.rs`: `MessageAction::StopPdf`, `Message::pdf_progress(done: usize, total: usize) -> Self`.
- `editor.rs` (core): `insert_image_page(&mut self, at: usize, image: BackgroundImage, camera: Camera) -> bool`; `fill_blank_page(&mut self, page: usize, image: BackgroundImage, camera: Camera) -> bool`; `set_dark_paper_on_all(&mut self, dark: bool) -> bool`.

### Behaviour

- Confirming with `NewDrawing` calls `store.switch(editor, None)`, sets the pen, then `store.rename_open` with the stem of `free_path(files_dir, safe_name(name without .pdf))`; the drawings screen closes. An error shows as a message and the chooser stays.
- Pages are asked as `PdfScale::Page` in order, once, when the import starts; previews that wait are dropped by the bridge order. Files are read one at a time by the worker.
- The last page, *Stop* and a failure of all pages close the document.
- `pdf_page_view`: margins of 16 dp, 72 dp on the side of the dock; the page is at the left. Landscape zoom is the smaller of the height that fits and 60 % of the safe width.
  Tests step: the right edge of the page is at most at 62 % of the safe width (this replaces the 60 %).
- `TabletShell::pdf_answer: Option<ChooserRequest>` (new): `dispatch_with_shell` sets it from an open chooser and `step` does it. A tap on *Stop* does `pdf_closing = pdf.stop()`.
- `PdfDesk::ready: VecDeque<(usize, DecodedImage)>` holds decoded previews; `PdfPreviews::step(ctx, doc: PdfId, ready: &mut VecDeque<(usize, DecodedImage)>) -> bool` uploads one, and drops all when `doc` changes.
- `place`: fills the page `next_at` only while none of the import is placed, it is the page shown and it is blank; else inserts. It adds 1 to `done`; a failed page adds 1 too, and joins `failed`.
- *On all pages* asks for `true` while some image is not dark.
- Confirm reads *Create drawing* or *Add after page N*; the header has the name and *C of N pages*.

## Out of scope

- Exporting an annotated PDF (idea L3, later).

## Files owned

- `src/shell/pdf_chooser.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/pdf_source.rs`
- `src/shell/drawings_screen.rs`, `src/shell/drawing_menu.rs`
- `src/shell/pages_panel.rs`
- `src/shell/back.rs`
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/app.rs` (wiring)
- `src/shell/message.rs`, `crates/draw-core/src/core/editor.rs` (widened in the spec, see *Log*)
- `docs/features/` (new note: PDF lists)

## Subtasks (one commit each)

- [x] spec — `docs(T254): …`
- [x] tests — `test(T254): …`
- [x] models — `feat(T254): …`
- [x] behaviour — `feat(T254): …`
- [x] quality — `chore(T254): …`
- [x] docs — `docs(T254): …`

## Learning path

No tutorial: no new Rust idea; the worker thread is the one of [[T252 Page images in memory and dark paper]].

## Log

- 2026-12-23 — Spec written, with [[ADR-T254-1 PDF pages join a drawing without an undo step]]. Branch starts from `task/T253-pdf-pages-from-android` (batch).
- 2026-12-23 — UNATTENDED CHOICE: *Add PDF pages* in the drawing menu starts with *This drawing*, as in the prototype; *Open PDF* starts with a new drawing.
- 2026-12-23 — UNATTENDED CHOICE: adding PDF pages is not an undo step, and it empties the undo of page operations.
- 2026-12-23 — UNATTENDED CHOICE: progress is a message with *Stop*; dark paper has a second row in the footer of the Pages panel.
- 2026-12-23 — Files widened: `editor.rs`, because no command adds a page without showing it, and `message.rs`, for the progress with *Stop*.
- 2026-12-23 — Tests written, red. They were never compiled (session budget): a compile error that is not a missing item of the spec may be fixed, with a line here.
- 2026-12-23 — Tests read again against the code they call, still not compiled: `drawing_menu::menu_has_no_save_button` still asked for 7 rows and now asks for 8 (9 with *Try again*). No other test found that pins the 7 rows.
- 2026-12-23 — For the tests step: the signatures above were settled from the code of T247 to T253, but whether `PdfId` can be made in a test of the shell, and which derives `TabletShell` has, was not checked. Correct the note in the tests commit if they force a change. Existing tests that pin the 7 menu rows and the lone *New drawing* change with it.
- 2026-12-23 — Models in; the workspace tests compile with them. Placeholders for the behaviour step: `ScreenLayout::pdf_button` is empty, `PanelLayout::{dark_page, dark_all}` are `None`, and new match arms are `todo!()` (also `Icon::Pdf`). `PdfDesk` gets its worker fields there.
- 2026-12-23 — Behaviour step, in progress (uncommitted): `editor.rs`, `message.rs`, `pdf_chooser.rs` and the chooser events in `app.rs` are written, not compiled. All behaviour and wiring is written and `cargo build` passes; 950 tests of one binary pass, the full run exceeded 600 s and was not seen to the end. Left: `cargo test --workspace` (in the background, filter `FAILED|panicked|test result`), fix, commit `feat(T254)`, tick *behaviour*.
- 2026-12-23 — Behaviour done: `cargo test --workspace` passes with no failure.
- 2026-12-23 — UNATTENDED CHOICE: clippy rejected two lines of the committed tests in `pdf_chooser.rs` (`large_stack_arrays`, `assert_is_empty`). Only their form changed (`&vec![…]`, `assert_eq!(…, [])`); what they check is the same.
- 2026-12-23 — Review: `scripts/check.sh` passes; feature note [[PDF lists]] added. Manual check left for the owner, on the tablet: open a real list and solve one page with the pen.
