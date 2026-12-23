---
id: T257
title: Resize and crop images
status: todo
wave: 127
branch: task/T257-resize-and-crop-images
depends_on: [T256]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T257 Resize and crop images

## Goal

With an image selected you resize it by the corners, crop it with a handle on each side, lock it, and switch dark paper.

Idea `I1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Look: flow *Write on a photo* of the prototype.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Handles.** Four corner handles with 48 dp of touch area; dragging one resizes with the opposite corner fixed. One drag is one undo.
  *Test:* `shell::image_edit::tests::corner_drag_keeps_the_opposite_corner`
- **AC-2** — **Crop.** *Crop* shows the whole image dimmed and four side handles; *Done* applies, *Whole image* resets, *Cancel* and Back leave it as it was.
  *Test:* `shell::image_edit::tests::crop_applies_on_done_only`
- **AC-3** — **Crop keeps the scale.** What stays visible does not move or change size, and can be recovered by cropping again.
  *Test:* `shell::image_edit::tests::crop_can_be_reopened`
- **AC-4** — **Selection bar.** For an image it offers *Crop*, *Lock*, *Dark paper*, duplicate and delete instead of colour and width.
  *Test:* `shell::tablet_ui::tests::image_selection_bar_has_its_own_actions`
- **AC-5** — **Unlock.** Tapping a locked image with the select tool says it is locked, with *Unlock*; drawing over it just draws.
  *Test:* `shell::app::tests::locked_image_offers_unlock`

## Out of scope

- Rotating. The desktop, except through `--tablet-ui`.

## Files owned

- `src/shell/image_edit.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/ui_shapes.rs` (icons)
- `src/shell/back.rs`
- `crates/draw-core/src/machine/`
- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/core/command.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T257): …`
- [ ] tests — `test(T257): …`
- [ ] models — `feat(T257): …`
- [ ] behaviour — `feat(T257): …`
- [ ] quality — `chore(T257): …`
- [ ] docs — `docs(T257): …`

## Learning path

Settled in the spec step.

## Log
