---
id: T222
title: Full Markdown in the converter
status: review
wave: 98
branch: task/T222-full-markdown-in-the-converter
depends_on: [T221, T224]
adrs: [ADR-T222-1]
feature: "[[Markdown conversion]]"
tutorial: ""
tags: [task, core, markdown, cli]
---

# T222 Full Markdown in the converter

## Goal

`draw --from-md notes.md` turns everything in plain Markdown into a drawing that looks like it, plus GFM tables, task lists and strikethrough. Today most of it is dropped or flattened to plain paragraphs.

This task does the parser and the text blocks: headings, breaks, escapes, emphasis, code blocks, thematic breaks and HTML. Blockquotes, lists, links, images and tables are [[T225 Markdown containers, links, images and tables in the converter]], split off in the batch plan of 2026-12-19.

## Known facts (2026-12-17)

Read from the code, not yet run:

- The converter is `crates/draw-core/src/core/markdown.rs` (`markdown_to_doc`), called by `convert_markdown` in `src/main.rs`. It is hand-written and adds no dependency ([[ADR-0014 Minimal dependencies and no unsafe]]).
- Supported today: ATX headings (six sizes), paragraphs, `$…$` and `$$…$$` TeX, `---` page breaks up to `PAGE_COUNT`, HTML comments skipped.
- Dropped or flattened today: bold, italic, strikethrough, inline code (markers removed by `strip_inline`); fenced code blocks (skipped entirely); link targets and images (only the text or alt is kept); HTML tags; link reference definitions; table separator rows (other table rows become plain text); blockquote markers; list markers and nesting (items become paragraph lines).
- Not handled at all: setext headings (`===`, `---` underlines), indented code blocks, hard line breaks (two spaces or `\`), autolinks, entities (`&amp;`).
- Every block becomes one `Shape::Text` in `ColorId::INK`, laid out top to bottom from `MARGIN_X`, `MARGIN_Y`.
- The format has `Line`, `Rect` (with centred text), `Grid` (with cell texts) and `Text` shapes, and a palette of named colours.
- Tests: three unit tests and the proptest `any_markdown_produces_a_valid_doc_file` in the same file.

## Spec

Owner's choices (2026-12-17): `---` stays a page break; emphasis is kept with real styles ([[T221 Bold, italic, code and strikethrough in text blocks]]) and code blocks are drawn by [[T224 Fenced code blocks in text blocks]]; GFM tables, task lists and strikethrough are in; an image becomes a rectangle with its alt text.

Proposed mapping (to settle in the spec step). The parser and `ADR-T222-1` cover the whole table, so that T225 only adds layout; the rows marked T225 may stay as today (flattened text) until T225 is done:

| Markdown | Drawing |
|---|---|
| ATX and setext headings | text at the six heading sizes (as today) |
| paragraph, soft break | one text block, lines joined with a space |
| hard break (two spaces, `\`) | a new line in the same block |
| `**`, `*`, `` ` ``, `~~` | kept as markup, drawn by T221 |
| `\` escapes, entities | the literal character |
| blockquote, nested | text indented one step per level, with a vertical `Line` at the left of each level (T225) |
| unordered list, nested | `•` / `◦` / `▪` by depth, hanging indent one step per level (T225) |
| ordered list | the item number and `.`, keeping the start number (T225) |
| task list item | `☐` or `☑` before the text (T225) |
| fenced and indented code block | one text block holding the fenced block (an indented block gets a ` ``` ` fence), info string kept, drawn by T224 |
| link `[text](url)`, reference link, autolink | the text, then ` (url)` in a muted colour; an autolink shows the URL once (T225) |
| image `![alt](src)` | a `Rect` holding `alt` and the file name (T225) |
| GFM table | a `Grid` sized to the rows and columns, header row filled, cell text with inline markup (T225) |
| `---`, `***`, `___` | page break (as today); past the last page, a horizontal `Line` |
| HTML block or inline tag | the text inside, tags removed (as today) |
| `$…$`, `$$…$$` | TeX (as today) |

The mapping is settled in [[ADR-T222-1 Markdown blocks to shapes]] (rules for escapes, entities, fences, the rule line).

### Code shape (all in `crates/draw-core/src/core/markdown.rs`)

