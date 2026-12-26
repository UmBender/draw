---
id: T277
title: draw as a library
status: review
wave: 142
branch: task/T277-draw-as-a-library
depends_on: [T262]
adrs: ["[[ADR-T277-1 Another app can bring its own Android entry]]"]
feature: ""
tutorial: ""
tags: [task, android, architecture]
---

# T277 draw as a library

## Goal

Another app can depend on the crates of draw and open its own window, on Linux and on Android.

## Spec

- **AC-1** — With the feature `library`, draw does not define `__draw_android_main`, so the other app can. Without it nothing changes, and `default` stays empty. *Test:* `tests/android.rs`: `android_entry_is_left_to_the_app_with_the_library_feature`.

## Out of scope

- A stable interface: the other app pins a revision.
- Moving the drawing helpers of `shell` to a crate of their own.

## Files owned

- `Cargo.toml` (`[features]`), `src/lib.rs`, `tests/android.rs`

## Subtasks (one commit each)

- [x] spec
- [x] tests
- [x] behaviour
- [x] quality (no commit of its own: nothing left to change)
- [x] docs

## Log

- 2026-12-26 — The study tool of [[Study and exam proposal]] will reuse the window, renderer, font and touch input of draw, in a repository of its own (owner decision).
- 2026-12-26 — `scripts/check.sh` and `scripts/android.sh check --features library` pass. The other app opens its window on Linux and builds its APK on this revision.
