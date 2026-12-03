//! The text system over cosmic-text 0.19, the version Xiu draws with (through glyphon 0.12),
//! so one font stack serves both: fontdb holds the faces and matches them, harfrust shapes
//! (with cosmic-text's font fallback), skrifa reads metrics and swash rasterizes.
//!
//! What cosmic-text cannot take is bridged here and listed in GAPS.md: it takes one family
//! per run (the CSS list is matched here first), finds a paragraph's direction from its text
//! (the run is prefixed with a directional mark), and takes no script or language per run.

use std::collections::HashMap;
use std::sync::Arc;

use cosmic_text::{
    Attrs, AttrsList, CacheKey, CacheKeyFlags, FeatureTag, FontFeatures, FontSystem, Hinting, ShapeLine, Shaping,
    SwashCache, SwashContent, Wrap, fontdb,
};

use crate::{
    Direction, FaceInfo, FaceSource, Family, FontId, FontMetrics, FontQuery, FontStyle, GlyphContent, GlyphImage,
    GlyphRasterizer, ShapeRequest, ShapedGlyph, ShapedRun, TextSystem, fingerprint,
};

/// The families tried, in order, for each CSS generic family: the first one installed is
/// used (Windows' names first, then the common Linux ones).
const SERIF: &[&str] = &[
    "Times New Roman",
    "DejaVu Serif",
    "Liberation Serif",
    "Noto Serif",
    "Times",
];
const SANS_SERIF: &[&str] = &[
    "Arial",
    "Liberation Sans",
    "DejaVu Sans",
    "Noto Sans",
    "Helvetica",
    "Open Sans",
];
const MONOSPACE: &[&str] = &[
    "Consolas",
    "Courier New",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
];
const CURSIVE: &[&str] = &["Comic Sans MS", "URW Chancery L", "Apple Chancery"];
const FANTASY: &[&str] = &["Impact", "Papyrus"];
const SYSTEM_UI: &[&str] = &["Segoe UI", "Cantarell", "Ubuntu", "Noto Sans", "DejaVu Sans"];

/// The text system over cosmic-text.
pub struct CosmicTextSystem {
    fonts: FontSystem,
    swash: SwashCache,
    /// Our face table: the faces matched or used so far.
    faces: Vec<FaceInfo>,
    db_ids: Vec<fontdb::ID>,
    by_db_id: HashMap<fontdb::ID, FontId>,
    /// Lower-cased family name to the database's spelling: CSS compares family names
    /// without ASCII case, fontdb with it.
    family_names: HashMap<String, String>,
    system_ui: Option<String>,
}

impl std::fmt::Debug for CosmicTextSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CosmicTextSystem")
            .field("database_faces", &self.fonts.db().len())
            .field("faces", &self.faces)
            .finish_non_exhaustive()
    }
}

impl CosmicTextSystem {
    /// The operating system's fonts. Loading them takes a while (up to a second in a release
    /// build): make one and keep it.
    pub fn with_system_fonts() -> CosmicTextSystem {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Self::from_database(db)
    }

    /// Only the fonts given (font files' bytes): what the browser build has, and what tests
    /// use for results that do not depend on the machine.
    pub fn with_fonts(fonts: impl IntoIterator<Item = Vec<u8>>) -> CosmicTextSystem {
        let mut db = fontdb::Database::new();
        for data in fonts {
            db.load_font_data(data);
        }
        Self::from_database(db)
    }

    fn from_database(db: fontdb::Database) -> CosmicTextSystem {
        let mut system = CosmicTextSystem {
            fonts: FontSystem::new_with_locale_and_db("en-US".to_string(), db),
            swash: SwashCache::new(),
            faces: Vec::new(),
            db_ids: Vec::new(),
            by_db_id: HashMap::new(),
            family_names: HashMap::new(),
            system_ui: None,
        };
        system.database_changed();
        system
    }

    /// The number of faces in the font database.
    pub fn database_len(&self) -> usize {
        self.fonts.db().len()
    }

