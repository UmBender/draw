//! Scribbling something out: whether a pen stroke is a scribble, and which
//! shapes it covers (ADR-T268-1).
//!
//! The stroke is measured along its main direction and cut into sweeps
//! where it turns back. Every limit is a ratio of the stroke's own lengths,
//! so the answer does not depend on zoom. The maths runs in `f64`, so huge
//! coordinates cannot overflow.

use std::f64::consts::TAU;

use crate::core::geom::{Aabb, Vec2};
use crate::core::shape::{Shape, grid_lines};

/// A scribble turns back at least this many times.
pub const MIN_REVERSALS: usize = 5;
/// The sweeps, end to end, are at least this fraction of the path: loops
/// and springs are longer than the sweeps they are cut into.
pub const MIN_STRAIGHTNESS: f64 = 0.8;
/// From one sweep to the next, a scribble moves on by at most this fraction
/// of a sweep: waves and joined letters move on by more.
pub const MAX_ADVANCE: f64 = 0.2;
/// A shape is erased when at least this fraction of its outline is covered.
pub const MIN_COVERED: f64 = 0.5;

/// How far the pen must come back to count as turning, as fractions of the
/// stroke's extent along its main direction. The smaller ones are for
/// scribbles that move on in that direction too.
const TURN_BACK: [f64; 3] = [0.25, 0.125, 0.0625];
/// Points of an outline that are checked.
const SAMPLES: usize = 48;
/// Points checked per line of a grid, and the most lines that are checked.
const GRID_SAMPLES: usize = 8;
const GRID_LINES: usize = 32;
/// Points checked across and down the box of a text block.
const TEXT_SAMPLES: [usize; 2] = [8, 4];

/// A point in `f64`.
type P = [f64; 2];
/// The smallest and largest corner of a box.
type Box2 = [P; 2];

/// A pen stroke that was recognised as a scribble: the area it covers.
#[derive(Debug, Clone, PartialEq)]
pub struct Scribble {
    /// The strip between the sweeps, as triangles with the box of each.
    strip: Vec<([P; 3], Box2)>,
    /// The segments of the ink, with the box of each.
    ink: Vec<([P; 2], Box2)>,
    /// Half the width of the ink.
    half_width: f64,
    /// Everything above lies in this box.
    bounds: Aabb,
}

impl Scribble {
    /// The scribble that `shape` is, if it is one. Only pen strokes are.
    #[must_use]
    pub fn detect(shape: &Shape) -> Option<Self> {
        let Shape::Stroke { points, style, .. } = shape else {
            return None;
        };
        if !shape.is_finite() {
            return None;
        }
        let path: Vec<P> = points.iter().map(|&p| wide(p)).collect();
        let turns = turning_points(&path)?;
        let half_width = f64::from(style.width) / 2.0;
        Some(Self {
            strip: (turns.windows(3).map(|t| [t[0], t[1], t[2]]))
                .map(|t| (t, box_of(&t, 0.0)))
                .collect(),
            ink: (path.windows(2).map(|w| [w[0], w[1]]))
                .map(|s| (s, box_of(&s, half_width)))
                .collect(),
            half_width,
            bounds: shape.bounds(),
        })
    }

    /// Whether the scribble goes over at least [`MIN_COVERED`] of the
    /// outline of `shape`, or of the box of a text block. Never for images.
    #[must_use]
    pub fn covers(&self, shape: &Shape) -> bool {
        let bounds = shape.bounds();
        if shape.is_image() || !self.bounds.intersects(&bounds) {
            return false;
        }
        let near = self.near(&bounds);
        let samples = outline(shape);
        // Stop as soon as the answer is known.
        let needed = ((MIN_COVERED * samples.len() as f64).ceil() as usize).max(1);
        let mut covered = 0;
        for (i, &p) in samples.iter().enumerate() {
            covered += usize::from(near.contains(p));
            if covered >= needed {
                return true;
            }
            if covered + (samples.len() - i - 1) < needed {
                return false;
            }
        }
        false
    }

