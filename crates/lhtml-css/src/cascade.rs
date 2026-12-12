//! The cascade (CSS Cascade 4): for each element, the declarations that apply from every
//! origin, sorted by origin and importance, specificity and order; the winners computed,
//! the rest inherited or initial.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use lhtml_dom::{Document, NodeId, QuirksMode};

use crate::hints::{HtmlPresentationalHints, PresentationalHints};
use crate::media::MediaContext;
use crate::properties::{
    ComputeContext, ComputedValues, CssWideKeyword, LonghandId, MEDIUM_FONT_SIZE, PropertyDeclaration,
    SubstitutionBudget,
};
use crate::selectors::{DomElement, MAX_CASCADE_STEPS, MAX_SELECTOR_STEPS, MatchingContext, Specificity, search};
use crate::stylesheet::{Importance, Origin, StyleRule, StyleSheet, parse_style_attribute};
use crate::ua::{quirks_stylesheet, ua_stylesheet};
use crate::values::{FontUnitMetrics, LengthContext};

/// Where a declaration ranks: origin and importance first (CSS Cascade 4, 6.1).
fn rank(origin: Origin, importance: Importance) -> u8 {
    match (origin, importance) {
        (Origin::UserAgent, Importance::Normal) => 0,
        (Origin::User, Importance::Normal) => 1,
        (Origin::Author, Importance::Normal) => 2,
        (Origin::Author, Importance::Important) => 3,
        (Origin::User, Importance::Important) => 4,
        (Origin::UserAgent, Importance::Important) => 5,
    }
}

/// The computed values of every element of a document, by node.
#[derive(Clone, Debug, Default)]
pub struct StyleMap {
    styles: Vec<Option<StyledElement>>,
    substitutions: SubstitutionBudget,
    selectors_truncated: bool,
}

#[derive(Clone, Debug)]
struct StyledElement {
    style: Arc<ComputedValues>,
    before: Option<Arc<ComputedValues>>,
    after: Option<Arc<ComputedValues>>,
    substitution_bytes: usize,
}

impl StyleMap {
    /// A selector search ran out of work since the last full restyle.
    pub fn selectors_truncated(&self) -> bool {
        self.selectors_truncated
    }

    /// An element's computed values (`None` for a node that is not an element).
    pub fn get(&self, node: NodeId) -> Option<&Arc<ComputedValues>> {
        self.styles.get(node.index())?.as_ref().map(|s| &s.style)
    }

    /// The first generated child, if its `content` produces a string.
    pub fn before(&self, node: NodeId) -> Option<&Arc<ComputedValues>> {
        self.styles.get(node.index())?.as_ref()?.before.as_ref()
    }

    /// The last generated child, if its `content` produces a string.
    pub fn after(&self, node: NodeId) -> Option<&Arc<ComputedValues>> {
        self.styles.get(node.index())?.as_ref()?.after.as_ref()
    }

