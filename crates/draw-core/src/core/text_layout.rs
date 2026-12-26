//! Monospaced text layout (ADR-T29-1).
//!
//! Every `char` of a text block is one cell of a grid: [`ADVANCE`] em wide
//! and [`LINE_HEIGHT`] em tall, lines split on `\n`. Positions are world
//! units for a block whose top-left corner is `origin` and whose font size
//! (em height) is `size`. A size that is not finite and positive counts as
//! 0, so every function is total. Carets are byte indices into the text;
//! every caret returned lies on a `char` boundary.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use crate::core::geom::{Aabb, Vec2};
use crate::core::tex::{self, Face, Ink, Layout};

/// Width of one cell, per unit of font size: every glyph of the embedded
/// font is 600/1000 em wide.
pub const ADVANCE: f32 = 0.6;

/// Height of one line, per unit of font size: ascent 0.965 + descent 0.215
/// + line gap 0.07 em.
pub const LINE_HEIGHT: f32 = 1.25;

/// Distance from the top of a line to its baseline, per unit of font size:
/// half the line gap plus the ascent.
pub const BASELINE: f32 = 1.0;

/// One character to draw, with the left end of its baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// The character.
    pub ch: char,
    /// Left end of its baseline, in world units.
    pub pos: Vec2,
}

/// The look of a run of text (ADR-T221-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InlineStyle {
    /// Plain text.
    #[default]
    Regular,
    /// `**bold**` or `__bold__`.
    Bold,
    /// `*italic*` or `_italic_`.
    Italic,
    /// `***both***`.
    BoldItalic,
    /// A backtick code span: drawn with the regular face, over a band.
    Code,
}

/// What the bytes of a run are (ADR-T221-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RunKind {
    /// Characters drawn as written.
    #[default]
    Text,
    /// Markup with no ink and no cells: a delimiter run that pairs or an
    /// escape backslash.
    Marker,
    /// A `$…$` formula, dollars included.
    Formula,
}

/// One run of a text with a single look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineRun {
    /// First byte of the run.
    pub start: usize,
    /// Byte after the last of the run.
    pub end: usize,
    /// The style of the run.
    pub style: InlineStyle,
    /// Whether the run is inside `~~…~~`.
    pub struck: bool,
    /// What the bytes are.
    pub kind: RunKind,
    /// Bytes of the info string, on the content of a fenced code block that
    /// has one (ADR-T224-1).
    pub lang: Option<(usize, usize)>,
}

/// Ink of a styled block that is not a glyph, in em from the block's
/// top-left corner, like [`Layout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Decoration {
    /// The band behind a code span, one line tall, or the box behind a
    /// fenced code block.
    CodeBand {
        /// Top-left corner.
        min: Vec2,
        /// Bottom-right corner.
        max: Vec2,
    },
    /// The line through struck text.
    Strike {
        /// Left end.
        a: Vec2,
        /// Right end.
        b: Vec2,
        /// Line width.
        width: f32,
    },
}

/// Height of a strike above the baseline, per unit of font size: half the
/// x-height of the text font (530/1000 em).
pub const STRIKE_RISE: f32 = 0.265;

/// Width of a strike, per unit of font size.
pub const STRIKE_WIDTH: f32 = 0.06;

/// The runs of `text` under the inline syntax of ADR-T221-1 and the fenced
/// code blocks of ADR-T224-1: in order, non-empty, contiguous from 0 to
/// `text.len()`, every bound a `char` boundary, adjacent [`RunKind::Text`]
/// runs of one look merged. Empty text has none.
#[must_use]
pub fn inline_runs(text: &str) -> Vec<InlineRun> {
    parse_runs(text).0
}

/// [`inline_runs`] and the fenced code blocks of `text`, in order.
fn parse_runs(text: &str) -> (Vec<InlineRun>, Vec<CodeBlock>) {
    let mut marks = vec![Mark::default(); text.len()];
    let blocks = mark_text(text, &mut marks);
    let mut runs: Vec<InlineRun> = Vec::new();
    let mut last_piece = 0;
    for (i, mark) in marks.iter().enumerate() {
        let style = mark.style;
        match runs.last_mut() {
            // Text merges by its look; a marker or formula by its piece.
            Some(run)
                if run.kind == mark.kind
                    && if mark.kind == RunKind::Text {
                        (run.style, run.struck, run.lang) == (style, mark.struck, mark.lang)
                    } else {
                        last_piece == mark.piece
                    } =>
            {
                run.end = i + 1;
            }
            _ => runs.push(InlineRun {
                start: i,
                end: i + 1,
                style,
                struck: mark.struck,
                kind: mark.kind,
                lang: mark.lang,
            }),
        }
        last_piece = mark.piece;
    }
    (runs, blocks)
}

/// Whether `text` holds any inline markup: some run of [`inline_runs`] is a
/// [`RunKind::Marker`].
#[must_use]
pub fn has_styles(text: &str) -> bool {
    text.contains(['*', '_', '~', '`', '\\'])
        && inline_runs(text)
            .iter()
            .any(|run| run.kind == RunKind::Marker)
}

/// The code bands and strikes of `text` (ADR-T221-1): one band per code
/// span, one per fenced code block with characters (ADR-T224-1) and one
/// strike per struck run of each line.
#[must_use]
pub fn decorations(text: &str) -> Vec<Decoration> {
    if !has_styles(text) {
        return Vec::new();
    }
    MACROS.with(|macros| styled_layout(text, &macros.borrow()).1)
}

/// What [`inline_runs`] knows about one byte of the text.
#[derive(Debug, Clone, Copy, Default)]
struct Mark {
    kind: RunKind,
    /// Tells apart adjacent markers or formulas of one line.
    piece: usize,
    style: InlineStyle,
    struck: bool,
    lang: Option<(usize, usize)>,
}

impl Mark {
    /// Adds bold to the style; code stays code.
    fn embolden(&mut self) {
        self.style = match self.style {
            InlineStyle::Regular | InlineStyle::Bold => InlineStyle::Bold,
            InlineStyle::Italic | InlineStyle::BoldItalic => InlineStyle::BoldItalic,
            InlineStyle::Code => InlineStyle::Code,
        };
    }

    /// Adds italic to the style; code stays code.
    fn slant(&mut self) {
        self.style = match self.style {
            InlineStyle::Regular | InlineStyle::Italic => InlineStyle::Italic,
            InlineStyle::Bold | InlineStyle::BoldItalic => InlineStyle::BoldItalic,
            InlineStyle::Code => InlineStyle::Code,
        };
    }
}

/// Changes every mark of `range`.
fn mark_range(marks: &mut [Mark], range: Range<usize>, change: impl Fn(&mut Mark)) {
    if let Some(part) = marks.get_mut(range) {
        part.iter_mut().for_each(change);
    }
}

/// Makes `range` a marker or formula, the one `piece` names.
fn mark_piece(marks: &mut [Mark], range: Range<usize>, kind: RunKind, piece: usize) {
    mark_range(marks, range, |mark| {
        mark.kind = kind;
        mark.piece = piece;
    });
}

/// A run of `*`, `_` or `~~` that may open or close a style.
struct Delimiter {
    ch: u8,
    /// The bytes not yet paired.
    start: usize,
    end: usize,
    /// Where the run started and how long it was.
    origin: usize,
    len: usize,
    opens: bool,
    closes: bool,
}

impl Delimiter {
    /// The run of `len` bytes `ch` at `start` of `line`, with the flanking
    /// rules of `CommonMark` 0.31.
    fn new(line: &str, start: usize, len: usize, ch: u8) -> Self {
        let prev = line.get(..start).and_then(|s| s.chars().next_back());
        let next = line.get(start + len..).and_then(|s| s.chars().next());
        let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let punct = |c: Option<char>| c.is_some_and(is_punctuation);
        let left = !space(next) && (!punct(next) || space(prev) || punct(prev));
        let right = !space(prev) && (!punct(prev) || space(next) || punct(next));
        // `_` does not work inside a word.
        let (opens, closes) = if ch == b'_' {
            (
                left && (!right || punct(prev)),
                right && (!left || punct(next)),
            )
        } else {
            (left, right)
        };
        Self {
            ch,
            start,
            end: start + len,
            origin: start,
            len,
            opens,
            closes,
        }
    }

    /// Whether this run can open what `closer` closes (with the rule of 3).
    fn pairs_with(&self, closer: &Self) -> bool {
        let of_three = (closer.opens || self.closes)
            && (self.len + closer.len).is_multiple_of(3)
            && !(self.len.is_multiple_of(3) && closer.len.is_multiple_of(3));
        self.opens && self.ch == closer.ch && !of_three
    }
}

/// Whether `ch` is punctuation or a symbol, as far as `std` can tell.
fn is_punctuation(ch: char) -> bool {
    ch.is_ascii_punctuation()
        || (!ch.is_ascii() && !ch.is_alphanumeric() && !ch.is_whitespace() && !ch.is_control())
}

/// How many bytes equal to the one at `start` are there.
fn run_len(bytes: &[u8], start: usize) -> usize {
    let first = bytes.get(start);
    bytes
        .iter()
        .skip(start)
        .take_while(|&b| Some(b) == first)
        .count()
}

/// The byte after the formula opened by the `$` at `open`, found as
/// [`tex::parse`] finds it.
fn formula_end(bytes: &[u8], open: usize) -> Option<usize> {
    let next_dollar = |mut i: usize| {
        while let Some(&byte) = bytes.get(i) {
            match byte {
                b'$' => return Some(i),
                b'\\' => i += 2,
                _ => i += 1,
            }
        }
        None
    };
    if bytes.get(open + 1) == Some(&b'$')
        && let Some(close) = next_dollar(open + 2)
        && close > open + 2
        && bytes.get(close + 1) == Some(&b'$')
    {
        return Some(close + 2);
    }
    next_dollar(open + 1)
        .filter(|&close| close > open + 1)
        .map(|close| close + 1)
}

/// Where the next run of exactly `len` backticks starts, from `from` on.
fn closing_backticks(bytes: &[u8], from: usize, len: usize) -> Option<usize> {
    let mut i = from;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'`' {
            let found = run_len(bytes, i);
            if found == len {
                return Some(i);
            }
            i += found;
        } else {
            i += 1;
        }
    }
    None
}

