//! A whole page, or the selection, as an image, whatever the view shows
//! (ADR-T243-1).

use std::collections::HashSet;

use draw_gfx::gpu::{Filter, Gpu, TargetDesc, View};

use crate::core::camera::Camera;
use crate::core::document::ShapeId;
use crate::core::editor::Editor;
use crate::core::geom::{Aabb, Vec2};
use crate::core::minimap::content_bounds;
use crate::core::snapshot_image::ImagePlan;
use crate::shell::export::{self, ExportError};
use crate::shell::render::{self, hex_color, hex_color_alpha};
use crate::shell::render_ctx::RenderCtx;
use crate::theme;

/// Margin around the content's box, in canvas units.
pub const MARGIN: f32 = 32.0;

/// Image pixels per canvas unit, unless the limits scale the image down.
pub const PIXELS_PER_UNIT: f32 = 2.0;

/// Largest width or height of the image, in pixels.
pub const MAX_SIDE_PX: u32 = 8192;

/// Largest number of pixels in the image.
pub const MAX_PIXELS: u64 = 16_000_000;

/// What the image shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    /// The shapes and the background of this page (`0` is page 1).
    Page(usize),
    /// The selected shapes of the current page.
    Selection,
}

/// What lies behind the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// The canvas colour: every pixel is opaque.
    Canvas,
    /// Nothing: the alpha channel is kept.
    Transparent,
}

/// An exported image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageImage {
    /// Rows from the top, straight alpha.
    pub rgba: Vec<u8>,
    /// Width and height in pixels.
    pub size: (u32, u32),
    /// Whether the limits forced fewer than [`PIXELS_PER_UNIT`].
    pub scaled_down: bool,
}

/// Box of the content, without the margin; `None` if there is nothing.
#[must_use]
pub fn content_box(editor: &Editor, content: Content) -> Option<Aabb> {
    match content {
        Content::Page(page) => editor.page_document(page).and_then(content_bounds),
        Content::Selection => editor.selection_bounds(),
    }
}

/// Where and how large the image of `bounds` is; its `world` has the
/// margin. `None` if a side of `bounds` is not finite.
#[must_use]
pub fn plan(bounds: Aabb) -> Option<ImagePlan> {
    let Aabb { min, max } = bounds;
    if ![min.x, min.y, max.x, max.y].iter().all(|v| v.is_finite()) {
        return None;
    }
    // In `f64`, so a huge box neither overflows nor loses the margin.
    let margin = f64::from(MARGIN);
    let width = f64::from(max.x) - f64::from(min.x) + 2.0 * margin;
    let height = f64::from(max.y) - f64::from(min.y) + 2.0 * margin;
    let full = f64::from(PIXELS_PER_UNIT);
    let scale = full
        .min(f64::from(MAX_SIDE_PX) / width.max(height))
        .min((MAX_PIXELS as f64 / (width * height)).sqrt());
    let scaled_down = scale < full;
    let pixels =
        |units: f64, round: fn(f64) -> f64| (round(units * scale) as u32).clamp(1, MAX_SIDE_PX);
    let mut size = (pixels(width, f64::ceil), pixels(height, f64::ceil));
    // Rounding up may pass the pixel limit even where the box fits in it.
    if scaled_down || u64::from(size.0) * u64::from(size.1) > MAX_PIXELS {
        size = (pixels(width, f64::floor), pixels(height, f64::floor));
    }
    let margin = Vec2::new(MARGIN, MARGIN);
    Some(ImagePlan {
        world: Aabb {
            min: min - margin,
            max: max + margin,
        },
        scale: scale as f32,
        size,
        scaled_down,
    })
}

