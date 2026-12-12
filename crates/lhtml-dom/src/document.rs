//! The arena, its mutations and its traversal.

use url::Url;

use crate::QuirksMode;
use crate::node::{Attribute, Doctype, Element, Namespace, Node, NodeData, NodeId, QualName};

/// Parser arena limits. The document node occupies the first slot.
#[derive(Clone, Copy, Debug)]
pub struct TreeLimits {
    /// All arena nodes, including the document (the minimum effective limit is one).
    pub max_nodes: usize,
    /// UTF-8 bytes in text, comments, attribute qualified names and attribute values.
    pub max_text_bytes: usize,
}

impl Default for TreeLimits {
    fn default() -> Self {
        Self {
            max_nodes: 262_144,
            max_text_bytes: 64 * 1024 * 1024,
        }
    }
}

/// Settings retained for subsequent HTML fragment parsing and checked export.
#[derive(Clone, Copy, Debug, Default)]
pub struct TreeBuilderOptions {
    /// An iframe srcdoc document is never in quirks mode.
    pub iframe_srcdoc: bool,
    pub limits: TreeLimits,
}

/// One document: every node in an arena, the document node first, with what the parser
/// learned about the document as a whole.
#[derive(Clone, Debug)]
pub struct Document {
    nodes: Vec<Node>,
    url: Url,
    base_url: Option<Url>,
    quirks_mode: QuirksMode,
    tree_builder_options: TreeBuilderOptions,
    content_type: String,
    encoding: String,
}

impl Document {
    /// An empty document at `url`: the document node alone, in no-quirks mode, typed
    /// `text/html` and encoded as UTF-8 until the parser says otherwise.
    pub fn new(url: Url) -> Document {
        Document {
            nodes: vec![Node::new(NodeData::Document)],
            url,
            base_url: None,
            quirks_mode: QuirksMode::NoQuirks,
            tree_builder_options: TreeBuilderOptions::default(),
            content_type: "text/html".to_string(),
            encoding: "UTF-8".to_string(),
        }
    }

    // ---- the document as a whole ----

    /// The document's address.
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// The URL relative references resolve against: the frozen base URL of the first
    /// `<base href>`, or the document's own URL.
    pub fn base_url(&self) -> &Url {
        self.base_url.as_ref().unwrap_or(&self.url)
    }

    /// Sets the frozen base URL (the parser's `<base href>`, the first one only).
    pub fn set_base_url(&mut self, base: Url) {
        self.base_url = Some(base);
    }

    pub fn tree_builder_options(&self) -> TreeBuilderOptions {
        self.tree_builder_options
    }

    pub fn set_tree_builder_options(&mut self, options: TreeBuilderOptions) {
        self.tree_builder_options = options;
    }

    pub fn quirks_mode(&self) -> QuirksMode {
        self.quirks_mode
    }

    pub fn set_quirks_mode(&mut self, mode: QuirksMode) {
        self.quirks_mode = mode;
    }

    /// The document's media type (`text/html` for every document the parser makes).
    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    pub fn set_content_type(&mut self, content_type: impl Into<String>) {
        self.content_type = content_type.into();
    }

    /// The name of the encoding the document's bytes were decoded with (`UTF-8`,
    /// `windows-1252`, ...).
    pub fn encoding(&self) -> &str {
        &self.encoding
    }

    pub fn set_encoding(&mut self, encoding: impl Into<String>) {
        self.encoding = encoding.into();
    }

