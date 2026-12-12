//! CSS 2.2 §17. Explicit, unspanned table grids. Keep only the real cells
//! of each row. A wide row and many short rows must not allocate their
//! Cartesian product. Captions and malformed grids retain block layout.

use super::*;
use lhtml_css::properties::{BorderCollapse, BorderStyle, TableLayout, VerticalAlign};
use lhtml_css::{Color, Rgba};

#[derive(Clone, Copy)]
struct Group {
    id: BoxId,
    start: usize,
    end: usize,
}

#[derive(Clone, Copy, Default)]
struct Track {
    id: Option<BoxId>,
    group: Option<Group>,
}

impl Track {
    fn first_group(&self, index: usize) -> Option<Group> {
        self.group.filter(|g| g.start == index)
    }
}

struct Grid {
    rows: Vec<Track>,
    columns: Vec<Track>,
    cells: Vec<Vec<Cell>>,
    collapsed: bool,
}

struct Cell {
    id: BoxId,
    // Top, right, bottom, left. An adjoining pair gets the same winner.
    sides: [Side; 4],
}

#[derive(Clone, Copy, PartialEq)]
struct Side {
    width: f32,
    style: BorderStyle,
    color: Rgba,
    role: u8,
}

impl Side {
    fn from_box(style: &ComputedValues, role: u8) -> [Self; 4] {
        let side = |width, kind, color| Self {
            width,
            style: kind,
            color: style.resolve_color(color),
            role,
        };
        [
            side(style.border_top_width, style.border_top_style, style.border_top_color),
            side(
                style.border_right_width,
                style.border_right_style,
                style.border_right_color,
            ),
            side(
                style.border_bottom_width,
                style.border_bottom_style,
                style.border_bottom_color,
            ),
            side(
                style.border_left_width,
                style.border_left_style,
                style.border_left_color,
            ),
        ]
    }

    // §17.6.2.1. Hidden suppresses an edge. For otherwise equal sides
    // prefer the earlier (upper or left) box.
    fn winner(self, other: Self) -> Self {
        use BorderStyle::*;
        let order = |s: Self| {
            let priority = match s.style {
                None => 0,
                Inset => 1,
                Groove => 2,
                Outset => 3,
                Ridge => 4,
                Dotted => 5,
                Dashed => 6,
                Solid => 7,
                Double => 8,
                Hidden => 9,
            };
            (s.style == Hidden, s.width, priority, s.role)
        };
        if order(other) > order(self) { other } else { self }
    }

    fn join(a: &mut Self, b: &mut Self) {
        *a = a.winner(*b);
        *b = *a;
    }
}

impl Cell {
    fn border(&self) -> Edges {
        let [top, right, bottom, left] = self.sides.map(|s| s.width);
        Edges {
            top,
            right,
            bottom,
            left,
        }
    }

    fn style(&self, tree: &BoxTree) -> Arc<ComputedValues> {
        let mut style = tree.get(self.id).style.clone();
        if self.sides != Side::from_box(&style, 5) {
            // Resolve currentColor against the box which won the edge.
            let s = Arc::make_mut(&mut style);
            let [top, right, bottom, left] = self.sides;
            s.border_top_width = top.width;
            s.border_right_width = right.width;
            s.border_bottom_width = bottom.width;
            s.border_left_width = left.width;
            s.border_top_style = top.style;
            s.border_right_style = right.style;
            s.border_bottom_style = bottom.style;
            s.border_left_style = left.style;
            s.border_top_color = Color::Rgba(top.color);
            s.border_right_color = Color::Rgba(right.color);
            s.border_bottom_color = Color::Rgba(bottom.color);
            s.border_left_color = Color::Rgba(left.color);
        }
        style
    }
}

