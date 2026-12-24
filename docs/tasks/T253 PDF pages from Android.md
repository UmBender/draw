---
id: T253
title: PDF pages from Android
status: done
wave: 123
branch: task/T253-pdf-pages-from-android
depends_on: [T252]
adrs: ["[[ADR-T253-1 PDF pages arrive one at a time as PNG files]]"]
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

The design is [[ADR-T253-1 PDF pages arrive one at a time as PNG files]].
Tests under `android::` and `platform::` are in the `draw-sys` crate; the ones
marked (tests/android.rs) read the Java sources with the helpers `java_code`,
`java_method`, `assert_contains_all` and `assert_contains_none`.

- **AC-1** — **Choosing.** A request opens Android's file picker for PDF and returns the name and the number of pages.
  - `android::pdf::tests::open_result_has_name_and_pages` — `PdfInfo::parse` of `"Lista 3.pdf\n595 842\n842 595"` gives the name and two sizes; name with accents and spaces kept; empty name gives `document.pdf`; `0 0`, a negative, a missing or a non-numeric size gives a page of size 0 × 0, which still counts; no page lines gives `None`. After `deliver_open`, `poll` gives `Opened` with the same id, once.
  - `android::pdf::tests::one_document_at_a_time` — a second `begin_open` is `Busy` while opening and while open; accepted after `close`, `abort`, a cancelled and a failed opening; ids differ, also from two `PdfRequests` values; an unknown id delivers nothing.
  - `platform::tests::platform_pdf_defaults_are_no_ops` — `Err(Unsupported)` twice, `None`, and `close_pdf` does nothing.
  - `android_pdf_picker_copies_the_document_to_the_cache` (tests/android.rs) — `PdfBridge.java` uses `ACTION_OPEN_DOCUMENT`, `CATEGORY_OPENABLE` and `application/pdf`; its `onActivityResult` hands the work to `worker.execute(`; `DrawActivity.java` forwards `onActivityResult` to it.
- **AC-2** — **Pages.** Pages are asked one by one with a target size and arrive as PNG files in the cache, through `PdfRenderer` on one worker thread. White paper, not transparent.
  - `android_pdf_renders_on_one_worker_thread` (tests/android.rs) — `newSingleThreadExecutor`; `renderPage` goes through `worker.execute(`; `eraseColor(Color.WHITE)` comes before `.render(`; `ARGB_8888`, `RENDER_MODE_FOR_DISPLAY`, `CompressFormat.PNG` and `recycle()` are there.
  - `android::pdf::tests::pages_are_drawn_one_at_a_time` — `next_page` gives nothing while a page is in progress; requests keep their order, but a `Page` goes before the previews that wait; the same request twice while it waits or is in progress is one job; a page after the last is `NoSuchPage`; a request before the opening ends is `Closed`.
  - `android::tests::pdf_page_files_live_in_the_folder_of_the_document` — `open_pdf` makes `<root>/cache/pdf/<doc>` and removes a leftover; `PageReady` has the path `<doc>/<page>-page.png` or `-preview.png`; no paths, or a folder that cannot be made, is `Write` and leaves nothing open.
- **AC-3** — **Sizes.** Previews are 240 px wide; pages are drawn at 200 dpi, at most 4096 px a side.
  - `android::pdf::tests::page_size_respects_the_limit` — A4 (595 × 842) is 1653 × 2339, and its preview 240 × 340; Letter (612 × 792) is 1700 × 2200; 3000 × 1500 is 4096 × 2048; a strip of 1 × 100000 stays from 1 to 4096 on both sides in both scales; a size of 0 gives `None`.
- **AC-4** — **Cancel.** Closing the document cancels what is queued, closes the renderer and removes the temporary files.
  - `android::pdf::tests::close_drops_pending_pages` — after `close`, `next_page` and `poll` give `None`, also with undelivered events; the page in progress is ignored when it arrives; closing twice, or an old id, answers `false` and leaves a newer document alone.
  - `android::tests::closing_a_pdf_removes_its_files` — the folder is gone, also when a late result comes after a file was written again; a cancelled or failed opening removes it too.
  - `android_pdf_close_frees_the_renderer` (tests/android.rs) — `closePdf` closes the renderer inside `worker.execute(`; `DrawActivity.onDestroy` closes the bridge.
