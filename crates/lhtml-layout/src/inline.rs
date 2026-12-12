//! Inline layout: a block container's inline content broken into line boxes (CSS 2.1 9.4.2
//! and 10.8) at UAX #14's opportunities, each line's height from the strut and the inline
//! boxes on it, aligned by `text-align`; and inline content's intrinsic widths.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use lhtml_css::ComputedValues;
use lhtml_css::properties::{
    ComputedLineHeight, Direction as CssDirection, OverflowWrap, TextAlign, VerticalAlign, WhiteSpace, WordBreak,
};
use lhtml_text::unicode::{
    break_all_opportunities, grapheme_boundaries, keep_all_opportunities, normal_opportunities, script_runs,
};
use lhtml_text::{BreakOpportunity, Direction, FontQuery, Script, ShapeRequest, ShapedGlyph, ShapedRun, TextSystem};

use crate::box_tree::{BoxId, BoxKind, BoxTree, LayoutBox, collapses_spaces, wraps};
use crate::flow::{Budget, ContainingBlock, Layout, border, margins_auto_zero, padding};
use crate::fragment::{BoxFragment, Fragment, FragmentKind, LineFragment, TextFragment};
use crate::{Rect, font_query};

/// Slack for rounding when deciding whether content fits.
const FIT_EPSILON: f32 = 1e-3;

/// A piece of a text box from one line breaking opportunity to the next, shaped.
#[derive(Clone, Debug)]
pub(crate) struct Segment {
    whole: TextPiece,
    /// Optional subdivisions used only when a whole shaped word would overflow.
    parts: Vec<TextPiece>,
}

