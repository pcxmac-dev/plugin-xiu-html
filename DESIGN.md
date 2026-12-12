# Design

How plugin-xiu-html's pieces meet, what Xiu receives, and what is decided against what is only proposed. The plan's IDs
(D13, D19, O14, T31 to T35) are explained in the [README](README.md#plan).

## Decided, and proposed

Decided by the plan:
- Our own engine (D13): one WHATWG parser, the DOCTYPE choosing the mode, the Rendering section's UA sheet and
  presentational hints, CSS added as the tests ask, no script engine, outside crates behind our interfaces, a GAPS
  list.
- A display list between the renderer and Xiu (D19): Xiu draws it with its own wgpu renderer, natively and in WASM,
  and over Liminal Net. The apps' pages are the first inputs.
- Retrieval, layout, drawing and placement stay apart (the baseline's §2.2).

Proposed here, until T31 settles the Xiu side:
- The display list's items and encodings (below), and its font and image identity.
- How Xiu gets the bytes of fonts and images the list names.
- The renderer's operations as a Liminal Net node, and loading in two phases.
- Scroll frames and fixed and sticky boxes in the display list.
- The resource policy for untrusted documents (the baseline's §6 leaves it open): the scaffold denies the network.
- The crate split.

Not here yet: the plug-in surface. The repository is a Terminal XIU plug-in by name, but it has no node interface,
declared needs, API tabs or residency yet; T31 defines them, and the engine's interfaces below are what they will
wrap.

Still open: image formats beyond PNG and the rest of the baseline's §6. How an app's HTML reaches Xiu is taken as
Liminal Net (below, "T31 choices taken by T32" and Q9 of the T32 review), *proposed, for the user's review*.

## The data flow

```text
DocumentInput (bytes, media type, base URL)          Viewport (CSS px, scale, colour scheme)
        |                                                    |
   lhtml-parse ----> Document (lhtml-dom)                    |
        |                                                    |
   lhtml-engine: <style>, <link rel=stylesheet>, @import, <img src>
        |        each fetched through ResourceResolver (lhtml-resource), the policy first
        |        images sniffed and sized from their headers (lhtml-image)
        v                                                    |
   lhtml-css: Stylist (UA sheet, hints, author sheets whose media match) <--------+
        |     StyleMap: every element's ComputedValues
        v
   lhtml-layout: build_box_tree --> BoxTree --> layout(viewport, TextSystem) --> FragmentTree
        |                                         (lhtml-text: fonts, shaping, metrics, breaks)
        v
   lhtml-paint: paint(FragmentTree, TextSystem) --> DisplayList (lhtml-display-list)
        |
        +--> Xiu (wgpu, natively and in WASM)      +--> xiu-html raster (tiny-skia, tests)
```

Each arrow is a value handed on: no stage reaches back into another. The engine keeps the document, its style sheets
and its images in a `DocumentSession`, so a new viewport restyles, relays out and repaints without parsing or fetching
again.

## The interfaces

- `lhtml_parse::parse(bytes, content_type, base_url, &ParseOptions) -> Parsed` (the document, its parse errors,
  the encoding and how sure the parser was).
- `lhtml_css::Stylist::new(MediaContext)`, `add_stylesheet(Arc<StyleSheet>)`, `set_hints(..)`,
  `style_document(&Document) -> StyleMap`.
- `lhtml_text::TextSystem`: `match_font(&FontQuery) -> Option<FontId>`, `face(FontId) -> Option<&FaceInfo>`,
  `metrics(FontId) -> Option<FontMetrics>`, `shape(&ShapeRequest) -> ShapedRun`, `add_font_data(Vec<u8>)`,
  `instance(FontId, &[FontVariation], FontSynthesis) -> Option<FontId>`; and
  `GlyphRasterizer::rasterize(font, glyph, size, subpixel) -> Option<GlyphImage>` for CPU drawing. Implemented by
  `CosmicTextSystem` and `FixedTextSystem`.
- `lhtml_layout::build_box_tree(&Document, &StyleMap, &dyn IntrinsicSizes) -> BoxTree`;
  `layout(&BoxTree, Viewport, &mut dyn TextSystem) -> FragmentTree`.
- `lhtml_paint::paint(&FragmentTree, &dyn TextSystem) -> DisplayList`.
- `lhtml_resource::ResourceResolver::fetch(&ResourceRequest) -> Result<Resource, ResourceError>`, with
  `ResourcePolicy::decide(&ResourceRequest) -> Decision` in front (`PolicyResolver`).
- `lhtml_engine::Engine<T: TextSystem>`: `load(&DocumentInput, Viewport, &dyn ResourceResolver) ->
  Result<DocumentSession, RenderError>`; `set_viewport(&mut DocumentSession, Viewport) -> &Rendered` (the incremental
  relayout hook); `render(&DocumentInput, Viewport, &dyn ResourceResolver) -> Result<Rendered, RenderError>` in one
  call. `Rendered` is the display list, the document's size and the diagnostics.

## The display list

A flat list of items in painting order, later items over earlier ones: `Rect` (a fill, rounded when it has radii),
`Border` (four sides' widths, styles and colours, radii), `Text` (a run in one font instance, size and colour: glyph
ids with their positions from the run's baseline origin, its text and each glyph's cluster), `Image` (an image table
entry drawn into a rectangle), `PushClip`/`PopClip`, `PushTransform`/`PopTransform` (a 2D affine matrix), and
`PushStackingContext`/`PopStackingContext` (a group composited with its opacity; `z_index` is for inspection, since
the order is already final). Around them: the version, the viewport, the document's size, the canvas colour, the font
table and the image table.

Units are CSS px as `f32`, y down, from the document's top left; colours are sRGB RGBA8 with straight alpha. Every
rectangle, a clip's too, is in the space of the transforms pushed before it: a clip moves with the transform current
when it is pushed. Transforms are 2D; CSS's 3D transforms will be an item of their own (a 4x4 matrix), added the way
the format grows (below). The canvas colour is the computed one and may be transparent: what shows through is the
drawer's (white in a browser and in the CLI's rasterizer; whatever is behind the page in Xiu's scene). Scrolling is
the drawer's for now: it translates the list by the scroll offset and scales by its device pixel ratio (a proposal to
replace, below).

Encodings: JSON (serde's default shape, for people, tests and fixtures) and binary (`LHDL`, the major and minor
versions as little-endian `u16`s, then the list's parts in postcard, one after another: viewport, size, background,
font table, image table, items). A reader reads its own major version at its own minor version or below; it checks
the version before anything else (in JSON too: a newer list's new item is refused as a version, not as bad JSON),
reads the items' count before any item, refuses bytes left over, and validates the list before drawing.

How it may change (`FormatVersion`'s rules): postcard is not self-describing, so a field added to an existing struct
would make every older list decode into garbage, silently. A minor version therefore only appends: new variants at the
end of an enum (`DisplayItem` above all), and new top-level tables after the last part (in JSON with serde's default,
in the binary form read only from lists of the minor version that added them). A new field is a new item variant, or
a table beside the items keyed by item index; limits may grow, never shrink; anything else is a major version. The 0.1
fixtures (`crates/lhtml-display-list/fixtures/0.1`: every item and every variant, in both forms) and the 0.2 fixtures
(`fixtures/0.2`: the same list with an accessible region of every role) are what every later reader must read, and
tests hold it to them; while the writer is at 0.2 it writes the 0.2 ones byte for byte. 0.2 appended the accessible
regions table: a region's role is one of `ROLES`, its name at most 4 KiB, all names at most 16 MiB.

Validation is what a drawer may rely on, including what it allocates by: pushes and pops balanced, no more than 1,024
open and no more than 32 layers (groups with an opacity below 1, each an offscreen target) open at once; table
indexes in range; every number finite and within 2^30, sizes not negative, opacity from 0 to 1, text no larger than
10,000 px; one cluster per glyph, each inside its text; font entries in range (weight, stretch, at most 64 variation
axes, oblique within 90°); at most 2^20 items, 2^22 glyphs, 2^16 glyphs a run, and 2^16 fonts and images. Paint keeps
within these (runs split, groups past 32 layers composited opaque, the rest of a page past a limit not drawn) and says
which limits a page reached in the engine's diagnostics.

Integrity: neither form carries a checksum, and a flipped bit can still decode to a list that validates and draws
something else (the review flipped bits in 200,000 lists: two in three were accepted). A list's integrity and
authenticity are its transport's: Liminal Net's channel, a file system's own checks.

Identity: a glyph id means something only in its font file, so the font table names each face by family, PostScript
name, weight, style, stretch and index in its file, with the file's fingerprint and its source: `Local` (installed
where the list was made), `Data` (bytes the engine was handed: a web font, a font shipped with the browser build) or
`Builtin` (the fixed test face). Images are named by URL, natural size and the fingerprint of their bytes. A
fingerprint is the SHA-256 of the bytes (64 hexadecimal digits in JSON, 32 bytes in the binary form): the scaffold's
FNV-1a could be collided on purpose, so that one page made another draw its image or font.

An entry is a face *instance*: the axis values the runs were shaped at (`variations`: a variable face's `wght` for
the weight asked) and what the drawer synthesizes (`synthesis`: bold, and an oblique angle for an italic asked of an
upright face). Two weights of one variable face are two entries with one fingerprint; layout measured each at its own
weight, and the drawer draws each so.

## How Xiu consumes it (proposal, for T31)

Xiu already has the pieces: wgpu 30 for drawing, glyphon 0.12 on cosmic-text 0.19 for text, and a scene that places
surfaces.
- **Fonts.** The engine and Xiu use the same cosmic-text and fontdb natively, so a `Local` face is found in Xiu's
  font database by its names and confirmed by its fingerprint; glyph ids then go straight into glyphon's atlas through
  cosmic-text's `CacheKey`, with the entry's `wght` as its `font_weight` and `FAKE_ITALIC` for a 14° oblique. That
  key takes no other axis and no emboldening, so synthetic bold (and, later, other axes) needs a glyph path of Xiu's
  own over swash, as the CLI's rasterizer has: T31 decides. One set of fonts holds natively only: Xiu's browser build
  ships no fonts today and draws its own text with the browser's canvas fonts, which know nothing of glyph ids. For
  the display list in WASM both sides need the same font files (`Data`), shipped with the browser build or sent by
  the renderer node by fingerprint: T31 decides which. A face Xiu cannot find is drawn with a fallback, and Xiu says
  so.
- **Items.** Rectangles and borders as instanced quads (rounded corners by a signed distance in the fragment shader);
  text through glyphon; images as textures keyed by fingerprint; clips as scissor rectangles when axis-aligned, a
  stencil otherwise; transforms as a matrix stack; a stacking context with an opacity below 1 rendered to an offscreen
  texture and composited.
- **The surface.** Whether the renderer draws into Xiu's device or Xiu draws the list into a texture it places in the
  scene is T31's question; the display list works either way, and keeps the renderer free of wgpu.
- **Pixels and bytes.** The list carries no pixels. In one process Xiu asks the engine's `DocumentSession::image(url)`;
  across Liminal Net it asks the renderer node for an image or font by fingerprint.

## Over Liminal Net (proposal)

The renderer becomes a node whose interface is the engine's: `load(document input, viewport) -> session`,
`set_viewport(session, viewport) -> display list` and `render(..)`, the display list sent in its binary form. Its
resource resolver becomes a call back to the node that asked, so the caller's policy decides what the document may
reach, and the renderer itself reaches nothing. The node is resident only while a client is attached, and declares its
needs. The plan's O14 names a GPU among them; with a display list the GPU work is Xiu's, so T31 should say which side
declares it.

## T31 choices taken by T32

*Proposed, for the user's review.*

- Xiu owns the window, viewport, GPU device, texture lifetime and scene placement. The
  renderer returns a display list. Xiu declares the GPU need and draws the list into
  a texture. Moving the console can then reuse the document texture.
- Native text uses glyphon with a fingerprint-confirmed local face. Use swash for
  synthesis or axes glyphon cannot represent. In WASM, request Data font bytes by
  fingerprint from the renderer node. Report fallback when the face is unavailable.
- In process, use session image bytes. Across Liminal Net, request images and fonts
  by SHA-256 and send the validated LHDL encoding. JSON remains the inspection format.
  Xiu draws fills, borders, glyphs and textures, applies the clip and transform stacks,
  and composites opacity groups offscreen.
- App nodes supply document bytes and base URLs over Liminal Net. The local CLI supplies
  file bytes directly. The caller retrieves resources and answers policy-approved requests.
  The engine supports a partial paint while replies are outstanding. The synchronous
  entry point drives the same state machine. A remote session lives while attached.
- Reserve an 8 MiB stack in the browser embedder. Xiu owns scroll offsets by frame ID
  and restores them across layout. Nested clips, fixed frames and bounded sticky offsets
  belong in appended spatial items in a subsequent format revision. Xiu resolves those
  offsets when drawing. This is the contract for the future scrolling implementation.

## T32 review: the answers taken

*Proposed, for the user's review.* The T32 review (planning `logs/2026-12-07/T32/review.md`, section 5) asked nine
questions, each with a recommended option; the fix round took each recommended option, as listed in its `fix.md`:

- Q1 · Windows confinement: each name opened below its parent's handle (`NtCreateFile` with a `RootDirectory`), in
  one small unsafe module; `lhtml-resource` is `deny(unsafe_code)` with that module allowed ("Resources" below).
- Q2 · lm-icon: named icons first (icons.js's names, `plug` for any other), then icons.js's data states with their
  words; letters stay the logo's fallback. The marks are text stand-ins until the icon atlas (T25-E2).
- Q3 · Fonts in WASM: the renderer node sends font bytes by fingerprint, as images (the choice above).
- Q4 · A menu without `for` is not the page's context menu unless it says `global`.
- Q5 · `..` in a file page's references stays refused even when the result would stay inside (said in the CHANGELOG).
- Q6 · A budget of 256 MiB per load beside the 64 MiB per file ("Limits" below).
- Q7 · Landing order: this fix round, a re-review, then landing; the parity gaps of lm-icon, lm-side, lm-api-cards and
  the Internal API content go to T25-E2, and ELEMENTS.md marks those elements partial.
- Q8 · The address grammar is the platform's: `#name` for the first tab, `#name/key` for the others, decoded before it
  is split, no event for the tab already shown (`Engine::navigate` reads it back).
- Q9 · An app's HTML reaches Xiu over Liminal Net.

## Loading in two phases (proposal, for T31; built in 0.2.0)

`Engine::begin` parses once. It applies the local-only policy before it returns any
requests. A host with another policy uses `begin_with_policy`. Supply each outstanding
request by URL, or by its complete request when initiator or destination differs.
Unsolicited, ambiguous and stale replies return false. Failed replies become diagnostics.
Sheet positions follow document and import order, independent of reply order.

`Loading::requests` and `Step::More` are snapshots of outstanding requests, including
ones already in flight. A host fetches one request at a time, or keeps a byte bound on what it has in flight, and
checks `Loading::is_pending` before each fetch. A snapshot can name every outstanding image at once; fetching that
snapshot together would read all of it. The claim that a load reads at most the budget and the one reply that
crossed it covers `Engine::load` and such a host only. Supplying a stylesheet discovers its imports and image
references relative to its own URL. Call `Loading::paint` at any point; before `Loading::styles_ready` is true the
page draws without the style sheets still to come (a browser waits for the head's sheets), so a host that does not
want an unstyled flash paints after it (images may come later). In a host's load `data:` URLs are decoded inside
the load and never requested. On completion, `step` hands the session to the caller exactly once. The synchronous
`load` drives this protocol with the caller's resolver, retaining the resolver's policy: it hands `data:` URLs to
the resolver too (`PolicyResolver` decodes them once its policy allows), and asks only for requests still pending
(`Loading::is_pending`), so a spent budget stops the asking. The CLI decodes the image bytes held by that session
when drawing the local document.

## Scrolling, fixed and sticky boxes (proposal)

"Scrolling is the drawer's: it translates the list" cannot place `position: fixed` or `sticky` boxes or nested scrolling
panes, and D19's first inputs use all three (sticky in `platform.css` and `liminal.css`, fixed in `liminal.css`, and
52 `overflow` uses). Before Xiu's drawer hard-codes one translation, the list should carry a spatial tree, as
WebRender's does, in a later minor version's appended items:

- `PushScrollFrame { id, clip: Rect, content: Size }`/`PopScrollFrame`: what follows scrolls inside `clip` by the
  frame's offset, which the drawer applies (and changes on input) without asking the engine;
- `PushFixed { frame }`/`PushSticky { frame, insets, bounds }`: what follows is placed against a frame's viewport, or
  sticks within `bounds` by `insets` as the frame scrolls, resolved by the drawer each frame;
- the scroll offsets per frame as an engine input beside the viewport (restored after a relayout, read by scroll
  anchoring later).

## Paint commands still to come

What the apps' CSS needs that 0.1 lacks, each a new item appended in a later minor version: shadows (`box-shadow`,
outer and inset, with blur); gradients (linear, radial, conic) and masks; `filter`; paths, filled and stroked, for
SVG; text decorations with their styles; an embedded sub-document (for `signin.html`'s `<iframe>`); and the 3D
transform above.

## Known, before more is built on it

What the review found that is cheaper to change now than later, kept here until each is done:

- **Inline layout shapes each line-break segment of each text node on its own,** left to right, and drops the script
  and the language. Bidi over a paragraph (UAX #9), Arabic letters joining across inline elements and CJK line breaks
  across element boundaries need the whole inline formatting context's text in one piece: `lhtml-layout`'s inline
  layout is to be rewritten around it (the public `layout()` stays).
- **Layout geometry is physical** (widths and heights, left and right margins). Vertical writing modes (CSS Writing
  Modes 3, for CJK) would mean rewriting block and inline layout; logical (inline and block) geometry is cheap to adopt
  now, with about 1,200 lines of layout.
- **`calc()`** changes `ComputedLength`, which layout and paint use; the apps' CSS has it 20 times. `ex` and `ch` are
  0.5em until font metrics reach the cascade, and the `font` shorthand is not in the registry.
- **Selector matching is not indexed:** every rule is matched against every element.
- **The DOM arena never frees detached nodes,** and element and attribute names are plain strings: fine while a
  document is parsed once, to revisit when the WASM framework changes documents.
- **The apps' pages build their content with script.** The platform page renders to three rectangles and three
  borders, and its diagnostics list about 65 properties not supported yet (flex, grid, position, overflow,
  box-shadow, transform among them). T33's demonstration needs a static page written for it; the apps' real pages
  wait for D19's WASM framework, which needs DOM changes and incremental restyling.
- **Two copies of the font crates** (read-fonts, skrifa, font-types) and of miniz_oxide come with cosmic-text 0.19's
  own dependencies; they cost only WASM size.

## Limits: what keeps a page from aborting its host

A Rust stack overflow cannot be caught, and running out of memory aborts too, so one hostile or broken page could end
Xiu, or a whole reftest run, unless every walk of what a page builds is bounded:

- **Depth limiting starts above 512 open elements.** At exactly 512, a new node can still nest one level deeper.
  Past 512 open elements (`lhtml_parse::MAX_TREE_DEPTH`), the tree builder
  inserts ordinary nodes beside the current element. Template hosts reserve room for their contents. At the
  boundary, nested hosts can become siblings within an outer template's contents. Text and elements inserted
  into the current template stay in its own contents fragment. Flattened siblings stay on the open-element
  stack until closed. The parser indexes open tag names and scope boundaries so each scope query is independent
  of nesting depth.
- **The parser arena defaults to 262,144 nodes and 64 MiB of UTF-8 content.**
  `ParseOptions::tree_limits` and `Engine::set_tree_limits` set both ceilings. The node count includes the
  document (one mandatory slot), detached fragment contexts, implied elements, template contents and text nodes.
  Text, comments, qualified attribute names and decoded attribute values share the byte budget, including
  attributes copied during tree construction. Appending to an existing text node charges only its new bytes.
  The tokenizer also checks the remaining allowance while reading a tag's attributes. Exceeding either limit
  reports the reason and preserves the completed prefix. Input buffering, element names and later host
  mutations have separate lifetimes outside the arena budget.
- **Boxes nest no deeper than 512.** A tree made otherwise (a DOM changed by the WASM framework, later) is flattened
  by the box tree builder past `lhtml_layout::MAX_BOX_DEPTH`: no boxes for the deeper elements, their text and images
  kept inline.
- **Layout stops before reopening too many inline boxes.** One text node makes at most 16,384 white-space
  pieces. The box arena and the fragment tree each hold at most 131,072 entries. A node can contribute
  at most 16,384 fragments. The first text node on a line (or the forced break on a blank line) pays for
  the line and the spans enclosing it. Each span also pays for its own continuations. Layout reserves
  whole lines before alignment and counts reused blocks against the document allowance. It keeps up to
  1 MiB of UTF-8 text for shaping, 1,048,576 glyphs in fragments and twice that in the shaping cache
  for whole words and subdivisions. A refusal sets `FragmentTree::truncated` and `LayoutTruncated` in
  the render diagnostics. The glyph limits apply to retained data after shaping.
- **The recursive stages run on a stack of their own.** The box tree builder, layout and paint recurse once per level;
  `Engine::load` and `set_viewport` run them on a thread with `ENGINE_STACK_SIZE` (32 MiB reserved: twelve times the
  2.7 MiB a debug build needed for 512 nested `inline-block`s, the deepest case measured). The embedder's thread (the
  main thread has 1 MiB on Windows) never holds them. The browser build has no threads: Xiu links its WASM module with
  a stack of its own size (8 MiB proposed, eight times a release build's need), which T31 records.
- **What runs on the caller's thread walks iteratively:** the DOM, box and fragment dumps, the overflow extent, and
  dropping a fragment tree (a deep one used to drop by recursion on whichever thread let go of it).
- **Selector matching** walks a work list. Within each search the DOM matcher visits a compound and node
  pair once, with at most two outgoing edges. Each simple selector test and structural pseudo-class
  sibling visit costs one step. Nested searches share 65,536 steps per top-level selector and all rules
  and elements share 16,777,216 per styling pass. An incomplete search cannot match, even under
  `:not()`. The cascade skips remaining rules once spent and reports `SelectorsTruncated`.
- **CSS values** nest no deeper than 64 in parsed blocks and functions (`lhtml_css::syntax::MAX_NESTING`).
  A `var()` expansion visits at most 65,536 components, with a 4 MiB allowance for slots and UTF-8
  payloads including function and lookup names. Expansions, custom map keys and entries, and owned
  font list copies share 32 MiB per style map. These logical charges precede copying and include work
  on failed expansions. Replacing an element releases its charge. Over-budget substitutions are invalid
  at computed-value time. A refused map copy leaves inherited custom properties in place.
- **Loading:** what a page can make a load keep and ask for is bounded; the CPU it costs is not (below).
  - Requests: 256 style sheets (`<style>`, `<link>` and `@import` together), `@import`s 8 deep, each sheet keeping
    its first 256 `@import`s and counting the rest; one request per distinct `img` URL, 1,024 at most; and one
    request per distinct image URL the style sheets name, whichever and however many sheets name it, 256 at most.
    Once every sheet slot is taken a sheet's `@import`s are counted, not discovered.
  - A URL, whether original or resolved, may occupy up to 1 MiB, including `data:`. An oversized document
    address is refused and an oversized HTML base falls back to the document address. Each sheet keeps
    at most 8 MiB of original references and expanded import rules. Both import views stop together.
  - Bytes: 64 MiB a file or reply, and 256 MiB per load for document, URL metadata and replies, kept or
    refused (`MAX_LOAD_BYTES`). Each discovery reserves a base join, ten resolved URL copies and two
    initiator copies before policy and insertion. This conservative charge covers the cache, pending
    requests, diagnostics and rendering. Failed reservations stop new discoveries and leave the remaining
    reply bytes available to approved requests. Once the budget is spent every outstanding
    and later request is refused without being asked for, so `Engine::load`, and a host that fetches one request at
    a time and checks `is_pending` before each fetch, reads at most the budget and the one reply that crossed it.
    The built-in `data:` decoder streams the percent-encoded body, including base64 input, and bounds the decoded
    payload buffer by the smaller of 64 MiB and the load's remaining bytes. The encoded media-type header has its own 64 MiB ceiling.
    A host driving `begin` / `step` passes `Loading::reply_limit()` to `fetch_with_limit` before each pending fetch.
    The local provider applies the smaller of that budget and its own limit to the opened file's size. It reads
    at most that limit plus one byte from the same handle, bounding buffer capacity as well. Metadata refusals
    charge zero bytes. Read and decoder overflows charge the payload consumed, including the lookahead byte.
    The load also checks the size of replies on receipt.
  - Memory: each sheet keeps at most 1,024 distinct image references and a sheet linked many times names them once;
    an image only a style sheet names keeps no target; the diagnostics list the first 1,000 things not used and count
    the rest. Supplying a reply is O(log n) in the requests outstanding.
  - Before these, one 460 KB sheet linked 200 times made 0.2.0's first build peak at 436 MiB (T32 review, B2), and a
    20 KB page of 256 sheet URLs naming the same 256 images asked for 65,536 images and read 4 GiB of 64 KiB replies
    in 51 s (T32 verification, V1).

Tests cross these limits with nested elements, failing descendant and sibling selectors, preserved newlines,
doubling custom properties and short references under long bases. A general CPU limit per render remains open.

## Incremental relayout

In 0.2.0 an element update restyles its branch. A block container or atomic inline rebuilds its child boxes.
Normal-flow layout reuses unaffected block fragments with the same containing block, remeasures changed content
and re-places siblings using saved collapsed margins. Mixed inline contexts can require rebreaking an enclosing
line. A theme or viewport change restyles the document. Focus alone repaints. Display list 0.2 appends accessible
regions after the items, including node ID, bounds, role, name, focus, selection and expansion. A 0.1 list reads
with an empty region table.

`Engine::set_viewport` is the hook. In 0.1.0 it restyles (media queries may change), rebuilds the box tree, relays out
and repaints; parsing and fetching are never repeated. What is kept grows behind the same call: styles when no media
query changes its answer, the box tree when the styles stand, shaped text (it does not depend on the width), and
fragments of subtrees whose containing block keeps its width.

## Positioning, floats and vertical-align (T34b)

Inline layout measures the strut and baseline-relative descendants together. Each top- or bottom-aligned
subtree has its own baseline and contributes its total height to the line. Once the line height is known,
layout anchors those subtrees at the appropriate edge, including on continuation lines. The baseline of an
inline-block comes from its last in-flow line box when overflow is visible. With no such line or other
overflow values, layout uses the bottom margin edge (CSS 2.2 §10.8.1).

Relative offsets are a separate pass over completed fragments, before scrollable overflow is measured.
Inline pieces that move own their children, rebased into the piece's content coordinates. Other inline
pieces keep the flat representation. Each stacking context collects positioned and translucent descendants
in tree order, including those in lines. Auto z-index leaves descendants in the enclosing context. Reuse
of already translated fragments would add offsets twice, so positioned documents get a fresh layout.

Absolute and fixed boxes leave zero-size placeholders at their static positions. After flow, the positioning
pass maps the nearest positioned padding box or viewport into the placeholder's coordinates. It solves
width first, lays out an independent formatting context, then solves vertical placement. Both axes
redistribute auto margins after a min/max clamp. Intrinsic widths omit out-of-flow children. Absolute
boxes, floats and inline-blocks share the shrink-to-fit calculation. Auto-width outer table wrappers
also use it, with contributions from the shared column tracks.

Within a stacking context, stable sorting by integer z-index preserves tree order at equal levels.
Negative contexts paint between the context's decorations and its in-flow descendants. Zero, auto
and positive levels follow in-flow content. The list already carries z-index on each context push.

Float margin boxes use coordinates local to their block formatting context (BFC). Ordinary descendants
share the exclusion list, translating any new entries when collapsed margins determine the final origin.
An independent context saves and restores the enclosing list and includes its own float bottoms in
auto height. Placement advances to the next obstructing bottom edge when a float or an unbreakable word
does not fit. Lines use the available horizontal interval and advance by their measured height. Float
painting follows in-flow block decorations and precedes inline content (Appendix E step 5).
Floating pages disable fragment reuse because a preceding float can change an unchanged sibling's lines.

## Table grids and painting (T34c)

Table boxes filter inapplicable dimensions and edges after inheritance. A grid stores one track per
column and row, and one entry per actual cell. It never allocates a rectangular array to fill gaps.
The fragment allowance covers the track groups and cells before cell layout starts. In the collapsed
model each side competes with the adjoining side and enclosing track borders. The winning edge straddles
the grid line. Shared translucent edges can still be overdrawn. Captions and irregular structures use
the block fallback.

The painter carries the intersection of padding-edge clips in canvas coordinates. Deferred layers
also retain the clip at their positioning containing block. The display list holds one effective
rectangular clip at a time and reserves room for its pop. A repeated image reserves its full tile
count before emitting a layer. The CLI records one decode failure per descriptor.

Sheet image references use shared bindings to the loader's bounded image table. A host policy must
allow each initiator before a binding can share an earlier reply. In synchronous loads, authorization
is inside the resolver, so an alias from a different initiator stays unbound. This avoids both an
extra fetch and use of another sheet's permission. Style attributes and substituted URLs do not
initiate new requests. The single layer uses the image's natural dimensions.

## Text

`lhtml-text` is the only way layout reaches fonts. `CosmicTextSystem` is over cosmic-text 0.19, the version Xiu uses
through glyphon 0.12; where cosmic-text cannot take what CSS asks (one family per run, the direction found from the
text, no language per run), our code bridges it and GAPS.md records it. A `FontId` names a face instance: the face,
the variation coordinates it is shaped at and the synthesis its drawer applies (Firefox's rule: bold for 600 or more
asked of a face below 600, a 14° oblique for an italic asked of an upright face), so the font table says what layout
measured; `TextSystem::instance` finds the instance again from a font table entry, and the CLI's rasterizer draws it
with swash directly (cosmic-text's glyph cache cannot embolden). `FixedTextSystem` makes every glyph a 1em
square with Ahem metrics by default. The CLI's fixed mode also has a generic serif instance with 14/16em
ascent and 4/16em descent. Both instances share the same glyphs and advances. The named Ahem instance keeps
0.8em ascent and 0.2em descent.
The Unicode below layout (UAX #14 line breaks, UAX #9 levels and reordering, UAX #24 script runs, UAX #29 graphemes) is
there for layout to use; 0.1.0 lays out left to right.

## Resources

The engine reaches nothing but through the `ResourceResolver` it is handed. `PolicyResolver` asks a `ResourcePolicy`
first; `LocalOnly`, the default, allows `data:` and the `file:` URLs that name this machine, and denies everything
else, so a document reaches the network only through a policy its embedder chose. A `file:` URL with a host is the
network too: a `file:` page's `//server/share/x.png` resolves to `file://server/share/x.png`, which Windows would open
as an SMB or WebDAV share (offering the user's credentials), and `file://./pipe/name` is a named pipe; `LocalOnly`
denies every host but `localhost`.

`LocalFileProvider` reads `file:` URLs inside one folder. It checks a request by its URL and its path's text before
it touches the disk: no host; on Windows a drive path, never a network (`\\server\share`), verbatim (`\\?\`) or device
(`\\.\`) path, a device name (`CON`, `NUL`, `COM1`) or a stream (`name:stream`); no `..` (an encoded separator can
bring one back); and the folder's own path as its start. Only then does it touch the disk, and never by a path from
the top: it holds the folder open from the start and opens each name below the handle of the one before it (Unix:
`openat` with `O_NOFOLLOW`; Windows: `NtCreateFile` with a `RootDirectory` and `FILE_OPEN_REPARSE_POINT`, the crate's
one unsafe module, *proposed (Q1 of the T32 review), for the user's review*). A folder renamed, replaced or turned into
a link after it was opened therefore cannot send a later open elsewhere: the 0.2.0 build that pinned folders while
opening children by their full paths could be escaped on Windows by a rename swap and by turning a checked, empty
folder into a junction in place, which no share mode refuses (T32 review, B1). A link met on the way (a symbolic
link, or a junction) is read from its own handle, resolved as text inside the folder (`..` from the link's folder,
never above it; an absolute target must start with the folder's spelling; a share, a volume or a device is refused),
and the walk starts again from the folder; 32 links at most. A link out of the folder is refused without touching its
target, so a page cannot learn whether it exists; a path outside the folder is refused by its text whether or not it
exists. Unix never opens a FIFO or a device (its type is read first). Windows asks no backup intent, so a host holding
the backup privilege still reads only what the file's ACL allows. The byte limit applies during the read as well as
to metadata. A hard link is not a link to the walk: a hard link inside the folder to a file outside it is that file,
and is served (any walk does so; making one takes a writer inside the folder, on the same volume, with access to the
file). The provider is not in the browser build. `MemoryResolver` holds resources in memory, for tests and for pages bundled with
an app. There is no network provider. The CLI reads a display list's images from a file through the same resolver as
a page's, since such a list is as untrusted as a page.

## The CLI's rasterizer

`xiu-html render` and `raster` draw a display list with tiny-skia on the CPU, for looking at pages and for the
engine's own reftests (layout and paint, the same on every machine with the fixed font). It is not Xiu's renderer:
every border style is drawn solid, a rounded border only when its four sides match, and glyphs are not rotated by a
transform. For the per-platform Vulkan and OpenGL results in the baseline's §4 and T33, T34 uses `lhtml-reftest`
to draw the same fixed-font hello and login pages offscreen with Xiu and compare them with the CLI's tiny-skia PNGs
and Xiu's lavapipe goldens. Both sets of tests call the libraries in process.

## Reftests through Xiu's drawer (T32 D1h)

The unpublished `lhtml-reftest` crate pins `xiu-draw` to a liminal-xiu revision as a dev-dependency.
The workspace patches the drawer's Git dependency on `lhtml-display-list` to the local crate, so the drawer accepts
the same `DisplayList` type the engine produces. This follows liminal-xiu's patch of `xiu-scheme` for
`plugin-xiu-demos`. Cargo skips dev-dependencies when resolving a Git dependency, which breaks the loop between
the repositories (T32D critic issue 12).

Format changes land in three steps.

1. Land the format change in plugin-xiu-html.
2. Update the `lhtml-display-list` revision in liminal-xiu, update the drawer and re-bless its goldens on lavapipe.
3. Bump the `xiu-draw` revision in plugin-xiu-html and copy the goldens, binary fixtures and test support files
   from that revision. The fixture guard checks the engine's output against the lists used for the bless.

`xiu-draw` keeps a wildcard arm on every format enum it matches so an appended variant still compiles with the
workspace patch. The drawer skips an unknown display item and counts it in `DrawReport`.

Before part E, verify that liminal-xiu still resolves offline after bumping its `lhtml-display-list` dependency to
a plugin-xiu-html revision containing `lhtml-reftest`. Cargo parses every manifest in a Git source.

## Offline WPT reftests (T34)

The unpublished `lhtml-wpt` crate inventories the pinned local WPT tree and supplies a shared reftest driver. Its
`Rasterizer` receives document bytes, media type, WPT base URL, viewport and a resource resolver. The CPU fixtures
use the CLI's tiny-skia implementation. Drawing the measured tests belongs to `lhtml-reftest/tests/wpt.rs`, where
one headless device, drawer and glyph cache serve the run. The engine and CLI keep their normal dependency graphs.

`WptResolver` maps the single HTTP origin onto the corpus through the confined local file provider and decodes
data URLs locally. It logs requested URLs and outcomes in memory. Each file and directory header sidecar
has a separate 1 KiB bound. Only token-form cache directives and a matching content type with optional
UTF-8 charset are inert. Dynamic resources, other origins, other server headers and missing
assets propagate to the test verdict across every reference. A feature the engine never requests leaves no resolver
observation. XHTML candidates pass through a byte scanner, conservative conversion and element name/depth comparison
against the HTML DOM. Per-page mode and rejected constructs remain visible in the results.

Each URL and viewport pair is drawn once within a suite. Display-list validation checks item geometry independently
of surface extents, so the runner can set the target size to the viewport and clip items outside it. Straight RGBA
screenshots are composited over white. The maximum channel error is taken over pixels where PIL's RGB-to-L difference
mask is nonzero. Both pages use the same drawer and device, so D1b's cross-renderer allowances do not apply.

WPT's reftest authoring rules require one successful match when matches exist, plus every declared mismatch.
Each comparison uses the original test's keyed or unkeyed fuzzy ranges. At the pin, wpttest.py:583–661 constructs
immediate reference nodes without nested links. A file with references of its own can be a separate test. Our driver
keeps the test image on the left even after a match. Wptrunner's graph compares that matching reference with later
mismatches and consults its empty fuzzy table. The selected mixed-relation test fails its sole match on this engine. See [WPT.md](WPT.md) for
the actual outcomes and assumptions.
