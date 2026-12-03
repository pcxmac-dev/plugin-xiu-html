//! The fragment tree: boxes after layout, positioned and sized.
//!
//! Positions are relative: a box fragment's content rectangle is relative to its parent's
//! content box (the root's to the canvas origin), a line's to its block's content box, and
//! what sits in a line to the line's top left. Painting adds the offsets up on its way down.

use std::fmt::Write as _;
use std::sync::Arc;

use lhtml_css::{ComputedValues, Rgba};
use lhtml_dom::{Document, NodeId};
use lhtml_text::ShapedGlyph;

use crate::box_tree::ImageInfo;
use crate::{Edges, Rect, Size};

/// What a box fragment is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FragmentKind {
    Block,
    AnonymousBlock,
    /// One line's piece of an inline box: only its background and borders (its content
    /// follows it in the line).
    Inline,
    InlineBlock,
    Replaced,
}

/// A box after layout.
#[derive(Clone, Debug)]
pub struct BoxFragment {
    pub kind: FragmentKind,
    pub node: Option<NodeId>,
    pub style: Arc<ComputedValues>,
    /// The content box, relative to the parent's content box (or to the line).
    pub content: Rect,
    pub padding: Edges,
    pub border: Edges,
    pub margin: Edges,
    /// Children, relative to this fragment's content box.
    pub children: Vec<Fragment>,
    /// What a replaced element shows.
    pub image: Option<ImageInfo>,
}

impl BoxFragment {
    pub fn padding_box(&self) -> Rect {
        self.content.outset(&self.padding)
    }

    pub fn border_box(&self) -> Rect {
        self.padding_box().outset(&self.border)
    }

    pub fn margin_box(&self) -> Rect {
        self.border_box().outset(&self.margin)
    }
}

/// One line box.
#[derive(Clone, Debug)]
pub struct LineFragment {
    /// Relative to the block container's content box.
    pub rect: Rect,
    /// The baseline, from the line's top.
    pub baseline: f32,
    /// What the line holds, in painting order: an inline box's fragment comes before the
    /// text and boxes inside it.
    pub children: Vec<Fragment>,
}

/// A piece of text on one line, in one style.
#[derive(Clone, Debug)]
pub struct TextFragment {
    /// The text node it came from.
    pub node: Option<NodeId>,
    pub style: Arc<ComputedValues>,
    /// The text's content area (ascent and descent of its first font), relative to the
    /// line's top left.
    pub rect: Rect,
    /// The baseline, from the line's top.
    pub baseline: f32,
    pub font_size: f32,
    /// The glyphs, their `x` from `rect.x`, `y` from the baseline.
    pub glyphs: Vec<ShapedGlyph>,
    /// The text the glyphs show; the glyphs' clusters are byte offsets in it.
    pub text: String,
}

#[derive(Clone, Debug)]
pub enum Fragment {
    Box(BoxFragment),
    Line(LineFragment),
    Text(TextFragment),
}

/// A document after layout.
#[derive(Clone, Debug)]
pub struct FragmentTree {
    /// The root element's fragment.
    pub root: Option<BoxFragment>,
    /// The viewport it was laid out in.
    pub viewport: Size,
    /// The scrollable overflow: everything's extent from the origin, at least the viewport.
    pub scrollable: Size,
    /// The canvas's background: the root's, or the body's when the root's is transparent
    /// (CSS Backgrounds 3, 2.11.2).
    pub canvas_background: Rgba,
    /// The element whose background became the canvas's: it is not drawn again on it.
    pub canvas_background_node: Option<NodeId>,
}

impl FragmentTree {
    /// The tree as indented text, one fragment per line (for the CLI and tests).
    pub fn dump(&self, doc: &Document) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "Viewport {}x{}, scrollable {}x{}, canvas {}",
            self.viewport.width,
            self.viewport.height,
            self.scrollable.width,
            self.scrollable.height,
            hex(self.canvas_background)
        );
        if let Some(root) = &self.root {
            dump_box(doc, root, 1, &mut out);
        }
        out
    }
}

fn hex(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
}

fn rect(r: &Rect) -> String {
    format!("({}, {}, {}x{})", r.x, r.y, r.width, r.height)
}

fn dump_box(doc: &Document, b: &BoxFragment, depth: usize, out: &mut String) {
    let name = b
        .node
        .and_then(|n| doc.local_name(n))
        .map(|n| format!(" <{n}>"))
        .unwrap_or_default();
    let _ = writeln!(
        out,
        "{:indent$}{:?}{name} border box {}",
        "",
        b.kind,
        rect(&b.border_box()),
        indent = depth * 2
    );
    for child in &b.children {
        dump_fragment(doc, child, depth + 1, out);
    }
}

fn dump_fragment(doc: &Document, f: &Fragment, depth: usize, out: &mut String) {
    match f {
        Fragment::Box(b) => dump_box(doc, b, depth, out),
        Fragment::Line(line) => {
            let _ = writeln!(
                out,
                "{:indent$}Line {} baseline {}",
                "",
                rect(&line.rect),
                line.baseline,
                indent = depth * 2
            );
            for child in &line.children {
                dump_fragment(doc, child, depth + 1, out);
            }
        }
        Fragment::Text(t) => {
            let _ = writeln!(
                out,
                "{:indent$}Text {:?} {} {} glyphs",
                "",
                t.text,
                rect(&t.rect),
                t.glyphs.len(),
                indent = depth * 2
            );
        }
    }
}