    /// How many elements have computed values.
    pub fn len(&self) -> usize {
        self.styles.iter().filter(|s| s.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The style sheets of one document and what styling it needs: the UA sheet (the built-in
/// one, and any the caller adds), the user's and the author's sheets, the presentational
/// hints, and the media.
pub struct Stylist {
    selector_steps: usize,
    user_agent: Vec<Arc<StyleSheet>>,
    user: Vec<Arc<StyleSheet>>,
    author: Vec<Arc<StyleSheet>>,
    hints: Box<dyn PresentationalHints>,
    media: MediaContext,
}

impl Stylist {
    /// A stylist with the UA style sheet and the HTML standard's presentational hints.
    pub fn new(media: MediaContext) -> Stylist {
        Stylist {
            selector_steps: MAX_CASCADE_STEPS,
            user_agent: Vec::new(),
            user: Vec::new(),
            author: Vec::new(),
            hints: Box::new(HtmlPresentationalHints),
            media,
        }
    }

    /// Adds a style sheet in its origin's place, after those of its origin already added
    /// (document order for the author's; a UA sheet after the built-in one, Standardized
    /// HTML's for example).
    pub fn add_stylesheet(&mut self, sheet: Arc<StyleSheet>) {
        match sheet.origin {
            Origin::Author => self.author.push(sheet),
            Origin::User => self.user.push(sheet),
            Origin::UserAgent => self.user_agent.push(sheet),
        }
    }

    /// Replaces the presentational hints (Standardized HTML turns them off).
    pub fn set_hints(&mut self, hints: Box<dyn PresentationalHints>) {
        self.hints = hints;
    }

    pub fn media(&self) -> &MediaContext {
        &self.media
    }

    /// Changes the media (a new viewport); the next styling uses it.
    pub fn set_media(&mut self, media: MediaContext) {
        self.media = media;
    }

    /// The author's style sheets, in order.
    pub fn author_sheets(&self) -> &[Arc<StyleSheet>] {
        &self.author
    }

    /// Computes the style of every element, parents before children.
    pub fn style_document(&self, doc: &Document) -> StyleMap {
        let mut map = StyleMap::default();
        self.style_subtree(doc, NodeId::DOCUMENT, &mut map);
        map
    }

    /// Recompute a branch against its already-styled parent, including new descendants.
    pub fn style_subtree(&self, doc: &Document, root: NodeId, map: &mut StyleMap) {
        self.style_subtree_with_metrics(doc, root, map, |_| FontUnitMetrics::default());
    }

    /// Style a branch (or the whole document) with the selected face's font-relative
    /// unit scales. The font provider is consulted only for declarations using ex/ch.
    pub fn style_subtree_with_metrics(
        &self,
        doc: &Document,
        root: NodeId,
        map: &mut StyleMap,
        metrics: impl FnMut(&ComputedValues) -> FontUnitMetrics,
    ) {
        let metrics = RefCell::new(metrics);
        let quirks_mode = doc.quirks_mode();
        let mut sheets: Vec<(&StyleSheet, Origin)> = vec![(ua_stylesheet(), Origin::UserAgent)];
        if quirks_mode == QuirksMode::Quirks {
            sheets.push((quirks_stylesheet(), Origin::UserAgent));
        }
        sheets.extend(self.user_agent.iter().map(|s| (s.as_ref(), Origin::UserAgent)));
        sheets.extend(self.user.iter().map(|s| (s.as_ref(), Origin::User)));
        let hints_position = sheets.len();
        sheets.extend(self.author.iter().map(|s| (s.as_ref(), Origin::Author)));
        // A shared sheet can appear at many cascade positions. The last
        // active occurrence wins every tie with itself, including on
        // generated children. Avoid expanding all its declarations per link.
        let last: HashMap<_, _> = sheets
            .iter()
            .enumerate()
            .map(|(i, &(sheet, origin))| ((std::ptr::from_ref(sheet), origin), i))
            .collect();
        let mut rules: Vec<(&StyleRule, Origin, u32)> = Vec::new();
        for (i, (sheet, origin)) in sheets.iter().enumerate() {
            if last[&(std::ptr::from_ref(*sheet), *origin)] != i {
                continue;
            }
            let mut effective = Vec::new();
            sheet.effective_rules(&self.media, &mut effective);
            // hints come before every author sheet: their order index sits between the
            // user's sheets and the author's
            let sheet_order = u32::try_from(if i >= hints_position { i + 1 } else { i }).unwrap_or(u32::MAX);
            rules.extend(effective.into_iter().map(|r| (r, *origin, sheet_order)));
        }
        let mut cx = Cascade {
            doc,
            rules,
            hints: self.hints.as_ref(),
            hints_order: u32::try_from(hints_position).unwrap_or(u32::MAX),
            media: self.media,
            matching: MatchingContext { quirks_mode },
            remaining: self.selector_steps,
            truncated: false,
        };
        map.styles.resize(doc.len(), None);
        let initial = Arc::new(ComputedValues::initial());
        let mut root_font_size = doc
            .document_element()
            .and_then(|n| map.get(n))
            .map_or(MEDIUM_FONT_SIZE, |s| s.font_size);
        // tree order from the document node: each element after its parent
        for node in std::iter::once(root).chain(doc.descendants(root)) {
            if !doc.is_element(node) {
                continue;
            }
            let parent = doc
                .parent(node)
                .and_then(|p| map.get(p).cloned())
                .unwrap_or_else(|| initial.clone());
            // A branch update may reuse its own allowance. Other branches
            // still hold their values and keep their charges.
            if let Some(previous) = map.styles[node.index()].take() {
                map.substitutions.remaining += previous.substitution_bytes;
            }
            let styled = cx.cascade(
                node,
                &parent,
                root_font_size,
                &|s| metrics.borrow_mut()(s),
                &mut map.substitutions,
            );
            if doc.parent(node) == Some(NodeId::DOCUMENT) {
                root_font_size = styled.style.font_size;
            }
            map.styles[node.index()] = Some(styled);
        }
        map.selectors_truncated = cx.truncated || (root != NodeId::DOCUMENT && map.selectors_truncated);
    }
}

/// One cascade run's state.
struct Cascade<'a> {
    doc: &'a Document,
    rules: Vec<(&'a StyleRule, Origin, u32)>,
    hints: &'a dyn PresentationalHints,
    hints_order: u32,
    media: MediaContext,
    matching: MatchingContext,
    remaining: usize,
    truncated: bool,
}

/// A declaration that applies to the element, with what it ranks by: origin and
/// importance, whether it is the style attribute's, specificity, then order (the sheet,
/// the rule in all the rules, the declaration in its block).
struct Applicable<'d> {
    declaration: &'d PropertyDeclaration,
    key: (u8, bool, Specificity, u32, usize, usize),
}

impl Cascade<'_> {
    fn cascade(
        &mut self,
        node: NodeId,
        parent: &ComputedValues,
        root_font_size: f32,
        metrics: &dyn Fn(&ComputedValues) -> FontUnitMetrics,
        substitutions: &mut SubstitutionBudget,
    ) -> StyledElement {
        let element = DomElement { doc: self.doc, node };
        let mut hints = Vec::new();
        self.hints.hints(self.doc, node, &mut hints);
        let style_attribute = self
            .doc
            .attr(node, "style")
            .map(|css| parse_style_attribute(css, self.doc.quirks_mode()));

        // One selector search and one step allowance. A selector list can
        // match the element and either pseudo with different specificities.
        let mut targets = [Vec::new(), Vec::new(), Vec::new()];
        'rules: for (index, (rule, origin, order)) in self.rules.iter().enumerate() {
            let mut specificities = [None; 3];
            for selector in &rule.selectors {
                if self.remaining == 0 {
                    self.truncated = true;
                    break 'rules;
                }
                let allowance = self.remaining.min(MAX_SELECTOR_STEPS);
                let mut left = allowance;
                let found = search(selector, element, &self.matching, &mut left);
                self.remaining -= allowance - left;
                match found {
                    None => self.truncated = true,
                    Some(true) => {
                        let target = match selector.pseudo_element() {
                            None => 0,
                            Some("before") => 1,
                            Some("after") => 2,
                            _ => continue,
                        };
                        specificities[target] = specificities[target].max(Some(selector.specificity));
                    }
                    _ => {}
                }
            }
            for (target, specificity) in targets.iter_mut().zip(specificities) {
                let Some(specificity) = specificity else { continue };
                for (position, (declaration, importance)) in rule.block.declarations.iter().enumerate() {
                    target.push(Applicable {
                        declaration,
                        key: (rank(*origin, *importance), false, specificity, *order, index, position),
                    });
                }
            }
        }
        let [mut applicable, before, after] = targets;
        for (position, declaration) in hints.iter().enumerate() {
            applicable.push(Applicable {
                declaration,
                key: (
                    rank(Origin::Author, Importance::Normal),
                    false,
                    Specificity::default(),
                    self.hints_order,
                    0,
                    position,
                ),
            });
        }
        if let Some(block) = &style_attribute {
            for (position, (declaration, importance)) in block.declarations.iter().enumerate() {
                applicable.push(Applicable {
                    declaration,
                    // a style attribute outranks every selector of its origin and importance
                    key: (
                        rank(Origin::Author, *importance),
                        true,
                        Specificity::default(),
                        u32::MAX,
                        0,
                        position,
                    ),
                });
            }
        }
        // Hints and the style attribute belong only to the element. Its
        // generated children inherit its computed values and share its
        // substitution charge, including on incremental restyles.
        let allowance = substitutions.remaining;
        let style = Arc::new(self.compute(Some(node), parent, root_font_size, metrics, substitutions, applicable));
        let root_font_size = if self.doc.parent(node) == Some(NodeId::DOCUMENT) {
            style.font_size
        } else {
            root_font_size
        };
        let mut generated = |rules: Vec<Applicable<'_>>| {
            if !rules.iter().any(|a| a.declaration.id() == Some(LonghandId::Content)) {
                return None;
            }
            let child = self.compute(None, &style, root_font_size, metrics, substitutions, rules);
            child.content.is_some().then(|| Arc::new(child))
        };
        let before = generated(before);
        let after = generated(after);
        StyledElement {
            style,
            before,
            after,
            substitution_bytes: allowance - substitutions.remaining,
        }
    }

