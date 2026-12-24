---
id: T242
title: Files out of the app on Android
status: review
wave: 112
branch: task/T242-files-out-of-the-app-on-android
depends_on: [T241]
adrs: [ADR-T242-1]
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

The design is [[ADR-T242-1 Files leave the app through one request at a time]].
Tests without a file are in the `draw-sys` crate; the ones marked
(tests/android.rs) read the Java sources and the manifest.

- **AC-1** — **Requests.** `Platform` gains file requests with an id and results polled later, no-ops by default: save to gallery, save to a chosen folder, share. A result is done (with the place), cancelled or failed with a reason. On Android the bytes go to `<root>/cache/outbox/<id>`, and that file is gone once the result is delivered.
  *Tests:*
  - `android::storage::tests::file_request_results_match_their_ids` — ids differ between two requests, also from two `FileRequests` values; results come out in order, each with its id; polling an empty queue gives `None`.
  - `android::storage::tests::file_outcome_from_code_maps_every_code` — 0 done, 1 cancelled, 2 failed; any other code is failed; a failure with empty text still has a reason.
  - `platform::tests::platform_file_request_defaults_are_no_ops` — `Err(Unsupported)` and `None`.
  - `android::tests::file_request_writes_the_outbox_file_and_removes_it` — the file holds the bytes, a leftover of an earlier run is gone, delivery removes it and schedules an update.
- **AC-2** — **Gallery.** On Android 10 and later a PNG goes to `Pictures/draw` through `MediaStore`, without any permission. On Android 8 and 9 the same request opens the folder picker. A type other than PNG is refused.
  *Tests:*
  - `android_gallery_uses_media_store_without_permissions` (tests/android.rs) — `FileBridge.java` checks `Build.VERSION_CODES.Q`, and uses `MediaStore`, `RELATIVE_PATH`, `DIRECTORY_PICTURES` with `/draw`, and `IS_PENDING`.
  - `android::storage::tests::gallery_requests_take_only_png`
- **AC-3** — **Folder.** `ACTION_CREATE_DOCUMENT` with the suggested name and type; the bytes are written on a worker thread. The suggested name is safe as a file name.
  *Tests:*
  - `android_activity_creates_documents_off_the_main_thread` (tests/android.rs) — the picker intent has `CATEGORY_OPENABLE`, `EXTRA_TITLE` and `setType`; `onActivityResult` in `FileBridge.java` hands the copy to `worker.execute(`; the stream opens with `"wt"`; `DrawActivity.java` forwards `onActivityResult`.
  - `android::storage::tests::clean_file_name_is_always_a_plain_name`
- **AC-4** — **Share.** `ACTION_SEND` with a read grant, through a small content provider of our own, not exported, that serves only the share folder in the cache.
  *Test:* `android_share_provider_is_private_and_scoped` (tests/android.rs) — the manifest has `.ShareProvider` with `${applicationId}.share`, `exported="false"` and `grantUriPermissions="true"`; `ShareProvider.java` compares `getCanonicalFile` or `getCanonicalPath` with the `share` folder of `getCacheDir()` and opens `MODE_READ_ONLY` only; `FileBridge.java` uses `ACTION_SEND`, `createChooser`, `ClipData` and `FLAG_GRANT_READ_URI_PERMISSION`, and no write grant.
- **AC-5** — **Robust.** A result for an unknown id is ignored; an exception on the Java side becomes a failed result, never a crash; a second request while a picker is open is refused with a reason.
  *Tests:*
  - `android::storage::tests::unknown_and_repeated_requests_are_refused` — a second `begin` is `Busy` for every target; an unknown id, and the same id twice, deliver nothing and leave the pending request alone; after the result or `abort` a new request is accepted; every `FileRequestError` has a non-empty text.
  - `android::tests::file_request_that_cannot_be_written_is_refused` — no paths, or an outbox that cannot be created, gives an error and leaves nothing pending.
  - `android_file_bridge_reports_exceptions_as_failures` (tests/android.rs) — `FileBridge.java` catches `Exception` and reports `FAILED`; `DrawActivity.java` declares `nativeFileResult(long`, and `void sendFile(long`.
- **AC-6** — **Builds.** `scripts/android.sh build` makes the APK. No AndroidX, no Kotlin, no new crate, no new permission.
  *Tests:* `android_manifest_requests_no_permissions` (tests/android.rs) — no `uses-permission` at all, and every import of every `.java` file starts with `android.` or `java.`; `jni_slots_match_the_jni_specification` also pins `JNI_NEW_STRING` = 163. The build runs in the quality step.

### Types

In `crates/draw-sys/src/android/storage.rs` (compiled on every system):

```rust
/// Android 10+: gallery; the picker; the share screen. As sent over JNI.
#[repr(i32)]
pub enum FileTarget { Gallery = 0, Folder = 1, Share = 2 }

pub struct FileRequest {
    pub target: FileTarget,
    pub name: String,          // suggested, cleaned by the platform
    pub mime_type: SafMimeType,
    pub bytes: Vec<u8>,
}

pub struct FileRequestId(u64); // Copy; `get() -> u64`; always >= 1

pub enum FileOutcome {
    Done { place: String },    // empty when there is no place to name
    Cancelled,
    Failed { reason: String }, // never empty
}
impl FileOutcome { pub fn from_code(code: i32, text: String) -> Self }

pub struct FileResult { pub id: FileRequestId, pub outcome: FileOutcome }

pub enum FileRequestError {    // Display + Error
    Unsupported, Busy, GalleryNeedsPng, Write(String), Launch,
}

pub struct FileRequests { /* pending: Option<FileRequestId>, results */ }
impl FileRequests {            // Default + new()
    pub fn begin(&mut self, target: FileTarget, mime_type: SafMimeType)
        -> Result<FileRequestId, FileRequestError>;
    pub fn pending(&self) -> Option<FileRequestId>;
    pub fn abort(&mut self, id: FileRequestId);
    pub fn deliver(&mut self, id: u64, outcome: FileOutcome) -> bool; // false: ignored
    pub fn poll(&mut self) -> Option<FileResult>;
}

pub fn clean_file_name(raw: &str) -> String;
impl AndroidPaths { pub fn outbox_dir(&self) -> PathBuf } // <root>/cache/outbox
```

