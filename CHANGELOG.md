# Changelog

## 0.5.2 (2026-12-12)

T34c measured 1,621 passes among 1,753 pinned box-model tests on each of Windows Vulkan and GL.
The header change released 275 comparisons and raised the pass baseline from 1,174 to 1,301.
Subsequent changes recovered 320 pixel failures. Both backends retained every earlier pass.
See [WPT.md](WPT.md) for the measurement conditions and the Ahem assumption counts.

- The offline resolver accepts matching content types and simple cache directives from confined
  sidecars of at most 1 KiB each. It preserves the loader's byte charges on oversized responses.
- Layout handles explicit unspanned table grids, collapsed border conflicts, horizontal logical
  margins, split static inlines, intrinsic widths, clearing breaks and constrained image sizes.
  Definite heights are clamped before resolving child percentages.
- CSS expands the supported `font` components, single-layer image backgrounds, string content on
  static inline pseudo-elements and two-term length/percentage calculations. Painting clips
  overflowing block content and tiles admitted background images within the display-list budget.
- The fixed CLI renderer gives generic serif its own line metrics. Named Ahem still uses 1em
  square metrics. Raster image objects share the image loader and can fall back to their children.
- No new dependencies, display-list format changes or hello/login fixture changes.

## 0.5.1 (2026-12-12)

T126 bounds four ways a page can multiply work or storage. No dependencies changed.

- CSS matches each DOM element and compound pair once per search. Nested selectors share
  65,536 steps per search and all rules share 16,777,216 steps per styling pass.
- Layout limits one node to 16,384 fragments and a document to 131,072. It keeps complete
  lines and reports truncation. Render diagnostics include `SelectorsTruncated` and `LayoutTruncated`.
- CSS substitutions charge token storage and UTF-8 payloads before copying, up to 4 MiB per
  expansion and 32 MiB shared across the style map. Oversized expansions are invalid.
- Both import lists stop at 256. URLs, including `data:`, are limited to 1 MiB each. A sheet
  retains up to 8 MiB of references. URL expansion and copies share the 256 MiB load budget.

## 0.5.0 (2026-12-12)

T34 and T34b (Codex; merged and checked by Claude): an offline WPT runner and the CSS 2.2 box-model gaps it found.
WPT box-model selection at 4ab40887 (1,753 tests): 902 → 1,174 passes, identical on Vulkan and GL, no regressions.

- `lhtml-wpt`: an in-process WPT reftest runner over a pinned local checkout (`LHTML_WPT`), with a ratchet on
  `expected/css-box-model.tsv`; no network.
- G1 `vertical-align` (all keywords, lengths, percentages); line boxes align subtrees per CSS 2.2 §10.8. An
  inline-block's baseline is its last in-flow line box (§10.8.1), or its bottom margin edge when it has none or its
  overflow is not visible. This moves the login page's padded controls up by 2.6px a row: `examples/login.png`,
  the xiu_draw golden, `fixtures/login.lhdl` and their pins re-blessed together (Xiu copies them at its next bump).
- G2 `position: relative` offsets after flow, painted in tree order; percentage offsets clamped.
- G3 `position: absolute | fixed` with the static position, shrink-to-fit sharing intrinsic sizing, and stacking
  order by `z-index`.
- G4 floats: placement, `clear`, shortened adjacent lines, step-five painting, stale exclusions invalidated.
- G5 (partial): the last child's margin separates only when `min-height` binds.

## 0.4.4 (2026-12-11)

- CSS declarations resolve `ex` and `ch` from the selected font's x-height and zero advance. Each missing metric
  falls back to half an em.
- Inline layout applies `word-spacing` lengths and percentages alongside letter spacing. It supports
  `word-break: break-all | keep-all` and emergency wrapping with `overflow-wrap: break-word | anywhere`.
  Only `anywhere` counts emergency opportunities toward min-content width.
- Each shaping request carries its script and inherited content language. Cosmic-text still chooses its own
  shaping properties for each slice.
- The cascade sets explicit variation axes and automatic optical size on display-list font instances. The
  existing font table already carries these coordinates. [Text backend limits](GAPS.md).

## 0.4.3 (2026-12-11)

- The tokenizer indexes attribute names per tag and stops reading a tag's attributes when they exceed the
  remaining byte budget. The tree builder charges qualified attribute names and decoded values, including
  merged and cloned attributes.
- At the depth limit, template contents stay inert during insertion, foster parenting and selected-option
  copying. The adoption agency checks the depth of the proposed DOM subtree even when the open stack is long.
