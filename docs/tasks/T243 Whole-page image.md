---
id: T243
title: Whole-page image
status: review
wave: 113
branch: task/T243-whole-page-image
depends_on: [T242]
adrs: [ADR-T243-1]
feature: "[[PNG export]]"
tutorial: ""
tags: [task, android, ui]
---

# T243 Whole-page image

## Goal

draw can make a PNG of a whole page, or of the selection, whatever the zoom and the position of the view, as SVG export already does.

Idea `X1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Copying the selection as an image (`Effect::CopyImage`) already renders a world box off screen: start from it.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

Design: [[ADR-T243-1 Page images are rendered off screen at a fixed scale]].
Tests without a path are in `shell::page_image::tests`.

- **AC-1** — **Bounds.** The image covers the shapes and the background of the page plus a margin of 32 canvas units on each side; an empty page (or selection, or a page that does not exist) gives `ExportError::Empty`, which reads "there is nothing to export", and makes no GPU call.
  *Tests:* `page_box_covers_shapes_and_background`,
  `plan_adds_the_margin_at_two_pixels_per_unit`,
  `empty_page_is_refused`, `selection_image_holds_only_the_selected_shapes`,
  `shell::export::tests::empty_error_says_there_is_nothing_to_export`
- **AC-2** — **Independent of the view.** Two views of the same page (offset and zoom) send the same commands to the GPU and give the same image.
  *Test:* `image_ignores_the_camera`
- **AC-3** — **Size limit.** Two pixels per canvas unit, scaled down with the proportions kept to stay inside 8192 px a side and 16 000 000 px. The whole box stays in the image also below the smallest zoom of the camera (0.05).
  *Tests:* `large_page_is_scaled_to_the_limit`,
  `long_page_is_scaled_to_the_side_limit`,
  `huge_page_is_not_cropped_by_the_zoom_limit`, `plan_refuses_a_box_that_is_not_finite`
- **AC-4** — **Background.** Canvas colour (every pixel opaque) or transparent (alpha kept, colour divided by alpha).
  *Tests:* `transparent_background_keeps_alpha`,
  `shell::export::tests::transparent_pixels_undo_the_premultiplied_colour`,
  `shell::export::tests::transparent_pixels_wrong_length_is_an_error`
- **AC-5** — **Any page.** Another page can be exported without showing it; the current page, view and undo history do not change.
  *Tests:* `other_page_leaves_the_editor_unchanged`,
  `draw_core::core::editor::tests::page_document_reads_any_page`

### Models and signatures

`crates/draw-core/src/core/editor.rs`, next to `page_has_shapes`:

```rust
/// The document of page `page`; `None` for a page that was never stored
/// or does not exist. The current page is always `Some`.
pub fn page_document(&self, page: usize) -> Option<&Document>
```

`src/shell/export.rs`:

```rust
ExportError::Empty // Display: "there is nothing to export"; source(): None

/// A read-back `layer` of premultiplied RGBA, bottom row first, as straight
/// RGBA rows from the top. Err(Pixels) if the length is not `size`.
pub fn transparent_pixels(layer: &[u8], size: (u32, u32)) -> Result<Vec<u8>, ExportError>
```

Per colour channel: `min(255, (c * 255 + a / 2) / a)` in `u32`; alpha 0 gives
`[0, 0, 0, 0]`.

`src/shell/page_image.rs` (`pub mod page_image;` in `src/shell/mod.rs`):

```rust
pub const MARGIN: f32 = 32.0;           // canvas units
pub const PIXELS_PER_UNIT: f32 = 2.0;
pub const MAX_SIDE_PX: u32 = 8192;
pub const MAX_PIXELS: u64 = 16_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content { Page(usize), Selection }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop { Canvas, Transparent }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageImage {
    pub rgba: Vec<u8>,      // rows from the top, straight alpha
    pub size: (u32, u32),
    pub scaled_down: bool,
}

/// Box of the content, without the margin.
pub fn content_box(editor: &Editor, content: Content) -> Option<Aabb>

/// `ImagePlan` is `core::snapshot_image::ImagePlan`; `world` has the margin.
pub fn plan(bounds: Aabb) -> Option<ImagePlan>

