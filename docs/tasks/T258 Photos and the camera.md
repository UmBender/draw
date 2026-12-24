---
id: T258
title: Photos and the camera
status: review
wave: 128
branch: task/T258-photos-and-the-camera
depends_on: [T257]
adrs: [ADR-T258-1]
feature: "[[Background image layer]]"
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
  One request at a time; its result is read once.
  *Tests:* `android::images::tests::sources_map_to_requests`,
  `platform::tests::platform_image_defaults_are_no_ops`,
  `android_images_ask_android_for_each_source` (tests/android.rs)
- **AC-2** — **Formats.** Anything Android decodes (JPEG, WebP, HEIF, PNG) becomes a PNG in the cache, on a worker thread.
  The original is removed when the PNG is ready; the PNG stays until the next request.
  *Tests:* `android_images_convert_on_a_worker` (tests/android.rs),
  `android::tests::image_files_live_in_the_folder_of_the_request`
- **AC-3** — **Size.** Scaled down to at most 2560 px a side, before the whole image is in memory.
  The size is read and the decoder told to sample before any pixel is decoded, so the pixels
  in memory stay under four times those of the target ([[ADR-T258-1 Photos arrive as one PNG file at a time]]).
  *Tests:* `android::images::tests::target_size_is_limited`,
  `android_images_read_the_size_before_the_pixels` (tests/android.rs)
- **AC-4** — **Right side up.** The rotation noted in the photo is applied once, on Android 8 too.
  *Test:* `android_images_apply_the_photo_rotation` (tests/android.rs)
- **AC-5** — **Camera.** The camera writes to a file of our provider; cancelling leaves no file behind.
  *Tests:* `android::tests::cancelled_capture_leaves_no_file` (moved: the platform owns the
  folder), `android_camera_provider_is_private_and_scoped` (tests/android.rs). The T242 test
  `android_share_provider_is_private_and_scoped` now looks for its provider by name.
- **AC-6** — **Failures.** No camera app, a damaged file or no space give a failed result with a reason. The desktop stand-in serves PNG files.
  *Tests:* `android::images::tests::failures_have_a_reason`,
  `android::tests::image_request_that_cannot_start_is_refused`,
  `android_images_report_failures_by_kind` (tests/android.rs),
  `shell::image_source::tests::folder_stands_in_for_the_sources`,
  `shell::image_source::tests::missing_empty_or_wrong_files_fail`,
  `shell::image_source::tests::platform_goes_before_the_folder`

### Contract

`crates/draw-sys/src/android/images.rs` (plain state, compiled on every system):

```rust
pub const MAX_IMAGE_SIDE: u32 = 2560;
pub enum ImageSource { Photos = 0, File = 1, Camera = 2 } // Debug Clone Copy PartialEq Eq Hash
impl ImageSource { pub fn code(self) -> i32 }
pub struct ImageRequestId(u64);                           // as FileRequestId; pub fn get(self) -> u64
pub struct PickedImage { pub name: String, pub path: PathBuf }
pub enum ImageFailure { NoCamera, Damaged, NoSpace, Other(String) } // Display
impl ImageFailure { pub fn from_code(code: i32, text: &str) -> Self } // 3 no camera, 4 damaged, 5 no space
pub enum ImageOutcome { Done(PickedImage), Cancelled, Failed(ImageFailure) }
impl ImageOutcome { pub fn from_code(code: i32, text: &str, path: PathBuf) -> Self }
    // 0 done (text is the name; blank becomes "image"), 1 cancelled, else failed
pub struct ImageResult { pub id: ImageRequestId, pub source: ImageSource, pub outcome: ImageOutcome }
pub enum ImageRequestError { Unsupported, Busy, Write(String), Launch } // Display, Error
pub fn target_size(width: i32, height: i32) -> Option<(u32, u32)>
    // None for a side <= 0; each side rounded, at least 1; never larger than the source
pub fn pack_size(size: Option<(u32, u32)>) -> i64 // width << 32 | height; 0 for None
pub struct ImageRequests { .. }                   // Debug Default; the shape of FileRequests
impl ImageRequests {
    pub fn new() -> Self
    pub fn begin(&mut self, source: ImageSource) -> Result<ImageRequestId, ImageRequestError>
    pub fn pending(&self) -> Option<ImageRequestId>
    pub fn newest(&self) -> Option<ImageRequestId> // the last one begun, running or ended
    pub fn abort(&mut self, id: ImageRequestId)
    pub fn deliver(&mut self, id: u64, outcome: ImageOutcome) -> bool
    pub fn poll(&mut self) -> Option<ImageResult>
}
```