```rust
/// One block of a Markdown document (CommonMark block structure + GFM tables).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// ATX or setext heading, `level` 1..=6; `text` is raw inline source
    /// (setext lines joined with '\n', ATX closing `#`s removed, trimmed).
    Heading { level: u8, text: String },
    /// Raw inline source: the lines joined with '\n', each line with its
    /// leading whitespace removed and trailing whitespace kept (hard breaks).
    Paragraph(String),
    /// Fenced or indented code. `fence` is the opening run as written
    /// ("```", "~~~~"; "```" for indented code), `info` the trimmed info
    /// string ("" if none), `text` the content lines joined with '\n'
    /// (no trailing newline; a fenced block's lines lose up to the fence's
    /// indent; an indented block's lines lose 4 columns, trailing blank lines dropped).
    Code { fence: String, info: String, text: String },
    /// `$$` … `$$`: the non-empty trimmed lines joined with ' ' (as today).
    Math(String),
    /// `---`, `***`, `___` (not a setext underline).
    ThematicBreak,
    /// Blockquote with its inner blocks.
    Quote(Vec<Block>),
    /// List; `start` is `Some(n)` for an ordered list starting at n.
    List { start: Option<u64>, items: Vec<ListItem> },
    /// GFM table: header row first, separator row dropped, cells trimmed raw
    /// inline source, `\|` replaced by `|`.
    Table { rows: Vec<Vec<String>> },
    /// `[label]: url "title"` on one line; label as written, title dropped.
    LinkDefinition { label: String, url: String },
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

/// Parses Markdown into blocks. Total: never panics; HTML comments are skipped.
pub fn parse_blocks(source: &str) -> Vec<Block>;

/// Turns raw inline source into text-block markup (ADR-T222-1): soft break → ' ',
/// hard break → '\n', escapes and entities resolved, HTML tags removed, code
/// spans, `$…$` and emphasis markers copied as written. Leading and trailing
/// whitespace of the result is trimmed.
pub fn inline_markup(source: &str) -> String;

