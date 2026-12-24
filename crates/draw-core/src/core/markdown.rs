//! Converts Markdown notes into a [`DocFile`] (`.draw` document).
//!
//! [`parse_blocks`] builds the block tree and [`markdown_to_doc`] lays it out
//! (ADR-T222-1): headings get distinct text sizes; emphasis, inline code,
//! fenced code blocks and `$…$` / `$$…$$` TeX math are kept for
//! [`text_layout`] to draw; thematic breaks split pages (up to
//! [`PAGE_BUTTONS`]); HTML tags and comments are dropped. Quotes get a line on
//! their left, lists become indented text blocks, links show their target,
//! images become rectangles and tables grids (ADR-T225-1).

use std::collections::HashMap;

use crate::core::command::Command;
use crate::core::editor::{Editor, PAGE_BUTTONS};
use crate::core::file::DocFile;
use crate::core::geom::Vec2;
use crate::core::palette::ColorId;
use crate::core::shape::{
    CellFill, CellText, GRID_MAX_CELLS, SHAPE_TEXT_FILL, Shape, ShapeText, Style,
};
use crate::core::snapshot::MAX_TEXT_SIZE_PX;
use crate::core::text_layout;
use crate::core::tools::text::clean_paste;

/// Left margin of generated blocks, in world units.
const MARGIN_X: f32 = 80.0;
/// Top margin of each page, in world units.
const MARGIN_Y: f32 = 80.0;
/// Vertical gap between consecutive blocks, in world units.
const BLOCK_GAP: f32 = 14.0;
/// Extra vertical space before a heading (except at the top of a page).
const HEADING_TOP_GAP: f32 = 10.0;
/// Body text size in world units (`text_size_px(3.0)`).
pub const BODY_SIZE_PX: f32 = 18.0;
/// Step to the right inside a quote or a list item: two cells of body text.
const INDENT: f32 = 2.0 * text_layout::ADVANCE * BODY_SIZE_PX;
/// Style of rules, quote lines, image boxes and tables.
const LINE_STYLE: Style = Style {
    color: ColorId::INK,
    width: 2.0,
};
/// Fill of a table's header row: the palette's blue.
const HEADER_FILL: ColorId = match ColorId::new(3) {
    Some(blue) => blue,
    None => ColorId::INK,
};
/// Longest reference label.
const MAX_LABEL_BYTES: usize = 999;

/// Font size in world units for ATX heading level `1..=6`.
#[must_use]
pub fn heading_size(level: usize) -> f32 {
    let size: f32 = match level {
        1 => 40.0,
        2 => 34.0,
        3 => 28.0,
        4 => 24.0,
        5 => 21.0,
        _ => 19.0,
    };
    size.min(MAX_TEXT_SIZE_PX)
}

/// Space above and below the rule drawn for a thematic break on the last page.
const RULE_GAP: f32 = 7.0;
/// Length of that rule.
const RULE_LENGTH: f32 = 640.0;

/// One block of a Markdown document (`CommonMark` block structure and GFM
/// tables), as built by [`parse_blocks`].
///
/// Inline text stays raw here; [`inline_markup`] turns it into text-block
/// markup (ADR-T222-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// ATX or setext heading.
    Heading {
        /// Heading level, `1..=6`.
        level: u8,
        /// Raw inline source: setext lines joined with `'\n'`, ATX closing
        /// `#`s removed, trimmed.
        text: String,
    },
    /// Raw inline source: the lines joined with `'\n'`, each line with its
    /// leading whitespace removed and trailing whitespace kept (hard breaks).
    Paragraph(String),
    /// Fenced or indented code.
    Code {
        /// The opening run as written (```` ``` ````, `~~~~`); ```` ``` ````
        /// for indented code.
        fence: String,
        /// The trimmed info string, empty if none.
        info: String,
        /// The content lines joined with `'\n'`, without a trailing newline.
        /// A fenced block's lines lose up to the fence's indent; an indented
        /// block's lines lose 4 columns and its trailing blank lines.
        text: String,
    },
    /// `$$` … `$$`: the non-empty trimmed lines joined with `' '`.
    Math(String),
    /// `---`, `***` or `___` that is not a setext underline.
    ThematicBreak,
    /// Blockquote with its inner blocks.
    Quote(Vec<Block>),
    /// Bullet or ordered list.
    List {
        /// `Some(n)` for an ordered list starting at `n`.
        start: Option<u64>,
        /// The items, in order.
        items: Vec<ListItem>,
    },
    /// GFM table.
    Table {
        /// Header row first, separator row dropped; cells are trimmed raw
        /// inline source with `\|` replaced by `|`.
        rows: Vec<Vec<String>>,
    },
    /// `[label]: url "title"` on one line; the title is dropped.
    LinkDefinition {
        /// The label as written.
        label: String,
        /// The link target.
        url: String,
    },
}

/// One list item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    /// `Some(checked)` for a GFM task item (`[ ]`, `[x]`, `[X]`); the box is
    /// removed from the item's first paragraph.
    pub task: Option<bool>,
    /// The item's blocks.
    pub blocks: Vec<Block>,
}

/// Deepest nesting of containers (and link labels) that is still parsed;
/// deeper markers stay text, so hostile input cannot overflow the stack.
const MAX_DEPTH: usize = 16;

/// Parses Markdown into blocks. Total: never panics; HTML comments are
/// skipped.
#[must_use]
pub fn parse_blocks(source: &str) -> Vec<Block> {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    if lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    parse_lines(&lines, 0)
}

/// Turns raw inline source into text-block markup (ADR-T222-1): soft break →
/// `' '`, hard break → `'\n'`, escapes and entities resolved, HTML tags
/// removed, code spans, `$…$` and emphasis markers copied as written. Leading
/// and trailing whitespace of the result is trimmed.
#[must_use]
pub fn inline_markup(source: &str) -> String {
    render_inline(source, &Links::new(), 0).markup()
}

/// Link targets by normalized label.
type Links = HashMap<String, String>;

/// The key under which a reference label is defined and looked up.
fn normalize_label(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Adds every link definition of `blocks` to `links`; the first one wins.
fn collect_links(blocks: &[Block], links: &mut Links) {
    for block in blocks {
        match block {
            Block::LinkDefinition { label, url } => {
                links
                    .entry(normalize_label(label))
                    .or_insert_with(|| unescape(url));
            }
            Block::Quote(inner) => collect_links(inner, links),
            Block::List { items, .. } => {
                for item in items {
                    collect_links(&item.blocks, links);
                }
            }
            Block::Heading { .. }
            | Block::Paragraph(_)
            | Block::Code { .. }
            | Block::Math(_)
            | Block::ThematicBreak
            | Block::Table { .. } => {}
        }
    }
}

/// An image met by the inline pass.
struct Image {
    /// The alt text as markup.
    alt: String,
    /// The last path segment of the target.
    file: String,
}

/// The state of the inline pass.
struct Inline<'a> {
    links: &'a Links,
    out: String,
    images: Vec<Image>,
    /// Characters of `out`, whitespace aside, that are image alts.
    alt_chars: usize,
}

impl Inline<'_> {
    fn markup(&self) -> String {
        self.out.trim().to_owned()
    }

    /// Whether there are images and nothing else to show.
    fn only_images(&self) -> bool {
        !self.images.is_empty() && visible_chars(&self.out) == self.alt_chars
    }
}

fn visible_chars(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

fn render_inline<'a>(source: &str, links: &'a Links, depth: usize) -> Inline<'a> {
    let mut inline = Inline {
        links,
        out: String::with_capacity(source.len()),
        images: Vec::new(),
        alt_chars: 0,
    };
    push_inline(&mut inline, source, depth);
    inline
}

/// Converts Markdown `source` into a validated [`DocFile`].
#[must_use]
pub fn markdown_to_doc(source: &str) -> DocFile {
    let blocks = parse_blocks(source);
    let mut links = Links::new();
    collect_links(&blocks, &mut links);
    let mut layout = Layout {
        editor: Editor::new(),
        links,
        page: 0,
        x: MARGIN_X,
        y: MARGIN_Y,
        bottom: MARGIN_Y,
        drawn: 0,
        lists: 0,
        containers: 0,
        page_has_content: false,
    };
    layout.blocks(&blocks);
    if layout.page != 0 {
        layout.editor.apply(Command::GoToPage(0));
    }
    layout.editor.file()
}

/// The pages being filled, top to bottom.
struct Layout {
    editor: Editor,
    links: Links,
    page: usize,
    /// Left edge of the next shape.
    x: f32,
    y: f32,
    /// Bottom of the last shape.
    bottom: f32,
    /// Shapes added so far.
    drawn: usize,
    /// Lists around the next block.
    lists: usize,
    /// Quotes and list items around the next block.
    containers: usize,
    page_has_content: bool,
}