/// The image of `content`, rendered off screen whatever the view shows.
///
/// # Errors
///
/// [`ExportError::Empty`] if there is nothing to show,
/// [`ExportError::Pixels`] if the target, the read-back or the glyph atlas
/// fails.
pub fn render<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    content: Content,
    backdrop: Backdrop,
    samples: u8,
) -> Result<PageImage, ExportError> {
    let plan = content_box(editor, content)
        .and_then(plan)
        .ok_or(ExportError::Empty)?;
    paint(ctx, editor, content, backdrop, samples, &plan)
}

/// Draws `content` as `plan` says and reads the pixels back.
fn paint<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    content: Content,
    backdrop: Backdrop,
    samples: u8,
    plan: &ImagePlan,
) -> Result<PageImage, ExportError> {
    let (width, height) = plan.size;
    // Start from an atlas with room, so no glyph is dropped.
    let _ = render::begin_text_frame();
    let target = ctx
        .gpu_mut()
        .create_target(TargetDesc {
            width,
            height,
            samples,
            filter: Filter::Linear,
        })
        .map_err(|_| ExportError::Pixels)?;

    // Below the smallest zoom of the camera, the view grows instead; it never
    // is smaller than the box, also where a pixel side was rounded down.
    let camera = Camera::new(plan.world.min, plan.scale);
    let grow = camera.zoom() / plan.scale;
    let extent = (plan.world.max - plan.world.min) * camera.zoom();
    let viewport = Vec2::new(
        (width as f32 * grow).max(extent.x),
        (height as f32 * grow).max(extent.y),
    );
    let view = View {
        width: viewport.x,
        height: viewport.y,
    };
    let clear = match backdrop {
        Backdrop::Canvas => hex_color(theme::CANVAS),
        Backdrop::Transparent => hex_color_alpha(theme::TRANSPARENT, 0),
    };
    ctx.render_to(&target, view, Some(clear), |ctx| match content {
        Content::Page(page) => {
            if let Some(doc) = editor.page_document(page) {
                ctx.draw_background_now(doc.background(), &camera);
                ctx.draw_shapes_now(doc.shapes().map(|(_, shape)| shape), &camera, viewport);
            }
        }
        Content::Selection => {
            let selected: HashSet<ShapeId> = editor.selection().iter().copied().collect();
            let shapes = editor
                .document()
                .shapes()
                .filter(|(id, _)| selected.contains(id))
                .map(|(_, shape)| shape);
            ctx.draw_shapes_now(shapes, &camera, viewport);
        }
    });
    if render::text_overflowed() {
        return Err(ExportError::Pixels);
    }

    let texture = ctx.gpu_mut().target_texture(&target);
    let bytes = ctx
        .gpu_mut()
        .read_texture(&texture)
        .map_err(|_| ExportError::Pixels)?;
    let rgba = match backdrop {
        Backdrop::Canvas => export::view_pixels(&bytes, plan.size, plan.size, 0),
        Backdrop::Transparent => export::transparent_pixels(&bytes, plan.size),
    }?;
    Ok(PageImage {
        rgba,
        size: plan.size,
        scaled_down: plan.scaled_down,
    })
}

/// Page `page` as an image of exactly `size`: content and margin centred, and
/// never above [`PIXELS_PER_UNIT`].
///
/// # Errors
///
/// As [`render()`].
pub fn thumbnail<G: Gpu>(
    ctx: &mut RenderCtx<G>,
    editor: &Editor,
    page: usize,
    size: (u32, u32),
    samples: u8,
) -> Result<PageImage, ExportError> {
    let content = Content::Page(page);
    let framed = content_box(editor, content)
        .and_then(plan)
        .ok_or(ExportError::Empty)?
        .world;
    let pixels = Vec2::new(size.0 as f32, size.1 as f32);
    let shown = framed.max - framed.min;
    let scale = PIXELS_PER_UNIT
        .min(pixels.x / shown.x)
        .min(pixels.y / shown.y);
    let middle = (framed.min + framed.max) * 0.5;
    let half = pixels * (0.5 / scale);
    let plan = ImagePlan {
        world: Aabb {
            min: middle - half,
            max: middle + half,
        },
        scale,
        size,
        scaled_down: scale < PIXELS_PER_UNIT,
    };
    paint(ctx, editor, content, Backdrop::Canvas, samples, &plan)
}