The enums and structs above without a note derive `Debug, Clone, PartialEq, Eq`.
A blank `Other` reads "Android gave no reason", as `PdfFailure`.

`platform.rs`, two methods of `Platform` with defaults:

```rust
fn request_image(&mut self, _source: ImageSource) -> Result<ImageRequestId, ImageRequestError> // Err(Unsupported)
fn poll_image(&mut self) -> Option<ImageResult>                                               // None
```

`storage.rs`: `AndroidPaths::images_dir(&self) -> PathBuf`, `<root>/cache/images`.

`mod.rs`: field `image_requests`, `pub fn deliver_image_result(&mut self, id: u64, code: i32,
text: &str)`, the two platform methods, and for Android `NativeCmd::ImageResult`, the native
methods `nativeImageResult` `(JILjava/lang/String;)V` and `nativeImageTarget` `(II)J` (calls
`pack_size(target_size(..))`; it touches no state, for it runs on the worker). A request empties
`images_dir`, makes `<id>` in it and calls Java; a request that does not start leaves no folder.
A result for another id changes nothing in the state and removes only the folder of that id,
unless it is the newest request, whose PNG may still be read. A result schedules an update.

`jni.rs`: `pub fn pick_image(&self, id: u64, source: i32, folder: &str) -> bool`, method
`c"pickImage"` with `(JILjava/lang/String;)V`.

`ImageBridge.java` (new, the shape of `PdfBridge`; request code `PICK_IMAGE = 3`; codes `DONE = 0`,
`CANCELLED = 1`, `FAILED = 2`, `NO_CAMERA = 3`, `DAMAGED = 4`, `NO_SPACE = 5`):

- `void pick(long id, int source, String folder)`: on the UI thread. Photos:
  `ACTION_PICK_IMAGES` from `TIRAMISU` on, else as File. File: `ACTION_OPEN_DOCUMENT`,
  `CATEGORY_OPENABLE`, `image/*`. Camera: `ACTION_IMAGE_CAPTURE` with `EXTRA_OUTPUT`, the address
  also in the clip data, and `FLAG_GRANT_WRITE_URI_PERMISSION`; `ActivityNotFoundException` there
  is `NO_CAMERA`. No `resolveActivity`: it would need `<queries>`.
- `void onActivityResult(..)`: not OK, or no address except for the camera, is `CANCELLED`; else
  the worker runs `convert`. The camera gives no name.
- `void convert(..)`: copies the picked address to `original` (the camera already wrote it),
  `readBounds`, `nativeImageTarget`, decode with `inSampleSize` as `ARGB_8888` in sRGB
  (`inPreferredColorSpace`), `orient`, PNG to `image.png`. No bounds, a target of 0 or no bitmap
  is `DAMAGED`; `compress` returning false, or a cause `ErrnoException` with `ENOSPC`, is
  `NO_SPACE`; anything else `FAILED` with its message. Bitmaps are recycled.
- `BitmapFactory.Options readBounds(File)`: `inJustDecodeBounds`.
- `Matrix orient(File)`: the eight values of `TAG_ORIENTATION`; a file `ExifInterface` cannot
  read is upright.
- `void close()`: `worker.shutdown()`.

`DrawActivity.java`: `ImageBridge images = new ImageBridge(this)`, `void pickImage(long id, int source,
String folder)`, the two natives, `images.onActivityResult(..)` and `images.close()`.

`CameraProvider.java` (new) and its `<provider>`: authority `${applicationId}.camera`, address
`content://<authority>/<id>`. It opens `<root>/cache/images/<id>/original`, where `<root>` is the
first of `getExternalFilesDir(null)` (may be null) and `getFilesDir()`, the two roots of
`AndroidPaths`, that has the folder (`isDirectory()`), only when `<id>` matches `"[0-9]+"`,
with `ParcelFileDescriptor.parseMode`. `query` gives name and size, `getType` `image/jpeg`, the
rest is unsupported.

`src/shell/image_source.rs` (new, the shape of `pdf_source.rs`):

```rust
pub const STAND_IN_DIR: &str = "image-files";
pub struct ImagePicker { .. } // Debug
impl ImagePicker {
    pub fn new(files_dir: Option<&Path>) -> Self
    pub fn request<P: Platform>(&mut self, platform: &mut P, source: ImageSource)
        -> Result<ImageRequestId, ImageRequestError>
    pub fn poll<P: Platform>(&mut self, platform: &mut P) -> Option<ImageResult>
    pub fn is_working(&self) -> bool // only the stand-in
}
```