impl Layout {
    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            self.block(block);
        }
    }

    fn block(&mut self, block: &Block) {
        match block {
            Block::Heading { level, text } => {
                self.prose(text, heading_size(usize::from(*level)), true);
            }
            Block::Paragraph(source) => self.prose(source, BODY_SIZE_PX, false),
            Block::Code { fence, info, text } => self.body(&fenced(fence, info, text)),
            Block::Math(tex) => self.body(&format!("${tex}$")),
            Block::ThematicBreak => self.thematic_break(),
            Block::Quote(inner) => self.quote(inner),
            Block::List { start, items } => {
                let mut lines = Vec::new();
                self.list(&mut lines, *start, items, 0);
                self.flush(&mut lines);
            }
            Block::Table { rows } => self.table(rows),
            Block::LinkDefinition { .. } => {}
        }
    }

    fn inline(&self, source: &str) -> (String, bool, Vec<Image>) {
        let inline = render_inline(source, &self.links, 0);
        (inline.markup(), inline.only_images(), inline.images)
    }

    /// A heading or paragraph, and then its images.
    fn prose(&mut self, source: &str, size: f32, is_heading: bool) {
        let (markup, only_images, images) = self.inline(source);
        if !only_images {
            self.text(&markup, size, is_heading);
        }
        self.images(&images);
    }

    /// Lays out with the left edge `offset` further right, inside one more
    /// container.
    fn indented(&mut self, offset: f32, draw: impl FnOnce(&mut Self)) {
        let x = self.x;
        self.x += offset;
        self.containers += 1;
        draw(self);
        self.containers -= 1;
        self.x = x;
    }

    /// The inner blocks, with a line on their left.
    fn quote(&mut self, inner: &[Block]) {
        let (top, drawn) = (self.y, self.drawn);
        self.indented(INDENT, |layout| layout.blocks(inner));
        if self.drawn > drawn {
            let line = Shape::Line {
                a: Vec2::new(self.x, top),
                b: Vec2::new(self.x, self.bottom),
                style: LINE_STYLE,
            };
            self.add(line, self.bottom);
        }
    }

    /// Adds the lines of a list, `level` lists below the first one of the
    /// text block; blocks that are not text end that block.
    fn list(
        &mut self,
        lines: &mut Vec<String>,
        start: Option<u64>,
        items: &[ListItem],
        level: usize,
    ) {
        let bullet = match self.lists {
            0 => '•',
            1 => '◦',
            _ => '▪',
        };
        self.lists += 1;
        let pad = "  ".repeat(level);
        // Where the items' other blocks go; `level` is at most `MAX_DEPTH`.
        let offset = INDENT * f32::from(u8::try_from(level + 1).unwrap_or(u8::MAX));
        for (number, item) in (start.unwrap_or(0)..).zip(items) {
            let task = item.task.map(|done| if done { '■' } else { '□' });
            let marker = match (start, task) {
                (Some(_), None) => format!("{number}. "),
                (Some(_), Some(task)) => format!("{number}. {task} "),
                (None, task) => format!("{} ", task.unwrap_or(bullet)),
            };
            let rest = format!("{pad}{}", " ".repeat(marker.chars().count()));
            // The marker, until the item's first line takes it.
            let mut head = Some(format!("{pad}{marker}"));
            for block in &item.blocks {
                match block {
                    Block::Heading { text, .. } | Block::Paragraph(text) => {
                        let (markup, only_images, images) = self.inline(text);
                        if !only_images && !markup.is_empty() {
                            item_line(lines, &mut head, &rest, &markup);
                        }
                        if !images.is_empty() {
                            marker_line(lines, &mut head);
                            self.flush(lines);
                            self.indented(offset, |layout| layout.images(&images));
                        }
                    }
                    Block::Math(tex) => item_line(lines, &mut head, &rest, &format!("${tex}$")),
                    Block::List { start, items } => {
                        marker_line(lines, &mut head);
                        self.list(lines, *start, items, level + 1);
                    }
                    Block::LinkDefinition { .. } => {}
                    Block::Code { .. }
                    | Block::Quote(_)
                    | Block::Table { .. }
                    | Block::ThematicBreak => {
                        marker_line(lines, &mut head);
                        self.flush(lines);
                        self.indented(offset, |layout| layout.block(block));
                    }
                }
            }
            marker_line(lines, &mut head);
        }
        self.lists -= 1;
    }

    /// Draws the collected list lines as one text block.
    fn flush(&mut self, lines: &mut Vec<String>) {
        self.body(&lines.join("\n"));
        lines.clear();
    }

    /// One rectangle per image, holding its alt and file name.
    fn images(&mut self, images: &[Image]) {
        for image in images {
            let mut file = String::new();
            for c in image.file.chars() {
                push_literal(&mut file, c);
            }
            let label = [image.alt.trim(), &file]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            let Some(text) = ShapeText::new(clean_paste(&label), BODY_SIZE_PX) else {
                continue;
            };
            let size = box_for(&text.text);
            let a = Vec2::new(self.x, self.y);
            let b = a + size;
            let rect = Shape::Rect {
                a,
                b,
                style: LINE_STYLE,
                fill: None,
                label: None,
                text: Some(text),
            };
            self.add(rect, b.y);
            self.y = b.y + BLOCK_GAP;
        }
    }

    /// A grid with a filled header row, or plain lines if it has too many
    /// cells for one.
    fn table(&mut self, rows: &[Vec<String>]) {
        let width = rows.first().map_or(0, Vec::len);
        let most = 1..=GRID_MAX_CELLS;
        let dimension = |n: usize| u32::try_from(n).ok().filter(|n| most.contains(n));
        let (Some(cols), Some(row_count)) = (dimension(width), dimension(rows.len())) else {
            let lines: Vec<String> = rows
                .iter()
                .map(|row| {
                    let cells: Vec<String> = row.iter().map(|cell| self.inline(cell).0).collect();
                    cells.join(" | ")
                })
                .collect();
            self.body(&lines.join("\n"));
            return;
        };
        let mut texts = Vec::new();
        // An empty table still has cells the size of one character.
        let mut cell = box_for("0");
        for (row, cells) in (0..row_count).zip(rows) {
            for (col, source) in (0..cols).zip(cells) {
                let markup = clean_paste(&self.inline(source).0);
                let Some(content) = ShapeText::new(markup, BODY_SIZE_PX) else {
                    continue;
                };
                let needed = box_for(&content.text);
                cell = Vec2::new(cell.x.max(needed.x), cell.y.max(needed.y));
                texts.push(CellText { col, row, content });
            }
        }
        let a = Vec2::new(self.x, self.y);
        let b = a + Vec2::new(cell.x * cols as f32, cell.y * row_count as f32);
        let fills = (0..cols)
            .map(|col| CellFill {
                col,
                row: 0,
                color: HEADER_FILL,
            })
            .collect();
        let grid = Shape::Grid {
            a,
            b,
            cols,
            rows: row_count,
            style: LINE_STYLE,
            axes: false,
            fills,
            texts,
        };
        self.add(grid, b.y);
        self.y = b.y + BLOCK_GAP;
    }

    fn add(&mut self, shape: Shape, bottom: f32) {
        self.editor.insert_shape(shape);
        self.bottom = bottom;
        self.drawn += 1;
        self.page_has_content = true;
    }

    fn body(&mut self, text: &str) {
        self.text(text, BODY_SIZE_PX, false);
    }

    /// Adds a text block under the previous one, unless it is blank.
    fn text(&mut self, text: &str, size: f32, is_heading: bool) {
        let cleaned = clean_paste(text);
        if cleaned.trim().is_empty() {
            return;
        }
        if is_heading && self.page_has_content {
            self.y += HEADING_TOP_GAP;
        }
        let origin = Vec2::new(self.x, self.y);
        let height = text_layout::bounds(origin, &cleaned, size)
            .height()
            .max(size);
        let shape = Shape::Text {
            origin,
            text: cleaned,
            size,
            style: Style {
                color: ColorId::INK,
                width: 3.0,
            },
        };
        self.add(shape, self.y + height);
        self.y += height + BLOCK_GAP;
    }

    /// At the top level, starts the next page, and on the last one draws a
    /// horizontal rule; nothing on an empty page. Inside a container it is
    /// always a rule.
    fn thematic_break(&mut self) {
        let top_level = self.containers == 0;
        if top_level && !self.page_has_content {
            return;
        }
        if top_level && self.page + 1 < PAGE_BUTTONS {
            self.page += 1;
            self.editor.apply(Command::GoToPage(self.page));
            self.y = MARGIN_Y;
            self.page_has_content = false;
        } else {
            let y = self.y + RULE_GAP;
            let rule = Shape::Line {
                a: Vec2::new(self.x, y),
                b: Vec2::new(self.x + RULE_LENGTH, y),
                style: LINE_STYLE,
            };
            self.add(rule, y);
            self.y += 2.0 * RULE_GAP;
        }
    }
}

