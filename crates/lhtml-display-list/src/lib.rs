//! plugin-xiu-html's display list: what a page draws, as a flat list of paint commands in
//! painting order, which Xiu draws with wgpu natively and in WASM, and over Liminal Net
//! (D19).
//!
//! # What this crate owns
//!
//! - The format: [`DisplayList`] with its items ([`DisplayItem`]), its font and image
//!   tables, the canvas background, and its [`FormatVersion`], with the rules by which it
//!   may change (on [`FormatVersion`]): a later minor version only appends.
//! - Its two encodings: JSON ([`DisplayList::to_json`], for people, tests and fixtures) and
//!   binary ([`DisplayList::to_bytes`]: the magic `LHDL`, the version as two little-endian
//!   `u16`s, then the list's parts in postcard), each read back version first, then
//!   validated. The 0.1 and 0.2 fixtures in `fixtures/` are what every later reader must
//!   read.
//! - Identity ([`Fingerprint`]): fonts and images are named by the SHA-256 of their bytes.
//! - Validation ([`DisplayList::validate`]): pushes and pops balanced and nested, indexes
//!   inside their tables, numbers finite and bounded, and the limits a drawer allocates by
//!   ([`MAX_ITEMS`], [`MAX_GLYPHS`], [`MAX_RUN_GLYPHS`], [`MAX_TEXT_SIZE`], [`MAX_LAYERS`],
//!   [`MAX_DEPTH`]). A receiver validates before drawing.
//!
//! # What it must not do
//!
//! - Depend on the rest of the engine: it is the boundary. Xiu depends on this crate (with
//!   serde, postcard and sha2) alone.
//! - Carry pixels or font files: the tables name fonts and images by fingerprint; how the
//!   drawer gets their bytes is T31's decision (DESIGN.md).
//! - Carry anything that does not draw: no DOM, no styles, no script.
//! - Vouch for its bytes: neither form has a checksum, and a flipped bit can still decode
//!   to a list that validates and draws something else. Integrity and authenticity are the
//!   transport's (Liminal Net's channel, a file system's own checks).
//!
//! Units are CSS px as `f32`, y down, with the document's top left at the origin; colours
//! are sRGB, RGBA8 with straight alpha. Items draw in list order, later over earlier.

#![forbid(unsafe_code)]

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

/// The binary form's first four bytes.
pub const MAGIC: [u8; 4] = *b"LHDL";

/// The most pushes open at once (clips, transforms and stacking contexts together).
pub const MAX_DEPTH: usize = 1024;

/// The most stacking contexts with an opacity below 1 open at once: each is a layer the
/// drawer composites, an offscreen target as large as what it covers.
pub const MAX_LAYERS: usize = 32;

/// The most items in a list. The binary reader checks the count before it reads an item,
/// so a short list cannot claim a large allocation.
pub const MAX_ITEMS: usize = 1 << 20;

/// The most glyphs in all the runs together.
pub const MAX_GLYPHS: usize = 1 << 22;

/// The most glyphs in one run.
pub const MAX_RUN_GLYPHS: usize = 1 << 16;

/// The largest text, in px: a glyph costs its size squared to rasterize.
pub const MAX_TEXT_SIZE: f32 = 10_000.0;

/// The largest magnitude of any number but opacity and text size (coordinates, sizes,
/// widths, radii, matrix entries): 2^30, so that a drawer's arithmetic on them stays
/// finite.
pub const MAX_COORDINATE: f32 = 1_073_741_824.0;

/// The most entries in the font table, and in the image table.
pub const MAX_FONTS: usize = 1 << 16;
pub const MAX_IMAGES: usize = 1 << 16;

/// The most variation axes a font table entry sets (OpenType fonts have a handful).
pub const MAX_VARIATIONS: usize = 64;

/// The roles an [`AccessibleRegion`] may have (0.2): the elements' and their parts'.
pub const ROLES: &[&str] = &[
    "button",
    "complementary",
    "img",
    "link",
    "list",
    "menu",
    "menuitem",
    "status",
    "tab",
    "tablist",
    "tabpanel",
];

/// The most bytes of one [`AccessibleRegion`]'s name.
pub const MAX_NAME_BYTES: usize = 4096;

/// The most bytes of all the regions' names together.
pub const MAX_NAMES_BYTES: usize = 1 << 24;

