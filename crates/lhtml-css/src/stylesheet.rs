//! Style sheets: their origin, their rules and the declaration blocks the cascade reads.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use lhtml_dom::QuirksMode;
use url::Url;

use crate::media::{MediaContext, evaluate};
use crate::properties::{BackgroundImage, DeclarationError, PropertyDeclaration, parse_declaration};
use crate::selectors::{Selector, parse_selector_list};
use crate::syntax::{
    ComponentValue, Declaration, Rule, Token, declarations, parse_declaration_list, parse_stylesheet, rules,
};

/// Where a style sheet comes from (CSS Cascade 4's origins).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// The user agent's: the HTML standard's Rendering section ([`crate::ua`]).
    UserAgent,
    /// The user's own style sheet.
    User,
    /// The page's: `<style>`, `<link rel=stylesheet>`, `style` attributes, and the
    /// presentational hints of old markup.
    Author,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Importance {
    Normal,
    Important,
}

/// The longhand declarations of one rule (or one `style` attribute), in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeclarationBlock {
    pub declarations: Vec<(PropertyDeclaration, Importance)>,
}

impl DeclarationBlock {
    /// Interprets parsed declarations, recording the names of properties not in the
    /// registry in `unknown`.
    pub fn from_declarations(
        parsed: &[Declaration],
        quirks_mode: QuirksMode,
        unknown: &mut Vec<String>,
    ) -> DeclarationBlock {
        let mut block = DeclarationBlock::default();
        for declaration in parsed {
            let importance = if declaration.important {
                Importance::Important
            } else {
                Importance::Normal
            };
            match parse_declaration(&declaration.name, &declaration.value, quirks_mode) {
                Ok(longhands) => block
                    .declarations
                    .extend(longhands.into_iter().map(|d| (d, importance))),
                Err(DeclarationError::UnknownProperty) => {
                    let name = declaration.name.to_ascii_lowercase();
                    if !unknown.contains(&name) {
                        unknown.push(name);
                    }
                }
                Err(DeclarationError::InvalidValue) => {}
            }
        }
        block
    }
}

/// A style rule: its selectors and its declarations.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleRule {
    pub selectors: Vec<Selector>,
    pub block: Arc<DeclarationBlock>,
}

/// A rule of a style sheet.
#[derive(Clone, Debug, PartialEq)]
pub enum CssRule {
    Style(StyleRule),
    /// `@media`: its query list and its rules.
    Media {
        query: Vec<ComponentValue>,
        rules: Vec<CssRule>,
    },
    /// `@import`: the URL, resolved against the sheet's base URL when it could be. The
    /// engine fetches it through the resource resolver (it is listed, not yet applied).
    Import {
        url: String,
    },
    /// An at-rule the engine does not apply yet (`@font-face`, `@supports`, `@layer`,
    /// `@keyframes`, ...), kept by name for diagnostics.
    Unsupported(String),
}

/// The most distinct image references one sheet keeps: a sheet naming more draws the rest
/// without them (a 64 MiB sheet could name three million).
pub const MAX_IMAGE_REFERENCES: usize = 1024;

/// The most `@import`s one sheet keeps: no document places more style sheets than this
/// (`lhtml_engine::MAX_STYLE_SHEETS`), so the rest could never load (a 64 MiB sheet could
/// name three million).
pub const MAX_IMPORT_REFERENCES: usize = 256;

/// Maximum UTF-8 bytes in one original or resolved resource URL, including `data:`.
pub const MAX_URL_BYTES: usize = 1024 * 1024;
/// Original import and image references plus expanded import URLs kept by one sheet.
pub const MAX_SHEET_URL_BYTES: u64 = 8 * 1024 * 1024;

struct SheetUrls {
    seen_images: HashMap<String, Arc<OnceLock<usize>>>,
    remaining: u64,
}

impl SheetUrls {
    fn reserve(&mut self, bytes: usize) -> bool {
        let Some(left) = self.remaining.checked_sub(bytes as u64) else {
            return false;
        };
        self.remaining = left;
        true
    }
}

