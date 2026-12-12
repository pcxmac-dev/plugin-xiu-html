//! Selectors Level 4: parsing, specificity, and matching through an [`Element`] interface.

use std::collections::HashSet;

use lhtml_dom::{Document, Namespace, NodeData, NodeId, QuirksMode};

use crate::syntax::{BlockKind, ComponentValue, Token};

/// How two compound selectors are related.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Combinator {
    /// `a b`
    Descendant,
    /// `a > b`
    Child,
    /// `a + b`
    NextSibling,
    /// `a ~ b`
    SubsequentSibling,
}

/// How an attribute selector compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttrOperator {
    /// `[a]`
    Exists,
    /// `[a=v]`
    Equals,
    /// `[a~=v]`
    Includes,
    /// `[a|=v]`
    DashMatch,
    /// `[a^=v]`
    Prefix,
    /// `[a$=v]`
    Suffix,
    /// `[a*=v]`
    Substring,
}

/// The pseudo-classes the engine knows. Those that depend on input (`:hover`, `:focus`,
/// `:active`) ask the element's state, which Xiu supplies later; `:visited` never matches
/// (there is no history to leak).
#[derive(Clone, Debug, PartialEq)]
pub enum PseudoClass {
    Root,
    Empty,
    FirstChild,
    LastChild,
    OnlyChild,
    FirstOfType,
    LastOfType,
    OnlyOfType,
    /// `:nth-child(An+B)`
    NthChild(i32, i32),
    Link,
    AnyLink,
    Visited,
    Hover,
    Active,
    Focus,
    Checked,
    Disabled,
    Enabled,
    Not(Vec<Selector>),
    Is(Vec<Selector>),
    Where(Vec<Selector>),
}

/// One simple selector.
#[derive(Clone, Debug, PartialEq)]
pub enum SimpleSelector {
    Universal,
    /// A type selector; its name in ASCII lowercase.
    Type(String),
    Id(String),
    Class(String),
    Attribute {
        name: String,
        op: AttrOperator,
        value: String,
        case_insensitive: bool,
    },
    PseudoClass(PseudoClass),
    /// `::before`, `::after`, `::marker`, ...: the selector then matches a box the element
    /// generates, not the element (generated content comes with a test that needs it).
    PseudoElement(String),
}

/// A selector's specificity: (IDs, classes and the like, types and the like).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Specificity(pub u32, pub u32, pub u32);

/// A complex selector: compound selectors joined by combinators, kept right to left as
/// matching walks them.
#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    /// The compounds, the rightmost (the subject) first.
    pub compounds: Vec<Vec<SimpleSelector>>,
    /// `combinators[i]` joins `compounds[i]` to `compounds[i + 1]` on its left.
    pub combinators: Vec<Combinator>,
    pub specificity: Specificity,
}

impl Selector {
    /// Whether the selector matches a pseudo-element rather than an element.
    pub fn pseudo_element(&self) -> Option<&str> {
        self.compounds.first()?.iter().find_map(|s| match s {
            SimpleSelector::PseudoElement(name) => Some(name.as_str()),
            _ => None,
        })
    }
}

/// Why a selector list was not valid (the whole style rule is then dropped).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectorError(pub String);

/// Parses a selector list (a style rule's prelude). Any invalid selector makes the whole
/// list invalid, as Selectors 4 says outside `:is()` and `:where()`.
pub fn parse_selector_list(prelude: &[ComponentValue]) -> Result<Vec<Selector>, SelectorError> {
    prelude
        .split(|v| matches!(v, ComponentValue::Token(Token::Comma)))
        .map(parse_selector)
        .collect()
}