    /// The parts of the area that can reach into `bounds`.
    fn near(&self, bounds: &Aabb) -> Near {
        let bounds = [wide(bounds.min), wide(bounds.max)];
        Near {
            strip: (self.strip.iter())
                .filter(|(_, b)| overlap(b, &bounds))
                .map(|(t, _)| *t)
                .collect(),
            ink: (self.ink.iter())
                .filter(|(_, b)| overlap(b, &bounds))
                .map(|(s, _)| *s)
                .collect(),
            half_width: self.half_width,
        }
    }
}

/// The parts of a scribble near one shape.
struct Near {
    strip: Vec<[P; 3]>,
    ink: Vec<[P; 2]>,
    half_width: f64,
}

impl Near {
    fn contains(&self, p: P) -> bool {
        self.strip.iter().any(|t| in_triangle(p, t))
            || (self.ink.iter()).any(|&[a, b]| distance_to_segment(p, a, b) <= self.half_width)
    }
}

/// Where the path turns back, with its two ends, if it is a scribble.
fn turning_points(path: &[P]) -> Option<Vec<P>> {
    let length: f64 = path.windows(2).map(|w| distance(w[0], w[1])).sum();
    if length <= 0.0 {
        return None;
    }
    let axis = main_direction(path);
    let along: Vec<f64> = path
        .iter()
        .map(|p| p[0] * axis[0] + p[1] * axis[1])
        .collect();
    let (low, high) = (along.iter()).fold((f64::MAX, f64::MIN), |(low, high), &u| {
        (low.min(u), high.max(u))
    });
    TURN_BACK.iter().find_map(|part| {
        let turns: Vec<P> = (sweep_ends(&along, part * (high - low)).into_iter())
            .map(|i| path[i])
            .collect();
        is_dense(&turns, length).then_some(turns)
    })
}

/// The direction most of the path runs in, either way.
fn main_direction(path: &[P]) -> P {
    // Doubling the angle makes the two ways of one direction add up:
    // `len · (cos 2a, sin 2a)` is `(dx² − dy², 2 dx dy) / len`.
    let (x, y) = path.windows(2).fold((0.0, 0.0), |(x, y), w| {
        let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let len = dx.hypot(dy);
        if len > 0.0 {
            (x + (dx * dx - dy * dy) / len, y + 2.0 * dx * dy / len)
        } else {
            (x, y)
        }
    });
    let (sin, cos) = (y.atan2(x) / 2.0).sin_cos();
    [cos, sin]
}

/// The indices where `along` starts, turns back by more than `back`, and
/// ends.
fn sweep_ends(along: &[f64], back: f64) -> Vec<usize> {
    let mut ends = Vec::new();
    // The lowest and highest place since the last turn.
    let (mut low, mut high) = (0, 0);
    let mut rising = None;
    for (i, &u) in along.iter().enumerate() {
        if u < along[low] {
            low = i;
        }
        if u > along[high] {
            high = i;
        }
        if rising != Some(true) && u - along[low] > back {
            ends.push(low);
            (rising, high) = (Some(true), i);
        } else if rising != Some(false) && along[high] - u > back {
            ends.push(high);
            (rising, low) = (Some(false), i);
        }
    }
    match rising {
        Some(true) => ends.push(high),
        Some(false) => ends.push(low),
        None => {}
    }
    ends
}

/// Whether the sweeps between `turns` make a scribble of a path of `length`.
fn is_dense(turns: &[P], length: f64) -> bool {
    if turns.len() < MIN_REVERSALS + 2 {
        return false;
    }
    let sweeps: f64 = turns.windows(2).map(|w| distance(w[0], w[1])).sum();
    let (moved, swept) = turns.windows(3).fold((0.0, 0.0), |(moved, swept), t| {
        (
            moved + distance(t[0], t[2]),
            swept + distance(t[0], t[1]) + distance(t[1], t[2]),
        )
    });
    sweeps >= MIN_STRAIGHTNESS * length && moved <= MAX_ADVANCE * swept
}

