use super::*;
use crate::{DocumentInput, DocumentSession, Engine, Viewport};
use lhtml_display_list::{DisplayItem, DisplayList};
use lhtml_text::FixedTextSystem;
use url::Url;

fn page() -> (Engine<FixedTextSystem>, DocumentSession) {
    let mut engine = Engine::with_fixed_font();
    let input = DocumentInput::html(
        include_bytes!("../../../../examples/login.html").as_slice(),
        Url::parse("file:///app/login.html").unwrap(),
    );
    let session = engine
        .load(
            &input,
            Viewport::new(460., 300.),
            &crate::resource::MemoryResolver::new(),
        )
        .unwrap();
    (engine, session)
}
fn region<'a>(s: &'a DocumentSession, name: &str) -> &'a AccessibleRegion {
    s.rendered()
        .display_list
        .accessibility
        .iter()
        .find(|r| r.name == name)
        .unwrap()
}
fn named(s: &DocumentSession, tag: &str) -> NodeId {
    s.document()
        .descendants(NodeId::DOCUMENT)
        .find(|n| s.document().is_html_element(*n, tag))
        .unwrap()
}
fn click(s: &DocumentSession, name: &str, secondary: bool) -> Input {
    let r = region(s, name).bounds;
    Input::Pointer {
        x: r.x + 1.,
        y: r.y + 1.,
        secondary,
    }
}
fn painted(s: &DocumentSession) -> String {
    s.rendered()
        .display_list
        .items
        .iter()
        .filter_map(|i| {
            if let DisplayItem::Text(t) = i {
                Some(t.text.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn compare_full(engine: &mut Engine<FixedTextSystem>, s: &mut DocumentSession) {
    let incremental = s.rendered().display_list.clone();
    crate::on_engine_stack(|| engine.restyle_and_render(s));
    assert_eq!(incremental, s.rendered().display_list);
    assert_eq!(DisplayList::from_bytes(&incremental.to_bytes()).unwrap(), incremental);
    assert_eq!(DisplayList::from_json(&incremental.to_json()).unwrap(), incremental);
}

#[test]
fn tabs_and_cards_follow_the_hit_geometry_and_reuse_neighboring_blocks() {
    let (mut engine, mut s) = page();
    let mut events = Vec::new();
    let collapsed_y = region(&s, "Selection details").bounds.y;
    let input = click(&s, "Identity", false);
    engine.input(&mut s, input, |e| events.push(e));
    assert_eq!(region(&s, "Identity").expanded, Some(true));
    assert!(region(&s, "Selection details").bounds.y > collapsed_y);
    assert!(s.measurements.reused > 0);
    compare_full(&mut engine, &mut s);
    let input = click(&s, "Documentation", false);
    engine.input(&mut s, input, |e| events.push(e));
    assert_eq!(
        events.pop(),
        Some(HostEvent::OpenDocumentation("/docs/identity".into()))
    );
    let input = click(&s, "Identity", false);
    engine.input(&mut s, input, |e| events.push(e));
    assert_eq!(region(&s, "Identity").expanded, Some(false));
    assert_eq!(region(&s, "Selection details").bounds.y, collapsed_y);

    let input = click(&s, "Account", false);
    engine.input(&mut s, input, |e| events.push(e));
    assert_eq!(events.pop(), Some(HostEvent::Fragment("#login/account".into())));
    assert!(
        !s.rendered()
            .display_list
            .accessibility
            .iter()
            .any(|r| r.name == "Identity")
    );
    engine.input(&mut s, Input::Key(Key::Right), |e| events.push(e));
    assert_eq!(events.pop(), Some(HostEvent::Fragment("#login/api".into())));
    assert_eq!(region(&s, "API").selected, Some(true));
    assert!(region(&s, "API").focused);
    compare_full(&mut engine, &mut s);
}

#[test]
fn typed_data_and_theme_change_paint_and_accessible_controls_are_reachable() {
    let (mut engine, mut s) = page();
    let theme = named(&s, "lm-theme");
    let mut properties = BTreeMap::new();
    properties.insert("--lm-surface".into(), ThemeValue::Color([11, 22, 33, 255]));
    properties.insert("--caption".into(), ThemeValue::Text("a\"; color: red".into()));
    engine.set_element_data(
        &mut s,
        theme,
        ElementData::Theme(Theme {
            name: "paper".into(),
            properties,
        }),
    );
    assert!(
        s.rendered()
            .display_list
            .items
            .iter()
            .any(|i| matches!(i,DisplayItem::Rect{color,..} if (color.r,color.g,color.b)==(11,22,33)))
    );
    let body = s.document().body().unwrap();
    let custom = &s.styles().get(body).unwrap().custom;
    for name in ["--lm-theme", "--lm-base", "--caption"] {
        assert!(custom.contains_key(name));
    }
    assert_eq!(s.document().attr(body, "data-theme"), Some("paper"));
    assert!(s.document().element(body).unwrap().classes().any(|c| c == "light"));

    let icon = named(&s, "lm-icon");
    let side = named(&s, "lm-side");
    let cards = named(&s, "lm-api-cards");
    engine.set_element_data(
        &mut s,
        icon,
        ElementData::Icon {
            letters: "AB".into(),
            state: "error".into(),
        },
    );
    engine.set_element_data(
        &mut s,
        side,
        ElementData::Side {
            tool: "Tool A".into(),
            pick: "Pick B".into(),
        },
    );
    assert!(painted(&s).contains("AB"));
    assert!(s.document().text_content(icon).contains('!'));
    assert_eq!(s.document().text_content(side), "Tool APick B");
    engine.set_element_data(
        &mut s,
        cards,
        ElementData::ApiCards(vec![ApiCard {
            title: "<data>".into(),
            parts: vec!["Quotes".into()],
            used_calls: vec!["read".into()],
            unused_calls: vec!["write".into()],
            ..Default::default()
        }]),
    );
    assert!(
        s.document()
            .descendants(cards)
            .all(|n| !s.document().is_html_element(n, "data"))
    );
    let mut reached = std::collections::HashSet::new();
    for _ in 0..16 {
        engine.input(&mut s, Input::Key(Key::Tab), |_| {});
        reached.insert(
            s.rendered()
                .display_list
                .accessibility
                .iter()
                .find(|r| r.focused)
                .unwrap()
                .name
                .clone(),
        );
    }
    for name in [
        "Current theme",
        "Login ready",
        "Selection details",
        "Actions",
        "Account",
        "API",
        "<data>",
    ] {
        assert!(reached.contains(name), "{name}");
    }
    let input = click(&s, "<data>", false);
    engine.input(&mut s, input, |_| {});
    assert!(painted(&s).contains("Unused"));
    compare_full(&mut engine, &mut s);
}

#[test]
fn menu_long_press_pointer_keyboard_and_wheel() {
    let (mut engine, mut s) = page();
    let b = region(&s, "Identity").bounds;
    let (x, y) = (b.x + 1., b.y + 1.);
    for key in [Key::Escape, Key::Tab] {
        engine.input(&mut s, Input::TouchStart { x, y, ms: 10 }, |_| {});
        engine.input(&mut s, Input::Hold { ms: 510 }, |_| {});
        engine.input(&mut s, Input::TouchEnd { x, y, ms: 511 }, |_| {});
        let item = region(&s, "Inspect selection");
        assert!(item.focused);
        assert_eq!(item.bounds.x, x);
        assert_eq!(item.bounds.y, y);
        engine.input(&mut s, Input::Key(key), |_| {});
        assert!(region(&s, "Identity").focused);
        assert!(
            !s.rendered()
                .display_list
                .accessibility
                .iter()
                .any(|r| r.role == "menuitem")
        );
    }
    engine.input(&mut s, Input::TouchStart { x, y, ms: 0 }, |_| {});
    engine.input(&mut s, Input::TouchMove { x: x + 9., y }, |_| {});
    engine.input(&mut s, Input::Hold { ms: 501 }, |_| {});
    assert!(s.elements.open.is_none());
    engine.input(&mut s, Input::Pointer { x, y, secondary: true }, |_| {});
    engine.input(&mut s, Input::Key(Key::Down), |_| {});
    let mut events = Vec::new();
    engine.input(&mut s, Input::Key(Key::Enter), |e| events.push(e));
    assert_eq!(events, [HostEvent::MenuAction("copy-name".into())]);
    let target = s.document().node_id(region(&s, "Identity").node as usize);
    engine.input(&mut s, Input::Wheel { x, y, dx: 0., dy: 24. }, |e| events.push(e));
    assert_eq!(
        events.last(),
        Some(&HostEvent::Scroll {
            target,
            dx: 0.,
            dy: 24.
        })
    );
    compare_full(&mut engine, &mut s);
}

#[test]
fn host_can_restore_the_theme_and_address_before_first_paint() {
    let mut engine = Engine::with_fixed_font();
    let input = DocumentInput::html(
        "<style>body{background-color:var(--page)}</style>\
        <lm-theme></lm-theme><lm-tabs name=login><lm-tab value=one>First</lm-tab>\
        <lm-tab value=two>Second</lm-tab></lm-tabs><img src=later.png>",
        Url::parse("file:///app/index.html").unwrap(),
    );
    let mut load = engine.begin(&input, Viewport::new(240., 180.)).unwrap();
    let doc = load.document().unwrap();
    let control = |tag| {
        doc.descendants(NodeId::DOCUMENT)
            .find(|&n| doc.is_html_element(n, tag))
            .unwrap()
    };
    let theme = control("lm-theme");
    let tabs = control("lm-tabs");
    assert!(load.set_element_data(
        theme,
        ElementData::Theme(Theme {
            name: "paper".into(),
            properties: BTreeMap::from([("--page".into(), ThemeValue::Color([1, 2, 3, 255]))])
        })
    ));
    assert!(load.set_element_data(tabs, ElementData::SelectTab("two".into())));
    let list = &load.paint(&mut engine).unwrap().display_list;
    assert_eq!(list.background, lhtml_display_list::Color::rgba(1, 2, 3, 255));
    assert!(
        list.accessibility
            .iter()
            .any(|r| r.name == "two" && r.selected == Some(true))
    );
    assert_eq!(load.requests().len(), 1);
}
