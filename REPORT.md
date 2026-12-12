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
