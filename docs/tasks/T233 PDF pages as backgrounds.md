---
id: T233
title: PDF pages as backgrounds
status: in-progress
wave: 150
branch: task/T233-pdf-pages-as-backgrounds
depends_on: [T228, T227, T254]
adrs: [ADR-T233-1]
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

Decisions: [[ADR-T233-1 PDFium draws the PDF pages of the desktop behind a feature]].

- **AC-1** — **Feature.** `Cargo.toml` has `pdf = ["dep:pdfium-render"]`, `default = []` and, in `[dependencies]`, `pdfium-render = { version = "=0.9.8", optional = true, default-features = false, features = ["pdfium_latest", "thread_safe"] }`. A default build has no new crate.
  *Test:* `tests/deps.rs` `pdfium_is_only_behind_the_pdf_feature`
- **AC-2** — **Open.** `draw file.pdf` (any case of the extension) goes to the page chooser, and the chosen pages become backgrounds of a new drawing.
  - The argument goes to `Options::pdf` and `Options::file` stays `None`, so `Ctrl+S` never writes over the PDF. With `--from-md` the second word stays the output file, as today.
  - `--background` or `--recover` with a PDF is refused, with a text that names the flag and says "PDF".
  - A build without the feature says `<path> not opened: this build of draw cannot open PDF files` on the terminal and in the log, and starts blank. With `--detach` it says so and ends with code 1, as for other bad files.
  - Without a store (desktop interface) the pages go to the open drawing; with one, to a new drawing as in T254. The chooser and its messages are drawn and take input with the tablet interface off.

  *Tests:* `shell::options::tests::pdf_argument_is_a_document_to_choose_from`, `shell::options::tests::pdf_argument_refuses_background_and_recover`, `shell::file::tests::pdf_without_the_feature_is_refused` (default build), `shell::file::tests::pdf_with_the_feature_is_checked` (feature), `shell::pdf_chooser::tests::pdf_pages_go_to_the_open_drawing_without_a_store`, `shell::app::tests::pdf_argument_keeps_the_save_target_empty`
- **AC-3** — **Pages.** The pages come through `PdfSource` with the sizes and the order of ADR-T253-1, rendered on a worker thread: previews 240 wide, pages at 200 dpi, large pages before previews that wait, on white. `Opened` has the file name of the PDF. Closing removes the folder of the document and leaves the PDF as it was.
  *Tests:* `shell::pdfium::tests::pages_come_as_png_at_the_asked_size`, `shell::pdf_source::tests::pdf_file_without_the_feature_is_unsupported` (default build)
- **AC-4** — **Library.** `library_candidates` gives the full path beside the executable and then the bare name. When none loads, the opening fails with `missing_library_text()`, which names the library file, and a later opening with the right place works.
  *Tests:* `shell::pdfium::tests::library_is_looked_for_beside_the_executable_first`, `shell::pdfium::tests::missing_library_is_a_message`
- **AC-5** — **Bad files.** A PDF with a password is `Password`; a damaged one, a text file with the name of a PDF and one without pages are `Damaged`; a missing file is `Other` with its path. Another PDF opens after each.
  *Test:* `shell::pdfium::tests::bad_pdfs_are_named`
- **AC-6** — **Gates.** `scripts/check.sh` and `scripts/check.ps1` have two more gates, with these names and commands, `clippy-pdf` after the other clippy gates and `tests-pdf` after `tests`:
  - `clippy-pdf`: `cargo clippy -p draw --features pdf --all-targets -- -D warnings`
  - `tests-pdf`: `cargo test -p draw --features pdf --lib -- pdf`

  The jobs `gates` and `windows` of `ci.yml` run `bash scripts/pdfium.sh` before the gates. That script downloads the archive of *Known facts* for its system, checks its SHA-256 and leaves only the library in `target/pdfium/`; it does nothing when the library is there. A test that needs the library prints `skipped: no PDFium library in target/pdfium` when it is not there.
  *Tests:* `tests/ci.rs` `pdf_feature_is_in_the_gates`, `pdfium_script_checks_the_sha256`

### Types and signatures

`src/shell/pdfium.rs`, compiled with the feature only (`#[cfg(feature = "pdf")] pub mod pdfium;`):