#[derive(Clone, Debug)]
struct TextPiece {
    /// Byte offsets in the box's text.
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) width: f32,
    /// The advance of its trailing spaces when they hang at a line's end.
    pub(crate) trailing: f32,
    /// Their `x` from the segment's start, clusters from its start.
    pub(crate) glyphs: Vec<ShapedGlyph>,
    /// An ordinary word-break opportunity precedes this piece. Other subdivisions
    /// are emergency opportunities from overflow-wrap.
    regular: bool,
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
    Text(BoxId, Boundary),
    Atomic(BoxId),
    /// CSS 2.2 §9.6. Keep the static position in source order without
    /// introducing an advance, an alignment contribution or a break.
    Placeholder(BoxId),
    Break(BoxId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Boundary {
    None,
    Emergency,
    Ordinary,
}

#[derive(Clone, Copy, Debug)]
enum Piece {
    Start(BoxId),
    End(BoxId),
    Text {
        id: BoxId,
        segment: usize,
        part: Option<usize>,
    },
    /// An index in the laid-out atomic inlines.
    Atomic(usize),
    Placeholder(BoxId),
}

/// One line's pieces, before they are placed.
#[derive(Debug, Default)]
struct LineSpec {
    pieces: Vec<Piece>,
    /// The available band in the block, initially as tall as the strut.
    band: Rect,
    /// The advance so far, including hanging trailing spaces.
    width: f32,
    trailing: f32,
    /// It ends at a forced break.
    forced: Option<BoxId>,
    glyphs: usize,
    /// It holds text or an atomic inline.
    has_content: bool,
}

impl LineSpec {
    fn new(y: f32, width: f32, strut: f32) -> Self {
        Self {
            band: Rect::new(0., y, width, strut),
            ..Self::default()
        }
    }

    /// CSS 2.2 §9.5. If even the first unbreakable unit does not fit,
    /// move the line down until it fits or has cleared the floats.
    fn start(&mut self, cx: &Layout<'_>, min_width: f32, height: f32) {
        if !self.has_content && !cx.floats.is_empty() {
            let (x, y, width) = cx.floats.band(
                self.band.y,
                self.band.height.max(height),
                self.band.width,
                self.width + min_width,
            );
            self.band = Rect::new(x, y, width, self.band.height);
        }
    }

    fn fits(&self, width: f32) -> bool {
        self.width + width <= self.band.width + FIT_EPSILON
    }

    fn add_text(&mut self, piece: Piece, text: &TextPiece) {
        self.pieces.push(piece);
        self.glyphs += text.glyphs.len();
        self.has_content = true;
        self.width += text.width;
        self.trailing = text.trailing;
    }

    // Reserve a complete line before alignment or opening any continuations.
    // Count adjacent segments of the same text box once, as build_line does.
    fn reserve(&self, budget: &mut Budget, tree: &BoxTree, open: &[BoxId]) -> bool {
        let mut count = 1;
        let mut last_text = None;
        let mut source = None;
        let mut depth = 0;
        for piece in open
            .iter()
            .copied()
            .map(Piece::Start)
            .chain(self.pieces.iter().copied())
        {
            let id = match piece {
                Piece::Text { id, .. } => {
                    if last_text == Some(id) {
                        continue;
                    }
                    source.get_or_insert((id, depth));
                    id
                }
                Piece::Start(id) => {
                    depth += 1;
                    id
                }
                Piece::End(_) => {
                    depth -= 1;
                    last_text = None;
                    continue;
                }
                Piece::Placeholder(id) => id,
                // Atomic boxes and their children already paid during layout.
                Piece::Atomic(_) => {
                    last_text = None;
                    continue;
                }
            };
            last_text = matches!(piece, Piece::Text { .. }).then_some(id);
            if !budget.take_node(tree.get(id).node, 1) {
                return false;
            }
            count += 1;
        }
        // Charge the line and its enclosing spans to the first text node
        // (or the newline on a blank line). Siblings pay for themselves.
        if let Some((id, ancestors)) = source.or_else(|| self.forced.map(|id| (id, depth)))
            && !budget.take_node(tree.get(id).node, 1 + ancestors)
        {
            return false;
        }
        budget.take(count, self.glyphs)
    }
}

/// Each group begins at a regular opportunity and may contain emergency breaks.
fn regular_groups(mut parts: &[TextPiece]) -> impl Iterator<Item = &[TextPiece]> {
    std::iter::from_fn(move || {
        let (_, tail) = parts.split_first()?;
        let end = tail.iter().position(|part| part.regular).map_or(parts.len(), |i| i + 1);
        let (group, rest) = parts.split_at(end);
        parts = rest;
        Some(group)
    })
}

fn collect(tree: &BoxTree, id: BoxId, out: &mut Vec<Item>) {
    for &child in &tree.get(id).children {
        let b = tree.get(child);
        match &b.kind {
            // Text and line breaks may carry the positioned parent's style.
            BoxKind::Text(_) => out.push(Item::Text(child, Boundary::None)),
            BoxKind::LineBreak => out.push(Item::Break(child)),
            _ if b.style.position.is_absolute() => out.push(Item::Placeholder(child)),
            BoxKind::Inline | BoxKind::InlinePart { .. } => {
                out.push(Item::Start(child));
                collect(tree, child, out);
                out.push(Item::End(child));
            }
            BoxKind::InlineBlock | BoxKind::Replaced(_) => out.push(Item::Atomic(child)),
            // block-level boxes were wrapped apart from inline content when the tree was built
            BoxKind::Block | BoxKind::AnonymousBlock => {}
        }
    }
}

/// Inline element boundaries do not create a break by themselves. Check the
/// neighboring text together so a span can bisect a word or a grapheme.
fn inline_items(tree: &BoxTree, id: BoxId) -> Vec<Item> {
    let mut items = Vec::new();
    collect(tree, id, &mut items);
    let mut previous = None;
    for item in &mut items {
        match *item {
            Item::Text(b, ref mut boundary) => {
                let text = text_of(tree, b);
                let style = &tree.get(b).style;
                *boundary = match previous {
                    Some(Item::Atomic(_)) => Boundary::Ordinary,
                    Some(Item::Text(left, _)) => text_boundary(text_of(tree, left), text, style),
                    _ => Boundary::None,
                };
                previous = Some(*item);
            }
            Item::Atomic(_) | Item::Break(_) => previous = Some(*item),
            Item::Start(_) | Item::End(_) | Item::Placeholder(_) => {}
        }
    }
    items
}

fn text_boundary(left: &str, right: &str, style: &ComputedValues) -> Boundary {
    if !wraps(style.white_space) {
        return Boundary::None;
    }
    // Each box's text is scanned at most twice across all adjacent pairs.
    let joined = [left, right].concat();
    let opportunities = match style.word_break {
        WordBreak::Normal => normal_opportunities(&joined),
        WordBreak::KeepAll => keep_all_opportunities(&joined),
        WordBreak::BreakAll => break_all_opportunities(&joined),
    };
    if opportunities
        .binary_search_by_key(&left.len(), |&(offset, _)| offset)
        .is_ok()
    {
        Boundary::Ordinary
    } else if style.overflow_wrap != OverflowWrap::Normal
        && grapheme_boundaries(&joined).binary_search(&left.len()).is_ok()
    {
        Boundary::Emergency
    } else {
        Boundary::None
    }
}

/// Logical advances. A block split can suppress an edge before line breaking.
fn inline_edges(b: &LayoutBox, cb_width: f32) -> (f32, f32) {
    let padding = padding(&b.style, cb_width);
    let border = border(&b.style);
    let margin = margins_auto_zero(&b.style, cb_width);
    let left = margin.left + border.left + padding.left;
    let right = margin.right + border.right + padding.right;
    let (start, end) = match b.style.direction {
        CssDirection::Ltr => (left, right),
        CssDirection::Rtl => (right, left),
    };
    let (first, last) = b.inline_ends();
    (if first { start } else { 0. }, if last { end } else { 0. })
}

/// A line with a decorated inline edge is not empty (§9.4.2), even if
/// a negative margin cancels that edge's advance.
fn decorated_edge(piece: &Piece, tree: &BoxTree, width: f32) -> bool {
    let (id, start) = match *piece {
        Piece::Start(id) => (id, true),
        Piece::End(id) => (id, false),
        _ => return false,
    };
    let b = tree.get(id);
    let (first, last) = b.inline_ends();
    if (start && !first) || (!start && !last) {
        return false;
    }
    let padding = padding(&b.style, width);
    let border = border(&b.style);
    let margin = margins_auto_zero(&b.style, width);
    if start == (b.style.direction == CssDirection::Ltr) {
        margin.left != 0. || border.left != 0. || padding.left != 0.
    } else {
        margin.right != 0. || border.right != 0. || padding.right != 0.
    }
}

fn text_of(tree: &BoxTree, id: BoxId) -> &str {
    match &tree.get(id).kind {
        BoxKind::Text(text) => text,
        _ => "",
    }
}

/// Intersect a line-break segment with the text box's script runs. Each request
/// has one script and language, while glyph clusters remain relative to the segment.
fn shape_segment(
    system: &mut dyn TextSystem,
    text: &str,
    range: Range<usize>,
    scripts: &[(Range<usize>, Script)],
    style: &ComputedValues,
    query: &FontQuery,
) -> ShapedRun {
    let mut segment = ShapedRun::default();
    let spacing = style.word_spacing.resolve(Some(style.font_size));
    let first = scripts.partition_point(|(r, _)| r.end <= range.start);
    for (r, script) in &scripts[first..] {
        if r.start >= range.end {
            break;
        }
        let start = r.start.max(range.start);
        let slice = &text[start..r.end.min(range.end)];
        let mut run = system.shape(&ShapeRequest {
            text: slice,
            font: query,
            size: style.font_size,
            direction: Direction::Ltr,
            script: Some(*script),
            language: style.language.as_deref(),
            features: &[],
            letter_spacing: style.letter_spacing,
        });
        if spacing != 0.0 {
            apply_word_spacing(&mut run, slice, spacing);
        }
        for g in &mut run.glyphs {
            g.x += segment.width;
            g.cluster += (start - range.start) as u32;
        }
        segment.width += run.width;
        segment.ascent = segment.ascent.max(run.ascent);
        segment.descent = segment.descent.max(run.descent);
        if segment.glyphs.is_empty() {
            segment.glyphs = run.glyphs;
        } else {
            segment.glyphs.append(&mut run.glyphs);
        }
    }
    segment
}

/// Insert space after the entire shaped cluster so combining marks keep their
/// placement. The shaper has already applied letter spacing to its advances.
fn apply_word_spacing(run: &mut ShapedRun, text: &str, spacing: f32) {
    let mut shift = 0.0;
    for cluster in run.glyphs.chunk_by_mut(|a, b| a.cluster == b.cluster) {
        for glyph in &mut *cluster {
            glyph.x += shift;
        }
        let last = cluster.last_mut().unwrap();
        let first_char = text.get(last.cluster as usize..).and_then(|s| s.chars().next());
        // CSS Text word separators: U+0020, U+00A0, U+1361, U+10100, U+10101, U+1039F, U+103D0, U+1091F.
        if matches!(
            first_char,
            Some(' ' | '\u{00a0}' | '\u{1361}' | '\u{10100}' | '\u{10101}' | '\u{1039f}' | '\u{103d0}' | '\u{1091f}')
        ) {
            last.advance += spacing;
            shift += spacing;
        }
    }
    run.width += shift;
}

/// The additional boundaries inside a normally shaped segment, with ordinary breaks
/// taking precedence over emergency ones at the same byte offset.
fn additional_breaks(text: &str, style: &ComputedValues) -> Vec<(usize, bool)> {
    if !wraps(style.white_space) {
        return Vec::new();
    }
    let ordinary = if style.word_break == WordBreak::BreakAll {
        break_all_opportunities(text)
    } else {
        Vec::new()
    };
    if style.overflow_wrap == OverflowWrap::Normal {
        return ordinary.into_iter().map(|(end, _)| (end, true)).collect();
    }
    let mut ordinary = ordinary.into_iter().peekable();
    grapheme_boundaries(text)
        .into_iter()
        .map(|end| {
            let regular = ordinary.next_if(|&(offset, _)| offset == end).is_some();
            (end, regular)
        })
        .collect()
}

/// Subdivide a shaped word at the available breaks, keeping its original kerning and
/// joining forms. Only a cut through a shaper cluster (e.g. a ligature) needs new glyphs.
fn split_at_breaks(
    whole: &TextPiece,
    breaks: &[(usize, bool)],
    text: &str,
    hangs: bool,
    mut shape: impl FnMut(std::ops::Range<usize>) -> lhtml_text::ShapedRun,
) -> Vec<TextPiece> {
    if breaks.is_empty() {
        return Vec::new();
    }
    let mut parts = Vec::with_capacity(breaks.len() + 1);
    let mut start = whole.start;
    let mut regular = true;
    for &(end, next_regular) in breaks.iter().chain(std::iter::once(&(whole.end, true))) {
        parts.push(TextPiece {
            start,
            end,
            width: 0.0,
            trailing: 0.0,
            glyphs: Vec::new(),
            regular,
        });
        regular = next_regular;
        start = end;
    }
    let mut pen = 0.0;
    for glyph in &whole.glyphs {
        let offset = whole.start + glyph.cluster as usize;
        let index = breaks.partition_point(|&(end, _)| end <= offset);
        let part = &mut parts[index];
        part.glyphs.push(ShapedGlyph {
            x: glyph.x - pen + part.width,
            cluster: (offset - part.start) as u32,
            ..*glyph
        });
        pen += glyph.advance;
        part.width += glyph.advance;
    }
    // A piece without a cluster starting at its boundary shares a glyph with its
    // predecessor. Re-shape both sides for the split form, leaving the whole run intact.
    let mut through_cluster = false;
    for part in parts.iter_mut().rev() {
        let starts_cluster = part.glyphs.iter().any(|glyph| glyph.cluster == 0);
        if !starts_cluster || through_cluster {
            let split = shape(part.start..part.end);
            part.glyphs = split.glyphs;
            part.width = split.width;
        }
        through_cluster = !starts_cluster;
        if hangs {
            let kept = text[part.start..part.end].trim_end_matches(' ').len();
            part.trailing = part
                .glyphs
                .iter()
                .filter(|glyph| glyph.cluster as usize >= kept)
                .map(|g| g.advance)
                .sum();
        }
    }
    parts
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
        let scripts = script_runs(text);
        // preserved spaces at a line's end hang except under break-spaces and pre
        let hangs = !matches!(style.white_space, WhiteSpace::BreakSpaces | WhiteSpace::Pre);
        let opportunities = if style.word_break == WordBreak::KeepAll && wraps(style.white_space) {
            keep_all_opportunities(text)
        } else {
            normal_opportunities(text)
        };
        let subdivisions = additional_breaks(text, &style);
        let mut ends: Vec<usize> = opportunities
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
            let run = shape_segment(self.text, text, start..end, &scripts, &style, &query);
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
            let whole = TextPiece {
                start,
                end,
                width: run.width,
                trailing,
                glyphs: run.glyphs,
                regular: true,
            };
            let first = subdivisions.partition_point(|&(offset, _)| offset <= start);
            // Hanging spaces stay attached to the last visible unit.
            let limit = if hangs { start + kept } else { end };
            let last = subdivisions[first..].partition_point(|&(offset, _)| offset < limit);
            let parts = split_at_breaks(&whole, &subdivisions[first..first + last], text, hangs, |range| {
                shape_segment(self.text, text, range, &scripts, &style, &query)
            });
            if !self
                .budget
                .cache(whole.glyphs.len() + parts.iter().map(|p| p.glyphs.len()).sum::<usize>())
            {
                break;
            }
            segments.push(Segment { whole, parts });
            start = end;
        }
        let segments = Rc::new(segments);
        self.segments.insert(id, segments.clone());
        segments
    }

    /// Break greedily at allowed opportunities, using each completed line's
    /// actual height to find the available width beside floats on the next.
    pub(crate) fn inline_content(&mut self, id: BoxId, cb: ContainingBlock) -> Vec<LineFragment> {
        let tree = self.tree;
        let items = inline_items(tree, id);
        let continuations = self.word_continuations(&items, cb.width);
        let block_style = &tree.get(id).style;
        let strut = if self.floats.is_empty() {
            0.0
        } else {
            let (above, below) = self.line_parts(block_style);
            above + below
        };
        let mut atomics = Vec::new();
        let mut open = Vec::new();
        let mut lines = Vec::new();
        let mut line = LineSpec::new(0., cb.width, strut);
        let mut finish = |cx: &mut Self, spec: &mut LineSpec, atomics: &mut Vec<Option<BoxFragment>>| {
            // CSS 2.2 §9.4.2. Preserve the static positions and their inline
            // containing blocks even when there is no in-flow line box.
            let empty = !spec.has_content
                && spec.forced.is_none()
                && !spec.pieces.iter().any(|p| decorated_edge(p, tree, cb.width));
            if empty && !spec.pieces.iter().any(|p| matches!(p, Piece::Placeholder(_))) {
                open = carried_over(&open, spec);
                *spec = LineSpec::new(spec.band.y, cb.width, strut);
                return true;
            }
            if !spec.reserve(&mut cx.budget, tree, &open) {
                return false;
            }
            let mut fragment = cx.build_line(block_style, spec, &mut open, atomics, cb.width);
            if let Some(id) = spec.forced {
                // A clearing br advances the next line below matching
                // floats, including when it is alone on the line.
                let floor = cx.floats.clear(tree.get(id).style.clear);
                fragment.rect.height = fragment.rect.height.max(floor - fragment.rect.y);
            }
            if empty {
                fragment.rect.height = 0.0;
                fragment.baseline = 0.0;
            }
            *spec = LineSpec::new(fragment.rect.bottom(), cb.width, strut);
            atomics.clear();
            lines.push(fragment);
            true
        };
        for (item_index, &item) in items.iter().enumerate() {
            match item {
                Item::Start(b) => {
                    line.pieces.push(Piece::Start(b));
                    line.width += inline_edges(tree.get(b), cb.width).0;
                    line.trailing = 0.0;
                }
                Item::End(b) => {
                    line.pieces.push(Piece::End(b));
                    line.width += inline_edges(tree.get(b), cb.width).1;
                    line.trailing = 0.0;
                }
                Item::Break(b) => {
                    line.start(self, 0., 0.);
                    line.forced = Some(b);
                    if !finish(self, &mut line, &mut atomics) {
                        return lines;
                    }
                }
                Item::Placeholder(b) => line.pieces.push(Piece::Placeholder(b)),
                Item::Atomic(b) => {
                    if !self.budget.take(1, 0) {
                        return lines;
                    }
                    let fragment = self.atomic(b, cb);
                    let margin = fragment.margin_box();
                    let advance = margin.width + continuations[item_index];
                    if wraps(tree.get(b).style.white_space)
                        && line.has_content
                        && !line.fits(advance)
                        && !finish(self, &mut line, &mut atomics)
                    {
                        return lines;
                    }
                    line.start(self, advance, margin.height);
                    line.pieces.push(Piece::Atomic(atomics.len()));
                    atomics.push(Some(fragment));
                    line.has_content = true;
                    line.width += margin.width;
                    line.trailing = 0.0;
                }
                Item::Text(b, before) => {
                    let style = &tree.get(b).style;
                    let wrap = wraps(style.white_space);
                    let segments = self.segments(b);
                    for (i, segment) in segments.iter().enumerate() {
                        let may_break = wrap && (i != 0 || before == Boundary::Ordinary);
                        let whole = &segment.whole;
                        let width = whole.width - whole.trailing;
                        let tail = if i + 1 == segments.len() {
                            continuations[item_index]
                        } else {
                            0.0
                        };
                        let has_break_all = style.word_break == WordBreak::BreakAll
                            && segment.parts.iter().skip(1).any(|part| part.regular);
                        let ordinary_overflow = may_break && !has_break_all && !line.fits(width + tail);
                        let emergency_overflow =
                            before == Boundary::Emergency && segment.parts.is_empty() && !line.fits(width);
                        if line.has_content
                            && (ordinary_overflow || emergency_overflow)
                            && !finish(self, &mut line, &mut atomics)
                        {
                            return lines;
                        }
                        let first = segment.parts.first().map_or(width + tail, |p| p.width - p.trailing);
                        line.start(self, first, 0.);
                        let piece = |part| Piece::Text {
                            id: b,
                            segment: i,
                            part,
                        };
                        if segment.parts.is_empty() || line.fits(width + tail) {
                            line.add_text(piece(None), whole);
                            continue;
                        }
                        let mut index = 0;
                        for group in regular_groups(&segment.parts) {
                            let width = group.iter().map(|p| p.width).sum::<f32>() - group[group.len() - 1].trailing;
                            let width = if index + group.len() == segment.parts.len() {
                                width + tail
                            } else {
                                width
                            };
                            if (index != 0 || may_break) && line.has_content && !line.fits(width) {
                                if !finish(self, &mut line, &mut atomics) {
                                    return lines;
                                }
                                line.start(self, group[0].width - group[0].trailing, 0.);
                            }
                            for part in group {
                                if line.has_content
                                    && !line.fits(part.width - part.trailing)
                                    && (index != 0 || before == Boundary::Emergency)
                                {
                                    if !finish(self, &mut line, &mut atomics) {
                                        return lines;
                                    }
                                    line.start(self, part.width - part.trailing, 0.);
                                }
                                line.add_text(piece(Some(index)), part);
                                index += 1;
                            }
                        }
                    }
                }
            }
        }
        if !line.pieces.is_empty() {
            finish(self, &mut line, &mut atomics);
        }
        lines
    }

    /// The following width up to an ordinary break when a word continues in the
    /// next inline box. Without this lookahead an emergency break late in the word
    /// could hide a space earlier on the same line.
    fn word_continuations(&mut self, items: &[Item], available: f32) -> Vec<f32> {
        let tree = self.tree;
        let mut widths = vec![0.0; items.len()];
        if items.len() < 2 {
            return widths;
        }
        // Shape in document order, including when a font is first seen in a later span.
        for item in items {
            if let Item::Text(b, _) = item {
                self.segments(*b);
            }
        }
        let mut following = None;
        for (index, &item) in items.iter().enumerate().rev() {
            match item {
                Item::Text(b, before) => {
                    widths[index] = following.unwrap_or(0.0);
                    if before == Boundary::Ordinary {
                        following = None;
                        continue;
                    }
                    let segments = &self.segments[&b];
                    let Some(first) = segments.first() else {
                        following = None;
                        continue;
                    };
                    let ordinary = first.parts.iter().skip(1).position(|part| part.regular);
                    following = Some(if let Some(pos) = ordinary {
                        let head = &first.parts[..=pos];
                        head.iter().map(|p| p.width).sum::<f32>() - head[pos].trailing
                    } else if segments.len() == 1 && following.is_some() {
                        first.whole.width + widths[index]
                    } else {
                        first.whole.width - first.whole.trailing
                    });
                }
                Item::Start(b) => {
                    if let Some(width) = &mut following {
                        *width += inline_edges(tree.get(b), available).0;
                    }
                }
                Item::End(b) => {
                    // Closing edges travel with the preceding word or
                    // atomic box. A negative end margin can keep it on
                    // the line even if its ink extends past the edge.
                    *following.get_or_insert(0.) += inline_edges(tree.get(b), available).1;
                }
                Item::Atomic(_) => widths[index] = following.take().unwrap_or(0.),
                Item::Break(_) => following = None,
                Item::Placeholder(_) => {}
            }
        }
        widths
    }

    /// CSS 2.2 §10.8.1. Each top/bottom-aligned subtree has its own baseline.
    /// Measure it independently of the parent, including baseline-relative
    /// descendants, then anchor the entire subtree to the completed line.
    fn alignment(
        &mut self,
        block: &Arc<ComputedValues>,
        open: &[BoxId],
        spec: &LineSpec,
        atomics: &[Option<BoxFragment>],
    ) -> (f32, f32, Vec<f32>) {
        struct Extent {
            above: f32,
            below: f32,
            bottom: bool,
        }
        let tree = self.tree;
        let (above, below) = self.line_parts(block);
        let mut groups = vec![Extent {
            above,
            below,
            bottom: false,
        }];
        let mut parents = vec![(0, 0.0, block)];
        let mut positions = Vec::with_capacity(open.len() + spec.pieces.len());
        for piece in open
            .iter()
            .copied()
            .map(Piece::Start)
            .chain(spec.pieces.iter().copied())
        {
            let &(parent, offset, parent_style) = parents.last().unwrap();
            let (style, above, below) = match piece {
                Piece::Start(b) => {
                    let style = &tree.get(b).style;
                    let (a, b) = self.line_parts(style);
                    (style, a, b)
                }
                Piece::Atomic(i) => {
                    let fragment = atomics[i].as_ref().unwrap();
                    let height = fragment.margin_box().height;
                    let baseline = atomic_baseline(fragment);
                    (&fragment.style, baseline, height - baseline)
                }
                Piece::End(_) | Piece::Placeholder(_) => {
                    if matches!(piece, Piece::End(_)) {
                        parents.pop();
                    }
                    positions.push((parent, offset));
                    continue;
                }
                Piece::Text { id, .. } => {
                    // Text shares its parent's style. Its shift is already included.
                    let (a, b) = self.line_parts(&tree.get(id).style);
                    groups[parent].above = groups[parent].above.max(a - offset);
                    groups[parent].below = groups[parent].below.max(b + offset);
                    positions.push((parent, offset));
                    continue;
                }
            };
            let (group, dy) = match style.vertical_align {
                VerticalAlign::Top | VerticalAlign::Bottom => {
                    groups.push(Extent {
                        above,
                        below,
                        bottom: style.vertical_align == VerticalAlign::Bottom,
                    });
                    (groups.len() - 1, 0.0)
                }
                align => {
                    let dy = offset
                        + match align {
                            VerticalAlign::Length(length) => {
                                let (a, b) = self.line_parts(style);
                                -length.resolve(Some(a + b))
                            }
                            VerticalAlign::TextTop => above - self.font_info(parent_style).ascent,
                            VerticalAlign::TextBottom => self.font_info(parent_style).descent - below,
                            // As for ex lengths, approximate the x-height by half an em.
                            VerticalAlign::Middle => (above - below) * 0.5 - parent_style.font_size * 0.25,
                            _ => 0.0,
                        };
                    groups[parent].above = groups[parent].above.max(above - dy);
                    groups[parent].below = groups[parent].below.max(below + dy);
                    (parent, dy)
                }
            };
            if matches!(piece, Piece::Start(_)) {
                parents.push((group, dy, style));
            }
            positions.push((group, dy));
        }
        let height = groups.iter().map(|g| g.above + g.below).fold(0.0, f32::max);
        let baselines = positions
            .into_iter()
            .map(|(index, shift)| {
                let g = &groups[index];
                (if g.bottom { height - g.below } else { g.above }) + shift
            })
            .collect();
        (groups[0].above, height, baselines)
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
        let (baseline, height, baselines) = self.alignment(block_style, open, spec, atomics);
        let mut positions = baselines.into_iter();
        // CSS Text §4.1.2. An inline end tag does not preserve collapsed
        // line-end whitespace. Keep the source run intact, but exclude
        // that advance from alignment and from the enclosing decorations.
        let last = spec
            .pieces
            .iter()
            .rposition(|p| matches!(p, Piece::Text { .. } | Piece::Atomic(_)));
        let trim = match last.map(|i| &spec.pieces[i]) {
            Some(Piece::Text { id, segment, part }) if collapses_spaces(tree.get(*id).style.white_space) => {
                let s = &self.segments[id][*segment];
                part.map_or(&s.whole, |p| &s.parts[p]).trailing
            }
            _ => 0.,
        };
        let free = spec.band.width - (spec.width - if trim != 0. { trim } else { spec.trailing });
        let rtl = block_style.direction == CssDirection::Rtl;
        let mut x = match block_style.text_align {
            TextAlign::Right => free.max(0.),
            TextAlign::End if !rtl => free.max(0.),
            TextAlign::Start | TextAlign::Justify if rtl => free,
            TextAlign::Center => free.max(0.) / 2.,
            _ => 0.,
        };
        // Position pieces in physical order. For an RTL inline the left
        // edge belongs to its *last* line. Resolve that before placing its
        // contents, without repeatedly scanning nested spans for their ends.
        let rtl_ends: std::collections::HashSet<_> = spec
            .pieces
            .iter()
            .filter_map(|p| match *p {
                Piece::End(b) if tree.get(b).style.direction == CssDirection::Rtl => Some(b),
                _ => None,
            })
            .collect();
        let left_edge = |id, starts| {
            let b = tree.get(id);
            match b.style.direction {
                CssDirection::Rtl if rtl_ends.contains(&id) => inline_edges(b, cb_width).1,
                CssDirection::Ltr if starts => inline_edges(b, cb_width).0,
                _ => 0.,
            }
        };
        let right_edge = |id, starts, ends| {
            let b = tree.get(id);
            match b.style.direction {
                CssDirection::Rtl if starts => inline_edges(b, cb_width).0,
                CssDirection::Ltr if ends => inline_edges(b, cb_width).1,
                _ => 0.,
            }
        };
        let mut children: Vec<Fragment> = Vec::new();
        // inline boxes open on this line: the box, its fragment's index, its start, and
        // whether it starts on this line
        let mut stack: Vec<(BoxId, usize, f32, bool, f32)> = Vec::new();
        for &b in open.iter() {
            let baseline = positions.next().unwrap();
            children.push(Fragment::Box(self.inline_fragment(
                b,
                x,
                x,
                (false, false),
                baseline,
                cb_width,
            )));
            stack.push((b, children.len() - 1, x, false, baseline));
            x += left_edge(b, false);
        }
        // the text fragment being extended: its box, its index, its text's start in the box
        let mut last_text: Option<(BoxId, usize, usize)> = None;
        for (index, (piece, baseline)) in spec.pieces.iter().zip(positions).enumerate() {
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
                    stack.push((b, children.len() - 1, x, true, baseline));
                    x += left_edge(b, true);
                    last_text = None;
                }
                Piece::End(b) => {
                    if let Some(at) = stack.iter().rposition(|entry| entry.0 == b) {
                        let (b, index, start, starts_here, baseline) = stack.remove(at);
                        x += right_edge(b, starts_here, true);
                        let piece = self.inline_fragment(b, start, x, (starts_here, true), baseline, cb_width);
                        crate::positioned::finish_inline(&mut children, index, piece);
                    }
                    last_text = None;
                }
                Piece::Text { id, segment, part } => {
                    let segments = self.segments(id);
                    let segment = &segments[segment];
                    let segment = part.map_or(&segment.whole, |index| &segment.parts[index]);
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
                    if last == Some(index) {
                        x -= trim;
                    }
                }
                Piece::Placeholder(id) => {
                    children.push(Fragment::Box(self.placeholder(id, x, 0.0)));
                    last_text = None;
                }
                Piece::Atomic(i) => {
                    if let Some(mut fragment) = atomics[i].take() {
                        let margin_box = fragment.margin_box();
                        fragment.content.x += x;
                        fragment.content.y += baseline - atomic_baseline(&fragment);
                        x += margin_box.width;
                        children.push(Fragment::Box(fragment));
                    }
                    last_text = None;
                }
            }
        }
        // inline boxes still open go on to the next line
        *open = stack.iter().map(|entry| entry.0).collect();
        for (b, index, start, starts_here, baseline) in stack.into_iter().rev() {
            x += right_edge(b, starts_here, false);
            let piece = self.inline_fragment(b, start, x, (starts_here, false), baseline, cb_width);
            crate::positioned::finish_inline(&mut children, index, piece);
        }
        LineFragment {
            rect: Rect { height, ..spec.band },
            forced_break: spec.forced.is_some(),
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
        let (first, last) = b.inline_ends();
        let (left, right) = match style.direction {
            CssDirection::Ltr => (first && ends.0, last && ends.1),
            CssDirection::Rtl => (last && ends.1, first && ends.0),
        };
        if !left {
            (padding.left, border.left, margin.left) = (0.0, 0.0, 0.0);
        }
        if !right {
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
        let items = inline_items(tree, id);
        let (mut min, mut max) = (0.0f32, 0.0f32);
        let (mut line, mut unbreakable, mut hang) = (0.0f32, 0.0f32, 0.0f32);
        for item in items {
            match item {
                Item::Start(b) => {
                    let edge = inline_edges(tree.get(b), 0.0).0;
                    line += edge;
                    unbreakable += edge;
                }
                Item::End(b) => {
                    let edge = inline_edges(tree.get(b), 0.0).1;
                    line += edge;
                    unbreakable += edge;
                }
                Item::Break(_) => {
                    max = max.max(line - hang);
                    min = min.max(unbreakable - hang);
                    (line, unbreakable, hang) = (0.0, 0.0, 0.0);
                }
                Item::Placeholder(_) => {}
                Item::Atomic(b) => {
                    let (atomic_min, atomic_max) = self.outer_intrinsic_widths(b);
                    min = min.max(unbreakable - hang);
                    line += atomic_max;
                    unbreakable = atomic_min;
                    hang = 0.0;
                }
                Item::Text(b, before) => {
                    let style = &tree.get(b).style;
                    let wrap = wraps(style.white_space);
                    for (i, segment) in self.segments(b).iter().enumerate() {
                        if wrap
                            && (i != 0
                                || before == Boundary::Ordinary
                                || before == Boundary::Emergency && style.overflow_wrap == OverflowWrap::Anywhere)
                        {
                            min = min.max(unbreakable - hang);
                            unbreakable = 0.0;
                        }
                        let whole = &segment.whole;
                        if segment.parts.is_empty()
                            || (style.word_break != WordBreak::BreakAll
                                && style.overflow_wrap != OverflowWrap::Anywhere)
                        {
                            unbreakable += whole.width;
                        } else {
                            for (j, part) in segment.parts.iter().enumerate() {
                                if j != 0 && (part.regular || style.overflow_wrap == OverflowWrap::Anywhere) {
                                    min = min.max(unbreakable - hang);
                                    unbreakable = 0.0;
                                }
                                unbreakable += part.width;
                                hang = part.trailing;
                            }
                        }
                        line += whole.width;
                        hang = whole.trailing;
                    }
                }
            }
        }
        max = max.max(line - hang);
        // Measure a word at the next break, after any closing inline
        // margins. A negative end margin can reduce its contribution.
        min = min.max(unbreakable - hang);
        (min, max.max(min))
    }
}

