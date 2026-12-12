# Gaps

Where a crate from outside, behind one of our interfaces, cannot express what CSS asks for (D13): the property, the
crate, what it lacks, and what we added on our side of the interface (or "none yet"). A row is added when a test or an
implementation shows the gap, and stays, marked, when the crate catches up.

| CSS property | crate | shortfall | what we added |
| --- | --- | --- | --- |
| `direction`, `unicode-bidi` | cosmic-text 0.19 | Finds a paragraph's direction from its first strong character; it takes none from the caller. | `CosmicTextSystem::shape` puts an LRM or RLM before the run and drops the mark's glyphs. |
| `font-family` (a list) | cosmic-text 0.19 | Takes one family per run; its fallback is its own, not the rest of the CSS list. | `match_font` walks the CSS list (then serif and sans-serif) and shapes with the first family found; cosmic-text's fallback covers characters that face lacks. |
| `font-family` (names) | fontdb 0.23 | Compares family names with ASCII case; CSS compares them without. | A lower-cased table of the database's family names, rebuilt when fonts are added. |
| `font-family` (generic families) | cosmic-text 0.19, fontdb 0.23 | Its defaults name Linux families (DejaVu Serif, Open Sans, Noto Sans Mono); there is no `system-ui`. | Each generic family takes the first installed family of a list (Windows' names first, then Linux's); `system-ui` is ours. |
| `font-stretch` | fontdb 0.23 | Nine keyword widths, no percentages. | The nearest keyword. (The property itself is not in the registry yet.) |
| `lang` (the content language) and script | cosmic-text 0.19 | `ShapeLine` and `Attrs` accept neither a language nor a script. The font system has one fallback locale. Internally the shaper guesses segment properties from the text. | Layout splits text into script runs and sets the ISO 15924 script and inherited language on each `ShapeRequest`. An empty `lang` clears the language. Cosmic shapes each slice separately. An explicit script override and language-specific OpenType selection still need backend support. |
| `ex`, `ch` in declarations | Our CSS and text interfaces | Length computation previously had no access to the matched face. | The cascade requests the parent face for relative `font-size` and the element's face for other lengths. The text system reads x-height (or the top of the x outline) and the advance of U+0030 at the selected coordinates. Each missing metric falls back independently to 0.5em. |
| `word-spacing` | cosmic-text 0.19 | Run attributes accept letter spacing only. | After shaping, layout adds the used word spacing once per separator cluster and shifts following glyphs. Line fitting, hanging spaces and intrinsic widths use the adjusted advances. Percentages resolve against the element's own font size. |
| `word-break`, `overflow-wrap` | unicode-linebreak 0.1.5 | Exposes default UAX #14 opportunities without CSS tailoring. | For `break-all`, the text interface applies ideographic breaking rules to alphabetic and numeric units. For `keep-all`, it suppresses implicit breaks inside words. Emergency breaks use extended grapheme boundaries. Both `break-word` and `anywhere` wrap an overflowing word, and only `anywhere` contributes those breaks to min-content. |
| `font-variation-settings`, `font-optical-sizing` | cosmic-text 0.19 | Run attributes use one integer weight for both matching and shaping and have no general variation coordinates. | For each face, explicit coordinates override automatic `opsz` (the used CSS pixel size) and `wght`. The last setting per tag wins. The display list and CPU rasterizer use supported coordinates clamped to the face's ranges. Cosmic receives a rounded explicit weight when it selects the same primary face. Glyph selection and advances for the other axes still use its default coordinates. |
| `font-style` (synthesized italic) | cosmic-text 0.19 | Fakes italic with a flag of its glyph cache (`FAKE_ITALIC`, a 14° skew) that named no face, so it reached none of our glyphs. | Each glyph names an instance whose `FontSynthesis::oblique_degrees` is 14, carried in the display list's font table; the CLI's rasterizer skews with swash. CSS's `oblique <angle>` is not parsed yet. |
| `font-weight` (variable faces) | cosmic-text 0.19 | Shapes and draws a variable face at the weight asked (`LayoutGlyph::font_weight`), but its glyphs name only the face. | Each weight is an instance with its `wght` (`FaceInfo::variations`, the font table's `variations`), drawn at it. In our test Bahnschrift, which has an `HVAR` table, measured the same advances at 400 and 700 (the review measured 210.4 against 207.3 px): not explained yet. |
| `font-weight` (synthetic bold) | cosmic-text 0.19, glyphon 0.12 | No synthetic bold: 700 asked of a face without a bold one is shaped and drawn regular. | `FontSynthesis::bold`, by Firefox's rule (600 or more asked of a face below 600); the CLI's rasterizer emboldens with swash, by `size / 24` in all, as FreeType does. Advances are not widened (Firefox adds about a pixel). Xiu's glyphon path cannot embolden: T31. |

## Expected, not yet shown by a test

These remain for later rounds.

- `writing-mode` and `text-orientation`: cosmic-text lays out horizontally only.
- Ruby (`ruby-position` and the `ruby` display types).
- `line-break` language-specific strictness.
- `hyphens`: no hyphenation dictionaries.
- `font-size-adjust`.
