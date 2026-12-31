---
title: PDF lists
task: "[[T254 Solve a list in PDF]]"
adrs: ["[[ADR-T254-1 PDF pages join a drawing without an undo step]]", "[[ADR-T233-1 PDFium draws the PDF pages of the desktop behind a feature]]"]
tutorial: ""
shortcuts: []
tags: [feature, android, desktop]
---

# PDF lists

## What it does

A PDF of exercises opens as pages to write on. Each PDF page becomes a page of a
drawing: a locked background in dark paper, with free space around it for the
working. Android has it in the tablet interface; Linux and Windows have it in a
build with the `pdf` feature.

## How to use

| Action | Gesture |
|--------|---------|
| Open a PDF into a new drawing | *Open PDF* on the Drawings screen |
| Add PDF pages to the open drawing | *Add PDF pages* in the drawing menu |
| Choose pages | tap a preview to tick or untick it; *All*, *None* |
| Choose where they go | *New drawing* or *This drawing* |
| Confirm | *Create drawing* or *Add after page N* |
| Leave the chooser | *Cancel* or Back |
| Stop an import | *Stop* in the progress message |
| Change the paper | *Dark paper* and *On all pages* in the Pages panel |

All pages start ticked. A new drawing takes the name of the file, numbered if
the name is taken. *This drawing* adds the pages after the current one, and uses
the current page when it is blank.

The pages arrive in order, and the first can be written on while the others
load. *Stop* keeps the pages that arrived.

## On Linux and Windows

The `pdf` feature is off by default, and the packages do not ship the PDFium
library.

1. Build with `cargo build --release --features pdf`.
2. Put `libpdfium.so` (`pdfium.dll` on Windows) beside the `draw` executable, or
   install it where the system looks for libraries. `bash scripts/pdfium.sh`
   downloads the version the tests use into `target/pdfium/`.
3. Run `draw file.pdf`. This is the only way to open a PDF on the desktop.

The same chooser opens, with the tablet interface on or off, and takes the mouse.
With the tablet interface the chosen pages become a new drawing; without it they
go to the blank drawing of the start. `Ctrl+S` never writes over the PDF.
`--recover` and `--background` are refused with a PDF. A build without the
feature says that it cannot open PDF files and starts blank; with `--detach` it
ends with code 1.

## How it works

On the desktop `PdfSource` sends the same requests to `src/shell/pdfium.rs`,
where one worker thread owns the PDFium library and the open document
([[ADR-T233-1 PDFium draws the PDF pages of the desktop behind a feature]]). The
pages are PNG files in the temporary folder, removed when the document closes.

`src/shell/pdf_chooser.rs` holds the flow as a plain value (`PdfFlow`: idle,
opening, choosing, importing), the chooser's layout and drawing, and the camera
of a new PDF page. `PdfDesk`, owned by the main loop, does the rest: it talks to
the picker and the renderer of Android
([[ADR-T253-1 PDF pages arrive one at a time as PNG files]]) and runs one worker
thread that reads and checks the page files.

A page is added by `Editor::insert_image_page` or `Editor::fill_blank_page`,
which keep the page shown, the camera, the gesture and the history
([[ADR-T254-1 PDF pages join a drawing without an undo step]]). A page waits
while a gesture or a text edit is open. Each image keeps its source (file name
and page number), so the next page goes after the last one even if it was moved
meanwhile.

In landscape the page is at the left, with room for the working beside it. In
portrait it fills the width.

A book of hundreds of pages never holds the app
([[ADR-T274-1 A book of many pages never holds the loop]]): pages are written as
grey PNG files when they have no colour, a drawing opens without decoding its
pages, and a long save goes on while the drawings screen shows.

## Limits

- A change in a large drawing is written up to 30 s later, or when draw is left.
- On Linux and Windows: only with the `pdf` feature and the PDFium library, and
  only as `draw file.pdf`.
- A desktop process that ends with a PDF open leaves its page files in the
  temporary folder.
- Adding PDF pages is not an undo step, and it empties the undo of page
  operations. Delete unwanted pages in the Pages panel.
- A drawing has 500 pages at most: the first chosen pages that fit go in, and a
  message gives both numbers.
- One PDF at a time. No password dialog.
- A page that cannot be read is skipped and named in the last message.
- Opening another drawing, creating one or deleting the open one stops the
  import.
- An annotated PDF cannot be exported.
