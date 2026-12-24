---
id: ADR-T242-1
title: Files leave the app through one request at a time
status: accepted
kind: decision
date: 2026-12-23
task: T242
builds_on: [ADR-0014, ADR-T227-1, ADR-T229-1, ADR-T236-1, ADR-T240-1]
amends: [ADR-T229-1, ADR-T236-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, storage, ui]
---

# ADR-T242-1 Files leave the app through one request at a time

## Context

On Android an export lands in a folder other apps cannot see, so a file never
really leaves draw (`X2` of [[Tablet flows proposal]]). Android offers three
ways out: the gallery (`MediaStore`), a folder the person picks
(`ACTION_CREATE_DOCUMENT`) and the share screen (`ACTION_SEND`). All three are
Java, and two of them end long after the call.

[[ADR-T229-1 Android Platform backend and lifecycle]] (decision 5) left a
`SafQueue` that hands `content://` addresses to the shell. Nothing calls it,
and an address is no use to Rust: writing to it needs a `ContentResolver`.

## Decision

1. **The shell gives bytes, JNI carries a path.** `Platform::request_file`
   takes a `FileRequest` (target, name, type, bytes). `AndroidPlatform` writes
   the bytes to `<root>/cache/outbox/<id>` and passes that path to Java, which
   copies the file to its destination. The outbox file is removed when the
   result arrives; what a killed process left there goes with the next request.
2. **One request at a time.** A `FileRequests` value holds at most one pending
   id. Another request before the result is refused with `Busy`, whatever the
   targets are. Results wait in order until `Platform::poll_file_result`.
3. **Refused or failed.** A request that never started returns `Err` with a
   `FileRequestError`. One that started always ends in exactly one `FileResult`:
   `Done` with the place, `Cancelled`, or `Failed` with a reason.
4. **Ids are unique in the process**, not only in one platform value: a
   recreated activity gets a new `AndroidPlatform`, and a late result of the
   old one must not match a new request. A result for an id that is not the
   pending one is dropped.
5. **Java.** `FileBridge.java` holds the three destinations and one worker
   thread; `DrawActivity` only forwards `sendFile` and `onActivityResult` to it
   and declares `nativeFileResult(long id, int outcome, String text)`. Every
   entry point catches `Exception` and reports it as a failed result.
6. **Gallery.** From API 29 on, a `MediaStore` row in `Pictures/draw` that
   stays `IS_PENDING` until the copy ends, and is deleted if it fails. On API
   26 to 28 that would need a storage permission, so the folder picker opens
   instead. Only PNG goes to the gallery; other types are refused.
7. **Folder.** The stream opens with mode `wt`: the person may pick an existing
   file, and `w` alone does not shorten it on Android 10 and later.
8. **Share.** `ShareProvider`, our own `ContentProvider`, not exported, grants
   read access one address at a time. It serves only `getCacheDir()/share` and
   compares canonical paths. Java copies the file there from the outbox, since
   the receiving app may read it long after the request has ended. Copies older
   than a day are deleted at the next share. *Done* means the share screen
   opened: Android does not say whether the person sent the file.
9. **Names** are cleaned in Rust (`clean_file_name`) before they reach Java,
   because the share copy uses them as real file names.
10. **`SafQueue` stays as it is**, for opening files ([[T253 PDF pages from Android]],
    [[T258 Photos and the camera]]). This decision amends ADR-T229-1 only for
    files going out.

## Alternatives considered

- **Extending `SafQueue`** — it queues several requests and returns addresses.
  Two pickers cannot be open together, and Rust cannot write to an address.
- **Bytes over JNI** — a second copy of a large image in the Java heap.
- **Passing a file descriptor back to Rust** — more JNI, and the `MediaStore`
  row still has to be closed from Java.
- **`FileProvider`** — part of AndroidX, which the APK does not use.
- **`WRITE_EXTERNAL_STORAGE` with `maxSdkVersion` 28** — a permission and its
  dialog, for two old versions where the picker does the job.
- **Serving the outbox directly** — it is emptied when the result arrives, which
  for a share is before the other app reads the file.

## Consequences

- The three destinations need no permission, no dependency and no new thread in
  Rust.
- Desktop refuses every request with `Unsupported`. T244 decides what the menu
  does there.
- Request state, names and cleaning are tested on Linux. The Java side is
  compiled by `scripts/android.sh build` and pinned by source tests; its
  behaviour is a manual check on the tablet.
- If Android destroys the activity while the picker is open, the request is
  lost: the result is ignored and the new document may stay empty. It is not
  deleted, because it may be an existing file the person picked.

## Rollback plan

A new ADR reverting this one plus `git revert` of the T242 commits. Nothing
outside Android depends on it until T244.
