//! Layout checked with the fixed text system (every glyph a 1em square, `line-height:
//! normal` 1em), so that the numbers are the CSS arithmetic alone.

use lhtml_css::{MediaContext, Stylist};
use lhtml_dom::{Document, NodeId};
use lhtml_text::FixedTextSystem;
use url::Url;

use crate::*;

struct Laid {
    doc: Document,
    tree: FragmentTree,
}

fn lay_out_with(html: &str, width: f32, images: &dyn IntrinsicSizes) -> Laid {
    let doc = lhtml_parse::parse_document(html.as_bytes(), "text/html", Url::parse("file:///t.html").unwrap());
    let styles = Stylist::new(MediaContext::screen(width, 600.0)).style_document(&doc);
    let boxes = build_box_tree(&doc, &styles, images);
    let mut text = FixedTextSystem::new();
    let tree = layout(&boxes, Viewport { width, height: 600.0 }, &mut text);
    Laid { doc, tree }
}

fn lay_out(html: &str) -> Laid {
    lay_out_with(html, 800.0, &NoImages)
}

fn generated_stylist(css: &str) -> Stylist {
    let mut stylist = Stylist::new(MediaContext::screen(800., 600.));
    stylist.add_stylesheet(std::sync::Arc::new(lhtml_css::StyleSheet::parse(
        css,
        lhtml_css::Origin::Author,
        None,
        lhtml_dom::QuirksMode::NoQuirks,
    )));
    stylist
}

#[test]
fn generated_text_cascades_before_and_after_without_changing_the_dom() {
    let doc = lhtml_parse::parse_document(
        b"<!doctype html><body style='margin:0;font-size:10px'><div id=host style='width:30px'>x y</div>",
        "text/html",
        Url::parse("file:///t.html").unwrap(),
    );
    let host = doc
        .descendants(NodeId::DOCUMENT)
        .find(|&n| doc.attr(n, "id") == Some("host"))
        .unwrap();
    let stylist = generated_stylist(
        r#"
        div::before, div::after { display:inline-block; content:"zz" }
        #host:before { content:"A\00A0"; margin-left:-2em }
        div::before { content:"overridden" }
        div::after { margin-right:-2em }
        .off::before, .off::after { content:none !important }
    "#,
    );
    let mut styles = stylist.style_document(&doc);
    let mut tree = build_box_tree(&doc, &styles, &NoImages);
    let viewport = Viewport {
        width: 800.,
        height: 600.,
    };
    let mut text = FixedTextSystem::new();
    let laid = Laid {
        doc,
        tree: layout(&tree, viewport, &mut text),
    };
    let atoms: Vec<_> = boxes(&laid)
        .into_iter()
        .filter(|b| b.1 == FragmentKind::InlineBlock)
        .map(|b| b.2)
        .collect();
    assert_eq!(atoms, [Rect::new(-20., 0., 20., 10.), Rect::new(30., 0., 20., 10.)]);
    assert_eq!(by_id(&laid, "host").height, 10.);
    let mut doc = laid.doc;
    assert_eq!(doc.children(host).count(), 1);
    doc.set_attribute(host, "class", "off");
    stylist.style_subtree(&doc, host, &mut styles);
    assert!(tree.rebuild_contents(&doc, &styles, &NoImages, host));
    let rebuilt = build_box_tree(&doc, &stylist.style_document(&doc), &NoImages);
    assert_eq!(
        layout(&tree, viewport, &mut text),
        layout(&rebuilt, viewport, &mut text)
    );
    assert_eq!(tree.len(), 4);
}

#[test]
fn generated_text_is_charged_before_whitespace_collapses() {
    let html = format!(
        "<!doctype html><body>{}",
        "<span></span>".repeat(MAX_LAYOUT_TEXT_BYTES / 1024 + 1)
    );
    let doc = lhtml_parse::parse_document(html.as_bytes(), "text/html", Url::parse("file:///t.html").unwrap());
    let stylist = generated_stylist(&format!("span::before {{content:'{}'}}", " ".repeat(1024)));
    let tree = build_box_tree(&doc, &stylist.style_document(&doc), &NoImages);
    assert!(tree.truncated);
    assert!(tree.len() <= MAX_FRAGMENTS);
}

/// Count the retained tree independently of layout's allowance.
fn fragment_count(tree: &FragmentTree) -> usize {
    fn count(children: &[Fragment]) -> usize {
        children.len()
            + children
                .iter()
                .map(|child| match child {
                    Fragment::Box(b) => count(&b.children),
                    Fragment::Line(line) => count(&line.children),
                    Fragment::Text(_) => 0,
                })
                .sum::<usize>()
    }
    tree.root.as_ref().map_or(0, |root| 1 + count(&root.children))
}

fn limited_layout(html: &str, per_node: usize, total: usize, glyphs: usize) -> (usize, bool) {
    let doc = lhtml_parse::parse_document(html.as_bytes(), "text/html", Url::parse("file:///t.html").unwrap());
    let styles = Stylist::new(MediaContext::screen(800., 600.)).style_document(&doc);
    let boxes = build_box_tree(&doc, &styles, &NoImages);
    let tree = flow::layout_with_budget(
        &boxes,
        Viewport {
            width: 800.,
            height: 600.,
        },
        &mut FixedTextSystem::new(),
        &mut BlockMeasurements::default(),
        None,
        flow::Budget::new(per_node, total, glyphs),
    );
    (fragment_count(&tree), tree.truncated)
}

#[test]
fn fragment_budget_counts_every_span_reopened_by_one_text_node() {
    let measure = |breaks: usize, blocks: usize, per_node, total| {
        let html = format!("<pre><span><span>{}</span></span></pre>", "\n".repeat(breaks)).repeat(blocks);
        limited_layout(&html, per_node, total, MAX_LAYOUT_GLYPHS)
    };
    // html, body, pre, then three fragments per newline. The fifth line
    // exceeds only the node cap. The next block has a fresh node allowance.
    assert_eq!(measure(4, 1, 12, 15), (15, false));
    assert_eq!(measure(5, 1, 12, 100), (15, true));
    assert_eq!(measure(4, 2, 12, 28), (28, false));
    assert_eq!(measure(4, 2, 12, 27), (25, true));
    assert_eq!(measure(512, 3, 12, 22), (22, true));
    // Different break nodes still reopen the same span.
    assert_eq!(limited_layout("<span><br><br><br>", 2, 100, 100), (6, true));
    // Two sibling spans can share one line without sharing a node allowance.
    assert_eq!(limited_layout("<span>a</span><span>b</span>", 3, 7, 2), (7, false));
}

