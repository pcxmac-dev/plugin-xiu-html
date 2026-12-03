//! plugin-xiu-html's display list: what a page draws, as a flat list of paint commands in
//! painting order, which Xiu draws with wgpu natively and in WASM, and later over Liminal
//! Net (D19).
//!
//! # What this crate owns
//!
//! - The format: [`DisplayList`] with its items ([`DisplayItem`]), its font and image
//!   tables, the canvas background, and its [`FormatVersion`].
//! - Its two encodings: JSON ([`DisplayList::to_json`], for people, tests and fixtures) and
//!   binary ([`DisplayList::to_bytes`]: the magic `LHDL`, the version as two little-endian
//!   `u16`s, then postcard), each read back with a version check and validation.
//! - Validation ([`DisplayList::validate`]): pushes and pops balanced and nested, indexes
//!   inside their tables, numbers finite, depth limited. A receiver validates before
//!   drawing.
//!
//! # What it must not do
//!
//! - Depend on the rest of the engine: it is the boundary. Xiu depends on this crate (and
//!   serde) alone.
//! - Carry pixels or font files: the tables name fonts and images (with fingerprints); how
//!   the drawer gets their bytes is T31's decision (DESIGN.md).
//! - Carry anything that does not draw: no DOM, no styles, no script.
//!
//! Units are CSS px as `f32`, y down, with the document's top left at the origin; colours
//! are sRGB, RGBA8 with straight alpha. Items draw in list order, later over earlier.

#![forbid(unsafe_code)]

use std::fmt;

use serde::{Deserialize, Serialize};

/// The binary form's first four bytes.
pub const MAGIC: [u8; 4] = *b"LHDL";

/// The most pushes open at once (clips, transforms and stacking contexts together).
pub const MAX_DEPTH: usize = 1024;

/// The most variation axes a font table entry sets (OpenType fonts have a handful).
pub const MAX_VARIATIONS: usize = 64;

/// The format's version. A reader reads its own major version, at its own minor version or
/// below; a minor version adds items or fields, a major version changes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FormatVersion {
    pub major: u16,
    pub minor: u16,
}

impl FormatVersion {
    pub const CURRENT: FormatVersion = FormatVersion { major: 0, minor: 1 };

    /// Whether a reader of this version reads lists of `other`.
    pub fn reads(self, other: FormatVersion) -> bool {
        self.major == other.major && other.minor <= self.minor
    }
}

impl fmt::Display for FormatVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect { x, y, width, height }
    }
}

/// An sRGB colour, RGBA8 with straight alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Color = Color::rgba(0, 0, 0, 0);
    pub const BLACK: Color = Color::rgba(0, 0, 0, 255);
    pub const WHITE: Color = Color::rgba(255, 255, 255, 255);

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
        Color { r, g, b, a }
    }
}

/// The four corners' radii (each horizontal and vertical), clockwise from the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Radii {
    pub top_left: Size,
    pub top_right: Size,
    pub bottom_right: Size,
    pub bottom_left: Size,
}

impl Radii {
    pub fn is_zero(&self) -> bool {
        [self.top_left, self.top_right, self.bottom_right, self.bottom_left]
            .iter()
            .all(|r| r.width <= 0.0 || r.height <= 0.0)
    }
}

/// Something per side of a box, clockwise from the top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sides<T> {
    pub top: T,
    pub right: T,
    pub bottom: T,
    pub left: T,
}

impl<T: Copy> Sides<T> {
    pub fn all(value: T) -> Sides<T> {
        Sides {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    pub fn to_array(&self) -> [T; 4] {
        [self.top, self.right, self.bottom, self.left]
    }
}

/// A border side's style (CSS Backgrounds 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BorderStyle {
    #[default]
    None,
    Hidden,
    Dotted,
    Dashed,
    Solid,
    Double,
    Groove,
    Ridge,
    Inset,
    Outset,
}

/// An entry in the list's font table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FontIndex(pub u32);

/// An entry in the list's image table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ImageIndex(pub u32);

/// One glyph of a run: its id in the run's font and its origin from the run's origin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Glyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// Shaped text in one font, size and colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextRun {
    pub font: FontIndex,
    /// The font size in px.
    pub size: f32,
    pub color: Color,
    /// Where the run's baseline starts.
    pub origin: Point,
    /// In visual order.
    pub glyphs: Vec<Glyph>,
    /// The text the glyphs show, for selection, search and accessibility.
    pub text: String,
    /// Each glyph's cluster: the byte offset in `text` where it starts (one per glyph).
    pub clusters: Vec<u32>,
}