#[cfg(test)]
// The committed tests assert emptiness with `is_empty`.
#[allow(clippy::assert_is_empty)]
mod tests {
    use super::*;
    use crate::core::background::BackgroundImage;
    use crate::core::command::{Command, Tool};
    use crate::core::editor::Editor;
    use crate::core::geom::{Aabb, Vec2, approx_eq};
    use crate::core::input::{InputEvent, Modifiers, PointerButton};
    use crate::core::snapshot_image::ImagePlan;
    use crate::shell::export::{ExportError, encode_png};
    use crate::shell::recording::{GpuCall, RecordingGpu};
    use crate::shell::render::hex_color;
    use crate::shell::render_ctx::RenderCtx;
    use crate::theme;
    use draw_gfx::gpu::{
        Color, Command as GpuCommand, CommandOf, Filter, Geometry, TargetDesc, View,
    };

    const SAMPLES: u8 = 4;

    fn ctx() -> RenderCtx<RecordingGpu> {
        RenderCtx::new(RecordingGpu::new())
    }

    fn click(ed: &mut Editor, from: Vec2, to: Vec2) {
        let mods = Modifiers::NONE;
        let button = PointerButton::Left;
        ed.handle(InputEvent::PointerMove { pos: from, mods });
        ed.handle(InputEvent::PointerDown {
            pos: from,
            button,
            mods,
        });
        ed.handle(InputEvent::PointerMove { pos: to, mods });
        ed.handle(InputEvent::PointerUp {
            pos: to,
            button,
            mods,
        });
    }

    /// Draws a rectangle on the current page, in the pixels of its view.
    fn draw_rect(ed: &mut Editor, from: (f32, f32), to: (f32, f32)) {
        let before = ed.document().len();
        ed.apply(Command::SetTool(Tool::Rect));
        click(ed, Vec2::new(from.0, from.1), Vec2::new(to.0, to.1));
        assert_eq!(ed.document().len(), before + 1, "the drag draws a shape");
    }

    /// An editor with one rectangle on the first page.
    fn one_rect() -> Editor {
        let mut ed = Editor::new();
        draw_rect(&mut ed, (100.0, 100.0), (200.0, 180.0));
        ed
    }

    /// A 40 × 30 px picture at `(-50, -20)`, two canvas units per pixel.
    fn background() -> BackgroundImage {
        let png = encode_png(40, 30, &[200; 40 * 30 * 4]).unwrap_or_else(|err| panic!("{err}"));
        BackgroundImage::from_png(png, Vec2::new(-50.0, -20.0), 2.0)
            .unwrap_or_else(|err| panic!("{err}"))
    }

    /// A box from `(10, 20)` of `width` × `height`.
    fn sized(width: f32, height: f32) -> Aabb {
        Aabb {
            min: Vec2::new(10.0, 20.0),
            max: Vec2::new(10.0 + width, 20.0 + height),
        }
    }

    fn planned(bounds: Aabb) -> ImagePlan {
        plan(bounds).unwrap_or_else(|| panic!("no plan for {bounds:?}"))
    }

    fn bounds_of(ed: &Editor, content: Content) -> Aabb {
        content_box(ed, content).unwrap_or_else(|| panic!("no box for {content:?}"))
    }

    /// The image of `content` and every GPU call it took, on a new context.
    fn rendered(ed: &Editor, content: Content, backdrop: Backdrop) -> (PageImage, Vec<GpuCall>) {
        let mut ctx = ctx();
        ctx.gpu_mut().take_calls();
        let image = render(&mut ctx, ed, content, backdrop, SAMPLES)
            .unwrap_or_else(|err| panic!("{content:?}: {err}"));
        (image, ctx.gpu_mut().take_calls())
    }

