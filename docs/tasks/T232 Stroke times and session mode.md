---
id: T232
title: Stroke times and session mode
status: ready
wave: 149
branch: task/T232-stroke-times-and-session-mode
depends_on: [T228, T229, T243, T254, T264, T283]
adrs: []
feature: ""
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

The spec step names the types and may rename or add tests; it may not drop a criterion.

- **AC-1** — **Start.** A session intent starts a drawing with stroke times on; ending the session turns them off. Without a session nothing changes.
  *Test:* `shell::session::tests::session_turns_stroke_times_on_and_off`
- **AC-2** — **Go to a question.** A message names a question and draw turns to its page by itself, with draw closed or open. While the pen is down it waits for the pen to go up; of several that wait, the last one wins.
  *Test:* `shell::session::tests::question_waits_for_the_pen`
- **AC-3** — **One page per question.** A question seen for the first time gets a page: a blank one headed with its reference, or the page of the lent PDF that the message names. Going back to a question goes back to its page.
  *Test:* `shell::session::tests::question_has_one_page`
- **AC-4** — **Written back.** At each page change and when draw is paused, the document and the picture of the page left are written to the lent addresses. A failed write shows a message, keeps the drawing and is tried again at the next one.
  *Test:* `shell::session::tests::page_change_writes_document_and_picture`
- **AC-5** — **No waiting.** The picture and the writes run off the main thread; the next page is there within the redraw budget. The measure is in the *Log*.
  *Test:* `shell::session::tests::page_turn_does_not_wait_for_the_picture`
- **AC-6** — **Untrusted.** Only `content:` addresses, bounded lengths for the id and the reference, and a malformed message is refused without touching the open drawing, which is saved before a session starts.
  *Test:* `android::storage::tests::bad_session_message_is_refused`, `tests/android.rs` `android_manifest_accepts_sessions`
- **AC-7** — **Desktop.** Command-line flags start the same session with files in place of addresses, so the link is tested without a tablet; `--help` lists them.
  *Test:* `shell::options::tests::session_flags_parse`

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
- the ADR this task writes

## Subtasks (one commit each)

- [ ] spec — `docs(T232): …`
- [ ] tests — `test(T232): …`
- [ ] models — `feat(T232): …`
- [ ] behaviour — `feat(T232): …`
- [ ] quality — `chore(T232): …`
- [ ] docs — `docs(T232): …`

## Learning path

Settled in the spec step.

## Log

- 2026-12-24 — Amended from the study and exam proposal ([[T273 Study and exam feedback and plan]]).
- 2026-12-30 — The owner asked for it. Split: the stroke times went to T283. Settled: the page turns by itself, one page per question.
