---
id: T243
title: Whole-page image
status: todo
wave: 113
branch: task/T243-whole-page-image
depends_on: [T242]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T243 Whole-page image

## Goal

draw can make a PNG of a whole page, or of the selection, whatever the zoom and the position of the view, as SVG export already does.

Idea `X1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Copying the selection as an image (`Effect::CopyImage`) already renders a world box off screen: start from it.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Bounds.** The image covers the shapes and the background of the page plus a margin; an empty page gives a clear refusal.
  *Test:* `shell::page_image::tests::page_box_covers_shapes_and_background`
- **AC-2** — **Independent of the view.** Two views of the same page give the same image.
  *Test:* `shell::page_image::tests::image_ignores_the_camera`
- **AC-3** — **Size limit.** Two pixels per canvas unit, scaled down to stay inside 8192 px a side and 16 Mpx.
  *Test:* `shell::page_image::tests::large_page_is_scaled_to_the_limit`
- **AC-4** — **Background.** Canvas colour or transparent.
  *Test:* `shell::page_image::tests::transparent_background_keeps_alpha`
- **AC-5** — **Any page.** Another page can be exported without showing it; the current page, view and undo history do not change.
  *Test:* `shell::page_image::tests::other_page_leaves_the_editor_unchanged`

## Out of scope

- The menu. The desktop `Ctrl+E` keeps exporting what is on screen.

## Files owned

- `src/shell/page_image.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/export.rs`
- `src/shell/render.rs`, `src/shell/render_ctx.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/PNG export.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T243): …`
- [ ] tests — `test(T243): …`
- [ ] models — `feat(T243): …`
- [ ] behaviour — `feat(T243): …`
- [ ] quality — `chore(T243): …`
- [ ] docs — `docs(T243): …`

## Learning path

Settled in the spec step.

## Log
