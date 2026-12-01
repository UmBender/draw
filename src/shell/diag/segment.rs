//! Segments of a session: frame time sums split by marks and by changes of
//! zoom band, tool, page and document size band (T200, ADR-T200-1).
//!
//! Sums are kept as the session runs, so they cover the whole session
//! whatever the flight recorder's ring forgot. Every value here is a
//! number or an enum: no typed text can enter a segment. Recording a frame
//! allocates nothing: the closed list is allocated once and segments are
//! fixed-size values.

use std::fmt;

use crate::core::command::Tool;
use crate::shell::diag::event::FrameKind;

/// How long a new zoom band, tool, page or size band must hold before it
/// starts a segment, in microseconds.
pub const HOLD_MICROS: u64 = 2_000_000;

/// Buckets in a frame time [`Histogram`].
pub const BUCKETS: usize = 64;

/// Closed segments kept before the oldest merge into the `earlier` row.
pub const MAX_SEGMENTS: usize = 64;

/// Frames with more CPU time than this are over budget (ADR-T24-5).
pub const OVER_BUDGET_MICROS: u32 = 16_000;

/// Upper edge of the first histogram bucket, in microseconds.
const FIRST_EDGE: u32 = 64;

/// Zoom below this is [`ZoomBand::Far`].
const FAR_BELOW: f32 = 0.5;

/// Zoom above this is [`ZoomBand::Near`].
const NEAR_ABOVE: f32 = 2.0;

/// How far the view is zoomed, in the owner's three bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZoomBand {
    /// Below 50 %.
    Far,
    /// From 50 % to 200 %, both included.
    Mid,
    /// Above 200 %.
    Near,
}

impl ZoomBand {
    /// Every band, farthest first.
    pub const ALL: [Self; 3] = [Self::Far, Self::Mid, Self::Near];

    /// The band of `zoom`; a non-finite zoom is [`ZoomBand::Mid`].
    #[must_use]
    pub fn of(zoom: f32) -> Self {
        todo!("{zoom}")
    }

    /// Whether the finite `zoom` lies in this band.
    #[must_use]
    pub fn contains(self, zoom: f32) -> bool {
        todo!("{zoom}")
    }

    /// The band's name in logs and dumps.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Far => "far",
            Self::Mid => "mid",
            Self::Near => "near",
        }
    }
}

/// How large the document is, by decades of shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SizeBand {
    /// Fewer than 100 shapes.
    Small,
    /// 100 to 999 shapes.
    Medium,
    /// 1 000 to 9 999 shapes.
    Large,
    /// 10 000 shapes or more.
    Huge,
}

impl SizeBand {
    /// Every band, smallest first.
    pub const ALL: [Self; 4] = [Self::Small, Self::Medium, Self::Large, Self::Huge];

    /// The band of a document of `shapes` shapes.
    #[must_use]
    pub fn of(shapes: u32) -> Self {
        todo!("{shapes}")
    }

    /// Whether `shapes` lies in this band.
    #[must_use]
    pub const fn contains(self, shapes: u32) -> bool {
        todo!()
    }

    /// The band's name in logs and dumps.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Small => "<100",
            Self::Medium => "100-999",
            Self::Large => "1k-9k",
            Self::Huge => "10k+",
        }
    }
}

/// `zoom` in thousandths, rounded and saturated; a non-finite zoom is
/// `1000`.
#[must_use]
pub fn zoom_milli(zoom: f32) -> u32 {
    todo!("{zoom}")
}

/// The situation a frame was drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Context {
    /// Zoom in thousandths: `1000` is 100 %.
    pub zoom_milli: u32,
    /// The band of the zoom, taken before rounding.
    pub zoom_band: ZoomBand,
    /// Shapes in the document.
    pub shapes: u32,
    /// The pointer tool.
    pub tool: Tool,
    /// The page, `0` for page 1, saturated.
    pub page: u8,
}

impl Context {
    /// The context of a frame at `zoom` (pixels per world unit) with
    /// `shapes` shapes, `tool` and page `page` (`0` for page 1).
    #[must_use]
    pub fn new(zoom: f32, shapes: u32, tool: Tool, page: usize) -> Self {
        todo!("{zoom} {shapes} {tool:?} {page}")
    }

    /// What a segment is split by.
    #[must_use]
    pub fn key(&self) -> Key {
        todo!()
    }
}

/// The fields whose change, once held, starts a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// The zoom band.
    pub zoom: ZoomBand,
    /// The document size band.
    pub size: SizeBand,
    /// The pointer tool.
    pub tool: Tool,
    /// The page, `0` for page 1.
    pub page: u8,
}

/// One frame as the segments see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSample {
    /// What the frame re-rendered.
    pub kind: FrameKind,
    /// CPU time in microseconds (ADR-T200-1 §2).
    pub cpu_micros: u32,
    /// Present and wait time in microseconds (ADR-T200-1 §2).
    pub present_micros: u32,
    /// The situation it was drawn in.
    pub context: Context,
}

/// Why a segment started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The session started.
    Start,
    /// The user dropped this mark.
    Mark(u32),
    /// The zoom band changed and held.
    Zoom,
    /// The tool changed and held.
    Tool,
    /// The page changed and held.
    Page,
    /// The document size band changed and held.
    Size,
    /// The row of the oldest segments, merged when the list was full.
    Earlier,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start => f.write_str("start"),
            Self::Mark(number) => write!(f, "mark {number}"),
            Self::Zoom => f.write_str("zoom"),
            Self::Tool => f.write_str("tool"),
            Self::Page => f.write_str("page"),
            Self::Size => f.write_str("size"),
            Self::Earlier => f.write_str("earlier"),
        }
    }
}

