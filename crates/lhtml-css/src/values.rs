//! Value types shared by the properties, specified and computed, and their parsers.

use crate::syntax::{ComponentValue, Token};

/// The largest length the engine computes, in CSS px: 2^25 - 1, about where Blink's lengths
/// saturate (its 26.6 fixed-point `LayoutUnit`). Lengths, font sizes and resolved
/// percentages are clamped to it, so that sums of them stay finite: two nested
/// `padding: 2e38px` boxes made an infinite document, whose display list no reader took.
pub const MAX_LENGTH: f32 = 33_554_431.0;

/// The largest computed `font-size`, in CSS px: a glyph costs its size squared to rasterize,
/// and the display list refuses larger text (`lhtml_display_list::MAX_TEXT_SIZE`).
pub const MAX_FONT_SIZE: f32 = 10_000.0;

/// A length clamped to `-MAX_LENGTH..=MAX_LENGTH`, NaN taken as 0.
pub fn clamp_length(px: f32) -> f32 {
    if px.is_nan() {
        0.0
    } else {
        px.clamp(-MAX_LENGTH, MAX_LENGTH)
    }
}

/// A length's unit (CSS Values 4: absolute, font-relative, viewport-relative).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LengthUnit {
    Px,
    Cm,
    Mm,
    Q,
    In,
    Pt,
    Pc,
    Em,
    Rem,
    Ex,
    Ch,
    Vw,
    Vh,
    Vmin,
    Vmax,
}

impl LengthUnit {
    pub fn from_name(unit: &str) -> Option<LengthUnit> {
        let unit = unit.to_ascii_lowercase();
        Some(match unit.as_str() {
            "px" => LengthUnit::Px,
            "cm" => LengthUnit::Cm,
            "mm" => LengthUnit::Mm,
            "q" => LengthUnit::Q,
            "in" => LengthUnit::In,
            "pt" => LengthUnit::Pt,
            "pc" => LengthUnit::Pc,
            "em" => LengthUnit::Em,
            "rem" => LengthUnit::Rem,
            "ex" => LengthUnit::Ex,
            "ch" => LengthUnit::Ch,
            "vw" => LengthUnit::Vw,
            "vh" => LengthUnit::Vh,
            "vmin" => LengthUnit::Vmin,
            "vmax" => LengthUnit::Vmax,
            _ => return None,
        })
    }
}

/// Font-relative unit scales, in ems of the selected face. A missing metric uses 0.5em.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontUnitMetrics {
    pub x_height: Option<f32>,
    pub zero_advance: Option<f32>,
}

/// What resolving a length needs: the font sizes, face metrics and viewport.
#[derive(Clone, Copy)]
pub struct LengthContext<'a> {
    /// Looked up only when a declaration uses a face-dependent unit.
    pub font_metrics: &'a dyn Fn() -> FontUnitMetrics,
    /// The element's computed `font-size` (its parent's, when `font-size` itself is resolved).
    pub font_size: f32,
    /// The root element's computed `font-size`.
    pub root_font_size: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
}

/// A specified length: a number and its unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Length {
    pub value: f32,
    pub unit: LengthUnit,
}

impl Length {
    pub fn px(value: f32) -> Length {
        Length {
            value,
            unit: LengthUnit::Px,
        }
    }