fn parse_selector(values: &[ComponentValue]) -> Result<Selector, SelectorError> {
    let error = |what: &str| Err(SelectorError(what.to_string()));
    let mut compounds: Vec<Vec<SimpleSelector>> = vec![Vec::new()];
    let mut combinators: Vec<Combinator> = Vec::new();
    let mut pending: Option<Combinator> = None;
    let mut i = 0;
    let at = |i: usize| values.get(i);
    while i < values.len() {
        let value = &values[i];
        let combinator = match value {
            ComponentValue::Token(Token::Whitespace) => Some(Combinator::Descendant),
            ComponentValue::Token(Token::Delim('>')) => Some(Combinator::Child),
            ComponentValue::Token(Token::Delim('+')) => Some(Combinator::NextSibling),
            ComponentValue::Token(Token::Delim('~')) => Some(Combinator::SubsequentSibling),
            _ => None,
        };
        if let Some(combinator) = combinator {
            // whitespace beside an explicit combinator is not a descendant combinator
            if combinator != Combinator::Descendant || pending.is_none() {
                pending = match (pending, combinator) {
                    (Some(c), Combinator::Descendant) => Some(c),
                    (Some(Combinator::Descendant) | None, c) => Some(c),
                    (Some(_), _) => return error("two combinators in a row"),
                };
            }
            i += 1;
            continue;
        }
        if let Some(combinator) = pending.take() {
            if compounds.last().is_some_and(|c| !c.is_empty()) {
                combinators.push(combinator);
                compounds.push(Vec::new());
            } else if combinator != Combinator::Descendant {
                return error("a selector that starts with a combinator");
            }
        }
        let simple = match value {
            ComponentValue::Token(Token::Ident(name)) => SimpleSelector::Type(name.to_ascii_lowercase()),
            ComponentValue::Token(Token::Delim('*')) => SimpleSelector::Universal,
            ComponentValue::Token(Token::Hash { value, id: true }) => SimpleSelector::Id(value.clone()),
            ComponentValue::Token(Token::Delim('.')) => match at(i + 1) {
                Some(ComponentValue::Token(Token::Ident(class))) => {
                    i += 1;
                    SimpleSelector::Class(class.clone())
                }
                _ => return error("a '.' without a class name"),
            },
            ComponentValue::Block {
                kind: BlockKind::Bracket,
                contents,
            } => attribute_selector(contents)?,
            ComponentValue::Token(Token::Colon) => match at(i + 1) {
                Some(ComponentValue::Token(Token::Colon)) => match at(i + 2) {
                    Some(ComponentValue::Token(Token::Ident(name))) => {
                        i += 2;
                        SimpleSelector::PseudoElement(name.to_ascii_lowercase())
                    }
                    _ => return error("'::' without a name"),
                },
                Some(ComponentValue::Token(Token::Ident(name))) => {
                    i += 1;
                    pseudo_class(name)?
                }
                Some(ComponentValue::Function { name, args }) => {
                    i += 1;
                    functional_pseudo_class(name, args)?
                }
                _ => return error("':' without a name"),
            },
            _ => return error("an unexpected token in a selector"),
        };
        if let Some(compound) = compounds.last_mut() {
            compound.push(simple);
        }
        i += 1;
    }
    if compounds.iter().any(Vec::is_empty) {
        return error("an empty compound selector");
    }
    if matches!(pending, Some(c) if c != Combinator::Descendant) {
        return error("a combinator at the end");
    }
    compounds.reverse();
    combinators.reverse();
    let specificity = compounds.iter().flatten().fold(Specificity::default(), add);
    Ok(Selector {
        compounds,
        combinators,
        specificity,
    })
}

fn add(s: Specificity, simple: &SimpleSelector) -> Specificity {
    let max_of = |list: &[Selector]| list.iter().map(|s| s.specificity).max().unwrap_or_default();
    let plus = |a: Specificity, b: Specificity| Specificity(a.0 + b.0, a.1 + b.1, a.2 + b.2);
    match simple {
        SimpleSelector::Universal => s,
        SimpleSelector::Type(_) | SimpleSelector::PseudoElement(_) => Specificity(s.0, s.1, s.2 + 1),
        SimpleSelector::Id(_) => Specificity(s.0 + 1, s.1, s.2),
        SimpleSelector::PseudoClass(PseudoClass::Where(_)) => s,
        SimpleSelector::PseudoClass(PseudoClass::Not(list) | PseudoClass::Is(list)) => plus(s, max_of(list)),
        SimpleSelector::Class(_) | SimpleSelector::Attribute { .. } | SimpleSelector::PseudoClass(_) => {
            Specificity(s.0, s.1 + 1, s.2)
        }
    }
}

