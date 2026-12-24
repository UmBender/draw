//! Performance budgets on a 10 000-shape document (T14, AC-1).
//!
//! Ignored by default; run in release mode on the target laptop:
//!
//! ```sh
//! cargo test --release --test perf -- --ignored --nocapture --test-threads=1
//! ```
//!
//! One thread, so the measurements do not compete for the CPU.
//!
//! Each test times many runs of one operation and checks the median against
//! its budget, so a single scheduler hiccup does not fail it. Debug builds
//! skip the checks: unoptimised timings say nothing about the shipped binary.

mod common;

use common::scenes;
use common::snapshots::load_fixture;
use std::hint::black_box;
use std::time::{Duration, Instant};

use draw::core::camera::Camera;
use draw::core::command::{Command, Tool};
use draw::core::document::{Document, Edit, ShapeId, Transaction, tx_insert, tx_remove};
use draw::core::editor::Editor;
use draw::core::geom::Vec2;
use draw::core::input::{InputEvent, Modifiers};
use draw::core::palette::ColorId;
use draw::core::scribble::Scribble;
use draw::core::shape::{CellFill, Shape, Style};
use draw::core::smoothing::{Smoother, SmoothingLevel, simplify_rdp};
use draw::core::snap::{DragKind, Snaps, Targets, snap_drag};
use draw::core::tex;
use draw::core::text_layout::glyphs;
use draw::shell::app::{MATH_FONT, TEXT_FONT};
use draw::shell::glyphs::GlyphAtlas;
use draw::shell::render::{
    Batch, MeshSink, cull_rect, is_visible, prepare_text_block, push_text_block,
};
use draw_gfx::gpu::{Color, Vertex};

/// Shapes in the benchmark document.
const SHAPES: usize = 10_000;

/// Points in the benchmark stroke.
const STROKE_POINTS: usize = 1_000;

/// Budget of hit-testing, culling and stroke finishing (AC-1).
const BUDGET: Duration = Duration::from_millis(1);

/// Budget of one snapped pointer move: a quarter of a 60 Hz frame
/// (ADR-T14-1).
const SNAP_BUDGET: Duration = Duration::from_millis(4);

/// Budget of an autosave on the main thread: the overlay-only re-render of
/// ADR-T24-5 (ADR-T94-1).
const AUTOSAVE_BUDGET: Duration = Duration::from_millis(2);

/// Budget of lifting the pen after a scribble: one full redraw (ADR-T24-5).
const SCRIBBLE_BUDGET: Duration = Duration::from_millis(16);

/// Timed runs per measurement.
const RUNS: usize = 101;

/// Untimed runs before measuring, to warm caches.
const WARMUP: usize = 5;

/// Side of the square world area the shapes are scattered over.
const WORLD: f32 = 20_000.0;

/// Viewport of a 1080p screen, in pixels.
const VIEWPORT: Vec2 = Vec2::new(1920.0, 1080.0);

/// Text blocks in the T29 benchmark (AC-8).
const TEXT_BLOCKS: usize = 500;

/// Characters per benchmark text block.
const TEXT_CHARS: usize = 20;

/// Deterministic xorshift generator, so every run times the same document.
struct Rng(u64);

impl Rng {
    /// The next value in `[0, 1)`.
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    /// The next value in `[lo, hi)`.
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }

    /// A point in the world area.
    fn point(&mut self) -> Vec2 {
        Vec2::new(self.range(0.0, WORLD), self.range(0.0, WORLD))
    }
}

/// `true` when timings are meaningful (release build); prints why not.
fn optimised() -> bool {
    if cfg!(debug_assertions) {
        eprintln!("perf: skipped in a debug build, use `cargo test --release`");
        return false;
    }
    true
}

