//! The box tree: the boxes the styled document generates (CSS Display 3, CSS 2.1 9.2), with
//! white space processed (CSS Text 3, 4.1.1).

use std::fmt::Write as _;
use std::sync::Arc;

use lhtml_css::properties::{Display, Float, Position, WhiteSpace};
use lhtml_css::{ComputedValues, LonghandId, StyleMap};
use lhtml_dom::{Document, NodeData, NodeId};

use crate::{MAX_FRAGMENTS, MAX_FRAGMENTS_PER_NODE, MAX_LAYOUT_TEXT_BYTES};

/// A box's index in its [`BoxTree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BoxId(pub u32);

impl BoxId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What a replaced element shows, as the engine found it.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageInfo {
    /// The image's URL, resolved.
    pub url: String,
    pub media_type: Option<String>,
    /// The natural size in CSS px (image pixels at a density of 1).
    pub width: f32,
    pub height: f32,
    /// The SHA-256 of the image's bytes, when the engine had them.
    pub fingerprint: Option<[u8; 32]>,
}

/// The engine's answer to "what does this replaced element show, and how big is it?".
pub trait IntrinsicSizes {
    /// The image `element` shows (an `img`'s current request), or `None` when it shows
    /// none: no source, not fetched, not an image.
    fn image(&self, element: NodeId) -> Option<ImageInfo>;
}

/// No images at all.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoImages;

impl IntrinsicSizes for NoImages {
    fn image(&self, _element: NodeId) -> Option<ImageInfo> {
        None
    }
}

/// What kind of box.
#[derive(Clone, Debug, PartialEq)]
pub enum BoxKind {
    /// A block container: the root, `block`, `list-item`, `flow-root` (and, until their
    /// layouts come, tables, flex and grid containers).
    Block,
    /// A block wrapping inline-level boxes that sit next to block-level ones (CSS 2.1
    /// 9.2.1.1).
    AnonymousBlock,
    /// An inline box (`display: inline`, not replaced).
    Inline,
    /// A piece of an inline split around in-flow blocks (§9.2.1.1).
    /// Only the first and last pieces keep the corresponding inline edges.
    InlinePart { first: bool, last: bool },
    /// An inline-level block container (`inline-block`; `inline-table`, `inline-flex` and
    /// `inline-grid` for now).
    InlineBlock,
    /// A replaced element (`img` or an image `object`), and what it shows.
    Replaced(Option<ImageInfo>),
    /// Text, its white space processed.
    Text(String),
    /// A forced line break (`br`, or a preserved newline).
    LineBreak,
}

/// One box.
#[derive(Clone, Debug)]
pub struct LayoutBox {
    pub kind: BoxKind,
    /// The node that generated it (`None` for anonymous boxes).
    pub node: Option<NodeId>,
    /// Its style: a text box's is its parent element's, an anonymous box's inherits.
    pub style: Arc<ComputedValues>,
    /// Whether it takes part in a block formatting context (otherwise it sits in lines).
    pub block_level: bool,
    pub children: Vec<BoxId>,
}

impl LayoutBox {
    pub(crate) fn inline_ends(&self) -> (bool, bool) {
        match self.kind {
            BoxKind::InlinePart { first, last } => (first, last),
            _ => (true, true),
        }
    }

    /// CSS 2.2 §9.7. Absolute positioning takes precedence over floating.
    /// Text and breaks share a parent's style but never float on their own.
    pub(crate) fn is_float(&self) -> bool {
        self.style.float != Float::None
            && !self.style.position.is_absolute()
            && !matches!(self.kind, BoxKind::Text(_) | BoxKind::LineBreak)
    }
}

/// The boxes of a document.
#[derive(Clone, Debug, Default)]
pub struct BoxTree {
    boxes: Vec<LayoutBox>,
    root: Option<BoxId>,
    body: Option<BoxId>,
    pub(crate) truncated: bool,
}