fn attribute_selector(contents: &[ComponentValue]) -> Result<SimpleSelector, SelectorError> {
    let tokens: Vec<&Token> = contents
        .iter()
        .filter(|v| !v.is_whitespace())
        .map(|v| {
            v.token()
                .ok_or_else(|| SelectorError("a block in an attribute selector".into()))
        })
        .collect::<Result<_, _>>()?;
    let Some(Token::Ident(name)) = tokens.first() else {
        return Err(SelectorError("an attribute selector without a name".into()));
    };
    let name = name.to_ascii_lowercase();
    if tokens.len() == 1 {
        return Ok(SimpleSelector::Attribute {
            name,
            op: AttrOperator::Exists,
            value: String::new(),
            case_insensitive: false,
        });
    }
    let (op, rest) = match (tokens.get(1), tokens.get(2)) {
        (Some(Token::Delim('=')), _) => (AttrOperator::Equals, 2),
        (Some(Token::Delim(c)), Some(Token::Delim('='))) => (
            match c {
                '~' => AttrOperator::Includes,
                '|' => AttrOperator::DashMatch,
                '^' => AttrOperator::Prefix,
                '$' => AttrOperator::Suffix,
                '*' => AttrOperator::Substring,
                _ => return Err(SelectorError("an unknown attribute operator".into())),
            },
            3,
        ),
        _ => return Err(SelectorError("an unknown attribute operator".into())),
    };
    let value = match tokens.get(rest) {
        Some(Token::Ident(v) | Token::String(v)) => v.clone(),
        _ => return Err(SelectorError("an attribute selector without a value".into())),
    };
    let case_insensitive = match tokens.get(rest + 1) {
        None => false,
        Some(Token::Ident(flag)) if flag.eq_ignore_ascii_case("i") => true,
        Some(Token::Ident(flag)) if flag.eq_ignore_ascii_case("s") => false,
        _ => return Err(SelectorError("an unknown attribute selector flag".into())),
    };
    Ok(SimpleSelector::Attribute {
        name,
        op,
        value,
        case_insensitive,
    })
}

fn pseudo_class(name: &str) -> Result<SimpleSelector, SelectorError> {
    let class = match name.to_ascii_lowercase().as_str() {
        "root" => PseudoClass::Root,
        "empty" => PseudoClass::Empty,
        "first-child" => PseudoClass::FirstChild,
        "last-child" => PseudoClass::LastChild,
        "only-child" => PseudoClass::OnlyChild,
        "first-of-type" => PseudoClass::FirstOfType,
        "last-of-type" => PseudoClass::LastOfType,
        "only-of-type" => PseudoClass::OnlyOfType,
        "link" => PseudoClass::Link,
        "any-link" => PseudoClass::AnyLink,
        "visited" => PseudoClass::Visited,
        "hover" => PseudoClass::Hover,
        "active" => PseudoClass::Active,
        "focus" => PseudoClass::Focus,
        "checked" => PseudoClass::Checked,
        "disabled" => PseudoClass::Disabled,
        "enabled" => PseudoClass::Enabled,
        // CSS 2's pseudo-elements may still be written with one colon
        legacy @ ("before" | "after" | "first-line" | "first-letter") => {
            return Ok(SimpleSelector::PseudoElement(legacy.to_string()));
        }
        other => return Err(SelectorError(format!("the pseudo-class :{other} is not known yet"))),
    };
    Ok(SimpleSelector::PseudoClass(class))
}

fn functional_pseudo_class(name: &str, args: &[ComponentValue]) -> Result<SimpleSelector, SelectorError> {
    let name = name.to_ascii_lowercase();
    let class = match name.as_str() {
        "not" => PseudoClass::Not(parse_selector_list(trim(args))?),
        // :is() and :where() are forgiving: invalid selectors in them are dropped
        "is" | "where" => {
            let list: Vec<Selector> = trim(args)
                .split(|v| matches!(v, ComponentValue::Token(Token::Comma)))
                .filter_map(|s| parse_selector(trim(s)).ok())
                .collect();
            if name == "is" {
                PseudoClass::Is(list)
            } else {
                PseudoClass::Where(list)
            }
        }
        "nth-child" => {
            let (a, b) = parse_an_plus_b(trim(args)).ok_or_else(|| SelectorError("an invalid An+B".into()))?;
            PseudoClass::NthChild(a, b)
        }
        other => return Err(SelectorError(format!("the pseudo-class :{other}() is not known yet"))),
    };
    Ok(SimpleSelector::PseudoClass(class))
}

fn trim(values: &[ComponentValue]) -> &[ComponentValue] {
    let start = values.iter().position(|v| !v.is_whitespace()).unwrap_or(values.len());
    let end = values.iter().rposition(|v| !v.is_whitespace()).map_or(start, |e| e + 1);
    &values[start..end.max(start)]
}

