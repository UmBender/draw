---
id: T260
title: Settings that are remembered
status: ready
wave: 130
branch: task/T260-settings-that-are-remembered
depends_on: [T259]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T260 Settings that are remembered

## Goal

What a finger does, the place of the dock, the writing hand, smoothing and dots are chosen in one panel, in full sentences, and kept when draw closes.

Idea `O1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Panel.** *Settings* in the drawing menu shows the five settings with their present values.
  *Test:* `shell::settings::tests::panel_shows_every_setting`
- **AC-2** — **Kept.** They are saved to a small file in the state folder and loaded at start.
  *Test:* `shell::settings::tests::settings_round_trip`
- **AC-3** — **Damaged file.** Unknown keys are ignored; a damaged file gives the defaults and is not overwritten until a setting changes.
  *Test:* `shell::settings::tests::damaged_file_gives_the_defaults`

## Out of scope

- The desktop interface.

## Files owned

- `src/shell/settings.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/drawing_menu.rs`
- `src/shell/tablet_ui.rs`
- `src/shell/touch.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T260): …`
- [ ] tests — `test(T260): …`
- [ ] models — `feat(T260): …`
- [ ] behaviour — `feat(T260): …`
- [ ] quality — `chore(T260): …`
- [ ] docs — `docs(T260): …`

## Learning path

Settled in the spec step.

## Log
