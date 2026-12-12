# HTML parser conformance

Run `cargo run --offline -p lhtml-conformance -- report` from the workspace to refresh the measurements below.
Point `LHTML_HTML5LIB_TESTS` at a local html5lib-tests checkout containing `tree-construction/` and
`tokenizer/`. For a source archive, set `LHTML_HTML5LIB_REVISION` to its recorded full commit ID.
The runner reads the corpus offline. The checked-in `local/` fixtures are original 0BSD examples.

## Upstream totals at 9329e64

Each cell gives passes / failures / skips, excluding local fixtures. The middle column uses
the corrected tree counting rule with the 0.4.1 parser.

| Comparison | 0.4.1 | Corrected tree harness | 0.4.2 and 0.4.3 |
| --- | ---: | ---: | ---: |
| Tree dumps | 1784 / 0 / 12 | 1784 / 0 / 12 | 1784 / 0 / 12 |
| Token streams | 7028 / 0 / 8 | 7028 / 0 / 8 | 7028 / 0 / 8 |
| Tree diagnostics | 1490 / 294 / 12 | 1772 / 12 / 12 | 1778 / 6 / 12 |
| Tokenizer diagnostics | 6883 / 145 / 8 | 6883 / 145 / 8 | 7028 / 0 / 8 |

<!-- BEGIN measured results -->

Upstream html5lib-tests commit: 9329e64694e7835d0dcff9811e22856ef6ad16f9.