/// The format's version. A reader reads its own major version, at its own minor version or
/// below.
///
/// # How the format may change
///
/// postcard, the binary form, is not self-describing: a reader decodes by the shape it
/// knows, so a field added to an existing struct would make every older list decode into
/// garbage. So a minor version (0.1 to 0.2) only appends:
///
/// - new variants at the end of [`DisplayItem`], or of any other enum of the format;
/// - new top-level tables at the end of the list: in JSON with `#[serde(default)]`, in the
///   binary form as parts after the last one, read only from lists of the minor version
///   that added them ([`DisplayList::from_bytes`]).
///
/// It never adds a field to an existing struct or variant, and never reorders, removes or
/// retypes anything; a new field is a new item variant, or a table beside the items keyed by
/// item index. Its limits may grow, never shrink. Anything else is a major version. Every
/// later reader of major version 0 reads the 0.1 fixtures (`fixtures/0.1`, checked by
/// `tests/format_0_1.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FormatVersion {
    pub major: u16,
    pub minor: u16,
}

impl FormatVersion {
    pub const CURRENT: FormatVersion = FormatVersion { major: 0, minor: 2 };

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

/// The SHA-256 of a font file's or an image's bytes: its identity in the tables, which a
/// drawer checks bytes against and keys what it holds by. JSON writes it as 64 lower-case
/// hexadecimal digits, the binary form as its 32 bytes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fingerprint(pub [u8; 32]);

impl Fingerprint {
    /// The fingerprint of these bytes.
    pub fn of(bytes: &[u8]) -> Fingerprint {
        Fingerprint(Sha256::digest(bytes).into())
    }

    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Reads 64 hexadecimal digits (either case).
    pub fn from_hex(text: &str) -> Option<Fingerprint> {
        let digits = text.as_bytes();
        if digits.len() != 64 {
            return None;
        }
        let mut out = [0u8; 32];
        for (byte, pair) in out.iter_mut().zip(digits.chunks(2)) {
            let pair = std::str::from_utf8(pair).ok()?;
            *byte = u8::from_str_radix(pair, 16).ok()?;
        }
        Some(Fingerprint(out))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({})", self.to_hex())
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for Fingerprint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            serializer.serialize_str(&self.to_hex())
        } else {
            self.0.serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for Fingerprint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if deserializer.is_human_readable() {
            let text = String::deserialize(deserializer)?;
            Fingerprint::from_hex(&text)
                .ok_or_else(|| serde::de::Error::custom("a fingerprint is 64 hexadecimal digits"))
        } else {
            <[u8; 32]>::deserialize(deserializer).map(Fingerprint)
        }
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

/// Shaped text in one font instance, size and colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextRun {
    pub font: FontIndex,
    /// The font size in px, from 0 to [`MAX_TEXT_SIZE`].
    pub size: f32,
    pub color: Color,
    /// Where the run's baseline starts.
    pub origin: Point,
    /// In visual order; at most [`MAX_RUN_GLYPHS`].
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

/// A paint command. Every rectangle, a clip's too, is in the space the transforms pushed
/// before it make: a clip moves with the current transform, and stays where it was put when
/// a later transform is pushed inside it.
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
    /// Clips what follows, up to the matching pop, to `rect` (rounded when `radii` is given),
    /// intersected with the clips open around it.
    PushClip {
        rect: Rect,
        radii: Option<Radii>,
    },
    PopClip,
    /// Transforms what follows, up to the matching pop, by the 2D affine matrix
    /// `[a, b, c, d, e, f]`: x' = a x + c y + e, y' = b x + d y + f, after the transforms
    /// open around it. 2D only: CSS's 3D transforms will be an item of their own (a 4x4
    /// matrix) in a later minor version.
    PushTransform {
        matrix: [f32; 6],
    },
    PopTransform,
    /// What follows, up to the matching pop, is one stacking context, composited as a group
    /// with `opacity` (below 1, a layer: at most [`MAX_LAYERS`] open at once). Items are
    /// already in painting order: `z_index` is for inspection.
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
    /// The font file's: glyph ids mean something only in that file.
    pub fingerprint: Fingerprint,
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
    /// The image's bytes' (as fetched, before decoding), when the engine had them.
    pub fingerprint: Option<Fingerprint>,
}

/// Semantic regions in document coordinates. A wrapped control may have several regions.
/// Its role is one of [`ROLES`]; its name at most [`MAX_NAME_BYTES`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccessibleRegion {
    pub node: u32,
    pub role: String,
    pub name: String,
    pub bounds: Rect,
    pub focused: bool,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
}

/// A page's paint commands, ready to draw.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisplayList {
    pub version: FormatVersion,
    /// The viewport the list was laid out for.
    pub viewport: Size,
    /// The document's size: its scrollable area, at least the viewport.
    pub size: Size,
    /// The canvas's colour, under everything across the whole canvas (the root's or the
    /// body's background, CSS Backgrounds 3, 2.11.2). It may be transparent: what shows
    /// through is the drawer's (a browser's white; whatever is behind the page in Xiu's
    /// scene; the CLI draws white).
    pub background: Color,
    pub fonts: Vec<FontDescriptor>,
    pub images: Vec<ImageDescriptor>,
    pub items: Vec<DisplayItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accessibility: Vec<AccessibleRegion>,
}

