//! The compact report beside each dump (T201, ADR-T201-1).
//!
//! One plain-text form serves the person and the program: [`Report::render`]
//! writes it, [`Report::parse`] reads it back, [`compare`] sets two of them
//! side by side. Only numbers and enums enter a report; no typed text can.

use std::fmt;
use std::fmt::Write as _;
use std::path::Path;

use crate::core::command::Tool;
use crate::shell::diag::event::{Event, FrameKind, Millis, Record, zoom_percent};
use crate::shell::diag::segment::{Histogram, Reason, Segment, Segments, SizeBand, ZoomBand};

/// The first line of a report, and its version.
pub const REPORT_VERSION: u32 = 1;

/// The most bytes a report may have.
pub const REPORT_CAP: usize = 16 * 1024;

/// Worst frames a report lists.
pub const WORST_FRAMES: usize = 5;

/// What a report says about the session as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// Crate version.
    pub version: String,
    /// GNU build id of the binary, or `unknown`.
    pub build: String,
    /// Window backend.
    pub backend: String,
    /// Pen tablet mode.
    pub tablet: String,
    /// Seconds from the start to the dump.
    pub uptime_secs: u64,
    /// Anomalies seen, by description, with their counts; none is left out
    /// for a count of zero.
    pub anomalies: Vec<(String, u32)>,
}

/// The median, the 95th percentile and the longest of some times, in
/// microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Percentiles {
    /// Median.
    pub p50: u32,
    /// 95th percentile.
    pub p95: u32,
    /// Longest.
    pub max: u32,
}

/// One redraw kind of a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindRow {
    /// The kind.
    pub kind: FrameKind,
    /// Frames of it.
    pub frames: u32,
    /// Frames with CPU time over 16 ms.
    pub over_budget: u32,
    /// CPU times.
    pub cpu: Percentiles,
    /// Present times.
    pub present: Percentiles,
}

/// One segment of the session, to the millisecond.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentRow {
    /// Start, in milliseconds since the recorder started.
    pub start_ms: u64,
    /// Length in milliseconds.
    pub length_ms: u64,
    /// Why it started.
    pub reason: Reason,
    /// Zoom band.
    pub zoom: ZoomBand,
    /// Document size band.
    pub size: SizeBand,
    /// Pointer tool.
    pub tool: Tool,
    /// Page, `0` for page 1.
    pub page: u8,
    /// Lowest and highest zoom in whole percent.
    pub zoom_pct: (u32, u32),
    /// Fewest and most shapes.
    pub shapes: (u32, u32),
    /// Segments it holds: more than 1 only for the `earlier` row.
    pub merged: u32,
    /// The redraw kinds that had frames.
    pub kinds: Vec<KindRow>,
}

/// One slow frame and the situation it was drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorstFrame {
    /// Milliseconds since the recorder started.
    pub at_ms: u64,
    /// What it re-rendered.
    pub kind: FrameKind,
    /// CPU time in microseconds.
    pub cpu: u32,
    /// Present time in microseconds.
    pub present: u32,
    /// Shapes in the document.
    pub shapes: u32,
    /// Zoom in whole percent.
    pub zoom_pct: u32,
}

/// A whole report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The session.
    pub header: Header,
    /// Segments left out to keep to [`REPORT_CAP`].
    pub omitted: u32,
    /// The segments kept, oldest first.
    pub segments: Vec<SegmentRow>,
    /// The longest frames, longest first.
    pub worst: Vec<WorstFrame>,
}

/// Why a report could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// The line, from 1.
    pub line: usize,
    /// What is wrong with it.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