/// Marks the escapes, formulas, code spans and styles of one line. Markers
/// get the piece `2 × start` on the opening side and `2 × start + 1` on the
/// closing one.
fn mark_line(line: &str, marks: &mut [Mark]) {
    let bytes = line.as_bytes();
    let mut delimiters = Vec::new();
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'\\' => match bytes.get(i + 1) {
                Some(b'*' | b'_' | b'`' | b'~') => {
                    mark_piece(marks, i..i + 1, RunKind::Marker, 2 * i);
                    i += 2;
                }
                // `\$` stays text but opens no formula.
                Some(b'$') => i += 2,
                _ => i += 1,
            },
            b'$' => {
                if let Some(end) = formula_end(bytes, i) {
                    mark_piece(marks, i..end, RunKind::Formula, 2 * i);
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'`' => {
                let len = run_len(bytes, i);
                if let Some(close) = closing_backticks(bytes, i + len, len) {
                    let (mut from, mut to) = (i + len, close);
                    let inside = bytes.get(from..to).unwrap_or_default();
                    if inside.first() == Some(&b' ')
                        && inside.last() == Some(&b' ')
                        && inside.iter().any(|&b| b != b' ')
                    {
                        from += 1;
                        to -= 1;
                    }
                    mark_piece(marks, i..from, RunKind::Marker, 2 * i);
                    mark_range(marks, from..to, |mark| mark.style = InlineStyle::Code);
                    mark_piece(marks, to..close + len, RunKind::Marker, 2 * close + 1);
                    i = close + len;
                } else {
                    i += len;
                }
            }
            b'*' | b'_' | b'~' => {
                let len = run_len(bytes, i);
                if byte != b'~' || len == 2 {
                    delimiters.push(Delimiter::new(line, i, len, byte));
                }
                i += len;
            }
            _ => i += 1,
        }
    }
    pair_delimiters(delimiters, marks);
}

/// The emphasis pass of `CommonMark`: each closer takes the nearest opener.
fn pair_delimiters(mut delimiters: Vec<Delimiter>, marks: &mut [Mark]) {
    let mut c = 0;
    while c < delimiters.len() {
        while let Some((before, [closer, ..])) = delimiters.split_at_mut_checked(c)
            && closer.closes
            && closer.end > closer.start
            && let Some(o) = before.iter().rposition(|d| d.pairs_with(closer))
            && let Some(opener) = before.get_mut(o)
        {
            let pairs_two = opener.end - opener.start >= 2 && closer.end - closer.start >= 2;
            let used = if pairs_two { 2 } else { 1 };
            let ch = closer.ch;
            mark_range(marks, opener.end..closer.start, |mark| match ch {
                b'~' => mark.struck = true,
                _ if pairs_two => mark.embolden(),
                _ => mark.slant(),
            });
            opener.end -= used;
            closer.start += used;
            mark_piece(
                marks,
                opener.end..opener.end + used,
                RunKind::Marker,
                2 * opener.origin,
            );
            mark_piece(
                marks,
                closer.start - used..closer.start,
                RunKind::Marker,
                2 * closer.origin + 1,
            );
            // What lies between can pair no more, nor a used-up opener.
            let keep = if opener.end > opener.start { o + 1 } else { o };
            delimiters.drain(keep..c);
            c = keep;
        }
        c += 1;
    }
}

/// The fence that opened a code block (ADR-T224-1).
struct Fence {
    ch: u8,
    len: usize,
    /// Bytes of the info string, if it has one.
    lang: Option<(usize, usize)>,
}

impl Fence {
    /// The fence that `line`, at byte `start` of the text, opens.
    fn open(line: &str, start: usize) -> Option<Self> {
        let ch = *line.as_bytes().first()?;
        let len = run_len(line.as_bytes(), 0);
        if !matches!(ch, b'`' | b'~') || len < 3 {
            return None;
        }
        let rest = line.get(len..)?;
        let info = rest.trim();
        if ch == b'`' && info.contains('`') {
            return None;
        }
        let from = start + len + (rest.len() - rest.trim_start().len());
        let lang = (!info.is_empty()).then(|| (from, from + info.len()));
        Some(Self { ch, len, lang })
    }

    /// Whether `line` closes the block this fence opened.
    fn closed_by(&self, line: &str) -> bool {
        let len = run_len(line.as_bytes(), 0);
        line.as_bytes().first() == Some(&self.ch)
            && len >= self.len
            && line.get(len..).is_some_and(|rest| rest.trim().is_empty())
    }
}

/// The content of a fenced code block.
struct CodeBlock {
    /// First byte of the content.
    start: usize,
    /// Number of content lines.
    lines: usize,
    /// Length in `char`s of the longest one.
    cols: usize,
}

/// Marks the code blocks of `text` and, outside them, the inline syntax of
/// each line.
fn mark_text(text: &str, marks: &mut [Mark]) -> Vec<CodeBlock> {
    let mut blocks = Vec::new();
    let mut open: Option<(Fence, CodeBlock)> = None;
    let mut start = 0;
    for (number, line) in text.split('\n').enumerate() {
        let end = start + line.len();
        if let Some((fence, mut block)) = open.take() {
            if fence.closed_by(line) {
                mark_fence(marks, start..end, number);
                blocks.push(block);
            } else {
                // The line with the newline after it.
                mark_range(marks, start..(end + 1).min(text.len()), |mark| {
                    mark.style = InlineStyle::Code;
                    mark.lang = fence.lang;
                });
                block.lines += 1;
                block.cols = block.cols.max(line.chars().count());
                open = Some((fence, block));
            }
        } else if let Some(fence) = Fence::open(line, start) {
            mark_fence(marks, start..end, number);
            let block = CodeBlock {
                start: end + 1,
                lines: 0,
                cols: 0,
            };
            open = Some((fence, block));
        } else if let Some(part) = marks.get_mut(start..end) {
            mark_line(line, part);
        }
        start = end + 1;
    }
    blocks.extend(open.map(|(_, block)| block));
    blocks
}

/// Makes the fence line at `line`, the `number`th of the text, a marker with
/// no cells: it takes the newline after it or, as the last line, the one
/// before it if no other fence line did.
fn mark_fence(marks: &mut [Mark], line: Range<usize>, number: usize) {
    let mut range = line;
    if range.end < marks.len() {
        range.end += 1;
    } else if let Some(before) = range.start.checked_sub(1)
        && marks
            .get(before)
            .is_some_and(|mark| mark.kind != RunKind::Marker)
    {
        range.start = before;
    }
    // Counted down, so that no inline marker has the same piece.
    let piece = usize::MAX - number;
    mark_range(marks, range, |mark| {
        *mark = Mark {
            kind: RunKind::Marker,
            piece,
            ..Mark::default()
        };
    });
}

/// The layout of a text with inline styles, its decorations and the macro
/// names its formulas mention.
fn styled_layout(text: &str, macros: &tex::MacroTable) -> (Layout, Vec<Decoration>, Vec<String>) {
    let mut segments = Vec::new();
    let mut names = Vec::new();
    // What the layout holds without any formula.
    let mut shown = String::new();
    // Each run with its number of glyphs and rules.
    let mut pieces = Vec::new();
    let (runs, blocks) = parse_runs(text);
    for run in runs {
        let source = text.get(run.start..run.end).unwrap_or_default();
        let count = match run.kind {
            RunKind::Marker => continue,
            RunKind::Formula => {
                let expanded = tex::expand_macros(source, macros);
                names.extend(expanded.names);
                let parsed = tex::parse(&expanded.source);
                let count = parsed.iter().map(ink_count).sum();
                segments.extend(parsed);
                count
            }
            RunKind::Text => {
                let chars = if run.style == InlineStyle::Code {
                    source.to_owned()
                } else {
                    source.replace("\\$", "$")
                };
                shown.push_str(&chars);
                let count = chars.chars().filter(|&ch| ch != '\n').count();
                segments.push(tex::Segment::Text(chars));
                count
            }
        };
        pieces.push((run, count));
    }
    let mut layout = if text.contains('$') {
        tex::layout(&segments)
    } else {
        plain_layout(&shown)
    };
    let decorations = style_ink(text, &pieces, &blocks, &mut layout.ink);
    (layout, decorations, names)
}

/// How many glyphs and rules [`tex::layout`] makes of `segment`.
fn ink_count(segment: &tex::Segment) -> usize {
    match segment {
        tex::Segment::Text(text) => text.chars().filter(|&ch| ch != '\n').count(),
        tex::Segment::Dollar => 1,
        tex::Segment::Math(nodes) => tex::layout_math(nodes, 1.0).ink.len(),
        tex::Segment::Display(nodes) => tex::layout_display(nodes, 1.0).ink.len(),
    }
}

/// Gives the glyphs of each text run its face and returns the decorations.
/// `ink` is in the order of `pieces`.
fn style_ink(
    text: &str,
    pieces: &[(InlineRun, usize)],
    blocks: &[CodeBlock],
    ink: &mut [Ink],
) -> Vec<Decoration> {
    let mut decorations = Vec::new();
    let mut rest = ink;
    for &(run, count) in pieces {
        let Some((own, after)) = rest.split_at_mut_checked(count) else {
            break;
        };
        rest = after;
        if run.kind != RunKind::Text {
            continue;
        }
        let styled = match run.style {
            InlineStyle::Regular | InlineStyle::Code => Face::Text,
            InlineStyle::Bold => Face::TextBold,
            InlineStyle::Italic => Face::TextItalic,
            InlineStyle::BoldItalic => Face::TextBoldItalic,
        };
        for item in &mut *own {
            if let Ink::Glyph { face, .. } = item {
                *face = styled;
            }
        }
        let code = run.style == InlineStyle::Code;
        if !code && !run.struck {
            continue;
        }
        let source = text.get(run.start..run.end).unwrap_or_default();
        if let Some(block) = blocks.iter().find(|block| block.start == run.start) {
            decorations.extend(block_band(block, source, own));
            continue;
        }
        let mut glyphs = own.iter();
        for line in source.split('\n') {
            // A `\$` outside code is one glyph.
            let escapes = if code { 0 } else { line.matches("\\$").count() };
            let len = line.chars().count() - escapes;
            let mut cells = glyphs.by_ref().take(len).filter_map(|item| match item {
                Ink::Glyph { pos, .. } => Some(*pos),
                Ink::Rule { .. } => None,
            });
            let Some(first) = cells.next() else {
                continue;
            };
            let last = cells.last().unwrap_or(first);
            let right = last.x + ADVANCE;
            if code {
                let top = first.y - BASELINE;
                decorations.push(Decoration::CodeBand {
                    min: Vec2::new(first.x, top),
                    max: Vec2::new(right, top + LINE_HEIGHT),
                });
            }
            if run.struck {
                let y = first.y - STRIKE_RISE;
                decorations.push(Decoration::Strike {
                    a: Vec2::new(first.x, y),
                    b: Vec2::new(right, y),
                    width: STRIKE_WIDTH,
                });
            }
        }
    }
    decorations
}

