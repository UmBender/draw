# Recipes

- **Graph** — `N` on, `C` for nodes, `A` for directed edges (`W` for
  undirected), `X` so edges meet the nodes' outlines.
- **DP table** — `G`, size it with the arrows while dragging, `N` for
  indices, `B` to fill cells, `E` on a fill to clear it.
- **Geometry** — `Shift+G` for the snap grid, `W` and `C` with `Shift` for
  exact angles and circles.
- **Start over** — `Ctrl+Backspace`, then `Shift+N`; `Ctrl+Z` brings it
  all back.

## Turning Markdown notes into a drawing

`draw --from-md notes.md [out.draw]` converts Markdown notes into a `.draw`
file you can open directly. It keeps:

- headings, `#` or underlined, in six sizes;
- paragraphs, with the lines joined; end a line with two spaces or `\` to
  break it;
- `**bold**`, `*italic*`, `` `code` `` and `~~strikethrough~~`;
- fenced and indented code blocks, exactly as written;
- `$...$` / `$$...$$` TeX;
- blockquotes, indented beside a vertical line;
- lists, bulleted or numbered, indented level by level;
- task lists, with `□` for open and `■` for done;
- links, as their text followed by the address: `text (url)`;
- images, as a rectangle holding the alt text and the file name (the file
  itself is not loaded);
- tables, as a grid with the header row filled;
- `---`, `***` or `___` as a page break (a horizontal line on the sixth
  page, or inside a quote or a list).

HTML tags are removed. Text is not wrapped, so a long paragraph is one long
line.