impl BoxTree {
    /// Replace the children of a block container or atomic inline. These start a new
    /// inline formatting context, so whitespace on either side is independent. Return
    /// false if an outer display change requires rebuilding the enclosing context.
    pub fn rebuild_contents(
        &mut self,
        doc: &Document,
        styles: &StyleMap,
        images: &dyn IntrinsicSizes,
        node: NodeId,
    ) -> bool {
        if self.truncated {
            return false;
        }
        let Some(style) = styles.get(node).cloned() else {
            return false;
        };
        // Generated text uses the originating element for its fragment
        // budget. Only the element's own box can own the rebuilt subtree.
        let Some(index) = self
            .boxes
            .iter()
            .position(|b| b.node == Some(node) && !matches!(b.kind, BoxKind::Text(_) | BoxKind::LineBreak))
        else {
            return false;
        };
        let owner = &self.boxes[index];
        if !matches!(owner.kind, BoxKind::Block | BoxKind::InlineBlock)
            || owner.style.display != style.display
            || owner.style.position.is_absolute() != style.position.is_absolute()
            || owner.style.float != style.float
            || style.display == Display::Inline
        {
            return false;
        }
        let old_len = self.boxes.len();
        let text_bytes: usize = self
            .boxes
            .iter()
            .map(|b| match &b.kind {
                BoxKind::Text(t) => t.len(),
                _ => 0,
            })
            .sum();
        let mut builder = Builder {
            doc,
            styles,
            images,
            text_left: MAX_LAYOUT_TEXT_BYTES - text_bytes,
            truncated: false,
            boxes: std::mem::take(&mut self.boxes),
            after_space: true,
            depth: doc.ancestors(node).filter(|n| doc.is_element(*n)).count(),
        };
        let children = builder.children_of(node, &style);
        let children = builder.wrap_inline_runs(children, &style);
        if builder.truncated {
            // The old and new branch shared the allowance. Retry as a full
            // build so the replaced branch does not reduce the final budget.
            builder.boxes.truncate(old_len);
            self.boxes = builder.boxes;
            return false;
        }
        builder.boxes[index].children = children;
        builder.boxes[index].style = table_box_style(style);

        // Compact the arena after replacement, moving unaffected boxes intact. Keeping
        // abandoned text and child vectors here would grow the session on every click.
        let mut live = vec![false; builder.boxes.len()];
        let mut pending: Vec<_> = self.root.into_iter().collect();
        while let Some(id) = pending.pop() {
            live[id.index()] = true;
            pending.extend(&builder.boxes[id.index()].children);
        }
        let mut ids = vec![BoxId(0); live.len()];
        for (i, b) in builder.boxes.into_iter().enumerate() {
            if live[i] {
                ids[i] = BoxId(self.boxes.len() as u32);
                self.boxes.push(b);
            }
        }
        for b in &mut self.boxes {
            for id in &mut b.children {
                *id = ids[id.index()];
            }
        }
        self.root = self.root.map(|id| ids[id.index()]);
        self.body = self.body.filter(|id| live[id.index()]).map(|id| ids[id.index()]);
        true
    }

    /// The root element's box (`None` when the root is `display: none` or missing).
    pub fn root(&self) -> Option<BoxId> {
        self.root
    }

    /// The `body` element's box when it is the root's child: its background can become the
    /// canvas's.
    pub fn body(&self) -> Option<BoxId> {
        self.body
    }

    pub fn get(&self, id: BoxId) -> &LayoutBox {
        &self.boxes[id.index()]
    }