#[test]
fn fragment_budget_limits_boxes_before_layout_and_counts_soft_wraps() {
    let html = format!("<pre><span>{}", "\n".repeat(MAX_FRAGMENTS_PER_NODE + 1));
    let doc = lhtml_parse::parse_document(html.as_bytes(), "text/html", Url::parse("file:///t.html").unwrap());
    let styles = Stylist::new(MediaContext::screen(800., 600.)).style_document(&doc);
    let boxes = build_box_tree(&doc, &styles, &NoImages);
    assert_eq!(boxes.len(), 4 + MAX_FRAGMENTS_PER_NODE);
    assert!(boxes.truncated);

    let html = format!(
        "<div style='width:1px;word-break:break-all'><span>{}",
        "a".repeat(MAX_FRAGMENTS_PER_NODE / 3 + 1)
    );
    let laid = lay_out(&html);
    // Each line emits a span, one text fragment and a line fragment.
    assert_eq!(fragment_count(&laid.tree), 3 + 3 * (MAX_FRAGMENTS_PER_NODE / 3));
    assert!(laid.tree.truncated);
}

#[test]
fn fragment_budget_includes_reused_blocks() {
    let doc = lhtml_parse::parse_document(
        b"<pre><span>\n\n</span></pre><pre id=b><span>\n\n</span></pre>",
        "text/html",
        Url::parse("file:///t.html").unwrap(),
    );
    let styles = Stylist::new(MediaContext::screen(800., 600.)).style_document(&doc);
    let boxes = build_box_tree(&doc, &styles, &NoImages);
    let viewport = Viewport {
        width: 800.,
        height: 600.,
    };
    let mut text = FixedTextSystem::new();
    let mut measurements = BlockMeasurements::default();
    let mut old = layout_changed(&boxes, viewport, &mut text, &mut measurements, None);
    assert_eq!(fragment_count(&old), 12);
    let b = doc
        .descendants(NodeId::DOCUMENT)
        .find(|&id| doc.attr(id, "id") == Some("b"))
        .unwrap();
    let dirty = doc.ancestors(b).chain([b]).collect();
    let changed = flow::layout_with_budget(
        &boxes,
        viewport,
        &mut text,
        &mut measurements,
        Some((&mut old, &dirty)),
        flow::Budget::new(12, 10, MAX_LAYOUT_GLYPHS),
    );
    assert_eq!(measurements.reused, 1);
    assert_eq!(fragment_count(&changed), 10);
    assert!(changed.truncated);
}

#[test]
fn fragment_budget_covers_glyphs_and_merged_text() {
    // "a b" spans two word segments but generates one text fragment.
    assert_eq!(limited_layout("<pre>a b\nc</pre>", 4, 7, 4), (7, false));
    assert_eq!(limited_layout("<pre>a b\nc</pre>", 4, 7, 3), (5, true));
    // Exhaust the shaping cache before the first word of each span.
    assert_eq!(limited_layout("<span>ab</span><span>cd</span>", 8, 10, 0), (2, true));
}

/// Every box fragment with its absolute border box, in tree order.
fn boxes(laid: &Laid) -> Vec<(Option<NodeId>, FragmentKind, Rect)> {
    fn walk(children: &[Fragment], x: f32, y: f32, out: &mut Vec<(Option<NodeId>, FragmentKind, Rect)>) {
        for child in children {
            match child {
                Fragment::Box(b) => {
                    out.push((b.node, b.kind, b.border_box().translate(x, y)));
                    walk(&b.children, x + b.content.x, y + b.content.y, out);
                }
                Fragment::Line(line) => walk(&line.children, x + line.rect.x, y + line.rect.y, out),
                Fragment::Text(_) => {}
            }
        }
    }
    let root = laid.tree.root.as_ref().unwrap();
    let mut out = vec![(root.node, root.kind, root.border_box())];
    walk(&root.children, root.content.x, root.content.y, &mut out);
    out
}

/// The border box of the first element with this id attribute.
fn by_id(laid: &Laid, id: &str) -> Rect {
    boxes(laid)
        .into_iter()
        .find(|(node, _, _)| node.is_some_and(|n| laid.doc.attr(n, "id") == Some(id)))
        .map(|(_, _, rect)| rect)
        .unwrap_or_else(|| panic!("no box for #{id}"))
}

/// The lines of the first block holding lines, with absolute rectangles.
fn lines(laid: &Laid) -> Vec<(Rect, Vec<String>)> {
    fn find(children: &[Fragment], x: f32, y: f32, out: &mut Vec<(Rect, Vec<String>)>) {
        for child in children {
            match child {
                Fragment::Box(b) => find(&b.children, x + b.content.x, y + b.content.y, out),
                Fragment::Line(line) => {
                    let texts = line
                        .children
                        .iter()
                        .filter_map(|f| match f {
                            Fragment::Text(t) => Some(t.text.clone()),
                            _ => None,
                        })
                        .collect();
                    out.push((line.rect.translate(x, y), texts));
                }
                Fragment::Text(_) => {}
            }
        }
    }
    let root = laid.tree.root.as_ref().unwrap();
    let mut out = Vec::new();
    find(&root.children, root.content.x, root.content.y, &mut out);
    out
}

#[test]
fn inherited_font_axes_reach_the_query_without_system_fonts() {
    let html = r#"<body style="font-variation-settings:'wdth' 75, 'opsz' 7, 'wdth' 81.5; font-optical-sizing:none">
        <span>inherited</span><p style="font-size:24px; font-optical-sizing:auto; font-variation-settings:normal">reset"#;
    let doc = lhtml_parse::parse_document(html.as_bytes(), "text/html", Url::parse("file:///axes.html").unwrap());
    let styles = Stylist::new(MediaContext::screen(800.0, 600.0)).style_document(&doc);
    let query = |name: &str| {
        let node = doc
            .descendants(NodeId::DOCUMENT)
            .find(|&n| doc.local_name(n) == Some(name))
            .unwrap();
        font_query(styles.get(node).unwrap())
    };
    let inherited = query("span");
    assert_eq!(inherited.optical_size, None);
    assert_eq!(inherited.variations.get(b"wdth"), Some(&81.5));
    assert_eq!(inherited.variations.get(b"opsz"), Some(&7.0));
    let reset = query("p");
    assert_eq!(reset.optical_size, Some(24.0));
    assert!(reset.variations.is_empty());
}

#[test]
fn sibling_margins_collapse() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <div id=a style='margin-bottom:20px;height:10px'></div>\
         <div id=b style='margin-top:30px;height:10px'></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(0.0, 0.0, 800.0, 10.0));
    assert_eq!(by_id(&laid, "b"), Rect::new(0.0, 40.0, 800.0, 10.0));
}

#[test]
fn a_first_childs_margin_collapses_with_its_parents() {
    // body's 8px margin and the p's 16px (1em) collapse to 16px; html is the root and
    // collapses with nothing
    let laid = lay_out("<!doctype html><p id=p>x</p>");
    let p = by_id(&laid, "p");
    assert_eq!((p.x, p.y, p.width), (8.0, 16.0, 784.0));
    let body = boxes(&laid)[1].2;
    assert_eq!((body.y, body.height), (16.0, 16.0));
    // ... and an element with padding keeps them apart
    let laid = lay_out("<!doctype html><body style='padding-top:1px'><p id=p>x</p>");
    assert_eq!(by_id(&laid, "p").y, 8.0 + 1.0 + 16.0);
}