    /// The length in CSS pixels, clamped to [`MAX_LENGTH`].
    pub fn to_px(self, cx: &LengthContext<'_>) -> f32 {
        let v = self.value;
        clamp_length(match self.unit {
            LengthUnit::Px => v,
            LengthUnit::Cm => v * 96.0 / 2.54,
            LengthUnit::Mm => v * 96.0 / 25.4,
            LengthUnit::Q => v * 96.0 / 101.6,
            LengthUnit::In => v * 96.0,
            LengthUnit::Pt => v * 96.0 / 72.0,
            LengthUnit::Pc => v * 16.0,
            LengthUnit::Em => v * cx.font_size,
            LengthUnit::Rem => v * cx.root_font_size,
            LengthUnit::Ex => v * cx.font_size * (cx.font_metrics)().x_height.unwrap_or(0.5),
            LengthUnit::Ch => v * cx.font_size * (cx.font_metrics)().zero_advance.unwrap_or(0.5),
            LengthUnit::Vw => v * cx.viewport_width / 100.0,
            LengthUnit::Vh => v * cx.viewport_height / 100.0,
            LengthUnit::Vmin => v * cx.viewport_width.min(cx.viewport_height) / 100.0,
            LengthUnit::Vmax => v * cx.viewport_width.max(cx.viewport_height) / 100.0,
        })
    }
}

/// A specified `<length-percentage>`; a percentage is kept as a fraction (50% is 0.5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LengthPercentage {
    Length(Length),
    Percentage(f32),
    /// A two-term sum. Range restrictions apply to the sum, not its terms.
    Calc {
        length: Length,
        percent: f32,
        non_negative: bool,
    },
}

impl LengthPercentage {
    pub fn zero() -> LengthPercentage {
        LengthPercentage::Length(Length::px(0.0))
    }

    pub fn compute(&self, cx: &LengthContext<'_>) -> ComputedLength {
        match *self {
            LengthPercentage::Length(l) => ComputedLength::Px(l.to_px(cx)),
            LengthPercentage::Percentage(p) => ComputedLength::Percent(p),
            LengthPercentage::Calc {
                length,
                percent,
                non_negative,
            } => ComputedLength::Calc {
                px: length.to_px(cx),
                percent,
                non_negative,
            },
        }
    }
}

/// Intrinsic keywords supported on horizontal widths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntrinsicWidth {
    MinContent,
    MaxContent,
    FitContent,
}

/// A specified length, percentage, auto or intrinsic width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LengthPercentageOrAuto {
    Auto,
    Intrinsic(IntrinsicWidth),
    LengthPercentage(LengthPercentage),
}

impl LengthPercentageOrAuto {
    pub fn compute(&self, cx: &LengthContext<'_>) -> ComputedLengthOrAuto {
        match self {
            LengthPercentageOrAuto::Auto => ComputedLengthOrAuto::Auto,
            LengthPercentageOrAuto::Intrinsic(kind) => ComputedLengthOrAuto::Intrinsic(*kind),
            LengthPercentageOrAuto::LengthPercentage(lp) => ComputedLengthOrAuto::Length(lp.compute(cx)),
        }
    }
}

/// A specified `<length-percentage> | none` (the `max-*` properties).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LengthPercentageOrNone {
    None,
    LengthPercentage(LengthPercentage),
}

/// A computed `<length-percentage>`. The absolute term is in CSS pixels.
/// The percentage term stays relative until its basis is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ComputedLength {
    Px(f32),
    Percent(f32),
    Calc { px: f32, percent: f32, non_negative: bool },
}

impl ComputedLength {
    pub const ZERO: ComputedLength = ComputedLength::Px(0.0);

    /// The used value against a basis (a containing block's width, say), clamped to
    /// [`MAX_LENGTH`]; a percentage of an unknown basis is 0.
    pub fn resolve(self, basis: Option<f32>) -> f32 {
        clamp_length(match self {
            ComputedLength::Px(px) => px,
            ComputedLength::Percent(p) => basis.map_or(0.0, |b| b * p),
            ComputedLength::Calc {
                px,
                percent,
                non_negative,
            } => {
                let value = px + basis.map_or(0., |b| b * percent);
                if non_negative { value.max(0.) } else { value }
            }
        })
    }
}

/// A computed `<length-percentage> | auto`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ComputedLengthOrAuto {
    Auto,
    Intrinsic(IntrinsicWidth),
    Length(ComputedLength),
}

impl ComputedLengthOrAuto {
    pub fn is_auto(self) -> bool {
        matches!(self, ComputedLengthOrAuto::Auto)
    }