    pub fn len(&self) -> usize {
        self.boxes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    pub(crate) fn has_positioned_boxes(&self) -> bool {
        self.boxes.iter().any(|b| b.style.position != Position::Static)
    }

    pub(crate) fn has_floats(&self) -> bool {
        self.boxes.iter().any(LayoutBox::is_float)
    }

    /// The tree as indented text, one box per line (for the CLI and tests), walked with a
    /// stack of its own rather than by recursion.
    pub fn dump(&self, doc: &Document) -> String {
        let mut out = String::new();
        let mut stack: Vec<(BoxId, usize)> = self.root.map(|root| (root, 0)).into_iter().collect();
        while let Some((id, depth)) = stack.pop() {
            self.dump_box(doc, id, depth, &mut out);
            stack.extend(self.get(id).children.iter().rev().map(|&child| (child, depth + 1)));
        }
        out
    }

    fn dump_box(&self, doc: &Document, id: BoxId, depth: usize, out: &mut String) {
        let b = self.get(id);
        let name = b
            .node
            .and_then(|n| doc.local_name(n))
            .map(|n| format!(" <{n}>"))
            .unwrap_or_default();
        let level = if b.block_level { "block-level" } else { "inline-level" };
        let _ = match &b.kind {
            BoxKind::Text(text) => writeln!(out, "{:indent$}Text {text:?}", "", indent = depth * 2),
            BoxKind::Replaced(image) => writeln!(
                out,
                "{:indent$}Replaced{name} {level} {}",
                "",
                image.as_ref().map_or("(nothing)", |i| i.url.as_str()),
                indent = depth * 2
            ),
            kind => writeln!(out, "{:indent$}{kind:?}{name} {level}", "", indent = depth * 2),
        };
    }

    /// How deep the boxes nest: the root alone is 1.
    pub fn depth(&self) -> usize {
        let mut deepest = 0;
        let mut stack: Vec<(BoxId, usize)> = self.root.map(|root| (root, 1)).into_iter().collect();
        while let Some((id, depth)) = stack.pop() {
            deepest = deepest.max(depth);
            stack.extend(self.get(id).children.iter().map(|&child| (child, depth + 1)));
        }
        deepest
    }
}

/// The deepest the box tree builder follows elements: an element nested deeper than this
/// below the root gets no box of its own, and what it holds (text, line breaks, images) is
/// laid out inline where it would have been. The parser never nests deeper
/// (`lhtml_parse::MAX_TREE_DEPTH`, 512), so this is for trees built otherwise. Layout and
/// paint walk the box tree by recursion, so this limit is what keeps them inside the stack
/// the engine gives them (`lhtml-engine`'s `ENGINE_STACK_SIZE`).
pub const MAX_BOX_DEPTH: usize = 512;

/// Builds the box tree of a styled document. `images` says what replaced elements show.
pub fn build_box_tree(doc: &Document, styles: &StyleMap, images: &dyn IntrinsicSizes) -> BoxTree {
    let mut builder = Builder {
        doc,
        styles,
        images,
        text_left: MAX_LAYOUT_TEXT_BYTES,
        truncated: false,
        boxes: Vec::new(),
        after_space: true,
        depth: 0,
    };
    let mut tree = BoxTree::default();
    let Some(root) = doc.document_element() else {
        return tree;
    };
    let Some(style) = styles.get(root).cloned() else {
        return tree;
    };
    if style.display == Display::None {
        return tree;
    }
    // the root element is always a block container (CSS Display 3, 2.7)
    let id = builder.push(LayoutBox {
        kind: BoxKind::Block,
        node: Some(root),
        style: style.clone(),
        block_level: true,
        children: Vec::new(),
    });
    builder.after_space = true;
    let children = builder.children_of(root, &style);
    let children = builder.wrap_inline_runs(children, &style);
    let body = doc.body().and_then(|body| {
        children
            .iter()
            .copied()
            .find(|&c| builder.boxes[c.index()].node == Some(body))
    });
    builder.boxes[id.index()].children = children;
    tree.boxes = builder.boxes;
    tree.truncated = builder.truncated;
    tree.root = Some(id);
    tree.body = body;
    tree
}

struct Builder<'a> {
    doc: &'a Document,
    styles: &'a StyleMap,
    images: &'a dyn IntrinsicSizes,
    boxes: Vec<LayoutBox>,
    text_left: usize,
    truncated: bool,
    /// Whether the inline content so far ends in a collapsible space (or nothing), so that
    /// a following collapsible space is removed.
    after_space: bool,
    /// How many elements' children are being built, one inside another.
    depth: usize,
}