```rust
/// `libpdfium.so`, or `pdfium.dll` on Windows.
pub const LIBRARY_NAME: &str;
/// `exe_dir/LIBRARY_NAME` when there is a folder, then `LIBRARY_NAME`.
pub fn library_candidates(exe_dir: Option<&Path>) -> Vec<PathBuf>;
/// What to install, naming `LIBRARY_NAME`.
pub fn missing_library_text() -> String;
/// What the worker thread answers.
pub enum PdfAnswer {
    Opened { doc: PdfId, open: PdfOpen },
    Page { doc: PdfId, page: Result<PathBuf, PdfFailure> },
}
/// One user of the worker thread of the process.
pub struct PdfWorker { /* candidates, sender, receiver */ }
impl PdfWorker {
    pub fn new(candidates: Vec<PathBuf>) -> Self;
    pub fn open(&self, doc: PdfId, path: PathBuf);
    pub fn draw(&self, job: PdfJob);
    pub fn close(&self, doc: PdfId);
    pub fn poll(&self) -> Option<PdfAnswer>; // never waits
}
```

The thread starts with the first `open`. If it cannot start, `poll` answers `Failed(Other(..))`.

Other files:

- `file.rs`: `pub fn is_pdf_path(path: &Path) -> bool`; `pub fn check_pdf(path: &Path) -> Result<(), String>` (the refusal without the feature; with it, `Ok` when the file can be opened for reading, else `<path> not opened: <error>`).
- `options.rs`: `pub pdf: Option<PathBuf>` in `Options`.
- `pdf_source.rs`: `pub fn open_path(&mut self, path: &Path) -> Result<PdfId, PdfError>`, `Unsupported` without the feature, `Busy` while a document is open. It serves the file through the `requests` that exist; `request_page`, `poll`, `close` and `is_working` cover it, also with no stand-in folder. With the feature, `pub fn with_library(self, candidates: Vec<PathBuf>) -> Self` replaces the places to look in, for tests; the default is `library_candidates` of the folder of `current_exe`.
- `pdf_chooser.rs`: `pub fn open_path(&mut self, shell: &mut TabletShell, path: &Path, now: Instant)` in `PdfDesk`, which starts `PdfFlow::Opening(doc, PdfEntry::Received)` or says `Could not open the PDF: <error>`. `confirm` uses `PdfTarget::ThisDrawing` when `store` is `None`.
- `app.rs`: `StartupInputs` gets `pdf`; a PDF counts as a file in the test for the last drawing. `run` calls `check_pdf`, reports its error, or calls `PdfDesk::open_path` once before the first turn.
- `main.rs`: `--detach` checks `options.pdf` with `check_pdf`; the usage line of `--help` reads `[FILE.draw | IMAGE.png | FILE.pdf]`.

## Out of scope

- Shipping the library in the packages, and turning the feature on by default.
- Editing the PDF; saving annotations back into it; Android.

## Files owned

- `src/shell/pdfium.rs` (new), `src/shell/mod.rs` (module line)
- `src/shell/pdf_source.rs`, `src/shell/pdf_chooser.rs`
- `src/shell/options.rs`, `src/shell/file.rs`, `src/main.rs`, `src/shell/app.rs` (wiring)
- `Cargo.toml`, `Cargo.lock`
- `tests/deps.rs`, `tests/ci.rs`
- `scripts/check.sh`, `scripts/check.ps1`, `scripts/pdfium.sh` (new), `.github/workflows/ci.yml`
- `docs/features/PDF lists.md`
- the ADR this task writes

## Subtasks (one commit each)

- [x] spec — `docs(T233): …`
- [ ] tests — `test(T233): …`
- [ ] models — `feat(T233): …`
- [ ] behaviour — `feat(T233): …`
- [ ] quality — `chore(T233): …`
- [ ] docs — `docs(T233): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-22 — Reduced to the desktop; the Android library and `packaging/android/` leave the scope.
- 2026-12-30 — The owner chose pdfium; the draft became criteria.
- 2026-12-31 — Spec written, with ADR-T233-1. `scripts/check.ps1` joins *Files owned*, because `check_ps1_and_check_sh_run_the_same_gates` keeps the two scripts equal.
- 2026-12-31 — UNATTENDED CHOICE: `draw file.pdf` is the only way in, the feature is off, the packages do not ship the library, and one worker thread owns it (defaults of the plan).
- 2026-12-31 — UNATTENDED CHOICE: without a drawing store the pages go to the open drawing, because `new_drawing` in `pdf_chooser.rs` refuses to work without one.
- 2026-12-31 — UNATTENDED CHOICE: a PDF with `--recover` or `--background` is refused; the page images live in the temporary folder.
- 2026-12-31 — For the tests step: `GATES` in `tests/ci.rs` and `runtime_allowed` in `tests/deps.rs` change with AC-6 and AC-1. Tests that draw with the library use `target/pdfium/`. Not checked yet: that the frame draws the chooser and the messages with the tablet interface off (`app.rs`, near `pdf_chooser::draw`), and the function names of `pdfium-render`, whose source could not be read with the allowed commands.
