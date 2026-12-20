---
id: T228
title: Background image layer
status: review
wave: 101
branch: task/T228-background-image-layer
depends_on: []
adrs: ["[[ADR-T228-1 Background image layer and draw file format]]"]
feature: "[[Background image layer]]"
tutorial: "[[Background image layer]]"
tags: [task, core, gpu, format]
---

# T228 Background image layer

## Goal

A document can hold a locked image behind the strokes: a page to write on. It is drawn under every shape, does not move with selection, is saved in the `.draw` file and exported with the drawing. It works on the desktop too, so it can be built and tested before the Android port.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec

Design decisions are recorded in [[ADR-T228-1 Background image layer and draw file format]].

### Acceptance criteria

- **AC-1 (Background model, PNG decoding, and base64 in `draw-core`):**
  `BackgroundImage` (`crates/draw-core/src/core/background.rs`) holds validated PNG bytes (`Arc<[u8]>`), decoded RGBA8 pixels (`Arc<[u8]>`), dimensions (`width`, `height`), world `origin: Vec2` (default `Vec2::ZERO`), `scale: f32` (finite, strictly positive, default `1.0`), and `locked: bool` (default `true`). Dimensions are bounded by `MAX_BACKGROUND_SIDE = 8192` and `MAX_BACKGROUND_PIXELS = 16_777_216`. Pure-Rust RFC 4648 base64 (`encode_base64`, `decode_base64`) adds no new dependencies (`ADR-0014`). Corrupt PNGs, oversized images, non-finite/non-positive geometry, and malformed base64 return typed `BackgroundError` values and never panic.
  - Tests (`crates/draw-core/src/core/background.rs`):
    - `background_from_png_decodes_rgba_rgb_and_grayscale`
    - `background_from_png_rejects_corrupt_or_empty_bytes`
    - `background_from_png_rejects_non_finite_or_non_positive_geometry`
    - `background_bounds_match_origin_and_scaled_dimensions`
    - `base64_round_trip_and_fuzz_bytes`
    - `base64_decode_rejects_bad_length_chars_and_padding`

- **AC-2 (Document layer, transactional undo/redo, lock isolation, pages, and framing):**
  `Document` holds `background: Option<BackgroundImage>`. `Edit::SetBackground { before, after }` and `tx_set_background` apply and invert through `Document::apply` and `History` with `Transaction::heap_bytes` accounting. `Editor::set_background` commits undoably and bumps both `document_revision` and `document_base_revision` (never treated as append-only); `Editor::load_background` sets an initial background on a fresh page without an undo entry. The background is per-page (`Command::GoToPage`), ignored by selection, hit-test, move/resize, fill, eraser and `Command::Clear`, and included in `Command::FitView` and `minimap::content_bounds`.
  - Tests (`crates/draw-core/src/core/document.rs`, `crates/draw-core/src/core/editor.rs`):
    - `document_set_background_applies_and_inverts_in_history`
    - `document_set_background_rejects_mismatch_and_non_finite`
    - `editor_set_background_is_undoable_and_bumps_base_revision`
    - `editor_background_is_ignored_by_select_erase_fill_and_clear`
    - `editor_background_is_per_page`
    - `editor_fit_view_and_minimap_include_background_bounds`

- **AC-3 (`.draw` file format and editor snapshots under `ADR-T108-1`):**
  `.draw` stays at `VERSION = 1` (`draw-file 1`). `[document]` writes an optional trailing `background <origin.x> <origin.y> <scale> <locked> <base64-png>` record only when a page has a background. Pages with only a background (no shapes) are saved and reloaded. Old files without `background` (including `tests/files/v1.draw`) load identically and round-trip to the exact same bytes. Files with a background round-trip canonically across pages; malformed base64, corrupt PNG, or bad geometry are refused with a line-numbered `SnapshotError`. Editor snapshots also round-trip document backgrounds and `Edit::SetBackground` history entries without altering existing snapshot goldens.
  - Tests (`tests/background.rs` plus unchanged `tests/files.rs`):
    - `draw_file_with_background_round_trips_canonically`
    - `draw_file_without_background_omits_background_record`
    - `draw_file_page_with_only_background_is_saved_and_reloaded`
    - `draw_file_with_corrupt_background_is_refused`
    - `snapshot_with_background_and_undo_history_round_trips`

