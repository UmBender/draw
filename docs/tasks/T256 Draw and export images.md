---
id: T256
title: Draw and export images
status: review
wave: 126
branch: task/T256-draw-and-export-images
depends_on: [T255]
adrs: ["[[ADR-T256-1 Images are drawn between the chunks]]"]
feature: "[[Background image layer]]"
tutorial: ""
tags: [task, android, ui]
---

# T256 Draw and export images

## Goal

Images on a page are drawn on screen, in order with the other shapes, and in every export.

Idea `I1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- `BackgroundLayer` already caches a texture by `Arc::ptr_eq`: generalise it.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

Decisions: [[ADR-T256-1 Images are drawn between the chunks]].

- **AC-1** — **On screen.** Each image is one textured rectangle with its crop, in its place in the order of the shapes, in both renderers (`layers` and `retained`).
  *Tests:*
  - `image_is_drawn_in_order` (tests/background.rs) — rectangle, image, rectangle: untextured, textured, untextured draws, for `draw_shapes` and `RetainedScene::draw`; the same in GL by reading pixels back (Linux).
  - `draw_gfx::background::tests::image_quad_has_the_crop_as_uv` — corners are the box, the uv is the crop; `None` for a shape that is not a finite image.
  - `draw_gfx::chunks::tests::image_is_alone_in_its_chunk` — `groups` for an image first, in the middle, last, two together; without images the same as `chunks(CHUNK_LEN)`.
  - `shell::retained::tests::text_below_an_image_is_drawn_before_it`
  - `shell::minimap::tests::overview_shows_an_image_as_a_box` — untextured, uploads nothing.
- **AC-2** — **Memory.** Images follow the rule of [[T252 Page images in memory and dark paper]]: only those of nearby pages are uncompressed; the same image is uploaded once.
  *Tests* (`shell::page_images::tests`):
  - `same_image_uploads_once` — the same data twice on a page, on the next page and as background: one texture; with dark paper: one more.
  - `only_images_of_nearby_pages_are_kept` — several images on each page; after each page turn only those of the pages nearby have a texture.
  - `background_is_decoded_before_the_images` — background, then images from the bottom, then the next page.
  - `image_shows_its_paper_until_it_is_ready` — opaque: paper colour without texture; with holes: no draw.
  - `shell::pages_panel::tests::preview_waits_for_every_image`
- **AC-3** — **Still frames.** Panning, zooming and drawing upload nothing.
  *Tests:*
  - `image_pan_uploads_nothing` (tests/background.rs) — a page with a background and two images, both renderers, desktop and decode ahead: after the first frame no `CreateTexture` nor `WriteTexture`; a pan inside a zoom bucket makes no buffer.
  - `shell::render_ctx::tests::desktop_keeps_the_images_of_the_page` — `keep_images` of another page drops the old textures at the next background draw.
- **AC-4** — **Exports.** PNG and SVG show the crop, the order and the dark paper.
  *Tests:*
  - `core::svg::tests::image_is_cropped_in_svg` — the exact text below.
  - `core::svg::tests::repeated_image_is_stored_once_in_svg` — equal bytes give one `<image`, two `<use`; one dark filter for a dark background and a dark image.
  - `core::svg::tests::image_keeps_its_place_in_svg`
  - `image_is_in_the_exported_png` (tests/background.rs, Linux) — crop, order and dark paper by pixels, also with decode ahead and nothing ready, for a page and for a selection; no texture is kept after it.
- **AC-5** — **Losing the graphics device.** After the app returns from the background the images are drawn again.
  *Test:* `shell::page_images::tests::images_return_after_device_loss` — the same `PageImages` and a new `RenderCtx` and `RetainedScene`.

### Types and signatures

`crates/draw-gfx/src/background.rs`:

```rust
#[derive(Debug, Clone, PartialEq)]
pub struct Picture { pub data: ImageData, pub dark: bool }
impl Picture {
    pub fn of_background(background: &BackgroundImage) -> Self;
    pub fn of_shape(shape: &Shape) -> Option<Self>;      // a finite image
    pub fn key(&self) -> ImageKey;
    pub fn decode(&self) -> Result<DecodedImage, BackgroundError>;
    pub fn paper(&self) -> Option<[u8; 4]>;              // as BackgroundImage::paper
}
/// Background, then images from the bottom; each key once.
pub fn page_pictures(document: &Document) -> Vec<Picture>;
/// World-space quad of a finite image, with the crop as uv, white vertices.
pub fn image_quad(shape: &Shape) -> Option<([Vertex; 4], [u32; 6])>;
impl<G: Gpu> BackgroundLayer<G> {
    /// The texture, decoded and uploaded if missing. Drops nothing.
    pub fn load(&mut self, gpu: &mut G, picture: &Picture) -> Result<&G::Texture, GpuError>;
}
```

`crates/draw-gfx/src/chunks.rs`, used by `update`, `recompute_at` and the text owners
of `RetainedScene`:

```rust
pub fn groups<'i, 'a>(items: &'i [Item<'a>]) -> Vec<&'i [Item<'a>]>;
```

`src/shell/render_ctx.rs` (`impl RenderCtx`):

```rust
/// Desktop: the pictures that drawing the background does not drop. Nothing
/// with decode ahead.
pub fn keep_images(&mut self, document: &Document);
pub fn picture_ready(&self, picture: &Picture) -> bool;  // true on the desktop
pub fn page_ready(&self, document: Option<&Document>) -> bool;  // all of its pictures
/// One image in screen space; nothing for another shape.
pub fn draw_image(&mut self, shape: &Shape, camera: &Camera);
/// draw_shapes with every image decoded; new textures are not kept.
pub fn draw_shapes_now<'a>(&mut self, shapes: impl IntoIterator<Item = &'a Shape>,
                           camera: &Camera, viewport: Vec2);
