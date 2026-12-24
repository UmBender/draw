---
id: T252
title: Page images in memory and dark paper
status: review
wave: 122
branch: task/T252-page-images-in-memory-and-dark-paper
depends_on: [T251]
adrs: ["[[ADR-T252-1 Page images are decoded near the current page]]"]
feature: "[[Background image layer]]"
tutorial: ""
tags: [task, android, ui]
---

# T252 Page images in memory and dark paper

## Goal

A drawing with dozens of page images opens, saves and turns pages without using much memory, and each image can be shown as dark paper, so that the light ink is readable on it.

Idea `L1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Today `BackgroundImage` keeps the PNG and the RGBA pixels of every page, decoded at load: 40 pages would need about 600 MB.
- Checking a PNG at load can decode it and drop the pixels.
- Needs an ADR that amends ADR-T228-1.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

Decisions: [[ADR-T252-1 Page images are decoded near the current page]]. "Ahead" below is the mode with the worker (tablet interface); the desktop decodes on the calling thread.

- **AC-1** — **Memory.** Only the images of the current page and its two neighbours are kept uncompressed, in memory and on the graphics side. 40 pages of 1654×2339 stay under 80 MB of pixels.
  - `shell::page_images::tests::only_nearby_pages_are_decoded`: 40 pages with different images (small ones, sizes scaled in the sum); walking all pages, after each step the textures are those of `n-1`, `n`, `n+1` once settled, never more than 4, and textures plus the decode in flight (counted as two images) stay under 80 MB for 1654×2339.
  - `core::background::tests::nearby_pages_stop_at_the_ends`: order current, next, previous; one page gives itself.
  - `core::background::tests::background_holds_no_pixels`: `heap_bytes` is the PNG and the source name.
  - `draw_gfx::background::tests::retain_drops_the_other_textures`.
- **AC-2** — **Turning pages.** The neighbours are decoded ahead, off the frame. A page that is not ready shows its paper colour and then the image; the frame never waits.
  - `shell::page_images::tests::page_turn_never_waits_for_a_decode`: with a decoder that blocks on a channel, `step` returns and the page draws paper; once released, a later `step` answers `changed` and the image is drawn.
  - `shell::page_images::tests::neighbours_are_decoded_after_the_current_page`: current, next, previous, then the page the panel asks for; one at a time; a turn to a decoded neighbour decodes only the new neighbour.
  - `shell::page_images::tests::late_image_of_a_left_page_is_dropped`, `failed_decode_is_not_repeated`.
  - `core::background::tests::paper_colour_follows_the_flag`: white, `dark_pixel` of white, `None` with a transparent pixel.
  - `shell::pages_panel::tests::preview_waits_for_its_image`: ahead, no preview is made of a page whose image is not ready; it is what `wants_image` answers, and is made once ready.
- **AC-3** — **Saving.** With 40 such pages the frame that starts a save stays inside the redraw budget: the text is built on the save thread from a cheap copy.
  - `perf_save_of_many_images_is_under_2ms` (tests/perf.rs, ignored like the others; the filter needs `perf` in the name): time of `DrawingStore::save_now` with no write running.
  - `shell::drawing_store::tests::the_writer_builds_the_text`: the mark is `None` while the writer runs and that of the file after `wait`; a flush with no change then writes nothing.
- **AC-4** — **Damaged image.** A file whose image is damaged is still refused at load, as today, without keeping every image uncompressed.
  - `core::background::tests::damaged_image_is_refused_at_load`: image data cut short and a changed byte in it, through `from_png` and through `DocFile::parse` (error with the line).
- **AC-5** — **Dark paper.** A flag on the background inverts the lightness and keeps the hue, on screen and in PNG and SVG. The original bytes do not change, and switching can be undone.
  - `core::background::tests::dark_paper_keeps_the_original_bytes`: same `png_bytes`, other `decode`, another `key`; switching back gives the first pixels and an equal key.
  - `core::background::tests::dark_pixel_inverts_lightness_and_keeps_hue`: white to about 26, black to about 230 (±1), greys stay grey, dark red stays reddest in red, alpha is kept.
  - `core::editor::tests::dark_paper_can_be_undone`: also `false` with no background or no change, and a new page stamp.
  - `core::svg::tests::dark_paper_is_a_filter_in_svg`: same data URI, one filter; without the flag the text is as before.
  - `dark_paper_is_in_the_exported_image` (tests/background.rs, on GL: the recording GPU keeps no pixels), also when ahead with no texture ready; `shell::page_image::tests::export_has_an_image_that_is_not_ready`.
- **AC-6** — **File.** The flag and the origin (name of the source file and page number) are optional records of file version 2.
  - `core::file::tests::background_flag_and_origin_round_trip`: each alone and both, a name with spaces, quotes and accents; version 2 with them, version 1 without; refused in version 1, without a `background`, twice, or with page 0.
  - `core::snapshot::tests::background_extras_round_trip_in_the_history`: version 4 also when only an undo or redo entry has them.

### Types and signatures

- `core::background`:
  - `BackgroundImage` loses `rgba`, `rgba()` and `rgba_arc()`; gains `dark: bool`, `opaque: bool`, `source: Option<PageSource>`. `from_png*` keep their signatures and limits, decode the whole image as now, and drop it.
  - `pub struct PageSource { pub name: String, pub page: u32 }` (`Debug, Clone, PartialEq, Eq`; page from 1).
  - `with_dark(self, bool) -> Self`, `is_dark(&self) -> bool`, `with_source(self, Option<PageSource>) -> Self` (page 0 gives none), `source(&self) -> Option<&PageSource>`, `paper(&self) -> Option<[u8; 4]>`.
  - `pub struct ImageKey` (`Debug, Clone, PartialEq, Eq`): the `Arc` of the PNG, compared by pointer, and the flag. `key(&self) -> ImageKey`.
  - `pub struct DecodedImage { pub key: ImageKey, pub width: u32, pub height: u32, pub rgba: Vec<u8> }`; `decode(&self) -> Result<DecodedImage, BackgroundError>` applies dark paper.
  - `pub fn dark_pixel(rgba: [u8; 4]) -> [u8; 4]`; `pub fn nearby_pages(current: usize, count: usize) -> impl Iterator<Item = usize>`.
- `core::editor`: `set_dark_paper(&mut self, dark: bool) -> bool`, through `set_background`. `file_version` and `snapshot_version` look at the extras.
- `draw_gfx::background::BackgroundLayer`: keyed by `ImageKey`. `sync` stays: decodes when missing and keeps only that texture. New: `get(&self, &ImageKey) -> Option<&G::Texture>`, `put(&mut self, &mut G, &DecodedImage) -> Result<(), GpuError>`, `retain(&mut self, &[ImageKey])`, `len`, `is_empty`.
- `shell::render_ctx`: `set_decode_ahead(bool)` (default `false`); `background_ready(&self, Option<&BackgroundImage>) -> bool` (true with none or not ahead); `put_background(&DecodedImage) -> bool`; `retain_backgrounds(&[ImageKey])`; `background_count() -> usize`; `draw_background_now(..)`, like `draw_background` but always with the image, whose texture is not kept if it was not there. `page_image::paint` uses it. Ahead, the two old functions draw the texture or the paper.
- `shell::page_images` (new): `pub struct PageImages`; `new()`; `with_decoder<D>(decode: D) -> Self where D: Fn(&BackgroundImage) -> Option<DecodedImage> + Send + 'static`; `step<G: Gpu>(&mut self, ctx: &mut RenderCtx<G>, editor: &Editor, extra: Option<usize>) -> ImagesTurn`; `pub struct ImagesTurn { pub changed: bool, pub wake: Option<Duration> }` (`changed`: the image shown arrived; `wake`: while a decode runs, or waits for the extra texture to go).
- `shell::pages_panel::PagePreviews`: `wants_image<G>(&self, ctx, editor, pages: &[usize]) -> Option<usize>`; `step` skips pages that are not ready.
- `shell::drawing_store`: private `TextMark { len: usize, hash: u64 }`, `TextMark::of(&str)`; `on_disk: Option<TextMark>`; the writer answers the path and the mark.
- `shell::app`: `PageImages` only with the tablet interface, stepped before the frame; `changed` sets `CachedFrame::rerender`.

