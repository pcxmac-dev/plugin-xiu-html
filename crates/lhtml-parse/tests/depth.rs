use lhtml_parse::{Document, MAX_TREE_DEPTH, NodeId, ParseOptions, QualName, parse_fragment, parse_str};
use std::time::{Duration, Instant};
use url::Url;

fn body_html(input: &str) -> String {
    let doc = parse_str(input, Url::parse("file:///deep.html").unwrap(), &Default::default()).document;
    doc.to_html(doc.body().unwrap())
}

fn max_depth_including_templates(doc: &Document) -> usize {
    let mut stack = vec![(NodeId::DOCUMENT, 0)];
    let mut max_depth = 0;
    while let Some((node, depth)) = stack.pop() {
        max_depth = max_depth.max(depth);
        for child in doc.children(node) {
            stack.push((child, depth + 1));
        }
        if let Some(contents) = doc.element(node).and_then(|e| e.template_contents) {
            for child in doc.children(contents) {
                stack.push((child, depth + 1));
            }
        }
    }
    max_depth
}

#[test]
fn formatting_end_tag_closes_the_inner_b() {
    for (spans, tail) in [(500, "<b><i></i></b><i>after</i>"), (509, "<b></b><i></i><i></i>after")] {
        let start = format!("<b>{}", "<span>".repeat(spans));
        assert_eq!(
            body_html(&format!("{start}<b><i></b>after")),
            format!("{start}{tail}{}</b>", "</span>".repeat(spans))
        );
    }
}

#[test]
fn closing_flattened_divs_keeps_the_remaining_divs_open() {
    for (count, nested) in [(500, 500), (600, 510)] {
        let input = format!("{}{}<p>", "<div>".repeat(count), "</div>".repeat(100));
        let remaining = count - 100;
        assert_eq!(
            body_html(&input),
            format!(
                "{}{}{}<p></p>{}",
                "<div>".repeat(nested),
                "<div></div>".repeat(count - nested),
                "</div>".repeat(nested - remaining),
                "</div>".repeat(remaining)
            )
        );
    }
}

#[test]
fn table_parts_stay_in_scope_after_flattening() {
    for (divs, table) in [
        (500, "<table><tbody><tr><td>x</td></tr></tbody></table>"),
        (510, "<table></table><tbody></tbody><tr></tr><td></td>x"),
    ] {
        let start = "<div>".repeat(divs);
        assert_eq!(
            body_html(&format!("{start}<table><tr><td>x")),
            format!("{start}{table}{}", "</div>".repeat(divs))
        );
    }
}

#[test]
fn end_tag_closes_the_flattened_paragraph() {
    for (divs, paragraph) in [(500, "<p><span></span></p>"), (510, "<p></p><span></span>")] {
        let start = "<div>".repeat(divs);
        assert_eq!(
            body_html(&format!("{start}<p><span></p>")),
            format!("{start}{paragraph}{}", "</div>".repeat(divs))
        );
    }
}

#[test]
fn repeated_span_i_end_tags_do_not_close_ancestors() {
    let repeats = 8;
    for (spans, formatted) in [
        (
            500,
            format!(
                "{}after{}",
                "<span><i></i></span><i>".repeat(repeats),
                "</i>".repeat(repeats)
            ),
        ),
        (510, format!("{}after", "<span></span><i></i><i></i>".repeat(repeats))),
    ] {
        let start = "<span>".repeat(spans);
        let input = format!("{start}{}after", "<span><i></span>".repeat(repeats));
        let expected = format!("{start}{formatted}{}", "</span>".repeat(spans));
        assert_eq!(body_html(&input), expected);
    }
}

#[test]
fn form_at_the_cap_rejects_nesting_and_closes_cleanly() {
    for (divs, tail) in [
        (500, "<form><span>a<form>b</form></span></form>"),
        (510, "<form></form><span></span>a<form></form>b"),
    ] {
        let start = "<div>".repeat(divs);
        let input = format!("{start}<form><span><form>a</form><form>b</form>");
        let expected = format!("{start}{tail}{}", "</div>".repeat(divs));
        assert_eq!(body_html(&input), expected);
    }
}

