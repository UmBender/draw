---
title: Background image layer
task: "[[T228 Background image layer]]"
adrs: ["[[ADR-T228-1 Background image layer and draw file format]]", "[[ADR-T252-1 Page images are decoded near the current page]]"]
tutorial: "[[Background image layer]]"
shortcuts: []
tags: [feature]
---

# Background image layer

## What it does

Each page in a drawing can hold one locked PNG image drawn underneath every
stroke, shape and text block — for example a worksheet, problem statement or
scan to write on. The background cannot be selected, moved, resized, filled or
erased, and `Clear` leaves it in place while removing shapes on top. It is
saved inside the `.draw` file and included in PNG and SVG exports.

A drawing may have dozens of such pages: only the images near the page shown
are kept uncompressed, so 40 A4 pages at 200 dpi stay under 80 MB of pixels.
With the tablet interface, a page whose image is not ready yet shows its paper
colour for a moment and then the image.

An image can be shown as **dark paper**: lightness is inverted and hue is kept,
so that light ink is readable on a white scan. The stored PNG does not change,
and switching can be undone. There is no control for it in the interface yet
([[T254 Solve a list in PDF]]).

## How to use

| Action | Command / shortcut |
|--------|--------------------|
| Start a new unsaved drawing over a PNG | `draw worksheet.png` |
| Open a new or existing `.draw` file with a PNG background on the active page | `draw --background worksheet.png [notes.draw]` |
| Same, using the `=` form | `draw --background=worksheet.png [notes.draw]` |
| Frame the page (including the background) | `0` (`FitView`) |
| Save the `.draw` file with the embedded background | `Ctrl+S` |
| Export the current view (with background) to PNG | `Ctrl+E` |
| Export the whole page (with background) to SVG | `Ctrl+Shift+E` |

Opening a PNG positionally (`draw worksheet.png`) leaves the save path unset so
`Ctrl+S` saves a new `.draw` file instead of overwriting the PNG. Passing both
a positional `.png` and `--background` is refused.

## How it works

- **Core model (`crates/draw-core/src/core/background.rs`):** `BackgroundImage`
  decodes PNG bytes once at load time (using the existing `png` 0.17 crate) to
  check them, bounds image size to `8192` px per side and `16_777_216` pixels
  total, and keeps only the original PNG bytes in an `Arc<[u8]>`: a damaged
  image is refused at load, and the pixels are dropped. `decode` gives them
  again, as 8-bit RGBA. `key` names an image in memory: the `Arc` of its PNG,
  compared by pointer, and the dark paper flag. Pure-Rust RFC 4648 base64
  helpers (`encode_base64`, `decode_base64`) keep the dependency list unchanged
  ([[ADR-0014 Minimal dependencies and no unsafe]]).
- **Dark paper (`background.rs`, `editor.rs`, `svg.rs`):** a flag of the image,
  set with `Editor::set_dark_paper`, which is one undo step. `decode` passes
  each pixel through `dark_pixel`, the same as `invert(0.9)` and
  `hue-rotate(180deg)` in CSS. SVG embeds the same PNG and adds one `<filter>`
  with the same two steps.
- **Document & undo (`crates/draw-core/src/core/document.rs`, `editor.rs`,
  `minimap.rs`):** `Document` holds `background: Option<BackgroundImage>`.
  `Edit::SetBackground` and `tx_set_background` apply and invert through
  `History` with heap-byte accounting; `Editor::set_background` commits
  undoably and bumps `document_base_revision`, while `Editor::load_background`
  sets the initial page background without an undo entry. Because the
  background is a separate layer rather than a `Shape`, selection, hit-testing,
  move/resize, fill, eraser and `Command::Clear` ignore it automatically, while
  `Command::FitView` and `minimap::content_bounds` include its world bounds.
