---
id: T233
title: PDF pages as backgrounds
status: ready
wave: 150
branch: task/T233-pdf-pages-as-backgrounds
depends_on: [T228, T227, T254]
adrs: []
feature: ""
tutorial: ""
tags: [task, pdf, desktop]
---

# T233 PDF pages as backgrounds

## Goal

On Linux and Windows, `draw file.pdf` opens the page chooser and the chosen pages become
backgrounds, as on Android ([[T253 PDF pages from Android]], [[T254 Solve a list in PDF]]).
Behind the `pdf` feature, off by default.

## Known facts (2026-12-30)

- **The owner chose pdfium** through the `pdfium-render` crate, which loads a prebuilt library at run time. MuPDF is AGPL and draw is MIT, so it is out.
- Tried on 2026-12-30: `pdfium-render` 0.9.8 with `default-features = false, features = ["pdfium_latest", "thread_safe"]` builds in 8 s under a 1 GiB cap. Without a `pdfium_*` feature it does not compile. It rendered an A4 page at 200 dpi (1654 x 2341) with `libpdfium.so` of `bblanchon/pdfium-binaries`, release `chromium/8244`.
- That library is 8.3 MB unpacked. SHA-256 of the archives: `pdfium-linux-x64.tgz` `ad5d71bf468039425f6022ddcb1e4e30059dba4f5b72c65a22cd1f9b4d9aff44`, `pdfium-win-x64.tgz` `10b05c6add7e0cdc5d675321b794215356c3ec48bff410c673d62a83538b798b`.
- `PdfSource` (`src/shell/pdf_source.rs`) asks the platform, then serves the PNG files of a stand-in folder ([[ADR-T253-1 PDF pages arrive one at a time as PNG files]]). The desktop has no file picker.
- `tests/deps.rs` lists the crates allowed, `tests/no_draw_env.rs` forbids `DRAW_` variables, and `scripts/check.sh` does not build the `pdf` feature today.
- Rules that hold: no new crate in a default build ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the file format promise ([[ADR-T108-1 The draw file format and its promise]]), the redraw budgets ([[ADR-T24-5 Redraw budgets]]), the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step names the types and may rename or add tests; it may not drop a criterion.

- **AC-1** — **Feature.** The `pdf` feature brings `pdfium-render`, pinned. A default build has no new crate; an ADR amends ADR-0014.
  *Test:* `tests/deps.rs` `pdfium_is_only_behind_the_pdf_feature`
- **AC-2** — **Open.** `draw file.pdf` goes to the page chooser, and the chosen pages become backgrounds of a new drawing. `Ctrl+S` never writes over the PDF. A build without the feature says that it cannot open PDFs.
  *Test:* `shell::options::tests::pdf_argument_is_a_document_to_choose_from`, `shell::file::tests::pdf_without_the_feature_is_refused`
- **AC-3** — **Pages.** The pages come through `PdfSource` with the sizes and the order of ADR-T253-1, rendered on a worker thread.
  *Test:* `shell::pdfium::tests::pages_come_as_png_at_the_asked_size`
- **AC-4** — **Library.** It is looked for beside the executable and then in the system. When it is missing, a message says what to install and nothing crashes.
  *Test:* `shell::pdfium::tests::missing_library_is_a_message`
- **AC-5** — **Bad files.** A PDF with a password, a damaged one or one without pages gives the failures of ADR-T253-1.
  *Test:* `shell::pdfium::tests::bad_pdfs_are_named`
- **AC-6** — **Gates.** `scripts/check.sh` and CI also lint and test the feature. `scripts/pdfium.sh` downloads the library to `target/pdfium/` and checks its SHA-256; a test that needs the library says that it was skipped when it is not there.
  *Test:* `tests/ci.rs` `pdf_feature_is_in_the_gates`

## Out of scope

- Shipping the library in the packages, and turning the feature on by default.
- Editing the PDF; saving annotations back into it; Android.

## Files owned

- `src/shell/pdfium.rs` (new), `src/shell/mod.rs` (module line)
- `src/shell/pdf_source.rs`, `src/shell/pdf_chooser.rs`
- `src/shell/options.rs`, `src/shell/file.rs`, `src/main.rs`, `src/shell/app.rs` (wiring)
- `Cargo.toml`, `Cargo.lock`
- `tests/deps.rs`, `tests/ci.rs`
- `scripts/check.sh`, `scripts/pdfium.sh` (new), `.github/workflows/ci.yml`
- `docs/features/PDF lists.md`
- the ADR this task writes

## Subtasks (one commit each)

- [ ] spec — `docs(T233): …`
- [ ] tests — `test(T233): …`
- [ ] models — `feat(T233): …`
- [ ] behaviour — `feat(T233): …`
- [ ] quality — `chore(T233): …`
- [ ] docs — `docs(T233): …`

## Learning path

Settled in the spec step.

## Log

- 2026-12-22 — Reduced to the desktop; the Android library and `packaging/android/` leave the scope.
- 2026-12-30 — The owner chose pdfium; the draft became criteria.