/// Points spread evenly over the outline of `shape`, or over the box of a
/// text block.
fn outline(shape: &Shape) -> Vec<P> {
    match shape {
        Shape::Stroke { points, .. } => {
            let path: Vec<P> = points.iter().map(|&p| wide(p)).collect();
            spread(&path, SAMPLES)
        }
        Shape::Line { a, b, .. } | Shape::Arrow { a, b, .. } => {
            spread(&[wide(*a), wide(*b)], SAMPLES)
        }
        Shape::Rect { a, b, .. } => {
            let (a, b) = (wide(*a), wide(*b));
            spread(&[a, [b[0], a[1]], b, [a[0], b[1]], a], SAMPLES)
        }
        Shape::Ellipse { a, b, .. } => {
            let (a, b) = (wide(*a), wide(*b));
            let at = |k: usize, unit: f64| f64::midpoint(a[k], b[k]) + (b[k] - a[k]) / 2.0 * unit;
            (0..SAMPLES)
                .map(|i| {
                    let (sin, cos) = (TAU * i as f64 / SAMPLES as f64).sin_cos();
                    [at(0, cos), at(1, sin)]
                })
                .collect()
        }
        Shape::Grid {
            a, b, cols, rows, ..
        } => {
            let lines: Vec<[Vec2; 2]> = grid_lines(*a, *b, *cols, *rows).collect();
            (lines
                .iter()
                .step_by(lines.len().div_ceil(GRID_LINES).max(1)))
            .flat_map(|&[from, to]| spread(&[wide(from), wide(to)], GRID_SAMPLES))
            .collect()
        }
        Shape::Text { .. } => {
            let bounds = shape.bounds();
            let (min, max) = (wide(bounds.min), wide(bounds.max));
            let [across, down] = TEXT_SAMPLES;
            let at = |k: usize, i: usize, n: usize| {
                min[k] + (max[k] - min[k]) * (i as f64 + 0.5) / n as f64
            };
            (0..across * down)
                .map(|i| [at(0, i % across, across), at(1, i / across, down)])
                .collect()
        }
        Shape::Image { .. } => Vec::new(),
    }
}

/// `n` points evenly spaced along `path`, each in the middle of its part; a
/// path without length gives its first point.
fn spread(path: &[P], n: usize) -> Vec<P> {
    let length: f64 = path.windows(2).map(|w| distance(w[0], w[1])).sum();
    if length <= 0.0 {
        return path.first().copied().into_iter().collect();
    }
    let part = length / n as f64;
    let mut out = Vec::with_capacity(n);
    // Path length up to the segment, and the place of the next point.
    let (mut walked, mut next) = (0.0, part / 2.0);
    for w in path.windows(2) {
        let step = distance(w[0], w[1]);
        while next <= walked + step && out.len() < n {
            let t = (next - walked) / step;
            out.push([
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ]);
            next += part;
        }
        walked += step;
    }
    out
}

fn wide(p: Vec2) -> P {
    [f64::from(p.x), f64::from(p.y)]
}

/// The box around `points`, grown by `by`.
fn box_of(points: &[P], by: f64) -> Box2 {
    let start = [[f64::MAX; 2], [f64::MIN; 2]];
    points.iter().fold(start, |[min, max], p| {
        [
            [min[0].min(p[0] - by), min[1].min(p[1] - by)],
            [max[0].max(p[0] + by), max[1].max(p[1] + by)],
        ]
    })
}

fn overlap([a, b]: &Box2, [c, d]: &Box2) -> bool {
    a[0] <= d[0] && c[0] <= b[0] && a[1] <= d[1] && c[1] <= b[1]
}

fn distance(a: P, b: P) -> f64 {
    // Cannot overflow: the coordinates come from `f32`.
    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
    (dx * dx + dy * dy).sqrt()
}

