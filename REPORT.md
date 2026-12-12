BASE=3a6978e0f5e8a89da665cb528399c92830efdbf0

# T34c · Box model

## Grouping before layout changes

I assigned each of the 398 failing H pairs to one suspected primary cause from its source, reference and T34b evidence. Several have more than one blocker. The groups stay fixed so improvements can be attributed to the change that actually moved the row. The handoff includes the complete mapping in `groups.tsv`.

| Group | Suspected cause | H failures |
| --- | --- | ---: |
| font-shorthand | Missing font shorthand, often 20px Ahem with an explicit line height | 138 |
| table-applicability | Margins, padding or dimension constraints applied to internal table boxes | 74 |
| table-row-layout | Adjacent cells stacked as blocks instead of sharing a row | 43 |
| anonymous-style | Initial medium border widths retained on anonymous blocks with no border style | 41 |
| table-columns | Column boxes laid out as siblings instead of spanning their rows | 19 |
| background-image | Unpainted CSS image backgrounds | 14 |
| table-collapsed-geometry | Collapsed table border extents and track widths | 10 |
| split-inline-bidi | Split inline boxes and bidi ordering | 8 |
| negative-inline | Negative margins in inline layout | 7 |
| block-equation | Available width, auto margins and RTL overconstraint | 6 |
| table-conflicts | Missing border conflict resolution between table layers | 6 |
| table-height-distribution | Height shared among rows, groups and cells | 5 |
| G3 | Inheritance comparisons with paragraph line height and baseline image descent | 4 |
| overflow | Overflow outside padding box | 4 |
| different-reference | Test and reference have different dimensions or offsets | 4 |
| replaced-size | Replaced elements with box sizing and intrinsic ratios | 3 |
| word-spacing | Word spacing between Ahem glyphs | 2 |
| inline-spaces | Inline whitespace and adjacent boxes | 2 |
| border-width | Border width inheritance | 2 |
| G5 | Max-height cap and adjoining bottom margin | 2 |
| object | Replaced object fallback | 1 |
| calc | Calculated box dimensions | 1 |
| fixed-advance | Fixed advance wraps a paragraph with a hard-coded reference height | 1 |
| height-clamp | Percentage child laid out before clamping definite parent height | 1 |

## Results and ratchet

The pinned WPT checkout was `4ab40887a44ed29f22df668549dfa2e4df8a0d33`. Inventory and each GPU run used the same 1,753 IDs. The SHA-256 of the sorted IDs with LF was `6aee9ccad51f52c834086eb342427efafa641f2e1b563736b176836e169fe37a`. All observations below are Windows hardware runs on the same NVIDIA adapter. Counts are pass / fail / unsupported / harness / error.

| Stage | Vulkan | GL | New passes per backend | Lost passes |
| --- | --- | --- | ---: | ---: |
| base | 1174 / 251 / 49 / 279 / 0 | 1174 / 251 / 49 / 279 / 0 | — | 0 |
| H | 1301 / 398 / 50 / 4 / 0 | 1301 / 398 / 50 / 4 / 0 | 127 | 0 |
| clip-font | 1429 / 270 / 50 / 4 / 0 | 1429 / 270 / 50 / 4 / 0 | 128 | 0 |
| G3 | 1432 / 267 / 50 / 4 / 0 | 1432 / 267 / 50 / 4 / 0 | 3 | 0 |
| roles | 1498 / 201 / 50 / 4 / 0 | 1498 / 201 / 50 / 4 / 0 | 66 | 0 |
| grid | 1577 / 122 / 50 / 4 / 0 | 1577 / 122 / 50 / 4 / 0 | 79 | 0 |
| bg | 1591 / 108 / 50 / 4 / 0 | 1591 / 108 / 50 / 4 / 0 | 14 | 0 |
| rtl | 1606 / 93 / 50 / 4 / 0 | 1606 / 93 / 50 / 4 / 0 | 15 | 0 |
| inline | 1612 / 87 / 50 / 4 / 0 | 1612 / 87 / 50 / 4 / 0 | 6 | 0 |
| sizing | 1616 / 83 / 50 / 4 / 0 | 1616 / 83 / 50 / 4 / 0 | 4 | 0 |
| intrinsic | 1618 / 81 / 50 / 4 / 0 | 1618 / 81 / 50 / 4 / 0 | 2 | 0 |
| generated | 1621 / 78 / 50 / 4 / 0 | 1621 / 78 / 50 / 4 / 0 | 3 | 0 |
| final | 1621 / 78 / 50 / 4 / 0 | 1621 / 78 / 50 / 4 / 0 | 0 | 0 |

## Outcomes by the original grouping