impl Grid {
    fn new(tree: &BoxTree, id: BoxId) -> Option<Self> {
        use Display::{
            InlineTable, Table, TableCell, TableColumn, TableColumnGroup, TableFooterGroup, TableHeaderGroup, TableRow,
            TableRowGroup,
        };
        let table = tree.get(id);
        if !matches!(table.style.display, Table | InlineTable) {
            return None;
        }
        let role = |id| {
            let b = tree.get(id);
            (matches!(b.kind, BoxKind::Block) && !b.is_float() && !b.style.position.is_absolute())
                .then_some(b.style.display)
        };
        let mut rows = Vec::new();
        let mut columns = Vec::new();
        for &child in &table.children {
            let (axis, kind) = match role(child)? {
                TableRow | TableRowGroup | TableHeaderGroup | TableFooterGroup => (&mut rows, TableRow),
                TableColumn | TableColumnGroup => (&mut columns, TableColumn),
                _ => return None,
            };
            if role(child)? == kind {
                axis.push(Track {
                    id: Some(child),
                    group: None,
                });
                continue;
            }
            let children = &tree.get(child).children;
            let group = Some(Group {
                id: child,
                start: axis.len(),
                end: axis.len() + children.len().max(1),
            });
            if children.is_empty() {
                if kind == TableRow {
                    return None;
                }
                // An empty colgroup represents a single column.
                axis.push(Track { id: None, group });
            }
            for &part in children {
                if role(part)? != kind {
                    return None;
                }
                axis.push(Track { id: Some(part), group });
            }
        }
        let mut cells = Vec::with_capacity(rows.len());
        for row in &rows {
            let children = &tree.get(row.id?).children;
            let mut line = Vec::with_capacity(children.len());
            for &id in children {
                if role(id)? != TableCell {
                    return None;
                }
                line.push(Cell {
                    id,
                    sides: Side::from_box(&tree.get(id).style, 5),
                });
            }
            if line.len() > columns.len() {
                columns.resize(line.len(), Track::default());
            }
            cells.push(line);
        }
        if rows.is_empty() || columns.is_empty() {
            return None;
        }
        let collapsed = table.style.border_collapse == BorderCollapse::Collapse;
        let mut grid = Self {
            rows,
            columns,
            cells,
            collapsed,
        };
        if collapsed {
            grid.collapse(tree, id);
        }
        Some(grid)
    }

    fn collapse(&mut self, tree: &BoxTree, id: BoxId) {
        let last_row = self.rows.len() - 1;
        let last_col = self.columns.len() - 1;
        let mut above: Option<&mut Vec<Cell>> = None;
        for (y, line) in self.cells.iter_mut().enumerate() {
            let row = self.rows[y];
            let mut left: Option<&mut Cell> = None;
            for (x, cell) in line.iter_mut().enumerate() {
                let col = self.columns[x];
                let mut apply = |id, role, mask: [bool; 4]| {
                    let candidates = Side::from_box(&tree.get(id).style, role);
                    for ((side, candidate), on_edge) in cell.sides.iter_mut().zip(candidates).zip(mask) {
                        if on_edge {
                            *side = side.winner(candidate);
                        }
                    }
                };
                apply(id, 0, [y == 0, x == last_col, y == last_row, x == 0]);
                if let Some(g) = col.group {
                    apply(g.id, 1, [y == 0, x + 1 == g.end, y == last_row, x == g.start]);
                }
                if let Some(id) = col.id {
                    apply(id, 2, [y == 0, true, y == last_row, true]);
                }
                if let Some(g) = row.group {
                    apply(g.id, 3, [y == g.start, x == last_col, y + 1 == g.end, x == 0]);
                }
                apply(row.id.unwrap(), 4, [true, x == last_col, true, x == 0]);
                if let Some(prev) = left {
                    Side::join(&mut prev.sides[1], &mut cell.sides[3]);
                }
                if let Some(prev) = above.as_mut().and_then(|line| line.get_mut(x)) {
                    Side::join(&mut prev.sides[2], &mut cell.sides[0]);
                }
                left = Some(cell);
            }
            above = Some(line);
        }
    }