impl Report {
    /// The report of `segments` and the frames among `records`, under
    /// `header`, cut to [`REPORT_CAP`].
    #[must_use]
    pub fn build<'a>(
        header: Header,
        segments: &Segments,
        records: impl Iterator<Item = &'a Record>,
    ) -> Self {
        let mut worst: Vec<WorstFrame> = records
            .filter_map(|record| {
                let Event::Frame {
                    kind,
                    micros,
                    present,
                    shapes,
                    zoom,
                } = record.event
                else {
                    return None;
                };
                Some(WorstFrame {
                    at_ms: record.micros / 1000,
                    kind,
                    cpu: micros,
                    present,
                    shapes,
                    zoom_pct: zoom_percent(zoom),
                })
            })
            .collect();
        // Stable: of two equal times the earlier stays first.
        worst.sort_by_key(|frame| std::cmp::Reverse(frame.cpu));
        worst.truncate(WORST_FRAMES);
        let rows = segments
            .earlier()
            .into_iter()
            .chain(segments.closed())
            .chain(segments.open())
            .chain(segments.pending())
            .map(row_of)
            .collect();
        let mut report = Self {
            header,
            omitted: 0,
            segments: rows,
            worst,
        };
        while report.render().len() > REPORT_CAP {
            // Leave out the segment with the fewest frames, the oldest of
            // them: the busy ones are what a report is for.
            let Some(index) = report
                .segments
                .iter()
                .enumerate()
                .min_by_key(|(index, row)| (row.frames(), *index))
                .map(|(index, _)| index)
            else {
                break;
            };
            report.segments.remove(index);
            report.omitted = report.omitted.saturating_add(1);
        }
        report
    }

    /// The report as text.
    #[must_use]
    pub fn render(&self) -> String {
        let one_line = |text: &str| text.replace(['\n', '\r'], " ");
        let header = &self.header;
        let mut out = String::with_capacity(4096);
        // Writing to a String cannot fail.
        let _ = writeln!(out, "draw report v{REPORT_VERSION}");
        let _ = writeln!(out, "version {}", one_line(&header.version));
        let _ = writeln!(out, "build {}", one_line(&header.build));
        let _ = writeln!(out, "backend {}", one_line(&header.backend));
        let _ = writeln!(out, "tablet {}", one_line(&header.tablet));
        let _ = writeln!(out, "uptime {} s", header.uptime_secs);
        for (name, count) in &header.anomalies {
            let _ = writeln!(out, "anomaly {} = {count}", one_line(name));
        }
        let _ = writeln!(
            out,
            "segments {} omitted {}",
            self.segments.len(),
            self.omitted
        );
        out.push_str("# times in ms; p50 p95 max; over16 counts CPU frames over 16 ms\n");
        for (index, row) in self.segments.iter().enumerate() {
            let _ = writeln!(
                out,
                "seg {} start {} length {} reason {} zoom {} {}-{}% size {} tool {:?} page {} shapes {}-{} merged {}",
                index + 1,
                Secs(row.start_ms),
                Secs(row.length_ms),
                row.reason,
                row.zoom.name(),
                row.zoom_pct.0,
                row.zoom_pct.1,
                row.size.name(),
                row.tool,
                u16::from(row.page) + 1,
                row.shapes.0,
                row.shapes.1,
                row.merged,
            );
            for kind in &row.kinds {
                let _ = writeln!(
                    out,
                    "  kind {} frames {} over16 {} cpu {} present {}",
                    kind.kind.name(),
                    kind.frames,
                    kind.over_budget,
                    kind.cpu,
                    kind.present,
                );
            }
        }
        let _ = writeln!(out, "worst {}", self.worst.len());
        for frame in &self.worst {
            let _ = writeln!(
                out,
                "frame at {} s {} cpu {} present {} shapes {} zoom {}%",
                Secs(frame.at_ms),
                frame.kind.name(),
                Millis(frame.cpu),
                Millis(frame.present),
                frame.shapes,
                frame.zoom_pct,
            );
        }
        out
    }

    /// Reads a report written by [`Report::render`].
    ///
    /// # Errors
    ///
    /// A [`ParseError`] naming the first line that is not valid, a newer
    /// version included.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(index, line)| (index + 1, line));
        let (_, first) = lines.next().unwrap_or((1, ""));
        check_first_line(first).map_err(|message| ParseError { line: 1, message })?;
        let mut parsed = Parsing::default();
        let mut last = 1;
        for (number, line) in lines {
            last = number;
            parsed.line(line).map_err(|message| ParseError {
                line: number,
                message,
            })?;
        }
        parsed.finish().map_err(|message| ParseError {
            line: last,
            message,
        })
    }
}

