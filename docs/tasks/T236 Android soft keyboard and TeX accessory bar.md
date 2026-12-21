---
id: T236
title: Android soft keyboard and TeX accessory bar
status: ready
wave: 106
branch: task/T236-android-soft-keyboard-and-tex-bar
depends_on: [T229, T231]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, input, ime, tex]
---

# T236 Android soft keyboard and TeX accessory bar

## Goal

Selecting the Text tool and tapping the canvas (or an existing text block, shape, or grid cell) on Android automatically opens the soft keyboard (IME), routes typed text and editing keys into `draw`'s text-edit mode, keeps the edited block visible above the keyboard, and displays the `48 dp` TeX & text-edit accessory bar from `K1` in [[Tablet interaction proposal]].

## Feedback from device testing (2026-12-21, Lenovo Tab M11)

- Tapping the Text tool and tapping on the canvas enters text-edit mode, but Android's on-screen keyboard does not open because `NativeActivity` does not invoke `InputMethodManager` automatically.
- Implements `K1` ("On-screen keyboard integration and TeX formula accessory bar") from [[Tablet interaction proposal]] and matches the IME accessory bar in [tablet-prototype.html](../proposals/tablet-prototype.html).

## Spec (draft)

- **AC-1 (IME architecture ADR)** — Record `ADR-T236-1` specifying the minimal zero-AndroidX Java/JNI `InputMethodManager` + `WindowInsets.Type.ime()` bridge (e.g. a thin `DrawActivity extends NativeActivity` in `packaging/android/` with zero external dependencies), how text-edit enter/exit requests show/hide the IME, and how committed UTF-8 text / backspace / enter / escape map into `RawEvent` / `InputEvent`.
- **AC-2 (Platform IME contract & host-testable state)** — Extend `Platform` (default no-op on desktop) and `AndroidPlatform` with `set_ime_visible(bool)` and `ime_inset_bottom_dp() -> f32` (plus pure IME text-commit / backspace / enter decoding in `crates/draw-sys/src/android/`), unit-tested on Linux.
- **AC-3 (Automatic show/hide on text-edit mode)** — In `src/shell/app.rs`, entering `Editor::text_edit().is_some()` calls `platform.set_ime_visible(true)` and leaving text-edit mode calls `platform.set_ime_visible(false)`; tapping with the Text tool on Android opens the soft keyboard reliably.
- **AC-4 (Android JNI / `InputMethodManager` bridge & IME inset)** — Add the thin zero-dependency `NativeActivity` Java bridge in `packaging/android/` and JNI hooks in `crates/draw-sys/src/android/` to show/hide the soft keyboard, forward committed Unicode characters (including Portuguese accents and Gboard/ZUI 17 commits) and Backspace/Enter into the event queue, and report live `WindowInsets.Type.ime()` bottom height.
- **AC-5 (TeX & text-edit accessory bar above the IME)** — Render and route a `48 dp` accessory bar docked above `ime_inset_bottom_dp` (and previewable on desktop with `--tablet-ui` whenever text-edit mode is active) with: `$`, `$$`, `\`, `{ }`, `^`, `_`, `\frac{}{}`, `\sum`, `\int`, `αβ` Greek/symbol popover, `A−` / `A+` text size, `Paste`, `Cancel`, and **Done** — plus automatic viewport shift when the active text block would be covered by the IME + bar.
- **AC-6 (Quality gates & desktop isolation)** — All host unit tests, `scripts/check.sh`, and `scripts/android.sh check` stay green; zero external Rust or Maven/AndroidX dependencies; desktop Linux and Windows typing behaviour is unchanged.

## Out of scope

- Handwriting-to-TeX recognition (`K2`, rejected in [[Tablet interaction proposal]]).
- Rich pre-edit underline rendering for CJK composition (standard commit/replace text suffices for Latin + TeX).

## Files owned

- `packaging/android/app/src/main/AndroidManifest.xml`
- `packaging/android/app/src/main/java/` (thin zero-dep `DrawActivity` subclass of `NativeActivity`)
- `crates/draw-sys/src/platform.rs` (default IME methods)
- `crates/draw-sys/src/android/` (JNI / IME state & decoder)
- `src/shell/tablet_ui.rs` (TeX accessory bar layout & routing)
- `src/shell/app.rs` (text-edit IME show/hide sync & viewport lift)
- `docs/decisions/ADR-T236-1*.md`
- `docs/tasks/T236 Android soft keyboard and TeX accessory bar.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T236): specify Android soft keyboard and TeX bar criteria and ADR`
- [ ] tests — `test(T236): add failing tests for IME state and TeX accessory bar`
- [ ] models — `feat(T236): add IME platform methods and accessory bar models`
- [ ] behaviour — `feat(T236): implement Android IME bridge and TeX accessory bar`
- [ ] quality — `chore(T236): pass clippy, rustfmt, and Android cross-check`
- [ ] docs — `docs(T236): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): extends [[Touch interface]] and [[Text blocks]] / [[TeX formulas]] on Android.

## Log

- 2026-12-21 — Created task from live Lenovo Tab M11 testing feedback: tapping the Text tool must open the Android soft keyboard, plus the `K1` TeX accessory bar from `docs/proposals/Tablet interaction proposal.md`.
