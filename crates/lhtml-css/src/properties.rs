//! The property registry: every longhand in one list ([`LonghandId`]), with its name,
//! whether it inherits, its initial value, how its value parses and how it computes;
//! shorthands expand to longhands; custom properties and `var()`.
//!
//! A property is added by adding one line to the `longhands!` list below (and a field
//! appears in [`ComputedValues`]), its parse and compute functions, and its tests. The
//! initial set (0.1.0): display, the box model (margins, padding, borders, sizes,
//! box-sizing), colours, fonts, `text-align`, `white-space`, `visibility` and `opacity`.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use lhtml_dom::QuirksMode;

use crate::syntax::{ComponentValue, Token};
use crate::values::{
    Color, ComputedLength, ComputedLengthOrAuto, ComputedLengthOrNone, Length, LengthContext, LengthPercentage,
    LengthPercentageOrAuto, LengthPercentageOrNone, MAX_FONT_SIZE, Rgba, ValueParser, clamp_length,
};

/// The initial `font-size`: `medium`, the user's default (16px until preferences reach it).
pub const MEDIUM_FONT_SIZE: f32 = 16.0;

/// A single CSS image. Sheet parsing replaces the temporary spelling with a
/// shared slot before retaining the declaration. Only the loader can supply
/// an image for that slot after its normal resource checks.
#[derive(Clone, Debug, PartialEq)]
pub enum BackgroundImage {
    None,
    Url(String),
    Slot(Arc<OnceLock<usize>>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackgroundRepeat {
    pub x: bool,
    pub y: bool,
}

impl BackgroundRepeat {
    const BOTH: Self = Self { x: true, y: true };
}

// ---- keyword types ----

/// `display` (CSS Display 3), as the keywords the engine knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Display {
    None,
    Contents,
    Block,
    Inline,
    InlineBlock,
    FlowRoot,
    ListItem,
    Table,
    InlineTable,
    TableRowGroup,
    TableHeaderGroup,
    TableFooterGroup,
    TableRow,
    TableCell,
    TableColumnGroup,
    TableColumn,
    TableCaption,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
}

impl Display {
    /// Whether the box is inline-level (it sits in a line).
    pub fn is_inline_level(self) -> bool {
        matches!(
            self,
            Display::Inline | Display::InlineBlock | Display::InlineTable | Display::InlineFlex | Display::InlineGrid
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Float {
    None,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Clear {
    None,
    Left,
    Right,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Position {
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

impl Position {
    /// Absolute positioning includes fixed positioning (CSS 2.2 §9.6).
    pub fn is_absolute(self) -> bool {
        matches!(self, Self::Absolute | Self::Fixed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BorderStyle {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoxSizing {
    ContentBox,
    BorderBox,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableLayout {
    Auto,
    Fixed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BorderCollapse {
    Separate,
    Collapse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontStyle {
    Normal,
    Italic,
    Oblique,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontOpticalSizing {
    Auto,
    None,
}

/// Low-level OpenType coordinates, keyed by case-sensitive, four-byte axis tags.
pub type FontVariationSettings = Arc<BTreeMap<[u8; 4], f32>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Ltr,
    Rtl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextAlign {
    Start,
    End,
    Left,
    Right,
    Center,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WhiteSpace {
    Normal,
    Pre,
    Nowrap,
    PreWrap,
    PreLine,
    BreakSpaces,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WordBreak {
    Normal,
    BreakAll,
    KeepAll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverflowWrap {
    Normal,
    BreakWord,
    Anywhere,
}

/// Single-value overflow, used by the inline-block baseline rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Overflow {
    Visible,
    Hidden,
    Scroll,
    Auto,
    Clip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Visibility {
    Visible,
    Hidden,
    Collapse,
}

/// A generic font family (CSS Fonts 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GenericFamily {
    Serif,
    SansSerif,
    Monospace,
    Cursive,
    Fantasy,
    SystemUi,
}

/// One entry of `font-family`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FontFamily {
    Named(String),
    Generic(GenericFamily),
}

/// A specified `font-size`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FontSize {
    Length(LengthPercentage),
    /// An absolute-size keyword, as its factor of `medium` (`x-large` is 1.5).
    Keyword(f32),
    Larger,
    Smaller,
}

/// A specified `font-weight`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FontWeight {
    Absolute(u16),
    Bolder,
    Lighter,
}

/// A specified `line-height`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineHeight {
    Normal,
    Number(f32),
    Length(LengthPercentage),
}

/// A computed `line-height`: a number stays a number (children inherit the factor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ComputedLineHeight {
    Normal,
    Number(f32),
    Px(f32),
}

/// CSS 2.2 §10.8.1. A percentage uses the element's own line height, including
/// font metrics for `normal`, so it stays a fraction until layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VerticalAlign<L = ComputedLength> {
    Baseline,
    Sub,
    Super,
    Top,
    TextTop,
    Middle,
    Bottom,
    TextBottom,
    Length(L),
}

/// A specified corner radius: horizontal and vertical.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerRadius(pub LengthPercentage, pub LengthPercentage);

/// A computed corner radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComputedCornerRadius(pub ComputedLength, pub ComputedLength);

impl ComputedCornerRadius {
    pub const ZERO: ComputedCornerRadius = ComputedCornerRadius(ComputedLength::ZERO, ComputedLength::ZERO);
}

/// The CSS-wide keywords. `revert` and `revert-layer` act as `unset` until origins are
/// rolled back for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CssWideKeyword {
    Initial,
    Inherit,
    Unset,
    Revert,
    RevertLayer,
}

impl CssWideKeyword {
    fn from_ident(name: &str) -> Option<CssWideKeyword> {
        Some(match name.to_ascii_lowercase().as_str() {
            "initial" => CssWideKeyword::Initial,
            "inherit" => CssWideKeyword::Inherit,
            "unset" => CssWideKeyword::Unset,
            "revert" => CssWideKeyword::Revert,
            "revert-layer" => CssWideKeyword::RevertLayer,
            _ => return None,
        })
    }
}

/// The custom properties an element has (`--name: value`), inherited as token lists.
pub type CustomProperties = Arc<BTreeMap<String, Arc<Vec<ComponentValue>>>>;

/// What computing a value needs.
#[derive(Clone, Copy)]
pub struct ComputeContext<'a> {
    /// The parent's computed values (the initial values for the root).
    pub parent: &'a ComputedValues,
    /// Font sizes and the viewport for lengths. While `font-size` itself is computed, its
    /// `font_size` is the parent's; afterwards it is the element's own.
    pub lengths: LengthContext<'a>,
    pub quirks_mode: QuirksMode,
}

macro_rules! longhands {
    ($(
        $(#[doc = $doc:literal])*
        $variant:ident($name:literal, $field:ident: $specified:ty => $computed:ty,
            inherited: $inherited:literal, initial: $initial:expr,
            parse: $parse:path, compute: $compute:path);
    )*) => {
        /// Every longhand property the engine knows: the registry.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum LonghandId {
            $($(#[doc = $doc])* $variant,)*
        }

        impl LonghandId {
            /// Every longhand, in registry order.
            pub const ALL: &'static [LonghandId] = &[$(LonghandId::$variant),*];

            /// The property's name.
            pub fn name(self) -> &'static str {
                match self {
                    $(LonghandId::$variant => $name,)*
                }
            }

            /// Whether the property inherits by default.
            pub fn inherited(self) -> bool {
                match self {
                    $(LonghandId::$variant => $inherited,)*
                }
            }

            /// The longhand with this name (ASCII case-insensitive).
            pub fn from_name(name: &str) -> Option<LonghandId> {
                LonghandId::ALL.iter().copied().find(|id| id.name().eq_ignore_ascii_case(name))
            }

            /// The property's position in [`LonghandId::ALL`].
            pub fn index(self) -> usize {
                self as usize
            }

            fn parse_specified(self, input: &mut ValueParser<'_>) -> Option<PropertyDeclaration> {
                match self {
                    $(LonghandId::$variant => $parse(input).map(PropertyDeclaration::$variant),)*
                }
            }
        }

        /// A declaration of one longhand: its specified value; a CSS-wide keyword; a value
        /// waiting for `var()` substitution; or a custom property.
        #[derive(Clone, Debug, PartialEq)]
        pub enum PropertyDeclaration {
            $($variant($specified),)*
            CssWide(LonghandId, CssWideKeyword),
            /// A value with `var()` in it, parsed once its variables are substituted at
            /// computed-value time; `shorthand` when it was written on a shorthand.
            WithVariables {
                id: LonghandId,
                shorthand: Option<ShorthandId>,
                value: Arc<Vec<ComponentValue>>,
            },
            /// `--name: value`.
            Custom(String, Arc<Vec<ComponentValue>>),
        }

        impl PropertyDeclaration {
            /// The longhand it declares (`None` for a custom property).
            pub fn id(&self) -> Option<LonghandId> {
                match self {
                    $(PropertyDeclaration::$variant(_) => Some(LonghandId::$variant),)*
                    PropertyDeclaration::CssWide(id, _) => Some(*id),
                    PropertyDeclaration::WithVariables { id, .. } => Some(*id),
                    PropertyDeclaration::Custom(..) => None,
                }
            }
        }

        /// The computed values of every longhand, and the custom properties, for one
        /// element.
        #[derive(Clone, Debug, PartialEq)]
        pub struct ComputedValues {
            $($(#[doc = $doc])* pub $field: $computed,)*
            // Layout consumes the resolved widths. Inheritance needs the
            // computed lengths even for a side suppressed by its style.
            computed_border_widths: Option<[f32; 4]>,
            pub custom: CustomProperties,
            /// The inherited document language for shaping. An empty lang attribute resets it.
            pub language: Option<Arc<str>>,
        }

        impl ComputedValues {
            /// Every property at its initial value.
            pub fn initial() -> ComputedValues {
                ComputedValues {
                    $($field: $initial,)*
                    computed_border_widths: None,
                    custom: CustomProperties::default(),
                    language: None,
                }
            }

            /// Takes one property's value from another element's (inheritance).
            pub fn copy_property(&mut self, from: &ComputedValues, id: LonghandId) {
                match (id, from.computed_border_widths) {
                    (L::BorderTopWidth, Some(widths)) => self.border_top_width = widths[0],
                    (L::BorderRightWidth, Some(widths)) => self.border_right_width = widths[1],
                    (L::BorderBottomWidth, Some(widths)) => self.border_bottom_width = widths[2],
                    (L::BorderLeftWidth, Some(widths)) => self.border_left_width = widths[3],
                    $((LonghandId::$variant, _) => self.$field = from.$field.clone(),)*
                }
            }

            /// Puts one property back to its initial value.
            pub fn reset_property(&mut self, id: LonghandId) {
                match id {
                    $(LonghandId::$variant => self.$field = $initial,)*
                }
            }

            /// Applies a declaration that has won the cascade for its property.
            /// `WithVariables` and `Custom` are resolved by the cascade before this.
            pub fn apply(&mut self, declaration: &PropertyDeclaration, cx: &ComputeContext<'_>) {
                self.apply_with_metrics(declaration, cx, &|_| (cx.lengths.font_metrics)());
            }

            /// Resolves ex/ch against the style as it stands after its font properties
            /// have been computed. The caller supplies the parent's face for font-size.
            pub(crate) fn apply_with_metrics(
                &mut self,
                declaration: &PropertyDeclaration,
                cx: &ComputeContext<'_>,
                metrics: &dyn Fn(&Self) -> crate::values::FontUnitMetrics,
            ) {
                match declaration {
                    $(PropertyDeclaration::$variant(value) => {
                        let lengths = LengthContext { font_metrics: &|| metrics(self), ..cx.lengths };
                        self.$field = $compute(value, &ComputeContext { lengths, ..*cx });
                    },)*
                    PropertyDeclaration::CssWide(id, keyword) => {
                        let inherit = match keyword {
                            CssWideKeyword::Inherit => true,
                            CssWideKeyword::Initial => false,
                            _ => id.inherited(),
                        };
                        if inherit {
                            self.copy_property(cx.parent, *id);
                        } else {
                            self.reset_property(*id);
                        }
                    }
                    PropertyDeclaration::WithVariables { .. } | PropertyDeclaration::Custom(..) => {}
                }
            }
        }
    };
}

longhands! {
    /// `display`
    Display("display", display: Display => Display,
        inherited: false, initial: Display::Inline, parse: parse_display, compute: keep);
    /// `float`
    Float("float", float: Float => Float,
        inherited: false, initial: Float::None, parse: parse_float, compute: keep);
    /// `clear`
    Clear("clear", clear: Clear => Clear,
        inherited: false, initial: Clear::None, parse: parse_clear, compute: keep);
    /// `position`
    Position("position", position: Position => Position,
        inherited: false, initial: Position::Static, parse: parse_position, compute: keep);
    /// `z-index`, with `None` for `auto` to distinguish it from stack level zero.
    ZIndex("z-index", z_index: Option<i32> => Option<i32>,
        inherited: false, initial: None, parse: parse_z_index, compute: keep);
    /// `top`
    Top("top", top: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Auto,
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `right`
    Right("right", right: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Auto,
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `bottom`
    Bottom("bottom", bottom: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Auto,
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `left`
    Left("left", left: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Auto,
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `overflow`
    Overflow("overflow", overflow: Overflow => Overflow,
        inherited: false, initial: Overflow::Visible, parse: parse_overflow, compute: keep);
    /// `margin-top`
    MarginTop("margin-top", margin_top: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Length(ComputedLength::ZERO),
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `margin-right`
    MarginRight("margin-right", margin_right: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Length(ComputedLength::ZERO),
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `margin-bottom`
    MarginBottom("margin-bottom", margin_bottom: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Length(ComputedLength::ZERO),
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `margin-left`
    MarginLeft("margin-left", margin_left: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Length(ComputedLength::ZERO),
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `margin-inline-start`
    MarginInlineStart("margin-inline-start", margin_inline_start: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Length(ComputedLength::ZERO),
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `margin-inline-end`
    MarginInlineEnd("margin-inline-end", margin_inline_end: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Length(ComputedLength::ZERO),
        parse: parse_length_percentage_or_auto, compute: compute_or_auto);
    /// `padding-top`
    PaddingTop("padding-top", padding_top: LengthPercentage => ComputedLength,
        inherited: false, initial: ComputedLength::ZERO, parse: parse_padding, compute: compute_length_percentage);
    /// `padding-right`
    PaddingRight("padding-right", padding_right: LengthPercentage => ComputedLength,
        inherited: false, initial: ComputedLength::ZERO, parse: parse_padding, compute: compute_length_percentage);
    /// `padding-bottom`
    PaddingBottom("padding-bottom", padding_bottom: LengthPercentage => ComputedLength,
        inherited: false, initial: ComputedLength::ZERO, parse: parse_padding, compute: compute_length_percentage);
    /// `padding-left`
    PaddingLeft("padding-left", padding_left: LengthPercentage => ComputedLength,
        inherited: false, initial: ComputedLength::ZERO, parse: parse_padding, compute: compute_length_percentage);
    /// `border-top-width` (resolved in px, zero for a none or hidden side)
    BorderTopWidth("border-top-width", border_top_width: Length => f32,
        inherited: false, initial: 3.0, parse: parse_border_width, compute: compute_length);
    /// `border-right-width`
    BorderRightWidth("border-right-width", border_right_width: Length => f32,
        inherited: false, initial: 3.0, parse: parse_border_width, compute: compute_length);
    /// `border-bottom-width`
    BorderBottomWidth("border-bottom-width", border_bottom_width: Length => f32,
        inherited: false, initial: 3.0, parse: parse_border_width, compute: compute_length);
    /// `border-left-width`
    BorderLeftWidth("border-left-width", border_left_width: Length => f32,
        inherited: false, initial: 3.0, parse: parse_border_width, compute: compute_length);
    /// `border-top-style`
    BorderTopStyle("border-top-style", border_top_style: BorderStyle => BorderStyle,
        inherited: false, initial: BorderStyle::None, parse: parse_border_style, compute: keep);
    /// `border-right-style`
    BorderRightStyle("border-right-style", border_right_style: BorderStyle => BorderStyle,
        inherited: false, initial: BorderStyle::None, parse: parse_border_style, compute: keep);
    /// `border-bottom-style`
    BorderBottomStyle("border-bottom-style", border_bottom_style: BorderStyle => BorderStyle,
        inherited: false, initial: BorderStyle::None, parse: parse_border_style, compute: keep);
    /// `border-left-style`
    BorderLeftStyle("border-left-style", border_left_style: BorderStyle => BorderStyle,
        inherited: false, initial: BorderStyle::None, parse: parse_border_style, compute: keep);
    /// `border-top-color`
    BorderTopColor("border-top-color", border_top_color: Color => Color,
        inherited: false, initial: Color::CurrentColor, parse: parse_color, compute: keep);
    /// `border-right-color`
    BorderRightColor("border-right-color", border_right_color: Color => Color,
        inherited: false, initial: Color::CurrentColor, parse: parse_color, compute: keep);
    /// `border-bottom-color`
    BorderBottomColor("border-bottom-color", border_bottom_color: Color => Color,
        inherited: false, initial: Color::CurrentColor, parse: parse_color, compute: keep);
    /// `border-left-color`
    BorderLeftColor("border-left-color", border_left_color: Color => Color,
        inherited: false, initial: Color::CurrentColor, parse: parse_color, compute: keep);
    /// `border-top-left-radius`
    BorderTopLeftRadius("border-top-left-radius", border_top_left_radius: CornerRadius => ComputedCornerRadius,
        inherited: false, initial: ComputedCornerRadius::ZERO, parse: parse_corner_radius, compute: compute_corner);
    /// `border-top-right-radius`
    BorderTopRightRadius("border-top-right-radius", border_top_right_radius: CornerRadius => ComputedCornerRadius,
        inherited: false, initial: ComputedCornerRadius::ZERO, parse: parse_corner_radius, compute: compute_corner);
    /// `border-bottom-right-radius`
    BorderBottomRightRadius("border-bottom-right-radius", border_bottom_right_radius: CornerRadius => ComputedCornerRadius,
        inherited: false, initial: ComputedCornerRadius::ZERO, parse: parse_corner_radius, compute: compute_corner);
    /// `border-bottom-left-radius`
    BorderBottomLeftRadius("border-bottom-left-radius", border_bottom_left_radius: CornerRadius => ComputedCornerRadius,
        inherited: false, initial: ComputedCornerRadius::ZERO, parse: parse_corner_radius, compute: compute_corner);
    /// `width`
    Width("width", width: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Auto, parse: parse_width, compute: compute_or_auto);
    /// `height`
    Height("height", height: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Auto, parse: parse_size, compute: compute_or_auto);
    /// `min-width`
    MinWidth("min-width", min_width: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Auto, parse: parse_size, compute: compute_or_auto);
    /// `min-height`
    MinHeight("min-height", min_height: LengthPercentageOrAuto => ComputedLengthOrAuto,
        inherited: false, initial: ComputedLengthOrAuto::Auto, parse: parse_size, compute: compute_or_auto);
    /// `max-width`
    MaxWidth("max-width", max_width: LengthPercentageOrNone => ComputedLengthOrNone,
        inherited: false, initial: ComputedLengthOrNone::None, parse: parse_max_size, compute: compute_or_none);
    /// `max-height`
    MaxHeight("max-height", max_height: LengthPercentageOrNone => ComputedLengthOrNone,
        inherited: false, initial: ComputedLengthOrNone::None, parse: parse_max_size, compute: compute_or_none);
    /// `box-sizing`
    BoxSizing("box-sizing", box_sizing: BoxSizing => BoxSizing,
        inherited: false, initial: BoxSizing::ContentBox, parse: parse_box_sizing, compute: keep);
    /// `table-layout`
    TableLayout("table-layout", table_layout: TableLayout => TableLayout,
        inherited: false, initial: TableLayout::Auto, parse: parse_table_layout, compute: keep);
    /// `border-collapse`
    BorderCollapse("border-collapse", border_collapse: BorderCollapse => BorderCollapse,
        inherited: true, initial: BorderCollapse::Separate, parse: parse_border_collapse, compute: keep);
    /// `color` (computed to an RGBA value; `currentcolor` here is the parent's colour)
    Color("color", color: Color => Rgba,
        inherited: true, initial: Rgba::BLACK, parse: parse_color, compute: compute_color);
    /// `background-color`
    BackgroundColor("background-color", background_color: Color => Color,
        inherited: false, initial: Color::Rgba(Rgba::TRANSPARENT), parse: parse_color, compute: keep);
    /// A loader-assigned index for a single image from a style sheet.
    BackgroundImage("background-image", background_image: BackgroundImage => Option<usize>,
        inherited: false, initial: None, parse: parse_background_image, compute: compute_background_image);
    /// Horizontal and vertical offsets from the padding edge.
    BackgroundPosition("background-position", background_position: [LengthPercentage; 2] => [ComputedLength; 2],
        inherited: false, initial: [ComputedLength::ZERO; 2], parse: parse_background_position, compute: compute_background_position);
    /// Image tiling along each axis.
    BackgroundRepeat("background-repeat", background_repeat: BackgroundRepeat => BackgroundRepeat,
        inherited: false, initial: BackgroundRepeat::BOTH, parse: parse_background_repeat, compute: keep);
    /// `font-family`
    FontFamily("font-family", font_family: Vec<FontFamily> => Vec<FontFamily>,
        inherited: true, initial: vec![FontFamily::Generic(GenericFamily::Serif)],
        parse: parse_font_family, compute: keep);
    /// `font-size` (computed in px)
    FontSize("font-size", font_size: FontSize => f32,
        inherited: true, initial: MEDIUM_FONT_SIZE, parse: parse_font_size, compute: compute_font_size);
    /// `font-weight` (computed to a number, 1 to 1000)
    FontWeight("font-weight", font_weight: FontWeight => u16,
        inherited: true, initial: 400, parse: parse_font_weight, compute: compute_font_weight);
    /// `font-style`
    FontStyle("font-style", font_style: FontStyle => FontStyle,
        inherited: true, initial: FontStyle::Normal, parse: parse_font_style, compute: keep);
    /// `font-optical-sizing`
    FontOpticalSizing("font-optical-sizing", font_optical_sizing: FontOpticalSizing => FontOpticalSizing,
        inherited: true, initial: FontOpticalSizing::Auto, parse: parse_font_optical_sizing, compute: keep);
    /// `font-variation-settings`
    FontVariationSettings("font-variation-settings", font_variation_settings: FontVariationSettings => FontVariationSettings,
        inherited: true, initial: FontVariationSettings::default(), parse: parse_font_variation_settings, compute: keep);
    /// `line-height`
    LineHeight("line-height", line_height: LineHeight => ComputedLineHeight,
        inherited: true, initial: ComputedLineHeight::Normal, parse: parse_line_height, compute: compute_line_height);
    /// `vertical-align`
    VerticalAlign("vertical-align", vertical_align: VerticalAlign<LengthPercentage> => VerticalAlign,
        inherited: false, initial: VerticalAlign::Baseline, parse: parse_vertical_align, compute: compute_vertical_align);
    /// Extra advance per typographic character, in px.
    LetterSpacing("letter-spacing", letter_spacing: Length => f32,
        inherited: true, initial: 0.0, parse: parse_letter_spacing, compute: compute_length);
    /// Extra advance at word separators. Percentages resolve against the used font size.
    WordSpacing("word-spacing", word_spacing: LengthPercentage => ComputedLength,
        inherited: true, initial: ComputedLength::ZERO, parse: parse_word_spacing, compute: compute_length_percentage);
    /// A single generated string. `normal` and `none` both suppress
    /// `::before` and `::after`. Repeated matches share the declaration's text.
    Content("content", content: Option<Arc<str>> => Option<Arc<str>>,
        inherited: false, initial: None, parse: parse_content, compute: keep);
    /// Inline base direction for horizontal formatting.
    Direction("direction", direction: Direction => Direction,
        inherited: true, initial: Direction::Ltr, parse: parse_direction, compute: keep);
    /// `text-align`
    TextAlign("text-align", text_align: TextAlign => TextAlign,
        inherited: true, initial: TextAlign::Start, parse: parse_text_align, compute: keep);
    /// `white-space`
    WhiteSpace("white-space", white_space: WhiteSpace => WhiteSpace,
        inherited: true, initial: WhiteSpace::Normal, parse: parse_white_space, compute: keep);
    /// `word-break`
    WordBreak("word-break", word_break: WordBreak => WordBreak,
        inherited: true, initial: WordBreak::Normal, parse: parse_word_break, compute: keep);
    /// `overflow-wrap`
    OverflowWrap("overflow-wrap", overflow_wrap: OverflowWrap => OverflowWrap,
        inherited: true, initial: OverflowWrap::Normal, parse: parse_overflow_wrap, compute: keep);
    /// `visibility`
    Visibility("visibility", visibility: Visibility => Visibility,
        inherited: true, initial: Visibility::Visible, parse: parse_visibility, compute: keep);
    /// `opacity`
    Opacity("opacity", opacity: f32 => f32,
        inherited: false, initial: 1.0, parse: parse_opacity, compute: compute_opacity);
}

impl Default for ComputedValues {
    fn default() -> Self {
        ComputedValues::initial()
    }
}

impl ComputedValues {
    /// Resolve horizontal aliases and suppress unused border widths for layout.
    pub fn finish(&mut self) {
        (self.margin_inline_start, self.margin_inline_end) = match self.direction {
            Direction::Ltr => (self.margin_left, self.margin_right),
            Direction::Rtl => (self.margin_right, self.margin_left),
        };
        self.computed_border_widths.get_or_insert([
            self.border_top_width,
            self.border_right_width,
            self.border_bottom_width,
            self.border_left_width,
        ]);
        let none = |s: BorderStyle| matches!(s, BorderStyle::None | BorderStyle::Hidden);
        if none(self.border_top_style) {
            self.border_top_width = 0.0;
        }
        if none(self.border_right_style) {
            self.border_right_width = 0.0;
        }
        if none(self.border_bottom_style) {
            self.border_bottom_width = 0.0;
        }
        if none(self.border_left_style) {
            self.border_left_width = 0.0;
        }
    }

    /// A colour resolved against this element's `color`.
    pub fn resolve_color(&self, color: Color) -> Rgba {
        color.resolve(self.color)
    }

    /// The used line height in px for this element's font (`normal` is 1.2 times the font
    /// size until the text interface's font metrics reach the cascade), clamped to
    /// [`MAX_LENGTH`](crate::values::MAX_LENGTH).
    pub fn line_height_px(&self) -> f32 {
        clamp_length(match self.line_height {
            ComputedLineHeight::Normal => self.font_size * 1.2,
            ComputedLineHeight::Number(n) => self.font_size * n,
            ComputedLineHeight::Px(px) => px,
        })
    }
}

// ---- compute functions ----

fn keep<T: Clone>(value: &T, _cx: &ComputeContext<'_>) -> T {
    value.clone()
}

fn compute_or_auto(value: &LengthPercentageOrAuto, cx: &ComputeContext<'_>) -> ComputedLengthOrAuto {
    value.compute(&cx.lengths)
}

fn compute_length_percentage(value: &LengthPercentage, cx: &ComputeContext<'_>) -> ComputedLength {
    value.compute(&cx.lengths)
}

fn compute_or_none(value: &LengthPercentageOrNone, cx: &ComputeContext<'_>) -> ComputedLengthOrNone {
    match value {
        LengthPercentageOrNone::None => ComputedLengthOrNone::None,
        LengthPercentageOrNone::LengthPercentage(lp) => ComputedLengthOrNone::Length(lp.compute(&cx.lengths)),
    }
}

fn compute_length(value: &Length, cx: &ComputeContext<'_>) -> f32 {
    value.to_px(&cx.lengths)
}

fn compute_corner(value: &CornerRadius, cx: &ComputeContext<'_>) -> ComputedCornerRadius {
    ComputedCornerRadius(value.0.compute(&cx.lengths), value.1.compute(&cx.lengths))
}

fn compute_color(value: &Color, cx: &ComputeContext<'_>) -> Rgba {
    value.resolve(cx.parent.color)
}

/// The computed font size, from 0 to [`MAX_FONT_SIZE`].
fn compute_font_size(value: &FontSize, cx: &ComputeContext<'_>) -> f32 {
    let parent = cx.parent.font_size;
    let size = match *value {
        FontSize::Length(value) => value.compute(&cx.lengths).resolve(Some(parent)),
        FontSize::Keyword(factor) => MEDIUM_FONT_SIZE * factor,
        FontSize::Larger => parent * 1.2,
        FontSize::Smaller => parent / 1.2,
    };
    clamp_length(size).clamp(0.0, MAX_FONT_SIZE)
}

/// `bolder` and `lighter` from the parent's weight (CSS Fonts 4's table).
fn compute_font_weight(value: &FontWeight, cx: &ComputeContext<'_>) -> u16 {
    let parent = cx.parent.font_weight;
    match *value {
        FontWeight::Absolute(w) => w,
        FontWeight::Bolder => match parent {
            0..=349 => 400,
            350..=549 => 700,
            _ => 900,
        },
        FontWeight::Lighter => match parent {
            0..=99 => parent,
            100..=549 => 100,
            550..=749 => 400,
            _ => 700,
        },
    }
}

fn compute_line_height(value: &LineHeight, cx: &ComputeContext<'_>) -> ComputedLineHeight {
    match *value {
        LineHeight::Normal => ComputedLineHeight::Normal,
        LineHeight::Number(n) => ComputedLineHeight::Number(n),
        LineHeight::Length(value) => {
            ComputedLineHeight::Px(value.compute(&cx.lengths).resolve(Some(cx.lengths.font_size)))
        }
    }
}

fn compute_vertical_align(value: &VerticalAlign<LengthPercentage>, cx: &ComputeContext<'_>) -> VerticalAlign {
    use VerticalAlign::*;
    match *value {
        Baseline => Baseline,
        Sub => Sub,
        Super => Super,
        Top => Top,
        TextTop => TextTop,
        Middle => Middle,
        Bottom => Bottom,
        TextBottom => TextBottom,
        Length(length) => Length(length.compute(&cx.lengths)),
    }
}

fn compute_opacity(value: &f32, _cx: &ComputeContext<'_>) -> f32 {
    value.clamp(0.0, 1.0)
}

// ---- parse functions ----

fn keyword_of<T: Copy>(input: &mut ValueParser<'_>, table: &[(&str, T)]) -> Option<T> {
    let ident = input.ident()?;
    table.iter().find(|(name, _)| *name == ident).map(|(_, v)| *v)
}

fn parse_display(input: &mut ValueParser<'_>) -> Option<Display> {
    // the two-value syntax ("block flow") comes when a test asks for it
    keyword_of(
        input,
        &[
            ("none", Display::None),
            ("contents", Display::Contents),
            ("block", Display::Block),
            ("inline", Display::Inline),
            ("inline-block", Display::InlineBlock),
            ("flow-root", Display::FlowRoot),
            ("list-item", Display::ListItem),
            ("table", Display::Table),
            ("inline-table", Display::InlineTable),
            ("table-row-group", Display::TableRowGroup),
            ("table-header-group", Display::TableHeaderGroup),
            ("table-footer-group", Display::TableFooterGroup),
            ("table-row", Display::TableRow),
            ("table-cell", Display::TableCell),
            ("table-column-group", Display::TableColumnGroup),
            ("table-column", Display::TableColumn),
            ("table-caption", Display::TableCaption),
            ("flex", Display::Flex),
            ("inline-flex", Display::InlineFlex),
            ("grid", Display::Grid),
            ("inline-grid", Display::InlineGrid),
        ],
    )
}

fn parse_float(input: &mut ValueParser<'_>) -> Option<Float> {
    keyword_of(
        input,
        &[("none", Float::None), ("left", Float::Left), ("right", Float::Right)],
    )
}

fn parse_clear(input: &mut ValueParser<'_>) -> Option<Clear> {
    keyword_of(
        input,
        &[
            ("none", Clear::None),
            ("left", Clear::Left),
            ("right", Clear::Right),
            ("both", Clear::Both),
        ],
    )
}

fn parse_position(input: &mut ValueParser<'_>) -> Option<Position> {
    keyword_of(
        input,
        &[
            ("static", Position::Static),
            ("relative", Position::Relative),
            ("absolute", Position::Absolute),
            ("fixed", Position::Fixed),
            ("sticky", Position::Sticky),
        ],
    )
}

fn parse_z_index(input: &mut ValueParser<'_>) -> Option<Option<i32>> {
    if input.keyword("auto") {
        return Some(None);
    }
    // Keep integer syntax and precision from the token. The cast saturates at
    // the display list's supported stack levels.
    match input.next_token()? {
        Token::Number { value, integer: true } => Some(Some(*value as i32)),
        _ => None,
    }
}

fn parse_length_percentage_or_auto(input: &mut ValueParser<'_>) -> Option<LengthPercentageOrAuto> {
    if input.keyword("auto") {
        return Some(LengthPercentageOrAuto::Auto);
    }
    input.length_percentage().map(LengthPercentageOrAuto::LengthPercentage)
}

fn parse_padding(input: &mut ValueParser<'_>) -> Option<LengthPercentage> {
    input.non_negative_length_percentage()
}

fn parse_width(input: &mut ValueParser<'_>) -> Option<LengthPercentageOrAuto> {
    use crate::values::IntrinsicWidth::*;
    let keywords = [
        ("min-content", MinContent),
        ("max-content", MaxContent),
        ("fit-content", FitContent),
    ];
    input
        .attempt(|p| keyword_of(p, &keywords))
        .map(LengthPercentageOrAuto::Intrinsic)
        .or_else(|| parse_size(input))
}

fn parse_size(input: &mut ValueParser<'_>) -> Option<LengthPercentageOrAuto> {
    if input.keyword("auto") {
        return Some(LengthPercentageOrAuto::Auto);
    }
    input
        .non_negative_length_percentage()
        .map(LengthPercentageOrAuto::LengthPercentage)
}

fn parse_max_size(input: &mut ValueParser<'_>) -> Option<LengthPercentageOrNone> {
    if input.keyword("none") {
        return Some(LengthPercentageOrNone::None);
    }
    input
        .non_negative_length_percentage()
        .map(LengthPercentageOrNone::LengthPercentage)
}

fn parse_border_width(input: &mut ValueParser<'_>) -> Option<Length> {
    if let Some(width) = input.attempt(|p| keyword_of(p, &[("thin", 1.0), ("medium", 3.0), ("thick", 5.0)])) {
        return Some(Length::px(width));
    }
    input.attempt(|p| p.length().filter(|l| l.value >= 0.0))
}

fn parse_border_style(input: &mut ValueParser<'_>) -> Option<BorderStyle> {
    keyword_of(
        input,
        &[
            ("none", BorderStyle::None),
            ("hidden", BorderStyle::Hidden),
            ("dotted", BorderStyle::Dotted),
            ("dashed", BorderStyle::Dashed),
            ("solid", BorderStyle::Solid),
            ("double", BorderStyle::Double),
            ("groove", BorderStyle::Groove),
            ("ridge", BorderStyle::Ridge),
            ("inset", BorderStyle::Inset),
            ("outset", BorderStyle::Outset),
        ],
    )
}

fn parse_color(input: &mut ValueParser<'_>) -> Option<Color> {
    input.color()
}

fn parse_corner_radius(input: &mut ValueParser<'_>) -> Option<CornerRadius> {
    let horizontal = input.non_negative_length_percentage()?;
    let vertical = input.non_negative_length_percentage().unwrap_or(horizontal);
    Some(CornerRadius(horizontal, vertical))
}

fn parse_box_sizing(input: &mut ValueParser<'_>) -> Option<BoxSizing> {
    keyword_of(
        input,
        &[
            ("content-box", BoxSizing::ContentBox),
            ("border-box", BoxSizing::BorderBox),
        ],
    )
}

fn parse_table_layout(input: &mut ValueParser<'_>) -> Option<TableLayout> {
    keyword_of(input, &[("auto", TableLayout::Auto), ("fixed", TableLayout::Fixed)])
}

fn parse_border_collapse(input: &mut ValueParser<'_>) -> Option<BorderCollapse> {
    keyword_of(
        input,
        &[
            ("separate", BorderCollapse::Separate),
            ("collapse", BorderCollapse::Collapse),
        ],
    )
}

fn parse_font_family(input: &mut ValueParser<'_>) -> Option<Vec<FontFamily>> {
    let mut families = Vec::new();
    loop {
        families.push(match input.next_token()? {
            Token::String(name) => FontFamily::Named(name.clone()),
            Token::Ident(first) => match first.to_ascii_lowercase().as_str() {
                "serif" => FontFamily::Generic(GenericFamily::Serif),
                "sans-serif" => FontFamily::Generic(GenericFamily::SansSerif),
                "monospace" => FontFamily::Generic(GenericFamily::Monospace),
                "cursive" => FontFamily::Generic(GenericFamily::Cursive),
                "fantasy" => FontFamily::Generic(GenericFamily::Fantasy),
                "system-ui" => FontFamily::Generic(GenericFamily::SystemUi),
                _ => {
                    let mut name = first.clone();
                    while let Some(word) = input.attempt(|p| match p.next_token()? {
                        Token::Ident(word) => Some(word),
                        _ => None,
                    }) {
                        name.push(' ');
                        name.push_str(word);
                    }
                    if CssWideKeyword::from_ident(&name).is_some() || name.eq_ignore_ascii_case("default") {
                        return None;
                    }
                    FontFamily::Named(name)
                }
            },
            _ => return None,
        });
        if input.is_exhausted() {
            return Some(families);
        }
        if !matches!(input.next_token(), Some(Token::Comma)) {
            return None;
        }
    }
}

fn parse_font_size(input: &mut ValueParser<'_>) -> Option<FontSize> {
    let keyword = input.attempt(|p| {
        keyword_of(
            p,
            &[
                ("xx-small", 3.0 / 5.0),
                ("x-small", 3.0 / 4.0),
                ("small", 8.0 / 9.0),
                ("medium", 1.0),
                ("large", 6.0 / 5.0),
                ("x-large", 3.0 / 2.0),
                ("xx-large", 2.0),
                ("xxx-large", 3.0),
            ],
        )
    });
    if let Some(factor) = keyword {
        return Some(FontSize::Keyword(factor));
    }
    if input.keyword("larger") {
        return Some(FontSize::Larger);
    }
    if input.keyword("smaller") {
        return Some(FontSize::Smaller);
    }
    input.non_negative_length_percentage().map(FontSize::Length)
}

fn parse_font_weight(input: &mut ValueParser<'_>) -> Option<FontWeight> {
    let keyword = input.attempt(|p| {
        keyword_of(
            p,
            &[
                ("normal", FontWeight::Absolute(400)),
                ("bold", FontWeight::Absolute(700)),
                ("bolder", FontWeight::Bolder),
                ("lighter", FontWeight::Lighter),
            ],
        )
    });
    if keyword.is_some() {
        return keyword;
    }
    let n = input.number()?;
    (1.0..=1000.0).contains(&n).then_some(FontWeight::Absolute(n as u16))
}

fn parse_font_style(input: &mut ValueParser<'_>) -> Option<FontStyle> {
    // oblique's angle comes when a test asks for it
    keyword_of(
        input,
        &[
            ("normal", FontStyle::Normal),
            ("italic", FontStyle::Italic),
            ("oblique", FontStyle::Oblique),
        ],
    )
}

fn parse_font_optical_sizing(input: &mut ValueParser<'_>) -> Option<FontOpticalSizing> {
    keyword_of(
        input,
        &[("auto", FontOpticalSizing::Auto), ("none", FontOpticalSizing::None)],
    )
}

fn parse_font_variation_settings(input: &mut ValueParser<'_>) -> Option<FontVariationSettings> {
    let mut settings = BTreeMap::new();
    if input.keyword("normal") {
        return Some(Arc::new(settings));
    }
    loop {
        let Token::String(name) = input.next_token()? else {
            return None;
        };
        let tag = <[u8; 4]>::try_from(name.as_bytes()).ok()?;
        let value = input.number()?;
        if !tag.iter().all(|byte| (0x20..=0x7e).contains(byte)) || !value.is_finite() {
            return None;
        }
        settings.insert(tag, value);
        if input.is_exhausted() {
            return Some(Arc::new(settings));
        }
        if !matches!(input.next_token(), Some(Token::Comma)) {
            return None;
        }
    }
}

fn parse_line_height(input: &mut ValueParser<'_>) -> Option<LineHeight> {
    if input.keyword("normal") {
        return Some(LineHeight::Normal);
    }
    if let Some(n) = input.number() {
        return (n >= 0.0).then_some(LineHeight::Number(n));
    }
    input.non_negative_length_percentage().map(LineHeight::Length)
}

fn parse_vertical_align(input: &mut ValueParser<'_>) -> Option<VerticalAlign<LengthPercentage>> {
    if let Some(length) = input.length_percentage() {
        return Some(VerticalAlign::Length(length));
    }
    keyword_of(
        input,
        &[
            ("baseline", VerticalAlign::Baseline),
            ("sub", VerticalAlign::Sub),
            ("super", VerticalAlign::Super),
            ("top", VerticalAlign::Top),
            ("text-top", VerticalAlign::TextTop),
            ("middle", VerticalAlign::Middle),
            ("bottom", VerticalAlign::Bottom),
            ("text-bottom", VerticalAlign::TextBottom),
        ],
    )
}

fn parse_letter_spacing(input: &mut ValueParser<'_>) -> Option<Length> {
    if input.keyword("normal") {
        return Some(Length::px(0.0));
    }
    input.length()
}

fn parse_word_spacing(input: &mut ValueParser<'_>) -> Option<LengthPercentage> {
    if input.keyword("normal") {
        return Some(LengthPercentage::zero());
    }
    input.length_percentage()
}

fn parse_content(input: &mut ValueParser<'_>) -> Option<Option<Arc<str>>> {
    match input.next_token()? {
        Token::Ident(name) if name.eq_ignore_ascii_case("normal") || name.eq_ignore_ascii_case("none") => Some(None),
        Token::String(text) => Some(Some(Arc::from(text.as_str()))),
        _ => None,
    }
}

fn parse_direction(input: &mut ValueParser<'_>) -> Option<Direction> {
    keyword_of(input, &[("ltr", Direction::Ltr), ("rtl", Direction::Rtl)])
}

fn parse_text_align(input: &mut ValueParser<'_>) -> Option<TextAlign> {
    keyword_of(
        input,
        &[
            ("start", TextAlign::Start),
            ("end", TextAlign::End),
            ("left", TextAlign::Left),
            ("right", TextAlign::Right),
            ("center", TextAlign::Center),
            ("justify", TextAlign::Justify),
        ],
    )
}

fn parse_white_space(input: &mut ValueParser<'_>) -> Option<WhiteSpace> {
    keyword_of(
        input,
        &[
            ("normal", WhiteSpace::Normal),
            ("pre", WhiteSpace::Pre),
            ("nowrap", WhiteSpace::Nowrap),
            ("pre-wrap", WhiteSpace::PreWrap),
            ("pre-line", WhiteSpace::PreLine),
            ("break-spaces", WhiteSpace::BreakSpaces),
        ],
    )
}

fn parse_visibility(input: &mut ValueParser<'_>) -> Option<Visibility> {
    keyword_of(
        input,
        &[
            ("visible", Visibility::Visible),
            ("hidden", Visibility::Hidden),
            ("collapse", Visibility::Collapse),
        ],
    )
}

fn parse_word_break(input: &mut ValueParser<'_>) -> Option<WordBreak> {
    keyword_of(
        input,
        &[
            ("normal", WordBreak::Normal),
            ("break-all", WordBreak::BreakAll),
            ("keep-all", WordBreak::KeepAll),
        ],
    )
}

fn parse_overflow(input: &mut ValueParser<'_>) -> Option<Overflow> {
    keyword_of(
        input,
        &[
            ("visible", Overflow::Visible),
            ("hidden", Overflow::Hidden),
            ("scroll", Overflow::Scroll),
            ("auto", Overflow::Auto),
            ("clip", Overflow::Clip),
        ],
    )
}

fn parse_overflow_wrap(input: &mut ValueParser<'_>) -> Option<OverflowWrap> {
    keyword_of(
        input,
        &[
            ("normal", OverflowWrap::Normal),
            ("break-word", OverflowWrap::BreakWord),
            ("anywhere", OverflowWrap::Anywhere),
        ],
    )
}

fn parse_opacity(input: &mut ValueParser<'_>) -> Option<f32> {
    if let Some(n) = input.number() {
        return Some(n);
    }
    input.attempt(|p| match p.next_token()? {
        Token::Percentage(v) => Some(*v as f32 / 100.0),
        _ => None,
    })
}

// ---- shorthands ----

/// The shorthands the engine knows, each expanding to its longhands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShorthandId {
    Font,
    Margin,
    MarginInline,
    Padding,
    BorderWidth,
    BorderStyle,
    BorderColor,
    BorderTop,
    BorderRight,
    BorderBottom,
    BorderLeft,
    Border,
    BorderRadius,
    Background,
}

use LonghandId as L;

impl ShorthandId {
    pub const ALL: &'static [ShorthandId] = &[
        ShorthandId::Font,
        ShorthandId::Margin,
        ShorthandId::MarginInline,
        ShorthandId::Padding,
        ShorthandId::BorderWidth,
        ShorthandId::BorderStyle,
        ShorthandId::BorderColor,
        ShorthandId::BorderTop,
        ShorthandId::BorderRight,
        ShorthandId::BorderBottom,
        ShorthandId::BorderLeft,
        ShorthandId::Border,
        ShorthandId::BorderRadius,
        ShorthandId::Background,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ShorthandId::Font => "font",
            ShorthandId::Margin => "margin",
            ShorthandId::MarginInline => "margin-inline",
            ShorthandId::Padding => "padding",
            ShorthandId::BorderWidth => "border-width",
            ShorthandId::BorderStyle => "border-style",
            ShorthandId::BorderColor => "border-color",
            ShorthandId::BorderTop => "border-top",
            ShorthandId::BorderRight => "border-right",
            ShorthandId::BorderBottom => "border-bottom",
            ShorthandId::BorderLeft => "border-left",
            ShorthandId::Border => "border",
            ShorthandId::BorderRadius => "border-radius",
            ShorthandId::Background => "background",
        }
    }

    pub fn from_name(name: &str) -> Option<ShorthandId> {
        ShorthandId::ALL
            .iter()
            .copied()
            .find(|s| s.name().eq_ignore_ascii_case(name))
    }

    /// The longhands the shorthand sets (all of them, even those it leaves at initial).
    pub fn longhands(self) -> &'static [LonghandId] {
        match self {
            ShorthandId::Font => &[
                L::FontStyle,
                L::FontWeight,
                L::FontSize,
                L::LineHeight,
                L::FontFamily,
                L::FontOpticalSizing,
                L::FontVariationSettings,
            ],
            ShorthandId::Margin => &[L::MarginTop, L::MarginRight, L::MarginBottom, L::MarginLeft],
            ShorthandId::MarginInline => &[L::MarginInlineStart, L::MarginInlineEnd],
            ShorthandId::Padding => &[L::PaddingTop, L::PaddingRight, L::PaddingBottom, L::PaddingLeft],
            ShorthandId::BorderWidth => &[
                L::BorderTopWidth,
                L::BorderRightWidth,
                L::BorderBottomWidth,
                L::BorderLeftWidth,
            ],
            ShorthandId::BorderStyle => &[
                L::BorderTopStyle,
                L::BorderRightStyle,
                L::BorderBottomStyle,
                L::BorderLeftStyle,
            ],
            ShorthandId::BorderColor => &[
                L::BorderTopColor,
                L::BorderRightColor,
                L::BorderBottomColor,
                L::BorderLeftColor,
            ],
            ShorthandId::BorderTop => &[L::BorderTopWidth, L::BorderTopStyle, L::BorderTopColor],
            ShorthandId::BorderRight => &[L::BorderRightWidth, L::BorderRightStyle, L::BorderRightColor],
            ShorthandId::BorderBottom => &[L::BorderBottomWidth, L::BorderBottomStyle, L::BorderBottomColor],
            ShorthandId::BorderLeft => &[L::BorderLeftWidth, L::BorderLeftStyle, L::BorderLeftColor],
            ShorthandId::Border => &[
                L::BorderTopWidth,
                L::BorderRightWidth,
                L::BorderBottomWidth,
                L::BorderLeftWidth,
                L::BorderTopStyle,
                L::BorderRightStyle,
                L::BorderBottomStyle,
                L::BorderLeftStyle,
                L::BorderTopColor,
                L::BorderRightColor,
                L::BorderBottomColor,
                L::BorderLeftColor,
            ],
            ShorthandId::BorderRadius => &[
                L::BorderTopLeftRadius,
                L::BorderTopRightRadius,
                L::BorderBottomRightRadius,
                L::BorderBottomLeftRadius,
            ],
            ShorthandId::Background => &[
                L::BackgroundColor,
                L::BackgroundImage,
                L::BackgroundPosition,
                L::BackgroundRepeat,
            ],
        }
    }

    fn parse(self, input: &mut ValueParser<'_>) -> Option<Vec<PropertyDeclaration>> {
        use PropertyDeclaration as D;
        match self {
            ShorthandId::Font => parse_font(input),
            ShorthandId::MarginInline => {
                let start = parse_length_percentage_or_auto(input)?;
                let end = if input.is_exhausted() {
                    start
                } else {
                    parse_length_percentage_or_auto(input)?
                };
                Some(vec![D::MarginInlineStart(start), D::MarginInlineEnd(end)])
            }
            ShorthandId::Margin => four(
                input,
                parse_length_percentage_or_auto,
                [D::MarginTop, D::MarginRight, D::MarginBottom, D::MarginLeft],
            ),
            ShorthandId::Padding => four(
                input,
                parse_padding,
                [D::PaddingTop, D::PaddingRight, D::PaddingBottom, D::PaddingLeft],
            ),
            ShorthandId::BorderWidth => four(
                input,
                parse_border_width,
                [
                    D::BorderTopWidth,
                    D::BorderRightWidth,
                    D::BorderBottomWidth,
                    D::BorderLeftWidth,
                ],
            ),
            ShorthandId::BorderStyle => four(
                input,
                parse_border_style,
                [
                    D::BorderTopStyle,
                    D::BorderRightStyle,
                    D::BorderBottomStyle,
                    D::BorderLeftStyle,
                ],
            ),
            ShorthandId::BorderColor => four(
                input,
                parse_color,
                [
                    D::BorderTopColor,
                    D::BorderRightColor,
                    D::BorderBottomColor,
                    D::BorderLeftColor,
                ],
            ),
            ShorthandId::BorderTop => border_side(input, 0),
            ShorthandId::BorderRight => border_side(input, 1),
            ShorthandId::BorderBottom => border_side(input, 2),
            ShorthandId::BorderLeft => border_side(input, 3),
            ShorthandId::Border => {
                let side = border_side(input, 0)?;
                let [D::BorderTopWidth(w), D::BorderTopStyle(s), D::BorderTopColor(c)] = side.as_slice() else {
                    return None;
                };
                let (w, s, c) = (*w, *s, *c);
                Some(vec![
                    D::BorderTopWidth(w),
                    D::BorderRightWidth(w),
                    D::BorderBottomWidth(w),
                    D::BorderLeftWidth(w),
                    D::BorderTopStyle(s),
                    D::BorderRightStyle(s),
                    D::BorderBottomStyle(s),
                    D::BorderLeftStyle(s),
                    D::BorderTopColor(c),
                    D::BorderRightColor(c),
                    D::BorderBottomColor(c),
                    D::BorderLeftColor(c),
                ])
            }
            ShorthandId::BorderRadius => {
                let mut horizontal = Vec::new();
                while let Some(lp) = input.non_negative_length_percentage() {
                    horizontal.push(lp);
                }
                let mut vertical = Vec::new();
                if input
                    .attempt(|p| matches!(p.next_token()?, Token::Delim('/')).then_some(()))
                    .is_some()
                {
                    while let Some(lp) = input.non_negative_length_percentage() {
                        vertical.push(lp);
                    }
                    if vertical.is_empty() {
                        return None;
                    }
                }
                let h = expand_four(&horizontal)?;
                let v = if vertical.is_empty() {
                    h
                } else {
                    expand_four(&vertical)?
                };
                Some(vec![
                    D::BorderTopLeftRadius(CornerRadius(h[0], v[0])),
                    D::BorderTopRightRadius(CornerRadius(h[1], v[1])),
                    D::BorderBottomRightRadius(CornerRadius(h[2], v[2])),
                    D::BorderBottomLeftRadius(CornerRadius(h[3], v[3])),
                ])
            }
            ShorthandId::Background => parse_background(input),
        }
    }
}

fn parse_background_image(input: &mut ValueParser<'_>) -> Option<BackgroundImage> {
    if input.keyword("none") {
        return Some(BackgroundImage::None);
    }
    let url = match input.next_value()? {
        ComponentValue::Token(Token::Url(url)) => url,
        ComponentValue::Function { name, args } if name.eq_ignore_ascii_case("url") => {
            let mut args = ValueParser::new(args);
            let Token::String(url) = args.next_token()? else {
                return None;
            };
            if !args.is_exhausted() {
                return None;
            }
            url
        }
        _ => return None,
    };
    (url.len() <= crate::stylesheet::MAX_URL_BYTES).then(|| BackgroundImage::Url(url.clone()))
}

fn compute_background_image(image: &BackgroundImage, _: &ComputeContext<'_>) -> Option<usize> {
    match image {
        BackgroundImage::Slot(slot) => slot.get().copied(),
        // A style attribute or a var() substitution cannot initiate a load.
        BackgroundImage::None | BackgroundImage::Url(_) => None,
    }
}

fn parse_background_repeat(input: &mut ValueParser<'_>) -> Option<BackgroundRepeat> {
    if input.keyword("repeat-x") {
        return Some(BackgroundRepeat { x: true, y: false });
    }
    if input.keyword("repeat-y") {
        return Some(BackgroundRepeat { x: false, y: true });
    }
    let axis = |p: &mut ValueParser<'_>| {
        if p.keyword("repeat") {
            Some(true)
        } else {
            p.keyword("no-repeat").then_some(false)
        }
    };
    let x = axis(input)?;
    Some(BackgroundRepeat {
        x,
        y: axis(input).unwrap_or(x),
    })
}

/// The one- and two-component forms of background-position. Each percentage
/// resolves against the area left over after subtracting the image size.
fn parse_background_position(input: &mut ValueParser<'_>) -> Option<[LengthPercentage; 2]> {
    use LengthPercentage::Percentage;
    let center = Percentage(0.5);
    let horizontal = |p: &mut ValueParser<'_>| {
        if p.keyword("left") {
            Some(Percentage(0.))
        } else {
            p.keyword("right").then_some(Percentage(1.))
        }
    };
    let vertical = |p: &mut ValueParser<'_>| {
        if p.keyword("top") {
            Some(Percentage(0.))
        } else {
            p.keyword("bottom").then_some(Percentage(1.))
        }
    };
    if let Some(y) = vertical(input) {
        let x = horizontal(input).or_else(|| input.keyword("center").then_some(center));
        return Some([x.unwrap_or(center), y]);
    }
    let x = if input.keyword("center") {
        if let Some(x) = horizontal(input) {
            return Some([x, center]);
        }
        center
    } else {
        horizontal(input).or_else(|| input.length_percentage())?
    };
    let y = vertical(input)
        .or_else(|| input.length_percentage())
        .or_else(|| input.keyword("center").then_some(center));
    Some([x, y.unwrap_or(center)])
}

fn compute_background_position(position: &[LengthPercentage; 2], cx: &ComputeContext<'_>) -> [ComputedLength; 2] {
    position.map(|v| v.compute(&cx.lengths))
}

fn parse_background(input: &mut ValueParser<'_>) -> Option<Vec<PropertyDeclaration>> {
    use PropertyDeclaration as D;
    let (mut color, mut image, mut position, mut repeat) = (None, None, None, None);
    if input.is_exhausted() {
        return None;
    }
    while !input.is_exhausted() {
        if color.is_none()
            && let Some(v) = input.color()
        {
            color = Some(v);
        } else if image.is_none()
            && let Some(v) = input.attempt(parse_background_image)
        {
            image = Some(v);
        } else if repeat.is_none()
            && let Some(v) = parse_background_repeat(input)
        {
            repeat = Some(v);
        } else if position.is_none()
            && let Some(v) = parse_background_position(input)
        {
            position = Some(v);
        } else {
            return None;
        }
    }
    Some(vec![
        D::BackgroundColor(color.unwrap_or(Color::Rgba(Rgba::TRANSPARENT))),
        D::BackgroundImage(image.unwrap_or(BackgroundImage::None)),
        D::BackgroundPosition(position.unwrap_or([LengthPercentage::zero(); 2])),
        D::BackgroundRepeat(repeat.unwrap_or(BackgroundRepeat::BOTH)),
    ])
}

/// CSS Fonts 4 §2.7, for the registered longhands. An omitted component resets
/// its longhand. Optical sizing and variation settings are always reset.
fn parse_font(input: &mut ValueParser<'_>) -> Option<Vec<PropertyDeclaration>> {
    use PropertyDeclaration as D;
    let (mut style, mut weight) = (None, None);
    // "normal" can fill any unused style, weight, variant or width slot.
    // Leave it unassigned so an explicit component can follow in any order.
    for _ in 0..4 {
        if input.keyword("normal") {
            continue;
        }
        if style.is_none()
            && let Some(value) = input.attempt(parse_font_style)
        {
            style = Some(value);
            continue;
        }
        if weight.is_none()
            && let Some(value) = input.attempt(parse_font_weight)
        {
            weight = Some(value);
            continue;
        }
        break;
    }
    let size = parse_font_size(input)?;
    let line_height = if input
        .attempt(|p| matches!(p.next_token()?, Token::Delim('/')).then_some(()))
        .is_some()
    {
        parse_line_height(input)?
    } else {
        LineHeight::Normal
    };
    let families = parse_font_family(input)?;
    Some(vec![
        D::FontStyle(style.unwrap_or(FontStyle::Normal)),
        D::FontWeight(weight.unwrap_or(FontWeight::Absolute(400))),
        D::FontSize(size),
        D::LineHeight(line_height),
        D::FontFamily(families),
        D::CssWide(L::FontOpticalSizing, CssWideKeyword::Initial),
        D::CssWide(L::FontVariationSettings, CssWideKeyword::Initial),
    ])
}

/// 1 to 4 values in CSS's top, right, bottom, left pattern.
fn expand_four<T: Copy>(values: &[T]) -> Option<[T; 4]> {
    Some(match *values {
        [a] => [a, a, a, a],
        [a, b] => [a, b, a, b],
        [a, b, c] => [a, b, c, b],
        [a, b, c, d] => [a, b, c, d],
        _ => return None,
    })
}

fn four<T: Copy>(
    input: &mut ValueParser<'_>,
    parse: fn(&mut ValueParser<'_>) -> Option<T>,
    make: [fn(T) -> PropertyDeclaration; 4],
) -> Option<Vec<PropertyDeclaration>> {
    let mut values = Vec::new();
    while let Some(v) = input.attempt(parse) {
        values.push(v);
    }
    let [top, right, bottom, left] = expand_four(&values)?;
    Some(vec![make[0](top), make[1](right), make[2](bottom), make[3](left)])
}

/// `border-top` and its kin: width, style and colour in any order, each at most once,
/// the others back at their initial values.
fn border_side(input: &mut ValueParser<'_>, side: usize) -> Option<Vec<PropertyDeclaration>> {
    use PropertyDeclaration as D;
    let (mut width, mut style, mut color) = (None, None, None);
    loop {
        if width.is_none()
            && let Some(w) = input.attempt(parse_border_width)
        {
            width = Some(w);
            continue;
        }
        if style.is_none()
            && let Some(s) = input.attempt(parse_border_style)
        {
            style = Some(s);
            continue;
        }
        if color.is_none()
            && let Some(c) = input.attempt(parse_color)
        {
            color = Some(c);
            continue;
        }
        break;
    }
    if width.is_none() && style.is_none() && color.is_none() {
        return None;
    }
    let width = width.unwrap_or(Length::px(3.0));
    let style = style.unwrap_or(BorderStyle::None);
    let color = color.unwrap_or(Color::CurrentColor);
    Some(match side {
        0 => vec![
            D::BorderTopWidth(width),
            D::BorderTopStyle(style),
            D::BorderTopColor(color),
        ],
        1 => vec![
            D::BorderRightWidth(width),
            D::BorderRightStyle(style),
            D::BorderRightColor(color),
        ],
        2 => vec![
            D::BorderBottomWidth(width),
            D::BorderBottomStyle(style),
            D::BorderBottomColor(color),
        ],
        _ => vec![
            D::BorderLeftWidth(width),
            D::BorderLeftStyle(style),
            D::BorderLeftColor(color),
        ],
    })
}

// ---- declarations ----

/// Why a declaration was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclarationError {
    /// The property is not in the registry (yet).
    UnknownProperty,
    /// The value did not parse for the property.
    InvalidValue,
}

/// The properties the quirks-mode unitless length quirk applies to, among those the
/// registry has (the Quirks Mode standard, 3.3).
fn takes_unitless_lengths(id: LonghandId) -> bool {
    !matches!(
        id,
        L::BorderTopLeftRadius
            | L::BorderTopRightRadius
            | L::BorderBottomRightRadius
            | L::BorderBottomLeftRadius
            | L::LineHeight
            | L::Opacity
            | L::FontWeight
    )
}

/// Parses one declaration into the longhand declarations it stands for.
pub fn parse_declaration(
    name: &str,
    value: &[ComponentValue],
    quirks_mode: QuirksMode,
) -> Result<Vec<PropertyDeclaration>, DeclarationError> {
    if let Some(custom) = name.strip_prefix("--") {
        return Ok(vec![PropertyDeclaration::Custom(
            format!("--{custom}"),
            Arc::new(value.to_vec()),
        )]);
    }
    let longhand = LonghandId::from_name(name);
    let shorthand = ShorthandId::from_name(name);
    if longhand.is_none() && shorthand.is_none() {
        return Err(DeclarationError::UnknownProperty);
    }
    let mut input = ValueParser::new(value);
    if let Some(keyword) = input.ident().and_then(|i| CssWideKeyword::from_ident(&i))
        && input.is_exhausted()
    {
        let ids: Vec<LonghandId> = match (longhand, shorthand) {
            (Some(id), _) => vec![id],
            (None, Some(s)) => s.longhands().to_vec(),
            (None, None) => Vec::new(),
        };
        return Ok(ids
            .into_iter()
            .map(|id| PropertyDeclaration::CssWide(id, keyword))
            .collect());
    }
    if contains_var(value) {
        let value = Arc::new(value.to_vec());
        return Ok(match (longhand, shorthand) {
            (Some(id), _) => vec![PropertyDeclaration::WithVariables {
                id,
                shorthand: None,
                value,
            }],
            (None, Some(s)) => s
                .longhands()
                .iter()
                .map(|&id| PropertyDeclaration::WithVariables {
                    id,
                    shorthand: Some(s),
                    value: value.clone(),
                })
                .collect(),
            (None, None) => Vec::new(),
        });
    }
    let mut input = ValueParser::new(value);
    let parsed = match (longhand, shorthand) {
        (Some(id), _) => {
            input.unitless_lengths = quirks_mode == QuirksMode::Quirks && takes_unitless_lengths(id);
            id.parse_specified(&mut input).map(|d| vec![d])
        }
        (None, Some(s)) => {
            input.unitless_lengths =
                quirks_mode == QuirksMode::Quirks && !matches!(s, ShorthandId::BorderRadius | ShorthandId::Font);
            s.parse(&mut input)
        }
        (None, None) => None,
    };
    match parsed {
        Some(declarations) if input.is_exhausted() => Ok(declarations),
        _ => Err(DeclarationError::InvalidValue),
    }
}

/// Whether a value has `var()` anywhere in it.
pub fn contains_var(value: &[ComponentValue]) -> bool {
    value.iter().any(|v| match v {
        ComponentValue::Function { name, args } => name.eq_ignore_ascii_case("var") || contains_var(args),
        ComponentValue::Block { contents, .. } => contains_var(contents),
        ComponentValue::Token(_) => false,
    })
}

/// The most component values one `var()` substitution makes. Past it the declaration is
/// invalid at computed-value time, as with a missing reference: custom properties that each
/// use the one before twice (`--b: var(--a) var(--a); --c: var(--b) var(--b)` ...) would
/// otherwise grow one value exponentially until memory runs out and the process aborts.
pub const MAX_SUBSTITUTED_VALUES: usize = 1 << 16;

/// Logical bytes per declaration. Each visited component
/// costs its slot and UTF-8 payload. This counts work even in failed
/// substitutions and does not try to predict allocator overhead.
pub const MAX_SUBSTITUTED_BYTES: usize = 4 << 20;
/// Shared by custom map copies, substitutions and owned font lists in a style map.
pub const MAX_DOCUMENT_SUBSTITUTED_BYTES: usize = 32 << 20;

#[derive(Clone, Debug)]
pub(crate) struct SubstitutionBudget {
    pub(crate) remaining: usize,
}

impl Default for SubstitutionBudget {
    fn default() -> Self {
        Self {
            remaining: MAX_DOCUMENT_SUBSTITUTED_BYTES,
        }
    }
}

impl SubstitutionBudget {
    // A substituted font-family is an owned list, unlike the other
    // inherited longhands (fixed size or shared). Its names may be large.
    pub(crate) fn reserve_families(&mut self, families: &[FontFamily]) -> bool {
        if matches!(families, [FontFamily::Generic(_)]) {
            return true; // Same storage as the initial value.
        }
        let Some(mut left) = self.remaining.checked_sub(size_of_val(families)) else {
            return false;
        };
        for family in families {
            if let FontFamily::Named(name) = family {
                let Some(next) = left.checked_sub(name.len()) else {
                    return false;
                };
                left = next;
            }
        }
        self.remaining = left;
        true
    }

    // Map copies share the values, but allocate new keys and entry slots.
    pub(crate) fn reserve_keys<'a>(&mut self, names: impl Iterator<Item = &'a String>) -> bool {
        for name in names {
            let entry = size_of::<(String, Arc<Vec<ComponentValue>>)>();
            let Some(left) = self.remaining.checked_sub(entry + name.len()) else {
                return false;
            };
            self.remaining = left;
        }
        true
    }

    pub(crate) fn substitute(
        &mut self,
        value: &[ComponentValue],
        custom: &BTreeMap<String, Arc<Vec<ComponentValue>>>,
        depth: usize,
    ) -> Option<Vec<ComponentValue>> {
        let allowance = self.remaining.min(MAX_SUBSTITUTED_BYTES);
        let mut budget = ValueBudget {
            values: MAX_SUBSTITUTED_VALUES,
            bytes: allowance,
        };
        let mut out = Vec::new();
        let result = substitute(value, custom, depth, &mut budget, &mut out);
        self.remaining -= allowance - budget.bytes;
        result.map(|()| out)
    }

    pub(crate) fn resolve(
        &mut self,
        id: LonghandId,
        shorthand: Option<ShorthandId>,
        value: &[ComponentValue],
        custom: &BTreeMap<String, Arc<Vec<ComponentValue>>>,
        quirks_mode: QuirksMode,
    ) -> Option<PropertyDeclaration> {
        let substituted = self.substitute(value, custom, 0)?;
        let name = match shorthand {
            Some(s) => s.name(),
            None => id.name(),
        };
        parse_declaration(name, &substituted, quirks_mode)
            .ok()?
            .into_iter()
            .find(|d| d.id() == Some(id))
    }
}

struct ValueBudget {
    values: usize,
    bytes: usize,
}

fn payload_bytes(value: &ComponentValue) -> usize {
    match value {
        ComponentValue::Function { name, .. } => name.len(),
        ComponentValue::Block { .. } => 0,
        ComponentValue::Token(token) => match token {
            Token::Ident(s)
            | Token::Function(s)
            | Token::AtKeyword(s)
            | Token::String(s)
            | Token::Url(s)
            | Token::Hash { value: s, .. }
            | Token::Dimension { unit: s, .. } => s.len(),
            Token::BadString
            | Token::BadUrl
            | Token::Delim(_)
            | Token::Number { .. }
            | Token::Percentage(_)
            | Token::Whitespace
            | Token::Cdo
            | Token::Cdc
            | Token::Colon
            | Token::Semicolon
            | Token::Comma
            | Token::LeftBracket
            | Token::RightBracket
            | Token::LeftParen
            | Token::RightParen
            | Token::LeftBrace
            | Token::RightBrace => 0,
        },
    }
}

/// Replaces each `var(--name[, fallback])` in a value with the custom property's value, or
/// its fallback. Missing values and expansions beyond [`MAX_SUBSTITUTED_VALUES`]
/// or [`MAX_SUBSTITUTED_BYTES`] are invalid at computed-value time.
pub fn substitute_variables(
    value: &[ComponentValue],
    custom: &BTreeMap<String, Arc<Vec<ComponentValue>>>,
    depth: usize,
) -> Option<Vec<ComponentValue>> {
    SubstitutionBudget::default().substitute(value, custom, depth)
}

fn substitute(
    value: &[ComponentValue],
    custom: &BTreeMap<String, Arc<Vec<ComponentValue>>>,
    depth: usize,
    budget: &mut ValueBudget,
    out: &mut Vec<ComponentValue>,
) -> Option<()> {
    if depth > 32 {
        return None;
    }
    for v in value {
        // Charge before cloning. Expand directly into the caller's output,
        // without reserving a whole input vector for each nested var().
        budget.values = budget.values.checked_sub(1)?;
        budget.bytes = budget
            .bytes
            .checked_sub(size_of::<ComponentValue>() + payload_bytes(v))?;
        match v {
            ComponentValue::Function { name, args } if name.eq_ignore_ascii_case("var") => {
                let mut parts = args.splitn(2, |a| matches!(a, ComponentValue::Token(Token::Comma)));
                let name = parts.next()?.iter().find_map(|a| match a {
                    ComponentValue::Token(Token::Ident(n)) if n.starts_with("--") => Some(n),
                    _ => None,
                })?;
                // A name can itself be long and repeatedly looked up.
                budget.bytes = budget.bytes.checked_sub(name.len())?;
                let replacement = match custom.get(name) {
                    Some(found) => found.as_slice(),
                    None => parts.next()?,
                };
                substitute(replacement, custom, depth + 1, budget, out)?;
            }
            ComponentValue::Function { name, args } => {
                let mut nested = Vec::new();
                substitute(args, custom, depth + 1, budget, &mut nested)?;
                out.push(ComponentValue::Function {
                    name: name.clone(),
                    args: nested,
                });
            }
            ComponentValue::Block { kind, contents } => {
                let mut nested = Vec::new();
                substitute(contents, custom, depth + 1, budget, &mut nested)?;
                out.push(ComponentValue::Block {
                    kind: *kind,
                    contents: nested,
                });
            }
            token => out.push(token.clone()),
        }
    }
    Some(())
}

/// A `WithVariables` declaration once its variables are known: the declaration of its
/// longhand, or `None` when the substituted value does not parse (it then acts as `unset`).
pub fn resolve_with_variables(
    id: LonghandId,
    shorthand: Option<ShorthandId>,
    value: &[ComponentValue],
    custom: &BTreeMap<String, Arc<Vec<ComponentValue>>>,
    quirks_mode: QuirksMode,
) -> Option<PropertyDeclaration> {
    SubstitutionBudget::default().resolve(id, shorthand, value, custom, quirks_mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse_component_values;

    fn parse(name: &str, css: &str) -> Result<Vec<PropertyDeclaration>, DeclarationError> {
        parse_declaration(name, &parse_component_values(css), QuirksMode::NoQuirks)
    }

    fn compute(declarations: &[PropertyDeclaration]) -> ComputedValues {
        let parent = ComputedValues::initial();
        let cx = ComputeContext {
            parent: &parent,
            lengths: LengthContext {
                font_metrics: &crate::values::FontUnitMetrics::default,
                font_size: 16.0,
                root_font_size: 16.0,
                viewport_width: 800.0,
                viewport_height: 600.0,
            },
            quirks_mode: QuirksMode::NoQuirks,
        };
        let mut style = ComputedValues::initial();
        for d in declarations {
            style.apply(d, &cx);
        }
        style.finish();
        style
    }

    #[test]
    fn background_shorthand_positions_and_resets_a_single_layer() {
        let mut values = parse("background", "url('a.png') no-repeat 0 1em red").unwrap();
        let style = compute(&values);
        assert_eq!(
            style.background_position,
            [ComputedLength::ZERO, ComputedLength::Px(16.)]
        );
        assert_eq!(style.background_repeat, BackgroundRepeat { x: false, y: false });
        assert_eq!(style.background_color, Color::Rgba(Rgba::new(255, 0, 0, 255)));
        let centered = compute(&parse("background", "url(b) -5px").unwrap());
        assert_eq!(
            centered.background_position,
            [ComputedLength::Px(-5.), ComputedLength::Percent(0.5)]
        );
        values.extend(parse("background", "none").unwrap());
        assert_eq!(compute(&values).background_position, [ComputedLength::ZERO; 2]);
        assert_eq!(compute(&values).background_repeat, BackgroundRepeat::BOTH);
        for invalid in [
            "url(a) url(b)",
            "right left",
            "red red",
            "url(a),url(b)",
            "url('a' junk)",
        ] {
            assert!(parse("background", invalid).is_err());
        }
    }

    #[test]
    fn the_registry_names_every_longhand_once() {
        for (i, id) in LonghandId::ALL.iter().enumerate() {
            assert_eq!(id.index(), i);
            assert_eq!(LonghandId::from_name(id.name()), Some(*id));
        }
        assert_eq!(LonghandId::from_name("MARGIN-TOP"), Some(LonghandId::MarginTop));
    }

    #[test]
    fn table_layout_is_local_but_border_collapse_inherits() {
        assert!(L::BorderCollapse.inherited());
        assert!(!L::TableLayout.inherited());
        let mut declarations = parse("table-layout", "fixed").unwrap();
        declarations.extend(parse("border-collapse", "collapse").unwrap());
        let style = compute(&declarations);
        assert_eq!(style.table_layout, TableLayout::Fixed);
        assert_eq!(style.border_collapse, BorderCollapse::Collapse);
        assert!(parse("table-layout", "collapse").is_err());
        assert!(parse("border-collapse", "separate collapse").is_err());
    }

    #[test]
    fn position_and_offsets_compute_without_inheriting() {
        use ComputedLengthOrAuto::{Auto, Length};
        let initial = ComputedValues::initial();
        assert_eq!(initial.position, Position::Static);
        assert_eq!([initial.top, initial.right, initial.bottom, initial.left], [Auto; 4]);
        for id in [L::Position, L::Top, L::Right, L::Bottom, L::Left] {
            assert!(!id.inherited());
        }
        for (css, expected) in [
            ("static", Position::Static),
            ("relative", Position::Relative),
            ("absolute", Position::Absolute),
            ("fixed", Position::Fixed),
            ("STICKY", Position::Sticky),
        ] {
            assert_eq!(compute(&parse("position", css).unwrap()).position, expected);
        }
        assert!(parse("position", "auto").is_err());
        assert_eq!(
            compute(&parse("top", "-0.5em").unwrap()).top,
            Length(ComputedLength::Px(-8.0))
        );
        assert_eq!(
            compute(&parse("right", "-25%").unwrap()).right,
            Length(ComputedLength::Percent(-0.25))
        );
        assert_eq!(
            compute(&parse("bottom", "0").unwrap()).bottom,
            Length(ComputedLength::ZERO)
        );
        assert_eq!(compute(&parse("left", "auto").unwrap()).left, Auto);
        for value in ["4", "none", "10px 20px"] {
            assert!(parse("left", value).is_err());
        }
    }

    #[test]
    fn float_computes_a_side_without_inheriting() {
        assert_eq!(ComputedValues::initial().float, Float::None);
        assert!(!L::Float.inherited());
        for (css, expected) in [("none", Float::None), ("left", Float::Left), ("RIGHT", Float::Right)] {
            assert_eq!(compute(&parse("float", css).unwrap()).float, expected);
        }
        assert!(parse("float", "both").is_err());
    }

    #[test]
    fn clear_computes_the_requested_sides_without_inheriting() {
        assert_eq!(ComputedValues::initial().clear, Clear::None);
        assert!(!L::Clear.inherited());
        for (css, expected) in [
            ("none", Clear::None),
            ("left", Clear::Left),
            ("right", Clear::Right),
            ("BOTH", Clear::Both),
        ] {
            assert_eq!(compute(&parse("clear", css).unwrap()).clear, expected);
        }
        assert!(parse("clear", "left right").is_err());
    }

    #[test]
    fn z_index_distinguishes_auto_from_integer_stack_levels() {
        assert_eq!(ComputedValues::initial().z_index, None);
        assert!(!L::ZIndex.inherited());
        for (css, expected) in [
            ("AUTO", None),
            ("0", Some(0)),
            ("-2", Some(-2)),
            ("+16777217", Some(16_777_217)),
            ("2147483648", Some(i32::MAX)),
            ("-2147483649", Some(i32::MIN)),
        ] {
            assert_eq!(compute(&parse("z-index", css).unwrap()).z_index, expected);
        }
        for css in ["1.0", "0.5", "1e1", "1px", "2%", "auto 1"] {
            assert!(parse("z-index", css).is_err(), "{css}");
        }
    }

    #[test]
    fn vertical_align_computes_signed_lengths_and_preserves_percentages() {
        use VerticalAlign::*;
        assert_eq!(ComputedValues::initial().vertical_align, Baseline);
        assert!(!L::VerticalAlign.inherited());
        for (css, expected) in [
            ("baseline", Baseline),
            ("sub", Sub),
            ("super", Super),
            ("TOP", Top),
            ("text-top", TextTop),
            ("middle", Middle),
            ("bottom", Bottom),
            ("text-bottom", TextBottom),
            ("0", Length(ComputedLength::ZERO)),
            ("-0.5em", Length(ComputedLength::Px(-8.0))),
            ("25%", Length(ComputedLength::Percent(0.25))),
        ] {
            assert_eq!(compute(&parse("vertical-align", css).unwrap()).vertical_align, expected);
        }
        for css in ["auto", "2", "top bottom"] {
            assert!(parse("vertical-align", css).is_err(), "{css}");
        }
    }

    #[test]
    fn margin_expands_like_the_box_pattern() {
        let style = compute(&parse("margin", "1px 2px 3px").unwrap());
        assert_eq!(style.margin_top, ComputedLengthOrAuto::Length(ComputedLength::Px(1.0)));
        assert_eq!(
            style.margin_right,
            ComputedLengthOrAuto::Length(ComputedLength::Px(2.0))
        );
        assert_eq!(
            style.margin_bottom,
            ComputedLengthOrAuto::Length(ComputedLength::Px(3.0))
        );
        assert_eq!(style.margin_left, ComputedLengthOrAuto::Length(ComputedLength::Px(2.0)));
        assert!(parse("margin", "1px 2px 3px 4px 5px").is_err());
    }

    #[test]
    fn border_sets_all_twelve_longhands() {
        let declarations = parse("border", "2px solid red").unwrap();
        assert_eq!(declarations.len(), 12);
        let style = compute(&declarations);
        assert_eq!(style.border_left_width, 2.0);
        assert_eq!(style.border_bottom_style, BorderStyle::Solid);
        assert_eq!(style.border_top_color, Color::Rgba(Rgba::new(255, 0, 0, 255)));
        // a style of none makes the width 0
        let style = compute(&parse("border-top", "5px").unwrap());
        assert_eq!(style.border_top_width, 0.0);
    }

    #[test]
    fn font_axis_declarations_accept_only_css_tags_and_numbers() {
        for css in ["normal", "'opsz' 12", "'wght' 441.5, 'AB ~' -1"] {
            assert!(parse("font-variation-settings", css).is_ok(), "{css}");
        }
        for css in [
            "'bad' 1",
            "'åBCD' 2",
            "wght 2",
            "'wght'",
            "'wght' 3,",
            "'wght' 3px",
            "'wght' 1e100",
            "'wght' 3 'opsz' 4",
        ] {
            assert!(parse("font-variation-settings", css).is_err(), "{css}");
        }
        for css in ["auto", "none"] {
            assert!(parse("font-optical-sizing", css).is_ok(), "{css}");
        }
        assert!(parse("font-optical-sizing", "normal").is_err());
    }

    #[test]
    fn fonts_compute() {
        let mut declarations = parse("font-size", "2em").unwrap();
        declarations.extend(parse("font-weight", "bolder").unwrap());
        declarations.extend(parse("font-family", "\"Helvetica Neue\", Arial Black, sans-serif").unwrap());
        let style = compute(&declarations);
        assert_eq!(style.font_size, 32.0);
        assert_eq!(style.font_weight, 700);
        assert_eq!(
            style.font_family,
            vec![
                FontFamily::Named("Helvetica Neue".into()),
                FontFamily::Named("Arial Black".into()),
                FontFamily::Generic(GenericFamily::SansSerif),
            ]
        );
    }

    #[test]
    fn font_shorthand_expands_before_computation_and_resets_omissions() {
        let paragraph = compute(&parse("font", "1em/1.25 serif").unwrap());
        assert_eq!(paragraph.line_height, ComputedLineHeight::Number(1.25));
        assert_eq!(paragraph.font_size, 16.0);

        let mut declarations = parse("font", "normal 600 italic 20px / 1 'Ahem', sans-serif").unwrap();
        let style = compute(&declarations);
        assert_eq!(style.font_style, FontStyle::Italic);
        assert_eq!(style.font_weight, 600);
        assert_eq!(style.font_size, 20.0);
        assert_eq!(style.line_height, ComputedLineHeight::Number(1.0));
        assert_eq!(
            style.font_family,
            vec![
                FontFamily::Named("Ahem".into()),
                FontFamily::Generic(GenericFamily::SansSerif)
            ]
        );
        declarations.extend(parse("font-optical-sizing", "none").unwrap());
        declarations.extend(parse("font-variation-settings", "'wdth' 120").unwrap());
        declarations.extend(parse("font", "medium serif").unwrap());
        let mut initial = ComputedValues::initial();
        initial.finish();
        assert_eq!(compute(&declarations), initial);

        let inherit = parse("font", "inherit").unwrap();
        assert_eq!(inherit.len(), 7);
        for d in parse("font", "20px/1em Ahem").unwrap() {
            assert!(inherit.contains(&PropertyDeclaration::CssWide(d.id().unwrap(), CssWideKeyword::Inherit)));
        }
    }

    #[test]
    fn font_shorthand_rejects_incomplete_or_invalid_components() {
        for css in [
            "italic oblique 1em serif",
            "bold 700 12px serif",
            "normal normal normal normal normal 12px serif",
            "20px",
            "bold serif",
            "20px/ Ahem",
            "20px/-1 Ahem",
            "20px/1",
            "20px/1 Ahem,",
            "20px 'Ahem',",
            "20px 'Ahem' serif",
            "20px inherit",
            "20px serif, unset",
        ] {
            assert_eq!(parse("font", css), Err(DeclarationError::InvalidValue), "{css}");
        }
        assert!(parse_declaration("font", &parse_component_values("20 serif"), QuirksMode::Quirks).is_err());
    }

    #[test]
    fn generated_content_accepts_one_string_or_suppression() {
        for value in ["''", r#""the\00A0""#, "none", "NORMAL"] {
            assert!(parse("content", value).is_ok(), "{value}");
        }
        for value in ["", "plain", "'a' 'b'", "attr(title)", "url(x)"] {
            assert_eq!(parse("content", value), Err(DeclarationError::InvalidValue), "{value}");
        }
    }

    #[test]
    fn direction_accepts_horizontal_base_directions() {
        assert!(parse("direction", "RTL").is_ok());
        assert!(parse("direction", "ltr").is_ok());
        assert_eq!(parse("direction", "auto"), Err(DeclarationError::InvalidValue));
    }

    #[test]
    fn invalid_and_unknown_are_told_apart() {
        assert_eq!(parse("color", "12px"), Err(DeclarationError::InvalidValue));
        assert_eq!(parse("not-a-property", "1"), Err(DeclarationError::UnknownProperty));
        assert_eq!(parse("padding", "-1px"), Err(DeclarationError::InvalidValue));
    }

    #[test]
    fn css_wide_keywords_cover_a_shorthand() {
        let declarations = parse("padding", "inherit").unwrap();
        assert_eq!(declarations.len(), 4);
        assert!(matches!(
            declarations[0],
            PropertyDeclaration::CssWide(L::PaddingTop, CssWideKeyword::Inherit)
        ));
    }

    #[test]
    fn unitless_lengths_only_in_quirks_mode() {
        let values = parse_component_values("10");
        assert!(parse_declaration("width", &values, QuirksMode::NoQuirks).is_err());
        assert!(parse_declaration("width", &values, QuirksMode::Quirks).is_ok());
        assert!(parse_declaration("border-radius", &values, QuirksMode::Quirks).is_err());
    }

    #[test]
    fn variables_are_substituted() {
        let mut custom = BTreeMap::new();
        custom.insert("--panel".to_string(), Arc::new(parse_component_values("#123456")));
        let value = parse_component_values("var(--panel)");
        let declaration = resolve_with_variables(L::BackgroundColor, None, &value, &custom, QuirksMode::NoQuirks);
        assert_eq!(
            declaration,
            Some(PropertyDeclaration::BackgroundColor(Color::Rgba(Rgba::new(
                0x12, 0x34, 0x56, 255
            ))))
        );
        let fallback = parse_component_values("var(--missing, 4px) solid red");
        let declaration = resolve_with_variables(
            L::BorderTopWidth,
            Some(ShorthandId::Border),
            &fallback,
            &custom,
            QuirksMode::NoQuirks,
        );
        assert_eq!(declaration, Some(PropertyDeclaration::BorderTopWidth(Length::px(4.0))));
        let missing = parse_component_values("var(--missing)");
        assert_eq!(
            resolve_with_variables(L::Color, None, &missing, &custom, QuirksMode::NoQuirks),
            None
        );
    }

    /// Thirty custom properties each using the one before twice would make 2^30 values:
    /// the substitution stops at its budget and the value is invalid, in a moment.
    #[test]
    fn exponential_substitution_stops_at_its_budget() {
        let mut custom = BTreeMap::new();
        custom.insert("--v0".to_string(), Arc::new(parse_component_values("1px")));
        for i in 1..=30 {
            let doubled = format!("var(--v{0}) var(--v{0})", i - 1);
            custom.insert(format!("--v{i}"), Arc::new(parse_component_values(&doubled)));
        }
        let small = substitute_variables(&parse_component_values("var(--v4)"), &custom, 0).unwrap();
        assert_eq!(small.len(), 16 + 15);
        assert_eq!(
            substitute_variables(&parse_component_values("var(--v30)"), &custom, 0),
            None
        );
    }

    #[test]
    fn substitution_charges_utf8_payloads_before_copying() {
        let text = "é".repeat(4096);
        let mut custom = BTreeMap::new();
        custom.insert(
            "--a".to_owned(),
            Arc::new(vec![ComponentValue::Token(Token::String(text.clone()))]),
        );
        let value = parse_component_values("var(--a)var(--a)");
        let cost = 2 * (2 * size_of::<ComponentValue>() + "var".len() + "--a".len() + text.len());
        let mut exact = SubstitutionBudget { remaining: cost };
        assert_eq!(exact.substitute(&value, &custom, 0).unwrap().len(), 2);
        assert_eq!(exact.remaining, 0);
        let mut short = SubstitutionBudget { remaining: cost - 1 };
        assert!(short.substitute(&value, &custom, 0).is_none());
        // The first copy and both lookups were charged, the second
        // string did not fit and its bytes were never spent.
        assert_eq!(short.remaining, size_of::<ComponentValue>() + text.len() - 1);
    }

    #[test]
    fn substitution_counts_nested_tokens_and_fallbacks() {
        let value = parse_component_values("var(--x,[f(é @test url(img) #id 3px)])");
        // var, block, f, five payload tokens and four spaces.
        let cost = 12 * size_of::<ComponentValue>() + "var--xfétestimgidpx".len();
        let mut budget = SubstitutionBudget { remaining: cost };
        assert!(budget.substitute(&value, &BTreeMap::new(), 0).is_some());
        assert_eq!(budget.remaining, 0);
    }

    #[test]
    fn substitution_bytes_stop_doubling_before_the_component_limit() {
        let mut custom = BTreeMap::new();
        custom.insert(
            "--v0".to_string(),
            Arc::new(vec![ComponentValue::Token(Token::String("x".repeat(8192)))]),
        );
        for i in 1..=10 {
            let doubled = format!("var(--v{0})var(--v{0})", i - 1);
            custom.insert(format!("--v{i}"), Arc::new(parse_component_values(&doubled)));
        }
        let small = substitute_variables(&parse_component_values("var(--v8)"), &custom, 0).unwrap();
        assert_eq!(small.len(), 256);
        // 1,024 string tokens are within the value cap, but their payloads
        // alone would copy 8 MiB. Keep the test bounded even if undone.
        let large = parse_component_values("var(--v10)");
        let mut budget = SubstitutionBudget::default();
        assert!(budget.substitute(&large, &custom, 0).is_none());
        let spent = MAX_DOCUMENT_SUBSTITUTED_BYTES - budget.remaining;
        assert!((MAX_SUBSTITUTED_BYTES - 16 * 1024..=MAX_SUBSTITUTED_BYTES).contains(&spent));
    }
}