/// Accepts `draw report v1`; a newer or foreign first line is an error.
fn check_first_line(line: &str) -> Result<(), String> {
    let Some(version) = line.trim().strip_prefix("draw report v") else {
        return Err("not a draw report (expected `draw report v1`)".to_owned());
    };
    match version.parse::<u32>() {
        Ok(REPORT_VERSION) => Ok(()),
        Ok(newer) if newer > REPORT_VERSION => Err(format!(
            "report version v{newer} is newer than v{REPORT_VERSION}, which this draw reads"
        )),
        _ => Err(format!("unknown report version `v{version}`")),
    }
}

/// A report being read.
#[derive(Default)]
struct Parsing {
    version: Option<String>,
    build: Option<String>,
    backend: Option<String>,
    tablet: Option<String>,
    uptime: Option<u64>,
    anomalies: Vec<(String, u32)>,
    counts: Option<(usize, u32)>,
    segments: Vec<SegmentRow>,
    worst_count: Option<usize>,
    worst: Vec<WorstFrame>,
}

impl Parsing {
    /// Takes one line after the first.
    fn line(&mut self, line: &str) -> Result<(), String> {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return Ok(());
        }
        let (word, rest) = trimmed.split_once(' ').unwrap_or((trimmed, ""));
        let rest = rest.trim();
        match word {
            "version" => self.version = Some(rest.to_owned()),
            "build" => self.build = Some(rest.to_owned()),
            "backend" => self.backend = Some(rest.to_owned()),
            "tablet" => self.tablet = Some(rest.to_owned()),
            "uptime" => {
                let secs = rest.strip_suffix(" s").unwrap_or(rest);
                self.uptime = Some(number(secs, "uptime")?);
            }
            "anomaly" => {
                let (name, count) = rest
                    .rsplit_once(" = ")
                    .ok_or("an anomaly line reads `anomaly <name> = <count>`")?;
                self.anomalies
                    .push((name.to_owned(), number(count, "anomaly count")?));
            }
            "segments" => {
                let mut words = Words::new(rest);
                let kept = words.number("segment count")?;
                words.expect("omitted")?;
                let omitted = words.number("omitted count")?;
                words.end()?;
                self.counts = Some((kept, omitted));
            }
            "seg" => self.segments.push(parse_segment(rest)?),
            "kind" => {
                let kind = parse_kind(rest)?;
                self.segments
                    .last_mut()
                    .ok_or("a `kind` line before any `seg` line")?
                    .kinds
                    .push(kind);
            }
            "worst" => self.worst_count = Some(number(rest, "worst count")?),
            "frame" => self.worst.push(parse_frame(rest)?),
            other => return Err(format!("unknown word `{other}`")),
        }
        Ok(())
    }

    /// The report, once every line is in.
    fn finish(self) -> Result<Report, String> {
        let missing = |what: &str| format!("the report has no `{what}` line");
        let (kept, omitted) = self.counts.ok_or_else(|| missing("segments"))?;
        if kept != self.segments.len() {
            return Err(format!(
                "`segments` says {kept}, but {} follow",
                self.segments.len()
            ));
        }
        let worst = self.worst_count.ok_or_else(|| missing("worst"))?;
        if worst != self.worst.len() {
            return Err(format!(
                "`worst` says {worst}, but {} follow",
                self.worst.len()
            ));
        }
        Ok(Report {
            header: Header {
                version: self.version.ok_or_else(|| missing("version"))?,
                build: self.build.ok_or_else(|| missing("build"))?,
                backend: self.backend.ok_or_else(|| missing("backend"))?,
                tablet: self.tablet.ok_or_else(|| missing("tablet"))?,
                uptime_secs: self.uptime.ok_or_else(|| missing("uptime"))?,
                anomalies: self.anomalies,
            },
            omitted,
            segments: self.segments,
            worst: self.worst,
        })
    }
}