- Single-select implicit selection follows the HTML non-negative integer prefix in `size`, including values
  beyond the machine integer range.

The offline html5lib run passed 1,784 tree dumps, 7,028 token streams, 1,778 tree diagnostics and 7,028 tokenizer
diagnostics. The same six tree diagnostic cases still differ. [Corpus details](CONFORMANCE.md).

## 0.4.2 (2026-12-11)

T119 measured html5lib-tests `9329e64` offline. Counts are passes / failures / skips.

| Upstream comparison | 0.4.1 | 0.4.2 |
| --- | ---: | ---: |
| Tree dumps | 1784 / 0 / 12 | 1784 / 0 / 12 |
| Token streams | 7028 / 0 / 8 | 7028 / 0 / 8 |
| Tree diagnostics | 1490 / 294 / 12 | 1778 / 6 / 12 |
| Tokenizer diagnostics | 6883 / 145 / 8 | 7028 / 0 / 8 |

Tree diagnostics use the total from `#errors` and require a separate emission for each annotated
code in `#new-errors`. The tree builder names unacknowledged self-closing flags with the standard
error code. The tokenizer locates errors at the triggering character and emits input-stream errors
before state errors on the same character. The harness compares columns in the corpus's UTF-16
units. Six upstream tree diagnostic expectations still differ. [Evidence and cases](CONFORMANCE.md).

## 0.4.1 (2026-12-11)

T117 measured html5lib-tests `9329e64` offline. Counts are passes / failures / skips.

| Upstream comparison | 0.4.0 | 0.4.1 |
| --- | ---: | ---: |
| Tree dumps | 1784 / 0 / 12 | 1784 / 0 / 12 |
| Token streams | 7028 / 0 / 8 | 7028 / 0 / 8 |
| Tree diagnostics | 1758 / 26 / 12 | 1490 / 294 / 12 |
| Tokenizer diagnostics | 7028 / 0 / 8 | 6883 / 145 / 8 |

Tree diagnostics now include `#new-errors`. Tokenizer diagnostics compare code, line and column
in order. The ratchet identifies cases by their inputs and rejects transitions between fail and
skip in either direction. Tree dumps order attribute names by UTF-16 code units.

The parser counts each fostered character in a mixed run of pending table text, handles whitespace
after a template row, and reports duplicate attributes at the end of the attribute name. All runnable
local fixtures pass. [Per-file measurements and outstanding differences](CONFORMANCE.md).

## 0.4.0 (2026-12-11)

T116 measured the following results against html5lib-tests `9329e64`. Counts are passes / failures / skips.

| Comparison | 0.3.1 | 0.4.0 |
| --- | ---: | ---: |
| Trees | 1367 / 417 / 12 | 1784 / 0 / 12 |
| Tokens | 4974 / 2054 / 8 | 7028 / 0 / 8 |
| Tree error counts | 805 / 979 / 12 | 1758 / 26 / 12 |
| Tokenizer error counts | 4316 / 2712 / 8 | 7028 / 0 / 8 |

Documents and fragments share table and template insertion modes, including foster parenting.
Formatting end tags use the active formatting list and the adoption agency. The tokenizer recognizes
all 2,231 named reference spellings and distinguishes escaped and double-escaped script data.
Trusted export preserves representable identifiers on host-built doctypes with unrepresentable names.
Scripting-dependent cases remain skipped (D13). Per-file results are in [CONFORMANCE.md](CONFORMANCE.md).

## 0.3.1 (2026-12-11)

- T32A (T103 review follow-ups):
  - Depth cap Blink parity (R1): past `MAX_TREE_DEPTH`, `insertion_parent` takes the current element's parent before
    redirecting into a `template`'s contents. With exactly 512 elements open a new node can still nest one
    level deeper. With more than 512 open, new nodes become siblings. This changes trees compared with 0.2.0 (284d332) for inputs such as
    `<div>`x600 + `<template>`x100000 + `x`.
  - Trusted doctype name (R3): `Document::to_html` omits doctype names that fail the checked export's ASCII identifier
    rule, matching how unrepresentable doctype public and system identifiers are omitted.
  - Fragment column group tokens (R5): in `InColumnGroup`, `DOCTYPE` tokens are ignored and `<html>` start tags are
    processed as in body instead of closing the `colgroup`.
  - Tests and docs (R2, R4): added depth regression tests for repeated `<span><i></span>` at the cap, `form` and
    `template` at the cap, and templates past the cap; updated `tree_builder` and `parse_fragment` docs, `DESIGN.md`,
    and `README.md` for 0.3.1.

## 0.3.0 (2026-12-08)