/// Median wall time of `op` over [`RUNS`] runs, after [`WARMUP`] runs.
/// `setup` builds each run's input outside the timed section, and the
/// output is dropped after the clock stops (T25: an `op` may return its
/// 10 000-shape input).
fn median_time<I, O>(mut setup: impl FnMut() -> I, mut op: impl FnMut(I) -> O) -> Duration {
    for _ in 0..WARMUP {
        black_box(op(black_box(setup())));
    }
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let input = black_box(setup());
            let start = Instant::now();
            let output = black_box(op(input));
            let elapsed = start.elapsed();
            drop(output);
            elapsed
        })
        .collect();
    times.sort_unstable();
    times[RUNS / 2]
}

/// Prints `name`'s median and checks it against `budget`.
fn assert_within_budget(name: &str, median: Duration, budget: Duration) {
    eprintln!("perf: {name}: median {median:?} (budget {budget:?})");
    assert!(
        median < budget,
        "{name} took {median:?}, budget is {budget:?}"
    );
}

/// A mix of every shape kind, sized like contest sketches: strokes, lines,
/// arrows, filled and numbered rectangles and ellipses, and grids with
/// indices and filled cells.
fn mixed_shapes(count: usize) -> Vec<Shape> {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let style = Style {
        color: ColorId::INK,
        width: 3.0,
    };
    let fill = ColorId::new(3);
    (0..count)
        .map(|i| {
            let a = rng.point();
            let b = a + Vec2::new(rng.range(20.0, 200.0), rng.range(20.0, 200.0));
            let label = u32::try_from(i).ok();
            match i % 6 {
                0 => Shape::Stroke {
                    points: (0..30)
                        .map(|k| a + Vec2::new(k as f32 * 5.0, rng.range(-10.0, 10.0)))
                        .collect(),
                    widths: None,
                    style,
                },
                1 => Shape::Line { a, b, style },
                2 => Shape::Arrow { a, b, style },
                3 => Shape::Rect {
                    a,
                    b,
                    style,
                    fill: if i % 12 == 3 { fill } else { None },
                    label,
                    text: None,
                },
                4 => Shape::Ellipse {
                    a,
                    b,
                    style,
                    fill: if i % 12 == 4 { fill } else { None },
                    label,
                    text: None,
                },
                _ => Shape::Grid {
                    a,
                    b,
                    cols: 8,
                    rows: 8,
                    style,
                    axes: true,
                    fills: (0..8)
                        .filter_map(|k| {
                            Some(CellFill {
                                col: k,
                                row: k,
                                color: fill?,
                            })
                        })
                        .collect(),
                    texts: Vec::new(),
                },
            }
        })
        .collect()
}

/// A document holding [`mixed_shapes`].
fn benchmark_document() -> Document {
    let mut doc = Document::new();
    let tx = tx_insert(&mut doc, mixed_shapes(SHAPES));
    assert!(doc.apply(&tx).is_ok(), "fresh ids always apply");
    assert_eq!(doc.len(), SHAPES);
    doc
}

