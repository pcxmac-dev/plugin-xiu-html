use lhtml_parse::{ParseOptions, parse_str};
use std::time::{Duration, Instant};
use url::Url;

fn body_html(input: &str) -> String {
    let doc = parse_str(input, Url::parse("file:///deep.html").unwrap(), &Default::default()).document;
    doc.to_html(doc.body().unwrap())
}

#[test]
fn formatting_end_tag_closes_the_inner_b() {
    for (spans, tail) in [(500, "<b><i></i></b>after"), (509, "<b></b><i></i>after")] {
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
