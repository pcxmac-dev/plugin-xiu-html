//! Block layout: the normal flow of block-level boxes (CSS 2.1 9.4.1), their widths and
//! heights (10.3.3, 10.6.3, min and max sizes by 10.4 and 10.7, `box-sizing`), margin
//! collapsing (8.3.1), replaced elements' used sizes (10.3.2, 10.6.2), and the entry point.

use lhtml_dom::NodeId;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use lhtml_css::ComputedValues;
use lhtml_css::properties::{BoxSizing, Clear, Direction, Display, Overflow};
use lhtml_css::values::{ComputedLength, ComputedLengthOrAuto, ComputedLengthOrNone, IntrinsicWidth};
use lhtml_text::TextSystem;

use crate::box_tree::{BoxId, BoxKind, BoxTree, ImageInfo};
use crate::fragment::{BoxFragment, Fragment, FragmentKind, FragmentTree};
use crate::inline::{FontInfo, Segment};
use crate::{Edges, MAX_FRAGMENTS, MAX_FRAGMENTS_PER_NODE, MAX_LAYOUT_GLYPHS, Rect, Size};

mod table;

/// The viewport (the initial containing block), in CSS px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
}

/// Lays out a box tree in a viewport, measuring text with `text`.
pub fn layout(tree: &BoxTree, viewport: Viewport, text: &mut dyn TextSystem) -> FragmentTree {
    layout_changed(tree, viewport, text, &mut BlockMeasurements::default(), None)
}

#[derive(Clone, Debug, Default)]
pub struct BlockMeasurements {
    // Even after the last float disappears, the previous sibling lines
    // may still reflect it. Only reuse between two normal-flow layouts.
    independent: bool,
    measured: HashMap<NodeId, Measurement>,
    /// Number of maximal unaffected blocks reused on the last update.
    pub reused: usize,
}

#[derive(Clone, Copy, Debug)]
struct Measurement {
    cb: ContainingBlock,
    direction: Direction,
    root: bool,
    margins: CollapsedBlockMargins,
    y: f32,
    child_fragments: usize,
    glyphs: usize,
}

/// One allowance for the entire layout, including atomic inlines, floats,
/// positioned descendants and fragments brought forward from a prior layout.
pub(crate) struct Budget {
    fragments: usize,
    glyphs: usize,
    cached_glyphs: usize,
    per_node: usize,
    counts: HashMap<NodeId, usize>,
    truncated: bool,
}

impl Budget {
    pub(crate) fn new(per_node: usize, fragments: usize, glyphs: usize) -> Self {
        Self {
            fragments,
            per_node,
            glyphs,
            cached_glyphs: 2 * glyphs,
            counts: HashMap::new(),
            truncated: false,
        }
    }

    pub(crate) fn take(&mut self, fragments: usize, glyphs: usize) -> bool {
        if fragments > self.fragments || glyphs > self.glyphs {
            self.truncated = true;
            return false;
        }
        self.fragments -= fragments;
        self.glyphs -= glyphs;
        true
    }

    pub(crate) fn take_node(&mut self, node: Option<NodeId>, count: usize) -> bool {
        let Some(node) = node else { return true };
        let used = self.counts.entry(node).or_default();
        if count > self.per_node - *used {
            self.truncated = true;
            return false;
        }
        *used += count;
        true
    }

    pub(crate) fn cache(&mut self, glyphs: usize) -> bool {
        if glyphs > self.cached_glyphs {
            self.truncated = true;
            return false;
        }
        self.cached_glyphs -= glyphs;
        true
    }
}

/// Reflow a changed branch. Unchanged block fragments are moved intact, then placed
/// using their saved collapsed margins. Ancestors still resolve heights and sibling positions.
/// The dirty set includes the changed nodes, their descendants and their ancestors.
pub fn layout_changed(
    tree: &BoxTree,
    viewport: Viewport,
    text: &mut dyn TextSystem,
    measurements: &mut BlockMeasurements,
    previous: Option<(&mut FragmentTree, &HashSet<NodeId>)>,
) -> FragmentTree {
    layout_with_budget(
        tree,
        viewport,
        text,
        measurements,
        previous,
        Budget::new(MAX_FRAGMENTS_PER_NODE, MAX_FRAGMENTS, MAX_LAYOUT_GLYPHS),
    )
}

