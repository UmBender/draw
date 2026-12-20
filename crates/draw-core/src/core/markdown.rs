//! Converts Markdown notes into a [`DocFile`] (`.draw` document).
//!
//! Unsupported formatting (bold, italic, strikethrough, inline code,
//! images, link targets, HTML tags, fenced code blocks) is stripped or
//! ignored; headings map to distinct text sizes, `$…$` / `$$…$$` TeX math
//! is preserved for [`text_layout`], and `---`
//! thematic breaks split pages (up to [`PAGE_COUNT`]).

use crate::core::command::Command;
use crate::core::editor::{Editor, PAGE_COUNT};
use crate::core::file::DocFile;
use crate::core::geom::Vec2;
use crate::core::palette::ColorId;
use crate::core::shape::{Shape, Style};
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

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Block {
        text: String,
        size: f32,
        is_heading: bool,
    },
    PageBreak,
}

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

/// Parses Markdown into blocks. Total: never panics; HTML comments are
/// skipped.
#[must_use]
pub fn parse_blocks(source: &str) -> Vec<Block> {
    todo!()
}

/// Turns raw inline source into text-block markup (ADR-T222-1): soft break →
/// `' '`, hard break → `'\n'`, escapes and entities resolved, HTML tags
/// removed, code spans, `$…$` and emphasis markers copied as written. Leading
/// and trailing whitespace of the result is trimmed.
#[must_use]
pub fn inline_markup(source: &str) -> String {
    todo!()
}

/// Converts Markdown `source` into a validated [`DocFile`].
#[must_use]
pub fn markdown_to_doc(source: &str) -> DocFile {
    let items = parse_items(source);
    let mut editor = Editor::new();
    let mut page = 0usize;
    let mut y = MARGIN_Y;
    let mut page_has_content = false;

    for item in items {
        match item {
            Item::PageBreak => {
                if page_has_content && page + 1 < PAGE_COUNT {
                    page += 1;
                    editor.apply(Command::GoToPage(page));
                    y = MARGIN_Y;
                    page_has_content = false;
                }
            }
            Item::Block {
                text,
                size,
                is_heading,
            } => {
                let cleaned = clean_paste(&text);
                if cleaned.trim().is_empty() {
                    continue;
                }
                if is_heading && page_has_content {
                    y += HEADING_TOP_GAP;
                }
                let origin = Vec2::new(MARGIN_X, y);
                let bounds = text_layout::bounds(origin, &cleaned, size);
                let shape = Shape::Text {
                    origin,
                    text: cleaned,
                    size,
                    style: Style {
                        color: ColorId::INK,
                        width: 3.0,
                    },
                };
                editor.insert_shape(shape);
                y += bounds.height().max(size) + BLOCK_GAP;
                page_has_content = true;
            }
        }
    }

    if page != 0 {
        editor.apply(Command::GoToPage(0));
    }
    editor.file()
}

fn flush_para(items: &mut Vec<Item>, paragraph: &mut Vec<String>) {
    if !paragraph.is_empty() {
        items.push(Item::Block {
            text: paragraph.join("\n"),
            size: BODY_SIZE_PX,
            is_heading: false,
        });
        paragraph.clear();
    }
}

fn push_math_block(items: &mut Vec<Item>, lines: &[String]) {
    let joined = lines.join(" ").trim().to_owned();
    if !joined.is_empty() {
        items.push(Item::Block {
            text: format!("${joined}$"),
            size: BODY_SIZE_PX,
            is_heading: false,
        });
    }
}

fn parse_items(source: &str) -> Vec<Item> {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut items = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut math_block: Option<Vec<String>> = None;
    let mut in_html_comment = false;

    for raw_line in normalized.split('\n') {
        let trimmed = raw_line.trim();

        if in_html_comment {
            if trimmed.contains("-->") {
                in_html_comment = false;
            }
            continue;
        }

        if let Some((fence_ch, fence_len)) = fence {
            if is_closing_fence(trimmed, fence_ch, fence_len) {
                fence = None;
            }
            continue;
        }

        if let Some(lines) = &mut math_block {
            if trimmed == "$$" {
                push_math_block(&mut items, lines);
                math_block = None;
            } else if !trimmed.is_empty() {
                lines.push(trimmed.to_owned());
            }
            continue;
        }

        if let Some(opened) = opening_fence(trimmed) {
            flush_para(&mut items, &mut paragraph);
            fence = Some(opened);
            continue;
        }

        if trimmed.starts_with("<!--") {
            flush_para(&mut items, &mut paragraph);
            if !trimmed.contains("-->") {
                in_html_comment = true;
            }
            continue;
        }

        if trimmed == "$$" {
            flush_para(&mut items, &mut paragraph);
            math_block = Some(Vec::new());
            continue;
        }

        if is_thematic_break(trimmed) {
            flush_para(&mut items, &mut paragraph);
            items.push(Item::PageBreak);
            continue;
        }

        if trimmed.is_empty() || is_link_definition(trimmed) || is_table_separator(trimmed) {
            if trimmed.is_empty() {
                flush_para(&mut items, &mut paragraph);
            }
            continue;
        }

        if let Some((level, title)) = parse_atx_heading(trimmed) {
            flush_para(&mut items, &mut paragraph);
            let clean = strip_inline(title).trim().to_owned();
            if !clean.is_empty() {
                items.push(Item::Block {
                    text: clean,
                    size: heading_size(level),
                    is_heading: true,
                });
            }
            continue;
        }

        let line = strip_blockquote_prefix(raw_line);
        let clean = strip_inline(line).trim_end().to_owned();
        if !clean.trim().is_empty() {
            paragraph.push(clean);
        }
    }

    if let Some(lines) = math_block {
        push_math_block(&mut items, &lines);
    }
    flush_para(&mut items, &mut paragraph);
    items
}

