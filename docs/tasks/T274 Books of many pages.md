---
id: T274
title: Books of many pages
status: in-progress
wave: 130
branch: task/T274-books-of-many-pages
depends_on: [T254]
adrs: ["[[ADR-T274-1 A book of many pages never holds the loop]]"]
feature: "[[PDF lists]]"
tutorial: ""
tags: [task, android, performance]
---

# T274 Books of many pages

## Goal

A PDF of hundreds of pages converts fast, and opening, saving and turning its
pages never stop the app.

## Spec

- **AC-1** — Android closed the app when the drawings screen opened: a long save does not hold the loop.
  - `regression_t274_a_long_save_does_not_hold_the_drawings_screen` (`drawing_store`)
  - `list_is_read_again_when_the_save_ends` (`app`)
- **AC-2** — A file opens without decoding its images, and a damaged one is still refused.
  - `stored_image_is_checked_without_decoding`, `damaged_image_is_refused_at_load` (`image`, `background`)
  - `base64_round_trip_and_fuzz_bytes` (kept)
- **AC-3** — Pages convert fast: `android_pdf_pages_use_the_fast_png_writer` (`tests/android.rs`).
- **AC-4** — Dark paper costs little: `dark_image_equals_dark_pixels` (`image`).
- **AC-5** — A slow save waits longer: `slow_save_waits_longer_for_the_next` (`drawing_store`).
- **AC-6** — A card of a large file is read on a thread: `large_drawing_preview_is_read_on_a_thread`, `open_drawing_preview_needs_no_file` (`drawings_screen`).
- **AC-7** — The APK is optimised: `android_script_supports_all_subcommands_and_reports_missing_tools` (changed).

## Files owned

- `crates/draw-core/src/core/background.rs`, `image.rs`, `snapshot.rs`
- `src/shell/drawing_store.rs`, `drawings_screen.rs`, `pdf_chooser.rs`, `app.rs`
- `packaging/android/…/PngWriter.java` (new), `PdfBridge.java`
- `scripts/android.sh`, `tests/android.rs`

## Subtasks (one commit each)

- [ ] spec
- [ ] tests
- [ ] behaviour
- [ ] quality
- [ ] docs

## Log

- 2026-12-24 — Reported by the owner: the app closed on the list, pages convert and turn slowly. The trace of Android (ANR) shows `open_drawings` → `DrawingStore::flush` → `encode_base64`.
- 2026-12-24 — No snapshot for the regression: the bug is the time a save takes, which the test makes long.