/// CSS Syntax's An+B for the common forms: `odd`, `even`, `B`, `An`, `An+B`, `-n+B`.
fn parse_an_plus_b(values: &[ComponentValue]) -> Option<(i32, i32)> {
    let text: String = values
        .iter()
        .filter_map(ComponentValue::token)
        .map(|t| match t {
            Token::Ident(s) => s.to_ascii_lowercase(),
            Token::Number { value, .. } => {
                let v = *value as i64;
                if *value >= 0.0 && values.len() > 1 {
                    format!("+{v}")
                } else {
                    v.to_string()
                }
            }
            Token::Dimension { value, unit, .. } => format!("{}{}", *value as i64, unit.to_ascii_lowercase()),
            Token::Delim(c) => c.to_string(),
            _ => String::new(),
        })
        .collect();
    let text = text.trim_start_matches('+');
    match text {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    match text.split_once('n') {
        None => text.parse().ok().map(|b| (0, b)),
        Some((a, b)) => {
            let a = match a {
                "" => 1,
                "-" => -1,
                a => a.parse().ok()?,
            };
            let b = if b.is_empty() {
                0
            } else {
                b.trim_start_matches('+').parse().ok()?
            };
            Some((a, b))
        }
    }
}

/// What matching needs to know about an element: the interface the selectors match
/// through. [`DomElement`] implements it over `lhtml-dom`; a test, or Standardized HTML's
/// translation, can implement it over something else.
pub trait Element: Copy {
    /// A key unique to this element within the tree, stable for one match.
    /// Implementations without keys still have the same work limit.
    fn matching_key(&self) -> Option<usize> {
        None
    }
    fn local_name(&self) -> &str;
    fn namespace(&self) -> Namespace;
    fn id(&self) -> Option<&str>;
    fn has_class(&self, class: &str, case_sensitive: bool) -> bool;
    /// An attribute in no namespace, by its (lowercase) name.
    fn attr(&self, name: &str) -> Option<&str>;
    fn parent_element(&self) -> Option<Self>;
    fn prev_sibling_element(&self) -> Option<Self>;
    fn next_sibling_element(&self) -> Option<Self>;
    fn is_root(&self) -> bool;
    fn is_empty(&self) -> bool;
    /// An `a` or `area` with an `href` (`:link`, `:any-link`).
    fn is_link(&self) -> bool;
    /// Input state (`:hover`, `:active`, `:focus`) and form state (`:checked`,
    /// `:disabled`): none until Xiu supplies input (baseline section 3).
    fn has_state(&self, _state: &PseudoClass) -> bool {
        false
    }
}

/// An element of an `lhtml-dom` document, for matching.
#[derive(Clone, Copy, Debug)]
pub struct DomElement<'a> {
    pub doc: &'a Document,
    pub node: NodeId,
}

impl<'a> DomElement<'a> {
    fn element(&self) -> &'a lhtml_dom::Element {
        self.doc
            .element(self.node)
            .expect("a DomElement is made for element nodes only")
    }

    fn sibling(&self, next: bool) -> Option<Self> {
        let mut node = self.node;
        loop {
            node = if next {
                self.doc.next_sibling(node)?
            } else {
                self.doc.prev_sibling(node)?
            };
            if self.doc.is_element(node) {
                return Some(DomElement { doc: self.doc, node });
            }
        }
    }
}

impl Element for DomElement<'_> {
    fn matching_key(&self) -> Option<usize> {
        Some(self.node.index())
    }

    fn local_name(&self) -> &str {
        &self.element().name.local
    }

    fn namespace(&self) -> Namespace {
        self.element().name.ns
    }

    fn id(&self) -> Option<&str> {
        self.element().id()
    }

    fn has_class(&self, class: &str, case_sensitive: bool) -> bool {
        self.element().classes().any(|c| {
            if case_sensitive {
                c == class
            } else {
                c.eq_ignore_ascii_case(class)
            }
        })
    }

    fn attr(&self, name: &str) -> Option<&str> {
        self.element().attr(name)
    }

    fn parent_element(&self) -> Option<Self> {
        let parent = self.doc.parent(self.node)?;
        self.doc.is_element(parent).then_some(DomElement {
            doc: self.doc,
            node: parent,
        })
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.sibling(false)
    }

    fn next_sibling_element(&self) -> Option<Self> {
        self.sibling(true)
    }

    fn is_root(&self) -> bool {
        self.doc.parent(self.node) == Some(NodeId::DOCUMENT)
    }

    fn is_empty(&self) -> bool {
        self.doc.children(self.node).all(|c| match self.doc.data(c) {
            NodeData::Element(_) => false,
            NodeData::Text(text) => text.is_empty(),
            _ => true,
        })
    }

    fn is_link(&self) -> bool {
        let e = self.element();
        (e.is_html("a") || e.is_html("area")) && e.attr("href").is_some()
    }
}

