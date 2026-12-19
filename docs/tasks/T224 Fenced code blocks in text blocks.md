---
id: T224
title: Fenced code blocks in text blocks
status: ready
wave: 97
branch: task/T224-fenced-code-blocks-in-text-blocks
depends_on: [T221]
adrs: []
feature: "[[Text blocks]]"
tutorial: ""
tags: [task, core, text, gfx]
---

# T224 Fenced code blocks in text blocks

## Goal

A text block can hold a fenced code block, written as in Markdown. Its lines are code: they are shown exactly as written, with no styles, no formulas and no escapes, so `*`, `_`, `$` and `\` stay plain characters. The committed block hides the fence lines and draws the code on one background box; edit mode shows the source. It is what [[T222 Full Markdown in the converter]] needs to keep code blocks instead of skipping them.

Split from [[T221 Bold, italic, code and strikethrough in text blocks]] (its old AC-7 and AC-8) in the batch plan of 2026-12-19.

## Known facts (2026-12-19)

- [[T221 Bold, italic, code and strikethrough in text blocks]] adds styled runs to `text_layout::typeset` (`regular`, `bold`, `italic`, `bold italic`, `code`, plus `struck`), the code colour and the one-cell background band of code spans, in screen, SVG and PNG. Its ADR, `ADR-T221-1 Inline styles as markup in the text`, describes the runs. Read both on the T221 branch before the spec.
- The file format stores the text as written: no format change.
- Owner decision (2026-12-17, in T221): code blocks are where `*` and `$` stay literal; syntax highlighting maybe later, so the info string is kept.

## Spec

Proposed design (settle in the spec step; record it in `ADR-T224-1 Fenced code blocks in text blocks`, which refers to ADR-T221-1 and does not change it):

- **Fences** — a line that is only three or more backticks, or three or more `~`, optionally followed by an info string such as `cpp`, opens a code block. The next line with a fence of the same character and at least the same length closes it. An unclosed block runs to the end of the text. Inline rules never apply between the fences.
- **Layout** — the lines between the fences become `code` runs with the info string kept in the run (`lang`); it changes nothing for now. Fence lines take no cells in the committed block, so `bounds` leaves them out; `source_bounds` is unchanged.
- **Drawing** — one background box per code block, as wide as its longest line and as tall as its lines, in the code colour of T221. Screen, SVG and PNG draw the same thing.
- **Editing** — edit mode shows the source, as with formulas.

Acceptance criteria:

- **AC-1** — A fenced code block keeps every character of its lines as written, `*`, `_`, `$` and `\` included, and its fence lines take no cells. *Test:* `text_layout` `code_blocks_are_literal`.
- **AC-2** — An unclosed block runs to the end of the text; a closing fence must use the same character and be at least as long. *Test:* `text_layout` `unclosed_code_block_runs_to_the_end`.
- **AC-3** — The info string is kept in the runs and changes neither the runs' text nor the bounds. *Test:* `text_layout` `code_block_keeps_its_info_string`.
- **AC-4** — A code block is drawn with one background box on screen, in SVG and in PNG. *Tests:* `svg` `exports_code_blocks`, `snapshot_image` `draws_code_blocks`.
- **AC-5** — Layout stays total with fences in the text: the proptest `inline_runs_cover_the_text` of T221 also generates fence lines and still passes.

## Out of scope

- Indented code blocks inside a text block (the converter turns them into fenced ones in [[T222 Full Markdown in the converter]]).
- Syntax highlighting (the info string is kept for it).
- Shortcuts or toolbar buttons that add a code block.

## Files owned

- `crates/draw-core/src/core/text_layout.rs`
- `crates/draw-core/src/core/svg.rs`
- `crates/draw-core/src/core/snapshot_image.rs`
- `crates/draw-gfx/` (drawing the code block box only)
- `src/shell/render.rs` (drawing the code block box mesh only; T221 found the screen's band mesh lives there)
- `site/src/text-and-formulas.md`
- `docs/features/Text blocks.md`
- `docs/decisions/ADR-T224-1 Fenced code blocks in text blocks.md`
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T224): specify fenced code blocks in text blocks`
- [ ] tests — `test(T224): pin fenced code blocks`
- [ ] behaviour — `feat(T224): lay out and draw fenced code blocks`
- [ ] quality — `chore(T224): pass clippy and rustfmt`
- [ ] docs — `docs(T224): document fenced code blocks`

No models step: the `code` run and its `lang` field come from T221, or are added in the behaviour step (say so in the *Log* if a new type appears).

## Log

- 2026-12-19 — split from [[T221 Bold, italic, code and strikethrough in text blocks]] in the batch plan: T221 had 9 acceptance criteria.