pub(crate) fn layout_with_budget(
    tree: &BoxTree,
    viewport: Viewport,
    text: &mut dyn TextSystem,
    measurements: &mut BlockMeasurements,
    previous: Option<(&mut FragmentTree, &HashSet<NodeId>)>,
    budget: Budget,
) -> FragmentTree {
    let mut reusable = HashMap::new();
    measurements.reused = 0;
    // Reusable fragments already include their final offsets. Replaying the
    // positioning pass on them would translate unchanged descendants twice.
    let positioned = tree.has_positioned_boxes();
    let floating = tree.has_floats();
    let independent = !positioned && !floating;
    let was_independent = std::mem::replace(&mut measurements.independent, independent);
    if let Some((old, dirty)) =
        previous.filter(|(old, _)| independent && was_independent && !old.truncated && !tree.truncated)
    {
        let mut stack: Vec<_> = old.root.take().into_iter().collect();
        while let Some(fragment) = stack.pop() {
            if let Some(node) = fragment.node
                && !dirty.contains(&node)
                && measurements.measured.contains_key(&node)
            {
                reusable.insert(node, fragment);
            } else {
                stack.extend(fragment.children.into_iter().filter_map(|child| match child {
                    Fragment::Box(child) => Some(child),
                    _ => None,
                }));
            }
        }
    } else {
        measurements.measured.clear();
    }
    // a viewport is a length like any other: finite, from 0 to lhtml_css::MAX_LENGTH
    let size = Size {
        width: lhtml_css::clamp_length(viewport.width).max(0.0),
        height: lhtml_css::clamp_length(viewport.height).max(0.0),
    };
    let mut result = FragmentTree {
        truncated: tree.truncated,
        root: None,
        viewport: size,
        scrollable: size,
        canvas_background: lhtml_css::Rgba::TRANSPARENT,
        canvas_background_node: None,
    };
    let Some(root) = tree.root() else {
        return result;
    };
    let mut cx = Layout {
        budget,
        measurements,
        reusable,
        tree,
        text,
        segments: HashMap::new(),
        fonts: HashMap::new(),
        pending: HashMap::new(),
        floats: crate::float::Floats::default(),
        floating,
    };
    let icb = ContainingBlock {
        width: size.width,
        height: Some(size.height),
    };
    if !cx.budget.take(1, 0) {
        result.truncated = true;
        return result;
    }
    let (mut fragment, margins) = if tree.get(root).style.position.is_absolute() {
        (cx.placeholder(root, 0., 0.), CollapsedBlockMargins::default())
    } else {
        cx.block_level(root, icb, true, icb.width, tree.get(root).style.direction)
    };
    // the root's margins collapse with nothing: its border box sits below its top margin
    fragment.content.y += margins.start.solve();
    if positioned {
        cx.position_root(&mut fragment, size);
    }
    let mut extent = fragment.margin_box();
    overflow(&fragment.children, fragment.content.x, fragment.content.y, &mut extent);
    // positions are sums of clamped lengths: finite, though they may pass MAX_LENGTH
    result.scrollable = Size {
        width: lhtml_css::clamp_length(size.width.max(extent.right())),
        height: lhtml_css::clamp_length(size.height.max(extent.bottom())),
    };
    // the canvas takes the root's background, or the body's when the root's is transparent
    let root_box = tree.get(root);
    let root_background = root_box.style.resolve_color(root_box.style.background_color);
    if root_background.a > 0 || root_box.style.background_image.is_some() {
        result.canvas_background = root_background;
        result.canvas_background_node = root_box.node;
    } else if let Some(body) = tree.body() {
        let body = tree.get(body);
        result.canvas_background = body.style.resolve_color(body.style.background_color);
        result.canvas_background_node = body.node;
    }
    result.root = Some(fragment);
    result.truncated |= cx.budget.truncated;
    result
}

/// The union of every fragment's border box (or line, or text), from an origin: walked with
/// a stack of its own rather than by recursion.
fn overflow(children: &[Fragment], x: f32, y: f32, extent: &mut Rect) {
    let mut stack: Vec<(&[Fragment], f32, f32)> = vec![(children, x, y)];
    while let Some((children, x, y)) = stack.pop() {
        for child in children {
            match child {
                Fragment::Box(b) => {
                    *extent = extent.union(&b.border_box().translate(x, y));
                    stack.push((&b.children, x + b.content.x, y + b.content.y));
                }
                Fragment::Line(line) => {
                    *extent = extent.union(&line.rect.translate(x, y));
                    stack.push((&line.children, x + line.rect.x, y + line.rect.y));
                }
                Fragment::Text(t) => *extent = extent.union(&t.rect.translate(x, y)),
            }
        }
    }
}

/// One layout run's state: the tree, the text system and what has been measured.
pub(crate) struct Layout<'a> {
    pub(crate) budget: Budget,
    measurements: &'a mut BlockMeasurements,
    reusable: HashMap<NodeId, BoxFragment>,
    /// Out-of-flow elements awaiting the size of their positioned ancestor.
    pub(crate) pending: HashMap<NodeId, BoxId>,
    pub(crate) floats: crate::float::Floats,
    floating: bool,
    pub(crate) tree: &'a BoxTree,
    pub(crate) text: &'a mut dyn TextSystem,
    /// Each text box's shaped segments (they do not depend on the available width).
    pub(crate) segments: HashMap<BoxId, Rc<Vec<Segment>>>,
    /// Font metrics by style (the tree keeps every style alive while it runs).
    pub(crate) fonts: HashMap<usize, FontInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ContainingBlock {
    pub(crate) width: f32,
    /// `None` when it depends on the content (percentage heights inside are `auto`).
    pub(crate) height: Option<f32>,
}