#[test]
fn removing_ancestor_forms_from_the_stack_retains_the_dom_depth_bound() {
    let html = format!("{}<template><template>x", "<form><div></form>".repeat(MAX_TREE_DEPTH));
    let parsed = parse_str(&html, "about:blank".parse().unwrap(), &ParseOptions::default());
    assert!(max_depth_including_templates(&parsed.document) <= MAX_TREE_DEPTH + 1);
    assert_eq!(
        parsed
            .document
            .descendants(NodeId::DOCUMENT)
            .filter(|&id| parsed.document.is_html_element(id, "form"))
            .count(),
        MAX_TREE_DEPTH
    );
}

#[test]
fn template_at_the_cap_closes_and_resumes_mode() {
    for (divs, tail) in [
        (500, "<template><span>a</span></template><p>b</p>"),
        (510, "<template></template><span></span>a<p></p>b"),
    ] {
        let start = "<div>".repeat(divs);
        let input = format!("{start}<template><span>a</template><p>b");
        let expected = format!("{start}{tail}{}", "</div>".repeat(divs));
        assert_eq!(body_html(&input), expected);
    }

    let url = Url::parse("file:///deep.html").unwrap();
    let options = ParseOptions::default();
    for (divs, tail) in [
        (500, "<template><td>x</td></template>y"),
        (511, "<template></template><td></td>xy"),
    ] {
        let start = "<div>".repeat(divs);
        let input = format!("{start}<template><td>x</template><td>y");
        let parsed = parse_fragment(QualName::html("body"), &input, url.clone(), &options);
        let expected = format!("{start}{tail}{}", "</div>".repeat(divs));
        assert_eq!(parsed.document.to_html(parsed.root), expected);
    }
}

#[test]
fn templates_past_the_cap_flatten_without_exceeding_depth() {
    let url = Url::parse("file:///deep.html").unwrap();
    let templates = 2_000;
    let input = format!("{}{}x", "<div>".repeat(600), "<template>".repeat(templates));
    let parsed = parse_str(&input, url.clone(), &ParseOptions::default());
    assert_eq!(parsed.tree_limit, None);
    let depth = max_depth_including_templates(&parsed.document);
    assert!(depth <= MAX_TREE_DEPTH + 1, "depth {depth} exceeded limit");
    let body = parsed.document.body().unwrap();
    let expected = format!(
        "{}{}{}x{}",
        "<div>".repeat(510),
        "<div></div>".repeat(90),
        "<template></template>".repeat(templates),
        "</div>".repeat(510)
    );
    assert_eq!(parsed.document.to_html(body), expected);

    let start = "<div>".repeat(509);
    let end = "</div>".repeat(509);
    let below = format!("{start}<template><p><span>x");
    let doc = parse_str(&below, url, &ParseOptions::default()).document;
    let depth = max_depth_including_templates(&doc);
    assert!(depth <= MAX_TREE_DEPTH + 1, "depth {depth} exceeded limit");
    let expected = format!("{start}<template><p></p><span></span>x</template>{end}");
    assert_eq!(doc.to_html(doc.body().unwrap()), expected);
}

#[test]
fn flattened_templates_share_the_outer_templates_contents() {
    let start = "<div>".repeat(509);
    assert_eq!(
        body_html(&format!("{start}<template><template><template>x")),
        format!(
            "{start}<template><template></template><template></template>x</template>{}",
            "</div>".repeat(509)
        )
    );
}

fn timed(count: usize) -> Duration {
    let input = "<div>".repeat(count);
    let url = Url::parse("file:///deep.html").unwrap();
    let start = Instant::now();
    let parsed = parse_str(&input, url, &ParseOptions::default());
    let elapsed = start.elapsed();
    assert_eq!(parsed.document.len(), count + 4);
    eprintln!("{count} divs: {elapsed:?}");
    elapsed
}

#[test]
fn deeply_nested_divs_scale_linearly() {
    for count in [10_000, 20_000, 40_000] {
        timed(count);
    }
    let best = |n| (0..3).map(|_| timed(n)).min().unwrap();
    let small = best(25_000);
    let large = best(100_000);
    assert!(large <= 9 * small, "25k {small:?}, 100k {large:?}");
}
