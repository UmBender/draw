//! Render parity between the two `Gpu` interpreters (T189 AC-3,
//! ADR-T189-1). The scenes below, rendered by the GL interpreter, are the
//! goldens in `tests/goldens/` (raw RGBA, rows as the target stores them:
//! bottom first). On Linux the GL interpreter must still render them; on
//! Windows Direct3D 11 on WARP must render the same pixels, each channel
//! within [`TOLERANCE`]. A missing golden is written by the GL test: delete
//! one to render it again. No variable rewrites them: the crates read no
//! `DRAW_` variable (ADR-T154-1).

#![cfg(any(target_os = "linux", windows))]
#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

use std::path::{Path, PathBuf};

use draw_gfx::gpu::{
    Blend, Camera, Color, Command, CommandList, Filter, Geometry, Gpu, PipelineDesc, TargetDesc,
    TextureDesc, Vertex, View,
};

/// Side of every scene's target.
const SIDE: u32 = 32;

/// Largest difference allowed in any channel of any pixel (of 255).
const TOLERANCE: u8 = 3;

/// The scenes, in the order they render.
const SCENES: [&str; 9] = [
    "opaque",
    "alpha",
    "texture_nearest",
    "texture_linear",
    "camera",
    "feathered",
    "target_in_target",
    "partial_write",
    "msaa",
];

fn vertex(x: f32, y: f32, uv: [f32; 2], color: [u8; 4]) -> Vertex {
    Vertex {
        pos: [x, y],
        uv,
        color,
    }
}