| Group | H failures | Recovered | Still failing | First passing stage and count |
| --- | ---: | ---: | ---: | --- |
| font-shorthand | 138 | 122 | 16 | clip-font 121, rtl 1 |
| table-applicability | 74 | 74 | 0 | roles 66, grid 8 |
| table-row-layout | 43 | 34 | 9 | grid 34 |
| anonymous-style | 41 | 0 | 41 | — |
| table-columns | 19 | 19 | 0 | grid 19 |
| background-image | 14 | 14 | 0 | bg 14 |
| table-collapsed-geometry | 10 | 10 | 0 | grid 10 |
| split-inline-bidi | 8 | 8 | 0 | rtl 8 |
| negative-inline | 7 | 5 | 2 | inline 2, intrinsic 1, generated 2 |
| table-conflicts | 6 | 6 | 0 | grid 5, intrinsic 1 |
| block-equation | 6 | 6 | 0 | rtl 6 |
| table-height-distribution | 5 | 3 | 2 | grid 3 |
| different-reference | 4 | 0 | 4 | — |
| overflow | 4 | 4 | 0 | clip-font 4 |
| G3 | 4 | 4 | 0 | clip-font 1, G3 3 |
| replaced-size | 3 | 3 | 0 | sizing 3 |
| word-spacing | 2 | 2 | 0 | clip-font 2 |
| inline-spaces | 2 | 2 | 0 | inline 2 |
| border-width | 2 | 2 | 0 | inline 2 |
| G5 | 2 | 0 | 2 | — |
| fixed-advance | 1 | 0 | 1 | — |
| object | 1 | 1 | 0 | generated 1 |
| height-clamp | 1 | 0 | 1 | — |
| calc | 1 | 1 | 0 | sizing 1 |

Every accepted stage preserved all prior passes on both backends. At each stage I compared the full ID sets, statuses, reasons, input modes and tags between backends. After H, every change of status was fail to pass. The handoff contains the raw stage TSVs, `changes.tsv` with every transition and both pixel counts, `group-outcomes.tsv` with each H failure and the first stage to pass it, and `remaining.tsv` with each failing reference. Group counts are disjoint. A row can depend on more than one change.

The base had 1,174 passes. H alone added 127. The subsequent 320 recoveries include 132 of H's new failures and 188 earlier failures. Of the 275 released IDs, 259 now pass, 15 fail and one is unsupported. The final 1,621 passes include 24 with `assumption:ahem-glyphs`, nine of them newly passing since H. That leaves 1,597 passes without this tag. The tag logic, comparator, selection and corpus are unchanged. The fixed renderer still substitutes for real fonts. These figures cover this selection only.

## Changes and evidence

- **H, 1a9abd5.** Applied T34b's H patch and added a boundary test. The first pre-update Vulkan run flagged exactly the 147 harness-to-fail and one harness-to-unsupported transitions that the old ratchet rejects. The 275 changed IDs all started as `harness:headers`. The Vulkan candidate matched T34b's experiment in status and reason. Both reruns passed against the new baseline. Directory and file sidecars must each fit 1 KiB. Matching Content-Type can carry one UTF-8 charset. Cache-Control accepts simple token directives. Empty, malformed, mismatched, extra or oversized header files remain refused. The later e83e090 check rejects invalid directives and duplicate types, probes refused resources without reading their bodies, and keeps oversized response byte charges.
- **G5, a8848ff, partial.** Resolve percentages against the clamped definite content height. Keep the original computed height for margin adjacency. An auto height stays indefinite for descendants. Neither G5 failure moved. The existing binding-minimum test, `min-height-separates-margin.html`, `margin-collapse-037.xht` and `margin-collapse-038.xht` all pass. See the cap experiment below.
- **G3 and fonts, c82af31 and e49bbdc.** The shorthand resets omitted longhands and resolves the size before the line height and other relative lengths. The four inheritance tests need two 20px paragraph lines. This recovered `padding-percentage-inherit-001.xht`. The three auto-height comparisons still differed by 784, 200 and 800 pixels. The CLI's generic serif fallback now uses a 14px ascent and 4px descent at 16px, scaled with font size. These are the chosen metrics of the deterministic fallback. It supplies 10px descent at 40px. The named Ahem face, fixed glyphs and advances, and `FixedTextSystem::new()` are unchanged. `margin-em-inherit-001.xht`, `margin-percentage-inherit-001.xht` and `padding-em-inherit-001.xht` now match exactly.
- **Clipping.** The uncommitted shorthand-only probe lost `max-width-105/106` and `min-height-104/106` to overflowing text. The retained change intersects padding-edge clips and carries them through float and positioned paint passes. The initial fractional serif leading probe lost `max-width-107`. The retained serif metrics put the default baseline and line height on whole pixels. Both probes are saved as `font-probe-vulkan.tsv` and `serif-vulkan.tsv`. Neither supplied expectations.
- **Table roles and grids, 878edbd and 2f16aaa.** Filter inapplicable edges and dimensions after inheritance. Explicit rows share column tracks. Actual cells, rows and groups consume the fragment budget, including in sparse tables. Collapsed sides use border precedence, the winning box's color and half-edge geometry. Spans, spacing, irregular tables, baseline alignment and translucent shared edges remain approximate. The final conflict test needed clearing line breaks between floated tables.
- **Backgrounds, aaa703d.** Single natural-size CSS image layer with position, repetition, canvas propagation and rectangular clipping. One approved binding per resource, subject to the CSS image caps. Host policy checks every initiator. Synchronous cross-initiator aliases stay unbound where the resolver cannot authorize reuse. Style attributes and substituted URLs do not start new loads. The painter reserves the complete tile count before drawing. Missing-image diagnostics are per descriptor.
- **Directional layout, abf585e and fcc8108.** The containing direction chooses the overconstrained side. Static inlines split around in-flow blocks. The element's own direction maps its inline margins in cascade order. The line breaker includes closing margins in its lookahead. An existing fragment expectation now excludes a collapsed trailing space, reducing 35px to 25px. A separate pre-wrap assertion preserves 35px. Inheritance keeps the computed border width before resolving none or hidden to zero. Bidi reordering and splitting positioned wrappers remain open.
- **Sizing, 0960b3e and 154661a.** Both intrinsic contributions and final layout constrain replaced content inside padding and borders. Mixed calculations accept one length plus or minus one percentage in either order. All ten css-sizing cases now pass. Intrinsic width keywords on width use the shared line measurements. Clearing breaks advance subsequent content below the selected floats.
- **Generated strings and image objects, 899512d.** Single strings in static inline and inline-block before/after boxes use the existing selector, substitution, text and fragment limits. Typed raster objects use the image policy and fallback children on mismatches. There is no nested document execution. The follow-up def8a27 shares repeated wrapper styles and keeps the final cascade position of repeated sheet links. No new dependency, parser change or display-list format change.

