//! plugin-xiu-html's text interface: fonts, font matching, shaping, metrics, glyph images, line
//! breaking opportunities and bidi, behind traits of ours (D13).
//!
//! # What this crate owns
//!
//! - The interface layout and painting use for text: [`TextSystem`] (a font database,
//!   matching by family, weight, style and stretch, shaping a run with its direction,
//!   script and language, font metrics) and [`GlyphRasterizer`] (a glyph's image, for the
//!   CLI's test rasterizer; Xiu draws glyphs itself).
//! - Font instances: a [`FontId`] names a face with the variation coordinates and
//!   synthesis its drawer applies ([`FaceInfo`]). The cosmic shaper accepts weight only.
//! - Unicode below layout ([`unicode`]): line breaking opportunities (UAX #14), bidi
//!   levels (UAX #9), script runs (UAX #24) and graphemes (UAX #29).
//! - Two implementations: [`CosmicTextSystem`] over cosmic-text 0.19, the text stack Xiu
//!   uses, so one font stack serves both (feature `cosmic`, on by default); and
//!   [`FixedTextSystem`], deterministic metrics without font files (every glyph a 1em box,
//!   as WPT's Ahem font draws), for layout tests and reftests.
//!
//! # What it must not do
//!
//! - Lay out lines or boxes: it says where a line may break; `lhtml-layout` decides.
//! - Know CSS: queries come as plain families, weights and styles; `lhtml-layout` maps the
//!   computed style to them.
//! - Draw: glyph images go to whoever draws (the CLI's rasterizer); Xiu rasterizes with its
//!   own pipeline from the display list's glyph ids.
//!
//! Where CSS asks for more than the crate below can do, our own code extends or replaces
//! the implementation behind the same traits, and the gap is recorded in GAPS.md.

#![forbid(unsafe_code)]

#[cfg(feature = "cosmic")]
mod cosmic;
mod fixed;
pub mod unicode;

#[cfg(feature = "cosmic")]
pub use cosmic::CosmicTextSystem;
pub use fixed::FixedTextSystem;
pub use unicode::{BidiRun, BreakOpportunity, Script};

/// A face instance the text system knows (a face, its variation coordinates and its
/// synthesis): its position in the system's face table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
    Oblique,
}

/// A family in a font query: a name, or one of CSS's generic families.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Named(String),
    Serif,
    SansSerif,
    Monospace,
    Cursive,
    Fantasy,
    SystemUi,
}

/// What a font is asked for by (CSS Fonts 4's font matching inputs).
#[derive(Clone, Debug, PartialEq)]
pub struct FontQuery {
    /// Tried in order; the first family with a face wins.
    pub families: Vec<Family>,
    /// 1 to 1000 (400 normal, 700 bold).
    pub weight: u16,
    pub style: FontStyle,
    /// A percentage of the normal width (100).
    pub stretch: f32,
    /// Requested coordinates after face matching. Unknown axes are ignored by each face.
    pub variations: std::sync::Arc<std::collections::BTreeMap<[u8; 4], f32>>,
    /// Automatic optical size when enabled, overridden by an explicit `opsz` coordinate.
    pub optical_size: Option<f32>,
}

impl Default for FontQuery {
    fn default() -> Self {
        FontQuery {
            families: vec![Family::Serif],
            weight: 400,
            style: FontStyle::Normal,
            stretch: 100.0,
            variations: Default::default(),
            optical_size: None,
        }
    }
}

/// Where a face's data comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FaceSource {
    /// A font the operating system has.
    System,
    /// Font data added at run time ([`TextSystem::add_font_data`]: web fonts, fonts shipped
    /// for the browser build).
    Data,
    /// A face the text system makes up (the fixed system's boxes).
    Builtin(String),
}

/// An OpenType variation axis and its value in the axis's own units, as OpenType and CSS's
/// `font-variation-settings` write it (`wght` 700).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontVariation {
    pub tag: [u8; 4],
    pub value: f32,
}

impl FontVariation {
    /// The weight axis.
    pub const WGHT: [u8; 4] = *b"wght";
    /// The optical size axis.
    pub const OPSZ: [u8; 4] = *b"opsz";

    pub const fn new(tag: [u8; 4], value: f32) -> FontVariation {
        FontVariation { tag, value }
    }
}