/// The box whose text frame holds `text` at [`BODY_SIZE_PX`].
fn box_for(text: &str) -> Vec2 {
    let bounds = text_layout::bounds(Vec2::ZERO, text, BODY_SIZE_PX);
    Vec2::new(
        (bounds.width() / SHAPE_TEXT_FILL).ceil(),
        (bounds.height() / SHAPE_TEXT_FILL).ceil(),
    )
}

/// Adds `markup` to a list item, behind its marker or else behind `rest`.
fn item_line(lines: &mut Vec<String>, head: &mut Option<String>, rest: &str, markup: &str) {
    let prefix = head.take().unwrap_or_else(|| rest.to_owned());
    let markup = markup.replace('\n', &format!("\n{rest}"));
    lines.push(prefix + &markup);
}

/// Puts a marker that no text has taken on its own line.
fn marker_line(lines: &mut Vec<String>, head: &mut Option<String>) {
    if let Some(marker) = head.take() {
        lines.push(marker.trim_end().to_owned());
    }
}

/// A code block as text-block markup.
fn fenced(fence: &str, info: &str, text: &str) -> String {
    if text.is_empty() {
        format!("{fence}{info}\n{fence}")
    } else {
        format!("{fence}{info}\n{text}\n{fence}")
    }
}

/// Columns of leading whitespace (tab stops of 4) and the rest of the line.
fn indent(line: &str) -> (usize, &str) {
    let rest = line.trim_start_matches([' ', '\t']);
    let columns = line[..line.len() - rest.len()]
        .chars()
        .fold(0, |column, c| {
            if c == '\t' {
                column + 4 - column % 4
            } else {
                column + 1
            }
        });
    (columns, rest)
}

/// `line` without up to `columns` columns of leading whitespace.
fn strip_columns(line: &str, columns: usize) -> &str {
    let mut column = 0;
    for (at, c) in line.char_indices() {
        let next = match c {
            ' ' => column + 1,
            '\t' => column + 4 - column % 4,
            _ => return &line[at..],
        };
        if column >= columns {
            return &line[at..];
        }
        column = next;
    }
    ""
}

/// The blocks of `lines`, which lie inside `depth` containers.
fn parse_lines(lines: &[&str], depth: usize) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut i = 0;
    while let Some(&line) = lines.get(i) {
        let (columns, rest) = indent(line);
        if rest.is_empty() {
            flush_paragraph(&mut blocks, &mut paragraph);
            i += 1;
        } else if columns >= 4 {
            if paragraph.is_empty() {
                let (block, used) = indented_code(&lines[i..]);
                blocks.push(block);
                i += used;
            } else {
                paragraph.push(rest);
                i += 1;
            }
        } else if !paragraph.is_empty()
            && let Some(level) = setext_level(rest)
        {
            let text = paragraph.join("\n").trim().to_owned();
            paragraph.clear();
            blocks.push(Block::Heading { level, text });
            i += 1;
        } else if let Some((block, used)) =
            block_at(&lines[i..], columns, rest, !paragraph.is_empty(), depth)
        {
            flush_paragraph(&mut blocks, &mut paragraph);
            blocks.extend(block);
            i += used;
        } else {
            paragraph.push(rest);
            i += 1;
        }
    }
    flush_paragraph(&mut blocks, &mut paragraph);
    blocks
}

fn flush_paragraph(blocks: &mut Vec<Block>, paragraph: &mut Vec<&str>) {
    if !paragraph.is_empty() {
        blocks.push(Block::Paragraph(paragraph.join("\n")));
        paragraph.clear();
    }
}

/// The block other than a paragraph that starts at `lines[0]` (whose indent is
/// `columns` < 4), with the number of lines it takes; `None` if the line
/// starts or continues a paragraph. An HTML comment gives no block.
fn block_at(
    lines: &[&str],
    columns: usize,
    rest: &str,
    in_paragraph: bool,
    depth: usize,
) -> Option<(Option<Block>, usize)> {
    if rest.starts_with("<!--") {
        return html_comment(lines).map(|used| (None, used));
    }
    if let Some((run, info)) = opening_fence(rest) {
        let (block, used) = fenced_code(lines, columns, run, info);
        return Some((Some(block), used));
    }
    if rest.trim_end() == "$$" {
        return Some(math_block(lines));
    }
    if is_thematic_break(rest) {
        return Some((Some(Block::ThematicBreak), 1));
    }
    if let Some((level, title)) = parse_atx_heading(rest.trim_end()) {
        let text = title.to_owned();
        return Some((Some(Block::Heading { level, text }), 1));
    }
    if depth < MAX_DEPTH {
        if rest.starts_with('>') {
            let (block, used) = quote(lines, depth);
            return Some((Some(block), used));
        }
        if let Some(marker) = list_marker(rest)
            && (!in_paragraph || marker.interrupts_paragraph())
        {
            let (block, used) = list(lines, &marker, depth);
            return Some((Some(block), used));
        }
    }
    if let Some((block, used)) = table(lines) {
        return Some((Some(block), used));
    }
    if !in_paragraph && let Some(block) = link_definition(rest) {
        return Some((Some(block), 1));
    }
    None
}

/// Whether a line indented by `columns` ends a paragraph or table.
fn interrupts(columns: usize, rest: &str) -> bool {
    columns < 4
        && (rest.starts_with("<!--")
            || rest.starts_with('>')
            || rest.trim_end() == "$$"
            || opening_fence(rest).is_some()
            || is_thematic_break(rest)
            || parse_atx_heading(rest.trim_end()).is_some()
            || list_marker(rest).is_some_and(|marker| marker.interrupts_paragraph()))
}

/// Whether `line` lazily continues the paragraph that `previous` belongs to
/// inside a quote or list item.
fn is_lazy(previous: Option<&&str>, line: &str) -> bool {
    let (columns, rest) = indent(line);
    previous.is_some_and(|previous| !indent(previous).1.is_empty())
        && !rest.is_empty()
        && !interrupts(columns, rest)
        && list_marker(rest).is_none()
}

/// The number of lines of the comment opening `lines`; `None` if text follows
/// it on its first line (the comment is then removed with the inlines).
fn html_comment(lines: &[&str]) -> Option<usize> {
    for (at, line) in lines.iter().enumerate() {
        let search = if at == 0 {
            indent(line).1.strip_prefix("<!--").unwrap_or(line)
        } else {
            line
        };
        if let Some((_, after)) = search.split_once("-->") {
            return (at > 0 || after.trim().is_empty()).then_some(at + 1);
        }
    }
    Some(lines.len())
}

/// The fence run and info string of a code block opening.
fn opening_fence(rest: &str) -> Option<(&str, &str)> {
    let first = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = rest.len() - rest.trim_start_matches(first).len();
    let (run, info) = rest.split_at(length);
    (length >= 3 && !(first == '`' && info.contains('`'))).then(|| (run, info.trim()))
}

fn is_closing_fence(line: &str, run: &str) -> bool {
    let (columns, rest) = indent(line);
    let rest = rest.trim_end();
    columns < 4
        && rest.len() >= run.len()
        && rest.bytes().all(|b| run.as_bytes().first() == Some(&b))
}

fn fenced_code(lines: &[&str], columns: usize, run: &str, info: &str) -> (Block, usize) {
    let mut content = Vec::new();
    let mut used = 1;
    for &line in &lines[1..] {
        used += 1;
        if is_closing_fence(line, run) {
            break;
        }
        content.push(strip_columns(line, columns));
    }
    let block = Block::Code {
        fence: run.to_owned(),
        info: info.to_owned(),
        text: content.join("\n"),
    };
    (block, used)
}

fn indented_code(lines: &[&str]) -> (Block, usize) {
    let mut content = Vec::new();
    let mut used = 0;
    for (at, &line) in lines.iter().enumerate() {
        let (columns, rest) = indent(line);
        if !rest.is_empty() {
            if columns < 4 {
                break;
            }
            used = at + 1;
        }
        content.push(strip_columns(line, 4));
    }
    content.truncate(used);
    let block = Block::Code {
        fence: "```".to_owned(),
        info: String::new(),
        text: content.join("\n"),
    };
    (block, used)
}

fn math_block(lines: &[&str]) -> (Option<Block>, usize) {
    let mut content = Vec::new();
    let mut used = 1;
    for line in &lines[1..] {
        used += 1;
        match line.trim() {
            "$$" => break,
            "" => {}
            trimmed => content.push(trimmed),
        }
    }
    let block = (!content.is_empty()).then(|| Block::Math(content.join(" ")));
    (block, used)
}

/// The level of a setext underline.
fn setext_level(rest: &str) -> Option<u8> {
    let underline = rest.trim_end();
    if underline.bytes().all(|b| b == b'=') {
        Some(1)
    } else if underline.bytes().all(|b| b == b'-') {
        Some(2)
    } else {
        None
    }
}

