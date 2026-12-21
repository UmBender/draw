---
tags: [moc, tutorial]
---

# Learning Path

The tutorials, read in order, teach how to build `draw` from scratch. Each task
writes its tutorial (template: `templates/Tutorial.md`) and states which steps
it requires. Planned order follows the task chain:

```mermaid
flowchart LR
  s0[0 Project layout & tooling] --> s1[1 2D geometry]
  s0 --> s2[2 Palettes & theme tokens]
  s1 --> s3[3 Cameras: world vs screen]
  s1 --> s4[4 Smoothing & Douglas–Peucker]
  s1 --> s5[5 Shapes & hit-testing]
  s5 --> s6[6 Undo with transactions]
  s3 --> s7[7 Immediate-mode rendering]
  s6 --> s8[8 Editors as state machines]
  s8 --> s9[9 Drawing tools]
  s8 --> s10[10 Editing tools]
  s8 --> s11[11 Keymaps & macros]
  s7 --> s12[12 The app loop & idle redraw]
  s9 --> s13[13 Property testing & fuzzing]
  s13 --> s14[14 Profiling & release builds]
  s12 --> s15[15 Anti-aliasing & MSAA]
  s13 --> s16[16 Growing a data model]
  s16 --> s17[17 Snapping & guides]
  s16 --> s18[18 Grid tool]
  s16 --> s19[19 Undoable counters]
  s17 --> s20[20 Snapping to outlines]
  s10 --> s21[21 Cell fills & two-mode eraser]
  s18 --> s21
  s18 --> s22[22 One toggle, two meanings]
  s19 --> s22
  s12 --> s24[24 Layered redraws & measuring a frame]
  s14 --> s24
  s15 --> s24
  s6 --> s25[25 Indexing a z-ordered store]
  s14 --> s25
  s12 --> s26[26 Reusing a frame during a gesture]
  s24 --> s26
  s5 --> s29[29 Typing without losing the shortcuts]
  s16 --> s29
  s8 --> s29
  s11 --> s29
  s24 --> s29
  s24 --> s32[32 Batching glyphs into the document mesh]
  s29 --> s32
  s29 --> s30[30 Parsing and laying out a small TeX subset]
  s30 --> s33[33 Typesetting with a proportional math font]
  s32 --> s33
  s29 --> s31[31 Prototyping an interaction behind a switch]
  s18 --> s31
  s19 --> s31
  s12 --> s27[27 Shipping a binary to other Linux machines]
  s14 --> s27
  s12 --> s28[28 Choosing a window backend at startup]
  s26 --> s28
  s27 --> s28
  s8 --> s34[34 Telling a tap from a drag]
  s28 --> s34
  s34 --> s35[35 Reading a pen through a patched window library]
  s24 --> s35
  s11 --> s38[38 Laying out shortcuts for one hand]
  s12 --> s38
  s33 --> s36[36 Operators whose limits sit beside them]
  s30 --> s36
  s33 --> s39[39 Accents that sit on their letters]
  s36 --> s39
  s29 --> s37[37 Settings that follow what you last did]
  s31 --> s37
  s12 --> s47[47 A flight recorder for rare bugs]
  s35 --> s47
  s47 --> s48[48 Signals, self-pipes and async-signal safety]
```

