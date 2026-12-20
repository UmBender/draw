---
title: Background image layer
step: 228
requires: ["[[06 Undo and redo with a transaction log]]", "[[24 Layered redraws and measuring a frame]]"]
feature: "[[Background image layer]]"
code: ["crates/draw-core/src/core/background.rs", "crates/draw-core/src/core/document.rs", "crates/draw-core/src/core/editor.rs", "crates/draw-core/src/core/snapshot.rs", "crates/draw-core/src/core/svg.rs", "crates/draw-gfx/src/background.rs", "src/shell/render_ctx.rs", "src/shell/file.rs", "src/shell/options.rs"]
tags: [tutorial]
---

# Background image layer

> **Learning path step 228.** Requires: step 6 (undo with transactions),
> step 24 (layered redraws), plus the `.draw` file format (`ADR-T108-1`) and
> `Gpu` trait (`ADR-T140-1`) · Next: —

## Why this matters here

When you annotate a maths worksheet or problem statement, the page image is not
just another rectangle on the canvas. If it were a `Shape`, every tool —
selection, marquee, move, resize, eraser, bucket fill, `Clear`, clipboard,
restacking — would need a special case to avoid picking it up or pushing a
stroke behind it. And if every pan or stroke frame re-decoded the PNG or
re-uploaded pixels to the GPU, the redraw budgets would break immediately.

Modelling the background as a dedicated per-page layer solves all three
problems at once: tool isolation is structural, `.draw` files stay
self-contained text without breaking version 1, and GPU texture caching stays
zero-upload during steady-state drawing.

## The concept

A background image flows through four boundaries, doing the expensive work only
when it actually changes:

```text
  PNG file on disk (or base64 in .draw)
        │  decode once (validate size, expand to RGBA8)
        ▼
  BackgroundImage { png: Arc<[u8]>, rgba: Arc<[u8]>, origin, scale, locked }
        │                                       │
        ├─► .draw / SVG export                  └─► BackgroundLayer<G>
        │   (reads png verbatim → base64)           (caches G::Texture by Arc::ptr_eq)
        ▼                                           ▼
  Self-contained UTF-8 text                     One textured quad drawn
  (draw-file 1 / <image href="data:...">)       before underlay & shapes
```

Three design ideas keep the boundaries simple:

1. **Dual `Arc<[u8]>` buffers.** Storing both the validated PNG bytes and the
   decoded RGBA8 pixels behind `Arc<[u8]>` makes cloning `Document` (for
   autosave, undo transactions, or page switching) O(1). Saving a `.draw` file
   or exporting SVG never re-encodes PNG; rendering never decodes PNG.
2. **Identity-keyed GPU cache.** Instead of hashing megabytes of pixel data
   every frame, `BackgroundLayer<G>` stores a clone of the uploaded image's
   `rgba: Arc<[u8]>` alongside its `G::Texture`. Checking whether the current
   page needs an upload is one pointer comparison (`Arc::ptr_eq`).
3. **Backward-compatible trailing record.** Keeping `draw-file 1` and writing
   `background <origin.x> <origin.y> <scale> <locked> <base64-png>` only when
   present means every existing v1 file without a background parses and
   round-trips to the exact same bytes.

## How draw implements it

Design choices are recorded in
[[ADR-T228-1 Background image layer and draw file format]].

### 1. Validated model and pure-Rust base64 (`crates/draw-core/src/core/background.rs`)

- `BackgroundImage::from_png` (and `from_png_with_locked`) checks that `origin`
  is finite and `scale` is finite and strictly positive, parses PNG headers
  with the existing `png` crate, rejects zero-size images or images exceeding
  `MAX_BACKGROUND_SIDE` (`8192`) or `MAX_BACKGROUND_PIXELS` (`16_777_216`), and
  expands any colour type (`Rgba`, `Rgb`, `Grayscale`, `GrayscaleAlpha`,
  `Indexed`, 1–16 bit) via `expand_to_rgba` into top-down 8-bit RGBA.
- `BackgroundImage::bounds` maps `(origin, origin + (width * scale, height * scale))`
  into a world-space `Aabb`.
- `encode_base64` and `decode_base64` implement strict RFC 4648 base64
  without adding any crate dependency (`ADR-0014`), rejecting bad lengths,
  non-alphabet characters, whitespace, or invalid padding with
  `BackgroundError::InvalidBase64`.

