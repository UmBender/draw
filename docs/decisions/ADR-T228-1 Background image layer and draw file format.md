---
id: ADR-T228-1
title: Background image layer and draw file format
status: accepted
kind: decision
date: 2026-12-20
task: T228
builds_on: ["[[ADR-0003 Headless core and thin shell]]", "[[ADR-0005 Undo via transaction log]]", "[[ADR-0014 Minimal dependencies and no unsafe]]", "[[ADR-T24-5 Redraw budgets]]", "[[ADR-T108-1 The draw file format and its promise]]", "[[ADR-T140-1 The Gpu and Platform traits]]", "[[ADR-T189-2 Device loss in the Gpu trait]]"]
amends: ["[[ADR-T108-1 The draw file format and its promise]]"]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, core, format, gpu]
---

# ADR-T228-1 Background image layer and draw file format

## Context

A page can carry a locked image behind every stroke — a worksheet, problem statement or scan to write on ([[T228 Background image layer]]). The format promise ([[ADR-T108-1 The draw file format and its promise]]) requires every old `.draw` file (including `tests/files/v1.draw`) to keep loading unchanged and round-tripping to the same bytes, while keeping `.draw` self-contained text with no new crate dependencies ([[ADR-0014 Minimal dependencies and no unsafe]]). On the GPU side, drawing the background must fit both OpenGL ES 3.0 and Direct3D 11 through the existing `Gpu` trait without re-decoding or re-uploading on pan, zoom or stroke frames ([[ADR-T24-5 Redraw budgets]]).

## Decision

- **Per-page layer on `Document`**: `Document` holds `background: Option<BackgroundImage>` (in `crates/draw-core/src/core/background.rs`). `BackgroundImage` owns validated PNG bytes (`Arc<[u8]>`), decoded RGBA8 pixels (`Arc<[u8]>`), pixel dimensions (`width`, `height`), world `origin: Vec2` (default `(0, 0)`), `scale: f32` (world units per image pixel, finite and strictly positive, default `1.0`), and `locked: bool` (default `true`).
  - PNG decoding runs once at load/parse time using the existing `png` 0.17 dependency; every PNG colour type (RGBA, RGB, Grayscale, GrayscaleAlpha, Indexed, 1–16 bit) expands to 8-bit RGBA. Dimensions are bounded to `MAX_BACKGROUND_SIDE = 8192` per axis and `MAX_BACKGROUND_PIXELS = 16_777_216` total texels to prevent allocation bombs on malformed files.
  - Holding both PNG and RGBA in `Arc<[u8]>` makes `Document` clones (file save, autosave, page switches, undo transactions) O(1), preserves exact PNG bytes for canonical round-trips and SVG export, and avoids any decoding during rendering.
  - Because the background is a separate layer and not a `Shape`, selection, hit-testing, move/resize, fill, eraser and `Command::Clear` ignore it automatically. `Command::FitView` and `minimap::content_bounds` union `bg.bounds()` so the user can always frame the page.
- **Transactional undo**: `Edit::SetBackground { before, after }` and `tx_set_background` mutate `Document::background` through `Document::apply` and `History`, with `Transaction::heap_bytes` accounting. `Editor::set_background` commits undoably and advances both `document_revision` and `document_base_revision` (forcing a full layer redraw rather than append-only). `Editor::load_background` sets an initial background on a new page without adding an undo entry (matching `Editor::apply_file`).
- **Optional `background` record in `draw-file 1`**: `.draw` stays at version `1` (`tests/files/v1.draw` and `tests/files.rs` remain unchanged). Inside `[document]`, after any `locked` record, a page with a background writes one canonical line:
  ```text
  background <origin.x> <origin.y> <scale> <locked> <base64-png>
  ```
  where `<locked>` is `0` or `1` and `<base64-png>` is standard RFC 4648 base64 (`A-Za-z0-9+/=`, no whitespace, encoded/decoded by pure-Rust helpers in `draw-core`). Pages without a background omit the record; pages with a background and no shapes are non-empty and are written. Invalid base64, invalid PNG data, oversized images, or non-finite/non-positive geometry fail parsing with a line-numbered `SnapshotError`. Editor snapshots reuse the same `[document]` record and add `set-background <before> <after>` edit records so undo history with backgrounds round-trips without bumping snapshot version 3.
- **GPU texture cache in `draw-gfx`**: `draw_gfx::background::BackgroundLayer<G: Gpu>` caches the uploaded `G::Texture` (`Filter::Linear`) keyed by `Arc::ptr_eq` on the RGBA buffer. Steady-state pan, zoom, append and overlay frames perform zero GPU uploads; changing or clearing the background drops the previous `G::Texture` (releasing GL/D3D11 memory via existing `Drop` paths). Quads use top-down UVs (`v = 0` top, `v = 1` bottom), matching uploaded texture layout on both OpenGL ES 3.0 and Direct3D 11. Both desktop render paths (`Layers` and `Retained`) draw the background before the underlay and shapes; `rebuild_after_device_loss` drops `RenderCtx` (and its `BackgroundLayer`), re-uploading automatically on the next frame ([[ADR-T189-2 Device loss in the Gpu trait]]).
- **Command line**: Both `draw <image.png>` (case-insensitive `.png` extension) and `draw --background <image.png>` (or `--background=<image.png>`) are accepted. Opening a `.png` positionally starts a new unsaved drawing (`save_path` stays `None` so `Ctrl+S` never overwrites the PNG). Passing `--background` alongside a `.draw` file loads the `.draw` file and sets the background on the active page (or initializes a new file if the `.draw` file is missing/empty). Combining a positional `.png` with `--background` is refused.
- **Export**: `Ctrl+E` PNG export reads back the document layer, which already draws the background under all shapes. SVG export (`to_svg_with_background`) expands the `viewBox` to include the background bounds and emits `<image x="…" y="…" width="…" height="…" href="data:image/png;base64,…" preserveAspectRatio="none"/>` right after the canvas `<rect>` and before all shapes; the existing `to_svg` signature and output stay unchanged.

## Alternatives considered

- **Bump `.draw` to version 2** — breaks the committed `tests/files.rs` version-1 assertions and is unnecessary for a trailing optional record, matching how `locked` was added to `[document]`.
- **Store an external file path instead of inline PNG bytes** — `.draw` files would break when moved between desktop and tablet or shared across devices.
- **Add a `base64` crate** — forbidden by [[ADR-0014 Minimal dependencies and no unsafe]] and `tests/deps.rs`; standard base64 is ~70 lines of pure Rust.
- **Store the background as a `Shape::Image` variant** — would require every tool, hit-test, selection, lock, restack, clipboard and tessellation match to special-case a locked background, and would put it in shape z-order instead of strictly behind all shapes.
- **Add a new `Gpu` trait method for background rendering** — `Gpu::create_texture`, `Command::Draw` with `Filter::Linear`, and drop-based texture release already exist on both `GlGpu` and `D3d11Gpu`.

## Consequences

- `.draw` files with a background image grow by roughly `4/3` of the embedded PNG size while staying single-file UTF-8 text.
- Old builds that do not recognise the `background` key refuse files that contain one cleanly, while new builds read every version-1 file identically.
- D3D11 compilation and runtime testing on Windows cannot be executed on Linux and remain verified by Windows CI / manual check.

## Rollback plan

Revert the T228 commits and record a rollback ADR. Remove `background.rs` from `draw-core` and `draw-gfx`, the `Edit::SetBackground` variant, the optional `background` record in `snapshot.rs`, `to_svg_with_background`, and the `--background` / `.png` CLI paths. Files without a `background` record are unaffected.
