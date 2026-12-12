//! Painting for plugin-xiu-html: the fragment tree turned into a display list, in CSS 2.1
//! Appendix E's painting order (D19).
//!
//! # What this crate owns
//!
//! - The painting order: for each stacking context, its root's background and border,
//!   negative stacking levels, in-flow block descendants' backgrounds and borders, floats,
//!   inline content line by line (inline boxes' backgrounds and borders, text, and
//!   atomic inlines painted whole), then positioned descendants and opacity groups at
//!   level zero and finally positive stacking levels. Ties follow tree order.
//! - Turning computed styles into display items: background colours with their corner
//!   radii (CSS Backgrounds 3, 5.5, overlapping curves scaled down), borders (`currentcolor`
//!   resolved), text runs (split by font, with the list's font table), images (the image
//!   table), and the canvas background.
//! - `visibility: hidden`: an element's own backgrounds, borders and text are not drawn.
//! - Rectangular overflow clips at the padding edges of block containers.
//! - Keeping within the display list's limits, so that every list it makes validates: text
//!   runs split at `MAX_RUN_GLYPHS`; past `MAX_LAYERS` open layers a group is composited
//!   opaque; past `MAX_ITEMS` items, `MAX_GLYPHS` glyphs, `MAX_FONTS` fonts or `MAX_IMAGES`
//!   images the rest is not drawn. [`paint_noting`] says which limits a page reached.
//!
//! # What it must not do
//!
//! - Lay out, shape or measure: positions are the fragments', glyphs are what layout
//!   shaped.
//! - Rasterize: the display list goes to Xiu (or to the CLI's test rasterizer).
//! - Fetch or decode: images are named by URL in the image table; whoever draws gets
//!   their pixels.
//!
//! Not yet: rounded clips, scrolling, transforms and `opacity` on ordinary inline boxes
//! (their content is not grouped yet).

#![forbid(unsafe_code)]

use std::collections::HashMap;

pub use lhtml_display_list as display_list;

use lhtml_css::properties::{
    BorderStyle as CssBorderStyle, ComputedCornerRadius, Display, Float, Overflow, Position, Visibility,
};
use lhtml_css::{ComputedValues, Rgba};
use lhtml_display_list::{
    BorderStyle, Color, DisplayItem, DisplayList, Fingerprint, FontDescriptor, FontIndex, FontSource, FontStyle,
    FontSynthesis, FontVariation, Glyph, ImageDescriptor, ImageIndex, ImageRendering, MAX_FONTS, MAX_GLYPHS,
    MAX_IMAGES, MAX_ITEMS, MAX_LAYERS, MAX_RUN_GLYPHS, Point, Radii, Rect, Sides, Size, TextRun,
};
use lhtml_dom::NodeId;
use lhtml_layout::{BoxFragment, Fragment, FragmentKind, FragmentTree, ImageInfo, Rect as LayoutRect, TextFragment};
use lhtml_text::{FaceSource, FontId, TextSystem};

/// Paints a laid-out document. `text` is the text system layout shaped with: the font
/// table describes its faces.
pub fn paint(tree: &FragmentTree, text: &dyn TextSystem) -> DisplayList {
    paint_noting(tree, text).0
}

/// A display list limit a page reached ([`paint_noting`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LimitReached {
    /// `MAX_ITEMS`: what came after was not drawn.
    Items,
    /// `MAX_GLYPHS`: the text after it was not drawn.
    Glyphs,
    /// `MAX_LAYERS`: groups nested deeper were composited opaque.
    Layers,
    /// `MAX_FONTS`: text in further fonts was not drawn.
    Fonts,
    /// `MAX_IMAGES`: further images were not drawn.
    Images,
}

/// [`paint`], and the limits the page reached, each once, in the order reached.
pub fn paint_noting(tree: &FragmentTree, text: &dyn TextSystem) -> (DisplayList, Vec<LimitReached>) {
    paint_with_overlay(tree, text, None)
}

/// Draw a detached popup last, in the same font and image tables as the page.
pub fn paint_with_overlay(
    tree: &FragmentTree,
    text: &dyn TextSystem,
    overlay: Option<&BoxFragment>,
) -> (DisplayList, Vec<LimitReached>) {
    paint_with_backgrounds(tree, text, overlay, &[])
}