#[test]
fn an_empty_block_collapses_through() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <div id=a style='height:10px'></div>\
         <div style='margin:10px 0 25px'></div>\
         <div id=b style='margin-top:5px;height:10px'></div>",
    );
    assert_eq!(by_id(&laid, "b").y, 10.0 + 25.0);
}

#[test]
fn mixed_calc_sizes_use_the_containing_block_before_box_sizing() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <section style='position:absolute;left:25px;top:25px;width:300px;height:100px;border:2px solid'>\
         <div id=a style='float:left;padding:5px;width:calc(50% - 10px);height:calc(100% - 10px)'></div>\
         <div id=b style='float:left;padding:5px;box-sizing:border-box;width:calc(10px + 50%);\
         max-width:calc(60% - 30px);height:calc(10px - 100%);min-height:calc(50px + 50%)'></div></section>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(27., 27., 150., 100.));
    assert_eq!(by_id(&laid, "b"), Rect::new(177., 27., 150., 100.));
    let indefinite = lay_out(
        "<!doctype html><body style='margin:0'><div id=parent style='height:calc(50% + 80px);\
         max-height:calc(10% + 1px)'><div style='height:20px'></div></div>",
    );
    assert_eq!(by_id(&indefinite, "parent").height, 20.);
}

#[test]
fn widths_follow_css_2_1() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <div id=a style='width:200px;margin:0 auto;padding:10px;border:5px solid'></div>\
         <div id=b style='width:50%;box-sizing:border-box;padding:0 10px'></div>\
         <div id=c style='max-width:100px;margin-left:auto'></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(285.0, 0.0, 230.0, 30.0));
    assert_eq!(by_id(&laid, "b").width, 400.0);
    assert_eq!(by_id(&laid, "c").x, 700.0);
}

#[test]
fn text_wraps_at_spaces_and_lines_stack() {
    let laid = lay_out_with(
        "<!doctype html><body style='margin:0;font-size:10px'><div style='width:50px'>aaa bbb  cc d</div>",
        800.0,
        &NoImages,
    );
    let lines = lines(&laid);
    let texts: Vec<Vec<String>> = lines.iter().map(|(_, t)| t.clone()).collect();
    assert_eq!(
        texts,
        vec![
            vec!["aaa ".to_string()],
            vec!["bbb ".to_string()],
            vec!["cc d".to_string()]
        ]
    );
    assert_eq!(lines[1].0, Rect::new(0.0, 10.0, 50.0, 10.0));
}

#[test]
fn css_wrap_opportunities() {
    let wrapped = |css: &str, text: &str, width: u32| {
        let laid = lay_out(&format!(
            "<!doctype html><meta charset=utf-8><body style='margin:0;font-size:10px;{css}'><div style='width:{width}px'>{text}</div>"
        ));
        lines(&laid)
            .into_iter()
            .map(|(_, text)| text.concat())
            .collect::<Vec<_>>()
    };
    assert_eq!(wrapped("overflow-wrap:normal", "abcdef", 30), ["abcdef"]);
    assert_eq!(
        wrapped("overflow-wrap:anywhere", "a \u{301}b", 10),
        ["a", " \u{301}", "b"]
    );
    assert_eq!(wrapped("overflow-wrap:normal", "a <i>\u{301}b</i>", 10), ["a \u{301}b"]);
    for value in ["break-word", "anywhere"] {
        let css = format!("overflow-wrap:{value}");
        assert_eq!(wrapped(&css, "x abcdef", 40), ["x ", "abcd", "ef"]);
        assert_eq!(wrapped(&css, "ab cd", 40), ["ab ", "cd"]);
        assert_eq!(wrapped(&css, "a\u{301}bc", 10), ["a\u{301}", "b", "c"]);
    }
    assert_eq!(wrapped("word-break:break-all", "x abcdef", 40), ["x ab", "cdef"]);
    assert_eq!(wrapped("word-break:break-all", "ab!", 10), ["a", "b!"]);
    // U+00A7 is class AI and U+0378 is XX. Neither is remapped to ideographic.
    // U+00A1 is OP in Unicode 15, so it does not exercise the Ambiguous arm.
    assert_eq!(
        wrapped("word-break:break-all", "\u{00A7}\u{00A7}", 10),
        ["\u{00A7}\u{00A7}"]
    );
    assert_eq!(
        wrapped("word-break:break-all", "\u{0378}\u{0378}", 10),
        ["\u{0378}\u{0378}"]
    );
    assert_eq!(wrapped("word-break:normal", "中文日本", 20), ["中文", "日本"]);
    assert_eq!(
        wrapped("word-break:normal", "中文<span>日本</span>", 20),
        ["中文", "日本"]
    );
    assert_eq!(wrapped("word-break:keep-all", "中文 日本", 20), ["中文 ", "日本"]);
    assert_eq!(wrapped("word-break:keep-all", "中文日本", 20), ["中文日本"]);
    // U+3012 is line-break class ID and not a letter, so keep-all still forbids the break.
    assert_eq!(
        wrapped("word-break:keep-all", "\u{3012}\u{3012}", 10),
        ["\u{3012}\u{3012}"]
    );
    assert_eq!(
        wrapped("word-break:keep-all", "中文<span>日本</span>", 20),
        ["中文日本"]
    );
    assert_eq!(
        wrapped("white-space:nowrap;overflow-wrap:anywhere", "abcdef", 20),
        ["abcdef"]
    );
    assert_eq!(wrapped("word-break:break-all", "ab<span>c</span>", 20), ["ab", "c"]);
    assert_eq!(wrapped("overflow-wrap:anywhere", "ab<span>c</span>", 20), ["ab", "c"]);
    assert_eq!(
        wrapped("overflow-wrap:anywhere", "a<span>b</span><span>cde</span>", 20),
        ["ab", "cd", "e"]
    );
    assert_eq!(
        wrapped("overflow-wrap:anywhere", "x abc<span>def</span>", 40),
        ["x ", "abcd", "ef"]
    );
    assert_eq!(wrapped("word-break:break-all", "ab<span>!</span>", 20), ["a", "b!"]);
}

#[test]
fn css_wrap_min_content() {
    for (css, min) in [
        ("overflow-wrap:normal", 60.0),
        ("overflow-wrap:break-word", 60.0),
        ("overflow-wrap:anywhere", 10.0),
        ("word-break:break-all", 10.0),
    ] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='font-size:10px;{css}'><div style='width:1px'><span id=ib style='display:inline-block'>abcdef</span></div>"
        ));
        assert_eq!(by_id(&laid, "ib").width, min, "{css}");
        let split = lay_out(&format!(
            "<!doctype html><body style='font-size:10px;{css}'><div style='width:1px'><span id=ib style='display:inline-block'>abc<i>def</i></span></div>"
        ));
        assert_eq!(by_id(&split, "ib").width, min, "inline boundary under {css}");
    }
}

