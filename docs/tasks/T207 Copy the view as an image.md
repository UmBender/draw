---
id: T207
title: Copy the view as an image
status: ready
wave: 87
branch: task/T207-copy-the-view-as-an-image
depends_on: []
adrs: []
feature: "[[Editing tools]]"
tutorial: ""
tags: [task]
---

# T207 Copy the view as an image

## Goal

`Ctrl+Shift+C` with nothing selected puts the view (what is on screen, as
`Ctrl+E` writes it) on the system clipboard as a PNG.

## Known facts (2026-12-09)

- `Ctrl+Shift+C` copies the selection as a PNG (T115, ADR-T115-1) and does
  nothing without a selection (`copy_image_with_nothing_selected_does_nothing`).
- `Ctrl+E` reads the document layer back and encodes it with the `png`
  crate (ADR-T92-1, ADR-T92-2).
- The clipboard already serves `image/png` on Wayland and X11 (T143, T170).

## Spec

Owner decisions are marked (owner).

- **AC-1** (owner) — With nothing selected, `Ctrl+Shift+C` offers the same
  image `Ctrl+E` would write, as `image/png`; a notice confirms it. With a
  selection it copies the selection as before.
- **AC-2** (owner) — The whole drawing is copied with `Ctrl+A` then
  `Ctrl+Shift+C`; no extra binding.
- **AC-3** — Pasting into another app gives the image, on native Wayland and
  X11 (checked by hand).

Replaces `copy_image_with_nothing_selected_does_nothing`.

## Out of scope

- Copying as SVG; pasting images into draw.

## Files owned

- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/machine/effect.rs`,
  `src/shell/app.rs`, `src/shell/export.rs`
- `README.md`, `docs/features/Editing tools.md`, `docs/features/Contest cheat sheet.md`,
  `docs/features/PNG export.md`
- this note, and new `ADR-T207-<n>` notes

## Subtasks (one commit each)

- [ ] spec
- [ ] tests
- [ ] models
- [ ] behaviour
- [ ] quality
- [ ] docs

## Log

- 2026-12-09 — note written with the owner.