    /// The used value against a basis, or `None` for `auto`.
    pub fn resolve(self, basis: Option<f32>) -> Option<f32> {
        match self {
            ComputedLengthOrAuto::Auto | ComputedLengthOrAuto::Intrinsic(_) => None,
            ComputedLengthOrAuto::Length(l) => Some(l.resolve(basis)),
        }
    }
}

/// A computed `<length-percentage> | none`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ComputedLengthOrNone {
    None,
    Length(ComputedLength),
}

/// An sRGB colour with straight (not premultiplied) alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba::new(0, 0, 0, 0);
    pub const BLACK: Rgba = Rgba::new(0, 0, 0, 255);
    pub const WHITE: Rgba = Rgba::new(255, 255, 255, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Rgba {
        Rgba { r, g, b, a }
    }

    pub const fn from_rgb_u32(rgb: u32) -> Rgba {
        Rgba::new((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
    }
}

/// A colour as declared and computed: an RGBA value or `currentcolor`, which is resolved
/// against the element's `color` where it is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Rgba(Rgba),
    CurrentColor,
}

impl Color {
    /// The colour, with `currentcolor` taken from `current`.
    pub fn resolve(self, current: Rgba) -> Rgba {
        match self {
            Color::Rgba(rgba) => rgba,
            Color::CurrentColor => current,
        }
    }
}

/// CSS Color 4's named colours, sorted by name.
const NAMED_COLORS: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

/// A named colour (ASCII case-insensitive), `transparent` included.
pub fn named_color(name: &str) -> Option<Rgba> {
    let name = name.to_ascii_lowercase();
    if name == "transparent" {
        return Some(Rgba::TRANSPARENT);
    }
    NAMED_COLORS
        .binary_search_by(|(n, _)| (*n).cmp(name.as_str()))
        .ok()
        .map(|i| Rgba::from_rgb_u32(NAMED_COLORS[i].1))
}

/// A hex colour's digits (3, 4, 6 or 8 of them, without the `#`).
pub fn hex_color(digits: &str) -> Option<Rgba> {
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = |s: &str| u8::from_str_radix(s, 16).ok();
    let d = |i: usize| n(&digits[i..=i].repeat(2));
    match digits.len() {
        3 => Some(Rgba::new(d(0)?, d(1)?, d(2)?, 255)),
        4 => Some(Rgba::new(d(0)?, d(1)?, d(2)?, d(3)?)),
        6 => Some(Rgba::new(n(&digits[0..2])?, n(&digits[2..4])?, n(&digits[4..6])?, 255)),
        8 => Some(Rgba::new(
            n(&digits[0..2])?,
            n(&digits[2..4])?,
            n(&digits[4..6])?,
            n(&digits[6..8])?,
        )),
        _ => None,
    }
}

/// A cursor over a declaration's value that skips whitespace.
#[derive(Clone, Debug)]
pub struct ValueParser<'a> {
    values: &'a [ComponentValue],
    pos: usize,
    /// Whether a unitless number is a length in px here: the quirks-mode "unitless length"
    /// quirk, for the properties the Quirks Mode standard lists.
    pub unitless_lengths: bool,
}

impl<'a> ValueParser<'a> {
    pub fn new(values: &'a [ComponentValue]) -> ValueParser<'a> {
        ValueParser {
            values,
            pos: 0,
            unitless_lengths: false,
        }
    }

    fn skip_whitespace(&mut self) {
        while self.values.get(self.pos).is_some_and(ComponentValue::is_whitespace) {
            self.pos += 1;
        }
    }

    /// The next component value that is not whitespace, consumed.
    pub fn next_value(&mut self) -> Option<&'a ComponentValue> {
        self.skip_whitespace();
        let value = self.values.get(self.pos)?;
        self.pos += 1;
        Some(value)
    }