/// The box behind `block`, whose content `source` is drawn by `ink`; none
/// without characters.
fn block_band(block: &CodeBlock, source: &str, ink: &[Ink]) -> Option<Decoration> {
    let first = ink.iter().find_map(|item| match item {
        Ink::Glyph { pos, .. } => Some(*pos),
        Ink::Rule { .. } => None,
    })?;
    // Code lines are all one line tall: count back over the blank ones.
    let blank = source.chars().take_while(|&ch| ch == '\n').count();
    let top = first.y - BASELINE - cell(1.0, 0, blank).y;
    let size = cell(1.0, block.cols, block.lines);
    Some(Decoration::CodeBand {
        min: Vec2::new(0.0, top),
        max: Vec2::new(size.x, top + size.y),
    })
}

/// The lines of `text`: always at least one, possibly empty.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
}

/// `(columns, lines)`: the length in `char`s of the longest line and the
/// number of lines (at least 1).
#[must_use]
pub fn extent(text: &str) -> (usize, usize) {
    lines(text).fold((0, 0), |(cols, count), line| {
        (cols.max(line.chars().count()), count + 1)
    })
}

/// Most distinct texts [`typeset`] keeps; past this the cache starts over.
pub const TYPESET_CACHE_MAX: usize = 4096;

/// A cached layout and the macros it was laid out with (ADR-T112-1).
struct Typeset {
    /// The layout.
    layout: Rc<Layout>,
    /// The user-defined or undefined names its formulas mention, with the
    /// [`tex::MacroTable::hash_of`] they had; the layout is stale when one
    /// differs now.
    deps: Vec<(String, u64)>,
}

thread_local! {
    /// Layouts of the texts seen so far (ADR-T30-1).
    static TYPESET: RefCell<HashMap<String, Typeset>> = RefCell::new(HashMap::new());
    /// The macros formulas are expanded with (ADR-T112-1).
    static MACROS: RefCell<tex::MacroTable> = RefCell::new(tex::MacroTable::default());
}

/// Whether `text` may hold TeX markup (`$…$` or `\$`) or inline styles;
/// text without either lays out exactly on the cell grid.
#[must_use]
pub fn has_markup(text: &str) -> bool {
    text.contains('$') || has_styles(text)
}

/// The box of a block: `origin` to `origin + (columns × ADVANCE,
/// lines × LINE_HEIGHT) × size`, or the typeset size when the text has
/// formulas (ADR-T30-1).
#[must_use]
pub fn bounds(origin: Vec2, text: &str, size: f32) -> Aabb {
    if !has_markup(text) {
        return source_bounds(origin, text, size);
    }
    let layout = typeset(text);
    let size = em(size);
    Aabb::from_corners(
        origin,
        origin + Vec2::new(layout.width * size, layout.height * size),
    )
}

/// The cell box of a block as typed, formulas included as source: what
/// the edit session shows (ADR-T30-1).
#[must_use]
pub fn source_bounds(origin: Vec2, text: &str, size: f32) -> Aabb {
    let (cols, rows) = extent(text);
    Aabb::from_corners(origin, origin + cell(size, cols, rows))
}

/// Where and how big `text` is drawn to fit the world box `frame`
/// (ADR-T31-1): `(origin, size)` with its [`bounds`] centred in `frame`
/// and `size` the largest that fits, at most `max_size`. `None` for blank
/// text, a frame without area or a `max_size` that is not finite and
/// positive.
#[must_use]
pub fn fit(text: &str, frame: Aabb, max_size: f32) -> Option<(Vec2, f32)> {
    if text.trim().is_empty() {
        return None;
    }
    fit_box(bounds(Vec2::ZERO, text, 1.0), frame, max_size)
}

/// [`fit`] for text as typed, formulas as source ([`source_bounds`]): how
/// an open edit in a shape is placed. Empty text is placed too, so the
/// caret has a line.
#[must_use]
pub fn fit_source(text: &str, frame: Aabb, max_size: f32) -> Option<(Vec2, f32)> {
    fit_box(source_bounds(Vec2::ZERO, text, 1.0), frame, max_size)
}

/// Places a block whose box at size 1 and origin 0 is `unit` in `frame`:
/// the largest size up to `max_size` whose box fits, centred.
fn fit_box(unit: Aabb, frame: Aabb, max_size: f32) -> Option<(Vec2, f32)> {
    let (w, h) = (frame.width(), frame.height());
    let usable = |v: f32| v.is_finite() && v > 0.0;
    if !usable(max_size) || !usable(w) || !usable(h) {
        return None;
    }
    // An empty side (no columns) does not limit the size: its ratio is ∞.
    let size = max_size.min(w / unit.width()).min(h / unit.height());
    if !usable(size) {
        return None;
    }
    let half = (unit.min + unit.max) * (0.5 * size);
    Some((frame.center() - half, size))
}

/// The layout of a text without markup: the cells [`glyphs`] draws it in
/// and the box [`source_bounds`] gives it. [`tex::layout`] adds up its
/// cells instead, which drifts past that box on a long line.
fn plain_layout(text: &str) -> Layout {
    let (cols, rows) = extent(text);
    let size = cell(1.0, cols, rows);
    Layout {
        width: size.x,
        height: size.y,
        ink: glyphs(Vec2::ZERO, text, 1.0)
            .map(|glyph| Ink::Glyph {
                ch: glyph.ch,
                face: Face::Text,
                pos: glyph.pos,
                scale: 1.0,
                warn: false,
            })
            .collect(),
    }
}

/// Makes `table` the macros every later [`typeset`] expands (ADR-T112-1).
/// Cached layouts that use a macro whose definition changed are laid out
/// again on their next lookup; the others stay.
pub fn set_macros(table: tex::MacroTable) {
    MACROS.with(|macros| *macros.borrow_mut() = table);
}

/// The typeset layout of `text` in em (ADR-T30-1), parsed and laid out
/// once per distinct text and then shared. Text without markup stays on
/// the cell grid it is drawn on.
#[must_use]
pub fn typeset(text: &str) -> Rc<Layout> {
    MACROS.with(|macros| {
        let macros = macros.borrow();
        TYPESET.with(|cache| {
            if let Some(cached) = cache.borrow().get(text)
                && cached
                    .deps
                    .iter()
                    .all(|(name, hash)| macros.hash_of(name) == *hash)
            {
                return Rc::clone(&cached.layout);
            }
            let (layout, names) = if has_styles(text) {
                let (layout, _, names) = styled_layout(text, &macros);
                (layout, names)
            } else if text.contains('$') {
                let expanded = tex::expand_macros(text, &macros);
                (
                    tex::layout(&tex::parse(&expanded.source)),
                    expanded.names.into_iter().collect(),
                )
            } else {
                (plain_layout(text), Vec::new())
            };
            let deps = names
                .into_iter()
                .map(|name| {
                    let hash = macros.hash_of(&name);
                    (name, hash)
                })
                .collect();
            let layout = Rc::new(layout);
            let mut cache = cache.borrow_mut();
            if cache.len() >= TYPESET_CACHE_MAX {
                cache.clear();
            }
            cache.insert(
                text.to_owned(),
                Typeset {
                    layout: Rc::clone(&layout),
                    deps,
                },
            );
            layout
        })
    })
}

/// The `(line, column)` of `caret`, counted in `char`s. A caret inside a
/// `char` counts as the start of that `char`; one past the end as the end.
#[must_use]
pub fn line_col(text: &str, caret: usize) -> (usize, usize) {
    let caret = floor_boundary(text, caret);
    let before = &text[..caret];
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = before.matches('\n').count();
    (line, before[line_start..].chars().count())
}

/// The caret at `(line, col)`: the line is clamped to the last line, the
/// column to the end of its line.
#[must_use]
pub fn caret_index(text: &str, line: usize, col: usize) -> usize {
    let (start, chars) = line_spans(text)
        .take(line.saturating_add(1))
        .last()
        .unwrap_or((0, text));
    start
        + chars
            .char_indices()
            .nth(col)
            .map_or(chars.len(), |(i, _)| i)
}

/// A letter, a digit or `_`: what a word is made of.
fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Start of the word before byte `index`, or 0 with no word there. `index`
/// is snapped back to a `char` boundary.
#[must_use]
pub fn word_start_before(text: &str, index: usize) -> usize {
    text[..floor_boundary(text, index)]
        .trim_end_matches(|ch| !is_word(ch))
        .trim_end_matches(is_word)
        .len()
}

/// End of the word after byte `index`, or the end of the text with no word
/// there. `index` is snapped back to a `char` boundary.
#[must_use]
pub fn word_end_after(text: &str, index: usize) -> usize {
    let rest = text[floor_boundary(text, index)..]
        .trim_start_matches(|ch| !is_word(ch))
        .trim_start_matches(is_word);
    text.len() - rest.len()
}

/// World boxes behind the selected bytes `range`, one for each line with
/// something selected, top line first.
#[must_use]
pub fn selection_bands(origin: Vec2, text: &str, size: f32, range: Range<usize>) -> Vec<Aabb> {
    let start = floor_boundary(text, range.start);
    let end = floor_boundary(text, range.end);
    if start >= end {
        return Vec::new();
    }
    let half_cell = Vec2::new(cell(size, 1, 0).x / 2.0, 0.0);
    line_spans(text)
        .enumerate()
        .filter_map(|(row, (at, line))| {
            let line_end = at + line.len();
            if end <= at || start > line_end {
                return None;
            }
            let column = |index: usize| {
                let within = floor_boundary(line, index.saturating_sub(at));
                line[..within].chars().count()
            };
            let (first, last) = (column(start), column(end));
            // Past the end of a line that is not the last one is its break.
            let broken = line_end < text.len() && end > line_end;
            if first == last && !broken {
                return None;
            }
            let extra = if broken { half_cell } else { Vec2::ZERO };
            Some(Aabb::from_corners(
                origin + cell(size, first, row),
                origin + cell(size, last, row + 1) + extra,
            ))
        })
        .collect()
}

