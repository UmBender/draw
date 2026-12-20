---
id: T226
title: Tablet interaction proposal
status: todo
wave: 100
branch: task/T226-tablet-interaction-proposal
depends_on: []
adrs: []
feature: ""
tutorial: ""
tags: [task, proposal, android, ux]
---

# T226 Tablet interaction proposal

## Goal

A decided proposal, `docs/proposals/Tablet interaction proposal.md`, that says how draw is used on a tablet with a pen and fingers and no keyboard. draw was designed keyboard-first (keymaps, command palette, gesture macros), so most of its commands have no touch path today. The proposal surveys how pen-first note and drawing apps solve the same problems and ranks the ideas for draw, so that [[T230 Touch and pen input on Android]] and [[T231 Touch interface]] start from accepted decisions instead of guesses. Nothing is implemented in this task.

Part of the Android port, planned on 2026-12-19: [[T226 Tablet interaction proposal]] comes first, then T227–T233. The spec step of each task turns the draft below into acceptance criteria with tests.

## Known facts (2026-12-19)

- Target device: Lenovo Tab M11 (TB330FU), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), with its stylus. The owner writes maths by hand there today, in Nebo.
- What already carries over: the headless core ([[ADR-0003 Headless core and thin shell]]), the `Gpu` and `Platform` traits ([[ADR-T140-1 The Gpu and Platform traits]]), the OpenGL ES 3.0 backend over EGL ([[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]]), pen pressure ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]), pen samples in `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]) and device loss ([[ADR-T189-2 Device loss in the Gpu trait]]).
- Rules that hold: no new crate in a desktop build unless an ADR allows it ([[ADR-0014 Minimal dependencies and no unsafe]]); the file format promise ([[ADR-T108-1 The draw file format and its promise]]); the redraw budgets ([[ADR-T24-5 Redraw budgets]]); the binary limit ([[ADR-T82-1 Shipped binary limit of 20 MiB]]); Linux and Windows behaviour does not change.

## Spec (draft)

- **Survey.** For each app, what it does for: choosing tools and colours, undo and redo, selecting and moving, erasing (stylus button, flipped pen, eraser tool), pan and zoom, palm rejection, writing near the screen edge, pages and backgrounds, PDF annotation, and where the keyboard shortcuts go. Apps: Nebo, GoodNotes, Notability, Samsung Notes, OneNote, Squid, Xournal++ (touch mode), Write (Stylus Labs), Concepts, Excalidraw and tldraw on touch, Krita and Infinite Painter. Sources are the apps' own documentation and the Android stylus and Material guidelines; each claim cites its source.
- **Inventory.** Every command of draw today (keymap, palette, macros, menus) marked: needs a touch path, can stay keyboard-only on a tablet, or makes no sense on a tablet.
- **Ideas.** Ranked with the [[Proposal]] template (value, size, risk, score), grouped by area: tool bar and radial or floating menus, gestures (two-finger tap to undo, three-finger tap to redo, pinch, long press), pen versus finger roles (finger pans, pen draws), stylus button, hover, palm rejection, hit target sizes, text and TeX entry with the on-screen keyboard, one-handed and split-screen use.
- **Constraints the ideas are measured against:** the facts above; the desktop UI must not get worse; no new dependency without an ADR.
- **Outcome.** The owner fills the verdicts; the accepted ideas become the spec of T230 and T231 and, where they decide something lasting, ADRs.
- **Visual prototype (owner request, 2026-12-20).** A single self-contained HTML/CSS/SVG file, `docs/proposals/tablet-prototype.html` (no build step, no external dependencies or CDN links, opens directly in a browser), showing mockups for the Lenovo Tab M11 (landscape and portrait, split-screen, tool bar / floating or radial menu, colour and width picker, pen vs finger states, and TeX/text entry with the on-screen keyboard) with clickable tabs to switch between views. It does not need to implement real drawing; it is for visual validation of the proposal.

## Out of scope

- Code of any kind.
- Choosing the Android build and platform approach (T227, T229).

## Files owned

- `docs/proposals/Tablet interaction proposal.md`
- `docs/proposals/tablet-prototype.html`

## Subtasks (one commit each)

- [ ] spec — `docs(T226): …`
- [ ] tests — `test(T226): …`
- [ ] models — `feat(T226): …`
- [ ] behaviour — `feat(T226): …`
- [ ] quality — `chore(T226): …`
- [ ] docs — `docs(T226): …`

## Learning path

Settled in the spec step.

## Log
