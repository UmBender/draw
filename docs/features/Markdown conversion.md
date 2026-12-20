---
title: Markdown conversion
task: "[[T222 Full Markdown in the converter]]"
adrs: ["[[ADR-T222-1 Markdown blocks to shapes]]"]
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
| `---`, `***`, `___` | the next page; on the sixth page, a horizontal line |
| HTML tags and comments | tags removed and their text kept; comments dropped |

A thematic break on a page that is still empty does nothing.

## Not drawn yet

These are read as blocks but stay plain text until
[[T225 Markdown containers, links, images and tables in the converter]]:

- blockquotes show only their contents;
- a list is one block, one line per item (`- `, `1. `, `[x] `);
- a table is one block, one line per row, cells separated by ` | `;
- a link shows its text and an image its alt text; reference definitions are
  left out.

## Limits

- Text is not wrapped, so a long paragraph is one long line. End a line with
  two spaces or `\` to keep a break.
- Named entities other than `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;` and
  `&nbsp;` stay as written.
- Indented code that holds a ` ``` ` line closes the drawn block early.
- Containers nest up to 16 levels; deeper markers stay text.
- No footnotes, alerts, bare-URL autolinks or syntax highlighting, and image
  files are not loaded.