/// How an image is scaled (CSS `image-rendering`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageRendering {
    #[default]
    Auto,
    Smooth,
    CrispEdges,
    Pixelated,
}

/// A paint command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DisplayItem {
    /// A filled rectangle, rounded when `radii` is given (backgrounds).
    Rect {
        rect: Rect,
        color: Color,
        radii: Option<Radii>,
    },
    /// A box's border: `rect` is its border box; the widths go inwards.
    Border {
        rect: Rect,
        widths: Sides<f32>,
        styles: Sides<BorderStyle>,
        colors: Sides<Color>,
        radii: Option<Radii>,
    },
    Text(TextRun),
    /// An image drawn into `rect`.
    Image {
        image: ImageIndex,
        rect: Rect,
        rendering: ImageRendering,
    },
    /// Clips what follows, up to the matching pop, to `rect` (rounded when `radii` is given).
    PushClip {
        rect: Rect,
        radii: Option<Radii>,
    },
    PopClip,
    /// Transforms what follows, up to the matching pop, by the 2D affine matrix
    /// `[a, b, c, d, e, f]`: x' = a x + c y + e, y' = b x + d y + f.
    PushTransform {
        matrix: [f32; 6],
    },
    PopTransform,
    /// What follows, up to the matching pop, is one stacking context, composited as a group
    /// with `opacity`. Items are already in painting order: `z_index` is for inspection.
    PushStackingContext {
        z_index: i32,
        opacity: f32,
    },
    PopStackingContext,
}

/// Where a font comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontSource {
    /// Installed where the list was made: the drawer finds it by its names and checks the
    /// fingerprint.
    Local,
    /// Font data the engine was handed (a web font, a font shipped with the browser
    /// build): the drawer needs the same bytes, found by fingerprint, however it gets them
    /// (T31 decides the route).
    Data,
    /// One the engine makes up (the fixed test face): the name says which.
    Builtin(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontStyle {
    #[default]
    Normal,
    Italic,
    Oblique,
}

/// A variation axis of a font and its value, in the axis's own units, as OpenType and CSS's
/// `font-variation-settings` write it (`wght` 700).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FontVariation {
    /// The axis's tag: four characters from U+0020 to U+007E (`wght`).
    pub tag: String,
    pub value: f32,
}

/// What the drawer synthesizes for a face that lacks the weight or slant the runs ask for
/// (CSS Fonts 4's `font-synthesis`). Layout measured the glyphs without it: synthesis
/// changes outlines, not advances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FontSynthesis {
    /// Thicken the outlines. The CLI thickens them by `size / 24` in all, as FreeType's
    /// synthetic bold does.
    pub bold: bool,
    /// Skew the outlines by this angle in degrees, their tops to the right (14 for an italic
    /// asked of an upright face); 0 upright. Within -90 and 90.
    pub oblique_degrees: f32,
}

/// A font table entry: the face instance the runs naming it were shaped with, and are drawn
/// with. The names, weight, style, stretch, index and fingerprint find the face; the
/// variations and the synthesis make the instance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FontDescriptor {
    pub family: String,
    pub postscript_name: String,
    /// The face's own weight, 1 to 1000 (the instance's is in `variations`).
    pub weight: u16,
    pub style: FontStyle,
    /// A percentage of the normal width, above 0.
    pub stretch: f32,
    /// The face's index in its font file.
    pub face_index: u32,
    /// [`fingerprint`] of the font file's bytes: glyph ids mean something only in that file.
    pub fingerprint: u64,
    pub source: FontSource,
    /// The axis values the runs were shaped at: a variable face's `wght` for the weight
    /// asked; empty for a face without axes. At most [`MAX_VARIATIONS`].
    pub variations: Vec<FontVariation>,
    pub synthesis: FontSynthesis,
}

/// An image table entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageDescriptor {
    pub url: String,
    pub media_type: Option<String>,
    /// The natural size in image pixels.
    pub width: u32,
    pub height: u32,
    /// [`fingerprint`] of the image's bytes, when the engine had them.
    pub fingerprint: Option<u64>,
}

