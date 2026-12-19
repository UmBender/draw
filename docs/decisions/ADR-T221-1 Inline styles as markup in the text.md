---
id: ADR-T221-1
title: Inline styles as markup in the text
status: proposed
kind: decision
date: 2026-12-19
task: T221
builds_on: ["[[ADR-T29-1 Text shape with monospaced layout and an embedded font]]", "[[ADR-T30-1 TeX subset, box layout and metrics]]", "[[ADR-T33-1 Latin Modern Math for formulas with a metrics table in core]]"]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T221-1 Inline styles as markup in the text

## Context

Text blocks show `$…$` formulas typeset from markup in the text. The Markdown converter ([[T222 Full Markdown in the converter]]) needs bold, italic, code and strikethrough to survive, and contest notes are full of `*`, `_` and `~` used as plain text. The file format (version 1) stores the text as written.

## Decision

- **Markup in the text**: `**`/`__` bold, `*`/`_` italic, `***` bold italic, backtick runs for code, `~~` for strikethrough, parsed with the CommonMark 0.31 inline rules (flanking delimiter runs, no intraword `_`, rule of 3) on one line. `\*`, `\_`, `` \` ``, `\~` are escapes. No format change: the owner accepted that `a*b*c` makes `b` italic (2026-12-17).
- **Code and formulas are opaque**: nothing inside a code span is styled, escaped or typeset; nothing inside `$…$` is styled. A formula inside styled text is one run that keeps the enclosing style and is typeset as before.
- **Runs in `text_layout`**: `inline_runs` splits the text into `InlineRun`s (byte range, `InlineStyle`, `struck`, `RunKind`) that cover it once. Markers take no cells in the committed layout; `source_bounds` still measures the source for edit mode.
- **Faces, not fonts per run**: `tex::Face` gains `TextBold`, `TextItalic`, `TextBoldItalic`, cut from Adwaita Mono with the same `pyftsubset` command as the regular face. Every glyph keeps the 600/1000 advance, so the grid of ADR-T29-1 does not change. Code uses `Face::Text`.
- **Decorations beside the layout**: `text_layout::decorations` gives code bands and strike lines in em. They are not `tex::Ink`, so the TeX layout and its consumers stay as they are.
- **Code colour** (unattended choice, recommended default): the band is the block's own text colour at 12 % opacity and code glyphs keep the text colour. It follows light and dark themes and every block colour without adding a theme colour.
- **Strike line**: at half the x-height above the baseline (`STRIKE_RISE` = 0.265 em), `STRIKE_WIDTH` = 0.06 em, in the text colour.

## Alternatives considered

- **Styles in the file format** (a style list per block) — needs format version 2 and an editor for it; the owner chose markup.
- **Styles as `tex::Ink` variants** — touches every consumer of the TeX layout and mixes formula ink with text decoration.
- **A new theme colour for code** — one more colour to keep in both themes; the tinted band reads as code without it.
- **Synthetic bold/italic** (smear, shear) — looks poor at small sizes and differs between screen and exports.

## Consequences

- Three more embedded fonts: binary size grows (recorded in the task *Log*).
- Text with `*`, `_`, `` ` `` or `~~` may change look when a pair matches; `\*` or a code span keeps it literal.
- `has_markup` is true for styled text, so styled text takes the typeset path and its cache.

## Rollback plan

Revert the T221 commits; `has_markup` goes back to `$` only and the faces and fonts go away. Files keep their text, which then shows its markers as plain characters. Record it as a rollback ADR.