    fn compute(
        &self,
        node: Option<NodeId>,
        parent: &ComputedValues,
        root_font_size: f32,
        metrics: &dyn Fn(&ComputedValues) -> FontUnitMetrics,
        substitutions: &mut SubstitutionBudget,
        mut applicable: Vec<Applicable<'_>>,
    ) -> ComputedValues {
        applicable.sort_by_key(|a| a.key);

        // the winner of each longhand, and the custom properties this element declares, in
        // cascade order
        let mut winners = vec![None; LonghandId::ALL.len()];
        let mut declared = BTreeMap::new();
        for (order, a) in applicable.iter().enumerate() {
            match a.declaration {
                PropertyDeclaration::Custom(name, value) => {
                    declared.insert(name, value);
                }
                declaration => {
                    if let Some(id) = declaration.id() {
                        winners[id.index()] = Some((order, declaration));
                    }
                }
            }
        }
        // an element that declares none shares its parent's map (most elements: the map is
        // not copied per element); one that does copies it, adds its own, and substitutes
        // those that refer to others once all are known (a cycle or a missing reference
        // makes the property invalid: removed). The parent's values are substituted already.
        let custom = if declared.is_empty()
            || !substitutions.reserve_keys(parent.custom.keys().chain(declared.keys().copied()))
        {
            parent.custom.clone()
        } else {
            let mut custom: BTreeMap<String, Arc<Vec<crate::syntax::ComponentValue>>> = (*parent.custom).clone();
            for (name, value) in &declared {
                custom.insert((*name).clone(), (*value).clone());
            }
            // Resolve against the same unmodified map. Borrow names and
            // collect the changes so we never clone a second map of keys.
            let pending: Vec<_> = declared
                .into_iter()
                .filter(|(_, value)| crate::properties::contains_var(value))
                .map(|(name, _)| (name, substitutions.substitute(&custom[name], &custom, 1)))
                .collect();
            for (name, resolved) in pending {
                if let Some(value) = resolved {
                    *custom.get_mut(name).unwrap() = Arc::new(value);
                } else {
                    custom.remove(name);
                }
            }
            Arc::new(custom)
        };

        let mut style = ComputedValues::initial();
        for &id in LonghandId::ALL {
            if id.inherited() && (id != LonghandId::FontFamily || substitutions.reserve_families(&parent.font_family)) {
                style.copy_property(parent, id);
            }
        }
        style.custom = custom;
        // A namespaced xml:lang takes precedence. An explicitly empty attribute
        // makes the language unknown, even when an ancestor declared one.
        let lang = node.and_then(|id| self.doc.element(id)).and_then(|e| {
            e.attrs
                .iter()
                .find(|a| a.name.ns == Some(lhtml_dom::Namespace::Xml) && a.name.local == "lang")
                .map(|a| a.value.as_str())
                .or_else(|| e.attr("lang"))
        });
        style.language = match lang {
            Some("") => None,
            Some(tag) => Some(Arc::from(tag)),
            None => parent.language.clone(),
        };
        let quirks_mode = self.doc.quirks_mode();
        let mut cx = ComputeContext {
            parent,
            lengths: LengthContext {
                font_metrics: &|| metrics(parent),
                font_size: parent.font_size,
                root_font_size,
                viewport_width: self.media.width,
                viewport_height: self.media.height,
            },
            quirks_mode,
        };
        let mut resolve = |declaration: &PropertyDeclaration, style: &ComputedValues| -> Option<PropertyDeclaration> {
            match declaration {
                PropertyDeclaration::WithVariables { id, shorthand, value } => {
                    substitutions.resolve(*id, *shorthand, value, &style.custom, quirks_mode)
                }
                PropertyDeclaration::FontFamily(families) if !substitutions.reserve_families(families) => None,
                other => Some(other.clone()),
            }
        };
        // Font properties first. A font-relative font-size uses the parent face and
        // size; other lengths use this element's selected face at its computed size.
        let early_properties = [
            LonghandId::Direction,
            LonghandId::FontSize,
            LonghandId::FontFamily,
            LonghandId::FontWeight,
            LonghandId::FontStyle,
            LonghandId::FontVariationSettings,
            LonghandId::FontOpticalSizing,
        ];
        for id in early_properties {
            if let Some((_, declaration)) = winners[id.index()].take()
                && let Some(declaration) = resolve(declaration, &style)
            {
                // The inherited font list was already budgeted above. A CSS-wide
                // keyword, even via var(), must not bypass a refused copy.
                if let PropertyDeclaration::CssWide(LonghandId::FontFamily, keyword) = &declaration
                    && *keyword != CssWideKeyword::Initial
                {
                    continue;
                }
                style.apply(&declaration, &cx);
            }
        }
        cx.lengths.font_size = style.font_size;
        // The element's own direction maps logical sides. Compare their
        // cascade order before substituting variables in the winner.
        use LonghandId as L;
        let physical = match style.direction {
            crate::properties::Direction::Ltr => [L::MarginLeft, L::MarginRight],
            crate::properties::Direction::Rtl => [L::MarginRight, L::MarginLeft],
        };
        for (side, logical) in physical.into_iter().zip([L::MarginInlineStart, L::MarginInlineEnd]) {
            if let Some((order, declaration)) = winners[logical.index()].take()
                && winners[side.index()].is_none_or(|(index, _)| index < order)
            {
                winners[side.index()] = Some((order, declaration));
            }
        }
        let units = OnceCell::new();
        for &id in LonghandId::ALL {
            let Some((_, declaration)) = winners[id.index()] else {
                continue;
            };
            match resolve(declaration, &style) {
                Some(declaration) => {
                    use PropertyDeclaration as D;
                    let declaration = match declaration {
                        D::MarginInlineStart(v) | D::MarginInlineEnd(v) if id == L::MarginLeft => D::MarginLeft(v),
                        D::MarginInlineStart(v) | D::MarginInlineEnd(v) => D::MarginRight(v),
                        D::CssWide(_, value) => D::CssWide(id, value),
                        other => other,
                    };
                    style.apply_with_metrics(&declaration, &cx, &|s| *units.get_or_init(|| metrics(s)));
                }
                // invalid at computed-value time: unset
                None => {
                    if id.inherited() {
                        style.copy_property(parent, id);
                    } else {
                        style.reset_property(id);
                    }
                }
            }
        }
        style.finish();
        style
    }
}

