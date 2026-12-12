BASE=0c7632f1b13abfa6aa24200ec509a669b8487309

# T126 · HTML resource budgets

## Reading

I read the planning rules and the four sections of the 2026-12-12 T123
`codex-xiu-plugins-tools.md` audit alongside their rows in `triage.md`.
D61 makes a page supplied by a hosted client part of the input boundary.

- **03, partly confirmed.** Descendant and general-sibling searches retry
  the same compound on the same element through many paths. The cascade
  repeats this for each rule and element. Tree depth 512 still permits
  combinatorial work. As the verifier notes, the sibling walk itself loops.
  Recursion follows selector length. Count work on failing chains of both kinds.
- **07, confirmed.** Preserved newlines become separate boxes. Every new
  line reopens the inline ancestors, so one text node can generate lines
  times nesting depth in fragments before the paint limit sees anything.
  Check both a single source and multiple sources sharing a document.
- **08, confirmed.** The 65,536-component limit counts a large owned
  string once. Doubling through var() clones its bytes, and successive
  properties can retain the expanded results with fresh allowances.
  Test byte boundaries and cumulative copying across properties.
- **09, confirmed.** Only the fetch list stops at 256 imports. The sheet
  still resolves and retains further rules. A long base also multiplies
  short references into stored addresses outside the reply byte count.
  Check both import views and account for expansion even on denied loads.
