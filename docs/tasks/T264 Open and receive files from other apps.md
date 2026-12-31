---
id: T264
title: Open and receive files from other apps
status: review
wave: 134
branch: task/T264-open-and-receive-files-from-other-apps
depends_on: [T259]
adrs: [ADR-T264-1]
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T264 Open and receive files from other apps

## Goal

draw appears when you open or share a PDF, a photo or a `.draw` file in another app.

Idea `D4` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Shares code with [[T232 Stroke times and session mode]].
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

The design is in [[ADR-T264-1 Files from other apps are copied and judged by content]].

- **AC-1** — **Offered.** The manifest accepts view and send for PDF and images, and view for
  `.draw` (`application/octet-stream`). No `SEND_MULTIPLE`, no `*/*`; `VIEW` names the scheme
  `content`; `launchMode` is `singleTask`.
  *Test:* `android_manifest_accepts_files` (tests/android.rs)
- **AC-2** — **PDF.** Goes to the page chooser, with *New drawing* chosen. A PDF that cannot be
  read gives the message of today. A chooser that was open is closed first.
  *Tests:* `shell::app::tests::received_pdf_opens_the_chooser`,
  `android::tests::received_pdf_moves_into_the_folder_of_the_document` (draw-sys)
- **AC-3** — **Photo.** Opens in a new drawing, locked on its first page, with the pen in hand.
  The drawing that was open keeps its shapes in its file. A damaged image makes no drawing.
  *Tests:* `shell::app::tests::received_photo_starts_a_drawing`,
  `shell::app::tests::received_damaged_photo_keeps_the_open_drawing`,
  `android::tests::received_image_moves_into_the_folder_of_the_request` (draw-sys)
- **AC-4** — **Drawing.** Is copied into the app and opened; a damaged one is refused with a message.
  The copy takes a free name made by `safe_name`; a damaged, empty or unknown file leaves
  nothing in the files folder. The copy in the cache is removed in every case.
  *Tests:* `shell::app::tests::received_drawing_is_copied_first`,
  `shell::app::tests::received_damaged_drawing_leaves_nothing`,
  `shell::drawings::tests::import_takes_a_free_safe_name`,
  `shell::drawings::tests::import_refuses_what_is_no_drawing`
- **AC-5** — **Running app.** Works both when draw is closed and when it is open, saving the open drawing first.
  Each file arrives once. It waits for a gesture and for a running PDF import; a text edit is
  finished; crop, menus, panels and the drawings screen close. When the open drawing cannot be
  saved, it stays open and a message says so.
  *Tests:* `android::incoming::tests::incoming_file_is_delivered_once` (draw-sys),
  `shell::app::tests::received_file_waits_for_the_gesture`,
  `shell::app::tests::received_file_saves_the_open_drawing_first`,
  `shell::app::tests::received_file_stays_out_when_the_save_fails`,
  `android_activity_takes_an_intent_once` (tests/android.rs)
- **AC-6** — **Untrusted.** Only `content:` addresses that are not draw's own, copied off the main
  thread to a numbered file, with a limit of 256 MiB; the content decides the kind.
  *Tests:* `android::incoming::tests::incoming_kind_follows_the_content`,
  `android::incoming::tests::incoming_failures_have_a_reason` (draw-sys),
  `android_incoming_bridge_limits_the_copy` (tests/android.rs)

### Types and signatures

`crates/draw-sys/src/android/incoming.rs` (new, plain state, no JNI):

- `pub const MAX_INCOMING_BYTES: u64 = 256 << 20;` — the test pins the Java limit to it.
- `pub enum IncomingKind { Pdf, Image, Drawing }`, with
  `pub fn of(mime: &str, head: &[u8]) -> Self`. Signatures: `%PDF-` in the first 1024 bytes;
  PNG, JPEG, GIF, BMP, WebP, and HEIF or AVIF (`ftyp`). Then the type, without regard to case.
