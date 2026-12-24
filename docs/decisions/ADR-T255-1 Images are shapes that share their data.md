---
id: ADR-T255-1
title: Images are shapes that share their data
status: accepted
kind: decision        # decision | rollback
date: 2026-12-23
task: T255
builds_on: [ADR-T108-1, ADR-T228-1, ADR-T249-1, ADR-T252-1, ADR-T107-1, ADR-T91-1]
amends: [ADR-T228-1, ADR-T249-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, core, format, images]
---

# ADR-T255-1 Images are shapes that share their data

## Context

A page has at most one image, a layer behind every shape
([[ADR-T228-1 Background image layer and draw file format]]). A photo of one
question beside the working, or three on a page, needs images that are
selected, moved, resized, locked and undone like any shape
([[Tablet flows proposal]], idea `I1`). ADR-T228-1 refused a `Shape::Image`
because a *background* would have been a special case in every tool. That still
holds: pages of a PDF stay backgrounds, and this shape is an ordinary one.

An image is megabytes where another shape is bytes. Copies, undo entries and
files must not repeat it: the undo budget is 64 MiB, and a drag commits both
the shape before and the shape after.

## Decision

1. **`Shape::Image`** has two corners (`a` the top-left, `b` the bottom-right),
   the `ImageData`, a `Crop`, the dark paper flag and an optional source.
   `ImageData` is the checked PNG behind an `Arc`, with its size in pixels and
   no decoded pixels ([[ADR-T252-1 Page images are decoded near the current page]]).
   `BackgroundImage` holds the same `ImageData`.
2. **The crop is fractions** of the image, 0 to 1 on each axis. The bytes never
   change, so a crop can be taken back. The box is that of the cropped part.
3. **Tools.** The whole box is hit. An image has no style, fill, number or
   text; the bucket and the text tool act on what is below it. The eraser and
   the right drag skip images. *Delete* and *Clear all* treat them as any other
   shape, and a lock protects them from both.
4. **Resize is always in proportion.** An image scales by the smaller of the
   two factors, and a selection with an image resizes as with `Shift` held. No
   side becomes smaller than `MIN_SCALED_SIZE`.
5. **Undo counts image bytes when an edit adds or removes them.** A `Replace`
   whose two shapes share the data counts none of its bytes: the document, or
   the edit that removed the image, counts them already. Otherwise a few moves
   of one photo would push everything else out of the undo history.
6. **File version 2 and snapshot version 4** store each different image once,
   compared by its bytes, in the order of first use:

   ```text
   image-data <base64-png>
   ```

   In a file the records follow `count`, before the first `[page]`; in a
   snapshot they follow the header, before `[editor]`. A shape names its image
   by position, from 0:

   ```text
   image <index> <a> <b> <crop min> <crop max> <dark> <source page and name, or ->
   ```

   Without an image nothing changes in what is written, nor in the version.
   Both records are refused in older versions. An index with no record, a bad
   crop, a box without area, or an image over the limits of a background is
   refused with its line.
7. **A background becomes an image by a method**,
   `Editor::background_to_image`, in one undo step: the background is removed,
   an image with the same data, box, flag and source goes to the back, and it
   is locked. It never happens by itself.

## Alternatives considered

- **PNG inline in every shape record** — simpler, but one image used on ten
  pages, or ten undo entries of a move, would repeat megabytes.
- **Move the backgrounds into the same table** — would change every file with a
  background, and those of version 1 must stay readable by released builds.
- **Ids or hashes instead of positions** — positions need no hash code, and the
  table is rebuilt at every save anyway.
- **Count shared bytes in every edit** — safe but wrong: 13 moves of a 5 MB
  photo would empty the history.
- **A new `Command` for point 7** — it would appear in the command palette and
  the help of the desktop, which must stay as they are.
- **Free resize with a key** — a stretched photo is never wanted here.

## Consequences

- Two copies of an image inserted apart are two buffers in memory until the
  drawing is saved and opened again; then they share one.
- A duplicate counts its bytes in the undo budget although it shares them.
- A background that equals an image is still stored apart.
- Until T256 an image is in the model but is not drawn or exported.

## Rollback plan

Revert the T255 commits before version 2 is released. After a release, builds
must keep reading `image-data` and `image`.
