//! Scribbling something out: whether a pen stroke is a scribble, and which
//! shapes it covers (ADR-T268-1).

use crate::core::shape::Shape;

/// A pen stroke that was recognised as a scribble.
#[derive(Debug, Clone, PartialEq)]
pub struct Scribble {}

impl Scribble {
    /// The scribble that `shape` is, if it is one.
    #[must_use]
    pub fn detect(shape: &Shape) -> Option<Self> {
        let _ = shape;
        None
    }

    /// Whether the scribble goes over enough of `shape` to erase it.
    #[must_use]
    pub fn covers(&self, shape: &Shape) -> bool {
        let _ = shape;
        false
    }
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