    /// The only list of commands in `calls`.
    fn only_pass(calls: &[GpuCall]) -> &[CommandOf<RecordingGpu>] {
        let lists: Vec<_> = calls
            .iter()
            .filter_map(|call| match call {
                GpuCall::Submit { commands } => Some(commands.as_slice()),
                _ => None,
            })
            .collect();
        assert_eq!(lists.len(), 1, "one pass, one submit");
        lists[0]
    }

    /// The view and the clear colour of the pass `commands`.
    fn pass_of(commands: &[CommandOf<RecordingGpu>]) -> (View, Option<Color>) {
        match commands.first() {
            Some(GpuCommand::BeginPass {
                target: Some(_),
                view,
                clear,
            }) => (*view, *clear),
            other => panic!("not a pass over a target: {other:?}"),
        }
    }

    /// The box around every vertex of `commands`, in pixels of the view.
    fn drawn_box(commands: &[CommandOf<RecordingGpu>]) -> Aabb {
        commands
            .iter()
            .filter_map(|command| match command {
                GpuCommand::Draw {
                    geometry: Geometry::Inline { vertices, .. },
                    ..
                } => Some(vertices),
                _ => None,
            })
            .flatten()
            .map(|vertex| Vec2::new(vertex.pos[0], vertex.pos[1]))
            .map(|p| Aabb { min: p, max: p })
            .reduce(|a, b| a.union(&b))
            .unwrap_or_else(|| panic!("nothing is drawn"))
    }

    fn creates_texture(calls: &[GpuCall]) -> bool {
        calls
            .iter()
            .any(|call| matches!(call, GpuCall::CreateTexture { .. }))
    }

    // ---- thumbnails (T247) -------------------------------------------------

    #[test]
    fn thumbnail_fits_the_page_in_the_size() {
        let size = (480_u32, 300_u32);
        for (to, wanted_scale) in [
            // Small: not above two pixels per unit.
            ((140.0, 130.0), Some(PIXELS_PER_UNIT)),
            // Wide and tall: scaled down.
            ((900.0, 200.0), None),
            ((200.0, 700.0), None),
        ] {
            // Arrange
            let mut ed = Editor::new();
            draw_rect(&mut ed, (100.0, 100.0), to);
            let content = bounds_of(&ed, Content::Page(0));
            let mut ctx = ctx();
            ctx.gpu_mut().take_calls();

            // Act
            let image = thumbnail(&mut ctx, &ed, 0, size, SAMPLES)
                .unwrap_or_else(|err| panic!("{to:?}: {err}"));

            // Assert: the size, whatever the page.
            assert_eq!(image.size, size, "{to:?}");
            assert_eq!(image.rgba.len(), 480 * 300 * 4, "{to:?}");

            // Assert: the shape is whole, in the middle.
            let calls = ctx.gpu_mut().take_calls();
            let commands = only_pass(&calls);
            let (view, clear) = pass_of(commands);
            assert_eq!(clear, Some(hex_color(theme::CANVAS)));
            let pixel = 480.0 / view.width;
            assert!((300.0 / view.height - pixel).abs() < 0.01, "{view:?}");
            let drawn = drawn_box(commands);
            let (min, max) = (drawn.min * pixel, drawn.max * pixel);
            assert!(min.x >= 0.0 && min.y >= 0.0, "{to:?}: {min:?}");
            assert!(max.x <= 480.0 && max.y <= 300.0, "{to:?}: {max:?}");
            let middle = (min + max) * 0.5;
            assert!((middle.x - 240.0).abs() < 5.0, "{to:?}: {middle:?}");
            assert!((middle.y - 150.0).abs() < 5.0, "{to:?}: {middle:?}");

            // Assert: the scale that shows content and margin.
            let world = content.max - content.min;
            let margins = Vec2::new(2.0 * MARGIN, 2.0 * MARGIN);
            let fit = (480.0 / (world.x + margins.x)).min(300.0 / (world.y + margins.y));
            let scale = wanted_scale.unwrap_or(fit);
            let width = max.x - min.x;
            assert!((width - world.x * scale).abs() < 8.0, "{to:?}: {width}");
        }

        // Act, Assert: a page with nothing on it, and one that is not there.
        for page in [0, 99] {
            let empty = thumbnail(&mut ctx(), &Editor::new(), page, size, SAMPLES);
            assert!(matches!(empty, Err(ExportError::Empty)), "{page}");
        }
    }