- **AC-5** — **Bad files.** A damaged file and one with a password end in a failed result with a reason; never a crash.
  - `android::pdf::tests::failures_have_a_reason` — codes 2 `Other`, 3 `Password`, 4 `Damaged`; an unknown code is `Other`; `Other` with empty text still has a reason; the three texts differ; every `PdfError` has a text; `Done` with no pages is `Damaged`.
  - `android::pdf::tests::a_failed_page_leaves_the_others` — `PageFailed`, then the next page goes; a page of size 0 gives `PageFailed` with `Damaged` without a job.
  - `android_pdf_reports_failures_by_kind` (tests/android.rs) — `PdfBridge.java` catches `SecurityException` around `new PdfRenderer(` and reports `PASSWORD`, reports `DAMAGED` for `IOException` there, and catches `Exception | OutOfMemoryError`.
- **AC-6** — **Desktop.** `--tablet-ui` on the desktop has a stand-in that serves a folder of PNG files as a PDF, so that the interface can be tested.
  - `shell::pdf_source::tests::folder_stands_in_for_a_pdf` — PNG files in order of name, other files ignored; name `pdf-pages.pdf`; sizes from the PNG header at 200 dpi; one page a `poll`; `PageReady` has the path of the original for both scales; `is_working` until the last one; `close` leaves the folder untouched.
  - `shell::pdf_source::tests::missing_or_empty_folder_fails_with_its_name` — `OpenFailed`, whose reason has the path; a file that is no PNG but is called so fails alone.
  - `shell::pdf_source::tests::platform_goes_before_the_folder` — a platform that takes PDF requests gets all four calls and the folder is not read.

### Types

In `crates/draw-sys/src/android/pdf.rs` (compiled on every system, `pub mod pdf` in `android/mod.rs`):

```rust
pub const PREVIEW_WIDTH: u32 = 240;
pub const PAGE_DPI: f32 = 200.0;
pub const MAX_PAGE_SIDE: u32 = 4096;

pub struct PdfId(u64);                 // Debug, Copy, Eq, Hash; `get() -> u64`; from 1
pub enum PdfScale { Preview, Page }    // Debug, Copy, Eq, Hash
pub struct PdfPageRequest { pub doc: PdfId, pub page: usize, pub scale: PdfScale } // Copy, Eq, Hash; page from 0
impl PdfPageRequest { pub fn file_name(self) -> String } // "<page>-preview.png", "<page>-page.png"

pub struct PdfPageSize { pub width: f32, pub height: f32 } // points; Copy, PartialEq
impl PdfPageSize { pub fn pixels(self, scale: PdfScale) -> Option<(u32, u32)> }

pub struct PdfInfo { pub name: String, pub pages: Vec<PdfPageSize> } // Clone, PartialEq
impl PdfInfo { pub fn parse(text: &str) -> Option<Self> }

pub enum PdfFailure { Password, Damaged, Other(String) } // Display, never empty; Clone, Eq
impl PdfFailure { pub fn from_code(code: i32, text: &str) -> Self }

pub enum PdfOpen { Done(PdfInfo), Cancelled, Failed(PdfFailure) } // Clone, PartialEq
impl PdfOpen { pub fn from_code(code: i32, text: &str) -> Self } // 0 done, 1 cancelled

pub enum PdfEvent {                    // Debug, Clone, PartialEq
    Opened { doc: PdfId, info: PdfInfo },
    OpenCancelled { doc: PdfId },
    OpenFailed { doc: PdfId, failure: PdfFailure },
    PageReady { request: PdfPageRequest, path: PathBuf },
    PageFailed { request: PdfPageRequest, failure: PdfFailure },
}

pub enum PdfError { Unsupported, Busy, Closed, NoSuchPage, Write(String), Launch } // Display + Error, Clone, Eq

pub struct PdfJob { pub request: PdfPageRequest, pub width: u32, pub height: u32 } // Copy, Eq

pub struct PdfRequests { /* the document, its queue, the page in progress, events */ }
impl PdfRequests {                     // Default + new()
    pub fn begin_open(&mut self) -> Result<PdfId, PdfError>;
    pub fn abort(&mut self, doc: PdfId);              // no event
    pub fn is_opening(&self, doc: u64) -> bool;
    pub fn deliver_open(&mut self, doc: u64, open: PdfOpen) -> bool; // false: ignored
    pub fn request_page(&mut self, request: PdfPageRequest) -> Result<(), PdfError>;
    pub fn next_page(&mut self) -> Option<PdfJob>;    // marks it as in progress
    pub fn in_progress(&self) -> Option<PdfPageRequest>;
    pub fn is_working(&self) -> bool;                 // opening, pages left or events
    pub fn deliver_page(&mut self, doc: u64, page: Result<PathBuf, PdfFailure>) -> bool;
    pub fn close(&mut self, doc: PdfId) -> bool;
    pub fn poll(&mut self) -> Option<PdfEvent>;
}
```

