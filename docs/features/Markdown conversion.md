---
title: Markdown conversion
task: "[[T222 Full Markdown in the converter]]"
adrs: ["[[ADR-T222-1 Markdown blocks to shapes]]", "[[ADR-T225-1 Markdown containers to shapes]]"]
tutorial: ""
shortcuts: []
tags: [feature]
---

# Markdown conversion

## What it does

`draw --from-md notes.md [out.draw]` turns Markdown notes into a drawing, top
to bottom, and exits. Without `out.draw` the file is written next to the
input, with the `.draw` extension. Open it with `draw out.draw`.

## What you get

| Markdown | In the drawing |
|----------|----------------|
| `#` headings and `===` / `---` underlined headings | text at six sizes |
| paragraph | one text block; its lines are joined with a space |
| two trailing spaces, or `\`, at the end of a line | a new line in the same block |
| `**bold**`, `*italic*`, `` `code` ``, `~~struck~~` | drawn styled ([[Text blocks]]) |
| `\*`, `\#`, `&amp;`, `&#x41;` | the character itself |
| fenced or indented code | a code block, lines exactly as written |
| `$…$`, `$$…$$` | TeX ([[TeX formulas]]) |
| `>` blockquotes, nested too | their blocks indented beside a vertical line |
| `-` / `*` / `+` and `1.` lists | one text block, `•` `◦` `▪` or numbers, indented by level |
| `- [ ]`, `- [x]` task items | `□` and `■` |
| `[text](url)`, reference links, `<url>` | `text (url)`, the address drawn as code |
| `![alt](file)` | a rectangle with the alt text and the file name, below its block |
| GFM tables | a grid with the header row filled |
| `---`, `***`, `___` | the next page; on the sixth page, or inside a quote or a list, a horizontal line |
| HTML tags and comments | tags removed and their text kept; comments dropped |

A thematic break on a page that is still empty does nothing.

Code, quotes, tables, rules and images inside a list item are drawn as their
own shapes to the right of the list, and the list goes on below them.

## Limits

- Text is not wrapped, so a long paragraph is one long line. End a line with
  two spaces or `\` to keep a break.
- A wide table is not wrapped. A table with more than 64 rows or columns stays
  text, one line per row.
- An image in a table cell is only its alt text. Image files are not loaded.
- A link title is dropped.
- Named entities other than `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;` and
  `&nbsp;` stay as written.
- Indented code that holds a ` ``` ` line closes the drawn block early.
- Containers nest up to 16 levels; deeper markers stay text.
- No footnotes, alerts, bare-URL autolinks or syntax highlighting.
