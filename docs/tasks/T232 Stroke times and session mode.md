---
id: T232
title: Stroke times and session mode
status: done
wave: 149
branch: task/T232-stroke-times-and-session-mode
depends_on: [T228, T229, T243, T254, T264, T283]
adrs: [ADR-T232-1]
feature: "[[Session mode]]"
tutorial: ""
tags: [task, core, format, android]
---

# T232 Stroke times and session mode

## Goal

draw has a session mode: a study tool opens it beside itself, names the question on the page, and
gets the document and a picture of each page while draw stays open. The stroke times are
[[T283 Stroke times in the document]]; this task is the link.

Asked for by the owner on 2026-12-30. The study tool does not have its side yet, so the messages
are defined here and written down for it. The reasons are in
[[Study and exam proposal#What T232 needs to change]] (ideas D1, D2 and D3).

## Known facts (2026-12-30)

- An app opened beside another one cannot return a result, so there is no result on exit.
- The study tool lends `content:` addresses to write to, never paths. A grant lasts until the activity that received it is finished, so each message brings its own.
- [[T264 Open and receive files from other apps]] receives the intent, with draw closed or open. [[T243 Whole-page image]] makes the picture. [[T254 Solve a list in PDF]] opens a PDF page by page.
- `launchMode` and `onNewIntent` come from T264. The core has no clock.
- Rules that hold: no new crate in a default build ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the file format promise ([[ADR-T108-1 The draw file format and its promise]]), the redraw budgets ([[ADR-T24-5 Redraw budgets]]), the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]), and Linux and Windows keep behaving as they do.

## Spec

Decisions: [[ADR-T232-1 A session is a queue of messages and a heading names each page]].

- **AC-1** — **Start.** A session message starts a drawing with stroke times on; ending the session turns them off. Without a session nothing changes. The same id again goes on in the same drawing, also after draw was closed. While another drawing is open the times are off and nothing is written; the next question brings the drawing of the session back. A renamed drawing stays the one of the session.
  *Tests:* `shell::session::tests::session_turns_stroke_times_on_and_off`, `session_goes_on_in_its_drawing`, `session_rests_while_another_drawing_is_open`
- **AC-2** — **Go to a question.** A message names a question and draw turns to its page by itself, with draw closed or open. While the pen is down (or a PDF import runs, as for received files) it waits; of several that wait, the last one wins. A start or an end between two questions keeps its place.
  *Tests:* `shell::session::tests::question_waits_for_the_pen`, `last_waiting_question_wins`, `question_starts_its_session`
- **AC-3** — **One page per question.** A question seen for the first time gets a page: a blank one headed with its reference, or the page of the lent PDF that the message names, headed too. Going back to a question goes back to its page, also after the pages were moved. A PDF page that cannot be had gives the blank page and a message. A full drawing gives a message and stays where it is.
  *Tests:* `shell::session::tests::question_has_one_page`, `question_opens_the_page_of_the_pdf`, `question_without_its_pdf_gets_a_blank_page`, `core::editor::tests::headed_page_is_found_by_its_heading`, `headed_page_fills_a_blank_drawing_and_is_not_undone`
- **AC-4** — **Written back.** At each page change, when draw is paused and when the session ends, the document and the picture of the page left are written to the lent addresses. A failed write shows a message, keeps the drawing and is tried again at the next one. A picture that cannot be taken does not hold back the document. A page that is not of a question writes the document only.
  *Tests:* `shell::session::tests::page_change_writes_document_and_picture`, `pause_and_end_write_the_open_page`, `failed_write_is_tried_again`
- **AC-5** — **No waiting.** The next page is there within the redraw budget: the turn that changes the page takes no picture. A later turn, with the pen up, draws and reads it back, at most 4 million pixels; the PNG, the text and the files are made off the main thread. The measure is in the *Log*.
  *Tests:* `shell::session::tests::page_turn_does_not_wait_for_the_picture`, `picture_size_is_bounded`
- **AC-6** — **Untrusted.** Only `content:` addresses of other apps, bounded lengths for the id and the reference, and a malformed message or an unknown version is refused with a message and without touching the open drawing, which is saved before a session starts. When that save fails, the session does not start.
  *Tests:* `android::session::tests::bad_session_message_is_refused`, `session_message_is_read`, `shell::session::tests::session_saves_the_open_drawing_first`, `tests/android.rs` `android_manifest_accepts_sessions`, `android_session_bridge_checks_and_writes`