impl Builder<'_> {
    // Ancestors other than the root are pushed after their children.
    // Keep space for them so stopping mid-subtree leaves a connected tree.
    fn room(&self) -> usize {
        MAX_FRAGMENTS.saturating_sub(self.boxes.len() + self.depth.saturating_sub(1))
    }

    fn push(&mut self, b: LayoutBox) -> BoxId {
        debug_assert!(self.boxes.len() < MAX_FRAGMENTS);
        self.boxes.push(b);
        BoxId((self.boxes.len() - 1) as u32)
    }

    fn children_of(&mut self, element: NodeId, style: &Arc<ComputedValues>) -> Vec<BoxId> {
        let mut out = Vec::new();
        self.depth += 1;
        let mut generated_left = MAX_FRAGMENTS_PER_NODE;
        if let Some(before) = self.styles.before(element).cloned() {
            self.generated(element, before, &mut generated_left, &mut out);
        }
        for child in self.doc.children(element) {
            if self.room() == 0 {
                self.truncated = true;
                break;
            }
            match self.doc.data(child) {
                NodeData::Text(text) => self.text(child, text, style, &mut out, MAX_FRAGMENTS_PER_NODE),
                NodeData::Element(_) if self.depth >= MAX_BOX_DEPTH => self.flattened(child, &mut out),
                NodeData::Element(_) => self.element(child, &mut out),
                _ => {}
            }
        }
        if let Some(after) = self.styles.after(element).cloned() {
            self.generated(element, after, &mut generated_left, &mut out);
        }
        self.depth -= 1;
        out
    }

    /// CSS 2.2 §12.1. A generated inline is a child in the box tree only.
    /// Keep static text in the ordinary whitespace, shaping and layout paths.
    fn generated(&mut self, owner: NodeId, style: Arc<ComputedValues>, pieces_left: &mut usize, out: &mut Vec<BoxId>) {
        let Some(text) = style.content.as_deref() else { return };
        if style.position != Position::Static || style.float != Float::None {
            return;
        }
        let kind = match style.display {
            Display::Inline => BoxKind::Inline,
            Display::InlineBlock => BoxKind::InlineBlock,
            _ => return,
        };
        if self.depth >= MAX_BOX_DEPTH || self.room() == 0 || *pieces_left == 0 {
            self.truncated = true;
            return;
        }
        let atomic = kind == BoxKind::InlineBlock;
        if atomic {
            self.after_space = true;
        }
        // Reserve the wrapper while building its children. Charge repeated
        // matches even for source bytes that collapse to no visible text.
        self.depth += 1;
        *pieces_left -= 1;
        let remaining = self.text_left.saturating_sub(text.len());
        let mut children = Vec::new();
        self.text(owner, text, &style, &mut children, *pieces_left);
        self.text_left = remaining;
        *pieces_left -= children.len();
        self.depth -= 1;
        if atomic {
            self.after_space = false;
        }
        out.push(self.push(LayoutBox {
            kind,
            node: None,
            style,
            block_level: false,
            children,
        }));
    }

    /// Past [`MAX_BOX_DEPTH`]: an element's subtree in tree order, with a stack rather than
    /// recursion, its text, line breaks and images added inline where the element would
    /// have been, and no boxes for the elements themselves (`display: none` still hides).
    fn flattened(&mut self, element: NodeId, out: &mut Vec<BoxId>) {
        let mut stack = vec![element];
        while let Some(node) = stack.pop() {
            if self.room() == 0 {
                self.truncated = true;
                break;
            }
            match self.doc.data(node) {
                NodeData::Text(text) => {
                    let Some(style) = self.doc.parent(node).and_then(|p| self.styles.get(p)).cloned() else {
                        continue;
                    };
                    self.text(node, text, &style, out, MAX_FRAGMENTS_PER_NODE);
                }
                NodeData::Element(_) => {
                    let Some(style) = self.styles.get(node).cloned() else {
                        continue;
                    };
                    if style.display == Display::None {
                        continue;
                    }
                    let kind = if self.doc.is_html_element(node, "br") {
                        self.after_space = true;
                        BoxKind::LineBreak
                    } else if let Some(image) = self.replacement(node) {
                        if style.float == Float::None && !style.position.is_absolute() {
                            self.after_space = false;
                        }
                        image
                    } else {
                        let start = stack.len();
                        stack.extend(self.doc.children(node));
                        stack[start..].reverse();
                        continue;
                    };
                    let floated = matches!(kind, BoxKind::Replaced(_))
                        && style.float != Float::None
                        && !style.position.is_absolute();
                    out.push(self.push(LayoutBox {
                        kind,
                        node: Some(node),
                        style,
                        block_level: floated,
                        children: Vec::new(),
                    }));
                }
                _ => {}
            }
        }
    }

    fn text(&mut self, node: NodeId, text: &str, style: &Arc<ComputedValues>, out: &mut Vec<BoxId>, limit: usize) {
        let mut end = text.len().min(self.text_left);
        if end < text.len() {
            self.truncated = true;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
        }
        let limit = self.room().min(limit);
        for piece in process_white_space(
            &text[..end],
            style.white_space,
            &mut self.after_space,
            limit,
            &mut self.truncated,
        ) {
            let kind = match piece {
                Piece::Text(t) => {
                    self.text_left -= t.len();
                    BoxKind::Text(t)
                }
                Piece::Break => BoxKind::LineBreak,
            };
            out.push(self.push(LayoutBox {
                kind,
                node: Some(node),
                style: style.clone(),
                block_level: false,
                children: Vec::new(),
            }));
        }
    }

    fn replacement(&self, node: NodeId) -> Option<BoxKind> {
        if self.doc.is_html_element(node, "img") {
            Some(BoxKind::Replaced(self.images.image(node)))
        } else if self.doc.is_html_element(node, "object") {
            self.images.image(node).map(|image| BoxKind::Replaced(Some(image)))
        } else {
            None
        }
    }

    fn element(&mut self, node: NodeId, out: &mut Vec<BoxId>) {
        let Some(style) = self.styles.get(node).cloned() else {
            return;
        };
        match style.display {
            Display::None => return,
            Display::Contents => {
                out.extend(self.children_of(node, &style));
                return;
            }
            _ => {}
        }
        // CSS 2.2 §9.7. Blockify without changing surrounding white space.
        let out_of_flow = style.position.is_absolute() || style.float != Float::None;
        let before = self.after_space;
        let inline_level = style.display.is_inline_level() && !out_of_flow;
        if self.doc.is_html_element(node, "br") {
            self.after_space = true;
            out.push(self.push(LayoutBox {
                kind: BoxKind::LineBreak,
                node: Some(node),
                style,
                block_level: false,
                children: Vec::new(),
            }));
            return;
        }
        if let Some(kind) = self.replacement(node) {
            self.after_space = if out_of_flow { before } else { !inline_level };
            out.push(self.push(LayoutBox {
                kind,
                node: Some(node),
                style,
                block_level: !inline_level,
                children: Vec::new(),
            }));
            return;
        }
        if style.display == Display::Inline && !out_of_flow {
            let children = self.children_of(node, &style);
            if children.iter().any(|c| {
                let b = &self.boxes[c.index()];
                b.block_level && !b.style.position.is_absolute()
            }) {
                // A positioned inline still needs an ancestor for translations
                // and containing blocks, and floats need separate placement.
                if style.position == Position::Static && !children.iter().any(|c| self.boxes[c.index()].is_float()) {
                    self.split_inline(node, style, children, out);
                    return;
                }
                let children = self.wrap_inline_runs(children, &style);
                self.after_space = true;
                out.push(self.push(LayoutBox {
                    kind: BoxKind::Block,
                    node: Some(node),
                    style,
                    block_level: true,
                    children,
                }));
                return;
            }
            out.push(self.push(LayoutBox {
                kind: BoxKind::Inline,
                node: Some(node),
                style,
                block_level: false,
                children,
            }));
            return;
        }
        // a block container: a new inline formatting context starts inside it
        self.after_space = true;
        let children = self.children_of(node, &style);
        let children = self.wrap_inline_runs(children, &style);
        let kind = if inline_level {
            BoxKind::InlineBlock
        } else {
            BoxKind::Block
        };
        // after an atomic inline the line goes on; after a block a new one starts
        self.after_space = if out_of_flow { before } else { !inline_level };
        out.push(self.push(LayoutBox {
            kind,
            node: Some(node),
            style: table_box_style(style),
            block_level: !inline_level,
            children,
        }));
    }

    /// CSS 2.2 §9.2.1.1. Hoist each block to the nearest block container.
    /// Nested inlines split in turn. Keep empty first and last pieces for
    /// their decorations, and share the computed style across every piece.
    fn split_inline(&mut self, node: NodeId, style: Arc<ComputedValues>, children: Vec<BoxId>, out: &mut Vec<BoxId>) {
        let mut first = true;
        let mut parts = 0;
        let mut run = Vec::new();
        for next in children.into_iter().map(Some).chain([None]) {
            if let Some(id) = next {
                let b = &self.boxes[id.index()];
                if !b.block_level || b.style.position.is_absolute() {
                    run.push(id);
                    continue;
                }
            }
            let last = next.is_none();
            if first || last || !run.is_empty() {
                if self.room() == 0 || parts == MAX_FRAGMENTS_PER_NODE {
                    self.truncated = true;
                    return;
                }
                parts += 1;
                out.push(self.push(LayoutBox {
                    kind: BoxKind::InlinePart { first, last },
                    node: Some(node),
                    style: style.clone(),
                    block_level: false,
                    children: std::mem::take(&mut run),
                }));
                first = false;
            }
            if let Some(id) = next {
                out.push(id);
            }
        }
    }

    /// A block container's children: when block-level and inline-level boxes are mixed,
    /// each run of inline-level ones goes in an anonymous block, and runs of nothing but
    /// collapsible white space are dropped.
    fn wrap_inline_runs(&mut self, children: Vec<BoxId>, parent: &Arc<ComputedValues>) -> Vec<BoxId> {
        // Keep static positions between runs without splitting the line.
        if children.iter().any(|c| !self.boxes[c.index()].block_level)
            && !children.iter().any(|c| {
                let b = &self.boxes[c.index()];
                b.block_level && !b.style.position.is_absolute()
            })
        {
            for child in &children {
                self.boxes[child.index()].block_level = false;
            }
            return children;
        }
        let has_float_sibling = children.iter().any(|c| self.boxes[c.index()].is_float());
        let mut wrappers = [None, None];
        let mut out = Vec::new();
        let mut run: Vec<BoxId> = Vec::new();
        for child in children {
            let b = &self.boxes[child.index()];
            if b.block_level && (run.is_empty() || !b.style.position.is_absolute()) {
                self.flush_run(&mut run, parent, &mut out, has_float_sibling, &mut wrappers);
                out.push(child);
            } else {
                self.boxes[child.index()].block_level = false;
                run.push(child);
            }
        }
        self.flush_run(&mut run, parent, &mut out, has_float_sibling, &mut wrappers);
        out
    }

    fn flush_run(
        &mut self,
        run: &mut Vec<BoxId>,
        parent: &Arc<ComputedValues>,
        out: &mut Vec<BoxId>,
        has_float_sibling: bool,
        wrappers: &mut [Option<Arc<ComputedValues>>; 2],
    ) {
        if run.is_empty() {
            return;
        }
        let only_white_space = run.iter().all(|c| {
            let b = &self.boxes[c.index()];
            matches!(&b.kind, BoxKind::Text(t) if t.chars().all(|ch| ch == ' ') && collapses_spaces(b.style.white_space))
        });
        let children = std::mem::take(run);
        if only_white_space {
            return;
        }
        // The current block itself still needs its slot, too.
        if self.boxes.len() + self.depth >= MAX_FRAGMENTS {
            self.truncated = true;
            return;
        }
        // At most one copy of the parent's font list per wrapper style,
        // regardless of the number of alternating blocks and text runs.
        let finish = has_float_sibling
            || children
                .iter()
                .any(|c| matches!(self.boxes[c.index()].kind, BoxKind::InlinePart { .. }));
        let style = wrappers[usize::from(finish)]
            .get_or_insert_with(|| {
                let mut style = anonymous_style(parent);
                if finish {
                    style.finish();
                }
                Arc::new(style)
            })
            .clone();
        out.push(self.push(LayoutBox {
            kind: BoxKind::AnonymousBlock,
            node: None,
            style,
            block_level: true,
            children,
        }));
    }
}

