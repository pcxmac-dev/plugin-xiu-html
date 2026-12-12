//! CSS 2.2 §§9.3.2 and 9.4.3. Translate after normal flow, so offsets never
//! feed into sibling placement, margin collapse, or inline-block baselines.

use lhtml_css::properties::Position;

use crate::flow::{ContainingBlock, Layout, resolve_size};
use crate::{BoxFragment, Fragment, FragmentKind};

impl Layout<'_> {
    pub(crate) fn position_box(&mut self, b: &mut BoxFragment, cb: ContainingBlock) {
        let s = &b.style;
        if matches!(s.position, Position::Relative | Position::Sticky) {
            // LTR. An indefinite vertical percentage acts like auto, so the
            // opposite inset can still supply the displacement.
            b.content.x += resolve_size(s.left, Some(cb.width))
                .or_else(|| resolve_size(s.right, Some(cb.width)).map(|v| -v))
                .unwrap_or_default();
            b.content.y += resolve_size(s.top, cb.height)
                .or_else(|| resolve_size(s.bottom, cb.height).map(|v| -v))
                .unwrap_or_default();
        }
        let inside = match b.kind {
            FragmentKind::Inline | FragmentKind::AnonymousBlock => cb,
            _ => ContainingBlock {
                width: b.content.width,
                height: resolve_size(s.height, cb.height).map(|_| b.content.height),
            },
        };
        for child in &mut b.children {
            match child {
                Fragment::Box(child) => self.position_box(child, inside),
                Fragment::Line(line) => {
                    for piece in &mut line.children {
                        if let Fragment::Box(child) = piece {
                            self.position_box(child, inside);
                        }
                    }
                }
                Fragment::Text(_) => {}
            }
        }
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