A cancelled or failed opening keeps its event for `poll` although the document
is closed. Sizes that are not finite or not above 0 are 0 × 0. `pixels` rounds
to the nearest and keeps each side from 1 to `MAX_PAGE_SIDE`, scaling both
together.

`storage.rs`: `AndroidPaths::pdf_dir() -> PathBuf` (`<root>/cache/pdf`).

`platform.rs`, with the defaults of AC-1:

```rust
fn open_pdf(&mut self) -> Result<PdfId, PdfError>;
fn request_pdf_page(&mut self, request: PdfPageRequest) -> Result<(), PdfError>;
fn poll_pdf(&mut self) -> Option<PdfEvent>;
fn close_pdf(&mut self, doc: PdfId);
```

`AndroidPlatform` implements them and gains
`pub fn deliver_pdf_result(&mut self, doc: u64, code: i32, text: &str)`: it
answers the opening or the page in progress, sends the next page and calls
`schedule_update`. An id that is not open only has its folder
`<pdf_dir>/<doc>` removed, and is otherwise ignored. A `Busy` opening touches
no file. On a host build there is no Java and jobs stay in progress until
`deliver_pdf_result`. On Android, a missing `JavaActivity` or an exception
aborts an opening with `Launch` and fails a page with `Other`.

`src/shell/pdf_source.rs`:

```rust
pub const STAND_IN_DIR: &str = "pdf-pages";
pub struct PdfSource { /* folder, PdfRequests, paths of the pages */ }
impl PdfSource {
    pub fn new(files_dir: Option<&Path>) -> Self;     // None: no stand-in
    pub fn open<P: Platform>(&mut self, platform: &mut P) -> Result<PdfId, PdfError>;
    pub fn request_page<P: Platform>(&mut self, platform: &mut P, request: PdfPageRequest) -> Result<(), PdfError>;
    pub fn poll<P: Platform>(&mut self, platform: &mut P) -> Option<PdfEvent>;
    pub fn close<P: Platform>(&mut self, platform: &mut P, doc: PdfId);
    pub fn is_working(&self) -> bool;                 // the stand-in wants another poll
}
```

### JNI and Java

- `jni.rs`: `open_pdf(doc: u64, folder: &str) -> bool`, `openPdf` `(JLjava/lang/String;)V`; `render_pdf_page(doc: u64, page: i32, width: i32, height: i32, path: &str) -> bool`, `renderPdfPage` `(JIIILjava/lang/String;)V`; `close_pdf(doc: u64) -> bool`, `closePdf` `(J)V`. Local strings are deleted, as in `send_file`. No new JNI slot.
- `mod.rs`: `nativePdfResult` `(JILjava/lang/String;)V` joins the table of `register_ime` and pushes `NativeCmd::PdfResult`.
- `DrawActivity.java`: the three methods, the native one, a `PdfBridge` made beside `FileBridge`.
- `PdfBridge.java` (new): `open(long doc, String folder)`, `renderPage(long doc, int page, int width, int height, String path)`, `closePdf(long doc)`, `onActivityResult`, `close()` for `onDestroy`; `DONE = 0`, `CANCELLED = 1`, `FAILED = 2`, `PASSWORD = 3`, `DAMAGED = 4`; `OPEN_PDF = 2` as request code, since `FileBridge` has 1.
- The text of an opening is the display name without line breaks, then a line `<width> <height>` in points for each page; a page that cannot be opened is `0 0`.
- Only a `SecurityException` of `new PdfRenderer(` means a password: the provider of the document can throw one too.
- `openPdf` and `closePdf` go through the UI thread, then the worker, so they keep their order. Closing while the picker is open forgets the picker. A page of a document that is not the open one fails.
- `FileBridge.displayName` and `pipe` may become static package methods, to be shared.