### Edge cases

- The same image on two pages is decoded once. After a lost device, textures are asked for again.
- An extra texture is used for its preview in the same turn and dropped before the next decode starts.
- A dropped `PageImages` closes its channel and does not wait for the thread.
- Old tests that read `rgba()` or `rgba_arc()` use `decode()` and `key()` instead.

## Out of scope

- Images as shapes: [[T255 Images as shapes]].

## Files owned

- `crates/draw-core/src/core/` (`background.rs`, `document.rs`, `editor.rs`, `snapshot.rs`, `file.rs`, `svg.rs`)
- `crates/draw-gfx/src/background.rs`
- `src/shell/page_images.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/render_ctx.rs`, `src/shell/render.rs`, `src/shell/retained.rs`
- `src/shell/drawing_store.rs`, `src/shell/autosave.rs`
- `src/shell/app.rs` (wiring)
- `tests/background.rs`, `tests/perf.rs`
- `docs/features/Background image layer.md`
- Added in the spec step: `src/shell/page_image.rs` (exports decode now), `src/shell/pages_panel.rs` (previews wait for their image)

## Subtasks (one commit each)

- [x] spec — `docs(T252): …`
- [x] tests of `draw-core` and `draw-gfx` — `test(T252): …`
- [x] tests of the shell and `tests/` — `test(T252): …`
- [x] models — `feat(T252): …`
- [x] behaviour — `feat(T252): …`
- [x] quality — `chore(T252): …`
- [x] docs — `docs(T252): …`