`begin` checks the type before `Busy`. Ids come from a process-wide atomic
counter, so tests compare ids and never expect a number.

`clean_file_name`: `/ \ : * ? " < > |` and control characters become `_`;
spaces and dots are trimmed at both ends; an empty rest becomes `draw`; at most
120 bytes, cut at a character boundary, keeping an extension of up to 10 bytes.

In `platform.rs`, with defaults `Err(FileRequestError::Unsupported)` and `None`:

```rust
fn request_file(&mut self, request: FileRequest) -> Result<FileRequestId, FileRequestError>;
fn poll_file_result(&mut self) -> Option<FileResult>;
```

`AndroidPlatform` implements both and gains
`pub fn deliver_file_result(&mut self, id: u64, outcome: FileOutcome)`: it
removes the outbox file of the pending id and calls `schedule_update`; an
ignored result does neither. `request_file` empties the outbox before it
writes. Without paths, or when the write fails, the error is `Write`. On a
host build there is no Java, and the request simply stays pending; on Android a
missing `JavaActivity` or an exception in `sendFile` aborts it with `Launch`.

### JNI and Java

- `ime.rs`: `JNI_NEW_STRING: usize = 163`, beside the other slots.
- `jni.rs`: `JavaActivity::send_file(id: u64, target: FileTarget, path: &str, name: &str, mime: &str) -> bool`, calling `sendFile` `(JILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V`. `JValue` gains an `int` and an `object`; `call` takes a slice and returns whether no exception was raised. The app thread never returns to Java, so it must delete the three local strings itself.
- `mod.rs`: `nativeFileResult` `(JILjava/lang/String;)V` joins the table of `register_ime` and pushes `NativeCmd::FileResult` through the existing process-wide bridge.
- `DrawActivity.java`: `void sendFile(long id, int target, String path, String name, String mime)`, `static native void nativeFileResult(long id, int outcome, String text)`, `onActivityResult`, `onDestroy`.
- `FileBridge.java` (new): the three destinations, `worker` (a single-thread executor, `shutdown()` in `onDestroy` so that a copy can end), constants `DONE = 0`, `CANCELLED = 1`, `FAILED = 2`. *Done* carries `Pictures/draw` for the gallery, the document's display name for the folder and an empty text for share.
- `ShareProvider.java` (new): `query` (`OpenableColumns`), `getType`, `openFile`; the writing methods throw `UnsupportedOperationException`.
- `AndroidManifest.xml`: the provider.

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

- [x] spec — `docs(T242): …`
- [x] tests — `test(T242): …`
- [x] models — `feat(T242): …`
- [x] behaviour — `feat(T242): …`
- [x] quality — `chore(T242): …`
- [x] docs — `docs(T242): …`

## Learning path

No tutorial: the JNI ideas were taught in [[T236 Android soft keyboard and TeX accessory bar]].
No feature note: nothing is visible until [[T244 Export menu]], which documents the destinations.

## Log

- 2026-12-23 — Spec written, with [[ADR-T242-1 Files leave the app through one request at a time]].
- 2026-12-23 — UNATTENDED CHOICE: a new one-slot `FileRequests` instead of extending `SafQueue`, which stays for opening files (T253, T258).
- 2026-12-23 — UNATTENDED CHOICE: *Done* for a share means that the share screen opened; Android does not report more.
- 2026-12-23 — UNATTENDED CHOICE: if Android destroys the activity while the picker is open, the request is lost and the new document may stay empty; it is not deleted, because it may be a file the person chose to overwrite.
- 2026-12-23 — Tests written, red: `draw-sys` misses the new types, and four of the five source tests miss the Java files. `android_manifest_requests_no_permissions` passes already; it guards AC-6.
- 2026-12-23 — For the models step, the tests need: `Debug`, `Clone`, `PartialEq` on `FileOutcome`, `FileResult`, `FileRequestId` and `FileRequestError`; `Debug`, `Copy` on `FileTarget` and `FileRequestId`. `clean_file_name` trims again after the cut. A `Busy` request must not empty the outbox.
- 2026-12-23 — Models written: the types of `storage.rs`, the two `Platform` methods and `JNI_NEW_STRING`. Seven unit tests of `draw-sys` are still red.
- 2026-12-23 — Left for the behaviour step: the `todo!()` bodies in `storage.rs` and `android/mod.rs`, `send_file` in `jni.rs`, `nativeFileResult` in `mod.rs`, `FileBridge.java`, `ShareProvider.java`, `DrawActivity.java` and the manifest.
- 2026-12-23 — Quality: `scripts/check.sh`, `scripts/android.sh check` and `scripts/android.sh build` pass. One assertion of `file_request_that_cannot_be_written_is_refused` became an `assert_eq!` with an empty list, as clippy asks; it checks the same thing.
- 2026-12-23 — Docs: no tutorial and no feature note (see *Learning path*), `scripts/check.sh` green, status `review`. Nothing in the app calls `request_file` yet, so the three destinations can be checked on the tablet only from [[T244 Export menu]] on: gallery, folder (also cancelled), share, and a second request while the picker is open.