    /// The next token, consumed (`None` at the end or at a function or block).
    pub fn next_token(&mut self) -> Option<&'a Token> {
        let start = self.pos;
        match self.next_value() {
            Some(ComponentValue::Token(token)) => Some(token),
            _ => {
                self.pos = start;
                None
            }
        }
    }

    /// Whether everything but whitespace has been consumed.
    pub fn is_exhausted(&mut self) -> bool {
        self.skip_whitespace();
        self.pos >= self.values.len()
    }

    /// Runs `parse`, putting the cursor back if it fails.
    pub fn attempt<T>(&mut self, parse: impl FnOnce(&mut ValueParser<'a>) -> Option<T>) -> Option<T> {
        let start = self.pos;
        let result = parse(self);
        if result.is_none() {
            self.pos = start;
        }
        result
    }

    /// An identifier, consumed, in ASCII lowercase.
    pub fn ident(&mut self) -> Option<String> {
        self.attempt(|p| match p.next_token()? {
            Token::Ident(name) => Some(name.to_ascii_lowercase()),
            _ => None,
        })
    }

    /// The identifier `keyword` (ASCII case-insensitive), consumed.
    pub fn keyword(&mut self, keyword: &str) -> bool {
        self.attempt(|p| match p.next_token()? {
            Token::Ident(name) if name.eq_ignore_ascii_case(keyword) => Some(()),
            _ => None,
        })
        .is_some()
    }

    /// A `<number>`, consumed.
    pub fn number(&mut self) -> Option<f32> {
        self.attempt(|p| match p.next_token()? {
            Token::Number { value, .. } => Some(*value as f32),
            _ => None,
        })
    }

    /// A `<length>`: a dimension with a length unit, `0`, or in quirks mode for the listed
    /// properties any unitless number.
    pub fn length(&mut self) -> Option<Length> {
        let unitless = self.unitless_lengths;
        self.attempt(|p| match p.next_token()? {
            Token::Dimension { value, unit, .. } => LengthUnit::from_name(unit).map(|unit| Length {
                value: *value as f32,
                unit,
            }),
            Token::Number { value, .. } if *value == 0.0 || unitless => Some(Length::px(*value as f32)),
            _ => None,
        })
    }

    /// A `<length-percentage>`.
    pub fn length_percentage(&mut self) -> Option<LengthPercentage> {
        self.parse_length_percentage(false)
    }

    /// A `<length-percentage>` that may not be negative.
    pub fn non_negative_length_percentage(&mut self) -> Option<LengthPercentage> {
        self.parse_length_percentage(true)
    }

    fn parse_length_percentage(&mut self, non_negative: bool) -> Option<LengthPercentage> {
        self.attempt(|p| {
            if let Some(length) = p.length() {
                return (!non_negative || length.value >= 0.).then_some(LengthPercentage::Length(length));
            }
            match p.next_value()? {
                ComponentValue::Token(Token::Percentage(value)) if !non_negative || *value >= 0. => {
                    Some(LengthPercentage::Percentage(*value as f32 / 100.))
                }
                ComponentValue::Function { name, args } if name.eq_ignore_ascii_case("calc") => {
                    mixed_calc(args, non_negative)
                }
                _ => None,
            }
        })
    }

    /// A `<color>`: a name, a hex colour, `rgb()`/`rgba()`, `hsl()`/`hsla()`, `transparent`
    /// or `currentcolor`.
    pub fn color(&mut self) -> Option<Color> {
        self.attempt(|p| match p.next_value()? {
            ComponentValue::Token(Token::Ident(name)) => {
                if name.eq_ignore_ascii_case("currentcolor") {
                    Some(Color::CurrentColor)
                } else {
                    named_color(name).map(Color::Rgba)
                }
            }
            ComponentValue::Token(Token::Hash { value, .. }) => hex_color(value).map(Color::Rgba),
            ComponentValue::Function { name, args } => color_function(name, args).map(Color::Rgba),
            _ => None,
        })
    }
}