- **AC-4 (GPU texture cache and rendering across GL ES 3.0 & D3D11 within redraw budgets):**
  `draw_gfx::background::BackgroundLayer<G: Gpu>` uploads RGBA8 pixels once via `Gpu::create_texture` (`Filter::Linear`), caches the texture by `Arc::ptr_eq` across pan/zoom/shape/overlay frames (`ADR-T24-5`), and drops the old texture when replaced or cleared. Quads (`quad`, `screen_quad`, `world_quad`) use top-down UVs (`v = 0` top, `v = 1` bottom), matching uploaded texture orientation on both OpenGL ES 3.0 and Direct3D 11. Both `Layers` and `Retained` renderers in `src/shell/` draw the background under the underlay and all shapes; device loss (`ADR-T189-2`) drops `RenderCtx` and re-uploads on the next frame.
  - Tests (`crates/draw-gfx/src/background.rs`, `tests/background.rs`):
    - `background_quad_has_expected_corners_and_top_down_uvs`
    - `background_screen_quad_maps_through_camera`
    - `background_layer_uploads_once_and_reuses_texture_across_frames`
    - `background_layer_replaces_and_releases_texture_on_change_or_clear`
    - `render_draws_background_before_shapes_in_document_pass`
    - `gl_background_texture_renders_under_shape_and_reads_back`

- **AC-5 (Command line: open a PNG as the background of a new file):**
  `draw <image.png>` opens `<image.png>` as the background of a new unsaved drawing (`save_path` stays `None` so `Ctrl+S` never overwrites the PNG). `draw --background <image.png>` and `--background=<image.png>` set the background of a new file or an opened `.draw` file. Combining a positional `.png` with `--background` is refused by `options::parse`. Missing or invalid PNGs report an error naming the path and never panic. `--help` documents both forms.
  - Tests (`src/shell/options.rs`, `src/shell/file.rs`, `tests/background.rs`):
    - `options_parse_accepts_background_flag_and_equals_form`
    - `options_parse_refuses_background_without_value_or_with_png_positional`
    - `open_png_argument_loads_background_and_leaves_save_target_none`
    - `open_png_argument_refuses_missing_or_corrupt_png`

- **AC-6 (Export to PNG and SVG includes the background under all shapes):**
  `to_svg_with_background` (and `document_to_svg`) expands the SVG `viewBox` to include the background bounds and emits `<image x="…" y="…" width="…" height="…" href="data:image/png;base64,…" preserveAspectRatio="none"/>` right after the canvas `<rect>` and before all shapes. Existing `to_svg` keeps its signature and output unchanged. `export_svg` in `src/shell/app.rs` exports the active page's background. `Ctrl+E` PNG export reads back the document layer (which includes the background under all shapes in both `Layers` and `Retained` modes).
  - Tests (`crates/draw-core/src/core/svg.rs`, `tests/background.rs`):
    - `to_svg_with_background_embeds_data_uri_under_shapes_and_expands_viewbox`
    - `to_svg_with_background_only_frames_background_and_is_well_formed`
    - `png_export_pipeline_encodes_background_under_shapes`

### Types and signatures

- `crates/draw-core/src/core/background.rs`:
  - `pub const MAX_BACKGROUND_SIDE: u32 = 8192;`
  - `pub const MAX_BACKGROUND_PIXELS: u64 = 16_777_216;`
  - `pub enum BackgroundError { InvalidPng(String), ZeroSize, TooLarge { width: u32, height: u32 }, NonFiniteGeometry, InvalidBase64(String) }`
  - `pub struct BackgroundImage { ... }` with:
    - `pub fn from_png(png: Vec<u8>, origin: Vec2, scale: f32) -> Result<Self, BackgroundError>`
    - `pub fn from_png_with_locked(png: Vec<u8>, origin: Vec2, scale: f32, locked: bool) -> Result<Self, BackgroundError>`
    - `pub fn width(&self) -> u32`, `pub fn height(&self) -> u32`, `pub fn origin(&self) -> Vec2`, `pub fn scale(&self) -> f32`, `pub fn is_locked(&self) -> bool`
    - `pub fn bounds(&self) -> Aabb`, `pub fn is_finite(&self) -> bool`
    - `pub fn png_bytes(&self) -> &[u8]`, `pub fn rgba(&self) -> &[u8]`, `pub fn rgba_arc(&self) -> Arc<[u8]>`, `pub fn heap_bytes(&self) -> usize`
  - `pub fn encode_base64(bytes: &[u8]) -> String`
  - `pub fn decode_base64(input: &str) -> Result<Vec<u8>, BackgroundError>`
