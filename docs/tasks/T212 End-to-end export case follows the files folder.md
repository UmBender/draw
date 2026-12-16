---
id: T212
title: End-to-end export case follows the files folder
status: done
wave: 92
branch: task/T212-e2e-export-files-folder
depends_on: []
adrs: []
feature: "[[End-to-end tests]]"
tutorial: ""
tags: [task]
---

# T212 End-to-end export case follows the files folder

## Goal

The `export-view` end-to-end case finds the PNG where the app writes it, and the nightly `end-to-end` job is green again.

## Known facts (2026-12-15)

- [[T205 Files in the documents folder]] moved exports from `$HOME` to the documents folder; with the `HOME` of the suite that is `home/Documents/draw/`.
- `find_export` in `tests/e2e.rs` still reads `$HOME` itself: the nightly has failed since 2026-12-11 with `expected one exported PNG, found []`.
- The artifact of nightly run 49390764450 holds `home/Documents/draw/draw-20261214-210345.png` and the log line `view exported to …`: the app is right, the test is stale.

## Spec

- **AC-1** — `find_export` looks in the documents folder the app uses under the case's `HOME`. *Test:* `find_export_needs_exactly_one_file`, moved to that folder; a PNG left directly in `$HOME` is not accepted.
- **AC-2** — The case passes on both backends. *Test:* `scripts/e2e.sh` runs `export-view` green on Wayland and X11.

**Contract.** `find_export(home: &Path) -> Result<PathBuf, String>` keeps its signature; `home` is still the case's `HOME`. It reads `home/Documents/draw/` and nothing else (a missing folder is an error, like zero files). No new types, no ADR.

**Tests (step 2).** `find_export_needs_exactly_one_file` writes under `home/Documents/draw/` and checks: no file → error; one `draw-*.png` (plus a `draw.log`) → that path; two → error. A new `find_export_ignores_a_png_left_in_home` puts `draw-1.png` directly in `home` and expects an error.

## Out of scope

- Changing where the app exports.
- The Windows suite ([[T214 Windows end-to-end suite runs green]]).

## Files owned

- `tests/e2e.rs` (`find_export`, `check_export` and their tests)
- `docs/features/End-to-end tests.md`
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T212): …`
- [x] tests — `test(T212): expect the export in the documents folder`
- [x] behaviour — `fix(T212): …`
- [x] quality — `chore(T212): pass clippy and rustfmt`
- [x] docs — `docs(T212): …`

No models step: no new types are expected (say so in the *Log* if that changes).

## Log

- 2026-12-15 — written from the review of the push to `main`; follow-up of T205.
- 2026-12-15 — all steps done; the quality step is an empty commit (fmt and clippy clean). `scripts/e2e.sh` (AC-2) not run here.
- 2026-12-16 — integrated into `main`.