/// CSS 2.2 §§8.3, 8.4, 10.3 and 10.6. Filter inapplicable values on
/// internal table boxes only. Keep the cascaded style for inheritance,
/// and leave blockified elements alone (§9.7).
fn table_box_style(mut style: Arc<ComputedValues>) -> Arc<ComputedValues> {
    use Display::{
        TableCell, TableColumn, TableColumnGroup, TableFooterGroup, TableHeaderGroup, TableRow, TableRowGroup,
    };
    use LonghandId as L;
    if style.float != Float::None || style.position.is_absolute() {
        return style;
    }
    let dimensions: &[L] = match style.display {
        TableRow | TableRowGroup | TableHeaderGroup | TableFooterGroup => &[L::Width, L::MinWidth, L::MaxWidth],
        TableColumn | TableColumnGroup => &[L::Height, L::MinHeight, L::MaxHeight],
        TableCell => &[],
        _ => return style,
    };
    let s = Arc::make_mut(&mut style);
    for id in [L::MarginTop, L::MarginRight, L::MarginBottom, L::MarginLeft] {
        s.reset_property(id);
    }
    if s.display != TableCell {
        for id in [L::PaddingTop, L::PaddingRight, L::PaddingBottom, L::PaddingLeft] {
            s.reset_property(id);
        }
    }
    for &id in dimensions {
        s.reset_property(id);
    }
    style
}

