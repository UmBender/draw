---
id: ADR-T232-1
title: A session is a queue of messages and a heading names each page
status: accepted
kind: decision
date: 2026-12-30
task: T232
builds_on: [ADR-T264-1, ADR-T243-1, ADR-T283-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T232-1 A session is a queue of messages and a heading names each page

## Context

A study tool opens draw beside itself, names a question and gets the document and a picture of the
page back while draw stays open. An app opened in split screen returns no result. The system may end
draw between two messages. A page has no lasting id, and its number changes when pages are moved.

## Decision

- **One intent action**, `io.github.umbender.draw.action.SESSION`, with a version and a kind:
  `start`, `question` or `end`. The addresses go in the `ClipData`, by position (document, picture,
  PDF), so that the grants travel with them. Rust judges the whole message; Java only copies the PDF
  and hands the fields over.
- **A question starts its session** when that session is not running, so a message works after the
  system ended draw. The id and the drawing of the last session are kept in the state folder.
- **The heading is the identity of a page.** Each page of a question, blank or PDF, starts with a
  locked text that is exactly the reference. draw finds the page by it. The file format does not
  change, and the page is still found after it was moved, or after draw was closed.
- **Pages of a session are added outside undo**, as the pages of a PDF are.
- **The picture is taken in a later turn than the page change**, on the main thread, because the GPU
  context lives there. It has at most 4 million pixels. The PNG, the text of the document and the
  files are made on a worker thread. This is the part of "off the main thread" that can be kept.
- **Files are written whole to a private folder first**, then copied: by a worker of
  `SessionBridge.java` to a `content:` address, by the worker of draw to a file on the desktop.

## Alternatives considered

- **A result on exit** — it never arrives in split screen.
- **A table from question to page number** — wrong as soon as a page is moved in another run.
- **A page id in the file** — a new version of the format, for one use.
- **A picture drawn on a worker** — needs a second renderer or a second GPU context.
- **A question refused without a start** — the study tool cannot know that the system ended draw.

## Consequences

- The study tool can send only questions, and `end`.
- Who unlocks and deletes a heading makes draw forget the page: the question gets a new one.
- The read-back of the picture can delay one frame, after the new page is on the screen.
- Any app can start a session. It can only add a drawing; the open one is saved first.

## Rollback plan

Revert the task. Drawings made in a session stay valid: a heading is an ordinary locked text.
