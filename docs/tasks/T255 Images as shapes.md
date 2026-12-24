---
id: T255
title: Images as shapes
status: review
wave: 125
branch: task/T255-images-as-shapes
depends_on: [T254]
adrs: ["[[ADR-T255-1 Images are shapes that share their data]]"]
feature: "[[Background image layer]]"
tutorial: ""
tags: [task, android, ui]
---

# T255 Images as shapes

## Goal

An image can be an ordinary object of a page, several per page: selected, moved, locked, copied and undone like any shape. This task is the model and the file.

Idea `I1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Pages from a PDF stay backgrounds: no need to convert them.
- Needs an ADR under [[ADR-T108-1 The draw file format and its promise]] and ADR-T228-1.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

Decisions: [[ADR-T255-1 Images are shapes that share their data]].

- **AC-1** — **Shape.** `Shape::Image` has the image data (shared, never copied), a box, a crop as fractions, the dark paper flag and an optional origin.
  *Tests:*
  - `core::shape::tests::image_clone_shares_the_data` — a clone, and the clone after `translate`, `scaled_about`, share the data (`ImageData::shares`).
  - `core::shape::tests::image_hit_and_bounds_are_the_box` — bounds are exactly the box; every inside point is hit by `hit` and `hit_outline`, one outside beyond the tolerance is not; `is_closed` and `contains` are false; no text slot.
  - `core::shape::tests::image_with_bad_box_is_not_finite` — a non-finite corner, `a` not above and left of `b`, or an overflowing side.
  - `core::image::tests::crop_takes_ordered_fractions_only` — `Crop::new` refuses NaN, values outside 0 to 1 and `min >= max` on an axis; `Crop::FULL` is all.
  - `core::image::tests::image_data_equality_is_by_bytes` — equal bytes loaded apart are equal but not shared; other bytes differ; bad PNG and over the limits are refused.
- **AC-2** — **Editing.** Select, move, align, order, duplicate, lock and delete work. Colour, width and fill leave it alone. The eraser never removes an image.
  *Tests:*
  - `core::editor::tests::eraser_leaves_images` — a drag of the eraser and a right drag over a stroke on an image remove the stroke only.
  - `core::editor::tests::image_is_edited_like_any_shape` — a click selects it, then move, align (with a second shape), send to back, duplicate, lock (no longer selectable), unlock and delete, each undone to the same document.
  - `core::editor::tests::colour_width_and_fill_leave_images_alone` — with the image selected; the bucket on an image above a rectangle fills the rectangle.
- **AC-3** — **Resize.** Keeps the proportions of the cropped image, with a minimum size.
  *Tests:*
  - `core::shape::tests::image_resize_keeps_proportions` — uneven factors give the smaller one on both sides, for a cropped image too.
  - `core::shape::tests::image_min_scale_limits_the_shorter_side` — equal factors on both axes that leave the shorter side at `MIN_SCALED_SIZE`.
  - `core::tools::select::tests::image_handle_drag_keeps_proportions` — an uneven drag of a handle without `Shift` gives the result of the same drag with it, the opposite corner stays; also for an image with a rectangle.
- **AC-4** — **File.** Images are records of file version 2, each different image stored once per file. Limits as for backgrounds.
  *Tests:*
  - `core::file::tests::repeated_image_is_stored_once` — one image twice on a page and once on another, and equal bytes loaded apart: one `image-data` record; two different images: two. After loading, equal images share the data, and saving again gives the same bytes.
  - `core::file::tests::images_need_file_version_two` — a drawing with an image is version 2; removing it gives version 1 again.
  - `core::file::tests::bad_images_are_refused` — the records in version 1, an index without a record, bad base64, a bad PNG, one over 8192 on a side, a bad crop, a box without area, extra tokens; each error has its line.
  - `tests/files.rs`: `images_fixture_loads_and_saves_the_same_bytes`, on `tests/files/v2-images.draw`.
- **AC-5** — **Old backgrounds.** A background still loads and works as today, and can be turned into a locked image at the back, and undone.
  *Tests:*
  - `core::editor::tests::background_becomes_a_locked_image` — same box, data, dark flag and source, at place 0 below the shapes, locked, also from an unlocked background; one undo restores the page, redo repeats it; the base revision changes.
  - `core::editor::tests::page_without_background_makes_no_image` — returns `false`, no undo step.
  - The existing tests of backgrounds pass unchanged.
- **AC-6** — **Other formats.** Snapshots, the internal clipboard and the undo limit count and keep images. Damaged ones are refused.
  *Tests:*
  - `core::snapshot::tests::image_shapes_round_trip` — images on the page, only in the undo or redo entries, only in the clipboard, and on another page; version 4, each stored once.
  - `core::snapshot::tests::damaged_image_shapes_are_refused` — as in the file, and in version 3.
  - `core::clipboard::tests::pasted_image_shares_the_data`
  - `core::document::tests::moved_image_counts_no_image_bytes` — `Transaction::heap_bytes` counts the PNG for an insert, a remove and a replace by other data, and not for a move.
  - `tests/fuzz.rs`, `tests/model.rs`: images among the generated shapes and `background_to_image` among the steps; `tests/snapshots.rs`: `image_snapshot_round_trips`.

### Types and signatures

New module `crates/draw-core/src/core/image.rs` (`ImageKey`, `DecodedImage`,
`PageSource` and `BackgroundError` stay in `background.rs`):

```rust
pub struct ImageData { /* png: Arc<[u8]>, width, height, opaque */ }
impl ImageData {
    pub fn from_png(png: Vec<u8>) -> Result<Self, BackgroundError>;
    pub const fn width(&self) -> u32;
    pub const fn height(&self) -> u32;
    pub const fn is_opaque(&self) -> bool;
    pub fn png_bytes(&self) -> &[u8];
    pub fn shares(&self, other: &Self) -> bool;      // same buffer
    pub fn key(&self, dark: bool) -> ImageKey;
    pub fn decode(&self, dark: bool) -> Result<DecodedImage, BackgroundError>;
}                                                    // PartialEq: shares, or equal bytes

