---
id: T225
title: Markdown containers, links, images and tables in the converter
status: ready
wave: 99
branch: task/T225-markdown-containers-links-images-tables
depends_on: [T222]
adrs: []
feature: ""
tutorial: ""
tags: [task, core, markdown, cli]
---

# T225 Markdown containers, links, images and tables in the converter

## Goal

`draw --from-md notes.md` draws blockquotes, lists, task lists, links, images and GFM tables the way they look in Markdown, not as flattened paragraphs. With [[T222 Full Markdown in the converter]] it completes the converter.

Split from [[T222 Full Markdown in the converter]] (its old AC-4, 5, 7, 8, 9, 11 and 13) in the batch plan of 2026-12-19.

## Known facts (2026-12-19)

- [[T222 Full Markdown in the converter]] rewrites `crates/draw-core/src/core/markdown.rs` into a parser of blocks and inlines, records the whole mapping in `ADR-T222-1 Markdown blocks to shapes` (the rows marked T225 included) and leaves those rows laid out as before. Read the note, the ADR and the code on the T222 branch before the spec.
- The format has `Line`, `Rect` (with centred text), `Grid` (with cell texts) and `Text` shapes, and a palette of named colours. No dependency may be added ([[ADR-0014 Minimal dependencies and no unsafe]]).
- Owner's choices (2026-12-17): GFM tables and task lists are in; an image becomes a rectangle with its alt text.

## Spec

The mapping of the T225 rows, from T222's table (settle in the spec step; a change to ADR-T222-1 is a new ADR, `ADR-T225-1`):

| Markdown | Drawing |
|---|---|
| blockquote, nested | text indented one step per level, with a vertical `Line` at the left of each level |
| unordered list, nested | `•` / `◦` / `▪` by depth, hanging indent one step per level |
| ordered list | the item number and `.`, keeping the start number |
| task list item | `☐` or `☑` before the text |
| link `[text](url)`, reference link, autolink | the text, then ` (url)` in a muted colour; an autolink shows the URL once |
| image `![alt](src)` | a `Rect` holding `alt` and the file name |
| GFM table | a `Grid` sized to the rows and columns, header row filled, cell text with inline markup |

Acceptance criteria:

- **AC-1** — Nested blockquotes are indented per level with one left `Line` per level. *Test:* `markdown` `nested_blockquotes`.
- **AC-2** — Unordered, ordered (with a start number) and task lists keep their markers, numbers and nesting. *Test:* `markdown` `lists_and_task_lists`.
- **AC-3** — Inline links, reference links and autolinks keep the text and show the URL. *Test:* `markdown` `links_show_their_target`.
- **AC-4** — An image becomes a `Rect` with its alt text and file name. *Test:* `markdown` `images_become_rectangles`.
- **AC-5** — A GFM table becomes a `Grid` with the right size, header fill and cell texts; a ragged row is padded. *Test:* `markdown` `tables_become_grids`.
- **AC-6** — No shape overlaps the one before it on a page. *Test:* proptest `converted_shapes_do_not_overlap`.
- **AC-7** — The site lists what is converted. *Test:* `tests/site.rs` `recipes_list_the_markdown_conversion`.

## Out of scope

- Other GFM extensions (footnotes, alerts, autolinks without `<>`).
- Loading image files into the drawing.
- Converting a `.draw` back to Markdown.

## Files owned

- `crates/draw-core/src/core/markdown.rs`
- `src/main.rs` (help text of `--from-md` only)
- `tests/site.rs`
- `site/src/recipes.md`, `site/src/limitations.md`
- `docs/features/Markdown conversion.md`
- `docs/decisions/ADR-T225-1 Markdown containers to shapes.md`, only if the mapping changes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T225): specify Markdown containers, links, images and tables`
- [ ] tests — `test(T225): pin quotes, lists, links, images and tables`
- [ ] behaviour — `feat(T225): lay out quotes, lists, links, images and tables`
- [ ] quality — `chore(T225): pass clippy and rustfmt`
- [ ] docs — `docs(T225): document the full Markdown conversion`

No models step: the block and inline types come from T222 (say so in the *Log* if a new type appears).

## Log

- 2026-12-19 — split from [[T222 Full Markdown in the converter]] in the batch plan: T222 had 13 acceptance criteria.
