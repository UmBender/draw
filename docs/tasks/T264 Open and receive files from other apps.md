---
id: T264
title: Open and receive files from other apps
status: ready
wave: 134
branch: task/T264-open-and-receive-files-from-other-apps
depends_on: [T259]
adrs: []
feature: ""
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

- **AC-1** — **Offered.** The manifest accepts view and send for PDF and images, and view for `.draw`.
  *Test:* `android_manifest_accepts_files` (tests/android.rs)
- **AC-2** — **PDF.** Goes to the page chooser.
  *Test:* `shell::app::tests::received_pdf_opens_the_chooser`
- **AC-3** — **Photo.** Opens in a new drawing, locked on its first page.
  *Test:* `shell::app::tests::received_photo_starts_a_drawing`
- **AC-4** — **Drawing.** Is copied into the app and opened; a damaged one is refused with a message.
  *Test:* `shell::app::tests::received_drawing_is_copied_first`
- **AC-5** — **Running app.** Works both when draw is closed and when it is open, saving the open drawing first.
  *Test:* `android::storage::tests::incoming_file_is_delivered_once`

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

## Subtasks (one commit each)

- [ ] spec — `docs(T264): …`
- [ ] tests — `test(T264): …`
- [ ] models — `feat(T264): …`
- [ ] behaviour — `feat(T264): …`
- [ ] quality — `chore(T264): …`
- [ ] docs — `docs(T264): …`

## Learning path

Settled in the spec step.

## Log
