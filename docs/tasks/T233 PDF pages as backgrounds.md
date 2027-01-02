---
id: T233
title: PDF pages as backgrounds
status: done
wave: 150
branch: task/T233-pdf-pages-as-backgrounds
depends_on: [T228, T227, T254]
adrs: [ADR-T233-1]
feature: "[[PDF lists]]"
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

  *Tests:* `shell::options::tests::pdf_argument_is_a_document_to_choose_from`, `shell::options::tests::pdf_argument_refuses_background_and_recover`, `shell::file::tests::pdf_without_the_feature_is_refused` (default build), `shell::file::tests::pdf_with_the_feature_is_checked` (feature), `shell::pdf_chooser::tests::pdf_pages_go_to_the_open_drawing_without_a_store`, `shell::pdf_chooser::tests::pdf_path_without_the_feature_is_a_message` (default build), `shell::app::tests::pdf_argument_keeps_the_save_target_empty`, `shell::app::tests::pdf_chooser_and_messages_show_without_the_tablet_interface`, `shell::app::tests::pdf_message_takes_the_press_without_the_tablet_interface`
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
- `app.rs`: `StartupInputs` gets `pdf`; a PDF counts as a file in the test for the last drawing. `run` calls `check_pdf`, reports its error, or calls `PdfDesk::open_path` once before the first turn. With the tablet interface off:
  - `TabletShell` gets `pub fn say_pdf(&mut self, message: Message, now: Instant)`, which shows the message always. Every `shell.say` of `pdf_chooser.rs`, `fail` included, becomes `say_pdf`. `say` keeps doing nothing on the desktop (`desktop_shows_no_message`).
  - `draw_overlay`: while `PdfFlow::Choosing`, only `pdf_chooser::draw`, no toolbar and no palette; then the message, if there is one, with the code of `draw_tablet_chrome`.
  - `dispatch_with_shell`: before `dispatch`, a left press goes to `tap_message`, then every event but `Resize` goes to an open chooser, with the code the tablet interface has.
- `main.rs`: `--detach` checks `options.pdf` with `check_pdf`; the usage line of `--help` reads `[FILE.draw | IMAGE.png | FILE.pdf]`.

## Out of scope

- Shipping the library in the packages, and turning the feature on by default.
- Editing the PDF; saving annotations back into it; Android.

## Files owned

- `src/shell/pdfium.rs` (new), `src/shell/mod.rs` (module line)
- `src/shell/pdf_source.rs`, `src/shell/pdf_chooser.rs`
- `src/shell/options.rs`, `src/shell/file.rs`, `src/main.rs`, `src/shell/app.rs` (wiring)
- `Cargo.toml`, `Cargo.lock`
- `tests/deps.rs`, `tests/ci.rs`, `tests/android.rs` (the `pdf` feature line)
- `scripts/check.sh`, `scripts/check.ps1`, `scripts/pdfium.sh` (new), `.github/workflows/ci.yml`
- `docs/features/PDF lists.md`
- the ADR this task writes

## Subtasks (one commit each)