- T103 adds public parser budgets and diagnostics. Hosts that construct `ParseOptions`, `TreeBuilderOptions`,
  `Parsed`, `ParsedFragment` or `Diagnostics` with struct literals must account for the new fields.
  The parser indexes its open-element stack and reports the first node or text insertion refused by an arena budget.
  Added public `Document::tree_builder_options`, `Document::set_tree_builder_options`, and
  `lhtml_dom::{TreeLimits, TreeBuilderOptions}` (re-exported by `lhtml-parse`).
- `parse_fragment` now runs the table (`InTable`, `InColumnGroup`, `InTableBody`, `InRow`, `InCell`, `InCaption`) and
  `InTemplate` insertion modes and sets the form pointer for a `form` context. Fragment trees for table parts and
  nested forms change compared with 0.2.0.
- Local file reads and inline percent/base64 decoding honor the remaining reply budget. Two-phase hosts can pass
  `Loading::reply_limit()` to `ResourceResolver::fetch_with_limit` before each fetch. `ResourceError::TooLarge`
  carries the number of payload bytes consumed. Existing `TooLarge { url, limit }` patterns without `..` no
  longer compile. Add `..` or bind `bytes_read`. Base64 input with excess padding is refused.
- The inherent `Document::to_html_checked` method was removed from `lhtml-dom`. Callers using only that crate
  must add `lhtml-parse` and import `lhtml_parse::CheckedHtml` (also re-exported by `lhtml_engine`).
  It checks text-only contexts and delimiters, then compares the reparsed document or element contents with the
  original tree. The serializer preserves doctype identifiers, leading newlines and carriage returns where representable.
  The trusted dump omits unrepresentable doctype identifiers. Checked export refuses them.

## 0.2.0 (2026-12-07)

- T32 adds a two-phase load with policy-filtered requests, out-of-order supply, partial paint and synchronous completion. Stylesheets discover nested imports and image URLs. The local CLI renders from session image bytes.
- Local file references are checked before URL normalization. The provider enforces the 64 MiB limit during reads and opens every name below its folder's handle (see the review's B1 below). The new Unix dependency is rustix. LICENSE.md records its terms and transitive dependencies.
- T25-E1 adds Rust-owned theme, tabs, API cards, badges, side details and context menus. Typed host data drives the controls. Pointer, keyboard, wheel and touch events use layout geometry. Element updates restyle the affected branch and reuse unaffected normal-flow blocks.
- Display list 0.2 appends accessibility metadata in JSON and LHDL and reads the frozen 0.1 fixtures. The local page and login demo have fixed-font PNG goldens. ELEMENTS.md catalogues the parity work for all 44 authored scripts.

### After the T32 review (2026-12-07, before landing)

The review (planning `logs/2026-12-07/T32/review.md`) found two blocking and eleven must-fix findings; each fix below
has a test that fails with the fix undone.

- B1 · Windows: the provider no longer opens a name by its full path. 0.2.0's first build held each folder while it
  opened the next name from the top, which a rename swap or a folder turned into a junction in place could escape (no
  share mode refuses the second). Every name is now opened below its parent's handle (`NtCreateFile` with a
  `RootDirectory` and `FILE_OPEN_REPARSE_POINT`), a link's target is read from its own handle and resolved as text
  inside the folder, and the walk restarts from the folder (32 links at most); Unix walks the same way with
  `readlinkat`, `statat` and `openat`. `lhtml-resource` goes from `forbid(unsafe_code)` to `deny` with one allowed
  module, `folder::nt` (hand-written bindings, no new crate; Q1, proposed). Also: an in-root `..` in a link target is
  followed on Windows as on Unix (m1); no backup intent on any open (m2); Unix never opens a FIFO or a device (m3); a
  link out answers Denied whether or not its target exists, on Unix too (m4); a folder whose name is not Unicode is
  refused instead of panicking in `fetch_relative` (m5); tests use fresh scratch folders (m21) and make their own
  junctions, so the reparse checks run on every Windows machine, not only where `LHTML_JUNCTION_ROOT` is set (M10);
  `LocalFileProvider::max_bytes()` is new.