The stand-in answers only a platform that says `Unsupported`. Each request takes the next PNG in
order of name, back to the first after the last; its name is the file name and its path the file
itself, not scaled. A failed file counts as taken. It reuses `png_files` and `png_pixels` of
`pdf_source.rs`, made `pub(super)`.

## Out of scope

- The menu: [[T259 Insert menu]].

## Files owned

- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/` (`images.rs`, new; `mod.rs`, `jni.rs`, `storage.rs`)
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `packaging/android/app/src/main/AndroidManifest.xml`
- `tests/android.rs`
- `src/shell/image_source.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/pdf_source.rs` (visibility of `png_files` and `png_pixels` only)

## Subtasks (one commit each)

- [x] spec — `docs(T258): …`
- [x] tests — `test(T258): …`
- [x] models — `feat(T258): …`
- [x] behaviour — `feat(T258): …`
- [x] quality — `chore(T258): …`
- [x] docs — `docs(T258): …`

## Learning path

No tutorial: the bridge repeats the pattern of T242 and T253.

## Log

- 2026-12-24 — Spec written. UNATTENDED CHOICE: one decoder, `BitmapFactory` with `ExifInterface`,
  on every version, so the open question about `ImageDecoder` and the rotation does not arise.
- 2026-12-24 — UNATTENDED CHOICE: an image under twice its target is decoded whole and then
  scaled with a filter, to keep small text in screenshots readable. This reads AC-3 as a bound on
  the memory; the strict reading would halve many images. See
  [[ADR-T258-1 Photos arrive as one PNG file at a time]].
- 2026-12-24 — UNATTENDED CHOICE: the camera writes through a second provider, so the one for
  sharing stays read-only.
- 2026-12-24 — Tests written, not compiled: the types do not exist yet. Contract corrected:
  `CameraProvider` looks in the external files folder first, which `AndroidPaths` prefers.
- 2026-12-24 — What the tests read in the sources. `ImageFailure` reads "there is no camera app",
  "the image is damaged", "there is no space left". `ImageBridge.java`: constants `PHOTOS = 0`,
  `FILE = 1`, `CAMERA = 2`; the body of `convert` itself has, in this order, `readBounds(`,
  `nativeImageTarget(`, `inSampleSize`, `BitmapFactory.decode…`, `Bitmap.createBitmap(` and
  `.compress(`, and one call of `orient(`; `OsConstants.ENOSPC`; no `resolveActivity`, not even in
  a name. The target has the axes of the stored file, so the scale goes before the turn:
  `preScale(` on the matrix of `orient`. `orient` is a `switch` with one `case` for each value:
  flip horizontal `postScale(-1, 1)`, 180 `postRotate(180)`, flip vertical `postScale(1, -1)`,
  transpose `postRotate(90)` then `postScale(-1, 1)`, 90 `postRotate(90)`, transverse
  `postRotate(270)` then `postScale(-1, 1)`, 270 `postRotate(270)`. `createBitmap` may give back
  the same bitmap: do not recycle it before `compress`. `CameraProvider.java` has the literals
  `".camera"`, `"cache/images"` and `"original"`.
- 2026-12-24 — Next step: models. The feature note is [[Background image layer]] unless the docs
  step of T255 to T257 made one for images.
- 2026-12-24 — Models written. Left for behaviour: the bodies, the `NativeCmd` and native methods
  in `mod.rs`, `jni.rs`, the Java files, the manifest and the visibility in `pdf_source.rs`.
- 2026-12-24 — Behaviour written; the workspace tests pass and `scripts/android.sh build` succeeds.
  Not run on a device: the owner checks the three sources, the rotation of a camera photo and
  cancelling the camera on the tablet. Next step: quality.
- 2026-12-24 — Quality: `scripts/check.sh` is green and `scripts/android.sh check` gives no
  warning; no code changed. Clippy run for Android, outside the gates, reports only errors in code
  older than this task (`ffi.rs`, `close_pdf`, the length of `pump_native`). Next step: docs.
- 2026-12-24 — Docs: the feature note is [[Background image layer]]; no tutorial. Status `review`.
  To check by hand on the tablet: the three sources, the rotation of a camera photo and
  cancelling the camera.