#[test]
fn lines_align_and_break_where_told() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <div style='text-align:center;width:100px'>ab<br>c</div>\
         <div style='white-space:pre'>x  y\nz</div>",
    );
    let lines = lines(&laid);
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0].1, vec!["ab"]);
    assert_eq!(lines[1].1, vec!["c"]);
    assert_eq!(lines[2].1, vec!["x  y"]);
    assert_eq!(lines[3].1, vec!["z"]);
    // the centred text: "ab" is 20px wide in a 100px line
    fn text_x(f: &[Fragment]) -> Option<f32> {
        f.iter().find_map(|f| match f {
            Fragment::Box(b) => text_x(&b.children),
            Fragment::Line(l) => text_x(&l.children),
            Fragment::Text(t) => Some(t.rect.x),
        })
    }
    assert_eq!(text_x(&laid.tree.root.as_ref().unwrap().children), Some(40.0));
}

#[test]
fn inline_block_exports_only_its_last_visible_overflow_line_baseline() {
    // CSS 2.2 §10.8.1. The last line's baseline is 2 + 10 + 8 = 20px.
    // Empty and non-visible overflow boxes use the bottom margin edge at
    // 2 + 30 + 2 + 4 = 38px. The baseline-aligned image marks that edge.
    let style = "display:inline-block;height:30px;padding:2px;margin-bottom:4px";
    for overflow in ["hidden", "auto", "scroll"] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='margin:0;font-size:10px'>\
             <span id=a style='{style}'><div>x<br>y</div></span><span id=b style='{style}'></span>\
             <span id=c style='{style};overflow:{overflow}'>x<br>y</span><img id=d style='width:1px;height:1px'>"
        ));
        let baseline = by_id(&laid, "d").bottom();
        assert_eq!(baseline, 38.0);
        assert_eq!(by_id(&laid, "a").y + 20.0, baseline);
        assert_eq!(by_id(&laid, "b").bottom() + 4.0, baseline);
        assert_eq!(by_id(&laid, "c").bottom() + 4.0, baseline, "{overflow}");
    }
}

#[test]
fn inline_blocks_shrink_to_fit_and_sit_on_the_baseline() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <div>a<span id=ib style='display:inline-block;padding:2px'>bb cc</span></div>",
    );
    // max-content is "bb cc" (50px). Its inner line shares the outer baseline.
    let ib = by_id(&laid, "ib");
    assert_eq!((ib.x, ib.width, ib.height), (10.0, 54.0, 14.0));
    let line = lines(&laid)[0].0;
    assert_eq!(line.height, 14.0);
    assert_eq!(ib.y, 0.0);
}

#[test]
fn inline_boxes_get_a_fragment_per_line() {
    let laid = lay_out_with(
        "<!doctype html><body style='margin:0;font-size:10px'><div style='width:40px'>\
         <span id=s style='padding:0 5px'>aa bb</span></div>",
        800.0,
        &NoImages,
    );
    let spans: Vec<Rect> = boxes(&laid)
        .into_iter()
        .filter(|(node, kind, _)| *kind == FragmentKind::Inline && node.is_some())
        .map(|(_, _, r)| r)
        .collect();
    // The line-ending space collapses. "aa" takes the start padding and
    // "bb" takes the end padding.
    assert_eq!(spans.len(), 2);
    assert_eq!((spans[0].x, spans[0].width), (0.0, 25.0));
    assert_eq!((spans[1].x, spans[1].width), (0.0, 25.0));
}

#[test]
fn replaced_elements_use_their_natural_size_and_ratio() {
    struct Images;
    impl IntrinsicSizes for Images {
        fn image(&self, _element: NodeId) -> Option<ImageInfo> {
            Some(ImageInfo {
                url: "file:///i.png".into(),
                media_type: Some("image/png".into()),
                width: 40.0,
                height: 20.0,
                fingerprint: None,
            })
        }
    }
    let laid = lay_out_with(
        "<!doctype html><body style='margin:0'><img id=a><img id=b style='width:80px'>\
         <img id=c style='display:block;height:10px;margin:0 auto'>",
        800.0,
        &Images,
    );
    assert_eq!(by_id(&laid, "a").width, 40.0);
    assert_eq!(by_id(&laid, "b").height, 40.0);
    let c = by_id(&laid, "c");
    assert_eq!((c.x, c.width, c.height), (390.0, 20.0, 10.0));

    let constrained = lay_out_with(
        "<!doctype html><body style='margin:0'><div id=f style='float:left'>\
         <img id=i style='max-width:20px;vertical-align:top'></div>",
        800.,
        &Images,
    );
    assert_eq!(by_id(&constrained, "i"), Rect::new(0., 0., 20., 10.));
    assert_eq!(by_id(&constrained, "f").width, 20.);
}

#[test]
fn the_body_background_paints_the_canvas() {
    let laid = lay_out("<!doctype html><body style='background-color:#123456'>");
    assert_eq!(laid.tree.canvas_background, lhtml_css::Rgba::new(0x12, 0x34, 0x56, 255));
    assert_eq!(laid.tree.canvas_background_node, laid.doc.body());
    let laid = lay_out("<!doctype html><html style='background-color:red'><body style='background-color:blue'>");
    assert_eq!(laid.tree.canvas_background_node, laid.doc.document_element());
}

#[test]
fn the_document_grows_past_the_viewport() {
    let laid = lay_out("<!doctype html><body style='margin:0'><div style='height:1000px;width:900px'></div>");
    assert_eq!(
        laid.tree.scrollable,
        Size {
            width: 900.0,
            height: 1000.0
        }
    );
}

#[test]
fn hidden_and_whitespace_only_content_makes_no_boxes() {
    let laid = lay_out("<!doctype html><head><title>t</title></head><body>\n  <div>a</div>\n  <div>b</div>\n</body>");
    let doc = &laid.doc;
    let styles = Stylist::new(MediaContext::screen(800.0, 600.0)).style_document(doc);
    let dump = build_box_tree(doc, &styles, &NoImages).dump(doc);
    assert_eq!(
        dump,
        "Block <html> block-level\n  Block <body> block-level\n    Block <div> block-level\n      Text \"a\"\n    Block <div> block-level\n      Text \"b\"\n"
    );
}

/// A tree that does not come from the parser can nest as deep as its maker likes: past
/// MAX_BOX_DEPTH the box tree builder makes no more boxes for the elements, keeps their text
/// (and their line breaks and images) inline, and still hides `display: none`.
#[test]
fn a_deeper_tree_than_the_parser_makes_is_flattened() {
    let mut doc = Document::new(Url::parse("file:///deep.html").unwrap());
    let html = doc.create_element(lhtml_dom::QualName::html("html"), Vec::new());
    doc.append_child(NodeId::DOCUMENT, html);
    let body = doc.create_element(lhtml_dom::QualName::html("body"), Vec::new());
    doc.append_child(html, body);
    let mut parent = body;
    for i in 0..5_000 {
        let attrs = if i == 4_000 {
            vec![lhtml_dom::Attribute::new("style", "display:none")]
        } else {
            Vec::new()
        };
        let div = doc.create_element(lhtml_dom::QualName::html("div"), attrs);
        doc.append_child(parent, div);
        if i == 1_000 {
            doc.append_text(div, "a");
        }
        if i == 4_500 {
            doc.append_text(div, "hidden");
        }
        parent = div;
    }
    let styles = Stylist::new(MediaContext::screen(800.0, 600.0)).style_document(&doc);
    let boxes = build_box_tree(&doc, &styles, &NoImages);
    assert!(boxes.depth() <= MAX_BOX_DEPTH + 1, "{}", boxes.depth());
    let dump = boxes.dump(&doc);
    assert!(dump.contains("Text \"a\""), "the text past the limit is kept");
    assert!(!dump.contains("hidden"), "display: none still hides");
}