/// A parsed style sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct StyleSheet {
    pub origin: Origin,
    /// The URL its relative references resolve against (the sheet's own, or the
    /// document's for a `<style>` element).
    pub base_url: Option<Url>,
    pub rules: Vec<CssRule>,
    /// Original spellings, before URL normalization, for the host's resource policy: the
    /// first [`MAX_IMPORT_REFERENCES`] top-level `@import`s or until the first byte limit.
    pub import_references: Vec<String>,
    /// How many `@import`s were not kept because of the count or byte limits.
    pub import_references_dropped: usize,
    /// Image references in background and list-style declarations, each once, in the order
    /// first named, at most [`MAX_IMAGE_REFERENCES`].
    pub image_references: Vec<String>,
    /// One shared index per retained spelling, in the same order. The loader
    /// binds these to its bounded image table when it discovers the sheet.
    pub image_slots: Vec<Arc<OnceLock<usize>>>,
    /// Properties the sheet uses that the registry does not have yet: what the next
    /// properties to add are chosen from, beside the tests (D13).
    pub unknown_properties: Vec<String>,
    /// How many style rules were dropped for a selector the engine could not read.
    pub dropped_rules: usize,
}

impl StyleSheet {
    pub fn parse(css: &str, origin: Origin, base_url: Option<Url>, quirks_mode: QuirksMode) -> StyleSheet {
        let mut remaining = MAX_SHEET_URL_BYTES;
        Self::parse_with_url_budget(css, origin, base_url, quirks_mode, &mut remaining)
    }

    /// Also debit retained references from the caller's load budget. The caller
    /// owns the charge for the base URL it supplies.
    pub fn parse_with_url_budget(
        css: &str,
        origin: Origin,
        base_url: Option<Url>,
        quirks_mode: QuirksMode,
        remaining: &mut u64,
    ) -> StyleSheet {
        let allowance = (*remaining).min(MAX_SHEET_URL_BYTES);
        let mut urls = SheetUrls {
            seen_images: HashMap::new(),
            remaining: allowance,
        };
        let mut sheet = StyleSheet {
            origin,
            base_url,
            rules: Vec::new(),
            import_references: Vec::new(),
            import_references_dropped: 0,
            image_references: Vec::new(),
            image_slots: Vec::new(),
            unknown_properties: Vec::new(),
            dropped_rules: 0,
        };
        let parsed = parse_stylesheet(css);
        sheet.rules = sheet.interpret(&parsed, quirks_mode, true, &mut urls);
        sheet.image_slots = sheet
            .image_references
            .iter()
            .map(|url| urls.seen_images[url].clone())
            .collect();
        *remaining -= allowance - urls.remaining;
        sheet
    }

    fn interpret(
        &mut self,
        parsed: &[Rule],
        quirks_mode: QuirksMode,
        top_level: bool,
        urls: &mut SheetUrls,
    ) -> Vec<CssRule> {
        let mut out = Vec::new();
        for rule in parsed {
            match rule {
                Rule::Qualified(rule) => match parse_selector_list(&rule.prelude) {
                    Ok(selectors) => {
                        let parsed = declarations(&rule.block);
                        for declaration in &parsed {
                            if matches!(
                                declaration.name.to_ascii_lowercase().as_str(),
                                "background" | "background-image" | "list-style" | "list-style-image"
                            ) {
                                collect_images(&declaration.value, &mut self.image_references, urls);
                            }
                        }
                        let mut block =
                            DeclarationBlock::from_declarations(&parsed, quirks_mode, &mut self.unknown_properties);
                        // Never retain a URL per declaration or per matched node. A
                        // spelling the sheet's count or byte limits refused has no slot.
                        for (declaration, _) in &mut block.declarations {
                            if let PropertyDeclaration::BackgroundImage(image) = declaration
                                && let BackgroundImage::Url(url) = image
                            {
                                *image = urls
                                    .seen_images
                                    .get(url)
                                    .map_or(BackgroundImage::None, |slot| BackgroundImage::Slot(slot.clone()));
                            }
                        }
                        out.push(CssRule::Style(StyleRule {
                            selectors,
                            block: Arc::new(block),
                        }));
                    }
                    Err(_) => self.dropped_rules += 1,
                },
                Rule::At(at) => {
                    let name = at.name.to_ascii_lowercase();
                    match (name.as_str(), &at.block) {
                        ("media", Some(block)) => {
                            let inner = rules(block, false);
                            let rules = self.interpret(&inner, quirks_mode, false, urls);
                            out.push(CssRule::Media {
                                query: at.prelude.clone(),
                                rules,
                            });
                        }
                        ("import", None) if top_level => {
                            let url = at.prelude.iter().find_map(|v| match v {
                                ComponentValue::Token(Token::Url(u) | Token::String(u)) => Some(u.as_str()),
                                ComponentValue::Function { name, args } if name.eq_ignore_ascii_case("url") => {
                                    args.iter().find_map(|a| match a {
                                        ComponentValue::Token(Token::String(u)) => Some(u.as_str()),
                                        _ => None,
                                    })
                                }
                                _ => None,
                            });
                            if let Some(url) = url {
                                // Check before joining. A small import can repeat a long base.
                                if self.import_references_dropped != 0
                                    || self.import_references.len() >= MAX_IMPORT_REFERENCES
                                    || url.len() > MAX_URL_BYTES
                                    || url.len() as u64 > urls.remaining
                                    || self.base_url.as_ref().is_some_and(|b| b.as_str().len() > MAX_URL_BYTES)
                                {
                                    self.import_references_dropped += 1;
                                    continue;
                                }
                                let joined = self.base_url.as_ref().and_then(|b| b.join(url).ok());
                                let resolved = joined.as_ref().map_or(url, Url::as_str);
                                if resolved.len() > MAX_URL_BYTES || !urls.reserve(url.len() + resolved.len()) {
                                    self.import_references_dropped += 1;
                                    continue;
                                }
                                self.import_references.push(url.to_owned());
                                out.push(CssRule::Import {
                                    url: resolved.to_owned(),
                                });
                            }
                        }
                        _ => out.push(CssRule::Unsupported(name)),
                    }
                }
            }
        }
        out
    }

