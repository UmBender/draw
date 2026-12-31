---
id: ADR-T264-1
title: Files from other apps are copied and judged by content
status: accepted
kind: decision
date: 2026-12-30
task: T264
builds_on: [ADR-0014, ADR-T240-1, ADR-T253-1, ADR-T258-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, files]
---

# ADR-T264-1 Files from other apps are copied and judged by content

## Context

Another app can hand draw a PDF, an image or a `.draw` file
([[T264 Open and receive files from other apps]]). Until now draw asked for every file and
knew what it would get. Here the other app starts, at any time, and its address, type and
name cannot be trusted. `.draw` has no registered type, and a content address often hides
the name, so the system cannot tell a drawing from another unknown file.

## Decision

1. **Offered for** `VIEW` and `SEND` of `application/pdf` and `image/*`, and `VIEW` of
   `application/octet-stream`. One file at a time: no `SEND_MULTIPLE`.
2. **One draw.** `launchMode="singleTask"`; a file for the running app comes by
   `onNewIntent`. A recreated activity, or one started from the recent apps, does not take
   its intent again.
3. **Copied first.** `IncomingBridge.java` accepts only a `content:` address that is not one
   of draw's own providers. Its worker copies the file to `cache/incoming/<id>`, a name made
   from a number alone, and stops at 256 MiB. A copy that fails is removed. The first copy of
   a process clears what an earlier one left.
4. **One native result per file**, `nativeIncoming(id, outcome, text)`, in the shape of the
   other bridges. `IncomingFiles` in `draw-sys` takes each id once and in rising order.
5. **The content decides.** Rust reads the first bytes: a PDF or image signature wins over
   the type the other app gave; with no signature, `application/pdf` and `image/*` are
   believed, and the rest is taken for a drawing, which the parser accepts or refuses.
6. **The bridges of PDF and images are reused.** Rust moves the copy into the folder of a
   normal request, and Java starts after its own copy step. There is no second decoder.
7. **Order in the shell.** `IncomingDesk` waits for a gesture and for a running PDF import,
   closes what is open, saves the open drawing, and only then opens the file. When that save
   fails, the open drawing stays and a message says so.

## Alternatives considered

- **Read the address directly, with no copy** — the grant ends with the activity, and a slow
  provider would hold the reader.
- **Trust the type or the extension** — chat apps often send `application/octet-stream`, and
  the name may be missing.
- **`VIEW` of `*/*`** — draw would be offered for every file.
- **A path pattern for `.draw`** — it does not match content addresses that hide the name.

## Consequences

- draw shows up as a choice for other files of unknown type. Opening one gives a message and
  changes nothing.
- An app that gives a `.draw` another type, such as `text/plain`, does not offer draw.
- A file larger than 256 MiB is refused with a message.
- A copy that runs while the system ends the app is lost; the person opens the file again.
- [[T232 Stroke times and session mode]] can use the same entry.
