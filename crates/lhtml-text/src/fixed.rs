//! A text system with fixed metrics and no font files: one built-in face whose every
//! character is a 1em square (the em box WPT's Ahem font draws), ascent 0.8em and descent
//! 0.2em; spaces are blank. Layout tests and reftests use it so that results do not depend
//! on the machine's fonts.

use unicode_segmentation::UnicodeSegmentation;

use crate::{
    Direction, FaceInfo, FaceSource, FontId, FontMetrics, FontQuery, FontStyle, FontSynthesis, FontVariation,
    GlyphContent, GlyphImage, GlyphRasterizer, ShapeRequest, ShapedGlyph, ShapedRun, TextSystem, fingerprint,
};

const METRICS: FontMetrics = FontMetrics {
    ascent: 0.8,
    descent: 0.2,
    line_gap: 0.0,
    x_height: 0.8,
    zero_advance: Some(1.0),
    cap_height: 0.8,
    underline_offset: 0.1,
    underline_thickness: 0.05,
    strikeout_offset: 0.3,
    strikeout_thickness: 0.05,
};

/// The fixed text system. One set of square glyphs, with an optional
/// second instance for generic serif line metrics. Every weight and
/// style draws alike. A glyph's id is its cluster's first code point.
#[derive(Clone, Debug)]
pub struct FixedTextSystem {
    face: FaceInfo,
    serif: Option<FaceInfo>,
}

impl FixedTextSystem {
    pub const FAMILY: &'static str = "Liminal Fixed";

    pub fn new() -> FixedTextSystem {
        FixedTextSystem {
            serif: None,
            face: FaceInfo {
                id: FontId(0),
                family: Self::FAMILY.to_string(),
                postscript_name: "LiminalFixed".to_string(),
                weight: 400,
                style: FontStyle::Normal,
                stretch: 100.0,
                monospaced: true,
                face_index: 0,
                // the face's identity names what it is, not the repository, so a rename keeps it
                fingerprint: fingerprint(b"liminal fixed face: 1em squares, ascent 0.8em, version 1"),
                source: FaceSource::Builtin("fixed".to_string()),
                variations: Vec::new(),
                synthesis: FontSynthesis::default(),
            },
        }
    }

    /// Keep the square glyphs and advances, but give the generic serif
    /// fallback a 14px ascent and 4px descent at the default 16px size.
    /// This keeps the normal line and baseline on whole pixels at that
    /// size. Named faces (including Ahem) retain
    /// the unspaced em square. Both instances share the same glyph data.
    pub fn with_serif_leading() -> Self {
        let mut fixed = Self::new();
        fixed.serif = Some(FaceInfo {
            id: FontId(1),
            ..fixed.face.clone()
        });
        fixed
    }

    fn select(&self, query: &FontQuery) -> FontId {
        FontId(u32::from(
            self.serif.is_some() && matches!(query.families.first(), Some(crate::Family::Serif)),
        ))
    }
}

impl Default for FixedTextSystem {
    fn default() -> Self {
        Self::new()
    }
}

/// Characters drawn blank.
fn is_blank(c: char) -> bool {
    c.is_whitespace()
}

/// Characters with no advance: controls and the common default-ignorables.
fn is_zero_width(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
        )
}

impl TextSystem for FixedTextSystem {
    fn match_font(&mut self, query: &FontQuery) -> Option<FontId> {
        Some(self.select(query))
    }

    fn face(&self, font: FontId) -> Option<&FaceInfo> {
        match font.0 {
            0 => Some(&self.face),
            1 => self.serif.as_ref(),
            _ => None,
        }
    }

