//! CSS 2.2 §§9.3.2, 9.4.3 and 9.6. The first pass records static positions.
//! Once in-flow sizes are final, walk the fragments in tree order, translating
//! relative boxes and laying out out-of-flow subtrees in their own BFCs.

use lhtml_css::properties::Position;
use lhtml_css::values::ComputedLengthOrAuto;

use crate::flow::{ContainingBlock, Layout, border, content_size, padding, replaced_size, resolve_max, resolve_size};
use crate::{BoxFragment, BoxId, BoxKind, Edges, Fragment, FragmentKind, Point, Rect, Size};

#[derive(Clone, Copy)]
struct Context {
    /// Normal-flow percentage bases. An auto height can be indefinite.
    flow: ContainingBlock,
    /// CSS 2.2 §10.1. Padding box of the nearest positioned ancestor in
    /// canvas coordinates, or the viewport if no ancestor is positioned.
    absolute: Rect,
    viewport: Rect,
    /// Canvas position of the current fragment's coordinate system.
    origin: Point,
}

impl Layout<'_> {
    pub(crate) fn placeholder(&mut self, id: BoxId, x: f32, y: f32) -> BoxFragment {
        let b = self.tree.get(id);
        if let Some(node) = b.node {
            self.pending.insert(node, id);
        }
        BoxFragment {
            kind: FragmentKind::Block,
            node: b.node,
            style: b.style.clone(),
            content: Rect::new(x, y, 0., 0.),
            padding: Edges::default(),
            border: Edges::default(),
            margin: Edges::default(),
            children: Vec::new(),
            image: None,
        }
    }

    pub(crate) fn position_root(&mut self, root: &mut BoxFragment, size: Size) {
        let viewport = Rect::new(0., 0., size.width, size.height);
        self.position_box(
            root,
            Context {
                flow: ContainingBlock {
                    width: size.width,
                    height: Some(size.height),
                },
                absolute: viewport,
                viewport,
                origin: Point::default(),
            },
        );
    }

    fn position_box(&mut self, b: &mut BoxFragment, mut cx: Context) {
        let s = &b.style;
        let cb = cx.flow;
        if matches!(s.position, Position::Relative | Position::Sticky) {
            // LTR. An indefinite percentage acts like auto, so the opposite
            // inset can still supply the displacement.
            b.content.x += resolve_size(s.left, Some(cb.width))
                .or_else(|| resolve_size(s.right, Some(cb.width)).map(|v| -v))
                .unwrap_or_default();
            b.content.y += resolve_size(s.top, cb.height)
                .or_else(|| resolve_size(s.bottom, cb.height).map(|v| -v))
                .unwrap_or_default();
        }
        let definite = if s.position.is_absolute() {
            let mut area = if s.position == Position::Fixed {
                cx.viewport
            } else {
                cx.absolute
            };
            area.x -= cx.origin.x;
            area.y -= cx.origin.y;
            let definite = !s.height.is_auto() || (!s.top.is_auto() && !s.bottom.is_auto());
            if let Some(id) = b.node.and_then(|n| self.pending.remove(&n)) {
                *b = self.absolute_box(id, area, b.content);
            }
            definite
        } else {
            resolve_size(s.height, cb.height).is_some()
        };
        if b.style.position != Position::Static {
            cx.absolute = b.padding_box().translate(cx.origin.x, cx.origin.y);
        }
        if !matches!(b.kind, FragmentKind::Inline | FragmentKind::AnonymousBlock) {
            cx.flow = ContainingBlock {
                width: b.content.width,
                height: definite.then_some(b.content.height),
            };
        }
        cx.origin.x += b.content.x;
        cx.origin.y += b.content.y;
        for child in &mut b.children {
            match child {
                Fragment::Box(child) => self.position_box(child, cx),
                Fragment::Line(line) => {
                    let mut line_cx = cx;
                    line_cx.origin.x += line.rect.x;
                    line_cx.origin.y += line.rect.y;
                    for piece in &mut line.children {
                        if let Fragment::Box(child) = piece {
                            self.position_box(child, line_cx);
                        }
                    }
                }
                Fragment::Text(_) => {}
            }
        }
    }

    /// CSS 2.2 §§10.3.7 and 10.6.4. Solve width before laying out children,
    /// then use their BFC height if the vertical equation leaves height auto.
    fn absolute_box(&mut self, id: BoxId, area: Rect, slot: Rect) -> BoxFragment {
        let b = self.tree.get(id);
        let s = &b.style;
        let width = Some(area.width);
        let height = Some(area.height);
        let padding = padding(s, area.width);
        let border = border(s);
        let dx = padding.horizontal() + border.horizontal();
        let dy = padding.vertical() + border.vertical();
        let horizontal = Axis::new(
            area.width,
            slot.x - area.x,
            dx,
            s.left,
            s.right,
            s.margin_left.resolve(width),
            s.margin_right.resolve(width),
        );
        let vertical = Axis::new(
            area.height,
            slot.y - area.y,
            dy,
            s.top,
            s.bottom,
            s.margin_top.resolve(width),
            s.margin_bottom.resolve(width),
        );
        let (kind, image, children, w, h, specified_w, specified_h) = if let BoxKind::Replaced(image) = &b.kind {
            let (w, h) = replaced_size(
                s,
                image.as_ref(),
                ContainingBlock {
                    width: area.width,
                    height,
                },
                padding,
                border,
            );
            (FragmentKind::Replaced, image.clone(), Vec::new(), w, h, true, true)
        } else {
            let width_limit = |v| content_size(v, s, dx);
            let height_limit = |v| content_size(v, s, dy);
            let w = resolve_size(s.width, width).map(width_limit).unwrap_or_else(|| {
                if horizontal.both() && s.width.is_auto() {
                    horizontal.available()
                } else {
                    self.shrink_to_fit(id, horizontal.available())
                }
            });
            let used_w = w
                .min(width_limit(resolve_max(s.max_width, width)))
                .max(resolve_size(s.min_width, width).map_or(0., width_limit));
            let h = resolve_size(s.height, height)
                .map(height_limit)
                .or_else(|| vertical.both().then(|| vertical.available()));
            let clamp_h = |h: f32| {
                h.min(height_limit(resolve_max(s.max_height, height)))
                    .max(resolve_size(s.min_height, height).map_or(0., height_limit))
            };
            let (children, content) = self.independent_contents(
                id,
                ContainingBlock {
                    width: used_w,
                    height: h.map(clamp_h),
                },
            );
            let h = h.unwrap_or(content);
            let used_h = clamp_h(h);
            (
                FragmentKind::Block,
                None,
                children,
                used_w,
                used_h,
                !s.width.is_auto() || w != used_w,
                !s.height.is_auto() || h != used_h,
            )
        };
        let (x, left, right) = horizontal.solve(w, specified_w, true);
        let (y, top, bottom) = vertical.solve(h, specified_h, false);
        BoxFragment {
            kind,
            node: b.node,
            style: s.clone(),
            content: Rect::new(
                area.x + x + border.left + padding.left,
                area.y + y + border.top + padding.top,
                w,
                h,
            ),
            padding,
            border,
            margin: Edges {
                top,
                right,
                bottom,
                left,
            },
            children,
            image,
        }
    }
}