    // §17.6.2. Grid lines run down the middle of a collapsed border.
    fn outside(&self) -> Edges {
        if !self.collapsed {
            return Edges::ZERO;
        }
        let first = &self.cells[0];
        let last = &self.cells[self.cells.len() - 1];
        Edges {
            left: first.first().map_or(0., |c| c.sides[3].width / 2.),
            right: first.last().map_or(0., |c| c.sides[1].width / 2.),
            top: first.iter().map(|c| c.sides[0].width / 2.).fold(0., f32::max),
            bottom: last.iter().map(|c| c.sides[2].width / 2.).fold(0., f32::max),
        }
    }

    fn fraction(&self) -> f32 {
        if self.collapsed { 0.5 } else { 1. }
    }

    // §17.5.2. A fixed table uses columns and the first row. Automatic
    // layout takes the largest contribution to each column across rows.
    fn widths(&self, cx: &mut Layout<'_>, basis: Option<f32>, fixed: bool) -> Vec<Width> {
        let tree = cx.tree;
        let mut widths = vec![Width::default(); self.columns.len()];
        for (col, w) in self.columns.iter().zip(&mut widths) {
            if let Some(id) = col.id {
                w.contribute(&tree.get(id).style, basis, 0., (0., 0.));
            }
        }
        for (y, line) in self.cells.iter().enumerate() {
            for (cell, w) in line.iter().zip(&mut widths) {
                let s = &tree.get(cell.id).style;
                let edges = padding(s, basis.unwrap_or(0.)).horizontal() + cell.border().horizontal() * self.fraction();
                if fixed && (y != 0 || w.explicit) {
                    w.min = w.min.max(edges);
                    w.max = w.max.max(w.min);
                    continue;
                }
                let content = if fixed || resolve_size(s.width, basis).is_some() {
                    (0., 0.)
                } else {
                    cx.intrinsic_widths(cell.id)
                };
                w.contribute(s, basis, edges, content);
            }
        }
        for (x, col) in self.columns.iter().enumerate() {
            if let Some(g) = col.first_group(x) {
                let mut group = Width::default();
                group.contribute(&tree.get(g.id).style, basis, 0., (0., 0.));
                let span = &mut widths[g.start..g.end];
                let extra = (group.min - span.iter().map(|w| w.min).sum::<f32>()).max(0.) / span.len() as f32;
                for w in span {
                    w.min += extra;
                    w.max = w.max.max(w.min);
                    w.explicit |= group.explicit;
                }
            }
        }
        widths
    }
}

#[derive(Default, Clone, Copy)]
struct Width {
    min: f32,
    max: f32,
    explicit: bool,
}

impl Width {
    fn contribute(&mut self, s: &ComputedValues, basis: Option<f32>, edges: f32, (min, max): (f32, f32)) {
        let size = |n| content_size(n, s, edges);
        let preferred = resolve_size(s.width, basis).map(size);
        let lower = resolve_size(s.min_width, basis).map_or(0., size);
        let upper = size(resolve_max(s.max_width, basis));
        self.explicit |= preferred.is_some();
        self.min = self.min.max(clamp(preferred.unwrap_or(min), lower, upper) + edges);
        self.max = self.max.max(clamp(preferred.unwrap_or(max), lower, upper) + edges);
    }

    fn distribute(widths: &[Self], available: f32, fixed: bool) -> Vec<f32> {
        let auto = widths.iter().filter(|w| !w.explicit).count();
        if fixed && auto > 0 {
            let reserved: f32 = widths.iter().filter(|w| w.explicit).map(|w| w.min).sum();
            let share = (available - reserved) / auto as f32;
            return widths
                .iter()
                .map(|w| if w.explicit { w.min } else { w.min.max(share) })
                .collect();
        }
        let min = widths.iter().map(|w| w.min).sum::<f32>();
        let max = widths.iter().map(|w| w.max).sum::<f32>();
        let fraction = if max > min {
            ((available - min) / (max - min)).clamp(0., 1.)
        } else {
            0.
        };
        let extra = (available - max).max(0.) / if auto > 0 { auto } else { widths.len() } as f32;
        widths
            .iter()
            .map(|w| w.min + fraction * (w.max - w.min) + if auto > 0 && w.explicit { 0. } else { extra })
            .collect()
    }
}