    fn metrics(&mut self, font: FontId) -> Option<FontMetrics> {
        self.face(font)?;
        Some(if font == FontId(1) {
            FontMetrics {
                ascent: 14. / 16.,
                descent: 4. / 16.,
                ..METRICS
            }
        } else {
            METRICS
        })
    }

    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun {
        let size = if request.size.is_finite() {
            request.size.max(0.0)
        } else {
            0.0
        };
        let mut clusters: Vec<(usize, &str)> = request.text.grapheme_indices(true).collect();
        if request.direction == Direction::Rtl {
            clusters.reverse();
        }
        let font = self.select(request.font);
        let metrics = self.metrics(font).unwrap();
        let mut glyphs = Vec::with_capacity(clusters.len());
        let mut x = 0.0;
        for (offset, cluster) in clusters {
            let Some(first) = cluster.chars().next() else {
                continue;
            };
            let advance = if is_zero_width(first) {
                0.0
            } else {
                size + request.letter_spacing
            };
            glyphs.push(ShapedGlyph {
                font,
                glyph_id: first as u32,
                cluster: offset as u32,
                x,
                y: 0.0,
                advance,
            });
            x += advance;
        }
        ShapedRun {
            glyphs,
            width: x,
            ascent: metrics.ascent * size,
            descent: metrics.descent * size,
            direction: request.direction,
        }
    }

    fn add_font_data(&mut self, _data: Vec<u8>) -> Vec<FontId> {
        // it holds no font files: a web font still draws as boxes
        Vec::new()
    }

    fn instance(&mut self, font: FontId, _variations: &[FontVariation], _synthesis: FontSynthesis) -> Option<FontId> {
        // boxes have no instances
        self.face(font).map(|_| font)
    }
}

impl GlyphRasterizer for FixedTextSystem {
    fn rasterize(&mut self, font: FontId, glyph_id: u32, size: f32, _subpixel: (f32, f32)) -> Option<GlyphImage> {
        let c = char::from_u32(glyph_id)?;
        if self.face(font).is_none() || is_blank(c) || is_zero_width(c) || !size.is_finite() {
            return None;
        }
        let side = size.round().max(0.0) as u32;
        if side == 0 {
            return None;
        }
        Some(GlyphImage {
            left: 0,
            top: (METRICS.ascent * size).round() as i32,
            width: side,
            height: side,
            content: GlyphContent::Mask(vec![255; (side * side) as usize]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(text: &str, direction: Direction) -> ShapedRun {
        let query = FontQuery::default();
        FixedTextSystem::new().shape(&ShapeRequest {
            text,
            font: &query,
            size: 10.0,
            direction,
            script: None,
            language: None,
            features: &[],
            letter_spacing: 0.0,
        })
    }

    #[test]
    fn every_cluster_is_one_em() {
        let run = shape("ab e\u{301}", Direction::Ltr);
        assert_eq!(run.glyphs.len(), 4);
        assert_eq!(run.width, 40.0);
        assert_eq!((run.ascent, run.descent), (8.0, 2.0));
        assert_eq!(run.glyphs[3].cluster, 3);
        assert_eq!(run.glyphs[3].x, 30.0);
        assert_eq!(run.glyphs[1].glyph_id, 'b' as u32);
        assert_eq!(shape("a\u{200b}b", Direction::Ltr).width, 20.0);
    }

    #[test]
    fn right_to_left_runs_are_in_visual_order() {
        let run = shape("ab", Direction::Rtl);
        assert_eq!(run.glyphs[0].glyph_id, 'b' as u32);
        assert_eq!(run.glyphs[0].x, 0.0);
        assert_eq!(run.glyphs[1].cluster, 0);
    }

    #[test]
    fn glyphs_are_boxes_and_spaces_are_blank() {
        let mut fixed = FixedTextSystem::new();
        let image = fixed.rasterize(FontId(0), 'X' as u32, 10.0, (0.0, 0.0)).unwrap();
        assert_eq!((image.left, image.top, image.width, image.height), (0, 8, 10, 10));
        assert!(fixed.rasterize(FontId(0), ' ' as u32, 10.0, (0.0, 0.0)).is_none());
        assert_eq!(fixed.metrics(FontId(0)).unwrap().ascent, 0.8);
        assert!(fixed.face(FontId(1)).is_none());
    }
}
