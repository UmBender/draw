# Text & Formulas

## Typing in a text block

While a block is open every key types; only these act:

| Key | Action | Key | Action |
|-----|--------|-----|--------|
| `Esc`, `Ctrl+Enter` | Finish (one undo step) | `Ctrl+Z` / `Ctrl+Shift+Z`, `Ctrl+Y` | Undo / redo typing |
| `Enter` | New line | `Tab` | Four spaces |
| `←` `→` `↑` `↓` | Move the caret | `Home` / `End` | Line start / end |
| `Ctrl+←` / `Ctrl+→` | Move by word | `Ctrl+Home` / `Ctrl+End` | Start / end of the text |
| `Shift` + a move, drag, `Shift` + click | Select | `Ctrl+A` | Select all the text |
| `Backspace` / `Delete` | Delete a character or the selection | `Ctrl+Backspace` / `Ctrl+Delete` | Delete a word |
| Click outside | Finish | Typing over a selection | Replaces it |
| `Ctrl+C` / `Ctrl+X` | Copy / cut the selected text | `Ctrl+V` | Paste text from the system clipboard |
| `Ctrl+]` / `Ctrl+[` | Bigger / smaller text | Double / triple click | Select a word / a line; drag to take more |

While you type, `Ctrl+Z` takes back the last change, not the whole text:
characters typed in a row go together, up to a space or a line break. To
throw an edit away, undo until nothing is left to undo, then press `Esc`.

Edit a block again with the Text tool (click it) or Select (double-click
it). Its size starts from `[` / `]` and its colour from `1`–`6` when you
click; `Ctrl+]` / `Ctrl+[` resize it while you type. After you resize a
block, the next new blocks (and empty shapes or cells) start at that
on-screen size, even after a zoom; press `[` or `]` to go back to the
stroke-width size.

## Typing in a shape

With the Text tool (`T`), click inside a rectangle, ellipse or grid cell
to type into it; with Select, click again on the selected shape. All the
keys above work, and in a grid cell:

| Key | Action |
|-----|--------|
| `Tab` / `Shift+Tab` | Next / previous cell (wraps around the grid) |
| `Enter` / `Shift+Enter` | Cell below / above |

Text shrinks to fit the shape, moves and copies with it, and works with
formulas; the fill eraser clears it. A **numbered** rectangle or circle
holds no text, its number is its content: clicking inside one with the
Text tool starts a free text block there. Grids keep text in their cells
even with indices on.

## Bold, italic, code and strikethrough

Mark up part of a line as in Markdown, in a text block, a shape or a grid
cell. The finished text shows the style without its markers; while you
edit, it shows the source. No key adds the markers: you type them.

| Write | For |
|-------|-----|
| `**bold**`, `__bold__` | Bold |
| `*italic*`, `_italic_` | Italic |
| `***both***` | Bold italic |
| `` `code` `` | Code, on a tinted band |
| `~~struck~~` | A line through the text |

- A pair of markers opens and closes on the same line. A marker with no
  partner stays as written, so `2 * 3`, `x_1`, `snake_case_name` and
  `a ~ b` are plain text.