/// `text` as a number, or an error naming `what`.
fn number<T: std::str::FromStr>(text: &str, what: &str) -> Result<T, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("`{text}` is not a valid {what}"))
}

/// The words of a line, read in order.
struct Words<'a>(std::str::SplitWhitespace<'a>);

impl<'a> Words<'a> {
    fn new(text: &'a str) -> Self {
        Self(text.split_whitespace())
    }

    fn next(&mut self, what: &str) -> Result<&'a str, String> {
        self.0.next().ok_or_else(|| format!("missing {what}"))
    }

    fn expect(&mut self, word: &str) -> Result<(), String> {
        let found = self.next(&format!("`{word}`"))?;
        if found == word {
            Ok(())
        } else {
            Err(format!("expected `{word}`, found `{found}`"))
        }
    }

    fn number<T: std::str::FromStr>(&mut self, what: &str) -> Result<T, String> {
        let text = self.next(what)?;
        number(text, what)
    }

    /// `word` then a number.
    fn field<T: std::str::FromStr>(&mut self, word: &str) -> Result<T, String> {
        self.expect(word)?;
        self.number(word)
    }

    /// `word` then a time written with three decimals, in thousandths.
    fn time(&mut self, word: &str) -> Result<u64, String> {
        self.expect(word)?;
        self.thousandths(word)
    }

    /// A time written with three decimals, in thousandths.
    fn thousandths(&mut self, what: &str) -> Result<u64, String> {
        let text = self.next(what)?;
        thousandths(text).ok_or_else(|| format!("`{text}` is not a valid {what}"))
    }

    /// A time in milliseconds with three decimals, as microseconds.
    fn millis(&mut self, what: &str) -> Result<u32, String> {
        let value = self.thousandths(what)?;
        u32::try_from(value).map_err(|_| format!("{what} is too large"))
    }

    fn percentiles(&mut self, word: &str) -> Result<Percentiles, String> {
        self.expect(word)?;
        Ok(Percentiles {
            p50: self.millis("p50")?,
            p95: self.millis("p95")?,
            max: self.millis("max")?,
        })
    }

    /// A `low-high` pair, with `suffix` after the second number.
    fn range(&mut self, word: &str, suffix: &str) -> Result<(u32, u32), String> {
        let text = self.next(word)?;
        let (low, high) = text
            .strip_suffix(suffix)
            .and_then(|text| text.split_once('-'))
            .ok_or_else(|| format!("`{text}` is not a valid {word} range"))?;
        Ok((number(low, word)?, number(high, word)?))
    }

    fn end(&mut self) -> Result<(), String> {
        match self.0.next() {
            None => Ok(()),
            Some(extra) => Err(format!("unexpected `{extra}`")),
        }
    }
}

/// `12.345` as `12345`: a number with exactly three decimals, in
/// thousandths.
fn thousandths(text: &str) -> Option<u64> {
    let (whole, frac) = text.split_once('.')?;
    if frac.len() != 3 || !frac.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    whole
        .parse::<u64>()
        .ok()?
        .checked_mul(1000)?
        .checked_add(frac.parse::<u64>().ok()?)
}