- **AC-7** — **Desktop.** Command-line flags start the same session with files in place of addresses, so the link is tested without a tablet; `--help` lists them.
  *Tests:* `shell::options::tests::session_flags_parse`, `help_lists_the_session_flags` (`src/main.rs`)

### The message (version 1)

Action `io.github.umbender.draw.action.SESSION`, category `DEFAULT`, no data and no type.

| Extra | Type | Kinds | Rule |
|-------|------|-------|------|
| `version` | int | all | 1 |
| `kind` | string | all | `start`, `question` or `end` |
| `session` | string | all | 1 to 64 of `A-Z a-z 0-9 . _ -` |
| `question` | string | question | the reference: 1 to 120 characters, no control characters, not only spaces; trimmed |
| `page` | int | question | with a PDF: its page, from 1 |

`ClipData`, by position: 0 the document (start, question), 1 the picture (question), 2 the PDF
(question, optional). An address has at most 2048 bytes. The newest document address is the one used;
a picture address belongs to its question. `end` needs no address and says nothing when that session
is not running.

### Types and signatures

`crates/draw-sys/src/android/session.rs` (new, public, no JNI):

- `SESSION_VERSION: i32 = 1`, `MAX_SESSION_ID_BYTES = 64`, `MAX_REFERENCE_CHARS = 120`, `MAX_ADDRESS_BYTES = 2048`.
- `enum Address { Content(String), File(PathBuf) }`; `Address::content(&str) -> Result<Self, SessionError>`.
- `struct LentPage { file: Result<IncomingFile, IncomingFailure>, page: usize }`, the page from 0.
- `struct Question { reference: String, document: Address, picture: Address, sheet: Option<LentPage> }`.
- `enum SessionStep { Start { document: Address }, Question(Question), End }`, `struct SessionMessage { id: String, step: SessionStep }`.
- `enum SessionError { Version(i32), Kind, Id, Reference, Address, Page, Malformed }` with `Display`; it is the end of *Could not start the session: …*.
- `parse(version: i32, fields: &str, pdf: Option<Result<IncomingFile, IncomingFailure>>) -> Result<SessionMessage, SessionError>`. `fields` is exactly six lines: kind, session, question, page, document, picture. A line break inside a field makes it `Malformed`.
- `session_id(&str)` and `reference(&str)`, both `-> Result<String, SessionError>`: shared with the flags.
- `struct SessionQueue`: `push(Result<SessionMessage, SessionError>)`, `pop()`. A question replaces the one right before it when both have the same id; the PDF copy of the replaced one is removed.
- `struct AddressWrite { from: PathBuf, to: Address }`, `struct AddressWriteId(u64)`, `struct AddressResult { id: AddressWriteId, result: Result<(), String> }`.

`Platform`, with defaults for the desktop: `poll_session() -> Option<Result<SessionMessage, SessionError>>` (`None`), `write_address(AddressWrite) -> Result<AddressWriteId, FileRequestError>` (`Unsupported`), `poll_address() -> Option<AddressResult>` (`None`).

`SessionBridge.java` (new): `take(Intent)`, called beside `incoming.take`; `write(long id, String from, String to)`, on its own worker, with `openOutputStream(uri, "wt")`; `close()`. It refuses addresses of draw itself as `IncomingBridge` does, copies the PDF to `cache/incoming` with the same limit, and answers with `nativeSession(long id, int version, int pdfOutcome, String pdfText, String fields)` (`pdfOutcome` is -1 without a PDF) and `nativeSessionWritten(long id, String error)` (empty when written).

`Editor` (`crates/draw-core/src/core/editor.rs`):

- `add_headed_page(&mut self, heading: &str, image: Option<BackgroundImage>, camera: Camera) -> Option<usize>` — turns to a page with the locked heading as its first shape: the only page of a blank drawing, or else a new last page. Outside undo. The heading is above the image. `None` when the drawing is full or the heading is blank.
- `page_with_heading(&self, heading: &str) -> Option<usize>` — the first page that has a locked text equal to `heading`.

`DrawingStore::opened(&self) -> u64` — goes up at each `switch`, not at a rename.