/// One dimension of an absolutely positioned margin box, measured from the
/// containing padding edge. Insets use this axis, margins always use width.
struct Axis {
    room: f32,
    start: Option<f32>,
    end: Option<f32>,
    before: Option<f32>,
    after: Option<f32>,
}

impl Axis {
    fn new(
        basis: f32,
        slot: f32,
        edges: f32,
        start: ComputedLengthOrAuto,
        end: ComputedLengthOrAuto,
        before: Option<f32>,
        after: Option<f32>,
    ) -> Self {
        let mut start = resolve_size(start, Some(basis));
        let end = resolve_size(end, Some(basis));
        if start.is_none() && end.is_none() {
            start = Some(slot);
        }
        Self {
            room: basis - edges,
            start,
            end,
            before,
            after,
        }
    }

    fn both(&self) -> bool {
        self.start.is_some() && self.end.is_some()
    }

    fn available(&self) -> f32 {
        (self.room
            - self.start.unwrap_or_default()
            - self.end.unwrap_or_default()
            - self.before.unwrap_or_default()
            - self.after.unwrap_or_default())
        .max(0.)
    }

    /// Border start and used margins. Auto margins are zero unless all
    /// three terms are definite (including after a min/max re-solve).
    fn solve(&self, size: f32, definite: bool, horizontal: bool) -> (f32, f32, f32) {
        let mut a = self.before.unwrap_or_default();
        let mut b = self.after.unwrap_or_default();
        let space = self.room - size - self.end.unwrap_or_default();
        if definite && let (Some(start), Some(_)) = (self.start, self.end) {
            let remainder = space - start;
            match (self.before, self.after) {
                (None, None) if horizontal && remainder < 0. => b = remainder,
                (None, None) => {
                    a = remainder / 2.;
                    b = a;
                }
                (None, _) => a = remainder - b,
                (_, None) => b = remainder - a,
                _ => {} // LTR overconstraint drops right or bottom.
            }
        }
        (self.start.map_or(space - b, |start| start + a), a, b)
    }
}

/// Keep an inline's fragment and its contents together for positioning and
/// Appendix E step 8. Finish inner pieces first, including at soft wraps.
pub(crate) fn finish_inline(children: &mut Vec<Fragment>, index: usize, mut piece: BoxFragment) {
    if matches!(piece.style.position, Position::Relative | Position::Sticky) {
        piece.children = children.split_off(index + 1);
        for child in &mut piece.children {
            let rect = match child {
                Fragment::Box(b) => &mut b.content,
                Fragment::Text(t) => {
                    t.baseline -= piece.content.y;
                    &mut t.rect
                }
                Fragment::Line(_) => unreachable!("a line cannot contain a nested bare line"),
            };
            rect.x -= piece.content.x;
            rect.y -= piece.content.y;
        }
    }
    children[index] = Fragment::Box(piece);
}