### 2. Document layer, undo and framing (`document.rs`, `editor.rs`, `minimap.rs`)

- `Document` stores `background: Option<BackgroundImage>` next to its shapes.
- `Edit::SetBackground { before, after }` and `tx_set_background` apply and
  invert through `Document::apply` and `History`, accounting for memory in
  `Transaction::heap_bytes`.
- `Editor::set_background` commits a transaction and bumps both
  `document_revision` and `document_base_revision` (because changing the
  background requires redrawing the whole layer, never an append-only update).
  `Editor::load_background` sets a page's initial background without creating
  an undo entry.
- `Editor::handle` tools and `Command::Clear` only touch `Document` shapes, so
  the background stays locked underneath. `Command::FitView` and
  `minimap::content_bounds` union `bg.bounds()` so a page with only a
  background still frames cleanly.

### 3. `.draw` files and SVG export (`snapshot.rs`, `svg.rs`)

- In `crates/draw-core/src/core/snapshot.rs`, `[document]` writes the optional
  `background` record after `locked`, and `DocFile` treats a page with a
  background (even with zero shapes) as non-empty. Editor snapshots also
  serialize `set-background` edits so undo history round-trips.
- In `crates/draw-core/src/core/svg.rs`, `to_svg_with_background` (and
  `document_to_svg`) unions the image bounds into the `viewBox` and emits an
  `<image x="…" y="…" width="…" height="…" href="data:image/png;base64,…" preserveAspectRatio="none"/>`
  immediately after the canvas `<rect>` and before all shapes. `to_svg` stays
  unchanged.

### 4. Zero-upload GPU layer and shell wiring (`draw-gfx/src/background.rs`, `src/shell/`)

- `BackgroundLayer::sync` checks `Arc::ptr_eq(&entry.rgba, &rgba)`. On a miss
  it calls `gpu.create_texture` with `Filter::Linear`, increments `uploads`,
  and drops any previous texture; on `None` it drops the cached texture.
- `quad`, `screen_quad`, and `world_quad` produce a two-triangle quad with
  top-down UVs (`v = 0` top, `v = 1` bottom), matching uploaded texture
  orientation on both OpenGL ES 3.0 and Direct3D 11.
- `RenderCtx::draw_background` (screen space, for `Layers` mode) and
  `RenderCtx::draw_background_world` (world space, for `Retained` mode) submit
  the quad before the underlay and shapes. On device loss, `RenderCtx` is
  rebuilt and `BackgroundLayer` re-uploads cleanly on the next frame.
- `src/shell/options.rs`, `src/shell/file.rs`, and `src/shell/app.rs` parse
  `draw <image.png>` and `--background <image.png>`, refuse combining both,
  keep `save_path` as `None` when opening a positional PNG so `Ctrl+S` never
  overwrites the image, and feed `document_to_svg` on `Ctrl+Shift+E`.

## Try it

1. Open `crates/draw-gfx/src/background.rs` and read
   `background_layer_uploads_once_and_reuses_texture_across_frames`. Replace the
   `Arc::ptr_eq` check in `BackgroundLayer::sync` with `false` temporarily and
   run `cargo test -p draw-gfx background` to see the upload-count assertion
   catch redundant GPU uploads immediately.
2. Inspect `tests/background.rs` (`draw_file_with_background_round_trips_canonically`)
   to see how a multi-page `.draw` file encodes and reloads a background
   alongside normal shapes without altering pages that have no background.
3. Run `draw tests/e2e/...` or any local PNG with `draw --frame-times my.png`,
   pan and draw a few strokes, then export with `Ctrl+Shift+E` and open the
   resulting `.svg` in a browser to see the `<image>` element sitting behind
   the vector paths.

## Further reading

- [[ADR-T228-1 Background image layer and draw file format]] — full decision
  record and alternatives considered.
- [[ADR-T108-1 The draw file format and its promise]] — compatibility rules for
  `.draw` files.
- [[ADR-T24-5 Redraw budgets]] — why steady-state frames must avoid decoding
  and GPU uploads.
- RFC 4648 — *The Base16, Base32, and Base64 Data Encodings*.
