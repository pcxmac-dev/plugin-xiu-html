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

## Caps and outcomes

| Finding | Allowance | At the limit |
| --- | --- | --- |
| 03 | 65,536 simple tests and structural sibling visits per selector, including nested pseudo-classes. 16,777,216 per styling pass across all rules and elements. | An incomplete search cannot match, including inside `:not()`. Exhausting the pass stops further rule searches. The engine reports `SelectorsTruncated`. |
| 07 | 16,384 fragments per node, including the line and spans induced by text. 131,072 fragments and 131,072 boxes per document. At most 16,384 white-space pieces per text node. | Layout reserves complete lines before alignment. It returns a usable tree with `truncated` set and the engine reports `LayoutTruncated`. |
| 07 | 1 MiB of UTF-8 box text, 1,048,576 retained fragment glyphs and 2,097,152 cached glyphs, including word subdivisions. | Text ends on a character boundary. Reused blocks pay for their descendants and glyphs. Truncated trees are rebuilt on the next layout. |
| 08 | 4 MiB and 65,536 component visits per expansion, depth 32. A style map shares 32 MiB across expansions, custom map copies and owned font lists. | Charge slots and UTF-8 payloads before cloning. Excess expansions are invalid at computed-value time. An unaffordable map copy leaves the inherited map intact. Restyling credits only replaced entries. |
| 09 | 256 imports in each view. 1 MiB per original or resolved URL, including `data:`. 8 MiB per sheet for original references and expanded import rules. | Stop retaining import rules and count omissions. Reject oversized input addresses. An oversized HTML base falls back to the document address. |
| 09 | The existing 256 MiB load budget now includes document and base addresses, sheet references, URL expansion and copies alongside document and reply bytes. | Reserve a base join and, for a resolved request, ten URL copies and two initiator copies before policy or insertion. No refund for denials. A failed reservation stops new discoveries and preserves remaining reply space for pending fetches. |

These counters bound work or retained data in the affected stages. They do not measure allocator overhead,
temporary shaping buffers or an entire render's CPU time. The URL reservations are conservative even when
multiple references share storage.

## Changes by file

