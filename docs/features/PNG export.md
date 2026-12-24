---
title: PNG export
task: "[[T92 Export the view to PNG]]"
adrs: ["[[ADR-T92-1 The png crate as a direct dependency]]", "[[ADR-T92-2 Ctrl+E reads back the document layer]]", "[[ADR-T114-1 The ttf-parser crate as a direct dependency]]", "[[ADR-T114-2 SVG export is a pure writer over glyph outlines]]", "[[ADR-T243-1 Page images are rendered off screen at a fixed scale]]"]
tutorial: ""
shortcuts: ["Ctrl+E", "Ctrl+Shift+E"]
tags: [feature]
---

# PNG export

## What it does

`Ctrl+E` writes what the canvas shows to a new PNG file in the `draw` folder of your documents
folder (`XDG_DOCUMENTS_DIR`, else `~/Documents`; `Documents\draw` on Windows),
created when missing ([[ADR-T205-1 Saves and exports in the documents folder]]).
The toolbar, the selection and any preview are left out. Nothing is ever
overwritten, and the file's path goes to the diagnostics log.

`Ctrl+Shift+E` writes the whole drawing, not only the view, as an SVG: a
vector image that stays sharp at any size, with the canvas colour behind it.
Text and formulas are glyph outlines, so the file needs none of draw's fonts.

## How to use

| Action | Shortcut / gesture |
|--------|--------------------|
| Export the view to `~/Documents/draw/draw-<UTC date>-<time>.png` | `Ctrl+E` |
| Export the whole drawing to `~/Documents/draw/draw-<UTC date>-<time>.svg` | `Ctrl+Shift+E` |
| Copy the view to the clipboard instead of a file | `Ctrl+Shift+C` with nothing selected (ADR-T207-1) |

A second export in the same second gets `-1`, then `-2`. While a text block is
open or a gesture is in progress, both do nothing: finish first. Holding
the keys writes one file.

## How it works

`Ctrl+E` is `Command::ExportView`, which only records a request in the
`Editor`. The shell collects it each frame, re-renders the document layer in
full, reads the layer back and hands the pixels to `src/shell/export.rs`, which
crops the margin, puts the rows top-down, encodes the PNG and creates the file.
See [[ADR-T92-1 The png crate as a direct dependency]] and
[[ADR-T92-2 Ctrl+E reads back the document layer]].

`Ctrl+Shift+E` is `Command::ExportSvg`, another request on the `Editor`. The
shell builds the file's text with `core::svg::to_svg` and writes it on a
thread, to a temporary file first and then to the final name, so the name never
holds a partial file. The writer is pure; the glyph outlines come from the
embedded fonts through `shell::glyphs::FontOutlines` (ttf-parser). Text goes
through the same layout the renderer uses, so formulas match the screen. Each
glyph is one `<path>` in `<defs>`, reused with `<use>`. See
[[ADR-T114-1 The ttf-parser crate as a direct dependency]] and
[[ADR-T114-2 SVG export is a pure writer over glyph outlines]].

`shell::page_image::render` makes an image of any page, or of the selection,
whatever the zoom and the position of the view ([[T243 Whole-page image]]). No
key or button calls it yet: [[T244 Export menu]] is its first caller. It draws
off screen the box of the shapes and the background, plus 32 canvas units on
each side, at 2 pixels per unit, scaled down to stay inside 8192 px a side and
16 000 000 pixels. The canvas colour or a transparent background lies behind.
The current page, view and undo history do not change, and an empty page is
refused. See [[ADR-T243-1 Page images are rendered off screen at a fixed scale]].

Goldens are in `tests/svg/`; rewrite them on purpose with
`cargo test --test svg -- --ignored regenerate`.

## Limits

- The `Ctrl+E` PNG has only the view; the SVG has every shape.
- The `Ctrl+E` PNG has the window's size in physical pixels, so a HiDPI window gives
  a larger image.
- The dot grid is in the `Ctrl+E` PNG while grid snap is on; the SVG and the
  whole-page image have none.
- A whole-page image of the selection leaves the background picture out.
- A stroke drawn with pen pressure is exported as one round-capped segment per
  pair of points, each at the mean width of its ends: the closest SVG form.
- Labels and axis indices are exported at the size they have at zoom 1, whether
  or not they are big enough to show on screen.
- No selectable text in the SVG, no choice of file name, no PDF.
- Without `HOME`, or on a read-only disk, nothing is written and the reason
  goes to the diagnostics log.
- Under Flatpak the folder must be granted: the manifest grants the home
  (`--filesystem=home`); without it the files land in the sandbox and vanish.