    /// The style rules that apply under these media conditions, in order.
    pub fn effective_rules<'a>(&'a self, media: &MediaContext, out: &mut Vec<&'a StyleRule>) {
        fn walk<'a>(rules: &'a [CssRule], media: &MediaContext, out: &mut Vec<&'a StyleRule>) {
            for rule in rules {
                match rule {
                    CssRule::Style(style) => out.push(style),
                    CssRule::Media { query, rules } => {
                        if evaluate(query, media) {
                            walk(rules, media, out);
                        }
                    }
                    CssRule::Import { .. } | CssRule::Unsupported(_) => {}
                }
            }
        }
        walk(&self.rules, media, out);
    }

    /// The URLs the sheet `@import`s, for the engine to fetch.
    pub fn imports(&self) -> Vec<&str> {
        self.rules
            .iter()
            .filter_map(|r| match r {
                CssRule::Import { url } => Some(url.as_str()),
                _ => None,
            })
            .collect()
    }
}

fn collect_images(values: &[ComponentValue], out: &mut Vec<String>, urls: &mut SheetUrls) {
    fn add(url: &str, out: &mut Vec<String>, urls: &mut SheetUrls) {
        if out.len() < MAX_IMAGE_REFERENCES
            && url.len() <= MAX_URL_BYTES
            && !urls.seen_images.contains_key(url)
            && urls.reserve(url.len())
        {
            urls.seen_images.insert(url.to_owned(), Arc::new(OnceLock::new()));
            out.push(url.to_owned())
        }
    }
    for value in values {
        match value {
            ComponentValue::Token(Token::Url(url)) => add(url, out, urls),
            ComponentValue::Function { name, args } if name.eq_ignore_ascii_case("url") => {
                if let Some(ComponentValue::Token(Token::String(url))) = args.iter().find(|v| !v.is_whitespace()) {
                    add(url, out, urls);
                }
            }
            ComponentValue::Function { args, .. } => collect_images(args, out, urls),
            _ => {}
        }
    }
}