/// Height of one line of text of font size `size`.
#[must_use]
pub fn line_height(size: f32) -> f32 {
    LINE_HEIGHT * em(size)
}

/// Top of the caret line at `caret`, in world units.
#[must_use]
pub fn caret_point(origin: Vec2, text: &str, size: f32, caret: usize) -> Vec2 {
    let (line, col) = line_col(text, caret);
    origin + cell(size, col, line)
}

/// The caret nearest to world point `p`: the line under it and the nearest
/// cell boundary on that line, clamped into the text. A non-finite `p` or
/// size gives 0.
#[must_use]
pub fn caret_from_point(origin: Vec2, text: &str, size: f32, p: Vec2) -> usize {
    let size = em(size);
    let local = p - origin;
    if size <= 0.0 || !local.is_finite() {
        return 0;
    }
    // Float-to-int casts saturate: negative values become 0.
    let line = (local.y / line_height(size)).floor() as usize;
    let col = (local.x / (ADVANCE * size)).round() as usize;
    caret_index(text, line, col)
}

/// Byte index of the character whose cell holds world point `p`: the line as
/// [`caret_from_point`] takes it, then the column under `p`. Left of the line
/// gives its first character, right of it its last, and an empty line its
/// start. A non-finite `p` or size gives 0.
#[must_use]
pub fn char_from_point(origin: Vec2, text: &str, size: f32, p: Vec2) -> usize {
    let size = em(size);
    let local = p - origin;
    if size <= 0.0 || !local.is_finite() {
        return 0;
    }
    // Float-to-int casts saturate: negative values become 0.
    let line = (local.y / line_height(size)).floor() as usize;
    let col = (local.x / (ADVANCE * size)).floor() as usize;
    // Right of the line the column is past its last character.
    let line = line_at(text, caret_index(text, line, 0));
    text[line.clone()]
        .char_indices()
        .map(|(at, _)| line.start + at)
        .take(col.saturating_add(1))
        .last()
        .unwrap_or(line.start)
}

/// The longest run around the character at byte `index` with characters of
/// one kind (word characters, white space, any other), inside its line. At a
/// line break or at the end of the text it is empty. `index` is snapped back
/// to a `char` boundary.
#[must_use]
pub fn word_at(text: &str, index: usize) -> Range<usize> {
    let index = floor_boundary(text, index);
    let Some(under) = text[index..].chars().next().filter(|&ch| ch != '\n') else {
        return index..index;
    };
    let kind = |ch: char| (is_word(ch), ch.is_whitespace());
    let same = |ch: char| ch != '\n' && kind(ch) == kind(under);
    let start = text[..index].trim_end_matches(same).len();
    let end = text.len() - text[index..].trim_start_matches(same).len();
    start..end
}

/// The line that holds byte `index`, without its line break; an index at the
/// break belongs to the line before it. `index` is snapped back to a `char`
/// boundary.
#[must_use]
pub fn line_at(text: &str, index: usize) -> Range<usize> {
    let index = floor_boundary(text, index);
    let start = text[..index].rfind('\n').map_or(0, |at| at + 1);
    let end = text[index..].find('\n').map_or(text.len(), |at| index + at);
    start..end
}

/// Every character to draw except line breaks, in text order, at its cell.
pub fn glyphs(origin: Vec2, text: &str, size: f32) -> impl Iterator<Item = Glyph> + '_ {
    let baseline = Vec2::new(0.0, BASELINE * em(size));
    lines(text).enumerate().flat_map(move |(line, chars)| {
        chars.chars().enumerate().map(move |(col, ch)| Glyph {
            ch,
            pos: origin + cell(size, col, line) + baseline,
        })
    })
}

/// Every line with the byte index it starts at.
fn line_spans(text: &str) -> impl Iterator<Item = (usize, &str)> {
    lines(text).scan(0, |start, line| {
        let span = (*start, line);
        *start += line.len() + 1;
        Some(span)
    })
}

/// `size` if it is finite and positive, else 0.
fn em(size: f32) -> f32 {
    if size.is_finite() && size > 0.0 {
        size
    } else {
        0.0
    }
}

/// Offset of cell `(col, line)` from the origin.
fn cell(size: f32, col: usize, line: usize) -> Vec2 {
    let size = em(size);
    Vec2::new(
        col as f32 * ADVANCE * size,
        line as f32 * LINE_HEIGHT * size,
    )
}