/// Margins that collapse together: the largest positive one plus the most negative one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CollapsedMargin {
    max_positive: f32,
    min_negative: f32,
}

impl CollapsedMargin {
    pub(crate) fn new(margin: f32) -> CollapsedMargin {
        CollapsedMargin {
            max_positive: margin.max(0.0),
            min_negative: margin.min(0.0),
        }
    }

    pub(crate) fn adjoin(&mut self, other: CollapsedMargin) {
        self.max_positive = self.max_positive.max(other.max_positive);
        self.min_negative = self.min_negative.min(other.min_negative);
    }

    pub(crate) fn solve(&self) -> f32 {
        self.max_positive + self.min_negative
    }
}

/// A block-level box's margins after collapsing with its children's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CollapsedBlockMargins {
    /// Its top and bottom margins adjoin (an empty box): they collapse through it.
    pub(crate) collapsed_through: bool,
    pub(crate) start: CollapsedMargin,
    pub(crate) end: CollapsedMargin,
}

/// What laying out a block container's contents gives.
struct Flow {
    children: Vec<Fragment>,
    content_height: f32,
    margins: CollapsedBlockMargins,
}

/// Placing block-level children and lines one after another, collapsing margins.
struct Placement {
    /// Nothing in flow yet separates the next child's top margin from the parent's.
    collapses_with_parent_start: bool,
    start: CollapsedMargin,
    current: CollapsedMargin,
    position: f32,
}

impl Placement {
    fn place_block(&mut self, fragment: &mut BoxFragment, margins: CollapsedBlockMargins) {
        let height = fragment.border_box().height;
        if self.collapses_with_parent_start {
            self.start.adjoin(margins.start);
            if margins.collapsed_through {
                self.start.adjoin(margins.end);
                fragment.content.y += self.position;
                return;
            }
            self.collapses_with_parent_start = false;
        } else {
            self.current.adjoin(margins.start);
        }
        let top = self.position + self.current.solve();
        fragment.content.y += top;
        if margins.collapsed_through {
            self.position += height;
            self.current.adjoin(margins.end);
            return;
        }
        self.position = top + height;
        self.current = margins.end;
    }

    fn next_top(&self, margin: f32) -> f32 {
        let mut current = self.current;
        if !self.collapses_with_parent_start {
            current.adjoin(CollapsedMargin::new(margin));
        }
        self.position + current.solve()
    }

    // CSS 2.2 §9.5.2. Use the hypothetical top after adjoining margins.
    // Clearance separates the box from previous margins and the parent's start.
    fn clear_to(&mut self, floor: f32, margin: f32) {
        if self.next_top(margin) < floor {
            self.collapses_with_parent_start = false;
            self.current = CollapsedMargin::default();
            self.position = floor - margin;
        }
    }

    fn finish(self, children: Vec<Fragment>) -> Flow {
        Flow {
            children,
            content_height: self.position,
            margins: CollapsedBlockMargins {
                collapsed_through: self.collapses_with_parent_start,
                start: self.start,
                end: self.current,
            },
        }
    }
}

/// A size property's used value: `None` for `auto`, or a percentage of an unknown basis.
pub(crate) fn resolve_size(value: ComputedLengthOrAuto, basis: Option<f32>) -> Option<f32> {
    match value {
        ComputedLengthOrAuto::Auto | ComputedLengthOrAuto::Intrinsic(_) => None,
        ComputedLengthOrAuto::Length(ComputedLength::Px(px)) => Some(px),
        // Percentages, including those in calc(), require a definite basis.
        ComputedLengthOrAuto::Length(length) => basis.map(|b| length.resolve(Some(b))),
    }
}

pub(crate) fn resolve_max(value: ComputedLengthOrNone, basis: Option<f32>) -> f32 {
    match value {
        ComputedLengthOrNone::None => f32::INFINITY,
        ComputedLengthOrNone::Length(ComputedLength::Px(px)) => px,
        ComputedLengthOrNone::Length(length) => basis.map_or(f32::INFINITY, |b| length.resolve(Some(b))),
    }
}

/// The content-box size a `width` or `height` value means under `box-sizing`.
pub(crate) fn content_size(value: f32, style: &ComputedValues, padding_border: f32) -> f32 {
    match style.box_sizing {
        BoxSizing::ContentBox => value,
        BoxSizing::BorderBox => (value - padding_border).max(0.0),
    }
}

/// `min` wins over `max` (CSS 2.1 10.4).
fn clamp(value: f32, min: f32, max: f32) -> f32 {
    value.min(max).max(min)
}

pub(crate) fn padding(style: &ComputedValues, cb_width: f32) -> Edges {
    let basis = Some(cb_width);
    Edges {
        top: style.padding_top.resolve(basis).max(0.0),
        right: style.padding_right.resolve(basis).max(0.0),
        bottom: style.padding_bottom.resolve(basis).max(0.0),
        left: style.padding_left.resolve(basis).max(0.0),
    }
}

