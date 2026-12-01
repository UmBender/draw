//! Segments of a session: frame time sums split by marks and by changes of
//! zoom band, tool, page and document size band (T200, ADR-T200-1).

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::{ZOOM_MAX, ZOOM_MIN};
    use crate::core::command::Tool;
    use crate::shell::diag::event::FrameKind;
    use proptest::prelude::*;

    const MS: u64 = 1000;
    const SEC: u64 = 1_000_000;
    /// Frames come every 16 ms.
    const STEP: u64 = 16 * MS;

    fn ctx(zoom: f32, shapes: u32) -> Context {
        Context::new(zoom, shapes, Tool::Pen, 0)
    }

    fn sample(kind: FrameKind, cpu: u32, context: Context) -> FrameSample {
        FrameSample {
            kind,
            cpu_micros: cpu,
            present_micros: 500,
            context,
        }
    }

    /// Overlay frames of 1 ms every [`STEP`] from `from` while before `to`;
    /// the time of the first frame not sent.
    fn run(segments: &mut Segments, from: u64, to: u64, context: Context) -> u64 {
        let mut at = from;
        while at < to {
            segments.frame(at, &sample(FrameKind::Overlay, 1000, context));
            at += STEP;
        }
        at
    }

    fn frames_between(from: u64, to: u64) -> u32 {
        u32::try_from(to.saturating_sub(from).div_ceil(STEP)).unwrap_or(u32::MAX)
    }

    proptest! {
        #[test]
        fn zoom_band_every_finite_zoom_in_exactly_one_band(
            zoom in any::<f32>().prop_filter("finite", |z| z.is_finite())
        ) {
            // Act
            let holding = ZoomBand::ALL.iter().filter(|band| band.contains(zoom)).count();

            // Assert
            prop_assert_eq!(holding, 1);
            prop_assert!(ZoomBand::of(zoom).contains(zoom));
        }

        #[test]
        fn size_band_every_count_in_exactly_one_band(shapes in any::<u32>()) {
            // Act
            let holding = SizeBand::ALL.iter().filter(|band| band.contains(shapes)).count();

            // Assert
            prop_assert_eq!(holding, 1);
            prop_assert!(SizeBand::of(shapes).contains(shapes));
        }

        #[test]
        fn histogram_bucket_bounds_hold_the_value(micros in any::<u32>()) {
            // Act
            let bucket = bucket_of(micros);
            let (low, high) = bucket_bounds(bucket);

            // Assert
            prop_assert!(bucket < BUCKETS);
            prop_assert!(low <= u64::from(micros) && u64::from(micros) < high);
            if (1..BUCKETS - 1).contains(&bucket) {
                // Each bucket is at most a quarter of its lower bound wide.
                prop_assert!(high - low <= low / 4, "{low}..{high}");
            }
            prop_assert!(bucket_of(micros.saturating_add(1)) >= bucket);
        }

        #[test]
        fn histogram_percentile_lies_in_the_true_bucket(
            mut samples in proptest::collection::vec(0_u32..5_000_000, 1..300),
            pct in prop::sample::select(vec![50_u32, 95]),
        ) {
            // Arrange
            let mut histogram = Histogram::EMPTY;
            for &micros in &samples {
                histogram.record(micros);
            }
            samples.sort_unstable();
            let n = samples.len();
            let rank = (usize::try_from(pct).unwrap_or(100) * n).div_ceil(100).clamp(1, n);
            let truth = samples[rank - 1];

            // Act
            let reported = histogram.percentile(pct);

            // Assert
            prop_assert_eq!(bucket_of(reported), bucket_of(truth));
            prop_assert_eq!(histogram.count(), u32::try_from(n).unwrap_or(u32::MAX));
            prop_assert_eq!(histogram.max(), samples[n - 1]);
        }
    }

    #[test]
    fn zoom_band_edges_follow_owner_choice() {
        // Arrange
        let cases = [
            (0.05, ZoomBand::Far),
            (0.4999, ZoomBand::Far),
            (0.5, ZoomBand::Mid),
            (1.0, ZoomBand::Mid),
            (2.0, ZoomBand::Mid),
            (2.0001, ZoomBand::Near),
            (20.0, ZoomBand::Near),
        ];

        for (zoom, band) in cases {
            // Act / Assert
            assert_eq!(ZoomBand::of(zoom), band, "{zoom}");
        }
        assert_eq!(ZoomBand::Far.name(), "far");
        assert_eq!(ZoomBand::Mid.name(), "mid");
        assert_eq!(ZoomBand::Near.name(), "near");
    }

    #[test]
    fn zoom_band_non_finite_is_mid() {
        // Arrange / Act / Assert
        for zoom in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(ZoomBand::of(zoom), ZoomBand::Mid, "{zoom}");
        }
    }

    #[test]
    fn zoom_bands_lie_inside_app_zoom_range() {
        // Arrange / Act / Assert: every band can be reached.
        assert_eq!(ZoomBand::of(ZOOM_MIN), ZoomBand::Far);
        assert_eq!(ZoomBand::of(1.0), ZoomBand::Mid);
        assert_eq!(ZoomBand::of(ZOOM_MAX), ZoomBand::Near);
    }

    #[test]
    fn size_band_edges_are_decades() {
        // Arrange
        let cases = [
            (0, SizeBand::Small),
            (99, SizeBand::Small),
            (100, SizeBand::Medium),
            (999, SizeBand::Medium),
            (1000, SizeBand::Large),
            (9999, SizeBand::Large),
            (10_000, SizeBand::Huge),
            (u32::MAX, SizeBand::Huge),
        ];

        for (shapes, band) in cases {
            // Act / Assert
            assert_eq!(SizeBand::of(shapes), band, "{shapes}");
        }
        assert_eq!(SizeBand::Small.name(), "<100");
        assert_eq!(SizeBand::Huge.name(), "10k+");
    }

    #[test]
    fn segments_held_zoom_change_splits_where_it_began() {
        // Arrange
        let mut segments = Segments::new();
        let change = run(&mut segments, 0, 10 * SEC, ctx(1.0, 10));

        // Act
        let end = run(&mut segments, change, change + 3 * SEC, ctx(0.25, 10));

        // Assert
        let closed = segments.closed();
        assert_eq!(closed.len(), 1);
        assert_eq!((closed[0].start, closed[0].end), (0, change));
        assert_eq!(closed[0].reason, Reason::Start);
        assert_eq!(closed[0].key.zoom, ZoomBand::Mid);
        let open = segments.open().copied().unwrap_or(closed[0]);
        assert_eq!(open.start, change);
        assert_eq!(open.reason, Reason::Zoom);
        assert_eq!(open.key.zoom, ZoomBand::Far);
        assert_eq!(open.frames(), frames_between(change, end));
        assert_eq!(closed[0].frames(), frames_between(0, change));
    }

    #[test]
    fn segments_short_pass_does_not_split() {
        // Arrange
        let mut segments = Segments::new();

        // Act: far for 1 s, then near for 1 s, then back to mid.
        let at = run(&mut segments, 0, 10 * SEC, ctx(1.0, 10));
        let at = run(&mut segments, at, at + SEC, ctx(0.25, 10));
        let at = run(&mut segments, at, at + SEC, ctx(4.0, 10));
        let end = run(&mut segments, at, at + 10 * SEC, ctx(1.0, 10));

        // Assert
        assert_eq!(segments.closed().len(), 0);
        let open = segments.open().copied();
        assert_eq!(open.map(|s| s.frames()), Some(frames_between(0, end)));
        assert_eq!(open.map(|s| s.zoom_milli), Some((250, 4000)));
        assert_eq!(open.map(|s| s.key.zoom), Some(ZoomBand::Mid));
    }

    #[test]
    fn segments_mark_splits_at_once() {
        // Arrange
        let mut segments = Segments::new();
        let at = run(&mut segments, 0, 5 * SEC, ctx(1.0, 10));

        // Act
        segments.mark(at, 1);
        run(&mut segments, at, at + 3 * SEC, ctx(1.0, 10));

        // Assert
        let closed = segments.closed();
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].end, at);
        let open = segments.open().copied();
        assert_eq!(open.map(|s| (s.start, s.reason)), Some((at, Reason::Mark(1))));
    }

    #[test]
    fn segments_reason_is_first_changed_field() {
        // Arrange
        let base = Context::new(1.0, 10, Tool::Pen, 0);
        let cases = [
            (Context::new(1.0, 10, Tool::Select, 0), Reason::Tool),
            (Context::new(1.0, 10, Tool::Pen, 2), Reason::Page),
            (Context::new(1.0, 5000, Tool::Pen, 0), Reason::Size),
            (Context::new(0.25, 10, Tool::Select, 3), Reason::Zoom),
        ];

        for (changed, reason) in cases {
            let mut segments = Segments::new();
            let at = run(&mut segments, 0, 3 * SEC, base);

            // Act
            run(&mut segments, at, at + 3 * SEC, changed);

            // Assert
            let open = segments.open().copied();
            assert_eq!(open.map(|s| s.reason), Some(reason), "{changed:?}");
            assert_eq!(open.map(|s| s.key), Some(changed.key()));
        }
    }

    #[test]
    fn segment_keeps_start_length_reason_and_ranges() {
        // Arrange
        let mut segments = Segments::new();

        // Act: same bands, so one segment.
        let at = run(&mut segments, 0, 2 * SEC, ctx(1.0, 120));
        let end = run(&mut segments, at, 4 * SEC, ctx(1.5, 150));

        // Assert
        let open = segments.open().copied();
        assert_eq!(segments.closed().len(), 0);
        assert_eq!(open.map(|s| (s.start, s.reason)), Some((0, Reason::Start)));
        assert_eq!(open.map(|s| s.length()), Some(end - STEP));
        assert_eq!(open.map(|s| s.zoom_milli), Some((1000, 1500)));
        assert_eq!(open.map(|s| s.shapes), Some((120, 150)));
        assert_eq!(open.map(|s| (s.key.tool, s.key.page)), Some((Tool::Pen, 0)));
        assert_eq!(open.map(|s| s.key.size), Some(SizeBand::Medium));
        assert_eq!(Reason::Mark(3).to_string(), "mark 3");
        assert_eq!(Reason::Earlier.to_string(), "earlier");
    }

    #[test]
    fn segment_counts_frames_per_kind_with_max_and_over_budget() {
        // Arrange
        let mut segments = Segments::new();
        let context = ctx(1.0, 10);
        let frames = [
            (FrameKind::Full, 20_000, 1_000, 3),
            (FrameKind::Full, 16_000, 300, 1),
            (FrameKind::Full, 5_000, 200, 1),
            (FrameKind::Overlay, 800, 100, 5),
        ];
        let mut at = 0;

        // Act
        for (kind, cpu, present, times) in frames {
            for _ in 0..times {
                let mut frame = sample(kind, cpu, context);
                frame.present_micros = present;
                segments.frame(at, &frame);
                at += STEP;
            }
        }

        // Assert
        let open = segments.open().copied();
        let full = open.map(|s| *s.kind(FrameKind::Full));
        assert_eq!(full.map(|k| k.frames), Some(5));
        assert_eq!(full.map(|k| k.cpu.max()), Some(20_000));
        assert_eq!(full.map(|k| k.present.max()), Some(1_000));
        assert_eq!(full.map(|k| k.over_budget), Some(3));
        let overlay = open.map(|s| *s.kind(FrameKind::Overlay));
        assert_eq!(overlay.map(|k| (k.frames, k.over_budget)), Some((5, 0)));
        let moved = open.map(|s| *s.kind(FrameKind::Moved));
        assert_eq!(moved.map(|k| k.frames), Some(0));
        assert_eq!(open.map(|s| s.frames()), Some(10));
    }

    #[test]
    fn segments_full_list_merges_oldest_into_earlier() {
        // Arrange
        let mut segments = Segments::new();
        let marks = u32::try_from(MAX_SEGMENTS).unwrap_or(u32::MAX) + 5;
        let mut at = 0;

        // Act: two frames, then a mark, again and again.
        for number in 1..=marks {
            at = run(&mut segments, at, at + 2 * STEP, ctx(1.0, 10));
            segments.mark(at, number);
        }
        let end = run(&mut segments, at, at + 2 * STEP, ctx(1.0, 10));

        // Assert
        assert_eq!(segments.closed().len(), MAX_SEGMENTS);
        let earlier = segments.earlier().copied();
        assert_eq!(earlier.map(|s| s.reason), Some(Reason::Earlier));
        assert_eq!(earlier.map(|s| s.merged), Some(5));
        assert_eq!(earlier.map(|s| s.start), Some(0));
        assert_eq!(segments.closed()[0].reason, Reason::Mark(5));
        let kept: u32 = segments.closed().iter().map(Segment::frames).sum();
        let total = kept
            + earlier.map_or(0, |s| s.frames())
            + segments.open().map_or(0, Segment::frames);
        assert_eq!(total, frames_between(0, end));
    }

    #[test]
    fn segments_recording_frames_never_grows_capacity() {
        // Arrange
        let mut segments = Segments::new();
        let allocated = segments.allocated();
        let mut at = 0;

        // Act: zoom changes held for 3 s and a mark every 100 frames.
        for n in 0..10_000_u32 {
            let zoom = if (at / (3 * SEC)) % 2 == 0 { 1.0 } else { 0.25 };
            let kind = if n % 3 == 0 {
                FrameKind::Full
            } else {
                FrameKind::Overlay
            };
            segments.frame(at, &sample(kind, n * 7, ctx(zoom, n)));
            if n % 100 == 0 {
                segments.mark(at, n / 100 + 1);
            }
            at += STEP;
        }

        // Assert
        assert!(allocated >= MAX_SEGMENTS, "{allocated}");
        assert_eq!(segments.allocated(), allocated);
        assert!(segments.earlier().is_some());
    }
}