/// A flat calc() with one dimension and one percentage, in either order.
/// Both sides of the operator need whitespace. Read just two operands
/// without recursing into functions or accepting unitless numbers.
fn mixed_calc(args: &[ComponentValue], non_negative: bool) -> Option<LengthPercentage> {
    let mut input = ValueParser::new(args);
    let first = input.next_token()?;
    if !args.get(input.pos)?.is_whitespace() {
        return None;
    }
    let sign = match input.next_token()? {
        Token::Delim('+') => 1.,
        Token::Delim('-') => -1.,
        _ => return None,
    };
    if !args.get(input.pos)?.is_whitespace() {
        return None;
    }
    let second = input.next_token()?;
    if !input.is_exhausted() {
        return None;
    }
    let (value, unit, percent) = match (first, second) {
        (Token::Dimension { value, unit, .. }, Token::Percentage(p)) => (*value, unit, sign * p),
        (Token::Percentage(p), Token::Dimension { value, unit, .. }) => (sign * value, unit, *p),
        _ => return None,
    };
    Some(LengthPercentage::Calc {
        length: Length {
            value: value as f32,
            unit: LengthUnit::from_name(unit)?,
        },
        percent: (percent / 100.) as f32,
        non_negative,
    })
}

/// `rgb()`, `rgba()`, `hsl()` and `hsla()`, with commas or spaces and an optional alpha.
fn color_function(name: &str, args: &[ComponentValue]) -> Option<Rgba> {
    let name = name.to_ascii_lowercase();
    let parts: Vec<&Token> = args
        .iter()
        .filter_map(ComponentValue::token)
        .filter(|t| !matches!(t, Token::Whitespace | Token::Comma | Token::Delim('/')))
        .collect();
    if !(parts.len() == 3 || parts.len() == 4) {
        return None;
    }
    let alpha = match parts.get(3) {
        None => 1.0,
        Some(Token::Number { value, .. }) => *value as f32,
        Some(Token::Percentage(value)) => *value as f32 / 100.0,
        Some(_) => return None,
    };
    let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    match name.as_str() {
        "rgb" | "rgba" => {
            let channel = |t: &Token| match t {
                Token::Number { value, .. } => Some(value.clamp(0.0, 255.0).round() as u8),
                Token::Percentage(value) => Some((value.clamp(0.0, 100.0) * 2.55).round() as u8),
                _ => None,
            };
            Some(Rgba::new(
                channel(parts[0])?,
                channel(parts[1])?,
                channel(parts[2])?,
                alpha,
            ))
        }
        "hsl" | "hsla" => {
            let hue = match parts[0] {
                Token::Number { value, .. } => *value as f32,
                Token::Dimension { value, unit, .. } if unit.eq_ignore_ascii_case("deg") => *value as f32,
                _ => return None,
            };
            let fraction = |t: &Token| match t {
                Token::Percentage(value) => Some((*value as f32 / 100.0).clamp(0.0, 1.0)),
                Token::Number { value, .. } => Some((*value as f32 / 100.0).clamp(0.0, 1.0)),
                _ => None,
            };
            let (r, g, b) = hsl_to_rgb(hue, fraction(parts[1])?, fraction(parts[2])?);
            Some(Rgba::new(r, g, b, alpha))
        }
        _ => None,
    }
}