pub(crate) fn border(style: &ComputedValues) -> Edges {
    Edges {
        top: style.border_top_width,
        right: style.border_right_width,
        bottom: style.border_bottom_width,
        left: style.border_left_width,
    }
}

/// Margins with `auto` as zero (vertical margins, and inline-level boxes' horizontal ones).
pub(crate) fn margins_auto_zero(style: &ComputedValues, cb_width: f32) -> Edges {
    let basis = Some(cb_width);
    Edges {
        top: style.margin_top.resolve(basis).unwrap_or(0.0),
        right: style.margin_right.resolve(basis).unwrap_or(0.0),
        bottom: style.margin_bottom.resolve(basis).unwrap_or(0.0),
        left: style.margin_left.resolve(basis).unwrap_or(0.0),
    }
}

/// The used width and horizontal margins of a block-level box in normal flow (CSS 2.1
/// 10.3.3, applied again for `max-width` and `min-width` by 10.4). `width` is the content
/// width asked for (`None` for `auto`).
fn block_width(
    style: &ComputedValues,
    cb_width: f32,
    available: f32,
    padding_border: f32,
    width: Option<f32>,
    direction: Direction,
) -> (f32, f32, f32) {
    let basis = Some(cb_width);
    // The containing block's direction chooses the edge that gives way,
    // even when the child establishes the opposite inline direction.
    let (start, end) = match direction {
        Direction::Ltr => (style.margin_left, style.margin_right),
        Direction::Rtl => (style.margin_right, style.margin_left),
    };
    let (start, end) = (start.resolve(basis), end.resolve(basis));
    let solve = |width: Option<f32>| -> (f32, f32, f32) {
        match width {
            None => {
                let (a, b) = (start.unwrap_or(0.0), end.unwrap_or(0.0));
                let room = available - a - b - padding_border;
                (room.max(0.0), a, b + room.min(0.0))
            }
            Some(w) => {
                let rest = available - w - padding_border;
                match (start, end) {
                    (None, None) if rest >= 0.0 => (w, rest / 2.0, rest / 2.0),
                    (None, Some(b)) if rest >= b => (w, rest - b, b),
                    // With negative free space, automatic margins first
                    // become zero and the inline-end margin absorbs the rest.
                    (None, _) => (w, 0.0, rest),
                    (Some(a), _) => (w, a, rest - a),
                }
            }
        }
    };
    let min = resolve_size(style.min_width, basis).map_or(0.0, |m| content_size(m, style, padding_border));
    let max = resolve_max(style.max_width, basis);
    let max = if max.is_finite() {
        content_size(max, style, padding_border)
    } else {
        max
    };
    let mut used = solve(width);
    if used.0 > max {
        used = solve(Some(max));
    }
    if used.0 < min {
        used = solve(Some(min));
    }
    match direction {
        Direction::Ltr => used,
        Direction::Rtl => (used.0, used.2, used.1),
    }
}

fn independent(style: &ComputedValues) -> bool {
    !matches!(style.overflow, Overflow::Visible | Overflow::Clip)
        || matches!(
            style.display,
            Display::FlowRoot
                | Display::Table
                | Display::TableCell
                | Display::TableCaption
                | Display::Flex
                | Display::Grid
        )
}