/// Draw with the document's table of approved style-sheet images. An
/// outstanding or failed request leaves its slot empty.
pub fn paint_with_backgrounds(
    tree: &FragmentTree,
    text: &dyn TextSystem,
    overlay: Option<&BoxFragment>,
    backgrounds: &[Option<ImageInfo>],
) -> (DisplayList, Vec<LimitReached>) {
    let mut list = DisplayList::new(Size {
        width: px(tree.viewport.width),
        height: px(tree.viewport.height),
    });
    list.size = Size {
        width: px(tree.scrollable.width),
        height: px(tree.scrollable.height),
    };
    // the computed colour, transparent or not: what shows through is the drawer's
    list.background = color(tree.canvas_background);
    let Some(root) = &tree.root else {
        return (list, Vec::new());
    };
    let mut painter = Painter {
        text,
        list,
        backgrounds,
        background_indices: HashMap::new(),
        fonts: HashMap::new(),
        canvas_node: tree.canvas_background_node,
        clip: None,
        open: 0,
        layers: 0,
        glyphs: 0,
        limits: Vec::new(),
    };
    // The body's propagated image also uses the root's positioning area.
    if let Some(node) = tree.canvas_background_node
        && let Some(canvas) = std::iter::once(root)
            .chain(root.children.iter().filter_map(|f| match f {
                Fragment::Box(b) => Some(b),
                _ => None,
            }))
            .find(|b| b.node == Some(node))
        && canvas.style.visibility == Visibility::Visible
    {
        let area = LayoutRect::new(0., 0., tree.scrollable.width, tree.scrollable.height);
        painter.background_image(&canvas.style, root.padding_box(), area);
    }
    painter.group(root, Space::default(), true);
    if let Some(popup) = overlay {
        painter.group(popup, Space::default(), false);
    }
    (painter.list, painter.limits)
}

fn color(c: Rgba) -> Color {
    Color::rgba(c.r, c.g, c.b, c.a)
}

/// A coordinate or size as the list carries it: layout's positions are sums of clamped
/// lengths, finite but not always within `lhtml_css::MAX_LENGTH`, and they saturate here.
fn px(v: f32) -> f32 {
    lhtml_css::clamp_length(v)
}

fn rect(r: lhtml_layout::Rect) -> Rect {
    Rect::new(px(r.x), px(r.y), px(r.width).max(0.0), px(r.height).max(0.0))
}

fn border_style(s: CssBorderStyle) -> BorderStyle {
    match s {
        CssBorderStyle::None => BorderStyle::None,
        CssBorderStyle::Hidden => BorderStyle::Hidden,
        CssBorderStyle::Dotted => BorderStyle::Dotted,
        CssBorderStyle::Dashed => BorderStyle::Dashed,
        CssBorderStyle::Solid => BorderStyle::Solid,
        CssBorderStyle::Double => BorderStyle::Double,
        CssBorderStyle::Groove => BorderStyle::Groove,
        CssBorderStyle::Ridge => BorderStyle::Ridge,
        CssBorderStyle::Inset => BorderStyle::Inset,
        CssBorderStyle::Outset => BorderStyle::Outset,
    }
}

/// The corner radii for a border box, scaled down where adjacent curves would overlap (CSS
/// Backgrounds 3, 5.5); `None` when every corner is square.
fn radii(style: &ComputedValues, border_box: &Rect) -> Option<Radii> {
    let corner = |c: ComputedCornerRadius| Size {
        width: c.0.resolve(Some(border_box.width)).max(0.0),
        height: c.1.resolve(Some(border_box.height)).max(0.0),
    };
    let mut r = Radii {
        top_left: corner(style.border_top_left_radius),
        top_right: corner(style.border_top_right_radius),
        bottom_right: corner(style.border_bottom_right_radius),
        bottom_left: corner(style.border_bottom_left_radius),
    };
    if r.is_zero() {
        return None;
    }
    let ratio = |length: f32, sum: f32| if sum > 0.0 { length / sum } else { f32::INFINITY };
    let f = [
        ratio(border_box.width, r.top_left.width + r.top_right.width),
        ratio(border_box.width, r.bottom_left.width + r.bottom_right.width),
        ratio(border_box.height, r.top_left.height + r.bottom_left.height),
        ratio(border_box.height, r.top_right.height + r.bottom_right.height),
    ]
    .into_iter()
    .fold(f32::INFINITY, f32::min);
    if f < 1.0 {
        for s in [
            &mut r.top_left,
            &mut r.top_right,
            &mut r.bottom_right,
            &mut r.bottom_left,
        ] {
            s.width *= f;
            s.height *= f;
        }
    }
    Some(r)
}

fn makes_stacking_context(b: &BoxFragment) -> bool {
    (positioned(b) && b.style.z_index.is_some())
        || (b.style.opacity < 1.0 && (b.kind != FragmentKind::Inline || positioned(b)))
}

fn positioned(b: &BoxFragment) -> bool {
    b.style.position != Position::Static
}

fn stacking_level(b: &BoxFragment) -> i32 {
    if positioned(b) { b.style.z_index.unwrap_or(0) } else { 0 }
}

fn deferred(b: &BoxFragment) -> bool {
    positioned(b) || makes_stacking_context(b)
}

fn paints_in_flow(b: &BoxFragment) -> bool {
    !deferred(b) && b.style.float == Float::None
}

/// The local origin and effective padding-edge clip in canvas coordinates.
/// CSS 2.2 §11.1.1 excludes clips between an absolutely positioned box and
/// its containing block. Remember that block's clip across static ancestors.
#[derive(Clone, Copy, Default)]
struct Space {
    x: f32,
    y: f32,
    clip: Option<LayoutRect>,
    absolute: Option<LayoutRect>,
}

impl Space {
    fn offset(self, r: LayoutRect) -> Self {
        Self {
            x: self.x + r.x,
            y: self.y + r.y,
            ..self
        }
    }