- B2 · What a load keeps is bounded (what it asks for, after the verification below): `StyleSheet::image_references` keeps each reference once, at most
  `MAX_IMAGE_REFERENCES` (1,024); a sheet's images are discovered once, not once per `<link>` that applies it; an image
  only a style sheet names keeps no target; style sheet images have their own budget, `MAX_STYLE_IMAGES` (256), so they
  no longer spend the `img`s' 1,024 (m6); every reply counts against `MAX_LOAD_BYTES`, 256 MiB per load (Q6, m7,
  proposed); `Diagnostics::missing` keeps the first `MAX_MISSING` (1,000) and `missing_dropped` counts the rest. Also: a
  reply whose URL differs only by its fragment is accepted (m8); `data:` URLs are decoded inside `Loading` and never
  reach the host (m9); `Loading::styles_ready()` tells a host when a paint would no longer be unstyled (m19);
  `begin_with_policy` takes `&(dyn ResourcePolicy + Sync)`, so a load can move to a fetching thread (m18); an image
  that cannot be sized says whether its format was known (m20).
- Elements (M1-M5, M7, M11, m10-m14), with API changes a host sees: `ElementData::ApiCards` takes `ApiCards { title,
  empty, cards }`, `ApiCard` has `key` and `open`, and `ElementData::Icon` takes `Icon { name, letters, state,
  progress }`; `HostEvent::Fold` and `Input::Blur` are new; `Engine::set_scroll`, `Engine::close_menus`,
  `Engine::navigate` and `DocumentSession::open_menu` are new; `tab_address`, `parse_address` and `data_label` are
  public. A context menu stays on the part of the page on screen at the host's scroll offset (M1). An open menu closes
  on a scroll (unless the finger that held it is still down), a new width (a long-press menu keeps through a height
  change), a blur and `close_menus` (M2). The lm-* colours fall back to liminal.css's `--panel`, `--accent` and `--text`
  before the light defaults (M3). Tab stops are buttons, links, open menus' items and each tablist's selected tab only
  (M4). lm-icon draws named icons (`name=`; stand-in marks until the atlas, Q2) and icons.js's ten data states with
  `dataLabel`'s words as its name (M5). lm-api-cards has a title line, an empty line, the only card open at first,
  `Fold` events for the host's fold memory, and docs links for `https:` URLs only (M7). lm-tabs speaks the platform's
  address grammar: `#name` for the first tab, `#name/key` for the others, no event for the selected tab, no address
  for an unnamed lm-tabs, read back by `navigate` (M11, Q8). Theme names match exactly, as theme.js, and lm-theme draws
  nothing by default (m10). Non-finite input is dropped (m11). Up and Down no longer move along tabs, and Space no
  longer follows a link (m12). The menu button closes its own menu and opens it under itself; a menu with neither `for`
  nor `global` is no longer the whole page's context menu (m13, Q4). Tab panels have the tabpanel role and their tab's
  name, and each docs link is named for its API (m14). The demo uses `for`, an `https:` docs link and icons.js's
  `current` state; its golden is unchanged.
- After the verification (planning `logs/2026-12-07/T32/verify.md`), what a load asks for is bounded too (V1): an
  image the style sheets name is requested once, whichever and however many sheets name it (256 sheet URLs naming the
  same 256 images asked for 65,536); every reply's bytes count against `MAX_LOAD_BYTES`, kept or refused, and once it
  is spent the outstanding requests are refused unasked and `Engine::load` no longer asks its resolver
  (`Loading::is_pending` is new), so a load reads at most the budget and the reply that crossed it; supplying a reply
  no longer walks every outstanding request. A sheet keeps at most `lhtml_css::MAX_IMPORT_REFERENCES` (256, new)
  `@import`s and counts the rest in `StyleSheet::import_references_dropped` (new), and once every sheet slot is taken
  a sheet's `@import`s are counted, not discovered (V2). The synchronous load hands `data:` URLs to its resolver, whose
  policy decides (V6). `Engine::set_scroll` closes an open menu when the offset changes and no finger is down, as a
  wheel does, and returns whether one closed (V5). New tests: fetch's read limit through fetch itself, theme escaping
  with a balanced payload (V3), and `parse_link` on built reparse buffers on every Windows account (V4).
- M9 · Display list 0.2 is frozen: `fixtures/0.2/every-item.{lhdl,json}` (the 0.1 sample with a region of every role)
  and a 0.2 writer test. `validate` refuses a region whose role is not in `ROLES` (new, eleven roles), a name over
  `MAX_NAME_BYTES` (4 KiB) or names over `MAX_NAMES_BYTES` (16 MiB) together, as `ValidationError::BadRegion` (new);
  regions in a 0.1 list and region bounds out of range have tests now. The engine cuts names an author makes too long.
- M8, M6 · ELEMENTS.md no longer overstates: each page-L row and the menu row says what is still missing, with
  JS-SURFACE's references, and every implemented element is marked partial (lm-side is two strings, not side.js's
  pick model; lm-icon's marks are stand-ins; lm-api-cards lacks most of a card's parts). The rows that claimed what no
  code did ("Scrolling cancels the hold", focus on images) now describe what the code does.