`PdfDesk::lend(&mut self, platform, shell, file: &IncomingFile, page: usize) -> Result<(), PdfError>` and `take_lent(&mut self) -> Option<Result<BackgroundImage, String>>`, with `PdfFlow::Lending(PdfId, usize)`: no chooser and no previews.

`src/shell/session.rs`:

- `MAX_PICTURE_PIXELS: u64 = 4_000_000`; `picture_size(plan: &ImagePlan) -> (u32, u32)`: same shape, never larger than the plan, for `page_image::thumbnail`.
- `SessionDesk::new(state_dir: Option<&Path>)`; `push(SessionMessage)`, for the flags.
- `clock(&self, store: Option<&DrawingStore>, now_ms: u64) -> Option<u64>` — given to `Editor::set_wall_clock` before the input of each turn.
- `step(&mut self, platform, ctx, pdf, shell, store, editor, files_dir, samples: u8, now) -> bool` — after the other desks; `pause(&mut self)` — the next `step` writes at once, without waiting for the pen.
- `is_working(&self) -> bool`, for `schedule_update`. One write at a time; a page that waits twice is written once.
- State file `last-session` in the state folder: the id, then the path of the drawing.

Flags (`Options::session: Option<SessionMessage>`): `--session ID`, `--session-document FILE`,
`--question REF`, `--session-picture FILE`. The first two go together, and so do the last two, which
need the first two. `--session` turns the tablet interface on, and is refused with a drawing,
`--background` or a snapshot.

## Out of scope

- The side of the study tool. Analysing the times.
- A result on exit; a PNG as background; one long page for all questions.

## Files owned

- `src/shell/session.rs` (new), `src/shell/mod.rs` (module line)
- `src/shell/app.rs` (wiring), `src/shell/options.rs`, `src/main.rs`
- `crates/draw-sys/src/platform.rs`, `crates/draw-sys/src/android/`
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `packaging/android/app/src/main/AndroidManifest.xml`
- `tests/android.rs`
- `docs/features/Session mode.md` (new: the messages, for whoever writes the other side)
- [[ADR-T232-1 A session is a queue of messages and a heading names each page]]
- Widened by the plan's policy: `crates/draw-core/src/core/editor.rs` (AC-3), `src/shell/drawing_store.rs` (AC-1), `src/shell/pdf_chooser.rs` (AC-3), and what the compiler asks for a new `PdfFlow` variant

## Subtasks (one commit each)

Tests and behaviour have two parts, each its own session. Part 1: `draw-core`, `draw-sys`, Java,
the manifest, the options and `--help`. Part 2: the desk, the store, the PDF desk and the wiring.

