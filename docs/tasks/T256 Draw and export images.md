---
id: T256
title: Draw and export images
status: todo
wave: 126
branch: task/T256-draw-and-export-images
depends_on: [T255]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T256 Draw and export images

## Goal

Images on a page are drawn on screen, in order with the other shapes, and in every export.

Idea `I1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- `BackgroundLayer` already caches a texture by `Arc::ptr_eq`: generalise it.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **On screen.** Each image is one textured rectangle with its crop, in its place in the order of the shapes, in both renderers (`layers` and `retained`).
  *Test:* `image_is_drawn_in_order` (tests/background.rs)
- **AC-2** — **Memory.** Images follow the rule of [[T252 Page images in memory and dark paper]]: only those of nearby pages are uncompressed; the same image is uploaded once.
  *Test:* `shell::page_images::tests::same_image_uploads_once`
- **AC-3** — **Still frames.** Panning, zooming and drawing upload nothing.
  *Test:* `image_pan_uploads_nothing` (tests/background.rs)
- **AC-4** — **Exports.** PNG and SVG show the crop, the order and the dark paper.
  *Test:* `core::svg::tests::image_is_cropped_in_svg`
- **AC-5** — **Losing the graphics device.** After the app returns from the background the images are drawn again.
  *Test:* `shell::page_images::tests::images_return_after_device_loss`

## Out of scope

- Rotation.

## Files owned

- `crates/draw-gfx/src/`
- `src/shell/page_images.rs`
- `src/shell/render.rs`, `src/shell/render_ctx.rs`, `src/shell/retained.rs`, `src/shell/page_image.rs`
- `crates/draw-core/src/core/svg.rs`
- `src/shell/minimap.rs`
- `src/shell/app.rs` (wiring)
- `tests/background.rs`, `tests/svg.rs`

## Subtasks (one commit each)

- [ ] spec — `docs(T256): …`
- [ ] tests — `test(T256): …`
- [ ] models — `feat(T256): …`
- [ ] behaviour — `feat(T256): …`
- [ ] quality — `chore(T256): …`
- [ ] docs — `docs(T256): …`

## Learning path

Settled in the spec step.

## Log