- m15 · What 0.2.0 changed for a caller that the lines above did not say: `RenderError::DocumentTooLarge` (a document
  over 64 MiB); new public fields `StyleSheet::import_references`, `StyleSheet::image_references` and
  `DisplayList::accessibility`; `LocalFileProvider::with_max_bytes` cannot raise the limit above 64 MiB;
  `LocalFileProvider::new` refuses a root that is not a folder; an `@import` inside `@media` is ignored, as CSS says;
  one sheet linked twice cascades twice (0.1 dropped the second); a file page refuses `..`, absolute and `file:`
  references and such a `<base href>`, even when the result would stay inside the folder (Q5, proposed); the CLI takes
  `std::path::absolute` of the page instead of canonicalizing it. 0.2.0 was built as one commit; this fix round is
  in several.
- m16, m17 · Stale text corrected (lhtml-layout's state, the engine's crate docs, DESIGN.md's open questions and its
  two-phase heading, a test comment on the wrong test); LICENSE.md says which of the five new crates go into which
  binary. The review's questions are answered with their recommended options, marked proposed in DESIGN.md ("T32
  review: the answers taken").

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

### After the review (2026-12-03, before the first push)

- The repository is pcxmac-dev/plugin-xiu-html (D19), in `incoming/plugin-xiu-html`; the command-line tool is
  `xiu-html`. The crates keep their `lhtml-*` names.
- Resources: `file:` URLs naming another machine (`file://server/share`, `file://./pipe/name`) are denied before any
  provider is asked, and the file provider checks a path's text (no network, verbatim or device path, device name,
  stream or `..`; inside its folder) before it touches the disk.
- Depth: node insertion flattens above 512 open elements (one further level can nest), deeper boxes are flattened, the recursive stages run
  on the engine's own 32 MiB stack, and the walks on the caller's thread (dumps, the overflow extent, dropping a
  fragment tree) are iterative; CSS blocks nest no deeper than 64 and a `var()` substitution makes at most 65,536
  values.
- Lengths saturate at 33,554,431 px and font sizes at 10,000 px, so no page makes an infinite document.
- Font instances: a `FontId` names a face at its variation coordinates (a variable face's `wght`) with the synthesis
  its drawer applies (bold, a 14° oblique); the display list's font table carries both, and the CLI draws them.
  `swash` 0.2.10 (already in the graph through cosmic-text) is a direct dependency, for glyph images with what
  cosmic-text's glyph cache cannot take.
- The display list format 0.1 is frozen: it only grows by appending (new variants last, new top-level tables after the
  last part), the binary form is the list's parts after the header (the items' count read before any item), JSON is
  read version first, validation bounds what a drawer allocates for (items, glyphs, layers, text size, coordinates,
  tables), and `fixtures/0.1` holds a list with every item and variant in both forms, which every later reader must
  read. Fonts and images are identified by SHA-256 (`Fingerprint`); `sha2` 0.10.9 is a new dependency, since an
  FNV-1a fingerprint could be collided on purpose. The canvas colour is the computed one, transparent or not. Paint
  keeps within the limits and the engine reports which a page reached.
- CI: the workflow reads the repository only (`permissions: contents: read`); clippy and tests without default
  features (the fixed-font code the CLI's `cosmic` hid); `cargo doc` with warnings as errors; the wasm32 crates built,
  not only checked.
- DESIGN.md: loading in two phases, a spatial tree for scrolling and fixed and sticky boxes, and the paint commands
  still to come, as proposals for T31; what is known before more is built (inline layout per segment, physical
  geometry, `calc()`, unindexed selectors, the DOM arena, the apps' scripted pages); the plug-in surface is T31's;
  Xiu's browser build ships no fonts yet; the display list goes over Liminal Net now (D19); reftests per graphics
  backend need Xiu's drawer.
- Parser: the Living Standard's 21 insertion modes ("in select" and "in select in table" are gone); fragment parsing
  (`parse_fragment`, html5lib-tests' `#document-fragment`); the tokenizer never reads past the token it returns, CDATA
  sections are text where the adjusted current node is foreign (the tree builder's hook), and U+0000 reaches the tree
  builder (dropped in HTML content, U+FFFD in foreign content); a `<meta>` past the prescan's 1,024 bytes changes a
  guessed encoding.
- Cascade: a caller's UA sheet ranks as the UA's (it was filed as the user's); an element that declares no custom
  property shares its parent's map instead of copying it.
