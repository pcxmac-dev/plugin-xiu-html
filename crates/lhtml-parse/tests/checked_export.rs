use lhtml_dom::{Attribute, Doctype, NodeData};
use lhtml_parse::*;
use url::Url;

const ROOT: NodeId = NodeId::DOCUMENT;

fn parse_page(html: &str) -> Document {
    parse_str(html, Url::parse("file:///example.html").unwrap(), &Default::default()).document
}

fn find(doc: &Document, name: &str) -> NodeId {
    doc.descendants(ROOT).find(|&id| doc.is_html_element(id, name)).unwrap()
}

fn rejects_raw_child(make_child: impl Fn(&mut Document, &str) -> NodeId) {
    for parent in [
        "style", "script", "xmp", "iframe", "noembed", "noframes", "noscript", "textarea", "title",
    ] {
        let mut doc = parse_page(&format!("<body><{parent}></{parent}>"));
        let raw = find(&doc, parent);
        let child = make_child(&mut doc, &format!("</{parent}>"));
        doc.append_child(raw, child);
        assert_eq!(doc.to_html_checked(ROOT), Err(raw), "{parent}");
    }
}

#[test]
fn raw_parent_refuses_a_comment_child() {
    rejects_raw_child(|doc, text| doc.create_comment(text));
}

#[test]
fn raw_parent_refuses_an_element_with_a_delimiter_in_an_attribute() {
    rejects_raw_child(|doc, text| doc.create_element(QualName::html("b"), vec![Attribute::new("title", text)]));
}

#[test]
fn raw_parent_refuses_nested_raw_text() {
    rejects_raw_child(|doc, text| {
        let child = doc.create_element(QualName::html("xmp"), vec![]);
        doc.append_text(child, text);
        child
    });
}

#[test]
fn parsed_noscript_comment_is_refused() {
    let doc = parse_page("<body><noscript><!--</noscript>--></noscript>");
    assert!(doc.to_html_checked(ROOT).is_err());
}

#[test]
fn noscript_text_must_be_identical_with_either_scripting_flag() {
    let doc = parse_page("<body><noscript>a &amp; b</noscript>");
    assert!(doc.to_html_checked(ROOT).is_err());
}

#[test]
fn script_escape_cannot_consume_a_sibling() {
    let mut doc = parse_page("<script></script><p>next");
    let script = find(&doc, "script");
    doc.append_text(script, "<!--<script>");
    assert!(doc.to_html_checked(ROOT).is_err());
}

#[test]
fn plaintext_stops_at_the_end_of_the_export() {
    let mut doc = parse_page("<div><plaintext>last</plaintext><p>");
    let output = doc.to_html_checked(ROOT).unwrap();
    assert!(output.ends_with("<plaintext>last</plaintext><p>"));
    assert_eq!(
        doc.to_html_checked(find(&doc, "plaintext")).unwrap(),
        "last</plaintext><p>"
    );
    let next = doc.create_comment("next");
    let body = find(&doc, "body");
    doc.append_child(body, next);
    assert!(doc.to_html_checked(ROOT).is_err());
}

#[test]
fn newline_sensitive_elements_keep_the_first_lf() {
    for name in ["pre", "listing", "textarea"] {
        let doc = parse_page(&format!("<{name}>\n\nx</{name}>"));
        let output = doc.to_html_checked(ROOT).unwrap();
        assert!(output.contains(&format!("<{name}>\n\nx")));
        assert_eq!(parse_page(&output).text_content(ROOT), "\nx");
    }
}

#[test]
fn cr_is_encoded_where_references_are_read() {
    for name in ["p", "textarea", "title", "style", "script", "noscript"] {
        let mut doc = parse_page(&format!("<body><{name}></{name}>"));
        let id = find(&doc, name);
        doc.append_text(id, "a\rb");
        let output = doc.to_html_checked(ROOT);
        if matches!(name, "p" | "textarea" | "title") {
            assert!(output.unwrap().contains("a&#13;b"));
        } else {
            assert!(output.is_err(), "{name}");
        }
    }
}

#[test]
fn nul_is_refused() {
    let mut doc = parse_page("<p>");
    let p = find(&doc, "p");
    doc.append_text(p, "a\0b");
    assert!(doc.to_html_checked(ROOT).is_err());
}

#[test]
fn doctype_identifiers_round_trip() {
    for declaration in [
        r#"PUBLIC "-//W3C//DTD HTML 4.01 Transitional//EN" "legacy.dtd""#,
        r#"SYSTEM 'a"b'"#,
        r#"PUBLIC "legacy""#,
    ] {
        let doc = parse_page(&format!("<!DOCTYPE html {declaration}><p>text"));
        let output = doc.to_html_checked(ROOT).unwrap();
        let other = parse_page(&output);
        assert_eq!(
            doc.data(doc.first_child(ROOT).unwrap()),
            other.data(other.first_child(ROOT).unwrap())
        );
        assert_eq!(doc.quirks_mode(), other.quirks_mode());
    }
}

