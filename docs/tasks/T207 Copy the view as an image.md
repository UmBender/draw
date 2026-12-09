---
id: T207
title: Copy the view as an image
status: done
wave: 87
branch: task/T207-copy-the-view-as-an-image
depends_on: []
adrs: ["ADR-T207-1"]
feature: "[[Editing tools]]"
tutorial: ""
tags: [task]
---

# T207 Copy the view as an image

## Goal

`Ctrl+Shift+C` with nothing selected puts the view (what is on screen, as
`Ctrl+E` writes it) on the system clipboard as a PNG.

## Known facts (2026-12-09)

- `Ctrl+Shift+C` copies the selection as a PNG (T115, ADR-T115-1) and does
  nothing without a selection (`copy_image_with_nothing_selected_does_nothing`).
- `Ctrl+E` reads the document layer back and encodes it with the `png`
  crate (ADR-T92-1, ADR-T92-2).
- The clipboard already serves `image/png` on Wayland and X11 (T143, T170).

## Spec

Owner decisions are marked (owner).

- **AC-1** (owner) — With nothing selected, `Ctrl+Shift+C` offers the same
  image `Ctrl+E` would write, as `image/png`; a notice confirms it. With a
  selection it copies the selection as before.
- **AC-2** (owner) — The whole drawing is copied with `Ctrl+A` then
  `Ctrl+Shift+C`; no extra binding.
- **AC-3** — Pasting into another app gives the image, on native Wayland and
  X11 (checked by hand).

Settled in [[ADR-T207-1 Copy the view through the Ctrl+E readback]].

Tests named per criterion: AC-1 `copy_image_with_nothing_selected_asks_for_the_view`,
`copy_image_with_a_selection_asks_once_for_its_box` (kept),
`copy_view_is_refused_during_text_edit`, `view_wanted_arms_on_copy_view`,
`view_wanted_drops_requests_that_may_not_export`,
`view_copy_log_line_names_the_size_or_the_error`; AC-2 the same keymap test
(`resolve(Key::C, CTRL_SHIFT)`), no new binding. AC-3 checked by hand.

Replaces `copy_image_with_nothing_selected_does_nothing`.

## Out of scope

- Copying as SVG; pasting images into draw.

## Files owned

- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/machine/effect.rs`,
  `src/shell/app.rs`, `src/shell/export.rs`
- `README.md`, `docs/features/Editing tools.md`, `docs/features/Contest cheat sheet.md`,
  `docs/features/PNG export.md`
- `tests/fuzz.rs` (owner, 2026-12-09: `copy_image_requests_never_change_the_editor`
  asserted the old empty answer)
- this note, and new `ADR-T207-<n>` notes

## Subtasks (one commit each)

- [x] spec — `docs(T207): specify copying the view acceptance criteria`
- [x] tests — `test(T207): add failing tests for copying the view`
- [x] models — `feat(T207): add the view copy effect and pending state`
- [x] behaviour — `feat(T207): copy the view when nothing is selected`
- [x] quality — skipped: fmt, clippy (Linux and Windows) and docs were clean after the behaviour commit
- [x] docs — `docs(T207): update the notes for copying the view`

## Log

- 2026-12-09 — note written with the owner.
- 2026-12-09 — implemented. `Effect::CopyView` from `ask_copy_image`
  without a selection; `ViewWanted { file, clipboard }` replaces the
  `export_pending` flag and `serve_view` reads the view back once for both.
  `tests/fuzz.rs` added to *Files owned* (owner): its property asserted the
  old empty answer. fmt, clippy (Linux and Windows), docs and the copy fuzz
  property (2000 cases) green; `cargo test --workspace` green except
  `generated_code_matches_the_checked_in_files`, already failing on `main`.
  AC-3 (paste into another app) not yet checked by hand.
- 2026-12-09 — AC-3 checked by the owner on the desktop: the view pastes into another app. Merged into `main` (conflicts in README, PNG export note and an `app.rs` comment, from T205).
