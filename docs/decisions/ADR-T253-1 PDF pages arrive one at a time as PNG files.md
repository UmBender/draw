---
id: ADR-T253-1
title: PDF pages arrive one at a time as PNG files
status: accepted
kind: decision
date: 2026-12-23
task: T253
builds_on: [ADR-0014, ADR-T229-1, ADR-T242-1, ADR-T252-1]
amends: [ADR-T242-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, storage, ui]
---

# ADR-T253-1 PDF pages arrive one at a time as PNG files

## Context

`L1` of [[Tablet flows proposal]] needs the pages of a PDF as images. Android
draws them itself with `PdfRenderer`, which wants a file it can seek in, opens
one page at a time, and is not safe to use from several threads. The person
first picks the document, then sees previews of all its pages, then waits for
the large images while already writing on the first.

[[ADR-T242-1 Files leave the app through one request at a time]] (decision 10)
kept `SafQueue` for this. It would only give Rust a `content://` address, which
Rust cannot read.

## Decision

1. **Four methods of `Platform`**: `open_pdf`, `request_pdf_page`, `poll_pdf`
   and `close_pdf`, which refuse or do nothing by default. The state is
   `PdfRequests` in `android/pdf.rs`, pure and compiled on every system.
2. **One document at a time.** A second `open_pdf` is refused with `Busy` until
   the first is closed. An opening that is cancelled or fails closes itself.
   Ids are unique in the process, as in ADR-T242-1.
3. **The queue is in Rust.** Java holds at most one page job, so cancelling is
   emptying a queue. Large pages go before previews that still wait; otherwise
   the order is that of the requests.
4. **Rust chooses size and place, Java draws.** The opening answers with the
   name and the size of every page in points. Rust computes the pixels: previews
   240 wide, pages at 200 dpi, no side over 4096. It passes the path of the PNG,
   `<root>/cache/pdf/<doc>/<page>-<preview or page>.png`.
5. **Files.** Java copies the document to `<root>/cache/pdf/<doc>/document.pdf`.
   Rust owns the folder: it empties `cache/pdf` before an opening and removes
   the folder at the close, and once more if a page arrives after the close.
6. **One Java callback**, `nativePdfResult(long doc, int outcome, String text)`.
   It answers the opening, and after that the one page in progress.
7. **Failures are named in Rust**: `Password`, `Damaged` or `Other(reason)`. Java
   sends only the code. A page that cannot be drawn fails alone; the document
   stays open.
8. **`PdfBridge.java`** has the picker and a worker thread of its own. Only that
   thread touches the renderer.
9. **Desktop stand-in.** `shell::pdf_source::PdfSource` asks the platform first.
   When the platform answers `Unsupported`, it serves the PNG files of
   `<files folder>/pdf-pages` through the same `PdfRequests`.
10. This amends decision 10 of ADR-T242-1: `SafQueue` is not used for PDF. It
    stays for [[T258 Photos and the camera]] to use or remove.

## Alternatives considered

- **`SafQueue` and a file descriptor for Rust** — Rust has no PDF reader, so
  the descriptor would go back to Java.
- **All jobs in the Java executor** — cancelling needs a second protocol, and a
  late preview would hold back the first page to write on.
- **An id for each page request** — document, page and scale already name it.
- **Pixels over JNI** — up to 64 MB a page in both heaps; the drawing stores a
  PNG anyway.
- **An array of sizes over JNI** — more slots of the JNI table, against lines of
  text through the callback shape that exists.
- **The worker of `FileBridge`** — an export would wait for a page.
- **An option or variable for the stand-in folder** — a public flag for a test
  aid; a fixed folder is enough.

## Consequences

- No crate, no permission, no new `unsafe` pattern.
- Reading the size of every page makes opening a long PDF slower, off the
  frame; in return the chooser knows the shape of each page before its preview.
- The large pages of a document stay in the cache until it is closed.
- Checking a PNG decodes it ([[ADR-T252-1 Page images are decoded near the current page]]),
  so T254 has to turn a page file into a background off the frame.
- If Android destroys the activity while a PDF is open, the document is lost, as
  a file request is in ADR-T242-1.
- The stand-in gives the original PNG for a preview too: the interface must fit
  an image to its box and not trust its size.

## Rollback plan

A new ADR reverting this one plus `git revert` of the T253 commits. Nothing
depends on it until T254.