fn quote(lines: &[&str], depth: usize) -> (Block, usize) {
    let mut inner: Vec<&str> = Vec::new();
    for &line in lines {
        let (columns, rest) = indent(line);
        if columns < 4
            && let Some(after) = rest.strip_prefix('>')
        {
            inner.push(after.strip_prefix(' ').unwrap_or(after));
        } else if is_lazy(inner.last(), line) {
            inner.push(rest);
        } else {
            break;
        }
    }
    (Block::Quote(parse_lines(&inner, depth + 1)), inner.len())
}

/// A bullet (`-`, `+`, `*`) or ordered (`3.`, `3)`) list marker.
struct Marker<'a> {
    number: Option<u64>,
    delimiter: char,
    width: usize,
    content: &'a str,
}

impl Marker<'_> {
    fn interrupts_paragraph(&self) -> bool {
        !self.content.trim().is_empty() && self.number.is_none_or(|n| n == 1)
    }
}

fn list_marker(rest: &str) -> Option<Marker<'_>> {
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let mut chars = rest[digits..].chars();
    let delimiter = chars.next()?;
    let number = match (digits, delimiter) {
        (0, '-' | '+' | '*') => None,
        (1..=9, '.' | ')') => Some(rest[..digits].parse().ok()?),
        _ => return None,
    };
    let content = chars.as_str();
    (content.is_empty() || content.starts_with([' ', '\t'])).then_some(Marker {
        number,
        delimiter,
        width: digits + 1,
        content,
    })
}

/// The list starting at `lines[0]`, whose marker is `first`.
fn list(lines: &[&str], first: &Marker<'_>, depth: usize) -> (Block, usize) {
    let mut items = Vec::new();
    let mut at = 0;
    let mut used = 0;
    while let Some(&line) = lines.get(at) {
        let (columns, rest) = indent(line);
        if rest.is_empty() {
            at += 1;
            continue;
        }
        if columns >= 4 || is_thematic_break(rest) {
            break;
        }
        let Some(marker) = list_marker(rest).filter(|m| m.delimiter == first.delimiter) else {
            break;
        };
        let (item, taken) = list_item(&lines[at..], columns, &marker, depth);
        items.push(item);
        at += taken;
        used = at;
    }
    let block = Block::List {
        start: first.number,
        items,
    };
    (block, used)
}

/// The item starting at `lines[0]`, indented by `columns`.
fn list_item(
    lines: &[&str],
    columns: usize,
    marker: &Marker<'_>,
    depth: usize,
) -> (ListItem, usize) {
    let (spaces, text) = indent(marker.content);
    // Past 4 spaces the item starts with indented code.
    let (spaces, text) = if text.is_empty() || spaces > 4 {
        (1, strip_columns(marker.content, 1))
    } else {
        (spaces, text)
    };
    let content_indent = columns + marker.width + spaces;
    let (task, text) = task_box(text);
    let mut inner = vec![text];
    let mut taken = 1;
    for &line in &lines[1..] {
        let (columns, rest) = indent(line);
        if rest.is_empty() {
            inner.push("");
            continue;
        }
        if columns >= content_indent {
            inner.push(strip_columns(line, content_indent));
        } else if is_lazy(inner.last(), line) {
            inner.push(rest);
        } else {
            break;
        }
        taken = inner.len();
    }
    inner.truncate(taken);
    let blocks = parse_lines(&inner, depth + 1);
    (ListItem { task, blocks }, taken)
}

/// Splits a GFM task box off the start of an item.
fn task_box(text: &str) -> (Option<bool>, &str) {
    for (mark, checked) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
        if let Some(after) = text.strip_prefix(mark)
            && (after.is_empty() || after.starts_with([' ', '\t']))
        {
            return (Some(checked), after.trim_start());
        }
    }
    (None, text)
}

/// The table whose header is `lines[0]` and separator row `lines[1]`.
fn table(lines: &[&str]) -> Option<(Block, usize)> {
    let header = lines.first()?;
    let separator = lines.get(1)?;
    if !header.contains('|') || !is_table_separator(separator) {
        return None;
    }
    let head = split_cells(header);
    let width = head.len();
    if width != split_cells(separator).len() {
        return None;
    }
    let mut rows = vec![head];
    for &line in &lines[2..] {
        let (columns, rest) = indent(line);
        if rest.is_empty() || interrupts(columns, rest) {
            break;
        }
        // Short rows are not padded: that would be quadratic in the input.
        let mut cells = split_cells(line);
        cells.truncate(width);
        rows.push(cells);
    }
    let used = rows.len() + 1;
    Some((Block::Table { rows }, used))
}

/// The trimmed cells of a table row, `\|` standing for `|`.
fn split_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let mut chars = line.strip_prefix('|').unwrap_or(line).chars();
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut closed = false;
    while let Some(c) = chars.next() {
        closed = c == '|';
        match c {
            '|' => {
                cells.push(cell.trim().to_owned());
                cell.clear();
            }
            '\\' => match chars.next() {
                Some('|') => cell.push('|'),
                next => {
                    cell.push('\\');
                    cell.extend(next);
                }
            },
            _ => cell.push(c),
        }
    }
    if !closed {
        cells.push(cell.trim().to_owned());
    }
    cells
}

/// `[label]: url "title"` on one line.
fn link_definition(rest: &str) -> Option<Block> {
    let (label, after) = rest.strip_prefix('[')?.split_once("]:")?;
    if label.trim().is_empty() || label.contains(['[', ']']) {
        return None;
    }
    let after = after.trim();
    let (url, title) = after.split_once([' ', '\t']).unwrap_or((after, ""));
    let title = title.trim();
    let is_title = title.is_empty()
        || [('"', '"'), ('\'', '\''), ('(', ')')]
            .into_iter()
            .any(|(open, close)| {
                title.len() >= 2 && title.starts_with(open) && title.ends_with(close)
            });
    let url = url
        .strip_prefix('<')
        .and_then(|url| url.strip_suffix('>'))
        .unwrap_or(url);
    (!url.is_empty() && is_title).then(|| Block::LinkDefinition {
        label: label.to_owned(),
        url: url.to_owned(),
    })
}

fn is_thematic_break(trimmed: &str) -> bool {
    let mut kind: Option<char> = None;
    let mut count = 0usize;
    for ch in trimmed.chars() {
        if ch == ' ' || ch == '\t' {
            continue;
        }
        if matches!(ch, '-' | '*' | '_') && kind.is_none_or(|k| k == ch) {
            kind = Some(ch);
            count += 1;
        } else {
            return false;
        }
    }
    count >= 3
}

fn is_table_separator(line: &str) -> bool {
    let (columns, rest) = indent(line);
    columns < 4
        && rest.contains('|')
        && split_cells(rest).iter().all(|cell| {
            let cell = cell.strip_prefix(':').unwrap_or(cell);
            let cell = cell.strip_suffix(':').unwrap_or(cell);
            !cell.is_empty() && cell.bytes().all(|b| b == b'-')
        })
}

fn parse_atx_heading(trimmed: &str) -> Option<(u8, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    let level = u8::try_from(hashes)
        .ok()
        .filter(|level| (1..=6).contains(level))?;
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let mut content = rest.trim();
    let stripped_end = content.trim_end_matches('#');
    if stripped_end.len() < content.len()
        && (stripped_end.is_empty() || stripped_end.ends_with([' ', '\t']))
    {
        content = stripped_end.trim_end();
    }
    Some((level, content))
}

/// Appends the text-block markup of `source` to `inline`. Each helper takes
/// the source from its first character on and returns the bytes it consumed.
fn push_inline(inline: &mut Inline<'_>, source: &str, depth: usize) {
    let mut i = 0;
    while let Some(c) = source[i..].chars().next() {
        let tail = &source[i..];
        let out = &mut inline.out;
        i += match c {
            ' ' | '\t' | '\n' => push_space(out, tail),
            '\\' => push_escape(out, tail),
            '`' => push_code_span(out, tail),
            '$' => push_math(out, tail),
            '&' => push_entity(out, tail),
            '<' => push_angle(out, tail),
            '[' | '!' => push_link(inline, tail, depth),
            _ => {
                out.push(c);
                c.len_utf8()
            }
        };
    }
}

/// Whitespace: a line end is a space, or a new line after two spaces.
fn push_space(out: &mut String, tail: &str) -> usize {
    let after = tail.trim_start_matches([' ', '\t']);
    let run = &tail[..tail.len() - after.len()];
    if let Some(next) = after.strip_prefix('\n') {
        out.push(if run.ends_with("  ") { '\n' } else { ' ' });
        tail.len() - next.trim_start_matches([' ', '\t']).len()
    } else {
        out.push_str(run);
        run.len()
    }
}

