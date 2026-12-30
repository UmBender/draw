---
tags: [moc, task]
---

# Task Board

Status lives in each task note's frontmatter; this board is refreshed by the
integrator on `main` (see [[Parallel Execution]]).

## Dependency graph

```mermaid
flowchart TD
  T00[T00 Bootstrap] --> T01[T01 Geometry]
  T00 --> T02[T02 Palette]
  T01 --> T03[T03 Camera]
  T01 --> T04[T04 Smoothing]
  T01 --> T05[T05 Shape model]
  T02 --> T05
  T05 --> T06[T06 Document + history]
  T03 --> T07[T07 Renderer]
  T05 --> T07
  T03 --> T08[T08 Editor core]
  T06 --> T08
  T08 --> T09[T09 Creation tools]
  T04 --> T09
  T08 --> T10[T10 Editing tools]
  T08 --> T11[T11 Keymap + macros]
  T07 --> T12[T12 App shell + toolbar]
  T09 --> T12
  T10 --> T12
  T11 --> T12
  T09 --> T13[T13 Fuzz harness]
  T10 --> T13
  T11 --> T13
  T12 --> T14[T14 Perf + release validation]
  T13 --> T14
  T12 --> T15[T15 Anti-aliasing]
  T12 --> T16[T16 Shape model v2 + helper skeleton]
  T13 --> T16
  T16 --> T17[T17 Snapping]
  T16 --> T18[T18 Grid tool]
  T17 --> T19[T19 Auto-numbering]
  T17 --> T20[T20 Outline snapping]
  T15 --> T14
  T17 --> T14
  T18 --> T14
  T19 --> T14
  T20 --> T14
  T18 --> T21[T21 Cell fill + fill eraser]
  T21 --> T14
  T19 --> T22[T22 Numbering drives grid indices]
  T21 --> T22
  T22 --> T14
  T05 --> T23[T23 Arrow head proportional to width]
  T23 --> T14
  T14 --> T24[T24 Smooth redraws with large documents]
  T14 --> T25[T25 Linear-time selection with large documents]
  T24 --> T26[T26 Pan and zoom without re-rendering]
  T14 --> T27[T27 Linux packaging]
  T27 --> T28[T28 Experimental native Wayland backend]
  T14 --> T29[T29 Text blocks]
  T29 --> T32[T32 Fast text rendering]
  T32 --> T30[T30 Basic TeX formulas]
  T29 --> T30
  T29 --> T31[T31 Text in rectangles and grid cells]
  T30 --> T33[T33 Math font for formulas]
  T28 --> T34[T34 Pen tablet input]
  T34 --> T35[T35 Pen pressure and native Wayland tablets]
  T33 --> T36[T36 Integrals in formulas]
  T31 --> T37[T37 Remember the text size]
  T12 --> T38[T38 Left-hand tool keys]
  T36 --> T39[T39 Accents in formulas]
  T35 --> T40[T40 Pen pressure on native Wayland]
  T36 --> T41[T41 Integral superscript at the advance]
  T35 --> T42[T42 Join pen tip bounces]
  T43[T43 Adopt clippy 1.99 lints]
  T28 --> T44[T44 One keyboard per Wayland seat]
  T44 --> T45[T45 Doubled keys after a long idle on Wayland]
  T45 --> T46[T46 Native Wayland by default and Xwayland deprecated]
  T47[T47 Always-on diagnostics log] --> T48[T48 Clean exit on Ctrl-C]
  T47 --> T49[T49 Long-running stability]
  T51[T51 Build-time themes]
  T52[T52 Text in shapes by default]
  T46 --> T53[T53 Release 1.5.0]
  T47 --> T53
  T48 --> T53
  T49 --> T53
  T51 --> T53
  T52 --> T53
  T54[T54 Math alphabet styles]
  T54 --> T53
  T54 --> T55[T55 Math font subset for alphabets and symbols]
  T55 --> T53
  T54 --> T56[T56 Bold math]
  T55 --> T56[T56 Bold math]
  T56 --> T53
  T54 --> T57[T57 Blackboard bold]
  T55 --> T57[T57 Blackboard bold]
  T57 --> T53
  T54 --> T58[T58 Fraktur letters]
  T55 --> T58[T58 Fraktur letters]
  T58 --> T53
  T54 --> T59[T59 Script letters]
  T55 --> T59[T59 Script letters]
  T59 --> T53
  T54 --> T60[T60 Sans-serif and typewriter letters]
  T55 --> T60[T60 Sans-serif and typewriter letters]
  T60 --> T53
  T61[T61 Hebrew letters]
  T61 --> T53
  T54 --> T62[T62 Complete Greek letters]
  T62 --> T53
  T63[T63 Trigonometric and hyperbolic functions]
  T63 --> T53
  T63 --> T64[T64 Named operators with limits]
  T64 --> T53
  T55 --> T65[T65 Set and logic symbols]
  T65 --> T53
  T55 --> T66[T66 Big set and logic operators]
  T65 --> T66[T66 Big set and logic operators]
  T66 --> T53
  T55 --> T67[T67 Algebra and group theory symbols]
  T64 --> T67[T67 Algebra and group theory symbols]
  T67 --> T53
  T55 --> T68[T68 Category theory symbols]
  T67 --> T68[T68 Category theory symbols]
  T68 --> T53
  T55 --> T69[T69 Classical physics notation]
  T56 --> T69[T69 Classical physics notation]
  T69 --> T53
  T69 --> T70[T70 Quantum notation]
  T70 --> T53
  T55 --> T71[T71 Combinatorics notation]
  T71 --> T53
  T72[T72 Feature proposal]
  T72 --> T53
  T73[T73 Continuous integration on GitHub]
  T73 --> T53
  T74[T74 Editor snapshots for tests]
  T74 --> T53
  T73 --> T75[T75 End-to-end test suite]
  T74 --> T75
  T75 --> T53
  T74 --> T76[T76 Remembered text size past the ladder]
  T76 --> T53
  T77[T77 Test sessions that leave the machine usable] --> T53
  T74 --> T78[T78 Formula ink outside its text box]
  T78 --> T53
  T75 --> T79[T79 Wayland keyboard without a keymap]
  T79 --> T53
  T75 --> T80[T80 Mouse cursor in end-to-end screenshots]
  T80 --> T53
  T74 --> T81[T81 Formula box too narrow while editing]
  T81 --> T53
  T82[T82 Raise the binary size limit]
  T82 --> T53
  T83[T83 Paste text from the clipboard]
  T83 --> T53
  T83 --> T84[T84 Grid from text]
  T84 --> T53
  T85[T85 Resize a committed grid]
  T85 --> T53
  T86[T86 Zero-based numbering]
  T86 --> T53
  T84 --> T87[T87 Graph or tree from an edge list]
  T87 --> T53
  T88[T88 Bucket drag across cells]
  T88 --> T53
  T89[T89 Growing brackets]
  T89 --> T53
  T89 --> T90[T90 Matrices and cases]
  T90 --> T53
  T91[T91 Resize handles]
  T91 --> T53
  T92[T92 Export the view to PNG]
  T92 --> T53
  T87 --> T93[T93 Coordinate plane from points]
  T93 --> T53
  T94[T94 Autosave and crash recovery]
  T94 --> T53
  T93 --> T95[T95 Labels on plotted points]
  T95 --> T53
  T87 --> T96[T96 Keywords for graph input]
  T96 --> T97[T97 Spaced edge pairs]
  T97 --> T98[T98 Math names and weights in graphs]
  T98 --> T53
  T99[T99 Spacing commands]
  T99 --> T103[T103 Labelled extensible arrows]
  T100[T100 Z-order keys]
  T100 --> T101[T101 Align and distribute]
  T98 --> T102[T102 Graph input follow-ups]
  T102 --> T104[T104 Segment tree drawing]
  T99 --> T53
  T100 --> T53
  T101 --> T53
  T102 --> T53
  T103 --> T53
  T104 --> T53
  T105[T105 Display mode]
  T105 --> T53
  T106[T106 Fading laser pointer]
  T106 --> T53
  T107[T107 Lock shapes]
  T107 --> T108[T108 Save and load]
  T109[T109 Shape recognition]
  T110[T110 Minimap]
  T111[T111 Command palette]
  T111 --> T113[T113 Shortcut sheet]
  T105 --> T112[T112 User macros]
  T107 --> T53
  T108 --> T53
  T109 --> T53
  T110 --> T53
  T111 --> T53
  T112 --> T53
  T113 --> T53
  T114[T114 Export to SVG]
  T115[T115 Copy the selection as an image]
  T116[T116 Pages]
  T116 --> T108
  T114 --> T53
  T115 --> T53
  T116 --> T53
  T117[T117 Looser shape recognition] --> T118[T118 Release 1.6.0]
  T119[T119 Forest layout in layers] --> T118
  T120[T120 Weight label on diagonal edges] --> T118
  T121[T121 Self-loops and opposite edges in graphs] --> T118
  T122[T122 ASCII text in the palette and the sheet] --> T123[T123 Menu font]
  T123 --> T124[T124 Page switcher in the toolbar]
  T116 --> T124
  T122 --> T118
  T123 --> T118
  T124 --> T118
  T125[T125 Six pages, one per row] --> T118
  T123 --> T126[T126 Menu islands]
  T125 --> T126
  T124 --> T125
  T53 --> T118
  T108 --> T118
  T112 --> T118
  T113 --> T118
  T114 --> T118
  T115 --> T118
  T116 --> T118
  T118 --> T50[T50 Version 2.0.0 refactor]
  T118 --> T127
  T127 --> T128
  T127 --> T129
  T127 --> T130
  T127 --> T131
  T131 --> T132
  T132 --> T133
  T132 --> T134
  T133 --> T135
  T134 --> T135
  T133 --> T136
  T134 --> T136
  T133 --> T137
  T134 --> T137
  T135 --> T138
  T136 --> T138
  T137 --> T138
  T132 --> T139
  T132 --> T140
  T137 --> T140
  T140 --> T141
  T140 --> T155
  T140 --> T157
  T157 --> T158
  T158 --> T159
  T159 --> T160
  T160 --> T161
  T161 --> T155
  T161 --> T162
  T162 --> T163
  T163 --> T165
  T165 --> T166
  T166 --> T167
  T167 --> T164
  T164 --> T156
  T167 --> T141
  T161 --> T146
  T161 --> T149
  T167 --> T149
  T161 --> T151
  T167 --> T151
  T132 --> T142
  T140 --> T142
  T142 --> T168
  T145 --> T168
  T168 --> T169
  T169 --> T170
  T170 --> T171
  T171 --> T143
  T142 --> T175
  T145 --> T175
  T175 --> T176
  T176 --> T177
  T177 --> T178
  T178 --> T144
  T142 --> T145
  T135 --> T146
  T136 --> T146
  T153 --> T146
  T145 --> T146
  T143 --> T147
  T144 --> T147
  T146 --> T147
  T146 --> T148
  T143 --> T149
  T144 --> T149
  T146 --> T173
  T173 --> T179
  T179 --> T180
  T180 --> T172
  T146 --> T172
  T172 --> T149
  T147 --> T149
  T148 --> T149
  T152 --> T149
  T149 --> T150
  T127 --> T151
  T128 --> T151
  T129 --> T151
  T130 --> T151
  T131 --> T151
  T132 --> T151
  T133 --> T151
  T134 --> T151
  T135 --> T151
  T136 --> T151
  T137 --> T151
  T138 --> T151
  T139 --> T151
  T140 --> T151
  T141 --> T151
  T142 --> T151
  T143 --> T151
  T144 --> T151
  T145 --> T151
  T146 --> T151
  T147 --> T151
  T148 --> T151
  T149 --> T151
  T152 --> T151
  T153 --> T151
  T136 --> T153
  T138 --> T153
  T152 --> T154
  T129 --> T154
  T154 --> T149
  T154 --> T151
  T127 --> T152
  T128 --> T152
  T186[T186 CRLF in draw files]
  T187[T187 Windows ADRs + seams] --> T188[T188 Win32 window]
  T188 --> T189[T189 Direct3D 11 Gpu]
  T188 --> T190[T190 Windows keyboard + pointer]
  T190 --> T191[T191 Windows pen + clipboard]
  T189 --> T192[T192 Windows in main + console + preflight]
  T191 --> T192
  T192 --> T203[T203 Windows clean exit + crash dump]
  T203 --> T204[T204 Windows e2e + release gate]
  T204 --> T193[T193 Windows installer + signing]
  T199[T199 Grids with overflowing sides]
  T200[T200 Segments + marks] --> T201[T201 Compact report]
  T201 --> T202[T202 Trace export]
  T205[T205 Files in the documents folder] --> T206[T206 Files folder warning]
  T207[T207 Copy the view as an image]
  T208[T208 Documentation site] --> T209[T209 Short README]
  T211[T211 Release gate reads the right Windows job]
  T212[T212 End-to-end export case follows the files folder]
  T213[T213 Native fault exit code on Windows]
  T215[T215 Unsigned rehearsal of the Windows packages]
  T216[T216 Open empty and new files from the command line]
  T213 --> T217[T217 Test gates report every failure and stop hung runs]
  T218[T218 Present the frames on Windows] --> T214[T214 Windows end-to-end suite runs green]
  T219[T219 Crashes in the X11 tests]
  T220[T220 Publish the Flatpak repository with the site]
  T221[T221 Inline styles in text blocks] --> T224[T224 Fenced code blocks in text blocks]
  T224 --> T222[T222 Full Markdown in the converter]
  T222 --> T225[T225 Markdown containers, links, images and tables]
  T223[T223 Audit what agent sessions read]
  T226[T226 Tablet interaction proposal]
  T227[T227 Android build and CI] --> T229[T229 Android platform]
  T228[T228 Background image layer]
  T229 --> T230[T230 Touch and pen input on Android]
  T226 --> T230
  T230 --> T231[T231 Touch interface]
  T226 --> T231
  T228 --> T232[T232 Stroke times and session mode]
  T229 --> T232
  T264 --> T232
  T243 --> T232
  T254 --> T232
  T249 --> T283[T283 Stroke times in the document]
  T255 --> T283
  T283 --> T232
  T228 --> T233[T233 PDF pages as backgrounds]
  T227 --> T233
  T229 --> T234[T234 Android rotation and EGL surface resize]
  T230 --> T234
  T231 --> T234
  T231 --> T235[T235 Tablet UI icons and prototype visual parity]
  T229 --> T236[T236 Android soft keyboard and TeX accessory bar]
  T231 --> T236
  T231 --> T237[T237 Tablet flow survey]
  T235 --> T237
  T236 --> T237
  T237 --> T238[T238 Tablet flow prototype]
  T237 --> T239[T239 Plan the tablet flow tasks]
  T238 --> T239
  T236 --> T240[T240 Storage and autosave on Android]
  T240 --> T241[T241 Result messages]
  T241 --> T242[T242 Files out of the app on Android]
  T242 --> T243[T243 Whole-page image]
  T243 --> T244[T244 Export menu]
  T244 --> T245[T245 Back closes the topmost layer]
  T245 --> T246[T246 Drawings on disk]
  T246 --> T247[T247 Drawings screen]
  T247 --> T248[T248 Drawing menu on the name]
  T248 --> T249[T249 Any number of pages in a drawing]
  T249 --> T250[T250 Page operations]
  T250 --> T251[T251 Page buttons and Pages panel]
  T251 --> T252[T252 Page images in memory and dark paper]
  T252 --> T253[T253 PDF pages from Android]
  T253 --> T254[T254 Solve a list in PDF]
  T254 --> T255[T255 Images as shapes]
  T255 --> T256[T256 Draw and export images]
  T256 --> T257[T257 Resize and crop images]
  T257 --> T258[T258 Photos and the camera]
  T258 --> T259[T259 Insert menu]
  T259 --> T260[T260 Settings that are remembered]
  T259 --> T261[T261 System clipboard on Android]
  T259 --> T262[T262 Tool options on a second tap]
  T261 --> T263[T263 Canvas menu on a long press]
  T259 --> T264[T264 Open and receive files from other apps]
  T259 --> T265[T265 Command list for touch]
  T263 --> T266[T266 Gesture guide]
  T260 --> T266
  T230 --> T267[T267 Eraser area follows the speed]
  T117 --> T268[T268 Scribble to erase]
  T267 --> T268
  T254 --> T274[T274 Books of many pages]
  T268 --> T275[T275 Hold to shape on the desktop]
  T230 --> T276[T276 Small pen dots]
  T262 --> T277[T277 draw as a library]
  T277 --> T278[T278 Select text in a block]
  T278 --> T279[T279 Cut and copy text in a block]
  T279 --> T280[T280 Undo and redo while typing]
  T280 --> T281[T281 Select words and lines by clicks]
  T281 --> T282[T282 Select text by touch]
  T254 --> T269[T269 Study and exam interview]
  T269 --> T270[T270 Proposal pipeline]
  T270 --> T271[T271 Study and exam proposal]
  T269 --> T271
  T271 --> T272[T272 Study and exam prototypes]
  T272 --> T273[T273 Study and exam feedback and plan]
  T254 --> T233
```

