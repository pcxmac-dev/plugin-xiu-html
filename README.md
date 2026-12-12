# plugin-xiu-html

Liminal's own HTML engine, in Rust: a document, a viewport and a resource resolver in; a **display list** and the
document's size out. Terminal XIU (Liminal Xiu) draws the display list with its own wgpu renderer, natively and in
WASM, and the apps' pages are the engine's first inputs, beside WPT's box-model reftests. It is the HTML renderer
plug-in of [O14](#plan), written as our own engine ([D13](#plan)) and on the 1.0 path since [D19](#plan).

Version 0.4.2 supports host-driven resource loading, partial paints, six Rust-owned login elements, parser arena
budgets and diagnostics, linear-time depth limiting with an indexed open-element stack, fragment contexts (table and
template modes and form context), budget-bounded local file and `data:` decoding, and checked HTML export
(`lhtml_parse::CheckedHtml`). The CLI can render the login demo locally. The element contracts and the parity checks
for all 44 authored scripts are in [ELEMENTS.md](ELEMENTS.md). Engine interfaces and known limitations are in
[DESIGN.md](DESIGN.md) and [GAPS.md](GAPS.md).

This is pcxmac-dev/plugin-xiu-html ([D19](#plan)), a Terminal XIU plug-in: `plugin-xiu-*` is the login app's
plug-in family. The engine's crates are named `lhtml-*`, and its command-line tool is `xiu-html`. It has no plug-in
surface yet (a node interface, declared needs, API tabs, residency): [T31](#plan) defines it.

## Scope

[Offline WPT box-model results](WPT.md). There is no general HTML5 or CSS claim. Each line below claims only what its tests show.

The 0.4.2 feature set includes:

- HTML from 2.0 to the Living Standard through one WHATWG parser; the DOCTYPE picks quirks, limited-quirks or
  no-quirks mode ([D13](#plan)). Encoding sniffing (BOM, transport, the `<meta>` prescan, and "change the encoding"
  for a later `<meta>`) is complete; the tokenizer and tree builder handle well-formed pages, documents and fragments
  (including table and template modes, foster parenting and active formatting), enforce depth limits (`MAX_TREE_DEPTH`) with an
  indexed open-element stack and configurable arena node and text budgets (`TreeLimits`), and provide checked
  round-trip HTML export (`CheckedHtml`). The [parser conformance report](CONFORMANCE.md) records measured coverage,
  the corpus used and the remaining tree-construction and tokenizer gaps.
- CSS: syntax, selectors, the cascade (origins, importance, specificity, inheritance), custom properties and
  `var()`, `@media`, `@import`, the HTML standard's UA style sheet and its presentational hints. Properties: display,
  the box model, borders and their radii, colours, fonts, `text-align`, `white-space`, `visibility`, `opacity`.
- Layout includes normal flow, margin collapsing, line breaking, image sizing, floats, positioning and
  explicit table grids. [Layout and text](CONFORMANCE.md#layout-and-text) lists the limits.
- Paint: a versioned display list in CSS 2.1 Appendix E's painting order, as JSON or a compact binary form; format
  0.1 is frozen (it only grows by appending), with fixtures every later reader must read.
- Text over cosmic-text 0.19, Xiu's text stack, so natively the engine and Xiu use one set of fonts (Xiu's browser
  build ships none yet: see DESIGN.md).
- Resources only through a resolver: local files inside one folder, streaming `data:` URLs, per-load and per-reply
  byte budgets, and no network by default.
- `xiu-html`, a command-line tool that dumps every stage and rasterizes a display list to PNG (a test tool).

Open items include table spans, flex and grid layout, scrolling, transforms, bidi reordering,
`justify`, list markers, forms, SVG, image decoding beyond PNG and web fonts. There is no script engine, and there will
not be one ([D13](#plan)).

## Crates

| Crate | Owns |
| --- | --- |
| `lhtml-dom` | The document tree: nodes, elements and attributes, the quirks mode, the html5lib-tests dump. |
| `lhtml-parse` | Bytes to a document: encoding sniffing, the tokenizer, tree construction, the quirks mode from the DOCTYPE. |
| `lhtml-conformance` | Offline tree, token and parse-error comparisons against original fixtures and a supplied html5lib-tests checkout. |
| `lhtml-css` | CSS syntax, selectors, values, the property registry, style sheets, media queries, the UA sheet, presentational hints, the cascade. |
| `lhtml-text` | The text interface: fonts, matching, shaping, metrics, glyph images, line breaks, bidi; over cosmic-text, and a fixed-metrics system for tests. |
| `lhtml-image` | Image formats sniffed, natural sizes read from headers, PNG decoded. |
| `lhtml-layout` | The box tree, block and inline layout, the fragment tree. |
| `lhtml-display-list` | The display list format: items, font and image tables, versions, JSON and binary forms, validation. Xiu depends on this crate alone. |
| `lhtml-paint` | Fragments to a display list in painting order. |
| `lhtml-resource` | The resolver interface, the policy hook (network denied by default), local files, memory, `data:` URLs. |
| `lhtml-engine` | The pipeline: load, style, layout, paint; a document kept between renders and relaid out for a new viewport. |
| `lhtml-cli` | `xiu-html`: the dumps and the test rasterizer (tiny-skia), as a library and a binary. |

## The command-line tool

```
cargo run -p lhtml-cli -- render page.html --width 800 --height 600 -o page.png
cargo run -p lhtml-cli -- dom page.html          # the DOM, html5lib-tests format
cargo run -p lhtml-cli -- styles page.html       # computed values that differ from the initial ones
cargo run -p lhtml-cli -- boxes page.html        # the box tree
cargo run -p lhtml-cli -- fragments page.html    # positions after layout
cargo run -p lhtml-cli -- display-list page.html # the display list, JSON
cargo run -p lhtml-cli -- diagnostics page.html  # encoding, quirks mode, what was not found or not supported
cargo run -p lhtml-cli -- raster list.json -o list.png
```

It reads the page and what it names inside the page's own folder (or `--root`), never the network. `--fixed-font`
draws every glyph as a 1em box, as WPT's Ahem font does, for results that do not depend on the machine's fonts.

## Build and test

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p lhtml-text -p lhtml-layout -p lhtml-paint -p lhtml-engine --no-default-features --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo clippy --target wasm32-unknown-unknown --locked --workspace --exclude lhtml-cli -- -D warnings
cargo build --target wasm32-unknown-unknown --locked --workspace --exclude lhtml-cli
```

The oldest Rust is 1.89 (`rust-version` in Cargo.toml: cosmic-text 0.19's floor, the same as Xiu's). CI runs the
first five on Linux and Windows (and clippy without default features), checks and builds every crate but the CLI for
`wasm32-unknown-unknown`, and checks the workspace with the Rust that `rust-version` names; that job is the only check
of 1.89, since no 1.89 toolchain is installed where the scaffold was written. The tests start no process, open no
window and reach no network; the ones that use the machine's fonts check only what holds for any font, and skip what
a machine lacks (Bahnschrift, a static regular sans-serif face).

## Plan

The decisions and tasks named here are the project plan's (`liminal-project-plan.md`, with the week's manifest in
`planning/2026-12-07.md`, both kept outside the repositories):

- **D12** (2026-12-02): the Terminal XIU baseline is adopted; it becomes O14, with tasks T31 to T35.
- **D13** (2026-12-02): Liminal writes its own HTML engine. One WHATWG parser for every HTML version, the DOCTYPE
  choosing the mode; the HTML standard's Rendering section for the UA sheet and presentational hints; CSS added as the
  tests call for it; no script engine; every crate from outside behind an interface of ours; a GAPS list kept.
- **D19** (2026-12-03): Xiu renders the apps' HTML with O14's renderer, and the move off JavaScript goes through it.
  The renderer sends a display list; Xiu draws it with wgpu, natively and in WASM, and over Liminal Net. The apps'
  pages are its first inputs. It is a Terminal XIU plug-in (repository pcxmac-dev/plugin-xiu-html).
- **O14**: documents in Xiu's 3D workspace, the HTML renderer plug-in. **T31**: map Xiu's plug-in and graphics
  interfaces. **T32**: the direct rendering path, local files first (this scaffold). **T33**: the demonstration page.
  **T34**: [offline WPT inventory and measured box-model reftests](WPT.md). **T35**: keeping WPT current per minor version.

## Licence

0BSD (the BSD Zero Clause License, [LICENSE](LICENSE)): no conditions. What this repository's code asks of
you, the WHATWG text copied into three source files, and the dependencies' licences are in
[LICENSE.md](LICENSE.md).