    /// Re-reads the family names and picks the generic families after the database changed.
    fn database_changed(&mut self) {
        self.family_names.clear();
        for face in self.fonts.db().faces() {
            for (name, _) in &face.families {
                self.family_names
                    .entry(name.to_ascii_lowercase())
                    .or_insert_with(|| name.clone());
            }
        }
        // a database with no family of a generic's list falls back to its first family
        let any = self
            .fonts
            .db()
            .faces()
            .next()
            .and_then(|f| f.families.first())
            .map(|(n, _)| n.clone());
        let pick = |names: &[&str]| -> Option<String> {
            names
                .iter()
                .find_map(|n| self.family_names.get(&n.to_ascii_lowercase()).cloned())
                .or_else(|| any.clone())
        };
        let (serif, sans, mono, cursive, fantasy) = (
            pick(SERIF),
            pick(SANS_SERIF),
            pick(MONOSPACE),
            pick(CURSIVE),
            pick(FANTASY),
        );
        self.system_ui = pick(SYSTEM_UI);
        let db = self.fonts.db_mut();
        if let Some(name) = serif {
            db.set_serif_family(name);
        }
        if let Some(name) = sans {
            db.set_sans_serif_family(name);
        }
        if let Some(name) = mono {
            db.set_monospace_family(name);
        }
        if let Some(name) = cursive {
            db.set_cursive_family(name);
        }
        if let Some(name) = fantasy {
            db.set_fantasy_family(name);
        }
    }

    /// Our id for a database face, adding it to the face table the first time.
    fn font_id(&mut self, id: fontdb::ID) -> Option<FontId> {
        if let Some(&font) = self.by_db_id.get(&id) {
            return Some(font);
        }
        let db = self.fonts.db();
        let face = db.face(id)?;
        let font = FontId(u32::try_from(self.faces.len()).ok()?);
        let info = FaceInfo {
            id: font,
            family: face.families.first().map(|(n, _)| n.clone()).unwrap_or_default(),
            postscript_name: face.post_script_name.clone(),
            weight: face.weight.0,
            style: match face.style {
                fontdb::Style::Normal => FontStyle::Normal,
                fontdb::Style::Italic => FontStyle::Italic,
                fontdb::Style::Oblique => FontStyle::Oblique,
            },
            stretch: stretch_percentage(face.stretch),
            monospaced: face.monospaced,
            face_index: face.index,
            fingerprint: db.with_face_data(id, |data, _| fingerprint(data)).unwrap_or(0),
            source: match face.source {
                fontdb::Source::Binary(_) => FaceSource::Data,
                #[allow(unreachable_patterns)]
                _ => FaceSource::System,
            },
        };
        self.faces.push(info);
        self.db_ids.push(id);
        self.by_db_id.insert(id, font);
        Some(font)
    }

    fn db_id(&self, font: FontId) -> Option<fontdb::ID> {
        self.db_ids.get(font.0 as usize).copied()
    }
}

fn stretch_percentage(stretch: fontdb::Stretch) -> f32 {
    use fontdb::Stretch as S;
    match stretch {
        S::UltraCondensed => 50.0,
        S::ExtraCondensed => 62.5,
        S::Condensed => 75.0,
        S::SemiCondensed => 87.5,
        S::Normal => 100.0,
        S::SemiExpanded => 112.5,
        S::Expanded => 125.0,
        S::ExtraExpanded => 150.0,
        S::UltraExpanded => 200.0,
    }
}

fn stretch_keyword(percentage: f32) -> fontdb::Stretch {
    use fontdb::Stretch as S;
    match percentage {
        p if p <= 56.25 => S::UltraCondensed,
        p if p <= 68.75 => S::ExtraCondensed,
        p if p <= 81.25 => S::Condensed,
        p if p <= 93.75 => S::SemiCondensed,
        p if p <= 106.25 => S::Normal,
        p if p <= 118.75 => S::SemiExpanded,
        p if p <= 137.5 => S::Expanded,
        p if p <= 175.0 => S::ExtraExpanded,
        _ => S::UltraExpanded,
    }
}

fn style_of(style: FontStyle) -> fontdb::Style {
    match style {
        FontStyle::Normal => fontdb::Style::Normal,
        FontStyle::Italic => fontdb::Style::Italic,
        FontStyle::Oblique => fontdb::Style::Oblique,
    }
}

/// A paragraph separator (bidi class B) swapped for a character of the same UTF-8 length,
/// so that byte offsets hold and cosmic-text sees one paragraph.
fn without_paragraph_separators(c: char) -> char {
    match c {
        '\n' | '\r' | '\u{1c}'..='\u{1e}' => ' ',
        '\u{85}' => '\u{a0}',
        '\u{2029}' => '\u{2028}',
        c => c,
    }
}

