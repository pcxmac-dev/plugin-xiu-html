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
| `lang` (the content language), and the script | cosmic-text 0.19 | No language or script per run: one locale for the whole font system. | None yet: `ShapeRequest` carries both, and they are dropped. |
| `font-style` (synthesized oblique) | cosmic-text 0.19 | Fakes italic with a cache-key flag that does not reach our glyphs. | None yet: the display list draws the face as it is. |

## Expected, not yet shown by a test

What the text stack is expected to lack, from reading the crates; each moves to the table when a test shows it.

- `writing-mode` and `text-orientation`: cosmic-text lays out horizontally only.
- Ruby (`ruby-position` and the `ruby` display types).
- `word-spacing`: cosmic-text has letter spacing, not word spacing.
- `font-variation-settings` and the variation axes other than weight.
- `line-break`, `word-break` and `overflow-wrap`: unicode-linebreak has UAX #14's default rules and no tailoring.
- `hyphens`: no hyphenation dictionaries.
- `font-size-adjust`.

Ours, not a crate's: `lhtml-css` computes `ex` and `ch` as 0.5em, since the cascade has no font metrics yet.