#[test]
fn trusted_dump_omits_unrepresentable_doctype_identifiers() {
    for value in ["a>b", "both'\"quotes"] {
        for (public, system, expected) in [
            (value, "ok", r#"<!DOCTYPE html SYSTEM "ok">"#),
            ("ok", value, r#"<!DOCTYPE html PUBLIC "ok">"#),
            (value, value, "<!DOCTYPE html>"),
        ] {
            let mut doc = Document::new(Url::parse("about:blank").unwrap());
            let id = doc.create_doctype(Doctype {
                name: "html".into(),
                public_id: public.into(),
                system_id: system.into(),
            });
            doc.append_child(ROOT, id);
            assert_eq!(doc.to_html(ROOT), expected);
            assert_eq!(doc.to_html_checked(ROOT), Err(id));
        }
    }
}

#[test]
fn unsafe_doctype_name_is_refused() {
    let mut doc = parse_page("<!doctype html><p>");
    let old = doc.first_child(ROOT).unwrap();
    let NodeData::Doctype(data) = doc.data(old) else {
        panic!()
    };
    let id = doc.create_doctype(Doctype {
        name: "html>".into(),
        ..data.clone()
    });
    doc.insert_before(ROOT, id, Some(old));
    doc.detach(old);
    assert!(doc.to_html_checked(ROOT).is_err());
}

#[test]
fn reparse_checks_structure_even_when_the_markup_is_unambiguous() {
    let mut doc = parse_page("<template><p>x</p></template><br>");
    let hidden = find(&doc, "br");
    doc.append_text(hidden, "lost");
    assert!(doc.to_html_checked(ROOT).is_err());
}

#[test]
fn browser_tree_construction_outside_the_local_parser_is_checked() {
    let mut doc = parse_page("<table>misplaced text</table>");
    assert!(doc.to_html_checked(ROOT).is_ok());
    let table = find(&doc, "table");
    doc.append_text(table, "host-inserted table text");
    assert!(doc.to_html_checked(ROOT).is_err());

    let doc = parse_page("<div><template shadowrootmode=open>x</template></div>");
    assert!(doc.to_html_checked(ROOT).is_err());
    let doc = parse_page("<table><tr><td>x</td></tr></table><template><b>y</b></template>");
    assert!(doc.to_html_checked(ROOT).is_ok());
}

#[test]
fn element_fragments_use_their_own_tokenizer_context() {
    let doc = parse_page("<textarea>a &amp; b</textarea><style>p > b {}</style>");
    assert_eq!(doc.to_html_checked(find(&doc, "textarea")).unwrap(), "a &amp; b");
    assert_eq!(doc.to_html_checked(find(&doc, "style")).unwrap(), "p > b {}");
}

#[test]
fn checked_table_fragments_use_their_context_element() {
    let doc = parse_page(
        "<table><caption>Title</caption><colgroup><col></colgroup>\
        <thead><tr><th>H</th></tr></thead><tbody><tr><td>x</td></tr></tbody>\
        <tfoot><tr><td>F</td></tr></tfoot></table>",
    );
    for name in [
        "table", "caption", "colgroup", "thead", "tbody", "tfoot", "tr", "td", "th",
    ] {
        let id = find(&doc, name);
        assert_eq!(doc.to_html_checked(id), Ok(doc.to_html(id)), "{name}");
    }
}

#[test]
fn checked_template_fragment_starts_in_template_mode() {
    let mut doc = parse_page("<template></template><table><tr><td>x</td></tr></table>");
    let template = find(&doc, "template");
    let contents = doc.element(template).unwrap().template_contents.unwrap();
    let row = find(&doc, "tr");
    doc.append_child(contents, row);
    assert_eq!(doc.to_html_checked(template).unwrap(), "<tr><td>x</td></tr>");
}

#[test]
fn fragment_modes_insert_implied_parts_and_resume_after_nested_templates() {
    for (context, input, expected) in [
        ("table", "<td>x", "<tbody><tr><td>x</td></tr></tbody>"),
        ("tbody", "<td>x", "<tr><td>x</td></tr>"),
        ("tr", "</tr><th>a<td>b", "<th>a</th><td>b</td>"),
        ("colgroup", "</colgroup><col>", "<col>"),
        ("template", "<col>", "<col>"),
        (
            "template",
            "<td><template><col></template>x</td><th>y",
            "<td><template><col></template>x</td><th>y</th>",
        ),
        ("form", "<form>x</form>", "x"),
    ] {
        let parsed = parse_fragment(
            QualName::html(context),
            input,
            Url::parse("about:blank").unwrap(),
            &Default::default(),
        );
        assert_eq!(parsed.document.to_html(parsed.root), expected, "{context}");
    }
}

#[test]
fn colgroup_ignores_doctype_and_merges_html_start_tag() {
    let url = Url::parse("about:blank").unwrap();
    let options = ParseOptions::default();
    let table = QualName::html("table");

    let input = "<colgroup><!doctype html><col>";
    let doctype = parse_fragment(table.clone(), input, url.clone(), &options);
    let html = doctype.document.to_html(doctype.root);
    assert_eq!(html, "<colgroup><col></colgroup>");

    let input = "<colgroup><html lang=en><col>";
    let html_tag = parse_fragment(table, input, url, &options);
    let html = html_tag.document.to_html(html_tag.root);
    assert_eq!(html, "<colgroup><col></colgroup>");
    assert_eq!(html_tag.document.attr(html_tag.root, "lang"), Some("en"));
}

#[test]
fn colgroup_inside_template_ignores_attributes_of_html_start_tag() {
    let parsed = parse_fragment(
        QualName::html("table"),
        "<template><colgroup><html lang=en><col>",
        Url::parse("about:blank").unwrap(),
        &Default::default(),
    );
    assert_eq!(parsed.document.attr(parsed.root, "lang"), None);
    assert_eq!(
        parsed.document.to_html(parsed.root),
        "<template><colgroup><col></colgroup></template>"
    );
}

#[test]
fn checked_fragment_inherits_quirks_mode() {
    let doc = parse_page("<div><p><table></table></p></div>");
    assert_eq!(
        doc.to_html_checked(find(&doc, "div")).unwrap(),
        "<p><table></table></p>"
    );
}

#[test]
fn checked_document_inherits_srcdoc() {
    let options = ParseOptions {
        iframe_srcdoc: true,
        ..Default::default()
    };
    let doc = parse_str("<p>x", Url::parse("about:srcdoc").unwrap(), &options).document;
    assert_eq!(doc.quirks_mode(), QuirksMode::NoQuirks);
    assert!(doc.to_html_checked(ROOT).is_ok());
}

#[test]
fn checked_document_and_fragment_use_the_source_tree_limits() {
    let options = ParseOptions {
        tree_limits: TreeLimits {
            max_text_bytes: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut doc = parse_str("<p>x", Url::parse("about:blank").unwrap(), &options).document;
    let p = find(&doc, "p");
    assert!(doc.to_html_checked(p).is_ok());
    doc.append_text(p, "y");
    assert_eq!(doc.to_html_checked(p), Err(p));
    assert_eq!(doc.to_html_checked(ROOT), Err(ROOT));
}

#[test]
fn checked_exports_can_exceed_the_default_node_budget() {
    let count = TreeLimits::default().max_nodes;
    let options = ParseOptions {
        tree_limits: TreeLimits {
            max_nodes: count + 4,
            ..Default::default()
        },
        ..Default::default()
    };
    let html = "<br>".repeat(count);
    let parsed = parse_str(&html, Url::parse("about:blank").unwrap(), &options);
    assert_eq!(parsed.tree_limit, None);
    let doc = parsed.document;
    assert_eq!(doc.to_html_checked(doc.body().unwrap()).unwrap(), html);
    assert!(doc.to_html_checked(ROOT).is_ok());
}

#[test]
fn structural_comparison_checks_template_contents_and_node_boundaries() {
    let mut doc = parse_page("<template><b>a</b></template>");
    let template = find(&doc, "template");
    let contents = doc.element(template).unwrap().template_contents.unwrap();
    let b = doc.first_child(contents).unwrap();
    let adjacent = doc.create_text("b");
    doc.append_child(b, adjacent);
    assert!(doc.to_html_checked(ROOT).is_err());
    assert!(doc.to_html_checked(template).is_err());
}

#[test]
fn text_end_tag_delimiters_are_checked_even_in_rcdata() {
    for name in [
        "script", "style", "xmp", "iframe", "noembed", "noframes", "textarea", "title",
    ] {
        for ending in [">", "/", " ", "\t", "\n", "\x0c"] {
            let mut doc = parse_page(&format!("<body><{name}></{name}>"));
            let element = find(&doc, name);
            doc.append_text(element, &format!("</{}{ending}", name.to_ascii_uppercase()));
            assert_eq!(doc.to_html_checked(ROOT), Err(element));
        }
        let mut doc = parse_page(&format!("<body><{name}></{name}>"));
        let element = find(&doc, name);
        doc.append_text(element, &format!("</{name}x>"));
        assert!(doc.to_html_checked(ROOT).is_ok(), "{name}");
    }
}

#[test]
fn comments_and_doctype_ids_that_cannot_round_trip_are_refused() {
    for text in ["a\rb", "a\0b"] {
        let mut doc = parse_page("<p>x");
        let comment = doc.create_comment(text);
        doc.append_child(find(&doc, "p"), comment);
        assert_eq!(doc.to_html_checked(ROOT), Err(comment));
    }
    for value in ["a'\"b", "a>b", "a\rb", "a\0b"] {
        let mut doc = parse_page("<p>x");
        let id = doc.create_doctype(Doctype {
            name: "html".into(),
            public_id: value.into(),
            system_id: String::new(),
        });
        doc.insert_before(ROOT, id, doc.first_child(ROOT));
        assert_eq!(doc.to_html_checked(ROOT), Err(id));
    }
}