pub struct Crop { /* min: Vec2, max: Vec2 */ }       // Copy, PartialEq, Default = FULL
impl Crop {
    pub const FULL: Self;
    pub fn new(min: Vec2, max: Vec2) -> Option<Self>;
    pub const fn min(&self) -> Vec2;
    pub const fn max(&self) -> Vec2;
}
```

In `shape.rs`:

```rust
Shape::Image { a: Vec2, b: Vec2, data: ImageData, crop: Crop, dark: bool,
               source: Option<Arc<PageSource>> }
```

- `source` is behind an `Arc` so that the enum does not grow.
- `style()` is `ColorId::INK` with width 0, as nothing is drawn with it.
- `BackgroundImage` keeps its API, holds an `ImageData`, and gains
  `pub const fn data(&self) -> &ImageData`.
- `Editor::background_to_image(&mut self) -> bool`.
- `Writer` collects the images while the records are written and puts the
  `image-data` records at a remembered place at the end; `Reader` keeps the
  images read, for the shapes that name them.
- Renderers, the minimap and SVG get an arm that draws nothing (T256).

## Out of scope

- Drawing them: [[T256 Draw and export images]]. Handles and crop: [[T257 Resize and crop images]].

## Files owned

- `crates/draw-core/src/core/`
- `crates/draw-core/src/machine/`
- `src/shell/render.rs`, `src/shell/retained.rs` (keep compiling)
- `tests/files.rs`, `tests/files/v2-images.draw` (new)
- `tests/fuzz.rs`, `tests/model.rs`
- `tests/snapshots.rs`
- Only for a new `match` arm: `src/shell/minimap.rs`, `crates/draw-gfx/src/tessellate.rs`

## Subtasks (one commit each)

- [x] spec — `docs(T255): …`
- [x] tests of `draw-core` — `test(T255): …`
- [x] tests in `tests/` — `test(T255): …`
- [x] models — `feat(T255): …`
- [x] behaviour — `feat(T255): …`
- [x] quality — `chore(T255): …`
- [x] docs — `docs(T255): …`

## Learning path

No tutorial: sharing with `Arc` was already taught with the backgrounds.

## Log

- 2026-12-23 — Spec written, [[ADR-T255-1 Images are shapes that share their data]].
- 2026-12-23 — UNATTENDED CHOICE: turning a background into an image is a method of
  `Editor`, not a `Command`, so the palette and the help of the desktop do not change.
  A later task gives it a button.
- 2026-12-23 — UNATTENDED CHOICE: *Clear all* removes unlocked images; only the eraser
  skips them. A selection with an image always resizes in proportion.
- 2026-12-23 — UNATTENDED CHOICE: moving an image counts none of its bytes in the undo
  limit; adding or removing it does.
- 2026-12-23 — Files owned widened to `src/shell/minimap.rs` and
  `crates/draw-gfx/src/tessellate.rs`: each has a `match` over every shape.
- 2026-12-23 — The tests step is two commits, as it is too big for one session. The
  first has the unit tests of `draw-core`, with the helpers in `core::image::testkit`.
  They do not compile until the models step, so only their names were checked.
  Left for the second: `images_fixture_loads_and_saves_the_same_bytes` with
  `tests/files/v2-images.draw`, `image_snapshot_round_trips`, and images and
  `background_to_image` in `tests/fuzz.rs` and `tests/model.rs`.
- 2026-12-23 — Second tests commit. The existing properties of `tests/fuzz.rs` start
  with images in half of the cases, and page operations have a step that turns a
  background into an image. In `tests/model.rs` a new action does it and unlocks the
  image. `tests/files.rs` and `tests/snapshots.rs` compile and fail at the first
  `image-data` record; the other two do not compile until the types exist.
- 2026-12-23 — Models: `ImageData`, `Crop`, `Shape::Image` with its geometry, and an arm
  in every `match`. Left for the behaviour step: the records in `file.rs` and
  `snapshot.rs` (a `todo!()` in the shape writer), `Editor::background_to_image`
  (`todo!()`), the eraser, the resize in proportion of the select tool, and the bytes of
  a `Replace` in `Transaction::heap_bytes`.
- 2026-12-23 — One assertion of `tests/fuzz.rs` did not compile (`prop_assert!` reads the
  braces of `Shape::Image { .. }` as a format). It checks the same through a variable.
- 2026-12-23 — Behaviour: the image records of the file and the snapshot, the eraser,
  the resize in proportion, the undo bytes and `Editor::background_to_image`.
  The unit tests of all crates and `files`, `snapshots`, `model` and `fuzz` in `tests/`
  pass; the other programs in `tests/` are left for the gates.
- 2026-12-23 — Three unit tests contradicted the code they call, and were fixed without
  dropping an assertion. `images_need_file_version_two` and `image_shapes_round_trip`
  undid an insert made with `Editor::insert_shape`, which records no undo step: they use a
  test-only `insert_shape_undoable`. `image_is_edited_like_any_shape` sent the image back
  with `LowerSelection`, which only passes shapes that overlap (ADR-T100-1): it uses
  `SelectionToBottom`, the "send to back" of AC-2.
- 2026-12-23 — For the quality step: with the default test profile, the build of the unit
  tests of `draw-core` ends with a SIGTERM (exit 143) under the 1 GiB cap of the batch,
  most likely for memory, so `scripts/check.sh` should fail there too. It builds under the
  same cap with `--config profile.test.debug=0 --config profile.test.incremental=false`
  (only tried together). Settle it by needing less memory in the profile of `Cargo.toml`,
  not by a higher cap. Also `run_session` in `tests/fuzz.rs` is reported as never used.
- 2026-12-23 — Quality: `scripts/check.sh` and `scripts/android.sh check` pass. The
  lints asked for a named type in `tests/model.rs`, an `assert_eq!` in a test of
  `shape.rs` and a method path in `editor.rs`; the unused `run_session` is gone. No
  assertion changed its meaning.
- 2026-12-23 — UNATTENDED CHOICE: `Cargo.toml` (not in *Files owned*) sets
  `incremental = false` in `[profile.test]`. It is enough alone for the unit tests of
  `draw-core` to build under the 1 GiB cap, so `debug` keeps the lines of backtraces
  (T77). The price: a small change compiles the whole test crate again.
- 2026-12-23 — Docs: [[Background image layer]] describes images as shapes, and no longer
  says that dark paper has no control (T254 added it). No tutorial.
