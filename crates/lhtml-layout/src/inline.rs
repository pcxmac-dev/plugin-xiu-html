//! Inline layout: a block container's inline content broken into line boxes (CSS 2.1 9.4.2
//! and 10.8) at UAX #14's opportunities, each line's height from the strut and the inline
//! boxes on it, aligned by `text-align`; and inline content's intrinsic widths.

use std::rc::Rc;
use std::sync::Arc;

use lhtml_css::ComputedValues;
use lhtml_css::properties::{ComputedLineHeight, TextAlign, WhiteSpace};
use lhtml_text::unicode::line_breaks;
use lhtml_text::{BreakOpportunity, Direction, ShapeRequest, ShapedGlyph};

use crate::box_tree::{BoxId, BoxKind, BoxTree, wraps};
use crate::flow::{ContainingBlock, Layout, border, margins_auto_zero, padding};
use crate::fragment::{BoxFragment, Fragment, FragmentKind, LineFragment, TextFragment};
use crate::{Rect, font_query};

/// Slack for rounding when deciding whether content fits.
const FIT_EPSILON: f32 = 1e-3;

/// A piece of a text box from one line breaking opportunity to the next, shaped.
#[derive(Clone, Debug)]
pub(crate) struct Segment {
    /// Byte offsets in the box's text.
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) width: f32,
    /// The advance of its trailing spaces when they hang at a line's end.
    pub(crate) trailing: f32,
    /// Their `x` from the segment's start, clusters from its start.
    pub(crate) glyphs: Vec<ShapedGlyph>,
}

/// An element's first available font's vertical metrics at its size, in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FontInfo {
    pub(crate) ascent: f32,
    pub(crate) descent: f32,
    pub(crate) line_gap: f32,
}

/// Inline content, flattened in tree order.
#[derive(Clone, Copy, Debug)]
enum Item {
    Start(BoxId),
    End(BoxId),
    Text(BoxId),
    Atomic(BoxId),
    Break,
}

#[derive(Clone, Copy, Debug)]
enum Piece {
    Start(BoxId),
    End(BoxId),
    Text {
        id: BoxId,
        segment: usize,
    },
    /// An index in the laid-out atomic inlines.
    Atomic(usize),
}

/// One line's pieces, before they are placed.
#[derive(Debug, Default)]
struct LineSpec {
    pieces: Vec<Piece>,
    /// The line's width without its hanging trailing spaces.
    width: f32,
    /// It ends at a forced break.
    forced: bool,
    /// It holds text or an atomic inline.
    has_content: bool,
}

fn collect(tree: &BoxTree, id: BoxId, out: &mut Vec<Item>) {
    for &child in &tree.get(id).children {
        match &tree.get(child).kind {
            BoxKind::Inline => {
                out.push(Item::Start(child));
                collect(tree, child, out);
                out.push(Item::End(child));
            }
            BoxKind::Text(_) => out.push(Item::Text(child)),
            BoxKind::LineBreak => out.push(Item::Break),
            BoxKind::InlineBlock | BoxKind::Replaced(_) => out.push(Item::Atomic(child)),
            // block-level boxes were wrapped apart from inline content when the tree was built
            BoxKind::Block | BoxKind::AnonymousBlock => {}
        }
    }
}

/// An inline box's start and end edges: margin, border and padding on each side.
fn inline_edges(style: &ComputedValues, cb_width: f32) -> (f32, f32) {
    let padding = padding(style, cb_width);
    let border = border(style);
    let margin = margins_auto_zero(style, cb_width);
    (
        margin.left + border.left + padding.left,
        margin.right + border.right + padding.right,
    )
}

fn text_of(tree: &BoxTree, id: BoxId) -> &str {
    match &tree.get(id).kind {
        BoxKind::Text(text) => text,
        _ => "",
    }
}

