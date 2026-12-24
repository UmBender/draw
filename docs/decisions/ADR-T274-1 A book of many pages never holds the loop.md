---
id: ADR-T274-1
title: A book of many pages never holds the loop
status: accepted
kind: decision
date: 2026-12-24
task: T274
builds_on: [ADR-T240-1, ADR-T252-1, ADR-T253-1]
amends: [ADR-T94-1, ADR-T240-1, ADR-T252-1, ADR-T253-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, storage, performance]
---

# ADR-T274-1 A book of many pages never holds the loop

## Context

A PDF of 329 pages became a drawing of 283 MB on the tablet (Helio G88, 4 GB).
Opening the drawings screen saved it on the loop thread for more than 5 s, and
Android closed the app. Measured there with an optimised build:

| Step | Time |
|---|---|
| Draw a page with `PdfRenderer` | 39 ms |
| Compress it with `Bitmap.compress` (PNG) | 527 ms |
| Open the drawing, which decodes every page to check it | 21 s |
| Build the text of a save | 1.3 s |
| Decode one page to show it | 78 ms |

The APK also had the Rust code without optimisation.

## Decision

1. **Java writes the PNG itself** (`PngWriter.java`): 8-bit grey when the page
   has no colour, else RGB, at the fastest level of `Deflater`, in strips
   deflated at the same time. This amends ADR-T253-1; the callback stays.
2. **An image of a file is checked, not decoded.** The size, the kind and the
   CRC of every chunk are read when a file or a PDF page is loaded. This amends
   point 1 of ADR-T252-1. An image with valid sums that does not decode shows its
   paper. An image picked by the person is still decoded once.
3. **A page with a source is opaque**: it was drawn on white paper, so its paper
   is known without its pixels.
4. **The store compares documents, not texts.** It keeps the `DocFile` on disk,
   which shares the images, in place of the hash of the text (point 7 of
   ADR-T252-1).
5. **The drawings screen waits 100 ms for the save.** A longer one goes on in its
   thread, and the list is read again when it ends.
6. **A slow save waits longer for the next one**: four times what the last one
   took, from 2 s to 30 s. A pause still writes at once.
7. **No snapshot autosave on Android.** Nothing there can open it, and it wrote
   the whole book a second time. This amends ADR-T94-1 for Android.
8. **The preview of a card** comes from the open editor for the open drawing. A
   file over 4 MB is read on a thread.
9. **`scripts/android.sh build` optimises** unless it gets `--debug`.

## Alternatives considered

- **A lower resolution** — smaller, but formulas get hard to read when zoomed.
- **JPEG or WebP pages** — the file format and the SVG hold PNG only.
- **Images outside the `.draw` file** — the real cure for rewriting a book after
  each stroke, but it changes the format. Worth its own task.
- **Every core decoding at load** — still 4 s or more, and all the memory.

## Consequences

- Every change still rewrites the whole file, only less often.
- Pages imported before stay as RGBA: larger and slower to show than new ones.
- A crash of the app on a large drawing can lose up to 30 s of work.

## Rollback plan

Revert the commits of T274. Files written meanwhile open in the version before:
the format did not change.
