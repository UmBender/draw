---
title: Session mode
task: "[[T232 Stroke times and session mode]]"
adrs: ["[[ADR-T232-1 A session is a queue of messages and a heading names each page]]"]
tutorial: ""
shortcuts: []
tags: [feature, android]
---

# Session mode

## What it does

A study tool opens draw beside itself and names the question on the page. draw
turns to the page of that question by itself, one page per question, and gives
the drawing and a picture of each page back while it stays open. Pen strokes
get their times ([[Stroke times]]). Without a session nothing changes.

This note is also the contract for whoever writes the study tool.

## How to use

There is nothing to press in draw: the study tool sends the messages.

| Action | How |
|--------|-----|
| Start or go on (Android) | The study tool sends a `start` or a `question` message |
| Turn to a question (Android) | A `question` message, with draw closed or open |
| End (Android) | An `end` message; draw stays open and the drawing stays in **All drawings** |
| Start on the desktop | `draw --session ID --session-document FILE` |
| The same, at a question | `… --question REF --session-picture FILE` |

On the desktop files take the place of the addresses, and the tablet interface
is on. The flags go with no drawing, `--recover`, `--background` or
`--snapshot`. They make one message, so another question needs another start.

### The message, version 1

An intent with the action `io.github.umbender.draw.action.SESSION`, for the
package `io.github.umbender.draw`, without data and without a type.

| Extra | Type | Kinds | Rule |
|-------|------|-------|------|
| `version` | int | all | 1 |
| `kind` | string | all | `start`, `question` or `end` |
| `session` | string | all | 1 to 64 of `A-Z a-z 0-9 . _ -` |
| `question` | string | `question` | The reference: 1 to 120 characters, no control characters; the spaces around it are taken away |
| `page` | int | `question` | With a PDF: its page, from 1 |

The addresses go in the `ClipData`, by position, so that the grants travel with
them:

| Position | What | Kinds |
|----------|------|-------|
| 0 | Where the drawing is written | `start`, `question` |
| 1 | Where the picture is written | `question` |
| 2 | A PDF to read, at most 256 MB | `question`, optional |

```java
ClipData clip = ClipData.newRawUri("", documentUri);
clip.addItem(new ClipData.Item(pictureUri));
clip.addItem(new ClipData.Item(pdfUri)); // only when there is one
Intent intent = new Intent("io.github.umbender.draw.action.SESSION")
        .setPackage("io.github.umbender.draw")
        .putExtra("version", 1)
        .putExtra("kind", "question")
        .putExtra("session", "list-1")
        .putExtra("question", "12 b")
        .putExtra("page", 3)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK
                | Intent.FLAG_ACTIVITY_LAUNCH_ADJACENT
                | Intent.FLAG_GRANT_READ_URI_PERMISSION
                | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
intent.setClipData(clip);
startActivity(intent);
```

- An address is a `content:` address of another app, of at most 2048 bytes. Its
  provider must open it in the mode `wt`.
- Lend the addresses again in **each** message: a grant ends when the activity
  that received it is finished.
- The newest document address is the one used. A picture address belongs to its
  question, so give each question its own.
- `start` is optional: a question starts its session when it is not running.
- `end` needs no address. For a session that is not running it does nothing.
- A message with an error, or of another version, is refused with *Could not
  start the session: …* on the screen of draw, and the open drawing stays.

### What comes back

| When | What is written |
|------|-----------------|
| The page of a question is left | The drawing, and the picture of that page |
| A page of no question is left | The drawing |
| draw is paused, `end` arrives, or another session starts | The drawing, and the picture of the open page when it is of a question |

- **The drawing** is the whole `.draw` file, with all pages
  ([[ADR-T108-1 The draw file format and its promise]]). The page of a question
  is the first one with a locked text that is exactly the reference, so its
  times are the `time` and `erased` lines of the same `[page]`.
- **The picture** is a PNG of what is on the page with a margin, not of the
  screen: 2 pixels for each unit, at most 4 million pixels.
- There is **no result** and no notice when a write ends. The provider sees
  each file being closed.

## How it works

- **Messages.** `SessionBridge.java` reads the intent off the main thread and
  copies the PDF to `cache/incoming`. `crates/draw-sys/src/android/session.rs`
  judges the fields. In its `SessionQueue` a question replaces the one right
  before it, so the last one wins; a start or an end keeps its place.
- **Waiting.** `SessionDesk` (`src/shell/session.rs`) serves the queue when the
  pen is up and no PDF import runs. It then closes what is open over the canvas.
- **The drawing.** The open drawing is saved first; when that fails, the session
  does not start. The file `last-session` in the state folder has the id and the
  path of the drawing, so the same id goes on in it after draw was closed. It
  follows a new name. If the drawing was deleted, a new one is started.
- **Another drawing open.** The session rests: no times and no writes. The next
  message brings its drawing back.
- **Pages.** `Editor::page_with_heading` finds the page of a question, also
  after it was moved. `Editor::add_headed_page` makes a new one, outside undo:
  blank, or with the page of the PDF, which `PdfDesk::lend` opens without the
  chooser. When the PDF fails, the page is blank and a message says why.
- **Writing.** The turn that changes the page takes no picture. A later turn,
  with the pen up, draws it, because the GPU context is on the main thread. A
  worker makes the PNG and the text in a private folder, and `SessionBridge`
  copies them to the addresses. A pause does not wait for the pen.
- **A failed write** shows *Could not write for the study tool: …*, keeps the
  drawing and is tried again at the next page change, pause or end.

## Limits

- The study tool does not have its side yet, and nothing was tried on a tablet.
- `adb shell am start` cannot fill a `ClipData`, so it can send an `end` or a
  message that is refused, not a whole `start` or `question`.
- Any app can send a message. It can add a drawing and pages, and it gets only
  the drawing of the session, never another one.
- Unlocking, changing or deleting the heading makes draw forget the page: the
  question gets a new one.
- draw cannot take a page of a session back with undo; delete it in the Pages
  panel.
- A drawing has 500 pages at most. Then a new question gives a message, and draw
  stays on its page.
- Taking the picture can hold back the start of a stroke right after a page
  turn. It was measured only in a debug build on a PC.
- An address is written over in place, so a reader can see half a file until it
  is closed. On the desktop the file is replaced whole.
- A failed write is not repeated by itself, and it is forgotten when draw ends or
  another session starts. The drawing itself is in the files folder.
- The desktop lends no PDF.
- The times are given, not analysed.