#[test]
fn vertical_align_anchors_atomic_margin_boxes_after_sizing_the_line() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <img id=a style='vertical-align:top;width:1px;height:1px'>\
         <span id=b style='display:inline-block;vertical-align:bottom;height:30px;margin:2px 0 4px'></span>\
         <img id=c style='vertical-align:bottom;width:1px;height:5px'>\
         <img id=d style='width:1px;height:6px'>",
    );
    assert_eq!(lines(&laid)[0].0.height, 36.0);
    assert_eq!(by_id(&laid, "a").y, 0.0);
    assert_eq!(by_id(&laid, "b").y, 2.0);
    assert_eq!(by_id(&laid, "c").y, 31.0);
    assert_eq!(by_id(&laid, "d").y, 2.0);
}

#[test]
fn vertical_align_moves_inline_subtrees_and_uses_own_line_height() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <img style='vertical-align:top;width:1px;height:40px'>\
         <span id=s style='vertical-align:bottom'>x<img id=i style='height:12px;width:1px'></span>\
         <span id=t style='vertical-align:top'>a<br>b</span>\
         <img id=p style='line-height:20px;vertical-align:25%;height:3px;width:1px'>",
    );
    assert_eq!(by_id(&laid, "s").y, 30.0);
    assert_eq!(by_id(&laid, "i").y, 26.0);
    assert_eq!(by_id(&laid, "t").y, 0.0);
    assert_eq!(by_id(&laid, "p").y, 40.0);
}

#[test]
fn relative_offsets_move_subtrees_after_normal_flow() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <div style='width:200px;height:80px'>\
         <div id=a style='position:relative;left:10%;right:9px;top:25%;bottom:8px'>\
         <div id=b style='height:15px;position:sticky;right:5%;top:25%;bottom:4px'></div></div>\
         <div id=c style='height:3px;left:10px'></div>\
         <div style='height:80px'><span id=d style='position:relative;bottom:25%;right:10%'>x<br>\
         <img id=i style='position:relative;width:10px;height:8px;left:5%'></span></div></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(20., 20., 200., 15.));
    assert_eq!(by_id(&laid, "b"), Rect::new(10., 16., 200., 15.));
    assert_eq!(by_id(&laid, "c"), Rect::new(0., 15., 200., 3.));
    assert_eq!(by_id(&laid, "d"), Rect::new(-20., -2., 10., 10.));
    assert_eq!(by_id(&laid, "i"), Rect::new(-10., 8., 10., 8.));
}

/// Change one leaf, leaving a sibling eligible for reuse. Compare every
/// fragment, including its descendants and the scrollable extent.
fn compare_relayout(html: &str, change: &str) {
    let mut doc = lhtml_parse::parse_document(html.as_bytes(), "text/html", Url::parse("file:///t.html").unwrap());
    let stylist = Stylist::new(MediaContext::screen(800., 600.));
    let viewport = Viewport {
        width: 800.,
        height: 600.,
    };
    let mut text = FixedTextSystem::new();
    let mut measurements = BlockMeasurements::default();
    let tree = build_box_tree(&doc, &stylist.style_document(&doc), &NoImages);
    let mut old = layout_changed(&tree, viewport, &mut text, &mut measurements, None);
    let node = doc
        .descendants(NodeId::DOCUMENT)
        .find(|&n| doc.attr(n, "id") == Some("dirty"))
        .unwrap();
    doc.set_attribute(node, "style", change);
    let dirty = doc.ancestors(node).chain([node]).collect();
    let tree = build_box_tree(&doc, &stylist.style_document(&doc), &NoImages);
    let changed = layout_changed(&tree, viewport, &mut text, &mut measurements, Some((&mut old, &dirty)));
    let full = layout(&tree, viewport, &mut text);
    assert_eq!(changed, full);
}

#[test]
fn relative_relayout_does_not_double_offset_a_sibling() {
    compare_relayout(
        "<!doctype html><body><div id=dirty></div>\
         <div><div style='position:relative;left:17px;top:4px'>unchanged</div></div>",
        "height:30px",
    );
}

#[test]
fn absolute_uses_positioned_padding_box_and_fixed_uses_viewport() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <div style='position:relative;left:10px;top:12px;width:180px;height:80px;border:3px solid;padding:10px'>\
         <div style='padding:11px;width:70px'>\
         <span id=a style='position:absolute;left:25%;top:10%;width:50%;height:50%'></span>\
         <span id=f style='position:fixed;right:10%;bottom:5%;width:40px;height:20px'></span></div></div>",
    );
    // The padding box starts at (13, 15) and measures 200 × 100.
    assert_eq!(by_id(&laid, "a"), Rect::new(63., 25., 100., 50.));
    assert_eq!(by_id(&laid, "f"), Rect::new(680., 550., 40., 20.));
}

#[test]
fn absolute_solves_stretch_auto_margins_and_constraints() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;position:relative;width:200px;height:120px'>\
         <div id=a style='position:absolute;left:10px;right:30px;top:7px;bottom:13px;\
         padding:3px;border:2px solid;margin:5px'></div>\
         <div id=b style='position:absolute;left:10px;right:10px;top:10px;bottom:10px;\
         max-width:80px;height:30px;min-height:50px;margin:auto'></div>\
         <div id=c style='position:absolute;left:10px;right:10px;top:0;bottom:0;\
         width:220px;height:150px;margin:auto'></div>\
         <div id=d style='position:absolute;right:20px;bottom:15px;\
         width:10px;min-width:50px;height:80px;max-height:60px'></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(15., 12., 150., 90.));
    // Re-solve the equations after clamping. In LTR a negative horizontal
    // remainder goes to the right margin. Vertically it still splits equally.
    assert_eq!(by_id(&laid, "b"), Rect::new(60., 35., 80., 50.));
    assert_eq!(by_id(&laid, "c"), Rect::new(10., -15., 220., 150.));
    assert_eq!(by_id(&laid, "d"), Rect::new(130., 45., 50., 60.));
}