- [x] spec — `docs(T233): …`
- [x] tests — `test(T233): …`
- [x] models — `feat(T233): …`
- [x] behaviour — `feat(T233): …`
- [x] quality — `chore(T233): …`
- [x] docs — `docs(T233): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-22 — Reduced to the desktop; the Android library and `packaging/android/` leave the scope.
- 2026-12-30 — The owner chose pdfium; the draft became criteria.
- 2026-12-31 — Spec written, with ADR-T233-1. `scripts/check.ps1` joins *Files owned*, because `check_ps1_and_check_sh_run_the_same_gates` keeps the two scripts equal.
- 2026-12-31 — UNATTENDED CHOICE: `draw file.pdf` is the only way in, the feature is off, the packages do not ship the library, and one worker thread owns it (defaults of the plan).
- 2026-12-31 — UNATTENDED CHOICE: without a drawing store the pages go to the open drawing, because `new_drawing` in `pdf_chooser.rs` refuses to work without one.
- 2026-12-31 — UNATTENDED CHOICE: a PDF with `--recover` or `--background` is refused; the page images live in the temporary folder.
- 2026-12-31 — Tests step, not committed yet. Written, never compiled: `pdfium.rs`, `pdf_source.rs`, `pdf_chooser.rs`, `options.rs`, `file.rs`. Left: the module line in `mod.rs`; `app.rs` (`pdf_argument_keeps_the_save_target_empty` through `open_drawing`, also with a `last-drawing` in the state folder; a test of `draw_overlay` that the chooser and the messages show with the tablet interface off: today only `draw_tablet_chrome` draws them); `deps.rs`; `ci.rs` (`GATES` is fmt, clippy x3, test x2, doc, test; the literal lists and `steps[3]` move too).
- 2026-12-31 — For the tests step: `GATES` in `tests/ci.rs` and `runtime_allowed` in `tests/deps.rs` change with AC-6 and AC-1. Tests that draw with the library use `target/pdfium/`. Not checked yet: that the frame draws the chooser and the messages with the tablet interface off (`app.rs`, near `pdf_chooser::draw`), and the function names of `pdfium-render`, whose source could not be read with the allowed commands.
- 2026-12-31 — Tests step done; it replaces what the two lines above call left. The default build of the library tests fails only for the names of *Types and signatures*. Never compiled: `pdfium.rs` and `pdf_with_the_feature_is_checked`, which need the crate. Not run: `tests/ci.rs`, `tests/deps.rs`, `tests/android.rs`.
- 2026-12-31 — Existing tests changed on purpose: `GATES` and the step lists of `tests/ci.rs` (two more gates), `runtime_allowed` of `tests/deps.rs`, and `cargo_toml_declares_pdf_feature_off_by_default` of `tests/android.rs`, which pinned `pdf = []`.
- 2026-12-31 — UNATTENDED CHOICE: `TabletShell::say` stays silent on the desktop, so the messages of a PDF have their own `say_pdf`.
- 2026-12-31 — Models step done: the crate, the types and the signatures, with `todo!()` bodies. Both configurations of the library tests compile. Left for behaviour: the bodies, and the wiring of `app.rs` and `main.rs`.
- 2026-12-31 — Behaviour step done, with the gates and `scripts/pdfium.sh` of AC-6. UNATTENDED CHOICE: `pdfium.rs` expects `clippy::format_collect` and `clippy::verbose_bit_mask` in test builds, for two lines of the committed tests, which stay as they are.
- 2026-12-31 — Not verified: the run of the batch may not execute `scripts/pdfium.sh`, so the script never ran and no test rendered with PDFium (they print `skipped:`). By hand: `bash scripts/pdfium.sh`, then `cargo test -p draw --features pdf --lib -- pdf`, then `cargo run --features pdf -- file.pdf` with the library beside the executable.
- 2026-12-31 — Quality step done: `scripts/check.sh` and `scripts/android.sh check` pass. The library is in `target/pdfium/`, and the 35 PDF tests of the library ran with it, none `skipped:`; this replaces what the line above says about rendering. `bash -n scripts/pdfium.sh` passes; the script itself was not run. The lint and tests of the feature on Windows are left to CI.
- 2026-12-31 — Docs step done: [[PDF lists]] covers the desktop, and `scripts/check.sh` passes with the two PDF gates. No tutorial. For the integrator: the last *Limits* line of [[Touch interface]] (outside *Files owned*) still points here for picking PDF pages in the **Pages** panel, which this task does not add. By hand: a real PDF on Linux, and on Windows with `pdfium.dll` beside the executable.
- 2027-01-01 — Fix: the Windows CI job failed in `clippy-pdf`, because the line that
  needs `clippy::verbose_bit_mask` is only built on Unix. The expectation is now only
  for Unix. Reproduced and checked from Linux with the Windows target.
