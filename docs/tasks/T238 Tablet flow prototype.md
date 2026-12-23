---
id: T238
title: Tablet flow prototype
status: review
wave: 108
branch: task/T238-tablet-flow-prototype
depends_on: [T237]
adrs: []
feature: ""
tutorial: ""
tags: [task, proposal, android, ux]
---

# T238 Tablet flow prototype

## Goal

An interactive prototype, `docs/proposals/tablet-flows-prototype.html`, that the
owner opens in a browser to try the menus proposed by
[[T237 Tablet flow survey]] and judge them before anything is built.

## Spec

- **AC-1 (Self-contained)** — One HTML file, no build step, no network request.
  *Check:* no external URL in it; it opens from `file://`.
- **AC-2 (Every idea can be tried)** — Each idea of the proposal that has a
  visible part can be reached by clicking through the device, and has an entry in
  the flow list that opens it directly.
  *Check:* browser script that walks the flow list.
- **AC-3 (Working flows)** — Menus lead somewhere: exporting ends in a result
  message, inserting an image puts it on the page, renaming changes the title,
  and Back closes the topmost layer. The pen draws on the canvas.
  *Check:* browser script.
- **AC-4 (Today beside proposed)** — Each flow can show the current interface,
  captured from the running app, next to the proposal.
- **AC-5 (Real constraints)** — 48 dp targets, the theme's colours, and the three
  window sizes of [[T231 Touch interface]]: landscape, portrait and split screen.
  *Check:* browser script measures the targets and looks for overflow.
- **AC-6 (Docs only)** — Only the files owned change.

The *tests*, *models*, *behaviour* and *quality* steps are skipped: there is no
Rust code, as in [[T226 Tablet interaction proposal]].

## Out of scope

- Code of the app. Android's own screens (share sheet, photo picker, file picker)
  are drawn as stand-ins and marked as such.

## Files owned

- `docs/proposals/tablet-flows-prototype.html`
- `docs/proposals/Tablet flows proposal.md` (corrections found while prototyping)

## Subtasks (one commit each)

- [x] prototype — `docs(T238): add the tablet flow prototype`
- [x] images and PDF — `docs(T238): extend the tablet flows to images and PDF`

## Learning path

None: a proposal, no user-facing code.

## Log
- 2026-12-22 — Built the prototype: 14 flows, three window sizes, the open
  decisions 1, 3, 6 and 7 as switches, and captures of the current interface.
  Checked with a script in headless Chromium: every flow in every size (targets,
  8 dp gaps in the dock, nothing outside the screen), 21 interaction checks, no
  script error and no network request. Not tried on the tablet.
- 2026-12-22 — Building it corrected two points of the proposal: five shape
  buttons do fit in landscape if zoom leaves the dock (decision 6), and portrait
  has no room for *Redo*.
- 2026-12-22 — The owner accepted the first round and asked for more on images and
  PDF: solving lists and writing on images. Verdicts recorded; ideas L1 to L3, I1
  and I2, decisions 8 to 11 and a note on a later study mode added to the proposal.
  The prototype gained the PDF page chooser, any number of pages, images that move,
  resize and crop, the camera and files from other apps. Same script, now with 40
  checks. PDF pages and photos in it are drawn samples, not real files.