/// What matching depends on beyond the element.
#[derive(Clone, Copy, Debug, Default)]
pub struct MatchingContext {
    /// In quirks mode, class and ID selectors match ASCII case-insensitively.
    pub quirks_mode: QuirksMode,
}

/// Simple tests and structural pseudo-class sibling visits, including nested selectors.
pub const MAX_SELECTOR_STEPS: usize = 1 << 16;
/// All selectors, rules and elements in one styling pass share this allowance.
pub const MAX_CASCADE_STEPS: usize = 1 << 24;

/// Whether the selector matches the element (its pseudo-element, if it has one, aside).
/// An incomplete search at [`MAX_SELECTOR_STEPS`] does not match.
pub fn matches<E: Element>(selector: &Selector, element: E, cx: &MatchingContext) -> bool {
    let mut left = MAX_SELECTOR_STEPS;
    search(selector, element, cx, &mut left).unwrap_or(false)
}

/// None means the search was incomplete. In particular, :not() cannot turn
/// an incomplete search into a successful match.
pub(crate) fn search<E: Element>(
    selector: &Selector,
    element: E,
    cx: &MatchingContext,
    left: &mut usize,
) -> Option<bool> {
    let mut compound_matches = |i: usize, e: E| {
        for simple in &selector.compounds[i] {
            *left = left.checked_sub(1)?;
            if !matches_simple(simple, e, cx, left)? {
                return Some(false);
            }
        }
        Some(true)
    };
    // The common case needs neither a work list nor a memo table.
    if !compound_matches(0, element)? {
        return Some(false);
    }
    let Some(&first) = selector.combinators.first() else {
        return Some(true);
    };
    let step = |e: E, via| match via {
        Combinator::Child | Combinator::Descendant => e.parent_element(),
        Combinator::NextSibling | Combinator::SubsequentSibling => e.prev_sibling_element(),
    };
    let mut pending = Vec::new();
    let mut seen = HashSet::new();
    if let Some(e) = step(element, first) {
        pending.push((1, e));
    }
    while let Some((i, e)) = pending.pop() {
        if let Some(key) = e.matching_key()
            && !seen.insert((i, key))
        {
            continue;
        }
        // A state has at most two edges. Advancing one candidate at a time
        // memoizes the rest of a descendant / sibling scan as well.
        let via = selector.combinators[i - 1];
        if matches!(via, Combinator::Descendant | Combinator::SubsequentSibling)
            && let Some(next) = step(e, via)
        {
            pending.push((i, next));
        }
        if !compound_matches(i, e)? {
            continue;
        }
        let Some(&via) = selector.combinators.get(i) else {
            return Some(true);
        };
        if let Some(next) = step(e, via) {
            pending.push((i + 1, next));
        }
    }
    Some(false)
}

fn matches_simple<E: Element>(
    simple: &SimpleSelector,
    element: E,
    cx: &MatchingContext,
    left: &mut usize,
) -> Option<bool> {
    let case_sensitive = cx.quirks_mode != QuirksMode::Quirks;
    Some(match simple {
        SimpleSelector::Universal | SimpleSelector::PseudoElement(_) => true,
        SimpleSelector::Type(name) => {
            if element.namespace() == Namespace::Html {
                element.local_name() == name
            } else {
                element.local_name().eq_ignore_ascii_case(name)
            }
        }
        SimpleSelector::Id(id) => element.id().is_some_and(|e| {
            if case_sensitive {
                e == id
            } else {
                e.eq_ignore_ascii_case(id)
            }
        }),
        SimpleSelector::Class(class) => element.has_class(class, case_sensitive),
        SimpleSelector::Attribute {
            name,
            op,
            value,
            case_insensitive,
        } => element.attr(name).is_some_and(|actual| {
            let (actual, value) = if *case_insensitive {
                (actual.to_ascii_lowercase(), value.to_ascii_lowercase())
            } else {
                (actual.to_string(), value.clone())
            };
            match op {
                AttrOperator::Exists => true,
                AttrOperator::Equals => actual == value,
                AttrOperator::Includes => actual.split_ascii_whitespace().any(|w| w == value),
                AttrOperator::DashMatch => actual == value || actual.starts_with(&format!("{value}-")),
                AttrOperator::Prefix => !value.is_empty() && actual.starts_with(&value),
                AttrOperator::Suffix => !value.is_empty() && actual.ends_with(&value),
                AttrOperator::Substring => !value.is_empty() && actual.contains(&value),
            }
        }),
        SimpleSelector::PseudoClass(class) => matches_pseudo_class(class, element, cx, left)?,
    })
}