    fn inside(self, b: &BoxFragment) -> Self {
        let mut next = self.offset(b.content);
        if matches!(b.kind, FragmentKind::Block | FragmentKind::InlineBlock)
            && b.style.overflow != Overflow::Visible
            && !(matches!(b.style.display, Display::Table | Display::InlineTable)
                && matches!(b.style.overflow, Overflow::Auto | Overflow::Scroll))
        {
            let area = b.padding_box().translate(self.x, self.y);
            next.clip = Some(intersect(area, self.clip));
        }
        if positioned(b) {
            next.absolute = next.clip;
        }
        next
    }
}

fn intersect(area: LayoutRect, clip: Option<LayoutRect>) -> LayoutRect {
    let Some(outer) = clip else { return area };
    let x = area.x.max(outer.x);
    let y = area.y.max(outer.y);
    LayoutRect::new(
        x,
        y,
        (area.right().min(outer.right()) - x).max(0.0),
        (area.bottom().min(outer.bottom()) - y).max(0.0),
    )
}

/// Place the first visible tile directly, even for a very large offset.
/// Use integer iteration counts so that f32 rounding cannot stall the loop.
fn tiles(position: f32, size: f32, repeat: bool, edge: f32, length: f32) -> (f32, usize) {
    if size <= 0. || length <= 0. || !size.is_finite() {
        return (0., 0);
    }
    if !repeat {
        return (
            position,
            usize::from(position < edge + length && position + size > edge),
        );
    }
    let offset = (f64::from(edge) - f64::from(position)).rem_euclid(f64::from(size));
    let count = ((f64::from(length) + offset) / f64::from(size)).ceil() as usize;
    (edge - offset as f32, count)
}

/// CSS 2.2 Appendix E, steps 3, 8 and 9. Walk lines as well as blocks to keep tree
/// order across their boundaries. A positioned box with auto z-index and an
/// atomic inline both leave their positioned descendants in this context.
/// A true stacking context collects its own descendants when it paints.
fn collect_layers<'a>(children: &'a [Fragment], space: Space, layers: &mut Vec<(&'a BoxFragment, Space)>) {
    for child in children {
        match child {
            Fragment::Box(b) => {
                let space = match b.style.position {
                    Position::Absolute => Space {
                        clip: space.absolute,
                        ..space
                    },
                    Position::Fixed => Space { clip: None, ..space },
                    _ => space,
                };
                if deferred(b) {
                    layers.push((b, space));
                }
                if !makes_stacking_context(b) {
                    collect_layers(&b.children, space.inside(b), layers);
                }
            }
            Fragment::Line(line) => collect_layers(&line.children, space.offset(line.rect), layers),
            Fragment::Text(_) => {}
        }
    }
}

struct Painter<'a> {
    text: &'a dyn TextSystem,
    list: DisplayList,
    backgrounds: &'a [Option<ImageInfo>],
    background_indices: HashMap<usize, ImageIndex>,
    fonts: HashMap<FontId, Option<FontIndex>>,
    canvas_node: Option<NodeId>,
    /// At most one rectangular clip is open, even for deeply nested scrollers.
    clip: Option<LayoutRect>,
    /// Pushes waiting for their pops: room is kept for them.
    open: usize,
    /// Groups open with an opacity below 1.
    layers: usize,
    /// Glyphs in the list so far.
    glyphs: usize,
    limits: Vec<LimitReached>,
}

