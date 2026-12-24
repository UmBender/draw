//! Background image layer integration tests (T228, ADR-T228-1):
//! `.draw` file round-trips, editor snapshots, GPU command ordering, headless
//! GL rendering orientation, and PNG export pipeline.

use draw::core::background::{BackgroundImage, encode_base64};
use draw::core::camera::Camera;
use draw::core::command::{Command, Tool};
use draw::core::document::ShapeId;
use draw::core::editor::Editor;
use draw::core::file::DocFile;
use draw::core::geom::Vec2;
use draw::core::input::{InputEvent, Modifiers, PointerButton};
use draw::core::palette::ColorId;
use draw::core::shape::{Shape, Style};
use draw::core::snapshot::Snapshot;
use draw::shell::page_images::PageImages;
use draw::shell::recording::{GpuCall, RecordingGpu};
use draw::shell::render_ctx::RenderCtx;
use draw::shell::retained::RetainedScene;
use draw_gfx::gpu::{Command as GpuCommand, Filter, Gpu, TargetDesc, View};

fn encode_rgba_png(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .unwrap_or_else(|err| panic!("png header: {err}"));
        writer
            .write_image_data(pixels)
            .unwrap_or_else(|err| panic!("png data: {err}"));
        writer
            .finish()
            .unwrap_or_else(|err| panic!("png finish: {err}"));
    }
    bytes
}

fn solid_bg(width: u32, height: u32, origin: Vec2, scale: f32, rgba: [u8; 4]) -> BackgroundImage {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        pixels.extend_from_slice(&rgba);
    }
    BackgroundImage::from_png(encode_rgba_png(width, height, &pixels), origin, scale)
        .unwrap_or_else(|err| panic!("solid_bg: {err}"))
}

fn sample_rect(x0: f32, y0: f32, x1: f32, y1: f32, fill: Option<ColorId>) -> Shape {
    Shape::Rect {
        a: Vec2::new(x0, y0),
        b: Vec2::new(x1, y1),
        style: Style {
            color: ColorId::INK,
            width: 2.0,
        },
        fill,
        label: None,
        text: None,
    }
}

fn load_file(text: &str) -> Editor {
    let file = DocFile::parse(text).unwrap_or_else(|err| panic!("parse failed: {err}"));
    let mut ed = Editor::new();
    ed.apply_file(file);
    ed
}

fn draw_rect(ed: &mut Editor, from: Vec2, to: Vec2) {
    ed.apply(Command::SetTool(Tool::Rect));
    ed.handle(InputEvent::PointerDown {
        pos: from,
        button: PointerButton::Left,
        mods: Modifiers::NONE,
    });
    ed.handle(InputEvent::PointerMove {
        pos: to,
        mods: Modifiers::NONE,
    });
    ed.handle(InputEvent::PointerUp {
        pos: to,
        button: PointerButton::Left,
        mods: Modifiers::NONE,
    });
}

