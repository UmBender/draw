---
id: T255
title: Images as shapes
status: todo
wave: 125
branch: task/T255-images-as-shapes
depends_on: [T254]
adrs: []
feature: ""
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

- **AC-1** — **Shape.** `Shape::Image` has the image data (shared, never copied), a box, a crop as fractions, the dark paper flag and an optional origin.
  *Test:* `core::shape::tests::image_clone_shares_the_data`
- **AC-2** — **Editing.** Select, move, align, order, duplicate, lock and delete work. Colour, width and fill leave it alone. The eraser never removes an image.
  *Test:* `core::editor::tests::eraser_leaves_images`
- **AC-3** — **Resize.** Keeps the proportions of the cropped image, with a minimum size.
  *Test:* `core::shape::tests::image_resize_keeps_proportions`
- **AC-4** — **File.** Images are records of file version 2, each different image stored once per file. Limits as for backgrounds.
  *Test:* `core::file::tests::repeated_image_is_stored_once`
- **AC-5** — **Old backgrounds.** A background still loads and works as today, and can be turned into a locked image at the back, and undone.
  *Test:* `core::editor::tests::background_becomes_a_locked_image`
- **AC-6** — **Other formats.** Snapshots, the internal clipboard and the undo limit count and keep images. Damaged ones are refused.
  *Test:* `core::snapshot::tests::image_shapes_round_trip`

## Out of scope

- Drawing them: [[T256 Draw and export images]]. Handles and crop: [[T257 Resize and crop images]].

## Files owned

- `crates/draw-core/src/core/`
- `crates/draw-core/src/machine/`
- `src/shell/render.rs`, `src/shell/retained.rs` (keep compiling)
- `tests/files.rs`, `tests/files/v2-images.draw` (new)
- `tests/fuzz.rs`, `tests/model.rs`
- `tests/snapshots.rs`

## Subtasks (one commit each)

- [ ] spec — `docs(T255): …`
- [ ] tests — `test(T255): …`
- [ ] models — `feat(T255): …`
- [ ] behaviour — `feat(T255): …`
- [ ] quality — `chore(T255): …`
- [ ] docs — `docs(T255): …`

## Learning path

Settled in the spec step.

## Log