// and in WorldDraw:
Image { picture: &'a Picture, vertices: &'a [Vertex], indices: &'a [u32] }
```

- `draw_background*` with `None` or an image on the desktop drops what is neither drawn
  by it nor kept by `keep_images`. Without `keep_images` it behaves as before.
- `draw_shape` flushes its batch and calls `draw_image`. `draw_feathered_preview` uses
  `draw_preview` for an image. Not ready: the quad with the paper colour and no texture.
- `draw_shapes_now` puts a temporary `BackgroundLayer` in the context for the call; a
  texture already in the cache is used first.
- `RetainedScene` keeps, for each chunk slot, the picture, quad and bounds of its image,
  made in `draw`; `emit` culls it by its bounds and pushes `WorldDraw::Image`.
- `PageImages`: jobs are `Picture`, and `with_decoder` takes
  `Fn(&Picture) -> Option<DecodedImage>`. `near` is the pictures of the pages nearby in
  order, each key once; `extra` is all pictures of the extra page. `changed` is true for
  any picture of the page shown.
- `app.rs`: `keep_images(editor.document())` before the background in `draw_scene` and
  `draw_document`. `page_image::paint` and the selection image of `app.rs` use
  `draw_shapes_now`. `pages_panel::image_ready` uses `page_ready`.
- Minimap: `outline` and a fill of `ColorId::INK` with `IMAGE_FILL_ALPHA: u8 = 60`.
- SVG, for the first image (4 × 3 pixels) in the box (10, 20) to (50, 50) with the crop
  (0.25, 0) to (0.75, 1). Ids count from 0; the `viewBox` is in pixels with four decimals
  (`fixed(value, 4)`); a dark one has `DARK_PAPER_USE` at the end of `<use`:

```text
<image id="image0" width="4" height="3" preserveAspectRatio="none" href="data:image/png;base64,…"/>
<svg x="10" y="20" width="40" height="30" viewBox="1 0 2 3" preserveAspectRatio="none"><use xlink:href="#image0"/></svg>
```

## Out of scope

- Rotation.

## Files owned

- `crates/draw-gfx/src/`
- `src/shell/page_images.rs`
- `src/shell/render.rs`, `src/shell/render_ctx.rs`, `src/shell/retained.rs`, `src/shell/page_image.rs`
- `crates/draw-core/src/core/svg.rs`
- `src/shell/minimap.rs`
- `src/shell/app.rs` (wiring)
- `src/shell/pages_panel.rs` (`image_ready` and its test)
- `tests/background.rs`, `tests/svg.rs`

## Subtasks (one commit each)

- [x] spec — `docs(T256): …`
- [x] tests — `test(T256): …`
- [x] models — `feat(T256): …`
- [x] behaviour — `feat(T256): …`
- [x] quality — `chore(T256): …`
- [x] docs — `docs(T256): …`

## Learning path

No tutorial: the texture cache and the chunks were already taught.

## Log

- 2026-12-23 — Spec written, [[ADR-T256-1 Images are drawn between the chunks]].
- 2026-12-23 — UNATTENDED CHOICE: the texture memory of one page has no limit of its own.
- 2026-12-23 — UNATTENDED CHOICE: the minimap shows an image as a faint box.
- 2026-12-23 — Files owned widened to `src/shell/pages_panel.rs`: the preview of a page
  must wait for its images, as it does for its background.
- 2026-12-23 — For the tests step: the existing tests of `page_images.rs` call `key()` and
  `decode()` on the argument of the decoder, which `Picture` has too, so they stay as they
  are. Test images of the shell come from `encode_png`; `core::image::testkit` is only
  visible inside `draw-core`.
- 2026-12-23 — Failing tests written. `draw-gfx` and `draw` do not compile until the
  types above exist; the SVG tests fail on their assertions. With temporary stubs (not
  committed) every arrange step ran, and each test failed only on missing behaviour.
- 2026-12-23 — Models done, `cargo build` passes. Left for behaviour: every `todo!()`;
  `PageImages::step` still wants only the backgrounds (switch `near`, `extra` and
  `changed` to `page_pictures`); `IMAGE_FILL_ALPHA` and the wiring of the spec.
- 2026-12-24 — Behaviour done, `cargo test --workspace` green. Left: quality and docs.
- 2026-12-24 — UNATTENDED CHOICE (review): clippy rejected three places of the committed
  tests, so only their form changed: the last match arm of `textured` in
  `tests/background.rs` names its variants, and `background_is_decoded_before_the_images`
  of `page_images` has longer binding names and uses `slice::from_ref`. No input, expected
  value or case changed.
- 2026-12-24 — Quality done: `scripts/check.sh` and `scripts/android.sh check` are green.
  Left: the docs step.
- 2026-12-24 — Docs done, moved to review. To check by hand: a `.draw` file with images
  on a tablet (dark paper, page turns, return from the background). The Direct3D 11
  renderer is not run here.