impl Painter<'_> {
    fn reached(&mut self, limit: LimitReached) {
        if !self.limits.contains(&limit) {
            self.limits.push(limit);
        }
    }

    fn close_clip(&mut self) {
        if self.clip.take().is_some() {
            self.open -= 1;
            self.list.push(DisplayItem::PopClip);
        }
    }

    /// Share a clip across consecutive draws. Reserve both its push and pop
    /// before drawing the first item, including room for all enclosing pops.
    fn add(&mut self, clip: Option<LayoutRect>, item: DisplayItem) {
        if self.clip != clip {
            self.close_clip();
        }
        let push = self.clip != clip;
        if self.list.items.len() + self.open + 1 + 2 * usize::from(push) > MAX_ITEMS {
            self.reached(LimitReached::Items);
            return;
        }
        if push && let Some(area) = clip {
            self.list.push(DisplayItem::PushClip {
                rect: rect(area),
                radii: None,
            });
            self.clip = clip;
            self.open += 1;
        }
        self.list.push(item);
    }

    /// A stacking context, composited as one group with its opacity (opaque past
    /// `MAX_LAYERS` open layers).
    fn group(&mut self, b: &BoxFragment, space: Space, root: bool) {
        self.close_clip();
        // Reserve the push and its pop.
        if self.list.items.len() + self.open + 2 > MAX_ITEMS {
            self.reached(LimitReached::Items);
            return;
        }
        let mut opacity = b.style.opacity.clamp(0.0, 1.0);
        let layer = opacity < 1.0;
        if layer && self.layers >= MAX_LAYERS {
            self.reached(LimitReached::Layers);
            opacity = 1.0;
        }
        let counted = opacity < 1.0;
        self.list.push(DisplayItem::PushStackingContext {
            z_index: stacking_level(b),
            opacity,
        });
        self.open += 1;
        self.layers += usize::from(counted);
        let mut layers = Vec::new();
        // The root's overflow applies to the viewport, not its own padding box.
        let inside = if root { space.offset(b.content) } else { space.inside(b) };
        collect_layers(&b.children, inside, &mut layers);
        // Stable sort preserves tree order within each level, including auto
        // and explicit zero. Negative contexts go above this box's background
        // and below all in-flow descendants.
        layers.sort_by_key(|(inner, _)| stacking_level(inner));
        let split = layers.partition_point(|(inner, _)| stacking_level(inner) < 0);
        self.decorations(b, space);
        for &(inner, origin) in &layers[..split] {
            self.group(inner, origin, false);
        }
        self.contents(b, inside);
        for &(inner, origin) in &layers[split..] {
            if makes_stacking_context(inner) {
                self.group(inner, origin, false);
            } else {
                self.whole(inner, origin);
            }
        }
        self.close_clip();
        self.layers -= usize::from(counted);
        self.open -= 1;
        self.list.push(DisplayItem::PopStackingContext);
    }

    /// A box and its in-flow contents. The enclosing group handles deferred descendants.
    fn whole(&mut self, b: &BoxFragment, space: Space) {
        self.decorations(b, space);
        self.contents(b, space.inside(b));
    }

    fn contents(&mut self, b: &BoxFragment, inside: Space) {
        if b.kind != FragmentKind::Inline {
            self.block_decorations(&b.children, inside);
        }
        self.floats(&b.children, inside);
        if b.kind == FragmentKind::Inline {
            self.line_contents(&b.children, inside);
            return;
        }
        if b.kind == FragmentKind::Replaced {
            self.replaced(b, inside);
        }
        self.inline_content(&b.children, inside);
    }

    /// Step 4: in-flow block-level descendants' backgrounds and borders, in tree order.
    fn block_decorations(&mut self, children: &[Fragment], space: Space) {
        for child in children {
            let Fragment::Box(b) = child else {
                continue;
            };
            if !paints_in_flow(b) {
                continue;
            }
            self.decorations(b, space);
            self.block_decorations(&b.children, space.inside(b));
        }
    }

    /// CSS 2.2 Appendix E, step 5. Follow in-flow blocks to find non-positioned
    /// floats in tree order. Each float and atomic inline paints its own floats.
    /// Its positioned descendants are still handled by the enclosing context.
    fn floats(&mut self, children: &[Fragment], space: Space) {
        for child in children {
            match child {
                Fragment::Box(b) if !deferred(b) => {
                    if b.style.float != Float::None {
                        self.whole(b, space);
                    } else if b.kind != FragmentKind::InlineBlock {
                        self.floats(&b.children, space.inside(b));
                    }
                }
                Fragment::Line(line) => self.floats(&line.children, space.offset(line.rect)),
                _ => {}
            }
        }
    }

    /// Step 7: block-level replaced content and every line's content, in tree order.
    fn inline_content(&mut self, children: &[Fragment], space: Space) {
        for child in children {
            match child {
                Fragment::Box(b) => {
                    if !paints_in_flow(b) {
                        continue;
                    }
                    let inside = space.inside(b);
                    if b.kind == FragmentKind::Replaced {
                        self.replaced(b, inside);
                    }
                    self.inline_content(&b.children, inside);
                }
                Fragment::Line(line) => self.line_contents(&line.children, space.offset(line.rect)),
                Fragment::Text(t) => self.text_fragment(t, space),
            }
        }
    }

    fn line_contents(&mut self, children: &[Fragment], space: Space) {
        for child in children {
            match child {
                Fragment::Box(b) if paints_in_flow(b) => self.whole(b, space),
                Fragment::Text(t) => self.text_fragment(t, space),
                _ => {}
            }
        }
    }

    /// A box's background and border.
    fn decorations(&mut self, b: &BoxFragment, space: Space) {
        let style = &b.style;
        if style.visibility != Visibility::Visible {
            return;
        }
        let border_box = rect(b.border_box().translate(space.x, space.y));
        let radii = radii(style, &border_box);
        let background = style.resolve_color(style.background_color);
        // the element whose background became the canvas's does not draw it again
        let is_canvas = b.node.is_some() && b.node == self.canvas_node;
        if background.a > 0 && !is_canvas && b.kind != FragmentKind::AnonymousBlock {
            self.add(
                space.clip,
                DisplayItem::Rect {
                    rect: border_box,
                    color: color(background),
                    radii,
                },
            );
        }
        if !is_canvas && b.kind != FragmentKind::AnonymousBlock {
            self.background_image(
                style,
                b.padding_box().translate(space.x, space.y),
                intersect(b.border_box().translate(space.x, space.y), space.clip),
            );
        }
        let widths = Sides {
            top: px(b.border.top).max(0.0),
            right: px(b.border.right).max(0.0),
            bottom: px(b.border.bottom).max(0.0),
            left: px(b.border.left).max(0.0),
        };
        if widths.to_array().iter().any(|w| *w > 0.0) {
            self.add(
                space.clip,
                DisplayItem::Border {
                    rect: border_box,
                    widths,
                    styles: Sides {
                        top: border_style(style.border_top_style),
                        right: border_style(style.border_right_style),
                        bottom: border_style(style.border_bottom_style),
                        left: border_style(style.border_left_style),
                    },
                    colors: Sides {
                        top: color(style.resolve_color(style.border_top_color)),
                        right: color(style.resolve_color(style.border_right_color)),
                        bottom: color(style.resolve_color(style.border_bottom_color)),
                        left: color(style.resolve_color(style.border_left_color)),
                    },
                    radii,
                },
            );
        }
    }

    /// CSS Backgrounds 3 §§2.4–2.8, one natural-size layer with the default
    /// padding-box origin and rectangular border-box clip.
    fn background_image(&mut self, style: &ComputedValues, area: LayoutRect, clip: LayoutRect) {
        let Some(slot) = style.background_image else { return };
        let Some(Some(image)) = self.backgrounds.get(slot) else {
            return;
        };
        let (w, h) = (image.width, image.height);
        let [x, y] = style.background_position;
        let repeat = style.background_repeat;
        let (x, columns) = tiles(
            area.x + x.resolve(Some(area.width - w)),
            w,
            repeat.x,
            clip.x,
            clip.width,
        );
        let (y, rows) = tiles(
            area.y + y.resolve(Some(area.height - h)),
            h,
            repeat.y,
            clip.y,
            clip.height,
        );
        if columns == 0 || rows == 0 {
            return;
        }
        // Reserve a complete layer and both clip operations before looping.
        // A huge box with a tiny tile must never expand into an unbounded list.
        let remaining =
            MAX_ITEMS.saturating_sub(self.list.items.len() + self.open + 2 * usize::from(self.clip != Some(clip)));
        if columns > remaining / rows {
            self.reached(LimitReached::Items);
            return;
        }
        let index = if let Some(&index) = self.background_indices.get(&slot) {
            index
        } else {
            let Some(index) = self.image_index(image) else { return };
            self.background_indices.insert(slot, index);
            index
        };
        for row in 0..rows {
            for column in 0..columns {
                self.add(
                    Some(clip),
                    DisplayItem::Image {
                        image: index,
                        rect: rect(LayoutRect::new(x + column as f32 * w, y + row as f32 * h, w, h)),
                        rendering: ImageRendering::Auto,
                    },
                );
            }
        }
    }

    fn replaced(&mut self, b: &BoxFragment, inside: Space) {
        if b.style.visibility != Visibility::Visible {
            return;
        }
        let Some(image) = &b.image else {
            return;
        };
        let Some(index) = self.image_index(image) else { return };
        self.add(
            inside.clip,
            DisplayItem::Image {
                image: index,
                rect: rect(LayoutRect::new(inside.x, inside.y, b.content.width, b.content.height)),
                rendering: ImageRendering::Auto,
            },
        );
    }

    fn image_index(&mut self, image: &ImageInfo) -> Option<ImageIndex> {
        let descriptor = ImageDescriptor {
            url: image.url.clone(),
            media_type: image.media_type.clone(),
            width: image.width.round().max(0.0) as u32,
            height: image.height.round().max(0.0) as u32,
            fingerprint: image.fingerprint.map(Fingerprint),
        };
        if self.list.images.len() >= MAX_IMAGES && !self.list.images.contains(&descriptor) {
            self.reached(LimitReached::Images);
            return None;
        }
        Some(self.list.add_image(descriptor))
    }

    /// A face instance's entry in the font table: the face, and the variations and synthesis
    /// its glyphs were shaped with.
    fn font(&mut self, font: FontId) -> Option<FontIndex> {
        if let Some(index) = self.fonts.get(&font) {
            return *index;
        }
        if self.list.fonts.len() >= MAX_FONTS {
            self.reached(LimitReached::Fonts);
            return None;
        }
        let index = self.text.face(font).map(|face| {
            self.list.add_font(FontDescriptor {
                family: face.family.clone(),
                postscript_name: face.postscript_name.clone(),
                // a font's own numbers can be anything: the list takes them in range
                weight: face.weight.clamp(1, 1000),
                style: match face.style {
                    lhtml_text::FontStyle::Normal => FontStyle::Normal,
                    lhtml_text::FontStyle::Italic => FontStyle::Italic,
                    lhtml_text::FontStyle::Oblique => FontStyle::Oblique,
                },
                stretch: if face.stretch.is_finite() && face.stretch > 0.0 {
                    face.stretch
                } else {
                    100.0
                },
                face_index: face.face_index,
                fingerprint: Fingerprint(face.fingerprint),
                source: match &face.source {
                    FaceSource::System => FontSource::Local,
                    FaceSource::Data => FontSource::Data,
                    FaceSource::Builtin(name) => FontSource::Builtin(name.clone()),
                },
                variations: face
                    .variations
                    .iter()
                    .filter(|v| v.value.is_finite())
                    .take(lhtml_display_list::MAX_VARIATIONS)
                    .map(|v| FontVariation {
                        tag: v
                            .tag
                            .iter()
                            .map(|&b| if (0x20..=0x7e).contains(&b) { b as char } else { ' ' })
                            .collect(),
                        value: v.value,
                    })
                    .collect(),
                synthesis: FontSynthesis {
                    bold: face.synthesis.bold,
                    oblique_degrees: if face.synthesis.oblique_degrees.is_finite() {
                        face.synthesis.oblique_degrees.clamp(-89.0, 89.0)
                    } else {
                        0.0
                    },
                },
            })
        });
        self.fonts.insert(font, index);
        index
    }

    /// A text fragment as runs, one per font its glyphs use in a row, none longer than
    /// `MAX_RUN_GLYPHS`.
    fn text_fragment(&mut self, t: &TextFragment, space: Space) {
        if t.style.visibility != Visibility::Visible || t.glyphs.is_empty() {
            return;
        }
        let origin = Point {
            x: px(space.x + t.rect.x),
            y: px(space.y + t.baseline),
        };
        let mut start = 0;
        while start < t.glyphs.len() {
            let font = t.glyphs[start].font;
            let end = t.glyphs[start..]
                .iter()
                .take(MAX_RUN_GLYPHS)
                .position(|g| g.font != font)
                .map_or((start + MAX_RUN_GLYPHS).min(t.glyphs.len()), |n| start + n);
            let glyphs = &t.glyphs[start..end];
            if self.glyphs + glyphs.len() > MAX_GLYPHS {
                self.reached(LimitReached::Glyphs);
                return;
            }
            if let Some(index) = self.font(font) {
                // the run's text: from its first cluster to the next run's (clusters only
                // ever grow in left-to-right text; otherwise the whole fragment's text)
                let first = glyphs.iter().map(|g| g.cluster).min().unwrap_or(0) as usize;
                let last = t.glyphs.get(end).map_or(t.text.len(), |g| g.cluster as usize);
                let monotonic = glyphs.windows(2).all(|w| w[0].cluster <= w[1].cluster);
                let (text, base) = match t.text.get(first..last) {
                    Some(slice) if monotonic && first <= last => (slice.to_string(), first as u32),
                    _ => (t.text.clone(), 0),
                };
                self.glyphs += glyphs.len();
                self.add(
                    space.clip,
                    DisplayItem::Text(TextRun {
                        font: index,
                        size: t.font_size,
                        color: color(t.style.color),
                        origin,
                        glyphs: glyphs
                            .iter()
                            .map(|g| Glyph {
                                id: g.glyph_id,
                                x: px(g.x),
                                y: px(g.y),
                            })
                            .collect(),
                        text,
                        clusters: glyphs.iter().map(|g| g.cluster - base).collect(),
                    }),
                );
            }
            start = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use lhtml_css::{MediaContext, Stylist};
    use lhtml_layout::{NoImages, Viewport, build_box_tree, layout};
    use lhtml_text::FixedTextSystem;
    use url::Url;

    use super::*;

    fn paint_html(html: &str) -> DisplayList {
        paint_noting_html(html).0
    }

    fn paint_noting_html(html: &str) -> (DisplayList, Vec<LimitReached>) {
        let doc = lhtml_parse::parse_document(html.as_bytes(), "text/html", Url::parse("file:///t.html").unwrap());
        let styles = Stylist::new(MediaContext::screen(800.0, 600.0)).style_document(&doc);
        let boxes = build_box_tree(&doc, &styles, &NoImages);
        let mut text = FixedTextSystem::new();
        let fragments = layout(
            &boxes,
            Viewport {
                width: 800.0,
                height: 600.0,
            },
            &mut text,
        );
        paint_noting(&fragments, &text)
    }

    fn kinds(list: &DisplayList) -> Vec<String> {
        list.items
            .iter()
            .map(|item| match item {
                DisplayItem::Rect { color, .. } => format!("Rect #{:02x}{:02x}{:02x}", color.r, color.g, color.b),
                DisplayItem::Text(run) => format!("Text {}", run.text),
                DisplayItem::Border { .. } => "Border".to_string(),
                DisplayItem::PushStackingContext { opacity, .. } => format!("Push {opacity}"),
                DisplayItem::PopStackingContext => "Pop".to_string(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn the_text_and_display_list_fingerprints_agree() {
        for bytes in [&b""[..], b"a", b"liminal", &[0, 255, 128]] {
            assert_eq!(lhtml_text::fingerprint(bytes), display_list::Fingerprint::of(bytes).0);
        }
    }

    #[test]
    fn blocks_then_lines_then_stacking_contexts() {
        let list = paint_html(
            "<!doctype html><body style='margin:0;background-color:#eeeeee'>\
             <div style='opacity:0.5;background-color:#00ff00;height:10px'></div>\
             <div style='background-color:#ff0000'><span style='background-color:#0000ff'>a</span></div>\
             <div style='border:1px solid'></div>",
        );
        assert_eq!(list.validate(), Ok(()));
        assert_eq!(list.background, Color::rgba(0xee, 0xee, 0xee, 255));
        assert_eq!(
            kinds(&list),
            vec![
                "Push 1",
                "Rect #ff0000",
                "Border",
                "Rect #0000ff",
                "Text a",
                "Push 0.5",
                "Rect #00ff00",
                "Pop",
                "Pop"
            ]
        );
        let DisplayItem::Text(run) = &list.items[4] else {
            panic!("not text");
        };
        // the line is 16px with the fixed font: the baseline 12.8px below its top, which is
        // below the 10px first div
        assert_eq!(run.origin, Point { x: 0.0, y: 22.8 });
        assert_eq!(
            list.fonts[run.font.0 as usize].source,
            FontSource::Builtin("fixed".into())
        );
        assert_eq!(run.glyphs[0].id, 'a' as u32);
    }

    #[test]
    fn positioned_auto_paints_after_flow_in_tree_order() {
        let list = paint_html(
            "<!doctype html><body style='margin:0;font-size:10px'>\
             <div style='position:relative;left:3px;background-color:#123456'>\
             <span style='position:sticky;left:5px'>nested</span>after</div>\
             <div style='opacity:0.5'><span style='position:relative'>inside</span>base</div>\
             <div style='background-color:#abcdef'>flow</div>",
        );
        assert_eq!(list.validate(), Ok(()));
        assert_eq!(
            kinds(&list),
            [
                "Push 1",
                "Rect #abcdef",
                "Text flow",
                "Rect #123456",
                "Text after",
                "Text nested",
                "Push 0.5",
                "Text base",
                "Text inside",
                "Pop",
                "Pop",
            ]
        );
        let DisplayItem::Text(run) = &list.items[5] else {
            panic!("expected nested text");
        };
        assert_eq!(run.origin, Point { x: 8.0, y: 8.0 });
    }

    #[test]
    fn stacking_levels_sort_stably_and_only_escape_auto_ancestors() {
        let list = paint_html(
            "<!doctype html><body style='margin:0'>\
             <div style='position:relative;z-index:3'>last</div>\
             <div style='position:fixed;z-index:-1'>under</div>\
             <div style='position:relative'>auto<div style='position:absolute;z-index:-2'>first</div></div>\
             <div style='position:relative;z-index:0;background-color:#abc'>zero\
               <div style='position:absolute;z-index:-9'>local</div></div>\
             <div style='position:relative;z-index:1'>one</div>\
             <div style='position:absolute;z-index:1'>tie</div>\
             <div style='z-index:5;background-color:#123'>flow</div>",
        );
        assert_eq!(list.validate(), Ok(()));
        let order: Vec<_> = list
            .items
            .iter()
            .map(|item| match item {
                DisplayItem::PushStackingContext { z_index, .. } => format!("push {z_index}"),
                DisplayItem::PopStackingContext => "pop".into(),
                DisplayItem::Text(run) => run.text.clone(),
                DisplayItem::Rect { color, .. } => format!("bg {}", color.r),
                other => panic!("unexpected item {other:?}"),
            })
            .collect();
        assert_eq!(
            order,
            [
                "push 0", "push -2", "first", "pop", "push -1", "under", "pop", "bg 17", "flow", "auto", "push 0",
                "bg 170", "push -9", "local", "pop", "zero", "pop", "push 1", "one", "pop", "push 1", "tie", "pop",
                "push 3", "last", "pop", "pop",
            ]
        );
    }

    #[test]
    fn floats_paint_after_block_backgrounds_before_lines() {
        let list = paint_html(
            "<!doctype html><body style='margin:0;font-size:10px'>\
             <div>early</div>\
             <div><div style='float:left;width:100px;background-color:#abc'>\
             left<span style='position:relative'>front</span></div></div>\
             <div style='float:right;width:100px;background-color:#def'>right</div>\
             <div style='background-color:#123'>late</div>",
        );
        assert_eq!(list.validate(), Ok(()));
        assert_eq!(
            kinds(&list),
            [
                "Push 1",
                "Rect #112233",
                "Rect #aabbcc",
                "Text left",
                "Rect #ddeeff",
                "Text right",
                "Text early",
                "Text late",
                "Text front",
                "Pop",
            ]
        );
    }

    #[test]
    fn overflow_clips_content_at_padding_edges_but_leaves_the_border_and_sibling_alone() {
        for value in ["auto", "scroll", "hidden", "clip"] {
            let list = paint_html(&format!(
                "<!doctype html><body style='margin:0'>\
                 <div style='width:20px;height:10px;border:2px solid;padding:3px;overflow:{value}'>\
                 <span style='overflow:hidden'>oversized</span></div><div>outside</div>"
            ));
            assert_eq!(list.validate(), Ok(()));
            let [
                DisplayItem::PushStackingContext { .. },
                DisplayItem::Border { .. },
                DisplayItem::PushClip { rect, radii: None },
                DisplayItem::Text(inside),
                DisplayItem::PopClip,
                DisplayItem::Text(outside),
                DisplayItem::PopStackingContext,
            ] = list.items.as_slice()
            else {
                panic!("unexpected {value} paint order: {:?}", kinds(&list));
            };
            assert_eq!(*rect, Rect::new(2., 2., 26., 16.));
            assert_eq!(inside.text, "oversized");
            assert_eq!(outside.text, "outside");
        }
    }

    #[test]
    fn overflow_follows_floats_and_deferred_layers_to_their_containing_blocks() {
        let list = paint_html(
            "<!doctype html><body style='margin:0'>\
             <div style='position:relative;overflow:auto;width:40px;height:30px'>\
             <div style='overflow:hidden;margin-left:5px;width:70px;height:20px'>\
             <div style='float:left'>float</div>\
             <div style='position:relative;z-index:1'>relative</div>\
             <div style='position:absolute;z-index:-1'>absolute</div>\
             <div style='position:fixed'>fixed</div></div></div>",
        );
        assert_eq!(list.validate(), Ok(()));
        let mut clip = None;
        let mut clips = std::collections::BTreeMap::new();
        for item in &list.items {
            match item {
                DisplayItem::PushClip { rect, .. } => assert!(clip.replace(*rect).is_none()),
                DisplayItem::PopClip => assert!(clip.take().is_some()),
                DisplayItem::Text(run) => {
                    clips.insert(run.text.as_str(), clip);
                }
                _ => {}
            }
        }
        let intersection = Some(Rect::new(5., 0., 35., 20.));
        assert_eq!(clips["float"], intersection);
        assert_eq!(clips["relative"], intersection);
        assert_eq!(clips["absolute"], Some(Rect::new(0., 0., 40., 30.)));
        assert_eq!(clips["fixed"], None);
    }

    #[test]
    fn hidden_elements_draw_nothing_of_their_own() {
        let list = paint_html(
            "<!doctype html><body style='margin:0'>\
             <div style='visibility:hidden;background-color:red'>x<span style='visibility:visible'>y</span></div>",
        );
        assert_eq!(kinds(&list), vec!["Push 1", "Text y", "Pop"]);
    }

    /// The canvas carries the computed colour: a page with no background leaves it
    /// transparent, and Xiu decides what shows through.
    #[test]
    fn the_canvas_is_the_computed_colour() {
        assert_eq!(paint_html("<!doctype html>x").background, Color::TRANSPARENT);
        let list = paint_html("<!doctype html><body style='background-color:rgba(0,0,255,0.5)'>x");
        assert_eq!(list.background, Color::rgba(0, 0, 255, 128));
    }

    /// Every list paint makes validates: forty nested translucent groups keep MAX_LAYERS
    /// layers and composite the rest opaque, and a word longer than MAX_RUN_GLYPHS is split
    /// into runs whose text and clusters still match.
    #[test]
    fn every_list_keeps_within_the_limits() {
        let html = format!(
            "<!doctype html><body style='margin:0'>{}x{}",
            "<div style='opacity:0.5'>".repeat(40),
            "</div>".repeat(40)
        );
        let (list, limits) = paint_noting_html(&html);
        assert_eq!(list.validate(), Ok(()));
        assert_eq!(limits, vec![LimitReached::Layers]);
        let translucent = list
            .items
            .iter()
            .filter(|i| matches!(i, DisplayItem::PushStackingContext { opacity, .. } if *opacity < 1.0))
            .count();
        assert_eq!(translucent, MAX_LAYERS);

        let word = format!("{}yz", "x".repeat(MAX_RUN_GLYPHS));
        let (list, limits) = paint_noting_html(&format!("<!doctype html><body style='margin:0'>{word}"));
        assert_eq!(list.validate(), Ok(()));
        assert!(limits.is_empty());
        let runs: Vec<&TextRun> = list
            .items
            .iter()
            .filter_map(|i| match i {
                DisplayItem::Text(run) => Some(run),
                _ => None,
            })
            .collect();
        assert_eq!(runs.len(), 2);
        assert_eq!((runs[0].glyphs.len(), runs[1].glyphs.len()), (MAX_RUN_GLYPHS, 2));
        assert_eq!((runs[0].text.len(), runs[1].text.as_str()), (MAX_RUN_GLYPHS, "yz"));
        assert_eq!(runs[1].clusters, vec![0, 1]);
        assert_eq!(runs[1].glyphs[0].x, MAX_RUN_GLYPHS as f32 * 16.0);
    }

    #[test]
    fn corner_radii_are_scaled_to_fit() {
        let list = paint_html(
            "<!doctype html><body style='margin:0'>\
             <div style='width:100px;height:20px;border-radius:15px;background-color:red'></div>",
        );
        let DisplayItem::Rect { radii: Some(r), .. } = &list.items[1] else {
            panic!("no rounded rect: {:?}", list.items);
        };
        // 15 + 15 > 20: everything is scaled by 20/30
        assert!((r.top_left.height - 10.0).abs() < 1e-4);
        assert!((r.top_left.width - 10.0).abs() < 1e-4);
    }
}
