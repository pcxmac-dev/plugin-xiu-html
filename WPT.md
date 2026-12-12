# Offline WPT box-model reftests

There is no general HTML5 or CSS claim. Each line below claims only what its tests show.

The corpus is web-platform-tests at `4ab40887a44ed29f22df668549dfa2e4df8a0d33`. Set `LHTML_WPT` to that read-only checkout. Its upstream licence is BSD-3-Clause. CI uses the ten test documents, their references and the notice in [the pinned sample](crates/lhtml-wpt/fixtures/wpt-sample/SOURCES.md). The [selection](crates/lhtml-wpt/selection/css-box-model.txt) takes direct children in six CSS box-model groups.

At the pin, the selection resolves to **1,753 files**. SHA-256 of the byte-sorted root-relative IDs, each followed by LF, is `6aee9ccad51f52c834086eb342427efafa641f2e1b563736b176836e169fe37a`. The groups contain 17 box, 341 margin and 342 padding, 506 border, 514 normal-flow dimension, 10 css-sizing and 23 css-ui tests. There are 1,708 XHTML test documents and 45 HTML documents. Sixty-two contain whole-style CDATA, including three whose element tree changes when parsed as HTML. Three tests declare mismatches, one has multiple references, five declare fuzzy ranges, none uses reftest-wait and 276 link /fonts/ahem.css. The engine currently ignores the font-face declaration in that stylesheet.

## Reproduction

From the workspace root, use a local Cargo target and scratch font caches. For example, in Bash:

```bash
export CARGO_TARGET_DIR="$PWD/target"
scratch="$CARGO_TARGET_DIR/T34-scratch"
mkdir -p "$scratch"/{cache,local,tmp}
export XDG_CACHE_HOME="$scratch/cache" LOCALAPPDATA="$scratch/local"
export TMPDIR="$scratch/tmp" TEMP="$scratch/tmp" TMP="$scratch/tmp"
export CARGO_NET_OFFLINE=true
cargo run -p lhtml-wpt --locked --offline -- inventory
cargo test -p lhtml-wpt --locked --offline -- --nocapture
XIU_GPU_REQUIRED=1 LIMINAL_XIU_BACKEND=vulkan cargo test -p lhtml-reftest --test wpt --locked --offline -- --nocapture
XIU_GPU_REQUIRED=1 LIMINAL_XIU_BACKEND=gl cargo test -p lhtml-reftest --test wpt --locked --offline -- --nocapture
cargo run -p lhtml-wpt --locked --offline -- report target/lhtml-wpt/results-*.tsv
```

With the variable unset, the corpus suites report `not run (LHTML_WPT unset)`. The synthetic suite exercises the comparator on tiny-skia and the GPU. The sample is checked against its hashes and the GPU status baseline. The engine and runner use in-process Rust calls, with no server, browser or script engine.

The inventory counts files by upstream classification order. The reference-name attribute can coexist with a reftest type. The separate item estimates allow for variants and generated JavaScript globals and are unvalidated. `method=approx` identifies XML inputs classified through an HTML parser outside the checked XHTML mode. There is no generated WPT manifest at the root of this checkout. The inventory was not cross-checked against wpt's manifest. `inventory --selected` emits just the selection rows for comparing checkouts.

## What the comparisons measure

