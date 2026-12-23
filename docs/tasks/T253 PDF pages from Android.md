---
id: T253
title: PDF pages from Android
status: todo
wave: 123
branch: task/T253-pdf-pages-from-android
depends_on: [T252]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T253 PDF pages from Android

## Goal

draw can ask Android for the pages of a PDF as images, without a PDF library. This task builds the bridge; the interface comes in [[T254 Solve a list in PDF]].

Idea `L1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- `android.graphics.pdf.PdfRenderer` (API 21) needs a seekable file descriptor and opens one page at a time: copy the document to the cache first.
- Follow the request and result shape of [[T242 Files out of the app on Android]].
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Choosing.** A request opens Android's file picker for PDF and returns the name and the number of pages.
  *Test:* `android::pdf::tests::open_result_has_name_and_pages`
- **AC-2** — **Pages.** Pages are asked one by one with a target size and arrive as PNG files in the cache, through `PdfRenderer` on one worker thread. White paper, not transparent.
  *Test:* `android_pdf_renders_on_one_worker_thread` (tests/android.rs)
- **AC-3** — **Sizes.** Previews are 240 px wide; pages are drawn at 200 dpi, at most 4096 px a side.
  *Test:* `android::pdf::tests::page_size_respects_the_limit`
- **AC-4** — **Cancel.** Closing the document cancels what is queued, closes the renderer and removes the temporary files.
  *Test:* `android::pdf::tests::close_drops_pending_pages`
- **AC-5** — **Bad files.** A damaged file and one with a password end in a failed result with a reason; never a crash.
  *Test:* `android::pdf::tests::failures_have_a_reason`
- **AC-6** — **Desktop.** `--tablet-ui` on the desktop has a stand-in that serves a folder of PNG files as a PDF, so that the interface can be tested.
  *Test:* `shell::pdf_source::tests::folder_stands_in_for_a_pdf`

## Out of scope

- Opening passwords (Android 15 only). PDF on the desktop: [[T233 PDF pages as backgrounds]].

## Files owned

- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/` (`pdf.rs`, new)
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `tests/android.rs`
- `src/shell/pdf_source.rs` (new)
- `src/shell/mod.rs` (module line)
- `crates/draw-sys/tests/unsafe_refs.rs` (if the check needs it)

## Subtasks (one commit each)

- [ ] spec — `docs(T253): …`
- [ ] tests — `test(T253): …`
- [ ] models — `feat(T253): …`
- [ ] behaviour — `feat(T253): …`
- [ ] quality — `chore(T253): …`
- [ ] docs — `docs(T253): …`

## Learning path

Settled in the spec step.

## Log
