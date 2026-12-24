---
id: ADR-T257-1
title: Cropping is a mode of the shell
status: accepted
kind: decision        # decision | rollback
date: 2026-12-24
task: T257
builds_on: [ADR-T255-1, ADR-T231-1, ADR-T91-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, shell, images, touch]
---

# ADR-T257-1 Cropping is a mode of the shell

## Context

*Crop* shows the whole image with four side handles until *Done* or *Cancel*
([[T257 Resize and crop images]]). The state in between must not reach the file, the
autosave or the undo history, and the desktop interface must not change.

## Decision

1. The pending crop lives in `TabletShell` (`image_edit::CropEdit`), as the rename field
   and the panel of pages do. The editor does not know the mode. The document changes
   once, on *Done*, by `Editor::crop_image`.
2. `crop_image`, `set_image_dark` and `unlock_image` are methods of `Editor` and not
   `Command`s, so the palette, the keys and the help of the desktop stay as they are.
3. The box of the whole image is not stored. `Crop::whole_box` works it out from the box
   and the crop, and `Crop::shown_box` goes back. The scale is kept, and what was cut
   can come back, because the data is never cut.
4. The mode names its image by id and page, and closes when either is gone or the image
   is locked.

## Consequences

- *Cancel* and Back only drop a value. A crash while cropping loses the pending crop only.
- Cropping again and again may move an edge by a rounding error of `f32`.
- The file keeps the parts that were cut, so cropping does not make it smaller.

## Alternatives considered

- **A gesture of the select tool**: undo, snapshots and the desktop would have to know a
  mode that lasts over many gestures.
- **Changing the document on every drag**: one crop would be many undo steps, and
  *Cancel* would need to undo them.
- **Storing the whole box in the shape**: a new field in the file that can contradict the
  crop.
