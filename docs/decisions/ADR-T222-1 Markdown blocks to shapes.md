---
id: ADR-T222-1
title: Markdown blocks to shapes
status: accepted
kind: decision
date: 2026-12-20
task: T222
builds_on: ["[[ADR-0014 Minimal dependencies and no unsafe]]", "[[ADR-T224-1 Fenced code blocks in text blocks]]"]
amends: []
supersedes: []
reverts: []
superseded_by:
tags: [adr, core, markdown]
---

# ADR-T222-1 Markdown blocks to shapes

## Context

`markdown_to_doc` reads lines one by one and flattens almost everything to
plain paragraphs. The owner wants plain Markdown plus GFM tables, task lists
and strikethrough to look like the source (T222, T225). Text blocks now draw
`**`, `*`, `_`, `` ` ``, `~~` (T221) and fenced code blocks (T224) themselves.
No dependency may be added (ADR-0014).

## Decision

1. **Two passes, hand-written.** `parse_blocks(source) -> Vec<Block>` builds a
   CommonMark-shaped block tree (containers included); `markdown_to_doc` lays
   the tree out. Inline text stays raw in the tree and is turned into
   text-block markup by `inline_markup` at layout time.
2. **The whole mapping** (rows marked T225 keep a flat text layout until T225):

| Markdown | Block | Drawing |
|---|---|---|
| ATX / setext heading | `Heading` | text at `heading_size(level)` |
| paragraph | `Paragraph` | one text block; soft break → space, hard break (2+ trailing spaces, or `\`) → `\n` |
| `**` `*` `_` `__` `` ` `` `~~` | (inline) | passed through as written, drawn by T221 |
| `\` + ASCII punctuation | (inline) | the character; `*` `_` `` ` `` `~` `$` stay escaped (`\*`) so the text block shows them plain; `\\` → `\`; `\` before anything else stays |
| entity | (inline) | `&amp;` `&lt;` `&gt;` `&quot;` `&apos;` `&nbsp;` (→ plain space), `&#N;`, `&#xH;`; a result in `*_`~$` is written escaped; unknown or invalid (0, surrogate, > U+10FFFF) entities stay as written |
| code span, `$…$` | (inline) | copied byte for byte (no escapes, entities or tag removal inside) |
| HTML tag | (inline) | removed, text kept (as before); HTML comments are skipped |
| fenced code | `Code` | `fence + info`, content lines, `fence` (fence = opening run as written; info trimmed; unclosed → closed at the end) |
| indented code | `Code` | as fenced with fence `` ``` `` and no info |
| `$$` … `$$` | `Math` | `$tex$` text block (as before) |
| `---` `***` `___` | `ThematicBreak` | page break; on the last page a horizontal `Line` |
| blockquote | `Quote` | (T225) inner blocks laid out as top-level blocks |
| list, task item | `List` / `ListItem` | (T225) one text block, one line per item |
| table | `Table` | (T225) one text block, one line per row, cells joined by ` \| ` |
| link reference definition | `LinkDefinition` | nothing (kept for T225's reference links) |

3. **Rule past the last page.** A thematic break on the last page with
   content draws `Line { a: (MARGIN_X, y + RULE_GAP), b: (MARGIN_X +
   RULE_LENGTH, y + RULE_GAP) }` in `ColorId::INK`, width 2, then moves `y`
   down by `2 * RULE_GAP`. `RULE_GAP = 7.0`, `RULE_LENGTH = 640.0`.

## Consequences

- Markdown that relied on soft breaks keeping their line (poems, addresses)
  now joins into one line, as every Markdown renderer does; two trailing
  spaces keep the line.
- `strip_inline` goes; nothing outside `markdown.rs` used it.
- T225 only changes the layout of the T225 rows and `inline_markup` for links
  and images; the tree does not change.
