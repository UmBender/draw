---
id: ADR-T252-1
title: Page images are decoded near the current page
status: accepted
kind: decision
date: 2026-12-23
task: T252
builds_on: [ADR-0003, ADR-T131-1, ADR-T249-1]
amends: [ADR-T228-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, pages, memory, format]
---

# ADR-T252-1 Page images are decoded near the current page

## Context

[[ADR-T228-1 Background image layer and draw file format]] keeps the PNG and
the RGBA pixels of every page. Forty A4 pages at 200 dpi need about 600 MB.
The ink is also made for a dark canvas and is hard to read on a white page.

## Decision

1. **The model holds no pixels.** `BackgroundImage` keeps the PNG bytes. At
   load the image is decoded once to check it, and the pixels are dropped.
2. **Textures of three pages.** The current page and one neighbour on each
   side. Pixels are dropped once uploaded. The Pages panel may borrow a fourth
   for one preview; no decode starts while it is held.
3. **One worker thread in the shell**, one image at a time, only with the
   tablet interface. Until the image is there the page shows its paper: white,
   or dark for dark paper; nothing when the image has transparent pixels.
4. **The desktop interface decodes on the calling thread** when the page is
   first drawn, and keeps that one texture, so every frame has its image as
   before. Exports also decode on the calling thread.
5. **Dark paper** is a flag. The decoded pixels go through `invert(0.9)` and
   `hue-rotate(180deg)`, as in the prototype. SVG uses the same PNG with a
   `<filter>` of the same two steps, which more viewers know than CSS filters.
6. **File version 2 and snapshot version 4** may have, after `background`:

   ```text
   background-dark
   background-source <page> <name>
   ```

   In an edit, `set-background-with` has the two images, each followed by its
   flag and source. All are refused in older versions. Without a flag or a
   source nothing changes in what is written, nor in the version.
7. **The text of a save is built on the save thread.** The store remembers the
   length and hash of the text on disk instead of the text.

## Alternatives considered

- **Pixels kept beside the textures** — twice the memory, only to save a
  decode after the graphics device is lost.
- **Worker on the desktop too** — the first frames would show paper, which
  changes the desktop and its end-to-end images.
- **Dark paper in the shader** — a new pipeline in two graphics backends.

## Consequences

- Loading still decodes every image once, so it takes as long as before.
- Turning many pages quickly shows paper until the worker catches up.
- On the desktop, turning to a page with a large image costs one decode.

## Rollback plan

Revert the T252 commits before version 2 is released. After that, the two
records must stay readable.