impl TextSystem for CosmicTextSystem {
    fn match_font(&mut self, query: &FontQuery) -> Option<FontId> {
        let weight = fontdb::Weight(query.weight.clamp(1, 1000));
        let style = style_of(query.style);
        let stretch = stretch_keyword(query.stretch);
        let fallback = [Family::Serif, Family::SansSerif];
        for family in query.families.iter().chain(&fallback) {
            let name;
            let family = match family {
                Family::Named(n) => match self.family_names.get(&n.to_ascii_lowercase()) {
                    Some(found) => {
                        name = found.clone();
                        fontdb::Family::Name(&name)
                    }
                    None => continue,
                },
                Family::Serif => fontdb::Family::Serif,
                Family::SansSerif => fontdb::Family::SansSerif,
                Family::Monospace => fontdb::Family::Monospace,
                Family::Cursive => fontdb::Family::Cursive,
                Family::Fantasy => fontdb::Family::Fantasy,
                Family::SystemUi => match &self.system_ui {
                    Some(found) => {
                        name = found.clone();
                        fontdb::Family::Name(&name)
                    }
                    None => continue,
                },
            };
            let found = self.fonts.db().query(&fontdb::Query {
                families: &[family],
                weight,
                stretch,
                style,
            });
            if let Some(id) = found {
                return self.font_id(id);
            }
        }
        let any = self.fonts.db().faces().next()?.id;
        self.font_id(any)
    }

    fn face(&self, font: FontId) -> Option<&FaceInfo> {
        self.faces.get(font.0 as usize)
    }

    fn metrics(&mut self, font: FontId) -> Option<FontMetrics> {
        let id = self.db_id(font)?;
        let weight = fontdb::Weight(self.faces[font.0 as usize].weight);
        let loaded = self.fonts.get_font(id, weight)?;
        let m = loaded.metrics();
        let upem = f32::from(m.units_per_em);
        if upem <= 0.0 {
            return None;
        }
        let ascent = m.ascent / upem;
        let descent = -m.descent / upem;
        let x_height = m.x_height.map_or(0.5, |v| v / upem);
        let underline = m.underline.map(|d| (-d.offset / upem, d.thickness / upem));
        let strikeout = m.strikeout.map(|d| (d.offset / upem, d.thickness / upem));
        Some(FontMetrics {
            ascent,
            descent,
            line_gap: m.leading / upem,
            x_height,
            cap_height: m.cap_height.map_or(ascent * 0.9, |v| v / upem),
            underline_offset: underline.map_or(0.1, |u| u.0),
            underline_thickness: underline.map_or(0.05, |u| u.1),
            strikeout_offset: strikeout.map_or(x_height / 2.0 + 0.025, |s| s.0),
            strikeout_thickness: strikeout.map_or(0.05, |s| s.1),
        })
    }

    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun {
        let mut run = ShapedRun {
            direction: request.direction,
            ..ShapedRun::default()
        };
        if request.text.is_empty() || !request.size.is_finite() || request.size <= 0.0 {
            return run;
        }
        let Some(primary) = self.match_font(request.font) else {
            return run;
        };
        let family = self.faces[primary.0 as usize].family.clone();
        // cosmic-text finds a paragraph's direction from its first strong character: a mark
        // of the direction asked comes first, and its glyphs are dropped below
        let mark = match request.direction {
            Direction::Ltr => '\u{200e}',
            Direction::Rtl => '\u{200f}',
        };
        let prefix = mark.len_utf8();
        let mut text = String::with_capacity(request.text.len() + prefix);
        text.push(mark);
        text.extend(request.text.chars().map(without_paragraph_separators));
        let mut features = FontFeatures::new();
        for feature in request.features {
            features.set(FeatureTag::new(&feature.tag), feature.value);
        }
        let mut attrs = Attrs::new()
            .family(fontdb::Family::Name(&family))
            .weight(fontdb::Weight(request.font.weight.clamp(1, 1000)))
            .style(style_of(request.font.style))
            .stretch(stretch_keyword(request.font.stretch))
            .font_features(features);
        if request.letter_spacing != 0.0 {
            attrs = attrs.letter_spacing(request.letter_spacing / request.size);
        }
        let line = ShapeLine::new(&mut self.fonts, &text, &AttrsList::new(&attrs), Shaping::Advanced, 8);
        let lines = line.layout(request.size, None, Wrap::None, None, None, Hinting::Disabled);
        let Some(line) = lines.into_iter().next() else {
            return run;
        };
        let kept: Vec<_> = line.glyphs.iter().filter(|g| g.end > prefix).collect();
        let dropped: f32 = line.glyphs.iter().filter(|g| g.end <= prefix).map(|g| g.w).sum();
        let shift = kept.iter().map(|g| g.x).fold(f32::INFINITY, f32::min);
        let shift = if shift.is_finite() { shift } else { 0.0 };
        for g in kept {
            let Some(font) = self.font_id(g.font_id) else {
                continue;
            };
            run.glyphs.push(ShapedGlyph {
                font,
                glyph_id: u32::from(g.glyph_id),
                cluster: g.start.saturating_sub(prefix) as u32,
                x: g.x - shift + g.font_size * g.x_offset,
                y: g.y - g.font_size * g.y_offset,
                advance: g.w,
            });
        }
        run.width = (line.w - dropped).max(0.0);
        run.ascent = line.max_ascent;
        run.descent = line.max_descent;
        run
    }

