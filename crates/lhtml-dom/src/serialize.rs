//! The tree written out for tests: the html5lib-tests dump, and HTML.

use crate::document::Document;
use crate::node::{AttrName, Element, Namespace, NodeData, NodeId};

/// Whether an HTML element of this local name is void: it has no end tag and no contents
/// (HTML's "void elements", with the obsolete ones the serializer still knows).
pub fn is_void_element(local: &str) -> bool {
    matches!(
        local,
        "area"
            | "base"
            | "basefont"
            | "bgsound"
            | "br"
            | "col"
            | "embed"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Whether text inside an HTML element of this local name is written out raw, unescaped.
/// `noscript` is not among them: plugin-xiu-html has no scripting (D13), so its contents are
/// markup.
pub fn is_raw_text_parent(local: &str) -> bool {
    matches!(
        local,
        "style" | "script" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext"
    )
}

impl Document {
    /// The document in the html5lib-tests tree format, one node per line, each line
    /// starting `| ` and indented two spaces per level; attributes sorted by name, a
    /// `template`'s contents under a `content` line.
    ///
    /// ```text
    /// | <!DOCTYPE html>
    /// | <html>
    /// |   <head>
    /// |   <body>
    /// |     <p>
    /// |       class="x"
    /// |       "Hello"
    /// ```
    pub fn dump(&self) -> String {
        self.dump_children(NodeId::DOCUMENT)
    }

    /// The children of `id` (a fragment's, or an element's) in the same format.
    ///
    /// The tree is walked with a stack of its own, not by recursion, so a tree of any depth
    /// dumps on any thread (the same holds for [`Document::to_html`]).
    pub fn dump_children(&self, id: NodeId) -> String {
        let mut out = String::new();
        let mut stack: Vec<(NodeId, usize)> = Vec::new();
        self.push_children(id, 0, &mut stack);
        while let Some((node, depth)) = stack.pop() {
            self.dump_node(node, depth, &mut out, &mut stack);
        }
        out
    }

    /// `id`'s children at `depth`, the last pushed first, so the first comes off first.
    fn push_children(&self, id: NodeId, depth: usize, stack: &mut Vec<(NodeId, usize)>) {
        let start = stack.len();
        stack.extend(self.children(id).map(|child| (child, depth)));
        stack[start..].reverse();
    }

    /// One node's lines; what it holds goes on the stack, dumped next.
    fn dump_node(&self, id: NodeId, depth: usize, out: &mut String, stack: &mut Vec<(NodeId, usize)>) {
        let indent = "  ".repeat(depth);
        match self.data(id) {
            NodeData::Document | NodeData::DocumentFragment => self.push_children(id, depth, stack),
            NodeData::Doctype(doctype) => {
                if doctype.public_id.is_empty() && doctype.system_id.is_empty() {
                    out.push_str(&format!("| {indent}<!DOCTYPE {}>\n", doctype.name));
                } else {
                    out.push_str(&format!(
                        "| {indent}<!DOCTYPE {} \"{}\" \"{}\">\n",
                        doctype.name, doctype.public_id, doctype.system_id
                    ));
                }
            }
            NodeData::Element(element) => {
                let prefix = match element.name.ns {
                    Namespace::Svg => "svg ",
                    Namespace::MathMl => "math ",
                    _ => "",
                };
                out.push_str(&format!("| {indent}<{prefix}{}>\n", element.name.local));
                let mut attrs: Vec<(String, &str)> = element
                    .attrs
                    .iter()
                    .map(|a| (dump_attr_name(&a.name), a.value.as_str()))
                    .collect();
                attrs.sort();
                for (name, value) in attrs {
                    out.push_str(&format!("| {indent}  {name}=\"{value}\"\n"));
                }
                // the element's children come after its template contents: pushed first
                self.push_children(id, depth + 1, stack);
                if let Some(contents) = element.template_contents {
                    out.push_str(&format!("| {indent}  content\n"));
                    self.push_children(contents, depth + 2, stack);
                }
            }
            NodeData::Text(text) => out.push_str(&format!("| {indent}\"{text}\"\n")),
            NodeData::Comment(text) => out.push_str(&format!("| {indent}<!-- {text} -->\n")),
        }
    }

    /// HTML for browser consumption with comment and text delimiter checks. On refusal
    /// returns the comment or the element whose text could close it. Element names,
    /// attributes and the rest of the document retain their ordinary HTML semantics.
    pub fn to_html_checked(&self, id: NodeId) -> Result<String, NodeId> {
        self.serialize_html(id, true)
    }

    /// Trusted dump of the node's children as HTML (the HTML fragment serialization
    /// algorithm, for an element's or a fragment's contents; the document node's for a
    /// whole page).
    pub fn to_html(&self, id: NodeId) -> String {
        self.serialize_html(id, false)
            .expect("trusted dump has no delimiter checks")
    }

    fn serialize_html(&self, id: NodeId, checked: bool) -> Result<String, NodeId> {
        let mut out = String::new();
        let mut stack = vec![HtmlStep::Children(id)];
        while let Some(step) = stack.pop() {
            match step {
                HtmlStep::Children(parent) => {
                    if checked && self.text_closes_parent(parent) {
                        return Err(parent);
                    }
                    self.push_html_children(parent, &mut stack);
                }
                HtmlStep::Node(node, raw_parent) => {
                    if checked
                        && let NodeData::Comment(text) = self.data(node)
                        && (text.starts_with('>')
                            || text.starts_with("->")
                            || text.contains("-->")
                            || text.contains("--!>"))
                    {
                        return Err(node);
                    }
                    self.serialize_node(node, raw_parent, &mut out, &mut stack);
                }
                HtmlStep::EndTag(node) => {
                    if let Some(element) = self.element(node) {
                        out.push_str("</");
                        out.push_str(&element.name.local);
                        out.push('>');
                    }
                }
            }
        }
        Ok(out)
    }

    fn text_closes_parent(&self, parent: NodeId) -> bool {
        let Some(element) = self.element(parent) else {
            return false;
        };
        let name = &element.name.local;
        if element.name.ns != Namespace::Html
            || ![
                "script",
                "style",
                "textarea",
                "title",
                "xmp",
                "iframe",
                "noembed",
                "noframes",
                "noscript",
                "plaintext",
            ]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n))
        {
            return false;
        }
        // Match </name followed by an HTML tag delimiter across adjacent text nodes.
        let mut matched = 0;
        for child in self.children(parent) {
            let Some(text) = self.text(child) else {
                matched = 0;
                continue;
            };
            for byte in text.bytes() {
                if matched == name.len() + 2 && (byte.is_ascii_whitespace() || matches!(byte, b'/' | b'>')) {
                    return true;
                }
                let expected = match matched {
                    0 => Some(&b'<'),
                    1 => Some(&b'/'),
                    n => name.as_bytes().get(n - 2),
                };
                if expected.is_some_and(|c| byte.eq_ignore_ascii_case(c)) {
                    matched += 1;
                } else {
                    matched = usize::from(byte == b'<');
                }
            }
        }
        false
    }

    /// What `id` holds (a `template`'s contents for a template), to serialize next.
    fn push_html_children(&self, id: NodeId, stack: &mut Vec<HtmlStep>) {
        let raw = self
            .element(id)
            .is_some_and(|e| e.name.ns == Namespace::Html && is_raw_text_parent(&e.name.local));
        let parent = match self.element(id) {
            Some(Element {
                template_contents: Some(contents),
                ..
            }) => *contents,
            _ => id,
        };
        let start = stack.len();
        stack.extend(self.children(parent).map(|child| HtmlStep::Node(child, raw)));
        stack[start..].reverse();
    }

    /// One node: a leaf whole, an element's start tag, with its contents and end tag
    /// pushed to come next.
    fn serialize_node(&self, id: NodeId, raw_parent: bool, out: &mut String, stack: &mut Vec<HtmlStep>) {
        match self.data(id) {
            NodeData::Document | NodeData::DocumentFragment => stack.push(HtmlStep::Children(id)),
            NodeData::Doctype(doctype) => {
                out.push_str("<!DOCTYPE ");
                out.push_str(&doctype.name);
                out.push('>');
            }
            NodeData::Text(text) => {
                if raw_parent {
                    out.push_str(text);
                } else {
                    escape_into(text, false, out);
                }
            }
            NodeData::Comment(text) => {
                out.push_str("<!--");
                out.push_str(text);
                out.push_str("-->");
            }
            NodeData::Element(element) => {
                let name = &element.name.local;
                out.push('<');
                out.push_str(name);
                for attr in &element.attrs {
                    out.push(' ');
                    out.push_str(&attr.name.qualified());
                    out.push_str("=\"");
                    escape_into(&attr.value, true, out);
                    out.push('"');
                }
                out.push('>');
                if element.name.ns == Namespace::Html && is_void_element(name) {
                    return;
                }
                stack.push(HtmlStep::EndTag(id));
                stack.push(HtmlStep::Children(id));
            }
        }
    }
}