    // ---- AC-1 bounds -------------------------------------------------------

    #[test]
    fn page_box_covers_shapes_and_background() {
        // Arrange
        let mut ed = one_rect();
        let shape = bounds_of(&ed, Content::Page(0));
        assert!(ed.set_background(Some(background())));

        // Act
        let page = bounds_of(&ed, Content::Page(0));
        let (_, calls) = rendered(&ed, Content::Page(0), Backdrop::Canvas);

        // Assert: the picture is `(-50, -20)..(30, 40)`, the rectangle below
        // and to the right of it.
        assert!(shape.min.x > 30.0 && shape.min.y > 40.0, "{shape:?}");
        assert_eq!(page.min, Vec2::new(-50.0, -20.0));
        assert_eq!(page.max, shape.max);
        assert!(creates_texture(&calls), "the picture is drawn");
    }

    #[test]
    fn plan_adds_the_margin_at_two_pixels_per_unit() {
        // Act
        let whole = planned(sized(100.0, 50.0));
        let fraction = planned(sized(100.25, 50.0));

        // Assert: 32 units on each side; a part of a pixel takes a whole one.
        assert_eq!(whole.world.min, Vec2::new(-22.0, -12.0));
        assert_eq!(whole.world.max, Vec2::new(142.0, 102.0));
        assert!(approx_eq(whole.scale, 2.0, 1e-6));
        assert_eq!(whole.size, (328, 228));
        assert!(!whole.scaled_down);
        assert_eq!(fraction.size, (329, 228));
    }

    #[test]
    fn empty_page_is_refused() {
        // Arrange: nothing drawn, nothing selected, pages that do not exist.
        let ed = Editor::new();
        let mut ctx = ctx();
        ctx.gpu_mut().take_calls();
        let contents = [
            Content::Page(0),
            Content::Page(3),
            Content::Page(usize::MAX),
            Content::Selection,
        ];

        for content in contents {
            // Act
            let result = render(&mut ctx, &ed, content, Backdrop::Canvas, SAMPLES);

            // Assert
            assert_eq!(content_box(&ed, content), None, "{content:?}");
            assert!(matches!(result, Err(ExportError::Empty)), "{content:?}");
        }
        assert!(ctx.gpu_mut().take_calls().is_empty());
    }

    #[test]
    fn selection_image_holds_only_the_selected_shapes() {
        // Arrange: two rectangles over a picture, the first one selected by
        // a click on its top edge.
        let alone = one_rect();
        let mut ed = one_rect();
        draw_rect(&mut ed, (400.0, 400.0), (500.0, 500.0));
        assert!(ed.set_background(Some(background())));
        ed.apply(Command::SetTool(Tool::Select));
        let edge = Vec2::new(150.0, 100.0);
        click(&mut ed, edge, edge);
        assert_eq!(ed.selection().len(), 1, "the click selects one shape");

        // Act
        let selected = rendered(&ed, Content::Selection, Backdrop::Canvas);

        // Assert: the same image as a page with that rectangle alone.
        assert_eq!(content_box(&ed, Content::Selection), ed.selection_bounds());
        assert_eq!(
            selected,
            rendered(&alone, Content::Page(0), Backdrop::Canvas)
        );
        assert!(!creates_texture(&selected.1), "no picture");
    }