/// The rectangle `[x0, x1) × [y0, y1)` in `color`, with `uv0` at its top
/// left and `uv1` at its bottom right.
fn quad(corners: [f32; 4], uv0: [f32; 2], uv1: [f32; 2], color: [u8; 4]) -> Geometry<()> {
    let [x0, y0, x1, y1] = corners;
    Geometry::Inline {
        vertices: vec![
            vertex(x0, y0, uv0, color),
            vertex(x1, y0, [uv1[0], uv0[1]], color),
            vertex(x1, y1, uv1, color),
            vertex(x0, y1, [uv0[0], uv1[1]], color),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

/// A plain rectangle in `color`.
fn rect(corners: [f32; 4], color: [u8; 4]) -> Geometry<()> {
    quad(corners, [0.0, 0.0], [0.0, 0.0], color)
}

/// `geometry` with the buffer type of `G` (inline geometry has none).
fn inline<G: Gpu>(geometry: Geometry<()>) -> Geometry<G::Buffer> {
    match geometry {
        Geometry::Inline { vertices, indices } => Geometry::Inline { vertices, indices },
        Geometry::Buffer { .. } => unreachable!("the scenes build inline geometry"),
    }
}

fn view(side: u32) -> View {
    View {
        width: side as f32,
        height: side as f32,
    }
}

fn gray(level: f32) -> Color {
    Color::rgba(level, level, level, 1.0)
}

/// A 4×4 texture of sixteen different opaque colours.
fn checker() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(64);
    for i in 0u8..16 {
        rgba.extend_from_slice(&[i * 16, 255 - i * 16, (i % 4) * 80, 255]);
    }
    rgba
}

fn target<G: Gpu>(gpu: &mut G, side: u32, samples: u8) -> G::Target {
    gpu.create_target(TargetDesc {
        width: side,
        height: side,
        samples,
        filter: Filter::Nearest,
    })
    .unwrap()
}

fn begin<G: Gpu>(list: &mut CommandList<G>, target: &G::Target, side: u32, clear: Option<Color>) {
    list.push(Command::BeginPass {
        target: Some(target.clone()),
        view: view(side),
        clear,
    });
}

fn draw<G: Gpu>(
    list: &mut CommandList<G>,
    pipeline: G::Pipeline,
    texture: Option<G::Texture>,
    geometry: Geometry<G::Buffer>,
) {
    list.push(Command::Draw {
        pipeline,
        texture,
        geometry,
    });
}

/// Submits `list` and reads back the texture of `target`.
fn finish<G: Gpu>(gpu: &mut G, list: &CommandList<G>, target: &G::Target) -> Vec<u8> {
    gpu.submit(list).unwrap();
    let texture = gpu.target_texture(target);
    gpu.read_texture(&texture).unwrap()
}

/// Renders the scene `name` into a `SIDE × SIDE` target and reads it back.
/// One arm per scene, read as a table.
#[allow(clippy::too_many_lines)]
fn render<G: Gpu>(gpu: &mut G, name: &str) -> Vec<u8> {
    let opaque = gpu.pipeline(PipelineDesc {
        blend: Blend::Opaque,
    });
    let alpha = gpu.pipeline(PipelineDesc {
        blend: Blend::Alpha,
    });
    let feathered = gpu.pipeline(PipelineDesc {
        blend: Blend::AlphaFeathered,
    });
    let out = target(gpu, SIDE, 1);
    let mut list = CommandList::<G>::new();
    let whole = [0.0, 0.0, SIDE as f32, SIDE as f32];
    match name {
        "opaque" => {
            begin(&mut list, &out, SIDE, Some(gray(0.2)));
            draw(
                &mut list,
                opaque,
                None,
                inline::<G>(rect([4.0, 4.0, 20.0, 12.0], [255, 0, 0, 255])),
            );
            draw(
                &mut list,
                opaque,
                None,
                inline::<G>(rect([10.0, 8.0, 28.0, 28.0], [0, 255, 0, 255])),
            );
        }
        "alpha" => {
            begin(&mut list, &out, SIDE, Some(gray(1.0)));
            draw(
                &mut list,
                alpha,
                None,
                inline::<G>(rect(whole, [0, 0, 255, 128])),
            );
            draw(
                &mut list,
                alpha,
                None,
                inline::<G>(rect([8.0, 8.0, 24.0, 24.0], [255, 0, 0, 64])),
            );
        }
        "texture_nearest" | "texture_linear" => {
            let desc = TextureDesc {
                width: 4,
                height: 4,
                filter: Filter::Nearest,
            };
            let texture = gpu.create_texture(desc, &checker()).unwrap();
            if name == "texture_linear" {
                gpu.set_filter(&texture, Filter::Linear).unwrap();
            }
            let Geometry::Inline { vertices, indices } =
                quad(whole, [0.0, 0.0], [1.0, 1.0], [255; 4])
            else {
                unreachable!()
            };
            let buffer = gpu.create_buffer(&vertices, &indices).unwrap();
            begin(&mut list, &out, SIDE, Some(gray(0.0)));
            let geometry = Geometry::Buffer {
                buffer,
                first: 0,
                count: 6,
            };
            draw(&mut list, alpha, Some(texture), geometry);
        }
        "camera" => {
            begin(&mut list, &out, SIDE, Some(gray(0.0)));
            list.push(Command::SetCamera(Camera {
                origin: [-4.0, 2.0],
                scale: 2.0,
            }));
            draw(
                &mut list,
                opaque,
                None,
                inline::<G>(rect([0.0, 0.0, 6.0, 5.0], [0, 255, 0, 255])),
            );
            list.push(Command::SetCamera(Camera::IDENTITY));
            draw(
                &mut list,
                opaque,
                None,
                inline::<G>(rect([20.0, 20.0, 30.0, 30.0], [0, 0, 255, 255])),
            );
        }
        "feathered" => {
            // The edge distance (uv.x, world units) is -0.75 at the left
            // side: at zoom 2 the first pixels ramp from 0 to full cover.
            begin(&mut list, &out, SIDE, Some(gray(0.0)));
            list.push(Command::SetCamera(Camera {
                origin: [0.0, 0.0],
                scale: 2.0,
            }));
            let strip = quad([0.0, 2.0, 16.0, 12.0], [-0.75, 0.0], [15.25, 0.0], [255; 4]);
            draw(&mut list, feathered, None, inline::<G>(strip));
        }
        "target_in_target" => {
            // An 8×8 target, red with a blue top-left quarter, drawn into
            // the middle of the scene with the flip of a target's rows.
            let inner = target(gpu, 8, 1);
            begin(&mut list, &inner, 8, Some(Color::rgba(1.0, 0.0, 0.0, 1.0)));
            draw(
                &mut list,
                opaque,
                None,
                inline::<G>(rect([0.0, 0.0, 4.0, 4.0], [0, 0, 255, 255])),
            );
            list.push(Command::EndPass);
            begin(&mut list, &out, SIDE, Some(gray(0.0)));
            let texture = gpu.target_texture(&inner);
            let placed = quad([8.0, 8.0, 24.0, 24.0], [0.0, 1.0], [1.0, 0.0], [255; 4]);
            draw(&mut list, opaque, Some(texture), inline::<G>(placed));
        }
        "partial_write" => {
            let desc = TextureDesc {
                width: 8,
                height: 8,
                filter: Filter::Nearest,
            };
            let texture = gpu.create_texture(desc, &[255; 256]).unwrap();
            let red: Vec<u8> = [255, 0, 0, 255].repeat(16);
            gpu.write_texture(&texture, [2, 2, 4, 4], &red).unwrap();
            begin(&mut list, &out, SIDE, Some(gray(0.0)));
            let geometry = quad(whole, [0.0, 0.0], [1.0, 1.0], [255; 4]);
            draw(&mut list, opaque, Some(texture), inline::<G>(geometry));
        }
        "msaa" => {
            // One pass over a multisampled target, resolved at its end. A
            // second pass that keeps the contents is not a scene: GL
            // refuses to blit into a multisampled framebuffer (T189 log).
            let msaa = target(gpu, SIDE, 4);
            begin(&mut list, &msaa, SIDE, Some(gray(0.5)));
            draw(
                &mut list,
                opaque,
                None,
                inline::<G>(rect([4.0, 4.0, 16.0, 16.0], [255, 0, 0, 255])),
            );
            draw(
                &mut list,
                alpha,
                None,
                inline::<G>(rect([8.0, 8.0, 28.0, 28.0], [0, 255, 0, 128])),
            );
            list.push(Command::EndPass);
            return finish(gpu, &list, &msaa);
        }
        other => panic!("no scene {other}"),
    }
    list.push(Command::EndPass);
    finish(gpu, &list, &out)
}

fn golden_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/goldens")
        .join(format!("{name}.rgba"))
}

/// `Err` with the first pixel off by more than [`TOLERANCE`] and how many
/// are.
fn compare(name: &str, golden: &[u8], got: &[u8]) -> Result<(), String> {
    if golden.len() != got.len() {
        return Err(format!(
            "{name}: {} bytes, the golden has {}",
            got.len(),
            golden.len()
        ));
    }
    let off: Vec<usize> = golden
        .chunks(4)
        .zip(got.chunks(4))
        .enumerate()
        .filter(|(_, (want, have))| {
            want.iter()
                .zip(have.iter())
                .any(|(a, b)| a.abs_diff(*b) > TOLERANCE)
        })
        .map(|(at, _)| at)
        .collect();
    match off.first() {
        None => Ok(()),
        Some(&at) => {
            let side = SIDE as usize;
            let (x, row) = (at % side, at / side);
            Err(format!(
                "{name}: {} pixels differ; first at x {x}, row {row} from the bottom: \
                 golden {:?}, got {:?}",
                off.len(),
                &golden[at * 4..at * 4 + 4],
                &got[at * 4..at * 4 + 4]
            ))
        }
    }
}

/// Renders every scene on `gpu` and compares it with its golden; with
/// `write`, a missing golden is written (and reported, to be checked in).
/// Returns the failures.
fn check_scenes<G: Gpu>(gpu: &mut G, write: bool, keep: Option<&Path>) -> Vec<String> {
    let mut failures = Vec::new();
    for name in SCENES {
        let got = render(gpu, name);
        if let Some(dir) = keep {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(format!("{name}.rgba")), &got).unwrap();
        }
        let path = golden_path(name);
        if write && !path.exists() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &got).unwrap();
            failures.push(format!("{name}: no golden; written, check it in"));
            continue;
        }
        match std::fs::read(&path) {
            Ok(golden) => {
                if let Err(why) = compare(name, &golden, &got) {
                    failures.push(why);
                }
            }
            Err(e) => failures.push(format!("{name}: {}: {e}", path.display())),
        }
    }
    failures
}