const RULE_GAP: f32 = 7.0;     // see ADR-T222-1
const RULE_LENGTH: f32 = 640.0;
```

`strip_inline`, `Item`, `parse_items` and the line helpers that become unused are removed or reused. `heading_size`, `BODY_SIZE_PX`, `markdown_to_doc` keep their signatures. `src/main.rs` needs no change (help text only if it lists what is dropped).

Layout (`markdown_to_doc`): every block goes through `clean_paste`, empty results are skipped, sizes as today (`Code` and `Math` at `BODY_SIZE_PX`, not headings). T225 rows until T225: `Quote` → its blocks laid out in order as top-level blocks; `List` → one text block, one line per item: `"- "` (unordered) or `"{start+i}. "`, then `"[ ] "` / `"[x] "` for a task, then the `inline_markup` of the item's blocks' texts joined with ' ', nested lists as further lines indented two spaces per depth; `Table` → one text block, one line per row, `inline_markup` of each cell joined with `" | "`; `LinkDefinition` → nothing. These rows are not pinned by T222's tests.

### Acceptance criteria

Tests are unit tests in `markdown.rs`; `texts(doc, page)` is a test helper returning the `(text, size)` of every `Shape::Text` on that page (re-parsing `doc.to_text()` and applying `Command::GoToPage(page)`).

- **AC-1** — Setext headings get the level-1 and level-2 sizes, and a `---` under a paragraph is a heading, not a page break. *Test:* `setext_headings`. `"Title\n=====\n\nSub\n---\n\nTwo\nlines\n===\n\nbody\n"` → page 0 `[("Title", h1), ("Sub", h2), ("Two lines", h1), ("body", BODY)]`, page 1 empty.
- **AC-2** — Hard breaks start a new line in the block; soft breaks join lines; escapes and entities give the literal character. *Test:* `line_breaks_escapes_and_entities` (one paragraph per case, checked with `inline_markup` and once through `markdown_to_doc`): `"a  \nb"`, `"a\\\nb"` → `"a\nb"`; `"a\n   b"` → `"a b"`; `"a   "` → `"a"`; `"a\\"` → `"a\\"`; `"\\# h \\[x\\] \\q \\\\"` → `"# h [x] \\q \\"`; `"\\*a\\* \\_ \\` \\~ \\$"` stays as written; `"&amp; &lt;b&gt; &quot;q&quot; &apos;s&apos; x&nbsp;y &#35; &#x41; &#42; &copy; &#0; & z"` → `"& <b> \"q\" 's' x y # A \\* &copy; &#0; & z"`; `` "`&amp; \\*` <b>x</b> $\\{a\\}$" `` → `` "`&amp; \\*` x $\\{a\\}$" ``.
- **AC-3** — Bold, italic, code and strikethrough reach the text block as markup that T221 draws styled. *Test:* `emphasis_is_kept_as_markup`: `"Some **bold**, *it*, _it_, __b__, `c*d`, ~~s~~, ***bi***, 2 * 3, a*b."` and `"# A **b** title"` come out as written (heading text `"A **b** title"`); `"**a\nb**"` → `"**a b**"`. `headings_map_to_distinct_sizes_and_keep_tex` now expects `"Some **bold** and *italic* with $x_i^2 + \\frac{a}{b}$."`.
- **AC-4** — Fenced and indented code blocks become one text block with a fence and their lines exactly as written, `*` and `$` included; a fenced block keeps its info string. *Test:* `code_blocks_keep_their_text`: `"```cpp\nint *p = $x;\n  a\\*b &amp;\n```"` unchanged; `"~~~  py  \nx\n~~~~"` → `"~~~py\nx\n~~~"`; `"````\n```\n````"` unchanged; `"```\nx"` → `"```\nx\n```"`; `"  ```\n  a\n   b\n  ```"` → `"```\na\n b\n```"`; `"```\n$$\n```"` unchanged; `"para\n\n    let *a = $1;\n\n      b\n"` → `["para", "```\nlet *a = $1;\n\n  b\n```"]`; `"p\n    q"` → `"p q"`. All code blocks at `BODY_SIZE_PX`.
- **AC-5** — `---` still splits pages; past the last page it draws a horizontal `Line`. *Test:* `thematic_breaks_split_pages_then_draw_lines` (replaces `display_math_becomes_inline_tex_and_thematic_break_splits_pages`): pages `P0`..`P5` as `# Pk` headings separated by `***`, `___`, then `---`; page 0 also holds the `$$\n\\sum_{i=1}^n i\n$$` block (`"$\\sum_{i=1}^n i$"`); page 5 is `# P5\n\n---\n\nafter`. Each page k < 5 has its texts and no `Line`; page 5 has texts `["P5", "after"]` and one `Line` with `a.y ≈ b.y`, `a.x ≈ MARGIN_X`, `b.x > a.x`, and `a.y` between the origins' `y` of `P5` and `after`.
- **AC-6** — Any input still gives a valid document. *Test:* proptest `any_markdown_produces_a_valid_doc_file` (unchanged).
- **AC-7** — The parser builds the block tree the T225 rows need. *Test:* `containers_are_parsed_as_blocks`: `parse_blocks("> q\n> > n\n\n- a\n- [x] b\n  - c\n\n3. d\n\n| h | i |\n|---|---|\n| 1 | 2 \\| 3 |\n\n[ref]: https://x.org \"T\"\n")` equals `[Quote([Paragraph("q"), Quote([Paragraph("n")])]), List { start: None, items: [ListItem { task: None, blocks: [Paragraph("a")] }, ListItem { task: Some(true), blocks: [Paragraph("b"), List { start: None, items: [ListItem { task: None, blocks: [Paragraph("c")] }] }] }] }, List { start: Some(3), items: [ListItem { task: None, blocks: [Paragraph("d")] }] }, Table { rows: [["h", "i"], ["1", "2 | 3"]] }, LinkDefinition { label: "ref", url: "https://x.org" }]`.

`unsupported_markdown_is_ignored_or_unwrapped` pinned T225 rows (links, images, quotes) and is replaced by `html_comments_and_tags_are_dropped`: `"<!-- hidden -->\n\nA <b>bold</b> <span class=\"x\">tag</span>.\n"` → `["A bold tag."]`.

## Out of scope

- Blockquotes, lists, task lists, links, images and tables: [[T225 Markdown containers, links, images and tables in the converter]].
- Other GFM extensions (footnotes, alerts, autolinks without `<>`).
- Loading image files into the drawing.
- Syntax highlighting of code blocks.
- Converting a `.draw` back to Markdown.

## Files owned

