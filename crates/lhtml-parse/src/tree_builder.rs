//! Tree construction (HTML 13.2.6): tokens in, the `lhtml-dom` tree out.
//!
//! The interface is the standard's: [`InsertionMode`] with all of its modes, and a builder
//! that takes one token at a time and tells the tokenizer when to switch state; its hooks
//! for the tokenizer (the adjusted current node, for CDATA sections) and for the parser
//! ("change the encoding", for a `<meta>` past the prescan's 1,024 bytes); and the fragment
//! case ([`TreeBuilder::new_fragment`], HTML 13.4, html5lib-tests' `#document-fragment`).
//!
//! The implementation in 0.1.0 is a stub for well-formed pages. It follows the standard
//! for the modes a page passes through on its way to its body (initial, before html,
//! before head, in head, in head noscript, after head, text, after body, after after body),
//! and handles the body with a simplified "in body": `p`, list items, headings and buttons
//! closed as the standard closes them, void and raw text elements, `form`, `template`
//! contents, SVG and MathML elements in their namespaces, and tables given their implied
//! `tbody` and `tr`. Not yet: the list of active formatting elements and the adoption agency
//! (misnested `<b><i></b></i>`), foster parenting, the table, select, frameset and template
//! modes, and the remaining foreign content rules. They come with the full algorithm (T32).
//! The fragment case starts in the mode its context resets to and otherwise runs the same
//! stub.

use lhtml_dom::{Attribute, Doctype, Document, Element, Namespace, NodeId, QualName};

use crate::errors::{ParseError, ParseErrorCode, SourcePosition};
use crate::quirks::{DoctypeInfo, quirks_mode_for_doctype, quirks_mode_without_doctype};
use crate::tokenizer::{Tag, Token, TokenizerState};

/// Every insertion mode of the Living Standard (13.2.4.1): 21, since it removed "in select"
/// and "in select in table" (a `select`'s contents are parsed "in body").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InsertionMode {
    Initial,
    BeforeHtml,
    BeforeHead,
    InHead,
    InHeadNoscript,
    AfterHead,
    InBody,
    Text,
    InTable,
    InTableText,
    InCaption,
    InColumnGroup,
    InTableBody,
    InRow,
    InCell,
    InTemplate,
    AfterBody,
    InFrameset,
    AfterFrameset,
    AfterAfterBody,
    AfterAfterFrameset,
}

/// The tokenizer's first state for a fragment parsed in this context (HTML 13.4: RCDATA in
/// `title` and `textarea`, RAWTEXT in `style`, `xmp`, `iframe`, `noembed` and `noframes`,
/// script data in `script`, PLAINTEXT in `plaintext`, data elsewhere; `noscript` is data,
/// since the scripting flag is off).
pub fn fragment_tokenizer_state(context: &QualName) -> TokenizerState {
    if context.ns != Namespace::Html {
        return TokenizerState::Data;
    }
    match context.local.as_str() {
        "title" | "textarea" => TokenizerState::RcData,
        "style" | "xmp" | "iframe" | "noembed" | "noframes" => TokenizerState::RawText,
        "script" => TokenizerState::ScriptData,
        "plaintext" => TokenizerState::PlainText,
        _ => TokenizerState::Data,
    }
}

/// The deepest the tree builder nests elements: once this many elements are open, new
/// nodes go beside the current node instead of inside it (Blink and WebKit do the same at
/// 512, `kMaximumHTMLParserDOMTreeDepth`). Every stage after the parser walks the tree, and
/// a tree this shallow fits the stack they run on (`lhtml-engine`'s `ENGINE_STACK_SIZE`); the
/// box tree builder flattens deeper trees that do not come from the parser.
pub const MAX_TREE_DEPTH: usize = 512;

/// What the tree builder needs to know about the document being parsed.
#[derive(Clone, Copy, Debug, Default)]
pub struct TreeBuilderOptions {
    /// An `iframe` `srcdoc` document is never in quirks mode.
    pub iframe_srcdoc: bool,
    pub limits: crate::TreeLimits,
}

/// The kinds of "has an element in ... scope".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Default,
    ListItem,
    Button,
    Table,
}

/// What became of a token in one mode.
enum Step {
    Done,
    Reprocess(Token),
    /// Reprocessed by the insertion mode's rules, not foreign content's (after a start tag
    /// broke out of foreign content: in the fragment case the adjusted current node can
    /// still be foreign).
    ReprocessHtml(Token),
}

fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{c}' | '\r' | ' ')
}

/// Splits a character token into its leading whitespace and the rest.
fn split_leading_space(text: &str) -> (&str, &str) {
    let end = text.find(|c: char| !is_space(c)).unwrap_or(text.len());
    text.split_at(end)
}

const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "header",
    "hgroup",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "search",
    "section",
    "summary",
    "ul",
];

const HEADINGS: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6"];

const IMPLIED_END: &[&str] = &["dd", "dt", "li", "optgroup", "option", "p", "rb", "rp", "rt", "rtc"];

const FORMATTING: &[&str] = &[
    "a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u",
];

const TABLE_PARTS: &[&str] = &[
    "caption", "col", "colgroup", "tbody", "td", "tfoot", "th", "thead", "tr",
];

/// HTML elements that are "special" (13.2.4.2).
fn is_special(element: &Element) -> bool {
    let local = element.name.local.as_str();
    match element.name.ns {
        Namespace::Html => matches!(
            local,
            "address"
                | "applet"
                | "area"
                | "article"
                | "aside"
                | "base"
                | "basefont"
                | "bgsound"
                | "blockquote"
                | "body"
                | "br"
                | "button"
                | "caption"
                | "center"
                | "col"
                | "colgroup"
                | "dd"
                | "details"
                | "dir"
                | "div"
                | "dl"
                | "dt"
                | "embed"
                | "fieldset"
                | "figcaption"
                | "figure"
                | "footer"
                | "form"
                | "frame"
                | "frameset"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "head"
                | "header"
                | "hgroup"
                | "hr"
                | "html"
                | "iframe"
                | "img"
                | "input"
                | "keygen"
                | "li"
                | "link"
                | "listing"
                | "main"
                | "marquee"
                | "menu"
                | "meta"
                | "nav"
                | "noembed"
                | "noframes"
                | "noscript"
                | "object"
                | "ol"
                | "p"
                | "param"
                | "plaintext"
                | "pre"
                | "script"
                | "search"
                | "section"
                | "select"
                | "source"
                | "style"
                | "summary"
                | "table"
                | "tbody"
                | "td"
                | "template"
                | "textarea"
                | "tfoot"
                | "th"
                | "thead"
                | "title"
                | "tr"
                | "track"
                | "ul"
                | "wbr"
                | "xmp"
        ),
        Namespace::MathMl => matches!(local, "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml"),
        Namespace::Svg => matches!(local, "foreignObject" | "desc" | "title"),
        _ => false,
    }
}