- The rules are Markdown's, so `a*b*c` makes `b` italic. To keep a `*`,
  write `\*` (also `\_`, `` \` `` and `\~`), or put it in code or in a
  `$…$` formula.
- Nothing inside code is styled or typeset: `` `$x$` `` shows its dollars.
  To put a backtick in code, use two around it: ``` ``a`b`` ```.
- A formula keeps its own look; a `*` inside it is part of the formula.

SVG and PNG exports show the same styles.

## Code blocks

Put code between two fence lines, in a text block, a shape or a grid cell:

````text
```cpp
dp[i] = max(dp[i-1], a*b);  // $x$ stays as typed
```
````

The finished text hides the fence lines and draws the code on one tinted
box, exactly as written: no styles, no formulas, no `\` escapes.

- A fence is a line that starts, with no indent, with three or more
  backticks or `~`. The line that closes it uses the same character, at
  least as many times, and nothing else.
- A block that is never closed runs to the end of the text.
- A word after the opening fence, such as `cpp`, is kept but not shown;
  there is no syntax highlighting.
- To show a fence inside a block, use a longer fence or the other
  character around it.

SVG and PNG exports show the same box.

## Formulas in text blocks

Write `$…$` inside a text block for a formula in a small TeX subset. It is
typeset in Latin Modern Math — the LaTeX look, with italic variables —
once the block is finished, and shows its source while you edit:

```text
$dp_{i,j} = \min(dp_{i-1,j}, dp_{i,j-1}) + a_{i,j}$ in $O(nm)$
```

| Write | For |
|-------|-----|
| `x^2`, `x_i`, `x_{i,j}^{2k}` | Superscript, subscript (one character or `{group}`) |
| `\frac{a}{b}`, `\binom{n}{k}`, `\sqrt{x}` | Fraction, binomial, root |
| `$$\sum_{i=1}^n \frac{a_i}{b_i}$$` | Display formula: own line, centred, larger operators, full-size fraction parts |
| `$\newcommand{\R}{\mathbb{R}}$`, `\newcommand{\f}[2]{#1+#2}`, `\renewcommand` | Define a macro for every formula of the drawing (up to 9 arguments; the definition draws nothing; the block higher in the stack wins; built-in names such as `\abs` cannot be redefined) |
| `\dfrac{a}{b}`, `\tfrac{a}{b}`, `\displaystyle`, `\textstyle` | Force display or inline style (the switches last to the end of their group) |
| `\left( \frac{a}{b} \right)^2`, `\left. x \right|` | Brackets that grow to fit (`.` draws nothing) |
| `\begin{pmatrix} a & b \\ c & d \end{pmatrix}`, `matrix`, `bmatrix`, `vmatrix` | Matrices, on one line |
| `\begin{cases} 1 & n = 0 \\ 2 & n > 0 \end{cases}` | Piecewise definitions |
| `{n \choose k}`, `{n \brack k}`, `{n \brace k}`, `{a \over b}`, `{a \atop b}` | Infix forms: split their `{group}` (or the formula) in two |
| `\tbinom{n}{k}`, `\dbinom{n}{k}`, `\multiset{n}{k}` | Binomials (`\multiset` in double parentheses) |
| `x^{\underline{k}}`, `x^{\overline{k}}`, `a \nmid b`, `\#A`, `\lvert A \rvert` | Falling and rising factorials, does not divide, cardinality |
| `\sum_{i=1}^{n}`, `\prod`, `\min_i`, `\max`, `\lim` | Big operators with limits |
| `\bigcup_{i=1}^{n} A_i`, `\bigcap \bigwedge \bigvee \bigoplus \bigotimes \bigodot \biguplus \bigsqcup \coprod` | Big set and logic operators, limits above and below like `\sum` |
| `\int_0^1 f(x)\,dx`, `\iint`, `\iiint`, `\oint`, `\oiint` | Integrals, limits beside the sign; `\,` is a thin space |
| `a\,b \: c \; d \quad e \qquad f`, `a\!b`, `a\ b`, `a~b` | Spaces: thin, medium, thick, 1 em, 2 em; `\!` is negative; `\ ` and `~` one word space |
| `\inf \sup \liminf \limsup \det \Pr \gcd` | Named operators with limits below (`\limsup_{n\to\infty} a_n`) |
| `\log \ln \lcm \exp \lg \deg \dim \ker \hom \arg`, `a \bmod m`, `\pmod{m}` | Upright functions |
| `\operatorname{rank}`, `\operatorname*{argmin}_x` | Any other operator name; with `*` it takes limits |
| `\sin \cos \tan \cot \sec \csc`, `\arcsin \arccos \arctan`, `\sinh \cosh \tanh \coth` | Trigonometric and hyperbolic functions (`\sin^2\theta`) |
| `\arccot \arcsec \arccsc \sech \csch` | More functions, not in LaTeX's base set |
| `\alpha` … `\omega`, `\Gamma` … `\Omega` | Greek letters |
| `\varepsilon \vartheta \varkappa \varpi \varrho \varsigma \varphi` | Variant Greek letters |
| `\varGamma` … `\varOmega` | Italic Greek capitals |
| `\Alpha \Beta \Epsilon \Zeta \Eta \Iota \Kappa \Mu \Nu \Omicron \Rho \Tau \Chi` | Greek capitals that look like Latin letters (unicode-math names) |
| `\aleph \beth \gimel \daleth` | Hebrew letters (`\aleph_0`) |
| `\mathcal{F}` | Calligraphic capitals |
| `\mathrm{d}x`, `\mathit{diff}`, `\mathnormal{\Gamma}` | Upright roman letters, an italic word, italic Greek capitals (the innermost alphabet wins) |
| `\mathbf{v}`, `\boldsymbol{\alpha}`, `\bm{x}` | Bold: upright bold letters, digits and Greek capitals; bold italic Latin and Greek |
| `\mathbb{R}`, `\mathbb{Z}_p`, `\mathds{1}_A` | Blackboard bold capitals, lowercase and digits (`\mathds` is the same) |
| `\mathfrak{g}`, `\mathfrak{p}`, `\mathfrak{S}_n` | Fraktur capitals and lowercase |
| `\mathscr{L}`, `\mathscr{F}` | Script capitals (the same letters as `\mathcal`; the font has no script lowercase) |
| `\mathsf{G}`, `\mathtt{x1}` | Sans-serif and typewriter letters and digits (`\mathbf{\mathsf{x}}` is bold sans) |
| `\vec{F}`, `\hat{n}`, `\tilde{x}`, `\dot{x}`, `\ddot{x}`, `\bar{v}`, `\overline{AB}` | Accents centred over their argument |
| `\le \ge \ne \approx \equiv \cdot \times \div \pm \to \leftarrow \Rightarrow \iff \in \notin \subset \cup \cap \land \lor \neg \oplus \infty \ldots \cdots` | Relations and operators |
| `\lfloor \rfloor \lceil \rceil \{ \} \| \langle \rangle` | Brackets |
| `\partial \nabla` | Calculus, vectors |
| `\hbar \ell \Re \Im \AA \degree` | Letters, constants |
| `\forall \exists \emptyset \prime` | Logic, sets |
| `\vdots \ddots \vert \Vert` | Dots, bars |
| `\propto \sim \simeq \cong \ll \gg \lesssim \gtrsim \doteq \coloneqq \parallel \perp \mid` | More relations |
| `\rightarrow \leftrightarrow \Leftarrow \Leftrightarrow \uparrow \downarrow \mapsto \rightleftharpoons` | More arrows |
| `\mp \otimes \wedge \vee \circ \ast \star \bullet \dagger` | More binary operators |
| `\setminus \sqcup \sqcap \uplus`, `\supset \subseteq \supseteq \subsetneq \supsetneq \nsubseteq \ni`, `\complement \varnothing` | Sets (`A \setminus B`) |
| `\lnot \veebar \barwedge \top \bot \nexists`, `\vdash \models`, `\implies \impliedby` | Logic; `\implies` is spaced wider, as in amsmath |
| `\lvert x \rvert`, `\lVert v \rVert` | Absolute value and norm bars |
| `N \trianglelefteq G`, `\lhd \unlhd \rhd \unrhd \triangleleft \triangleright \trianglerighteq \ntriangleleft \ntriangleright` | Normal subgroup relations |
| `N \rtimes H`, `\ltimes \wr \odot \ominus \oslash \boxplus \boxtimes \amalg \diamond` | Semidirect, wreath and other algebra operators |
| `\Hom(A, B)`, `\End \Aut \Inn \Gal \Ker \im \coker \id \sgn \tr \rank` | Algebra operator names (upright); `\operatorname{char}` for the characteristic |
| `f\colon A \to B`, `F \dashv G`, `\Ob \Mor`, `\mathcal{C}^{\op}` | Category theory (`\colon` is punctuation); categories as `\mathbf{Set}` |
| `\hookrightarrow \twoheadrightarrow \rightarrowtail \hookleftarrow \twoheadleftarrow \leftarrowtail` | Monos and epis |
| `\longrightarrow \longleftarrow \longleftrightarrow \longmapsto \Longrightarrow \Longleftarrow \Longleftrightarrow` | Long arrows |
| `\rightrightarrows \leftleftarrows \leftrightarrows \rightleftarrows`, `\nearrow \searrow \swarrow \nwarrow`, `\Uparrow \Downarrow \Updownarrow \updownarrow` | Parallel, diagonal and double arrows |
| `A \xrightarrow{f} B`, `\xrightarrow[n\to\infty]{f_n}`, `\xleftarrow \xleftrightarrow \xRightarrow \xLeftarrow \xLeftrightarrow \xmapsto \xhookrightarrow` | Arrows that stretch to a label above (and an optional `[label]` below) |
| `\vb{F} = m\dddot{x}`, `\Box \square \triangle \angle`, `\ohm \micro`, `\grad \curl` | Classical physics: triple dot, d'Alembertian, angle, units, gradient and curl |
| `\dd{x}`, `\dv{f}{x}`, `\pdv{f}{x}`, `\dv{x}`, `\abs{x}`, `\norm{v}`, `\order{h^2}`, `\vu{n}` | `physics` shortcuts, drawn as their long form (`\frac{\mathrm{d}f}{\mathrm{d}x}`, …); `\div` stays `÷` |
| `\bra{\psi}`, `\ket{0}`, `\braket{\phi}{\psi}`, `\ketbra{0}{1}`, `\expval{H}`, `\mel{n}{H}{m}` | Dirac notation (`⟨φ\|ψ⟩`); brackets keep their normal size |
| `\comm{A}{B}`, `\acomm{A}{B}`, `A^\dag`, `\Tr\rho`, `\ket{0}\otimes\ket{1}` | Commutators `[A,B]`, anticommutators `{A,B}`, adjoint and trace |
| `\text{…}` | Upright text inside a formula |
| `\$` | A literal dollar sign (a lone `$` also stays plain) |

A formula stays on one line of source; a `$$…$$` one gets a line of its
own when typeset. Anything outside the subset is drawn as
typed in red, so a typo shows.

A printable one-page version lives in
[`docs/features/Contest cheat sheet.md`](https://github.com/UmBender/draw/blob/main/docs/features/Contest%20cheat%20sheet.md).