    /// How many nodes the arena holds, detached ones included.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the arena holds the document node alone.
    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 1
    }

    pub fn node_id(&self, index: usize) -> Option<NodeId> {
        (index < self.nodes.len()).then(|| NodeId::from_index(index))
    }

    // ---- reading nodes ----

    /// The node with this id. Ids come from this document, so a foreign id is a bug and
    /// panics.
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    pub fn data(&self, id: NodeId) -> &NodeData {
        &self.nodes[id.index()].data
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.index()].parent
    }

    pub fn first_child(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.index()].first_child
    }

    pub fn last_child(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.index()].last_child
    }

    pub fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.index()].next_sibling
    }

    pub fn prev_sibling(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id.index()].prev_sibling
    }

    /// The element at `id`, if the node is one.
    pub fn element(&self, id: NodeId) -> Option<&Element> {
        match &self.nodes[id.index()].data {
            NodeData::Element(element) => Some(element),
            _ => None,
        }
    }

    /// The element at `id` to change in place (its attributes), if the node is one.
    pub fn element_mut(&mut self, id: NodeId) -> Option<&mut Element> {
        match &mut self.nodes[id.index()].data {
            NodeData::Element(element) => Some(element),
            _ => None,
        }
    }

    /// The text of a text node.
    pub fn text(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id.index()].data {
            NodeData::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Update generated text in place so repeated UI changes keep the same node ID.
    pub fn set_text(&mut self, id: NodeId, value: String) {
        if let NodeData::Text(s) = &mut self.nodes[id.index()].data {
            *s = value;
        }
    }

    pub fn is_element(&self, id: NodeId) -> bool {
        matches!(self.nodes[id.index()].data, NodeData::Element(_))
    }

    /// Whether the node is the HTML element with this local name.
    pub fn is_html_element(&self, id: NodeId, local: &str) -> bool {
        self.element(id).is_some_and(|e| e.is_html(local))
    }

    /// An element's local name.
    pub fn local_name(&self, id: NodeId) -> Option<&str> {
        self.element(id).map(|e| e.name.local.as_str())
    }

    /// The value of an element's attribute in no namespace.
    pub fn attr(&self, id: NodeId, local: &str) -> Option<&str> {
        self.element(id).and_then(|e| e.attr(local))
    }

    /// The document element: the document node's first element child (`html`).
    pub fn document_element(&self) -> Option<NodeId> {
        self.children(NodeId::DOCUMENT).find(|&c| self.is_element(c))
    }

    /// The `head` element: the document element's first child that is an HTML `head`.
    pub fn head(&self) -> Option<NodeId> {
        let html = self.document_element()?;
        self.children(html).find(|&c| self.is_html_element(c, "head"))
    }

    /// The body element: the document element's first child that is an HTML `body` or
    /// `frameset` (HTML's "the body element").
    pub fn body(&self) -> Option<NodeId> {
        let html = self.document_element()?;
        self.children(html)
            .find(|&c| self.is_html_element(c, "body") || self.is_html_element(c, "frameset"))
    }

    /// The text of every text node in the subtree, in tree order (the DOM's
    /// `textContent` of an element).
    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        if let NodeData::Text(text) = &self.nodes[id.index()].data {
            out.push_str(text);
        }
        for d in self.descendants(id) {
            if let NodeData::Text(text) = &self.nodes[d.index()].data {
                out.push_str(text);
            }
        }
        out
    }

    // ---- traversal ----

    /// A node's children, first to last.
    pub fn children(&self, id: NodeId) -> Children<'_> {
        Children {
            doc: self,
            next: self.nodes[id.index()].first_child,
        }
    }

    /// A node's descendants in tree order (pre-order), the node itself left out.
    pub fn descendants(&self, id: NodeId) -> Descendants<'_> {
        Descendants {
            doc: self,
            root: id,
            next: self.nodes[id.index()].first_child,
        }
    }

    /// A node's ancestors, its parent first.
    pub fn ancestors(&self, id: NodeId) -> Ancestors<'_> {
        Ancestors {
            doc: self,
            next: self.nodes[id.index()].parent,
        }
    }

    /// Whether `ancestor` is `node` or one of its ancestors.
    pub fn is_inclusive_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        ancestor == node || self.ancestors(node).any(|a| a == ancestor)
    }

    // ---- creating nodes (each starts detached) ----

    fn push(&mut self, data: NodeData) -> NodeId {
        let id = NodeId::from_index(self.nodes.len());
        self.nodes.push(Node::new(data));
        id
    }

    /// A new element. An HTML `template` is given the document fragment its contents go
    /// in.
    pub fn create_element(&mut self, name: QualName, attrs: Vec<Attribute>) -> NodeId {
        let template_contents = if name.ns == Namespace::Html && name.local == "template" {
            Some(self.create_fragment())
        } else {
            None
        };
        self.push(NodeData::Element(Element {
            name,
            attrs,
            template_contents,
        }))
    }

    pub fn create_text(&mut self, text: impl Into<String>) -> NodeId {
        self.push(NodeData::Text(text.into()))
    }

    pub fn create_comment(&mut self, text: impl Into<String>) -> NodeId {
        self.push(NodeData::Comment(text.into()))
    }

    pub fn create_doctype(&mut self, doctype: Doctype) -> NodeId {
        self.push(NodeData::Doctype(doctype))
    }

    /// A new document fragment: the root of a detached tree.
    pub fn create_fragment(&mut self) -> NodeId {
        self.push(NodeData::DocumentFragment)
    }

    // ---- changing the tree ----

    /// Appends `child` as `parent`'s last child, detaching it from where it was first.
    /// Returns false, changing nothing, when `child` is `parent` or one of its ancestors.
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        self.insert_before(parent, child, None)
    }

    /// Inserts `child` into `parent` before `reference` (at the end when `reference` is
    /// `None` or not one of `parent`'s children), detaching it from where it was first.
    /// Returns false, changing nothing, when the insertion would make a cycle.
    pub fn insert_before(&mut self, parent: NodeId, child: NodeId, reference: Option<NodeId>) -> bool {
        if child == NodeId::DOCUMENT || self.is_inclusive_ancestor(child, parent) {
            return false;
        }
        let reference = reference.filter(|&r| r != child && self.nodes[r.index()].parent == Some(parent));
        self.detach(child);
        let (prev, next) = match reference {
            Some(r) => (self.nodes[r.index()].prev_sibling, Some(r)),
            None => (self.nodes[parent.index()].last_child, None),
        };
        {
            let node = &mut self.nodes[child.index()];
            node.parent = Some(parent);
            node.prev_sibling = prev;
            node.next_sibling = next;
        }
        match prev {
            Some(p) => self.nodes[p.index()].next_sibling = Some(child),
            None => self.nodes[parent.index()].first_child = Some(child),
        }
        match next {
            Some(n) => self.nodes[n.index()].prev_sibling = Some(child),
            None => self.nodes[parent.index()].last_child = Some(child),
        }
        true
    }

    /// Takes a node (and its subtree) out of the tree. It keeps its id and can be inserted
    /// again.
    pub fn detach(&mut self, id: NodeId) {
        let (parent, prev, next) = {
            let node = &self.nodes[id.index()];
            (node.parent, node.prev_sibling, node.next_sibling)
        };
        let Some(parent) = parent else {
            return;
        };
        match prev {
            Some(p) => self.nodes[p.index()].next_sibling = next,
            None => self.nodes[parent.index()].first_child = next,
        }
        match next {
            Some(n) => self.nodes[n.index()].prev_sibling = prev,
            None => self.nodes[parent.index()].last_child = prev,
        }
        let node = &mut self.nodes[id.index()];
        node.parent = None;
        node.prev_sibling = None;
        node.next_sibling = None;
    }

    /// Moves every child of `from` to the end of `to`'s children, in order (the tree
    /// builder's adoption agency and `template` handling).
    pub fn move_children(&mut self, from: NodeId, to: NodeId) {
        while let Some(child) = self.nodes[from.index()].first_child {
            if !self.append_child(to, child) {
                // `to` is inside `from`: leave the rest where it is rather than make a cycle
                break;
            }
        }
    }

    /// Appends text to `parent`, joining it to the last child when that is a text node
    /// (the tree builder's "insert a character").
    pub fn append_text(&mut self, parent: NodeId, text: &str) {
        if let Some(last) = self.nodes[parent.index()].last_child
            && let NodeData::Text(existing) = &mut self.nodes[last.index()].data
        {
            existing.push_str(text);
            return;
        }
        let node = self.create_text(text);
        self.append_child(parent, node);
    }

    /// Inserts text into `parent` before `reference`, joining it to the text node just
    /// before that position if there is one (foster parenting's "insert a character").
    pub fn insert_text_before(&mut self, parent: NodeId, text: &str, reference: Option<NodeId>) {
        let Some(reference) = reference.filter(|&r| self.nodes[r.index()].parent == Some(parent)) else {
            self.append_text(parent, text);
            return;
        };
        if let Some(prev) = self.nodes[reference.index()].prev_sibling
            && let NodeData::Text(existing) = &mut self.nodes[prev.index()].data
        {
            existing.push_str(text);
            return;
        }
        let node = self.create_text(text);
        self.insert_before(parent, node, Some(reference));
    }

    /// Gives an element each attribute it does not already have (a second `<html>` or
    /// `<body>` start tag in the body).
    pub fn add_missing_attributes(&mut self, id: NodeId, mut attrs: Vec<Attribute>) {
        if let Some(element) = self.element_mut(id) {
            element.retain_missing_attributes(&mut attrs);
            element.attrs.extend(attrs);
        }
    }

    /// Sets an attribute in no namespace, replacing its value if the element has it.
    pub fn set_attribute(&mut self, id: NodeId, local: &str, value: impl Into<String>) {
        if let Some(element) = self.element_mut(id) {
            let value = value.into();
            match element
                .attrs
                .iter_mut()
                .find(|a| a.name.ns.is_none() && a.name.local == local)
            {
                Some(attr) => attr.value = value,
                None => element.attrs.push(Attribute::new(local, value)),
            }
        }
    }
}