fn distance_to_segment(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 0.0 {
        return distance(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len_sq).clamp(0.0, 1.0);
    distance(p, [a[0] + dx * t, a[1] + dy * t])
}

/// Whether `p` is in the triangle or on its edge, whichever way it turns.
fn in_triangle(p: P, [a, b, c]: &[P; 3]) -> bool {
    let side = |a: &P, b: &P| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let sides = [side(a, b), side(b, c), side(c, a)];
    sides.iter().all(|&s| s >= 0.0) || sides.iter().all(|&s| s <= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::Vec2;
    use crate::core::palette::ColorId;
    use crate::core::shape::Style;
    use std::f32::consts::{PI, TAU};

    fn stroke(points: Vec<Vec2>) -> Shape {
        Shape::Stroke {
            points,
            widths: None,
            style: Style {
                color: ColorId::INK,
                width: 3.0,
            },
        }
    }

    fn is_scribble(points: Vec<Vec2>) -> bool {
        Scribble::detect(&stroke(points)).is_some()
    }

    /// Deterministic noise in `-1..=1`.
    struct Noise(u64);

    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 40) as f32 / 8_388_608.0 - 1.0
        }
    }

    /// A scribble of `sweeps` sweeps, each `reach` long and `step` after the
    /// last, turned by `angle`. The ends of the sweeps vary by `uneven` ×
    /// `reach`, and the hand shakes by `jitter`.
    fn zigzag(
        sweeps: usize,
        [reach, step]: [f32; 2],
        angle: f32,
        [uneven, jitter]: [f32; 2],
        seed: u64,
    ) -> Vec<Vec2> {
        let mut noise = Noise(seed);
        let ends: Vec<Vec2> = (0..=sweeps)
            .map(|i| {
                let side = if i % 2 == 0 { 0.0 } else { reach };
                Vec2::new(side + uneven * reach * noise.next(), i as f32 * step)
            })
            .collect();
        let (s, c) = angle.sin_cos();
        let mut points = Vec::new();
        for pair in ends.windows(2) {
            for k in 0..12 {
                let p = pair[0].lerp(pair[1], k as f32 / 12.0);
                let p = p + Vec2::new(noise.next(), noise.next()) * jitter;
                points.push(Vec2::new(
                    300.0 + p.x * c - p.y * s,
                    300.0 + p.x * s + p.y * c,
                ));
            }
        }
        points
    }

    /// `x`, `y` of a curve at `t` in `0..=1`.
    fn curve(count: usize, at: impl Fn(f32) -> Vec2) -> Vec<Vec2> {
        (0..=count).map(|i| at(i as f32 / count as f32)).collect()
    }

    fn polyline(points: &[(f32, f32)]) -> Vec<Vec2> {
        let mut out = Vec::new();
        for pair in points.windows(2) {
            let (a, b) = (
                Vec2::new(pair[0].0, pair[0].1),
                Vec2::new(pair[1].0, pair[1].1),
            );
            out.extend((0..10).map(|k| a.lerp(b, k as f32 / 10.0)));
        }
        out.extend(points.last().map(|&(x, y)| Vec2::new(x, y)));
        out
    }

    // ---- what is a scribble ------------------------------------------------

    #[test]
    fn scribbles_in_every_direction_are_recognised() {
        for turn in 0..12 {
            let angle = turn as f32 * PI / 12.0;
            for (sweeps, size) in [(6, [80.0, 8.0]), (12, [150.0, 10.0]), (30, [40.0, 6.0])] {
                let points = zigzag(sweeps, size, angle, [0.0, 0.0], 1);
                assert!(is_scribble(points), "{sweeps} sweeps {size:?} at {angle}");
            }
        }
    }

    #[test]
    fn hurried_scribbles_are_recognised() {
        for seed in 0..40 {
            let angle = seed as f32 * 0.37;
            let points = zigzag(9, [100.0, 9.0], angle, [0.1, 1.5], seed);
            assert!(is_scribble(points), "seed {seed}");
        }
    }

    #[test]
    fn slanted_scribble_that_moves_on_is_recognised() {
        // Sweeps to the upper right, moving on to the right over a word.
        let ends: Vec<(f32, f32)> = (0..=24)
            .map(|i| {
                let up = if i % 2 == 0 { 0.0 } else { 1.0 };
                (12.0 * i as f32 + 35.0 * up, 60.0 - 60.0 * up)
            })
            .collect();
        assert!(is_scribble(polyline(&ends)));
    }

    #[test]
    fn flat_loops_are_recognised() {
        // The hand does not turn sharply: narrow loops moving down.
        let points = curve(300, |t| {
            let a = t * 6.0 * TAU;
            Vec2::new(100.0 * a.cos(), 12.0 * a.sin() + 60.0 * t)
        });
        assert!(is_scribble(points));
    }

    #[test]
    fn zoom_does_not_change_the_answer() {
        let yes = zigzag(8, [90.0, 9.0], 0.4, [0.05, 1.0], 3);
        let no = curve(200, |t| Vec2::new(300.0 * t, 20.0 * (t * 6.0 * TAU).sin()));
        for scale in [1e-3, 0.02, 1.0, 50.0, 1e4] {
            let scaled = |points: &[Vec2]| points.iter().map(|&p| p * scale).collect();
            assert!(is_scribble(scaled(&yes)), "scribble at {scale}");
            assert!(!is_scribble(scaled(&no)), "wave at {scale}");
        }
    }

    // ---- what is not -------------------------------------------------------

    #[test]
    fn letters_are_not_scribbles() {
        let letters: [(&str, &[(f32, f32)]); 6] = [
            (
                "m",
                &[(0., 40.), (0., 0.), (12., 30.), (24., 0.), (24., 40.)],
            ),
            (
                "w",
                &[(0., 0.), (10., 40.), (20., 5.), (30., 40.), (40., 0.)],
            ),
            ("z", &[(0., 0.), (30., 0.), (0., 40.), (30., 40.)]),
            (
                "sigma",
                &[(30., 0.), (0., 0.), (18., 20.), (0., 40.), (30., 40.)],
            ),
            (
                "a line drawn over twice",
                &[(0., 0.), (200., 1.), (2., 2.), (199., 3.)],
            ),
            (
                "a joined mmm",
                &[
                    (0., 30.),
                    (3., 0.),
                    (12., 30.),
                    (15., 0.),
                    (24., 30.),
                    (27., 0.),
                    (36., 30.),
                    (45., 30.),
                    (48., 0.),
                    (57., 30.),
                    (60., 0.),
                    (69., 30.),
                    (72., 0.),
                    (81., 30.),
                ],
            ),
        ];
        for (name, points) in letters {
            assert!(!is_scribble(polyline(points)), "{name}");
        }
    }

    #[test]
    fn waves_and_springs_are_not_scribbles() {
        let wave = curve(300, |t| Vec2::new(400.0 * t, 30.0 * (t * 6.0 * TAU).sin()));
        let spring = curve(400, |t| {
            let a = t * 8.0 * TAU;
            Vec2::new(300.0 * t + 15.0 * a.cos(), 20.0 * a.sin())
        });
        let spiral = curve(400, |t| {
            let a = t * 5.0 * TAU;
            Vec2::new(a.cos(), a.sin()) * (100.0 * t)
        });
        let circled = curve(400, |t| {
            let a = t * 5.0 * TAU;
            Vec2::new(80.0 * a.cos(), 60.0 * a.sin())
        });
        for (name, points) in [
            ("wave", wave),
            ("spring", spring),
            ("spiral", spiral),
            ("circled five times", circled),
        ] {
            assert!(!is_scribble(points), "{name}");
        }
    }

    #[test]
    fn shapes_for_z_are_not_scribbles() {
        let line = polyline(&[(0., 0.), (300., 40.)]);
        let rect = polyline(&[(0., 0.), (200., 0.), (200., 120.), (0., 120.), (0., 0.)]);
        let circle = curve(90, |t| Vec2::new((t * TAU).cos(), (t * TAU).sin()) * 100.0);
        for points in [line, rect, circle] {
            assert!(!is_scribble(points));
        }
    }

    #[test]
    fn degenerate_strokes_are_not_scribbles() {
        let p = Vec2::new(5.0, 5.0);
        let mut broken = zigzag(8, [90.0, 9.0], 0.0, [0.0, 0.0], 1);
        broken[20] = Vec2::new(f32::NAN, 1.0);
        for points in [vec![], vec![p], vec![p; 50], broken] {
            assert!(!is_scribble(points));
        }
        let line = Shape::Line {
            a: p,
            b: Vec2::ZERO,
            style: Style {
                color: ColorId::INK,
                width: 3.0,
            },
        };
        assert!(Scribble::detect(&line).is_none(), "only strokes");
    }

    #[test]
    fn huge_scribble_does_not_overflow() {
        let points = zigzag(8, [90.0, 9.0], 0.0, [0.0, 0.0], 1);
        assert!(is_scribble(points.iter().map(|&p| p * 1e35).collect()));
    }
}
