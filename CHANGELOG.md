# Changelog

## 0.1.0 (2026-12-03)

The scaffold (O14·T32; D13, D19): every stage of the engine behind its interface, rendering a simple page end to end.
Its crates, each with what it owns and must not do in its documentation:

- `lhtml-dom`: the document tree, its quirks mode, and the html5lib-tests dump.
- `lhtml-parse`: the WHATWG parser's interfaces (every tokenizer state, insertion mode and named parse error);
  encoding sniffing (BOM, transport, the `<meta>` prescan, windows-1252 by default) and the DOCTYPE's quirks mode
  complete; a tokenizer and tree builder for well-formed pages, to be completed against html5lib-tests.
- `lhtml-css`: syntax, selectors, values, a registry of 43 longhands and their shorthands, custom properties and
  `var()`, media queries, the HTML standard's UA style sheet and presentational hints, the cascade.
- `lhtml-text`: the text interface; `CosmicTextSystem` over cosmic-text 0.19 (Xiu's) and `FixedTextSystem` (every
  glyph a 1em box, for tests); line breaks, bidi levels, script runs and graphemes.
- `lhtml-image`: formats sniffed, natural sizes from headers (PNG, GIF, JPEG, WebP, BMP), PNG decoded.
- `lhtml-layout`: the box tree with white space processed; block layout with margin collapsing; inline layout with
  line breaking, `text-align` and per-line inline fragments; `inline-block` shrink-to-fit; replaced elements' sizes.
- `lhtml-display-list`: the display list format 0.1, JSON and binary (`LHDL` + postcard), validated on reading.
- `lhtml-paint`: fragments to a display list in CSS 2.1 Appendix E's order, the canvas background, `opacity` groups.
- `lhtml-resource`: the resolver and the policy hook, with the network denied by default; local files inside one
  folder, memory, `data:` URLs.
- `lhtml-engine`: load, style, layout and paint; `DocumentSession` and `Engine::set_viewport` (the incremental
  relayout hook); `render` in one call; diagnostics.
- `lhtml-cli`: `xiu-html`, the dumps of every stage and a tiny-skia rasterizer to PNG.

GAPS.md starts with what cosmic-text and fontdb could not take; DESIGN.md has the data flow, the display list and the
proposals for T31. CI: fmt, clippy and tests on Linux and Windows, a wasm32 check of every crate but the CLI, and the
workspace checked with Rust 1.89.