- Each test and its immediate references use the same adapter and fixed text system. The default viewport is 800 × 600 at one device pixel per CSS pixel. A viewport-size declaration overrides the dimensions. Screenshots exclude scrollbars, crop or pad to the viewport, and composite over white.
- The fixed face approximates Ahem. A flagged case using other Ahem-styled visible characters than X and spaces carries `assumption:ahem-glyphs`. The evidence column excludes these passes. The fixed face also substitutes for other page fonts.
- A static resource request reaches the local file provider only through the WPT origin. A failure or refusal on either page blocks a pass. Requests the engine never makes, such as an unsupported import or an image it never requests, are invisible to the resolver. The harness does not simulate server substitution, headers, scripts or interaction.
- XHTML-as-HTML is a restricted input conversion. The scanner compares element names and depths with HTML tree order, sets no-quirks mode, and records the XML encoding. Whole-style CDATA wrappers and the permitted style character references receive a separate mode. This mode does not provide XHTML support or reproduce XML's case-sensitive selector matching.
- Every mismatch must differ, and at least one match must compare equal if any are present. The test is always the left side, and only its own keyed or default fuzzy range applies. At the pin, wptrunner's manifest builds leaf reference nodes. Its graph compares the matching reference against subsequent mismatches with that reference's empty fuzzy. See [the design](DESIGN.md#offline-wpt-reftests-t34).
- Pixel deltas use upstream's PIL luminance mask and inclusive fuzzy bounds. D1b's cross-renderer tolerances and interior rule do not apply to same-device comparisons. A declined draw item or unsupported border style disqualifies a comparison.
- A result records one primary reason, with errors taking precedence over harness requirements and unsupported features. “Run” counts passes and pixel failures. Baseline regressions include any changed status ending in a non-pass and a missing available case. New cases and improvements ask for an expectations update. `report --expectations <results.tsv>` writes a candidate in `target/lhtml-wpt/`. The checked-in baseline comes from Windows Vulkan only.

Linux lavapipe and llvmpipe results await the WSL run. Hosted Mesa measurements on Ubuntu and Windows await CI.

<!-- BEGIN measured results -->

### results-windows-vulkan-hardware.tsv

NVIDIA GeForce RTX 5090 Laptop GPU | vulkan | DiscreteGpu | hardware | 1753 rows | 11.77s | unique XHTML URLs: eligible:xht-as-html=1658, eligible:xht-as-html+cdata=276, ineligible:entity=1, ineligible:tree-differs=33

WPT 4ab40887a44ed29f22df668549dfa2e4df8a0d33 | observed IDs SHA-256 6aee9ccad51f52c834086eb342427efafa641f2e1b563736b176836e169fe37a

1753 observed files. pass 902, fail 523, unsupported 49, harness 279, error 0.

| Selector | Inventoried | Selected | Observed | Run | Pass | Fail | Unsupported | Harness | Error | Optional | Ahem assumption | Pass without Ahem assumption | html | xht-as-html | xht-as-html+cdata |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| /css/CSS2/box/\* | 32 | 17 | 17 | 16 | 3 | 13 | 0 | 1 | 0 | 0 | 0 | 3 | 8 | 0 | 9 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | 857 | 683 | 683 | 534 | 332 | 202 | 25 | 124 | 0 | 0 | 0 | 332 | 3 | 653 | 11 |
| /css/CSS2/borders/\* | 841 | 506 | 506 | 445 | 300 | 145 | 5 | 56 | 0 | 0 | 0 | 300 | 3 | 481 | 19 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | 591 | 514 | 514 | 416 | 261 | 155 | 0 | 98 | 0 | 0 | 0 | 261 | 8 | 493 | 13 |
| /css/css-sizing/box-sizing-\* | 20 | 10 | 10 | 10 | 6 | 4 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 3 | 7 |
| /css/css-ui/box-sizing-\* | 24 | 23 | 23 | 4 | 0 | 4 | 19 | 0 | 0 | 0 | 0 | 0 | 23 | 0 | 0 |

| Selector | xhtml-needs-xml-parser | border-style | drawer | flag | dpi | image-format | harness:script | harness:reftest-wait | harness:wpt-serve | harness:headers | harness:other-origin |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| /css/CSS2/box/\* | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | 24 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 124 | 0 |
| /css/CSS2/borders/\* | 3 | 2 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 54 | 0 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 96 | 0 |
| /css/css-sizing/box-sizing-\* | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /css/css-ui/box-sizing-\* | 0 | 0 | 0 | 0 | 0 | 19 | 0 | 0 | 0 | 0 | 0 |

| Selector | Status | Reason group | Files |
| --- | --- | --- | --- |
| /css/CSS2/box/\* | fail | fail:== | 13 |
| /css/CSS2/box/\* | harness | harness:headers | 1 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | fail | fail:== | 202 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | harness | harness:headers | 124 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | unsupported | border-style:inset | 1 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | unsupported | xhtml-needs-xml-parser:tree-differs | 24 |
| /css/CSS2/borders/\* | fail | fail:== | 145 |
| /css/CSS2/borders/\* | harness | harness:headers | 54 |
| /css/CSS2/borders/\* | harness | harness:script | 2 |
| /css/CSS2/borders/\* | unsupported | border-style:groove | 1 |
| /css/CSS2/borders/\* | unsupported | border-style:ridge | 1 |
| /css/CSS2/borders/\* | unsupported | xhtml-needs-xml-parser:entity | 1 |
| /css/CSS2/borders/\* | unsupported | xhtml-needs-xml-parser:tree-differs | 2 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | fail | fail:== | 155 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | harness | harness:headers | 96 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | harness | harness:script | 2 |
| /css/css-sizing/box-sizing-\* | fail | fail:== | 4 |
| /css/css-ui/box-sizing-\* | fail | fail:== | 4 |
| /css/css-ui/box-sizing-\* | unsupported | image-format | 19 |

| Filename family | Reason | Files |
| --- | --- | --- |
| border-\*-applies-to-\* | fail:== | 88 |
| margin-right-\* | fail:== | 41 |
| padding-right-\* | fail:== | 41 |
| max-height-\* | fail:== | 29 |
| min-height-\* | fail:== | 29 |
| margin-bottom-\* | fail:== | 26 |
| max-width-\* | fail:== | 24 |
| min-width-\* | fail:== | 24 |
| box-sizing-\* | image-format | 19 |
| border-bottom-\* | fail:== | 18 |
| height-\* | fail:== | 17 |
| margin-collapse-\* | xhtml-needs-xml-parser:tree-differs | 16 |
| border-top-\* | fail:== | 14 |
| width-\* | fail:== | 14 |
| margin-applies-\* | fail:== | 10 |
| padding-applies-\* | fail:== | 10 |
| width-applies-\* | fail:== | 10 |
| padding-bottom-\* | fail:== | 9 |
| padding-left-\* | fail:== | 9 |
| padding-top-\* | fail:== | 9 |
| box-sizing-\* | fail:== | 8 |
| margin-collapse-\* | fail:== | 8 |
| margin-left-\* | fail:== | 8 |
| margin-top-\* | fail:== | 8 |
| border-conflict-\* | fail:== | 6 |
| border-width-\* | fail:== | 6 |
| negative-margin-\* | fail:== | 6 |
| padding-\* | fail:== | 6 |
| border-color-\* | fail:== | 5 |
| margin-\* | fail:== | 5 |
| border-right-\* | fail:== | 4 |
| margin-\* | xhtml-needs-xml-parser:tree-differs | 4 |
| margin-shorthand-\* | fail:== | 4 |
| padding-shorthand-\* | fail:== | 4 |
| border-\* | fail:== | 3 |
| height-applies-\* | fail:== | 3 |
| height-percentage-\* | fail:== | 3 |
| padding-\* | xhtml-needs-xml-parser:tree-differs | 2 |
| padding-applies-\* | xhtml-needs-xml-parser:tree-differs | 2 |
| rtl-span-\* | fail:== | 2 |
| width-percentage-\* | fail:== | 2 |
| border-\*-applies-to-\* | xhtml-needs-xml-parser:entity | 1 |
| border-\*-applies-to-\* | xhtml-needs-xml-parser:tree-differs | 1 |
| border-conflict-\* | xhtml-needs-xml-parser:tree-differs | 1 |
| border-left-\* | fail:== | 1 |
| groove-default-\* | border-style:groove | 1 |
| ltr-ib-\* | fail:== | 1 |
| ltr-span-\* | fail:== | 1 |
| margin-collapse-\* | border-style:inset | 1 |
| margin-em-\* | fail:== | 1 |
| margin-percentage-\* | fail:== | 1 |
| padding-em-\* | fail:== | 1 |
| padding-percentage-\* | fail:== | 1 |
| ridge-default-\* | border-style:ridge | 1 |
| rtl-basic-\* | fail:== | 1 |
| rtl-ib-\* | fail:== | 1 |
| rtl-linebreak-\* | fail:== | 1 |

### results-windows-gl-hardware.tsv

NVIDIA GeForce RTX 5090 Laptop GPU/PCIe/SSE2 | gl | Other | hardware | 1753 rows | 13.17s | unique XHTML URLs: eligible:xht-as-html=1658, eligible:xht-as-html+cdata=276, ineligible:entity=1, ineligible:tree-differs=33

WPT 4ab40887a44ed29f22df668549dfa2e4df8a0d33 | observed IDs SHA-256 6aee9ccad51f52c834086eb342427efafa641f2e1b563736b176836e169fe37a

1753 observed files. pass 902, fail 523, unsupported 49, harness 279, error 0.

| Selector | Inventoried | Selected | Observed | Run | Pass | Fail | Unsupported | Harness | Error | Optional | Ahem assumption | Pass without Ahem assumption | html | xht-as-html | xht-as-html+cdata |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| /css/CSS2/box/\* | 32 | 17 | 17 | 16 | 3 | 13 | 0 | 1 | 0 | 0 | 0 | 3 | 8 | 0 | 9 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | 857 | 683 | 683 | 534 | 332 | 202 | 25 | 124 | 0 | 0 | 0 | 332 | 3 | 653 | 11 |
| /css/CSS2/borders/\* | 841 | 506 | 506 | 445 | 300 | 145 | 5 | 56 | 0 | 0 | 0 | 300 | 3 | 481 | 19 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | 591 | 514 | 514 | 416 | 261 | 155 | 0 | 98 | 0 | 0 | 0 | 261 | 8 | 493 | 13 |
| /css/css-sizing/box-sizing-\* | 20 | 10 | 10 | 10 | 6 | 4 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 3 | 7 |
| /css/css-ui/box-sizing-\* | 24 | 23 | 23 | 4 | 0 | 4 | 19 | 0 | 0 | 0 | 0 | 0 | 23 | 0 | 0 |

| Selector | xhtml-needs-xml-parser | border-style | drawer | flag | dpi | image-format | harness:script | harness:reftest-wait | harness:wpt-serve | harness:headers | harness:other-origin |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| /css/CSS2/box/\* | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | 24 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 124 | 0 |
| /css/CSS2/borders/\* | 3 | 2 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 54 | 0 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 96 | 0 |
| /css/css-sizing/box-sizing-\* | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /css/css-ui/box-sizing-\* | 0 | 0 | 0 | 0 | 0 | 19 | 0 | 0 | 0 | 0 | 0 |

| Selector | Status | Reason group | Files |
| --- | --- | --- | --- |
| /css/CSS2/box/\* | fail | fail:== | 13 |
| /css/CSS2/box/\* | harness | harness:headers | 1 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | fail | fail:== | 202 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | harness | harness:headers | 124 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | unsupported | border-style:inset | 1 |
| /css/CSS2/margin-padding-clear/{margin,padding}-\* | unsupported | xhtml-needs-xml-parser:tree-differs | 24 |
| /css/CSS2/borders/\* | fail | fail:== | 145 |
| /css/CSS2/borders/\* | harness | harness:headers | 54 |
| /css/CSS2/borders/\* | harness | harness:script | 2 |
| /css/CSS2/borders/\* | unsupported | border-style:groove | 1 |
| /css/CSS2/borders/\* | unsupported | border-style:ridge | 1 |
| /css/CSS2/borders/\* | unsupported | xhtml-needs-xml-parser:entity | 1 |
| /css/CSS2/borders/\* | unsupported | xhtml-needs-xml-parser:tree-differs | 2 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | fail | fail:== | 155 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | harness | harness:headers | 96 |
| /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | harness | harness:script | 2 |
| /css/css-sizing/box-sizing-\* | fail | fail:== | 4 |
| /css/css-ui/box-sizing-\* | fail | fail:== | 4 |
| /css/css-ui/box-sizing-\* | unsupported | image-format | 19 |

| Filename family | Reason | Files |
| --- | --- | --- |
| border-\*-applies-to-\* | fail:== | 88 |
| margin-right-\* | fail:== | 41 |
| padding-right-\* | fail:== | 41 |
| max-height-\* | fail:== | 29 |
| min-height-\* | fail:== | 29 |
| margin-bottom-\* | fail:== | 26 |
| max-width-\* | fail:== | 24 |
| min-width-\* | fail:== | 24 |
| box-sizing-\* | image-format | 19 |
| border-bottom-\* | fail:== | 18 |
| height-\* | fail:== | 17 |
| margin-collapse-\* | xhtml-needs-xml-parser:tree-differs | 16 |
| border-top-\* | fail:== | 14 |
| width-\* | fail:== | 14 |
| margin-applies-\* | fail:== | 10 |
| padding-applies-\* | fail:== | 10 |
| width-applies-\* | fail:== | 10 |
| padding-bottom-\* | fail:== | 9 |
| padding-left-\* | fail:== | 9 |
| padding-top-\* | fail:== | 9 |
| box-sizing-\* | fail:== | 8 |
| margin-collapse-\* | fail:== | 8 |
| margin-left-\* | fail:== | 8 |
| margin-top-\* | fail:== | 8 |
| border-conflict-\* | fail:== | 6 |
| border-width-\* | fail:== | 6 |
| negative-margin-\* | fail:== | 6 |
| padding-\* | fail:== | 6 |
| border-color-\* | fail:== | 5 |
| margin-\* | fail:== | 5 |
| border-right-\* | fail:== | 4 |
| margin-\* | xhtml-needs-xml-parser:tree-differs | 4 |
| margin-shorthand-\* | fail:== | 4 |
| padding-shorthand-\* | fail:== | 4 |
| border-\* | fail:== | 3 |
| height-applies-\* | fail:== | 3 |
| height-percentage-\* | fail:== | 3 |
| padding-\* | xhtml-needs-xml-parser:tree-differs | 2 |
| padding-applies-\* | xhtml-needs-xml-parser:tree-differs | 2 |
| rtl-span-\* | fail:== | 2 |
| width-percentage-\* | fail:== | 2 |
| border-\*-applies-to-\* | xhtml-needs-xml-parser:entity | 1 |
| border-\*-applies-to-\* | xhtml-needs-xml-parser:tree-differs | 1 |
| border-conflict-\* | xhtml-needs-xml-parser:tree-differs | 1 |
| border-left-\* | fail:== | 1 |
| groove-default-\* | border-style:groove | 1 |
| ltr-ib-\* | fail:== | 1 |
| ltr-span-\* | fail:== | 1 |
| margin-collapse-\* | border-style:inset | 1 |
| margin-em-\* | fail:== | 1 |
| margin-percentage-\* | fail:== | 1 |
| padding-em-\* | fail:== | 1 |
| padding-percentage-\* | fail:== | 1 |
| ridge-default-\* | border-style:ridge | 1 |
| rtl-basic-\* | fail:== | 1 |
| rtl-ib-\* | fail:== | 1 |
| rtl-linebreak-\* | fail:== | 1 |

### File inventory

| scope | files | items-unvalidated | reference-files | relations | method-approx | selected | support | manual | conformancechecker | wdspec | aamtest | visual | crashtest | print-reftest | testharness | test262 | reftest | spec |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| / | 14 | 14 | 0 | 0 | 0 | 0 | 14 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /.github/ | 17 | 17 | 0 | 0 | 0 | 0 | 17 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /.well-known/ | 10 | 10 | 0 | 0 | 0 | 0 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /FileAPI/ | 119 | 159 | 1 | 1 | 0 | 0 | 30 | 12 | 0 | 0 | 0 | 0 | 2 | 0 | 74 | 0 | 1 | 0 |
| /IndexedDB/ | 253 | 845 | 0 | 0 | 0 | 0 | 22 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 231 | 0 | 0 | 0 |
| /WebCryptoAPI/ | 218 | 420 | 0 | 0 | 0 | 0 | 80 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 138 | 0 | 0 | 0 |
| /accelerometer/ | 19 | 19 | 0 | 0 | 0 | 0 | 6 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 |
| /accessibility/ | 61 | 61 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 59 | 0 | 1 | 0 | 0 | 0 |
| /accname/ | 186 | 186 | 0 | 0 | 0 | 0 | 5 | 159 | 0 | 0 | 0 | 0 | 0 | 0 | 22 | 0 | 0 | 0 |
| /acid/ | 32 | 32 | 0 | 2 | 2 | 0 | 29 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 2 | 0 |
| /ai/ | 215 | 215 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 199 | 0 | 0 | 0 |
| /ambient-light/ | 16 | 16 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 10 | 0 | 0 | 0 |
| /animation-worklet/ | 50 | 51 | 8 | 15 | 0 | 0 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 23 | 0 | 15 | 1 |
| /annotation-model/ | 290 | 290 | 0 | 0 | 0 | 0 | 283 | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /annotation-protocol/ | 58 | 58 | 0 | 0 | 0 | 0 | 57 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /annotation-vocab/ | 10 | 10 | 0 | 0 | 0 | 0 | 4 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /apng/ | 4 | 4 | 1 | 1 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 1 | 0 |
| /appmanifest/ | 261 | 261 | 0 | 0 | 0 | 0 | 201 | 60 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /aria/ | 3 | 3 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /audio-output/ | 12 | 12 | 0 | 0 | 0 | 0 | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 10 | 0 | 0 | 0 |
| /audio-session/ | 3 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 |
| /autoplay-policy-detection/ | 4 | 4 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 |
| /avif/ | 7 | 7 | 2 | 2 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 |
| /background-fetch/ | 25 | 28 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 13 | 0 | 0 | 0 |
| /background-sync/ | 5 | 6 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 1 | 0 | 0 | 0 |
| /badging/ | 9 | 12 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /battery-status/ | 30 | 30 | 0 | 0 | 0 | 0 | 8 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 17 | 0 | 0 | 0 |
| /beacon/ | 24 | 25 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 16 | 0 | 0 | 0 |
| /bluetooth/ | 190 | 190 | 0 | 0 | 0 | 0 | 32 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 158 | 0 | 0 | 0 |
| /captured-mouse-events/ | 6 | 6 | 0 | 0 | 0 | 0 | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /clear-site-data/ | 33 | 33 | 0 | 0 | 0 | 0 | 18 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 |
| /client-hints/ | 278 | 278 | 0 | 0 | 0 | 0 | 146 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 132 | 0 | 0 | 0 |
| /clipboard-apis/ | 80 | 83 | 0 | 0 | 0 | 0 | 18 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 59 | 0 | 0 | 0 |
| /close-watcher/ | 59 | 76 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 53 | 0 | 0 | 0 |
| /common/ | 107 | 107 | 0 | 0 | 0 | 0 | 107 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /compat/ | 78 | 78 | 26 | 37 | 0 | 0 | 19 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 14 | 0 | 34 | 11 |
| /compression/ | 29 | 87 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 20 | 0 | 0 | 0 |
| /compute-pressure/ | 37 | 57 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 25 | 0 | 0 | 0 |
| /conformance-checkers/ | 4429 | 4429 | 0 | 0 | 0 | 0 | 4429 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /connection-allowlist/ | 222 | 222 | 0 | 0 | 0 | 0 | 130 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 92 | 0 | 0 | 0 |
| /console/ | 16 | 23 | 0 | 0 | 0 | 0 | 3 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 |
| /contacts/ | 5 | 5 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /container-timing/ | 56 | 56 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 51 | 0 | 0 | 0 |
| /content-dpr/ | 15 | 15 | 5 | 5 | 0 | 0 | 9 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 5 | 0 |
| /content-index/ | 6 | 9 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /content-security-policy/ | 1525 | 1570 | 5 | 8 | 2 | 0 | 582 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 935 | 0 | 8 | 0 |
| /contenteditable/ | 9 | 9 | 1 | 1 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 4 | 0 | 1 | 0 |
| /cookies/ | 180 | 180 | 0 | 0 | 0 | 0 | 91 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 89 | 0 | 0 | 0 |
| /cookiestore/ | 68 | 88 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 56 | 0 | 0 | 0 |
| /core-aam/ | 376 | 376 | 0 | 0 | 0 | 0 | 15 | 178 | 0 | 0 | 182 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /cors/ | 45 | 46 | 0 | 0 | 0 | 0 | 19 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 26 | 0 | 0 | 0 |
| /cpu-performance/ | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /credential-management/ | 30 | 30 | 0 | 0 | 0 | 0 | 14 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 16 | 0 | 0 | 0 |
| /css/ | 2 | 2 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /css/CSS1/ | 5 | 5 | 0 | 0 | 1 | 0 | 4 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| /css/CSS2/ | 13000 | 13000 | 2176 | 6332 | 2543 | 1720 | 3701 | 558 | 0 | 0 | 0 | 2313 | 33 | 43 | 77 | 0 | 6266 | 9 |
| /css/WOFF2/ | 909 | 909 | 298 | 298 | 307 | 0 | 311 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 298 | 298 |
| /css/compositing/ | 171 | 171 | 56 | 60 | 0 | 0 | 72 | 0 | 0 | 0 | 0 | 8 | 6 | 0 | 15 | 0 | 60 | 10 |
| /css/css-align/ | 373 | 373 | 49 | 73 | 0 | 0 | 42 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 243 | 0 | 71 | 13 |
| /css/css-anchor-position/ | 724 | 724 | 150 | 248 | 0 | 0 | 148 | 0 | 0 | 0 | 0 | 3 | 44 | 1 | 273 | 0 | 247 | 8 |
| /css/css-animations/ | 323 | 324 | 26 | 37 | 0 | 0 | 33 | 66 | 0 | 0 | 0 | 0 | 47 | 0 | 135 | 0 | 37 | 5 |
| /css/css-backgrounds/ | 1161 | 1175 | 329 | 586 | 4 | 0 | 458 | 2 | 0 | 0 | 0 | 39 | 10 | 0 | 65 | 0 | 585 | 2 |
| /css/css-borders/ | 768 | 880 | 216 | 272 | 45 | 0 | 250 | 0 | 0 | 0 | 0 | 64 | 7 | 0 | 154 | 0 | 272 | 21 |
| /css/css-box/ | 105 | 105 | 7 | 42 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 53 | 0 | 42 | 7 |
| /css/css-break/ | 1643 | 1643 | 233 | 1230 | 0 | 0 | 217 | 0 | 0 | 0 | 0 | 1 | 117 | 70 | 53 | 0 | 1160 | 25 |
| /css/css-cascade/ | 187 | 201 | 19 | 52 | 1 | 0 | 25 | 1 | 0 | 0 | 0 | 0 | 9 | 7 | 97 | 0 | 45 | 3 |
| /css/css-color-adjust/ | 71 | 71 | 17 | 25 | 0 | 0 | 28 | 0 | 0 | 0 | 0 | 0 | 1 | 1 | 16 | 0 | 24 | 1 |
| /css/css-color-hdr/ | 29 | 29 | 3 | 18 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 7 | 0 | 18 | 0 |
| /css/css-color/ | 568 | 568 | 161 | 321 | 11 | 0 | 169 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 74 | 0 | 321 | 1 |
| /css/css-conditional/ | 526 | 526 | 32 | 173 | 0 | 0 | 40 | 0 | 0 | 0 | 0 | 0 | 67 | 0 | 243 | 0 | 173 | 3 |
| /css/css-contain/ | 879 | 879 | 228 | 444 | 0 | 0 | 198 | 0 | 0 | 0 | 0 | 0 | 75 | 1 | 111 | 0 | 443 | 51 |
| /css/css-content/ | 146 | 146 | 57 | 69 | 0 | 0 | 59 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 12 | 0 | 67 | 2 |
| /css/css-counter-styles/ | 871 | 871 | 418 | 433 | 0 | 0 | 256 | 1 | 0 | 0 | 0 | 3 | 4 | 0 | 16 | 0 | 423 | 168 |
| /css/css-device-adapt/ | 8 | 8 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 |
| /css/css-display/ | 442 | 442 | 58 | 226 | 64 | 0 | 73 | 1 | 0 | 0 | 0 | 92 | 3 | 0 | 47 | 0 | 226 | 0 |
| /css/css-easing/ | 18 | 18 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 13 | 0 | 0 | 0 |
| /css/css-env/ | 15 | 15 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 13 | 0 | 0 | 0 |
| /css/css-exclusions/ | 18 | 18 | 4 | 4 | 8 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 8 | 0 | 4 | 0 |
| /css/css-flexbox/ | 2091 | 2091 | 550 | 1029 | 103 | 0 | 596 | 21 | 0 | 0 | 0 | 16 | 29 | 3 | 393 | 0 | 1026 | 7 |
| /css/css-font-loading/ | 54 | 54 | 7 | 7 | 0 | 0 | 12 | 0 | 0 | 0 | 0 | 1 | 3 | 0 | 29 | 0 | 7 | 2 |
| /css/css-fonts/ | 2539 | 2539 | 337 | 396 | 6 | 0 | 1884 | 0 | 0 | 0 | 0 | 3 | 12 | 2 | 179 | 0 | 388 | 71 |
| /css/css-forced-color-adjust/ | 6 | 6 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /css/css-forms/ | 40 | 40 | 7 | 17 | 0 | 0 | 14 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 9 | 0 | 16 | 0 |
| /css/css-gaps/ | 1215 | 1215 | 532 | 583 | 0 | 0 | 96 | 0 | 0 | 0 | 0 | 0 | 21 | 0 | 77 | 0 | 583 | 438 |
| /css/css-gcpm/ | 21 | 21 | 0 | 0 | 0 | 0 | 1 | 20 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /css/css-grid/ | 3927 | 3927 | 1234 | 1829 | 0 | 0 | 1190 | 0 | 0 | 0 | 0 | 3 | 49 | 1 | 779 | 0 | 1828 | 77 |
| /css/css-highlight-api/ | 229 | 229 | 75 | 115 | 0 | 0 | 83 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 25 | 0 | 115 | 1 |
| /css/css-image-animation/ | 46 | 46 | 22 | 22 | 0 | 0 | 23 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 22 | 0 |
| /css/css-images/ | 941 | 941 | 267 | 496 | 1 | 0 | 323 | 0 | 0 | 0 | 0 | 4 | 8 | 0 | 47 | 0 | 496 | 63 |
| /css/css-inline/ | 480 | 652 | 181 | 216 | 0 | 0 | 103 | 0 | 0 | 0 | 0 | 0 | 8 | 3 | 60 | 0 | 213 | 93 |
| /css/css-layout-api/ | 186 | 186 | 24 | 135 | 0 | 0 | 32 | 0 | 0 | 0 | 0 | 0 | 11 | 0 | 8 | 0 | 135 | 0 |
| /css/css-link-params/ | 9 | 9 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 |
| /css/css-lists/ | 437 | 437 | 168 | 206 | 0 | 0 | 163 | 0 | 0 | 0 | 0 | 2 | 17 | 0 | 38 | 0 | 205 | 12 |
| /css/css-logical/ | 103 | 103 | 6 | 6 | 0 | 0 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 86 | 0 | 6 | 0 |
| /css/css-masking/ | 884 | 886 | 253 | 403 | 154 | 0 | 394 | 0 | 0 | 0 | 0 | 0 | 8 | 0 | 73 | 0 | 403 | 6 |
| /css/css-mixins/ | 79 | 79 | 0 | 0 | 0 | 0 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 68 | 0 | 0 | 0 |
| /css/css-motion-path/ | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 |
| /css/css-multicol/ | 1004 | 1004 | 219 | 474 | 32 | 0 | 264 | 1 | 0 | 0 | 0 | 1 | 165 | 4 | 98 | 0 | 470 | 1 |
| /css/css-namespaces/ | 40 | 40 | 8 | 23 | 32 | 0 | 16 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 23 | 0 |
| /css/css-navigation/ | 31 | 31 | 0 | 3 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 21 | 0 | 3 | 0 |
| /css/css-nesting/ | 59 | 59 | 8 | 17 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 25 | 0 | 17 | 5 |
| /css/css-overflow/ | 1602 | 1602 | 505 | 769 | 0 | 0 | 459 | 2 | 0 | 0 | 0 | 20 | 61 | 0 | 235 | 0 | 767 | 58 |
| /css/css-overscroll-behavior/ | 15 | 15 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 |
| /css/css-page/ | 530 | 530 | 201 | 231 | 2 | 0 | 243 | 20 | 0 | 0 | 0 | 0 | 11 | 231 | 23 | 0 | 0 | 2 |
| /css/css-paint-api/ | 182 | 182 | 57 | 116 | 0 | 0 | 62 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 3 | 0 | 116 | 0 |
| /css/css-painting/ | 2 | 2 | 1 | 1 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 |
| /css/css-parser-api/ | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /css/css-position/ | 536 | 536 | 107 | 266 | 0 | 0 | 114 | 0 | 0 | 0 | 0 | 0 | 30 | 4 | 122 | 0 | 262 | 4 |
| /css/css-properties-values-api/ | 139 | 139 | 3 | 7 | 0 | 0 | 12 | 0 | 0 | 0 | 0 | 0 | 7 | 0 | 113 | 0 | 7 | 0 |
| /css/css-pseudo/ | 624 | 624 | 240 | 287 | 2 | 0 | 239 | 7 | 0 | 0 | 0 | 0 | 27 | 0 | 65 | 0 | 281 | 5 |
| /css/css-rhythm/ | 37 | 37 | 0 | 18 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 17 | 0 | 18 | 0 |
| /css/css-round-display/ | 16 | 16 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 | 0 | 0 | 0 |
| /css/css-ruby/ | 319 | 319 | 124 | 144 | 3 | 0 | 130 | 0 | 0 | 0 | 0 | 2 | 19 | 0 | 24 | 0 | 144 | 0 |
| /css/css-scroll-anchoring/ | 95 | 95 | 2 | 4 | 0 | 0 | 7 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 77 | 0 | 4 | 2 |
| /css/css-scroll-snap/ | 262 | 268 | 10 | 26 | 0 | 0 | 36 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 197 | 0 | 26 | 0 |
| /css/css-scrollbars/ | 112 | 112 | 50 | 50 | 0 | 0 | 50 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 25 | 0 | 31 | 4 |
| /css/css-shadow/ | 242 | 242 | 17 | 115 | 0 | 0 | 22 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 101 | 0 | 115 | 1 |
| /css/css-shapes/ | 613 | 613 | 150 | 245 | 0 | 0 | 214 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 148 | 0 | 245 | 0 |
| /css/css-size-adjust/ | 7 | 7 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /css/css-sizing/ | 1041 | 1080 | 123 | 618 | 0 | 10 | 161 | 0 | 0 | 0 | 0 | 0 | 8 | 0 | 225 | 0 | 618 | 29 |
| /css/css-speech/ | 13 | 13 | 0 | 0 | 0 | 0 | 2 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /css/css-style-attr/ | 58 | 58 | 4 | 16 | 2 | 0 | 42 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 16 | 0 |
| /css/css-syntax/ | 81 | 81 | 1 | 1 | 1 | 0 | 27 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 50 | 0 | 1 | 0 |
| /css/css-tables/ | 468 | 468 | 90 | 178 | 0 | 0 | 90 | 0 | 0 | 0 | 0 | 0 | 42 | 6 | 143 | 0 | 172 | 15 |
| /css/css-text-decor/ | 745 | 745 | 252 | 346 | 24 | 0 | 223 | 66 | 0 | 0 | 0 | 13 | 9 | 0 | 48 | 0 | 339 | 47 |
| /css/css-text/ | 3227 | 3300 | 1112 | 1697 | 87 | 0 | 1155 | 2 | 0 | 0 | 0 | 26 | 43 | 0 | 378 | 0 | 1600 | 23 |
| /css/css-transforms/ | 1325 | 1325 | 314 | 858 | 0 | 0 | 363 | 1 | 0 | 0 | 0 | 5 | 29 | 0 | 112 | 0 | 797 | 18 |
| /css/css-transitions/ | 267 | 267 | 5 | 6 | 0 | 0 | 60 | 55 | 0 | 0 | 0 | 0 | 15 | 0 | 130 | 0 | 6 | 1 |
| /css/css-typed-om/ | 389 | 422 | 2 | 5 | 0 | 0 | 9 | 0 | 0 | 0 | 0 | 0 | 11 | 0 | 363 | 0 | 5 | 1 |
| /css/css-ui/ | 1665 | 1666 | 105 | 968 | 0 | 23 | 337 | 231 | 0 | 0 | 0 | 0 | 6 | 0 | 117 | 0 | 965 | 9 |
| /css/css-values/ | 730 | 730 | 84 | 232 | 2 | 0 | 175 | 1 | 0 | 0 | 0 | 0 | 22 | 2 | 301 | 0 | 229 | 0 |
| /css/css-variables/ | 281 | 281 | 21 | 183 | 0 | 0 | 28 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 65 | 0 | 183 | 1 |
| /css/css-view-transitions/ | 851 | 857 | 242 | 336 | 0 | 0 | 101 | 1 | 0 | 0 | 0 | 3 | 39 | 0 | 183 | 0 | 336 | 188 |
| /css/css-viewport/ | 259 | 259 | 94 | 113 | 0 | 0 | 68 | 0 | 0 | 0 | 0 | 0 | 9 | 0 | 34 | 0 | 113 | 35 |
| /css/css-will-change/ | 71 | 71 | 16 | 47 | 0 | 0 | 18 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 5 | 0 | 47 | 0 |
| /css/css-writing-modes/ | 2075 | 2075 | 489 | 1299 | 217 | 0 | 666 | 76 | 0 | 0 | 0 | 59 | 13 | 0 | 87 | 0 | 1173 | 1 |
| /css/css-zoom/ | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 |
| /css/cssom-view/ | 321 | 321 | 7 | 11 | 2 | 0 | 65 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 241 | 0 | 11 | 0 |
| /css/cssom/ | 370 | 370 | 9 | 12 | 3 | 0 | 60 | 0 | 0 | 0 | 0 | 0 | 19 | 0 | 278 | 0 | 12 | 1 |
| /css/fetching/ | 4 | 4 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /css/fill-stroke/ | 14 | 14 | 1 | 1 | 6 | 0 | 9 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 1 | 0 |
| /css/filter-effects/ | 787 | 788 | 257 | 403 | 7 | 0 | 313 | 0 | 0 | 0 | 0 | 0 | 23 | 0 | 35 | 0 | 403 | 13 |
| /css/geometry/ | 33 | 34 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 30 | 0 | 0 | 0 |
| /css/mediaqueries/ | 119 | 119 | 9 | 58 | 0 | 0 | 18 | 0 | 0 | 0 | 0 | 3 | 1 | 0 | 38 | 0 | 58 | 1 |
| /css/motion/ | 226 | 226 | 66 | 107 | 0 | 0 | 68 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 47 | 0 | 107 | 0 |
| /css/printing/ | 61 | 61 | 19 | 42 | 0 | 0 | 16 | 0 | 0 | 0 | 0 | 0 | 0 | 41 | 0 | 0 | 1 | 3 |
| /css/reference/ | 25 | 25 | 25 | 3 | 1 | 0 | 22 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 |
| /css/selectors/ | 1041 | 1041 | 155 | 344 | 309 | 0 | 143 | 6 | 0 | 0 | 0 | 3 | 22 | 0 | 490 | 0 | 344 | 33 |
| /css/support/ | 61 | 61 | 0 | 0 | 0 | 0 | 61 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /cssom/ | 2 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 |
| /custom-elements/ | 263 | 263 | 5 | 4 | 12 | 0 | 21 | 0 | 0 | 0 | 0 | 0 | 9 | 2 | 227 | 0 | 2 | 2 |
| /delegated-ink/ | 6 | 6 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /density-size-correction/ | 45 | 45 | 10 | 20 | 0 | 0 | 23 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 20 | 0 |
| /deprecation-reporting/ | 3 | 4 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /device-bound-session-credentials/ | 58 | 58 | 0 | 0 | 0 | 0 | 24 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 34 | 0 | 0 | 0 |
| /device-memory/ | 4 | 6 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /device-posture/ | 8 | 8 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /digital-credentials/ | 55 | 56 | 0 | 0 | 0 | 0 | 21 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 34 | 0 | 0 | 0 |
| /direct-sockets/ | 14 | 14 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /docs/ | 87 | 87 | 0 | 0 | 0 | 0 | 87 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /document-picture-in-picture/ | 28 | 28 | 0 | 0 | 0 | 0 | 4 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 22 | 0 | 0 | 0 |
| /document-policy/ | 27 | 27 | 0 | 0 | 0 | 0 | 17 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 10 | 0 | 0 | 0 |
| /dom/ | 970 | 1034 | 3 | 5 | 90 | 0 | 159 | 0 | 0 | 0 | 0 | 0 | 50 | 0 | 756 | 0 | 5 | 0 |
| /domparsing/ | 120 | 120 | 0 | 0 | 6 | 0 | 18 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 99 | 0 | 0 | 0 |
| /domxpath/ | 44 | 44 | 0 | 0 | 1 | 0 | 7 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 35 | 0 | 0 | 0 |
| /dpub-aam/ | 43 | 43 | 0 | 0 | 0 | 0 | 3 | 39 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /dpub-aria/ | 4 | 4 | 0 | 0 | 0 | 0 | 3 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /ecmascript/ | 3 | 3 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /editing/ | 416 | 955 | 2 | 2 | 0 | 0 | 51 | 9 | 0 | 0 | 0 | 0 | 157 | 0 | 197 | 0 | 2 | 0 |
| /element-timing/ | 70 | 70 | 0 | 0 | 0 | 0 | 17 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 53 | 0 | 0 | 0 |
| /encoding-detection/ | 108 | 108 | 0 | 0 | 0 | 0 | 33 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 75 | 0 | 0 | 0 |
| /encoding/ | 344 | 1534 | 4 | 4 | 0 | 0 | 185 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 153 | 0 | 4 | 0 |
| /encrypted-media/ | 174 | 174 | 0 | 0 | 0 | 0 | 74 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 100 | 0 | 0 | 0 |
| /entries-api/ | 34 | 34 | 0 | 0 | 0 | 0 | 13 | 15 | 0 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 |
| /event-timing/ | 80 | 83 | 0 | 0 | 0 | 0 | 5 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 74 | 0 | 0 | 0 |
| /eventsource/ | 99 | 141 | 0 | 0 | 0 | 0 | 32 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 67 | 0 | 0 | 0 |
| /eyedropper/ | 7 | 7 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /fedcm/ | 196 | 196 | 0 | 0 | 0 | 0 | 114 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 82 | 0 | 0 | 0 |
| /fenced-frame/ | 180 | 180 | 0 | 0 | 0 | 0 | 171 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 |
| /fetch/ | 1076 | 1541 | 8 | 11 | 0 | 0 | 571 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 490 | 0 | 11 | 0 |
| /file-system-access/ | 42 | 47 | 0 | 0 | 0 | 0 | 8 | 29 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /focus/ | 115 | 115 | 2 | 2 | 0 | 0 | 70 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 39 | 0 | 2 | 2 |
| /font-access/ | 20 | 20 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 |
| /fonts/ | 215 | 215 | 0 | 0 | 0 | 0 | 215 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /forced-colors-mode/ | 123 | 123 | 50 | 50 | 0 | 0 | 53 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 18 | 0 | 50 | 2 |
| /fs/ | 93 | 151 | 0 | 0 | 0 | 0 | 48 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 45 | 0 | 0 | 0 |
| /fullscreen/ | 119 | 119 | 5 | 6 | 0 | 0 | 16 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 91 | 0 | 6 | 0 |
| /gamepad/ | 16 | 16 | 0 | 0 | 0 | 0 | 3 | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 |
| /generic-sensor/ | 10 | 10 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 |
| /geolocation-sensor/ | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /geolocation/ | 32 | 32 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 24 | 0 | 0 | 0 |
| /gif/ | 4 | 4 | 1 | 1 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 1 |
| /gpc/ | 9 | 12 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /graphics-aam/ | 7 | 7 | 0 | 0 | 0 | 0 | 1 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /graphics-aria/ | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /gyroscope/ | 16 | 16 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 10 | 0 | 0 | 0 |
| /hr-time/ | 40 | 45 | 0 | 0 | 0 | 0 | 21 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 18 | 0 | 0 | 0 |
| /hsts/ | 4 | 4 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /html-aam/ | 155 | 155 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 113 | 0 | 0 | 0 | 37 | 0 | 0 | 0 |
| /html-longdesc/ | 32 | 32 | 0 | 0 | 0 | 0 | 9 | 23 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /html-media-capture/ | 18 | 18 | 0 | 0 | 0 | 0 | 3 | 13 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /html-ruby-extensions/ | 194 | 194 | 109 | 770 | 0 | 0 | 110 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 84 | 0 |
| /html/ | 15450 | 16204 | 909 | 1614 | 352 | 0 | 4517 | 358 | 0 | 0 | 0 | 0 | 227 | 17 | 8596 | 0 | 1566 | 169 |
| /https-upgrades/ | 9 | 9 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 |
| /idle-detection/ | 20 | 20 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 |
| /imagebitmap-renderingcontext/ | 16 | 16 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 14 | 0 | 0 | 0 |
| /images/ | 91 | 91 | 0 | 0 | 26 | 0 | 91 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /import-maps/ | 96 | 106 | 0 | 0 | 0 | 0 | 47 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 49 | 0 | 0 | 0 |
| /inert/ | 32 | 32 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 29 | 0 | 0 | 0 |
| /infrastructure/ | 372 | 400 | 24 | 81 | 0 | 0 | 180 | 0 | 0 | 1 | 0 | 0 | 4 | 8 | 106 | 20 | 53 | 0 |
| /input-device-capabilities/ | 6 | 6 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 |
| /input-events/ | 31 | 38 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 27 | 0 | 0 | 0 |
| /installedapp/ | 5 | 5 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /interfaces/ | 364 | 364 | 0 | 0 | 0 | 0 | 364 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /intersection-observer/ | 197 | 197 | 1 | 1 | 0 | 0 | 29 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 164 | 0 | 1 | 0 |
| /intervention-reporting/ | 2 | 3 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /is-input-pending/ | 18 | 18 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 |
| /jpegxl/ | 214 | 214 | 54 | 51 | 0 | 0 | 146 | 0 | 0 | 0 | 0 | 3 | 2 | 0 | 12 | 0 | 51 | 0 |
| /js-self-profiling/ | 48 | 48 | 0 | 0 | 0 | 0 | 20 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 28 | 0 | 0 | 0 |
| /js/ | 32 | 41 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 26 | 0 | 0 | 0 |
| /keyboard-lock/ | 10 | 10 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 |
| /keyboard-map/ | 12 | 12 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 |
| /largest-contentful-paint/ | 83 | 83 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 75 | 0 | 0 | 0 |
| /layout-instability/ | 88 | 88 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 83 | 0 | 0 | 0 |
| /loading/ | 118 | 118 | 0 | 0 | 0 | 0 | 65 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 53 | 0 | 0 | 0 |
| /long-animation-frame/ | 91 | 91 | 0 | 0 | 0 | 0 | 34 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 57 | 0 | 0 | 0 |
| /longtask-timing/ | 31 | 31 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 22 | 0 | 0 | 0 |
| /magnetometer/ | 16 | 16 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 10 | 0 | 0 | 0 |
| /managed/ | 4 | 4 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /mathml-aam/ | 5 | 5 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /mathml/ | 928 | 934 | 253 | 285 | 18 | 0 | 299 | 0 | 0 | 0 | 0 | 0 | 126 | 0 | 218 | 0 | 285 | 0 |
| /measure-memory/ | 51 | 51 | 0 | 0 | 0 | 0 | 35 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 16 | 0 | 0 | 0 |
| /media-capabilities/ | 10 | 15 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 |
| /media-playback-quality/ | 3 | 3 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /media-source/ | 187 | 188 | 1 | 1 | 0 | 0 | 89 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 97 | 0 | 1 | 0 |
| /media/ | 40 | 40 | 0 | 0 | 0 | 0 | 40 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /mediacapture-extensions/ | 16 | 16 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 13 | 0 | 0 | 0 |
| /mediacapture-fromelement/ | 14 | 14 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 |
| /mediacapture-handle/ | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /mediacapture-image/ | 26 | 26 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 23 | 0 | 0 | 0 |
| /mediacapture-insertable-streams/ | 28 | 28 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 20 | 0 | 0 | 0 |
| /mediacapture-record/ | 26 | 125 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 21 | 0 | 0 | 0 |
| /mediacapture-region/ | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /mediacapture-streams/ | 77 | 77 | 0 | 0 | 0 | 0 | 15 | 1 | 0 | 0 | 0 | 0 | 1 | 0 | 60 | 0 | 0 | 0 |
| /mediasession/ | 14 | 14 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 |
| /merchant-validation/ | 5 | 5 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /mimesniff/ | 34 | 35 | 0 | 0 | 0 | 0 | 28 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 |
| /mixed-content/ | 533 | 533 | 0 | 0 | 0 | 0 | 144 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 389 | 0 | 0 | 0 |
| /mst-content-hint/ | 5 | 5 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /nav-tracking-mitigations/ | 10 | 10 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /navigation-api/ | 547 | 588 | 0 | 0 | 0 | 0 | 50 | 1 | 0 | 0 | 0 | 0 | 3 | 0 | 493 | 0 | 0 | 0 |
| /navigation-timing/ | 87 | 87 | 0 | 0 | 0 | 0 | 25 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 62 | 0 | 0 | 0 |
| /netinfo/ | 4 | 5 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /network-error-logging/ | 29 | 29 | 0 | 0 | 0 | 0 | 17 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 0 | 0 |
| /notifications/ | 57 | 61 | 0 | 0 | 0 | 0 | 19 | 11 | 0 | 0 | 0 | 0 | 2 | 0 | 25 | 0 | 0 | 0 |
| /old-tests/ | 20 | 20 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 |
| /orientation-event/ | 42 | 42 | 0 | 0 | 0 | 0 | 3 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 29 | 0 | 0 | 0 |
| /orientation-sensor/ | 26 | 26 | 0 | 0 | 0 | 0 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 16 | 0 | 0 | 0 |
| /page-lifecycle/ | 16 | 16 | 1 | 1 | 0 | 0 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 1 | 0 |
| /page-visibility/ | 23 | 23 | 0 | 0 | 0 | 0 | 10 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 11 | 0 | 0 | 0 |
| /paint-timing/ | 67 | 67 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 59 | 0 | 0 | 0 |
| /payment-method-basic-card/ | 7 | 7 | 0 | 0 | 0 | 0 | 1 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /payment-method-id/ | 3 | 3 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /payment-method-manifest/ | 19 | 19 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 11 | 0 | 0 | 0 |
| /payment-request/ | 76 | 76 | 0 | 0 | 0 | 0 | 8 | 35 | 0 | 0 | 0 | 0 | 0 | 0 | 33 | 0 | 0 | 0 |
| /performance-timeline/ | 72 | 95 | 0 | 0 | 0 | 0 | 19 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 53 | 0 | 0 | 0 |
| /periodic-background-sync/ | 5 | 6 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /permissions-policy/ | 261 | 267 | 1 | 1 | 0 | 0 | 136 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 119 | 0 | 1 | 0 |
| /permissions-request/ | 2 | 3 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /permissions-revoke/ | 2 | 3 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /permissions/ | 20 | 24 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 |
| /picture-in-picture/ | 24 | 24 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 18 | 0 | 0 | 0 |
| /png/ | 548 | 548 | 42 | 61 | 0 | 0 | 475 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 61 | 0 |
| /pointerevents/ | 218 | 292 | 0 | 0 | 0 | 0 | 21 | 8 | 0 | 0 | 0 | 0 | 1 | 0 | 188 | 0 | 0 | 0 |
| /pointerlock/ | 29 | 30 | 0 | 0 | 0 | 0 | 3 | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 19 | 0 | 0 | 0 |
| /preload/ | 140 | 155 | 1 | 1 | 0 | 0 | 65 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 73 | 0 | 1 | 0 |
| /presentation-api/ | 61 | 61 | 0 | 0 | 0 | 0 | 24 | 24 | 0 | 0 | 0 | 0 | 0 | 0 | 13 | 0 | 0 | 0 |
| /print/ | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 |
| /private-click-measurement/ | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /proximity/ | 5 | 5 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /push-api/ | 25 | 32 | 0 | 0 | 0 | 0 | 14 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 11 | 0 | 0 | 0 |
| /quirks/ | 82 | 82 | 21 | 36 | 0 | 0 | 23 | 1 | 0 | 0 | 0 | 0 | 3 | 0 | 19 | 0 | 36 | 0 |
| /referrer-policy/ | 1865 | 1865 | 0 | 1 | 0 | 0 | 382 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1482 | 0 | 1 | 0 |
| /remote-playback/ | 23 | 23 | 0 | 0 | 0 | 0 | 5 | 9 | 0 | 0 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 |
| /reporting/ | 65 | 69 | 0 | 0 | 0 | 0 | 35 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 30 | 0 | 0 | 0 |
| /requestidlecallback/ | 26 | 26 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 21 | 0 | 0 | 0 |
| /resize-observer/ | 51 | 51 | 3 | 3 | 1 | 0 | 11 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 36 | 0 | 3 | 0 |
| /resource-timing/ | 303 | 322 | 0 | 0 | 0 | 0 | 146 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 157 | 0 | 0 | 0 |
| /resources/ | 175 | 175 | 0 | 0 | 0 | 0 | 175 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /sanitizer-api/ | 63 | 65 | 0 | 0 | 0 | 0 | 14 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 49 | 0 | 0 | 0 |
| /savedata/ | 3 | 4 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /scheduler/ | 43 | 122 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 39 | 0 | 0 | 0 |
| /screen-capture/ | 18 | 18 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 |
| /screen-details/ | 5 | 5 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 |
| /screen-orientation/ | 23 | 23 | 0 | 0 | 0 | 0 | 7 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 |
| /screen-wake-lock/ | 25 | 26 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 18 | 0 | 0 | 0 |
| /scroll-animations/ | 325 | 325 | 23 | 37 | 0 | 0 | 30 | 0 | 0 | 0 | 0 | 0 | 23 | 4 | 234 | 0 | 33 | 1 |
| /scroll-performance-timing/ | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /scroll-to-text-fragment/ | 66 | 78 | 1 | 1 | 0 | 0 | 39 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 26 | 0 | 1 | 0 |
| /secure-contexts/ | 28 | 28 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 13 | 0 | 0 | 0 |
| /secure-payment-confirmation/ | 28 | 28 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 20 | 0 | 0 | 0 |
| /selection/ | 224 | 269 | 15 | 20 | 0 | 0 | 27 | 1 | 0 | 0 | 0 | 0 | 39 | 1 | 137 | 0 | 19 | 0 |
| /serial/ | 24 | 25 | 0 | 0 | 0 | 0 | 10 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 |
| /server-timing/ | 193 | 194 | 0 | 0 | 0 | 0 | 184 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 |
| /service-workers/ | 807 | 844 | 0 | 1 | 0 | 0 | 501 | 5 | 0 | 0 | 0 | 0 | 3 | 0 | 297 | 0 | 1 | 0 |
| /shadow-dom/ | 492 | 492 | 23 | 28 | 2 | 0 | 52 | 0 | 0 | 0 | 0 | 0 | 45 | 0 | 367 | 0 | 28 | 0 |
| /shape-detection/ | 67 | 70 | 0 | 0 | 0 | 0 | 42 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 25 | 0 | 0 | 0 |
| /signed-exchange/ | 129 | 129 | 0 | 0 | 0 | 0 | 69 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 60 | 0 | 0 | 0 |
| /soft-navigation-heuristics/ | 107 | 107 | 0 | 0 | 0 | 0 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 96 | 0 | 0 | 0 |
| /speculation-rules/ | 432 | 769 | 0 | 0 | 0 | 0 | 218 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 214 | 0 | 0 | 0 |
| /speech-api/ | 29 | 29 | 0 | 0 | 0 | 0 | 3 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 18 | 0 | 0 | 0 |
| /storage-access-api/ | 80 | 80 | 0 | 0 | 0 | 0 | 38 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 42 | 0 | 0 | 0 |
| /storage/ | 43 | 74 | 0 | 0 | 0 | 0 | 14 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 28 | 0 | 0 | 0 |
| /streams/ | 133 | 350 | 0 | 0 | 0 | 0 | 30 | 0 | 0 | 0 | 0 | 0 | 12 | 0 | 91 | 0 | 0 | 0 |
| /subapps/ | 11 | 11 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 |
| /subresource-integrity/ | 49 | 62 | 0 | 0 | 0 | 0 | 23 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 26 | 0 | 0 | 0 |
| /svg-aam/ | 8 | 8 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 |
| /svg/ | 2731 | 2731 | 362 | 373 | 818 | 0 | 1169 | 514 | 0 | 0 | 0 | 1 | 57 | 8 | 613 | 0 | 366 | 3 |
| /third_party/ | 54190 | 54190 | 325 | 0 | 0 | 0 | 319 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 53871 | 0 | 0 |
| /timing-entrytypes-registry/ | 4 | 5 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /tools/ | 2884 | 2884 | 29 | 0 | 0 | 0 | 2884 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /touch-events/ | 21 | 21 | 0 | 0 | 0 | 0 | 4 | 1 | 0 | 0 | 0 | 0 | 1 | 0 | 15 | 0 | 0 | 0 |
| /trust-tokens/ | 5 | 5 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 |
| /trusted-types/ | 348 | 362 | 1 | 1 | 2 | 0 | 111 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 235 | 0 | 1 | 0 |
| /ua-client-hints/ | 4 | 6 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /uievents/ | 152 | 157 | 0 | 0 | 1 | 0 | 75 | 6 | 0 | 0 | 0 | 0 | 1 | 0 | 70 | 0 | 0 | 0 |
| /upgrade-insecure-requests/ | 253 | 253 | 0 | 0 | 0 | 0 | 58 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 195 | 0 | 0 | 0 |
| /url/ | 50 | 94 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 35 | 0 | 0 | 0 |
| /urlpattern/ | 17 | 38 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 9 | 0 | 0 | 0 |
| /user-timing/ | 43 | 66 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 38 | 0 | 0 | 0 |
| /vibration/ | 16 | 16 | 0 | 0 | 0 | 0 | 2 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /video-rvfc/ | 11 | 11 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 |
| /viewport-segments/ | 6 | 6 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 |
| /viewport/ | 3 | 3 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /virtual-keyboard/ | 9 | 9 | 0 | 0 | 0 | 0 | 4 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 |
| /visual-viewport/ | 35 | 35 | 0 | 0 | 0 | 0 | 4 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 21 | 0 | 0 | 0 |
| /wai-aria/ | 279 | 279 | 0 | 0 | 0 | 0 | 8 | 233 | 0 | 0 | 0 | 0 | 0 | 0 | 38 | 0 | 0 | 0 |
| /wasm/ | 890 | 1108 | 18 | 0 | 0 | 0 | 459 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 431 | 0 | 0 | 0 |
| /web-animations/ | 247 | 247 | 18 | 18 | 0 | 0 | 32 | 0 | 0 | 0 | 0 | 0 | 46 | 0 | 145 | 0 | 18 | 6 |
| /web-based-payment-handler/ | 39 | 42 | 0 | 0 | 0 | 0 | 23 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 10 | 0 | 0 | 0 |
| /web-bundle/ | 118 | 118 | 0 | 0 | 0 | 0 | 89 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 29 | 0 | 0 | 0 |
| /web-extensions/ | 22 | 22 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 |
| /web-install/ | 8 | 8 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /web-locks/ | 48 | 104 | 0 | 0 | 0 | 0 | 13 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 30 | 0 | 0 | 0 |
| /web-monetization/ | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /web-nfc/ | 20 | 20 | 0 | 0 | 0 | 0 | 5 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 11 | 0 | 0 | 0 |
| /web-otp/ | 3 | 3 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /web-share/ | 36 | 36 | 0 | 0 | 0 | 0 | 6 | 15 | 0 | 0 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 |
| /webaudio/ | 442 | 487 | 0 | 0 | 0 | 0 | 124 | 0 | 0 | 0 | 0 | 0 | 9 | 0 | 309 | 0 | 0 | 0 |
| /webauthn/ | 63 | 63 | 0 | 0 | 0 | 0 | 6 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 56 | 0 | 0 | 0 |
| /webcodecs/ | 172 | 439 | 0 | 0 | 0 | 0 | 74 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 94 | 0 | 0 | 0 |
| /webdriver/ | 1047 | 1047 | 0 | 0 | 0 | 0 | 333 | 0 | 0 | 713 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /webgl/ | 34 | 35 | 1 | 2 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 26 | 0 | 2 | 0 |
| /webgpu/ | 4 | 4 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| /webhid/ | 11 | 12 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /webidl/ | 53 | 70 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 46 | 0 | 0 | 0 |
| /webmcp/ | 102 | 102 | 0 | 0 | 0 | 0 | 11 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 86 | 0 | 0 | 0 |
| /webmessaging/ | 177 | 209 | 0 | 0 | 0 | 0 | 35 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 142 | 0 | 0 | 0 |
| /webmidi/ | 3 | 3 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /webnn/ | 212 | 640 | 0 | 0 | 0 | 0 | 15 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 197 | 0 | 0 | 0 |
| /webrtc-encoded-transform/ | 71 | 72 | 0 | 0 | 0 | 0 | 29 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 42 | 0 | 0 | 0 |
| /webrtc-extensions/ | 17 | 17 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 14 | 0 | 0 | 0 |
| /webrtc-ice/ | 3 | 3 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 |
| /webrtc-identity/ | 6 | 6 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 |
| /webrtc-priority/ | 3 | 3 | 0 | 0 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 |
| /webrtc-stats/ | 14 | 14 | 0 | 0 | 0 | 0 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 11 | 0 | 0 | 0 |
| /webrtc-svc/ | 7 | 7 | 0 | 0 | 0 | 0 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 5 | 0 | 0 | 0 |
| /webrtc/ | 273 | 307 | 0 | 0 | 0 | 0 | 36 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 237 | 0 | 0 | 0 |
| /websockets/ | 272 | 1092 | 0 | 0 | 0 | 0 | 56 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 216 | 0 | 0 | 0 |
| /webstorage/ | 86 | 88 | 0 | 0 | 0 | 0 | 29 | 2 | 0 | 0 | 0 | 0 | 0 | 0 | 55 | 0 | 0 | 0 |
| /webtransport/ | 69 | 177 | 0 | 0 | 0 | 0 | 22 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 46 | 0 | 0 | 0 |
| /webusb/ | 52 | 69 | 0 | 0 | 0 | 0 | 15 | 5 | 0 | 0 | 0 | 0 | 0 | 0 | 32 | 0 | 0 | 0 |
| /webvtt/ | 839 | 839 | 255 | 254 | 0 | 0 | 510 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 75 | 0 | 254 | 0 |
| /webxr/ | 219 | 219 | 0 | 0 | 0 | 0 | 35 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 184 | 0 | 0 | 0 |
| /window-management/ | 10 | 10 | 0 | 0 | 0 | 0 | 4 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 6 | 0 | 0 | 0 |
| /workers/ | 621 | 661 | 0 | 0 | 1 | 0 | 318 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 303 | 0 | 0 | 0 |
| /worklets/ | 57 | 58 | 0 | 0 | 0 | 0 | 36 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 21 | 0 | 0 | 0 |
| /x-frame-options/ | 15 | 15 | 0 | 0 | 0 | 0 | 8 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 7 | 0 | 0 | 0 |
| /xhr/ | 460 | 572 | 0 | 0 | 0 | 0 | 122 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 335 | 0 | 0 | 0 |
| /xml/ | 76 | 76 | 4 | 3 | 4 | 0 | 39 | 0 | 0 | 0 | 0 | 0 | 17 | 0 | 16 | 0 | 3 | 1 |
| TOTAL | 170940 | 179026 | 16038 | 30905 | 5318 | 1753 | 42615 | 3047 | 0 | 714 | 301 | 2714 | 2232 | 461 | 33530 | 53891 | 29338 | 2097 |
| selection /css/CSS2/borders/\* | 841 | 841 | 78 | 506 | 21 | 506 | 79 | 0 | 0 | 0 | 0 | 255 | 0 | 0 | 1 | 0 | 506 | 0 |
| selection /css/CSS2/box/\* | 32 | 32 | 15 | 19 | 0 | 17 | 15 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 17 | 0 |
| selection /css/CSS2/margin-padding-clear/{margin,padding}-\* | 857 | 857 | 117 | 683 | 45 | 683 | 117 | 1 | 0 | 0 | 0 | 56 | 0 | 0 | 0 | 0 | 683 | 0 |
| selection /css/CSS2/normal-flow/{width,height,min-width,min-height,max-width,max-height}-\* | 591 | 591 | 41 | 514 | 8 | 514 | 41 | 0 | 0 | 0 | 0 | 36 | 0 | 0 | 0 | 0 | 514 | 0 |
| selection /css/css-sizing/box-sizing-\* | 20 | 20 | 10 | 10 | 0 | 10 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 10 | 0 |
| selection /css/css-ui/box-sizing-\* | 24 | 24 | 0 | 23 | 0 | 23 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 23 | 0 |

<!-- END measured results -->

## Ten largest failure and unsupported families

The filenames group outcomes for triage. We inspected three Vulkan test/reference/difference sets in each family, alongside their sources. Candidate counts can overlap. M and L estimate a medium or large implementation for one Codex run.

1. **`border-*-applies-to-*` (90; L).** Of 88 pixel failures, 80 declare a table display type in their CSS. The two other non-passes stop at the XHTML tree and entity checks. In `border-applies-to-001.xht`, two rows of two cells produce a tall outline where the reference has a square. In `border-left-color-applies-to-014.xht`, the inline-table's left rule is roughly twice the reference height. In `border-top-width-applies-to-014.xht`, the black square has the reference size but a displaced origin. The table roles currently map to block/inline-block layout. Row and cell placement, inline table sizing and collapsed border ownership are the first candidates for the 80 table-dependent cases. Likely files are `crates/lhtml-layout/src/{box_tree,flow}.rs`, `crates/lhtml-css/src/properties.rs` and `crates/lhtml-paint/src/lib.rs`.

2. **`margin-right-*` (41 pixel failures; L).** Thirty-five tests float their wrapper. In `margin-right-004.xht`, the adjoining strips appear at the right of the viewport while the reference places them at the left. A zero margin cannot correct the normal-flow width of a wrapper that should be a shrink-to-fit float. In `margin-right-applies-to-015.xht`, the table caption sits in a floated wrapper and the strip pair is displaced in the same direction. Six tests specify RTL direction and use relatively positioned references. In `margin-right-101.xht`, the orange strip overlaps the blue strip, and the reference's horizontal offset is also absent. Start with float placement and sizing for the 35 candidates, then handle RTL overconstraint and relative offsets. Likely files are `crates/lhtml-css/src/properties.rs` and `crates/lhtml-layout/src/{box_tree,flow}.rs`.

3. **`padding-right-*` (41 pixel failures; L).** Thirty-six failing tests use floats. In `padding-right-001.xht` and `padding-right-056.xht`, the blue and orange lines touch as intended for invalid negative padding, but they are at the far right of the viewport. Both use nested left floats, and the reference uses a 5 px block. In `padding-right-applies-to-015.xht`, an un-floated table caption has the intended separation but places the pair at the far right. Float sizing/placement and table/caption intrinsic width have concrete candidates here. Ten failing tests declare a table display type, overlapping the float group. Likely files are `crates/lhtml-css/src/properties.rs` and `crates/lhtml-layout/src/{box_tree,flow}.rs`.

4. **`max-height-*` (29 pixel failures; M for each sampled mechanism).** Twenty failing sources use relative positioning. In `max-height-058.xht`, a red rectangle of the capped height remains above the black rectangle because the second rectangle's relative bottom offset is absent. Seven failing references use top-aligned inline images. In `max-height-003.xht`, both horizontal lines are one pixel high, but their y coordinates differ. The reference uses `vertical-align: top` and inline layout currently baseline-aligns all atomic inlines. In `max-height-separates-margin.html`, a gap divides the expected green square where a child bottom margin meets a capped parent. Relative offsets, vertical alignment of replaced elements, and margin collapse at a height constraint are distinct fixes. Likely files are `crates/lhtml-css/src/properties.rs` and `crates/lhtml-layout/src/{inline,flow}.rs`. Source-pattern counts identify candidates for a rerun, not proven fixes.

5. **`min-height-*`, 29 fail.** In `min-height-003.xht` both images have a 1px line. The block paints at y=48 and the reference PNG at y=60. The reference requests `vertical-align: top`, while `lhtml-layout/src/inline.rs` puts the atomic inline on the baseline. The 003, 091 and 103 cases share that reference (M, vertical alignment in CSS and inline layout). In 058 the actual has a red band above a black band of the requested height. The test uses `position: relative; bottom: 1in` to overlay the black band. Nineteen failing documents in this family use relative positioning, including fifteen that also use absolute positioning (L, `lhtml-css/src/properties.rs`, `lhtml-layout/src/flow.rs` and paint). In `min-height-separates-margin.html` the green rectangle is 109px tall against 100px. The 49px child has a 10px bottom margin under a parent with a 50px minimum. Inspect the final child margin and minimum-height clamp in `flow.rs` (M, one demonstrated case). These sets indicate prerequisites and overlap.

6. **`box-sizing-*`, 8 fail, 19 unsupported.** In `css-ui/box-sizing-001.html` the green square appears below the red square. In 026 the 100px green border box appears immediately below a red square of the same size. Both tests use an absolutely positioned negative-z-index underlay. Out-of-flow positioning and painting order would address this geometry in 001, 003, 005 and 026 (L, CSS, block layout and paint). In `css-sizing/box-sizing-content-box-002.xht` the actual has two short, full-width strips. The reference has narrower, taller blocks. The two pages differ in percentage-minus-length `calc()` dimensions versus fixed 140px × 90px dimensions. Implementing mixed percentage/length computation could align this pair (M, CSS values and layout). Both renders also stack the authored floats. Separately, 007–025 each reference SVG image assets and record `unsupported:image-format`. SVG image decoding and intrinsic dimension/ratio handling would unblock 19 comparisons (L, `lhtml-image`, replaced sizing in `lhtml-layout/src/flow.rs`). Final pass counts require a rerun.

7. **`margin-bottom-*`, 26 fail.** In 007 the actual has black bars at y=48–52 and 149–153, separated by the requested 96px. The reference bars touch at y=48–57 because its second block's relative top offset is ignored. Thirteen failing IDs (007/008, 019/020, 031/032, 043/044, 055/056, 067/068, 113) share this reference-positioning dependency (M, relative offsets in CSS, layout and paint). In 104 the red indicator remains visible under the black border. This test and 103 combine a 50% bottom margin with an absolutely positioned indicator, a negative top margin and a relatively offset reference (L, out-of-flow placement plus margin interaction). In `margin-bottom-applies-to-015.xht` both images have the 50px gap. The actual orange line is only 200px wide and sits 200px below the reference line. The test sets both width and height on a table caption while its reference uses full-width bars. Ten of the eleven failing applies-to cases use CSS table display types. Check their reference geometry and table formatting independently before attributing them to margin calculations (L, `lhtml-css/src/properties.rs`, `lhtml-layout/src/{box_tree,flow}.rs`).

8. **`margin-collapse-*` (8 fail, 17 unsupported).** In `004` the orange and blue bars have the expected order, but both are 20 px higher than in the reference. The reference requests `position:relative; bottom:20px`. Implementing that offset is a candidate fix for this comparison. In `041` a red block and two separated green strips should overlap into one green square. In `104` the red control stays visible where a float should paint green. Float placement, clearance and the float's independent margin formatting context are candidates for `039`, `041` and `104`. Sixteen other rows stop at differing XML/HTML trees and one at an inset border. Likely files and effort are `lhtml-css/src/properties.rs`, `lhtml-layout/src/flow.rs`, `lhtml-paint/src/lib.rs`. M for the relative offset, L for floats and clearance.

9. **`max-width-*` (24 fail).** In `006` and `094` both squares measure 96 px wide. Only the second square moves, from y=164 in the test to y=167 in the shared image reference. The reference requests `vertical-align:top` for inline images. Layout currently puts every item on the baseline, leaving descent below the first image. Twelve failures against `max-width-006-ref.xht` have byte-identical 576-pixel diffs. Top alignment is a candidate fix for all twelve. In `percentage-002`, the absolutely positioned parent with two 120 px insets should have zero used width. The test instead paints a 100×96 red rectangle. Likely files and effort are `lhtml-css/src/properties.rs`, `lhtml-layout/src/inline.rs` (M for inline image alignment), `lhtml-layout/src/flow.rs` (L for absolute positioning).

10. **`min-width-*` (24 fail).** `006` and `094` reach the requested minimum width. Their two-square images show the same 3 px displacement in the second reference square. Twelve failures using the same reference have exactly the same diff PNG as the twelve max-width cases. The inline alignment fix would target 24 observed comparisons across these two families. `percentage-002` paints a 200×96 red rectangle from a 200% minimum instead of resolving against a zero-width absolutely positioned parent. Likely files and effort are `lhtml-css/src/properties.rs`, `lhtml-layout/src/inline.rs` (M, shared fix), `lhtml-layout/src/flow.rs` (L for the percentage case).

The first focused layout candidate is top alignment for inline replaced elements. Two groups of twelve width tests share the same 576-pixel displacement, and both height families contain related image references. These cases give the change a small, identifiable rerun set. Floats and table layout account for more candidate comparisons and need broader work.
