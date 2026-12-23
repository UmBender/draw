---
id: ADR-T236-1
title: Android IME bridge and TeX accessory bar
status: accepted
kind: decision
date: 2026-12-22
task: T236
builds_on: [ADR-0003, ADR-0014, ADR-T29-2, ADR-T29-3, ADR-T31-1, ADR-T83-1, ADR-T227-1, ADR-T229-1, ADR-T230-1, ADR-T231-1, ADR-T234-1]
amends: [ADR-T227-1, ADR-T229-1, ADR-T231-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, input, ime, tex, ui]
---

# ADR-T236-1 Android IME bridge and TeX accessory bar

## Context

On Android the Text tool enters text-edit mode ([[ADR-T29-2 Text edit mode]])
but no keyboard opens. `NativeActivity` owns the input queue and has no view
with an `InputConnection`, so an IME has nowhere to commit text. The NDK's
`ANativeActivity_showSoftInput` cannot fix that: it only shows the keyboard,
and accents or whole-word commits still never arrive as key events.

TeX typing also needs `\`, `{`, `}`, `^`, `_` and `$`, which soft keyboards
bury two layers deep (`K1` in [[Tablet interaction proposal]]).

## Decision

1. **A thin Java activity.** `DrawActivity extends android.app.NativeActivity`
   in `packaging/android/app/src/main/java/io/github/umbender/draw/`, stock SDK
   only (no AndroidX, no Kotlin). It holds one 1×1 focusable view whose
   `BaseInputConnection` forwards to five native methods:
   `nativeImeCommit(String)`, `nativeImeCompose(String)`,
   `nativeImeFinishComposing()`, `nativeImeDelete(int before, int after)` and
   `nativeImeKey(int action, int keyCode, int metaState)`; a sixth,
   `nativeImeInset(int bottomPx)`, reports the keyboard height.
   Rust calls back `setImeVisible(boolean)` and `restartIme()`, which post to
   the UI thread.
2. **Keyboard type.** `TYPE_CLASS_TEXT | TYPE_TEXT_FLAG_MULTI_LINE |
   TYPE_TEXT_FLAG_NO_SUGGESTIONS | TYPE_TEXT_VARIATION_VISIBLE_PASSWORD`, with
   `IME_FLAG_NO_EXTRACT_UI | IME_FLAG_NO_FULLSCREEN | IME_FLAG_NO_ENTER_ACTION`.
   It asks for plain commits instead of autocorrected TeX. Composition is still
   handled, because a keyboard may ignore the hint.
3. **Registration.** `ANativeActivity_onCreate` calls `RegisterNatives` on the
   activity's class. `NativeActivity` opens the library itself, so
   `Java_…` symbols would not resolve without a second `loadLibrary`. The
   natives reach the app through a process-wide `Mutex<Option<Weak<_>>>` to the
   existing `NativeAppBridge`: a late callback finds nothing instead of freed
   memory, and a recreated activity replaces the old one.
4. **JNI by table slot.** No `jni` crate. The function-table slots used are
   named constants, pinned by a host test. Every up-call is followed by an
   exception check and clear. The app thread attaches once and detaches when
   it exits.
5. **Pure decoding.** `android/ime.rs` holds `ImeEvent` and `ImeState`, with no
   FFI. Text becomes `RawEvent::Char` without a key; `\n` becomes Enter, `\t`
   Tab; other control characters are dropped. Composition is replayed as the
   difference from the last composed text (Backspaces for the changed tail,
   then characters). IME events are ignored while the keyboard is not
   requested, so a late Backspace cannot delete a selected shape.
6. **`Platform` methods**, all no-ops on desktop: `set_ime_visible(bool)`,
   `restart_ime()` and `ime_inset_bottom_dp() -> f32`.
7. **Show and hide are edges**, decided by a pure `ImeSync`. Entering text-edit
   mode shows the keyboard and leaving it hides it. A press on the canvas while
   editing asks again, so a keyboard the user dismissed comes back with a tap.
   Dismissing the keyboard does not end the edit.
8. **Insets.** The keyboard height is kept apart from `SafeInsets`, so the dock
   does not move when it opens. The bar sits above
   `max(safe bottom, IME bottom)`, not their sum: the IME inset already covers
   the navigation bar, and before Android 15 `ContentRect` may shrink too. API
   26–29 has no `Type.ime()`; there the height is the system inset minus the
   stable inset.
9. **Accessory bar.** One 48 dp row in `tablet_ui.rs`, shown whenever a text
   block is open in tablet mode. Controls that do not fit move into the `αβ`
   popover in a fixed order; there is no scrolling. Keys act through existing
   events: inserts are `InputEvent::Paste` plus `ArrowLeft` to place the caret,
   `A−`/`A+` are `Ctrl+[`/`Ctrl+]`, Cancel is `Ctrl+Z`, Done is `Escape`.
10. **View lift.** A middle-button pan through the editor, which leaves the
    block open. It runs only when the caret's world position or the bar's top
    changes, so it never fights a manual pan. The view is not moved back
    afterwards.

## Alternatives considered

- **`ANativeActivity_showSoftInput` alone** — no `InputConnection`, so no
  accents, no word commits and no keyboard height.
- **GameActivity / GameTextInput** — AndroidX dependency, and replaces the
  input queue of [[ADR-T229-1 Android Platform backend and lifecycle]].
- **An `EditText` overlay** — a second copy of the text and caret to keep in
  step with the editor.
- **Adding the IME height to `SafeInsets.bottom`** — moves and reflows the dock
  each time the keyboard opens.
- **A scrolling bar** — hides Done, and needs drag handling on every key.

## Consequences

- The APK now contains Java, so changes to it need `scripts/android.sh build`,
  not only `check`.
- Text decoding, show/hide, bar layout and lift are tested on Linux. The Java
  class and the JNI calls are only compiled there; Gboard and ZUI 17 behaviour
  is a manual check on the tablet.
- `deleteSurroundingText` counts UTF-16 units and `draw` deletes characters, so
  a keyboard that deletes an emoji this way removes one character too many.
- Paste uses the clipboard `AndroidPlatform` already has, which is internal to
  the app. Text copied in other apps needs a later task.

## Rollback plan

A new ADR reverting this one plus `git revert` of the T236 commits, which
restores `android.app.NativeActivity` in the manifest. Desktop is unaffected.