/// A step of [`Document::to_html`]'s walk.
enum HtmlStep {
    Children(NodeId),
    /// A node, and whether its parent's text is raw (`style`, `script`, ...).
    Node(NodeId, bool),
    /// An element's end tag, after everything it holds.
    EndTag(NodeId),
}

/// An attribute's name as html5lib-tests writes it: `xlink href` for an adjusted foreign
/// attribute, the local name otherwise.
fn dump_attr_name(name: &AttrName) -> String {
    match name.ns {
        Some(Namespace::XLink) => format!("xlink {}", name.local),
        Some(Namespace::Xml) => format!("xml {}", name.local),
        Some(Namespace::Xmlns) => format!("xmlns {}", name.local),
        _ => name.local.clone(),
    }
}

/// HTML's "escaping a string": `&` and U+00A0 always, `"` in attribute values; `<` and
/// `>` everywhere (in attribute values too, as the Living Standard now asks).
fn escape_into(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use url::Url;

    use crate::node::{Attribute, Doctype, QualName};

    use super::*;

    fn page() -> (Document, NodeId) {
        let mut d = Document::new(Url::parse("file:///page.html").unwrap());
        let doctype = d.create_doctype(Doctype {
            name: "html".into(),
            public_id: String::new(),
            system_id: String::new(),
        });
        d.append_child(NodeId::DOCUMENT, doctype);
        let html = d.create_element(QualName::html("html"), Vec::new());
        d.append_child(NodeId::DOCUMENT, html);
        let head = d.create_element(QualName::html("head"), Vec::new());
        d.append_child(html, head);
        let body = d.create_element(QualName::html("body"), Vec::new());
        d.append_child(html, body);
        (d, body)
    }

    #[test]
    fn checked_export_refuses_comment_delimiters() {
        for text in ["a-->b", "a--!>b", ">a", "->a"] {
            let (mut doc, body) = page();
            let comment = doc.create_comment(text);
            doc.append_child(body, comment);
            assert_eq!(doc.to_html_checked(body), Err(comment), "{text}");
        }
    }

    #[test]
    fn checked_export_refuses_own_end_tags() {
        for name in [
            "script",
            "style",
            "textarea",
            "title",
            "xmp",
            "iframe",
            "noembed",
            "noframes",
            "noscript",
            "plaintext",
        ] {
            for ending in [">", " >", "/>", "\tdata-x>"] {
                let (mut doc, body) = page();
                let element = doc.create_element(QualName::html(name), Vec::new());
                doc.append_child(body, element);
                doc.append_text(element, &format!("</{name}x>"));
                assert!(doc.to_html_checked(body).is_ok());
                // Adjacent text children are serialized without a separator.
                let first = doc.create_text("</");
                doc.append_child(element, first);
                let last = doc.create_text(format!("{}{ending}", name.to_ascii_uppercase()));
                doc.append_child(element, last);
                assert_eq!(doc.to_html_checked(body), Err(element), "{name}{ending}");
                assert_eq!(doc.to_html_checked(element), Err(element));
            }
        }
    }

    #[test]
    fn the_dump_matches_html5lib_tests() {
        let (mut d, body) = page();
        let p = d.create_element(
            QualName::html("p"),
            vec![Attribute::new("id", "b"), Attribute::new("class", "a")],
        );
        d.append_child(body, p);
        d.append_text(p, "Hi");
        let comment = d.create_comment("note");
        d.append_child(body, comment);
        let svg = d.create_element(QualName::new(Namespace::Svg, "svg"), Vec::new());
        d.append_child(body, svg);
        let expected = "\
| <!DOCTYPE html>
| <html>
|   <head>
|   <body>
|     <p>
|       class=\"a\"
|       id=\"b\"
|       \"Hi\"
|     <!-- note -->
|     <svg svg>
";
        assert_eq!(d.dump(), expected);
    }

    #[test]
    fn a_template_dumps_its_contents_under_content() {
        let (mut d, body) = page();
        let template = d.create_element(QualName::html("template"), Vec::new());
        d.append_child(body, template);
        let contents = d.element(template).unwrap().template_contents.unwrap();
        d.append_text(contents, "x");
        let dump = d.dump_children(body);
        assert_eq!(dump, "| <template>\n|   content\n|     \"x\"\n");
    }

    #[test]
    fn html_escapes_text_and_attributes_and_skips_void_end_tags() {
        let (mut d, body) = page();
        let a = d.create_element(QualName::html("a"), vec![Attribute::new("title", "\"<&>\"")]);
        d.append_child(body, a);
        d.append_text(a, "1 < 2 & 3\u{a0}");
        let br = d.create_element(QualName::html("br"), Vec::new());
        d.append_child(body, br);
        let style = d.create_element(QualName::html("style"), Vec::new());
        d.append_child(body, style);
        d.append_text(style, "p > a { color: red }");
        assert_eq!(
            d.to_html(body),
            "<a title=\"&quot;&lt;&amp;&gt;&quot;\">1 &lt; 2 &amp; 3&nbsp;</a><br>\
             <style>p > a { color: red }</style>"
        );
        assert!(
            d.to_html(NodeId::DOCUMENT)
                .starts_with("<!DOCTYPE html><html><head></head>")
        );
    }

    /// A tree built without the parser can be as deep as its builder likes: both
    /// serializations walk it without recursion, on the test thread's own stack.
    #[test]
    fn ten_thousand_levels_serialize_without_recursion() {
        let (mut d, body) = page();
        let mut parent = body;
        for _ in 0..10_000 {
            let div = d.create_element(QualName::html("div"), Vec::new());
            d.append_child(parent, div);
            parent = div;
        }
        d.append_text(parent, "x");
        let html = d.to_html(body);
        assert_eq!(html.len(), 10_000 * "<div></div>".len() + 1);
        assert!(
            html.starts_with("<div><div>") && html.contains("<div>x</div></div>") && html.ends_with("</div></div>")
        );
        let dump = d.dump();
        assert_eq!(dump.lines().count(), 3 + 10_000 + 2);
        assert!(dump.ends_with(&format!("| {}\"x\"\n", "  ".repeat(10_002))));
    }
}