| Step | Tutorial | Task | Status |
|------|----------|------|--------|
| 0 | [[00 Project layout, lints and the TDD loop]] | [[T00 Bootstrap]] | done |
| 1 | [[01 2D vectors, AABBs and point-segment distance]] | [[T01 Geometry primitives]] | done |
| 2 | [[02 Palettes and design tokens]] | [[T02 Palette and theme tokens]] | done |
| 3 | [[03 Cameras - world space vs screen space]] | [[T03 Camera]] | done |
| 4 | [[04 Taming shaky input]] | [[T04 Stroke smoothing]] | done |
| 5 | [[05 Modelling shapes and hit-testing]] | [[T05 Shape model]] | done |
| 6 | [[06 Undo and redo with a transaction log]] | [[T06 Document and history]] | done |
| 7 | [[07 Rendering with macroquad and culling]] | [[T07 Renderer]] | done |
| 8 | [[08 An editor as an input-driven state machine]] | [[T08 Editor core and input model]] | done |
| 9 | [[09 Building drawing tools]] | [[T09 Creation tools]] | done |
| 10 | [[10 Selection, clipboard and fill]] | [[T10 Editing tools]] | done |
| 11 | [[11 Keymaps and gesture macros]] | [[T11 Keymap and macros]] | done |
| 12 | [[12 The app loop, idle redraw and UI]] | [[T12 App shell and toolbar]] | done |
| 13 | [[13 Property-based testing and fuzzing]] | [[T13 Fuzz harness]] | done |
| 14 | [[14 Profiling and shipping a release build]] | [[T14 Performance and release validation]] | done |
| 15 | [[15 Anti-aliasing and multisampling]] | [[T15 Anti-aliasing]] | done |
| 16 | [[16 Growing a data model without breaking it]] | [[T16 Shape model v2 and helper skeleton]] | done |
| 17 | [[17 Snapping and alignment guides]] | [[T17 Snapping]] | done |
| 18 | [[18 A grid tool with live parameters]] | [[T18 Grid tool]] | done |
| 19 | [[19 Auto-numbering and undoable counters]] | [[T19 Auto-numbering]] | done |
| 20 | [[20 Snapping to outlines]] | [[T20 Outline snapping]] | done |
| 21 | [[21 Per-cell fills and a two-mode eraser]] | [[T21 Cell fill and fill eraser]] | done |
| 22 | [[22 One toggle, two meanings]] | [[T22 Numbering drives grid indices]] | done |
| 24 | [[24 Layered redraws and measuring a frame]] | [[T24 Smooth redraws with large documents]] | done |
| 25 | [[25 Indexing a z-ordered store]] | [[T25 Linear-time selection with large documents]] | done |
| 26 | [[26 Reusing a frame during a gesture]] | [[T26 Pan and zoom without re-rendering]] | done |
| 27 | [[27 Shipping a binary to other Linux machines]] | [[T27 Linux packaging]] | done |
| 28 | [[28 Choosing a window backend at startup]] | [[T28 Experimental native Wayland backend]] | done |
| 29 | [[29 Typing on a canvas without losing the shortcuts]] | [[T29 Text blocks]] | done |
| 30 | [[30 Parsing and laying out a small TeX subset]] | [[T30 Basic TeX formulas]] | done |
| 31 | [[31 Prototyping an interaction behind a switch]] | [[T31 Text in rectangles and grid cells]] | done |
| 32 | [[32 Batching glyphs into the document mesh]] | [[T32 Fast text rendering]] | done |
| 33 | [[33 Typesetting with a proportional math font]] | [[T33 Math font for formulas]] | done |
| 34 | [[34 Telling a tap from a drag]] | [[T34 Pen tablet input]] | done |
| 35 | [[35 Reading a pen through a patched window library]] | [[T35 Pen pressure and native Wayland tablets]] | done |
| 36 | [[36 Operators whose limits sit beside them]] | [[T36 Integrals in formulas]] | done |
| 37 | [[37 Settings that follow what you last did]] | [[T37 Remember the text size]] | done |
| 38 | [[38 Laying out shortcuts for one hand]] | [[T38 Left-hand tool keys]] | done |
| 39 | [[39 Accents that sit on their letters]] | [[T39 Accents in formulas]] | done |
| 47 | [[47 A flight recorder for rare bugs]] | [[T47 Always-on diagnostics log]] | done |
| 48 | [[48 Signals, self-pipes and async-signal safety]] | [[T48 Clean exit on Ctrl-C]] | done |
| 51 | [[51 Keeping every colour in one file]] | [[T51 Build-time themes]] | done |
| 54 | [[54 Math alphabets as a mapping table]] | [[T54 Math alphabet styles]] | done |
| 231 | [[Touch interface]] | [[T231 Touch interface]] | done |