/// SVG element names the tokenizer lowercased, given back their case (13.2.6.5).
fn adjust_svg_tag_name(name: &str) -> &str {
    const NAMES: &[&str] = &[
        "altGlyph",
        "altGlyphDef",
        "altGlyphItem",
        "animateColor",
        "animateMotion",
        "animateTransform",
        "clipPath",
        "feBlend",
        "feColorMatrix",
        "feComponentTransfer",
        "feComposite",
        "feConvolveMatrix",
        "feDiffuseLighting",
        "feDisplacementMap",
        "feDistantLight",
        "feDropShadow",
        "feFlood",
        "feFuncA",
        "feFuncB",
        "feFuncG",
        "feFuncR",
        "feGaussianBlur",
        "feImage",
        "feMerge",
        "feMergeNode",
        "feMorphology",
        "feOffset",
        "fePointLight",
        "feSpecularLighting",
        "feSpotLight",
        "feTile",
        "feTurbulence",
        "foreignObject",
        "glyphRef",
        "linearGradient",
        "radialGradient",
        "textPath",
    ];
    NAMES
        .iter()
        .find(|n| n.eq_ignore_ascii_case(name))
        .copied()
        .unwrap_or(name)
}

/// Start tags that leave foreign content for HTML (13.2.6.5).
fn breaks_out_of_foreign_content(tag: &Tag) -> bool {
    matches!(
        tag.name.as_str(),
        "b" | "big"
            | "blockquote"
            | "body"
            | "br"
            | "center"
            | "code"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "em"
            | "embed"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "head"
            | "hr"
            | "i"
            | "img"
            | "li"
            | "listing"
            | "menu"
            | "meta"
            | "nobr"
            | "ol"
            | "p"
            | "pre"
            | "ruby"
            | "s"
            | "small"
            | "span"
            | "strong"
            | "strike"
            | "sub"
            | "sup"
            | "table"
            | "tt"
            | "u"
            | "ul"
            | "var"
    ) || (tag.name == "font" && ["color", "face", "size"].iter().any(|a| tag.attr(a).is_some()))
}

/// The tree builder: one document, built a token at a time.
#[derive(Debug)]
pub struct TreeBuilder {
    doc: Document,
    options: TreeBuilderOptions,
    text_bytes: usize,
    limit_reached: Option<crate::TreeLimit>,
    mode: InsertionMode,
    original_mode: InsertionMode,
    open: Vec<NodeId>,
    head: Option<NodeId>,
    form: Option<NodeId>,
    /// The modes to return to when each open `template` ends (the standard's stack of
    /// template insertion modes, simplified: the stub handles "in template" as "in body").
    template_modes: Vec<InsertionMode>,
    frameset_ok: bool,
    base_seen: bool,
    ignore_lf: bool,
    errors: Vec<ParseError>,
    position: SourcePosition,
    /// The fragment case's context element (made in the document, never inserted).
    context: Option<NodeId>,
    /// The first encoding a `<meta>` asked for.
    encoding_request: Option<&'static encoding_rs::Encoding>,
}

// An HTML template owns a second arena node for its contents.
fn element_slots(name: &QualName) -> usize {
    1 + usize::from(name.ns == Namespace::Html && name.local == "template")
}

impl TreeBuilder {
    pub fn new(doc: Document, options: TreeBuilderOptions) -> TreeBuilder {
        let text_bytes = (0..doc.len())
            .filter_map(|i| doc.node_id(i))
            .map(|id| match doc.data(id) {
                lhtml_dom::NodeData::Text(text) | lhtml_dom::NodeData::Comment(text) => text.len(),
                _ => 0,
            })
            .sum();
        let mut builder = TreeBuilder {
            doc,
            text_bytes,
            limit_reached: None,
            options,
            mode: InsertionMode::Initial,
            original_mode: InsertionMode::Initial,
            open: Vec::new(),
            head: None,
            form: None,
            template_modes: Vec::new(),
            frameset_ok: true,
            base_seen: false,
            ignore_lf: false,
            errors: Vec::new(),
            position: SourcePosition::default(),
            context: None,
            encoding_request: None,
        };
        builder.fits(0, 0);
        builder
    }

    /// The fragment case (HTML 13.4, the fragment parsing algorithm's steps for the tree
    /// builder): an `html` element as the document's root, the context element known but not
    /// inserted, and the insertion mode reset from it. The fragment is the root's children
    /// ([`TreeBuilder::fragment_root`]). The tokenizer's first state is the caller's
    /// ([`fragment_tokenizer_state`]).
    pub fn new_fragment(doc: Document, options: TreeBuilderOptions, context: QualName) -> TreeBuilder {
        let local = context.local.clone();
        let html_context = context.ns == Namespace::Html;
        let mut builder = TreeBuilder::new(doc, options);
        if !builder.fits(element_slots(&context) + 1, 0) {
            return builder;
        }
        let context = builder.doc.create_element(context, Vec::new());
        let root = builder.doc.create_element(QualName::html("html"), Vec::new());
        builder.doc.append_child(NodeId::DOCUMENT, root);
        builder.open.push(root);
        builder.context = Some(context);
        if html_context && local == "template" {
            builder.template_modes.push(InsertionMode::InTemplate);
        }
        // "reset the insertion mode appropriately" with the context as its last node
        builder.mode = match (html_context, local.as_str()) {
            (true, "template") => InsertionMode::InTemplate,
            (true, "frameset") => InsertionMode::InFrameset,
            (true, "html") => InsertionMode::BeforeHead,
            _ => InsertionMode::InBody,
        };
        builder
    }

    /// The fragment's parent: the root `html` element, in the fragment case.
    pub fn fragment_root(&self) -> Option<NodeId> {
        self.context.and_then(|_| self.open.first().copied())
    }

    /// The adjusted current node: the context element in the fragment case while only the
    /// root is open, the current node otherwise.
    fn adjusted_current(&self) -> Option<NodeId> {
        match self.context {
            Some(context) if self.open.len() == 1 => Some(context),
            _ => self.current(),
        }
    }

    /// The tokenizer's CDATA hook (13.2.5.42): whether there is an adjusted current node and
    /// it is not an element in the HTML namespace.
    pub fn adjusted_current_node_is_foreign(&self) -> bool {
        self.adjusted_current()
            .and_then(|node| self.doc.element(node))
            .is_some_and(|e| e.name.ns != Namespace::Html)
    }

