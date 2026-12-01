//! The compact report beside each dump (T201, ADR-T201-1).

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::command::Tool;
    use crate::shell::diag::event::{Event, FrameKind, Record};
    use crate::shell::diag::segment::{Context, FrameSample, HOLD_MICROS, Segments};
    use proptest::prelude::*;

    const STEP: u64 = 16_000;

    fn header() -> Header {
        Header {
            version: "2.0.2".to_owned(),
            build: "abc123".to_owned(),
            backend: "wayland".to_owned(),
            tablet: "pen".to_owned(),
            uptime_secs: 125,
            anomalies: vec![("key repeat burst".to_owned(), 2)],
        }
    }

    fn sample(kind: FrameKind, cpu: u32, context: Context) -> FrameSample {
        FrameSample {
            kind,
            cpu_micros: cpu,
            present_micros: 500,
            context,
        }
    }

    /// Frames of `kind` every [`STEP`] from `from` for `length` µs; the
    /// time after the last one.
    fn run(
        segments: &mut Segments,
        from: u64,
        length: u64,
        kind: FrameKind,
        cpu: u32,
        context: Context,
    ) -> u64 {
        let mut at = from;
        while at < from + length {
            segments.frame(at, &sample(kind, cpu, context));
            at += STEP;
        }
        at
    }

    fn two_segments() -> Segments {
        let mut segments = Segments::new();
        let mid = Context::new(1.0, 10, Tool::Pen, 0);
        let far = Context::new(0.25, 500, Tool::Select, 0);
        let at = run(&mut segments, 0, 3_000_000, FrameKind::Overlay, 1000, mid);
        run(&mut segments, at, 3_000_000, FrameKind::Full, 30_000, far);
        segments
    }

    fn frame(micros: u64, cpu: u32) -> Record {
        Record {
            micros,
            event: Event::Frame {
                kind: FrameKind::Full,
                micros: cpu,
                present: 700,
                shapes: 42,
                zoom: 250,
            },
        }
    }

    #[test]
    fn report_build_holds_header_segments_and_worst_frames() {
        // Arrange
        let segments = two_segments();
        let records = [frame(1_000_000, 9000)];

        // Act
        let report = Report::build(header(), &segments, records.iter());

        // Assert
        assert_eq!(report.header, header());
        assert_eq!(report.omitted, 0);
        assert_eq!(report.segments.len(), 2);
        let first = &report.segments[0];
        assert_eq!(first.zoom, ZoomBand::Mid);
        assert_eq!(first.size, SizeBand::Small);
        assert_eq!(first.tool, Tool::Pen);
        assert_eq!(first.kinds.len(), 1);
        assert_eq!(first.kinds[0].kind, FrameKind::Overlay);
        assert_eq!(report.segments[1].zoom, ZoomBand::Far);
        assert_eq!(report.segments[1].kinds[0].over_budget, report.segments[1].kinds[0].frames);
        assert_eq!(report.worst.len(), 1);
        assert_eq!(report.worst[0].cpu, 9000);
        assert_eq!(report.worst[0].shapes, 42);
        assert_eq!(report.worst[0].zoom_pct, 25);
    }

    #[test]
    fn report_worst_frames_are_the_longest_first() {
        // Arrange
        let records: Vec<Record> = (0..9)
            .map(|i| frame(1_000_000 + u64::from(i) * 1000, 1000 * (i + 1)))
            .collect();

        // Act
        let report = Report::build(header(), &Segments::new(), records.iter());

        // Assert
        let cpu: Vec<u32> = report.worst.iter().map(|worst| worst.cpu).collect();
        assert_eq!(cpu, [9000, 8000, 7000, 6000, 5000]);
        assert_eq!(report.worst.len(), WORST_FRAMES);
    }

    #[test]
    fn report_leaves_out_kinds_without_frames() {
        // Arrange
        let segments = two_segments();

        // Act
        let text = Report::build(header(), &segments, [].iter()).render();

        // Assert
        assert_eq!(text.matches("  kind overlay").count(), 1);
        assert_eq!(text.matches("  kind full").count(), 1);
        assert!(!text.contains("kind append"), "{text}");
        assert!(!text.contains("kind moved"), "{text}");
    }

    #[test]
    fn report_of_full_segment_list_fits_the_cap() {
        // Arrange: more than 64 segments, every kind in each.
        let mut segments = Segments::new();
        let mut at = 0;
        for n in 0..80_u32 {
            let tool = Tool::ALL[usize::try_from(n).unwrap_or(0) % Tool::ALL.len()];
            let context = Context::new(1.0, n * 400, tool, usize::try_from(n % 6).unwrap_or(0));
            for kind in FrameKind::ALL {
                at = run(&mut segments, at, 2 * HOLD_MICROS, kind, 12_345 + n, context);
            }
        }
        let mut head = header();
        head.anomalies = (0..5).map(|i| (format!("anomaly number {i}"), 1000)).collect();

        // Act
        let report = Report::build(head, &segments, [].iter());
        let text = report.render();

        // Assert
        assert!(text.len() <= REPORT_CAP, "{} bytes", text.len());
        assert!(report.omitted > 0, "the list should not fit");
        assert_eq!(Report::parse(&text), Ok(report));
    }

    #[test]
    fn report_parse_returns_what_was_rendered() {
        // Arrange
        let mut segments = two_segments();
        segments.mark(7_000_000, 1);
        let records = [frame(2_000_000, 31_000), frame(3_000_000, 8000)];
        let report = Report::build(header(), &segments, records.iter());

        // Act
        let parsed = Report::parse(&report.render());

        // Assert
        assert_eq!(parsed, Ok(report));
    }

    #[test]
    fn report_parse_names_the_bad_line() {
        // Arrange
        let text = Report::build(header(), &two_segments(), [].iter()).render();
        let broken: Vec<String> = text
            .lines()
            .map(|line| {
                if line.starts_with("seg 2 ") {
                    "seg 2 start soon".to_owned()
                } else {
                    line.to_owned()
                }
            })
            .collect();
        let line = broken.iter().position(|l| l == "seg 2 start soon");

        // Act
        let error = Report::parse(&broken.join("\n")).expect_err("bad line");

        // Assert
        assert_eq!(Some(error.line), line.map(|index| index + 1));
        assert!(error.to_string().starts_with(&format!("line {}:", error.line)));
    }

    #[test]
    fn report_parse_refuses_a_newer_version() {
        // Arrange
        let text = Report::build(header(), &Segments::new(), [].iter())
            .render()
            .replacen("draw report v1", "draw report v2", 1);

        // Act
        let error = Report::parse(&text).expect_err("newer");

        // Assert
        assert_eq!(error.line, 1);
        assert!(error.message.contains("v2"), "{}", error.message);
        assert_eq!(Report::parse("").expect_err("empty").line, 1);
        assert_eq!(Report::parse("hello\n").expect_err("foreign").line, 1);
    }

    proptest! {
        #[test]
        fn report_parse_of_any_text_never_panics(text in ".{0,400}") {
            let _ = Report::parse(&text);
            let _ = Report::parse(&format!("draw report v1\n{text}"));
        }
    }

    fn row(zoom: ZoomBand, tool: Tool, kind: FrameKind, p50: u32) -> SegmentRow {
        SegmentRow {
            start_ms: 0,
            length_ms: 1000,
            reason: Reason::Start,
            zoom,
            size: SizeBand::Small,
            tool,
            page: 0,
            zoom_pct: (100, 100),
            shapes: (1, 1),
            merged: 1,
            kinds: vec![KindRow {
                kind,
                frames: 10,
                over_budget: 0,
                cpu: Percentiles {
                    p50,
                    p95: p50 * 2,
                    max: p50 * 4,
                },
                present: Percentiles::default(),
            }],
        }
    }

    fn report_of(rows: Vec<SegmentRow>) -> Report {
        Report {
            header: header(),
            omitted: 0,
            segments: rows,
            worst: Vec::new(),
        }
    }

    #[test]
    fn compare_pairs_segments_in_order() {
        // Arrange: two `mid pen` segments on each side, in order.
        let a = report_of(vec![
            row(ZoomBand::Mid, Tool::Pen, FrameKind::Full, 1000),
            row(ZoomBand::Mid, Tool::Pen, FrameKind::Full, 5000),
        ]);
        let b = report_of(vec![
            row(ZoomBand::Mid, Tool::Pen, FrameKind::Full, 1500),
            row(ZoomBand::Mid, Tool::Pen, FrameKind::Full, 4000),
        ]);

        // Act
        let text = compare(&a, &b);

        // Assert: first pairs with first, second with second.
        assert!(text.contains("seg 1 / seg 1"), "{text}");
        assert!(text.contains("seg 2 / seg 2"), "{text}");
        assert!(text.contains("+0.500"), "{text}");
        assert!(text.contains("-1.000"), "{text}");
    }

    #[test]
    fn compare_prints_signed_changes() {
        // Arrange
        let a = report_of(vec![row(ZoomBand::Far, Tool::Pen, FrameKind::Full, 2000)]);
        let b = report_of(vec![row(ZoomBand::Far, Tool::Pen, FrameKind::Full, 3000)]);

        // Act
        let text = compare(&a, &b);

        // Assert: p50 +1.000, p95 +2.000, max +4.000 ms.
        assert!(text.contains("p50 +1.000"), "{text}");
        assert!(text.contains("p95 +2.000"), "{text}");
        assert!(text.contains("max +4.000"), "{text}");
        assert!(compare(&a, &a).contains("p50 +0.000"));
    }

    #[test]
    fn compare_lists_unmatched_segments() {
        // Arrange
        let a = report_of(vec![
            row(ZoomBand::Far, Tool::Pen, FrameKind::Full, 2000),
            row(ZoomBand::Near, Tool::Line, FrameKind::Full, 2000),
        ]);
        let b = report_of(vec![
            row(ZoomBand::Far, Tool::Pen, FrameKind::Full, 2000),
            row(ZoomBand::Mid, Tool::Rect, FrameKind::Full, 2000),
        ]);

        // Act
        let text = compare(&a, &b);

        // Assert
        assert!(text.contains("only in A: seg 2"), "{text}");
        assert!(text.contains("only in B: seg 2"), "{text}");
    }

    #[test]
    fn show_prints_one_file_and_compares_two() -> std::io::Result<()> {
        // Arrange
        let dir = std::env::temp_dir().join(format!("draw-report-show-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        let report = Report::build(header(), &two_segments(), [].iter());
        std::fs::write(&a, report.render())?;
        std::fs::write(&b, report.render())?;

        // Act
        let one = show(&a, None);
        let two = show(&a, Some(&b));
        let missing = show(&dir.join("none.txt"), None);
        std::fs::write(&b, "not a report\n")?;
        let bad = show(&a, Some(&b));

        // Assert
        assert_eq!(one, Ok(report.render()));
        assert!(two.is_ok_and(|text| text.starts_with("draw report v1") && text.contains("compared")));
        assert!(missing.is_err());
        assert!(bad.is_err_and(|problem| problem.contains("line 1")));
        std::fs::remove_dir_all(&dir)
    }
}
