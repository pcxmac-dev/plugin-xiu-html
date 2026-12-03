# Licence requirements: plugin-xiu-html

## This repository's code

This repository's own code is Liminal's, released under the **BSD Zero Clause License (0BSD)**: the eleven `lhtml-*`
crates (their Rust, tests and examples), the CLI's and the display list's test fixtures, the manifests, the CI workflow
and the documents. The full text is in [LICENSE](LICENSE). You may use, copy, modify and distribute it for any purpose,
with or without a fee, and nothing is asked of you in return: no notice to keep, no credit to give, no conditions. It
comes with no warranty. The only exceptions are the WHATWG portions named in the next section.

The copyright holder (the Liminal authors, pcxmac-dev) may release *future* versions under a stricter licence if that is
ever needed. Every version already released stays 0BSD: a copy you have under 0BSD stays yours under 0BSD.
Contributions from outside are accepted only under 0BSD terms that keep that freedom: by offering one, you license it
under 0BSD, so it can go on with the code whatever licence a later version takes.

## Third-party parts in this repository

**Text copied from the WHATWG HTML Standard** (https://html.spec.whatwg.org/), in three files, each of which says so in
a comment at its top:

- `crates/lhtml-css/src/ua.rs`: the user agent style sheet in `UA_STYLESHEET` and `QUIRKS_STYLESHEET`, copied in part
  and adapted (logical properties written as physical ones) from the Rendering section (15.3, 15.4).
- `crates/lhtml-parse/src/quirks.rs`: the DOCTYPE public and system identifier lists that decide quirks and
  limited-quirks mode (13.2.6.4.1, the "initial" insertion mode).
- `crates/lhtml-parse/src/entities.rs`: the named character references it knows (names and code points, a subset of
  13.5's table) and the C1 replacement table in `numeric_value` (13.2.5.80, the numeric character reference end state).

The WHATWG licenses its standards under CC BY 4.0 and, to the extent portions of them are incorporated into source code,
those portions under the BSD 3-Clause License instead. These portions are therefore under the following notice (the
rest of each of those files is 0BSD), and whoever redistributes them, as source or compiled into a binary (the style
sheet's text and the tables are compiled into `lhtml-css` and `lhtml-parse`, so into every build of the engine), keeps
it with them:

```text
Copyright © WHATWG (Apple, Google, Mozilla, Microsoft).

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice,
   this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE
LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
POSSIBILITY OF SUCH DAMAGE.
```

**Written by us from the standards, no text copied.** The rest of the parser, the CSS engine, the encoding sniffing and
the image sniffing implement the WHATWG HTML, Encoding and MIME Sniffing Standards and the W3C's CSS specifications in
our own code. What they carry from those documents are names and values that every implementation must use alike to
interoperate: element and attribute names, the parse errors' names, the image formats' signature bytes
(`crates/lhtml-image/src/lib.rs`) and CSS Color 4's named colours and their values
(`crates/lhtml-css/src/values.rs`). We treat these as facts of the standards, not copied text; should any of the WHATWG
ones be held otherwise, the notice above covers them too.

**Test data: none from elsewhere.** No html5lib-tests (MIT) or web-platform-tests (BSD-3-Clause) file is in this
repository. The tests write their own cases, some in html5lib-tests' tree-dump format; `FixedTextSystem` draws the em
boxes WPT's Ahem font draws, with no font file of Ahem's included. The fixtures (`crates/lhtml-cli/fixtures/`,
`crates/lhtml-display-list/fixtures/`) are ours. When the WPT inventory and html5lib-tests arrive (O14·T34, T32), they
are fetched outside the repository or, if any file is ever vendored, listed here with its notice.

## Dependencies (compiled in)

None of these is in this repository: cargo fetches them (`Cargo.lock`). The lock file holds 122 entries: 11 are ours
(the `lhtml-*` crates) and 111 third-party crates; the engine (`lhtml-engine`) reaches 104 of them, the CLI five more
(tiny-skia, tiny-skia-path, arrayref, arrayvec, strict-num: its CPU rasterizer for reftests), and two are build-time
only (rustversion, version_check). Their licence families, as each crate declares them (`cargo metadata --offline
--locked`, counted on 2026-12-03):

| Licence | Crates |
| --- | --- |
| MIT OR Apache-2.0, in either order | 67 |
| Unicode-3.0 | 18: the ICU4X crates `url`'s IDNA support uses (icu_collections, icu_locale_core, icu_normalizer, icu_normalizer_data, icu_properties, icu_properties_data, icu_provider, litemap, potential_utf, tinystr, writeable, yoke, yoke-derive, zerofrom, zerofrom-derive, zerotrie, zerovec, zerovec-derive) |
| MIT | 10: core_maths, fontconfig-parser, fontdb, generic-array, harfrust, libm, simd-adler32, strict-num, synstructure, zmij |
| Zlib OR Apache-2.0 OR MIT | 5: bytemuck, bytemuck_derive, tinyvec, miniz_oxide 0.8 and 0.9 |
| Zlib | 2: slotmap, zlib-rs |
| BSD-3-Clause | 2: tiny-skia, tiny-skia-path (the CLI only) |
| (Apache-2.0 OR MIT) AND BSD-3-Clause | 1: encoding_rs (its BSD-3-Clause part is the WHATWG Encoding Standard's data) |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1: unicode-ident (Unicode data) |
| Apache-2.0 | 1: unicode-linebreak |
| 0BSD OR MIT OR Apache-2.0 | 1: adler2 |
| BSD-2-Clause | 1: arrayref (the CLI only) |
| Unlicense OR MIT | 1: memchr |
| Apache-2.0 OR GPL-2.0-only | 1: self_cell, taken under Apache-2.0 |

Unusual among them: **Unicode-3.0** (the Unicode License v3, notice-only, for the ICU4X crates and unicode-ident's
data), **BSD-3-Clause** (tiny-skia; encoding_rs's WHATWG data), **BSD-2-Clause** (arrayref), memchr's **Unlicense**
choice and self_cell's **GPL-2.0-only** choice, which is never taken: self_cell is used under Apache-2.0, so no copyleft
licence applies to anything here.

All of these are notice-only: building and using them asks nothing of you, and whoever distributes a binary built with
them (the engine inside Xiu's executable or `.wasm`, or the CLI's `xiu-html`) carries each compiled-in crate's copyright
notice and licence text (Apache-2.0 also asks for any NOTICE file), and the WHATWG notice above. Xiu's release builds
carry those notices for everything compiled into them (liminal-xiu's LICENSE.md).

Build tools, not shipped: the Rust toolchain (MIT OR Apache-2.0). At run time the text system reads the fonts installed
on the user's machine (none is shipped; each is under its maker's terms there). CI only: `.github/workflows/ci.yml`
runs GitHub's `actions/checkout`, `actions/cache` and the Rust toolchain on GitHub's runners.

## Data terms

None: the engine renders the pages its embedder hands it and local files; no provider here opens a network
connection (the default policy denies the network), no service's API is called, and no data under anyone's terms of
use is in the repository or compiled in.

Liminal's master licence summary: https://github.com/pcxmac-dev/liminal/blob/main/LICENSES.md