impl Layout<'_> {
    /// Lays out a block-level box in its containing block. The fragment's border box top is
    /// at y = 0 (the caller places it); its x is final.
    pub(crate) fn block_level(
        &mut self,
        id: BoxId,
        cb: ContainingBlock,
        bfc_root: bool,
        available: f32,
        direction: Direction,
    ) -> (BoxFragment, CollapsedBlockMargins) {
        let node = self.tree.get(id).node;
        if let Some(node) = node
            && let Some(mut fragment) = self.reusable.remove(&node)
            && let Some(old) = self.measurements.measured.get(&node)
            && old.cb == cb
            && old.direction == direction
            && old.root == bfc_root
            // A reused subtree owns disjoint nodes. Its node counts still
            // fit, but earlier siblings may have spent its document budget.
            && old.child_fragments <= self.budget.fragments
            && old.glyphs <= self.budget.glyphs
        {
            self.budget.take(old.child_fragments, old.glyphs);
            fragment.content.y = old.y;
            self.measurements.reused += 1;
            return (fragment, old.margins);
        }
        let (fragments, glyphs) = (self.budget.fragments, self.budget.glyphs);
        let (fragment, margins) = self.measure_block(id, cb, bfc_root, available, direction);
        if let Some(node) = node {
            self.measurements.measured.insert(
                node,
                Measurement {
                    cb,
                    direction,
                    root: bfc_root,
                    margins,
                    y: fragment.content.y,
                    child_fragments: fragments - self.budget.fragments,
                    glyphs: glyphs - self.budget.glyphs,
                },
            );
        }
        (fragment, margins)
    }

    fn measure_block(
        &mut self,
        id: BoxId,
        cb: ContainingBlock,
        bfc_root: bool,
        available: f32,
        direction: Direction,
    ) -> (BoxFragment, CollapsedBlockMargins) {
        let b = self.tree.get(id);
        let style = b.style.clone();
        if let BoxKind::Replaced(image) = &b.kind {
            return self.block_level_replaced(id, &style, image.as_ref(), cb, available, direction);
        }
        let (padding, border) = self.table_edges(id, cb.width);
        let horizontal = padding.horizontal() + border.horizontal();
        let specified = self
            .table_width(id, resolve_size(style.width, Some(cb.width)))
            .map(|w| content_size(w, &style, horizontal))
            .or_else(|| {
                // Shared intrinsic width for floats (§10.3.5) and the outer
                // auto table wrapper (§17.5.2.2).
                (style.display == Display::Table || matches!(style.width, ComputedLengthOrAuto::Intrinsic(_))).then(
                    || {
                        let margin = margins_auto_zero(&style, cb.width);
                        self.shrink_to_fit(id, available - margin.horizontal() - horizontal)
                    },
                )
            });
        let (width, margin_left, margin_right) =
            block_width(&style, cb.width, available, horizontal, specified, direction);
        let margin_top = style.margin_top.resolve(Some(cb.width)).unwrap_or(0.0);
        let margin_bottom = style.margin_bottom.resolve(Some(cb.width)).unwrap_or(0.0);
        // flow-root, and the containers whose own layouts are still to come, start a new
        // block formatting context
        let establishes_bfc = bfc_root || independent(&style);
        let (content_height, children, margins) = self.block_container(
            id,
            &style,
            width,
            cb.height,
            padding,
            border,
            margin_top,
            margin_bottom,
            establishes_bfc,
        );
        let fragment = BoxFragment {
            kind: if b.node.is_none() {
                FragmentKind::AnonymousBlock
            } else {
                FragmentKind::Block
            },
            node: b.node,
            style,
            content: Rect::new(
                margin_left + border.left + padding.left,
                border.top + padding.top,
                width,
                content_height,
            ),
            padding,
            border,
            margin: Edges {
                top: margin_top,
                right: margin_right,
                bottom: margin_bottom,
                left: margin_left,
            },
            children,
            image: None,
        };
        (fragment, margins)
    }

    /// A block container's height and contents, and its margins after collapsing (CSS 2.1
    /// 8.3.1 and 10.6.3).
    #[allow(clippy::too_many_arguments)]
    fn block_container(
        &mut self,
        id: BoxId,
        style: &Arc<ComputedValues>,
        width: f32,
        cb_height: Option<f32>,
        padding: Edges,
        border: Edges,
        margin_top: f32,
        margin_bottom: f32,
        establishes_bfc: bool,
    ) -> (f32, Vec<Fragment>, CollapsedBlockMargins) {
        let vertical = padding.vertical() + border.vertical();
        let height = resolve_size(style.height, cb_height).map(|h| content_size(h, style, vertical));
        let min_height = resolve_size(style.min_height, cb_height).map_or(0.0, |h| content_size(h, style, vertical));
        let max_height = resolve_max(style.max_height, cb_height);
        let max_height = if max_height.is_finite() {
            content_size(max_height, style, vertical)
        } else {
            max_height
        };
        if let Some((used, children)) = self.table_contents(id, width, height, min_height, max_height) {
            let margins = CollapsedBlockMargins {
                start: CollapsedMargin::new(margin_top),
                end: CollapsedMargin::new(margin_bottom),
                collapsed_through: false,
            };
            return (used, children, margins);
        }
        let start_collapses = !establishes_bfc && padding.top == 0.0 && border.top == 0.0;
        // CSS 2.2 §10.7. Descendant percentages see the final definite
        // content height. A minimum alone does not make auto definite.
        let children_cb = ContainingBlock {
            width,
            height: height.map(|h| clamp(h, min_height, max_height)),
        };
        let (flow, float_bottom) = self.flow_in_context(id, children_cb, establishes_bfc, start_collapses);
        let mut margins = CollapsedBlockMargins {
            collapsed_through: false,
            start: CollapsedMargin::new(margin_top),
            end: CollapsedMargin::new(margin_bottom),
        };
        let mut content_height = flow.content_height;
        let mut flow_end = flow.margins.end;
        if start_collapses {
            margins.start.adjoin(flow.margins.start);
            if flow.margins.collapsed_through {
                margins.start.adjoin(flow_end);
                flow_end = CollapsedMargin::default();
            }
        }
        // CSS 2.2 §§8.3.1 and 10.7. Determine the tentative auto height
        // without an adjoining child margin. A binding minimum separates
        // the edges, but that margin cannot then enlarge the minimum.
        let adjoining = !establishes_bfc && padding.bottom == 0.0 && border.bottom == 0.0 && height.is_none();
        if adjoining {
            if min_height <= 0. || content_height.min(max_height) >= min_height {
                margins.end.adjoin(flow_end);
            }
        } else {
            content_height += flow_end.solve();
        }
        let used_height = clamp(
            height.unwrap_or(content_height.max(float_bottom)),
            min_height,
            max_height,
        );
        margins.collapsed_through = !establishes_bfc
            && flow.margins.collapsed_through
            && vertical == 0.0
            // A cap of zero cannot turn a positive computed height
            // into an adjoining pair of margins (§8.3.1).
            && height.is_none_or(|h| h == 0.)
            && used_height == 0.0
            && min_height <= 0.0;
        (used_height, flow.children, margins)
    }

    /// CSS 2.2 §10.6.7. Only a BFC root encloses the floats in its
    /// context, including floats inside ordinary block descendants.
    fn flow_in_context(&mut self, id: BoxId, cb: ContainingBlock, independent: bool, collapse: bool) -> (Flow, f32) {
        if !independent {
            return (self.contents(id, cb, collapse), 0.);
        }
        let outer = std::mem::take(&mut self.floats);
        let flow = self.contents(id, cb, false);
        let bottom = self.floats.clear(Clear::Both).max(0.);
        self.floats = outer;
        (flow, bottom)
    }

    /// Lays out a block container's children: block-level boxes one under another, or its
    /// inline content in lines.
    fn contents(&mut self, id: BoxId, cb: ContainingBlock, start_collapses: bool) -> Flow {
        let mut placement = Placement {
            collapses_with_parent_start: start_collapses,
            start: CollapsedMargin::default(),
            current: CollapsedMargin::default(),
            position: 0.0,
        };
        let tree = self.tree;
        let b = tree.get(id);
        let mut children = Vec::new();
        if b.children.iter().all(|&c| tree.get(c).block_level) {
            for &child in &b.children {
                // A placeholder is replaced in place by the positioning pass.
                if !self.budget.take(1, 0) {
                    break;
                }
                if tree.get(child).style.position.is_absolute() {
                    let y = placement.position + placement.current.solve();
                    children.push(Fragment::Box(self.placeholder(child, 0., y)));
                    continue;
                }
                if tree.get(child).is_float() {
                    // Like an inline-block, a float has auto margins of zero,
                    // shrink-to-fit width and an independent formatting context.
                    let mut fragment = self.atomic(child, cb);
                    if fragment.kind == FragmentKind::InlineBlock {
                        fragment.kind = FragmentKind::Block;
                    }
                    self.floats
                        .place(&mut fragment, cb.width, placement.next_top(0.), &mut children);
                    children.push(Fragment::Box(fragment));
                    continue;
                }
                let fragment = if self.floating {
                    self.flow_child(child, cb, &mut placement, b.style.direction)
                } else {
                    let (mut fragment, margins) = self.block_level(child, cb, false, cb.width, b.style.direction);
                    placement.place_block(&mut fragment, margins);
                    fragment
                };
                children.push(Fragment::Box(fragment));
            }
        } else {
            for line in self.inline_content(id, cb) {
                if !crate::inline::is_placeholder_line(&line) {
                    placement.collapses_with_parent_start = false;
                    placement.position = line.rect.bottom();
                }
                children.push(Fragment::Line(line));
            }
        }
        placement.finish(children)
    }

    fn flow_child(
        &mut self,
        id: BoxId,
        cb: ContainingBlock,
        placement: &mut Placement,
        direction: Direction,
    ) -> BoxFragment {
        let b = self.tree.get(id);
        let s = &b.style;
        let margin = margins_auto_zero(s, cb.width);
        let floor = self.floats.clear(s.clear);
        let mut top = placement.next_top(margin.top).max(floor);
        let mut dx = 0.;
        let mut available = cb.width;
        let pad = padding(s, cb.width);
        let edge = border(s);
        // A BFC root must not overlap another float's margin box. Preserve
        // definite widths, and fit auto widths in the remaining interval.
        let avoids = independent(s) || matches!(b.kind, BoxKind::Replaced(_));
        if !self.floats.is_empty() && avoids {
            let edges = pad.horizontal() + edge.horizontal();
            let (required, height) = if let BoxKind::Replaced(image) = &b.kind {
                replaced_size(s, image.as_ref(), cb, pad, edge)
            } else {
                let basis = Some(cb.width);
                let limit = |v| content_size(v, s, edges);
                let width = resolve_size(s.width, basis).map_or(0., limit);
                let min = resolve_size(s.min_width, basis).map_or(0., limit);
                let max = limit(resolve_max(s.max_width, basis));
                (clamp(width, min, max), resolve_size(s.height, cb.height).unwrap_or(0.))
            };
            let height = height + pad.vertical() + edge.vertical();
            let (left, y, width) = self
                .floats
                .band(top, height, cb.width, required + edges + margin.horizontal());
            dx = left;
            top = y;
            // Percentage bases remain the containing block. Only the room
            // for automatic widths and margins changes alongside a float.
            available = width;
        }
        let origin = self.floats.origin;
        let index = self.floats.len();
        let x = dx + margin.left + pad.left + edge.left;
        let y = top + pad.top + edge.top;
        self.floats.origin.x += x;
        self.floats.origin.y += y;
        let (mut fragment, margins) = self.block_level(id, cb, false, available, direction);
        self.floats.origin = origin;
        // Descendant margins can change the final origin. Carry their
        // floats with them for following siblings in this same context.
        fragment.content.x += dx;
        placement.clear_to(if avoids { top } else { floor }, margins.start.solve());
        placement.place_block(&mut fragment, margins);
        self.floats
            .translate_from(index, fragment.content.x - x, fragment.content.y - y);
        fragment
    }

    /// A block-level replaced element: its used size, centred by `auto` margins.
    fn block_level_replaced(
        &mut self,
        id: BoxId,
        style: &Arc<ComputedValues>,
        image: Option<&ImageInfo>,
        cb: ContainingBlock,
        available: f32,
        direction: Direction,
    ) -> (BoxFragment, CollapsedBlockMargins) {
        let padding = padding(style, cb.width);
        let border = border(style);
        let (width, height) = replaced_size(style, image, cb, padding, border);
        let (_, margin_left, margin_right) = block_width(
            style,
            cb.width,
            available,
            padding.horizontal() + border.horizontal(),
            Some(width),
            direction,
        );
        let margin_top = style.margin_top.resolve(Some(cb.width)).unwrap_or(0.0);
        let margin_bottom = style.margin_bottom.resolve(Some(cb.width)).unwrap_or(0.0);
        let fragment = BoxFragment {
            kind: FragmentKind::Replaced,
            node: self.tree.get(id).node,
            style: style.clone(),
            content: Rect::new(
                margin_left + border.left + padding.left,
                border.top + padding.top,
                width,
                height,
            ),
            padding,
            border,
            margin: Edges {
                top: margin_top,
                right: margin_right,
                bottom: margin_bottom,
                left: margin_left,
            },
            children: Vec::new(),
            image: image.cloned(),
        };
        let margins = CollapsedBlockMargins {
            collapsed_through: false,
            start: CollapsedMargin::new(margin_top),
            end: CollapsedMargin::new(margin_bottom),
        };
        (fragment, margins)
    }

    /// An atomic inline (`inline-block`, or an inline-level replaced element) laid out on
    /// its own, its margin box's top left at the origin.
    pub(crate) fn atomic(&mut self, id: BoxId, cb: ContainingBlock) -> BoxFragment {
        let b = self.tree.get(id);
        let style = b.style.clone();
        let (padding, border) = self.table_edges(id, cb.width);
        let margin = margins_auto_zero(&style, cb.width);
        if let BoxKind::Replaced(image) = &b.kind {
            let (width, height) = replaced_size(&style, image.as_ref(), cb, padding, border);
            return BoxFragment {
                kind: FragmentKind::Replaced,
                node: b.node,
                style: style.clone(),
                content: Rect::new(
                    margin.left + border.left + padding.left,
                    margin.top + border.top + padding.top,
                    width,
                    height,
                ),
                padding,
                border,
                margin,
                children: Vec::new(),
                image: image.clone(),
            };
        }
        let horizontal = padding.horizontal() + border.horizontal();
        let width = match self.table_width(id, resolve_size(style.width, Some(cb.width))) {
            Some(w) => content_size(w, &style, horizontal),
            None => {
                // shrink-to-fit (CSS 2.1 10.3.9)
                self.shrink_to_fit(id, cb.width - margin.horizontal() - horizontal)
            }
        };
        let min = resolve_size(style.min_width, Some(cb.width)).map_or(0.0, |m| content_size(m, &style, horizontal));
        let max = resolve_max(style.max_width, Some(cb.width));
        let max = if max.is_finite() {
            content_size(max, &style, horizontal)
        } else {
            max
        };
        let width = clamp(width, min, max);
        let (height, children, _) = self.block_container(
            id,
            &style,
            width,
            cb.height,
            padding,
            border,
            margin.top,
            margin.bottom,
            true,
        );
        BoxFragment {
            kind: FragmentKind::InlineBlock,
            node: b.node,
            style,
            content: Rect::new(
                margin.left + border.left + padding.left,
                margin.top + border.top + padding.top,
                width,
                height,
            ),
            padding,
            border,
            margin,
            children,
            image: None,
        }
    }

    /// CSS 2.2 §§10.3.5, 10.3.7 and 10.3.9.
    pub(crate) fn shrink_to_fit(&mut self, id: BoxId, available: f32) -> f32 {
        let (min, max) = self.intrinsic_widths(id);
        match self.tree.get(id).style.width {
            ComputedLengthOrAuto::Intrinsic(IntrinsicWidth::MinContent) => min,
            ComputedLengthOrAuto::Intrinsic(IntrinsicWidth::MaxContent) => max,
            _ => min.max(available.max(0.)).min(max),
        }
    }

    pub(crate) fn independent_contents(&mut self, id: BoxId, cb: ContainingBlock) -> (Vec<Fragment>, f32) {
        let (flow, bottom) = self.flow_in_context(id, cb, true, false);
        (
            flow.children,
            (flow.content_height + flow.margins.end.solve()).max(bottom),
        )
    }

    /// A block container's min-content and max-content widths (its content box's), for
    /// shrink-to-fit.
    pub(crate) fn intrinsic_widths(&mut self, id: BoxId) -> (f32, f32) {
        if let Some(widths) = self.table_intrinsic_widths(id) {
            return widths;
        }
        let tree = self.tree;
        let b = tree.get(id);
        if !b.children.iter().all(|&c| tree.get(c).block_level) {
            return self.inline_intrinsic_widths(id);
        }
        let mut widths = (0.0f32, 0.0f32);
        let mut floats = 0.;
        for &child in &b.children {
            if tree.get(child).style.position.is_absolute() {
                continue;
            }
            let (min, max) = self.outer_intrinsic_widths(child);
            if tree.get(child).is_float() {
                if tree.get(child).style.clear != Clear::None {
                    floats = 0.;
                }
                floats += max;
            } else {
                floats = 0.;
            }
            widths = (widths.0.max(min), widths.1.max(max).max(floats));
        }
        widths
    }

    /// A box's intrinsic widths with its own padding, borders and margins (percentages and
    /// `auto` as zero).
    pub(crate) fn outer_intrinsic_widths(&mut self, id: BoxId) -> (f32, f32) {
        let b = self.tree.get(id);
        let style = b.style.clone();
        let (padding, border) = self.table_edges(id, 0.);
        let margin = margins_auto_zero(&style, 0.0);
        let horizontal = padding.horizontal() + border.horizontal();
        let outer = horizontal + margin.horizontal();
        if let BoxKind::Replaced(image) = &b.kind {
            // A definite height or a height limit can also set an image's
            // width. Percentages have no basis in this intrinsic pass.
            let (width, _) = replaced_dimensions(&style, image.as_ref(), None, None, padding, border);
            return (width + outer, width + outer);
        }
        let (min, max) = match self.table_width(id, resolve_size(style.width, None)) {
            Some(w) => {
                let w = content_size(w, &style, horizontal);
                (w, w)
            }
            None => {
                let (min, max) = self.intrinsic_widths(id);
                match style.width {
                    ComputedLengthOrAuto::Intrinsic(IntrinsicWidth::MinContent) => (min, min),
                    ComputedLengthOrAuto::Intrinsic(IntrinsicWidth::MaxContent) => (max, max),
                    _ => (min, max),
                }
            }
        };
        // An intrinsic contribution includes definite child constraints.
        // Percentages still have no basis during this pass.
        let lower = resolve_size(style.min_width, None).map_or(0., |w| content_size(w, &style, horizontal));
        let upper = content_size(resolve_max(style.max_width, None), &style, horizontal);
        (clamp(min, lower, upper) + outer, clamp(max, lower, upper) + outer)
    }
}