    fn add_font_data(&mut self, data: Vec<u8>) -> Vec<FontId> {
        let ids = self
            .fonts
            .db_mut()
            .load_font_source(fontdb::Source::Binary(Arc::new(data)));
        self.database_changed();
        ids.into_iter().filter_map(|id| self.font_id(id)).collect()
    }
}

impl GlyphRasterizer for CosmicTextSystem {
    fn rasterize(&mut self, font: FontId, glyph_id: u32, size: f32, subpixel: (f32, f32)) -> Option<GlyphImage> {
        let id = self.db_id(font)?;
        let glyph = u16::try_from(glyph_id).ok()?;
        if !size.is_finite() || size <= 0.0 {
            return None;
        }
        let weight = fontdb::Weight(self.faces[font.0 as usize].weight);
        let (key, _, _) = CacheKey::new(id, glyph, size, subpixel, weight, CacheKeyFlags::empty());
        let image = self.swash.get_image_uncached(&mut self.fonts, key)?;
        let (width, height) = (image.placement.width, image.placement.height);
        if width == 0 || height == 0 {
            return None;
        }
        let content = match image.content {
            SwashContent::Mask => GlyphContent::Mask(image.data),
            SwashContent::Color => GlyphContent::Color(image.data),
            // one coverage value per pixel from the subpixel mask's green channel
            SwashContent::SubpixelMask => GlyphContent::Mask(image.data.iter().skip(1).step_by(4).copied().collect()),
        };
        Some(GlyphImage {
            left: image.placement.left,
            top: image.placement.top,
            width,
            height,
            content,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_database_matches_nothing_and_shapes_nothing() {
        let mut text = CosmicTextSystem::with_fonts(Vec::new());
        assert_eq!(text.database_len(), 0);
        assert_eq!(text.match_font(&FontQuery::default()), None);
        let query = FontQuery::default();
        let run = text.shape(&ShapeRequest {
            text: "abc",
            font: &query,
            size: 16.0,
            direction: Direction::Ltr,
            script: None,
            language: None,
            features: &[],
            letter_spacing: 0.0,
        });
        assert!(run.glyphs.is_empty());
        assert_eq!(text.add_font_data(b"not a font".to_vec()), Vec::new());
    }

    #[test]
    fn stretch_round_trips() {
        for p in [50.0, 62.5, 75.0, 87.5, 100.0, 112.5, 125.0, 150.0, 200.0] {
            assert_eq!(stretch_percentage(stretch_keyword(p)), p);
        }
    }

    /// Shapes with the machine's fonts when it has any; checks only what holds for every
    /// font (CI's Ubuntu has DejaVu, Windows has Arial).
    #[test]
    fn the_systems_fonts_shape_a_line() {
        let mut text = CosmicTextSystem::with_system_fonts();
        let query = FontQuery {
            families: vec![Family::SansSerif],
            ..FontQuery::default()
        };
        let Some(font) = text.match_font(&query) else {
            return;
        };
        let face = text.face(font).unwrap().clone();
        assert_ne!(face.fingerprint, 0);
        let metrics = text.metrics(font).unwrap();
        assert!(metrics.ascent > 0.0 && metrics.descent >= 0.0);
        let request = ShapeRequest {
            text: "Hello world",
            font: &query,
            size: 20.0,
            direction: Direction::Ltr,
            script: None,
            language: None,
            features: &[],
            letter_spacing: 0.0,
        };
        let run = text.shape(&request);
        assert_eq!(run.glyphs.len(), 11);
        assert_eq!(run.glyphs[0].x, 0.0);
        assert_eq!(run.glyphs[0].cluster, 0);
        assert_eq!(run.glyphs[10].cluster, 10);
        assert!(run.glyphs.windows(2).all(|w| w[0].x < w[1].x));
        assert!(run.width > 50.0 && run.width < 220.0);
        let spaced = text.shape(&ShapeRequest {
            letter_spacing: 2.0,
            ..request.clone()
        });
        assert!((spaced.width - run.width - 22.0).abs() < 0.5);
        let rtl = text.shape(&ShapeRequest {
            direction: Direction::Rtl,
            ..request
        });
        assert_eq!(rtl.direction, Direction::Rtl);
        assert_eq!(rtl.glyphs.len(), 11);
        let h = run.glyphs[0];
        let image = text.rasterize(h.font, h.glyph_id, 20.0, (0.0, 0.0)).unwrap();
        assert!(image.width > 0 && image.top > 0);
    }
}