- **`.draw` file format & snapshots (`crates/draw-core/src/core/snapshot.rs`):**
  A plain background does not change the version of the file: it is the same record
  in `draw-file 1` and `draw-file 2`
  ([[ADR-T108-1 The draw file format and its promise]],
  [[ADR-T249-1 Any number of pages and the smallest version that holds them]]).
  Inside `[document]`, a
  page with a background writes one optional trailing line
  `background <origin.x> <origin.y> <scale> <locked> <base64-png>`. Pages
  without a background omit the record, so existing `.draw` files load and
  round-trip byte-for-byte unchanged. Editor snapshots also round-trip document
  backgrounds and `Edit::SetBackground` history entries.
- **Dark paper and source in the file:** two optional records may follow
  `background`: `background-dark`, and `background-source <page> <name>`, the
  file the image came from and its page there, from 1. A drawing with either
  is written as `draw-file 2`, and its snapshot as version 4, where an edit
  between two such images is `set-background-with`. Older versions refuse
  these records.
- **GPU rendering (`crates/draw-gfx/src/background.rs`,
  `src/shell/render_ctx.rs`, `src/shell/app.rs`):** `BackgroundLayer<G>`
  uploads each RGBA8 texture once via `Gpu::create_texture` (`Filter::Linear`)
  and caches it by the key of the image, so pan, zoom, stroke and overlay
  frames do no decode and no GPU upload ([[ADR-T24-5 Redraw budgets]]). Device
  loss drops `RenderCtx`, and the textures are made again
  ([[ADR-T189-2 Device loss in the Gpu trait]]). Both `Layers` and `Retained`
  renderers draw the background before the underlay and shapes.
- **Desktop:** the image is decoded on the calling thread when its page is
  first drawn, and only that texture is kept, so no frame lacks its image.
- **Tablet interface (`src/shell/page_images.rs`):** `PageImages` owns one
  worker thread that decodes one image at a time: the current page, the next,
  the previous, and then a page whose preview the Pages panel wants. Each loop
  turn, `step` uploads what the worker finished, drops the textures of other
  pages and starts the next decode; it never waits. Until its image is there, a
  page is drawn as its paper: white, or dark for dark paper, and nothing when
  the image has transparent pixels. The preview of a page waits for its image.
- **Saving (`src/shell/drawing_store.rs`):** the save thread builds the text of
  the file from a cheap copy of the drawing, because the base64 of 40 images is
  too slow for a frame. The store remembers the length and hash of the text on
  disk to know whether something changed.
- **CLI & export (`src/shell/options.rs`, `src/shell/file.rs`,
  `crates/draw-core/src/core/svg.rs`):** `options::parse` validates
  `--background` and positional paths; `file::open_background` reads and
  decodes PNGs with path-named errors. `Ctrl+E` PNG export reads back the
  document layer (already containing the background); `Ctrl+Shift+E` calls
  `to_svg_with_background`, expanding the `viewBox` and embedding an
  `<image href="data:image/png;base64,…"/>` element immediately after the
  canvas `<rect>` and before all shapes. An image of a whole page
  (`src/shell/page_image.rs`) decodes the background when it is not ready, so
  an export never shows bare paper.

See [[ADR-T228-1 Background image layer and draw file format]] and
[[ADR-T252-1 Page images are decoded near the current page]], which amends it.
The tutorial tells how T228 was built, when the pixels were still kept in
memory.

## Limits

- PNG only — PDF pages are handled separately (T233).
- At most one background image per page, up to `8192` px per side and
  `16_777_216` total pixels.
- No interactive UI yet to move, scale, unlock or swap the background after
  startup; backgrounds start locked at origin `(0, 0)` with scale `1.0`.
- Turning many pages quickly on the tablet shows paper until the worker catches
  up; on the desktop, turning to a page with a large image costs one decode.
- Opening a drawing still decodes every image once, to check it, and so do the
  previews of the Drawings screen.
- When the graphics side refuses the image of a page in view in the Pages
  panel, the pages after it that are not near the current one get no preview.
- Embedding the PNG as base64 in `.draw` files increases file size by roughly
  4/3 of the PNG byte size.
- Direct3D 11 compilation and runtime rendering follow the existing `Gpu`
  texture path and require Windows / CI verification.