/// A page's paint commands, ready to draw.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisplayList {
    pub version: FormatVersion,
    /// The viewport the list was laid out for.
    pub viewport: Size,
    /// The document's size: its scrollable area, at least the viewport.
    pub size: Size,
    /// The canvas's colour, drawn under everything across the whole canvas (the root's or
    /// the body's background, CSS Backgrounds 3, 2.11.2).
    pub background: Color,
    pub fonts: Vec<FontDescriptor>,
    pub images: Vec<ImageDescriptor>,
    pub items: Vec<DisplayItem>,
}

/// Why a list could not be read.
#[derive(Clone, Debug, PartialEq)]
pub enum FormatError {
    /// The binary form does not start with [`MAGIC`].
    BadMagic,
    /// A version this reader does not read.
    Version(FormatVersion),
    Json(String),
    Binary(String),
    Invalid(ValidationError),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::BadMagic => f.write_str("not a display list (no LHDL magic)"),
            FormatError::Version(v) => write!(
                f,
                "display list version {v}; this reader reads {}",
                FormatVersion::CURRENT
            ),
            FormatError::Json(why) => write!(f, "display list JSON: {why}"),
            FormatError::Binary(why) => write!(f, "display list binary form: {why}"),
            FormatError::Invalid(why) => write!(f, "invalid display list: {why}"),
        }
    }
}

impl std::error::Error for FormatError {}

/// What [`DisplayList::validate`] finds; the numbers are item indexes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationError {
    /// A pop with nothing of its kind open on top.
    UnbalancedPop(usize),
    /// Pushes still open at the end (how many).
    Unclosed(usize),
    /// More than [`MAX_DEPTH`] pushes open.
    TooDeep(usize),
    /// A font or image index past its table.
    IndexOutOfRange(usize),
    /// A number not finite, or a size or opacity out of range (`None`: the list's header).
    BadNumber(Option<usize>),
    /// A run whose glyphs and clusters differ in number, or a cluster past its text.
    BadClusters(usize),
    /// A font table entry out of range: its weight, stretch, variations or synthesis (the
    /// number is the entry's index in the font table).
    BadFont(usize),
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ValidationError::UnbalancedPop(i) => write!(f, "item {i} pops what is not open"),
            ValidationError::Unclosed(n) => write!(f, "{n} pushes left open"),
            ValidationError::TooDeep(i) => write!(f, "item {i} opens more than {MAX_DEPTH} levels"),
            ValidationError::IndexOutOfRange(i) => write!(f, "item {i} names a font or image past its table"),
            ValidationError::BadNumber(Some(i)) => write!(f, "item {i} has a number out of range"),
            ValidationError::BadNumber(None) => f.write_str("the header has a number out of range"),
            ValidationError::BadClusters(i) => write!(f, "item {i}'s clusters do not match its glyphs"),
            ValidationError::BadFont(i) => write!(f, "font table entry {i} is out of range"),
        }
    }
}

impl std::error::Error for ValidationError {}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

fn rect_ok(r: &Rect) -> bool {
    finite(&[r.x, r.y, r.width, r.height]) && r.width >= 0.0 && r.height >= 0.0
}

fn font_ok(font: &FontDescriptor) -> bool {
    let tag_ok = |tag: &str| tag.len() == 4 && tag.bytes().all(|b| (0x20..=0x7e).contains(&b));
    (1..=1000).contains(&font.weight)
        && font.stretch.is_finite()
        && font.stretch > 0.0
        && font.variations.len() <= MAX_VARIATIONS
        && font.variations.iter().all(|v| tag_ok(&v.tag) && v.value.is_finite())
        && font.synthesis.oblique_degrees.is_finite()
        && font.synthesis.oblique_degrees.abs() < 90.0
}