    /// The first encoding a `<meta>` asked for ("change the encoding", 13.2.6.4.4): the
    /// parser changes to it while its confidence is tentative.
    pub fn encoding_request(&self) -> Option<&'static encoding_rs::Encoding> {
        self.encoding_request
    }

    /// The current insertion mode.
    pub fn mode(&self) -> InsertionMode {
        self.mode
    }

    /// The document so far.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Processes one token found at `position`; returns the state the tokenizer must switch
    /// to, if the token asks for one.
    pub fn process(&mut self, token: Token, position: SourcePosition) -> Option<TokenizerState> {
        self.position = position;
        let mut token = token;
        if std::mem::take(&mut self.ignore_lf)
            && let Token::Characters(text) = &mut token
            && text.starts_with('\n')
        {
            text.remove(0);
            if text.is_empty() {
                return None;
            }
        }
        let mut switch = None;
        let mut next = Some((token, false));
        // a token is reprocessed a handful of times at most; the bound keeps a stub's
        // mistake from hanging a page
        for _ in 0..32 {
            if self.limit_reached.is_some() {
                break;
            }
            let Some((token, html)) = next.take() else {
                break;
            };
            let step = if html {
                self.by_mode(token, &mut switch)
            } else {
                self.dispatch(token, &mut switch)
            };
            next = match step {
                Step::Done => None,
                Step::Reprocess(token) => Some((token, false)),
                Step::ReprocessHtml(token) => Some((token, true)),
            };
        }
        switch
    }

    /// The document and the tree construction errors.
    pub fn finish(self) -> (Document, Vec<ParseError>) {
        (self.doc, self.errors)
    }

    // ---- the dispatcher ----

    fn dispatch(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        if self.use_foreign_rules(&token) {
            return self.foreign_content(token);
        }
        self.by_mode(token, switch)
    }

    /// The current insertion mode's rules.
    fn by_mode(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        match self.mode {
            InsertionMode::Initial => self.initial(token),
            InsertionMode::BeforeHtml => self.before_html(token),
            InsertionMode::BeforeHead => self.before_head(token),
            InsertionMode::InHead => self.in_head(token, switch),
            InsertionMode::InHeadNoscript => self.in_head_noscript(token, switch),
            InsertionMode::AfterHead => self.after_head(token, switch),
            InsertionMode::Text => self.text(token),
            InsertionMode::AfterBody => self.after_body(token, switch),
            InsertionMode::AfterAfterBody => self.after_after_body(token, switch),
            // the stub handles every other mode as "in body"
            _ => self.in_body(token, switch),
        }
    }

    fn use_foreign_rules(&self, token: &Token) -> bool {
        let Some(element) = self.adjusted_current().and_then(|c| self.doc.element(c)) else {
            return false;
        };
        let local = element.name.local.as_str();
        match element.name.ns {
            Namespace::Html => false,
            Namespace::Svg if matches!(local, "foreignObject" | "desc" | "title") => {
                !matches!(token, Token::StartTag(_) | Token::Characters(_) | Token::Eof)
            }
            Namespace::MathMl if matches!(local, "mi" | "mo" | "mn" | "ms" | "mtext") => match token {
                Token::StartTag(tag) => matches!(tag.name.as_str(), "mglyph" | "malignmark"),
                Token::Characters(_) | Token::Eof => false,
                _ => true,
            },
            Namespace::MathMl if local == "annotation-xml" => match token {
                Token::StartTag(tag) => tag.name != "svg",
                Token::Eof => false,
                _ => true,
            },
            _ => !matches!(token, Token::Eof),
        }
    }

    // ---- inserting nodes ----

    fn current(&self) -> Option<NodeId> {
        self.open.last().copied()
    }

    fn error(&mut self, what: &str) {
        self.errors.push(ParseError {
            code: ParseErrorCode::TreeConstruction(what.to_string()),
            position: self.position,
        });
    }

    /// The appropriate place for inserting a node: the current node, or a `template`'s
    /// contents (foster parenting comes with the table modes). Past [`MAX_TREE_DEPTH`] open
    /// elements, the current node's parent instead: what follows goes beside the current
    /// node rather than inside it, so the tree never nests deeper than the limit (Blink's
    /// and WebKit's `kMaximumHTMLParserDOMTreeDepth`, 512).
    fn insertion_parent(&self) -> NodeId {
        let depth = self.open.len().min(MAX_TREE_DEPTH);
        let Some(&node) = self.open[..depth].last() else {
            return NodeId::DOCUMENT;
        };
        self.doc.element(node).and_then(|e| e.template_contents).unwrap_or(node)
    }

    pub fn limit_reached(&self) -> Option<crate::TreeLimit> {
        self.limit_reached
    }

    /// Charge an insertion before allocating or extending anything. Once one fails, the
    /// partial tree is final, including during implied insertions for the same token.
    fn fits(&mut self, nodes: usize, bytes: usize) -> bool {
        if self.limit_reached.is_some() {
            return false;
        }
        let limits = self.options.limits;
        if self.doc.len().saturating_add(nodes) > limits.max_nodes.max(1) {
            self.limit_reached = Some(crate::TreeLimit::Nodes);
            self.error("tree node limit reached");
        } else if self.text_bytes.saturating_add(bytes) > limits.max_text_bytes {
            self.limit_reached = Some(crate::TreeLimit::TextBytes);
            self.error("tree text byte limit reached");
        } else {
            self.text_bytes += bytes;
            return true;
        }
        false
    }

    fn insert_element(&mut self, name: QualName, attrs: Vec<Attribute>) -> Option<NodeId> {
        if !self.fits(element_slots(&name), 0) {
            return None;
        }
        let parent = self.insertion_parent();
        let id = self.doc.create_element(name, attrs);
        self.doc.append_child(parent, id);
        // At the limit consecutive insertions are siblings. Keep the newest one
        // current, but discard its previous sibling from scope searches.
        if self.open.len() > MAX_TREE_DEPTH
            && let Some(previous) = self.open.pop()
            && self.doc.is_html_element(previous, "template")
        {
            self.template_modes.pop();
        }
        self.open.push(id);
        Some(id)
    }

    fn insert_html(&mut self, tag: Tag) -> Option<NodeId> {
        let id = self.insert_element(QualName::html(tag.name), tag.attrs)?;
        if self.doc.is_html_element(id, "base") {
            self.set_base_url(id);
        }
        Some(id)
    }

    /// A void element: inserted, then popped at once.
    fn insert_void(&mut self, tag: Tag) {
        if self.insert_html(tag).is_some() {
            self.open.pop();
        }
    }

    fn insert_text(&mut self, text: &str) {
        let parent = self.insertion_parent();
        if text.is_empty() || parent == NodeId::DOCUMENT {
            return;
        }
        let merges = self
            .doc
            .last_child(parent)
            .is_some_and(|id| self.doc.text(id).is_some());
        if self.fits(usize::from(!merges), text.len()) {
            self.doc.append_text(parent, text);
        }
    }

    fn insert_comment(&mut self, text: String, parent: Option<NodeId>) {
        let parent = parent.unwrap_or_else(|| self.insertion_parent());
        if !self.fits(1, text.len()) {
            return;
        }
        let id = self.doc.create_comment(text);
        self.doc.append_child(parent, id);
    }

    /// The first `<base href>` freezes the document's base URL (`data:` and `javascript:`
    /// ones are refused, as the standard says).
    fn set_base_url(&mut self, base: NodeId) {
        if self.base_seen {
            return;
        }
        let Some(href) = self.doc.attr(base, "href").map(str::to_string) else {
            return;
        };
        self.base_seen = true;
        if let Ok(url) = self.doc.url().join(href.trim())
            && url.scheme() != "data"
            && url.scheme() != "javascript"
        {
            self.doc.set_base_url(url);
        }
    }

    /// The generic raw text and RCDATA element parsing algorithms.
    fn raw_text_element(&mut self, tag: Tag, state: TokenizerState, switch: &mut Option<TokenizerState>) {
        self.insert_html(tag);
        *switch = Some(state);
        self.original_mode = self.mode;
        self.mode = InsertionMode::Text;
    }

    // ---- the stack of open elements ----

    fn is_scope_boundary(&self, element: &Element, scope: Scope) -> bool {
        let local = element.name.local.as_str();
        let html = element.name.ns == Namespace::Html;
        if scope == Scope::Table {
            return html && matches!(local, "html" | "table" | "template");
        }
        let base = match element.name.ns {
            Namespace::Html => matches!(
                local,
                "applet" | "caption" | "html" | "table" | "td" | "th" | "marquee" | "object" | "template"
            ),
            Namespace::MathMl => matches!(local, "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml"),
            Namespace::Svg => matches!(local, "foreignObject" | "desc" | "title"),
            _ => false,
        };
        base || (scope == Scope::ListItem && html && matches!(local, "ol" | "ul"))
            || (scope == Scope::Button && html && local == "button")
    }

    fn in_scope(&self, names: &[&str], scope: Scope) -> bool {
        for &node in self.open.iter().rev() {
            let Some(element) = self.doc.element(node) else {
                continue;
            };
            if element.name.ns == Namespace::Html && names.contains(&element.name.local.as_str()) {
                return true;
            }
            if self.is_scope_boundary(element, scope) {
                return false;
            }
        }
        false
    }

    fn current_is(&self, names: &[&str]) -> bool {
        self.current()
            .and_then(|c| self.doc.element(c))
            .is_some_and(|e| e.name.ns == Namespace::Html && names.contains(&e.name.local.as_str()))
    }

    fn generate_implied_end_tags(&mut self, except: Option<&str>) {
        while let Some(element) = self.current().and_then(|c| self.doc.element(c)) {
            let local = element.name.local.as_str();
            if element.name.ns != Namespace::Html || !IMPLIED_END.contains(&local) || Some(local) == except {
                break;
            }
            self.open.pop();
        }
    }

    /// Pops elements until an HTML element named one of `names` has been popped.
    fn pop_until(&mut self, names: &[&str]) {
        while let Some(node) = self.open.pop() {
            if self
                .doc
                .element(node)
                .is_some_and(|e| e.name.ns == Namespace::Html && names.contains(&e.name.local.as_str()))
            {
                break;
            }
        }
    }

    /// Pops elements while the current node is not one of `names`.
    fn pop_to(&mut self, names: &[&str]) {
        while !self.current_is(names) && self.open.len() > 1 {
            self.open.pop();
        }
    }

    fn close_p(&mut self) {
        if self.in_scope(&["p"], Scope::Button) {
            self.generate_implied_end_tags(Some("p"));
            self.pop_until(&["p"]);
        }
    }

    /// The end tag of an element that is not special: the nearest open element of that name
    /// is closed, unless a special element is in the way (13.2.6.4.7, "any other end tag").
    fn any_other_end_tag(&mut self, name: &str) {
        for i in (0..self.open.len()).rev() {
            let Some(element) = self.doc.element(self.open[i]) else {
                continue;
            };
            if element.name.ns == Namespace::Html && element.name.local == name {
                self.generate_implied_end_tags(Some(name));
                if self.open.len() != i + 1 {
                    self.error("end tag closes elements left open");
                }
                self.open.truncate(i);
                return;
            }
            if is_special(element) {
                self.error("end tag with no matching open element");
                return;
            }
        }
    }

    fn template_on_stack(&self) -> bool {
        self.open.iter().any(|&n| self.doc.is_html_element(n, "template"))
    }

    // ---- the modes ----

    fn initial(&mut self, token: Token) -> Step {
        match token {
            Token::Characters(text) => {
                let (_, rest) = split_leading_space(&text);
                if rest.is_empty() {
                    return Step::Done;
                }
                self.initial_anything_else(Token::Characters(rest.to_string()))
            }
            Token::Comment(text) => {
                self.insert_comment(text, Some(NodeId::DOCUMENT));
                Step::Done
            }
            Token::Doctype(doctype) => {
                let info = DoctypeInfo {
                    name: doctype.name.as_deref(),
                    public_id: doctype.public_id.as_deref(),
                    system_id: doctype.system_id.as_deref(),
                    force_quirks: doctype.force_quirks,
                };
                let mode = quirks_mode_for_doctype(&info, self.options.iframe_srcdoc);
                if !self.fits(1, 0) {
                    return Step::Done;
                }
                let node = self.doc.create_doctype(Doctype {
                    name: doctype.name.unwrap_or_default(),
                    public_id: doctype.public_id.unwrap_or_default(),
                    system_id: doctype.system_id.unwrap_or_default(),
                });
                self.doc.append_child(NodeId::DOCUMENT, node);
                self.doc.set_quirks_mode(mode);
                self.mode = InsertionMode::BeforeHtml;
                Step::Done
            }
            token => self.initial_anything_else(token),
        }
    }

    fn initial_anything_else(&mut self, token: Token) -> Step {
        if !self.options.iframe_srcdoc {
            self.error("missing DOCTYPE");
        }
        self.doc
            .set_quirks_mode(quirks_mode_without_doctype(self.options.iframe_srcdoc));
        self.mode = InsertionMode::BeforeHtml;
        Step::Reprocess(token)
    }

    fn before_html(&mut self, token: Token) -> Step {
        match token {
            Token::Doctype(_) => self.error("unexpected DOCTYPE"),
            Token::Comment(text) => self.insert_comment(text, Some(NodeId::DOCUMENT)),
            Token::Characters(text) => {
                let (_, rest) = split_leading_space(&text);
                if !rest.is_empty() {
                    return self.implied_html(Token::Characters(rest.to_string()));
                }
            }
            Token::StartTag(tag) if tag.name == "html" => {
                self.insert_element(QualName::html("html"), tag.attrs);
                self.mode = InsertionMode::BeforeHead;
            }
            Token::EndTag(tag) if !matches!(tag.name.as_str(), "head" | "body" | "html" | "br") => {
                self.error("unexpected end tag before html");
            }
            token => return self.implied_html(token),
        }
        Step::Done
    }

    fn implied_html(&mut self, token: Token) -> Step {
        self.insert_element(QualName::html("html"), Vec::new());
        self.mode = InsertionMode::BeforeHead;
        Step::Reprocess(token)
    }

    fn before_head(&mut self, token: Token) -> Step {
        match token {
            Token::Characters(text) => {
                let (_, rest) = split_leading_space(&text);
                if !rest.is_empty() {
                    return self.implied_head(Token::Characters(rest.to_string()));
                }
            }
            Token::Comment(text) => self.insert_comment(text, None),
            Token::Doctype(_) => self.error("unexpected DOCTYPE"),
            Token::StartTag(tag) if tag.name == "html" => {
                return self.in_body(Token::StartTag(tag), &mut None);
            }
            Token::StartTag(tag) if tag.name == "head" => {
                self.head = self.insert_html(tag);
                self.mode = InsertionMode::InHead;
            }
            Token::EndTag(tag) if !matches!(tag.name.as_str(), "head" | "body" | "html" | "br") => {
                self.error("unexpected end tag before head");
            }
            token => return self.implied_head(token),
        }
        Step::Done
    }

    fn implied_head(&mut self, token: Token) -> Step {
        self.head = self.insert_element(QualName::html("head"), Vec::new());
        self.mode = InsertionMode::InHead;
        Step::Reprocess(token)
    }

    fn in_head(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        match token {
            Token::Characters(text) => {
                let (space, rest) = split_leading_space(&text);
                self.insert_text(space);
                if !rest.is_empty() {
                    return self.leave_head(Token::Characters(rest.to_string()));
                }
            }
            Token::Comment(text) => self.insert_comment(text, None),
            Token::Doctype(_) => self.error("unexpected DOCTYPE"),
            Token::StartTag(tag) => match tag.name.as_str() {
                "html" => return self.in_body(Token::StartTag(tag), switch),
                "base" | "basefont" | "bgsound" | "link" => self.insert_void(tag),
                "meta" => {
                    if self.encoding_request.is_none() {
                        self.encoding_request = crate::encoding::meta_element_encoding(
                            tag.attr("charset"),
                            tag.attr("http-equiv"),
                            tag.attr("content"),
                        );
                    }
                    self.insert_void(tag);
                }
                "title" => self.raw_text_element(tag, TokenizerState::RcData, switch),
                "noscript" => {
                    // the scripting flag is off (crate::SCRIPTING): its contents are markup
                    self.insert_html(tag);
                    self.mode = InsertionMode::InHeadNoscript;
                }
                "noframes" | "style" => self.raw_text_element(tag, TokenizerState::RawText, switch),
                "script" => self.raw_text_element(tag, TokenizerState::ScriptData, switch),
                "template" => {
                    self.insert_html(tag);
                    self.frameset_ok = false;
                    self.template_modes.push(self.mode);
                    self.mode = InsertionMode::InTemplate;
                }
                "head" => self.error("a second head"),
                _ => return self.leave_head(Token::StartTag(tag)),
            },
            Token::EndTag(tag) => match tag.name.as_str() {
                "head" => {
                    self.open.pop();
                    self.mode = InsertionMode::AfterHead;
                }
                "template" => {
                    if self.template_on_stack() {
                        self.generate_implied_end_tags(None);
                        self.pop_until(&["template"]);
                        self.mode = self.template_modes.pop().unwrap_or(InsertionMode::InBody);
                    } else {
                        self.error("template end tag without a template");
                    }
                }
                "body" | "html" | "br" => return self.leave_head(Token::EndTag(tag)),
                _ => self.error("unexpected end tag in head"),
            },
            Token::Eof => return self.leave_head(Token::Eof),
        }
        Step::Done
    }

    fn leave_head(&mut self, token: Token) -> Step {
        if self.current_is(&["head"]) {
            self.open.pop();
        }
        self.mode = InsertionMode::AfterHead;
        Step::Reprocess(token)
    }

    fn in_head_noscript(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        match &token {
            Token::Doctype(_) => self.error("unexpected DOCTYPE"),
            Token::StartTag(tag) if tag.name == "html" => return self.in_body(token, switch),
            Token::EndTag(tag) if tag.name == "noscript" => {
                self.open.pop();
                self.mode = InsertionMode::InHead;
            }
            Token::Comment(_) => return self.in_head(token, switch),
            Token::Characters(text) if text.chars().all(is_space) => return self.in_head(token, switch),
            Token::StartTag(tag)
                if matches!(
                    tag.name.as_str(),
                    "basefont" | "bgsound" | "link" | "meta" | "noframes" | "style"
                ) =>
            {
                return self.in_head(token, switch);
            }
            Token::StartTag(tag) if matches!(tag.name.as_str(), "head" | "noscript") => {
                self.error("unexpected start tag in noscript");
            }
            Token::EndTag(tag) if tag.name != "br" => self.error("unexpected end tag in noscript"),
            _ => {
                self.error("unexpected token in noscript in head");
                self.open.pop();
                self.mode = InsertionMode::InHead;
                return Step::Reprocess(token);
            }
        }
        Step::Done
    }

    fn after_head(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        match token {
            Token::Characters(text) => {
                let (space, rest) = split_leading_space(&text);
                self.insert_text(space);
                if !rest.is_empty() {
                    return self.implied_body(Token::Characters(rest.to_string()));
                }
            }
            Token::Comment(text) => self.insert_comment(text, None),
            Token::Doctype(_) => self.error("unexpected DOCTYPE"),
            Token::StartTag(tag) => match tag.name.as_str() {
                "html" => return self.in_body(Token::StartTag(tag), switch),
                "body" => {
                    self.insert_html(tag);
                    self.frameset_ok = false;
                    self.mode = InsertionMode::InBody;
                }
                "frameset" => {
                    self.insert_html(tag);
                    self.mode = InsertionMode::InFrameset;
                }
                "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script" | "style" | "template"
                | "title" => {
                    self.error("head element after head");
                    let Some(head) = self.head else {
                        return self.implied_body(Token::StartTag(tag));
                    };
                    self.open.push(head);
                    let step = self.in_head(Token::StartTag(tag), switch);
                    if let Some(i) = self.open.iter().rposition(|&n| n == head) {
                        self.open.remove(i);
                    }
                    return step;
                }
                "head" => self.error("a second head"),
                _ => return self.implied_body(Token::StartTag(tag)),
            },
            Token::EndTag(tag) => match tag.name.as_str() {
                "template" => return self.in_head(Token::EndTag(tag), switch),
                "body" | "html" | "br" => return self.implied_body(Token::EndTag(tag)),
                _ => self.error("unexpected end tag after head"),
            },
            Token::Eof => return self.implied_body(Token::Eof),
        }
        Step::Done
    }

    fn implied_body(&mut self, token: Token) -> Step {
        self.insert_element(QualName::html("body"), Vec::new());
        self.mode = InsertionMode::InBody;
        Step::Reprocess(token)
    }

    fn text(&mut self, token: Token) -> Step {
        match token {
            Token::Characters(text) => {
                self.insert_text(&text);
                Step::Done
            }
            Token::Eof => {
                self.error("end of file in text");
                self.open.pop();
                self.mode = self.original_mode;
                Step::Reprocess(Token::Eof)
            }
            Token::EndTag(_) => {
                self.open.pop();
                self.mode = self.original_mode;
                Step::Done
            }
            token => {
                self.open.pop();
                self.mode = self.original_mode;
                Step::Reprocess(token)
            }
        }
    }

    fn after_body(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        match token {
            Token::Characters(text) if text.chars().all(is_space) => self.in_body(Token::Characters(text), switch),
            Token::Comment(text) => {
                let html = self.open.first().copied();
                self.insert_comment(text, html);
                Step::Done
            }
            Token::Doctype(_) => {
                self.error("unexpected DOCTYPE");
                Step::Done
            }
            Token::StartTag(tag) if tag.name == "html" => self.in_body(Token::StartTag(tag), switch),
            Token::EndTag(tag) if tag.name == "html" => {
                self.mode = InsertionMode::AfterAfterBody;
                Step::Done
            }
            Token::Eof => Step::Done,
            token => {
                self.error("content after the body");
                self.mode = InsertionMode::InBody;
                Step::Reprocess(token)
            }
        }
    }

    fn after_after_body(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        match token {
            Token::Comment(text) => {
                self.insert_comment(text, Some(NodeId::DOCUMENT));
                Step::Done
            }
            Token::Doctype(_) => self.in_body(token, switch),
            Token::Characters(text) if text.chars().all(is_space) => self.in_body(Token::Characters(text), switch),
            Token::StartTag(tag) if tag.name == "html" => self.in_body(Token::StartTag(tag), switch),
            Token::Eof => Step::Done,
            token => {
                self.error("content after the document");
                self.mode = InsertionMode::InBody;
                Step::Reprocess(token)
            }
        }
    }

    fn in_body(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        match token {
            Token::Characters(text) => {
                // U+0000 is a parse error and ignored here (the tokenizer emitted it)
                if text.contains('\0') {
                    self.error("U+0000 in body");
                }
                let text = text.replace('\0', "");
                if !text.chars().all(is_space) {
                    self.frameset_ok = false;
                }
                self.insert_text(&text);
            }
            Token::Comment(text) => self.insert_comment(text, None),
            Token::Doctype(_) => self.error("unexpected DOCTYPE"),
            Token::StartTag(tag) => return self.in_body_start(tag, switch),
            Token::EndTag(tag) => return self.in_body_end(tag, switch),
            Token::Eof => self.open.clear(),
        }
        Step::Done
    }

    fn in_body_start(&mut self, tag: Tag, switch: &mut Option<TokenizerState>) -> Step {
        let name = tag.name.clone();
        match name.as_str() {
            "html" => {
                self.error("a second html");
                if let Some(&html) = self.open.first() {
                    self.doc.add_missing_attributes(html, tag.attrs);
                }
            }
            "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script" | "style" | "template"
            | "title" => return self.in_head(Token::StartTag(tag), switch),
            "body" => {
                self.error("a second body");
                if let Some(&body) = self.open.get(1)
                    && self.doc.is_html_element(body, "body")
                {
                    self.frameset_ok = false;
                    self.doc.add_missing_attributes(body, tag.attrs);
                }
            }
            "frameset" => self.error("frameset in body"),
            n if BLOCKS.contains(&n) => {
                self.close_p();
                self.insert_html(tag);
            }
            n if HEADINGS.contains(&n) => {
                self.close_p();
                if self.current_is(HEADINGS) {
                    self.error("nested heading");
                    self.open.pop();
                }
                self.insert_html(tag);
            }
            "pre" | "listing" => {
                self.close_p();
                self.insert_html(tag);
                self.ignore_lf = true;
                self.frameset_ok = false;
            }
            "form" => {
                let in_template = self.template_on_stack();
                if self.form.is_some() && !in_template {
                    self.error("nested form");
                } else {
                    self.close_p();
                    let form = self.insert_html(tag);
                    if !in_template {
                        self.form = form;
                    }
                }
            }
            "li" | "dd" | "dt" => {
                self.frameset_ok = false;
                let closes: &[&str] = if name == "li" { &["li"] } else { &["dd", "dt"] };
                // from the current node down: the nearest open item is closed, unless a
                // special element other than address, div and p comes first
                let mut open_item = None;
                for &node in self.open.iter().rev() {
                    let Some(element) = self.doc.element(node) else {
                        continue;
                    };
                    let local = element.name.local.as_str();
                    let html = element.name.ns == Namespace::Html;
                    if html && closes.contains(&local) {
                        open_item = Some(local.to_string());
                        break;
                    }
                    if is_special(element) && !(html && matches!(local, "address" | "div" | "p")) {
                        break;
                    }
                }
                if let Some(item) = open_item {
                    self.generate_implied_end_tags(Some(&item));
                    self.pop_until(&[item.as_str()]);
                }
                self.close_p();
                self.insert_html(tag);
            }
            "plaintext" => {
                self.close_p();
                self.insert_html(tag);
                *switch = Some(TokenizerState::PlainText);
            }
            "button" => {
                if self.in_scope(&["button"], Scope::Default) {
                    self.error("nested button");
                    self.generate_implied_end_tags(None);
                    self.pop_until(&["button"]);
                }
                self.insert_html(tag);
                self.frameset_ok = false;
            }
            "a" => {
                if self.in_scope(&["a"], Scope::Default) {
                    self.error("nested a");
                    self.any_other_end_tag("a");
                }
                self.insert_html(tag);
            }
            n if FORMATTING.contains(&n) => {
                self.insert_html(tag);
            }
            "applet" | "marquee" | "object" => {
                self.insert_html(tag);
                self.frameset_ok = false;
            }
            "table" => {
                if self.doc.quirks_mode() != lhtml_dom::QuirksMode::Quirks {
                    self.close_p();
                }
                self.insert_html(tag);
                self.frameset_ok = false;
            }
            "area" | "br" | "embed" | "img" | "keygen" | "wbr" => {
                self.insert_void(tag);
                self.frameset_ok = false;
            }
            "input" => {
                if !tag.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")) {
                    self.frameset_ok = false;
                }
                self.insert_void(tag);
            }
            "param" | "source" | "track" => self.insert_void(tag),
            "hr" => {
                self.close_p();
                self.insert_void(tag);
                self.frameset_ok = false;
            }
            "image" => {
                self.error("image is img");
                let mut tag = tag;
                tag.name = "img".to_string();
                return Step::Reprocess(Token::StartTag(tag));
            }
            "textarea" => {
                self.ignore_lf = true;
                self.frameset_ok = false;
                self.raw_text_element(tag, TokenizerState::RcData, switch);
            }
            "xmp" => {
                self.close_p();
                self.frameset_ok = false;
                self.raw_text_element(tag, TokenizerState::RawText, switch);
            }
            "iframe" => {
                self.frameset_ok = false;
                self.raw_text_element(tag, TokenizerState::RawText, switch);
            }
            "noembed" => self.raw_text_element(tag, TokenizerState::RawText, switch),
            "select" => {
                self.insert_html(tag);
                self.frameset_ok = false;
            }
            "optgroup" | "option" => {
                if self.current_is(&["option"]) {
                    self.open.pop();
                }
                self.insert_html(tag);
            }
            "rb" | "rtc" | "rp" | "rt" => {
                if self.in_scope(&["ruby"], Scope::Default) {
                    let except = if matches!(name.as_str(), "rp" | "rt") {
                        Some("rtc")
                    } else {
                        None
                    };
                    self.generate_implied_end_tags(except);
                }
                self.insert_html(tag);
            }
            "math" | "svg" => {
                let ns = if name == "math" {
                    Namespace::MathMl
                } else {
                    Namespace::Svg
                };
                if self
                    .insert_element(QualName::new(ns, name.as_str()), tag.attrs)
                    .is_some()
                    && tag.self_closing
                {
                    self.open.pop();
                }
            }
            n if TABLE_PARTS.contains(&n) || n == "head" || n == "frame" => self.table_part_start(tag),
            _ => {
                self.insert_html(tag);
            }
        }
        Step::Done
    }

    /// Table parts in the stub's "in body": the table's implied `tbody` and `tr` (the table
    /// modes and foster parenting come with the full algorithm).
    fn table_part_start(&mut self, tag: Tag) {
        if !self.in_scope(&["table"], Scope::Table) || matches!(tag.name.as_str(), "head" | "frame") {
            self.error("table part outside a table");
            return;
        }
        match tag.name.as_str() {
            "caption" | "colgroup" | "tbody" | "thead" | "tfoot" => {
                self.pop_to(&["table", "template", "html"]);
                self.insert_html(tag);
            }
            "col" => {
                self.pop_to(&["table", "template", "html", "colgroup"]);
                if !self.current_is(&["colgroup"]) {
                    self.insert_element(QualName::html("colgroup"), Vec::new());
                }
                self.insert_void(tag);
            }
            "tr" => {
                self.pop_to(&["tbody", "thead", "tfoot", "table", "template", "html"]);
                if self.current_is(&["table"]) {
                    self.insert_element(QualName::html("tbody"), Vec::new());
                }
                self.insert_html(tag);
            }
            _ => {
                // td, th
                self.pop_to(&["tr", "tbody", "thead", "tfoot", "table", "template", "html"]);
                if self.current_is(&["table"]) {
                    self.insert_element(QualName::html("tbody"), Vec::new());
                }
                if !self.current_is(&["tr"]) {
                    self.insert_element(QualName::html("tr"), Vec::new());
                }
                self.insert_html(tag);
            }
        }
    }

    fn in_body_end(&mut self, tag: Tag, switch: &mut Option<TokenizerState>) -> Step {
        let name = tag.name.clone();
        match name.as_str() {
            "template" => return self.in_head(Token::EndTag(tag), switch),
            "body" | "html" => {
                if !self.in_scope(&["body"], Scope::Default) {
                    self.error("body end tag without a body");
                    return Step::Done;
                }
                self.mode = InsertionMode::AfterBody;
                if name == "html" {
                    return Step::Reprocess(Token::EndTag(tag));
                }
            }
            n if (BLOCKS.contains(&n) && n != "p") || matches!(n, "pre" | "listing" | "button") => {
                if !self.in_scope(&[n], Scope::Default) {
                    self.error("end tag without an open element");
                    return Step::Done;
                }
                self.generate_implied_end_tags(None);
                self.pop_until(&[n]);
            }
            "form" => {
                let form = self.form.take();
                if form.is_none() || !self.in_scope(&["form"], Scope::Default) {
                    self.error("form end tag without a form");
                    return Step::Done;
                }
                self.generate_implied_end_tags(None);
                self.pop_until(&["form"]);
            }
            "p" => {
                if !self.in_scope(&["p"], Scope::Button) {
                    self.error("p end tag without a p");
                    self.insert_element(QualName::html("p"), Vec::new());
                }
                self.close_p();
            }
            "li" | "dd" | "dt" => {
                let scope = if name == "li" { Scope::ListItem } else { Scope::Default };
                if !self.in_scope(&[name.as_str()], scope) {
                    self.error("end tag without an open element");
                    return Step::Done;
                }
                self.generate_implied_end_tags(Some(&name));
                self.pop_until(&[name.as_str()]);
            }
            n if HEADINGS.contains(&n) => {
                if !self.in_scope(HEADINGS, Scope::Default) {
                    self.error("heading end tag without a heading");
                    return Step::Done;
                }
                self.generate_implied_end_tags(None);
                self.pop_until(HEADINGS);
            }
            "applet" | "marquee" | "object" => {
                if self.in_scope(&[name.as_str()], Scope::Default) {
                    self.generate_implied_end_tags(None);
                    self.pop_until(&[name.as_str()]);
                }
            }
            "br" => {
                self.error("br end tag");
                self.insert_void(Tag {
                    name: "br".to_string(),
                    ..Tag::default()
                });
            }
            n if n == "table" || TABLE_PARTS.contains(&n) => {
                if self.in_scope(&[n], Scope::Table) {
                    self.pop_until(&[n]);
                } else {
                    self.error("table end tag without an open element");
                }
            }
            n => self.any_other_end_tag(n),
        }
        Step::Done
    }

    fn foreign_content(&mut self, token: Token) -> Step {
        match token {
            Token::Characters(text) => self.insert_text(&text.replace('\0', "\u{fffd}")),
            Token::Comment(text) => self.insert_comment(text, None),
            Token::Doctype(_) => self.error("unexpected DOCTYPE"),
            Token::StartTag(tag) if breaks_out_of_foreign_content(&tag) => {
                self.error("HTML start tag in foreign content");
                while let Some(element) = self.current().and_then(|c| self.doc.element(c)) {
                    let integration = matches!(
                        (element.name.ns, element.name.local.as_str()),
                        (Namespace::Svg, "foreignObject" | "desc" | "title")
                            | (Namespace::MathMl, "mi" | "mo" | "mn" | "ms" | "mtext")
                    );
                    if element.name.ns == Namespace::Html || integration {
                        break;
                    }
                    self.open.pop();
                }
                return Step::ReprocessHtml(Token::StartTag(tag));
            }
            Token::StartTag(tag) => {
                let ns = self
                    .adjusted_current()
                    .and_then(|c| self.doc.element(c))
                    .map_or(Namespace::Html, |e| e.name.ns);
                let local = if ns == Namespace::Svg {
                    adjust_svg_tag_name(&tag.name).to_string()
                } else {
                    tag.name.clone()
                };
                if self.insert_element(QualName::new(ns, local), tag.attrs).is_some() && tag.self_closing {
                    self.open.pop();
                }
            }
            Token::EndTag(tag) => {
                for i in (0..self.open.len()).rev() {
                    let Some(element) = self.doc.element(self.open[i]) else {
                        continue;
                    };
                    if element.name.ns == Namespace::Html {
                        return self.in_body_end(tag, &mut None);
                    }
                    if element.name.local.eq_ignore_ascii_case(&tag.name) {
                        self.open.truncate(i);
                        break;
                    }
                }
            }
            Token::Eof => self.open.clear(),
        }
        Step::Done
    }
}