/// CSS Color 4's `hslToRgb`.
fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> (u8, u8, u8) {
    let hue = hue.rem_euclid(360.0);
    let f = |n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        let a = saturation * lightness.min(1.0 - lightness);
        let v = lightness - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (f(0.0), f(8.0), f(4.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse_component_values;

    fn color(css: &str) -> Option<Color> {
        let values = parse_component_values(css);
        let mut p = ValueParser::new(&values);
        let c = p.color();
        if p.is_exhausted() { c } else { None }
    }

    #[test]
    fn the_named_colours_are_sorted_for_the_search() {
        assert!(NAMED_COLORS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(NAMED_COLORS.len(), 148);
    }

    #[test]
    fn colours_parse() {
        let red = Some(Color::Rgba(Rgba::new(255, 0, 0, 255)));
        assert_eq!(color("red"), red);
        assert_eq!(color("RED"), red);
        assert_eq!(color("#f00"), red);
        assert_eq!(color("#ff0000"), red);
        assert_eq!(color("rgb(255, 0, 0)"), red);
        assert_eq!(color("rgb(100% 0% 0%)"), red);
        assert_eq!(color("hsl(0, 100%, 50%)"), red);
        assert_eq!(color("rgba(0,0,0,0.5)"), Some(Color::Rgba(Rgba::new(0, 0, 0, 128))));
        assert_eq!(color("currentColor"), Some(Color::CurrentColor));
        assert_eq!(color("transparent"), Some(Color::Rgba(Rgba::TRANSPARENT)));
        assert_eq!(color("#12"), None);
        assert_eq!(color("nonsense"), None);
    }

    #[test]
    fn lengths_resolve_to_pixels() {
        let cx = LengthContext {
            font_metrics: &FontUnitMetrics::default,
            font_size: 20.0,
            root_font_size: 16.0,
            viewport_width: 800.0,
            viewport_height: 600.0,
        };
        let px = |value, unit| Length { value, unit }.to_px(&cx);
        assert_eq!(px(2.0, LengthUnit::Em), 40.0);
        assert_eq!(px(1.0, LengthUnit::Rem), 16.0);
        assert_eq!(px(1.0, LengthUnit::Ex), 10.0);
        assert_eq!(px(1.0, LengthUnit::Ch), 10.0);
        assert_eq!(px(1.0, LengthUnit::In), 96.0);
        assert_eq!(px(12.0, LengthUnit::Pt), 16.0);
        assert_eq!(px(10.0, LengthUnit::Vw), 80.0);
        assert_eq!(px(10.0, LengthUnit::Vmin), 60.0);
    }

    #[test]
    fn mixed_calc_resolves_the_length_once_and_clamps_the_sum_at_use() {
        let parse = |css: &str, non_negative| {
            let tokens = parse_component_values(css);
            ValueParser::new(&tokens).parse_length_percentage(non_negative)
        };
        let calls = std::cell::Cell::new(0);
        let cx = LengthContext {
            font_metrics: &|| {
                calls.set(calls.get() + 1);
                FontUnitMetrics::default()
            },
            font_size: 20.,
            root_font_size: 16.,
            viewport_width: 800.,
            viewport_height: 600.,
        };
        let mixed = parse("calc(50% - 2ex)", true).unwrap().compute(&cx);
        assert_eq!(mixed.resolve(Some(100.)), 30.);
        assert_eq!(mixed.resolve(Some(20.)), 0.);
        assert_eq!(calls.get(), 1);
        let signed = parse("CALC( 1em - 50% )", false).unwrap().compute(&cx);
        assert_eq!(signed.resolve(Some(100.)), -30.);
        let huge = parse("calc(1px + 1e38%)", true).unwrap().compute(&cx);
        assert_eq!(huge.resolve(Some(1000.)), MAX_LENGTH);
        for invalid in [
            "calc(50%- 2px)",
            "calc(50% -2px)",
            "calc(50% * 2px)",
            "calc(50% + 0)",
            "calc(10px + 2% + 3%)",
            "calc(2em + calc(10% - 1em))",
            "calc(3% - 1foo)",
        ] {
            assert_eq!(parse(invalid, false), None, "{invalid}");
        }
    }

    #[test]
    fn unitless_lengths_only_in_the_quirk() {
        let values = parse_component_values("12");
        let mut p = ValueParser::new(&values);
        assert_eq!(p.length(), None);
        p.unitless_lengths = true;
        assert_eq!(p.length(), Some(Length::px(12.0)));
    }
}
