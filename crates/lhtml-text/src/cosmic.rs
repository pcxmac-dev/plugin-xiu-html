//! The text system over cosmic-text 0.19, the version Xiu draws with (through glyphon 0.12),
//! so one font stack serves both: fontdb holds the faces and matches them, harfrust shapes
//! (with cosmic-text's font fallback), skrifa reads metrics, and swash (cosmic-text's own)
//! rasterizes.
//!
//! What cosmic-text cannot take is bridged here and listed in GAPS.md: it takes one family
//! per run (the CSS list is matched here first), finds a paragraph's direction from its text
//! (the run is prefixed with a directional mark), and takes no script or language per run.
//! It shapes a variable face at the weight asked and fakes italic with a flag of its glyph
//! cache; both reach our glyphs as the instance they name ([`FaceInfo::variations`] and
//! [`FaceInfo::synthesis`]), and glyphs are rasterized here with swash directly, since
//! cosmic-text's glyph cache cannot embolden.

use std::collections::HashMap;
use std::sync::Arc;

use cosmic_text::skrifa::prelude::{FontRef, MetadataProvider, Size, Tag};
use cosmic_text::skrifa::raw::TableProvider;
use cosmic_text::{
    Attrs, AttrsList, CacheKeyFlags, FeatureTag, FontFeatures, FontSystem, Hinting, ShapeLine, Shaping, Wrap, fontdb,
};
use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform, Vector};

use crate::{
    Direction, FaceInfo, FaceSource, Family, FontId, FontMetrics, FontQuery, FontStyle, FontSynthesis, FontVariation,
    GlyphContent, GlyphImage, GlyphRasterizer, ShapeRequest, ShapedGlyph, ShapedRun, TextSystem, fingerprint,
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

/// A face of the database as read once: what every instance of it shares.
#[derive(Clone, Debug)]
struct BaseFace {
    /// The face's names, weight, style, stretch, index, fingerprint and source (`id`,
    /// `variations` and `synthesis` are the instance's).
    info: FaceInfo,
    /// Supported design axes in the font's order, including their usable ranges.
    axes: Arc<[AxisRange]>,
}

#[derive(Clone, Copy, Debug)]
struct AxisRange {
    tag: [u8; 4],
    min: f32,
    max: f32,
}

/// An instance's identity: its face, its variations and its synthesis (floats as bits).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct InstanceKey {
    face: fontdb::ID,
    variations: Vec<([u8; 4], u32)>,
    bold: bool,
    oblique: u32,
}

/// The text system over cosmic-text.
pub struct CosmicTextSystem {
    fonts: FontSystem,
    scale: ScaleContext,
    /// Our face table: the instances matched, shaped or asked for so far.
    faces: Vec<FaceInfo>,
    db_ids: Vec<fontdb::ID>,
    /// Font-relative units and line metrics are independent of size for a given instance.
    metrics: HashMap<FontId, FontMetrics>,
    instances: HashMap<InstanceKey, FontId>,
    bases: HashMap<fontdb::ID, BaseFace>,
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
            scale: ScaleContext::new(),
            faces: Vec::new(),
            db_ids: Vec::new(),
            metrics: HashMap::new(),
            instances: HashMap::new(),
            bases: HashMap::new(),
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