#[cfg(test)]
mod tests {
    use url::Url;

    use crate::{ParseOptions, parse_str};

    fn dump(html: &str) -> String {
        let url = Url::parse("file:///t.html").unwrap();
        parse_str(html, url, &ParseOptions::default()).document.dump()
    }

    #[test]
    fn void_insert_at_the_node_limit_keeps_the_fragment_context() {
        use super::*;
        let url = Url::parse("file:///fragment.html").unwrap();
        let mut options = TreeBuilderOptions::default();
        options.limits.max_nodes = 3;
        let mut builder = TreeBuilder::new_fragment(Document::new(url), options, QualName::html("div"));
        let root = builder.fragment_root().unwrap();
        builder.process(
            Token::StartTag(Tag {
                name: "br".into(),
                attrs: vec![],
                self_closing: false,
            }),
            SourcePosition::default(),
        );
        assert_eq!(builder.limit_reached(), Some(crate::TreeLimit::Nodes));
        assert_eq!(builder.fragment_root(), Some(root));
    }

    #[test]
    fn an_empty_document_still_has_html_head_and_body() {
        assert_eq!(dump(""), "| <html>\n|   <head>\n|   <body>\n");
    }

    #[test]
    fn blocks_close_an_open_p() {
        assert_eq!(
            dump("<p>a<div>b</div>"),
            "| <html>\n|   <head>\n|   <body>\n|     <p>\n|       \"a\"\n|     <div>\n|       \"b\"\n"
        );
    }