/// What a drawer synthesizes for a face that lacks the weight or slant asked of it (CSS
/// Fonts 4's `font-synthesis`). Layout measures without it: synthesis changes the glyphs'
/// outlines, not their advances.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontSynthesis {
    /// Thicken the outlines: a weight of 600 or more was asked of a face whose heaviest
    /// weight is below 600.
    pub bold: bool,
    /// Skew the outlines by this angle in degrees, their tops to the right: italic or
    /// oblique asked of an upright face ([`FontSynthesis::OBLIQUE_DEGREES`]); 0 upright.
    pub oblique_degrees: f32,
}

impl FontSynthesis {
    /// The skew of a synthesized italic: 14 degrees, cosmic-text's (and about Skia's, a
    /// quarter of the height).
    pub const OBLIQUE_DEGREES: f32 = 14.0;

    /// Our rule, as Firefox's (CSS Fonts 4 leaves it to the user agent): bold when a weight
    /// of 600 or more is asked of a face whose heaviest weight (a variable face's `wght`
    /// maximum) is below 600; oblique when italic or oblique is asked of an upright face.
    pub fn for_request(weight: u16, style: FontStyle, heaviest: u16, face_style: FontStyle) -> FontSynthesis {
        FontSynthesis {
            bold: weight >= 600 && heaviest < 600,
            oblique_degrees: if style != FontStyle::Normal && face_style == FontStyle::Normal {
                Self::OBLIQUE_DEGREES
            } else {
                0.0
            },
        }
    }

    pub fn is_none(&self) -> bool {
        !self.bold && self.oblique_degrees == 0.0
    }
}

/// A face and the variation coordinates and synthesis its drawer applies, as carried in
/// the display list's font table.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceInfo {
    pub id: FontId,
    pub family: String,
    pub postscript_name: String,
    /// The face's own weight, style and stretch: what finds it in a font database (the
    /// instance's weight is in `variations`).
    pub weight: u16,
    pub style: FontStyle,
    pub stretch: f32,
    pub monospaced: bool,
    /// The face's index in its font file (a collection holds several).
    pub face_index: u32,
    /// [`fingerprint`] of the font file's bytes: the face's identity across machines.
    pub fingerprint: [u8; 32],
    pub source: FaceSource,
    /// Axis coordinates for this instance, clamped to the face's supported ranges.
    pub variations: Vec<FontVariation>,
    pub synthesis: FontSynthesis,
}

/// A face's metrics in em units (multiply by the font size).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMetrics {
    /// Above the baseline.
    pub ascent: f32,
    /// Below the baseline, positive.
    pub descent: f32,
    pub line_gap: f32,
    /// The face's x-height (or the top of its x glyph), with the CSS 0.5em fallback.
    pub x_height: f32,
    /// Horizontal advance of this face's U+0030, absent if it has no zero or advance.
    pub zero_advance: Option<f32>,
    pub cap_height: f32,
    /// From the baseline to the underline's top, positive below.
    pub underline_offset: f32,
    pub underline_thickness: f32,
    /// From the baseline to the line-through's top, positive above.
    pub strikeout_offset: f32,
    pub strikeout_thickness: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    #[default]
    Ltr,
    Rtl,
}

/// An OpenType feature setting (`font-feature-settings: "liga" 0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontFeature {
    pub tag: [u8; 4],
    pub value: u32,
}

/// One run to shape: text in one direction and one script, with one font query.
#[derive(Clone, Debug)]
pub struct ShapeRequest<'a> {
    pub text: &'a str,
    pub font: &'a FontQuery,
    /// The font size in CSS px.
    pub size: f32,
    pub direction: Direction,
    /// The run's script (ISO 15924), when the caller has itemized it.
    pub script: Option<Script>,
    /// The content language (BCP 47, from `lang`).
    pub language: Option<&'a str>,
    pub features: &'a [FontFeature],
    /// Extra space after each glyph cluster, in px (`letter-spacing`).
    pub letter_spacing: f32,
}

/// One shaped glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedGlyph {
    /// The face it came from (fallback may use several in one run).
    pub font: FontId,
    pub glyph_id: u32,
    /// The byte offset in the run's text of the cluster the glyph belongs to.
    pub cluster: u32,
    /// Where the glyph's origin sits from the run's start (its pen position plus the
    /// shaper's offset), in px.
    pub x: f32,
    /// The origin's offset from the baseline, in px, positive down (usually 0).
    pub y: f32,
    /// How far the pen moves after it, in px (letter spacing included).
    pub advance: f32,
}

/// A shaped run: its glyphs in visual (drawing) order, and its extent in px.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapedRun {
    pub glyphs: Vec<ShapedGlyph>,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub direction: Direction,
}