fn height_request(s: &ComputedValues, basis: Option<f32>, edges: f32) -> (Option<f32>, f32) {
    let size = |n| content_size(n, s, edges);
    let lower = resolve_size(s.min_height, basis).map_or(0., size);
    let upper = size(resolve_max(s.max_height, basis));
    let definite = resolve_size(s.height, basis).map(|n| clamp(size(n), lower, upper));
    (definite, definite.unwrap_or(lower))
}

fn grow(sizes: &mut [f32], target: f32) {
    let extra = (target - sizes.iter().sum::<f32>()).max(0.) / sizes.len() as f32;
    for size in sizes {
        *size += extra;
    }
}

fn positions(start: f32, sizes: &[f32]) -> Vec<f32> {
    let mut offsets = Vec::with_capacity(sizes.len() + 1);
    let mut pos = start;
    offsets.push(pos);
    for size in sizes {
        pos += size;
        offsets.push(pos);
    }
    offsets
}

fn shell(tree: &BoxTree, id: BoxId, content: Rect) -> BoxFragment {
    let b = tree.get(id);
    BoxFragment {
        kind: FragmentKind::Block,
        node: b.node,
        style: b.style.clone(),
        content,
        padding: Edges::ZERO,
        border: Edges::ZERO,
        margin: Edges::ZERO,
        children: Vec::new(),
        image: None,
    }
}

// Emit track backgrounds in the owning group's coordinate system.
fn layers(
    tree: &BoxTree,
    tracks: &[Track],
    rect: impl Fn(usize, usize) -> Rect,
    mut children: impl FnMut(usize) -> Vec<Fragment>,
) -> Vec<Fragment> {
    let mut result = Vec::new();
    for (i, track) in tracks.iter().enumerate() {
        if let Some(g) = track.first_group(i) {
            result.push(Fragment::Box(shell(tree, g.id, rect(g.start, g.end))));
        }
        if let Some(id) = track.id {
            let mut fragment = shell(tree, id, rect(i, i + 1));
            fragment.children = children(i);
            if track.group.is_some()
                && let Some(Fragment::Box(g)) = result.last_mut()
            {
                fragment.content = fragment.content.translate(-g.content.x, -g.content.y);
                g.children.push(Fragment::Box(fragment));
            } else {
                result.push(Fragment::Box(fragment));
            }
        }
    }
    result
}