- `pub struct IncomingFile { pub kind: IncomingKind, pub name: String, pub path: PathBuf }`.
  The name is only shown or given to `safe_name`; it is never part of a path as it came.
- `pub enum IncomingFailure { Refused, TooLarge, NoSpace, Other(String) }` with
  `from_code(code: i32, text: &str)` and `Display`. Codes: 0 done, 1 refused, 2 too large,
  3 no space, 4 and any other failed.
- `pub type Incoming = Result<IncomingFile, IncomingFailure>;`
- `pub struct IncomingFiles` with `new()`, `deliver(&mut self, id: u64, incoming: Incoming) -> bool`
  (false for 0 and for an id not above the newest) and `poll(&mut self) -> Option<Incoming>`,
  first in, first out.

`crates/draw-sys/src/android/`:

- `AndroidPaths::incoming_dir()` is `cache/incoming`.
- `AndroidPlatform::deliver_incoming(&mut self, id: u64, code: i32, text: &str)` reads the head
  of `cache/incoming/<id>` and wakes the shell. The text of a done file is the type, a line
  break and the name. A result that is not taken has its copy removed.
- `ImageSource::Received`, code 4, never sent to `pickImage`.
- Native `nativeIncoming(long id, int outcome, String text)`, signature `(JILjava/lang/String;)V`.

`Platform`, with defaults that do nothing (`None`, `Unsupported`):

- `fn poll_incoming(&mut self) -> Option<Incoming>`
- `fn open_pdf_file(&mut self, file: &IncomingFile) -> Result<PdfId, PdfError>` moves the copy to
  `document.pdf` in the folder of the document, then calls `openPdfFile(long, String, String)`.
- `fn request_image_file(&mut self, file: &IncomingFile) -> Result<ImageRequestId, ImageRequestError>`
  moves it to `original`, then calls `convertImage(long, String, String)`.

Java: `IncomingBridge.java` (new) with `take(Intent)`, called by `onCreate` when
`savedInstanceState == null` and by `onNewIntent`. `PdfBridge.openFile` and
`ImageBridge.convertFile` share the code after the copy with the pickers of today.

Shell:

- `src/shell/incoming.rs` (new): `IncomingDesk` with `new()` and
  `step(platform, pdf: &mut PdfDesk, image: &mut ImageDesk, shell, store: Option<&mut DrawingStore>, editor, files_dir: Option<&Path>, now) -> bool`.
  It runs last in `serve_drawings_and_pdf`. A busy image request keeps the file in front.
- `PdfEntry::Received` (target *New drawing*); `PdfDesk::open_file(platform, shell, &IncomingFile, now)`.
- `ImageDesk::open_file(platform, &IncomingFile) -> Result<(), ImageRequestError>` and
  `ImageDesk::take_received() -> Option<BackgroundImage>`: a received image does not go to the
  open page; `IncomingDesk` makes the new drawing, then places it with the code of T259.
- `DrawingStore::save_open(&mut self, &mut Editor) -> Result<(), DrawingError>`: the first half of
  `switch`, taken out of it.
- `drawings::import(file: &Path, name: &str, files_dir: &Path) -> Result<PathBuf, DrawingError>`:
  reads once, parses, then writes the parsed bytes with `write_atomic`.

### Messages

- `Could not open the file: <reason>` for a failed copy, a failed save and a refused drawing.
  Reasons: `the other app gave no file draw can read`, `it is larger than 256 MB`,
  `there is no space left`, `it is not a draw drawing`.
- `Could not open the image: <reason>` for an image. The one of a PDF stays.

## Out of scope

- Anything the criteria do not name.

## Files owned

- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/`
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `packaging/android/app/src/main/AndroidManifest.xml`
- `tests/android.rs`
- `src/shell/app.rs` (wiring)
- `src/shell/drawings.rs`
- `docs/features/Touch interface.md`
- `src/shell/incoming.rs` (new) and its line in `src/shell/mod.rs`
- `src/shell/pdf_chooser.rs`, `src/shell/pdf_source.rs`, `src/shell/image_source.rs`,
  `src/shell/insert_menu.rs`, `src/shell/drawing_store.rs`

## Subtasks (one commit each)

- [x] spec — `docs(T264): …`
- [x] tests — `test(T264): …`
- [x] models — `feat(T264): …`
- [x] behaviour — `feat(T264): …`
- [x] quality — `chore(T264): …`
- [x] docs — `docs(T264): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-30 — Spec written. AC-6 added: it names the rules for files that are not trusted. The
  test of AC-5 moved from `storage` to the new module `incoming`.
- 2026-12-30 — Files owned widened by the policy of the batch plan: the PDF, image and store
  modules that the received file goes through.
- 2026-12-30 — UNATTENDED CHOICE: the defaults of the plan are taken as they are: the accepted
  types, `singleTask`, *New drawing* for a PDF, no `SEND_MULTIPLE`
  ([[ADR-T264-1 Files from other apps are copied and judged by content]]).
- 2026-12-30 — UNATTENDED CHOICE: the limit is 256 MiB for every kind of file.
- 2026-12-30 — UNATTENDED CHOICE: a received photo starts a drawing with the default dated name,
  not the name of the photo. A PDF and a `.draw` keep the name of the file.
- 2026-12-30 — UNATTENDED CHOICE: an empty file is refused, although draw opens an empty
  `.draw` of its own folder as a blank drawing.
- 2026-12-30 — UNATTENDED CHOICE: a file that arrives during a PDF import waits for its end; an
  open page chooser closes.
- 2026-12-30 — Tests written. Added `app_serves_the_received_files` (tests/android.rs) for the
  wiring of AC-5. The tests also fix two details: `import` drops the extension of the name before
  `safe_name`, and the copy is removed when the open drawing cannot be saved, for every kind.
- 2026-12-30 — Models: the types and signatures of the spec, with `todo!()` bodies. Only the 19
  tests of this task fail. `DrawingStore::save_open` is already taken out of `switch`, with no
  change of behaviour. `crates/draw-sys/src/android/` has the new `ImageSource::Received`.
  Left for the behaviour: the bodies; `ImageDesk::step` puts a `Received` image in `received` and
  its failure says "Could not open the image"; `incoming: IncomingDesk` in `Desks`, with its step
  last in `serve_drawings_and_pdf`; `nativeIncoming`, `openPdfFile` and `convertImage` in the JNI
  code; `IncomingBridge.java`, `PdfBridge.openFile`, `ImageBridge.convertFile`, `DrawActivity` and
  the manifest. For the quality step: a few clippy warnings in the new tests.
- 2026-12-30 — Behaviour done: all tests pass, and `scripts/android.sh check` and `build` work.
  A Java id comes from a static counter, so it rises across activities; draw's own addresses are
  compared after the last `@` of the authority (`0@package.share` names the same provider);
  `isFull` is checked before a `FileNotFoundException` counts as refused; `openDocument`
  keeps the copy step and hands over to `openCopy`; `convert` takes the name, and no address
  means that `original` is there already; `openFile` goes through the UI thread, as `closePdf`;
  type and name lose their line breaks. Left for the quality step: clippy and the full
  `scripts/check.sh`. To check by hand on the tablet: a PDF, a photo and a `.draw` from Files and
  from a chat app, each with draw closed and open; turn the tablet after receiving one.
- 2026-12-30 — Quality done: `scripts/check.sh` and `scripts/android.sh check` are green. The clippy
  fixes in the tests of this task change how an assertion is written, not what it checks. No Java
  changed, so the build of the behaviour step still holds.
- 2026-12-30 — Docs done: [[Touch interface]] says how to open a file from another app, how it
  works and its limits. No tutorial. Not proved here: the manual checks on the tablet, listed in
  the entry of the behaviour step.