    // ---- AC-2 independent of the view --------------------------------------

    #[test]
    fn image_ignores_the_camera() {
        // Arrange: the same page through two views.
        let mut ed = one_rect();
        assert!(ed.set_background(Some(background())));
        let mut moved = ed.clone();
        moved.handle(InputEvent::Resize {
            size: Vec2::new(1920.0, 1080.0),
        });
        moved.apply(Command::FitView);
        assert_ne!(ed.camera().offset(), moved.camera().offset());
        assert!(!approx_eq(ed.camera().zoom(), moved.camera().zoom(), 1e-3));

        // Act
        let first = rendered(&ed, Content::Page(0), Backdrop::Canvas);
        let second = rendered(&moved, Content::Page(0), Backdrop::Canvas);

        // Assert
        assert_eq!(first, second);
    }

    // ---- AC-3 size limit ---------------------------------------------------

    #[test]
    fn large_page_is_scaled_to_the_limit() {
        // Act: 4000 × 4000 px is the limit; 5064 × 4064 units is over it.
        let exact = planned(sized(1936.0, 1936.0));
        let over = planned(sized(5000.0, 4000.0));

        // Assert
        assert_eq!(exact.size, (4000, 4000));
        assert!(!exact.scaled_down);
        assert!(over.scaled_down);
        assert_eq!(over.size, (4465, 3583));
        assert!(approx_eq(over.scale, 0.881_73, 1e-4), "{}", over.scale);
        assert!(u64::from(over.size.0) * u64::from(over.size.1) <= MAX_PIXELS);
        assert_eq!(over.world.min, Vec2::new(-22.0, -12.0));
    }

    #[test]
    fn long_page_is_scaled_to_the_side_limit() {
        // Act: 4096 units with the margin are 8192 px.
        let exact = planned(sized(4032.0, 0.0));
        let wide = planned(sized(100_000.0, 100.0));
        let tall = planned(sized(100.0, 100_000.0));
        let line = planned(sized(1.0e9, 0.0));

        // Assert
        assert_eq!(exact.size, (MAX_SIDE_PX, 128));
        assert!(!exact.scaled_down);
        for (long, short) in [wide.size, (tall.size.1, tall.size.0)] {
            assert!((MAX_SIDE_PX - 1..=MAX_SIDE_PX).contains(&long), "{long}");
            assert_eq!(short, 13);
        }
        assert!(wide.scaled_down && tall.scaled_down && line.scaled_down);
        assert!(line.size.0 <= MAX_SIDE_PX);
        assert_eq!(line.size.1, 1, "a side is never empty");
    }

    #[test]
    fn huge_page_is_not_cropped_by_the_zoom_limit() {
        // Arrange: two rectangles so far apart that the scale is under the
        // smallest zoom of the camera.
        let mut ed = one_rect();
        draw_rect(&mut ed, (400_000.0, 100.0), (400_100.0, 200.0));
        let world = planned(bounds_of(&ed, Content::Page(0))).world;

        // Act
        let (image, calls) = rendered(&ed, Content::Page(0), Backdrop::Canvas);

        // Assert: the view holds the whole box at the smallest zoom, and
        // both rectangles are inside it.
        let commands = only_pass(&calls);
        let (view, _) = pass_of(commands);
        let drawn = drawn_box(commands);
        assert!(image.scaled_down);
        assert!(view.width >= (world.max.x - world.min.x) * 0.05 - 0.1);
        assert!(view.height >= (world.max.y - world.min.y) * 0.05 - 0.1);
        assert!(drawn.min.x >= 0.0 && drawn.min.x < 0.01 * view.width);
        assert!(drawn.max.x <= view.width && drawn.max.x > 0.99 * view.width);
        assert!(drawn.min.y >= 0.0 && drawn.max.y <= view.height);
    }

