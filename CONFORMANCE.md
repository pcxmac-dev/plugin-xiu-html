# HTML parser conformance

Run `cargo run -p lhtml-conformance -- report` from the workspace to refresh the measurements below.
Point `LHTML_HTML5LIB_TESTS` at a local html5lib-tests checkout containing `tree-construction/` and
`tokenizer/`. For a source archive, set `LHTML_HTML5LIB_REVISION` to its recorded full commit ID.
The runner reads the corpus offline. The checked-in `local/` fixtures are original 0BSD examples.

<!-- BEGIN measured results -->

Upstream html5lib-tests commit: 9329e64694e7835d0dcff9811e22856ef6ad16f9.

| Suite file | Comparison | Pass | Fail | Skip | Pass / total |
| --- | --- | ---: | ---: | ---: | ---: |
| local/tree-construction/original.dat | trees | 4 | 5 | 1 | 40.0% |
| upstream/tree-construction/adoption01.dat | trees | 2 | 16 | 0 | 11.1% |
| upstream/tree-construction/adoption02.dat | trees | 0 | 3 | 0 | 0.0% |
| upstream/tree-construction/blocks.dat | trees | 48 | 0 | 0 | 100.0% |
| upstream/tree-construction/comments01.dat | trees | 16 | 0 | 0 | 100.0% |
| upstream/tree-construction/doctype01.dat | trees | 37 | 0 | 0 | 100.0% |
| upstream/tree-construction/domjs-unsafe.dat | trees | 40 | 9 | 0 | 81.6% |
| upstream/tree-construction/entities01.dat | trees | 74 | 1 | 0 | 98.7% |
| upstream/tree-construction/entities02.dat | trees | 24 | 2 | 0 | 92.3% |
| upstream/tree-construction/foreign-fragment.dat | trees | 64 | 2 | 0 | 97.0% |
| upstream/tree-construction/html5test-com.dat | trees | 18 | 6 | 0 | 75.0% |
| upstream/tree-construction/inbody01.dat | trees | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/isindex.dat | trees | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/main-element.dat | trees | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/math.dat | trees | 8 | 0 | 0 | 100.0% |
| upstream/tree-construction/menuitem-element.dat | trees | 19 | 1 | 0 | 95.0% |
| upstream/tree-construction/namespace-sensitivity.dat | trees | 0 | 1 | 0 | 0.0% |
| upstream/tree-construction/noscript01.dat | trees | 18 | 0 | 0 | 100.0% |
| upstream/tree-construction/pending-spec-changes-plain-text-unsafe.dat | trees | 0 | 1 | 0 | 0.0% |
| upstream/tree-construction/pending-spec-changes.dat | trees | 2 | 1 | 0 | 66.7% |
| upstream/tree-construction/plain-text-unsafe.dat | trees | 25 | 8 | 0 | 75.8% |
| upstream/tree-construction/quirks01.dat | trees | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/ruby.dat | trees | 21 | 0 | 0 | 100.0% |
| upstream/tree-construction/scriptdata01.dat | trees | 17 | 9 | 0 | 65.4% |
| upstream/tree-construction/scripted/adoption01.dat | trees | 0 | 0 | 1 | 0.0% |
| upstream/tree-construction/scripted/ark.dat | trees | 0 | 0 | 1 | 0.0% |
| upstream/tree-construction/scripted/webkit01.dat | trees | 0 | 0 | 2 | 0.0% |
| upstream/tree-construction/search-element.dat | trees | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/svg.dat | trees | 8 | 0 | 0 | 100.0% |
| upstream/tree-construction/tables01.dat | trees | 12 | 7 | 0 | 63.2% |
| upstream/tree-construction/template.dat | trees | 41 | 71 | 0 | 36.6% |
| upstream/tree-construction/tests1.dat | trees | 83 | 29 | 0 | 74.1% |
| upstream/tree-construction/tests10.dat | trees | 40 | 14 | 0 | 74.1% |
| upstream/tree-construction/tests11.dat | trees | 10 | 3 | 0 | 76.9% |
| upstream/tree-construction/tests12.dat | trees | 2 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests14.dat | trees | 7 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests15.dat | trees | 5 | 9 | 0 | 35.7% |
| upstream/tree-construction/tests16.dat | trees | 154 | 37 | 6 | 78.2% |
| upstream/tree-construction/tests17.dat | trees | 11 | 2 | 0 | 84.6% |
| upstream/tree-construction/tests18.dat | trees | 22 | 14 | 0 | 61.1% |
| upstream/tree-construction/tests19.dat | trees | 81 | 22 | 0 | 78.6% |
| upstream/tree-construction/tests2.dat | trees | 54 | 9 | 0 | 85.7% |
| upstream/tree-construction/tests20.dat | trees | 59 | 5 | 0 | 92.2% |
| upstream/tree-construction/tests21.dat | trees | 23 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests22.dat | trees | 0 | 5 | 0 | 0.0% |
| upstream/tree-construction/tests23.dat | trees | 0 | 5 | 0 | 0.0% |
| upstream/tree-construction/tests24.dat | trees | 0 | 8 | 0 | 0.0% |
| upstream/tree-construction/tests25.dat | trees | 26 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests26.dat | trees | 2 | 18 | 0 | 10.0% |
| upstream/tree-construction/tests3.dat | trees | 22 | 2 | 0 | 91.7% |
| upstream/tree-construction/tests4.dat | trees | 9 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests5.dat | trees | 16 | 0 | 1 | 94.1% |
| upstream/tree-construction/tests6.dat | trees | 38 | 14 | 0 | 73.1% |
| upstream/tree-construction/tests7.dat | trees | 23 | 11 | 0 | 67.6% |
| upstream/tree-construction/tests8.dat | trees | 4 | 6 | 0 | 40.0% |
| upstream/tree-construction/tests9.dat | trees | 14 | 13 | 0 | 51.9% |
| upstream/tree-construction/tests_innerHTML_1.dat | trees | 75 | 6 | 0 | 92.6% |
| upstream/tree-construction/tricky01.dat | trees | 0 | 9 | 0 | 0.0% |
| upstream/tree-construction/void-in-phrasing.dat | trees | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/webkit01.dat | trees | 43 | 9 | 0 | 82.7% |
| upstream/tree-construction/webkit02.dat | trees | 19 | 29 | 1 | 38.8% |
| local/tree-construction/original.dat | tree-errors | 4 | 5 | 1 | 40.0% |
| upstream/tree-construction/adoption01.dat | tree-errors | 5 | 13 | 0 | 27.8% |
| upstream/tree-construction/adoption02.dat | tree-errors | 0 | 3 | 0 | 0.0% |
| upstream/tree-construction/blocks.dat | tree-errors | 24 | 24 | 0 | 50.0% |
| upstream/tree-construction/comments01.dat | tree-errors | 16 | 0 | 0 | 100.0% |
| upstream/tree-construction/doctype01.dat | tree-errors | 3 | 34 | 0 | 8.1% |
| upstream/tree-construction/domjs-unsafe.dat | tree-errors | 35 | 14 | 0 | 71.4% |
| upstream/tree-construction/entities01.dat | tree-errors | 39 | 36 | 0 | 52.0% |
| upstream/tree-construction/entities02.dat | tree-errors | 24 | 2 | 0 | 92.3% |
| upstream/tree-construction/foreign-fragment.dat | tree-errors | 51 | 15 | 0 | 77.3% |
| upstream/tree-construction/html5test-com.dat | tree-errors | 15 | 9 | 0 | 62.5% |
| upstream/tree-construction/inbody01.dat | tree-errors | 1 | 3 | 0 | 25.0% |
| upstream/tree-construction/isindex.dat | tree-errors | 1 | 3 | 0 | 25.0% |
| upstream/tree-construction/main-element.dat | tree-errors | 1 | 2 | 0 | 33.3% |
| upstream/tree-construction/math.dat | tree-errors | 0 | 8 | 0 | 0.0% |
| upstream/tree-construction/menuitem-element.dat | tree-errors | 6 | 14 | 0 | 30.0% |
| upstream/tree-construction/namespace-sensitivity.dat | tree-errors | 0 | 1 | 0 | 0.0% |
| upstream/tree-construction/noscript01.dat | tree-errors | 18 | 0 | 0 | 100.0% |
| upstream/tree-construction/pending-spec-changes-plain-text-unsafe.dat | tree-errors | 0 | 1 | 0 | 0.0% |
| upstream/tree-construction/pending-spec-changes.dat | tree-errors | 0 | 3 | 0 | 0.0% |
| upstream/tree-construction/plain-text-unsafe.dat | tree-errors | 7 | 26 | 0 | 21.2% |
| upstream/tree-construction/quirks01.dat | tree-errors | 0 | 4 | 0 | 0.0% |
| upstream/tree-construction/ruby.dat | tree-errors | 21 | 0 | 0 | 100.0% |
| upstream/tree-construction/scriptdata01.dat | tree-errors | 17 | 9 | 0 | 65.4% |
| upstream/tree-construction/scripted/adoption01.dat | tree-errors | 0 | 0 | 1 | 0.0% |
| upstream/tree-construction/scripted/ark.dat | tree-errors | 0 | 0 | 1 | 0.0% |
| upstream/tree-construction/scripted/webkit01.dat | tree-errors | 0 | 0 | 2 | 0.0% |
| upstream/tree-construction/search-element.dat | tree-errors | 1 | 2 | 0 | 33.3% |
| upstream/tree-construction/svg.dat | tree-errors | 0 | 8 | 0 | 0.0% |
| upstream/tree-construction/tables01.dat | tree-errors | 1 | 18 | 0 | 5.3% |
| upstream/tree-construction/template.dat | tree-errors | 31 | 81 | 0 | 27.7% |
| upstream/tree-construction/tests1.dat | tree-errors | 52 | 60 | 0 | 46.4% |
| upstream/tree-construction/tests10.dat | tree-errors | 15 | 39 | 0 | 27.8% |
| upstream/tree-construction/tests11.dat | tree-errors | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests12.dat | tree-errors | 2 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests14.dat | tree-errors | 7 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests15.dat | tree-errors | 4 | 10 | 0 | 28.6% |
| upstream/tree-construction/tests16.dat | tree-errors | 112 | 79 | 6 | 56.9% |
| upstream/tree-construction/tests17.dat | tree-errors | 1 | 12 | 0 | 7.7% |
| upstream/tree-construction/tests18.dat | tree-errors | 2 | 34 | 0 | 5.6% |
| upstream/tree-construction/tests19.dat | tree-errors | 45 | 58 | 0 | 43.7% |
| upstream/tree-construction/tests2.dat | tree-errors | 45 | 18 | 0 | 71.4% |
| upstream/tree-construction/tests20.dat | tree-errors | 6 | 58 | 0 | 9.4% |
| upstream/tree-construction/tests21.dat | tree-errors | 0 | 23 | 0 | 0.0% |
| upstream/tree-construction/tests22.dat | tree-errors | 0 | 5 | 0 | 0.0% |
| upstream/tree-construction/tests23.dat | tree-errors | 0 | 5 | 0 | 0.0% |
| upstream/tree-construction/tests24.dat | tree-errors | 0 | 8 | 0 | 0.0% |
| upstream/tree-construction/tests25.dat | tree-errors | 24 | 2 | 0 | 92.3% |
| upstream/tree-construction/tests26.dat | tree-errors | 0 | 20 | 0 | 0.0% |
| upstream/tree-construction/tests3.dat | tree-errors | 20 | 4 | 0 | 83.3% |
| upstream/tree-construction/tests4.dat | tree-errors | 9 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests5.dat | tree-errors | 16 | 0 | 1 | 94.1% |
| upstream/tree-construction/tests6.dat | tree-errors | 11 | 41 | 0 | 21.2% |
| upstream/tree-construction/tests7.dat | tree-errors | 18 | 16 | 0 | 52.9% |
| upstream/tree-construction/tests8.dat | tree-errors | 0 | 10 | 0 | 0.0% |
| upstream/tree-construction/tests9.dat | tree-errors | 14 | 13 | 0 | 51.9% |
| upstream/tree-construction/tests_innerHTML_1.dat | tree-errors | 17 | 64 | 0 | 21.0% |
| upstream/tree-construction/tricky01.dat | tree-errors | 2 | 7 | 0 | 22.2% |
| upstream/tree-construction/void-in-phrasing.dat | tree-errors | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/webkit01.dat | tree-errors | 33 | 19 | 0 | 63.5% |
| upstream/tree-construction/webkit02.dat | tree-errors | 7 | 41 | 1 | 14.3% |
| local/tokenizer/local.test | tokens | 6 | 4 | 0 | 60.0% |
| upstream/tokenizer/contentModelFlags.test | tokens | 24 | 0 | 0 | 100.0% |
| upstream/tokenizer/domjs.test | tokens | 51 | 8 | 0 | 86.4% |
| upstream/tokenizer/entities.test | tokens | 80 | 0 | 0 | 100.0% |
| upstream/tokenizer/escapeFlag.test | tokens | 9 | 0 | 0 | 100.0% |
| upstream/tokenizer/namedEntities.test | tokens | 2240 | 1970 | 0 | 53.2% |
| upstream/tokenizer/numericEntities.test | tokens | 336 | 0 | 0 | 100.0% |
| upstream/tokenizer/pendingSpecChanges.test | tokens | 1 | 0 | 0 | 100.0% |
| upstream/tokenizer/test1.test | tokens | 67 | 2 | 0 | 97.1% |
| upstream/tokenizer/test2.test | tokens | 45 | 0 | 0 | 100.0% |
| upstream/tokenizer/test3.test | tokens | 1712 | 74 | 0 | 95.9% |
| upstream/tokenizer/test4.test | tokens | 85 | 0 | 0 | 100.0% |
| upstream/tokenizer/unicodeChars.test | tokens | 323 | 0 | 0 | 100.0% |
| upstream/tokenizer/unicodeCharsProblematic.test | tokens | 1 | 0 | 4 | 20.0% |
| upstream/tokenizer/xmlViolation.test | tokens | 0 | 0 | 4 | 0.0% |
| local/tokenizer/local.test | tokenizer-errors | 7 | 3 | 0 | 70.0% |
| upstream/tokenizer/contentModelFlags.test | tokenizer-errors | 22 | 2 | 0 | 91.7% |
| upstream/tokenizer/domjs.test | tokenizer-errors | 45 | 14 | 0 | 76.3% |
| upstream/tokenizer/entities.test | tokenizer-errors | 16 | 64 | 0 | 20.0% |
| upstream/tokenizer/escapeFlag.test | tokenizer-errors | 9 | 0 | 0 | 100.0% |
| upstream/tokenizer/namedEntities.test | tokenizer-errors | 2240 | 1970 | 0 | 53.2% |
| upstream/tokenizer/numericEntities.test | tokenizer-errors | 242 | 94 | 0 | 72.0% |
| upstream/tokenizer/pendingSpecChanges.test | tokenizer-errors | 1 | 0 | 0 | 100.0% |
| upstream/tokenizer/test1.test | tokenizer-errors | 65 | 4 | 0 | 94.2% |
| upstream/tokenizer/test2.test | tokenizer-errors | 42 | 3 | 0 | 93.3% |
| upstream/tokenizer/test3.test | tokenizer-errors | 1331 | 455 | 0 | 74.5% |
| upstream/tokenizer/test4.test | tokenizer-errors | 73 | 12 | 0 | 85.9% |
| upstream/tokenizer/unicodeChars.test | tokenizer-errors | 229 | 94 | 0 | 70.9% |
| upstream/tokenizer/unicodeCharsProblematic.test | tokenizer-errors | 1 | 0 | 4 | 20.0% |
| upstream/tokenizer/xmlViolation.test | tokenizer-errors | 0 | 0 | 4 | 0.0% |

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