/// A `seg` line after its keyword.
fn parse_segment(rest: &str) -> Result<SegmentRow, String> {
    let mut words = Words::new(rest);
    let _index: u32 = words.number("segment number")?;
    let start_ms = words.time("start")?;
    let length_ms = words.time("length")?;
    words.expect("reason")?;
    let reason = match words.next("a reason")? {
        "start" => Reason::Start,
        "zoom" => Reason::Zoom,
        "tool" => Reason::Tool,
        "page" => Reason::Page,
        "size" => Reason::Size,
        "earlier" => Reason::Earlier,
        "mark" => Reason::Mark(words.number("mark number")?),
        other => return Err(format!("unknown reason `{other}`")),
    };
    words.expect("zoom")?;
    let zoom_name = words.next("a zoom band")?;
    let zoom = ZoomBand::ALL
        .into_iter()
        .find(|band| band.name() == zoom_name)
        .ok_or_else(|| format!("unknown zoom band `{zoom_name}`"))?;
    let zoom_pct = words.range("zoom", "%")?;
    words.expect("size")?;
    let size_name = words.next("a size band")?;
    let size = SizeBand::ALL
        .into_iter()
        .find(|band| band.name() == size_name)
        .ok_or_else(|| format!("unknown size band `{size_name}`"))?;
    words.expect("tool")?;
    let tool_name = words.next("a tool")?;
    let tool = Tool::ALL
        .into_iter()
        .find(|tool| format!("{tool:?}") == tool_name)
        .ok_or_else(|| format!("unknown tool `{tool_name}`"))?;
    let page: u16 = words.field("page")?;
    let page = page
        .checked_sub(1)
        .and_then(|page| u8::try_from(page).ok())
        .ok_or("the page is not between 1 and 256")?;
    words.expect("shapes")?;
    let shapes = words.range("shapes", "")?;
    let merged = words.field("merged")?;
    words.end()?;
    Ok(SegmentRow {
        start_ms,
        length_ms,
        reason,
        zoom,
        size,
        tool,
        page,
        zoom_pct,
        shapes,
        merged,
        kinds: Vec::new(),
    })
}

/// The redraw kind called `name`.
fn kind_named(name: &str) -> Result<FrameKind, String> {
    FrameKind::ALL
        .into_iter()
        .find(|kind| kind.name() == name)
        .ok_or_else(|| format!("unknown redraw kind `{name}`"))
}

/// A `kind` line after its keyword.
fn parse_kind(rest: &str) -> Result<KindRow, String> {
    let mut words = Words::new(rest);
    let kind = kind_named(words.next("a redraw kind")?)?;
    let frames = words.field("frames")?;
    let over_budget = words.field("over16")?;
    let cpu = words.percentiles("cpu")?;
    let present = words.percentiles("present")?;
    words.end()?;
    Ok(KindRow {
        kind,
        frames,
        over_budget,
        cpu,
        present,
    })
}

/// A `frame` line after its keyword.
fn parse_frame(rest: &str) -> Result<WorstFrame, String> {
    let mut words = Words::new(rest);
    words.expect("at")?;
    let at_ms = words.thousandths("time")?;
    words.expect("s")?;
    let kind = kind_named(words.next("a redraw kind")?)?;
    words.expect("cpu")?;
    let cpu = words.millis("cpu time")?;
    words.expect("present")?;
    let present = words.millis("present time")?;
    let shapes = words.field("shapes")?;
    words.expect("zoom")?;
    let zoom = words.next("a zoom")?;
    let zoom_pct = zoom
        .strip_suffix('%')
        .ok_or_else(|| format!("`{zoom}` is not a zoom in percent"))?;
    let zoom_pct = number(zoom_pct, "zoom")?;
    words.end()?;
    Ok(WorstFrame {
        at_ms,
        kind,
        cpu,
        present,
        shapes,
        zoom_pct,
    })
}

