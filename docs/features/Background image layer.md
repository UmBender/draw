---
title: Background image layer
task: "[[T228 Background image layer]]"
adrs: ["[[ADR-T228-1 Background image layer and draw file format]]"]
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
  8-bit RGBA, bounds image size to `8192` px per side and `16_777_216` pixels
  total, and stores both the original validated PNG bytes and decoded RGBA8
  pixels in `Arc<[u8]>`. Pure-Rust RFC 4648 base64 helpers (`encode_base64`,
  `decode_base64`) keep the dependency list unchanged
  ([[ADR-0014 Minimal dependencies and no unsafe]]).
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
  A background does not change the version of the file: it is the same record
  in `draw-file 1` and `draw-file 2`
  ([[ADR-T108-1 The draw file format and its promise]],
  [[ADR-T249-1 Any number of pages and the smallest version that holds them]]).
  Inside `[document]`, a
  page with a background writes one optional trailing line
  `background <origin.x> <origin.y> <scale> <locked> <base64-png>`. Pages
  without a background omit the record, so existing `.draw` files load and
  round-trip byte-for-byte unchanged. Editor snapshots also round-trip document
  backgrounds and `Edit::SetBackground` history entries.
- **GPU rendering (`crates/draw-gfx/src/background.rs`,
  `src/shell/render_ctx.rs`, `src/shell/app.rs`):** `BackgroundLayer<G>`
  uploads the RGBA8 texture once via `Gpu::create_texture` (`Filter::Linear`)
  and caches it by `Arc::ptr_eq`, so pan, zoom, stroke and overlay frames do no
  GPU uploads ([[ADR-T24-5 Redraw budgets]]). Replacing or clearing the
  background drops the previous texture; device loss drops `RenderCtx` and
  re-uploads on the next frame ([[ADR-T189-2 Device loss in the Gpu trait]]).
  Both `Layers` and `Retained` renderers draw the background before the
  underlay and shapes.
- **CLI & export (`src/shell/options.rs`, `src/shell/file.rs`,
  `crates/draw-core/src/core/svg.rs`):** `options::parse` validates
  `--background` and positional paths; `file::open_background` reads and
  decodes PNGs with path-named errors. `Ctrl+E` PNG export reads back the
  document layer (already containing the background); `Ctrl+Shift+E` calls
  `to_svg_with_background`, expanding the `viewBox` and embedding an
  `<image href="data:image/png;base64,…"/>` element immediately after the
  canvas `<rect>` and before all shapes.

See [[ADR-T228-1 Background image layer and draw file format]].

## Limits

- PNG only — PDF pages are handled separately (T233).
- At most one background image per page, up to `8192` px per side and
  `16_777_216` total pixels.
- No interactive UI yet to move, scale, unlock or swap the background after
  startup; backgrounds start locked at origin `(0, 0)` with scale `1.0`.
- Embedding the PNG as base64 in `.draw` files increases file size by roughly
  4/3 of the PNG byte size.
- Direct3D 11 compilation and runtime rendering follow the existing `Gpu`
  texture path and require Windows / CI verification.