    #[test]
    fn list_items_close_each_other() {
        assert_eq!(
            dump("<ul><li>a<li>b</ul>"),
            "| <html>\n|   <head>\n|   <body>\n|     <ul>\n|       <li>\n|         \"a\"\n|       <li>\n|         \"b\"\n"
        );
    }

    #[test]
    fn a_table_gets_its_implied_tbody_and_tr() {
        assert_eq!(
            dump("<table><td>x</table>"),
            "| <html>\n|   <head>\n|   <body>\n|     <table>\n|       <tbody>\n|         <tr>\n|           <td>\n|             \"x\"\n"
        );
    }

    #[test]
    fn svg_elements_are_in_the_svg_namespace() {
        assert_eq!(
            dump("<svg><foreignobject><p>x</p></foreignobject></svg>"),
            "| <html>\n|   <head>\n|   <body>\n|     <svg svg>\n|       <svg foreignObject>\n|         <p>\n|           \"x\"\n"
        );
    }

    #[test]
    fn a_template_holds_its_contents() {
        assert_eq!(
            dump("<template><b>x</b></template>"),
            "| <html>\n|   <head>\n|     <template>\n|       content\n|         <b>\n|           \"x\"\n|   <body>\n"
        );
    }

    #[test]
    fn the_newline_after_pre_is_dropped() {
        assert_eq!(
            dump("<pre>\nx</pre>"),
            "| <html>\n|   <head>\n|   <body>\n|     <pre>\n|       \"x\"\n"
        );
    }