/// The row of `segment`.
fn row_of(segment: &Segment) -> SegmentRow {
    let kinds = FrameKind::ALL
        .into_iter()
        .map(|kind| (kind, segment.kind(kind)))
        .filter(|(_, stats)| stats.frames > 0)
        .map(|(kind, stats)| KindRow {
            kind,
            frames: stats.frames,
            over_budget: stats.over_budget,
            cpu: Percentiles::of(&stats.cpu),
            present: Percentiles::of(&stats.present),
        })
        .collect();
    SegmentRow {
        start_ms: segment.start / 1000,
        length_ms: segment.length() / 1000,
        reason: segment.reason,
        zoom: segment.key.zoom,
        size: segment.key.size,
        tool: segment.key.tool,
        page: segment.key.page,
        zoom_pct: (
            zoom_percent(segment.zoom_milli.0),
            zoom_percent(segment.zoom_milli.1),
        ),
        shapes: segment.shapes,
        merged: segment.merged,
        kinds,
    }
}

impl Percentiles {
    /// The median, 95th percentile and maximum of `histogram`.
    fn of(histogram: &Histogram) -> Self {
        Self {
            p50: histogram.percentile(50),
            p95: histogram.percentile(95),
            max: histogram.max(),
        }
    }
}

impl fmt::Display for Percentiles {
    /// `p50 p95 max` in milliseconds.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {}",
            Millis(self.p50),
            Millis(self.p95),
            Millis(self.max)
        )
    }
}

impl SegmentRow {
    /// Frames of every kind.
    fn frames(&self) -> u64 {
        self.kinds.iter().map(|kind| u64::from(kind.frames)).sum()
    }

    /// What two segments must share to be compared.
    fn situation(&self) -> (ZoomBand, SizeBand, Tool) {
        (self.zoom, self.size, self.tool)
    }
}

/// Thousandths as `12.345`.
struct Secs(u64);

impl fmt::Display for Secs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:03}", self.0 / 1000, self.0 % 1000)
    }
}

/// `a - b` in thousandths with a sign: `+1.500`, `-0.250`, `+0.000`.
fn change(from: u32, to: u32) -> String {
    let diff = i64::from(to) - i64::from(from);
    let sign = if diff < 0 { '-' } else { '+' };
    let size = diff.unsigned_abs();
    format!("{sign}{}.{:03}", size / 1000, size % 1000)
}

/// The labels of the segments of `report` that share each situation: the
/// n-th of a situation is paired with the n-th of the other report.
fn ordinals(report: &Report) -> Vec<usize> {
    let mut seen: Vec<((ZoomBand, SizeBand, Tool), usize)> = Vec::new();
    report
        .segments
        .iter()
        .map(|row| {
            let key = row.situation();
            if let Some((_, count)) = seen.iter_mut().find(|(known, _)| *known == key) {
                *count += 1;
                *count
            } else {
                seen.push((key, 0));
                0
            }
        })
        .collect()
}