/// Why a list could not be read.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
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
#[non_exhaustive]
pub enum ValidationError {
    /// A pop with nothing of its kind open on top.
    UnbalancedPop(usize),
    /// Pushes still open at the end (how many).
    Unclosed(usize),
    /// More than [`MAX_DEPTH`] pushes open.
    TooDeep(usize),
    /// More than [`MAX_LAYERS`] stacking contexts with an opacity below 1 open.
    TooManyLayers(usize),
    /// A font or image index past its table.
    IndexOutOfRange(usize),
    /// A number not finite or out of its range: a coordinate or size past
    /// [`MAX_COORDINATE`], a size or width below 0, text above [`MAX_TEXT_SIZE`], an opacity
    /// outside 0 to 1 (`None`: the list's header).
    BadNumber(Option<usize>),
    /// A run whose glyphs and clusters differ in number, or a cluster past its text.
    BadClusters(usize),
    /// A font table entry out of range: its weight, stretch, variations or synthesis (the
    /// number is the entry's index in the font table).
    BadFont(usize),
    /// Past a size limit: more than [`MAX_ITEMS`] items, [`MAX_FONTS`] fonts or
    /// [`MAX_IMAGES`] images (`None`), or a run past [`MAX_RUN_GLYPHS`] or the glyphs past
    /// [`MAX_GLYPHS`] (the item).
    TooLarge(Option<usize>),
    /// An accessible region (the number is its index) whose role is not one of [`ROLES`],
    /// whose name is longer than [`MAX_NAME_BYTES`], or past [`MAX_NAMES_BYTES`] of names.
    BadRegion(usize),
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ValidationError::UnbalancedPop(i) => write!(f, "item {i} pops what is not open"),
            ValidationError::Unclosed(n) => write!(f, "{n} pushes left open"),
            ValidationError::TooDeep(i) => write!(f, "item {i} opens more than {MAX_DEPTH} levels"),
            ValidationError::TooManyLayers(i) => write!(f, "item {i} opens more than {MAX_LAYERS} layers"),
            ValidationError::IndexOutOfRange(i) => write!(f, "item {i} names a font or image past its table"),
            ValidationError::BadNumber(Some(i)) => write!(f, "item {i} has a number out of range"),
            ValidationError::BadNumber(None) => f.write_str("the header has a number out of range"),
            ValidationError::BadClusters(i) => write!(f, "item {i}'s clusters do not match its glyphs"),
            ValidationError::BadFont(i) => write!(f, "font table entry {i} is out of range"),
            ValidationError::TooLarge(Some(i)) => write!(f, "item {i} passes the glyph limits"),
            ValidationError::TooLarge(None) => f.write_str("too many items, fonts or images"),
            ValidationError::BadRegion(i) => write!(f, "accessible region {i} has an unknown role or a name too long"),
        }
    }
}

impl std::error::Error for ValidationError {}

/// Every number finite and within [`MAX_COORDINATE`].
fn bounded(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE)
}

fn size_ok(s: &Size) -> bool {
    bounded(&[s.width, s.height]) && s.width >= 0.0 && s.height >= 0.0
}

fn rect_ok(r: &Rect) -> bool {
    bounded(&[r.x, r.y, r.width, r.height]) && r.width >= 0.0 && r.height >= 0.0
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
            .all(size_ok)
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Clip,
    Transform,
    /// Whether it is a layer (an opacity below 1).
    StackingContext(bool),
}

/// A reader of the binary form's parts, in order.
struct Parts<'a> {
    bytes: &'a [u8],
}