/// What a glyph image holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlyphContent {
    /// One coverage byte per pixel.
    Mask(Vec<u8>),
    /// Four bytes per pixel, RGBA with straight (not premultiplied) alpha: colour glyphs
    /// (emoji).
    Color(Vec<u8>),
}

/// A glyph rasterized at one size: its pixels and where they sit from the glyph's origin
/// on the baseline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphImage {
    pub left: i32,
    /// From the baseline up to the image's top row.
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub content: GlyphContent,
}

/// The text interface layout uses.
pub trait TextSystem {
    /// The face a query matches, trying its families in order and then the system's
    /// default; `None` when the system has no fonts at all.
    fn match_font(&mut self, query: &FontQuery) -> Option<FontId>;
    /// What a face is.
    fn face(&self, font: FontId) -> Option<&FaceInfo>;
    /// A face's metrics.
    fn metrics(&mut self, font: FontId) -> Option<FontMetrics>;
    /// Shapes one run, falling back to other faces for characters the first lacks. The text
    /// holds no paragraph separator: layout splits lines at forced breaks first. Each glyph
    /// names the instance to draw, with the variations and synthesis chosen for its face.
    /// The shaping backend's supported axes are documented in GAPS.md.
    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun;
    /// Adds font data (a web font, a font shipped with the browser build); the faces it
    /// held.
    fn add_font_data(&mut self, data: Vec<u8>) -> Vec<FontId>;
    /// The instance of `font`'s face at these variation coordinates and with this
    /// synthesis: what a drawer rasterizes a display list's font table entry with. `None`
    /// for a font the system does not know.
    fn instance(&mut self, font: FontId, variations: &[FontVariation], synthesis: FontSynthesis) -> Option<FontId>;
}

/// Glyph images, for whoever rasterizes on the CPU.
pub trait GlyphRasterizer {
    /// The image of one glyph of an instance (its variations applied, its synthesis drawn)
    /// at `size` px, at a subpixel offset in `[0, 1)` on each axis; `None` for a glyph with
    /// no pixels (a space).
    fn rasterize(&mut self, font: FontId, glyph_id: u32, size: f32, subpixel: (f32, f32)) -> Option<GlyphImage>;
}

impl<T: TextSystem + ?Sized> TextSystem for Box<T> {
    fn match_font(&mut self, query: &FontQuery) -> Option<FontId> {
        (**self).match_font(query)
    }

    fn face(&self, font: FontId) -> Option<&FaceInfo> {
        (**self).face(font)
    }

    fn metrics(&mut self, font: FontId) -> Option<FontMetrics> {
        (**self).metrics(font)
    }

    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun {
        (**self).shape(request)
    }

    fn add_font_data(&mut self, data: Vec<u8>) -> Vec<FontId> {
        (**self).add_font_data(data)
    }

    fn instance(&mut self, font: FontId, variations: &[FontVariation], synthesis: FontSynthesis) -> Option<FontId> {
        (**self).instance(font, variations, synthesis)
    }
}

impl<T: GlyphRasterizer + ?Sized> GlyphRasterizer for Box<T> {
    fn rasterize(&mut self, font: FontId, glyph_id: u32, size: f32, subpixel: (f32, f32)) -> Option<GlyphImage> {
        (**self).rasterize(font, glyph_id, size, subpixel)
    }
}

/// The fingerprint of a font file: the SHA-256 of its bytes, the face's identity in the
/// display list's font table (`lhtml_display_list::Fingerprint::of` is the same function).
pub fn fingerprint(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesis_follows_the_weight_and_slant_a_face_lacks() {
        let s = FontSynthesis::for_request(700, FontStyle::Normal, 400, FontStyle::Normal);
        assert!(s.bold && s.oblique_degrees == 0.0);
        // a variable face reaching 900, or a bold face, needs no bold
        assert!(FontSynthesis::for_request(700, FontStyle::Normal, 900, FontStyle::Normal).is_none());
        assert!(!FontSynthesis::for_request(599, FontStyle::Normal, 400, FontStyle::Normal).bold);
        let s = FontSynthesis::for_request(400, FontStyle::Italic, 400, FontStyle::Normal);
        assert_eq!((s.bold, s.oblique_degrees), (false, FontSynthesis::OBLIQUE_DEGREES));
        assert!(FontSynthesis::for_request(400, FontStyle::Oblique, 400, FontStyle::Italic).is_none());
    }

    #[test]
    fn the_fingerprint_is_sha256() {
        let hex = |bytes: [u8; 32]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(
            hex(fingerprint(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