/// Parses a `style` attribute's value.
pub fn parse_style_attribute(css: &str, quirks_mode: QuirksMode) -> DeclarationBlock {
    DeclarationBlock::from_declarations(&parse_declaration_list(css), quirks_mode, &mut Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_media_and_unknown_properties() {
        let sheet = StyleSheet::parse(
            "p { color: red; frobnicate: 1 } @media (max-width: 500px) { p { color: blue } } :bad-thing { } @font-face { }",
            Origin::Author,
            None,
            QuirksMode::NoQuirks,
        );
        assert_eq!(sheet.rules.len(), 3);
        assert_eq!(sheet.unknown_properties, vec!["frobnicate".to_string()]);
        assert_eq!(sheet.dropped_rules, 1);
        let mut wide = Vec::new();
        sheet.effective_rules(&MediaContext::screen(800.0, 600.0), &mut wide);
        assert_eq!(wide.len(), 1);
        let mut narrow = Vec::new();
        sheet.effective_rules(&MediaContext::screen(400.0, 600.0), &mut narrow);
        assert_eq!(narrow.len(), 2);
    }

    /// T32 verification V2: a sheet keeps at most MAX_IMPORT_REFERENCES `@import`s (no
    /// document places more sheets) and counts the rest; a sheet of 100,000 was discovered
    /// again, whole, for every slot it filled.
    #[test]
    fn import_references_are_capped_and_counted() {
        let css: String = (0..MAX_IMPORT_REFERENCES + 100)
            .map(|i| format!("@import 'i{i}.css';"))
            .collect();
        let base = Url::parse(&format!("https://example.test/{}/", "a".repeat(4096))).unwrap();
        let sheet = StyleSheet::parse(&css, Origin::Author, Some(base), QuirksMode::NoQuirks);
        assert_eq!(sheet.import_references.len(), MAX_IMPORT_REFERENCES);
        assert_eq!(sheet.imports().len(), MAX_IMPORT_REFERENCES);
        assert_eq!(sheet.import_references[..2], ["i0.css", "i1.css"]);
        assert_eq!(sheet.import_references_dropped, 100);
    }

    #[test]
    fn both_import_views_and_nested_images_spend_the_same_bytes() {
        let base = Url::parse(&format!("https://example.test/{}/", "a".repeat(4096))).unwrap();
        let cost = (base.as_str().len() + 2) as u64; // "x" plus the expanded URL
        for initial in [cost - 1, cost, cost + 1] {
            let mut budget = initial;
            let sheet = StyleSheet::parse_with_url_budget(
                "@import 'x'; @import 'y'; @media screen { p { background: url(a) } }",
                Origin::Author,
                Some(base.clone()),
                QuirksMode::NoQuirks,
                &mut budget,
            );
            let imports = usize::from(initial >= cost);
            assert_eq!(sheet.imports().len(), imports);
            assert_eq!(sheet.import_references.len(), imports);
            assert_eq!(sheet.import_references_dropped, 2 - imports);
            assert_eq!(sheet.image_references.len(), usize::from(initial != cost));
            let kept = sheet.imports().iter().map(|u| u.len()).sum::<usize>()
                + sheet
                    .import_references
                    .iter()
                    .chain(&sheet.image_references)
                    .map(String::len)
                    .sum::<usize>();
            assert_eq!(initial - budget, kept as u64);
        }
    }

    /// Each image reference once, at most MAX_IMAGE_REFERENCES (T32 review B2: a sheet of
    /// twenty thousand `url(a.png)` kept twenty thousand, discovered again for every link).
    #[test]
    fn image_references_are_kept_once_and_capped() {
        let mut css = "p { background: url(a.png) } ".repeat(500);
        css.push_str("@media (min-width: 1px) { q { background-image: url('a.png'), url(b.png) } }");
        for i in 0..2 * MAX_IMAGE_REFERENCES {
            css.push_str(&format!("i{i} {{ list-style: url(n{i}.png) }}"));
        }
        let sheet = StyleSheet::parse(&css, Origin::Author, None, QuirksMode::NoQuirks);
        assert_eq!(sheet.image_references.len(), MAX_IMAGE_REFERENCES);
        assert_eq!(sheet.image_references[..3], ["a.png", "b.png", "n0.png"]);
    }

    #[test]
    fn background_declarations_share_only_admitted_image_slots() {
        let mut budget = 1;
        let sheet = StyleSheet::parse_with_url_budget(
            "p { background:url(a) } q { background-image:url('a') } s { background:url(b) }",
            Origin::Author,
            None,
            QuirksMode::NoQuirks,
            &mut budget,
        );
        assert_eq!(budget, 0);
        assert_eq!(sheet.image_references, ["a"]);
        assert_eq!(sheet.image_slots.len(), 1);
        let mut rules = Vec::new();
        sheet.effective_rules(&MediaContext::screen(800., 600.), &mut rules);
        let images: Vec<_> = rules
            .iter()
            .flat_map(|rule| &rule.block.declarations)
            .filter_map(|(declaration, _)| match declaration {
                PropertyDeclaration::BackgroundImage(image) => Some(image),
                _ => None,
            })
            .collect();
        let [
            BackgroundImage::Slot(a),
            BackgroundImage::Slot(b),
            BackgroundImage::None,
        ] = images.as_slice()
        else {
            panic!("unexpected images: {images:?}");
        };
        assert!(Arc::ptr_eq(a, b) && Arc::ptr_eq(a, &sheet.image_slots[0]));
    }

    #[test]
    fn imports_resolve_against_the_base_url() {
        let base = Url::parse("file:///site/css/main.css").unwrap();
        let sheet = StyleSheet::parse(
            "@import url(\"theme.css\"); @import '../x.css';",
            Origin::Author,
            Some(base),
            QuirksMode::NoQuirks,
        );
        assert_eq!(
            sheet.imports(),
            vec!["file:///site/css/theme.css", "file:///site/x.css"]
        );
    }
}