/// A node's children; see [`Document::children`].
#[derive(Clone, Debug)]
pub struct Children<'a> {
    doc: &'a Document,
    next: Option<NodeId>,
}

impl Iterator for Children<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let id = self.next?;
        self.next = self.doc.nodes[id.index()].next_sibling;
        Some(id)
    }
}

/// A node's descendants in tree order; see [`Document::descendants`].
#[derive(Clone, Debug)]
pub struct Descendants<'a> {
    doc: &'a Document,
    root: NodeId,
    next: Option<NodeId>,
}

impl Iterator for Descendants<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let id = self.next?;
        let nodes = &self.doc.nodes;
        self.next = match nodes[id.index()].first_child {
            Some(child) => Some(child),
            None => {
                let mut current = id;
                loop {
                    if current == self.root {
                        break None;
                    }
                    if let Some(sibling) = nodes[current.index()].next_sibling {
                        break Some(sibling);
                    }
                    match nodes[current.index()].parent {
                        Some(parent) => current = parent,
                        None => break None,
                    }
                }
            }
        };
        Some(id)
    }
}

/// A node's ancestors; see [`Document::ancestors`].
#[derive(Clone, Debug)]
pub struct Ancestors<'a> {
    doc: &'a Document,
    next: Option<NodeId>,
}

