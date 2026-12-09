use lhtml_parse::{ParseOptions, parse_str};
use std::time::{Duration, Instant};
use url::Url;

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
    let small = timed(25_000);
    let large = timed(100_000);
    assert!(large <= 6 * small, "25k {small:?}, 100k {large:?}");
}