#[cfg(test)]
mod tests {
    use lhtml_dom::{Attribute, QualName};
    use url::Url;

    use super::*;
    use crate::properties::{Display, FontStyle};
    use crate::values::{Color, ComputedLength, ComputedLengthOrAuto, Rgba};

    fn page(body_children: &[(&str, &[(&str, &str)])]) -> (Document, Vec<NodeId>) {
        let mut d = Document::new(Url::parse("file:///t.html").unwrap());
        let html = d.create_element(QualName::html("html"), Vec::new());
        d.append_child(NodeId::DOCUMENT, html);
        let body = d.create_element(QualName::html("body"), Vec::new());
        d.append_child(html, body);
        let mut ids = vec![html, body];
        for (name, attrs) in body_children {
            let attrs = attrs.iter().map(|(n, v)| Attribute::new(*n, *v)).collect();
            let e = d.create_element(QualName::html(*name), attrs);
            d.append_child(body, e);
            ids.push(e);
        }
        (d, ids)
    }

    fn author(css: &str) -> Arc<StyleSheet> {
        Arc::new(StyleSheet::parse(css, Origin::Author, None, QuirksMode::NoQuirks))
    }

    #[test]
    fn generated_text_shares_its_owners_substitution_allowance_on_restyle() {
        let (doc, ids) = page(&[("p", &[])]);
        let mut stylist = Stylist::new(MediaContext::screen(800., 600.));
        stylist.add_stylesheet(author("p::before, p::after {content:var(--missing, 'value')}"));
        let mut map = StyleMap::default();
        let initial = map.substitutions.remaining;
        stylist.style_subtree(&doc, NodeId::DOCUMENT, &mut map);
        let left = map.substitutions.remaining;
        assert!(left < initial);
        stylist.style_subtree(&doc, ids[2], &mut map);
        assert_eq!(map.substitutions.remaining, left);
    }