/// A replaced element's used content size (CSS 2.2 §§10.3.2, 10.4 and 10.6.2).
pub(crate) fn replaced_size(
    style: &ComputedValues,
    image: Option<&ImageInfo>,
    cb: ContainingBlock,
    padding: Edges,
    border: Edges,
) -> (f32, f32) {
    replaced_dimensions(style, image, Some(cb.width), cb.height, padding, border)
}

fn replaced_dimensions(
    style: &ComputedValues,
    image: Option<&ImageInfo>,
    width_basis: Option<f32>,
    height_basis: Option<f32>,
    padding: Edges,
    border: Edges,
) -> (f32, f32) {
    // CSS Sizing 3 §3.3. Apply box-sizing to every definite constraint.
    // The image's intrinsic ratio relates the two content dimensions.
    let x = |v| content_size(v, style, padding.horizontal() + border.horizontal());
    let y = |v| content_size(v, style, padding.vertical() + border.vertical());
    let min_w = resolve_size(style.min_width, width_basis).map_or(0., x);
    let max_w = x(resolve_max(style.max_width, width_basis)).max(min_w);
    let min_h = resolve_size(style.min_height, height_basis).map_or(0., y);
    let max_h = y(resolve_max(style.max_height, height_basis)).max(min_h);
    let width = resolve_size(style.width, width_basis).map(|v| clamp(x(v), min_w, max_w));
    let height = resolve_size(style.height, height_basis).map(|v| clamp(y(v), min_h, max_h));
    let (w, h) = image.map_or((0., 0.), |i| (i.width, i.height));
    let (width, height) = match (width, height) {
        (Some(width), None) if w > 0. => (width, width * (h / w)),
        (None, Some(height)) if h > 0. => (height * (w / h), height),
        (None, None) if w > 0. && h > 0. => {
            // CSS 2.2 §10.4. Use a common scale where possible. When
            // one axis's minimum exceeds the scale allowed by the other's
            // maximum, the final clamp pins both to the opposing limits.
            let lower = (min_w / w).max(min_h / h);
            let upper = (max_w / w).min(max_h / h);
            let scale = clamp(1., lower, upper);
            (w * scale, h * scale)
        }
        _ => (width.unwrap_or(w), height.unwrap_or(h)),
    };
    (clamp(width, min_w, max_w), clamp(height, min_h, max_h))
}
