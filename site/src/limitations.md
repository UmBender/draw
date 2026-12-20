# Limitations

- Files are optional: `Ctrl+S` writes every page to `draw file.draw` (the
  file named on the command line) or to
  `~/Documents/draw/draw-<date>-<time>.draw` (the documents folder of
  `xdg-user-dirs`, so `~/Documentos/draw` on a Portuguese desktop), and
  `draw file.draw` opens it; `draw --from-md notes.md [out.draw]` converts
  Markdown notes into a `.draw` file ([what it keeps](recipes.md#turning-markdown-notes-into-a-drawing)). A missing file starts empty and the first
  `Ctrl+S` creates it. There is no file dialog, no undo history in the
  file, and files from newer versions or damaged ones are refused (never
  overwritten). Later versions keep reading today's files. `Ctrl+E`
  exports the view to a PNG and `Ctrl+Shift+E` the whole drawing to an
  SVG. Besides that there is an autosave
  for crashes: `draw --recover` brings back the last one, and
  `draw --recover prev` the one before. It is written at most every 30 s,
  on input after a change, to the state directory
  (`~/.local/state/draw/`), and only works with the same version of draw.
- Text is one monospaced font with no wrapping; styling is limited to
  [Markdown marks and code blocks](text-and-formulas.md). No IME input.
- A wide table converted from Markdown is not wrapped: its grid is as wide as
  its cells need. A table with more than 64 rows or columns stays text.
- Shortcuts cannot be remapped.