/// Pushes a character that must show as itself in a text block.
fn push_literal(out: &mut String, c: char) {
    if matches!(c, '*' | '_' | '`' | '~' | '$') {
        out.push('\\');
    }
    out.push(c);
}

fn push_escape(out: &mut String, tail: &str) -> usize {
    match tail[1..].chars().next() {
        Some('\n') => {
            out.push('\n');
            tail.len() - tail[2..].trim_start_matches([' ', '\t']).len()
        }
        Some(c) if c.is_ascii_punctuation() => {
            push_literal(out, c);
            2
        }
        _ => {
            out.push('\\');
            1
        }
    }
}

/// Copies `text` with its line ends as spaces.
fn push_flat(out: &mut String, text: &str) {
    out.extend(text.chars().map(|c| if c == '\n' { ' ' } else { c }));
}

fn push_code_span(out: &mut String, tail: &str) -> usize {
    let ticks = tail.len() - tail.trim_start_matches('`').len();
    let mut at = ticks;
    while let Some(found) = tail[at..].find('`') {
        let start = at + found;
        let run = tail.len() - start - tail[start..].trim_start_matches('`').len();
        if run == ticks {
            push_flat(out, &tail[..start + run]);
            return start + run;
        }
        at = start + run;
    }
    out.push_str(&tail[..ticks]);
    ticks
}

/// TeX is copied as written; inline `$$…$$` becomes `$…$`.
fn push_math(out: &mut String, tail: &str) -> usize {
    if let Some(body) = tail.strip_prefix("$$") {
        if let Some(end) = find_unescaped(body, "$$") {
            out.push('$');
            push_flat(out, body[..end].trim());
            out.push('$');
            return end + 4;
        }
        out.push_str("$$");
        return 2;
    }
    if let Some(end) = find_unescaped(&tail[1..], "$") {
        push_flat(out, &tail[..end + 2]);
        return end + 2;
    }
    out.push('$');
    1
}

fn push_entity(out: &mut String, tail: &str) -> usize {
    if let Some((c, length)) = entity(tail) {
        push_literal(out, c);
        length
    } else {
        out.push('&');
        1
    }
}

/// The character of the entity opening `tail`, and the entity's length.
fn entity(tail: &str) -> Option<(char, usize)> {
    // The longest one read is `&#1114111;`, with room for leading zeros.
    let end = tail.bytes().take(12).position(|b| b == b';')?;
    let c = match &tail[1..end] {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        // The font subset may lack U+00A0.
        "nbsp" => ' ',
        name => {
            let number = name.strip_prefix('#')?;
            let (digits, radix) = match number.strip_prefix(['x', 'X']) {
                Some(hex) => (hex, 16),
                None => (number, 10),
            };
            if !digits.chars().all(|c| c.is_digit(radix)) {
                return None;
            }
            let code = u32::from_str_radix(digits, radix).ok()?;
            char::from_u32(code).filter(|&c| c != '\0')?
        }
    };
    Some((c, end + 1))
}

/// A link target as a code span, so it stands apart and stays literal.
fn push_url(out: &mut String, url: &str) {
    out.push('`');
    for c in url.chars() {
        match c {
            '`' => out.push_str("%60"),
            '\n' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push('`');
}

/// Whether `<inner>` is an autolink: `scheme:…` or an e-mail address.
fn is_autolink(inner: &str) -> bool {
    if inner.contains(|c: char| c.is_whitespace() || c.is_control() || c == '<') {
        return false;
    }
    let is_uri = inner.split_once(':').is_some_and(|(scheme, _)| {
        (2..=32).contains(&scheme.len())
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    });
    let is_address = inner.split_once('@').is_some_and(|(user, host)| {
        !user.is_empty()
            && !user.contains(['/', ':', '\\'])
            && !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
    });
    is_uri || is_address
}

/// An autolink, or else HTML.
fn push_angle(out: &mut String, tail: &str) -> usize {
    if let Some(end) = tail.find('>')
        && is_autolink(&tail[1..end])
    {
        push_url(out, &tail[1..end]);
        return end + 1;
    }
    skip_html(out, tail)
}

/// Removes an HTML comment or tag; any other `<` is text.
fn skip_html(out: &mut String, tail: &str) -> usize {
    if let Some(body) = tail.strip_prefix("<!--")
        && let Some(end) = body.find("-->")
    {
        return end + 7;
    }
    if let Some(end) = tail.find('>')
        && is_html_tag(&tail[1..end])
    {
        return end + 1;
    }
    out.push('<');
    1
}

/// A link shows its text and target, an image its alt (and is recorded).
/// A reference without a definition is text.
fn push_link(inline: &mut Inline<'_>, tail: &str, depth: usize) -> usize {
    let open = usize::from(tail.starts_with('!'));
    if depth < MAX_DEPTH
        && tail[open..].starts_with('[')
        && let Some(link) = parse_link(tail, open)
        && let Some(url) = link_url(&link, inline.links)
    {
        if open == 0 {
            let start = inline.out.len();
            push_inline(inline, link.label, depth + 1);
            if !url.is_empty() {
                if inline.out[start..].trim().is_empty() {
                    push_url(&mut inline.out, &url);
                } else {
                    inline.out.push_str(" (");
                    push_url(&mut inline.out, &url);
                    inline.out.push(')');
                }
            }
        } else {
            let alt = render_inline(link.label, inline.links, depth + 1).out;
            inline.out.push_str(&alt);
            inline.alt_chars += visible_chars(&alt);
            let path = url.split(['?', '#']).next().unwrap_or_default();
            let file = path.rsplit('/').next().unwrap_or_default().to_owned();
            inline.images.push(Image { alt, file });
        }
        return link.end;
    }
    inline.out.push_str(&tail[..1]);
    1
}

/// The target of `link`; `None` if it refers to no definition.
fn link_url(link: &Link<'_>, links: &Links) -> Option<String> {
    let label = match link.target {
        Target::Inline(inner) => return Some(destination(inner)),
        Target::Reference(label) if !label.is_empty() => label,
        Target::Reference(_) | Target::Shortcut => link.label,
    };
    // `CommonMark`'s limits on labels, which also bound the work here.
    if links.is_empty() || label.len() > MAX_LABEL_BYTES || label.contains('[') {
        return None;
    }
    links.get(&normalize_label(label)).cloned()
}

/// The URL inside the parentheses of a link, without its title.
fn destination(inner: &str) -> String {
    let inner = inner.trim();
    let url = inner
        .strip_prefix('<')
        .and_then(|rest| rest.split_once('>'))
        .map_or_else(
            || inner.split_whitespace().next().unwrap_or_default(),
            |(url, _)| url,
        );
    unescape(url)
}

/// `text` with its backslash escapes and entities resolved.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        let tail = &text[i..];
        let next = tail[c.len_utf8()..].chars().next();
        let (shown, used) = match (c, next) {
            ('\\', Some(next)) if next.is_ascii_punctuation() => (next, 2),
            ('&', _) => entity(tail).unwrap_or(('&', 1)),
            _ => (c, c.len_utf8()),
        };
        out.push(shown);
        i += used;
    }
    out
}

fn find_unescaped(haystack: &str, needle: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(needle) {
        let abs = offset + pos;
        let backslashes = haystack[..abs]
            .bytes()
            .rev()
            .take_while(|&b| b == b'\\')
            .count();
        if backslashes.is_multiple_of(2) {
            return Some(abs);
        }
        offset = abs + needle.len();
    }
    None
}

/// What follows the `[label]` of a link.
enum Target<'a> {
    /// `(…)`: the source between the parentheses.
    Inline(&'a str),
    /// `[…]`: the label of a definition, empty for `[]`.
    Reference(&'a str),
    /// Nothing: the label names the definition.
    Shortcut,
}

struct Link<'a> {
    label: &'a str,
    target: Target<'a>,
    /// Bytes of the whole link.
    end: usize,
}

fn parse_link(input: &str, open_bracket: usize) -> Option<Link<'_>> {
    let bytes = input.as_bytes();
    let mut i = open_bracket + 1;
    let mut depth = 1usize;
    while i < bytes.len() && depth > 0 {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        match bytes[i] {
            b'[' => depth += 1,
            b']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    if depth != 0 {
        return None;
    }
    let close_bracket = i - 1;
    let label = &input[open_bracket + 1..close_bracket];
    let after = input.get(i..)?;
    if after.starts_with('(') {
        let mut j = i + 1;
        let mut parens = 1usize;
        while j < bytes.len() && parens > 0 {
            if bytes[j] == b'\\' {
                j += 2;
                continue;
            }
            match bytes[j] {
                b'(' => parens += 1,
                b')' => parens -= 1,
                _ => {}
            }
            j += 1;
        }
        if parens == 0 {
            let target = Target::Inline(&input[i + 1..j - 1]);
            return Some(Link {
                label,
                target,
                end: j,
            });
        }
    } else if let Some(rest) = after.strip_prefix('[')
        && let Some(close) = rest.find(']')
    {
        return Some(Link {
            label,
            target: Target::Reference(&rest[..close]),
            end: i + 1 + close + 1,
        });
    }
    Some(Link {
        label,
        target: Target::Shortcut,
        end: i,
    })
}