## Undo table

Each row below records a CPU failure observed with the associated behavior absent. I either ran the new tests before adding the implementation, kept the tests while restoring the prior implementation, or disabled the indicated path. The restored tests passed. The blocked wrapper test lives only in the experiment diff.

| Behavior removed | CPU test or filter | Observed failure |
| --- | --- | --- |
| H, zero-byte sidecar allowance | `only_inert_sidecar_and_directory_headers_are_accepted` | Valid plain.css refused with harness:headers |
| Header validation and budget propagation | `header_allowlist_rejects_malformed_or_changed_types`, `sidecar_refusal_precedes_payload_and_preserves_budget_errors` | Accepted malformed cache directive and reached the payload limit before refusal |
| Clamp before percentage children | `definite_height_clamps_before_resolving_percentages` | 100px instead of 50px |
| Computed margin separator | `zero_used_height_does_not_erase_a_definite_margin_separator` | Next top 30px instead of 40px |
| Preserve max-height adjacency | `auto_height_preserves_an_adjoining_margin_across_a_maximum` | Enclosing height 100px instead of 200px |
| Shorthand | `font_shorthand_` | Two unknown-property failures |
| Non-visible overflow | `overflow_clips_content_`, `overflow_follows_floats_` | Missing pushes and missing 35 × 20 intersection |
| CLI serif metrics | `fixed_serif_strut_` | 4,800 inked pixels instead of 5,000 |
| Role-specific used style | `internal_table_boxes_use_only_applicable_dimensions_and_edges` | 15 × 50 at (5,5) instead of 120 × 26 at (0,0) |
| Table grid and conflicts | `tests::table::` | Six failures including 25 × 56 instead of 45 × 40, wrong winning color and partial grid on exhaustion |
| Ordinary anonymous borders, blocked | `anonymous_inline_runs_have_no_phantom_border` | Origin (3,14) instead of (0,11) |
| Background paint disabled | `css_background_tiles_`, `a_propagated_background_`, `immense_tiled_background_` | No descriptor, missing origin and missing Items limit |
| Sheet authorization and base | `css_background_bindings_`, `inline_sheet_resolves_` | Zero requests after first denial and wrong initiator for inline sheet |
| Missing tile deduplication | `repeated_tiles_report_a_missing_image_once` | Twenty copies of one URL |
| Block equations and RTL | `automatic_start_margin_`, `horizontal_margins_follow_`, `rtl_inline_keeps_` | x = −30, 3 and 5 instead of 0, 70 and 78 |
| Split inlines | `inline_continuations_surround_`, `an_empty_split_inline_end_` | One block in place of two fragments and missing end border |
| Logical margins and closing edges | `horizontal_logical_margins_`, `closing_inline_edges_` | 85px instead of 65px and two lines instead of one |
| Collapsed trailing spaces | `a_wrapped_inline_background_` | 50px instead of 40px |
| Border inheritance | `hidden_parent_border_width_` | 40 × 10 instead of 80 × 50 |
| Mixed calc | `mixed_calc_sizes_` | 10 × 10 instead of 150 × 100 |
| Replaced box limits | `replaced_border_box_`, `replaced_incompatible_`, `replaced_height_constraints_` | Wrong padding basis, 75 × 50 instead of 75 × 75 and 120px instead of 60px |
| Intrinsic widths and clearing | `intrinsic_widths_include_`, `clearing_break_keeps_` | Width 70px instead of 40px and float at (30,0) instead of (0,40) |
| Generated content | `generated_` in CSS and layout | Four failures covering parsing, substitution charge, missing atoms and text cap |
| Raster object | `image_objects_replace_fallback_` | No image request |
| Shared wrappers and repeated sheets | `anonymous_runs_share_`, `repeated_sheet_links_` | Distinct style allocations and exhausted selector allowance |