| File under the workspace root | Change |
| --- | --- |
| `crates/lhtml-css/src/selectors.rs` | Walk a work list with at most two edges per state. Memoize each compound and DOM node pair per search. Propagate exhaustion through functional selectors. |
| `crates/lhtml-css/src/cascade.rs` | Share work across rules and elements, expose selector truncation and account for retained data across subtree restyles. Resolve only winning custom declarations. |
| `crates/lhtml-css/src/properties.rs` | Charge substitution payloads and map and font copies. Expand directly into the output vector. |
| `crates/lhtml-css/src/stylesheet.rs` | Check import count before joining, keep both views together and debit nested image references and imports against sheet and load bytes. |
| `crates/lhtml-layout/src/box_tree.rs` | Bound the arena, white-space splitting and text bytes. Reserve space for unfinished ancestors. |
| `crates/lhtml-layout/src/flow.rs` | Share fragment and glyph counters with nested and reused blocks. |
| `crates/lhtml-layout/src/inline.rs` | Count line boxes, open and new spans, merged text, placeholders, atomics and glyphs before retaining a line. |
| `crates/lhtml-layout/src/fragment.rs`, `lib.rs`, `tests.rs` | Expose truncation and constants. Count retained fragments independently, including on incremental layout. |
| `crates/lhtml-engine/src/lib.rs` | Bound document and base metadata. Surface selector and layout truncation on paint and resize. Test the resulting display list. |
| `crates/lhtml-engine/src/loading.rs` | Reserve URL bytes before discovery, share pending requests, ancestor URLs and media tokens, and exercise allowed and denied requests. |
| `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, `DESIGN.md` | Release 0.5.1 and document limits. Only workspace versions changed. No new dependency or D21 row. |
| `REPORT.md` | Record the starting revision, findings, decisions and verification. |

## Undo checks

Each temporary change below made the named test fail with Cargo exit 101. All guards were restored before
the workspace checks. The assertions use counters and retained outputs, with no timing thresholds.

| Temporary undo | Regression test | Observed failure |
| --- | --- | --- |
| 03 · bypass memoization, also separately for general siblings | `failing_descendant_and_sibling_searches_visit_each_state_once` | Each failing chain exhausted 200 steps. The fixed search finishes in 136 on 20 elements and 10 compounds. |
| 03 · omit the pass debit | `selector_steps_are_shared_by_rules_and_elements` | A 5,000-step pass failed to signal exhaustion on the second element. |
| 07 · bypass line reservations | `fragment_budget_counts_every_span_reopened_by_one_text_node` | The fifth newline under two spans retained 18 fragments without truncating instead of 15 with truncation. Reuse also retained 12 against 10, and soft wrapping retained 16,389 against 16,386. |
| 08 · omit token payloads | `substitution_bytes_stop_doubling_before_the_component_limit`, `substitution_charges_utf8_payloads_before_copying` | An 8 MiB doubling expansion succeeded. The UTF-8 boundary case left 16,390 bytes instead of zero. |
| 08 · omit the shared debit, then separately bypass inherited font accounting | `substitution_bytes_are_shared_across_properties_and_elements`, `inherited_substituted_font_names_share_the_document_budget` | Four 4 KiB copies fit a 14 KiB allowance. A further 4 KiB name survived inheritance under a 10 KiB allowance. |
| 09 · restore excess import rules, then separately bypass sheet charging | `import_references_are_capped_and_counted`, `both_import_views_and_nested_images_spend_the_same_bytes` | The public view exposed 356 imports against 256. Two imports fit when one expanded import was already one byte over. |
| 09 · bypass request charging, then separately remove the resolved length check | `expanded_addresses_share_the_load_budget_even_when_denied`, `a_long_base_can_cross_the_individual_url_limit` | Retained URL bytes reached 20,555 against 8,222. The individual limit admitted two addresses instead of one. |

## Checks

- `cargo fmt --all --check` passed.
- `cargo clippy --workspace --all-targets --locked --offline -- -D warnings -W clippy::needless_range_loop` passed.
- `cargo test --workspace --locked --offline` passed with both corpora enabled, 452 passed, 0 failed, 1 ignored
  (the existing `write_the_0_2_fixtures` writer). The hello and login fixture hashes, display lists,
  Xiu drawer goldens and tiny-skia checks passed unchanged.
- `cargo run -p lhtml-wpt --locked --offline -- inventory --selected` selected 1,753 files from
  `incoming/wpt` at `4ab40887a44ed29f22df668549dfa2e4df8a0d33`.
  With `LHTML_WPT` set to that checkout, `XIU_GPU_REQUIRED=1` and `LIMINAL_XIU_BACKEND=vulkan`,
  `cargo test -p lhtml-reftest --test wpt --locked --offline -- --nocapture` passed on the NVIDIA
  GeForce RTX 5090 Laptop GPU. The final workspace run produced the same counts. Comparing every
  status and ID with `expected/css-box-model.tsv` found zero changes.
- `cargo run -p lhtml-conformance --locked --offline -- report` used `incoming/html5lib-tests-tree`
  at `9329e64694e7835d0dcff9811e22856ef6ad16f9`. The measured tables and ratchet stayed unchanged.

| Corpus | Pass | Fail | Skip | Unsupported | Harness | Error |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| WPT box model, Vulkan | 1,174 | 251 | — | 49 | 279 | 0 |
| html5lib trees | 1,784 | 0 | 12 | — | — | — |
| html5lib tokens | 7,028 | 0 | 8 | — | — | — |
| html5lib tree diagnostics | 1,778 | 6 | 12 | — | — | — |
| html5lib tokenizer diagnostics | 7,028 | 0 | 8 | — | — | — |

## Handoff

The linked worktree refused `index.lock` and the approval request failed. The commits are on
`codex/T126-html-budgets` in `target/T126-private/`, created at the base above. The same edits remain
in the supplied worktree. The format-patch series is in `target/T126-handoff/`. Nothing was pushed.