impl<'a> Parts<'a> {
    fn take<T: Deserialize<'a>>(&mut self, what: &str) -> Result<T, FormatError> {
        let (value, rest) =
            postcard::take_from_bytes(self.bytes).map_err(|e| FormatError::Binary(format!("{what}: {e}")))?;
        self.bytes = rest;
        Ok(value)
    }

    /// A sequence's length (postcard's: LEB128), refused past `limit` before anything is
    /// allocated for it.
    fn length(&mut self, what: &str, limit: usize) -> Result<usize, FormatError> {
        let mut value: u64 = 0;
        for i in 0..10 {
            let Some((&byte, rest)) = self.bytes.split_first() else {
                break;
            };
            self.bytes = rest;
            value |= u64::from(byte & 0x7f) << (7 * i);
            if byte & 0x80 == 0 {
                return match usize::try_from(value) {
                    Ok(n) if n <= limit => Ok(n),
                    _ => Err(FormatError::Invalid(ValidationError::TooLarge(None))),
                };
            }
        }
        Err(FormatError::Binary(format!("{what}: a bad length")))
    }

    fn finish(self) -> Result<(), FormatError> {
        if self.bytes.is_empty() {
            Ok(())
        } else {
            Err(FormatError::Binary(format!(
                "{} bytes after the last part",
                self.bytes.len()
            )))
        }
    }
}