- `crates/draw-core/src/core/document.rs`:
  - `Edit::SetBackground { before: Option<BackgroundImage>, after: Option<BackgroundImage> }`
  - `ApplyError::BackgroundMismatch`, `ApplyError::NonFiniteBackground`
  - `Document::background(&self) -> Option<&BackgroundImage>`
  - `pub fn tx_set_background(doc: &Document, after: Option<BackgroundImage>) -> Transaction`
- `crates/draw-core/src/core/editor.rs`:
  - `Editor::background(&self) -> Option<&BackgroundImage>`
  - `Editor::set_background(&mut self, background: Option<BackgroundImage>) -> bool`
  - `Editor::load_background(&mut self, background: BackgroundImage)`
- `crates/draw-core/src/core/svg.rs`:
  - `pub fn to_svg_with_background<'a>(shapes: impl IntoIterator<Item = &'a Shape>, background: Rgba, image: Option<&BackgroundImage>, outlines: &impl Outlines) -> String`
  - `pub fn document_to_svg(doc: &Document, background: Rgba, outlines: &impl Outlines) -> String`
- `crates/draw-gfx/src/background.rs`:
  - `pub struct BackgroundLayer<G: Gpu> { ... }` with `new`, `sync(&mut self, gpu: &mut G, background: Option<&BackgroundImage>) -> Result<Option<&G::Texture>, GpuError>`, `clear(&mut self)`, `uploads(&self) -> usize`
  - `pub fn quad(bounds: Aabb) -> Option<([Vertex; 4], [u32; 6])>`
  - `pub fn screen_quad(bg: &BackgroundImage, camera: &Camera) -> Option<([Vertex; 4], [u32; 6])>`
  - `pub fn world_quad(bg: &BackgroundImage) -> Option<([Vertex; 4], [u32; 6])>`
  - `pub fn draw_command<G: Gpu>(pipeline: G::Pipeline, texture: G::Texture, vertices: [Vertex; 4], indices: [u32; 6]) -> CommandOf<G>`
- `src/shell/options.rs`: `Options::background: Option<PathBuf>`
- `src/shell/file.rs`: `pub fn is_png_path(path: &Path) -> bool`, `pub fn open_background(path: &Path) -> Result<BackgroundImage, String>`
- `src/shell/render_ctx.rs`: `RenderCtx::draw_background(&mut self, background: Option<&BackgroundImage>, camera: &Camera)`, `RenderCtx::draw_background_world(&mut self, background: Option<&BackgroundImage>, camera: &Camera)`

## Out of scope

- PDF (T233).
- Several backgrounds per document, beyond what pages need.
- Interactive moving/scaling/unlocking UI for the background layer.

## Files owned

- `crates/draw-core/src/core/background.rs` (new)
- `crates/draw-core/src/core/mod.rs`
- `crates/draw-core/src/core/clipboard.rs`
- `crates/draw-core/src/core/document.rs`
- `crates/draw-core/src/core/editor.rs`
- `crates/draw-core/src/core/snapshot.rs`
- `crates/draw-core/src/core/svg.rs`
- `crates/draw-core/src/core/minimap.rs`
- `crates/draw-gfx/src/background.rs` (new)
- `crates/draw-gfx/src/lib.rs`
- `crates/draw-gfx/src/gpu/` (if texture/backend tests or fixes are needed)
- `src/shell/options.rs`
- `src/shell/file.rs`
- `src/shell/render_ctx.rs`
- `src/shell/app.rs`
- `src/main.rs`
- `site/src/configuration.md`
- `tests/background.rs` (new)

## Subtasks (one commit each)