| Suite file | Comparison | Pass | Fail | Skip | Pass / total |
| --- | --- | ---: | ---: | ---: | ---: |
| local/tree-construction/original.dat | trees | 9 | 0 | 1 | 90.0% |
| upstream/tree-construction/adoption01.dat | trees | 18 | 0 | 0 | 100.0% |
| upstream/tree-construction/adoption02.dat | trees | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/blocks.dat | trees | 48 | 0 | 0 | 100.0% |
| upstream/tree-construction/comments01.dat | trees | 16 | 0 | 0 | 100.0% |
| upstream/tree-construction/doctype01.dat | trees | 37 | 0 | 0 | 100.0% |
| upstream/tree-construction/domjs-unsafe.dat | trees | 49 | 0 | 0 | 100.0% |
| upstream/tree-construction/entities01.dat | trees | 75 | 0 | 0 | 100.0% |
| upstream/tree-construction/entities02.dat | trees | 26 | 0 | 0 | 100.0% |
| upstream/tree-construction/foreign-fragment.dat | trees | 66 | 0 | 0 | 100.0% |
| upstream/tree-construction/html5test-com.dat | trees | 24 | 0 | 0 | 100.0% |
| upstream/tree-construction/inbody01.dat | trees | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/isindex.dat | trees | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/main-element.dat | trees | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/math.dat | trees | 8 | 0 | 0 | 100.0% |
| upstream/tree-construction/menuitem-element.dat | trees | 20 | 0 | 0 | 100.0% |
| upstream/tree-construction/namespace-sensitivity.dat | trees | 1 | 0 | 0 | 100.0% |
| upstream/tree-construction/noscript01.dat | trees | 18 | 0 | 0 | 100.0% |
| upstream/tree-construction/pending-spec-changes-plain-text-unsafe.dat | trees | 1 | 0 | 0 | 100.0% |
| upstream/tree-construction/pending-spec-changes.dat | trees | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/plain-text-unsafe.dat | trees | 33 | 0 | 0 | 100.0% |
| upstream/tree-construction/quirks01.dat | trees | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/ruby.dat | trees | 21 | 0 | 0 | 100.0% |
| upstream/tree-construction/scriptdata01.dat | trees | 26 | 0 | 0 | 100.0% |
| upstream/tree-construction/scripted/adoption01.dat | trees | 0 | 0 | 1 | 0.0% |
| upstream/tree-construction/scripted/ark.dat | trees | 0 | 0 | 1 | 0.0% |
| upstream/tree-construction/scripted/webkit01.dat | trees | 0 | 0 | 2 | 0.0% |
| upstream/tree-construction/search-element.dat | trees | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/svg.dat | trees | 8 | 0 | 0 | 100.0% |
| upstream/tree-construction/tables01.dat | trees | 19 | 0 | 0 | 100.0% |
| upstream/tree-construction/template.dat | trees | 112 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests1.dat | trees | 112 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests10.dat | trees | 54 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests11.dat | trees | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests12.dat | trees | 2 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests14.dat | trees | 7 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests15.dat | trees | 14 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests16.dat | trees | 191 | 0 | 6 | 97.0% |
| upstream/tree-construction/tests17.dat | trees | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests18.dat | trees | 36 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests19.dat | trees | 103 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests2.dat | trees | 63 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests20.dat | trees | 64 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests21.dat | trees | 23 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests22.dat | trees | 5 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests23.dat | trees | 5 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests24.dat | trees | 8 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests25.dat | trees | 26 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests26.dat | trees | 20 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests3.dat | trees | 24 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests4.dat | trees | 9 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests5.dat | trees | 16 | 0 | 1 | 94.1% |
| upstream/tree-construction/tests6.dat | trees | 52 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests7.dat | trees | 34 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests8.dat | trees | 10 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests9.dat | trees | 27 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests_innerHTML_1.dat | trees | 81 | 0 | 0 | 100.0% |
| upstream/tree-construction/tricky01.dat | trees | 9 | 0 | 0 | 100.0% |
| upstream/tree-construction/void-in-phrasing.dat | trees | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/webkit01.dat | trees | 52 | 0 | 0 | 100.0% |
| upstream/tree-construction/webkit02.dat | trees | 48 | 0 | 1 | 98.0% |
| local/tree-construction/original.dat | tree-errors | 9 | 0 | 1 | 90.0% |
| upstream/tree-construction/adoption01.dat | tree-errors | 18 | 0 | 0 | 100.0% |
| upstream/tree-construction/adoption02.dat | tree-errors | 2 | 1 | 0 | 66.7% |
| upstream/tree-construction/blocks.dat | tree-errors | 48 | 0 | 0 | 100.0% |
| upstream/tree-construction/comments01.dat | tree-errors | 16 | 0 | 0 | 100.0% |
| upstream/tree-construction/doctype01.dat | tree-errors | 37 | 0 | 0 | 100.0% |
| upstream/tree-construction/domjs-unsafe.dat | tree-errors | 49 | 0 | 0 | 100.0% |
| upstream/tree-construction/entities01.dat | tree-errors | 75 | 0 | 0 | 100.0% |
| upstream/tree-construction/entities02.dat | tree-errors | 26 | 0 | 0 | 100.0% |
| upstream/tree-construction/foreign-fragment.dat | tree-errors | 66 | 0 | 0 | 100.0% |
| upstream/tree-construction/html5test-com.dat | tree-errors | 24 | 0 | 0 | 100.0% |
| upstream/tree-construction/inbody01.dat | tree-errors | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/isindex.dat | tree-errors | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/main-element.dat | tree-errors | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/math.dat | tree-errors | 8 | 0 | 0 | 100.0% |
| upstream/tree-construction/menuitem-element.dat | tree-errors | 20 | 0 | 0 | 100.0% |
| upstream/tree-construction/namespace-sensitivity.dat | tree-errors | 1 | 0 | 0 | 100.0% |
| upstream/tree-construction/noscript01.dat | tree-errors | 18 | 0 | 0 | 100.0% |
| upstream/tree-construction/pending-spec-changes-plain-text-unsafe.dat | tree-errors | 1 | 0 | 0 | 100.0% |
| upstream/tree-construction/pending-spec-changes.dat | tree-errors | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/plain-text-unsafe.dat | tree-errors | 33 | 0 | 0 | 100.0% |
| upstream/tree-construction/quirks01.dat | tree-errors | 4 | 0 | 0 | 100.0% |
| upstream/tree-construction/ruby.dat | tree-errors | 21 | 0 | 0 | 100.0% |
| upstream/tree-construction/scriptdata01.dat | tree-errors | 26 | 0 | 0 | 100.0% |
| upstream/tree-construction/scripted/adoption01.dat | tree-errors | 0 | 0 | 1 | 0.0% |
| upstream/tree-construction/scripted/ark.dat | tree-errors | 0 | 0 | 1 | 0.0% |
| upstream/tree-construction/scripted/webkit01.dat | tree-errors | 0 | 0 | 2 | 0.0% |
| upstream/tree-construction/search-element.dat | tree-errors | 3 | 0 | 0 | 100.0% |
| upstream/tree-construction/svg.dat | tree-errors | 8 | 0 | 0 | 100.0% |
| upstream/tree-construction/tables01.dat | tree-errors | 19 | 0 | 0 | 100.0% |
| upstream/tree-construction/template.dat | tree-errors | 112 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests1.dat | tree-errors | 112 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests10.dat | tree-errors | 54 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests11.dat | tree-errors | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests12.dat | tree-errors | 2 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests14.dat | tree-errors | 7 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests15.dat | tree-errors | 14 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests16.dat | tree-errors | 191 | 0 | 6 | 97.0% |
| upstream/tree-construction/tests17.dat | tree-errors | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests18.dat | tree-errors | 36 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests19.dat | tree-errors | 103 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests2.dat | tree-errors | 63 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests20.dat | tree-errors | 64 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests21.dat | tree-errors | 23 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests22.dat | tree-errors | 5 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests23.dat | tree-errors | 5 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests24.dat | tree-errors | 8 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests25.dat | tree-errors | 26 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests26.dat | tree-errors | 20 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests3.dat | tree-errors | 24 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests4.dat | tree-errors | 9 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests5.dat | tree-errors | 16 | 0 | 1 | 94.1% |
| upstream/tree-construction/tests6.dat | tree-errors | 52 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests7.dat | tree-errors | 34 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests8.dat | tree-errors | 10 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests9.dat | tree-errors | 27 | 0 | 0 | 100.0% |
| upstream/tree-construction/tests_innerHTML_1.dat | tree-errors | 81 | 0 | 0 | 100.0% |
| upstream/tree-construction/tricky01.dat | tree-errors | 9 | 0 | 0 | 100.0% |
| upstream/tree-construction/void-in-phrasing.dat | tree-errors | 13 | 0 | 0 | 100.0% |
| upstream/tree-construction/webkit01.dat | tree-errors | 52 | 0 | 0 | 100.0% |
| upstream/tree-construction/webkit02.dat | tree-errors | 43 | 5 | 1 | 87.8% |
| local/tokenizer/local.test | tokens | 10 | 0 | 0 | 100.0% |
| upstream/tokenizer/contentModelFlags.test | tokens | 24 | 0 | 0 | 100.0% |
| upstream/tokenizer/domjs.test | tokens | 59 | 0 | 0 | 100.0% |
| upstream/tokenizer/entities.test | tokens | 80 | 0 | 0 | 100.0% |
| upstream/tokenizer/escapeFlag.test | tokens | 9 | 0 | 0 | 100.0% |
| upstream/tokenizer/namedEntities.test | tokens | 4210 | 0 | 0 | 100.0% |
| upstream/tokenizer/numericEntities.test | tokens | 336 | 0 | 0 | 100.0% |
| upstream/tokenizer/pendingSpecChanges.test | tokens | 1 | 0 | 0 | 100.0% |
| upstream/tokenizer/test1.test | tokens | 69 | 0 | 0 | 100.0% |
| upstream/tokenizer/test2.test | tokens | 45 | 0 | 0 | 100.0% |
| upstream/tokenizer/test3.test | tokens | 1786 | 0 | 0 | 100.0% |
| upstream/tokenizer/test4.test | tokens | 85 | 0 | 0 | 100.0% |
| upstream/tokenizer/unicodeChars.test | tokens | 323 | 0 | 0 | 100.0% |
| upstream/tokenizer/unicodeCharsProblematic.test | tokens | 1 | 0 | 4 | 20.0% |
| upstream/tokenizer/xmlViolation.test | tokens | 0 | 0 | 4 | 0.0% |
| local/tokenizer/local.test | tokenizer-errors | 10 | 0 | 0 | 100.0% |
| upstream/tokenizer/contentModelFlags.test | tokenizer-errors | 24 | 0 | 0 | 100.0% |
| upstream/tokenizer/domjs.test | tokenizer-errors | 59 | 0 | 0 | 100.0% |
| upstream/tokenizer/entities.test | tokenizer-errors | 80 | 0 | 0 | 100.0% |
| upstream/tokenizer/escapeFlag.test | tokenizer-errors | 9 | 0 | 0 | 100.0% |
| upstream/tokenizer/namedEntities.test | tokenizer-errors | 4210 | 0 | 0 | 100.0% |
| upstream/tokenizer/numericEntities.test | tokenizer-errors | 336 | 0 | 0 | 100.0% |
| upstream/tokenizer/pendingSpecChanges.test | tokenizer-errors | 1 | 0 | 0 | 100.0% |
| upstream/tokenizer/test1.test | tokenizer-errors | 69 | 0 | 0 | 100.0% |
| upstream/tokenizer/test2.test | tokenizer-errors | 45 | 0 | 0 | 100.0% |
| upstream/tokenizer/test3.test | tokenizer-errors | 1786 | 0 | 0 | 100.0% |
| upstream/tokenizer/test4.test | tokenizer-errors | 85 | 0 | 0 | 100.0% |
| upstream/tokenizer/unicodeChars.test | tokenizer-errors | 323 | 0 | 0 | 100.0% |
| upstream/tokenizer/unicodeCharsProblematic.test | tokenizer-errors | 1 | 0 | 4 | 20.0% |
| upstream/tokenizer/xmlViolation.test | tokenizer-errors | 0 | 0 | 4 | 0.0% |

