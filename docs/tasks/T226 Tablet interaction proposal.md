---
id: T226
title: Tablet interaction proposal
status: review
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

## Spec

- **AC-1 (Proposal structure & template)** — `docs/proposals/Tablet interaction proposal.md` follows `docs/templates/Proposal.md` strictly: YAML frontmatter (`title`, `task: "[[T226 Tablet interaction proposal]]"`, `date`, `status: awaiting-verdicts`, `tags: [proposal]`), sections *Limits every idea is measured against*, *Survey*, *Command inventory*, *How the ideas are scored*, *Ranking*, *Recommended short list*, *Decisions for the owner*, and *Ideas* grouped by area. Every `### ` idea heading contains all nine template fields (**Value**, **Problem**, **In use**, **Size**, **Cost**, **Risk**, **Extends**, **Dependency**, **Budgets**). Links to `tablet-prototype.html`.
  *Check:* Python script verifies frontmatter, required headings, all 9 fields under every `### ` idea, that every `[[wikilink]]` resolves to an existing note in `docs/`, and that `tablet-prototype.html` is linked.
- **AC-2 (App survey & cited sources)** — Surveys all 13 apps — Nebo, GoodNotes, Notability, Samsung Notes, OneNote, Squid, Xournal++ (touch mode), Write (Stylus Labs), Concepts, Excalidraw (touch), tldraw (touch), Krita, and Infinite Painter — across all 10 interaction topics: choosing tools and colours, undo and redo, selecting and moving, erasing (stylus button, flipped pen, eraser tool), pan and zoom, palm rejection, writing near the screen edge, pages and backgrounds, PDF annotation, and where keyboard shortcuts go on touch. References Android stylus/input and Material Design touch target guidelines. Every factual claim cites its official documentation URL (explicitly marking any claim that could not be fetched live in unattended mode).
  *Check:* Python script verifies all 13 app names, all 10 topics, Android/Material guideline references, and URL citations appear in the *Survey* section.
- **AC-3 (Complete command inventory)** — Inventories every command and interaction entry point of `draw` today by reading `crates/draw-core/src/core/command.rs` (`Command` enum), `crates/draw-core/src/core/keymap.rs` (bindings and gesture macros), `crates/draw-core/src/core/command_palette.rs`, `crates/draw-core/src/core/sheet.rs`, `src/shell/toolbar.rs`, and shell-intercepted shortcuts in `src/shell/app.rs`. Every entry is marked `needs touch path`, `keyboard-only`, or `not applicable on tablet`, with rationale and (when `needs touch path`) the idea ID(s) covering it.
  *Check:* Python script parses every variant of `enum Command` in `crates/draw-core/src/core/command.rs` and verifies each variant appears in the inventory table with one of the three valid dispositions.
- **AC-4 (Scored ranking, short list & constraints)** — Ideas cover all required areas (tool bar and radial/floating menus; gestures: two-finger tap undo, three-finger tap redo, pinch, long press; pen vs finger roles, stylus button, hover, palm rejection; hit target sizes and screen-edge ergonomics; text and TeX entry with the on-screen keyboard; one-handed and split-screen use) and are measured against the known constraints (Lenovo Tab M11 1920×1200 Android 15 Mali-G52, desktop UI must not get worse, `ADR-0014`, `ADR-T108-1`, `ADR-T24-5`, `ADR-T82-1`). Scoring uses `docs/templates/Proposal.md`: `value` 1–5, `cost = size (S=1, M=2, L=4) + risk (low=0, medium=1, high=2)`, `score = value / cost`. The ranking table has one row per idea, sorted descending by score, with `Verdict` set to `pending` for the owner. *Recommended short list* has at most five entries, all present in the ranking table.
  *Check:* Python script verifies 1:1 correspondence between `### ` ideas and ranking rows, exact cost/score math, descending sort order, all verdicts `pending`, and short list length ≤ 5 with all entries in the table.
- **AC-5 (Self-contained visual prototype)** — `docs/proposals/tablet-prototype.html` is a single self-contained HTML/CSS/SVG file (no build step, zero external dependencies/CDNs/URLs in resource tags or CSS) that opens directly in a browser. It models the Lenovo Tab M11 (TB330FU) 11-inch 1920×1200 (16:10) device frame and matches `draw`'s existing palette and theme tokens from `crates/draw-core/src/theme.rs` and `crates/draw-core/src/core/palette.rs`, with a light/dark theme toggle.
  *Check:* Python script checks well-formed HTML structure, zero external resource URLs (`http://`, `https://`, protocol-relative `//`), Lenovo Tab M11 / 1920×1200 frame metadata, theme toggle control, and palette hex tokens matching `theme.rs` / `palette.rs`.
