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

`draw --from-md notes.md [out.draw]` converts Markdown notes (headings,
`$...$` / `$$...$$` TeX, `---` page breaks) into a `.draw` file you can
open directly.