/// A placeholder-only line preserves tree order but cannot separate margins
/// or supply an inline-block baseline. A real line can have zero height too.
pub(crate) fn is_placeholder_line(line: &LineFragment) -> bool {
    fn only_placeholders(children: &[Fragment], found: &mut bool) -> bool {
        children.iter().all(|child| match child {
            Fragment::Box(b) if b.style.position.is_absolute() => {
                *found = true;
                true
            }
            Fragment::Box(b) if b.kind == FragmentKind::Inline => only_placeholders(&b.children, found),
            _ => false,
        })
    }
    let mut found = false;
    line.rect.height == 0.0 && line.baseline == 0.0 && only_placeholders(&line.children, &mut found) && found
}

/// CSS 2.2 §10.8.1. An inline-block exports the baseline of its last
/// in-flow line box if overflow is visible. Otherwise, as for replaced
/// elements, use the bottom margin edge.
fn atomic_baseline(fragment: &BoxFragment) -> f32 {
    if fragment.style.overflow != lhtml_css::properties::Overflow::Visible {
        return fragment.margin_box().height;
    }
    fn last_line(children: &[Fragment]) -> Option<f32> {
        children.iter().rev().find_map(|child| match child {
            Fragment::Line(line) if is_placeholder_line(line) => None,
            Fragment::Line(line) => Some(line.rect.y + line.baseline),
            Fragment::Box(b)
                if b.style.position.is_absolute() || b.style.float != lhtml_css::properties::Float::None =>
            {
                None
            }
            Fragment::Box(b) => last_line(&b.children).map(|y| b.content.y + y),
            Fragment::Text(_) => None,
        })
    }
    last_line(&fragment.children).map_or_else(|| fragment.margin_box().height, |y| fragment.content.y + y)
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
