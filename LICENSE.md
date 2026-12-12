# Licence requirements: plugin-xiu-html

## This repository's code

This repository's own code is Liminal's, released under the **BSD Zero Clause License (0BSD)**: the fourteen `lhtml-*`
crates (their Rust and their tests), their original test fixtures, the manifests, the CI workflow
and the documents. The full text is in [LICENSE](LICENSE). You may use, copy, modify and distribute it for any purpose,
with or without a fee, and nothing is asked of you in return: no notice to keep, no credit to give, no conditions. It
comes with no warranty. The third-party portions and test data carry the notices in the next section.

The copyright holder (the Liminal authors, pcxmac-dev) may release *future* versions under a stricter licence if that is
ever needed. Every version already released stays 0BSD: a copy you have under 0BSD stays yours under 0BSD.
Contributions from outside are accepted only under 0BSD terms that keep that freedom: by offering one, you license it
under 0BSD, so it can go on with the code whatever licence a later version takes.

## Third-party parts in this repository

| Third-party data | Licence | Where used |
| --- | --- | --- |
| [WHATWG named character references](https://html.spec.whatwg.org/entities.json) | BSD-3-Clause for inclusion in source code (notice below) | All 2,231 spellings and their Unicode values in `crates/lhtml-parse/src/entities/named.rs`, generated offline from the WHATWG data mirrored by CPython's `html.entities.html5`. |
| WPT sample | BSD-3-Clause | Files in `crates/lhtml-wpt/fixtures/wpt-sample/`. Upstream notice kept. Test data only, compiled into nothing. |
| html5lib-tests | MIT | Optional external input supplied through `LHTML_HTML5LIB_TESTS`. No upstream cases are distributed in this revision. |

**Text copied from the WHATWG HTML Standard** (https://html.spec.whatwg.org/), in four files, each of which says so in
a comment at its top:

- `crates/lhtml-css/src/ua.rs`: the user agent style sheet in `UA_STYLESHEET` and `QUIRKS_STYLESHEET`, copied in part
  and adapted (logical properties written as physical ones) from the Rendering section (15.3, 15.4).
- `crates/lhtml-parse/src/quirks.rs`: the DOCTYPE public and system identifier lists that decide quirks and
  limited-quirks mode (13.2.6.4.1, the "initial" insertion mode).
- `crates/lhtml-parse/src/entities/named.rs`: the full named character reference table (13.5).
- `crates/lhtml-parse/src/entities.rs`: the C1 replacement table in `numeric_value` (13.2.5.80, the numeric character reference end state).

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

Because they hold these portions, `lhtml-css` and `lhtml-parse` declare `0BSD AND BSD-3-Clause` in their manifests (as
encoding_rs, below, does for the Encoding Standard's data), so a tool that reads `cargo metadata` finds the notice's
duty. The other twelve crates, including `lhtml-reftest`, declare `0BSD`.

**Written by us from the standards, no text copied.** The rest of the parser, the CSS engine, the encoding sniffing and
the image sniffing implement the WHATWG HTML, Encoding and MIME Sniffing Standards and the W3C's CSS specifications in
our own code. What they carry from those documents are names and values that every implementation must use alike to
interoperate: element and attribute names (the tree builder's element lists in `crates/lhtml-parse/src/tree_builder.rs`
among them), the parse errors' names, the image formats' signature bytes (`crates/lhtml-image/src/lib.rs`) and CSS
Color 4's named colours and their values (`crates/lhtml-css/src/values.rs`). We treat these as facts of the standards,
not copied text; should any of the WHATWG ones be held otherwise, the notice above covers them too.

**Test data.** The tree-construction and tokenizer cases in `crates/lhtml-conformance/fixtures/` were written for
this repository and are 0BSD. Their expected results measure those original cases. The CLI and display-list fixtures
are also ours. The WPT sample and its BSD-3-Clause notice are listed in [SOURCES.md](crates/lhtml-wpt/fixtures/wpt-sample/SOURCES.md). The full WPT tree is an external test input. The synthetic comparison fixtures are ours. The fixed text system uses em boxes and distributes no Ahem font.

## Dependencies (compiled in)

The T115 conformance binary uses the workspace's existing serde and serde_json under their MIT option
(MIT OR Apache-2.0). The lockfile adds only the unpublished 0BSD workspace crate.

The 0.2.0 lock contains 127 packages, including the eleven workspace crates. The new Unix file opener uses
rustix 1.1.6 for descriptor-relative opens. Cargo also locks linux-raw-sys 0.12.1, errno 0.3.15,
windows-sys 0.61.2 and windows-link 0.2.1 for the dependency graph across targets. Rustix and linux-raw-sys
offer MIT, Apache-2.0 or Apache-2.0 WITH LLVM-exception. Errno, windows-sys and windows-link offer MIT or
Apache-2.0. We select MIT for these five crates. Rustix also uses bitflags and, on applicable Unix targets,
libc, already in the 0.1 graph. The Windows provider uses the Rust standard library and our own bindings to two
system functions (ntdll's `NtCreateFile` and `RtlNtStatusToDosError`, kernel32's `DeviceIoControl`), no crate. The
demo HTML and its golden PNGs are original 0BSD fixtures.

Which of the five a binary compiles in, so Xiu's notices file takes the right ones: on Linux, rustix and
linux-raw-sys (rustix's raw-syscall backend); on other Unix targets (libc-backed), rustix, errno and libc; on Windows
and in the browser (WASM) build, none of them (windows-sys and windows-link are locked only as the Windows
dependencies of rustix and errno, and `lhtml-resource` depends on rustix on Unix only, so nothing pulls either in on
Windows).

### 0.1.0 dependency inventory

None of these crates is vendored. The 0.1.0 lock held 122 entries: 11 are ours
(the `lhtml-*` crates) and 111 third-party crates. 96 of the 111 are compiled into a binary: the engine
(`lhtml-engine`) links 91 of them (counted over every platform it builds for), and the CLI five more (tiny-skia,
tiny-skia-path, arrayref, arrayvec, strict-num: its CPU rasterizer for reftests). The other 15 only run on the machine
that builds, and none of their code is in a binary: eight procedural macros (bytemuck_derive, displaydoc,
multiversion_no_op, serde_derive, thiserror-impl, yoke-derive, zerofrom-derive, zerovec-derive), what they use
(proc-macro2, quote, syn, synstructure, unicode-ident), and the build scripts' rustversion and version_check. Their
licence families, as each crate declares them (`cargo metadata --offline --locked`, counted on 2026-12-03):

| Licence | In the lock | Compiled in | Crates |
| --- | --- | --- | --- |
| MIT OR Apache-2.0, in either order or spelling | 67 | 58 | build time only: displaydoc, multiversion_no_op, proc-macro2, quote, rustversion, serde_derive, syn, thiserror-impl, version_check |
| Unicode-3.0 | 18 | 15 | the ICU4X crates `url`'s IDNA support uses: icu_collections, icu_locale_core, icu_normalizer, icu_normalizer_data, icu_properties, icu_properties_data, icu_provider, litemap, potential_utf, tinystr, writeable, yoke, zerofrom, zerotrie, zerovec; build time only: their derive macros yoke-derive, zerofrom-derive, zerovec-derive |
| MIT | 10 | 9 | core_maths, fontconfig-parser, fontdb, generic-array, harfrust, libm, simd-adler32, strict-num (the CLI only), zmij; build time only: synstructure |
| Zlib OR Apache-2.0 OR MIT, in any order | 5 | 4 | bytemuck, tinyvec, miniz_oxide 0.8 and 0.9; build time only: bytemuck_derive |
| Zlib | 2 | 2 | slotmap, zlib-rs |
| BSD-3-Clause | 2 | 2 | tiny-skia, tiny-skia-path (the CLI only) |
| (Apache-2.0 OR MIT) AND BSD-3-Clause | 1 | 1 | encoding_rs (its BSD-3-Clause part is the WHATWG Encoding Standard's data) |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 | 0 | unicode-ident (Unicode data), build time only (under syn) |
| Apache-2.0 | 1 | 1 | unicode-linebreak |
| 0BSD OR MIT OR Apache-2.0 | 1 | 1 | adler2 |
| BSD-2-Clause | 1 | 1 | arrayref (the CLI only) |
| Unlicense OR MIT | 1 | 1 | memchr |
| Apache-2.0 OR GPL-2.0-only | 1 | 1 | self_cell, taken under Apache-2.0 |
| All | 111 | 96 | |

Unusual among them: **Unicode-3.0** (the Unicode License v3, notice-only: the ICU4X crates, compiled in, and
unicode-ident's data, used only while building), **BSD-3-Clause** (tiny-skia; encoding_rs's WHATWG data),
**BSD-2-Clause** (arrayref), memchr's **Unlicense** choice and self_cell's **GPL-2.0-only** choice, which is never
taken: self_cell is used under Apache-2.0, so no copyleft licence applies to anything here.

All of these are notice-only: building and using them asks nothing of you, and whoever distributes a binary built with
them (the engine inside Xiu's executable or `.wasm`, or the CLI's `xiu-html`) carries the copyright notice and licence
text of each crate compiled into it, and the WHATWG notice above. None of the compiled-in crates has a NOTICE file
(Apache-2.0 would ask for it to be kept); one, harfrust (MIT), ships no licence text, so a notices file takes it from
upstream (https://github.com/harfbuzz/harfrust). Xiu's release builds carry those notices for everything compiled into
them (liminal-xiu's LICENSE.md).

Build tools, not shipped: the Rust toolchain (MIT OR Apache-2.0) and the 15 crates above that only run while building.
At run time the text system reads the fonts installed on the user's machine (none is shipped; each is under its maker's
terms there). CI only: `.github/workflows/ci.yml` runs GitHub's `actions/checkout`, `actions/cache` (both MIT) and the
Rust toolchain on GitHub's runners.

## Page reftests through xiu-draw

The unpublished `lhtml-reftest` crate uses the pinned Xiu drawer to test the engine's display lists. Its dev-dependencies
add 101 packages to the lock, including Liminal's three Xiu crates and the platform-specific dependencies of wgpu 30.
The additional workspace entry is the reftest crate itself. The engine, CLI and WASM build compile none of these 102
packages. The copied references and comparison helpers are Liminal's own 0BSD work.

The manifest licences below come from `cargo metadata --offline --locked`. Each family is covered by liminal-xiu's
licence inventory at `f171231`. The third-party entries include the build tools and target-specific crates that Cargo
locks even when the local tests do not use them.

| Manifest licence | Selected licence | Packages added to the lock |
| --- | --- | --- |
| 0BSD | 0BSD | `lhtml-reftest 0.4.2`, `xiu-core 0.23.4`, `xiu-draw 0.23.4`, `xiu-glyphs 0.23.4` |
| MIT OR Apache-2.0 | MIT | `allocator-api2 0.2.22`, `android_system_properties 0.1.7`, `ash 0.38.0+1.3.281`, `bumpalo 3.20.4`, `document-features 0.2.12`, `etagere 0.3.1`, `euclid 0.22.14`, `futures-core 0.3.34`, `futures-task 0.3.34`, `futures-util 0.3.34` |
| MIT OR Apache-2.0 | MIT | `gpu-allocator 0.28.0`, `half 2.7.1`, `hashbrown 0.16.1`, `hashbrown 0.17.2`, `jni-sys 0.3.1`, `jni-sys 0.4.1`, `jni-sys-macros 0.4.1`, `js-sys 0.3.107`, `litrs 1.1.0`, `lock_api 0.4.14` |
| MIT OR Apache-2.0 | MIT | `naga 30.0.2`, `naga-types 30.0.2`, `ndk-sys 0.6.0+11769913`, `num-traits 0.2.19`, `parking_lot 0.12.5`, `parking_lot_core 0.9.12`, `pkg-config 0.3.34`, `presser 0.3.1`, `profiling 1.0.18`, `raw-window-metal 1.1.0` |
| MIT OR Apache-2.0 | MIT | `renderdoc-sys 1.1.0`, `static_assertions 1.1.0`, `syn 2.0.119`, `unicode-width 0.2.3`, `wasm-bindgen 0.2.130`, `wasm-bindgen-futures 0.4.80`, `wasm-bindgen-macro 0.2.130`, `wasm-bindgen-macro-support 0.2.130`, `wasm-bindgen-shared 0.2.130`, `web-sys 0.3.107` |
| MIT OR Apache-2.0 | MIT | `wgpu 30.0.2`, `wgpu-core 30.0.2`, `wgpu-core-deps-emscripten 30.0.2`, `wgpu-core-deps-wasm 30.0.2`, `wgpu-core-deps-windows-linux-android 30.0.2`, `wgpu-hal 30.0.2`, `wgpu-naga-bridge 30.0.2`, `wgpu-types 30.0.2`, `windows 0.62.2`, `windows-collections 0.3.2` |
| MIT OR Apache-2.0 | MIT | `windows-core 0.62.2`, `windows-future 0.3.2`, `windows-implement 0.60.2`, `windows-interface 0.59.3`, `windows-numerics 0.3.1`, `windows-result 0.4.1`, `windows-strings 0.5.1`, `windows-threading 0.2.1` |
| Apache-2.0 OR MIT | MIT | `autocfg 1.5.1`, `bit-set 0.10.0`, `bit-vec 0.9.1`, `equivalent 1.0.3`, `indexmap 2.15.0`, `pin-project-lite 0.2.19`, `portable-atomic 1.15.0`, `portable-atomic-util 0.2.8` |
| MIT/Apache-2.0 | MIT | `khronos-egl 6.0.0` |
| Apache-2.0/MIT | MIT | `pollster 0.4.0`, `rustc-hash 1.1.0` |
| MIT | MIT | `cfg_aliases 0.2.2`, `crunchy 0.2.4`, `dlib 0.5.3`, `objc2 0.6.5`, `objc2-encode 4.1.0`, `objc2-foundation 0.3.2`, `ordered-float 5.4.0`, `redox_syscall 0.5.18`, `slab 0.4.12`, `tokio 1.54.2` |
| MIT | MIT | `wayland-sys 0.31.11`, `xml-rs 0.8.29` |
| Apache-2.0 | Apache-2.0 | `codespan-reporting 0.13.1`, `gl_generator 0.14.0`, `glutin_wgl_sys 0.6.1`, `khronos_api 3.1.0`, `spirv 0.4.0+sdk-1.4.341.0` |
| Zlib OR Apache-2.0 OR MIT | MIT | `dispatch2 0.3.1`, `objc2-core-foundation 0.3.2`, `objc2-metal 0.3.2`, `objc2-quartz-core 0.3.2` |
| MIT OR Apache-2.0 OR Zlib | MIT | `glow 0.17.0`, `raw-window-handle 0.6.2` |
| BSD-2-Clause OR Apache-2.0 OR MIT | MIT | `zerocopy 0.8.66`, `zerocopy-derive 0.8.66` |
| Unlicense OR MIT | MIT | `termcolor 1.4.1`, `winapi-util 0.1.11` |
| ISC | ISC | `libloading 0.8.9` |
| Zlib | Zlib | `foldhash 0.2.0` |

## Data terms

None: the engine renders the pages its embedder hands it and local files; no provider here opens a network
connection (the default policy denies the network), no service's API is called, and the WPT data above is used only for tests. No service data under external terms of
use is in the repository or compiled in.

Liminal's master licence summary: https://github.com/pcxmac-dev/liminal/blob/main/LICENSES.md