    #[test]
    fn plan_refuses_a_box_that_is_not_finite() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut min = sized(1.0, 1.0);
            min.min.x = bad;
            let mut max = sized(1.0, 1.0);
            max.max.y = bad;

            assert_eq!(plan(min), None, "{bad}");
            assert_eq!(plan(max), None, "{bad}");
        }
    }

    // ---- AC-4 background ---------------------------------------------------

    #[test]
    fn transparent_background_keeps_alpha() {
        // Arrange
        let ed = one_rect();
        let size = planned(bounds_of(&ed, Content::Page(0))).size;

        // Act: the recording target reads back as transparent black.
        let (canvas, canvas_calls) = rendered(&ed, Content::Page(0), Backdrop::Canvas);
        let (clear, clear_calls) = rendered(&ed, Content::Page(0), Backdrop::Transparent);

        // Assert
        let bytes = size.0 as usize * size.1 as usize * 4;
        for image in [&canvas, &clear] {
            assert_eq!((image.size, image.scaled_down), (size, false));
            assert_eq!(image.rgba.len(), bytes);
        }
        assert!(canvas.rgba.iter().skip(3).step_by(4).all(|a| *a == 255));
        assert!(clear.rgba.iter().all(|byte| *byte == 0));
        assert_eq!(
            pass_of(only_pass(&canvas_calls)).1,
            Some(hex_color(theme::CANVAS))
        );
        assert_eq!(
            pass_of(only_pass(&clear_calls)).1,
            Some(Color::from_rgba(0, 0, 0, 0))
        );
        let targets: Vec<TargetDesc> = clear_calls
            .iter()
            .filter_map(|call| match call {
                GpuCall::CreateTarget { desc, .. } => Some(*desc),
                _ => None,
            })
            .collect();
        assert_eq!(
            targets,
            [TargetDesc {
                width: size.0,
                height: size.1,
                samples: SAMPLES,
                filter: Filter::Linear,
            }]
        );
    }

    /// T252 AC-5: an export never shows the paper of an image that waits.
    #[test]
    fn export_has_an_image_that_is_not_ready() {
        for dark in [false, true] {
            // Arrange
            let mut ed = Editor::new();
            assert!(ed.set_background(Some(background().with_dark(dark))));
            let mut ctx = ctx();
            ctx.set_decode_ahead(true);
            assert!(!ctx.background_ready(ed.background()));
            ctx.gpu_mut().take_calls();

            // Act
            let image = render(&mut ctx, &ed, Content::Page(0), Backdrop::Canvas, SAMPLES);

            // Assert: the image is drawn, and its texture is not kept.
            assert!(image.is_ok());
            let calls = ctx.gpu_mut().take_calls();
            assert!(creates_texture(&calls));
            let draws: Vec<bool> = only_pass(&calls)
                .iter()
                .filter_map(|command| match command {
                    GpuCommand::Draw { texture, .. } => Some(texture.is_some()),
                    _ => None,
                })
                .collect();
            assert_eq!(draws, [true]);
            assert_eq!(ctx.background_count(), 0);
        }
    }

    // ---- AC-5 any page -----------------------------------------------------

    #[test]
    fn other_page_leaves_the_editor_unchanged() {
        // Arrange: page 1 holds one rectangle, page 2 is shown.
        let alone = one_rect();
        let mut ed = one_rect();
        ed.apply(Command::GoToPage(1));
        draw_rect(&mut ed, (10.0, 10.0), (700.0, 500.0));
        let before = ed.clone();

        // Act
        let other = rendered(&ed, Content::Page(0), Backdrop::Canvas);

        // Assert
        assert_eq!(other, rendered(&alone, Content::Page(0), Backdrop::Canvas));
        assert_eq!(ed, before);
        assert_eq!(ed.page(), 1);
        assert_eq!(ed.camera(), before.camera());
        assert_eq!(ed.document_revision(), before.document_revision());
        assert_eq!(ed.can_undo(), before.can_undo());
    }
}