## What remains

**G5 conflict.** The two `max-height-separates-margin` comparisons each differ by 1,900 pixels. Separating the child's 10px margin at the binding 50px cap moves the following sibling from 60px to 50px. In the same experiment `margin-collapse-038` lost a required 100px adjoining margin through a 99px capped parent. Its green grandparent fell from 200px to 100px including the 1px border. Both Vulkan and GL gained the two cases and lost 038. The rejected data are `blocked-cap-{vulkan,gl}.tsv` against the sizing checkpoint. I restored the passing behavior. The computed-height rule in [CSS 2.2 §10.7](https://www.w3.org/TR/CSS22/visudet.html#min-max-heights) and the adjacency conditions in [§8.3.1](https://www.w3.org/TR/CSS22/box.html#collapsing-margins) support keeping the auto-height adjacency. There is no test-specific exception.

**Golden decision for Claude.** Finalizing every anonymous wrapper removed the 3px initial border inset and passed the new CPU test. It changed the hello display list and 6,285 of 76,800 Vulkan pixels, with maximum channel difference 255. I stopped that fix at the hello guard, reverted it and made no fixture edits. `blocked-anonymous.diff` records the rejected experiment against 2f16aaa, outside the numbered patch series. No WPT gain is claimed. The 41 original anonymous cases and many inline-table, inline-block, image and height comparisons have this geometry. The later wrapper cache preserves existing ordinary geometry. The new split pieces use borderless wrappers.

**Other residuals.** The 012–015 margin-bottom tests lay out a 200px-high child where the common reference uses full-width rules with no such height. The fixed one-em advances affect line wrapping in `margin-collapse-039/041` and `border-right-width-095`. In `negative-margin-inline-005` the 50ch reference width alone is 800px, while fit-content has 712px available after margins, borders and the anonymous inset. In 007 the float and spacer wrappers have different insets. The exact 78-row inventory is in `remaining.tsv`. Of the other non-passes, 28 require an XML parser, 19 an image format, three unsupported border styles and four scripts.

## Checks and handoff

- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --locked --offline -- -D warnings -W clippy::needless_range_loop` both exited 0.
- `cargo test --workspace --locked --offline` exited 0 with both pinned corpora enabled and GPU required. 504 passed, zero failed and one fixture writer ignored.
- `lhtml-conformance report` at `9329e64694e7835d0dcff9811e22856ef6ad16f9` reproduced all four expected tables line for line. Upstream pass / fail / skip counts were trees 1,784 / 0 / 12, tokens 7,028 / 0 / 8, tree diagnostics 1,778 / 6 / 12, and tokenizer diagnostics 7,028 / 0 / 8.
- The CLI image checks and both `xiu_draw` suites passed. I built a clean BASE archive in a separate Cargo target after a shared cache had retained intermediate 0.5.1 crate metadata. BASE and final agreed on both adapters. Hello had 150/76,800 hardware pixels and 81/76,800 tiny-skia comparison pixels differing by at most one channel level. Login had zero differences across 138,000 pixels. Both pinned lists are byte-identical. No example, protected fixture or golden file changed.
- Ran the full `lhtml-reftest --test wpt` target for Vulkan and GL and `lhtml-wpt report --expectations` on each final TSV. Both candidates and the checked-in Vulkan expectations have SHA-256 `3ba8cd0685ed2f33a3c6b1878a0966834b134585e5efbd2eca4bc6934b0a1534`. The combined report supplies the Windows measurements in WPT.md. Linux software backends were outside this run.
- The linked worktree denied creation of index.lock. The staging approval request failed. Commits use the authorized private copy on `codex/T34c-box-model4` under `target/T34c/private`. The shared branch pointer stays at BASE. The edits remain visible in the dispatched checkout. Apply only the numbered format-patch files in `target/T34c-handoff`, in order, to BASE. Nothing was pushed and no other branch was changed.