## Out of scope

- Opening passwords (Android 15 only). PDF on the desktop: [[T233 PDF pages as backgrounds]].
- Any interface, and calling `PdfSource` from `app.rs`: [[T254 Solve a list in PDF]].

## Files owned

- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/` (`pdf.rs`, new)
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `tests/android.rs`
- `src/shell/pdf_source.rs` (new)
- `src/shell/mod.rs` (module line)
- `crates/draw-sys/tests/unsafe_refs.rs` (if the check needs it)

## Subtasks (one commit each)

- [x] spec — `docs(T253): …`
- [x] tests — `test(T253): …`
- [x] models — `feat(T253): …`
- [x] behaviour — `feat(T253): …`
- [x] quality — `chore(T253): …`
- [x] docs — `docs(T253): …`

## Learning path

No tutorial: the JNI ideas were taught in [[T236 Android soft keyboard and TeX accessory bar]].
No feature note: nothing is visible until [[T254 Solve a list in PDF]], which writes it.

## Log

- 2026-12-23 — Spec written, with [[ADR-T253-1 PDF pages arrive one at a time as PNG files]]. Branch starts from `task/T252-page-images-in-memory-and-dark-paper` (batch).
- 2026-12-23 — UNATTENDED CHOICE: `SafQueue` is not used for PDF, against the note in ADR-T242-1: it would only give Rust an address it cannot read.
- 2026-12-23 — UNATTENDED CHOICE: one document open at a time; the large pages go before the previews that still wait.
- 2026-12-23 — UNATTENDED CHOICE: the stand-in of the desktop reads the fixed folder `pdf-pages` in the files folder and gives the original PNG for previews too.
- 2026-12-23 — Tests written. Names the tests read in the Java sources: the field `PdfBridge pdf` of `DrawActivity`; in `PdfBridge.java` the field `renderer` and the method `void closeRenderer(`, which `closePdf` calls on the worker and `close()` calls before `worker.shutdown()`.
- 2026-12-23 — Models written: the types of `pdf.rs`, `pdf_dir`, the four `Platform` methods and `PdfSource`. The unit tests compile and are red at `todo!()`.
- 2026-12-23 — Left for the behaviour step: the `todo!()` bodies in `pdf.rs`, `android/mod.rs` and `pdf_source.rs`; the three calls in `jni.rs`; `nativePdfResult` in `mod.rs`; `PdfBridge.java` and `DrawActivity.java`.
- 2026-12-23 — Behaviour written: no `todo!()` is left, the tests of the task pass, and `scripts/android.sh check` and `scripts/android.sh build` are green. In `jni.rs`, `render_pdf_page` takes the `PdfJob` and the path instead of five separate values; the Java signature is the one of the spec. Left: quality (`scripts/check.sh`) and docs. No PDF was opened on a device yet.
- 2026-12-23 — For T254: checking a PNG decodes it, so a page file has to become a background off the frame.
- 2026-12-23 — Quality: `scripts/check.sh`, `scripts/android.sh check` and `scripts/android.sh build` are green, and the code needed no change. Left: docs.
- 2026-12-23 — Docs done: [[ADR-T253-1 PDF pages arrive one at a time as PNG files]] stays `accepted`; no feature note and no tutorial, as in *Learning path*. The check by hand, a real PDF of 40 pages on the tablet, has to wait for [[T254 Solve a list in PDF]]: nothing in the interface opens a PDF before it. Check there also a PDF with a password, a damaged one, and closing while pages are still being drawn.
- 2026-12-24 — Bug found by the owner on the tablet: only the first page of a PDF arrived. `pump_native` takes the runtime out while it delivers results, and `deliver_pdf_result` sent the next page from there: no Java, so each page after the first failed at once. Now `poll_pdf` sends it. Branch `fix/pdf-pages-after-the-first`, test `regression_t253_pages_after_the_first_are_sent_by_the_poll`; no snapshot, as the state is in the platform and not in the editor. The desktop harness stands in for Java, so the test checks where the page is sent, not the call itself.
- 2026-12-24 — Manual check left for the owner, on the tablet: open a PDF of several pages; every preview shows, and all chosen pages arrive.
- 2026-12-24 — The owner checked it on the tablet: all the pages of a PDF arrive.