- [x] spec — `docs(T232): …`
- [x] tests, part 1 — `test(T232): …`
- [x] tests, part 2 — `test(T232): …`
- [x] models — `feat(T232): …`
- [x] behaviour, part 1 — `feat(T232): …`
- [x] behaviour, part 2 — `feat(T232): …`
- [x] quality — `chore(T232): …`
- [x] docs — `docs(T232): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-24 — Amended from the study and exam proposal ([[T273 Study and exam feedback and plan]]).
- 2026-12-30 — The owner asked for it. Split: the stroke times went to T283. Settled: the page turns by itself, one page per question.
- 2026-12-30 — Spec. T264 and T283 are merged in the base; their notes still say `review`.
- 2026-12-30 — UNATTENDED CHOICE: the defaults of the plan: one action with a version, a kind and the addresses in the `ClipData`; a locked heading; an ordinary drawing; a private file first.
- 2026-12-30 — UNATTENDED CHOICE: a question starts its session when it is not running, and the heading is how a page is found again. PDF pages have the heading too.
- 2026-12-30 — UNATTENDED CHOICE: AC-5 said that the picture runs off the main thread. Drawing and reading it back need the GPU context, which is there: they run in a turn after the page change, and the rest on a worker. For the owner to accept.
- 2026-12-30 — UNATTENDED CHOICE: no flag lends a PDF, because the desktop opens none before [[T233 PDF pages as backgrounds]].
- 2026-12-30 — Tests, part 1. Two more than the spec names, both in `draw-sys`: `session_queue_keeps_the_last_question` and `session_message_reaches_the_shell_once`. The second one names `AndroidPlatform::deliver_session(id: u64, version: i32, pdf_outcome: i32, pdf_text: &str, fields: &str)`. The activity method for `write` is `writeAddress`.
- 2026-12-30 — UNATTENDED CHOICE: `SessionBridge` and `IncomingBridge` share the folder `cache/incoming`, so they share one counter and one limit, both in `IncomingBridge`. Its clean-up of leftovers must not remove a copy of a session.
- 2026-12-30 — Tests, part 2. Two more than the spec names: `opened_counts_each_drawing_and_no_rename` (store) and `app_runs_the_session` (wiring: `desks.session`). The tests build an `AddressWriteId`, so its field is public. Not compiled yet: the types come in the models step, and a test that does not compile is fixed there with a line here.
- 2026-12-30 — UNATTENDED CHOICE: when the drawing of a session was deleted, the next message of that session starts a new one, without a failure. The spec did not say.
- 2026-12-30 — UNATTENDED CHOICE: a failed write waits for the next page change, pause or end; it is not repeated by itself. `is_working` is false until then.
- 2026-12-30 — Renamed: `bad_session_message_is_refused` is in `android::session`, not `android::storage`.
- 2026-12-30 — Models. Every type and signature of the spec is there; the bodies that are left are `todo!("T232 behaviour")`, and nothing calls them yet. `DrawingStore::opened` counts already. The private types of `SessionDesk` (`Running`, `Due`, `Writing`) are a first design: part 2 may change them. The compiler warns about unused code until the behaviour.
- 2026-12-30 — Fixed a test that did not compile: `page_change_writes_document_and_picture` gave `&Vec<u8>` where the helper takes `&[u8]`. The check is the same.
- 2026-12-30 — Left for behaviour, part 1: `write_address` and `poll_address` of `AndroidPlatform`, the two native methods, Java, the manifest, `--help`. For part 2: the calls in `app.rs`, `PdfFlow::Lending` in `PdfDesk::step`, and holding received files while a page is lent.
- 2026-12-30 — Behaviour, part 1. Its tests are green: `draw-core` (editor), `draw-sys`, the options, `--help` and `tests/android.rs`. For Android, `scripts/android.sh check -p draw-sys` and `gradle -p packaging/android :app:compileDebugJavaWithJavac` pass. The whole `scripts/android.sh check` and `build` were not run: they deny warnings, and the types of part 2 are still unused. Run both after part 2. Nothing was tried on a device.
- 2026-12-30 — Behaviour, part 2. All tests of the workspace are green. Two files more than *Files owned*: `src/shell/incoming.rs` (received files wait while a page is lent; two helpers are shared) and `site/src/configuration.md` (`configuration_page_documents_every_help_flag` asks for each flag of `--help`).
- 2026-12-30 — Left for quality: clippy, `scripts/check.sh`, `scripts/android.sh check` and `build`, and the measure of AC-5.
- 2026-12-30 — Quality. `scripts/check.sh` is green, and `scripts/android.sh check` and `build` pass. Clippy asked for small changes in the shell and in three tests, whose checks are the same.
- 2026-12-30 — Measure of AC-5, by the new ignored test `perf_page_turn_from_1000_strokes_is_under_16ms` (1,000 strokes of 60 points, debug build on the PC, an upper bound): the desk adds 46 µs to the turn that changes the page (max 80 µs), so the budget of 16 ms holds. The later turn that takes the picture is 440 ms in that debug build, without the time of the GPU. The loop waits for that turn, so a pen that goes down in it is late.
- 2026-12-30 — Not measured: the release build, because `cargo test --release --lib` stopped here while compiling `draw`, without an error (probably the memory cap of the batch), and the tablet. For the owner: run `cargo test --release --lib perf_page_turn -- --ignored --nocapture`, and write right after a page turn from a full page on the tablet.
- 2026-12-31 — Docs: [[Session mode]] written, with the message for whoever writes the study tool; [[Stroke times]] says that a session turns recording on. No tutorial. `scripts/check.sh` is green.
- 2026-12-31 — For the owner to check on the tablet: a session with draw closed and open, in split screen. `adb shell am start` can send only an `end` or a refused message, because it cannot fill the `ClipData`; a whole `question` needs a small app that lends addresses. On the desktop, the flags of [[Session mode]] run the same session.
- 2026-12-31 — Integrated. Pending: the answer of the owner on AC-5 (the picture is drawn on the main thread, in a later turn than the page change), the measure in a release build, and the checks on the tablet above.