#[cfg(target_os = "linux")]
#[test]
fn gl_renders_the_parity_goldens() {
    use draw_gfx::gpu::gl::GlGpu;
    use draw_sys::egl::EglContext;

    let context = EglContext::headless(64, 64).unwrap();
    let mut gpu = GlGpu::new(context, (64, 64)).unwrap();

    let failures = check_scenes(&mut gpu, true, None);

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[cfg(windows)]
#[test]
fn d3d11_matches_the_gl_goldens() {
    use draw_gfx::gpu::d3d11::{D3d11Gpu, D3d11Options};

    let mut gpu = D3d11Gpu::new(D3d11Options {
        warp: true,
        debug: true,
    })
    .unwrap();
    let keep = Path::new(env!("CARGO_TARGET_TMPDIR")).join("parity");

    let failures = check_scenes(&mut gpu, false, Some(&keep));

    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(gpu.debug_errors(), Vec::<String>::new());
}

#[test]
fn compare_allows_the_tolerance_and_no_more() {
    let golden = vec![100u8; (SIDE * SIDE * 4) as usize];
    let mut near = golden.clone();
    near[5] = 100 + TOLERANCE;
    let mut far = golden.clone();
    far[4 * 33 + 2] = 100 - TOLERANCE - 1;

    assert_eq!(compare("near", &golden, &near), Ok(()));
    let err = compare("far", &golden, &far).unwrap_err();
    assert!(
        err.contains("1 pixels") && err.contains("x 1, row 1"),
        "{err}"
    );
}