/// `index` clamped to the text and moved back to a `char` boundary.
pub(crate) fn floor_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::palette::ColorId;
    use crate::core::shape::{Shape, Style};
    use crate::core::snap::Targets;
    use crate::core::tex;
    use proptest::prelude::*;
    use std::rc::Rc;

    const EPS: f32 = 1e-4;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn layout_metrics_match_the_embedded_font() {
        assert!(approx_eq(ADVANCE, 0.6, EPS));
        assert!(approx_eq(LINE_HEIGHT, 1.25, EPS));
        assert!(approx_eq(BASELINE, 1.0, EPS));
    }

    #[test]
    fn layout_bounds_empty_text_is_one_line_tall() {
        // Act
        let b = bounds(v(10.0, 20.0), "", 10.0);

        // Assert
        assert!(b.min.approx_eq(v(10.0, 20.0), EPS));
        assert!(b.max.approx_eq(v(10.0, 32.5), EPS));
    }

    #[test]
    fn layout_bounds_multiline_uses_longest_line() {
        // Act
        let b = bounds(v(0.0, 0.0), "ab\nabcd\n", 10.0);

        // Assert: 4 columns of 6, 3 lines of 12.5.
        assert!(b.max.approx_eq(v(24.0, 37.5), EPS), "{b:?}");
        assert_eq!(extent("ab\nabcd\n"), (4, 3));
    }

    #[test]
    fn layout_bounds_counts_chars_not_bytes() {
        // "αβγ≤" is 4 chars in 9 bytes.
        let b = bounds(v(0.0, 0.0), "αβγ≤", 10.0);

        assert!(approx_eq(b.width(), 24.0, EPS), "{b:?}");
    }

    #[test]
    fn layout_non_finite_size_counts_as_zero() {
        for size in [f32::NAN, f32::INFINITY, -3.0] {
            let b = bounds(v(1.0, 2.0), "abc", size);

            assert!(b.min.approx_eq(v(1.0, 2.0), EPS), "{size}");
            assert!(b.max.approx_eq(v(1.0, 2.0), EPS), "{size}");
        }
    }

    #[test]
    fn layout_line_col_and_caret_index_round_trip() {
        let text = "aβ\ncd";

        assert_eq!(line_col(text, 0), (0, 0));
        assert_eq!(line_col(text, 3), (0, 2));
        assert_eq!(line_col(text, 4), (1, 0));
        assert_eq!(line_col(text, text.len()), (1, 2));
        assert_eq!(caret_index(text, 0, 2), 3);
        assert_eq!(caret_index(text, 1, 1), 5);
        // Columns past the end clamp to the line end, lines to the last.
        assert_eq!(caret_index(text, 0, 9), 3);
        assert_eq!(caret_index(text, 7, 0), 4);
    }

    #[test]
    fn layout_caret_point_after_newline_starts_next_line() {
        // Act
        let p = caret_point(v(5.0, 5.0), "ab\ncd", 10.0, 3);

        // Assert
        assert!(p.approx_eq(v(5.0, 17.5), EPS), "{p:?}");
        assert!(caret_point(v(5.0, 5.0), "ab\ncd", 10.0, 2).approx_eq(v(17.0, 5.0), EPS));
    }

    // ---- T278 select text in a block ---------------------------------------

    #[test]
    fn word_start_before_skips_to_the_start_of_a_word() {
        // `two_2` is bytes 4..9, `x` is 12..13.
        let text = "one two_2, (x)";
        for (index, want) in [(14, 12), (12, 4), (10, 4), (8, 4), (4, 0), (3, 0), (0, 0)] {
            assert_eq!(word_start_before(text, index), want, "from {index}");
        }
        assert_eq!(word_start_before("  a", 2), 0, "no word before");
        assert_eq!(word_start_before("ab\ncd", 5), 3);
        assert_eq!(word_start_before("ab\ncd", 3), 0, "over a line break");
    }

    #[test]
    fn word_end_after_skips_to_the_end_of_a_word() {
        let text = "one two_2, (x)";
        for (index, want) in [(0, 3), (3, 9), (5, 9), (9, 13), (13, 14), (14, 14)] {
            assert_eq!(word_end_after(text, index), want, "from {index}");
        }
        assert_eq!(word_end_after("ab\ncd", 2), 5, "over a line break");
    }

    #[test]
    fn word_moves_count_accented_and_greek_letters() {
        // `ação` is bytes 0..6, `βeta` 7..12, `∑` 13..16, `x` 16..17.
        let text = "ação βeta ∑x";
        for (index, want) in [(0, 6), (6, 12), (12, 17)] {
            assert_eq!(word_end_after(text, index), want, "from {index}");
        }
        for (index, want) in [(17, 16), (16, 7), (7, 0)] {
            assert_eq!(word_start_before(text, index), want, "from {index}");
        }
        // Inside a character: from its start.
        assert_eq!((word_start_before("β", 1), word_end_after("β", 1)), (0, 2));
    }

    /// Checks the bands of `range` in `text` at (5, 5), size 10: cells of
    /// 6 by 12.5. `want` has `[left, top, right, bottom]` of each.
    fn assert_selection(text: &str, (start, end): (usize, usize), want: &[[f32; 4]]) {
        let bands = selection_bands(v(5.0, 5.0), text, 10.0, Range { start, end });
        assert_eq!(
            bands.len(),
            want.len(),
            "{text:?} {start}..{end}: {bands:?}"
        );
        for (band, &[left, top, right, bottom]) in bands.iter().zip(want) {
            assert!(band.min.approx_eq(v(left, top), EPS), "{text:?}: {band:?}");
            assert!(
                band.max.approx_eq(v(right, bottom), EPS),
                "{text:?}: {band:?}"
            );
        }
    }

    #[test]
    fn selection_bands_cover_the_selected_cells() {
        // Characters, not bytes: `β` and `∑`.
        assert_selection("aβ∑d", (1, 6), &[[11.0, 5.0, 23.0, 17.5]]);
        assert_selection("ab\ncd", (4, 5), &[[11.0, 17.5, 17.0, 30.0]]);
    }

    #[test]
    fn selection_bands_show_half_a_cell_for_a_line_break() {
        // Three lines, the middle one empty.
        assert_selection(
            "abc\n\ndefg",
            (1, 7),
            &[
                [11.0, 5.0, 26.0, 17.5],
                [5.0, 17.5, 8.0, 30.0],
                [5.0, 30.0, 17.0, 42.5],
            ],
        );
        // Only the break; the next line is reached at column 0.
        assert_selection("ab\ncd", (2, 3), &[[17.0, 5.0, 20.0, 17.5]]);
    }

    #[test]
    fn selection_bands_of_an_empty_range_are_none() {
        for range in [(0, 0), (2, 2), (4, 1)] {
            assert_selection("ab\ncd", range, &[]);
        }
        assert_selection("", (0, 0), &[]);
    }

    // ---- T281 select words and lines by clicks -----------------------------

    #[test]
    fn char_from_point_is_the_cell_under_the_point() {
        // Cells of 6 by 12.5 from (5, 5).
        let at = |text: &str, x: f32, y: f32| char_from_point(v(5.0, 5.0), text, 10.0, v(x, y));

        // Any part of the cell, and bytes, not columns.
        for (x, want) in [
            (5.5, 0),
            (10.5, 0),
            (11.5, 1),
            (16.5, 1),
            (17.5, 3),
            (23.5, 6),
        ] {
            assert_eq!(at("aβ∑d", x, 10.0), want, "x {x}");
        }
        assert_eq!(at("abcd\nef", 6.0, 19.0), 5, "second line");

        // Outside: the nearest line, and its first or its last character.
        assert_eq!(at("abcd\nef", -50.0, -50.0), 0);
        assert_eq!(at("abcd\nef", 500.0, 7.0), 3);
        assert_eq!(at("abcd\nef", -50.0, 500.0), 5);
        assert_eq!(at("abcd\nef", 500.0, 500.0), 6);
        assert_eq!(at("aβ", 500.0, 7.0), 1);

        // A line without characters gives its start.
        assert_eq!(at("a\n\nb", 40.0, 24.0), 2);
        assert_eq!(at("", 40.0, 24.0), 0);

        // No number, no size.
        let text = "abcd\nef";
        for (size, p) in [
            (10.0, v(f32::NAN, 7.0)),
            (f32::NAN, v(20.0, 19.0)),
            (0.0, v(20.0, 19.0)),
        ] {
            assert_eq!(char_from_point(v(0.0, 0.0), text, size, p), 0, "{size}");
        }
    }

    /// Checks `(index, start, end)` of the unit that `unit` finds in `text`.
    fn assert_units(
        unit: fn(&str, usize) -> Range<usize>,
        text: &str,
        want: &[(usize, usize, usize)],
    ) {
        for &(index, start, end) in want {
            let found = unit(text, index);
            assert_eq!(
                (found.start, found.end),
                (start, end),
                "{text:?} at {index}"
            );
        }
    }

    #[test]
    fn word_at_is_a_run_of_one_kind() {
        assert_units(
            word_at,
            "one two_2,  (x)",
            &[
                (0, 0, 3),
                (2, 0, 3),
                (3, 3, 4),
                (4, 4, 9),
                (8, 4, 9),
                (9, 9, 10),
                (10, 10, 12),
                (11, 10, 12),
                (12, 12, 13),
                (13, 13, 14),
                (14, 14, 15),
            ],
        );
        assert_units(word_at, "a->=b", &[(1, 1, 4), (3, 1, 4), (4, 4, 5)]);
        // Accents and Greek; 1 and 7 are inside a character.
        assert_units(
            word_at,
            "βeta é",
            &[(0, 0, 5), (1, 0, 5), (6, 6, 8), (7, 6, 8)],
        );
        // Spaces on both sides of a line break are two runs.
        assert_units(word_at, "a \n b", &[(1, 1, 2), (3, 3, 4)]);
        assert_units(word_at, "ab\ncd", &[(1, 0, 2), (3, 3, 5)]);
    }

    #[test]
    fn word_at_a_line_break_or_the_end_is_empty() {
        assert_units(word_at, "ab\ncd", &[(2, 2, 2), (5, 5, 5), (99, 5, 5)]);
        assert_units(word_at, "a\n\nb", &[(1, 1, 1), (2, 2, 2)]);
        assert_units(word_at, "", &[(0, 0, 0), (3, 0, 0)]);
    }

    #[test]
    fn line_at_leaves_out_the_line_break() {
        // `ab`, an empty line, `βc`.
        assert_units(
            line_at,
            "ab\n\nβc",
            &[
                (0, 0, 2),
                (2, 0, 2),
                (3, 3, 3),
                (4, 4, 7),
                (5, 4, 7),
                (7, 4, 7),
                (99, 4, 7),
            ],
        );
        assert_units(line_at, "a\n", &[(1, 0, 1), (2, 2, 2)]);
        assert_units(line_at, "", &[(0, 0, 0)]);
    }

    #[test]
    fn layout_caret_from_point_rounds_to_nearest_column() {
        let text = "abcd\nef";
        let origin = v(0.0, 0.0);

        // Column boundaries at 0, 6, 12 …; 8 is nearer 6, 10 nearer 12.
        assert_eq!(caret_from_point(origin, text, 10.0, v(8.0, 3.0)), 1);
        assert_eq!(caret_from_point(origin, text, 10.0, v(10.0, 3.0)), 2);
        assert_eq!(caret_from_point(origin, text, 10.0, v(1.0, 14.0)), 5);
    }

    #[test]
    fn layout_caret_from_point_clamps_outside_text() {
        let text = "abcd\nef";
        let origin = v(0.0, 0.0);

        assert_eq!(caret_from_point(origin, text, 10.0, v(-50.0, -50.0)), 0);
        assert_eq!(caret_from_point(origin, text, 10.0, v(500.0, 2.0)), 4);
        assert_eq!(
            caret_from_point(origin, text, 10.0, v(500.0, 500.0)),
            text.len()
        );
        assert_eq!(caret_from_point(origin, text, 10.0, v(f32::NAN, 2.0)), 0);
        assert_eq!(caret_from_point(origin, text, f32::NAN, v(5.0, 2.0)), 0);
    }

    #[test]
    fn layout_glyphs_skip_newlines_and_advance_by_cells() {
        // Act
        let glyphs: Vec<Glyph> = glyphs(v(0.0, 0.0), "aβ\nc", 10.0).collect();

        // Assert: baseline-left positions of each cell.
        assert_eq!(glyphs.len(), 3);
        assert_eq!(glyphs[0].ch, 'a');
        assert!(glyphs[0].pos.approx_eq(v(0.0, 10.0), EPS));
        assert_eq!(glyphs[1].ch, 'β');
        assert!(glyphs[1].pos.approx_eq(v(6.0, 10.0), EPS));
        assert_eq!(glyphs[2].ch, 'c');
        assert!(glyphs[2].pos.approx_eq(v(0.0, 22.5), EPS));
    }

    // ---- T30 formulas --------------------------------------------------------

    const FRAC: &str = "$\\frac{a}{b}$";

    #[test]
    fn layout_bounds_use_the_typeset_size_with_formulas() {
        // Arrange
        let typeset = tex::layout(&tex::parse(FRAC));

        // Act
        let b = bounds(v(10.0, 20.0), FRAC, 10.0);

        // Assert: narrower than its 13-char source, taller than one line.
        assert!(b.min.approx_eq(v(10.0, 20.0), EPS), "{b:?}");
        let size = v(typeset.width * 10.0, typeset.height * 10.0);
        assert!(b.max.approx_eq(v(10.0, 20.0) + size, EPS), "{b:?}");
        assert!(b.width() < 13.0 * 6.0 && b.height() > 12.5, "{b:?}");
    }

    #[test]
    fn layout_source_bounds_ignore_formulas() {
        // Act
        let b = source_bounds(v(0.0, 0.0), FRAC, 10.0);

        // Assert: 13 cells of 6, one line of 12.5.
        assert!(b.max.approx_eq(v(78.0, 12.5), EPS), "{b:?}");
        assert!(
            source_bounds(v(1.0, 2.0), "ab", 10.0)
                .max
                .approx_eq(bounds(v(1.0, 2.0), "ab", 10.0).max, EPS)
        );
    }

    #[test]
    fn layout_text_shape_hits_and_snaps_on_the_typeset_box() {
        // Arrange
        let shape = Shape::Text {
            origin: v(0.0, 0.0),
            text: FRAC.to_owned(),
            size: 10.0,
            style: Style {
                color: ColorId::INK,
                width: 0.0,
            },
        };
        let b = bounds(v(0.0, 0.0), FRAC, 10.0);

        // Act / Assert: bounds, hit-test and snap targets follow the box.
        assert!(shape.bounds().max.approx_eq(b.max, EPS));
        let y = b.center().y;
        assert!(shape.hit(v(b.max.x - 1.0, y), 0.5));
        // Inside the source box, right of the typeset one.
        assert!(!shape.hit(v(b.max.x + 20.0, y), 0.5));
        let targets = Targets::from_shapes([&shape]);
        assert!(targets.xs.iter().any(|a| approx_eq(a.value, b.max.x, EPS)));
        assert!(targets.ys.iter().any(|a| approx_eq(a.value, b.max.y, EPS)));
    }

    #[test]
    fn layout_typeset_is_cached_per_text() {
        // Act
        let first = typeset("$x^2$");
        let again = typeset("$x^2$");
        let other = typeset("$x^3$");

        // Assert: one layout per text, recomputed only for a new text.
        assert!(Rc::ptr_eq(&first, &again));
        assert!(!Rc::ptr_eq(&first, &other));
        assert_eq!(*first, tex::layout(&tex::parse("$x^2$")));
    }

    #[test]
    fn typeset_of_long_plain_text_stays_on_the_cell_grid() {
        // Arrange: enough cells for repeated addition of `ADVANCE` to drift.
        let text = "a".repeat(419);

        // Act
        let layout = typeset(&text);

        // Assert: every glyph is where it is drawn, inside the block's box.
        let drawn: Vec<Vec2> = glyphs(Vec2::ZERO, &text, 1.0).map(|g| g.pos).collect();
        assert_eq!(layout.ink.len(), drawn.len());
        let room = bounds(Vec2::ZERO, &text, 1.0).expand(EPS);
        for (ink, want) in layout.ink.iter().zip(&drawn) {
            let tex::Ink::Glyph { pos, .. } = *ink else {
                panic!("a glyph expected: {ink:?}");
            };
            assert!(
                approx_eq(pos.x, want.x, EPS) && approx_eq(pos.y, want.y, EPS),
                "{pos:?} {want:?}"
            );
            let ib = ink.bounds();
            assert!(room.contains(ib.min) && room.contains(ib.max), "{ink:?}");
        }
    }

    #[test]
    fn typeset_of_plain_text_has_the_cell_box() {
        // Arrange
        let long = format!("{}\nb\n", "a".repeat(419));
        for text in ["", "a", "ab\n\ncdef", "\\frac12", long.as_str()] {
            // Act
            let layout = typeset(text);

            // Assert: the box `bounds` reports, no ink for the line breaks.
            let b = source_bounds(Vec2::ZERO, text, 1.0);
            assert!(approx_eq(layout.width, b.max.x, EPS), "{text:?}");
            assert!(approx_eq(layout.height, b.max.y, EPS), "{text:?}");
            assert_eq!(layout.ink.len(), glyphs(Vec2::ZERO, text, 1.0).count());
        }
    }

    #[test]
    fn typeset_of_markup_is_the_tex_layout() {
        // Arrange: a formula, an escaped and a lone dollar, a long plain run.
        let long = format!("{}$x$", "a".repeat(419));
        for text in ["$x^2$ y", "\\$5", "a $ b", "ab\n$\\frac12$", long.as_str()] {
            // Act
            let layout = typeset(text);

            // Assert: to the bit, so no glyph or rule of a formula moves.
            assert_eq!(*layout, tex::layout(&tex::parse(text)), "{text:?}");
        }
    }

    // ---- T221 inline styles --------------------------------------------------

    use InlineStyle::{Bold, BoldItalic, Code, Italic, Regular};

    /// One projected run: its slice, kind, style and struck flag.
    type R<'a> = (&'a str, RunKind, InlineStyle, bool);

    /// The runs of `text` as slices; adjacent markers merge into one and
    /// carry `(Regular, false)`, so a marker's own style is not pinned.
    fn runs(text: &str) -> Vec<R<'_>> {
        let mut out: Vec<R<'_>> = Vec::new();
        for run in inline_runs(text) {
            let slice = &text[run.start..run.end];
            match (run.kind, out.last_mut()) {
                (RunKind::Marker, Some(last)) if last.1 == RunKind::Marker => {
                    let start = run.end - slice.len() - last.0.len();
                    last.0 = &text[start..run.end];
                }
                (RunKind::Marker, _) => out.push((slice, RunKind::Marker, Regular, false)),
                (kind, _) => out.push((slice, kind, run.style, run.struck)),
            }
        }
        out
    }

    fn m(s: &str) -> R<'_> {
        (s, RunKind::Marker, Regular, false)
    }

    fn t(s: &str, style: InlineStyle, struck: bool) -> R<'_> {
        (s, RunKind::Text, style, struck)
    }

    /// The glyphs of a layout as `(ch, face, pos)`.
    fn glyph_ink(layout: &Layout) -> Vec<(char, Face, Vec2)> {
        layout
            .ink
            .iter()
            .filter_map(|ink| match *ink {
                tex::Ink::Glyph { ch, face, pos, .. } => Some((ch, face, pos)),
                tex::Ink::Rule { .. } => None,
            })
            .collect()
    }

    /// `typeset(styled)` is `typeset(plain)` with the glyph faces `faces`:
    /// same box, same glyphs at the same cells, no other ink.
    fn assert_styled(styled: &str, plain: &str, faces: &[Face]) {
        let got = typeset(styled);
        let want = plain_layout(plain);
        assert!(approx_eq(got.width, want.width, EPS), "{styled:?}");
        assert!(approx_eq(got.height, want.height, EPS), "{styled:?}");
        let want_ink = glyph_ink(&want);
        assert_eq!(got.ink.len(), want_ink.len(), "{styled:?}: {got:?}");
        assert_eq!(want_ink.len(), faces.len(), "{plain:?}");
        for ((ch, face, pos), ((want_ch, _, want_pos), want_face)) in glyph_ink(&got)
            .into_iter()
            .zip(want_ink.into_iter().zip(faces))
        {
            assert_eq!((ch, face), (want_ch, *want_face), "{styled:?}");
            assert!(pos.approx_eq(want_pos, EPS), "{styled:?}: {pos:?}");
        }
    }

    #[test]
    fn inline_styles_give_runs() {
        // Arrange / Act / Assert: each marker kind, alone and in context.
        let cases: &[(&str, Vec<R<'_>>)] = &[
            ("**b**", vec![m("**"), t("b", Bold, false), m("**")]),
            ("__b__", vec![m("__"), t("b", Bold, false), m("__")]),
            ("*i*", vec![m("*"), t("i", Italic, false), m("*")]),
            ("_i_", vec![m("_"), t("i", Italic, false), m("_")]),
            (
                "***bi***",
                vec![m("***"), t("bi", BoldItalic, false), m("***")],
            ),
            ("`c`", vec![m("`"), t("c", Code, false), m("`")]),
            ("``a`b``", vec![m("``"), t("a`b", Code, false), m("``")]),
            ("` a `", vec![m("` "), t("a", Code, false), m(" `")]),
            ("~~s~~", vec![m("~~"), t("s", Regular, true), m("~~")]),
            (
                "**~~bs~~**",
                vec![m("**~~"), t("bs", Bold, true), m("~~**")],
            ),
            (
                "a **b** c",
                vec![
                    t("a ", Regular, false),
                    m("**"),
                    t("b", Bold, false),
                    m("**"),
                    t(" c", Regular, false),
                ],
            ),
            // Decided with the owner: CommonMark, so `b` is italic.
            (
                "a*b*c",
                vec![
                    t("a", Regular, false),
                    m("*"),
                    t("b", Italic, false),
                    m("*"),
                    t("c", Regular, false),
                ],
            ),
            (
                "**a**\n*b*",
                vec![
                    m("**"),
                    t("a", Bold, false),
                    m("**"),
                    t("\n", Regular, false),
                    m("*"),
                    t("b", Italic, false),
                    m("*"),
                ],
            ),
        ];
        for (text, want) in cases {
            assert_eq!(&runs(text), want, "{text:?}");
            assert!(has_styles(text), "{text:?}");
        }
        assert_eq!(inline_runs("").len(), 0);
        assert!(!has_styles(""));
    }

    #[test]
    fn typeset_gives_styled_faces_without_marker_cells() {
        // Arrange / Act / Assert: the plain text's cells, styled faces.
        let (r, b, i, bi) = (
            Face::Text,
            Face::TextBold,
            Face::TextItalic,
            Face::TextBoldItalic,
        );
        assert_styled("**ab**", "ab", &[b, b]);
        assert_styled("__ab__", "ab", &[b, b]);
        assert_styled("*ab*", "ab", &[i, i]);
        assert_styled("***ab***", "ab", &[bi, bi]);
        assert_styled("`ab`", "ab", &[r, r]);
        assert_styled("~~ab~~", "ab", &[r, r]);
        assert_styled("a **b** _c_", "a b c", &[r, r, b, r, i]);
        assert_styled("**a**\n`b`", "a\nb", &[b, r]);
        assert_styled("``a`b``", "a`b", &[r, r, r]);
    }

    #[test]
    fn unmatched_and_escaped_markers_are_plain() {
        // Arrange / Act / Assert: unmatched markers are one plain run.
        for text in ["**a", "`a", "~a~", "a**", "``a`", "~~a", "\\$5"] {
            assert_eq!(runs(text), vec![t(text, Regular, false)], "{text:?}");
            assert!(!has_styles(text), "{text:?}");
        }
        // Escapes: the backslash is a marker, the character plain text.
        assert_eq!(
            runs("\\*a\\*"),
            vec![
                m("\\"),
                t("*a", Regular, false),
                m("\\"),
                t("*", Regular, false)
            ]
        );
        assert_eq!(
            runs("\\_\\`\\~"),
            vec![
                m("\\"),
                t("_", Regular, false),
                m("\\"),
                t("`", Regular, false),
                m("\\"),
                t("~", Regular, false),
            ]
        );
        assert!(has_styles("\\*a\\*"));
        // The escaped text takes the cells of what it shows.
        assert_styled("\\*a\\*", "*a*", &[Face::Text; 3]);
        let chars: Vec<char> = glyph_ink(&typeset("\\*a\\*")).iter().map(|g| g.0).collect();
        assert_eq!(chars, ['*', 'a', '*']);
    }

    #[test]
    fn arithmetic_and_identifiers_stay_plain() {
        // Arrange / Act / Assert
        for text in ["a*b", "2 * 3", "x_1", "snake_case_name", "a ** b", "a ~ b"] {
            assert_eq!(runs(text), vec![t(text, Regular, false)], "{text:?}");
            assert!(!has_styles(text), "{text:?}");
            assert_eq!(*typeset(text), plain_layout(text), "{text:?}");
        }
    }

    #[test]
    fn styles_and_formulas_do_not_mix() {
        // Arrange / Act / Assert: markers inside a formula are math.
        let f = "$a*b*c$";
        assert_eq!(runs(f), vec![(f, RunKind::Formula, Regular, false)]);
        assert!(!has_styles(f));
        assert_eq!(*typeset(f), tex::layout(&tex::parse(f)));

        // Code spans keep markers and dollars as written.
        assert_eq!(runs("`*a*`"), vec![m("`"), t("*a*", Code, false), m("`")]);
        assert_eq!(runs("`$x$`"), vec![m("`"), t("$x$", Code, false), m("`")]);
        assert_styled("`$x$`", "$x$", &[Face::Text; 3]);
        let chars: Vec<char> = glyph_ink(&typeset("`$x$`")).iter().map(|g| g.0).collect();
        assert_eq!(chars, ['$', 'x', '$']);

        // A formula in bold text is one bold formula run, still typeset.
        let text = "**a $x$ b**";
        assert_eq!(
            runs(text),
            vec![
                m("**"),
                t("a ", Bold, false),
                ("$x$", RunKind::Formula, Bold, false),
                t(" b", Bold, false),
                m("**"),
            ]
        );
        let ink = glyph_ink(&typeset(text));
        assert!(ink.iter().any(|g| g.1 == Face::Math), "{ink:?}");
        assert!(
            ink.iter().any(|g| g.0 == 'a' && g.1 == Face::TextBold),
            "{ink:?}"
        );
        assert!(
            ink.iter().any(|g| g.0 == 'b' && g.1 == Face::TextBold),
            "{ink:?}"
        );
        assert!(!ink.iter().any(|g| g.0 == '*'), "{ink:?}");
    }

    #[test]
    fn bounds_skip_markers_source_bounds_keep_them() {
        // Arrange
        let o = v(1.0, 2.0);
        let cases = [
            ("**ab**", (2.0, 1.0), (6.0, 1.0)),
            ("a `b`", (3.0, 1.0), (5.0, 1.0)),
            ("**a**\n**bc**", (2.0, 2.0), (6.0, 2.0)),
        ];
        for (text, (cols, rows), (src_cols, src_rows)) in cases {
            // Act
            let b = bounds(o, text, 10.0);
            let s = source_bounds(o, text, 10.0);

            // Assert: cells of 6 by lines of 12.5 at size 10.
            assert!(b.min.approx_eq(o, EPS), "{text:?} {b:?}");
            assert!(
                b.max.approx_eq(o + v(cols * 6.0, rows * 12.5), EPS),
                "{text:?} {b:?}"
            );
            assert!(
                s.max.approx_eq(o + v(src_cols * 6.0, src_rows * 12.5), EPS),
                "{text:?} {s:?}"
            );
        }
    }

    #[test]
    fn decorations_place_bands_and_strikes() {
        // Arrange
        let strike_y = BASELINE - STRIKE_RISE;
        let band = |c0: f32, c1: f32, line: f32| Decoration::CodeBand {
            min: v(c0 * ADVANCE, line * LINE_HEIGHT),
            max: v(c1 * ADVANCE, (line + 1.0) * LINE_HEIGHT),
        };
        let strike = |c0: f32, c1: f32, line: f32| Decoration::Strike {
            a: v(c0 * ADVANCE, line * LINE_HEIGHT + strike_y),
            b: v(c1 * ADVANCE, line * LINE_HEIGHT + strike_y),
            width: STRIKE_WIDTH,
        };
        let cases = [
            ("ab", vec![]),
            ("**ab**", vec![]),
            ("`ab`", vec![band(0.0, 2.0, 0.0)]),
            ("x `ab`", vec![band(2.0, 4.0, 0.0)]),
            ("~~ab~~", vec![strike(0.0, 2.0, 0.0)]),
            (
                "~~a~~\n~~bc~~",
                vec![strike(0.0, 1.0, 0.0), strike(0.0, 2.0, 1.0)],
            ),
            (
                "`a` ~~b~~",
                vec![band(0.0, 1.0, 0.0), strike(2.0, 3.0, 0.0)],
            ),
        ];
        for (text, want) in cases {
            // Act
            let got = decorations(text);

            // Assert
            assert_eq!(got.len(), want.len(), "{text:?}: {got:?}");
            for (g, w) in got.iter().zip(&want) {
                let close = match (g, w) {
                    (
                        Decoration::CodeBand { min, max },
                        Decoration::CodeBand {
                            min: wmin,
                            max: wmax,
                        },
                    ) => min.approx_eq(*wmin, EPS) && max.approx_eq(*wmax, EPS),
                    (
                        Decoration::Strike { a, b, width },
                        Decoration::Strike {
                            a: wa,
                            b: wb,
                            width: ww,
                        },
                    ) => {
                        a.approx_eq(*wa, EPS)
                            && b.approx_eq(*wb, EPS)
                            && approx_eq(*width, *ww, EPS)
                    }
                    _ => false,
                };
                assert!(close, "{text:?}: {g:?} vs {w:?}");
            }
        }
        assert!(approx_eq(STRIKE_RISE, 0.265, EPS));
        assert!(approx_eq(STRIKE_WIDTH, 0.06, EPS));
    }

    // ---- T224 fenced code blocks -------------------------------------------

    /// `typeset(text)` has the box, glyphs and faces of the plain layout of
    /// `shown`, all in the text face.
    fn assert_shown(text: &str, shown: &str) {
        let faces = vec![Face::Text; glyph_ink(&plain_layout(shown)).len()];
        assert_styled(text, shown, &faces);
    }

    /// The text of the runs of `text` that carry an info string, trailing
    /// newlines dropped, and the info strings they carry.
    fn lang_runs(text: &str) -> (String, Vec<&str>) {
        let mut shown = String::new();
        let mut langs = Vec::new();
        for run in inline_runs(text) {
            if let Some((start, end)) = run.lang {
                assert_eq!(run.kind, RunKind::Text, "{text:?}");
                assert_eq!((run.style, run.struck), (Code, false), "{text:?}");
                shown.push_str(&text[run.start..run.end]);
                langs.push(&text[start..end]);
            }
        }
        (shown.trim_end_matches('\n').to_owned(), langs)
    }

    #[test]
    fn code_blocks_are_literal() {
        // Arrange / Act / Assert: content as written, fences take no cells.
        let literal = "a*b* _c_ $x$ \\$ \\*\n**d** `e` ~~f~~";
        assert_shown(&format!("```\n{literal}\n```"), literal);
        assert!(
            !decorations(&format!("```\n{literal}\n```"))
                .iter()
                .any(|d| matches!(d, Decoration::Strike { .. }))
        );
        for (text, shown) in [
            ("x\n```\na\n```\ny", "x\na\ny"),
            ("x\n```\na\n```", "x\na"),
            ("```\na\n```\n", "a\n"),
            ("```\n\n a\n```", "\n a"),
            ("x\n```", "x"),
        ] {
            assert_shown(text, shown);
        }
        let empty = typeset("```\n```");
        assert!(empty.ink.is_empty(), "{empty:?}");
        assert!(approx_eq(empty.width, 0.0, EPS), "{empty:?}");
        assert_styled("**a**\n```\nb\n```", "a\nb", &[Face::TextBold, Face::Text]);
    }

    #[test]
    fn unclosed_code_block_runs_to_the_end() {
        // Arrange / Act / Assert: closing rules.
        for (text, shown) in [
            ("```\n*a*", "*a*"),
            ("~~~\n```\n~~~", "```"),
            ("````\n```\n````", "```"),
            ("```\na\n`````  \nb", "a\nb"),
            ("```\na\n~~~\n```x", "a\n~~~\n```x"),
        ] {
            assert_shown(text, shown);
        }

        // Not fences: plain text as before.
        for text in [" ```", "x ```", "``` a`b", "``"] {
            assert_eq!(runs(text), vec![t(text, Regular, false)], "{text:?}");
            assert!(inline_runs(text).iter().all(|r| r.lang.is_none()));
        }
        assert_eq!(
            runs("```a```"),
            vec![m("```"), t("a", Code, false), m("```")]
        );
        assert!(inline_runs("```a```").iter().all(|r| r.lang.is_none()));
    }

    #[test]
    fn code_block_keeps_its_info_string() {
        // Arrange / Act / Assert: the content runs carry the trimmed info.
        for text in ["```cpp\nint a;\n```", "~~~  cpp  \nint a;"] {
            let (shown, langs) = lang_runs(text);
            assert_eq!(shown, "int a;", "{text:?}");
            assert!(langs.iter().all(|&l| l == "cpp"), "{text:?}: {langs:?}");
        }
        let (shown, langs) = lang_runs("`a`\n```py\nb\n```\nc");
        assert_eq!(shown, "b");
        assert!(langs.iter().all(|&l| l == "py"), "{langs:?}");
        let plain = inline_runs("```\nint a;\n```");
        assert!(plain.iter().all(|r| r.lang.is_none()));

        // It changes nothing shown.
        let (with, without) = ("```cpp\nint a;\n```", "```\nint a;\n```");
        assert_eq!(*typeset(with), *typeset(without));
        assert_eq!(
            bounds(Vec2::ZERO, with, 10.0),
            bounds(Vec2::ZERO, without, 10.0)
        );
    }

    /// The decorations of `text` are code bands over the cells
    /// `[c0, c1, l0, l1]`, in that order.
    fn assert_bands(text: &str, want: &[[f32; 4]]) {
        let got = decorations(text);
        assert_eq!(got.len(), want.len(), "{text:?}: {got:?}");
        for (d, &[c0, c1, l0, l1]) in got.iter().zip(want) {
            let Decoration::CodeBand { min, max } = *d else {
                panic!("{text:?}: not a band: {d:?}");
            };
            assert!(
                min.approx_eq(v(c0 * ADVANCE, l0 * LINE_HEIGHT), EPS)
                    && max.approx_eq(v(c1 * ADVANCE, l1 * LINE_HEIGHT), EPS),
                "{text:?}: {d:?}"
            );
        }
    }

    #[test]
    fn code_blocks_have_one_box() {
        // Arrange / Act / Assert
        assert_bands("```\nab\ncde\n```", &[[0.0, 3.0, 0.0, 2.0]]);
        assert_bands("```\n\nab\n\n```", &[[0.0, 2.0, 0.0, 3.0]]);
        assert_bands(
            "x\n```\nab\n```\n~~~\nc\n~~~",
            &[[0.0, 2.0, 1.0, 2.0], [0.0, 1.0, 2.0, 3.0]],
        );
        assert_bands("```\n```", &[]);
        assert_bands("```\n\n```", &[]);
        assert_bands(
            "`a`\n```\nbb\n```",
            &[[0.0, 1.0, 0.0, 1.0], [0.0, 2.0, 1.0, 2.0]],
        );

        // Below a tall formula line the box follows its line.
        let text = "$\\frac{a}{b}$\n```\nx\n```";
        let x = glyph_ink(&typeset(text))
            .into_iter()
            .find(|g| g.0 == 'x' && g.1 == Face::Text)
            .map(|g| g.2);
        let got = decorations(text);
        let (Some(x), [Decoration::CodeBand { min, max }]) = (x, got.as_slice()) else {
            panic!("want the `x` glyph and one band: {x:?} {got:?}");
        };
        assert!(min.approx_eq(v(0.0, x.y - BASELINE), EPS), "{min:?}");
        assert!(
            max.approx_eq(v(ADVANCE, x.y - BASELINE + LINE_HEIGHT), EPS),
            "{max:?}"
        );
    }

    fn arb_marked_text() -> impl Strategy<Value = String> {
        let pieces = vec![
            "*", "_", "~", "`", "\\", "$", " ", "a", "\n", "é", "```", "~~~", "```cpp",
        ];
        prop::collection::vec(
            prop_oneof![
                13 => prop::sample::select(pieces).prop_map(str::to_owned),
                1 => any::<char>().prop_map(String::from),
            ],
            0..40,
        )
        .prop_map(|parts| parts.concat())
    }

    proptest! {
        #[test]
        fn inline_runs_cover_the_text(text in arb_marked_text()) {
            // Act
            let all = inline_runs(&text);

            // Assert: non-empty, contiguous, on char boundaries, total.
            let mut at = 0;
            for run in &all {
                prop_assert_eq!(run.start, at);
                prop_assert!(run.start < run.end);
                prop_assert!(text.is_char_boundary(run.start));
                prop_assert!(text.is_char_boundary(run.end));
                at = run.end;
            }
            prop_assert_eq!(at, text.len());
            for pair in all.windows(2) {
                let same = pair[0].kind == RunKind::Text
                    && pair[1].kind == RunKind::Text
                    && (pair[0].style, pair[0].struck) == (pair[1].style, pair[1].struck);
                prop_assert!(!same, "unmerged text runs {:?}", pair);
            }
            prop_assert_eq!(
                has_styles(&text),
                all.iter().any(|r| r.kind == RunKind::Marker)
            );
            let b = bounds(Vec2::ZERO, &text, 10.0);
            prop_assert!(b.min.x.is_finite() && b.min.y.is_finite(), "{:?}", b);
            prop_assert!(b.max.x.is_finite() && b.max.y.is_finite(), "{:?}", b);
            for d in decorations(&text) {
                let (p, q) = match d {
                    Decoration::CodeBand { min, max } => (min, max),
                    Decoration::Strike { a, b, .. } => (a, b),
                };
                prop_assert!(p.x.is_finite() && p.y.is_finite() && q.x.is_finite() && q.y.is_finite());
            }
        }
    }

    fn arb_text() -> impl Strategy<Value = String> {
        prop::collection::vec(
            prop_oneof![
                Just('a'),
                Just('\n'),
                Just('é'),
                Just('∑'),
                Just('𝔸'),
                any::<char>(),
            ],
            0..40,
        )
        .prop_map(|chars| chars.into_iter().collect())
    }

    proptest! {
        #[test]
        fn layout_caret_from_point_is_char_boundary(
            text in arb_text(),
            x in -100.0f32..400.0,
            y in -100.0f32..400.0,
            size in prop_oneof![0.1f32..50.0, Just(f32::NAN), Just(0.0f32)],
        ) {
            // Act
            let caret = caret_from_point(v(0.0, 0.0), &text, size, v(x, y));

            // Assert
            prop_assert!(caret <= text.len());
            prop_assert!(text.is_char_boundary(caret));
        }

        #[test]
        fn layout_bounds_contain_every_glyph_cell(
            text in arb_text(),
            ox in -1000.0f32..1000.0,
            oy in -1000.0f32..1000.0,
            size in 0.1f32..50.0,
        ) {
            // Arrange
            let origin = v(ox, oy);
            let b = source_bounds(origin, &text, size).expand(1e-2);

            // Act / Assert: each glyph cell and each caret point lies inside.
            for g in glyphs(origin, &text, size) {
                let top = v(g.pos.x, g.pos.y - BASELINE * size);
                let cell = v(top.x + ADVANCE * size, top.y + LINE_HEIGHT * size);
                prop_assert!(b.contains(top) && b.contains(cell), "{g:?} {b:?}");
            }
            for (caret, _) in text.char_indices().chain([(text.len(), ' ')]) {
                let p = caret_point(origin, &text, size, caret);
                prop_assert!(b.contains(p), "caret {caret} at {p:?} {b:?}");
                let (line, col) = line_col(&text, caret);
                prop_assert_eq!(caret_index(&text, line, col), caret);
            }
        }
    }
    // ---- T31 fitting text into a frame -------------------------------------

    #[test]
    fn fit_shrinks_text_to_frame_and_caps_at_size() {
        // Arrange: frame 80 × 40.
        let frame = Aabb::from_corners(v(10.0, 5.0), v(90.0, 45.0));

        // Act / Assert: "ab" (1.2 × 1.25 em) keeps size 10.
        let Some((_, size)) = fit("ab", frame, 10.0) else {
            panic!("fits");
        };
        assert!(approx_eq(size, 10.0, EPS));

        // Ten cells (6 em wide) shrink to 80 / 6.
        let Some((_, size)) = fit("abcdefghij", frame, 20.0) else {
            panic!("fits");
        };
        assert!(approx_eq(size, 80.0 / 6.0, 1e-3));

        // Four lines (5 em tall) shrink to 40 / 5.
        let Some((_, size)) = fit("a\nb\nc\nd", frame, 20.0) else {
            panic!("fits");
        };
        assert!(approx_eq(size, 8.0, 1e-3));
    }

    #[test]
    fn fit_centres_the_layout_in_the_frame() {
        let frame = Aabb::from_corners(v(10.0, 5.0), v(90.0, 45.0));

        let Some((origin, size)) = fit("ab", frame, 10.0) else {
            panic!("fits");
        };

        let b = bounds(origin, "ab", size);
        assert!(b.center().approx_eq(frame.center(), EPS), "{b:?}");

        // A formula is centred by its typeset box.
        let Some((origin, size)) = fit("$x^2$", frame, 10.0) else {
            panic!("fits");
        };
        let b = bounds(origin, "$x^2$", size);
        assert!(b.center().approx_eq(frame.center(), 1e-3), "{b:?}");
        assert!(b.width() <= frame.width() + EPS && b.height() <= frame.height() + EPS);
    }

    #[test]
    fn fit_of_blank_text_is_none() {
        let frame = Aabb::from_corners(v(0.0, 0.0), v(10.0, 10.0));

        assert!(fit("", frame, 10.0).is_none());
        assert!(fit(" \n ", frame, 10.0).is_none());
        assert!(fit("a", frame, 0.0).is_none());
        assert!(fit("a", frame, f32::NAN).is_none());
        let flat = Aabb::from_corners(v(0.0, 0.0), v(10.0, 0.0));
        assert!(fit("a", flat, 10.0).is_none());
    }

    #[test]
    fn fit_source_places_empty_text_at_full_size() {
        // Arrange: frame 80 × 40 centred at (50, 25).
        let frame = Aabb::from_corners(v(10.0, 5.0), v(90.0, 45.0));

        // Act: the caret of a just-opened edit needs a place.
        let Some((origin, size)) = fit_source("", frame, 10.0) else {
            panic!("an empty edit has a place");
        };

        // Assert: one empty line, centred.
        assert!(approx_eq(size, 10.0, EPS));
        assert!(origin.approx_eq(v(50.0, 25.0 - 6.25), EPS), "{origin:?}");

        // The source box is fitted, not the typeset one.
        let Some((origin, size)) = fit_source("$x$", frame, 100.0) else {
            panic!("fits");
        };
        let b = source_bounds(origin, "$x$", size);
        assert!(approx_eq(b.width(), 80.0, 1e-3) || approx_eq(b.height(), 40.0, 1e-3));
    }

    // ---- T112: user macros (ADR-T112-1) ----

    fn macros(blocks: &[&str]) {
        set_macros(tex::MacroTable::from_texts(blocks.iter().copied()));
    }

    #[test]
    fn typeset_expands_user_macros() {
        macros(&["$\\newcommand{\\R}{\\mathbb{R}}$"]);
        assert_eq!(*typeset("$\\R$"), tex::layout(&tex::parse("$\\mathbb{R}$")));
        macros(&[]);
    }

    #[test]
    fn typeset_relayouts_only_users_of_changed_macro() {
        macros(&["$\\newcommand{\\a}{x}\\newcommand{\\b}{y}$"]);
        let a1 = typeset("$\\a$");
        let b1 = typeset("$\\b$");
        let plain1 = typeset("$z$");
        macros(&["$\\newcommand{\\a}{xxx}\\newcommand{\\b}{y}$"]);
        let a2 = typeset("$\\a$");
        assert!(a2.width > a1.width);
        assert!(Rc::ptr_eq(&b1, &typeset("$\\b$")));
        assert!(Rc::ptr_eq(&plain1, &typeset("$z$")));
        macros(&[]);
    }

    #[test]
    fn typeset_notices_macro_defined_later() {
        macros(&[]);
        let before = typeset("$\\q$");
        macros(&["$\\newcommand{\\q}{x}$"]);
        let after = typeset("$\\q$");
        assert_eq!(*after, tex::layout(&tex::parse("$x$")));
        assert_ne!(*before, *after);
        macros(&[]);
    }

    #[test]
    fn typeset_follows_macros_used_through_other_macros() {
        macros(&["$\\newcommand{\\a}{\\b}\\newcommand{\\b}{x}$"]);
        let first = typeset("$\\a$");
        macros(&["$\\newcommand{\\a}{\\b}\\newcommand{\\b}{xx}$"]);
        assert!(typeset("$\\a$").width > first.width);
        macros(&[]);
    }

    #[test]
    fn typeset_of_a_definition_block_is_empty() {
        macros(&["$\\newcommand{\\a}{x}$"]);
        assert_eq!(typeset("$\\newcommand{\\a}{x}$").ink.len(), 0);
        macros(&[]);
    }

    proptest! {
        #[test]
        fn fit_always_inside_frame(
            text in "[a-z ]{1,12}(\n[a-z]{0,8}){0,3}",
            w in 0.5_f32..500.0,
            h in 0.5_f32..500.0,
            size in 0.1_f32..200.0,
        ) {
            let frame = Aabb::from_corners(v(-3.0, 7.0), v(-3.0 + w, 7.0 + h));
            if let Some((origin, fitted)) = fit_source(&text, frame, size) {
                let b = source_bounds(origin, &text, fitted);
                prop_assert!(fitted <= size * (1.0 + 1e-5));
                prop_assert!(b.min.x >= frame.min.x - 1e-3 && b.max.x <= frame.max.x + 1e-3);
                prop_assert!(b.min.y >= frame.min.y - 1e-3 && b.max.y <= frame.max.y + 1e-3);
            } else {
                prop_assert!(false, "a valid frame and size always fit");
            }
        }
    }
}