impl Layout<'_> {
    pub(super) fn table_edges(&self, id: BoxId, basis: f32) -> (Edges, Edges) {
        let s = &self.tree.get(id).style;
        if s.border_collapse == BorderCollapse::Collapse && Grid::new(self.tree, id).is_some() {
            (Edges::ZERO, Edges::ZERO)
        } else {
            (padding(s, basis), border(s))
        }
    }

    pub(super) fn table_width(&self, id: BoxId, width: Option<f32>) -> Option<f32> {
        let width = width?;
        let s = &self.tree.get(id).style;
        if s.border_collapse == BorderCollapse::Collapse
            && s.box_sizing == BoxSizing::ContentBox
            && let Some(grid) = Grid::new(self.tree, id)
        {
            return Some(width + grid.outside().horizontal());
        }
        Some(width)
    }

    pub(super) fn table_intrinsic_widths(&mut self, id: BoxId) -> Option<(f32, f32)> {
        let grid = Grid::new(self.tree, id)?;
        let edges = grid.outside().horizontal();
        let widths = grid.widths(self, None, false);
        Some(
            widths
                .iter()
                .fold((edges, edges), |(min, max), w| (min + w.min, max + w.max)),
        )
    }

    pub(super) fn table_contents(
        &mut self,
        id: BoxId,
        width: f32,
        height: Option<f32>,
        min_height: f32,
        max_height: f32,
    ) -> Option<(f32, Vec<Fragment>)> {
        let tree = self.tree;
        let grid = Grid::new(tree, id)?;
        let style = &tree.get(id).style;
        let target = clamp(height.unwrap_or(0.), min_height, max_height);
        // Reserve the entire skeleton before laying out any cell contents.
        // These boxes never split. Cell descendants use the ordinary budget.
        let count = |tracks: &[Track]| {
            tracks
                .iter()
                .enumerate()
                .map(|(i, t)| usize::from(t.id.is_some()) + usize::from(t.first_group(i).is_some()))
                .sum::<usize>()
        };
        let boxes = count(&grid.rows) + count(&grid.columns) + grid.cells.iter().map(Vec::len).sum::<usize>();
        if !self.budget.take(boxes, 0) {
            return Some((target, Vec::new()));
        }
        let outside = grid.outside();
        let available = (width - outside.horizontal()).max(0.);
        let fixed = style.table_layout == TableLayout::Fixed && !style.width.is_auto();
        let widths = Width::distribute(&grid.widths(self, Some(available), fixed), available, fixed);
        let x = positions(outside.left, &widths);
        let mut heights = Vec::with_capacity(grid.rows.len());
        let mut rows = Vec::with_capacity(grid.rows.len());
        let basis = height.map(|_| target);
        let fraction = grid.fraction();
        for (track, line) in grid.rows.iter().zip(&grid.cells) {
            let mut row_height = height_request(&tree.get(track.id?).style, basis, 0.).1;
            let mut row = Vec::with_capacity(line.len());
            for (i, cell) in line.iter().enumerate() {
                let s = cell.style(tree);
                let pad = padding(&s, available);
                let edge = cell.border();
                let horizontal = pad.horizontal() + fraction * edge.horizontal();
                let vertical = pad.vertical() + fraction * edge.vertical();
                let (height, minimum) = height_request(&s, basis, vertical);
                let width = (widths[i] - horizontal).max(0.);
                let (children, natural) = self.independent_contents(cell.id, ContainingBlock { width, height });
                let used = minimum.max(natural);
                row_height = row_height.max(used + vertical);
                let mut fragment = shell(
                    tree,
                    cell.id,
                    Rect::new(
                        x[i] - x[0] + pad.left + fraction * edge.left,
                        pad.top + fraction * edge.top,
                        width,
                        used,
                    ),
                );
                fragment.children = children;
                fragment.style = s;
                fragment.padding = pad;
                fragment.border = edge;
                row.push(Fragment::Box(fragment));
            }
            heights.push(row_height);
            rows.push(row);
        }
        // §17.5.3 leaves the distribution of extra table height open.
        // Share it equally, first within a group, then across the table.
        for (i, track) in grid.rows.iter().enumerate() {
            if let Some(g) = track.first_group(i) {
                grow(
                    &mut heights[g.start..g.end],
                    height_request(&tree.get(g.id).style, basis, 0.).1,
                );
            }
        }
        grow(&mut heights, target - outside.vertical());
        for (line, &h) in rows.iter_mut().zip(&heights) {
            for f in line {
                if let Fragment::Box(cell) = f {
                    let extra =
                        (h - cell.padding.vertical() - fraction * cell.border.vertical() - cell.content.height).max(0.);
                    let before = match cell.style.vertical_align {
                        VerticalAlign::Middle => extra / 2.,
                        VerticalAlign::Bottom => extra,
                        _ => 0.,
                    };
                    cell.content.y += before;
                    cell.padding.top += before;
                    cell.padding.bottom += extra - before;
                }
            }
        }
        let y = positions(outside.top, &heights);
        let grid_height = y[heights.len()] - y[0];
        let grid_width = x[widths.len()] - x[0];
        let mut children = layers(
            tree,
            &grid.columns,
            |a, b| Rect::new(x[a], y[0], x[b] - x[a], grid_height),
            |_| Vec::new(),
        );
        children.extend(layers(
            tree,
            &grid.rows,
            |a, b| Rect::new(x[0], y[a], grid_width, y[b] - y[a]),
            |i| std::mem::take(&mut rows[i]),
        ));
        Some((grid_height + outside.vertical(), children))
    }
}