fn radii_ok(r: &Option<Radii>) -> bool {
    r.as_ref().is_none_or(|r| {
        [r.top_left, r.top_right, r.bottom_right, r.bottom_left]
            .iter()
            .all(|s| finite(&[s.width, s.height]) && s.width >= 0.0 && s.height >= 0.0)
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Clip,
    Transform,
    StackingContext,
}

impl DisplayList {
    /// An empty list for a viewport, white canvas, the current version.
    pub fn new(viewport: Size) -> DisplayList {
        DisplayList {
            version: FormatVersion::CURRENT,
            viewport,
            size: viewport,
            background: Color::WHITE,
            fonts: Vec::new(),
            images: Vec::new(),
            items: Vec::new(),
        }
    }

    pub fn push(&mut self, item: DisplayItem) {
        self.items.push(item);
    }

    /// The font's index, adding it to the table when it is not there yet.
    pub fn add_font(&mut self, font: FontDescriptor) -> FontIndex {
        if let Some(i) = self.fonts.iter().position(|f| *f == font) {
            return FontIndex(i as u32);
        }
        self.fonts.push(font);
        FontIndex((self.fonts.len() - 1) as u32)
    }

    /// The image's index, adding it to the table when it is not there yet.
    pub fn add_image(&mut self, image: ImageDescriptor) -> ImageIndex {
        if let Some(i) = self.images.iter().position(|m| *m == image) {
            return ImageIndex(i as u32);
        }
        self.images.push(image);
        ImageIndex((self.images.len() - 1) as u32)
    }

    /// Checks what a drawer relies on: balanced, nested pushes and pops no deeper than
    /// [`MAX_DEPTH`]; table indexes in range; finite numbers, sizes not negative, opacity in
    /// 0 to 1; one cluster per glyph, each inside its text; font table entries in range.
    pub fn validate(&self) -> Result<(), ValidationError> {
        let header = [
            self.viewport.width,
            self.viewport.height,
            self.size.width,
            self.size.height,
        ];
        if !finite(&header) || header.iter().any(|v| *v < 0.0) {
            return Err(ValidationError::BadNumber(None));
        }
        if let Some(i) = self.fonts.iter().position(|f| !font_ok(f)) {
            return Err(ValidationError::BadFont(i));
        }
        let mut open: Vec<Open> = Vec::new();
        for (i, item) in self.items.iter().enumerate() {
            let bad = ValidationError::BadNumber(Some(i));
            let mut pop = |kind: Open| match open.pop() {
                Some(top) if top == kind => Ok(()),
                _ => Err(ValidationError::UnbalancedPop(i)),
            };
            let pushed = match item {
                DisplayItem::Rect { rect, radii, .. } => {
                    if !rect_ok(rect) || !radii_ok(radii) {
                        return Err(bad);
                    }
                    None
                }
                DisplayItem::Border {
                    rect, widths, radii, ..
                } => {
                    let w = widths.to_array();
                    if !rect_ok(rect) || !radii_ok(radii) || !finite(&w) || w.iter().any(|v| *v < 0.0) {
                        return Err(bad);
                    }
                    None
                }
                DisplayItem::Text(run) => {
                    if run.font.0 as usize >= self.fonts.len() {
                        return Err(ValidationError::IndexOutOfRange(i));
                    }
                    let numbers = run.glyphs.iter().flat_map(|g| [g.x, g.y]);
                    if !finite(&[run.size, run.origin.x, run.origin.y])
                        || run.size < 0.0
                        || !numbers.into_iter().all(f32::is_finite)
                    {
                        return Err(bad);
                    }
                    if run.clusters.len() != run.glyphs.len()
                        || run.clusters.iter().any(|&c| !run.text.is_char_boundary(c as usize))
                    {
                        return Err(ValidationError::BadClusters(i));
                    }
                    None
                }
                DisplayItem::Image { image, rect, .. } => {
                    if image.0 as usize >= self.images.len() {
                        return Err(ValidationError::IndexOutOfRange(i));
                    }
                    if !rect_ok(rect) {
                        return Err(bad);
                    }
                    None
                }
                DisplayItem::PushClip { rect, radii } => {
                    if !rect_ok(rect) || !radii_ok(radii) {
                        return Err(bad);
                    }
                    Some(Open::Clip)
                }
                DisplayItem::PushTransform { matrix } => {
                    if !finite(matrix) {
                        return Err(bad);
                    }
                    Some(Open::Transform)
                }
                DisplayItem::PushStackingContext { opacity, .. } => {
                    if !(0.0..=1.0).contains(opacity) {
                        return Err(bad);
                    }
                    Some(Open::StackingContext)
                }
                DisplayItem::PopClip => {
                    pop(Open::Clip)?;
                    None
                }
                DisplayItem::PopTransform => {
                    pop(Open::Transform)?;
                    None
                }
                DisplayItem::PopStackingContext => {
                    pop(Open::StackingContext)?;
                    None
                }
            };
            if let Some(kind) = pushed {
                if open.len() >= MAX_DEPTH {
                    return Err(ValidationError::TooDeep(i));
                }
                open.push(kind);
            }
        }
        if open.is_empty() {
            Ok(())
        } else {
            Err(ValidationError::Unclosed(open.len()))
        }
    }

    /// The JSON form, indented.
    pub fn to_json(&self) -> String {
        // every field serializes; only a map with non-string keys could fail, and there is none
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Reads the JSON form: version checked, then validated.
    pub fn from_json(json: &str) -> Result<DisplayList, FormatError> {
        let list: DisplayList = serde_json::from_str(json).map_err(|e| FormatError::Json(e.to_string()))?;
        list.checked()
    }

    /// The binary form: [`MAGIC`], the version (major then minor, little-endian `u16`s),
    /// then the list in postcard.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&self.version.major.to_le_bytes());
        out.extend_from_slice(&self.version.minor.to_le_bytes());
        // postcard fails only on types it cannot represent (maps of unknown length,
        // deserialize_any), and the format has none
        out.extend(postcard::to_allocvec(self).unwrap_or_default());
        out
    }

    /// Reads the binary form: magic and version checked before anything else is read, then
    /// validated.
    pub fn from_bytes(bytes: &[u8]) -> Result<DisplayList, FormatError> {
        if bytes.len() < 8 || bytes[..4] != MAGIC {
            return Err(FormatError::BadMagic);
        }
        let version = FormatVersion {
            major: u16::from_le_bytes([bytes[4], bytes[5]]),
            minor: u16::from_le_bytes([bytes[6], bytes[7]]),
        };
        if !FormatVersion::CURRENT.reads(version) {
            return Err(FormatError::Version(version));
        }
        let list: DisplayList = postcard::from_bytes(&bytes[8..]).map_err(|e| FormatError::Binary(e.to_string()))?;
        if list.version != version {
            return Err(FormatError::Binary(
                "the header's version and the list's differ".to_string(),
            ));
        }
        list.checked()
    }

    fn checked(self) -> Result<DisplayList, FormatError> {
        if !FormatVersion::CURRENT.reads(self.version) {
            return Err(FormatError::Version(self.version));
        }
        self.validate().map_err(FormatError::Invalid)?;
        Ok(self)
    }
}

/// FNV-1a over the bytes (64 bits): fonts' and images' identity in the tables. The text
/// crate computes the same for its faces.
pub fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DisplayList {
        let mut list = DisplayList::new(Size {
            width: 800.0,
            height: 600.0,
        });
        let font = list.add_font(FontDescriptor {
            family: "Liminal Fixed".into(),
            postscript_name: "LiminalFixed".into(),
            weight: 400,
            style: FontStyle::Normal,
            stretch: 100.0,
            face_index: 0,
            fingerprint: fingerprint(b"face"),
            source: FontSource::Builtin("fixed".into()),
            variations: vec![FontVariation {
                tag: "wght".into(),
                value: 700.0,
            }],
            synthesis: FontSynthesis {
                bold: false,
                oblique_degrees: 14.0,
            },
        });
        let image = list.add_image(ImageDescriptor {
            url: "file:///a.png".into(),
            media_type: Some("image/png".into()),
            width: 2,
            height: 2,
            fingerprint: None,
        });
        list.push(DisplayItem::PushStackingContext {
            z_index: 0,
            opacity: 1.0,
        });
        list.push(DisplayItem::Rect {
            rect: Rect::new(0.0, 0.0, 100.0, 50.0),
            color: Color::rgba(255, 0, 0, 255),
            radii: None,
        });
        list.push(DisplayItem::PushClip {
            rect: Rect::new(0.0, 0.0, 50.0, 50.0),
            radii: Some(Radii::default()),
        });
        list.push(DisplayItem::Border {
            rect: Rect::new(0.0, 0.0, 100.0, 50.0),
            widths: Sides::all(1.0),
            styles: Sides::all(BorderStyle::Solid),
            colors: Sides::all(Color::BLACK),
            radii: None,
        });
        list.push(DisplayItem::Text(TextRun {
            font,
            size: 16.0,
            color: Color::BLACK,
            origin: Point { x: 0.0, y: 12.8 },
            glyphs: vec![
                Glyph {
                    id: 104,
                    x: 0.0,
                    y: 0.0,
                },
                Glyph {
                    id: 105,
                    x: 16.0,
                    y: 0.0,
                },
            ],
            text: "hi".into(),
            clusters: vec![0, 1],
        }));
        list.push(DisplayItem::PopClip);
        list.push(DisplayItem::PushTransform {
            matrix: [1.0, 0.0, 0.0, 1.0, 10.0, 10.0],
        });
        list.push(DisplayItem::Image {
            image,
            rect: Rect::new(0.0, 0.0, 2.0, 2.0),
            rendering: ImageRendering::Pixelated,
        });
        list.push(DisplayItem::PopTransform);
        list.push(DisplayItem::PopStackingContext);
        list
    }

    #[test]
    fn both_forms_round_trip() {
        let list = sample();
        assert_eq!(list.validate(), Ok(()));
        assert_eq!(DisplayList::from_json(&list.to_json()), Ok(list.clone()));
        let bytes = list.to_bytes();
        assert_eq!(&bytes[..8], b"LHDL\x00\x00\x01\x00");
        assert_eq!(DisplayList::from_bytes(&bytes), Ok(list));
    }

    #[test]
    fn tables_hold_each_entry_once() {
        let mut list = sample();
        let font = list.fonts[0].clone();
        assert_eq!(list.add_font(font), FontIndex(0));
        assert_eq!(list.fonts.len(), 1);
    }

    #[test]
    fn readers_refuse_other_versions_and_bad_bytes() {
        let mut bytes = sample().to_bytes();
        bytes[4] = 1;
        assert_eq!(
            DisplayList::from_bytes(&bytes),
            Err(FormatError::Version(FormatVersion { major: 1, minor: 1 }))
        );
        assert_eq!(DisplayList::from_bytes(b"PNG\0\0\0\0\0"), Err(FormatError::BadMagic));
        assert!(matches!(
            DisplayList::from_bytes(b"LHDL\0\0\x01\0\xff"),
            Err(FormatError::Binary(_))
        ));
        let mut newer = sample();
        newer.version.minor = 2;
        assert_eq!(
            DisplayList::from_json(&newer.to_json()),
            Err(FormatError::Version(FormatVersion { major: 0, minor: 2 }))
        );
    }

    #[test]
    fn validation_finds_what_a_drawer_relies_on() {
        let mut list = sample();
        list.items.pop();
        assert_eq!(list.validate(), Err(ValidationError::Unclosed(1)));
        let mut list = sample();
        list.items.insert(0, DisplayItem::PopClip);
        assert_eq!(list.validate(), Err(ValidationError::UnbalancedPop(0)));
        let mut list = sample();
        list.items.swap(5, 9);
        assert_eq!(list.validate(), Err(ValidationError::UnbalancedPop(5)));
        let mut list = sample();
        list.fonts.clear();
        assert_eq!(list.validate(), Err(ValidationError::IndexOutOfRange(4)));
        let mut list = sample();
        if let DisplayItem::Text(run) = &mut list.items[4] {
            run.clusters = vec![0, 7];
        }
        assert_eq!(list.validate(), Err(ValidationError::BadClusters(4)));
        let mut list = sample();
        list.items[1] = DisplayItem::Rect {
            rect: Rect::new(f32::NAN, 0.0, 1.0, 1.0),
            color: Color::BLACK,
            radii: None,
        };
        assert_eq!(list.validate(), Err(ValidationError::BadNumber(Some(1))));
        let mut deep = DisplayList::new(Size::default());
        let push = DisplayItem::PushTransform {
            matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        };
        deep.items = std::iter::repeat_n(push, MAX_DEPTH + 1).collect();
        assert_eq!(deep.validate(), Err(ValidationError::TooDeep(MAX_DEPTH)));
    }

    #[test]
    fn font_entries_are_checked() {
        let bad: [fn(&mut FontDescriptor); 7] = [
            |f| f.weight = 0,
            |f| f.stretch = f32::NAN,
            |f| f.variations[0].tag = "wgh".into(),
            |f| f.variations[0].tag = "wg\u{e9}".into(),
            |f| f.variations[0].value = f32::INFINITY,
            |f| f.synthesis.oblique_degrees = 90.0,
            |f| {
                f.variations = (0..=MAX_VARIATIONS)
                    .map(|_| FontVariation {
                        tag: "wght".into(),
                        value: 400.0,
                    })
                    .collect()
            },
        ];
        for (i, spoil) in bad.iter().enumerate() {
            let mut list = sample();
            spoil(&mut list.fonts[0]);
            assert_eq!(list.validate(), Err(ValidationError::BadFont(0)), "case {i}");
        }
    }
}
