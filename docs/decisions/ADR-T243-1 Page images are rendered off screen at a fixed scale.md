---
id: ADR-T243-1
title: Page images are rendered off screen at a fixed scale
status: accepted
kind: decision
date: 2026-12-23
task: T243
builds_on: [ADR-0014, ADR-T92-2, ADR-T115-1, ADR-T116-1, ADR-T228-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, export, rendering]
---

# ADR-T243-1 Page images are rendered off screen at a fixed scale

## Context

`Ctrl+E` reads the window's layer back ([[ADR-T92-2 Ctrl+E reads back the document layer]]),
so its PNG depends on the view. The selection image already renders a world box
off screen ([[ADR-T115-1 Selection image on the clipboard]]), but at the zoom of
the view, without the background and always opaque.

## Decision

1. `shell::page_image` renders a page, or the selection, into a target of its
   own and reads it back. It takes `&Editor`, so it cannot change the page, the
   view or the history. The camera of the editor is never read.
2. The scale is 2 pixels per canvas unit, with a margin of 32 canvas units. It
   goes down, keeping the proportions, until no side is over 8192 pixels and the
   image is not over 16 000 000 pixels.
3. `Camera` holds a zoom of at least 0.05. For a smaller scale the camera stays
   at its limit and the logical view of the target grows, so the GPU does the
   rest of the reduction and nothing is cropped.
4. A transparent image is one pass over a target cleared to transparent black.
   Both backends blend alpha as *one, one minus source alpha*, so the target
   holds premultiplied colour; the read-back divides by alpha, as PNG wants.
5. The image holds the background picture and the shapes. The dot grid, the
   selection marks and a text still being typed are not part of it, as in the
   SVG. An image of the selection holds only the selected shapes.
6. `Editor::page_document` gives read access to any page.

## Alternatives considered

- **Go to the page, draw, come back** — closes a text edit, cancels the gesture
  and moves the revision counters.
- **Two passes, over black and over white, to recover alpha** — twice the work
  for what the blend state already gives.
- **Tiles for larger images** — not needed inside the limit.

## Consequences

- Exporting another page with a background picture replaces the one cached
  background texture; the next frame uploads the visible one again.
- `Ctrl+E` and `Ctrl+Shift+C` do not change.
