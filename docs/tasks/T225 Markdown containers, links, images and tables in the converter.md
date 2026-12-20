---
id: T225
title: Markdown containers, links, images and tables in the converter
status: done
wave: 99
branch: task/T225-markdown-containers-links-images-tables
depends_on: [T222]
adrs: [ADR-T225-1]
feature: "[[Markdown conversion]]"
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

The mapping is [[ADR-T225-1 Markdown containers to shapes]] (it amends the T225 rows of ADR-T222-1; its points are cited as *ADR n* below). The owner's table said `☐`/`☑` and a muted URL colour: the font and the palette have neither, so task boxes are `□`/`■` and the URL is a code span.

`INDENT = 2 * ADVANCE * BODY_SIZE_PX` (21.6). Tests go through `markdown_to_doc` only and compare floats with `approx_eq`.

Acceptance criteria:

- **AC-1** (ADR 5, 6) — `"> a\n> > b\n\nc"` gives texts `a` at `x = MARGIN_X + INDENT`, `b` at `MARGIN_X + 2 INDENT`, `c` at `MARGIN_X`, and two vertical lines at `x = MARGIN_X` and `MARGIN_X + INDENT`. The outer one runs from `a`'s origin `y` to the bottom of `b` (`b.origin.y + LINE_HEIGHT * BODY_SIZE_PX`), the inner one from `b`'s origin to the same bottom. `"> x\n>\n> ---\n>\n> y"` stays on page 0 with a horizontal line at `x = MARGIN_X + INDENT`; `">"` draws nothing. *Test:* `markdown` `nested_blockquotes`.
- **AC-2** (ADR 1, 7) — Text blocks, exactly:
  - `"- a\n  - b\n    - c\n      - d\n- e"` → `"• a\n  ◦ b\n    ▪ c\n      ▪ d\n• e"`;
  - `"3. a\n4. b\n   - c"` → `"3. a\n4. b\n  ◦ c"`;
  - `"- [ ] a\n- [x] b"` → `"□ a\n■ b"`; `"1. [x] c"` → `"1. ■ c"`;
  - `"- a\\\n  b\n\n  c\n- d"` → `"• a\n  b\n  c\n• d"`;
  - ``"- a\n\n  ```\n  k\n  ```\n\n- b"`` → three texts `"• a"`, ``"```\nk\n```"`` (at `x = MARGIN_X + INDENT`), `"• b"` (at `MARGIN_X`), top to bottom.
  *Test:* `markdown` `lists_and_task_lists`.
- **AC-3** (ADR 2-4) — Text blocks:
  - ``[a](https://x.org/a_b "T")`` → ``a (`https://x.org/a_b`)``; `[a](<u v>)` → ``a (`u v`)``; `[a]()` → `a`; `[](u)` → `` `u` ``;
  - `<https://x.org>` → `` `https://x.org` ``; `<me@x.org>` → `` `me@x.org` ``;
  - `[t][R]`, `[r][]` and `[r]`, with `[r]: /p` anywhere (also inside a quote), → ``t (`/p`)``, ``r (`/p`)``, ``r (`/p`)``; of two definitions the first wins; `[a][no]` stays `[a][no]`;
  - ``[a](u`v)`` → ``a (`u%60v`)``; links are also resolved in headings, list items and table cells.
  *Test:* `markdown` `links_show_their_target`.
- **AC-4** (ADR 8) — `"![A cat](img/cat.png?v=2)"` draws one `Rect` and no text: its text is `"A cat\ncat.png"` at size `BODY_SIZE_PX`, its corner `a` is `(MARGIN_X, MARGIN_Y)`, and `SHAPE_TEXT_FILL` times its width and height holds the text's `text_layout::bounds`. `"see ![d](d.png) here"` draws the text `see d here` and then the `Rect` below it. `"![](p/x.png)"` has text `x.png`; `"![]()"` draws nothing. An image in a list item puts the `Rect` at `x = MARGIN_X + INDENT`; an image in a table cell adds no `Rect`, the cell holds the alt. *Test:* `markdown` `images_become_rectangles`.
- **AC-5** (ADR 9) — `"| h | **i** | j |\n|---|---|---|\n| 1 | a longer cell |\n"` draws one `Grid` of 3 cols and 2 rows with `a = (MARGIN_X, MARGIN_Y)`, `axes: false`, fills of `ColorId::new(3)` on the three cells of row 0 only, cell texts `h`, `**i**`, `j`, `1`, `a longer cell` (none at col 2 row 1), all at `BODY_SIZE_PX`, and `SHAPE_TEXT_FILL` of a cell holds the bounds of each. A paragraph after it starts below `b.y`. A table with 65 columns, or 65 rows with the header, draws no `Grid` and keeps every cell in a text block. *Test:* `markdown` `tables_become_grids`.
- **AC-6** — For documents built from headings, paragraphs, nested quotes and lists, code, formulas, rules, images and tables in any order, the `Shape::bounds` of no two shapes of a page intersect. *Test:* proptest `converted_shapes_do_not_overlap`.
- **AC-7** — `site/src/recipes.md`, in its Markdown section, names blockquotes, lists, task lists, links, images and tables as drawn (and no longer says they come out "as plain lines"); `site/src/limitations.md` says that a wide table is not wrapped. *Test:* `tests/site.rs` `recipes_list_the_markdown_conversion`.

Implementation notes (all in `markdown.rs`, private): `Layout` gains the left edge `x`, the list nesting count and the container depth; collect the `LinkDefinition`s of the whole tree into a map once, before layout; the inline pass takes that map and returns the markup and the block's images; `inline_markup` stays public with its signature (no definitions). Headings, paragraphs and `Math` inside items join the list's text; a math or paragraph line there starts on its own line.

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

- [x] spec — `docs(T225): specify Markdown containers, links, images and tables`
- [x] tests — `test(T225): pin quotes, lists, links, images and tables`
- [x] behaviour — `feat(T225): lay out quotes, lists, links, images and tables`
- [x] quality — `chore(T225): pass clippy and rustfmt`
- [x] docs — `docs(T225): document the full Markdown conversion`

No models step: the block and inline types come from T222 (say so in the *Log* if a new type appears).

## Log

- 2026-12-19 — split from [[T222 Full Markdown in the converter]] in the batch plan: T222 had 13 acceptance criteria.
- 2026-12-20 — spec. UNATTENDED CHOICE: task boxes `□`/`■` instead of `☐`/`☑` (the font subset has no U+2600 block, `assets/fonts` is not owned). UNATTENDED CHOICE: link URLs as code spans instead of a muted colour (the palette has no grey). Both and the other layout choices in [[ADR-T225-1 Markdown containers to shapes]].
- 2026-12-20 — behaviour. No new public type. UNATTENDED CHOICE: a list item with no text of its own (only a code block, image, …) keeps its marker on a line; a task item's later lines start after its box; markup characters in an image's file name are escaped.
- 2026-12-20 — quality. rustfmt and lint-only rewrites, no behaviour change. fmt, both clippy gates, `cargo doc` and every test pass except `recipes_list_the_markdown_conversion` (AC-7), which waits for the docs step; that step runs the whole `scripts/check.sh`.
- 2026-12-20 — docs. Feature note and site pages updated; `scripts/check.sh` green. The `--from-md` help text in `src/main.rs` still fits and is unchanged. Manual check left for the owner: convert a note with nested lists, a quote and a table and look at it in the app.