fn matches_pseudo_class<E: Element>(
    class: &PseudoClass,
    element: E,
    cx: &MatchingContext,
    left: &mut usize,
) -> Option<bool> {
    let same_type = |e: &E| e.local_name() == element.local_name() && e.namespace() == element.namespace();
    let count_before = |filter: &dyn Fn(&E) -> bool, left: &mut usize| {
        let mut n: i32 = 0;
        let mut s = element.prev_sibling_element();
        while let Some(e) = s {
            *left = left.checked_sub(1)?;
            if filter(&e) {
                n += 1;
            }
            s = e.prev_sibling_element();
        }
        Some(n)
    };
    let none_after = |filter: &dyn Fn(&E) -> bool, left: &mut usize| {
        let mut s = element.next_sibling_element();
        while let Some(e) = s {
            *left = left.checked_sub(1)?;
            if filter(&e) {
                return Some(false);
            }
            s = e.next_sibling_element();
        }
        Some(true)
    };
    Some(match class {
        PseudoClass::Root => element.is_root(),
        PseudoClass::Empty => element.is_empty(),
        PseudoClass::FirstChild => element.prev_sibling_element().is_none(),
        PseudoClass::LastChild => element.next_sibling_element().is_none(),
        PseudoClass::OnlyChild => element.prev_sibling_element().is_none() && element.next_sibling_element().is_none(),
        PseudoClass::FirstOfType => count_before(&same_type, left)? == 0,
        PseudoClass::LastOfType => none_after(&same_type, left)?,
        PseudoClass::OnlyOfType => count_before(&same_type, left)? == 0 && none_after(&same_type, left)?,
        PseudoClass::NthChild(a, b) => {
            let index = count_before(&|_: &E| true, left)? + 1;
            match *a {
                0 => index == *b,
                a => {
                    let n = index - b;
                    n % a == 0 && n / a >= 0
                }
            }
        }
        PseudoClass::Link | PseudoClass::AnyLink => element.is_link(),
        PseudoClass::Visited => false,
        PseudoClass::Not(list) | PseudoClass::Is(list) | PseudoClass::Where(list) => {
            let negate = matches!(class, PseudoClass::Not(_));
            for selector in list {
                if search(selector, element, cx, left)? {
                    return Some(!negate);
                }
            }
            negate
        }
        state => element.has_state(state),
    })
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::*;
    use crate::syntax::parse_component_values;

    fn selector(css: &str) -> Selector {
        let mut list = parse_selector_list(&parse_component_values(css)).expect("a valid selector");
        assert_eq!(list.len(), 1);
        list.remove(0)
    }

    #[test]
    fn specificity_counts_ids_classes_and_types() {
        assert_eq!(selector("*").specificity, Specificity(0, 0, 0));
        assert_eq!(selector("ul li").specificity, Specificity(0, 0, 2));
        assert_eq!(selector("ul > li.x:first-child").specificity, Specificity(0, 2, 2));
        assert_eq!(selector("#a [b] .c").specificity, Specificity(1, 2, 0));
        assert_eq!(selector(":is(#a, p) :where(#b)").specificity, Specificity(1, 0, 0));
    }

    #[test]
    fn invalid_selectors_invalidate_the_list() {
        let invalid = |css: &str| parse_selector_list(&parse_component_values(css)).is_err();
        assert!(invalid("p, :unknown-thing"));
        assert!(invalid("a > > b"));
        assert!(invalid("a >"));
        assert!(invalid("."));
        assert!(!invalid("a>b, c ~ d, e + f"));
    }

    fn page() -> (Document, NodeId, NodeId, NodeId) {
        use lhtml_dom::{Attribute, QualName};
        let mut d = Document::new(Url::parse("file:///t.html").unwrap());
        let html = d.create_element(QualName::html("html"), Vec::new());
        d.append_child(NodeId::DOCUMENT, html);
        let ul = d.create_element(QualName::html("ul"), vec![Attribute::new("class", "menu big")]);
        d.append_child(html, ul);
        let first = d.create_element(QualName::html("li"), vec![Attribute::new("id", "one")]);
        d.append_child(ul, first);
        let second = d.create_element(
            QualName::html("li"),
            vec![Attribute::new("lang", "en-GB"), Attribute::new("data-x", "abc")],
        );
        d.append_child(ul, second);
        (d, ul, first, second)
    }

    #[test]
    fn failing_descendant_and_sibling_searches_visit_each_state_once() {
        for via in [" ", " ~ "] {
            let mut doc = Document::new(Url::parse("file:///t.html").unwrap());
            let mut parent = NodeId::DOCUMENT;
            let mut node = parent;
            for _ in 0..20 {
                node = doc.create_element(lhtml_dom::QualName::html("p"), Vec::new());
                doc.append_child(parent, node);
                if via == " " {
                    parent = node;
                }
            }
            let subject = DomElement { doc: &doc, node };
            let cx = MatchingContext::default();
            let tail = format!("{via}p").repeat(9);
            let failing = selector(&format!("missing{tail}"));
            let bound = 20 * failing.compounds.len();
            let mut left = bound;
            assert_eq!(search(&failing, subject, &cx, &mut left), Some(false), "{via:?}");
            // One subject, then 19 + 18 + ... + 11 earlier candidates.
            assert_eq!(bound - left, 136);
            assert!(matches(&selector(&format!("p{tail}")), subject, &cx));
        }
    }

    #[test]
    fn incomplete_nested_search_cannot_satisfy_negation() {
        let (doc, _, _, node) = page();
        let subject = DomElement { doc: &doc, node };
        let cx = MatchingContext::default();
        let s = selector("li:not(:is(:where(li:nth-child(3))))");
        // Two type tests, four pseudo-classes and one sibling.
        let mut exact = 7;
        assert_eq!(search(&s, subject, &cx, &mut exact), Some(true));
        assert_eq!(exact, 0);
        let mut short = 6;
        assert_eq!(search(&s, subject, &cx, &mut short), None);
        assert_eq!(short, 0);
    }

    #[test]
    fn matching_walks_combinators() {
        let (d, ul, first, second) = page();
        let cx = MatchingContext::default();
        let el = |node| DomElement { doc: &d, node };
        assert!(matches(&selector("html .menu > li"), el(first), &cx));
        assert!(matches(&selector("li + li"), el(second), &cx));
        assert!(!matches(&selector("li + li"), el(first), &cx));
        assert!(matches(&selector("#one ~ li"), el(second), &cx));
        assert!(matches(&selector("ul.big.menu"), el(ul), &cx));
        assert!(matches(&selector("li:first-child"), el(first), &cx));
        assert!(matches(&selector("li:last-child:nth-child(2)"), el(second), &cx));
        assert!(matches(&selector("li:nth-child(odd)"), el(first), &cx));
        assert!(matches(&selector("li:not(#one)"), el(second), &cx));
        assert!(matches(&selector(":root"), el(d.document_element().unwrap()), &cx));
    }

    #[test]
    fn attribute_selectors_compare() {
        let (d, _, _, second) = page();
        let cx = MatchingContext::default();
        let el = DomElement { doc: &d, node: second };
        assert!(matches(&selector("[lang|=en]"), el, &cx));
        assert!(matches(&selector("[data-x^=a][data-x$=c][data-x*=b]"), el, &cx));
        assert!(matches(&selector("[data-x=ABC i]"), el, &cx));
        assert!(!matches(&selector("[data-x=ABC]"), el, &cx));
    }

    #[test]
    fn quirks_mode_matches_classes_without_case() {
        let (d, ul, _, _) = page();
        let quirks = MatchingContext {
            quirks_mode: QuirksMode::Quirks,
        };
        let el = DomElement { doc: &d, node: ul };
        assert!(matches(&selector(".MENU"), el, &quirks));
        assert!(!matches(&selector(".MENU"), el, &MatchingContext::default()));
    }
}
