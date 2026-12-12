# HTML parser conformance

Run `cargo run -p lhtml-conformance -- report` from the workspace to refresh the measurements below.
Point `LHTML_HTML5LIB_TESTS` at a local html5lib-tests checkout containing `tree-construction/` and
`tokenizer/`. For a source archive, set `LHTML_HTML5LIB_REVISION` to its recorded full commit ID.
The runner reads the corpus offline. The checked-in `local/` fixtures are original 0BSD examples.

<!-- BEGIN measured results -->

Upstream html5lib-tests commit: unavailable (no corpus supplied).

| Suite file | Comparison | Pass | Fail | Skip | Pass / total |
| --- | --- | ---: | ---: | ---: | ---: |
| upstream/tree-construction | trees | — | — | — | not run (LHTML_HTML5LIB_TESTS unset or empty) |
| local/tree-construction/original.dat | trees | 4 | 5 | 1 | 40.0% |
| upstream/tree-construction | tree-errors | — | — | — | not run (LHTML_HTML5LIB_TESTS unset or empty) |
| local/tree-construction/original.dat | tree-errors | 4 | 5 | 1 | 40.0% |
| upstream/tokenizer | tokens | — | — | — | not run (LHTML_HTML5LIB_TESTS unset or empty) |
| local/tokenizer/local.test | tokens | 6 | 4 | 0 | 60.0% |
| upstream/tokenizer | tokenizer-errors | — | — | — | not run (LHTML_HTML5LIB_TESTS unset or empty) |
| local/tokenizer/local.test | tokenizer-errors | 7 | 3 | 0 | 70.0% |

<!-- END measured results -->

Each row measures one file and one comparison. The denominator includes skips. An ID such as
`local/tokenizer/local.test#4@RCDATA` means the fourth JSON case, run in its RCDATA initial state.
One tree ID measures one document or fragment with scripting off. An explicit `#script-on` case is
**skipped: no script engine (D13)** for both its tree and its errors. Cases under `tree-construction/scripted/`
also require scripting unless marked `#script-off`. The script *tokenizer state* can
still be tested with JavaScript disabled. Tree dumps preserve whitespace inside text and attribute values.
Error rows compare counts, including dropped diagnostics, independently of the tree or token stream.
They do not measure diagnostic names or source positions. The tokenizer counts XML-policy tests and inputs
containing isolated UTF-16 surrogates as skips, with the reason recorded for each case.

## Reproducing the ratchet

`cargo test -p lhtml-conformance` runs the original fixtures and any supplied corpus against the four files
in `crates/lhtml-conformance/expected/`. A recorded pass that fails or skips fails the test. A case missing
from a supplied suite also fails the test. An absent upstream corpus is reported as **not run**. New passes
and previously unseen cases are printed. The report command saves the observed TSVs and the first differing
dump line, token comparison or diagnostic count in `target/lhtml-conformance/`. Review new case IDs against
the recorded corpus revision before promoting their results to the checked-in TSVs.

## Ranked parser gaps

Ranked by the number of local comparisons affected, with related work kept together. Each row scopes one
follow-up run. IDs refer to `original.dat` (trees) or `local.test` (tokens). File names in the last column
are under `crates/lhtml-parse/src/`. The counts describe these fixtures only.

| Rank | Cause and scope of follow-up | Failing comparisons it targets | Size | Files |
| ---: | --- | --- | :---: | --- |
| 1 | The named-reference table omits both `ContourIntegral;` and the two-code-point `NotEqualTilde;`. Recognize the full table, preserving longest matches and multi-code-point replacements. | Tree #10 and tokens #4@Data, #4@RCDATA, each with one spurious error (6 comparisons). | M | `entities.rs`, `tokenizer.rs` |
| 2 | Non-space table text falls through to body insertion. Buffer pending table characters, report the parse error and use the DOM's existing insert-before operation to foster-parent the text. | Tree #6 places “rim” inside the table and emits 0 of 1 errors. | M | `tree_builder.rs`, `tree_builder/fragment.rs` |
| 3 | A document template does not dispatch table children through the template insertion modes used in fragments. Reuse those modes for rows and cells in a document template. | Tree #8 loses the row and cell and produces 4 extra errors. | M | `tree_builder.rs`, `tree_builder/fragment.rs` |
| 4 | Misnested formatting end tags pop inline elements without reconstructing active formatting. Implement the adoption-agency branch for this nesting and reconstruct the open italic element for subsequent text. | Tree #5 loses the second italic element and reports 2 errors instead of 1. | L | `tree_builder.rs`, `tree_builder/open_elements.rs` |
| 5 | The foreign-content insertion path keeps the literal `xlink:href` name. Assign the namespace and local name when adjusting foreign attributes. | Tree #7 has the wrong attribute dump on an SVG `use` element. | S | `tree_builder.rs` |
| 6 | The initial CDATA-section state falls through to data. Consume literal characters up to `]]>`, then resume data. | Tokens #6@CDATA-section expands the reference and emits the delimiter. | S | `tokenizer.rs` |
| 7 | Script data uses the raw-text scanner. Track escaped and double-escaped script text to distinguish the inner and outer end tags. | Tokens #7@Script-data emits an extra end tag. | M | `tokenizer.rs` |
| 8 | The in-body EOF branch clears open elements before diagnosing an unclosed `main`. Check the stack at EOF. | Tree errors #9 reports 0 of 1 errors, with a matching tree. | S | `tree_builder.rs` |
| 9 | PLAINTEXT replaces a null character without reporting it. Count that error at the input character. | Tokenizer errors #5@PLAINTEXT reports 0 of 1 errors, with matching tokens. | S | `tokenizer.rs` |

## Layout and text

**Not covered by html5lib; WPT (T34).** The parser suites stop at tokens and the DOM. T34 covers the offline WPT
inventory and the first box-model reftests for dimensions, padding, borders and margins. T35 tracks WPT revisions
per renderer minor version. The layout and text items recorded in [GAPS.md](GAPS.md) include:

- Direction and bidi, language and script selection, vertical writing and ruby.
- Font-family lists, case matching and generics, stretch, synthetic italic and bold, variable weight, variation
  axes, optical sizing and font-size adjustment.
- Word spacing, line-breaking and overflow tailoring, hyphenation and the cascade's approximate `ex` and `ch` units.