fn opening_fence(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = trimmed.chars().take_while(|&c| c == first).count();
    (len >= 3).then_some((first, len))
}

fn is_closing_fence(trimmed: &str, ch: char, min_len: usize) -> bool {
    let len = trimmed.chars().take_while(|&c| c == ch).count();
    len >= min_len && trimmed[len * ch.len_utf8()..].trim().is_empty()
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

fn is_link_definition(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix('[') else {
        return false;
    };
    let Some((_, after)) = rest.split_once("]:") else {
        return false;
    };
    !after.trim().is_empty()
}

fn is_table_separator(trimmed: &str) -> bool {
    trimmed.contains('-')
        && trimmed.contains('|')
        && trimmed
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn parse_atx_heading(trimmed: &str) -> Option<(usize, &str)> {
    let level = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &trimmed[level..];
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

fn strip_blockquote_prefix(line: &str) -> &str {
    let mut s = line.trim_start_matches([' ', '\t']);
    while let Some(rest) = s.strip_prefix('>') {
        s = rest.strip_prefix(' ').unwrap_or(rest);
        s = s.trim_start_matches([' ', '\t']);
    }
    if s.len() < line.len() { s } else { line }
}

/// Strips unsupported inline Markdown (`**bold**`, `*italic*`, `` `code` ``,
/// `~~strike~~`, `![img](url)`, `[text](url)`, `<tag>`) while keeping `$…$`
/// TeX math untouched and converting inline `$$…$$` to `$…$`.
#[must_use]
pub fn strip_inline(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // Escaped character: keep `\$` for TeX literal `$`, unwrap other punctuation.
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if next == b'$' {
                out.push_str("\\$");
                i += 2;
                continue;
            }
            if next.is_ascii_punctuation() {
                out.push(char::from(next));
                i += 2;
                continue;
            }
        }

        // Display/inline TeX math: preserve inner TeX verbatim.
        if bytes[i] == b'$' {
            if bytes.get(i + 1) == Some(&b'$')
                && let Some(end) = find_unescaped(&input[i + 2..], "$$")
            {
                let inner = input[i + 2..i + 2 + end].trim();
                out.push('$');
                out.push_str(inner);
                out.push('$');
                i = i + 2 + end + 2;
                continue;
            }
            if let Some(end) = find_unescaped(&input[i + 1..], "$") {
                out.push_str(&input[i..=i + 1 + end]);
                i = i + 1 + end + 1;
                continue;
            }
        }

        // Inline code span: unwrap backtick delimiters.
        if bytes[i] == b'`' {
            let ticks = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            let delim = &input[i..i + ticks];
            if let Some(end) = input[i + ticks..].find(delim) {
                let code = &input[i + ticks..i + ticks + end];
                out.push_str(code.trim());
                i = i + ticks + end + ticks;
                continue;
            }
        }

        // Image `![alt](url)` or `![alt][ref]`: drop completely.
        if bytes[i] == b'!'
            && bytes.get(i + 1) == Some(&b'[')
            && let Some(next_i) = parse_link_end(input, i + 1).map(|(_, end)| end)
        {
            i = next_i;
            continue;
        }

        // Link `[text](url)` or `[text][ref]`: keep `text` without target.
        if bytes[i] == b'['
            && let Some((label, next_i)) = parse_link_end(input, i)
        {
            out.push_str(&strip_inline(label));
            i = next_i;
            continue;
        }

        // Inline HTML tag `<...>`: drop.
        if bytes[i] == b'<'
            && let Some(end) = input[i + 1..].find('>')
            && is_html_tag(&input[i + 1..i + 1 + end])
        {
            i = i + 1 + end + 1;
            continue;
        }

        // Multi-char emphasis/strikethrough delimiters.
        if matches!(bytes.get(i..i + 2), Some(b"**" | b"__" | b"~~")) {
            i += 2;
            continue;
        }

        // Single `*` or `_` emphasis: keep intraword `_` (like `snake_case`).
        if bytes[i] == b'*' {
            i += 1;
            continue;
        }
        if bytes[i] == b'_' {
            let prev_alnum = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
            let next_alnum = bytes.get(i + 1).is_some_and(u8::is_ascii_alphanumeric);
            if prev_alnum && next_alnum {
                out.push('_');
            }
            i += 1;
            continue;
        }

        let ch = input[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8();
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

fn parse_link_end(input: &str, open_bracket: usize) -> Option<(&str, usize)> {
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
        (parens == 0).then_some((label, j))
    } else if let Some(rest) = after.strip_prefix('[') {
        let close = rest.find(']')?;
        Some((label, i + 1 + close + 1))
    } else {
        None
    }
}

fn is_html_tag(inner: &str) -> bool {
    let s = inner.trim_start_matches('/');
    s.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '!')
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(t2, "Some **bold** and *italic* with $x_i^2 + \\frac{a}{b}$.");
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
        parsed.0.document().shapes().map(|(_, s)| s.clone()).collect()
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
        assert!(page_shapes(&doc, 1).is_empty());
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
        assert_eq!(
            texts(&doc, 5),
            [h1("P5"), body("after")],
            "page 5 texts"
        );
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

    proptest! {
        #[test]
        fn any_markdown_produces_a_valid_doc_file(md in ".*") {
            let doc = markdown_to_doc(&md);
            let encoded = doc.to_text();
            prop_assert!(DocFile::parse(&encoded).is_ok());
        }
    }
}
