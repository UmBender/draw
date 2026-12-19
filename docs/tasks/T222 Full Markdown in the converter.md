---
id: T222
title: Full Markdown in the converter
status: ready
wave: 98
branch: task/T222-full-markdown-in-the-converter
depends_on: [T221, T224]
adrs: []
feature: ""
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

Acceptance criteria:

- **AC-1** — Setext headings get the level-1 and level-2 sizes, and a `---` under a paragraph is a heading, not a page break. *Test:* `markdown` `setext_headings`.
- **AC-2** — Hard breaks start a new line in the block; soft breaks join lines; escapes and entities give the literal character. *Test:* `markdown` `line_breaks_escapes_and_entities`.
- **AC-3** — Bold, italic, code and strikethrough reach the text block as markup that T221 draws styled. *Test:* `markdown` `emphasis_is_kept_as_markup`.
- **AC-4** — Fenced and indented code blocks become one text block with a fence and their lines exactly as written, `*` and `$` included; a fenced block keeps its info string. *Test:* `markdown` `code_blocks_keep_their_text`.
- **AC-5** — `---` still splits pages; past the last page it draws a horizontal `Line`. *Test:* `markdown` `thematic_breaks_split_pages_then_draw_lines` (extends `display_math_becomes_inline_tex_and_thematic_break_splits_pages`).
- **AC-6** — Any input still gives a valid document. *Test:* proptest `any_markdown_produces_a_valid_doc_file` (unchanged).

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

- [ ] spec — `docs(T222): specify full Markdown conversion` (on `main`)
- [ ] tests — `test(T222): pin Markdown headings, breaks, emphasis and code`
- [ ] models — `feat(T222): parse Markdown into blocks and inlines`
- [ ] behaviour — `feat(T222): convert headings, breaks, emphasis and code blocks`
- [ ] quality — `chore(T222): pass clippy and rustfmt`
- [ ] docs — `docs(T222): document the Markdown conversion`

## Log

- 2026-12-17 — written from the owner's request: the converter should support basically everything in plain Markdown, plus GFM tables, task lists and strikethrough.
- 2026-12-19 — split in the batch plan (13 ACs): old AC-4, 5, 7, 8, 9, 11 and 13 move to [[T225 Markdown containers, links, images and tables in the converter]]; the rest are renumbered AC-1 to AC-6. Now depends on [[T224 Fenced code blocks in text blocks]] for code blocks.
