---
id: ADR-T256-1
title: Images are drawn between the chunks
status: accepted
kind: decision        # decision | rollback
date: 2026-12-23
task: T256
builds_on: [ADR-T255-1, ADR-T252-1, ADR-T173-1, ADR-T180-1, ADR-T228-1]
amends: [ADR-T252-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, shell, gfx, images]
---

# ADR-T256-1 Images are drawn between the chunks

## Context

An image is a shape with a place in the order of the page
([[ADR-T255-1 Images are shapes that share their data]]). The retained renderer
draws up to `CHUNK_LEN` shapes as one buffer without a texture, so an image in
the middle of a chunk has no place to go. The texture cache was made for one
background per page: on the desktop, drawing the background drops every other
texture, which would upload the images of the page again in every frame.

## Decision

1. **An image is a chunk of its own.** `chunks::groups` cuts the shapes into
   runs of at most `CHUNK_LEN`, and an image is always alone in its run. Its
   mesh is empty; the retained scene keeps its quad and draws it at its slot.
   A page without images has the same chunks as before.
2. **One cache for backgrounds and images.** Both are a `Picture`: the shared
   data and the dark paper flag. The key is still the buffer and the flag, so
   clones, a background and an image of the same data share one texture. Equal
   bytes loaded apart are two textures until the drawing is opened again.
3. **The scene keeps no texture.** It is looked up at every draw. An image that
   arrives, or a new graphics device, needs no rebuild of the chunks.
4. **Who decodes.** With the tablet interface, `PageImages` decodes the pictures
   of the pages nearby, one at a time: of each page the background first, then
   the images from the bottom. Until then an opaque image is its paper, and one
   with holes is not drawn. On the desktop the image is decoded when it is first
   drawn, and `RenderCtx::keep_images` names the pictures of the page shown,
   which drawing the background no longer drops.
5. **Exports never show the paper.** `draw_shapes_now` decodes what is missing
   into a cache that lives as long as the call.
6. **SVG** stores each different image once, in `<defs>`, and shows it with
   `<use>` inside a nested `<svg>` whose `viewBox` is the crop in pixels.
7. **The minimap** shows an image as a faint box, without its pixels.

## Alternatives considered

- **Draw images after their chunk, as text is** — wrong order: ink over a photo
  is the main use, and it would be hidden.
- **Two caches** — the same data as background and image would be uploaded twice.
- **An atlas of images** — a photo is as large as an atlas page.
- **`clipPath` in the SVG** — needs one more id per image; a nested `<svg>`
  clips by itself.

## Consequences

- Many images on a page make many small chunks, each a draw call.
- There is no limit on the texture memory of one page: ten large photos on a
  page are ten textures. The insert flow (T258) is the place to limit a photo.
- An export holds the textures of all images of its page at the same time.

## Rollback plan

Revert the T256 commits. The model and the file are not affected.