- **AC-6 (Six interactive prototype views)** — `docs/proposals/tablet-prototype.html` provides clickable tabs switching between six mockup views (visual validation only; no real drawing engine required):
  1. **Landscape writing** — main canvas with hand-drawn math notes, compact floating/docked toolbar, undo/redo, page indicator, pen hover/active state.
  2. **Portrait** — narrower layout with reflowed/collapsible toolbar.
  3. **Split-screen** — half-width canvas beside a PDF/problem statement.
  4. **Menus & pickers** — colour/width popover, tool options, radial or floating quick menu, touch-sized command palette.
  5. **Text & TeX entry** — on-screen keyboard open with formula bar and quick LaTeX symbols.
  6. **Gestures & palm rejection** — visual legend (pen draws, finger pans/pinches, 2-finger tap undo, 3-finger tap redo, stylus button erase, edge safe zones).
  *Check:* Python script verifies all 6 view tabs, corresponding view panels, tab-switching JS, and representative SVG/UI elements for each view.
- **AC-7 (Docs-only scope & green gates)** — No Rust code, `Cargo.toml`, or existing tests are changed (`git diff --name-only main` contains only *Files owned* plus this task note), and `scripts/check.sh` passes green.
  *Check:* `git diff --name-only main` and `scripts/check.sh`.

This task produces a proposal document and a standalone HTML visual prototype, with no Rust code (*Out of scope: Code of any kind*; `tests/` is not in *Files owned*). Following [[T72 Feature proposal]] and [[Workflow]], the *Tests*, *Models*, *Behaviour*, and Rust *Quality* steps have no code to act on and are skipped; the automated Python checks above and `scripts/check.sh` run in the *verify & review* step and are reported in the *Log*.

**Outcome:** The owner inspects `docs/proposals/tablet-prototype.html` in a browser and fills the `Verdict` column (`accepted` / `later` / `rejected`) in `docs/proposals/Tablet interaction proposal.md`; accepted ideas become the spec of [[T230 Touch and pen input on Android]] and [[T231 Touch interface]] and, where lasting, ADRs.

## Out of scope

- Code of any kind.
- Choosing the Android build and platform approach (T227, T229).

## Files owned

- `docs/proposals/Tablet interaction proposal.md`
- `docs/proposals/tablet-prototype.html`

## Subtasks (one commit each)

- [x] spec — `docs(T226): specify tablet interaction proposal acceptance criteria`
- [x] proposal — `docs(T226): write tablet interaction proposal`
- [x] prototype — `docs(T226): add tablet UI visual prototype`
- [x] verify & review — `docs(T226): verify acceptance criteria and mark for review`

Skipped code steps (no Rust code in scope): `tests`, `models`, `behaviour`, Rust `quality`.

## Learning path

None: a docs-only proposal task (no user-facing code shipped; T230 and T231 add tutorials when implemented).

## Log

- 2026-12-20 — Branched `task/T226-tablet-interaction-proposal` from `main`, refined spec into AC-1..AC-7 (incorporating owner's 2026-12-20 visual prototype requirement), set `status: in-progress`, and split remaining work into `proposal`, `prototype`, and `verify & review` commits (skipping code-only workflow steps per [[T72 Feature proposal]]).
- 2026-12-20 — Wrote `docs/proposals/Tablet interaction proposal.md` covering the 13-app × 10-topic survey, Android/Material guidelines, full 44-variant `Command` plus non-`Command` inventory, 19 scored ideas (`Verdict: pending`), 5-item short list, and owner decisions; checked all wikilinks, template fields, command coverage, and ranking math. Next: `prototype` (`docs/proposals/tablet-prototype.html`).
- 2026-12-20 — Added self-contained visual prototype `docs/proposals/tablet-prototype.html` (Lenovo Tab M11 1920×1200 frame, Kanagawa Dragon palette tokens from `theme.rs`/`palette.rs`, dark/light theme toggle, dock/collapse/safe-zone toggles, and all 6 interactive mockup views: landscape writing, portrait, split-screen, menus & pickers, text & TeX entry, and gestures & palm rejection; zero external dependencies). Fixed radial menu caption placement in View 4 to avoid overlapping the dial. Next: `verify & review`.
- 2026-12-20 — Verified AC-1..AC-7 directly against the source files and vault notes: template structure, all 9 fields across 19 ideas, all 47 wikilinks resolving (including `#Limits` anchors), 13 apps × 10 topics with offline-cited official URLs, all 44 `Command` variants plus non-`Command` entry points from `keymap.rs`/`sheet.rs`/`command_palette.rs`/`toolbar.rs`/`app.rs`, exact ranking cost/score math and descending sort with all verdicts `pending` and 5-item short list, self-contained HTML/CSS/SVG prototype with zero external URLs matching `theme.rs`/`palette.rs` Kanagawa Dragon tokens across all 6 interactive views, docs-only diff (`git diff --name-only main`), and `scripts/check.sh` green. Set `status: review`. Manual checks for owner: open `docs/proposals/tablet-prototype.html` in a browser (or on Lenovo Tab M11) and fill `Verdict` (`accepted` / `later` / `rejected`) in `docs/proposals/Tablet interaction proposal.md` before T230/T231.
