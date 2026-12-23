---
id: T252
title: Page images in memory and dark paper
status: todo
wave: 122
branch: task/T252-page-images-in-memory-and-dark-paper
depends_on: [T251]
adrs: []
feature: ""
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

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Memory.** Only the images of the current page and its two neighbours are kept uncompressed, in memory and on the graphics side. 40 pages of 1654×2339 stay under 80 MB of pixels.
  *Test:* `core::background::tests::only_nearby_pages_are_decoded`
- **AC-2** — **Turning pages.** The neighbours are decoded ahead, off the frame. A page that is not ready shows its paper colour and then the image; the frame never waits.
  *Test:* `shell::page_images::tests::page_turn_never_waits_for_a_decode`
- **AC-3** — **Saving.** With 40 such pages the frame that starts a save stays inside the redraw budget: the text is built on the save thread from a cheap copy.
  *Test:* `save_of_many_images_stays_in_budget` (tests/perf.rs)
- **AC-4** — **Damaged image.** A file whose image is damaged is still refused at load, as today, without keeping every image uncompressed.
  *Test:* `core::background::tests::damaged_image_is_refused_at_load`
- **AC-5** — **Dark paper.** A flag on the background inverts the lightness and keeps the hue, on screen and in PNG and SVG. The original bytes do not change, and switching can be undone.
  *Test:* `core::background::tests::dark_paper_keeps_the_original_bytes`
- **AC-6** — **File.** The flag and the origin (name of the source file and page number) are optional records of file version 2.
  *Test:* `core::file::tests::background_flag_and_origin_round_trip`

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

## Subtasks (one commit each)

- [ ] spec — `docs(T252): …`
- [ ] tests — `test(T252): …`
- [ ] models — `feat(T252): …`
- [ ] behaviour — `feat(T252): …`
- [ ] quality — `chore(T252): …`
- [ ] docs — `docs(T252): …`

## Learning path

Settled in the spec step.

## Log
