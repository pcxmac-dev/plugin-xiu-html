//! A display list rasterized on the CPU with tiny-skia: a test tool for looking at what the
//! engine draws and for reftests (T34), not Xiu's renderer.
//!
//! Drawn as the format says: rectangles (rounded), borders, text (each glyph from the text
//! system's rasterizer), images (decoded by `lhtml-image`), clips, 2D transforms and
//! stacking contexts' opacity. Simplified: every border style draws solid, a rounded
//! border draws only when its four sides match, and glyphs follow a transform's
//! translation and scale but are not rotated.

use lhtml_display_list::{
    BorderStyle, Color, DisplayItem, DisplayList, FontStyle as ListFontStyle, ImageDescriptor, ImageRendering, Radii,
    Rect, Sides, TextRun,
};
use lhtml_image::DecodedImage;
use lhtml_text::{Family, FontId, FontQuery, FontStyle, FontSynthesis, FontVariation, GlyphContent, GlyphImage};
use tiny_skia::{FillRule, FilterQuality, IntSize, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::{CliError, Glyphs};

/// The largest image the rasterizer makes: 8192 px a side, 32 Mpx (128 MiB) in all.
pub const MAX_SIDE: u32 = 8192;
pub const MAX_PIXELS: u64 = 32 * 1024 * 1024;

/// Pixels: straight-alpha RGBA8, row after row.
#[derive(Clone, PartialEq, Eq)]
pub struct RasterImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for RasterImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RasterImage {}x{}", self.width, self.height)
    }
}

impl RasterImage {
    /// The pixel at (x, y) as RGBA.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y * self.width + x) * 4) as usize;
        Some([
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ])
    }
}

/// What a rasterization noticed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RasterNotes {
    /// Fonts drawn with a face other than the one the list was made with (or not at all).
    pub font_mismatches: Vec<String>,
    /// Images that could not be drawn.
    pub missing_images: Vec<String>,
}