## Learning path

No tutorial: channels and threads are already in the code. The docs step updates [[Background image layer]].

## Log

- 2026-12-23 — Spec refined. Branch starts from `task/T251-page-buttons-and-pages-panel` (batch).
- 2026-12-23 — UNATTENDED CHOICE: the worker runs only with the tablet interface; the desktop decodes when it draws the page, so no desktop frame lacks its image.
- 2026-12-23 — UNATTENDED CHOICE: the test of AC-1 moved from `core::background` to `shell::page_images`, where the textures are; the perf test got the `perf_` prefix that its filter needs.
- 2026-12-23 — UNATTENDED CHOICE: no switch for dark paper in the interface here; it is AC-6 of [[T254 Solve a list in PDF]].
- 2026-12-23 — Not covered: previews of the Drawings screen open the whole file on the frame, as before.
- 2026-12-23 — The tests step is two commits, for its size. Written: every test of `core::` and `draw_gfx::` above, plus `page_source_needs_a_page_from_one`, `image_key_is_that_of_the_png_in_memory` and `bad_background_extras_are_refused`. `damaged_image_is_refused_at_load` passed on the old code: it guards what is there. The others do not compile until the models step.
- 2026-12-23 — Left for the second commit, before the models step: the tests of `shell::page_images` (new file and its line in `src/shell/mod.rs`), `shell::page_image`, `shell::pages_panel`, `shell::drawing_store`, and `perf_save_of_many_images_is_under_2ms`; `tests/background.rs:441` to `444` read `rgba()` and need `decode()`.
- 2026-12-23 — Tests of the shell and `tests/` written, all that they need is public. They do not compile until the models step: `cargo check` names only the types and methods that are missing, and `cargo fmt` is clean. Clippy and the borrow checker have not seen them: the models step may fix what those refuse, without weakening a test. `src/shell/page_images.rs` has only its tests yet.
- 2026-12-23 — Models done: every test compiles. Run and green: `background` in `draw-gfx`, `drawing_store` in `draw`; the others not run. Left for behaviour: each `todo!()`; paper in the two old draw functions when ahead; `page_image::paint`; `PagePreviews::step`; the file, snapshot and SVG records; the wiring in `app.rs`; `DrawingStore::start`, which still builds the text on the frame (AC-3).
- 2026-12-23 — Behaviour is two commits, for its size. First: `draw-core` (dark paper, records, SVG), `PageImages`, `RenderCtx`, `PagePreviews`, `page_image::paint`. Left for the second: `DrawingStore::start` builds the text on the writer thread (AC-3); the wiring in `app.rs` (`set_decode_ahead`, `PageImages::step` before the frame with `wants_image` as `extra`, `changed` sets `CachedFrame::rerender`, `wake`; a new `PageImages` after a lost device, because a failed upload is not tried again); then every test, `perf_save_of_many_images_is_under_2ms` and `tests/background.rs` too.
- 2026-12-23 — Behaviour done, second commit: the writer thread builds the text; `app.rs` steps the images before `tick_store`, which has the only `wake_within` of the loop, and not while the window is paused. Added `page_images_are_decoded_ahead_with_the_tablet_interface_only` for that wiring. Every test of the workspace is green. The start of a save with 40 images of 2.4 MB takes 44 µs (median, release; budget 2 ms). Left: `scripts/check.sh` (clippy and docs not run yet), then the docs step.
- 2026-12-23 — Quality done: `scripts/check.sh` and `scripts/android.sh check` are green. `draw_command` of `draw_gfx::background` takes an optional texture, so that `RenderCtx` uses it again; its old test wraps the argument in `Some`. Clippy also asked for changes of form in three tests; no assertion is weaker. Left: the docs step.
- 2026-12-23 — Known limit: a page in view in the pages panel whose image cannot be uploaded keeps the pages after it, which are not near the current one, without a preview. The load already refuses a damaged image, so only the graphics side can cause it.
- 2026-12-23 — Docs done: [[Background image layer]] updated; no tutorial. For the integrator, outside the files owned: [[Editor snapshots]] lists what file version 2 and snapshot version 4 add, and does not name `background-dark`, `background-source` and `set-background-with` yet.
