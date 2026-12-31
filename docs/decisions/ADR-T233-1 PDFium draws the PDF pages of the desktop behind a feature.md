---
id: ADR-T233-1
title: PDFium draws the PDF pages of the desktop behind a feature
status: accepted
kind: decision
date: 2026-12-31
task: T233
builds_on: [ADR-0014, ADR-T227-1, ADR-T253-1]
amends: [ADR-0014, ADR-T253-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, pdf, desktop, dependencies]
---

# ADR-T233-1 PDFium draws the PDF pages of the desktop behind a feature

## Context

Android draws the pages of a PDF itself ([[ADR-T253-1 PDF pages arrive one at a time as PNG files]]).
Linux and Windows have no such service, and draw has no PDF reader. The owner
chose PDFium. MuPDF is AGPL and draw is MIT.

[[ADR-0014 Minimal dependencies and no unsafe]] allows no new crate without a decision.

## Decision

1. **One optional crate.** `pdfium-render`, pinned to `=0.9.8`, without its default
   features and with `pdfium_latest` and `thread_safe`. Only the feature `pdf` of
   `draw` brings it, and that feature is off by default. This amends ADR-0014: a
   default build still has no new crate.
2. **The library is loaded at run time** and is not in the packages. draw tries
   the file beside its executable, by full path, and then the bare name, which the
   system resolves. When neither loads, a message says what to install.
3. **One worker thread for the process** owns the library and the open document.
   The commands carry the places to look in and the channel for the answers. The
   library stays loaded once it was found.
4. **The same requests.** `PdfSource` keeps `PdfRequests` for a PDF file, so
   sizes, order, one page at a time and the named failures are those of ADR-T253-1.
5. **Files.** The pages are PNG files in `draw-pdf-<process id>/<doc>/` of the
   temporary folder of the system, private to the user. Closing the document
   removes its folder. This amends decision 5 of ADR-T253-1 for the desktop: the
   PDF is read where it is, never copied and never written.
6. **`draw file.pdf` is the only way in.** With no drawing store (the desktop
   interface) the pages go to the drawing that is open, which is blank at the start.

## Alternatives considered

- **MuPDF** — its licence does not fit.
- **On by default, or in the packages** — 8 MB more for something few people use.
- **A thread for each document** — the library would be loaded again and again.
- **`cache/pdf` in the files folder** — two windows would empty each other's pages,
  and on the desktop the person sees that folder.

## Consequences

- The gates build `draw` twice. The second build runs only the tests named `pdf`.
- A process that ends with a PDF open leaves its folder to the cleaning of the
  temporary folder.
- Who wants PDFs on the desktop builds with `--features pdf` and gets the library.

## Rollback plan

A new ADR reverting this one plus `git revert` of the T233 commits. No drawing
file depends on it: the pages are stored as PNG backgrounds.
