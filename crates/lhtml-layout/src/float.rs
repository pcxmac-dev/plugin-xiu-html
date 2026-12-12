//! CSS 2.2 §9.5. Exclusions live in the coordinates of one block
//! formatting context. Ordinary descendants share them through an origin
//! translation. Independent formatting contexts start with an empty list.

use lhtml_css::properties::{Clear, Float};

use crate::{BoxFragment, Fragment, FragmentKind, Point, Rect};

#[derive(Default)]
pub(crate) struct Floats {
    pub(crate) origin: Point,
    boxes: Vec<(Float, Rect)>,
}

impl Floats {
    pub(crate) fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    pub(crate) fn len(&self) -> usize {
        self.boxes.len()
    }

    pub(crate) fn translate_from(&mut self, index: usize, dx: f32, dy: f32) {
        for (_, rect) in &mut self.boxes[index..] {
            *rect = rect.translate(dx, dy);
        }
    }

    /// CSS 2.2 §9.5.2. Minimum local top below the requested floats.
    pub(crate) fn clear(&self, clear: Clear) -> f32 {
        if clear == Clear::None {
            return f32::NEG_INFINITY;
        }
        self.boxes
            .iter()
            .filter(|(side, _)| {
                matches!(
                    (clear, side),
                    (Clear::Both, _) | (Clear::Left, Float::Left) | (Clear::Right, Float::Right)
                )
            })
            .map(|(_, rect)| rect.bottom() - self.origin.y)
            .fold(f32::NEG_INFINITY, f32::max)
    }

    /// Find the highest interval wide enough, advancing only to a bottom
    /// edge of an obstructing float. An oversized item can overflow an empty
    /// interval. The result is relative to the current content box.
    pub(crate) fn band(&self, y: f32, height: f32, width: f32, min_width: f32) -> (f32, f32, f32) {
        let mut top = y + self.origin.y;
        loop {
            let mut left = self.origin.x;
            let mut right = left + width;
            let mut next = f32::INFINITY;
            for (side, rect) in &self.boxes {
                if rect.bottom() <= top || (rect.y > top && rect.y >= top + height) || rect.height <= 0. {
                    continue;
                }
                if *side == Float::Left {
                    left = left.max(rect.right());
                } else {
                    right = right.min(rect.x);
                }
                next = next.min(rect.bottom());
            }
            let available = (right - left).max(0.);
            if !next.is_finite() || (available > 0. && available + 0.001 >= min_width) {
                return (left - self.origin.x, top - self.origin.y, available);
            }
            top = next;
        }
    }

    /// CSS 2.2 §9.5.1. The margin box cannot rise above an earlier
    /// float, the current line, or the top of its containing block.
    pub(crate) fn place(&mut self, b: &mut BoxFragment, width: f32, cursor: f32, children: &mut [Fragment]) {
        let side = b.style.float;
        let size = b.margin_box();
        let earlier = self.boxes.last().map_or(0., |(_, r)| r.y - self.origin.y);
        let floor = earlier.max(0.).max(self.clear(b.style.clear));
        let mut top = cursor.max(floor);
        // A float following inline content can still fit on the last line.
        // Keep the content in its line and reserve the occupied side.
        let previous = children.iter_mut().rev().find(|c| {
            !matches!(c,
            Fragment::Box(prev) if prev.style.float != Float::None || prev.style.position.is_absolute())
        });
        if let Some(Fragment::Box(prev)) = previous
            && prev.kind == FragmentKind::AnonymousBlock
            && let Some(Fragment::Line(line)) = prev.children.last_mut()
            && !line.forced_break
            && prev.content.y + line.rect.y >= floor
        {
            let occupied = line
                .children
                .iter()
                .map(|c| match c {
                    Fragment::Box(b) => b.margin_box().right(),
                    Fragment::Text(t) => t.rect.right(),
                    Fragment::Line(_) => 0.,
                })
                .fold(0., f32::max);
            if occupied + size.width <= line.rect.width {
                top = prev.content.y + line.rect.y;
                line.rect.width -= size.width;
                if side == Float::Left {
                    line.rect.x += size.width;
                }
            }
        }
        let (x, y, available) = self.band(top, size.height, width, size.width);
        let x = if side == Float::Right {
            x + available - size.width
        } else {
            x
        };
        b.content = b.content.translate(x, y);
        self.boxes
            .push((side, b.margin_box().translate(self.origin.x, self.origin.y)));
    }
}