fn replace_background_line(text: &str, replacement: &str) -> String {
    let mut replaced = false;
    let mut out = String::with_capacity(text.len() + replacement.len());
    for line in text.lines() {
        if line.starts_with("background ") {
            out.push_str(replacement);
            replaced = true;
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    assert!(replaced, "no background line in:\n{text}");
    out
}

// ---- AC-3: `.draw` file format and snapshots -------------------------------

#[test]
fn draw_file_with_background_round_trips_canonically() {
    // Arrange
    let mut ed = Editor::new();
    let bg0 = solid_bg(3, 2, Vec2::new(12.5, -4.0), 1.5, [240, 230, 220, 255]);
    let bg2 = solid_bg(2, 4, Vec2::ZERO, 2.0, [40, 90, 140, 255]);
    assert!(ed.set_background(Some(bg0.clone())));
    draw_rect(&mut ed, Vec2::new(10.0, 10.0), Vec2::new(50.0, 40.0));

    ed.apply(Command::GoToPage(2));
    assert!(ed.set_background(Some(bg2.clone())));

    // Act
    let text = ed.file().to_text();
    let mut loaded = load_file(&text);

    // Assert
    assert!(text.starts_with("draw-file 1\n"), "{text}");
    assert!(text.contains("\nbackground "), "{text}");
    assert_eq!(loaded.page(), 2);
    assert_eq!(loaded.background(), Some(&bg2));
    loaded.apply(Command::GoToPage(0));
    assert_eq!(loaded.document().len(), 1);
    assert_eq!(loaded.background(), Some(&bg0));
    loaded.apply(Command::GoToPage(2));
    assert_eq!(loaded.file().to_text(), text);
}

#[test]
fn draw_file_without_background_omits_background_record() {
    // Arrange
    let mut ed = Editor::new();
    draw_rect(&mut ed, Vec2::new(10.0, 10.0), Vec2::new(60.0, 50.0));

    // Act
    let text = ed.file().to_text();

    // Assert
    assert!(text.starts_with("draw-file 1\n"), "{text}");
    assert!(!text.contains("background"), "{text}");
}

#[test]
fn draw_file_page_with_only_background_is_saved_and_reloaded() {
    // Arrange: page 0 empty, page 3 has ONLY a background and zero shapes
    let mut ed = Editor::new();
    let bg = solid_bg(4, 3, Vec2::new(1.0, 2.0), 1.0, [90, 180, 60, 255]);
    ed.apply(Command::GoToPage(3));
    ed.load_background(bg.clone());
    ed.apply(Command::GoToPage(0));

    // Act
    let text = ed.file().to_text();
    let mut loaded = load_file(&text);

    // Assert
    assert_eq!(loaded.page(), 0);
    assert_eq!(loaded.background(), None);
    loaded.apply(Command::GoToPage(3));
    assert!(loaded.document().is_empty());
    assert_eq!(loaded.background(), Some(&bg));
}

#[test]
fn draw_file_with_corrupt_background_is_refused() {
    // Arrange: build a valid file with a background line
    let mut ed = Editor::new();
    let bg = solid_bg(2, 2, Vec2::ZERO, 1.0, [10, 20, 30, 255]);
    ed.load_background(bg.clone());
    let valid = ed.file().to_text();
    let valid_b64 = encode_base64(bg.png_bytes());

    let bad_lines = [
        "background 0.0 0.0 1.0 1 !!!not-base64!!!".to_owned(),
        format!("background 0.0 0.0 1.0 1 {}", encode_base64(b"not a png")),
        format!("background 0.0 0.0 0.0 1 {valid_b64}"),
        format!("background NaN 0.0 1.0 1 {valid_b64}"),
        format!("background 0.0 0.0 1.0 2 {valid_b64}"),
    ];

    for bad_line in bad_lines {
        let mutated = replace_background_line(&valid, &bad_line);
        assert!(
            DocFile::parse(&mutated).is_err(),
            "expected refusal for {bad_line}"
        );
    }
}

#[test]
fn snapshot_with_background_and_undo_history_round_trips() {
    // Arrange: undo stack has None -> bg1, redo stack has bg1 -> bg2, page 2 has bg2
    let mut ed = Editor::new();
    let bg1 = solid_bg(2, 2, Vec2::ZERO, 1.0, [255, 0, 0, 255]);
    let bg2 = solid_bg(3, 1, Vec2::new(4.0, 5.0), 2.0, [0, 0, 255, 255]);
    assert!(ed.set_background(Some(bg1.clone())));
    assert!(ed.set_background(Some(bg2.clone())));
    assert!(ed.apply(Command::Undo));
    ed.apply(Command::GoToPage(2));
    ed.load_background(bg2.clone());
    ed.apply(Command::GoToPage(0));

    // Act
    let text = ed.snapshot().to_text();
    let parsed = Snapshot::parse(&text).unwrap_or_else(|err| panic!("snapshot parse: {err}"));
    let mut restored = Editor::from_snapshot(parsed);

    // Assert
    assert_eq!(restored, ed);
    assert_eq!(restored.snapshot().to_text(), text);
    assert_eq!(restored.background(), Some(&bg1));
    assert!(restored.apply(Command::Redo));
    assert_eq!(restored.background(), Some(&bg2));
    assert!(restored.apply(Command::Undo));
    assert_eq!(restored.background(), Some(&bg1));
    assert!(restored.apply(Command::Undo));
    assert_eq!(restored.background(), None);
}

// ---- AC-4: GPU rendering command order and GL readback ---------------------

#[test]
fn render_draws_background_before_shapes_in_document_pass() {
    // Arrange
    let mut ctx = RenderCtx::new(RecordingGpu::new());
    let target = ctx
        .gpu_mut()
        .create_target(TargetDesc {
            width: 64,
            height: 64,
            samples: 1,
            filter: Filter::Nearest,
        })
        .unwrap_or_else(|err| panic!("target: {err}"));
    let bg = solid_bg(4, 4, Vec2::ZERO, 1.0, [200, 100, 50, 255]);
    let shape = sample_rect(10.0, 10.0, 30.0, 30.0, Some(ColorId::INK));
    let view = View {
        width: 64.0,
        height: 64.0,
    };
    let cam = Camera::default();

    // Act: frame 1 draws background then shapes
    ctx.render_to(&target, view, None, |ctx| {
        ctx.draw_background(Some(&bg), &cam);
        ctx.draw_shapes(std::iter::once(&shape), &cam, Vec2::new(64.0, 64.0));
    });

    // Assert: texture created once with Filter::Linear, textured draw precedes shape draw
    let mut created_textures = Vec::new();
    let mut submit_commands = Vec::new();
    for call in ctx.gpu().calls() {
        match call {
            GpuCall::CreateTexture { handle, desc } => created_textures.push((*handle, *desc)),
            GpuCall::Submit { commands } => submit_commands.push(commands.clone()),
            GpuCall::CreateBuffer { .. }
            | GpuCall::WriteTexture { .. }
            | GpuCall::CreateTarget { .. }
            | GpuCall::Pipeline { .. }
            | GpuCall::SetFilter { .. }
            | GpuCall::ReadTexture { .. } => {}
        }
    }
    assert_eq!(created_textures.len(), 1);
    let (bg_tex, desc) = created_textures[0];
    assert_eq!(desc.width, 4);
    assert_eq!(desc.height, 4);
    assert_eq!(desc.filter, Filter::Linear);

    let draws = &submit_commands[0];
    let bg_draw_pos = draws.iter().position(|cmd| {
        matches!(
            cmd,
            GpuCommand::Draw {
                texture: Some(tex),
                ..
            } if *tex == bg_tex
        )
    });
    let shape_draw_pos = draws
        .iter()
        .position(|cmd| matches!(cmd, GpuCommand::Draw { texture: None, .. }));
    assert!(bg_draw_pos.is_some() && shape_draw_pos.is_some());
    assert!(bg_draw_pos < shape_draw_pos, "{draws:?}");

    // Act: frame 2 pans camera and draws world-space background; no second upload
    let panned = Camera::new(Vec2::new(5.0, 5.0), 2.0);
    ctx.render_to(&target, view, None, |ctx| {
        ctx.draw_background_world(Some(&bg), &panned);
    });
    let total_texture_uploads = ctx
        .gpu()
        .calls()
        .iter()
        .filter(|call| matches!(call, GpuCall::CreateTexture { .. }))
        .count();
    assert_eq!(total_texture_uploads, 1);
}

#[cfg(target_os = "linux")]
fn two_tone_bg_64() -> BackgroundImage {
    // Top half (y < 32): solid green; bottom half (y >= 32): solid blue.
    let mut pixels = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64u32 {
        let color: [u8; 4] = if y < 32 {
            [0, 255, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        for _ in 0..64u32 {
            pixels.extend_from_slice(&color);
        }
    }
    BackgroundImage::from_png(encode_rgba_png(64, 64, &pixels), Vec2::ZERO, 1.0)
        .unwrap_or_else(|err| panic!("two_tone_bg_64: {err}"))
}

#[cfg(target_os = "linux")]
fn pixel_top_down(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * width + x) * 4) as usize;
    [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
}

#[cfg(target_os = "linux")]
#[test]
fn gl_background_texture_renders_under_shape_and_reads_back() {
    use draw::core::palette::Rgba;
    use draw::shell::export;
    use draw_gfx::gpu::Color as GfxColor;
    use draw_gfx::gpu::gl::GlGpu;
    use draw_sys::egl::EglContext;

    // Arrange
    let egl = EglContext::headless(64, 64).unwrap_or_else(|err| panic!("egl: {err}"));
    let gpu = GlGpu::new(egl, (64, 64)).unwrap_or_else(|err| panic!("gl: {err}"));
    let mut ctx = RenderCtx::new(gpu);
    let target = ctx
        .gpu_mut()
        .create_target(TargetDesc {
            width: 64,
            height: 64,
            samples: 1,
            filter: Filter::Nearest,
        })
        .unwrap_or_else(|err| panic!("target: {err}"));
    let bg = two_tone_bg_64();
    let shape = sample_rect(16.0, 16.0, 48.0, 48.0, Some(ColorId::INK));
    let cam = Camera::default();

    // Act
    ctx.render_to(
        &target,
        View {
            width: 64.0,
            height: 64.0,
        },
        Some(GfxColor::rgba(0.0, 0.0, 0.0, 1.0)),
        |ctx| {
            ctx.draw_background(Some(&bg), &cam);
            ctx.draw_shapes(std::iter::once(&shape), &cam, Vec2::new(64.0, 64.0));
        },
    );
    let tex = ctx.gpu_mut().target_texture(&target);
    let raw = ctx
        .gpu_mut()
        .read_texture(&tex)
        .unwrap_or_else(|err| panic!("read_texture: {err}"));
    let top_down = export::view_pixels(&raw, (64, 64), (64, 64), 0)
        .unwrap_or_else(|err| panic!("view_pixels: {err}"));

    // Assert: top is green, bottom is blue, center is the shape's ink fill on top
    assert_eq!(pixel_top_down(&top_down, 64, 8, 8), [0, 255, 0, 255]);
    assert_eq!(pixel_top_down(&top_down, 64, 8, 56), [0, 0, 255, 255]);
    let ink = Rgba::from_hex(draw::theme::INK);
    let center = pixel_top_down(&top_down, 64, 32, 32);
    assert!(center[0].abs_diff(ink.r) <= 1, "{center:?} vs {ink:?}");
    assert!(center[1].abs_diff(ink.g) <= 1, "{center:?} vs {ink:?}");
    assert!(center[2].abs_diff(ink.b) <= 1, "{center:?} vs {ink:?}");
    assert_eq!(center[3], 255);
}

// ---- T256: images that are shapes -------------------------------------------

/// A green image between two filled rectangles, each over the one before.
fn rect_image_rect() -> [Shape; 3] {
    let green = solid_bg(4, 4, Vec2::ZERO, 1.0, [0, 255, 0, 255]);
    [
        sample_rect(2.0, 2.0, 40.0, 40.0, Some(ColorId::INK)),
        Shape::Image {
            a: Vec2::new(20.0, 20.0),
            b: Vec2::new(60.0, 60.0),
            data: green.data().clone(),
            crop: draw::core::image::Crop::FULL,
            dark: false,
            source: None,
        },
        sample_rect(44.0, 44.0, 62.0, 62.0, Some(ColorId::INK)),
    ]
}

/// Draws `shapes` with one of the renderers.
fn draw_with<G: Gpu>(ctx: &mut RenderCtx<G>, shapes: &[Shape], retained: bool) {
    let (camera, port) = (Camera::default(), Vec2::new(64.0, 64.0));
    if retained {
        let items: Vec<(ShapeId, &Shape)> = (1..).map(ShapeId).zip(shapes).collect();
        RetainedScene::new().draw(ctx, &items, &[], &camera, port);
    } else {
        ctx.draw_shapes(shapes, &camera, port);
    }
}

/// Whether each draw of `calls` has a texture.
fn textured(calls: &[GpuCall]) -> Vec<bool> {
    let mut found = Vec::new();
    for call in calls {
        if let GpuCall::Submit { commands } = call {
            found.extend(commands.iter().filter_map(|command| match command {
                GpuCommand::Draw { texture, .. } => Some(texture.is_some()),
                GpuCommand::BeginPass { .. } | GpuCommand::SetCamera(_) | GpuCommand::EndPass => {
                    None
                }
            }));
        }
    }
    found
}

#[test]
fn image_is_drawn_in_order() {
    for retained in [false, true] {
        let mut ctx = RenderCtx::new(RecordingGpu::new());
        draw_with(&mut ctx, &rect_image_rect(), retained);
        let mut order = textured(&ctx.gpu_mut().take_calls());
        assert_eq!(order.iter().filter(|textured| **textured).count(), 1);
        order.dedup();
        assert_eq!(order, [false, true, false], "retained: {retained}");
    }
    #[cfg(target_os = "linux")]
    gl_image_is_drawn_in_order();
}

#[cfg(target_os = "linux")]
fn gl_ctx() -> RenderCtx<draw_gfx::gpu::gl::GlGpu<draw_sys::egl::EglContext>> {
    let egl =
        draw_sys::egl::EglContext::headless(64, 64).unwrap_or_else(|err| panic!("egl: {err}"));
    let gpu =
        draw_gfx::gpu::gl::GlGpu::new(egl, (64, 64)).unwrap_or_else(|err| panic!("gl: {err}"));
    RenderCtx::new(gpu)
}

#[cfg(target_os = "linux")]
fn assert_near(got: [u8; 4], wanted: [u8; 4], what: &str) {
    let near = got.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1);
    assert!(near, "{what}: {got:?} is not {wanted:?}");
}

#[cfg(target_os = "linux")]
fn gl_image_is_drawn_in_order() {
    let ink = draw::core::palette::Rgba::from_hex(draw::theme::INK);
    let ink = [ink.r, ink.g, ink.b, 255];
    for retained in [false, true] {
        let mut ctx = gl_ctx();
        let target = ctx
            .gpu_mut()
            .create_target(TargetDesc {
                width: 64,
                height: 64,
                samples: 1,
                filter: Filter::Nearest,
            })
            .unwrap_or_else(|err| panic!("target: {err}"));
        let view = View {
            width: 64.0,
            height: 64.0,
        };
        let black = draw_gfx::gpu::Color::rgba(0.0, 0.0, 0.0, 1.0);
        ctx.render_to(&target, view, Some(black), |ctx| {
            draw_with(ctx, &rect_image_rect(), retained);
        });
        let texture = ctx.gpu_mut().target_texture(&target);
        let raw = ctx
            .gpu_mut()
            .read_texture(&texture)
            .unwrap_or_else(|err| panic!("read_texture: {err}"));
        let pixels = draw::shell::export::view_pixels(&raw, (64, 64), (64, 64), 0)
            .unwrap_or_else(|err| panic!("view_pixels: {err}"));
        for (at, wanted) in [(10, ink), (30, [0, 255, 0, 255]), (52, ink)] {
            assert_near(pixel_top_down(&pixels, 64, at, at), wanted, "in order");
        }
    }
}

/// T256 AC-3.
#[test]
fn image_pan_uploads_nothing() {
    // Arrange: a background, two images and a rectangle.
    let mut ed = Editor::new();
    draw_rect(&mut ed, Vec2::new(10.0, 10.0), Vec2::new(50.0, 40.0));
    for grey in [10, 20, 30] {
        let image = solid_bg(4, 4, Vec2::ZERO, 10.0, [grey, grey, grey, 255]);
        assert!(ed.set_background(Some(image)));
        if grey < 30 {
            assert!(ed.background_to_image());
        }
    }
    let port = Vec2::new(64.0, 64.0);
    for (ahead, retained) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut ctx = RenderCtx::new(RecordingGpu::new());
        ctx.set_decode_ahead(ahead);
        let mut images = PageImages::new();
        for _ in 0..10_000 {
            if !ahead || images.step(&mut ctx, &ed, None).wake.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let mut scene = RetainedScene::new();
        let mut frame = |ctx: &mut RenderCtx<RecordingGpu>, camera: Camera| {
            let doc = ed.document();
            ctx.keep_images(doc);
            if retained {
                ctx.draw_background_world(doc.background(), &camera);
                let shapes: Vec<_> = doc.shapes().collect();
                scene.draw(ctx, &shapes, &[], &camera, port);
            } else {
                ctx.draw_background(doc.background(), &camera);
                ctx.draw_shapes(doc.shapes().map(|(_, shape)| shape), &camera, port);
            }
            ctx.gpu_mut().take_calls()
        };
        frame(&mut ctx, Camera::default());

        for (x, zoom) in [(1.0, 1.0), (5.0, 1.0), (5.0, 1.01), (0.0, 1.0)] {
            // Act
            let calls = frame(&mut ctx, Camera::new(Vec2::new(x, 2.0), zoom));

            // Assert
            assert!(
                !calls.iter().any(|call| matches!(
                    call,
                    GpuCall::CreateTexture { .. }
                        | GpuCall::WriteTexture { .. }
                        | GpuCall::CreateBuffer { .. }
                )),
                "ahead: {ahead}, retained: {retained}"
            );
            let drawn = textured(&calls).into_iter().filter(|textured| *textured);
            assert_eq!(drawn.count(), 3, "the background and both images");
        }
    }
}

/// T256 AC-4.
#[cfg(target_os = "linux")]
#[test]
fn image_is_in_the_exported_png() {
    use draw::core::background::dark_pixel;
    use draw::shell::page_image::{Backdrop, Content, render};

    // Arrange: red and blue halves, cropped to the blue one, over dark paper.
    let (red, blue, green) = ([255, 0, 0, 255], [0, 0, 255, 255], [0, 255, 0, 255]);
    let halves = [red, red, blue, blue, red, red, blue, blue].concat();
    let halves = BackgroundImage::from_png(encode_rgba_png(4, 2, &halves), Vec2::ZERO, 8.0)
        .unwrap_or_else(|err| panic!("{err}"));
    let mut ed = Editor::new();
    for image in [
        halves,
        solid_bg(64, 64, Vec2::ZERO, 1.0, green).with_dark(true),
    ] {
        assert!(ed.set_background(Some(image)));
        assert!(ed.background_to_image());
    }
    let text = ed.file().to_text();
    let whole = " 32.0 16.0 0.0 0.0 1.0 1.0 ";
    assert_eq!(text.matches(whole).count(), 1, "{text}");
    let mut ed = load_file(&text.replace(whole, " 32.0 16.0 0.5 0.0 1.0 1.0 "));
    ed.apply(Command::UnlockAll);
    ed.apply(Command::SelectAll);
    assert_eq!(ed.selection().len(), 2);

    for ahead in [false, true] {
        for content in [Content::Page(0), Content::Selection] {
            let mut ctx = gl_ctx();
            ctx.set_decode_ahead(ahead);

            // Act: 64 px of margin, then two pixels per unit.
            let image = render(&mut ctx, &ed, content, Backdrop::Canvas, 1)
                .unwrap_or_else(|err| panic!("{err}"));

            // Assert: x = 84 is red without the crop, and far enough from the
            // edge of the crop for the linear filter to read blue only.
            assert_eq!(image.size, (256, 256));
            for (x, y, wanted) in [
                (84, 80, blue),
                (120, 80, blue),
                (160, 80, dark_pixel(green)),
                (80, 160, dark_pixel(green)),
            ] {
                let got = pixel_top_down(&image.rgba, 256, x, y);
                assert_near(got, wanted, &format!("({x}, {y}), ahead: {ahead}"));
            }
            assert_eq!(ctx.background_count(), 0, "no texture is kept");
        }
    }
}

// ---- AC-6: PNG export pipeline includes background under shapes ------------

/// T252 AC-5.
#[cfg(target_os = "linux")]
#[test]
fn dark_paper_is_in_the_exported_image() {
    use draw::core::background::dark_pixel;
    use draw::shell::page_image::{Backdrop, Content, render};
    use draw_gfx::gpu::gl::GlGpu;
    use draw_sys::egl::EglContext;

    for ahead in [false, true] {
        // Arrange
        let egl = EglContext::headless(64, 64).unwrap_or_else(|err| panic!("egl: {err}"));
        let gpu = GlGpu::new(egl, (64, 64)).unwrap_or_else(|err| panic!("gl: {err}"));
        let mut ctx = RenderCtx::new(gpu);
        ctx.set_decode_ahead(ahead);
        let mut ed = Editor::new();
        ed.load_background(two_tone_bg_64().with_dark(true));

        // Act: 64 px of margin, then two pixels per unit.
        let image = render(&mut ctx, &ed, Content::Page(0), Backdrop::Canvas, 1)
            .unwrap_or_else(|err| panic!("{err}"));

        // Assert
        assert_eq!(image.size, (256, 256));
        for (y, light) in [(96, [0, 255, 0, 255]), (160, [0, 0, 255, 255])] {
            let (got, dark) = (pixel_top_down(&image.rgba, 256, 128, y), dark_pixel(light));
            let near = got.iter().zip(dark).all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(near, "{got:?} is not {dark:?}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn png_export_pipeline_encodes_background_under_shapes() {
    use draw::core::palette::Rgba;
    use draw::shell::export;
    use draw_gfx::gpu::Color as GfxColor;
    use draw_gfx::gpu::gl::GlGpu;
    use draw_sys::egl::EglContext;

    // Arrange: render background + shape, then run export::view_pixels + export::encode_png
    let egl = EglContext::headless(64, 64).unwrap_or_else(|err| panic!("egl: {err}"));
    let gpu = GlGpu::new(egl, (64, 64)).unwrap_or_else(|err| panic!("gl: {err}"));
    let mut ctx = RenderCtx::new(gpu);
    let target = ctx
        .gpu_mut()
        .create_target(TargetDesc {
            width: 64,
            height: 64,
            samples: 1,
            filter: Filter::Nearest,
        })
        .unwrap_or_else(|err| panic!("target: {err}"));
    let bg = two_tone_bg_64();
    let shape = sample_rect(16.0, 16.0, 48.0, 48.0, Some(ColorId::INK));
    let cam = Camera::default();

    // Act
    ctx.render_to(
        &target,
        View {
            width: 64.0,
            height: 64.0,
        },
        Some(GfxColor::rgba(0.0, 0.0, 0.0, 1.0)),
        |ctx| {
            ctx.draw_background(Some(&bg), &cam);
            ctx.draw_shapes(std::iter::once(&shape), &cam, Vec2::new(64.0, 64.0));
        },
    );
    let tex = ctx.gpu_mut().target_texture(&target);
    let raw = ctx
        .gpu_mut()
        .read_texture(&tex)
        .unwrap_or_else(|err| panic!("read_texture: {err}"));
    let view = export::view_pixels(&raw, (64, 64), (64, 64), 0)
        .unwrap_or_else(|err| panic!("view_pixels: {err}"));
    let png_bytes =
        export::encode_png(64, 64, &view).unwrap_or_else(|err| panic!("encode_png: {err}"));

    // Assert: decoded exported PNG preserves background top/bottom and shape on top
    let decoded = BackgroundImage::from_png(png_bytes, Vec2::ZERO, 1.0)
        .unwrap_or_else(|err| panic!("decode exported png: {err}"));
    assert_eq!(decoded.width(), 64);
    assert_eq!(decoded.height(), 64);
    let decoded = decoded.decode().unwrap_or_else(|err| panic!("{err}")).rgba;
    assert_eq!(pixel_top_down(&decoded, 64, 8, 8), [0, 255, 0, 255]);
    assert_eq!(pixel_top_down(&decoded, 64, 8, 56), [0, 0, 255, 255]);
    let ink = Rgba::from_hex(draw::theme::INK);
    let center = pixel_top_down(&decoded, 64, 32, 32);
    assert!(center[0].abs_diff(ink.r) <= 1, "{center:?} vs {ink:?}");
    assert!(center[1].abs_diff(ink.g) <= 1, "{center:?} vs {ink:?}");
    assert!(center[2].abs_diff(ink.b) <= 1, "{center:?} vs {ink:?}");
}