- `crates/draw-core/src/core/markdown.rs`
- `src/main.rs` (`convert_markdown` and help text only)
- `site/src/recipes.md`, `site/src/limitations.md`
- `docs/decisions/ADR-T222-1 Markdown blocks to shapes.md`
- `docs/features/Markdown conversion.md`
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T222): specify full Markdown conversion`
- [x] tests — `test(T222): pin Markdown headings, breaks, emphasis and code`
- [x] models — `feat(T222): parse Markdown into blocks and inlines`
- [x] behaviour — `feat(T222): convert headings, breaks, emphasis and code blocks`
- [x] quality — `chore(T222): pass clippy and rustfmt`
- [x] docs — `docs(T222): document the Markdown conversion`

## Log

- 2026-12-17 — written from the owner's request: the converter should support basically everything in plain Markdown, plus GFM tables, task lists and strikethrough.
- 2026-12-19 — split in the batch plan (13 ACs): old AC-4, 5, 7, 8, 9, 11 and 13 move to [[T225 Markdown containers, links, images and tables in the converter]]; the rest are renumbered AC-1 to AC-6. Now depends on [[T224 Fenced code blocks in text blocks]] for code blocks.
- 2026-12-20 — spec (batch, branched from T224). UNATTENDED CHOICE: two-pass parser (`parse_blocks` tree + `inline_markup`), ADR-T222-1. Escaped or entity-made `*` `_` `` ` `` `~` `$` are written escaped (`\*`) because text blocks would style them; `&nbsp;` becomes a plain space (the font subset may lack U+00A0); unknown or invalid entities stay as written; a fenced block keeps its opening fence run; the rule past the last page is 640 long, 7 below the cursor. Added AC-7 (parser tree for T225) and replaced `unsupported_markdown_is_ignored_or_unwrapped` (it pinned T225 rows) by `html_comments_and_tags_are_dropped`. Next: tests step, inputs and expected outputs are in the ACs.
- 2026-12-20 — tests (batch): AC-1..AC-5, AC-7 and `html_comments_and_tags_are_dropped` written in `markdown.rs` with helpers `page_shapes`, `texts`, `texts_of`, `body`, `para`; `headings_map_to_distinct_sizes_and_keep_tex` updated; the two old tests removed. Red by design: the only compile errors are the missing `Block`, `ListItem`, `parse_blocks`, `inline_markup`. Note for the implementation: `inline_markup` follows CommonMark at line ends, so spaces at the start of a line are dropped (`"a\n   b"` → `"a b"`) and trailing spaces before a soft break too; two or more trailing spaces (or `\`) before a `'\n'` make a hard break, and at the end of the source they are trimmed. Next: models step.
- 2026-12-20 — models (batch): `Block`, `ListItem`, `parse_blocks` and `inline_markup` declared with `todo!()` bodies; `cargo build` passes. Next: behaviour step (with `RULE_GAP`, `RULE_LENGTH`; `strip_inline` and the line-by-line `parse_items` go).
- 2026-12-20 — behaviour (batch): parser, `inline_markup` and layout written; the 9 `markdown` tests pass. UNATTENDED CHOICE, all in rows the tests do not pin: links show their text and images their alt until T225; `<https://…>` is not an HTML tag and stays as written; fenced code inside a list item keeps its own lines in the list block; short table rows are not padded (quadratic on hostile input); containers nest up to 16 levels. Known limit of the ADR's fixed fence: indented code holding a ` ``` ` line closes the drawn block early.
- 2026-12-20 — for the quality step: the only clippy error is `assert_is_empty` on the pinned line `assert!(page_shapes(&doc, 1).is_empty());` in `setext_headings`. `assert_eq!(page_shapes(&doc, 1), Vec::<Shape>::new());` asserts the same thing, so it is a lint fix and not a change to the test; record it for the owner when applying it.
- 2026-12-20 — quality (batch): `cargo fmt` and `scripts/check.sh` green. UNATTENDED CHOICE, for the owner to check: in the committed test `setext_headings`, `assert!(page_shapes(&doc, 1).is_empty());` became `assert_eq!(page_shapes(&doc, 1), Vec::<Shape>::new());` to satisfy clippy `assert_is_empty`; same assertion, the form used elsewhere in the repo. The other test edits are rustfmt line breaks only. Next: docs step.
- 2026-12-20 — docs (batch): feature note `Markdown conversion`, site recipes and limitations (also corrected its "no styling" line, stale since T221). `src/main.rs` unchanged: its help does not list what is converted. No tutorial (none in the frontmatter). To check by eye: soft breaks now join lines and text is not wrapped, so long paragraphs draw as long lines.