#[test]
fn absolute_static_position_leaves_sibling_margins_and_line_flow_intact() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <div id=owner style='padding:4px'>\
         <p style='margin:0 0 9px;height:12px'></p>\
         <div id=a style='position:absolute;margin-left:3px;width:20px;height:80px'></div>\
         <div id=next style='margin-top:5px;height:10px'></div></div>\
         <div id=line style='width:20px'>a<span id=b style='position:absolute;width:100px;height:80px'></span>b</div>",
    );
    // Both the static position and the following sibling start below the
    // paragraph's 9px bottom margin. The 5px top margin collapses with it.
    assert_eq!(by_id(&laid, "a"), Rect::new(7., 25., 20., 80.));
    assert_eq!(by_id(&laid, "next").y, 25.);
    assert_eq!(by_id(&laid, "owner").height, 39.);
    assert_eq!(by_id(&laid, "line"), Rect::new(0., 39., 20., 10.));
    assert_eq!(by_id(&laid, "b"), Rect::new(10., 39., 100., 80.));
    assert_eq!(lines(&laid)[0].1.concat(), "ab");
}

#[test]
fn absolute_shrink_to_fit_contains_child_margins() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px;position:relative;width:60px;height:100px'>\
         <div id=a style='position:absolute;right:10px;bottom:5px'>\
         <div id=b style='margin:3px 0 7px'>aaa bbb</div></div>",
    );
    // 30px min-content < 50px available < 70px max-content. The resulting
    // two lines and both child margins contribute to the BFC's auto height.
    assert_eq!(by_id(&laid, "a"), Rect::new(0., 65., 50., 30.));
    assert_eq!(by_id(&laid, "b"), Rect::new(0., 68., 50., 20.));
}

#[test]
fn absolute_relayout_keeps_a_fixed_descendant_anchored_to_the_viewport() {
    compare_relayout(
        "<!doctype html><body style='margin:0'><div id=dirty style='height:10px'></div>\
         <div style='height:30px'><div style='position:fixed;top:0;left:5px'>unchanged</div></div>",
        "height:40px",
    );
}

#[test]
fn shrink_to_fit_uses_equivalent_intrinsic_widths_for_independent_wrappers() {
    // A margin inside a BFC and padding of the same size give equal widths.
    for wrapper in ["float:left", "display:table"] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='margin:0'>\
             <div id=a style='position:absolute;border:2px solid'><div style='width:80px;margin:7px'></div></div>\
             <div id=b style='{wrapper};padding:7px;border:2px solid'><div style='width:80px'></div></div>"
        ));
        assert_eq!(by_id(&laid, "a").width, 98.);
        assert_eq!(by_id(&laid, "b").width, 98., "{wrapper}");
    }
}

#[test]
fn absolute_children_do_not_supply_an_inline_block_baseline_or_intrinsic_width() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <span id=a style='display:inline-block;height:20px;padding:2px'>\
         <span style='position:relative'><span style='position:absolute;width:40px'>abc</span></span>\
         </span><img id=i style='width:1px;height:1px'>",
    );
    assert_eq!(by_id(&laid, "a").width, 4.);
    assert_eq!(by_id(&laid, "a").bottom(), by_id(&laid, "i").bottom());
}

#[test]
fn floats_pack_margin_boxes_and_drop_to_the_next_available_edge() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:100px'>\
         <div id=a style='float:left;width:30px;height:10px;margin:2px 4px 3px 6px'></div>\
         <div id=b style='float:right;width:20px;height:25px;margin:1px 3px 4px 2px'></div>\
         <div id=c style='float:left;width:40px;height:10px'></div>\
         <div id=d style='float:left;width:20px;height:10px'></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(6., 2., 30., 10.));
    assert_eq!(by_id(&laid, "b"), Rect::new(77., 1., 20., 25.));
    // Only 35px remain until the first float ends. A later float cannot
    // jump above its predecessor even if it fits that earlier gap.
    assert_eq!(by_id(&laid, "c"), Rect::new(0., 15., 40., 10.));
    assert_eq!(by_id(&laid, "d"), Rect::new(40., 15., 20., 10.));
}

#[test]
fn clearance_tracks_the_requested_float_sides() {
    for (clear, y) in [("none", 0.), ("left", 15.), ("right", 30.), ("both", 30.)] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='margin:0;width:100px'>\
             <div style='float:left;width:30px;height:10px;margin-bottom:5px'></div>\
             <div style='float:right;width:20px;height:27px;margin-bottom:3px'></div>\
             <div id=a style='clear:{clear};height:5px'></div>"
        ));
        assert_eq!(by_id(&laid, "a").y, y, "{clear}");
    }
}

#[test]
fn lines_recover_the_full_width_below_a_float() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:100px;font-size:10px'>\
         <div style='float:left;width:40px;height:20px'></div>\
         <div>aaa bbb ccc ddd</div>",
    );
    let lines = lines(&laid);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].0, Rect::new(40., 0., 60., 10.));
    assert_eq!(lines[1].0, Rect::new(40., 10., 60., 10.));
    assert_eq!(lines[2].0, Rect::new(0., 20., 100., 10.));
    assert_eq!(lines[2].1.concat(), "ccc ddd");
}

#[test]
fn flow_root_contains_floats_through_ordinary_descendants() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <div id=root style='display:flow-root'><div id=ordinary>\
         <span id=f style='float:left;margin:2px 5px 3px;height:20px'>abc</span></div></div>\
         <div id=next style='height:1px'></div>",
    );
    assert_eq!(by_id(&laid, "f"), Rect::new(5., 2., 30., 20.));
    assert_eq!(by_id(&laid, "ordinary").height, 0.);
    assert_eq!(by_id(&laid, "root").height, 25.);
    assert_eq!(by_id(&laid, "next").y, 25.);
}

#[test]
fn flow_roots_avoid_external_float_margin_boxes() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:100px'>\
         <div style='float:left;width:35px;height:50px;margin-right:5px'></div>\
         <div id=a style='display:flow-root;width:50px;height:10px'></div>\
         <div id=b style='display:flow-root;width:70px;height:10px'></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(40., 0., 50., 10.));
    assert_eq!(by_id(&laid, "b"), Rect::new(0., 50., 70., 10.));
}

#[test]
fn float_relayout_rewraps_an_unchanged_sibling() {
    compare_relayout(
        "<!doctype html><body style='margin:0;width:100px;font-size:10px'>\
         <div id=dirty style='float:left;width:20px;height:20px'></div>\
         <div>aaa bbb ccc ddd</div>",
        "float:left;width:40px;height:20px",
    );
}

#[test]
fn floats_fit_beside_an_existing_line_and_lower_an_oversized_word() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:100px;font-size:10px'>\
         <div><img id=a style='vertical-align:top;width:10px;height:15px'>\
         <img id=b style='float:right;width:20px;height:15px'></div>\
         <div style='float:left;width:60px;height:25px'></div><div>abcde</div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(0., 0., 10., 15.));
    assert_eq!(by_id(&laid, "b"), Rect::new(80., 0., 20., 15.));
    assert_eq!(lines(&laid)[1].0, Rect::new(0., 40., 100., 10.));
}

#[test]
fn definite_height_clamps_before_resolving_percentages() {
    for (css, expected) in [
        ("height:200px;max-height:100px", 50.),
        ("height:20px;min-height:80px", 40.),
        ("height:20px;min-height:80px;max-height:40px", 40.),
        ("min-height:80px", 0.),
    ] {
        let laid = lay_out(&format!(
            "<!doctype html><div style='{css}'><div id=c style='height:50%'></div></div>"
        ));
        assert_eq!(by_id(&laid, "c").height, expected, "{css}");
    }
}