    /// The bytes of the font file an instance's face is in (its whole collection, for a
    /// face in one): what a drawer without the face would be handed, found by its
    /// fingerprint.
    pub fn font_file(&self, font: FontId) -> Option<Vec<u8>> {
        let id = self.db_id(font)?;
        self.fonts.db().with_face_data(id, |data, _| data.to_vec())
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

    /// A database face as read once, including its variation axis ranges.
    fn base_face(&mut self, id: fontdb::ID) -> Option<BaseFace> {
        if let Some(base) = self.bases.get(&id) {
            return Some(base.clone());
        }
        let db = self.fonts.db();
        let face = db.face(id)?;
        let (fingerprint, axes) = db
            .with_face_data(id, |data, index| {
                let axes = swash::FontRef::from_index(data, index as usize)
                    .into_iter()
                    .flat_map(|font| font.variations())
                    .filter(|axis| axis.min_value() <= axis.max_value())
                    .map(|axis| AxisRange {
                        tag: axis.tag().to_be_bytes(),
                        min: axis.min_value(),
                        max: axis.max_value(),
                    })
                    .collect();
                (fingerprint(data), axes)
            })
            .unwrap_or_default();
        let info = FaceInfo {
            id: FontId(u32::MAX),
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
            fingerprint,
            source: match face.source {
                fontdb::Source::Binary(_) => FaceSource::Data,
                #[allow(unreachable_patterns)]
                _ => FaceSource::System,
            },
            variations: Vec::new(),
            synthesis: FontSynthesis::default(),
        };
        let base = BaseFace { info, axes };
        self.bases.insert(id, base.clone());
        Some(base)
    }

    /// The chosen face at its supported coordinates and with the requested synthesis.
    /// Explicit axis values override weight and optical size. `fake_italic` comes from
    /// cosmic-text for a shaped glyph.
    fn instance_at(&mut self, id: fontdb::ID, query: &FontQuery, fake_italic: Option<bool>) -> Option<FontId> {
        let base = self.base_face(id)?;
        let weight = query.weight.clamp(1, 1000);
        let mut variations = Vec::new();
        let mut heaviest = base.info.weight;
        for axis in base.axes.iter() {
            let automatic = match axis.tag {
                FontVariation::WGHT => {
                    heaviest = axis.max.clamp(0.0, 1000.0) as u16;
                    Some(f32::from(weight))
                }
                FontVariation::OPSZ => query.optical_size,
                _ => None,
            };
            if let Some(value) = query
                .variations
                .get(&axis.tag)
                .copied()
                .or(automatic)
                .filter(|v| v.is_finite())
            {
                variations.push(FontVariation::new(axis.tag, value.clamp(axis.min, axis.max)));
            }
        }
        let mut synthesis = FontSynthesis::for_request(weight, query.style, heaviest, base.info.style);
        if let Some(fake) = fake_italic {
            synthesis.oblique_degrees = if fake { FontSynthesis::OBLIQUE_DEGREES } else { 0.0 };
        }
        self.instance_of(id, base, variations, synthesis)
    }

    /// The face table's entry for an instance, added the first time.
    fn instance_of(
        &mut self,
        id: fontdb::ID,
        base: BaseFace,
        variations: Vec<FontVariation>,
        synthesis: FontSynthesis,
    ) -> Option<FontId> {
        let key = InstanceKey {
            face: id,
            variations: variations.iter().map(|v| (v.tag, v.value.to_bits())).collect(),
            bold: synthesis.bold,
            oblique: synthesis.oblique_degrees.to_bits(),
        };
        if let Some(&font) = self.instances.get(&key) {
            return Some(font);
        }
        let font = FontId(u32::try_from(self.faces.len()).ok()?);
        let mut info = base.info;
        info.id = font;
        info.variations = variations;
        info.synthesis = synthesis;
        self.faces.push(info);
        self.db_ids.push(id);
        self.instances.insert(key, font);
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

/// The weight an instance is at: its `wght`, or the face's own.
fn instance_weight(info: &FaceInfo) -> u16 {
    info.variations
        .iter()
        .find(|v| v.tag == FontVariation::WGHT)
        .map_or(info.weight, |v| v.value.round().clamp(1.0, 1000.0) as u16)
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
                return self.instance_at(id, query, None);
            }
        }
        let any = self.fonts.db().faces().next()?.id;
        self.instance_at(any, query, None)
    }

    fn face(&self, font: FontId) -> Option<&FaceInfo> {
        self.faces.get(font.0 as usize)
    }