impl DisplayList {
    /// An empty list for a viewport, at the current version, its canvas transparent.
    pub fn new(viewport: Size) -> DisplayList {
        DisplayList {
            version: FormatVersion::CURRENT,
            viewport,
            size: viewport,
            background: Color::TRANSPARENT,
            fonts: Vec::new(),
            images: Vec::new(),
            items: Vec::new(),
            accessibility: Vec::new(),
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
    /// [`MAX_DEPTH`], layers no deeper than [`MAX_LAYERS`]; table indexes in range; numbers
    /// finite and within [`MAX_COORDINATE`], sizes not negative, opacity in 0 to 1, text no
    /// larger than [`MAX_TEXT_SIZE`]; one cluster per glyph, each inside its text; font table
    /// entries in range; no more items, glyphs, fonts or images than the limits.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.accessibility.len() > MAX_ITEMS || (self.version.minor < 2 && !self.accessibility.is_empty()) {
            return Err(ValidationError::TooLarge(None));
        }
        if self.accessibility.iter().any(|a| !rect_ok(&a.bounds)) {
            return Err(ValidationError::BadNumber(None));
        }
        let mut names = 0;
        for (i, region) in self.accessibility.iter().enumerate() {
            names += region.name.len();
            if !ROLES.contains(&region.role.as_str()) || region.name.len() > MAX_NAME_BYTES || names > MAX_NAMES_BYTES {
                return Err(ValidationError::BadRegion(i));
            }
        }
        if !size_ok(&self.viewport) || !size_ok(&self.size) {
            return Err(ValidationError::BadNumber(None));
        }
        if self.items.len() > MAX_ITEMS || self.fonts.len() > MAX_FONTS || self.images.len() > MAX_IMAGES {
            return Err(ValidationError::TooLarge(None));
        }
        if let Some(i) = self.fonts.iter().position(|f| !font_ok(f)) {
            return Err(ValidationError::BadFont(i));
        }
        let mut open: Vec<Open> = Vec::new();
        let mut layers = 0;
        let mut glyphs = 0;
        for (i, item) in self.items.iter().enumerate() {
            let bad = ValidationError::BadNumber(Some(i));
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
                    if !rect_ok(rect) || !radii_ok(radii) || !bounded(&w) || w.iter().any(|v| *v < 0.0) {
                        return Err(bad);
                    }
                    None
                }
                DisplayItem::Text(run) => {
                    if run.font.0 as usize >= self.fonts.len() {
                        return Err(ValidationError::IndexOutOfRange(i));
                    }
                    glyphs += run.glyphs.len();
                    if run.glyphs.len() > MAX_RUN_GLYPHS || glyphs > MAX_GLYPHS {
                        return Err(ValidationError::TooLarge(Some(i)));
                    }
                    let positions = run.glyphs.iter().all(|g| bounded(&[g.x, g.y]));
                    if !(0.0..=MAX_TEXT_SIZE).contains(&run.size)
                        || !bounded(&[run.origin.x, run.origin.y])
                        || !positions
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
                    if !bounded(matrix) {
                        return Err(bad);
                    }
                    Some(Open::Transform)
                }
                DisplayItem::PushStackingContext { opacity, .. } => {
                    if !(0.0..=1.0).contains(opacity) {
                        return Err(bad);
                    }
                    Some(Open::StackingContext(*opacity < 1.0))
                }
                DisplayItem::PopClip | DisplayItem::PopTransform | DisplayItem::PopStackingContext => {
                    let top = open.pop();
                    let matched = matches!(
                        (item, top),
                        (DisplayItem::PopClip, Some(Open::Clip))
                            | (DisplayItem::PopTransform, Some(Open::Transform))
                            | (DisplayItem::PopStackingContext, Some(Open::StackingContext(_)))
                    );
                    if !matched {
                        return Err(ValidationError::UnbalancedPop(i));
                    }
                    if top == Some(Open::StackingContext(true)) {
                        layers -= 1;
                    }
                    None
                }
            };
            if let Some(kind) = pushed {
                if open.len() >= MAX_DEPTH {
                    return Err(ValidationError::TooDeep(i));
                }
                if kind == Open::StackingContext(true) {
                    layers += 1;
                    if layers > MAX_LAYERS {
                        return Err(ValidationError::TooManyLayers(i));
                    }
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

    /// Reads the JSON form: the version first (a newer list's new items are refused as a
    /// version, not as bad JSON), then the list, then validated.
    pub fn from_json(json: &str) -> Result<DisplayList, FormatError> {
        #[derive(Deserialize)]
        struct Header {
            version: FormatVersion,
        }
        let header: Header = serde_json::from_str(json).map_err(|e| FormatError::Json(e.to_string()))?;
        if !FormatVersion::CURRENT.reads(header.version) {
            return Err(FormatError::Version(header.version));
        }
        let list: DisplayList = serde_json::from_str(json).map_err(|e| FormatError::Json(e.to_string()))?;
        list.checked()
    }

    /// The binary form: [`MAGIC`], the version (major then minor, little-endian `u16`s),
    /// then the list's parts in postcard, one after another: the viewport, the size, the
    /// background, the font table, the image table and the items (the version is the
    /// header's alone). A later minor version appends its parts after these.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&self.version.major.to_le_bytes());
        out.extend_from_slice(&self.version.minor.to_le_bytes());
        // postcard fails only on types it cannot represent (maps of unknown length,
        // deserialize_any), and the format has none
        let mut part = |bytes: postcard::Result<Vec<u8>>| out.extend(bytes.unwrap_or_default());
        part(postcard::to_allocvec(&self.viewport));
        part(postcard::to_allocvec(&self.size));
        part(postcard::to_allocvec(&self.background));
        part(postcard::to_allocvec(&self.fonts));
        part(postcard::to_allocvec(&self.images));
        part(postcard::to_allocvec(&self.items));
        if self.version.minor >= 2 {
            part(postcard::to_allocvec(&self.accessibility));
        }
        out
    }

    /// Reads the binary form: magic and version checked before anything else is read; then
    /// the parts of that version, the items' count checked against [`MAX_ITEMS`] before
    /// any is read; nothing may be left over; then validated.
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
        let mut parts = Parts { bytes: &bytes[8..] };
        let viewport = parts.take("the viewport")?;
        let size = parts.take("the size")?;
        let background = parts.take("the background")?;
        let fonts = parts.take("the font table")?;
        let images = parts.take("the image table")?;
        let count = parts.length("the items", MAX_ITEMS)?;
        let mut items = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            items.push(parts.take("an item")?);
        }
        let mut accessibility = Vec::new();
        if version.minor >= 2 {
            for _ in 0..parts.length("accessible regions", MAX_ITEMS)? {
                accessibility.push(parts.take("an accessible region")?);
            }
        }
        parts.finish()?;
        DisplayList {
            version,
            viewport,
            size,
            background,
            fonts,
            images,
            items,
            accessibility,
        }
        .checked()
    }

    fn checked(self) -> Result<DisplayList, FormatError> {
        if !FormatVersion::CURRENT.reads(self.version) {
            return Err(FormatError::Version(self.version));
        }
        self.validate().map_err(FormatError::Invalid)?;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(role: &str, name: &str) -> AccessibleRegion {
        AccessibleRegion {
            node: 1,
            role: role.into(),
            name: name.into(),
            bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            focused: false,
            selected: None,
            expanded: None,
        }
    }

    /// M9 of the T32 review: regions are checked as strictly as items.
    #[test]
    fn accessible_regions_are_validated() {
        let mut list = DisplayList::new(Size {
            width: 100.0,
            height: 100.0,
        });
        list.accessibility = ROLES.iter().map(|r| region(r, "a name")).collect();
        list.accessibility.push(region("button", &"n".repeat(MAX_NAME_BYTES)));
        assert_eq!(list.validate(), Ok(()));
        assert_eq!(DisplayList::from_bytes(&list.to_bytes()), Ok(list.clone()));
        let refused = |change: &dyn Fn(&mut DisplayList)| {
            let mut bad = list.clone();
            change(&mut bad);
            let error = bad.validate().unwrap_err();
            assert_eq!(
                DisplayList::from_bytes(&bad.to_bytes()),
                Err(FormatError::Invalid(error))
            );
            error
        };
        assert_eq!(
            refused(&|l| l.accessibility[2].role = "script".into()),
            ValidationError::BadRegion(2)
        );
        assert_eq!(
            refused(&|l| l.accessibility[0].role = "button ".repeat(10)),
            ValidationError::BadRegion(0)
        );
        assert_eq!(
            refused(&|l| l.accessibility[1].name = "n".repeat(MAX_NAME_BYTES + 1)),
            ValidationError::BadRegion(1)
        );
        assert_eq!(
            refused(&|l| l.accessibility[3].bounds.width = f32::NAN),
            ValidationError::BadNumber(None)
        );
        assert_eq!(
            refused(&|l| l.accessibility[3].bounds.x = MAX_COORDINATE * 2.0),
            ValidationError::BadNumber(None)
        );
        // the names together
        let mut many = list.clone();
        let count = MAX_NAMES_BYTES / MAX_NAME_BYTES + 1;
        many.accessibility = vec![region("link", &"n".repeat(MAX_NAME_BYTES)); count];
        assert_eq!(many.validate(), Err(ValidationError::BadRegion(count - 1)));
        // a 0.1 list has none
        let mut old = list.clone();
        old.version = FormatVersion { major: 0, minor: 1 };
        assert_eq!(old.validate(), Err(ValidationError::TooLarge(None)));
        old.accessibility.clear();
        assert_eq!(old.validate(), Ok(()));
    }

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
            fingerprint: Fingerprint::of(b"face"),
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
        assert_eq!(&bytes[..8], b"LHDL\x00\x00\x02\x00");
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
    fn fingerprints_are_sha256_and_hex_in_json() {
        assert_eq!(
            Fingerprint::of(b"").to_hex(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let abc = Fingerprint::of(b"abc");
        assert_eq!(
            abc.to_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(Fingerprint::from_hex(&abc.to_hex().to_uppercase()), Some(abc));
        assert_eq!(Fingerprint::from_hex("ba78"), None);
        assert_eq!(Fingerprint::from_hex(&"g".repeat(64)), None);
        assert_eq!(serde_json::to_string(&abc).unwrap(), format!("\"{}\"", abc.to_hex()));
        // the binary form: the 32 bytes as they are
        assert_eq!(postcard::to_allocvec(&abc).unwrap(), abc.0.to_vec());
    }

    #[test]
    fn readers_refuse_other_versions_and_bad_bytes() {
        let mut bytes = sample().to_bytes();
        bytes[4] = 1;
        assert_eq!(
            DisplayList::from_bytes(&bytes),
            Err(FormatError::Version(FormatVersion { major: 1, minor: 2 }))
        );
        assert_eq!(DisplayList::from_bytes(b"PNG\0\0\0\0\0"), Err(FormatError::BadMagic));
        assert!(matches!(
            DisplayList::from_bytes(b"LHDL\0\0\x01\0\xff"),
            Err(FormatError::Binary(_))
        ));
        let mut longer = sample().to_bytes();
        longer.push(0);
        assert!(matches!(DisplayList::from_bytes(&longer), Err(FormatError::Binary(_))));
        let mut newer = sample();
        newer.version.minor = 3;
        assert_eq!(
            DisplayList::from_json(&newer.to_json()),
            Err(FormatError::Version(FormatVersion { major: 0, minor: 3 }))
        );
        // a newer list with an item this reader does not know is refused for its version,
        // before the item is read
        let json = newer.to_json().replace("\"PopClip\"", "\"PopFilter\"");
        assert_eq!(
            DisplayList::from_json(&json),
            Err(FormatError::Version(FormatVersion { major: 0, minor: 3 }))
        );
    }

    /// A list that claims more items than MAX_ITEMS is refused from its count, before
    /// anything is allocated for them: each pop is one byte in the binary form.
    #[test]
    fn the_item_count_is_checked_before_reading() {
        let mut list = DisplayList::new(Size::default());
        list.version.minor = 1;
        let mut bytes = list.to_bytes();
        // the empty item table is its last byte, a zero count
        assert_eq!(bytes.pop(), Some(0));
        let mut count = MAX_ITEMS as u64 + 1;
        while count >= 0x80 {
            bytes.push((count as u8 & 0x7f) | 0x80);
            count >>= 7;
        }
        bytes.push(count as u8);
        assert_eq!(
            DisplayList::from_bytes(&bytes),
            Err(FormatError::Invalid(ValidationError::TooLarge(None)))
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

    /// The review's case: a run at 1e30 px validated, and 1,024 nested opacity groups,
    /// each a full-size layer for Xiu.
    #[test]
    fn what_a_drawer_allocates_for_is_bounded() {
        let mut list = sample();
        if let DisplayItem::Text(run) = &mut list.items[4] {
            run.size = 1e30;
        }
        assert_eq!(list.validate(), Err(ValidationError::BadNumber(Some(4))));
        let mut list = sample();
        if let DisplayItem::Text(run) = &mut list.items[4] {
            run.glyphs = vec![run.glyphs[0]; MAX_RUN_GLYPHS + 1];
            run.clusters = vec![0; MAX_RUN_GLYPHS + 1];
        }
        assert_eq!(list.validate(), Err(ValidationError::TooLarge(Some(4))));
        let mut list = sample();
        list.items[1] = DisplayItem::Rect {
            rect: Rect::new(0.0, 0.0, MAX_COORDINATE * 2.0, 1.0),
            color: Color::BLACK,
            radii: None,
        };
        assert_eq!(list.validate(), Err(ValidationError::BadNumber(Some(1))));
        let layer = DisplayItem::PushStackingContext {
            z_index: 0,
            opacity: 0.5,
        };
        let mut layers = DisplayList::new(Size::default());
        layers.items = std::iter::repeat_n(layer.clone(), MAX_LAYERS + 1).collect();
        assert_eq!(layers.validate(), Err(ValidationError::TooManyLayers(MAX_LAYERS)));
        // as many layers one after another as the items allow
        layers.items = (0..MAX_LAYERS * 4)
            .flat_map(|_| [layer.clone(), DisplayItem::PopStackingContext])
            .collect();
        assert_eq!(layers.validate(), Ok(()));
        let mut many = DisplayList::new(Size::default());
        many.items = vec![DisplayItem::PopClip; MAX_ITEMS + 1];
        assert_eq!(many.validate(), Err(ValidationError::TooLarge(None)));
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

    /// Why the format only appends (FormatVersion's rules), shown on postcard itself: an
    /// enum's new last variant leaves older bytes readable; a struct's new field does not,
    /// and can even decode older bytes without an error.
    #[test]
    fn postcard_reads_appended_variants_and_misreads_added_fields() {
        #[derive(Serialize)]
        enum Old {
            A(u8),
            B,
        }
        #[derive(Debug, PartialEq, Deserialize)]
        enum New {
            A(u8),
            B,
            #[allow(dead_code)]
            C(String),
        }
        let old = postcard::to_allocvec(&vec![Old::A(7), Old::B]).unwrap();
        assert_eq!(postcard::from_bytes::<Vec<New>>(&old), Ok(vec![New::A(7), New::B]));

        #[derive(Serialize)]
        struct OldRect {
            x: f32,
            w: f32,
        }
        #[derive(Debug, Deserialize)]
        struct NewRect {
            x: f32,
            #[serde(default)]
            radius: f32,
            w: f32,
        }
        let two = postcard::to_allocvec(&(OldRect { x: 1.0, w: 2.0 }, OldRect { x: 3.0, w: 4.0 })).unwrap();
        // the first rect's w is read as the new radius and the second's x as its w: no
        // error (serde's default does not help a format without field names)
        let misread: NewRect = postcard::from_bytes(&two).unwrap();
        assert_eq!((misread.x, misread.radius, misread.w), (1.0, 2.0, 3.0));
    }
}
