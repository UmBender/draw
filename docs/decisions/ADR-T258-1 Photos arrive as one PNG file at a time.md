---
id: ADR-T258-1
title: Photos arrive as one PNG file at a time
status: accepted
kind: decision
date: 2026-12-24
task: T258
builds_on: [ADR-0014, ADR-T242-1, ADR-T253-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, images]
---

# ADR-T258-1 Photos arrive as one PNG file at a time

## Context

draw needs a photo from the gallery, a file or the camera ([[T258 Photos and the camera]]).
The document keeps PNG only, there is no new crate ([[ADR-0014 Minimal dependencies and no unsafe]])
and the app asks for no permission. [[ADR-T242-1 Files leave the app through one request at a time]]
and [[ADR-T253-1 PDF pages arrive one at a time as PNG files]] already gave the shape of a
bridge: plain state in Rust, a small Java class, one native result.

## Decision

1. **One request at a time.** `ImageRequests` in `draw-sys` holds it. Rust makes the folder
   `cache/images/<id>` and is the only one that makes or removes it. Java writes
   `original` and `image.png` there. A result other than *done* removes the folder; *done*
   removes `original`. `image.png` stays until the next request.
2. **One decoder for every Android version:** `BitmapFactory`, with the orientation read by
   `android.media.ExifInterface`. `BitmapFactory` does not turn a photo, so the bridge turns
   it exactly once. `ImageDecoder` is not used: it exists only from Android 9, and whether it
   turns the photo by itself was not confirmed.
3. **Rust decides the size.** Java reads the bounds only, asks `nativeImageTarget` for the
   target (2560 px at most on the longest side, never larger than the source), and sets
   `inSampleSize` to the largest power of two that still covers the target. One filtered
   `Bitmap.createBitmap` with a matrix then scales and turns.
4. **The camera has a provider of its own**, `CameraProvider`, not exported. It serves only
   `original` in the folder of a request, to the camera app that got the grant.
   `ShareProvider` stays read-only.
5. **On the desktop** the PNG files of the folder `image-files` stand in for all three
   sources, one file for each request, in order of name.

## Alternatives considered

- **`ImageDecoder` on Android 9 and later, `BitmapFactory` before.** Two paths to test, and an
  open question about the rotation in one of them.
- **Sampling until both sides are under 2560 px.** It never holds the whole image, but a
  screenshot of 2960 px would fall to 1480 px with pixels dropped, and small text would be
  hard to read.
- **A write mode in `ShareProvider`.** It would open the folder of shared files to writing.
- **The camera intent without a file.** It gives a thumbnail only.

## Consequences

- An image less than twice its target on a side is decoded whole, then scaled. The pixels in
  memory stay under four times those of the target, about 105 MB at the very worst and
  48 MB for a photo of 12 megapixels.
- A file cut short may decode with a grey part instead of failing.
- If Android ends draw while the camera is open, the photo is lost; its folder goes with the
  next request.
