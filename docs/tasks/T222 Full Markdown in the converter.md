---
id: T222
title: Full Markdown in the converter
status: ready
wave: 97
branch: task/T222-full-markdown-in-the-converter
depends_on: [T221]
adrs: []
feature: ""
tutorial: ""
tags: [task, core, markdown, cli]
---

# T222 Full Markdown in the converter

## Goal

`draw --from-md notes.md` turns everything in plain Markdown into a drawing that looks like it, plus GFM tables, task lists and strikethrough. Today most of it is dropped or flattened to plain paragraphs.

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

Owner's choices (2026-12-17): `---` stays a page break; emphasis is kept with real styles ([[T221 Bold, italic, code and strikethrough in text blocks]]); GFM tables, task lists and strikethrough are in; an image becomes a rectangle with its alt text.

Proposed mapping (to settle in the spec step):

| Markdown | Drawing |
|---|---|
| ATX and setext headings | text at the six heading sizes (as today) |
| paragraph, soft break | one text block, lines joined with a space |
| hard break (two spaces, `\`) | a new line in the same block |
| `**`, `*`, `` ` ``, `~~` | kept as markup, drawn by T221 |
| `\` escapes, entities | the literal character |
| blockquote, nested | text indented one step per level, with a vertical `Line` at the left of each level |
| unordered list, nested | `•` / `◦` / `▪` by depth, hanging indent one step per level |
| ordered list | the item number and `.`, keeping the start number |
| task list item | `☐` or `☑` before the text |
| fenced and indented code block | one text block holding the fenced block (an indented block gets a ` ``` ` fence), info string kept, drawn by T221 |
| link `[text](url)`, reference link, autolink | the text, then ` (url)` in a muted colour; an autolink shows the URL once |
| image `![alt](src)` | a `Rect` holding `alt` and the file name |
| GFM table | a `Grid` sized to the rows and columns, header row filled, cell text with inline markup |
| `---`, `***`, `___` | page break (as today); past the last page, a horizontal `Line` |
| HTML block or inline tag | the text inside, tags removed (as today) |
| `$…$`, `$$…$$` | TeX (as today) |

Acceptance criteria:

- **AC-1** — Setext headings get the level-1 and level-2 sizes, and a `---` under a paragraph is a heading, not a page break. *Test:* `markdown` `setext_headings`.
- **AC-2** — Hard breaks start a new line in the block; soft breaks join lines; escapes and entities give the literal character. *Test:* `markdown` `line_breaks_escapes_and_entities`.
- **AC-3** — Bold, italic, code and strikethrough reach the text block as markup that T221 draws styled. *Test:* `markdown` `emphasis_is_kept_as_markup`.
- **AC-4** — Nested blockquotes are indented per level with one left `Line` per level. *Test:* `markdown` `nested_blockquotes`.
- **AC-5** — Unordered, ordered (with a start number) and task lists keep their markers, numbers and nesting. *Test:* `markdown` `lists_and_task_lists`.
- **AC-6** — Fenced and indented code blocks become one text block with a fence and their lines exactly as written, `*` and `$` included; a fenced block keeps its info string. *Test:* `markdown` `code_blocks_keep_their_text`.
- **AC-7** — Inline links, reference links and autolinks keep the text and show the URL. *Test:* `markdown` `links_show_their_target`.
- **AC-8** — An image becomes a `Rect` with its alt text and file name. *Test:* `markdown` `images_become_rectangles`.
- **AC-9** — A GFM table becomes a `Grid` with the right size, header fill and cell texts; a ragged row is padded. *Test:* `markdown` `tables_become_grids`.
- **AC-10** — `---` still splits pages; past the last page it draws a horizontal `Line`. *Test:* `markdown` `thematic_breaks_split_pages_then_draw_lines` (extends `display_math_becomes_inline_tex_and_thematic_break_splits_pages`).
- **AC-11** — No shape overlaps the one before it on a page. *Test:* proptest `converted_shapes_do_not_overlap`.
- **AC-12** — Any input still gives a valid document. *Test:* proptest `any_markdown_produces_a_valid_doc_file` (unchanged).
- **AC-13** — The site lists what is converted. *Test:* `tests/site.rs` `recipes_list_the_markdown_conversion`.

## Out of scope

- Other GFM extensions (footnotes, alerts, autolinks without `<>`).
- Loading image files into the drawing.
- Syntax highlighting of code blocks.
- Converting a `.draw` back to Markdown.

## Files owned

- `crates/draw-core/src/core/markdown.rs`
- `src/main.rs` (`convert_markdown` and help text only)
- `tests/site.rs`
- `site/src/recipes.md`, `site/src/limitations.md`
- `docs/decisions/ADR-T222-1 Markdown blocks to shapes.md`
- `docs/features/Markdown conversion.md`
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T222): specify full Markdown conversion` (on `main`)
- [ ] tests — `test(T222): pin every Markdown block and inline`
- [ ] models — `feat(T222): parse Markdown into blocks and inlines`
- [ ] behaviour — `feat(T222): lay out Markdown blocks as shapes`
- [ ] quality — `chore(T222): pass clippy and rustfmt`
- [ ] docs — `docs(T222): document the Markdown conversion`

## Log

- 2026-12-17 — written from the owner's request: the converter should support basically everything in plain Markdown, plus GFM tables, task lists and strikethrough.