    /// The deepest node's depth below the document node.
    fn depth(doc: &lhtml_dom::Document) -> usize {
        doc.descendants(lhtml_dom::NodeId::DOCUMENT)
            .map(|n| doc.ancestors(n).count())
            .max()
            .unwrap_or(0)
    }

    /// Ten thousand nested elements: past MAX_TREE_DEPTH they go beside the current node, so
    /// the tree stays shallow (every later stage walks it) and nothing is lost.
    #[test]
    fn ten_thousand_nested_elements_stop_nesting_at_the_limit() {
        let url = Url::parse("file:///deep.html").unwrap();
        for (open, close, elements) in [
            ("<div>", "</div>", 10_000),
            ("<span>", "</span>", 10_000),
            ("<table><tr><td>", "</td></tr></table>", 3_000),
        ] {
            let html = format!("<!doctype html>{}x{}", open.repeat(elements), close.repeat(elements));
            let doc = parse_str(&html, url.clone(), &ParseOptions::default()).document;
            // html, body, then elements to the limit; the text one below
            assert!(depth(&doc) <= super::MAX_TREE_DEPTH + 2, "{open}: {}", depth(&doc));
            let tag = &open[1..open.find('>').unwrap()];
            let found = doc
                .descendants(lhtml_dom::NodeId::DOCUMENT)
                .filter(|&n| doc.is_html_element(n, tag))
                .count();
            assert_eq!(found, elements, "{open}");
            assert_eq!(doc.text_content(lhtml_dom::NodeId::DOCUMENT), "x");
        }
    }
}
