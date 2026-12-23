---
id: ADR-T249-1
title: Any number of pages and the smallest version that holds them
status: accepted
kind: decision        # decision | rollback
date: 2026-12-23
task: T249
builds_on: [ADR-T108-1, ADR-T116-1, ADR-T125-1, ADR-T246-1]
amends: [ADR-T108-1, ADR-T116-1, ADR-T125-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, pages, storage]
---

# ADR-T249-1 Any number of pages and the smallest version that holds them

## Context

A drawing had exactly six pages ([[ADR-T125-1 Six pages, one button per row]]).
A list of exercises in PDF needs one page for each page of the PDF
([[Tablet flows proposal]], idea `L2`). The number of pages was a constant in
the model, in the reader of the file and in the reader of the snapshots.
Neither format says how many pages there are: a blank page is left out, and
with six fixed pages nothing was lost.

Builds already released read only version 1 of the file and refuse a page
above the sixth. The files of a desktop user must keep opening in them.

## Decision

1. **Model.** The pages are a list. A new drawing has one page, and the limit
   is `PAGE_LIMIT` = 500. A blank page still takes no memory for its document.
2. **Going to a page adds it.** `GoToPage(n)` below the limit adds the blank
   pages up to `n`. This is not an undo step. Pages are never removed by going
   away from them.
3. **Six stays the number of buttons and keys.** `PAGE_BUTTONS` = 6 is a
   constant of the interface: the strip of the desktop, the tiles of the
   tablet drawer and `Alt+1` to `Alt+6`.
4. **File version 2** has one more record, `total`, after `current`:

   ```text
   draw-file 2
   [pages]
   current 2
   total 8
   count 3
   ```

   `total` is the number of pages, 1 to 500, blank ones included. `count` is
   still the number of `[page]` sections that follow, and their indexes grow
   and stay below `total`. Nothing else differs from version 1.
5. **The smallest version that holds the drawing is written.** Version 1 holds
   it exactly when there are at most six pages and the last one is the current
   page or is written. Every other drawing is version 2.
6. **Reading version 1.** The drawing has as many pages as its last written or
   current page. The limit of six pages stays for this version.
7. **Snapshots do the same.** Version 4 adds `total` after `current`; version 3
   is written when it holds the state exactly, by the rule of point 5 with the
   stored pages. Versions 2 and 3 still load.
8. **The list of drawings** reads the number of pages from the head of the
   file: `total` in version 2; in version 1 the larger of `count` and the
   current page.
9. **The Markdown converter stays at six pages.** The desktop has no way to
   reach a seventh, so text put there would be lost to the reader.

Version 2 is not released until the tablet flows are finished, so later tasks
of that plan may add records to it.

## Alternatives considered

- **Always write version 2** — simpler, but every file saved by the new build
  would be refused by the older ones, with no gain for a drawing of one page.
- **Write blank pages as `[page]` sections in version 1** — released builds
  refuse an index above 5 anyway, and the text of a file would no longer be
  canonical.
- **Always write snapshot version 4** — nobody opens a snapshot in an older
  build on purpose, but one rule for both formats is easier to remember, and
  the committed snapshots stay as they are.
- **Drop blank pages at the end when leaving them** — keeps more files in
  version 1, but a page that the user added would disappear.

## Consequences

- A desktop drawing where the user looked at a blank page after the last used
  one, and went back, is saved as version 2. Older builds refuse it with their
  message about the version. With the blank page as the current one, or with
  something drawn on it, the file is version 1.
- In the list of drawings, the count of a version 1 file can be low when blank
  pages lie between used ones. It is exact after the drawing is opened, and
  always exact in version 2.
- A program that reads the format must look at the version before `count`.

## Rollback plan

Revert the T249 commits before version 2 is released. After a release, a build
must keep reading version 2, so only points 1 to 3 can be reverted.
