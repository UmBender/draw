---
title: PDF lists
task: "[[T254 Solve a list in PDF]]"
adrs: ["[[ADR-T254-1 PDF pages join a drawing without an undo step]]"]
tutorial: ""
shortcuts: []
tags: [feature, android]
---

# PDF lists

## What it does

In the tablet interface, a PDF of exercises opens as pages to write on. Each PDF
page becomes a page of a drawing: a locked background in dark paper, with free
space around it for the working.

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

## How it works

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
- Android only: the other platforms cannot open a PDF.
- Adding PDF pages is not an undo step, and it empties the undo of page
  operations. Delete unwanted pages in the Pages panel.
- A drawing has 500 pages at most: the first chosen pages that fit go in, and a
  message gives both numbers.
- One PDF at a time. No password dialog.
- A page that cannot be read is skipped and named in the last message.
- Opening another drawing, creating one or deleting the open one stops the
  import.
- An annotated PDF cannot be exported.