## Waves (tasks in one wave run in parallel)

| Wave | Tasks |
|------|-------|
| 0 | [[T00 Bootstrap]] |
| 1 | [[T01 Geometry primitives]] · [[T02 Palette and theme tokens]] |
| 2 | [[T03 Camera]] · [[T04 Stroke smoothing]] · [[T05 Shape model]] |
| 3 | [[T06 Document and history]] · [[T07 Renderer]] |
| 4 | [[T08 Editor core and input model]] |
| 5 | [[T09 Creation tools]] · [[T10 Editing tools]] · [[T11 Keymap and macros]] |
| 6 | [[T12 App shell and toolbar]] · [[T13 Fuzz harness]] |
| 7 | [[T15 Anti-aliasing]] · [[T16 Shape model v2 and helper skeleton]] |
| 8 | [[T17 Snapping]] · [[T18 Grid tool]] |
| 9 | [[T19 Auto-numbering]] · [[T20 Outline snapping]] |
| 10 | [[T21 Cell fill and fill eraser]] |
| 11 | [[T22 Numbering drives grid indices]] · [[T23 Arrow head proportional to width]] |
| 12 | [[T14 Performance and release validation]] |
| 13 | [[T24 Smooth redraws with large documents]] · [[T25 Linear-time selection with large documents]] |
| 14 | [[T26 Pan and zoom without re-rendering]] |
| 15 | [[T29 Text blocks]] |
| 16 | [[T32 Fast text rendering]] |
| 17 | [[T30 Basic TeX formulas]] |
| 18 | [[T33 Math font for formulas]] |
| 19 | [[T31 Text in rectangles and grid cells]] |
| 20 | [[T27 Linux packaging]] |
| 21 | [[T28 Experimental native Wayland backend]] |
| 22 | [[T34 Pen tablet input]] |
| 23 | [[T35 Pen pressure and native Wayland tablets]] |
| 24 | [[T36 Integrals in formulas]] · [[T37 Remember the text size]] · [[T38 Left-hand tool keys]] |
| 25 | [[T39 Accents in formulas]] |
| 26 | [[T40 Pen pressure on native Wayland]] |
| 27 | [[T41 Integral superscript at the advance]] |
| 28 | [[T42 Join pen tip bounces]] · [[T43 Adopt clippy 1.99 lints]] |
| 29 | [[T44 One keyboard per Wayland seat]] |
| 30 | [[T45 Doubled keys after a long idle on Wayland]] |
| 31 | [[T46 Native Wayland by default and Xwayland deprecated]] · [[T47 Always-on diagnostics log]] |
| 32 | [[T48 Clean exit on Ctrl-C]] · [[T49 Long-running stability]] · [[T51 Build-time themes]] · [[T52 Text in shapes by default]] |
| 33 | [[T54 Math alphabet styles]] · [[T72 Feature proposal]] · [[T73 Continuous integration on GitHub]] · [[T74 Editor snapshots for tests]] · [[T77 Test sessions that leave the machine usable]] |
| 34 | [[T55 Math font subset for alphabets and symbols]] · [[T75 End-to-end test suite]] · [[T76 Remembered text size past the ladder]] · [[T78 Formula ink outside its text box]] · [[T81 Formula box too narrow while editing]] |
| 35 | [[T56 Bold math]] · [[T79 Wayland keyboard without a keymap]] · [[T80 Mouse cursor in end-to-end screenshots]] |
| 36 | [[T57 Blackboard bold]] |
| 37 | [[T58 Fraktur letters]] |
| 38 | [[T59 Script letters]] |
| 39 | [[T60 Sans-serif and typewriter letters]] |
| 40 | [[T61 Hebrew letters]] |
| 41 | [[T62 Complete Greek letters]] |
| 42 | [[T63 Trigonometric and hyperbolic functions]] |
| 43 | [[T64 Named operators with limits]] |
| 44 | [[T65 Set and logic symbols]] |
| 45 | [[T66 Big set and logic operators]] |
| 46 | [[T67 Algebra and group theory symbols]] |
| 47 | [[T68 Category theory symbols]] |
| 48 | [[T69 Classical physics notation]] |
| 49 | [[T70 Quantum notation]] |
| 50 | [[T71 Combinatorics notation]] |
| 51 | [[T82 Raise the binary size limit]] · [[T83 Paste text from the clipboard]] · [[T85 Resize a committed grid]] · [[T86 Zero-based numbering]] · [[T88 Bucket drag across cells]] · [[T89 Growing brackets]] · [[T91 Resize handles]] · [[T92 Export the view to PNG]] · [[T94 Autosave and crash recovery]] |
| 52 | [[T84 Grid from text]] · [[T90 Matrices and cases]] |
| 53 | [[T87 Graph or tree from an edge list]] |
| 54 | [[T93 Coordinate plane from points]] · [[T96 Keywords for graph input]] |
| 55 | [[T95 Labels on plotted points]] · [[T97 Spaced edge pairs]] |
| 56 | [[T98 Math names and weights in graphs]] |
| 57 | [[T99 Spacing commands]] · [[T100 Z-order keys]] · [[T102 Graph input follow-ups]] |
| 58 | [[T101 Align and distribute]] · [[T103 Labelled extensible arrows]] · [[T104 Segment tree drawing]] |
| 59 | [[T105 Display mode]] · [[T106 Fading laser pointer]] · [[T107 Lock shapes]] · [[T109 Shape recognition]] · [[T110 Minimap]] · [[T111 Command palette]] · [[T114 Export to SVG]] · [[T115 Copy the selection as an image]] · [[T116 Pages]] |
| 60 | [[T108 Save and load]] · [[T112 User macros]] · [[T113 Shortcut sheet]] · [[T117 Looser shape recognition]] · [[T119 Forest layout in layers]] · [[T120 Weight label on diagonal edges]] · [[T121 Self-loops and opposite edges in graphs]] · [[T122 ASCII text in the palette and the sheet]] · [[T123 Menu font]] · [[T124 Page switcher in the toolbar]] · [[T125 Six pages, one per row]] |
| 61 | [[T53 Release 1.5.0]] |
| 62 | [[T118 Release 1.6.0]] · [[T126 Menu islands]] |
| 63 | [[T50 Version 2.0.0 refactor]] |
| 64 | [[T127 2.0 audit and baseline]] |
| 65 | [[T128 Keep X11 and revert the deprecation]] · [[T129 Release gate with end-to-end on X11 and Wayland]] · [[T130 Coverage in CI with a ratchet]] · [[T131 No dynamic dispatch and stricter lints]] · [[T132 Workspace split with unsafe levels]] |
| 66 | [[T133 Typed units and ids]] · [[T134 The control automaton states, inputs and effects]] · [[T139 Split tex.rs into modules]] |
| 67 | [[T135 Automaton modal states, pages, camera and selection]] · [[T136 Automaton gestures and text editing per tool]] · [[T137 Automaton effects queue and time as an input]] |
| 68 | [[T138 Model-based tests of the automaton]] · [[T140 Platform and Gpu traits with recording interpreters]] · [[T141 Fuzz of the shell through the recording platform]] · [[T155 Gpu migration of the drawing]] · [[T156 Platform migration of input and the loop]] · [[T157 macroquad Gpu interpreter]] · [[T158 Render batch over Gpu]] · [[T159 Minimap and frame cache over Gpu]] · [[T160 Toolbar and menus over Gpu]] · [[T161 UI text over Gpu]] · [[T162 RawEvent and the input collector]] · [[T163 macroquad Platform interpreter and the loop]] · [[T164 Generic run over Platform and Gpu]] · [[T165 RenderCtx over Gpu for the drawing and UI text]] · [[T166 Minimap, toolbar, export and app over RenderCtx]] · [[T167 Generic run and the match in main]] |
| 69 | [[T142 draw-sys foundation with dlopen, safe wrappers and the unsafe test set]] · [[T145 OpenGL ES 3.0 context and loader (EGL and GLX)]] · [[T153 Text and select as sub-automata]] |
| 70 | [[T143 Wayland backend with window, keyboard, pointer, tablet and clipboard]] · [[T168 Wayland connection, window and protocol states]] · [[T175 X11 connection, window and GLX context]] · [[T144 X11 backend with window, keyboard, pointer, XInput2 pressure and selections]] |
| 71 | [[T146 Retained renderer in draw-gfx]] · [[T147 Frame pacing by the compositor and idle at zero]] · [[T169 Wayland keyboard, pointer and seat]] · [[T176 X11 keyboard, pointer and XInput2 pressure]] |
| 72 | [[T148 Multithreaded tessellation, only with a measured gain]] · [[T170 Wayland tablet and clipboard]] · [[T172 Retained renderer in the app]] · [[T179 Tessellator parity with the app's drawing]] · [[T180 Text and formulas on the retained path]] · [[T173 Camera uniform and analytic anti-aliasing over Gpu]] · [[T174 Nix flake for NixOS]] · [[T177 X11 selections and clean exit]] · [[T152 Command line and DRAW_* variables audit]] · [[T154 Environment variables to flags]] |
| 73 | [[T149 Cutover removing miniquad and macroquad]] · [[T171 Wayland platform in main and the e2e suite]] · [[T178 X11 platform in main and the e2e suite]] |
| 74 | [[T150 Optional Vulkan backend for the Gpu trait]] · [[T151 Release 2.0.0]] |
| 75 | [[T184 Select click shows the selection]] |
| 76 | [[T185 Wayland title bar and window size]] |
| 77 | [[T186 CRLF line endings in draw files]] · [[T187 Windows ADRs and portable seams]] · [[T194 Nightly Miri and X11 end-to-end jobs]] · [[T195 X11 GLX window is double-buffered]] |
| 78 | [[T188 Win32 window thread and message loop]] · [[T196 Pen pressure on X11 through Xwayland]] · [[T197 Idle frame wait ends early on X11]] |
| 79 | [[T189 Direct3D 11 Gpu]] · [[T190 Windows keyboard and pointer]] · [[T198 Raw motion in the X11 tests on the Ubuntu runners]] |
| 80 | [[T191 Windows pen and clipboard]] |
| 81 | [[T192 Windows platform in main and the e2e suite]] |
| 82 | [[T203 Windows clean exit and crash dump]] |
| 83 | [[T199 Grids with overflowing sides]] · [[T204 Windows e2e suite and release gate]] |
| 84 | [[T200 Segments, marks and frame context]] · [[T193 Windows installer, signing and packages]] |
| 85 | [[T201 Compact diagnostics report]] |
| 86 | [[T202 Diagnostics trace export]] |
| 87 | [[T205 Files in the documents folder]] · [[T207 Copy the view as an image]] |
| 88 | [[T206 Warn when the files folder is not reachable]] |
| 89 | [[T208 Documentation site]] |
| 90 | [[T209 Shrink the README to point at the site]] |
| 91 | [[T210 Detach from the terminal on launch]] |
| 92 | [[T211 Release gate reads the right Windows job]] · [[T212 End-to-end export case follows the files folder]] · [[T213 Native fault exit code on Windows]] · [[T215 Unsigned rehearsal of the Windows packages]] |
| 93 | [[T216 Open empty and new files from the command line]] · [[T217 Test gates report every failure and stop hung runs]] · [[T218 Present the frames on Windows]] |
| 94 | [[T214 Windows end-to-end suite runs green]] |
| 95 | [[T219 Crashes in the X11 tests]] · [[T220 Publish the Flatpak repository with the site]] |
| 96 | [[T221 Bold, italic, code and strikethrough in text blocks]] · [[T223 Audit what agent sessions read]] |
| 97 | [[T224 Fenced code blocks in text blocks]] |
| 98 | [[T222 Full Markdown in the converter]] |
| 99 | [[T225 Markdown containers, links, images and tables in the converter]] |
| 100 | [[T226 Tablet interaction proposal]] |
| 101 | [[T227 Android build and CI]] · [[T228 Background image layer]] |
| 102 | [[T229 Android platform]] |
| 103 | [[T230 Touch and pen input on Android]] |
| 104 | [[T231 Touch interface]] |
| 105 | [[T234 Android rotation and EGL surface resize]] · [[T235 Tablet UI icons and prototype visual parity]] |
| 106 | [[T236 Android soft keyboard and TeX accessory bar]] |
| 107 | [[T237 Tablet flow survey]] |
| 108 | [[T238 Tablet flow prototype]] |
| 109 | [[T239 Plan the tablet flow tasks]] |
| 110 | [[T240 Storage and autosave on Android]] |
| 111 | [[T241 Result messages]] |
| 112 | [[T242 Files out of the app on Android]] |
| 113 | [[T243 Whole-page image]] |
| 114 | [[T244 Export menu]] |
| 115 | [[T245 Back closes the topmost layer]] |
| 116 | [[T246 Drawings on disk]] |
| 117 | [[T247 Drawings screen]] |
| 118 | [[T248 Drawing menu on the name]] |
| 119 | [[T249 Any number of pages in a drawing]] |
| 120 | [[T250 Page operations]] |
| 121 | [[T251 Page buttons and Pages panel]] |
| 122 | [[T252 Page images in memory and dark paper]] |
| 123 | [[T253 PDF pages from Android]] |
| 124 | [[T254 Solve a list in PDF]] |
| 125 | [[T255 Images as shapes]] |
| 126 | [[T256 Draw and export images]] |
| 127 | [[T257 Resize and crop images]] |
| 128 | [[T258 Photos and the camera]] |
| 129 | [[T259 Insert menu]] |
| 130 | [[T260 Settings that are remembered]] |
| 131 | [[T261 System clipboard on Android]] |
| 132 | [[T262 Tool options on a second tap]] |
| 133 | [[T263 Canvas menu on a long press]] |
| 134 | [[T264 Open and receive files from other apps]] |
| 135 | [[T265 Command list for touch]] |
| 136 | [[T266 Gesture guide]] |
| 137 | [[T267 Eraser area follows the speed]] |
| 138 | [[T268 Scribble to erase]] |
| 139 | [[T274 Books of many pages]] |
| 140 | [[T275 Hold to shape on the desktop]] |
| 141 | [[T276 Small pen dots]] |
| 142 | [[T277 draw as a library]] |
| 143 | [[T278 Select text in a block]] |
| 144 | [[T279 Cut and copy text in a block]] |
| 145 | [[T280 Undo and redo while typing]] |
| 146 | [[T281 Select words and lines by clicks]] |
| 147 | [[T282 Select text by touch]] |
| 148 | [[T283 Stroke times in the document]] |
| 149 | [[T232 Stroke times and session mode]] |
| 150 | [[T233 PDF pages as backgrounds]] |
| 139 | [[T269 Study and exam interview]] |
| 140 | [[T270 Proposal pipeline]] |
| 141 | [[T271 Study and exam proposal]] |
| 142 | [[T272 Study and exam prototypes]] |
| 143 | [[T273 Study and exam feedback and plan]] |

## Status

| Task | Status | Depends on | Branch |
|------|--------|------------|--------|
| [[T00 Bootstrap]] | done | — | `task/T00-bootstrap` |
| [[T01 Geometry primitives]] | done | T00 | `task/T01-geometry` |
| [[T02 Palette and theme tokens]] | done | T00 | `task/T02-palette` |
| [[T03 Camera]] | done | T01 | `task/T03-camera` |
| [[T04 Stroke smoothing]] | done | T01 | `task/T04-smoothing` |
| [[T05 Shape model]] | done | T01, T02 | `task/T05-shape` |
| [[T06 Document and history]] | done | T05 | `task/T06-document` |
| [[T07 Renderer]] | done | T03, T05 | `task/T07-renderer` |
| [[T08 Editor core and input model]] | done | T03, T06 | `task/T08-editor` |
| [[T09 Creation tools]] | done | T04, T08 | `task/T09-creation-tools` |
| [[T10 Editing tools]] | done | T08 | `task/T10-editing-tools` |
| [[T11 Keymap and macros]] | done | T08 | `task/T11-keymap` |
| [[T12 App shell and toolbar]] | done | T07, T09, T10, T11 | `task/T12-app-shell` |
| [[T13 Fuzz harness]] | done | T09, T10, T11 | `task/T13-fuzz` |
| [[T15 Anti-aliasing]] | done | T12 | `task/T15-antialiasing` |
| [[T16 Shape model v2 and helper skeleton]] | done | T12, T13 | `task/T16-helper-skeleton` |
| [[T17 Snapping]] | done | T16 | `task/T17-snapping` |
| [[T18 Grid tool]] | done | T16 | `task/T18-grid-tool` |
| [[T19 Auto-numbering]] | done | T16, T17 | `task/T19-numbering` |
| [[T20 Outline snapping]] | done | T17 | `task/T20-outline-snapping` |
| [[T21 Cell fill and fill eraser]] | done | T18 | `task/T21-cell-fill` |
| [[T22 Numbering drives grid indices]] | done | T18, T19, T21 | `task/T22-numbered-grids` |
| [[T23 Arrow head proportional to width]] | done | T05 | `fix/arrow-head-scale` |
| [[T14 Performance and release validation]] | done | T12, T13, T15–T23 | `task/T14-release` |
| [[T24 Smooth redraws with large documents]] | done | T14 | `task/T24-layered-redraw` |
| [[T25 Linear-time selection with large documents]] | done | T14 | `task/T25-fast-lookup` |
| [[T26 Pan and zoom without re-rendering]] | done | T24 | `task/T26-gesture-redraw` |
| [[T29 Text blocks]] | done | T14 | `task/T29-text` |
| [[T32 Fast text rendering]] | done | T29 | `task/T32-fast-text` |
| [[T30 Basic TeX formulas]] | done | T29, T32 | `task/T30-tex` |
| [[T33 Math font for formulas]] | done | T30 | `task/T33-math-font` |
| [[T31 Text in rectangles and grid cells]] | done | T29 | `task/T31-shape-text` |
| [[T27 Linux packaging]] | done | T14 | `task/T27-packaging` |
| [[T28 Experimental native Wayland backend]] | done | T27 | `task/T28-wayland` |
| [[T34 Pen tablet input]] | done | T28 | `task/T34-pen-tablet` |
| [[T35 Pen pressure and native Wayland tablets]] | done | T34 | `task/T35-pen-pressure` |
| [[T36 Integrals in formulas]] | done | T33 | `task/T36-integrals` |
| [[T37 Remember the text size]] | done | T29, T31 | `task/T37-text-size-memory` |
| [[T38 Left-hand tool keys]] | done | T11, T12 | `task/T38-left-hand-keys` |
| [[T39 Accents in formulas]] | done | T36 | `task/T39-accents` |
| [[T40 Pen pressure on native Wayland]] | done | T35 | `fix/wayland-pen-pressure` |
| [[T41 Integral superscript at the advance]] | done | T36 | `fix/integral-superscript` |
| [[T42 Join pen tip bounces]] | done | T35 | `fix/pen-tip-bounce` |
| [[T43 Adopt clippy 1.99 lints]] | done | — | `chore/clippy-1-99` |
| [[T44 One keyboard per Wayland seat]] | done | T28 | `fix/wayland-seat-devices` |
| [[T45 Doubled keys after a long idle on Wayland]] | done | T44 | `fix/wayland-idle-doubled-keys` |
| [[T46 Native Wayland by default and Xwayland deprecated]] | done | T28, T44, T45 | `task/T46-wayland-default` |
| [[T47 Always-on diagnostics log]] | done | — | `task/T47-diagnostics-log` |
| [[T48 Clean exit on Ctrl-C]] | done | T47 | `fix/clean-exit-on-sigint` |
| [[T49 Long-running stability]] | done | T47 | `fix/long-running-stability` |
| [[T51 Build-time themes]] | done | — | `task/T51-build-time-themes` |
| [[T52 Text in shapes by default]] | done | — | `task/T52-shape-text-default` |
| [[T54 Math alphabet styles]] | done | — | `task/T54-math-alphabets` |
| [[T55 Math font subset for alphabets and symbols]] | done | T54 | `task/T55-math-font-subset` |
| [[T56 Bold math]] | done | T54, T55 | `task/T56-bold-math` |
| [[T57 Blackboard bold]] | done | T54, T55 | `task/T57-blackboard-bold` |
| [[T58 Fraktur letters]] | done | T54, T55 | `task/T58-fraktur` |
| [[T59 Script letters]] | done | T54, T55 | `task/T59-script-letters` |
| [[T60 Sans-serif and typewriter letters]] | done | T54, T55 | `task/T60-sans-and-mono` |
| [[T61 Hebrew letters]] | done | — | `task/T61-hebrew-letters` |
| [[T62 Complete Greek letters]] | done | T54 | `task/T62-complete-greek` |
| [[T63 Trigonometric and hyperbolic functions]] | done | — | `task/T63-trig-functions` |
| [[T64 Named operators with limits]] | done | T63 | `task/T64-named-operators` |
| [[T65 Set and logic symbols]] | done | T55 | `task/T65-set-logic-symbols` |
| [[T66 Big set and logic operators]] | done | T55, T65 | `task/T66-big-operators` |
| [[T67 Algebra and group theory symbols]] | done | T55, T64 | `task/T67-algebra-symbols` |
| [[T68 Category theory symbols]] | done | T55, T67 | `task/T68-category-symbols` |
| [[T69 Classical physics notation]] | done | T55, T56 | `task/T69-classical-physics` |
| [[T70 Quantum notation]] | done | T69 | `task/T70-quantum-notation` |
| [[T71 Combinatorics notation]] | done | T55 | `task/T71-combinatorics` |
| [[T72 Feature proposal]] | done | — | `docs/T72-feature-proposal` |
| [[T73 Continuous integration on GitHub]] | done | — | `task/T73-github-ci` |
| [[T74 Editor snapshots for tests]] | done | — | `task/T74-editor-snapshots` |
| [[T75 End-to-end test suite]] | done | T73, T74 | `task/T75-e2e-tests` |
| [[T76 Remembered text size past the ladder]] | done | T74 | `fix/remembered-text-size` |
| [[T77 Test sessions that leave the machine usable]] | done | — | `task/T77-gate-resource-limits` |
| [[T78 Formula ink outside its text box]] | done | T74 | `fix/formula-ink-outside-box` |
| [[T79 Wayland keyboard without a keymap]] | done | T75 | `fix/wayland-no-keymap` |
| [[T80 Mouse cursor in end-to-end screenshots]] | done | T75 | `fix/e2e-cursor-in-screenshots` |
| [[T81 Formula box too narrow while editing]] | done | T74 | `fix/formula-box-while-editing` |
| [[T82 Raise the binary size limit]] | done | — | `chore/T82-binary-limit` |
| [[T83 Paste text from the clipboard]] | done | — | `task/T83-paste-text` |
| [[T84 Grid from text]] | done | T83 | `task/T84-grid-from-text` |
| [[T85 Resize a committed grid]] | done | — | `task/T85-resize-grid` |
| [[T86 Zero-based numbering]] | done | — | `task/T86-zero-based` |
| [[T87 Graph or tree from an edge list]] | done | T84 | `task/T87-graph-from-edges` |
| [[T88 Bucket drag across cells]] | done | — | `task/T88-bucket-drag` |
| [[T89 Growing brackets]] | done | — | `task/T89-growing-brackets` |
| [[T90 Matrices and cases]] | done | T89 | `task/T90-matrices` |
| [[T91 Resize handles]] | done | — | `task/T91-resize-handles` |
| [[T92 Export the view to PNG]] | done | — | `task/T92-png-export` |
| [[T93 Coordinate plane from points]] | done | T87 | `task/T93-coordinate-plane` |
| [[T94 Autosave and crash recovery]] | done | — | `task/T94-autosave` |
| [[T95 Labels on plotted points]] | done | T93 | `task/T95-point-labels` |
| [[T96 Keywords for graph input]] | done | T87 | `task/T96-graph-keywords` |
| [[T97 Spaced edge pairs]] | done | T96 | `task/T97-spaced-edge-pairs` |
| [[T98 Math names and weights in graphs]] | done | T97 | `task/T98-math-graph-labels` |
| [[T99 Spacing commands]] | done | — | `task/T99-spacing-commands` |
| [[T100 Z-order keys]] | done | — | `task/T100-z-order-keys` |
| [[T101 Align and distribute]] | done | T100 | `task/T101-align-distribute` |
| [[T102 Graph input follow-ups]] | done | — | `task/T102-graph-input-follow-ups` |
| [[T103 Labelled extensible arrows]] | done | T99 | `task/T103-labelled-arrows` |
| [[T104 Segment tree drawing]] | done | T102 | `task/T104-segment-tree` |
| [[T105 Display mode]] | done | — | `task/T105-display-mode` |
| [[T106 Fading laser pointer]] | done | — | `task/T106-laser-pointer` |
| [[T107 Lock shapes]] | done | — | `task/T107-lock` |
| [[T108 Save and load]] | done | T107, T116 | `task/T108-save-and-load` |
| [[T109 Shape recognition]] | done | — | `task/T109-shape-recognition` |
| [[T110 Minimap]] | done | — | `task/T110-minimap` |
| [[T111 Command palette]] | done | — | `task/T111-command-palette` |
| [[T112 User macros]] | done | T105 | `task/T112-user-macros` |
| [[T113 Shortcut sheet]] | done | T111 | `task/T113-shortcut-sheet` |
| [[T114 Export to SVG]] | done | — | `task/T114-svg-export` |
| [[T115 Copy the selection as an image]] | done | — | `task/T115-copy-as-image` |
| [[T116 Pages]] | done | — | `task/T116-pages` |
| [[T53 Release 1.5.0]] | done | T46–T49, T51, T52, T54–T107, T109–T111 | `chore/release-1.5.0` |
| [[T117 Looser shape recognition]] | done | — | `task/T117-looser-recognition` |
| [[T119 Forest layout in layers]] | done | — | `task/T119-forest-layers` |
| [[T120 Weight label on diagonal edges]] | done | — | `fix/weight-label-tie` |
| [[T121 Self-loops and opposite edges in graphs]] | done | — | `fix/graph-loops-and-lanes` |
| [[T122 ASCII text in the palette and the sheet]] | done | — | `fix/ui-text-ascii` |
| [[T123 Menu font]] | done | T122 | `task/T123-menu-font` |
| [[T124 Page switcher in the toolbar]] | done | T116, T123 | `task/T124-page-switcher` |
| [[T125 Six pages, one per row]] | done | T124 | `fix/six-pages` |
| [[T126 Menu islands]] | done | T123, T125 | `task/T126-menu-islands` |
| [[T118 Release 1.6.0]] | done | T53, T108, T112–T117, T119–T125 | `chore/release-1.6.0` |
| [[T50 Version 2.0.0 refactor]] | done | T46–T49, T51–T72, T118, T127–T178 | `task/T50-v2-refactor` |
| [[T127 2.0 audit and baseline]] | done | T118 | `task/T127-2-0-audit-and-baseline` |
| [[T128 Keep X11 and revert the deprecation]] | done | T127 | `task/T128-keep-x11-revert-the-deprecation` |
| [[T129 Release gate with end-to-end on X11 and Wayland]] | done | T127 | `task/T129-release-gate-with-end-to-end-on-x11-and-` |
| [[T130 Coverage in CI with a ratchet]] | done | T127 | `task/T130-coverage-in-ci-with-a-ratchet` |
| [[T131 No dynamic dispatch and stricter lints]] | done | T127 | `task/T131-no-dynamic-dispatch-and-stricter-lints` |
| [[T132 Workspace split with unsafe levels]] | done | T131 | `task/T132-workspace-split-with-unsafe-levels` |
| [[T133 Typed units and ids]] | done | T132 | `task/T133-typed-units-and-ids` |
| [[T134 The control automaton states, inputs and effects]] | done | T132 | `task/T134-the-control-automaton-states-inputs-effe` |
| [[T135 Automaton modal states, pages, camera and selection]] | done | T133, T134 | `task/T135-automaton-modal-states-pages-camera-and-` |
| [[T136 Automaton gestures and text editing per tool]] | done | T133, T134 | `task/T136-automaton-gestures-and-text-editing-per-` |
| [[T137 Automaton effects queue and time as an input]] | done | T133, T134 | `task/T137-automaton-effects-queue-and-time-as-an-i` |
| [[T138 Model-based tests of the automaton]] | done | T135, T136, T137 | `task/T138-model-based-tests-of-the-automaton` |
| [[T139 Split tex.rs into modules]] | done | T132 | `task/T139-split-tex-rs-into-modules` |
| [[T140 Platform and Gpu traits with recording interpreters]] | done | T132, T137 | `task/T140-platform-and-gpu-traits-with-recording-i` |
| [[T141 Fuzz of the shell through the recording platform]] | done | T140, T167 | `task/T141-fuzz-of-the-shell-through-the-recording-` |
| [[T142 draw-sys foundation with dlopen, safe wrappers and the unsafe test set]] | done | T132, T140 | `task/T142-draw-sys-foundation-dlopen-safe-wrappers` |
| [[T143 Wayland backend with window, keyboard, pointer, tablet and clipboard]] | done | T168–T171 | `task/T143-wayland-backend-window-keyboard-pointer-` |
| [[T144 X11 backend with window, keyboard, pointer, XInput2 pressure and selections]] | done | T175–T178 | `task/T144-x11-backend-window-keyboard-pointer-xinp` |
| [[T145 OpenGL ES 3.0 context and loader (EGL and GLX)]] | done | T142 | `task/T145-opengl-es-3-0-context-and-loader-egl-and` |
| [[T146 Retained renderer in draw-gfx]] | done | T145, T135, T136, T153, T161 | `task/T146-retained-renderer-in-draw-gfx` |
| [[T147 Frame pacing by the compositor and idle at zero]] | done | T143, T144, T146 | `task/T147-frame-pacing-by-the-compositor-and-idle-` |
| [[T148 Multithreaded tessellation, only with a measured gain]] | done | T146 | `task/T148-multithreaded-tessellation-only-with-a-m` |
| [[T149 Cutover removing miniquad and macroquad]] | done | T127–T149, T152–T173, T175–T178 | `task/T149-cutover-remove-miniquad-and-macroquad` |
| [[T150 Optional Vulkan backend for the Gpu trait]] | done (not built, [[ADR-T150-1 Vulkan backend not built]]) | T149 | `task/T150-optional-vulkan-backend-for-the-gpu-trai` |
| [[T151 Release 2.0.0]] | done | T127–T149, T152–T183 | `task/T151-release-2-0-0` |
| [[T152 Command line and DRAW_* variables audit]] | done | T128, T127 | `task/T152-command-line-and-draw-variables-audit` |
| [[T153 Text and select as sub-automata]] | done | T136, T138 | `task/T153-text-and-select-as-sub-automata` |
| [[T154 Environment variables to flags]] | done | T152, T129 | `task/T154-environment-variables-to-flags` |
| [[T155 Gpu migration of the drawing]] | done | T157–T161 | `task/T155-gpu-migration-of-the-drawing` |
| [[T156 Platform migration of input and the loop]] | done | T162–T164 | `task/T156-platform-migration-of-input-and-the-loop` |
| [[T157 macroquad Gpu interpreter]] | done | T140 | `task/T157-macroquad-gpu-interpreter` |
| [[T158 Render batch over Gpu]] | done | T157 | `task/T158-render-batch-over-gpu` |
| [[T159 Minimap and frame cache over Gpu]] | done | T158 | `task/T159-minimap-and-frame-cache-over-gpu` |
| [[T160 Toolbar and menus over Gpu]] | done | T159 | `task/T160-toolbar-and-menus-over-gpu` |
| [[T161 UI text over Gpu]] | done | T160 | `task/T161-ui-text-over-gpu` |
| [[T162 RawEvent and the input collector]] | done | T140, T161 | `task/T162-rawevent-and-the-input-collector` |
| [[T163 macroquad Platform interpreter and the loop]] | done | T162 | `task/T163-macroquad-platform-interpreter-and-the-loop` |
| [[T164 Generic run over Platform and Gpu]] | done | T165–T167 | `task/T164-generic-run-over-platform-and-gpu` |
| [[T165 RenderCtx over Gpu for the drawing and UI text]] | done | T163 | `task/T165-renderctx-over-gpu-for-the-drawing-and-u` |
| [[T166 Minimap, toolbar, export and app over RenderCtx]] | done | T165 | `task/T166-minimap-toolbar-export-and-app-over-rend` |
| [[T167 Generic run and the match in main]] | done | T166 | `task/T167-generic-run-and-the-match-in-main` |
| [[T168 Wayland connection, window and protocol states]] | done | T142, T145 | `task/T168-wayland-connection-window-and-protocol-` |
| [[T169 Wayland keyboard, pointer and seat]] | done | T168 | `task/T169-wayland-keyboard-pointer-and-seat` |
| [[T170 Wayland tablet and clipboard]] | done | T169 | `task/T170-wayland-tablet-and-clipboard` |
| [[T171 Wayland platform in main and the e2e suite]] | done | T170 | `task/T171-wayland-platform-in-main-and-the-e2e-su` |
| [[T172 Retained renderer in the app]] | done | T146, T173, T179, T180 | `task/T172-retained-renderer-in-the-app` |
| [[T173 Camera uniform and analytic anti-aliasing over Gpu]] | done | T146 | `task/T173-camera-uniform-and-analytic-anti-aliasi` |
| [[T174 Nix flake for NixOS]] | done | — | `task/T174-nix-flake-for-nixos` |
| [[T175 X11 connection, window and GLX context]] | done | T142, T145 | `task/T175-x11-connection-window-and-glx-context` |
| [[T176 X11 keyboard, pointer and XInput2 pressure]] | done | T175 | `task/T176-x11-keyboard-pointer-and-xinput2-pressu` |
| [[T177 X11 selections and clean exit]] | done | T176 | `task/T177-x11-selections-and-clean-exit` |
| [[T178 X11 platform in main and the e2e suite]] | done | T177 | `task/T178-x11-platform-in-main-and-the-e2e-suite` |
| [[T179 Tessellator parity with the app's drawing]] | done | T146, T173 | `task/T179-tessellator-parity-with-the-app-s-draw` |
| [[T180 Text and formulas on the retained path]] | done | T146, T173, T179 | `task/T180-text-and-formulas-on-the-retained-path` |
| [[T184 Select click shows the selection]] | done | — | `fix/select-click-redraw` |
| [[T185 Wayland title bar and window size]] | done | — | `fix/wayland-decorations-and-size` |
| [[T186 CRLF line endings in draw files]] | done | — | `fix/draw-file-crlf` |
| [[T187 Windows ADRs and portable seams]] | done | — | `task/T187-windows-adrs-and-portable-seams` |
| [[T188 Win32 window thread and message loop]] | done | T187 | `task/T188-win32-window-thread-and-message-loop` |
| [[T189 Direct3D 11 Gpu]] | done | T188 | `task/T189-direct3d-11-gpu` |
| [[T190 Windows keyboard and pointer]] | done | T188 | `task/T190-windows-keyboard-and-pointer` |
| [[T191 Windows pen and clipboard]] | done | T190 | `task/T191-windows-pen-and-clipboard` |
| [[T192 Windows platform in main and the e2e suite]] | done | T189, T191 | `task/T192-windows-platform-in-main-and-the-e2e-suite` |
| [[T193 Windows installer, signing and packages]] | review | T204 | `task/T193-windows-installer-signing-and-packages` |
| [[T203 Windows clean exit and crash dump]] | done | T192 | `task/T203-windows-clean-exit-and-crash-dump` |
| [[T204 Windows e2e suite and release gate]] | done | T203 | `task/T204-windows-e2e-suite-and-release-gate` |
| [[T194 Nightly Miri and X11 end-to-end jobs]] | done | — | `fix/nightly-miri-and-x11-e2e` |
| [[T195 X11 GLX window is double-buffered]] | done | — | `fix/x11-glx-double-buffer` |
| [[T196 Pen pressure on X11 through Xwayland]] | done | — | `fix/x11-pen-pressure-xwayland` |
| [[T197 Idle frame wait ends early on X11]] | done | — | `fix/x11-idle-frame-wait` |
| [[T198 Raw motion in the X11 tests on the Ubuntu runners]] | done | — | `fix/x11-raw-motion-xdotool` |
| [[T199 Grids with overflowing sides]] | done | — | `fix/grid-side-overflow` |
| [[T200 Segments, marks and frame context]] | done | — | `task/T200-segments-marks-frame-context` |
| [[T201 Compact diagnostics report]] | done | T200 | `task/T201-compact-diagnostics-report` |
| [[T202 Diagnostics trace export]] | done | T201 | `task/T202-diagnostics-trace-export` |
| [[T205 Files in the documents folder]] | done | — | `task/T205-files-in-the-documents-folder` |
| [[T206 Warn when the files folder is not reachable]] | done | T205 | `task/T206-warn-when-the-files-folder-is-not-reachable` |
| [[T207 Copy the view as an image]] | done | — | `task/T207-copy-the-view-as-an-image` |
| [[T208 Documentation site]] | done | — | `task/T208-documentation-site` |
| [[T209 Shrink the README to point at the site]] | done | T208 | `task/T209-shrink-the-readme-to-point-at-the-site` |
| [[T210 Detach from the terminal on launch]] | done | — | `task/T210-detach-from-terminal` |
| [[T211 Release gate reads the right Windows job]] | done | — | `task/T211-release-gate-windows-job` |
| [[T212 End-to-end export case follows the files folder]] | done | — | `task/T212-e2e-export-files-folder` |
| [[T213 Native fault exit code on Windows]] | done | — | `task/T213-native-fault-exit-code` |
| [[T214 Windows end-to-end suite runs green]] | done | T218 | `task/T214-windows-e2e-green` |
| [[T215 Unsigned rehearsal of the Windows packages]] | done | — | `task/T215-windows-packages-rehearsal` |
| [[T216 Open empty and new files from the command line]] | done | — | `task/T216-open-empty-and-new-files` |
| [[T217 Test gates report every failure and stop hung runs]] | done | T213 | `task/T217-gates-report-every-failure` |
| [[T218 Present the frames on Windows]] | done | — | `task/T218-present-frames-on-windows` |
| [[T219 Crashes in the X11 tests]] | done | — | `task/T219-crashes-in-the-x11-tests` |
| [[T220 Publish the Flatpak repository with the site]] | ready | — | `task/T220-publish-the-flatpak-repository` |
| [[T221 Bold, italic, code and strikethrough in text blocks]] | done | — | `task/T221-inline-styles-in-text-blocks` |
| [[T222 Full Markdown in the converter]] | done | T221, T224 | `task/T222-full-markdown-in-the-converter` |
| [[T223 Audit what agent sessions read]] | done | — | `task/T223-audit-agent-sessions` |
| [[T224 Fenced code blocks in text blocks]] | done | T221 | `task/T224-fenced-code-blocks-in-text-blocks` |
| [[T225 Markdown containers, links, images and tables in the converter]] | done | T222 | `task/T225-markdown-containers-links-images-tables` |
| [[T226 Tablet interaction proposal]] | done | — | `task/T226-tablet-interaction-proposal` |
| [[T227 Android build and CI]] | done | — | `task/T227-android-build-and-ci` |
| [[T228 Background image layer]] | done | — | `task/T228-background-image-layer` |
| [[T229 Android platform]] | done | T227 | `task/T229-android-platform` |
| [[T230 Touch and pen input on Android]] | done | T229, T226 | `task/T230-touch-and-pen-input-on-android` |
| [[T231 Touch interface]] | done | T230, T226 | `task/T231-touch-interface` |
| [[T232 Stroke times and session mode]] | ready | T228, T229, T243, T254, T264, T283 | `task/T232-stroke-times-and-session-mode` |
| [[T233 PDF pages as backgrounds]] | ready | T228, T227, T254 | `task/T233-pdf-pages-as-backgrounds` |
| [[T234 Android rotation and EGL surface resize]] | done | T229, T230, T231 | `task/T234-android-rotation-and-egl-surface-resize` |
| [[T235 Tablet UI icons and prototype visual parity]] | done | T231 | `task/T235-tablet-ui-icons-and-prototype-parity` |
| [[T236 Android soft keyboard and TeX accessory bar]] | done | T229, T231 | `task/T236-android-soft-keyboard-and-tex-bar` |
| [[T237 Tablet flow survey]] | done | T231, T235, T236 | `task/T237-tablet-flow-survey` |
| [[T238 Tablet flow prototype]] | done | T237 | `task/T238-tablet-flow-prototype` |
| [[T239 Plan the tablet flow tasks]] | done | T237, T238 | `task/T239-plan-the-tablet-flow-tasks` |
| [[T240 Storage and autosave on Android]] | done | T236 | `task/T240-storage-and-autosave-on-android` |
| [[T241 Result messages]] | done | T240 | `task/T241-result-messages` |
| [[T242 Files out of the app on Android]] | done | T241 | `task/T242-files-out-of-the-app-on-android` |
| [[T243 Whole-page image]] | done | T242 | `task/T243-whole-page-image` |
| [[T244 Export menu]] | done | T243 | `task/T244-export-menu` |
| [[T245 Back closes the topmost layer]] | done | T244 | `task/T245-back-closes-the-topmost-layer` |
| [[T246 Drawings on disk]] | done | T245 | `task/T246-drawings-on-disk` |
| [[T247 Drawings screen]] | done | T246 | `task/T247-drawings-screen` |
| [[T248 Drawing menu on the name]] | done | T247 | `task/T248-drawing-menu-on-the-name` |
| [[T249 Any number of pages in a drawing]] | done | T248 | `task/T249-any-number-of-pages-in-a-drawing` |
| [[T250 Page operations]] | done | T249 | `task/T250-page-operations` |
| [[T251 Page buttons and Pages panel]] | done | T250 | `task/T251-page-buttons-and-pages-panel` |
| [[T252 Page images in memory and dark paper]] | done | T251 | `task/T252-page-images-in-memory-and-dark-paper` |
| [[T253 PDF pages from Android]] | done | T252 | `task/T253-pdf-pages-from-android` |
| [[T254 Solve a list in PDF]] | done | T253 | `task/T254-solve-a-list-in-pdf` |
| [[T255 Images as shapes]] | done | T254 | `task/T255-images-as-shapes` |
| [[T256 Draw and export images]] | done | T255 | `task/T256-draw-and-export-images` |
| [[T257 Resize and crop images]] | done | T256 | `task/T257-resize-and-crop-images` |
| [[T258 Photos and the camera]] | done | T257 | `task/T258-photos-and-the-camera` |
| [[T259 Insert menu]] | done | T258 | `task/T259-insert-menu` |
| [[T260 Settings that are remembered]] | done | T259 | `task/T260-settings-that-are-remembered` |
| [[T261 System clipboard on Android]] | done | T259 | `task/T261-system-clipboard-on-android` |
| [[T262 Tool options on a second tap]] | done | T259 | `task/T262-tool-options-on-a-second-tap` |
| [[T263 Canvas menu on a long press]] | ready | T261 | `task/T263-canvas-menu-on-a-long-press` |
| [[T264 Open and receive files from other apps]] | ready | T259 | `task/T264-open-and-receive-files-from-other-apps` |
| [[T265 Command list for touch]] | ready | T259 | `task/T265-command-list-for-touch` |
| [[T266 Gesture guide]] | ready | T263, T260 | `task/T266-gesture-guide` |
| [[T267 Eraser area follows the speed]] | done | T230 | `task/T267-eraser-area-follows-the-speed` |
| [[T268 Scribble to erase]] | done | T117, T267 | `task/T268-scribble-to-erase` |
| [[T269 Study and exam interview]] | done | T254 | `task/T269-study-and-exam-interview` |
| [[T270 Proposal pipeline]] | done | T269 | `task/T270-proposal-pipeline` |
| [[T271 Study and exam proposal]] | done | T269, T270 | `task/T271-study-and-exam-proposal` |
| [[T272 Study and exam prototypes]] | done | T271 | `task/T272-study-and-exam-prototypes` |
| [[T273 Study and exam feedback and plan]] | done | T272 | `task/T273-study-and-exam-feedback-and-plan` |
| [[T274 Books of many pages]] | done | T254 | `task/T274-books-of-many-pages` |
| [[T275 Hold to shape on the desktop]] | done | T230, T268 | `task/T275-hold-to-shape-on-the-desktop` |
| [[T276 Small pen dots]] | done | T34, T35, T230 | `fix/T276-small-pen-dots` |
| [[T277 draw as a library]] | done | T262 | `task/T277-draw-as-a-library` |
| [[T278 Select text in a block]] | done | T277 | `task/T278-select-text-in-a-block` |
| [[T279 Cut and copy text in a block]] | done | T278 | `task/T279-cut-and-copy-text-in-a-block` |
| [[T280 Undo and redo while typing]] | done | T279 | `task/T280-undo-and-redo-while-typing` |
| [[T281 Select words and lines by clicks]] | done | T280 | `task/T281-select-words-and-lines-by-clicks` |
| [[T282 Select text by touch]] | done | T281 | `task/T282-select-text-by-touch` |
| [[T283 Stroke times in the document]] | ready | T249, T255 | `task/T283-stroke-times-in-the-document` |
