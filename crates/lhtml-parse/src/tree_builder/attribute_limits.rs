use super::*;
use crate::{ParseOptions, TreeLimit, parse_str};

fn options(bytes: usize) -> ParseOptions {
    let mut options = ParseOptions::default();
    options.tree_limits.max_text_bytes = bytes;
    options
}

fn parse(html: &str, bytes: usize) -> crate::Parsed {
    parse_str(html, "about:blank".parse().unwrap(), &options(bytes))
}

#[test]
fn attribute_names_values_and_text_share_one_utf8_budget() {
    // Two bytes for the comment, ten for "xlink:href", and two for the decoded value.
    let html = "<!--é--><svg xlink:href='&cent;'>z</svg>";
    let short = parse(html, 13);
    assert_eq!(short.tree_limit, Some(TreeLimit::TextBytes));
    assert!(
        short
            .document
            .descendants(NodeId::DOCUMENT)
            .all(|id| !short.document.is_element(id))
    );
    let exact = parse(html, 14);
    assert_eq!(exact.tree_limit, Some(TreeLimit::TextBytes));
    assert!(
        exact.document.dump().contains("xlink href=\"¢\""),
        "{}",
        exact.document.dump()
    );
    assert_eq!(exact.document.text_content(NodeId::DOCUMENT), "");
    assert_eq!(parse(html, 15).tree_limit, None);
}

#[test]
fn an_over_budget_tag_preserves_preceding_table_text() {
    let result = parse("<table>abc<tr title=x>", 4);
    assert_eq!(result.tree_limit, Some(TreeLimit::TextBytes));
    let body = result.document.body().unwrap();
    assert_eq!(result.document.to_html(body), "abc<table></table>");
}

#[test]
fn fragment_context_and_preexisting_arena_attributes_are_charged() {
    let mut doc = Document::new("about:blank".parse().unwrap());
    doc.create_element(QualName::html("p"), vec![Attribute::new("id", "x")]);
    let options = TreeBuilderOptions {
        limits: options(6).tree_limits,
        ..Default::default()
    };
    let mut builder = TreeBuilder::fragment_in_context(
        doc,
        options,
        QualName::html("div"),
        vec![Attribute::new("n", "é")],
        false,
    );
    assert_eq!(builder.remaining_text_bytes(), 0);
    assert_eq!(builder.limit_reached(), None);
    builder.process(Token::Characters("x".into()), Default::default());
    assert_eq!(builder.limit_reached(), Some(TreeLimit::TextBytes));
}

#[test]
fn repeated_body_tag_merges_only_new_attributes_and_rejects_the_whole_batch_on_overflow() {
    // Feed tokens directly to exercise the DOM budget independently of the tokenizer.
    let mut b = TreeBuilder::new(
        Document::new("about:blank".parse().unwrap()),
        TreeBuilderOptions {
            limits: options(4).tree_limits,
            ..Default::default()
        },
    );
    for attrs in [
        vec![Attribute::new("a", "1")],
        vec![Attribute::new("a", "stays 1"), Attribute::new("b", "2")],
        vec![Attribute::new("c", ""), Attribute::new("d", "")],
    ] {
        b.process(
            Token::StartTag(Tag {
                name: "body".into(),
                attrs,
                ..Default::default()
            }),
            Default::default(),
        );
    }
    assert_eq!(b.limit_reached(), Some(TreeLimit::TextBytes));
    let body = b.doc.body().unwrap();
    assert_eq!(b.doc.attr(body, "a"), Some("1"));
    assert_eq!(b.doc.attr(body, "b"), Some("2"));
    assert_eq!(b.doc.attr(body, "c"), None);
}

#[test]
fn formatting_and_option_copies_charge_their_attributes() {
    for (html, budget, expected) in [
        ("<p><b id=x></p>z", 3, "<p><b id=\"x\"></b></p>"),
        ("<b a=1><i b=2><p></b>", 7, "<b a=\"1\"><i b=\"2\"><p></p></i></b>"),
        (
            "<select><button><selectedcontent></button><option><b x=y></b>",
            3,
            "<select><button><selectedcontent></selectedcontent></button><option><b x=\"y\"></b></option></select>",
        ),
    ] {
        let parsed = parse(html, budget);
        assert_eq!(parsed.tree_limit, Some(TreeLimit::TextBytes), "{html}");
        let body = parsed.document.body().unwrap();
        assert_eq!(parsed.document.to_html(body), expected, "{html}");
    }
}