/// `a` and `b` side by side: the change of CPU p50, p95 and maximum per
/// matching segment and kind, then the segments with no partner.
#[must_use]
pub fn compare(a: &Report, b: &Report) -> String {
    let (in_a, in_b) = (ordinals(a), ordinals(b));
    let partner = |situation, ordinal| {
        b.segments
            .iter()
            .zip(&in_b)
            .position(|(row, &n)| row.situation() == situation && n == ordinal)
    };
    let mut out = String::from("compared A with B; changes are B minus A, CPU time in ms\n");
    let mut paired = vec![false; b.segments.len()];
    let mut only_a = Vec::new();
    for (index, (row, &ordinal)) in a.segments.iter().zip(&in_a).enumerate() {
        let Some(other) = partner(row.situation(), ordinal) else {
            only_a.push(index);
            continue;
        };
        paired[other] = true;
        let theirs = &b.segments[other];
        let _ = write!(
            out,
            "seg {} / seg {} {} {} {:?}:",
            index + 1,
            other + 1,
            row.zoom.name(),
            row.size.name(),
            row.tool,
        );
        let mut any = false;
        for kind in &row.kinds {
            let Some(that) = theirs.kinds.iter().find(|that| that.kind == kind.kind) else {
                let _ = write!(out, "\n  {} only in A", kind.kind.name());
                continue;
            };
            any = true;
            let _ = write!(
                out,
                "\n  {} frames {} / {} cpu p50 {} p95 {} max {}",
                kind.kind.name(),
                kind.frames,
                that.frames,
                change(kind.cpu.p50, that.cpu.p50),
                change(kind.cpu.p95, that.cpu.p95),
                change(kind.cpu.max, that.cpu.max),
            );
        }
        for that in &theirs.kinds {
            if !row.kinds.iter().any(|kind| kind.kind == that.kind) {
                let _ = write!(out, "\n  {} only in B", that.kind.name());
            }
        }
        if !any && row.kinds.is_empty() && theirs.kinds.is_empty() {
            out.push_str(" no frames");
        }
        out.push('\n');
    }
    let only_b: Vec<usize> = paired
        .iter()
        .enumerate()
        .filter(|(_, paired)| !**paired)
        .map(|(index, _)| index)
        .collect();
    for (side, report, list) in [("A", a, &only_a), ("B", b, &only_b)] {
        if list.is_empty() {
            continue;
        }
        let names: Vec<String> = list
            .iter()
            .map(|&index| {
                let row = &report.segments[index];
                format!(
                    "seg {} ({} {} {:?})",
                    index + 1,
                    row.zoom.name(),
                    row.size.name(),
                    row.tool
                )
            })
            .collect();
        let _ = writeln!(out, "only in {side}: {}", names.join(", "));
    }
    out
}

/// Reads and parses the report in `path`.
fn read(path: &Path) -> Result<Report, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|problem| format!("{}: {problem}", path.display()))?;
    Report::parse(&text).map_err(|problem| format!("{}: {problem}", path.display()))
}

/// What `draw --report A [B]` prints: the report in file `a`, and the
/// comparison with file `b` when given.
///
/// # Errors
///
/// A message naming the file, and the line for a file that is not a report.
pub fn show(a: &Path, b: Option<&Path>) -> Result<String, String> {
    let first = read(a)?;
    let mut text = first.render();
    if let Some(b) = b {
        let second = read(b)?;
        text.push('\n');
        text.push_str(&compare(&first, &second));
    }
    Ok(text)
}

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
        assert_eq!(
            report.segments[1].kinds[0].over_budget,
            report.segments[1].kinds[0].frames
        );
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
                at = run(
                    &mut segments,
                    at,
                    2 * HOLD_MICROS,
                    kind,
                    12_345 + n,
                    context,
                );
            }
        }
        let mut head = header();
        head.anomalies = (0..5)
            .map(|i| (format!("anomaly number {i}"), 1000))
            .collect();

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
        let Err(error) = Report::parse(&broken.join("\n")) else {
            panic!("a bad line was accepted");
        };

        // Assert
        assert_eq!(Some(error.line), line.map(|index| index + 1));
        assert!(
            error
                .to_string()
                .starts_with(&format!("line {}:", error.line))
        );
    }

    #[test]
    fn report_parse_refuses_a_newer_version() {
        // Arrange
        let text = Report::build(header(), &Segments::new(), [].iter())
            .render()
            .replacen("draw report v1", "draw report v2", 1);

        // Act
        let newer = Report::parse(&text).err();

        // Assert
        let line_of = |text: &str| Report::parse(text).err().map(|error| error.line);
        assert_eq!(newer.as_ref().map(|error| error.line), Some(1));
        assert!(newer.is_some_and(|error| error.message.contains("v2")));
        assert_eq!(line_of(""), Some(1));
        assert_eq!(line_of("hello\n"), Some(1));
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
        assert!(
            two.is_ok_and(|text| text.starts_with("draw report v1") && text.contains("compared"))
        );
        assert!(missing.is_err());
        assert!(bad.is_err_and(|problem| problem.contains("line 1")));
        std::fs::remove_dir_all(&dir)
    }
}
