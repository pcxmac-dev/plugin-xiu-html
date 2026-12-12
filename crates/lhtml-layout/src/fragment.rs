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
    /// One line's piece of an inline box. Positioned pieces own their content,
    /// otherwise the content follows the fragment in the line.
    Inline,
    InlineBlock,
    Replaced,
}

/// A box after layout.
#[derive(Clone, Debug, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
pub struct LineFragment {
    /// Relative to the block container's content box.
    pub rect: Rect,
    /// Content after a forced break cannot share this line.
    pub forced_break: bool,
    /// The baseline, from the line's top.
    pub baseline: f32,
    /// What the line holds, in painting order: an inline box's fragment comes before the
    /// text and boxes inside it.
    pub children: Vec<Fragment>,
}

/// A piece of text on one line, in one style.
#[derive(Clone, Debug, PartialEq)]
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

#[derive(Clone, Debug, PartialEq)]
pub enum Fragment {
    Box(BoxFragment),
    Line(LineFragment),
    Text(TextFragment),
}

/// A document after layout.
#[derive(Clone, Debug, PartialEq)]
pub struct FragmentTree {
    /// A box, text, glyph or fragment allowance ran out. Only complete
    /// lines are retained when a line would exceed the fragment limits.
    pub truncated: bool,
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
    /// The tree as indented text, one fragment per line (for the CLI and tests), walked with
    /// a stack of its own rather than by recursion.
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
        let Some(root) = &self.root else {
            return out;
        };
        dump_box(doc, root, 1, &mut out);
        let mut stack: Vec<(&Fragment, usize)> = root.children.iter().rev().map(|f| (f, 2)).collect();
        while let Some((fragment, depth)) = stack.pop() {
            let children = match fragment {
                Fragment::Box(b) => {
                    dump_box(doc, b, depth, &mut out);
                    &b.children
                }
                Fragment::Line(line) => {
                    let _ = writeln!(
                        out,
                        "{:indent$}Line {} baseline {}",
                        "",
                        rect(&line.rect),
                        line.baseline,
                        indent = depth * 2
                    );
                    &line.children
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
                    continue;
                }
            };
            stack.extend(children.iter().rev().map(|f| (f, depth + 1)));
        }
        out
    }

    /// How deep the fragments nest: the root alone is 1.
    pub fn depth(&self) -> usize {
        let Some(root) = &self.root else {
            return 0;
        };
        let mut deepest = 1;
        let mut stack: Vec<(&Fragment, usize)> = root.children.iter().map(|f| (f, 2)).collect();
        while let Some((fragment, depth)) = stack.pop() {
            deepest = deepest.max(depth);
            let children = match fragment {
                Fragment::Box(b) => &b.children,
                Fragment::Line(line) => &line.children,
                Fragment::Text(_) => continue,
            };
            stack.extend(children.iter().map(|f| (f, depth + 1)));
        }
        deepest
    }
}

/// Taken apart a level at a time: dropped as they are, the nested vectors of a deep tree
/// would each take a stack frame, and a tree is often dropped far from the thread that laid
/// it out (an embedder's main thread).
impl Drop for FragmentTree {
    fn drop(&mut self) {
        let Some(mut root) = self.root.take() else {
            return;
        };
        let mut pending = vec![std::mem::take(&mut root.children)];
        while let Some(children) = pending.pop() {
            for child in children {
                match child {
                    Fragment::Box(mut b) => pending.push(std::mem::take(&mut b.children)),
                    Fragment::Line(mut line) => pending.push(std::mem::take(&mut line.children)),
                    Fragment::Text(_) => {}
                }
            }
        }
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
}
