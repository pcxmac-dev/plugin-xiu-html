//! CSS for plugin-xiu-html: from CSS1 to today's modules, added as the tests call for them (D13).
//!
//! # What this crate owns
//!
//! - CSS syntax ([`syntax`]: CSS Syntax 3's tokenizer, component values, rules and
//!   declarations).
//! - Selectors ([`selectors`]: Selectors 4 parsing and specificity, and matching through
//!   the [`selectors::Element`] interface, implemented over `lhtml-dom`).
//! - Values and the property registry ([`values`], [`properties`]): every longhand in one
//!   list with its parsing, initial value, inheritance and computed value; shorthands;
//!   custom properties and `var()`. The initial set: display, the box model, colours,
//!   fonts, borders, `text-align`, `white-space`, `visibility`, `opacity`.
//! - Style sheets and media queries ([`stylesheet`], [`media`]).
//! - The UA style sheet slot ([`ua`]: the HTML standard's Rendering section) and the
//!   presentational hints hook ([`hints`]: `bgcolor`, `<font>`, `align`, ... turned into
//!   CSS so old pages draw through the same cascade).
//! - The cascade ([`cascade`]: origins UA, user and author; importance; specificity; order;
//!   inheritance), producing each element's [`ComputedValues`].
//!
//! # What it must not do
//!
//! - Fetch: `@import`ed and linked sheets are fetched by the engine through
//!   `lhtml-resource` and handed in as text.
//! - Lay out, measure text or paint: computed values stop at what does not need layout;
//!   percentages stay percentages for `lhtml-layout` to resolve.
//! - Run script: there is no CSSOM for script to change.

#![forbid(unsafe_code)]

pub mod cascade;
pub mod hints;
pub mod media;
pub mod properties;
pub mod selectors;
pub mod stylesheet;
pub mod syntax;
pub mod ua;
pub mod values;

pub use cascade::{StyleMap, Stylist};
pub use hints::{HtmlPresentationalHints, NoHints, PresentationalHints};
pub use media::{ColorScheme, MediaContext};
pub use properties::{ComputedValues, LonghandId, PropertyDeclaration, ShorthandId};
pub use stylesheet::{MAX_IMAGE_REFERENCES, MAX_IMPORT_REFERENCES, Origin, StyleSheet};
pub use values::{Color, MAX_FONT_SIZE, MAX_LENGTH, Rgba, clamp_length};
