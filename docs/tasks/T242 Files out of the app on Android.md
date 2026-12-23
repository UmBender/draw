---
id: T242
title: Files out of the app on Android
status: todo
wave: 112
branch: task/T242-files-out-of-the-app-on-android
depends_on: [T241]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T242 Files out of the app on Android

## Goal

draw can save an image to the gallery, save any file to a folder the person chooses, and open Android's share screen. This task builds the bridge; the menu comes in [[T244 Export menu]].

Idea `X2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- `SafQueue` exists, tested and without a caller; `DrawActivity` is a thin `NativeActivity` that already registers native methods (`jni.rs`).
- Pass file paths over JNI, not bytes: Rust writes the file to the app cache, Java copies it out.
- Needs an ADR that builds on ADR-T229-1 and ADR-T236-1.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Requests.** `Platform` gains file requests with an id and results polled later, no-ops by default: save to gallery, save to a chosen folder, share. A result is done, cancelled or failed with a reason.
  *Test:* `android::storage::tests::file_request_results_match_their_ids`
- **AC-2** — **Gallery.** On Android 10 and later a PNG goes to `Pictures/draw` through `MediaStore`, without any permission. On Android 8 and 9 the same request opens the folder picker.
  *Test:* `android_gallery_uses_media_store_without_permissions` (tests/android.rs)
- **AC-3** — **Folder.** `ACTION_CREATE_DOCUMENT` with the suggested name and type; the bytes are written on a worker thread.
  *Test:* `android_activity_creates_documents_off_the_main_thread` (tests/android.rs)
- **AC-4** — **Share.** `ACTION_SEND` with a read grant, through a small content provider of our own, not exported, that serves only the share folder in the cache.
  *Test:* `android_share_provider_is_private_and_scoped` (tests/android.rs)
- **AC-5** — **Robust.** A result for an unknown id is ignored; an exception on the Java side becomes a failed result, never a crash; a second request while a picker is open is refused with a reason.
  *Test:* `android::storage::tests::unknown_and_repeated_requests_are_refused`
- **AC-6** — **Builds.** `scripts/android.sh build` makes the APK. No AndroidX, no Kotlin, no new crate, no new permission.
  *Test:* `android_manifest_requests_no_permissions` (tests/android.rs)

## Out of scope

- Menus. Opening files: [[T258 Photos and the camera]], [[T253 PDF pages from Android]].

## Files owned

- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/`
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `packaging/android/app/src/main/AndroidManifest.xml`
- `tests/android.rs`
- `crates/draw-sys/tests/unsafe_refs.rs` (if the check needs it)

## Subtasks (one commit each)

- [ ] spec — `docs(T242): …`
- [ ] tests — `test(T242): …`
- [ ] models — `feat(T242): …`
- [ ] behaviour — `feat(T242): …`
- [ ] quality — `chore(T242): …`
- [ ] docs — `docs(T242): …`

## Learning path

Settled in the spec step.

## Log