<!-- END measured results -->

Each row measures one file and one comparison. The denominator includes skips. Explicit `#script-on`
cases and cases under `tree-construction/scripted/` without `#script-off` require a script engine and
are skipped (D13). The script tokenizer state runs independently. XML-policy cases and inputs with
isolated UTF-16 surrogates account for the eight tokenizer skips.

Tree dumps sort qualified attribute name strings by UTF-16 code units. Tree diagnostics include errors
beyond the parser's retention limit. Tokenizer cases initialize the last start tag without consuming
input. Legacy unlocated `ParseError` markers can only earn a skip for diagnostics when their count
and any structured expectations match. This corpus uses structured expectations.

## How the tree fixtures count errors

The tree README requires “one line per parse error that a conformant checker would return” in
`#errors`. It also describes `#new-errors` as “adding more errors to the expected number of
errors.” That wording, added in `4fffa16`, conflicts with subsequent fixture maintenance.
[Pinned tree format](https://github.com/html5lib/html5lib-tests/blob/9329e64/tree-construction/README.md)

Commit `3438ae3` explains the counting rule. “Currently, the number of errors in the
`#errors` section of the test is the correct number of errors.” It added an EOF diagnostic to
the legacy list while keeping the same occurrence in the new list. Commit `8d9655a` did the same
for repeated NULs. Commit `71bd617` introduced the new entries to identify standard error codes.
[EOF correction](https://github.com/html5lib/html5lib-tests/commit/3438ae3),
[NUL correction](https://github.com/html5lib/html5lib-tests/commit/8d9655a),
[named errors](https://github.com/html5lib/html5lib-tests/commit/71bd617).

The harness requires the exact total from the nonblank `#errors` lines. Each nonblank
`#new-errors` line replaces the description of one occurrence within that total and must match
one emitted code. The remaining legacy entries still count, regardless of their wording.
For example, `comments01.dat` case 3 requires two errors, one of them `eof-in-comment`.
The pending table-text fixture with three NULs requires three separate
`unexpected-null-character` emissions among its 18 errors. The tree comparison checks counts
and annotated codes. The tokenizer suite also checks locations and emission order.

## Reproducing the ratchet

`cargo test --offline -p lhtml-conformance` checks the local fixtures and supplied upstream suites
against all four TSVs in `crates/lhtml-conformance/expected/`. Each row stores a status, a file and
SHA-256 case ID, and a source label. The tree hash covers data, fragment namespace and name, and
effective scripting. The token hash covers input, initial state, last start tag and `doubleEscaped`.
Repeated inputs in one file retain separate rows (`~2`, `~3`, …). Conflicting verdicts for identical
inputs fail collection. Ordinals such as `4@RCDATA` help find the fixture and may change when it moves.

A recorded pass that fails or skips fails the test. The test also rejects a failure becoming a skip,
a skip becoming a failure, or a recorded case disappearing from an available suite. New passes and
newly discovered cases are reported. With the corpus unset, both upstream suites are **not run**.
The report writes observed TSVs and case differences to `target/lhtml-conformance/`.

## Six remaining tree diagnostic differences

`webkit02.dat` cases 45–49 each expect zero errors. Each input starts a document with an element
before a doctype, which requires a parse error in the initial insertion mode. The parser emits
3, 4, 3, 3 and 3 errors respectively. [Fixtures](https://github.com/html5lib/html5lib-tests/blob/9329e64/tree-construction/webkit02.dat),
[initial insertion mode](https://html.spec.whatwg.org/multipage/parsing.html#the-initial-insertion-mode).

`adoption02.dat` case 3 expects five errors for `<nobr><table><marquee></table><nobr>`.
The parser emits four for the missing doctype, the fostered `marquee`, the nested `nobr` and
the open `nobr` at EOF. The additional expectation is a premature `</table>`. The table
is in table scope beneath the marquee, so the in-table end-tag rule pops through it and resets
the insertion mode. All six cases remain recorded failures.
[Fixture](https://github.com/html5lib/html5lib-tests/commit/9329e64),
[table scope](https://html.spec.whatwg.org/multipage/parsing.html#has-an-element-in-table-scope),
[in table](https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-intable).

## Tokenizer diagnostic positions and order

The tokenizer tracks one-based line and character positions after newline normalization.
A state error on the current input character uses that character's position. For example,
`<?` reports the question mark at column 2. At EOF the cursor is one character past the input.
The fixture comparison converts columns to UTF-16 code units. Corpus commit `457a78a` places EOF
after a single supplementary character at column 3. [HTML tokenizer](https://html.spec.whatwg.org/multipage/parsing.html#tokenization),
[tokenizer fixture format](https://github.com/html5lib/html5lib-tests/blob/9329e64/tokenizer/README.md),
[EOF position correction](https://github.com/html5lib/html5lib-tests/commit/457a78a).

When a state diagnoses and reconsumes a control character, preprocessing reports the input-stream
error first and only once. In `test3.test` case `73@Data`, both errors occur at column 2.
Correcting state positions recovered 86 passes, converting fixture columns recovered 19,
and fixing emission order recovered 40. [Input preprocessing](https://html.spec.whatwg.org/multipage/parsing.html#preprocessing-the-input-stream).

## Tree differences addressed in 0.4.0

At base `d8284ef`, the runner found 417 failing upstream tree dumps. Each tree is counted once. Its first differing dump line is observed directly. The cause is inferred from the input, fragment context, expected node and parser rules. A case can need further fixes after that difference is resolved. Examples are case IDs under `upstream/tree-construction/`. A single example denotes a group of one. File names are relative to `crates/lhtml-parse/src/`.

| Rank | Cause and scope of follow-up | Failing comparisons it targets | Size | Files |
| ---: | --- | --- | :---: | --- |
| 1 | In table, insert non-space pending characters and unexpected elements at the foster location. Rows, sections and closed colgroups can delegate here. | 94 trees (`tables01.dat#19`, `tests9.dat#7`). | L | `tree_builder.rs`, `tree_builder/fragment.rs` |
| 2 | In body, reconstruct formatting after implied pops, keep markers and run adoption on misnested formatting tags and repeated anchors or `nobr`. | 89 trees (`adoption01.dat#1`, `adoption02.dat#1`). | L | `tree_builder.rs`, `tree_builder/open_elements.rs` |
| 3 | In template, select the mode for the first table child, restore the outer mode after a nested template and reprocess EOF outside the template. | 61 trees (`template.dat#27`, `tests18.dat#16`). | M | `tree_builder.rs`, `tree_builder/fragment.rs` |
| 4 | In script data, enter and leave escaped and double-escaped states before recognizing the closing tag. | 53 trees (`domjs-unsafe.dat#14`, `scriptdata01.dat#16`). | M | `tokenizer.rs` |
| 5 | Track frameset eligibility in body, then enforce the in frameset, after frameset and after after frameset rules for elements, whitespace and comments. | 47 trees (`pending-spec-changes.dat#1`, `plain-text-unsafe.dat#2`). | M | `tree_builder.rs` |
| 6 | In body, apply select scope, nested-select and input rules and close options and optgroups for a new option, optgroup or horizontal rule. | 19 trees (`tests1.dat#30`, `tests2.dat#38`). | M | `tree_builder.rs` |
| 7 | On SVG and MathML insertion, adjust attribute casing and the names and namespaces of XLink, XML and XMLNS attributes. | 15 trees (`tests9.dat#24`, `tests10.dat#23`). | M | `tree_builder.rs` |
| 8 | In the named character reference state, take the longest matching name and emit its full replacement in data and attribute values. | 15 trees (`entities01.dat#6`, `entities02.dat#17`). | M | `entities.rs`, `tokenizer.rs` |
| 9 | In foreign content, pop back to HTML or an integration point before reprocessing a `p` or `br` end tag. | 6 trees (`foreign-fragment.dat#60`, `tests26.dat#17`). | S | `tree_builder.rs` |
| 10 | Treat MathML `annotation-xml` with an HTML encoding as an HTML integration point when processing children. | 4 trees (`tests20.dat#55`, `tests20.dat#56`). | S | `tree_builder.rs` |
| 11 | Copy the selected option's children into the select button's `selectedcontent` and update the copy when the selection changes. | 4 trees (`webkit02.dat#45`, `webkit02.dat#46`). | M | `tree_builder.rs` |
| 12 | In body, ignore an `html` or `body` start tag while a template is open, including tokens delegated from column group. | 4 trees (`template.dat#64`, `template.dat#65`). | S | `tree_builder.rs` |
| 13 | In body, honor the open template when closing a form and remove the pointed-to form from the stack when closing it outside a template. | 2 trees (`template.dat#109`, `tests6.dat#2`). | S | `tree_builder.rs`, `tree_builder/open_elements.rs` |
| 14 | In table, close the table in scope, reset the insertion mode and reprocess the nested table start tag. | 2 trees (`tests6.dat#42`, `tests8.dat#8`). | S | `tree_builder.rs`, `tree_builder/fragment.rs` |
| 15 | In after body, ignore the html end tag in an HTML fragment so a following comment remains a fragment child. | 1 tree (`tests_innerHTML_1.dat#79`). | S | `tree_builder.rs` |
| 16 | In the comment end state, omit the two pending hyphens when emitting the comment at EOF. | 1 tree (`tests2.dat#60`). | S | `tokenizer.rs` |

## Layout and text

Inline boxes, inline-blocks and images support `vertical-align` baseline, top, bottom, text-top, text-bottom,
lengths and percentages of the element's line height. Middle uses half an em for x-height. Sub and super
use baseline. Single-keyword `overflow` selects the inline-block baseline. Non-visible overflow clips block
content at rectangular padding edges. Scrolling, rounded clips and full propagation to the viewport remain open.

Relative positioning supports LTR offsets, including percentages against definite containing block sizes.
A vertical percentage against auto height acts as auto. Sticky computes as sticky and uses relative offsets
in layout because the renderer has no scroll container.

Absolute boxes use the nearest positioned padding box, falling back to the viewport. Fixed boxes use the
viewport. The static position is the current block cursor including the pending collapsed margin, or the
current inline advance and line top. Split positioned inlines use the piece holding the descendant.
Integer z-index on positioned boxes creates a stacking context.

Explicit, unspanned table grids share columns and distribute row height. Cells support middle and bottom
alignment and the grid resolves competing collapsed borders. Spans, spacing, cell baseline alignment,
captions and anonymous table construction remain incomplete. Irregular trees can fall back to block flow.

Horizontal direction selects the start edge for block and inline margins and text alignment. Static
inlines split around in-flow blocks. Full bidi reordering and vertical writing remain open. Generated
content covers single strings on static inline and inline-block `::before` and `::after` boxes.
Mixed-unit `calc()` supports a single length and percentage joined by addition or subtraction.

Left and right floats shrink to fit, shorten line boxes and contribute to their formatting context's
auto height. Clear uses the requested sides' lowest margin edge and the next block's hypothetical top.
It does not iterate adjoining margins after clearance. Line breaking estimates the occupied height from
the strut and first item. A taller later item can meet a lower float without a second line break.
An inline containing a float uses the existing block conversion. Text runs separated by a float can
form separate anonymous blocks. A float that fits the preceding line can share that line.

**[Offline WPT box-model results (T34)](WPT.md).** The parser suites stop at tokens and the DOM. T34 covers the offline WPT
inventory and the first box-model reftests for dimensions, padding, borders and margins. T35 tracks WPT revisions
per renderer minor version. The layout and text items recorded in [GAPS.md](GAPS.md) include:

- Direction and bidi, language and script selection, vertical writing and ruby.
- Font-family lists, case matching and generics, stretch, synthetic italic and bold, variable weight, variation
  axes, optical sizing and font-size adjustment.
- Word spacing, line-breaking and overflow tailoring, hyphenation and the cascade's approximate `ex` and `ch` units.