pub fn render<G: Gpu>(
    ctx: &mut RenderCtx<G>, editor: &Editor,
    content: Content, backdrop: Backdrop, samples: u8,
) -> Result<PageImage, ExportError>
```

- `content_box`: `Page` is `core::minimap::content_bounds` of
  `Editor::page_document`; `Selection` is `Editor::selection_bounds`.
- `plan`: `None` if a side is not finite. In `f64`: the box plus the margin,
  scale `min(2, 8192 / longest side, sqrt(16 000 000 / area))`. A side is
  `ceil` at full scale and `floor` when scaled down, then `1..=8192`, so the
  limits hold after rounding.
- `render`: `Empty` without a box or a plan. Then `render::begin_text_frame`,
  one target of `plan.size` with `samples` (`Filter::Linear`), one
  `RenderCtx::render_to` cleared to the canvas colour or to
  `Color::from_rgba(0, 0, 0, 0)`: `draw_background` of the page (not for a
  selection), then `draw_shapes`. `Pixels` if the target, the read-back or the
  glyph atlas fails, as `render_selection` in `app.rs` does.
- Camera of the target: `Camera::new(plan.world.min, plan.scale)`; logical view
  on each axis `max(size * (camera.zoom() / plan.scale), world extent *
  camera.zoom())`: `size` at full scale, and the whole box when it is scaled
  down, also where the pixel side was rounded down. The same view goes to
  `draw_shapes`.
- Read-back: `export::view_pixels(&bytes, size, size, 0)` for the canvas colour,
  `export::transparent_pixels` for transparent.

`src/shell/app.rs` stays as it is: [[T244 Export menu]] is the first caller.

## Out of scope

- The menu, its messages and the file. The desktop `Ctrl+E` keeps exporting what is on screen.

## Files owned

- `src/shell/page_image.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/export.rs`
- `src/shell/render.rs`, `src/shell/render_ctx.rs`
- `src/shell/app.rs` (wiring; not needed after the spec)
- `crates/draw-core/src/core/editor.rs` (`page_document` and its test only)
- `docs/features/PNG export.md`

## Subtasks (one commit each)

- [x] spec — `docs(T243): …`
- [x] tests — `test(T243): …`
- [x] models — `feat(T243): …`
- [x] behaviour — `feat(T243): …`
- [x] quality — `chore(T243): …`
- [x] docs — `docs(T243): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-23 — Spec written, ADR-T243-1 accepted.
- 2026-12-23 — UNATTENDED CHOICE: "16 Mpx" is 16 000 000 pixels, not 4096².
- 2026-12-23 — UNATTENDED CHOICE: the dot grid is not in the image, as in the
  SVG, and an image of the selection leaves the background picture out, as
  `Ctrl+Shift+C` does.
- 2026-12-23 — UNATTENDED CHOICE: *Files owned* widened with
  `crates/draw-core/src/core/editor.rs`: stored pages are private to the editor,
  so AC-5 needs a read accessor there.
- 2026-12-23 — Failing tests written; they do not compile until the models exist.
- 2026-12-23 — Spec corrected with the tests: the logical view is never smaller
  than the box. With `size` alone, a side rounded down lost up to one pixel, which
  at a small scale is more canvas than the margin.
- 2026-12-23 — UNATTENDED CHOICE: a box just inside 16 000 000 px at full scale
  can pass the limit once both sides are rounded up. The sides are then rounded
  down (the view still holds the whole box), so the limit of AC-3 holds;
  `scaled_down` stays false. No test covers this corner.
- 2026-12-23 — Quality: `scripts/check.sh` and `scripts/android.sh check` green.
  *Files owned* widened with `crates/draw-core/src/theme.rs`: the existing colour
  guard refused the numeric clear colour, so `theme::TRANSPARENT` was added.
- 2026-12-23 — UNATTENDED CHOICE: clippy `assert_is_empty` fired on a committed
  assertion. It is allowed on the `tests` module of `page_image.rs`, so no test
  changed.
- 2026-12-23 — Feature note updated; status `review`.