impl Iterator for Ancestors<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        let id = self.next?;
        self.next = self.doc.nodes[id.index()].parent;
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Document {
        Document::new(Url::parse("file:///page.html").unwrap())
    }

    fn element(doc: &mut Document, parent: NodeId, local: &str) -> NodeId {
        let id = doc.create_element(QualName::html(local), Vec::new());
        assert!(doc.append_child(parent, id));
        id
    }

    #[test]
    fn a_new_document_is_the_document_node_alone() {
        let d = doc();
        assert!(d.is_empty());
        assert_eq!(d.data(NodeId::DOCUMENT), &NodeData::Document);
        assert_eq!(d.quirks_mode(), QuirksMode::NoQuirks);
        assert_eq!(d.base_url().as_str(), "file:///page.html");
    }

    #[test]
    fn children_are_kept_in_order_and_insert_before_places_one() {
        let mut d = doc();
        let html = element(&mut d, NodeId::DOCUMENT, "html");
        let a = element(&mut d, html, "a");
        let c = element(&mut d, html, "c");
        let b = d.create_element(QualName::html("b"), Vec::new());
        assert!(d.insert_before(html, b, Some(c)));
        assert_eq!(d.children(html).collect::<Vec<_>>(), vec![a, b, c]);
        assert_eq!(d.prev_sibling(c), Some(b));
        assert_eq!(d.last_child(html), Some(c));
    }

    #[test]
    fn detach_unlinks_and_reinserting_moves() {
        let mut d = doc();
        let html = element(&mut d, NodeId::DOCUMENT, "html");
        let a = element(&mut d, html, "a");
        let b = element(&mut d, html, "b");
        d.detach(a);
        assert_eq!(d.children(html).collect::<Vec<_>>(), vec![b]);
        assert_eq!(d.parent(a), None);
        assert!(d.append_child(b, a));
        assert_eq!(d.parent(a), Some(b));
    }

    #[test]
    fn a_cycle_is_refused() {
        let mut d = doc();
        let html = element(&mut d, NodeId::DOCUMENT, "html");
        let body = element(&mut d, html, "body");
        assert!(!d.append_child(body, html));
        assert!(!d.append_child(body, body));
        assert_eq!(d.parent(body), Some(html));
    }

    #[test]
    fn text_is_joined_to_a_text_node_before_it() {
        let mut d = doc();
        let p = element(&mut d, NodeId::DOCUMENT, "p");
        d.append_text(p, "Hello");
        d.append_text(p, ", world");
        assert_eq!(d.children(p).count(), 1);
        assert_eq!(d.text_content(p), "Hello, world");
        let b = element(&mut d, p, "b");
        d.insert_text_before(p, "!", Some(b));
        assert_eq!(d.children(p).count(), 2);
        assert_eq!(d.text_content(p), "Hello, world!");
    }

    #[test]
    fn descendants_are_in_tree_order_and_stay_inside_the_root() {
        let mut d = doc();
        let html = element(&mut d, NodeId::DOCUMENT, "html");
        let head = element(&mut d, html, "head");
        let title = element(&mut d, head, "title");
        let body = element(&mut d, html, "body");
        let p = element(&mut d, body, "p");
        assert_eq!(d.descendants(html).collect::<Vec<_>>(), vec![head, title, body, p]);
        assert_eq!(d.descendants(head).collect::<Vec<_>>(), vec![title]);
        assert_eq!(d.ancestors(p).collect::<Vec<_>>(), vec![body, html, NodeId::DOCUMENT]);
        assert_eq!(d.document_element(), Some(html));
        assert_eq!(d.head(), Some(head));
        assert_eq!(d.body(), Some(body));
    }

    #[test]
    fn move_children_keeps_their_order() {
        let mut d = doc();
        let from = element(&mut d, NodeId::DOCUMENT, "div");
        let to = d.create_element(QualName::html("span"), Vec::new());
        let a = element(&mut d, from, "a");
        let b = element(&mut d, from, "b");
        d.move_children(from, to);
        assert_eq!(d.children(from).count(), 0);
        assert_eq!(d.children(to).collect::<Vec<_>>(), vec![a, b]);
    }

    #[test]
    fn attributes_are_added_only_when_missing() {
        let mut d = doc();
        let body = d.create_element(QualName::html("body"), vec![Attribute::new("class", "a")]);
        d.add_missing_attributes(
            body,
            vec![
                Attribute::new("class", "b"),
                Attribute::new("id", "x"),
                Attribute::new("id", "y"),
            ],
        );
        assert_eq!(d.element(body).unwrap().attrs.len(), 2);
        assert_eq!(d.attr(body, "class"), Some("a"));
        assert_eq!(d.attr(body, "id"), Some("x"));
        d.set_attribute(body, "class", "c");
        assert_eq!(d.attr(body, "class"), Some("c"));
        let classes: Vec<&str> = d.element(body).unwrap().classes().collect();
        assert_eq!(classes, vec!["c"]);
    }

    #[test]
    fn a_template_gets_a_fragment_for_its_contents() {
        let mut d = doc();
        let template = d.create_element(QualName::html("template"), Vec::new());
        let contents = d.element(template).unwrap().template_contents.unwrap();
        assert_eq!(d.data(contents), &NodeData::DocumentFragment);
    }
}