/// Rasterizes the whole document (the list's `size`) at `scale` device pixels per CSS px.
/// `text` draws the glyphs (it should hold the faces the list names); `images` gives an
/// image table entry's pixels.
pub fn rasterize(
    list: &DisplayList,
    scale: f32,
    text: &mut dyn Glyphs,
    images: &mut dyn FnMut(&ImageDescriptor) -> Option<DecodedImage>,
) -> Result<(RasterImage, RasterNotes), CliError> {
    list.validate().map_err(|e| CliError::Raster(e.to_string()))?;
    if !scale.is_finite() || scale <= 0.0 {
        return Err(CliError::Raster("the scale must be above 0".to_string()));
    }
    let width = (list.size.width * scale).ceil().max(1.0);
    let height = (list.size.height * scale).ceil().max(1.0);
    if width > MAX_SIDE as f32 || height > MAX_SIDE as f32 || (width as u64) * (height as u64) > MAX_PIXELS {
        return Err(CliError::Raster(format!(
            "{width}x{height} is over the rasterizer's limit"
        )));
    }
    let (width, height) = (width as u32, height as u32);
    let mut base = Pixmap::new(width, height).ok_or_else(|| CliError::Raster("no memory for the image".to_string()))?;
    // white shows through a canvas that is not opaque, as in a browser
    base.fill(tiny_skia::Color::WHITE);
    let bg = list.background;
    if bg.a > 0
        && let Some(all) = tiny_skia::Rect::from_xywh(0.0, 0.0, width as f32, height as f32)
    {
        base.fill_rect(all, &paint(bg, false), Transform::identity(), None);
    }
    let mut notes = RasterNotes::default();
    let fonts = map_fonts(list, text, &mut notes);
    let mut decoded: Vec<Option<Option<Pixmap>>> = vec![None; list.images.len()];
    let mut r = Rasterizer {
        base,
        layers: Vec::new(),
        transforms: vec![Transform::from_scale(scale, scale)],
        clips: vec![None],
        width,
        height,
    };
    for item in &list.items {
        match item {
            DisplayItem::Rect { rect, color, radii } => r.fill(rect, *color, radii.as_ref()),
            DisplayItem::Border {
                rect,
                widths,
                styles,
                colors,
                radii,
            } => r.border(rect, widths, styles, colors, radii.as_ref()),
            DisplayItem::Text(run) => r.text(run, fonts[run.font.0 as usize], text),
            DisplayItem::Image { image, rect, rendering } => {
                let i = image.0 as usize;
                let pixmap = decoded[i].get_or_insert_with(|| {
                    let pixmap = images(&list.images[i]).and_then(premultiplied);
                    if pixmap.is_none() {
                        notes.missing_images.push(list.images[i].url.clone());
                    }
                    pixmap
                });
                if let Some(pixmap) = pixmap {
                    r.image(pixmap, rect, *rendering);
                }
            }
            DisplayItem::PushClip { rect, radii } => r.push_clip(rect, radii.as_ref()),
            DisplayItem::PopClip => {
                r.clips.pop();
            }
            DisplayItem::PushTransform { matrix } => {
                let [a, b, c, d, e, f] = *matrix;
                let current = r.transform();
                r.transforms
                    .push(current.pre_concat(Transform::from_row(a, b, c, d, e, f)));
            }
            DisplayItem::PopTransform => {
                r.transforms.pop();
            }
            DisplayItem::PushStackingContext { opacity, .. } => {
                let layer = if *opacity < 1.0 {
                    Pixmap::new(width, height)
                } else {
                    None
                };
                r.layers.push((layer, *opacity));
            }
            DisplayItem::PopStackingContext => {
                if let Some((Some(layer), opacity)) = r.layers.pop() {
                    let paint = PixmapPaint {
                        opacity: opacity.clamp(0.0, 1.0),
                        ..PixmapPaint::default()
                    };
                    target(&mut r.base, &mut r.layers).draw_pixmap(
                        0,
                        0,
                        layer.as_ref(),
                        &paint,
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
    }
    let pixels = r
        .base
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Ok((RasterImage { width, height, pixels }, notes))
}

/// The text system's instance for each font table entry: the face found by family, weight,
/// style and stretch and checked by fingerprint, then the entry's variations and synthesis
/// applied to it.
fn map_fonts(list: &DisplayList, text: &mut dyn Glyphs, notes: &mut RasterNotes) -> Vec<Option<FontId>> {
    list.fonts
        .iter()
        .map(|desc| {
            let query = FontQuery {
                families: vec![Family::Named(desc.family.clone())],
                weight: desc.weight,
                style: match desc.style {
                    ListFontStyle::Normal => FontStyle::Normal,
                    ListFontStyle::Italic => FontStyle::Italic,
                    ListFontStyle::Oblique => FontStyle::Oblique,
                },
                stretch: desc.stretch,
                variations: Default::default(),
                optical_size: None,
            };
            let id = text.match_font(&query);
            let same = id
                .and_then(|id| text.face(id))
                .is_some_and(|f| f.fingerprint == desc.fingerprint.0);
            if !same {
                notes
                    .font_mismatches
                    .push(format!("{} ({})", desc.family, desc.postscript_name));
            }
            let variations: Vec<FontVariation> = desc
                .variations
                .iter()
                .filter_map(|v| Some(FontVariation::new(v.tag.as_bytes().try_into().ok()?, v.value)))
                .collect();
            let synthesis = FontSynthesis {
                bold: desc.synthesis.bold,
                oblique_degrees: desc.synthesis.oblique_degrees,
            };
            id.and_then(|id| text.instance(id, &variations, synthesis))
        })
        .collect()
}

fn premultiplied(image: DecodedImage) -> Option<Pixmap> {
    let size = IntSize::from_wh(image.width, image.height)?;
    let mut data = image.pixels;
    for p in data.chunks_mut(4) {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    Pixmap::from_vec(data, size)
}

fn glyph_pixmap(image: &GlyphImage, color: Color) -> Option<Pixmap> {
    let size = IntSize::from_wh(image.width, image.height)?;
    let premultiply = |v: u8, a: u16| ((u16::from(v) * a + 127) / 255) as u8;
    let data: Vec<u8> = match &image.content {
        GlyphContent::Mask(coverage) => coverage
            .iter()
            .flat_map(|&c| {
                let a = (u16::from(c) * u16::from(color.a) + 127) / 255;
                [
                    premultiply(color.r, a),
                    premultiply(color.g, a),
                    premultiply(color.b, a),
                    a as u8,
                ]
            })
            .collect(),
        GlyphContent::Color(rgba) => rgba
            .chunks(4)
            .flat_map(|p| {
                let a = u16::from(p[3]);
                [premultiply(p[0], a), premultiply(p[1], a), premultiply(p[2], a), p[3]]
            })
            .collect(),
    };
    Pixmap::from_vec(data, size)
}

const KAPPA: f32 = 0.552_284_8;

/// Adds a rounded rectangle as a closed subpath, clockwise.
fn push_rounded(pb: &mut PathBuilder, r: &Rect, radii: &Radii) {
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let (tl, tr, br, bl) = (radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left);
    pb.move_to(x + tl.width, y);
    pb.line_to(x + w - tr.width, y);
    pb.cubic_to(
        x + w - tr.width * (1.0 - KAPPA),
        y,
        x + w,
        y + tr.height * (1.0 - KAPPA),
        x + w,
        y + tr.height,
    );
    pb.line_to(x + w, y + h - br.height);
    pb.cubic_to(
        x + w,
        y + h - br.height * (1.0 - KAPPA),
        x + w - br.width * (1.0 - KAPPA),
        y + h,
        x + w - br.width,
        y + h,
    );
    pb.line_to(x + bl.width, y + h);
    pb.cubic_to(
        x + bl.width * (1.0 - KAPPA),
        y + h,
        x,
        y + h - bl.height * (1.0 - KAPPA),
        x,
        y + h - bl.height,
    );
    pb.line_to(x, y + tl.height);
    pb.cubic_to(
        x,
        y + tl.height * (1.0 - KAPPA),
        x + tl.width * (1.0 - KAPPA),
        y,
        x + tl.width,
        y,
    );
    pb.close();
}

fn rect_path(r: &Rect, radii: Option<&Radii>) -> Option<Path> {
    match radii {
        Some(radii) if !radii.is_zero() => {
            let mut pb = PathBuilder::new();
            push_rounded(&mut pb, r, radii);
            pb.finish()
        }
        _ => tiny_skia::Rect::from_xywh(r.x, r.y, r.width, r.height).map(PathBuilder::from_rect),
    }
}

fn polygon(points: &[(f32, f32)]) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let (first, rest) = points.split_first()?;
    pb.move_to(first.0, first.1);
    for p in rest {
        pb.line_to(p.0, p.1);
    }
    pb.close();
    pb.finish()
}

fn paint(color: Color, anti_alias: bool) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = anti_alias;
    paint
}

/// Where drawing goes: the innermost stacking context with a layer, or the image itself.
fn target<'a>(base: &'a mut Pixmap, layers: &'a mut [(Option<Pixmap>, f32)]) -> &'a mut Pixmap {
    match layers.iter_mut().rev().find_map(|(layer, _)| layer.as_mut()) {
        Some(layer) => layer,
        None => base,
    }
}

struct Rasterizer {
    base: Pixmap,
    /// Stacking contexts: a layer when the opacity is below 1.
    layers: Vec<(Option<Pixmap>, f32)>,
    transforms: Vec<Transform>,
    clips: Vec<Option<Mask>>,
    width: u32,
    height: u32,
}

impl Rasterizer {
    fn transform(&self) -> Transform {
        self.transforms.last().copied().unwrap_or_default()
    }

    /// Draws into the current target with the current clip.
    fn fill_path(&mut self, path: &Path, paint: &Paint, rule: FillRule) {
        let transform = self.transform();
        let clip = self.clips.last().and_then(Option::as_ref);
        target(&mut self.base, &mut self.layers).fill_path(path, paint, rule, transform, clip);
    }

    fn fill(&mut self, rect: &Rect, color: Color, radii: Option<&Radii>) {
        let rounded = radii.is_some_and(|r| !r.is_zero());
        if let Some(path) = rect_path(rect, radii) {
            self.fill_path(&path, &paint(color, rounded), FillRule::Winding);
        }
    }

    fn border(
        &mut self,
        r: &Rect,
        widths: &Sides<f32>,
        styles: &Sides<BorderStyle>,
        colors: &Sides<Color>,
        radii: Option<&Radii>,
    ) {
        let drawn = |w: f32, s: BorderStyle| w > 0.0 && !matches!(s, BorderStyle::None | BorderStyle::Hidden);
        let w = widths.to_array();
        let s = styles.to_array();
        let c = colors.to_array();
        let all_same = (0..4).all(|i| drawn(w[i], s[i]) && c[i] == c[0]);
        if let Some(radii) = radii.filter(|r| !r.is_zero())
            && all_same
        {
            // the ring between the outer rounded rectangle and the inner one
            let inner = Rect::new(
                r.x + widths.left,
                r.y + widths.top,
                (r.width - widths.left - widths.right).max(0.0),
                (r.height - widths.top - widths.bottom).max(0.0),
            );
            let shrink = |s: lhtml_display_list::Size, dx: f32, dy: f32| lhtml_display_list::Size {
                width: (s.width - dx).max(0.0),
                height: (s.height - dy).max(0.0),
            };
            let inner_radii = Radii {
                top_left: shrink(radii.top_left, widths.left, widths.top),
                top_right: shrink(radii.top_right, widths.right, widths.top),
                bottom_right: shrink(radii.bottom_right, widths.right, widths.bottom),
                bottom_left: shrink(radii.bottom_left, widths.left, widths.bottom),
            };
            let mut pb = PathBuilder::new();
            push_rounded(&mut pb, r, radii);
            push_rounded(&mut pb, &inner, &inner_radii);
            if let Some(path) = pb.finish() {
                self.fill_path(&path, &paint(c[0], true), FillRule::EvenOdd);
            }
            return;
        }
        let (x, y, x2, y2) = (r.x, r.y, r.x + r.width, r.y + r.height);
        let (t, rt, b, l) = (widths.top, widths.right, widths.bottom, widths.left);
        let quads = [
            [(x, y), (x2, y), (x2 - rt, y + t), (x + l, y + t)],
            [(x2, y), (x2, y2), (x2 - rt, y2 - b), (x2 - rt, y + t)],
            [(x2, y2), (x, y2), (x + l, y2 - b), (x2 - rt, y2 - b)],
            [(x, y2), (x, y), (x + l, y + t), (x + l, y2 - b)],
        ];
        for (i, quad) in quads.iter().enumerate() {
            if drawn(w[i], s[i])
                && let Some(path) = polygon(quad)
            {
                self.fill_path(&path, &paint(c[i], false), FillRule::Winding);
            }
        }
    }

    fn text(&mut self, run: &TextRun, font: Option<FontId>, text: &mut dyn Glyphs) {
        let Some(font) = font else {
            return;
        };
        let t = self.transform();
        // the glyphs' size on the device: the transform's scale
        let scale = (t.sx * t.sy - t.kx * t.ky).abs().sqrt();
        let size = run.size * scale;
        for glyph in &run.glyphs {
            let (gx, gy) = (run.origin.x + glyph.x, run.origin.y + glyph.y);
            let dx = t.sx * gx + t.kx * gy + t.tx;
            let dy = t.ky * gx + t.sy * gy + t.ty;
            let (ix, fx) = (dx.floor(), dx - dx.floor());
            let Some(image) = text.rasterize(font, glyph.id, size, (fx, 0.0)) else {
                continue;
            };
            let Some(pixmap) = glyph_pixmap(&image, run.color) else {
                continue;
            };
            let x = ix as i32 + image.left;
            let y = dy.round() as i32 - image.top;
            let clip = self.clips.last().and_then(Option::as_ref);
            target(&mut self.base, &mut self.layers).draw_pixmap(
                x,
                y,
                pixmap.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                clip,
            );
        }
    }

    fn image(&mut self, pixmap: &Pixmap, rect: &Rect, rendering: ImageRendering) {
        if pixmap.width() == 0 || pixmap.height() == 0 {
            return;
        }
        let sx = rect.width / pixmap.width() as f32;
        let sy = rect.height / pixmap.height() as f32;
        let transform = self
            .transform()
            .pre_concat(Transform::from_row(sx, 0.0, 0.0, sy, rect.x, rect.y));
        let quality = match rendering {
            ImageRendering::Pixelated | ImageRendering::CrispEdges => FilterQuality::Nearest,
            ImageRendering::Auto | ImageRendering::Smooth => FilterQuality::Bilinear,
        };
        let paint = PixmapPaint {
            quality,
            ..PixmapPaint::default()
        };
        let clip = self.clips.last().and_then(Option::as_ref);
        target(&mut self.base, &mut self.layers).draw_pixmap(0, 0, pixmap.as_ref(), &paint, transform, clip);
    }

    fn push_clip(&mut self, rect: &Rect, radii: Option<&Radii>) {
        let transform = self.transform();
        let current = self.clips.last().cloned().flatten();
        let mask = rect_path(rect, radii).and_then(|path| match current {
            Some(mut mask) => {
                mask.intersect_path(&path, FillRule::Winding, true, transform);
                Some(mask)
            }
            None => {
                let mut mask = Mask::new(self.width, self.height)?;
                mask.fill_path(&path, FillRule::Winding, true, transform);
                Some(mask)
            }
        });
        // a clip that cannot be built clips everything away
        let mask = mask.or_else(|| Mask::new(self.width, self.height));
        self.clips.push(mask);
    }
}