/// Whether `<inner>` is a tag; `<https://…>` is not.
fn is_html_tag(inner: &str) -> bool {
    if inner.starts_with('!') {
        return true;
    }
    let name = inner.strip_prefix('/').unwrap_or(inner);
    let after = name.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '-');
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && (after.is_empty() || after.starts_with(|c: char| c.is_whitespace() || c == '/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::geom::{Aabb, approx_eq};
    use crate::core::shape::SHAPE_TEXT_FILL;
    use crate::core::text_layout::{ADVANCE, LINE_HEIGHT};
    use proptest::prelude::*;

    #[test]
    fn headings_map_to_distinct_sizes_and_keep_tex() {
        let md =
            "# Title\n\n## Subtitle\n\nSome **bold** and *italic* with $x_i^2 + \\frac{a}{b}$.\n";
        let doc = markdown_to_doc(md);
        let Ok(parsed) = DocFile::parse(&doc.to_text()) else {
            panic!("generated doc must parse");
        };
        let shapes: Vec<_> = parsed.0.document().shapes().map(|(_, s)| s).collect();

        assert_eq!(shapes.len(), 3);
        let Shape::Text {
            text: t0, size: s0, ..
        } = shapes[0]
        else {
            panic!("expected text shape");
        };
        let Shape::Text {
            text: t1, size: s1, ..
        } = shapes[1]
        else {
            panic!("expected text shape");
        };
        let Shape::Text {
            text: t2, size: s2, ..
        } = shapes[2]
        else {
            panic!("expected text shape");
        };

        assert_eq!(t0, "Title");
        assert_eq!(t1, "Subtitle");
        assert_eq!(
            t2,
            "Some **bold** and *italic* with $x_i^2 + \\frac{a}{b}$."
        );
        assert!(s0 > s1);
        assert!(s1 > s2);
    }

    /// Every shape on `page` of `doc`, after a round trip through the file
    /// format.
    fn page_shapes(doc: &DocFile, page: usize) -> Vec<Shape> {
        let Ok(mut parsed) = DocFile::parse(&doc.to_text()) else {
            panic!("generated doc must parse");
        };
        if page != 0 {
            assert!(parsed.0.apply(Command::GoToPage(page)));
        }
        parsed
            .0
            .document()
            .shapes()
            .map(|(_, s)| s.clone())
            .collect()
    }

    /// `(text, size)` of every text block on `page` of `doc`.
    fn texts(doc: &DocFile, page: usize) -> Vec<(String, f32)> {
        page_shapes(doc, page)
            .into_iter()
            .filter_map(|s| match s {
                Shape::Text { text, size, .. } => Some((text, size)),
                _ => None,
            })
            .collect()
    }

    /// The text of every text block on page 0 of `markdown_to_doc(md)`.
    fn texts_of(md: &str) -> Vec<String> {
        texts(&markdown_to_doc(md), 0)
            .into_iter()
            .map(|(t, _)| t)
            .collect()
    }

    fn body(text: &str) -> (String, f32) {
        (text.to_owned(), BODY_SIZE_PX)
    }

    fn para(text: &str) -> Block {
        Block::Paragraph(text.to_owned())
    }

    #[test]
    fn setext_headings() {
        let md = "Title\n=====\n\nSub\n---\n\nTwo\nlines\n===\n\nbody\n";
        let doc = markdown_to_doc(md);
        assert_eq!(
            texts(&doc, 0),
            [
                ("Title".to_owned(), heading_size(1)),
                ("Sub".to_owned(), heading_size(2)),
                ("Two lines".to_owned(), heading_size(1)),
                body("body"),
            ]
        );
        assert_eq!(page_shapes(&doc, 1), Vec::<Shape>::new());
    }

    #[test]
    fn line_breaks_escapes_and_entities() {
        let cases: [(&str, &str); 9] = [
            ("a  \nb", "a\nb"),
            ("a\\\nb", "a\nb"),
            ("a\n   b", "a b"),
            ("a   ", "a"),
            ("a\\", "a\\"),
            (r"\# h \[x\] \q \\", r"# h [x] \q \"),
            (r"\*a\* \_ \` \~ \$", r"\*a\* \_ \` \~ \$"),
            (
                "&amp; &lt;b&gt; &quot;q&quot; &apos;s&apos; x&nbsp;y &#35; &#x41; &#42; &copy; &#0; & z",
                r#"& <b> "q" 's' x y # A \* &copy; &#0; & z"#,
            ),
            (r"`&amp; \*` <b>x</b> $\{a\}$", r"`&amp; \*` x $\{a\}$"),
        ];
        for (source, expected) in cases {
            assert_eq!(inline_markup(source), expected, "inline_markup({source:?})");
            assert_eq!(
                texts(&markdown_to_doc(source), 0),
                [body(expected)],
                "markdown_to_doc({source:?})"
            );
        }
    }

    #[test]
    fn emphasis_is_kept_as_markup() {
        let line = "Some **bold**, *it*, _it_, __b__, `c*d`, ~~s~~, ***bi***, 2 * 3, a*b.";
        assert_eq!(inline_markup(line), line);
        assert_eq!(texts(&markdown_to_doc(line), 0), [body(line)]);

        assert_eq!(
            texts(&markdown_to_doc("# A **b** title"), 0),
            [("A **b** title".to_owned(), heading_size(1))]
        );

        assert_eq!(inline_markup("**a\nb**"), "**a b**");
        assert_eq!(texts(&markdown_to_doc("**a\nb**"), 0), [body("**a b**")]);
    }

    #[test]
    fn code_blocks_keep_their_text() {
        let cases: [(&str, &str); 6] = [
            (
                "```cpp\nint *p = $x;\n  a\\*b &amp;\n```",
                "```cpp\nint *p = $x;\n  a\\*b &amp;\n```",
            ),
            ("~~~  py  \nx\n~~~~", "~~~py\nx\n~~~"),
            ("````\n```\n````", "````\n```\n````"),
            ("```\nx", "```\nx\n```"),
            ("  ```\n  a\n   b\n  ```", "```\na\n b\n```"),
            ("```\n$$\n```", "```\n$$\n```"),
        ];
        for (source, expected) in cases {
            assert_eq!(
                texts(&markdown_to_doc(source), 0),
                [body(expected)],
                "markdown_to_doc({source:?})"
            );
        }

        let doc = markdown_to_doc("para\n\n    let *a = $1;\n\n      b\n");
        assert_eq!(
            texts(&doc, 0),
            [body("para"), body("```\nlet *a = $1;\n\n  b\n```")]
        );

        assert_eq!(texts_of("p\n    q"), ["p q"]);
    }

    #[test]
    fn thematic_breaks_split_pages_then_draw_lines() {
        let md = "# P0\n\n$$\n\\sum_{i=1}^n i\n$$\n\n***\n\n# P1\n\n___\n\n# P2\n\n---\n\n\
                  # P3\n\n---\n\n# P4\n\n---\n\n# P5\n\n---\n\nafter\n";
        let doc = markdown_to_doc(md);
        let h1 = |t: &str| (t.to_owned(), heading_size(1));

        let expected_pages = [
            vec![h1("P0"), body("$\\sum_{i=1}^n i$")],
            vec![h1("P1")],
            vec![h1("P2")],
            vec![h1("P3")],
            vec![h1("P4")],
        ];
        for (page, expected) in expected_pages.iter().enumerate() {
            assert_eq!(&texts(&doc, page), expected, "page {page}");
            assert!(
                !page_shapes(&doc, page)
                    .iter()
                    .any(|s| matches!(s, Shape::Line { .. })),
                "page {page} has no line"
            );
        }

        let shapes = page_shapes(&doc, 5);
        assert_eq!(texts(&doc, 5), [h1("P5"), body("after")], "page 5 texts");
        let origin_y = |wanted: &str| {
            shapes
                .iter()
                .find_map(|s| match s {
                    Shape::Text { origin, text, .. } if text == wanted => Some(origin.y),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing text {wanted:?}"))
        };
        let lines: Vec<(Vec2, Vec2)> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Line { a, b, .. } => Some((*a, *b)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 1, "page 5 has one line");
        let (a, b) = lines[0];
        assert!((a.y - b.y).abs() < 1e-3, "line is horizontal");
        assert!((a.x - MARGIN_X).abs() < 1e-3, "line starts at the margin");
        assert!(b.x > a.x, "line goes right");
        assert!(
            origin_y("P5") < a.y && a.y < origin_y("after"),
            "line is between P5 and after"
        );
    }

    #[test]
    fn containers_are_parsed_as_blocks() {
        let md = "> q\n> > n\n\n- a\n- [x] b\n  - c\n\n3. d\n\n\
                  | h | i |\n|---|---|\n| 1 | 2 \\| 3 |\n\n[ref]: https://x.org \"T\"\n";
        let row = |cells: &[&str]| cells.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>();
        let expected = vec![
            Block::Quote(vec![para("q"), Block::Quote(vec![para("n")])]),
            Block::List {
                start: None,
                items: vec![
                    ListItem {
                        task: None,
                        blocks: vec![para("a")],
                    },
                    ListItem {
                        task: Some(true),
                        blocks: vec![
                            para("b"),
                            Block::List {
                                start: None,
                                items: vec![ListItem {
                                    task: None,
                                    blocks: vec![para("c")],
                                }],
                            },
                        ],
                    },
                ],
            },
            Block::List {
                start: Some(3),
                items: vec![ListItem {
                    task: None,
                    blocks: vec![para("d")],
                }],
            },
            Block::Table {
                rows: vec![row(&["h", "i"]), row(&["1", "2 | 3"])],
            },
            Block::LinkDefinition {
                label: "ref".to_owned(),
                url: "https://x.org".to_owned(),
            },
        ];
        assert_eq!(parse_blocks(md), expected);
    }

    #[test]
    fn html_comments_and_tags_are_dropped() {
        let md = "<!-- hidden -->\n\nA <b>bold</b> <span class=\"x\">tag</span>.\n";
        assert_eq!(texts_of(md), ["A bold tag."]);
    }

    /// Indent of one container level (ADR-T225-1).
    const INDENT: f32 = 2.0 * ADVANCE * BODY_SIZE_PX;
    const EPS: f32 = 1e-3;

    /// `(origin, text)` of every text block, top to bottom.
    fn placed(shapes: &[Shape]) -> Vec<(Vec2, String)> {
        let mut found: Vec<(Vec2, String)> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text { origin, text, .. } => Some((*origin, text.clone())),
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
        found
    }

    fn origin_of(shapes: &[Shape], wanted: &str) -> Vec2 {
        placed(shapes)
            .into_iter()
            .find(|(_, text)| text == wanted)
            .map_or_else(|| panic!("missing text {wanted:?}"), |(origin, _)| origin)
    }

    /// Every line as `(top-left end, bottom-right end)`, left to right.
    fn lines(shapes: &[Shape]) -> Vec<(Vec2, Vec2)> {
        let mut found: Vec<(Vec2, Vec2)> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Line { a, b, .. } => {
                    let span = Aabb::from_corners(*a, *b);
                    Some((span.min, span.max))
                }
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        found
    }

    #[test]
    #[expect(
        clippy::many_single_char_names,
        reason = "each binding is named after the text it finds"
    )]
    fn nested_blockquotes() {
        let shapes = page_shapes(&markdown_to_doc("> a\n> > b\n\nc"), 0);
        let a = origin_of(&shapes, "a");
        let b = origin_of(&shapes, "b");
        let c = origin_of(&shapes, "c");
        assert!(approx_eq(a.x, MARGIN_X + INDENT, EPS), "{a:?}");
        assert!(approx_eq(b.x, MARGIN_X + 2.0 * INDENT, EPS), "{b:?}");
        assert!(approx_eq(c.x, MARGIN_X, EPS), "{c:?}");

        let quote_lines = lines(&shapes);
        assert_eq!(quote_lines.len(), 2, "{quote_lines:?}");
        let bottom = b.y + LINE_HEIGHT * BODY_SIZE_PX;
        for ((top, end), (x, y)) in quote_lines
            .into_iter()
            .zip([(MARGIN_X, a.y), (MARGIN_X + INDENT, b.y)])
        {
            assert!(top.approx_eq(Vec2::new(x, y), EPS), "{top:?}");
            assert!(end.approx_eq(Vec2::new(x, bottom), EPS), "{end:?}");
        }
        assert!(c.y > bottom);

        let doc = markdown_to_doc("> x\n>\n> ---\n>\n> y");
        assert_eq!(page_shapes(&doc, 1), Vec::<Shape>::new());
        let shapes = page_shapes(&doc, 0);
        let x = origin_of(&shapes, "x");
        let y = origin_of(&shapes, "y");
        let horizontal: Vec<(Vec2, Vec2)> = lines(&shapes)
            .into_iter()
            .filter(|(a, b)| approx_eq(a.y, b.y, EPS))
            .collect();
        assert_eq!(horizontal.len(), 1, "{horizontal:?}");
        let (start, end) = horizontal[0];
        assert!(approx_eq(start.x, MARGIN_X + INDENT, EPS), "{start:?}");
        assert!(end.x > start.x);
        assert!(x.y < start.y && start.y < y.y);

        assert_eq!(page_shapes(&markdown_to_doc(">"), 0), Vec::<Shape>::new());
    }

    #[test]
    fn lists_and_task_lists() {
        let cases: [(&str, &str); 5] = [
            (
                "- a\n  - b\n    - c\n      - d\n- e",
                "• a\n  ◦ b\n    ▪ c\n      ▪ d\n• e",
            ),
            ("3. a\n4. b\n   - c", "3. a\n4. b\n  ◦ c"),
            ("- [ ] a\n- [x] b", "□ a\n■ b"),
            ("1. [x] c", "1. ■ c"),
            ("- a\\\n  b\n\n  c\n- d", "• a\n  b\n  c\n• d"),
        ];
        for (source, expected) in cases {
            let shapes = page_shapes(&markdown_to_doc(source), 0);
            assert_eq!(shapes.len(), 1, "{source:?}: {shapes:?}");
            let origin = origin_of(&shapes, expected);
            assert!(approx_eq(origin.x, MARGIN_X, EPS), "{source:?}");
        }

        let shapes = page_shapes(&markdown_to_doc("- a\n\n  ```\n  k\n  ```\n\n- b"), 0);
        assert_eq!(shapes.len(), 3, "{shapes:?}");
        let found = placed(&shapes);
        let texts: Vec<&str> = found.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(texts, ["• a", "```\nk\n```", "• b"]);
        for ((origin, text), x) in found.iter().zip([MARGIN_X, MARGIN_X + INDENT, MARGIN_X]) {
            assert!(approx_eq(origin.x, x, EPS), "{text:?}: {origin:?}");
        }
    }

    #[test]
    fn links_show_their_target() {
        let cases: [(&str, &str); 15] = [
            (r#"[a](https://x.org/a_b "T")"#, "a (`https://x.org/a_b`)"),
            ("[a](<u v>)", "a (`u v`)"),
            ("[a]()", "a"),
            ("[](u)", "`u`"),
            ("<https://x.org>", "`https://x.org`"),
            ("<me@x.org>", "`me@x.org`"),
            ("[t][R]\n\n[r]: /p", "t (`/p`)"),
            ("[r]: /p\n\n[r][]", "r (`/p`)"),
            ("[r]\n\n> [r]: /p", "r (`/p`)"),
            ("[r]\n\n[r]: /p\n\n[r]: /q", "r (`/p`)"),
            ("[t][A   B]\n\n[a b]: /p", "t (`/p`)"),
            ("[a][no]", "[a][no]"),
            ("[a](u`v)", "a (`u%60v`)"),
            ("- [a](u)", "• a (`u`)"),
            ("- [r]\n\n[r]: /p", "• r (`/p`)"),
        ];
        for (source, expected) in cases {
            let shapes = page_shapes(&markdown_to_doc(source), 0);
            assert_eq!(shapes.len(), 1, "{source:?}: {shapes:?}");
            assert_eq!(texts_of(source), [expected], "{source:?}");
        }

        assert_eq!(
            texts(&markdown_to_doc("# [r]\n\n[r]: /p"), 0),
            [("r (`/p`)".to_owned(), heading_size(1))]
        );

        let shapes = page_shapes(&markdown_to_doc("| [a](u) |\n|---|\n"), 0);
        let [Shape::Grid { texts: cells, .. }] = shapes.as_slice() else {
            panic!("expected one grid: {shapes:?}");
        };
        let cells: Vec<&str> = cells.iter().map(|c| c.content.text.as_str()).collect();
        assert_eq!(cells, ["a (`u`)"]);
    }

    /// `true` if `SHAPE_TEXT_FILL` of a `width` × `height` box holds `text`.
    fn fits(text: &str, width: f32, height: f32) -> bool {
        let bounds = text_layout::bounds(Vec2::ZERO, text, BODY_SIZE_PX);
        bounds.width() <= SHAPE_TEXT_FILL * width + EPS
            && bounds.height() <= SHAPE_TEXT_FILL * height + EPS
    }

    /// The only rectangle among `shapes`, as `(min, max, text)`.
    fn only_rect(shapes: &[Shape]) -> (Vec2, Vec2, String) {
        let found: Vec<(Vec2, Vec2, String)> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Rect {
                    a,
                    b,
                    style,
                    fill,
                    label,
                    text: Some(text),
                } => {
                    assert_eq!(style.color, ColorId::INK);
                    assert!(approx_eq(style.width, 2.0, EPS));
                    assert_eq!((*fill, *label), (None, None));
                    assert!(approx_eq(text.size, BODY_SIZE_PX, EPS));
                    let span = Aabb::from_corners(*a, *b);
                    Some((span.min, span.max, text.text.clone()))
                }
                _ => None,
            })
            .collect();
        let [rect] = found.as_slice() else {
            panic!("expected one rectangle: {shapes:?}");
        };
        rect.clone()
    }

    #[test]
    fn images_become_rectangles() {
        let shapes = page_shapes(&markdown_to_doc("![A cat](img/cat.png?v=2)"), 0);
        assert_eq!(shapes.len(), 1, "{shapes:?}");
        let (min, max, text) = only_rect(&shapes);
        assert_eq!(text, "A cat\ncat.png");
        assert!(min.approx_eq(Vec2::new(MARGIN_X, MARGIN_Y), EPS), "{min:?}");
        assert!(fits(&text, max.x - min.x, max.y - min.y), "{max:?}");

        let shapes = page_shapes(&markdown_to_doc("see ![d](d.png) here"), 0);
        assert_eq!(shapes.len(), 2, "{shapes:?}");
        let origin = origin_of(&shapes, "see d here");
        let (min, _, text) = only_rect(&shapes);
        assert_eq!(text, "d\nd.png");
        assert!(min.y >= origin.y + LINE_HEIGHT * BODY_SIZE_PX, "{min:?}");

        for (source, expected) in [("![](p/x.png)", "x.png"), ("![](a/y.svg#top)", "y.svg")] {
            let shapes = page_shapes(&markdown_to_doc(source), 0);
            assert_eq!(shapes.len(), 1, "{source:?}: {shapes:?}");
            assert_eq!(only_rect(&shapes).2, expected, "{source:?}");
        }
        assert_eq!(
            page_shapes(&markdown_to_doc("![]()"), 0),
            Vec::<Shape>::new()
        );

        let shapes = page_shapes(&markdown_to_doc("- ![d](d.png)"), 0);
        let (min, _, _) = only_rect(&shapes);
        assert!(approx_eq(min.x, MARGIN_X + INDENT, EPS), "{min:?}");

        let shapes = page_shapes(&markdown_to_doc("| ![d](d.png) |\n|---|\n"), 0);
        let [Shape::Grid { texts: cells, .. }] = shapes.as_slice() else {
            panic!("expected one grid: {shapes:?}");
        };
        let cells: Vec<&str> = cells.iter().map(|c| c.content.text.as_str()).collect();
        assert_eq!(cells, ["d"]);
    }

    /// A table of `cols` columns and `rows` rows, header included, with a
    /// different word in every cell.
    fn table_source(cols: usize, rows: usize) -> (String, Vec<String>) {
        let mut source = String::new();
        let mut cells = Vec::new();
        for row in 0..rows {
            for col in 0..cols {
                let cell = format!("r{row}c{col}");
                source.push_str("| ");
                source.push_str(&cell);
                source.push(' ');
                cells.push(cell);
            }
            source.push_str("|\n");
            if row == 0 {
                source.push_str(&"|---".repeat(cols));
                source.push_str("|\n");
            }
        }
        (source, cells)
    }

    #[test]
    fn tables_become_grids() {
        let md = "| h | **i** | j |\n|---|---|---|\n| 1 | a longer cell |\n\nafter\n";
        let shapes = page_shapes(&markdown_to_doc(md), 0);
        assert_eq!(shapes.len(), 2, "{shapes:?}");
        let Some(Shape::Grid {
            a,
            b,
            cols,
            rows,
            style,
            axes,
            fills,
            texts: cells,
        }) = shapes.first()
        else {
            panic!("expected a grid first: {shapes:?}");
        };
        assert_eq!((*cols, *rows, *axes), (3, 2, false));
        assert_eq!(style.color, ColorId::INK);
        assert!(approx_eq(style.width, 2.0, EPS));
        assert!(a.approx_eq(Vec2::new(MARGIN_X, MARGIN_Y), EPS), "{a:?}");
        assert!(b.x > a.x && b.y > a.y, "{b:?}");

        let filled: Vec<(u32, u32, Option<ColorId>)> = fills
            .iter()
            .map(|f| (f.col, f.row, Some(f.color)))
            .collect();
        let blue = ColorId::new(3);
        assert_eq!(filled, [(0, 0, blue), (1, 0, blue), (2, 0, blue)]);

        let found: Vec<(u32, u32, &str)> = cells
            .iter()
            .map(|c| (c.col, c.row, c.content.text.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (0, 0, "h"),
                (1, 0, "**i**"),
                (2, 0, "j"),
                (0, 1, "1"),
                (1, 1, "a longer cell"),
            ]
        );
        for cell in cells {
            assert!(approx_eq(cell.content.size, BODY_SIZE_PX, EPS));
            assert!(
                fits(&cell.content.text, (b.x - a.x) / 3.0, (b.y - a.y) / 2.0),
                "{:?} in {a:?}..{b:?}",
                cell.content.text
            );
        }
        assert!(origin_of(&shapes, "after").y > b.y);

        for (cols, rows) in [(64, 1), (1, 64)] {
            let (source, _) = table_source(cols, rows);
            let shapes = page_shapes(&markdown_to_doc(&source), 0);
            assert!(
                matches!(shapes.as_slice(), [Shape::Grid { .. }]),
                "{cols}x{rows}"
            );
        }
        for (cols, rows) in [(65, 1), (1, 65)] {
            let (source, wanted) = table_source(cols, rows);
            let shapes = page_shapes(&markdown_to_doc(&source), 0);
            assert!(
                !shapes.iter().any(|s| matches!(s, Shape::Grid { .. })),
                "{cols}x{rows}"
            );
            let all: String = placed(&shapes)
                .into_iter()
                .map(|(_, text)| text + "\n")
                .collect();
            let words: Vec<&str> = all.split_whitespace().collect();
            for cell in &wanted {
                assert!(words.contains(&cell.as_str()), "{cols}x{rows}: {cell}");
            }
        }
    }

    /// Puts `first` before the first line of `block` and `rest` before the
    /// others.
    fn prefixed(block: &str, first: &str, rest: &str) -> String {
        let lines: Vec<String> = block
            .split('\n')
            .enumerate()
            .map(|(i, line)| format!("{}{line}", if i == 0 { first } else { rest }))
            .collect();
        lines.join("\n")
    }

    /// One Markdown block, containers nested up to three deep.
    fn any_block() -> impl Strategy<Value = String> {
        let leaf = prop::sample::select(vec![
            "# heading",
            "## Sub **b**",
            "text with `code` and [a](u)",
            "two\\\nlines",
            "inline $\\frac{\\frac{a}{b}}{c}$ here",
            "$$\n\\sum_{i=1}^{n} \\frac{a_i}{b}\n$$",
            "```\ncode\n  more\n```",
            "***",
            "![alt](img/a_long_picture_name.png)",
            "see ![d](d.png) here",
            "| a | b |\n|---|---|\n| $\\frac{1}{2}$ | a longer cell |",
        ])
        .prop_map(str::to_owned);
        leaf.prop_recursive(3, 16, 3, |inner| {
            let blocks = prop::collection::vec(inner, 1..4).prop_map(|b| b.join("\n\n"));
            (
                blocks,
                prop::sample::select(vec![
                    ("> ", "> "),
                    ("- ", "  "),
                    ("1. ", "   "),
                    ("- [x] ", "  "),
                ]),
            )
                .prop_map(|(body, (first, rest))| prefixed(&body, first, rest))
        })
    }

    proptest! {
        #[test]
        fn any_markdown_produces_a_valid_doc_file(md in ".*") {
            let doc = markdown_to_doc(&md);
            let encoded = doc.to_text();
            prop_assert!(DocFile::parse(&encoded).is_ok());
        }

        #[test]
        fn converted_shapes_do_not_overlap(
            blocks in prop::collection::vec(any_block(), 1..6),
        ) {
            let md = blocks.join("\n\n");
            let doc = markdown_to_doc(&md);
            for page in 0..PAGE_BUTTONS {
                let shapes = page_shapes(&doc, page);
                for (i, first) in shapes.iter().enumerate() {
                    for second in &shapes[i + 1..] {
                        prop_assert!(
                            !first.bounds().intersects(&second.bounds()),
                            "page {page} of {md:?}: {first:?} / {second:?}"
                        );
                    }
                }
            }
        }
    }
}