/// A shaky hand-drawn loop of `n` raw pointer positions, in pixels.
fn shaky_loop(n: usize) -> Vec<Vec2> {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            let r = 300.0 + 40.0 * (3.0 * t).sin();
            Vec2::new(
                960.0 + r * t.cos() + rng.range(-2.0, 2.0),
                540.0 + r * t.sin() + rng.range(-2.0, 2.0),
            )
        })
        .collect()
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_hit_test_miss_with_10k_shapes_is_under_1ms() {
    // Arrange: a point outside every shape, so the whole document is scanned.
    if !optimised() {
        return;
    }
    let doc = benchmark_document();
    let p = Vec2::new(-500.0, -500.0);

    // Act
    let median = median_time(|| p, |p| doc.topmost_where(|shape| shape.hit(p, 4.0)));

    // Assert
    assert_eq!(doc.topmost_where(|shape| shape.hit(p, 4.0)), None);
    assert_within_budget("hit-test miss, 10k shapes", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_eraser_scan_with_10k_shapes_is_under_1ms() {
    // Arrange: random points across the world, as the eraser sweeps.
    if !optimised() {
        return;
    }
    let doc = benchmark_document();
    let mut rng = Rng(7);
    let points: Vec<Vec2> = (0..RUNS + WARMUP).map(|_| rng.point()).collect();
    let mut next = points.iter().copied().cycle();

    // Act
    let median = median_time(
        || next.next().unwrap_or(Vec2::ZERO),
        |p| doc.shapes().any(|(_, shape)| shape.hit_outline(p, 4.0)),
    );

    // Assert
    assert_within_budget("eraser outline scan, 10k shapes", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_culling_pass_with_10k_shapes_is_under_1ms() {
    // Arrange: a 1080p view zoomed out over part of the world.
    if !optimised() {
        return;
    }
    let doc = benchmark_document();
    let camera = Camera::new(Vec2::new(-2_000.0, -2_000.0), 0.25);

    // Act
    let median = median_time(
        || cull_rect(&camera, VIEWPORT),
        |view| {
            doc.shapes()
                .filter(|(_, shape)| is_visible(shape.bounds(), view))
                .count()
        },
    );

    // Assert
    let visible = doc
        .shapes()
        .filter(|(_, shape)| is_visible(shape.bounds(), cull_rect(&camera, VIEWPORT)))
        .count();
    assert!(
        visible > 0 && visible < SHAPES,
        "view must cull some shapes"
    );
    assert_within_budget("culling pass, 10k shapes", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_stroke_finish_with_1000_points_is_under_1ms() {
    // Arrange: the strongest smoothing level keeps the most RDP work.
    if !optimised() {
        return;
    }
    let mut smoother = Smoother::new(SmoothingLevel::High.params(), 1.0);
    for p in shaky_loop(STROKE_POINTS) {
        smoother.push(p);
    }

    // Act
    let median = median_time(|| smoother.clone(), Smoother::finish);

    // Assert
    assert!(smoother.clone().finish().len() >= 2);
    assert_within_budget("stroke finish (RDP), 1000 points", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_rdp_on_1000_raw_points_is_under_1ms() {
    // Arrange: unsmoothed input, every point still present.
    if !optimised() {
        return;
    }
    let points = shaky_loop(STROKE_POINTS);

    // Act
    let median = median_time(|| (), |()| simplify_rdp(&points, 1.5));

    // Assert
    assert_within_budget("RDP, 1000 raw points", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_snap_drag_with_10k_shapes_is_under_4ms() {
    // Arrange: one pointer move of a rectangle drag with grid and smart snap,
    // which rebuilds the targets from the document on every move.
    if !optimised() {
        return;
    }
    let doc = benchmark_document();
    let camera = Camera::new(Vec2::ZERO, 1.0);
    let snaps = Snaps {
        grid: true,
        smart: true,
    };
    let start = Vec2::new(5_003.0, 5_007.0);
    let end = Vec2::new(5_121.0, 5_089.0);

    // Act
    let median = median_time(
        || (),
        |()| {
            let targets = Targets::from_document(&doc);
            snap_drag(start, end, DragKind::Box, snaps, &targets, &camera, 3.0)
        },
    );

    // Assert
    assert_within_budget("snap drag move, 10k shapes", median, SNAP_BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_scribble_over_10k_shapes_is_under_16ms() {
    // Arrange: 40 sweeps across the whole world, so nothing is far from it.
    if !optimised() {
        return;
    }
    let doc = benchmark_document();
    let points = (0..=40)
        .map(|i| Vec2::new((i % 2) as f32 * WORLD, i as f32 * WORLD / 40.0))
        .collect();
    let stroke = Shape::Stroke {
        points,
        widths: None,
        style: Style {
            color: ColorId::INK,
            width: 3.0,
        },
    };

    // Act
    let median = median_time(
        || (),
        |()| {
            let scribble = Scribble::detect(&stroke);
            assert!(scribble.is_some());
            scribble.map(|s| doc.shapes().filter(|(_, shape)| s.covers(shape)).count())
        },
    );

    // Assert
    assert_within_budget("scribble over 10k shapes", median, SCRIBBLE_BUDGET);
}

/// Every other shape of `doc`: half the document selected (T25).
fn half_selected(doc: &Document) -> Vec<ShapeId> {
    doc.shapes().map(|(id, _)| id).step_by(2).collect()
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_lookup_5k_selected_of_10k_is_under_1ms() {
    // Arrange: a document never queried, so each run also builds whatever
    // lookup structure the document keeps (worst case after an edit).
    if !optimised() {
        return;
    }
    let pristine = benchmark_document();
    let selected = half_selected(&pristine);

    // Act: what selection bounds and pruning do.
    let median = median_time(
        || pristine.clone(),
        |doc| {
            let found = selected.iter().filter(|id| doc.get(**id).is_some()).count();
            (doc, found)
        },
    );

    // Assert
    assert_within_budget("lookup 5k selected, 10k shapes", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_move_commit_5k_of_10k_is_under_1ms() {
    // Arrange: the Replace transaction of moving half the document.
    if !optimised() {
        return;
    }
    let pristine = benchmark_document();
    let edits: Vec<Edit> = half_selected(&pristine)
        .into_iter()
        .filter_map(|id| {
            let before = pristine.get(id)?.clone();
            let mut after = before.clone();
            after.translate(Vec2::new(5.0, 3.0));
            Some(Edit::Replace { id, before, after })
        })
        .collect();
    let tx = Transaction::from(edits);
    let pristine = benchmark_document();

    // Act
    let median = median_time(
        || pristine.clone(),
        |mut doc| {
            let ok = doc.apply(&tx).is_ok();
            (doc, ok)
        },
    );

    // Assert
    assert!(pristine.clone().apply(&tx).is_ok());
    assert_within_budget("move commit 5k, 10k shapes", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_delete_5k_of_10k_is_under_1ms() {
    // Arrange
    if !optimised() {
        return;
    }
    let pristine = benchmark_document();
    let tx = tx_remove(&pristine, &half_selected(&pristine));

    // Act
    let median = median_time(
        || pristine.clone(),
        |mut doc| {
            let ok = doc.apply(&tx).is_ok();
            (doc, ok)
        },
    );

    // Assert
    assert!(pristine.clone().apply(&tx).is_ok());
    assert_within_budget("delete 5k, 10k shapes", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_undo_delete_5k_of_10k_is_under_1ms() {
    // Arrange: the document after deleting half of it, and the undo.
    if !optimised() {
        return;
    }
    let mut deleted = benchmark_document();
    let tx = tx_remove(&deleted, &half_selected(&deleted));
    assert!(deleted.apply(&tx).is_ok());
    let undo = tx.inverse();

    // Act
    let median = median_time(
        || deleted.clone(),
        |mut doc| {
            let ok = doc.apply(&undo).is_ok();
            (doc, ok)
        },
    );

    // Assert
    assert!(deleted.clone().apply(&undo).is_ok());
    assert_within_budget("undo delete 5k, 10k shapes", median, BUDGET);
}

/// [`TEXT_BLOCKS`] blocks of [`TEXT_CHARS`] characters over a 1080p screen
/// area, each on two lines with a multi-byte character.
fn text_blocks() -> Vec<Shape> {
    let mut rng = Rng(0x51_7cc1_b727_220a);
    let style = Style {
        color: ColorId::INK,
        width: 0.0,
    };
    (0..TEXT_BLOCKS)
        .map(|i| {
            let origin = Vec2::new(rng.range(-200.0, 2_400.0), rng.range(-200.0, 1_400.0));
            let mut text: String = (0..TEXT_CHARS - 2)
                .map(|k| char::from(b'a' + ((i + k) % 26) as u8))
                .collect();
            text.insert(9, '\n');
            text.push('∑');
            Shape::Text {
                origin,
                text,
                size: 18.0,
                style,
            }
        })
        .collect()
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_text_layout_and_cull_500_blocks_is_under_1ms() {
    // Arrange
    if !optimised() {
        return;
    }
    let mut doc = Document::new();
    let tx = tx_insert(&mut doc, text_blocks());
    assert!(doc.apply(&tx).is_ok(), "fresh ids always apply");
    let camera = Camera::default();

    // Act: what a full re-render computes on the CPU before drawing.
    let median = median_time(
        || cull_rect(&camera, VIEWPORT),
        |view| {
            let mut sum = 0.0f32;
            for (_, shape) in doc.shapes() {
                if let Shape::Text {
                    origin, text, size, ..
                } = shape
                    && is_visible(shape.bounds(), view)
                {
                    for glyph in glyphs(*origin, text, *size) {
                        sum += camera.world_to_screen(glyph.pos).x;
                    }
                }
            }
            sum
        },
    );

    // Assert
    assert_within_budget("text layout + cull, 500 blocks", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_typing_with_500_blocks_is_under_1ms() {
    // Arrange: 500 committed blocks, then an open one.
    if !optimised() {
        return;
    }
    // 500 typed blocks and an open one: fixture `text-500`, built by
    // `tests/common/scenes.rs` from the same blocks as `text_blocks`.
    let none = Modifiers::NONE;
    let editor = load_fixture("text-500");
    assert!(
        editor.document().len() >= TEXT_BLOCKS / 2,
        "blocks committed"
    );
    assert!(editor.text_edit().is_some(), "a block is open");

    // Act: one keystroke and the overlay the frame draws.
    let median = median_time(
        || editor.clone(),
        |mut editor| {
            editor.handle(InputEvent::Char {
                ch: 'x',
                mods: none,
            });
            let overlay = editor.overlay();
            (editor, overlay)
        },
    );

    // Assert
    assert_within_budget("typing, 500 blocks", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_resize_preview_of_5k_strokes_is_under_2ms() {
    // Arrange: 5 000 strokes of 30 points, all being resized (T91).
    if !optimised() {
        return;
    }
    let strokes: Vec<Shape> = mixed_shapes(30_000)
        .into_iter()
        .filter(|shape| matches!(shape, Shape::Stroke { .. }))
        .collect();
    assert_eq!(strokes.len(), 5_000);
    let pivot = Vec2::new(10.0, 20.0);

    // Act: what the preview does for each frame of the drag.
    let median = median_time(
        || (),
        |()| {
            strokes
                .iter()
                .map(|shape| shape.scaled_about(pivot, 1.5, 0.75))
                .collect::<Option<Vec<Shape>>>()
        },
    );

    // Assert
    assert_within_budget(
        "resize preview, 5k strokes",
        median,
        Duration::from_millis(2),
    );
}

/// Counts the chunks and indices a batch submits, without a GPU.
#[derive(Default)]
struct CountingSink {
    chunks: usize,
    indices: usize,
}

impl MeshSink for CountingSink {
    fn draw(&mut self, _vertices: &[Vertex], indices: &[u32], _page: Option<u32>) {
        self.chunks += 1;
        self.indices += indices.len();
    }
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_tessellate_10k_glyphs_is_under_1ms() {
    // Arrange: the T29 blocks, 500 × 20 characters, glyphs already in the
    // atlas (a steady full re-render, T32 AC-6).
    if !optimised() {
        return;
    }
    let Ok(mut atlas) = GlyphAtlas::new(TEXT_FONT) else {
        panic!("embedded font loads");
    };
    let blocks = text_blocks();
    let camera = Camera::default();
    for shape in &blocks {
        if let Shape::Text { text, size, .. } = shape {
            prepare_text_block(&mut atlas, text, *size, &camera, 1.0);
        }
    }

    // Act: tessellate every glyph into the batch.
    let median = median_time(
        || Batch::new(CountingSink::default()),
        |mut batch| {
            for shape in &blocks {
                if let Shape::Text {
                    origin, text, size, ..
                } = shape
                {
                    push_text_block(
                        &mut batch,
                        &atlas,
                        *origin,
                        text,
                        *size,
                        &camera,
                        1.0,
                        Color::rgba(1.0, 1.0, 1.0, 1.0),
                    );
                }
            }
            batch.finish()
        },
    );

    // Assert
    let mut batch = Batch::new(CountingSink::default());
    for shape in &blocks {
        if let Shape::Text {
            origin, text, size, ..
        } = shape
        {
            push_text_block(
                &mut batch,
                &atlas,
                *origin,
                text,
                *size,
                &camera,
                1.0,
                Color::rgba(1.0, 1.0, 1.0, 1.0),
            );
        }
    }
    let sink = batch.finish();
    assert_eq!(
        sink.indices / 6,
        TEXT_BLOCKS * (TEXT_CHARS - 1),
        "one quad per glyph"
    );
    assert_within_budget("tessellate 10k glyphs", median, BUDGET);
}

/// Text blocks with formulas in the T30 tests.
const FORMULA_BLOCKS: usize = 200;

/// Budget of parsing and laying out every formula block from scratch, as
/// after loading or when every text changes (T30 AC-5).
const TEX_BUDGET: Duration = Duration::from_millis(2);

/// `FORMULA_BLOCKS` texts built from the goal's example formulas, each
/// numbered so no two are equal.
fn formula_texts() -> Vec<String> {
    const FORMULAS: [&str; 6] = [
        "dp: $dp_{i,j} = \\min(dp_{i-1,j}, dp_{i,j-1}) + a_{i,j}$",
        "$O(n \\log n)$ time",
        "$\\sum_{k=1}^{n} k^2$\nsum of squares",
        "$\\frac{n(n+1)}{2}$ and $\\sqrt{x} \\le \\binom{n}{k}$",
        // T36: an integral with scripts beside it and physics symbols.
        "$\\int_0^1 f(x)\\,dx$ and $i\\hbar\\partial_t\\psi = \\langle a \\rangle$",
        // T39: accents over letters and a group.
        "$\\vec{F} = m\\ddot{x}$ and $\\overline{AB}$",
    ];
    (0..FORMULA_BLOCKS)
        .map(|i| format!("{} #{i}", FORMULAS[i % FORMULAS.len()]))
        .collect()
}

/// The formula texts as blocks scattered over a 1080p view.
fn formula_blocks() -> Vec<Shape> {
    let mut rng = Rng(0x7e_c0de_f00d_5eed);
    let style = Style {
        color: ColorId::INK,
        width: 0.0,
    };
    formula_texts()
        .into_iter()
        .map(|text| Shape::Text {
            origin: Vec2::new(rng.range(-200.0, 1_800.0), rng.range(-100.0, 1_000.0)),
            text,
            size: 18.0,
            style,
        })
        .collect()
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_tex_layout_200_blocks_is_under_2ms() {
    // Arrange
    if !optimised() {
        return;
    }
    let texts = formula_texts();

    // Act: parse and lay out every block, uncached.
    let median = median_time(
        || (),
        |()| {
            texts
                .iter()
                .map(|text| tex::layout(&tex::parse(text)).ink.len())
                .sum::<usize>()
        },
    );

    // Assert
    assert_within_budget("tex parse + layout, 200 blocks", median, TEX_BUDGET);
}

/// The scene of ADR-T24-5: 10 pen strokes, then `Ctrl+A` and `Ctrl+D` ×9,
/// giving 5 120 strokes.
fn doubled_strokes() -> Editor {
    let mut ed = scenes::editor();
    ed.apply(Command::SetTool(Tool::Pen));
    for i in 0..10 {
        let y = i as f32 * 60.0 + 40.0;
        scenes::drag(&mut ed, scenes::v(40.0, y), scenes::v(900.0, y + 20.0));
    }
    for _ in 0..9 {
        ed.apply(Command::SelectAll);
        ed.apply(Command::Duplicate);
    }
    assert_eq!(ed.document().len(), 5120);
    ed
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_autosave_capture_of_5120_strokes_is_under_2ms() {
    // Arrange
    if !optimised() {
        return;
    }
    let ed = doubled_strokes();

    // Act: what the autosave costs the main thread (ADR-T94-1).
    let median = median_time(|| (), |()| ed.snapshot());

    // Assert
    assert_within_budget("autosave capture, 5 120 strokes", median, AUTOSAVE_BUDGET);
}

/// An A4 page at 200 dpi whose PNG has the size of a scanned one.
fn scanned_page() -> Vec<u8> {
    let (width, height) = (1654_u32, 2339_u32);
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|i| {
            // Noise in one row of eight, white in the others.
            let noise = (i.wrapping_mul(2_654_435_761) >> 24) as u8;
            let grey = if (i / width) % 8 == 0 { noise } else { 255 };
            [grey, grey, grey, 255]
        })
        .collect();
    draw::shell::export::encode_png(width, height, &pixels).unwrap_or_else(|err| panic!("{err}"))
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_save_of_many_images_is_under_2ms() {
    // Arrange (T252, AC-3): 40 pages with an image each. The store has no
    // folder, so its writer builds the text and leaves the disk alone.
    if !optimised() {
        return;
    }
    let png = scanned_page();
    let mut ed = Editor::new();
    for page in 0..40 {
        ed.apply(Command::GoToPage(page));
        let image = draw::core::background::BackgroundImage::from_png(png.clone(), Vec2::ZERO, 1.0)
            .unwrap_or_else(|err| panic!("{err}"));
        assert!(ed.set_background(Some(image)));
    }
    let store = draw::shell::drawing_store::DrawingStore::new(None, None, None, &ed);
    let store = std::cell::RefCell::new(store);

    // Act: what the frame that starts a save pays, with no write running.
    let median = median_time(
        || store.borrow_mut().wait(),
        |()| store.borrow_mut().save_now(&ed),
    );

    // Assert
    eprintln!("perf: one page is {} bytes of PNG", png.len());
    assert_within_budget("start of a save, 40 images", median, AUTOSAVE_BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_autosave_text_of_5120_strokes_is_measured() {
    // Arrange
    if !optimised() {
        return;
    }
    let ed = doubled_strokes();

    // Act: the writer thread's serialisation (ADR-T94-1).
    let median = median_time(|| ed.snapshot(), |snapshot| snapshot.to_text());

    // Assert: off the frame, so only reported.
    let bytes = ed.snapshot().to_text().len();
    eprintln!("perf: autosave text, 5 120 strokes: median {median:?}, {bytes} bytes");
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_autosave_with_full_history_is_measured() {
    // Arrange: moving everything over and over fills the 64 MiB history
    // (ADR-T49-1), the worst case of an autosave.
    if !optimised() {
        return;
    }
    let mut ed = doubled_strokes();
    ed.apply(Command::SetTool(Tool::Select));
    ed.apply(Command::SelectAll);
    let Some(bounds) = ed.selection_bounds() else {
        panic!("everything is selected");
    };
    let mut from = bounds.min + (bounds.max - bounds.min) * 0.5;
    for i in 0..40 {
        let to = from + scenes::v(if i % 2 == 0 { 12.0 } else { -12.0 }, 8.0);
        scenes::straight_drag(&mut ed, from, to);
        from = to;
    }
    let start = Instant::now();
    let snapshot = ed.snapshot();
    let capture = start.elapsed();

    // Act
    let start = Instant::now();
    let text = snapshot.to_text();
    let serialise = start.elapsed();

    // Assert: a report for ADR-T94-1, with no budget.
    let megabytes = text.len() / (1024 * 1024);
    eprintln!(
        "perf: autosave, full history: capture {capture:?}, text {serialise:?}, {megabytes} MiB"
    );
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_tessellate_200_formula_blocks_is_under_1ms() {
    // Arrange: layouts cached and glyphs in the atlas (a steady full
    // re-render).
    if !optimised() {
        return;
    }
    // Both fonts, as the app loads them (T33).
    let Ok(mut atlas) = GlyphAtlas::new(TEXT_FONT).and_then(|atlas| atlas.with_math(MATH_FONT))
    else {
        panic!("embedded fonts load");
    };
    let blocks = formula_blocks();
    let camera = Camera::default();
    for shape in &blocks {
        if let Shape::Text { text, size, .. } = shape {
            prepare_text_block(&mut atlas, text, *size, &camera, 1.0);
        }
    }
    let push_all = |mut batch: Batch<CountingSink>| {
        for shape in &blocks {
            if let Shape::Text {
                origin, text, size, ..
            } = shape
            {
                push_text_block(
                    &mut batch,
                    &atlas,
                    *origin,
                    text,
                    *size,
                    &camera,
                    1.0,
                    Color::rgba(1.0, 1.0, 1.0, 1.0),
                );
            }
        }
        batch.finish()
    };

    // Act
    let median = median_time(|| Batch::new(CountingSink::default()), push_all);

    // Assert
    let sink = push_all(Batch::new(CountingSink::default()));
    assert!(
        sink.indices / 6 >= FORMULA_BLOCKS * 10,
        "glyphs and rules drawn"
    );
    assert_within_budget("tessellate 200 formula blocks", median, BUDGET);
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_tessellation_of_5k_strokes_is_measured() {
    // Arrange (T146, AC-4): the 5 120-stroke scene of ADR-T24-5.
    if !optimised() {
        return;
    }
    let ed = doubled_strokes();
    let items: Vec<draw_gfx::chunks::Item<'_>> = ed
        .document()
        .shapes()
        .map(|(id, shape)| draw_gfx::chunks::Item {
            id,
            revision: 0,
            shape,
        })
        .collect();

    // Act: a cold build of every chunk, then one edit's rebuild.
    let cold = median_time(draw_gfx::chunks::ChunkCache::new, |mut cache| {
        cache.update(&items);
        cache
    });
    let mut warm = draw_gfx::chunks::ChunkCache::new();
    warm.update(&items);
    let mut edited = items.clone();
    edited[100].revision = 1;
    let one_chunk = median_time(|| warm.clone(), |mut cache| cache.update(&edited));

    // Assert: tessellation is off the frame in the app, so only reported.
    let triangles: usize = warm
        .chunks()
        .iter()
        .map(|c| c.mesh().indices.len() / 3)
        .sum();
    eprintln!(
        "perf: tessellate 5 120 strokes: cold {cold:?}, one chunk {one_chunk:?}, {triangles} triangles"
    );
}

#[test]
#[ignore = "perf: run with `cargo test --release -- --ignored perf`"]
fn perf_threaded_tessellation_is_measured() {
    // Arrange (T148, AC-1): one thread against all of them, at 5 120 and 100 shapes.
    if !optimised() {
        return;
    }
    let ed = doubled_strokes();
    let all: Vec<&draw_core::core::shape::Shape> = ed.document().shapes().map(|(_, s)| s).collect();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut speedups = Vec::new();
    for count in [100, all.len()] {
        let shapes = &all[..count.min(all.len())];

        // Act
        let single = median_time(|| (), |()| draw_gfx::tessellate::tessellate_many(shapes, 1));
        let multi = median_time(
            || (),
            |()| draw_gfx::tessellate::tessellate_many(shapes, threads),
        );

        // Assert: the geometry is the same; the times are reported for the ADR.
        assert_eq!(
            draw_gfx::tessellate::tessellate_many(shapes, 1),
            draw_gfx::tessellate::tessellate_many(shapes, threads)
        );
        let speedup = single.as_secs_f64() / multi.as_secs_f64();
        eprintln!(
            "perf: tessellate {} shapes: 1 thread {single:?}, {threads} threads {multi:?}, {speedup:.2}x",
            shapes.len()
        );
        speedups.push(speedup);
    }
    assert!(speedups[0] >= 0.9, "100 shapes must not lose: {speedups:?}");
}
