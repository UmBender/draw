---
id: T224
title: Fenced code blocks in text blocks
status: review
wave: 97
branch: task/T224-fenced-code-blocks-in-text-blocks
depends_on: [T221]
adrs: ["[[ADR-T224-1 Fenced code blocks in text blocks]]"]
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

The design and its reasons are in [[ADR-T224-1 Fenced code blocks in text blocks]].

- **Fences** — a line starting, with no indent, with three or more backticks or `~` opens a block; the trimmed rest is the info string. A backtick fence with a backtick in its info string is not a fence. A line with at least as many of the same character, followed by white space only, closes it. An unclosed block runs to the end of the text.
- **Runs** — content lines are `RunKind::Text` runs of `InlineStyle::Code`, not struck, taken as written. New field `InlineRun::lang: Option<(usize, usize)>`: byte range of the info string on the content runs of a block that has one, `None` everywhere else.
- **Cells** — fence lines are `RunKind::Marker`. A fence line takes the newline after it; the last line of the text takes the newline before it, if no other fence line took it.
- **Box** — one `Decoration::CodeBand` per block, from x = 0 to the longest content line (in `char`s × `ADVANCE`), over all content lines, blank ones included; no box for a block with no characters; no padding. No new `Decoration` variant, so SVG, `draw-gfx` and `render.rs` already draw it.
- **Editing** — edit mode shows the source; `source_bounds` is unchanged.

### Acceptance criteria

**AC-1** — A block shows every character of its lines as written and its fence lines take no cells. *Test:* `text_layout` `code_blocks_are_literal`. For each row, `typeset(text)` has the box, glyphs and `Face::Text` positions of the plain layout of `shown` (no rules):

| `text` | `shown` |
|---|---|
| `"```\na*b* _c_ $x$ \\$ \\*\n**d** `e` ~~f~~\n```"` | `"a*b* _c_ $x$ \\$ \\*\n**d** `e` ~~f~~"` |
| `"x\n```\na\n```\ny"` | `"x\na\ny"` |
| `"x\n```\na\n```"` | `"x\na"` |
| `"```\na\n```\n"` | `"a\n"` |
| `"```\n\n a\n```"` | `"\n a"` |
| `"x\n```"` | `"x"` |
| `"```\n```"` | `""` (ink empty, width 0; height not pinned beyond the plain layout of `""`) |
| `"**a**\n```\nb\n```"` | `"a\nb"`, with `a` in `Face::TextBold` |

**AC-2** — Closing rules and non-fences. *Test:* `text_layout` `unclosed_code_block_runs_to_the_end`. Shown text as above:

| `text` | `shown` |
|---|---|
| `"```\n*a*"` | `"*a*"` |
| `"~~~\n```\n~~~"` | `"```"` |
| `"````\n```\n````"` | `"```"` |
| `"```\na\n`````  \nb"` (longer closer, trailing spaces) | `"a\nb"` |
| `"```\na\n~~~\n```x"` | `"a\n~~~\n```x"` |

Not fences, so no run has `lang` and no run is a marker holding the line: `" ```"` (indented), `"x ```"`, ``"``` a`b"``, `"``"`. ``"```a```"`` stays one code span.

**AC-3** — The info string is kept and changes nothing shown. *Test:* `text_layout` `code_block_keeps_its_info_string`. For `"```cpp\nint a;\n```"`, the content runs have `lang` slicing to `"cpp"`; same for `"~~~  cpp  \nint a;"` (trimmed). Without an info string every `lang` is `None`, as for code spans and text outside the block (`` "`a`\n```py\nb\n```\nc" ``: only the `b` run has `lang`, `"py"`). `typeset` and `bounds` are equal with and without the info string.

**AC-4** — One box per block, on screen, in SVG and in PNG. *Tests:*

- `text_layout` `code_blocks_have_one_box`: exact `decorations`, with `band(c0, c1, l0, l1)` = `min (c0·ADVANCE, l0·LINE_HEIGHT)`, `max (c1·ADVANCE, l1·LINE_HEIGHT)`:
  - `"```\nab\ncde\n```"` → `band(0, 3, 0, 2)`
  - `"```\n\nab\n\n```"` → `band(0, 2, 0, 3)`
  - `"x\n```\nab\n```\n~~~\nc\n~~~"` → `band(0, 2, 1, 2)`, `band(0, 1, 2, 3)`
  - `"```\n```"` and `"```\n\n```"` → none
  - `"`a`\n```\nbb\n```"` → the span band `(0, 1, 0, 1)` and `band(0, 2, 1, 2)`
  - `"$\\frac{a}{b}$\n```\nx\n```"` → one band, its top at the `x` glyph's `pos.y - BASELINE`, one `LINE_HEIGHT` tall.
- `svg` `exports_code_blocks`: `"```\nab\ncd\n```"` has one `<rect` more than the plain `"ab\ncd"`, with `fill-opacity="0.12"`, before the first `<use`, and as many `<use` as the plain one.
- `crates/draw-gfx/tests/text.rs` `draws_code_blocks` (the PNG is rendered by this path): `block("```\nab\ncde\n```", 20.0)` has 4 band vertices spanning x 10..46 and y 20..70, and 20 glyph vertices.

**AC-5** — Layout stays total: the generator `arb_marked_text` of T221 also yields `"```"`, `"~~~"`, `"```cpp"` and `"\n"`, and `inline_runs_cover_the_text` still passes.

Spec note: the proposed `snapshot_image` `draws_code_blocks` moved to `draw-gfx`, because `snapshot_image.rs` only computes the image's box and draws nothing.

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

- [x] spec — `docs(T224): specify fenced code blocks in text blocks`
- [x] tests — `test(T224): pin fenced code blocks`
- [x] behaviour — `feat(T224): lay out and draw fenced code blocks`
- [x] quality — `chore(T224): pass clippy and rustfmt`
- [x] docs — `docs(T224): document fenced code blocks`

No models step: the `code` run and its `lang` field come from T221, or are added in the behaviour step (say so in the *Log* if a new type appears).

## Log

- 2026-12-19 — split from [[T221 Bold, italic, code and strikethrough in text blocks]] in the batch plan: T221 had 9 acceptance criteria.
- 2026-12-20 — spec. UNATTENDED CHOICE: fences have no indent; a backtick in a backtick fence's info string makes it no fence; the box has no padding, like the code span band (ADR-T224-1). The new field `InlineRun::lang` is added in the behaviour step; T221's tests need no change for it.
- 2026-12-20 — tests. Red as expected: the `draw-core` tests do not compile without `InlineRun::lang`, and `draws_code_blocks` draws the fence lines. `arb_marked_text` now yields string pieces.
- 2026-12-20 — behaviour. All in `text_layout.rs`: SVG, `draw-gfx` and `render.rs` needed no change. `draw-core` and `draw-gfx` tests green.
- 2026-12-20 — quality. `scripts/check.sh` green with no code change.
- 2026-12-20 — docs. Site page and feature note; `scripts/check.sh` green. Left to check by hand: a code block on screen and in an SVG export.