/// An anonymous box's style: the parent's inherited properties, the rest initial.
pub(crate) fn anonymous_style(parent: &ComputedValues) -> ComputedValues {
    let mut style = ComputedValues::initial();
    for &id in LonghandId::ALL {
        if id.inherited() {
            style.copy_property(parent, id);
        }
    }
    style.custom = parent.custom.clone();
    style.language = parent.language.clone();
    style.display = Display::Block;
    style
}

/// Whether `white-space` collapses spaces and tabs.
pub(crate) fn collapses_spaces(white_space: WhiteSpace) -> bool {
    matches!(
        white_space,
        WhiteSpace::Normal | WhiteSpace::Nowrap | WhiteSpace::PreLine
    )
}

/// Whether `white-space` lets lines wrap.
pub(crate) fn wraps(white_space: WhiteSpace) -> bool {
    !matches!(white_space, WhiteSpace::Nowrap | WhiteSpace::Pre)
}

enum Piece {
    Text(String),
    Break,
}

/// CSS Text 3's white space processing, phase I (4.1.1), for one text node: spaces and
/// tabs collapse (`normal`, `nowrap`, `pre-line`), segment breaks become spaces (`normal`,
/// `nowrap`) or forced breaks (the rest). `after_space` carries "the text so far ends in a
/// collapsible space" across text nodes in one inline formatting context.
fn process_white_space(
    text: &str,
    white_space: WhiteSpace,
    after_space: &mut bool,
    limit: usize,
    truncated: &mut bool,
) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    let collapse = collapses_spaces(white_space);
    let keep_breaks = !matches!(white_space, WhiteSpace::Normal | WhiteSpace::Nowrap);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if pieces.len() == limit {
            *truncated = true;
            break;
        }
        match c {
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' if keep_breaks => {
                if collapse {
                    // spaces before a preserved break are removed
                    while current.ends_with(' ') {
                        current.pop();
                    }
                }
                if !current.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut current)));
                    if pieces.len() == limit {
                        *truncated = true;
                        break;
                    }
                }
                pieces.push(Piece::Break);
                *after_space = true;
            }
            ' ' | '\t' | '\n' | '\r' | '\u{c}' if collapse => {
                if !*after_space {
                    current.push(' ');
                    *after_space = true;
                }
            }
            c => {
                current.push(c);
                *after_space = false;
            }
        }
    }
    if !current.is_empty() {
        pieces.push(Piece::Text(current));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collapse(text: &str, white_space: WhiteSpace) -> Vec<String> {
        let mut after = true;
        process_white_space(text, white_space, &mut after, usize::MAX, &mut false)
            .into_iter()
            .map(|p| match p {
                Piece::Text(t) => t,
                Piece::Break => "<br>".to_string(),
            })
            .collect()
    }

    #[test]
    fn anonymous_runs_share_inherited_font_lists_within_one_parent() {
        use lhtml_css::{MediaContext, Stylist};
        let html = b"<!doctype html><body style='font-family:A,B,C'>one<div></div>two";
        let doc = lhtml_parse::parse_document(html, "text/html", url::Url::parse("file:///t.html").unwrap());
        let styles = Stylist::new(MediaContext::screen(800., 600.)).style_document(&doc);
        let tree = build_box_tree(&doc, &styles, &NoImages);
        let [one, _, two] = tree.get(tree.body().unwrap()).children.as_slice() else {
            panic!("expected two anonymous runs");
        };
        assert!(Arc::ptr_eq(&tree.get(*one).style, &tree.get(*two).style));
    }

    #[test]
    fn floated_inlines_wrap_text_without_resetting_collapsed_space() {
        use lhtml_css::{MediaContext, Stylist};
        let html = b"<!doctype html><body>one <span style='float:left'>x<br>y</span> two\
                     <img style='float:right'><span style='float:left;position:absolute'></span>";
        let doc = lhtml_parse::parse_document(html, "text/html", url::Url::parse("file:///t.html").unwrap());
        let styles = Stylist::new(MediaContext::screen(800.0, 600.0)).style_document(&doc);
        let tree = build_box_tree(&doc, &styles, &NoImages);
        let [before, left, after, right, absolute] = tree.get(tree.body().unwrap()).children.as_slice() else {
            panic!("expected text runs separated by floats");
        };
        for id in [left, right] {
            let b = tree.get(*id);
            assert!(b.block_level && b.is_float());
            assert!(b.children.iter().all(|c| !tree.get(*c).is_float()));
        }
        assert!(!tree.get(*absolute).is_float());
        for (id, text) in [(before, "one "), (after, "two")] {
            let run = tree.get(*id);
            assert_eq!(run.kind, BoxKind::AnonymousBlock);
            assert_eq!(run.style.border_left_width, 0.0);
            assert_eq!(tree.get(run.children[0]).kind, BoxKind::Text(text.into()));
        }
    }

    #[test]
    fn white_space_collapses_as_css_text_says() {
        assert_eq!(collapse("  a \n\t b  ", WhiteSpace::Normal), vec!["a b "]);
        assert_eq!(collapse("a  \n  b", WhiteSpace::PreLine), vec!["a", "<br>", "b"]);
        assert_eq!(collapse(" a  b\nc", WhiteSpace::Pre), vec![" a  b", "<br>", "c"]);
        assert!(collapse(" \n ", WhiteSpace::Normal).is_empty());
    }

    #[test]
    fn box_budget_stops_at_a_utf8_boundary_and_reserves_ancestor_slots() {
        use lhtml_css::{MediaContext, Stylist};
        let build = |html: &str, text: &str| {
            let mut doc =
                lhtml_parse::parse_document(html.as_bytes(), "text/html", url::Url::parse("file:///t.html").unwrap());
            let spans: Vec<_> = doc
                .descendants(NodeId::DOCUMENT)
                .filter(|&n| doc.is_html_element(n, "span"))
                .collect();
            for span in spans {
                doc.append_text(span, text);
            }
            let styles = Stylist::new(MediaContext::screen(800., 600.)).style_document(&doc);
            build_box_tree(&doc, &styles, &NoImages)
        };
        let boxes = build("<span>x</span><span></span>", &"é".repeat(MAX_LAYOUT_TEXT_BYTES / 2));
        let retained: usize = boxes
            .boxes
            .iter()
            .filter_map(|b| match &b.kind {
                BoxKind::Text(s) => Some(s.len()),
                _ => None,
            })
            .sum();
        assert_eq!(retained, MAX_LAYOUT_TEXT_BYTES - 1);
        assert!(boxes.truncated);
        let html = "<pre><span></span></pre>".repeat(MAX_FRAGMENTS / MAX_FRAGMENTS_PER_NODE);
        let boxes = build(&html, &"\n".repeat(MAX_FRAGMENTS_PER_NODE));
        assert_eq!(boxes.len(), MAX_FRAGMENTS);
        assert!(boxes.body().is_some() && boxes.truncated);
    }
}