    #[test]
    fn repeated_sheet_links_use_the_last_slots_cascade_order_once() {
        let (doc, ids) = page(&[("p", &[("class", "x")])]);
        let mut stylist = Stylist::new(MediaContext::screen(800., 600.));
        let classes = ".x".repeat(128);
        let shared = author(&format!(
            "p{classes}, p{classes}::before {{ color:green;content:'yes' }}"
        ));
        for _ in 0..255 {
            stylist.add_stylesheet(shared.clone());
        }
        stylist.add_stylesheet(author(&format!(
            "p{classes}, p{classes}::before {{ color:red;content:'no' }}"
        )));
        stylist.add_stylesheet(shared);
        stylist.selector_steps = 5000;
        let map = stylist.style_document(&doc);
        assert!(!map.selectors_truncated());
        assert_eq!(map.get(ids[2]).unwrap().color, Rgba::from_rgb_u32(0x008000));
        assert_eq!(map.before(ids[2]).unwrap().content.as_deref(), Some("yes"));
    }

    #[test]
    fn selector_steps_are_shared_by_rules_and_elements() {
        let (doc, ids) = page(&[("p", &[("class", "x")]), ("p", &[("class", "x")])]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        let classes = ".x".repeat(1800);
        stylist.add_stylesheet(author(&format!(
            "p{classes} {{ display: none }} p{classes} {{ color: red }}"
        )));
        // Both rules fit on the first p. Fewer than 1,800 steps remain
        // on the second, even before accounting for the UA sheet.
        stylist.selector_steps = 5000;
        let mut map = StyleMap::default();
        stylist.style_subtree(&doc, NodeId::DOCUMENT, &mut map);
        assert!(map.selectors_truncated());
        assert_eq!(map.len(), ids.len());
        assert_eq!(map.get(ids[2]).unwrap().display, Display::None);
        assert_ne!(map.get(ids[3]).unwrap().display, Display::None);
        stylist.selector_steps = MAX_CASCADE_STEPS;
        stylist.style_subtree(&doc, NodeId::DOCUMENT, &mut map);
        assert!(!map.selectors_truncated());
        assert_eq!(map.get(ids[3]).unwrap().display, Display::None);
    }

    #[test]
    fn the_ua_sheet_styles_html() {
        let (d, ids) = page(&[("p", &[]), ("em", &[]), ("head", &[])]);
        let styles = Stylist::new(MediaContext::screen(800.0, 600.0)).style_document(&d);
        let body = styles.get(ids[1]).unwrap();
        assert_eq!(body.display, Display::Block);
        assert_eq!(body.margin_top, ComputedLengthOrAuto::Length(ComputedLength::Px(8.0)));
        let p = styles.get(ids[2]).unwrap();
        assert_eq!(p.margin_top, ComputedLengthOrAuto::Length(ComputedLength::Px(16.0)));
        assert_eq!(styles.get(ids[3]).unwrap().font_style, FontStyle::Italic);
        assert_eq!(styles.get(ids[4]).unwrap().display, Display::None);
    }

    /// A caller's UA sheet ranks as the UA's: below the user's and the author's, and by
    /// specificity against the built-in sheet (it was filed as the user's).
    #[test]
    fn a_callers_ua_sheet_is_the_user_agents() {
        let (d, ids) = page(&[("div", &[])]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(Arc::new(StyleSheet::parse(
            "* { display: inline; color: red !important }",
            Origin::UserAgent,
            None,
            QuirksMode::NoQuirks,
        )));
        stylist.add_stylesheet(Arc::new(StyleSheet::parse(
            "div { color: blue !important }",
            Origin::User,
            None,
            QuirksMode::NoQuirks,
        )));
        let styles = stylist.style_document(&d);
        let div = styles.get(ids[2]).unwrap();
        // the built-in `div { display: block }` is more specific than `*`
        assert_eq!(div.display, Display::Block);
        // a UA !important outranks a user !important
        assert_eq!(div.color, Rgba::new(255, 0, 0, 255));
    }

    /// Custom properties: shared with the parent when an element declares none, copied
    /// and substituted when it does.
    #[test]
    fn custom_properties_are_shared_until_an_element_declares_one() {
        let (d, ids) = page(&[("p", &[("style", "--b: var(--a) var(--a)")]), ("em", &[])]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(author("html { --a: 1px }"));
        let styles = stylist.style_document(&d);
        let (html, body, p, em) = (
            styles.get(ids[0]).unwrap(),
            styles.get(ids[1]).unwrap(),
            styles.get(ids[2]).unwrap(),
            styles.get(ids[3]).unwrap(),
        );
        assert!(Arc::ptr_eq(&html.custom, &body.custom) && Arc::ptr_eq(&body.custom, &em.custom));
        assert!(!Arc::ptr_eq(&body.custom, &p.custom));
        assert_eq!(p.custom.len(), 2);
        assert!(!crate::properties::contains_var(&p.custom["--b"]));
    }

    #[test]
    fn inherited_substituted_font_names_share_the_document_budget() {
        let (doc, ids) = page(&[("p", &[]), ("p", &[]), ("p", &[("style", "font-family:inherit")])]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(author(&format!(
            "body {{ --name: '{}'; font-family: var(--name) }}",
            "x".repeat(4096)
        )));
        let mut map = StyleMap::default();
        map.substitutions.remaining = 10 * 1024;
        stylist.style_subtree(&doc, NodeId::DOCUMENT, &mut map);
        let initial = ComputedValues::initial().font_family;
        let families = |id: usize| &map.get(ids[id]).unwrap().font_family;
        assert_ne!(families(1), &initial);
        assert_eq!(families(2), families(1));
        assert_eq!(families(3), &initial);
        assert_eq!(families(4), &initial);
    }

    #[test]
    fn substitution_bytes_are_shared_across_properties_and_elements() {
        let (doc, ids) = page(&[("p", &[]), ("p", &[])]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(author(&format!(
            "html {{ --big: '{}' }} p {{ --a: var(--big); --b: var(--big) }}",
            "x".repeat(4096)
        )));
        // Three copies plus room for the keys and component slots.
        // Four copies would fit if either property or element reset the cap.
        let mut map = StyleMap::default();
        map.substitutions.remaining = 14 * 1024;
        stylist.style_subtree(&doc, NodeId::DOCUMENT, &mut map);
        assert!(map.get(ids[2]).unwrap().custom.contains_key("--b"));
        let last = &map.get(ids[3]).unwrap().custom;
        assert!(last.contains_key("--a"));
        assert!(!last.contains_key("--b"));
        // Replacing one style frees its own charge, not its sibling's.
        let left = map.substitutions.remaining;
        stylist.style_subtree(&doc, ids[3], &mut map);
        assert_eq!(map.substitutions.remaining, left);
        let last = &map.get(ids[3]).unwrap().custom;
        assert!(last.contains_key("--a"));
        assert!(!last.contains_key("--b"));
    }

    #[test]
    fn specificity_importance_and_the_style_attribute() {
        let (d, ids) = page(&[
            ("p", &[("id", "x"), ("class", "c"), ("style", "color: rgb(0, 0, 3)")]),
            ("p", &[("class", "c")]),
        ]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(author(
            "#x { color: rgb(0,0,1) } .c { color: rgb(0,0,2) } p { color: rgb(0,0,9) !important } p.c { margin: 2em }",
        ));
        let styles = stylist.style_document(&d);
        // !important beats the style attribute and the ID
        assert_eq!(styles.get(ids[2]).unwrap().color, Rgba::new(0, 0, 9, 255));
        let second = styles.get(ids[3]).unwrap();
        assert_eq!(second.color, Rgba::new(0, 0, 9, 255));
        assert_eq!(
            second.margin_left,
            ComputedLengthOrAuto::Length(ComputedLength::Px(32.0))
        );
    }

    #[test]
    fn relative_units_select_the_parent_then_the_element_face() {
        let (doc, ids) = page(&[("p", &[])]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(author(
            "body {font-size:20px} p {font-size:2ch; font-weight:bold; padding:1ex 1ch}",
        ));
        let mut styles = StyleMap::default();
        let mut weights = Vec::new();
        stylist.style_subtree_with_metrics(&doc, NodeId::DOCUMENT, &mut styles, |style| {
            weights.push(style.font_weight);
            FontUnitMetrics {
                x_height: (style.font_weight == 700).then_some(0.6),
                zero_advance: (style.font_weight == 400).then_some(0.75),
            }
        });
        let p = styles.get(ids[2]).unwrap();
        assert_eq!(weights, [400, 700]);
        assert_eq!(p.font_size, 30.0);
        assert_eq!(p.padding_top, ComputedLength::Px(18.0));
        assert_eq!(p.padding_left, ComputedLength::Px(15.0)); // this face lacks a zero
    }

    #[test]
    fn inheritance_and_em() {
        let (d, ids) = page(&[("div", &[])]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(author(
            "body { font-size: 20px; color: red } div { padding-left: 2em; font-size: 50% }",
        ));
        let styles = stylist.style_document(&d);
        let div = styles.get(ids[2]).unwrap();
        assert_eq!(div.color, Rgba::new(255, 0, 0, 255));
        assert_eq!(div.font_size, 10.0);
        assert_eq!(div.padding_left, ComputedLength::Px(20.0));
    }

    #[test]
    fn hints_lose_to_author_rules() {
        let (d, ids) = page(&[("table", &[("bgcolor", "red")]), ("table", &[("bgcolor", "red")])]);
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(author("table + table { background-color: blue }"));
        let styles = stylist.style_document(&d);
        assert_eq!(
            styles.get(ids[2]).unwrap().background_color,
            Color::Rgba(Rgba::new(255, 0, 0, 255))
        );
        assert_eq!(
            styles.get(ids[3]).unwrap().background_color,
            Color::Rgba(Rgba::new(0, 0, 255, 255))
        );
    }

    #[test]
    fn variables_and_media_queries() {
        let (d, ids) = page(&[("div", &[("class", "panel")])]);
        let css =
            ":root { --panel: #102030; --pad: 4px } .panel { background-color: var(--panel); padding: var(--pad) }
                   @media (max-width: 500px) { .panel { --panel: #ffffff } }";
        let mut stylist = Stylist::new(MediaContext::screen(800.0, 600.0));
        stylist.add_stylesheet(author(css));
        let wide = stylist.style_document(&d);
        let panel = wide.get(ids[2]).unwrap();
        assert_eq!(panel.background_color, Color::Rgba(Rgba::new(0x10, 0x20, 0x30, 255)));
        assert_eq!(panel.padding_right, ComputedLength::Px(4.0));
        stylist.set_media(MediaContext::screen(400.0, 600.0));
        let narrow = stylist.style_document(&d);
        assert_eq!(narrow.get(ids[2]).unwrap().background_color, Color::Rgba(Rgba::WHITE));
    }
}