/// The bucket of a frame time of `micros`: bucket 0 is below 64 µs, then
/// four buckets per octave; the last one is open-ended.
#[must_use]
pub fn bucket_of(micros: u32) -> usize {
    todo!("{micros}")
}

/// The microseconds bucket `bucket` holds, as `low..high`.
#[must_use]
pub fn bucket_bounds(bucket: usize) -> (u64, u64) {
    todo!("{bucket}")
}

/// Frame times in fixed buckets, with the count and the maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Histogram {
    buckets: [u32; BUCKETS],
    count: u32,
    max: u32,
}

impl Histogram {
    /// No frames.
    pub const EMPTY: Self = Self {
        buckets: [0; BUCKETS],
        count: 0,
        max: 0,
    };

    /// Adds a frame time of `micros`.
    pub fn record(&mut self, micros: u32) {
        todo!("{micros}")
    }

    /// Adds every frame time of `other`.
    pub fn absorb(&mut self, other: &Self) {
        todo!("{other:?}")
    }

    /// Frames recorded, saturated.
    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    /// The longest frame time recorded, `0` for none.
    #[must_use]
    pub const fn max(&self) -> u32 {
        self.max
    }

    /// The `pct`-th percentile (nearest rank), as a value inside the bucket
    /// that holds it; `0` for no frames.
    #[must_use]
    pub fn percentile(&self, pct: u32) -> u32 {
        todo!("{pct}")
    }
}

/// The sums of one redraw kind in a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindStats {
    /// Frames of this kind.
    pub frames: u32,
    /// Their CPU times.
    pub cpu: Histogram,
    /// Their present times.
    pub present: Histogram,
    /// Frames with CPU time over [`OVER_BUDGET_MICROS`].
    pub over_budget: u32,
}

impl KindStats {
    /// No frames.
    pub const EMPTY: Self = Self {
        frames: 0,
        cpu: Histogram::EMPTY,
        present: Histogram::EMPTY,
        over_budget: 0,
    };
}

/// A stretch of the session in one situation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    /// Start, in microseconds since the recorder started.
    pub start: u64,
    /// End: the last frame, or where the next segment began.
    pub end: u64,
    /// Why it started.
    pub reason: Reason,
    /// Its situation.
    pub key: Key,
    /// Lowest and highest zoom of its frames, in thousandths.
    pub zoom_milli: (u32, u32),
    /// Fewest and most shapes of its frames.
    pub shapes: (u32, u32),
    /// Sums per redraw kind, by [`FrameKind::index`].
    pub kinds: [KindStats; FrameKind::COUNT],
    /// How many segments it holds: 1, or more for the `earlier` row.
    pub merged: u32,
}

impl Segment {
    /// An empty segment starting at `at` for `reason` in `context`.
    #[must_use]
    pub fn new(at: u64, reason: Reason, context: &Context) -> Self {
        todo!("{at} {reason} {context:?}")
    }

    /// The sums of redraw kind `kind`.
    #[must_use]
    pub fn kind(&self, kind: FrameKind) -> &KindStats {
        &self.kinds[kind.index()]
    }

    /// Frames of every kind, saturated.
    #[must_use]
    pub fn frames(&self) -> u32 {
        todo!()
    }

    /// End minus start, in microseconds.
    #[must_use]
    pub const fn length(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }
}

/// The segments of a session: the closed ones, the open one and a pending
/// one whose situation has not yet held for [`HOLD_MICROS`].
#[derive(Debug, Clone)]
pub struct Segments {
    /// Closed segments, oldest first; allocated once.
    closed: Vec<Segment>,
    /// The oldest segments, merged when `closed` was full.
    earlier: Option<Segment>,
    /// The segment frames go to.
    open: Option<Segment>,
    /// Frames in a new situation that has not held yet.
    pending: Option<Segment>,
    /// The context of the latest frame.
    last: Option<Context>,
    /// Why the next segment starts, when a mark came before any frame.
    next_reason: Reason,
}

impl Default for Segments {
    fn default() -> Self {
        Self::new()
    }
}

impl Segments {
    /// No segments yet; the closed list is allocated here, once.
    #[must_use]
    pub fn new() -> Self {
        todo!()
    }

    /// Adds a frame drawn at `at` (microseconds since start).
    pub fn frame(&mut self, at: u64, sample: &FrameSample) {
        todo!("{at} {sample:?}")
    }

    /// Ends the open segment at `at` for mark `number`.
    pub fn mark(&mut self, at: u64, number: u32) {
        todo!("{at} {number}")
    }

    /// Closed segments, oldest first.
    #[must_use]
    pub fn closed(&self) -> &[Segment] {
        &self.closed
    }

    /// The row of the oldest segments, merged when the list was full.
    #[must_use]
    pub fn earlier(&self) -> Option<&Segment> {
        self.earlier.as_ref()
    }

    /// The segment frames go to.
    #[must_use]
    pub fn open(&self) -> Option<&Segment> {
        self.open.as_ref()
    }

    /// Frames in a new situation that has not held yet.
    #[must_use]
    pub fn pending(&self) -> Option<&Segment> {
        self.pending.as_ref()
    }

    /// Closed segments the list has room for without allocating.
    #[must_use]
    pub fn allocated(&self) -> usize {
        self.closed.capacity()
    }

    /// Writes the `segments:` section of a dump into `out`.
    pub fn write(&self, out: &mut String) {
        todo!("{}", out.len())
    }
}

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