    fn metrics(&mut self, font: FontId) -> Option<FontMetrics> {
        if let Some(cached) = self.metrics.get(&font) {
            return Some(*cached);
        }
        let id = self.db_id(font)?;
        let info = &self.faces[font.0 as usize];
        let loaded = self.fonts.get_font(id, fontdb::Weight(instance_weight(info)))?;
        let face = FontRef::from_index(loaded.data(), info.face_index).ok()?;
        let location = face
            .axes()
            .location(info.variations.iter().map(|v| (Tag::new(&v.tag), v.value)));
        let m = face.metrics(Size::unscaled(), &location);
        let upem = f32::from(m.units_per_em);
        if upem <= 0.0 {
            return None;
        }
        let ascent = m.ascent / upem;
        let descent = -m.descent / upem;
        let charmap = face.charmap();
        let glyphs = face.glyph_metrics(Size::unscaled(), &location);
        let x_height = m
            .x_height
            .filter(|&v| v > 0.0)
            .or_else(|| glyphs.bounds(charmap.map('x')?).map(|b| b.y_max).filter(|&v| v > 0.0))
            .map_or(0.5, |v| v / upem);
        // An absent hmtx reads as zero in skrifa. A real zero-width glyph is valid.
        let zero_advance = face
            .hmtx()
            .ok()
            .filter(|t| !t.h_metrics().is_empty())
            .and_then(|_| glyphs.advance_width(charmap.map('0')?))
            .map(|v| v / upem);
        let underline = m.underline.map(|d| (-d.offset / upem, d.thickness / upem));
        let strikeout = m.strikeout.map(|d| (d.offset / upem, d.thickness / upem));
        let metrics = FontMetrics {
            ascent,
            descent,
            line_gap: m.leading / upem,
            x_height,
            zero_advance,
            cap_height: m.cap_height.map_or(ascent * 0.9, |v| v / upem),
            underline_offset: underline.map_or(0.1, |u| u.0),
            underline_thickness: underline.map_or(0.05, |u| u.1),
            strikeout_offset: strikeout.map_or(x_height / 2.0 + 0.025, |s| s.0),
            strikeout_thickness: strikeout.map_or(0.05, |s| s.1),
        };
        self.metrics.insert(font, metrics);
        Some(metrics)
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
        let face = &self.faces[primary.0 as usize];
        let family = face.family.clone();
        let mut shaping_weight = fontdb::Weight(request.font.weight.clamp(1, 1000));
        // Attrs uses the same integer for face selection and the weight axis. Pass an
        // explicit coordinate only when doing so preserves the CSS-matched face.
        if request.font.variations.contains_key(&FontVariation::WGHT)
            && face.variations.iter().any(|v| v.tag == FontVariation::WGHT)
        {
            let weight = fontdb::Weight(instance_weight(face));
            let selected = self.fonts.db().query(&fontdb::Query {
                families: &[fontdb::Family::Name(&family)],
                weight,
                style: style_of(request.font.style),
                stretch: stretch_keyword(request.font.stretch),
            });
            if selected == self.db_id(primary) {
                shaping_weight = weight;
            }
        }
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
            .weight(shaping_weight)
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
        // Apply the run's query separately to each fallback face and synthesis.
        let mut instances: HashMap<(fontdb::ID, bool), Option<FontId>> = HashMap::new();
        for g in kept {
            let fake_italic = g.cache_key_flags.contains(CacheKeyFlags::FAKE_ITALIC);
            let key = (g.font_id, fake_italic);
            let font = match instances.get(&key) {
                Some(font) => *font,
                None => {
                    let font = self.instance_at(g.font_id, request.font, Some(fake_italic));
                    instances.insert(key, font);
                    font
                }
            };
            let Some(font) = font else {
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
        // each face at its own weight and style: nothing synthesized
        ids.into_iter()
            .filter_map(|id| {
                let face = self.fonts.db().face(id)?;
                let style = match face.style {
                    fontdb::Style::Normal => FontStyle::Normal,
                    fontdb::Style::Italic => FontStyle::Italic,
                    fontdb::Style::Oblique => FontStyle::Oblique,
                };
                let weight = face.weight.0;
                self.instance_at(
                    id,
                    &FontQuery {
                        weight,
                        style,
                        ..Default::default()
                    },
                    None,
                )
            })
            .collect()
    }

    fn instance(&mut self, font: FontId, variations: &[FontVariation], synthesis: FontSynthesis) -> Option<FontId> {
        let id = self.db_id(font)?;
        let base = self.base_face(id)?;
        let variations = variations.iter().filter(|v| v.value.is_finite()).copied().collect();
        let oblique = synthesis.oblique_degrees;
        let synthesis = FontSynthesis {
            bold: synthesis.bold,
            oblique_degrees: if oblique.is_finite() {
                oblique.clamp(-89.0, 89.0)
            } else {
                0.0
            },
        };
        self.instance_of(id, base, variations, synthesis)
    }
}

impl GlyphRasterizer for CosmicTextSystem {
    /// With swash, as cosmic-text's glyph cache does (hinted, a colour outline or bitmap
    /// first), and also the instance's variations, its oblique skew and its emboldening:
    /// thicker by `size / 24` in all (swash moves each side out by its strength, `size / 48`,
    /// as FreeType's synthetic bold does).
    fn rasterize(&mut self, font: FontId, glyph_id: u32, size: f32, subpixel: (f32, f32)) -> Option<GlyphImage> {
        let id = self.db_id(font)?;
        let glyph = u16::try_from(glyph_id).ok()?;
        if !size.is_finite() || size <= 0.0 {
            return None;
        }
        let info = &self.faces[font.0 as usize];
        let (weight, variations, synthesis) = (instance_weight(info), info.variations.clone(), info.synthesis);
        let loaded = self.fonts.get_font(id, fontdb::Weight(weight))?;
        let face = loaded.as_swash();
        let coords: Vec<i16> = face
            .variations()
            .normalized_coords(variations.iter().map(|v| (swash::Tag::from_be_bytes(v.tag), v.value)))
            .collect();
        let mut scaler = self
            .scale
            .builder(face)
            .size(size)
            .hint(true)
            .normalized_coords(&coords)
            .build();
        let skew = (synthesis.oblique_degrees != 0.0)
            .then(|| Transform::skew(Angle::from_degrees(synthesis.oblique_degrees), Angle::from_degrees(0.0)));
        let image = Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ])
        .format(Format::Alpha)
        .offset(Vector::new(subpixel.0, subpixel.1))
        .transform(skew)
        .embolden(if synthesis.bold { size / 48.0 } else { 0.0 })
        .render(&mut scaler, glyph)?;
        let (width, height) = (image.placement.width, image.placement.height);
        if width == 0 || height == 0 {
            return None;
        }
        let content = match image.content {
            Content::Mask => GlyphContent::Mask(image.data),
            Content::Color => GlyphContent::Color(image.data),
            // one coverage value per pixel from the subpixel mask's green channel
            Content::SubpixelMask => GlyphContent::Mask(image.data.iter().skip(1).step_by(4).copied().collect()),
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

    fn ink(image: &GlyphImage) -> u64 {
        match &image.content {
            GlyphContent::Mask(coverage) => coverage.iter().map(|&c| u64::from(c)).sum(),
            GlyphContent::Color(rgba) => rgba.chunks(4).map(|p| u64::from(p[3])).sum(),
        }
    }

    fn request<'a>(text: &'a str, font: &'a FontQuery) -> ShapeRequest<'a> {
        ShapeRequest {
            text,
            font,
            size: 40.0,
            direction: Direction::Ltr,
            script: None,
            language: None,
            features: &[],
            letter_spacing: 0.0,
        }
    }

    /// The machine's sans-serif face when it is static and upright regular (Arial on
    /// Windows, DejaVu Sans on Linux): its file's bytes and its family.
    fn a_static_regular_face() -> Option<(Vec<u8>, String)> {
        let mut system = CosmicTextSystem::with_system_fonts();
        let query = FontQuery {
            families: vec![Family::SansSerif],
            ..FontQuery::default()
        };
        let font = system.match_font(&query)?;
        let face = system.face(font)?.clone();
        if !face.variations.is_empty() || face.style != FontStyle::Normal || face.weight >= 600 {
            return None;
        }
        Some((system.font_file(font)?, face.family))
    }

    /// The review's case: Windows' variable Bahnschrift at 400 and 700 had one font table
    /// entry and the same glyph ids, and the 700 line was drawn at 400. Each weight is now an
    /// instance with its `wght`, drawn at it. (Here both lines measure the same: harfrust
    /// takes Bahnschrift's advances from `hmtx` at any weight.) Skipped where the face is not
    /// installed.
    #[test]
    fn a_variable_face_is_shaped_and_drawn_at_the_weight_asked() {
        let mut text = CosmicTextSystem::with_system_fonts();
        let query = |weight| FontQuery {
            families: vec![Family::Named("Bahnschrift".into())],
            weight,
            ..FontQuery::default()
        };
        let (regular_query, bold_query) = (query(400), query(700));
        let Some(font) = text.match_font(&regular_query) else {
            return;
        };
        let face = text.face(font).unwrap();
        if face.family != "Bahnschrift" || face.variations.is_empty() {
            return;
        }
        let regular = text.shape(&request("Hello world", &regular_query));
        let bold = text.shape(&request("Hello world", &bold_query));
        let (r, b) = (regular.glyphs[0], bold.glyphs[0]);
        assert_ne!(r.font, b.font);
        assert_eq!(r.glyph_id, b.glyph_id);
        let (r_face, b_face) = (text.face(r.font).unwrap().clone(), text.face(b.font).unwrap().clone());
        assert_eq!(r_face.variations, vec![FontVariation::new(FontVariation::WGHT, 400.0)]);
        assert_eq!(b_face.variations, vec![FontVariation::new(FontVariation::WGHT, 700.0)]);
        assert!(r_face.synthesis.is_none() && b_face.synthesis.is_none());
        assert_eq!(r_face.fingerprint, b_face.fingerprint);
        let r_image = text.rasterize(r.font, r.glyph_id, 40.0, (0.0, 0.0)).unwrap();
        let b_image = text.rasterize(b.font, b.glyph_id, 40.0, (0.0, 0.0)).unwrap();
        assert!(ink(&b_image) > ink(&r_image) * 11 / 10);
        // the metrics are the instance's
        assert!(text.metrics(b.font).is_some());
        // a drawer finds the instance again from the face and the entry's variations
        assert_eq!(
            text.instance(r.font, &b_face.variations, FontSynthesis::default()),
            Some(b.font)
        );
    }

    /// A database with one static upright regular face: bold and italic are synthesized,
    /// with the advances layout measured, and drawn thicker and skewed.
    #[test]
    fn a_face_without_bold_or_italic_is_synthesized() {
        let Some((data, family)) = a_static_regular_face() else {
            return;
        };
        let mut text = CosmicTextSystem::with_fonts(vec![data]);
        let regular_query = FontQuery {
            families: vec![Family::Named(family)],
            ..FontQuery::default()
        };
        let bold_query = FontQuery {
            weight: 700,
            ..regular_query.clone()
        };
        let italic_query = FontQuery {
            style: FontStyle::Italic,
            ..regular_query.clone()
        };
        let regular = text.shape(&request("H", &regular_query)).glyphs[0];
        let bold = text.shape(&request("H", &bold_query)).glyphs[0];
        let italic = text.shape(&request("H", &italic_query)).glyphs[0];
        let face = |text: &CosmicTextSystem, font| text.face(font).unwrap().clone();
        assert!(face(&text, regular.font).synthesis.is_none());
        let bold_face = face(&text, bold.font);
        if bold_face.weight < 600 {
            assert!(bold_face.synthesis.bold && bold_face.synthesis.oblique_degrees == 0.0);
            assert_eq!(bold.advance, regular.advance);
            let r = text
                .rasterize(regular.font, regular.glyph_id, 40.0, (0.0, 0.0))
                .unwrap();
            let b = text.rasterize(bold.font, bold.glyph_id, 40.0, (0.0, 0.0)).unwrap();
            assert!(ink(&b) > ink(&r) * 11 / 10);
            assert!(b.width > r.width);
        }
        let italic_face = face(&text, italic.font);
        if italic_face.style == FontStyle::Normal {
            assert_eq!(italic_face.synthesis.oblique_degrees, FontSynthesis::OBLIQUE_DEGREES);
            assert!(!italic_face.synthesis.bold);
            let r = text
                .rasterize(regular.font, regular.glyph_id, 40.0, (0.0, 0.0))
                .unwrap();
            let i = text.rasterize(italic.font, italic.glyph_id, 40.0, (0.0, 0.0)).unwrap();
            // the skew leans the H's top right: a wider image
            assert!(i.width > r.width);
        }
        // the same instance asked again is the same entry; another is another
        let again = text.instance(regular.font, &[], bold_face.synthesis);
        assert_eq!(again, Some(bold.font));
        let other = FontSynthesis {
            bold: true,
            oblique_degrees: 7.0,
        };
        assert_ne!(text.instance(regular.font, &[], other), Some(bold.font));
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
        assert_ne!(face.fingerprint, [0; 32]);
        let metrics = text.metrics(font).unwrap();
        assert!(metrics.ascent > 0.0 && metrics.descent >= 0.0);
        if face.variations.is_empty() {
            let bytes = text.font_file(font).unwrap();
            let raw = swash::FontRef::from_index(&bytes, face.face_index as usize)
                .unwrap()
                .metrics(&[]);
            if raw.x_height > 0.0 {
                assert_eq!(metrics.x_height, raw.x_height / f32::from(raw.units_per_em));
            }
        }
        let zero = text.shape(&request("0", &query));
        if zero.glyphs.first().is_some_and(|g| g.font == font && g.glyph_id != 0) {
            assert!((zero.width / 40.0 - metrics.zero_advance.unwrap()).abs() < 0.001);
        }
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
