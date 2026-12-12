//! Layout for plugin-xiu-html: the styled document's boxes, laid out in a viewport, as a tree
//! of positioned fragments (D13).
//!
//! # What this crate owns
//!
//! - The box tree ([`build_box_tree`]): which boxes the styled document generates (CSS
//!   Display 3, CSS 2.1 9.2): block containers, inline boxes, text, line breaks, atomic
//!   inlines and replaced elements, anonymous blocks around inline content next to blocks,
//!   and white space processed (CSS Text 3, 4.1.1).
//! - Formatting contexts ([`layout`]): block layout (widths and heights by CSS 2.1 10.3.3
//!   and 10.6.3, `box-sizing`, min and max sizes, margin collapsing by 8.3.1) and inline
//!   layout (line breaking at UAX #14's opportunities, the line box's height from the strut
//!   and each inline box's `line-height`, `text-align`), shrink-to-fit widths for
//!   `inline-block`, and replaced elements' used sizes (10.3.2 and 10.6.2).
//! - The fragment tree ([`FragmentTree`]): every box's position and size after layout, the
//!   input to painting and to hit testing.
//! - The interface for replaced content's sizes ([`IntrinsicSizes`]): the engine says what
//!   an `img` shows and how big it is; this crate never fetches or decodes.
//!
//! # What it must not do
//!
//! - Parse, style, fetch or decode: it reads the DOM, the computed styles and the
//!   [`IntrinsicSizes`] it is given.
//! - Shape or measure text itself: every glyph and font metric comes through
//!   `lhtml-text`'s [`TextSystem`](lhtml_text::TextSystem).
//! - Paint: `lhtml-paint` turns fragments into the display list.
//!
//! # State of this crate (0.2.0)
//!
//! Normal flow only, left to right. 0.2.0 added the incremental relayout of a changed
//! subtree (`layout_changed`, with the block measurements it reuses). Tables, flex and grid containers are laid out as
//! blocks until their layouts come; there are no floats or positioning (their properties
//! are not in the registry yet); an inline box holding a block becomes a block instead of
//! being split around it; an `inline-block`'s baseline is its bottom margin edge; bidi
//! reordering and `text-align: justify` wait for the text work in T33. Each of these is a
//! step of O14, checked against WPT's reftests as it lands.

#![forbid(unsafe_code)]

mod box_tree;
mod flow;
mod fragment;
mod inline;

use lhtml_css::ComputedValues;
use lhtml_css::properties::{FontFamily, FontOpticalSizing, GenericFamily};
use lhtml_text::{Family, FontQuery, FontStyle};

pub use box_tree::{
    BoxId, BoxKind, BoxTree, ImageInfo, IntrinsicSizes, LayoutBox, MAX_BOX_DEPTH, NoImages, build_box_tree,
};
pub use flow::{BlockMeasurements, Viewport, layout, layout_changed};
pub use fragment::{BoxFragment, Fragment, FragmentKind, FragmentTree, LineFragment, TextFragment};

/// A point in CSS px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A size in CSS px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

/// A rectangle in CSS px, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn translate(&self, dx: f32, dy: f32) -> Rect {
        Rect {
            x: self.x + dx,
            y: self.y + dy,
            ..*self
        }
    }

    /// The rectangle grown by the edges on each side.
    pub fn outset(&self, edges: &Edges) -> Rect {
        Rect {
            x: self.x - edges.left,
            y: self.y - edges.top,
            width: self.width + edges.horizontal(),
            height: self.height + edges.vertical(),
        }
    }

    /// The smallest rectangle holding both.
    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }
}

/// Widths on a box's four sides (margins, borders, padding), in CSS px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const ZERO: Edges = Edges {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }
}

/// The font matching inputs and variation coordinates for an element's text.
pub fn font_query(style: &ComputedValues) -> FontQuery {
    let families = style
        .font_family
        .iter()
        .map(|family| match family {
            FontFamily::Named(name) => Family::Named(name.clone()),
            FontFamily::Generic(GenericFamily::Serif) => Family::Serif,
            FontFamily::Generic(GenericFamily::SansSerif) => Family::SansSerif,
            FontFamily::Generic(GenericFamily::Monospace) => Family::Monospace,
            FontFamily::Generic(GenericFamily::Cursive) => Family::Cursive,
            FontFamily::Generic(GenericFamily::Fantasy) => Family::Fantasy,
            FontFamily::Generic(GenericFamily::SystemUi) => Family::SystemUi,
        })
        .collect();
    FontQuery {
        families,
        weight: style.font_weight,
        style: match style.font_style {
            lhtml_css::properties::FontStyle::Normal => FontStyle::Normal,
            lhtml_css::properties::FontStyle::Italic => FontStyle::Italic,
            lhtml_css::properties::FontStyle::Oblique => FontStyle::Oblique,
        },
        stretch: 100.0,
        variations: style.font_variation_settings.clone(),
        optical_size: (style.font_optical_sizing == FontOpticalSizing::Auto).then_some(style.font_size),
    }
}

#[cfg(test)]
mod tests;