- [x] spec — `docs(T228): specify background image layer acceptance criteria`
- [x] tests — `test(T228): add failing tests for background image layer`
- [x] models — `feat(T228): add background image layer models and signatures`
- [x] behaviour — `feat(T228): implement background image layer`
- [x] quality — `chore(T228): pass clippy and rustfmt`
- [x] docs — `docs(T228): add feature note and tutorial`

## Learning path

Tutorial `[[Background image layer]]` in `docs/tutorials/Background image layer.md`, placed after the document file format and GPU trait tutorials in [[Learning Path]].

## Log

- 2026-12-20 — Created branch `task/T228-background-image-layer`, wrote [[ADR-T228-1 Background image layer and draw file format]], and specified AC-1..AC-6 with tests and signatures.
- 2026-12-20 — UNATTENDED CHOICE: Expanded *Files owned* from the draft (`crates/draw-core`, `crates/draw-gfx`) to include the shell CLI, renderer, and export entry points (`src/shell/options.rs`, `src/shell/file.rs`, `src/shell/render_ctx.rs`, `src/shell/app.rs`, `src/main.rs`, `tests/background.rs`) explicitly requested by the task's own *Spec (draft)* and `.batch/plan.md`.
- 2026-12-20 — UNATTENDED CHOICE: Kept `.draw` at `VERSION = 1` with an optional trailing `background` record inside `[document]` (same pattern as `locked`) so `tests/files/v1.draw` and `tests/files.rs` stay unchanged and green.
- 2026-12-20 — UNATTENDED CHOICE: Accepted both positional `draw <image.png>` and `draw --background <image.png>` (refusing their combination), leaving `save_path` unset on a positional PNG so `Ctrl+S` never overwrites the source PNG.
- 2026-12-20 — Note: Direct3D 11 uses the existing `Gpu::create_texture` / `Command::Draw` / `Drop` release paths and shares top-down uploaded texture UV orientation with OpenGL ES 3.0; Windows D3D11 compilation and runtime verification remain for Windows CI / manual check.
- 2026-12-20 — Added failing tests for AC-1..AC-6 across `draw-core`, `draw-gfx`, `src/shell`, and `tests/background.rs`; verified all targets fail to compile solely on the not-yet-declared T228 types and methods.
- 2026-12-20 — UNATTENDED CHOICE: Added `crates/draw-core/src/core/clipboard.rs` (within `crates/draw-core` originally owned on `main`) to *Files owned* because adding `Edit::SetBackground` requires updating its exhaustive `Edit` match.
- 2026-12-20 — Added T228 models, types, doc comments, and `todo!()` method stubs across `draw-core`, `draw-gfx`, and `src/shell`; `cargo build` and `cargo test --workspace --no-run` pass cleanly.
- 2026-12-20 — UNATTENDED CHOICE: Added `site/src/configuration.md` to *Files owned* because `tests/site.rs` (`configuration_page_documents_every_help_flag`) requires every flag listed in `draw --help` (`--background`) to be documented there.
- 2026-12-20 — Implemented T228 behaviour across `draw-core` (PNG decode, RFC 4648 base64, transactional `Document`/`Editor` background state, `.draw` v1 & snapshot round-trips, minimap & `FitView` bounds, SVG export), `draw-gfx` (`BackgroundLayer` texture cache and quads), and `src/shell` + `src/main.rs` (`RenderCtx` screen/world background draws, `Layers` & `Retained` rendering, CLI `.png` / `--background` flags, PNG & SVG export); all unit and integration tests pass.
- 2026-12-20 — Ran `scripts/check.sh` end to end: formatted workspace, extracted `expand_to_rgba` and `open_startup_inputs`, fixed clippy lints (`too_many_lines`, `field_reassign_with_default`, `chunks_exact_to_as_chunks`, `manual_is_multiple_of`, `many_single_char_names`, `same_item_push`, `similar_names`, `assert_is_empty`); all gates green (`format`, `clippy`, `clippy-windows`, `tests`, `compile-fail`, `docs`).
- 2026-12-20 — Wrote feature note (`docs/features/Background image layer.md`) and tutorial (`docs/tutorials/Background image layer.md`), marked [[ADR-T228-1 Background image layer and draw file format]] `accepted`, verified `scripts/check.sh` green, and moved T228 to `review`.
