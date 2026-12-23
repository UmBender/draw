---
id: T258
title: Photos and the camera
status: todo
wave: 128
branch: task/T258-photos-and-the-camera
depends_on: [T257]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T258 Photos and the camera

## Goal

draw can ask Android for a photo from the gallery, from a file or from the camera, in any format the tablet reads, and gets a PNG of a reasonable size with the right side up.

Idea `I2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- `ImageDecoder` (Android 9 and later) and `BitmapFactory` with `ExifInterface` from `android.media` (Android 8). Whether `ImageDecoder` applies the rotation by itself was not confirmed: check the documentation in the SDK sources, and leave the device test to the owner.
- The photo picker without AndroidX: `MediaStore.ACTION_PICK_IMAGES` on Android 13 and later, `ACTION_OPEN_DOCUMENT` before.
- If the manifest declares the camera permission the camera intent needs it granted: do not declare it.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Sources.** Requests for the photo picker, an image file and the camera app. No permission is asked.
  *Test:* `android::images::tests::sources_map_to_requests`
- **AC-2** — **Formats.** Anything Android decodes (JPEG, WebP, HEIF, PNG) becomes a PNG in the cache, on a worker thread.
  *Test:* `android_images_convert_on_a_worker` (tests/android.rs)
- **AC-3** — **Size.** Scaled down to at most 2560 px a side, before the whole image is in memory.
  *Test:* `android::images::tests::target_size_is_limited`
- **AC-4** — **Right side up.** The rotation noted in the photo is applied once, on Android 8 too.
  *Test:* `android_images_apply_the_photo_rotation` (tests/android.rs)
- **AC-5** — **Camera.** The camera writes to a file of our provider; cancelling leaves no file behind.
  *Test:* `android::images::tests::cancelled_capture_leaves_no_file`
- **AC-6** — **Failures.** No camera app, a damaged file or no space give a failed result with a reason. The desktop stand-in serves PNG files.
  *Test:* `android::images::tests::failures_have_a_reason`

## Out of scope

- The menu: [[T259 Insert menu]].

## Files owned

- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/` (`images.rs`, new)
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `packaging/android/app/src/main/AndroidManifest.xml`
- `tests/android.rs`
- `src/shell/image_source.rs` (new)
- `src/shell/mod.rs` (module line)

## Subtasks (one commit each)

- [ ] spec — `docs(T258): …`
- [ ] tests — `test(T258): …`
- [ ] models — `feat(T258): …`
- [ ] behaviour — `feat(T258): …`
- [ ] quality — `chore(T258): …`
- [ ] docs — `docs(T258): …`

## Learning path

Settled in the spec step.

## Log