impl Layout<'_> {
    pub(crate) fn font_info(&mut self, style: &Arc<ComputedValues>) -> FontInfo {
        let key = Arc::as_ptr(style) as usize;
        if let Some(info) = self.fonts.get(&key) {
            return *info;
        }
        let size = style.font_size;
        let metrics = self
            .text
            .match_font(&font_query(style))
            .and_then(|font| self.text.metrics(font));
        let info = match metrics {
            Some(m) => FontInfo {
                ascent: m.ascent * size,
                descent: m.descent * size,
                line_gap: m.line_gap * size,
            },
            // no font at all: the fixed system's proportions
            None => FontInfo {
                ascent: 0.8 * size,
                descent: 0.2 * size,
                line_gap: 0.0,
            },
        };
        self.fonts.insert(key, info);
        info
    }

    /// An inline box's (or the strut's) extent above and below the baseline: its font's
    /// ascent and descent with half the leading on each side (CSS 2.1 10.8.1).
    fn line_parts(&mut self, style: &Arc<ComputedValues>) -> (f32, f32) {
        let font = self.font_info(style);
        let line_height = match style.line_height {
            ComputedLineHeight::Normal => font.ascent + font.descent + font.line_gap,
            ComputedLineHeight::Number(n) => lhtml_css::clamp_length(n * style.font_size),
            ComputedLineHeight::Px(px) => px,
        };
        let half_leading = (line_height - (font.ascent + font.descent)) / 2.0;
        (font.ascent + half_leading, font.descent + half_leading)
    }

    /// A text box's segments, shaped once per layout run.
    pub(crate) fn segments(&mut self, id: BoxId) -> Rc<Vec<Segment>> {
        if let Some(segments) = self.segments.get(&id) {
            return segments.clone();
        }
        let tree = self.tree;
        let text = text_of(tree, id);
        let style = tree.get(id).style.clone();
        let query = font_query(&style);
        // preserved spaces at a line's end hang except under break-spaces and pre
        let hangs = !matches!(style.white_space, WhiteSpace::BreakSpaces | WhiteSpace::Pre);
        let mut ends: Vec<usize> = line_breaks(text)
            .into_iter()
            .filter(|&(offset, opportunity)| {
                opportunity == BreakOpportunity::Allowed && offset > 0 && offset < text.len()
            })
            .map(|(offset, _)| offset)
            .collect();
        ends.push(text.len());
        let mut segments = Vec::with_capacity(ends.len());
        let mut start = 0;
        for end in ends {
            let slice = &text[start..end];
            let run = self.text.shape(&ShapeRequest {
                text: slice,
                font: &query,
                size: style.font_size,
                direction: Direction::Ltr,
                script: None,
                language: None,
                features: &[],
                letter_spacing: 0.0,
            });
            let kept = slice.trim_end_matches(' ').len();
            let trailing = if hangs {
                run.glyphs
                    .iter()
                    .filter(|g| g.cluster as usize >= kept)
                    .map(|g| g.advance)
                    .sum()
            } else {
                0.0
            };
            segments.push(Segment {
                start,
                end,
                width: run.width,
                trailing,
                glyphs: run.glyphs,
            });
            start = end;
        }
        let segments = Rc::new(segments);
        self.segments.insert(id, segments.clone());
        segments
    }

    /// A block container's inline content as line boxes, stacked from y = 0.
    pub(crate) fn inline_content(&mut self, id: BoxId, cb: ContainingBlock) -> Vec<LineFragment> {
        let tree = self.tree;
        let mut items = Vec::new();
        collect(tree, id, &mut items);
        let (specs, atomics) = self.break_lines(&items, cb);
        let mut atomics: Vec<Option<BoxFragment>> = atomics.into_iter().map(Some).collect();
        let block_style = tree.get(id).style.clone();
        let mut open: Vec<BoxId> = Vec::new();
        let mut lines = Vec::new();
        let mut y = 0.0;
        for spec in specs {
            // a line with nothing on it is not a line (CSS 2.1 9.4.2), unless a forced break
            // ends it
            if !spec.has_content && !spec.forced {
                open = carried_over(&open, &spec);
                continue;
            }
            let mut line = self.build_line(&block_style, &spec, &mut open, &mut atomics, cb.width);
            line.rect.y = y;
            y += line.rect.height;
            lines.push(line);
        }
        lines
    }

    /// Greedy line breaking: as much as fits on each line, breaking only where allowed.
    fn break_lines(&mut self, items: &[Item], cb: ContainingBlock) -> (Vec<LineSpec>, Vec<BoxFragment>) {
        let tree = self.tree;
        let available = cb.width;
        let mut lines = Vec::new();
        let mut atomics = Vec::new();
        let mut line = LineSpec::default();
        let mut x = 0.0;
        let mut hang = 0.0;
        // whether the line may break before the next text (after a space or an atomic)
        let mut break_after_previous = false;
        let finish = |line: &mut LineSpec, x: &mut f32, hang: &mut f32, lines: &mut Vec<LineSpec>| {
            line.width = *x - *hang;
            lines.push(std::mem::take(line));
            *x = 0.0;
            *hang = 0.0;
        };
        for &item in items {
            match item {
                Item::Start(b) => {
                    line.pieces.push(Piece::Start(b));
                    x += inline_edges(&tree.get(b).style, available).0;
                    hang = 0.0;
                }
                Item::End(b) => {
                    line.pieces.push(Piece::End(b));
                    x += inline_edges(&tree.get(b).style, available).1;
                    hang = 0.0;
                }
                Item::Break => {
                    line.forced = true;
                    finish(&mut line, &mut x, &mut hang, &mut lines);
                    break_after_previous = false;
                }
                Item::Atomic(b) => {
                    let fragment = self.atomic(b, cb);
                    let width = fragment.margin_box().width;
                    if wraps(tree.get(b).style.white_space) && line.has_content && x + width > available + FIT_EPSILON {
                        finish(&mut line, &mut x, &mut hang, &mut lines);
                    }
                    line.pieces.push(Piece::Atomic(atomics.len()));
                    atomics.push(fragment);
                    line.has_content = true;
                    x += width;
                    hang = 0.0;
                    break_after_previous = true;
                }
                Item::Text(b) => {
                    let text = text_of(tree, b);
                    let wrap = wraps(tree.get(b).style.white_space);
                    for (i, segment) in self.segments(b).iter().enumerate() {
                        let may_break = wrap
                            && if i == 0 {
                                break_after_previous && !text[segment.start..].starts_with(' ')
                            } else {
                                true
                            };
                        if may_break
                            && line.has_content
                            && x + segment.width - segment.trailing > available + FIT_EPSILON
                        {
                            finish(&mut line, &mut x, &mut hang, &mut lines);
                        }
                        line.pieces.push(Piece::Text { id: b, segment: i });
                        line.has_content = true;
                        x += segment.width;
                        hang = segment.trailing;
                    }
                    break_after_previous = text.ends_with(' ');
                }
            }
        }
        if !line.pieces.is_empty() {
            finish(&mut line, &mut x, &mut hang, &mut lines);
        }
        (lines, atomics)
    }

    /// Places one line's pieces: the line's height from the strut and everything on it,
    /// its content aligned, inline boxes' fragments before what they hold.
    fn build_line(
        &mut self,
        block_style: &Arc<ComputedValues>,
        spec: &LineSpec,
        open: &mut Vec<BoxId>,
        atomics: &mut [Option<BoxFragment>],
        cb_width: f32,
    ) -> LineFragment {
        let tree = self.tree;
        // the line's extent above and below its baseline (vertical-align: baseline throughout)
        let (mut above, mut below) = self.line_parts(block_style);
        let mut extend = |(a, b): (f32, f32)| {
            above = f32::max(above, a);
            below = f32::max(below, b);
        };
        for &b in open.iter() {
            extend(self.line_parts(&tree.get(b).style));
        }
        for piece in &spec.pieces {
            match *piece {
                Piece::Start(b) => extend(self.line_parts(&tree.get(b).style)),
                Piece::Text { id, .. } => extend(self.line_parts(&tree.get(id).style)),
                Piece::Atomic(i) => {
                    if let Some(fragment) = &atomics[i] {
                        extend((fragment.margin_box().height, 0.0));
                    }
                }
                Piece::End(_) => {}
            }
        }
        let baseline = above;
        let free = cb_width - spec.width;
        let mut x = if free > 0.0 {
            match block_style.text_align {
                TextAlign::Right | TextAlign::End => free,
                TextAlign::Center => free / 2.0,
                TextAlign::Left | TextAlign::Start | TextAlign::Justify => 0.0,
            }
        } else {
            0.0
        };
        let mut children: Vec<Fragment> = Vec::new();
        // inline boxes open on this line: the box, its fragment's index, its start, and
        // whether it starts on this line
        let mut stack: Vec<(BoxId, usize, f32, bool)> = Vec::new();
        for &b in open.iter() {
            children.push(Fragment::Box(self.inline_fragment(
                b,
                x,
                x,
                (false, false),
                baseline,
                cb_width,
            )));
            stack.push((b, children.len() - 1, x, false));
        }
        // the text fragment being extended: its box, its index, its text's start in the box
        let mut last_text: Option<(BoxId, usize, usize)> = None;
        for piece in &spec.pieces {
            match *piece {
                Piece::Start(b) => {
                    children.push(Fragment::Box(self.inline_fragment(
                        b,
                        x,
                        x,
                        (true, false),
                        baseline,
                        cb_width,
                    )));
                    stack.push((b, children.len() - 1, x, true));
                    x += inline_edges(&tree.get(b).style, cb_width).0;
                    last_text = None;
                }
                Piece::End(b) => {
                    x += inline_edges(&tree.get(b).style, cb_width).1;
                    if let Some(at) = stack.iter().rposition(|entry| entry.0 == b) {
                        let (b, index, start, starts_here) = stack.remove(at);
                        children[index] =
                            Fragment::Box(self.inline_fragment(b, start, x, (starts_here, true), baseline, cb_width));
                    }
                    last_text = None;
                }
                Piece::Text { id, segment } => {
                    let segments = self.segments(id);
                    let segment = &segments[segment];
                    let text = &text_of(tree, id)[segment.start..segment.end];
                    match last_text {
                        Some((box_id, index, text_start)) if box_id == id => {
                            if let Fragment::Text(fragment) = &mut children[index] {
                                let dx = x - fragment.rect.x;
                                let cluster_offset = (segment.start - text_start) as u32;
                                fragment.glyphs.extend(segment.glyphs.iter().map(|g| ShapedGlyph {
                                    x: g.x + dx,
                                    cluster: g.cluster + cluster_offset,
                                    ..*g
                                }));
                                fragment.text.push_str(text);
                                fragment.rect.width = x + segment.width - fragment.rect.x;
                            }
                        }
                        _ => {
                            let b = tree.get(id);
                            let font = self.font_info(&b.style);
                            children.push(Fragment::Text(TextFragment {
                                node: b.node,
                                style: b.style.clone(),
                                rect: Rect::new(x, baseline - font.ascent, segment.width, font.ascent + font.descent),
                                baseline,
                                font_size: b.style.font_size,
                                glyphs: segment.glyphs.clone(),
                                text: text.to_string(),
                            }));
                            last_text = Some((id, children.len() - 1, segment.start));
                        }
                    }
                    x += segment.width;
                }
                Piece::Atomic(i) => {
                    if let Some(mut fragment) = atomics[i].take() {
                        let margin_box = fragment.margin_box();
                        // an atomic inline's bottom margin edge sits on the baseline
                        fragment.content.x += x;
                        fragment.content.y += baseline - margin_box.height;
                        x += margin_box.width;
                        children.push(Fragment::Box(fragment));
                    }
                    last_text = None;
                }
            }
        }
        // inline boxes still open go on to the next line
        *open = stack.iter().map(|entry| entry.0).collect();
        for (b, index, start, starts_here) in stack {
            children[index] =
                Fragment::Box(self.inline_fragment(b, start, x, (starts_here, false), baseline, cb_width));
        }
        LineFragment {
            rect: Rect::new(0.0, 0.0, cb_width, above + below),
            baseline,
            children,
        }
    }

    /// One line's piece of an inline box, from `start` to `end` on the line; its start and
    /// end edges only where the box starts and ends (`ends`).
    fn inline_fragment(
        &mut self,
        id: BoxId,
        start: f32,
        end: f32,
        ends: (bool, bool),
        baseline: f32,
        cb_width: f32,
    ) -> BoxFragment {
        let b = self.tree.get(id);
        let style = b.style.clone();
        let mut padding = padding(&style, cb_width);
        let mut border = border(&style);
        let mut margin = margins_auto_zero(&style, cb_width);
        if !ends.0 {
            (padding.left, border.left, margin.left) = (0.0, 0.0, 0.0);
        }
        if !ends.1 {
            (padding.right, border.right, margin.right) = (0.0, 0.0, 0.0);
        }
        let font = self.font_info(&style);
        let x = start + margin.left + border.left + padding.left;
        let width = (end - (margin.right + border.right + padding.right) - x).max(0.0);
        BoxFragment {
            kind: FragmentKind::Inline,
            node: b.node,
            style,
            content: Rect::new(x, baseline - font.ascent, width, font.ascent + font.descent),
            padding,
            border,
            margin,
            children: Vec::new(),
            image: None,
        }
    }

    /// Inline content's min-content width (its widest unbreakable piece) and max-content
    /// width (its widest line when only forced breaks break it).
    pub(crate) fn inline_intrinsic_widths(&mut self, id: BoxId) -> (f32, f32) {
        let tree = self.tree;
        let mut items = Vec::new();
        collect(tree, id, &mut items);
        let (mut min, mut max) = (0.0f32, 0.0f32);
        let (mut line, mut unbreakable, mut hang) = (0.0f32, 0.0f32, 0.0f32);
        for item in items {
            match item {
                Item::Start(b) => {
                    let edge = inline_edges(&tree.get(b).style, 0.0).0;
                    line += edge;
                    unbreakable += edge;
                }
                Item::End(b) => {
                    let edge = inline_edges(&tree.get(b).style, 0.0).1;
                    line += edge;
                    unbreakable += edge;
                }
                Item::Break => {
                    max = max.max(line - hang);
                    (line, unbreakable, hang) = (0.0, 0.0, 0.0);
                }
                Item::Atomic(b) => {
                    let (atomic_min, atomic_max) = self.outer_intrinsic_widths(b);
                    min = min.max(atomic_min);
                    line += atomic_max;
                    unbreakable = 0.0;
                    hang = 0.0;
                }
                Item::Text(b) => {
                    let wrap = wraps(tree.get(b).style.white_space);
                    for segment in self.segments(b).iter() {
                        if wrap {
                            unbreakable = 0.0;
                        }
                        unbreakable += segment.width;
                        min = min.max(unbreakable - segment.trailing);
                        line += segment.width;
                        hang = segment.trailing;
                    }
                }
            }
        }
        max = max.max(line - hang);
        (min, max.max(min))
    }
}

/// The inline boxes still open after a line that is dropped.
fn carried_over(open: &[BoxId], spec: &LineSpec) -> Vec<BoxId> {
    let mut open = open.to_vec();
    for piece in &spec.pieces {
        match *piece {
            Piece::Start(b) => open.push(b),
            Piece::End(b) => {
                if let Some(at) = open.iter().rposition(|&o| o == b) {
                    open.remove(at);
                }
            }
            _ => {}
        }
    }
    open
}