#[test]
fn zero_used_height_does_not_erase_a_definite_margin_separator() {
    for (height, expected) in [("20px", 40.), ("0", 30.), ("auto", 30.)] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='margin:0'><div style='height:10px'></div>\
             <div style='height:{height};max-height:0;margin:10px 0 20px'></div>\
             <div id=n style='height:1px'></div>"
        ));
        assert_eq!(by_id(&laid, "n").y, expected, "{height}");
    }
}

#[test]
fn auto_height_preserves_an_adjoining_margin_across_a_maximum() {
    let laid = lay_out(
        "<!doctype html><div id=g style='border-bottom:1px solid'>\
         <div id=p style='max-height:99px'><div style='height:300px;margin-bottom:100px'></div></div></div>",
    );
    assert_eq!(by_id(&laid, "p").height, 99.);
    assert_eq!(by_id(&laid, "g").height, 200.);
}

#[test]
fn internal_table_boxes_use_only_applicable_dimensions_and_edges() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:120px'>\
         <div id=row style='display:table-row;margin:5px;padding:7px;max-width:1px'>\
         <div id=cell style='display:table-cell;margin:inherit;padding:3px'>\
         <div id=inner style='height:10px;margin:inherit'></div></div></div>\
         <div id=col style='display:table-column;margin:12px;min-height:90px;width:8px'></div>\
         <div id=cap style='display:table-caption;margin:2px;padding:4px;height:5px'></div>",
    );
    assert_eq!(by_id(&laid, "row"), Rect::new(0., 0., 120., 26.));
    assert_eq!(by_id(&laid, "cell"), Rect::new(0., 0., 120., 26.));
    // Computed margins still inherit through the row and cell.
    assert_eq!(by_id(&laid, "inner"), Rect::new(8., 8., 104., 10.));
    assert_eq!(by_id(&laid, "col"), Rect::new(0., 26., 8., 0.));
    assert_eq!(by_id(&laid, "cap"), Rect::new(2., 28., 116., 13.));
}

#[test]
fn min_height_separates_only_when_it_constrains_auto_height() {
    for (child, parent, next) in [(49, 50., 54.), (50, 50., 60.), (80, 80., 90.)] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='margin:0'>\
             <div id=p style='min-height:50px;margin-bottom:4px'>\
             <div style='height:{child}px;margin-bottom:10px'></div></div>\
             <div id=n style='height:1px'></div>"
        ));
        assert_eq!(by_id(&laid, "p").height, parent);
        assert_eq!(by_id(&laid, "n").y, next);
    }
}

#[test]
fn removing_the_last_float_releases_the_siblings_lines() {
    compare_relayout(
        "<!doctype html><body style='margin:0;width:100px;font-size:10px'>\
         <div id=dirty style='float:left;width:40px;height:20px'></div>\
         <div>aaa bbb ccc ddd</div>",
        "height:20px",
    );
}

#[test]
fn float_avoidance_uses_constrained_width_and_remaining_auto_margin_space() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:100px'>\
         <div style='float:right;width:40px;height:20px'></div>\
         <div id=a style='display:flow-root;width:40%;margin-left:auto;height:5px'></div>\
         <div id=b style='display:flow-root;width:20px;min-width:80px;height:5px'></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(20., 0., 40., 5.));
    assert_eq!(by_id(&laid, "b"), Rect::new(0., 20., 80., 5.));
}

#[test]
fn shrink_to_fit_observes_child_width_constraints() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <div id=a style='position:absolute'><div style='width:200px;max-width:100px'></div></div>\
         <div id=b style='float:right'><div style='min-width:60px'></div></div>",
    );
    assert_eq!(by_id(&laid, "a").width, 100.);
    assert_eq!(by_id(&laid, "b").width, 60.);
}

#[test]
fn relative_percentages_respect_the_length_limit() {
    let laid = lay_out("<!doctype html><body style='margin:0'><div id=a style='position:relative;left:1e38%'></div>");
    assert_eq!(by_id(&laid, "a").x, lhtml_css::MAX_LENGTH);
}

mod table;

#[test]
fn clearing_break_keeps_later_floats_off_the_completed_line() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px;width:200px'>\
         <div style='float:left;width:30px;height:40px'></div>\
         <div style='float:right;width:30px;height:70px'></div>\
         <br style='clear:left'><div id=a style='float:left;width:30px;height:10px'></div>\
         <br style='clear:both'><div id=b style='float:left;width:30px;height:10px'></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(0., 40., 30., 10.));
    assert_eq!(by_id(&laid, "b"), Rect::new(0., 70., 30., 10.));
}

#[test]
fn intrinsic_widths_include_projecting_inline_edges() {
    for (width, expected) in [("min-content", 40.), ("fit-content", 70.), ("max-content", 90.)] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='width:70px;margin:0;font-size:10px'>\
             <span id=p style='display:inline-block;width:{width}'>\
             <span style='margin-inline:-10px -20px'>abcde fghijk</span></span>"
        ));
        assert_eq!(by_id(&laid, "p").width, expected, "{width}");
    }
}

#[test]
fn horizontal_logical_margins_compete_with_physical_margins_in_cascade_order() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:100px'>\
         <div id=a style='margin-inline:10px 20px;margin-left:15px'></div>\
         <div id=b style='margin-left:15px;--pair:10px 20px;margin-inline:var(--pair);direction:rtl'></div>\
         <div id=c style='margin-inline-end:30px;direction:rtl;margin-left:2px!important'></div>",
    );
    assert_eq!(by_id(&laid, "a"), Rect::new(15., 0., 65., 0.));
    assert_eq!(by_id(&laid, "b"), Rect::new(20., 0., 70., 0.));
    assert_eq!(by_id(&laid, "c"), Rect::new(2., 0., 98., 0.));
}

#[test]
fn closing_inline_edges_participate_in_the_last_break_decision() {
    for child in ["<u>abc</u>.", "<img style='width:40px;height:10px'>"] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='margin:0;width:50px;font-size:10px'>\
             <span style='margin-right:-20px'>x {child}</span>"
        ));
        assert_eq!(lines(&laid).len(), 1, "{child}");
    }
}

#[test]
fn a_wrapped_inline_background_ends_before_collapsed_spaces() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:40px;font-size:10px'>\
         <span id=s style='background:green'>abcd efgh ijkl</span>",
    );
    assert_eq!(by_id(&laid, "s").width, 40.);
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:40px;font-size:10px'>\
         <span id=s style='white-space:pre-wrap;padding:0 5px'>aa bb</span>",
    );
    assert_eq!(by_id(&laid, "s").width, 35.);
}

#[test]
fn hidden_parent_border_width_is_inherited_before_suppressing_its_used_width() {
    for kind in ["none", "hidden"] {
        let laid = lay_out(&format!(
            "<!doctype html><body style='margin:0;font-size:10px;border:2em {kind}'>\
             <div id=c style='font-size:12px;border:solid;border-width:inherit;width:40px;height:10px'></div>"
        ));
        assert_eq!(by_id(&laid, "c"), Rect::new(0., 0., 80., 50.));
    }
}

#[test]
fn horizontal_margins_follow_the_containing_blocks_direction() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0'>\
         <div id=outer style='width:100px;direction:rtl'>\
         <div id=a style='direction:ltr;width:20px;margin:0 10px 0 3px'></div>\
         <img id=b style='display:block;width:20px;height:1px;margin-right:-5px'>\
         <div id=c style='width:140px;margin:auto'></div>\
         <div id=d style='width:80px;margin-left:50px;margin-right:auto'></div>\
         <div id=e style='max-width:50px;margin-right:10%'></div>\
         </div>",
    );
    assert_eq!(by_id(&laid, "outer").x, 0.);
    assert_eq!(by_id(&laid, "a").x, 70.);
    assert_eq!(by_id(&laid, "b").x, 85.);
    assert_eq!(by_id(&laid, "c").x, -40.);
    assert_eq!(by_id(&laid, "d").x, 20.);
    assert_eq!(by_id(&laid, "e").x, 40.);
    compare_relayout(
        "<!doctype html><body style='margin:0'><div id=dirty style='width:100px'>\
         <div style='direction:ltr;width:40px'></div></div>",
        "width:100px;direction:rtl",
    );
}

#[test]
fn automatic_start_margin_cannot_absorb_negative_free_space() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;width:100px'>\
         <div id=a style='width:80px;margin-left:auto;margin-right:50px'></div>\
         <div id=b style='width:200px;margin-left:auto;margin-right:-160px'></div>",
    );
    assert_eq!(by_id(&laid, "a").x, 0.);
    assert_eq!(by_id(&laid, "b").x, 60.);
}

#[test]
fn rtl_inline_keeps_its_right_edge_on_the_first_line_and_left_edge_on_the_last() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <div style='width:100px;direction:rtl'>\
         <span id=a style='margin:0 7px 0 5px;padding:0 2px 0 1px;border-left:4px solid;border-right:3px solid'>\
         <i id=x>a</i><br><i id=y>b</i></span></div>\
         <div style='width:100px;direction:rtl;text-align:end'><i id=z>c</i></div>",
    );
    assert_eq!(by_id(&laid, "a").x, 78.);
    assert_eq!(by_id(&laid, "x").x, 78.);
    assert_eq!(by_id(&laid, "y").x, 90.);
    assert_eq!(by_id(&laid, "z").x, 0.);
}

#[test]
fn inline_continuations_surround_the_hoisted_block_and_share_the_node_budget() {
    let html = "<!doctype html><body style='margin:0;font-size:10px'>\
                <div style='width:100px'><span id=s style='border:2px solid;padding:0 3px'>\
                <i>a<div id=dirty style='width:20px;height:6px'></div>b</i></span></div>";
    let laid = lay_out(html);
    let parts: Vec<_> = boxes(&laid)
        .into_iter()
        .filter(|(node, _, _)| node.is_some_and(|n| laid.doc.attr(n, "id") == Some("s")))
        .map(|(_, kind, rect)| (kind, rect))
        .collect();
    assert_eq!(
        parts,
        [
            (FragmentKind::Inline, Rect::new(0., -2., 15., 14.)),
            (FragmentKind::Inline, Rect::new(0., 14., 15., 14.)),
        ]
    );
    assert_eq!(by_id(&laid, "dirty"), Rect::new(0., 10., 20., 6.));
    compare_relayout(html, "height:18px");
    let pieces = "<span>a<div></div>b<div></div>c<div></div>d</span>";
    assert!(limited_layout(pieces, 3, 100, 100).1);
    assert!(!limited_layout(pieces, 4, 100, 100).1);
}

#[test]
fn an_empty_split_inline_end_keeps_its_border_even_at_zero_advance() {
    let laid = lay_out(
        "<!doctype html><body style='margin:0;font-size:10px'>\
         <div id=container><span id=end style='font-size:40px;border-right:40px solid;margin-right:-40px'>\
         <div></div></span></div>",
    );
    assert_eq!(by_id(&laid, "end"), Rect::new(0., 0., 40., 40.));
    assert_eq!(by_id(&laid, "container").height, 40.);
}

/// Border boxes of the image and its shrink-to-fit wrapper.
fn replaced_boxes(css: &str, natural: (f32, f32)) -> (Rect, Rect) {
    struct Image(f32, f32);
    impl IntrinsicSizes for Image {
        fn image(&self, _: NodeId) -> Option<ImageInfo> {
            Some(ImageInfo {
                url: "file:///picture.png".into(),
                media_type: Some("image/png".into()),
                width: self.0,
                height: self.1,
                fingerprint: None,
            })
        }
    }
    let laid = lay_out_with(
        &format!(
            "<!doctype html><body style='margin:0'><span id=p style='display:inline-block;vertical-align:top'>\
             <img id=i style='vertical-align:top;{css}'></span>"
        ),
        800.,
        &Image(natural.0, natural.1),
    );
    (by_id(&laid, "i"), by_id(&laid, "p"))
}

#[test]
fn replaced_border_box_limits_apply_to_the_content_ratio() {
    for (natural, constraint) in [
        ((180., 90.), "max-width:100px"),
        ((180., 90.), "max-height:55px"),
        ((40., 20.), "min-height:55px"),
        ((40., 20.), "min-width:100px"),
    ] {
        let css = format!("box-sizing:border-box;padding:4px;border:1px solid;{constraint}");
        let expected = Rect::new(0., 0., 100., 55.);
        assert_eq!(replaced_boxes(&css, natural), (expected, expected), "{constraint}");
    }
    let (image, _) = replaced_boxes("box-sizing:border-box;padding:5px;max-width:4px", (40., 20.));
    assert_eq!((image.width, image.height), (10., 10.));
}

#[test]
fn replaced_incompatible_constraints_pin_opposing_limits() {
    for (natural, css) in [
        ((25., 50.), "min-width:75px;max-height:75px"),
        ((50., 25.), "max-width:75px;min-height:75px"),
        ((300., 375.), "min-width:75px;max-width:150px;max-height:75px"),
        ((375., 300.), "max-width:75px;min-height:75px;max-height:150px"),
    ] {
        let expected = Rect::new(0., 0., 75., 75.);
        assert_eq!(replaced_boxes(css, natural), (expected, expected), "{css}");
    }
}

#[test]
fn replaced_height_constraints_reach_the_intrinsic_width() {
    let (image, wrapper) = replaced_boxes("max-height:30px", (120., 60.));
    assert_eq!((image.width, image.height), (60., 30.));
    assert_eq!(wrapper.width, 60.);
    for css in ["height:80px;max-height:40px", "width:20px;min-width:80px"] {
        let expected = Rect::new(0., 0., 80., 40.);
        assert_eq!(replaced_boxes(css, (100., 50.)), (expected, expected), "{css}");
    }
}
