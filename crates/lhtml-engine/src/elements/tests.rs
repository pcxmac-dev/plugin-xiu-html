use super::*;
use crate::{DocumentInput, DocumentSession, Engine, Viewport};
use lhtml_display_list::{DisplayItem, DisplayList};
use lhtml_text::FixedTextSystem;
use url::Url;

fn load(html: &str, width: f32, height: f32) -> (Engine<FixedTextSystem>, DocumentSession) {
    let mut engine = Engine::with_fixed_font();
    let input = DocumentInput::html(html.as_bytes(), Url::parse("file:///app/page.html").unwrap());
    let session = engine
        .load(
            &input,
            Viewport::new(width, height),
            &crate::resource::MemoryResolver::new(),
        )
        .unwrap();
    (engine, session)
}
fn page() -> (Engine<FixedTextSystem>, DocumentSession) {
    load(include_str!("../../../../examples/login.html"), 460., 300.)
}
fn find<'a>(s: &'a DocumentSession, name: &str, role: &str) -> Option<&'a AccessibleRegion> {
    s.rendered()
        .display_list
        .accessibility
        .iter()
        .find(|r| r.name == name && (role.is_empty() || r.role == role))
}
fn region<'a>(s: &'a DocumentSession, name: &str) -> &'a AccessibleRegion {
    find(s, name, "").unwrap_or_else(|| panic!("no region {name}"))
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
fn focused(s: &DocumentSession) -> Option<String> {
    s.rendered()
        .display_list
        .accessibility
        .iter()
        .find(|r| r.focused)
        .map(|r| r.name.clone())
}
fn compare_full(engine: &mut Engine<FixedTextSystem>, s: &mut DocumentSession) {
    let incremental = s.rendered().display_list.clone();
    crate::on_engine_stack(|| engine.restyle_and_render(s));
    assert_eq!(incremental, s.rendered().display_list);
    assert_eq!(DisplayList::from_bytes(&incremental.to_bytes()).unwrap(), incremental);
    assert_eq!(DisplayList::from_json(&incremental.to_json()).unwrap(), incremental);
}
fn send(engine: &mut Engine<FixedTextSystem>, s: &mut DocumentSession, input: Input) -> Vec<HostEvent> {
    let mut events = Vec::new();
    engine.input(s, input, |e| events.push(e));
    events
}

#[test]
fn tabs_and_cards_follow_the_hit_geometry_and_reuse_neighboring_blocks() {
    let (mut engine, mut s) = page();
    let collapsed_y = region(&s, "Selection details").bounds.y;
    let input = click(&s, "Identity", false);
    assert_eq!(
        send(&mut engine, &mut s, input),
        [HostEvent::Fold {
            node: named(&s, "lm-api-cards"),
            key: "Identity".into(),
            open: true
        }]
    );
    assert_eq!(region(&s, "Identity").expanded, Some(true));
    assert!(region(&s, "Selection details").bounds.y > collapsed_y);
    assert!(s.measurements.reused > 0);
    compare_full(&mut engine, &mut s);
    let input = click(&s, "Documentation for Identity", false);
    assert_eq!(
        send(&mut engine, &mut s, input),
        [HostEvent::OpenDocumentation("https://example.com/docs/identity".into())]
    );
    let input = click(&s, "Identity", false);
    send(&mut engine, &mut s, input);
    assert_eq!(region(&s, "Identity").expanded, Some(false));
    assert_eq!(region(&s, "Selection details").bounds.y, collapsed_y);

    // the platform's grammar: the first tab is the name alone
    let input = click(&s, "Account", false);
    assert_eq!(send(&mut engine, &mut s, input), [HostEvent::Fragment("#login".into())]);
    assert!(find(&s, "Identity", "").is_none());
    assert_eq!(
        send(&mut engine, &mut s, Input::Key(Key::Right)),
        [HostEvent::Fragment("#login/api".into())]
    );
    assert_eq!(find(&s, "API", "tab").unwrap().selected, Some(true));
    assert!(find(&s, "API", "tab").unwrap().focused);
    compare_full(&mut engine, &mut s);
}

#[test]
fn typed_data_and_theme_change_paint_and_only_controls_are_focus_stops() {
    let (mut engine, mut s) = page();
    let theme = named(&s, "lm-theme");
    let mut properties = BTreeMap::new();
    properties.insert("--lm-surface".into(), ThemeValue::Color([11, 22, 33, 255]));
    // balanced: written unescaped, its quotes close and reopen a string, and `color: red`
    // between them is a declaration of its own (T32 verification V3)
    properties.insert("--zcaption".into(), ThemeValue::Text("a\"; color: red; --y: \"".into()));
    properties.insert("--note".into(), ThemeValue::Text("b; color: red".into()));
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
    for name in ["--lm-theme", "--lm-base", "--zcaption", "--note"] {
        assert!(custom.contains_key(name), "{name}");
    }
    // the hostile text stays one string: no `color: red` got out onto the root
    let root = s.document().document_element().unwrap();
    let color = s.styles().get(root).unwrap().color;
    assert_eq!((color.r, color.g, color.b), (0, 0, 0));
    assert_eq!(s.document().attr(body, "data-theme"), Some("paper"));
    assert!(s.document().element(body).unwrap().classes().any(|c| c == "light"));

    let icon = named(&s, "lm-icon");
    let side = named(&s, "lm-side");
    let cards = named(&s, "lm-api-cards");
    engine.set_element_data(
        &mut s,
        icon,
        ElementData::Icon(Icon {
            letters: "AB".into(),
            state: Some("held".into()),
            ..Default::default()
        }),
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
    assert_eq!(s.document().text_content(icon), "AB ‖");
    assert_eq!(region(&s, "Login: Held: updates paused").role, "img");
    assert_eq!(s.document().text_content(side), "Tool APick B");
    engine.set_element_data(
        &mut s,
        cards,
        ElementData::ApiCards(ApiCards {
            cards: vec![
                ApiCard {
                    title: "<data>".into(),
                    parts: vec!["Quotes".into()],
                    used_calls: vec!["read".into()],
                    unused_calls: vec!["write".into()],
                    open: Some(false),
                    ..Default::default()
                },
                ApiCard {
                    title: "Second".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }),
    );
    assert!(
        s.document()
            .descendants(cards)
            .all(|n| !s.document().is_html_element(n, "data"))
    );
    let mut reached = std::collections::HashSet::new();
    for _ in 0..16 {
        engine.input(&mut s, Input::Key(Key::Tab), |_| {});
        reached.insert(focused(&s).unwrap());
    }
    // M4: buttons, links, menu items and each tablist's selected tab only
    assert_eq!(
        reached,
        ["Actions", "API", "<data>", "Second"]
            .into_iter()
            .map(String::from)
            .collect()
    );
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
    // a hold of 300 ms is not one
    engine.input(&mut s, Input::TouchStart { x, y, ms: 1000 }, |_| {});
    engine.input(&mut s, Input::Hold { ms: 1300 }, |_| {});
    assert!(s.elements.open.is_none());
    engine.input(&mut s, Input::TouchCancel, |_| {});
    engine.input(&mut s, Input::Pointer { x, y, secondary: true }, |_| {});
    engine.input(&mut s, Input::Key(Key::Down), |_| {});
    assert_eq!(
        send(&mut engine, &mut s, Input::Key(Key::Enter)),
        [HostEvent::MenuAction("copy-name".into())]
    );
    let target = s.document().node_id(region(&s, "Identity").node as usize);
    assert_eq!(
        send(&mut engine, &mut s, Input::Wheel { x, y, dx: 0., dy: 24. }),
        [HostEvent::Scroll {
            target,
            dx: 0.,
            dy: 24.
        }]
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
            .any(|r| r.name == "two" && r.role == "tab" && r.selected == Some(true))
    );
    assert_eq!(load.requests().len(), 1);
}

const TALL: &str = "<body style='margin:0'><div id=page style='height:3000px'>x</div>\
    <lm-menu title=Actions for=page><lm-item value=a>Alpha</lm-item><lm-item value=b>Beta</lm-item></lm-menu>";

/// M1: a context menu on a scrolled page opens where it was asked, kept inside the part of
/// the document on screen, not the first screen.
#[test]
fn a_menu_on_a_scrolled_page_opens_where_it_was_asked() {
    let (mut engine, mut s) = load(TALL, 300., 300.);
    engine.set_scroll(&mut s, 0., 2300.);
    send(
        &mut engine,
        &mut s,
        Input::Pointer {
            x: 10.,
            y: 2500.,
            secondary: true,
        },
    );
    assert_eq!(s.open_menu(), Some(named(&s, "lm-menu")));
    assert_eq!(region(&s, "Alpha").bounds.y, 2500.);
    engine.close_menus(&mut s);
    // near the bottom of the screen it moves up to stay on it
    send(
        &mut engine,
        &mut s,
        Input::Pointer {
            x: 10.,
            y: 2590.,
            secondary: true,
        },
    );
    let popup = find(&s, "Actions", "menu").unwrap().bounds;
    assert!(popup.y >= 2300. && popup.y + popup.height <= 2600., "{popup:?}");
}

/// M2: an open menu closes on a scroll (unless the finger that opened it is still down), a
/// new width, a blur, and when the host asks; a long-press menu keeps through a height change.
#[test]
fn open_menus_close_on_scroll_resize_blur_and_request() {
    let (mut engine, mut s) = load(TALL, 300., 300.);
    let menu = named(&s, "lm-menu");
    let open = |engine: &mut Engine<FixedTextSystem>, s: &mut DocumentSession| {
        send(
            engine,
            s,
            Input::Pointer {
                x: 10.,
                y: 10.,
                secondary: true,
            },
        );
        assert_eq!(s.open_menu(), Some(menu));
    };
    open(&mut engine, &mut s);
    send(
        &mut engine,
        &mut s,
        Input::Wheel {
            x: 10.,
            y: 10.,
            dx: 0.,
            dy: 30.,
        },
    );
    assert_eq!(s.open_menu(), None);
    assert!(find(&s, "Alpha", "menuitem").is_none());

    open(&mut engine, &mut s);
    send(&mut engine, &mut s, Input::Blur);
    assert_eq!(s.open_menu(), None);

    // a scroll the host made (keyboard, scroll bar, a link) closes it too (V5); the same
    // offset again is no scroll
    open(&mut engine, &mut s);
    assert!(!engine.set_scroll(&mut s, 0., 0.));
    assert_eq!(s.open_menu(), Some(menu));
    assert!(engine.set_scroll(&mut s, 0., 40.));
    assert_eq!(s.open_menu(), None);
    assert!(find(&s, "Alpha", "menuitem").is_none());
    engine.set_scroll(&mut s, 0., 0.);

    open(&mut engine, &mut s);
    engine.set_viewport(&mut s, Viewport::new(280., 300.));
    assert_eq!(s.open_menu(), None);
    assert!(find(&s, "Alpha", "menuitem").is_none());

    open(&mut engine, &mut s);
    assert!(engine.close_menus(&mut s));
    assert!(!engine.close_menus(&mut s));
    assert!(find(&s, "Alpha", "menuitem").is_none());

    // by a long press: the finger is still down, so a wheel keeps the menu, and so does a
    // height change (the on-screen keyboard)
    send(&mut engine, &mut s, Input::TouchStart { x: 10., y: 10., ms: 0 });
    send(&mut engine, &mut s, Input::Hold { ms: 600 });
    assert_eq!(s.open_menu(), Some(menu));
    send(
        &mut engine,
        &mut s,
        Input::Wheel {
            x: 10.,
            y: 10.,
            dx: 0.,
            dy: 5.,
        },
    );
    assert_eq!(s.open_menu(), Some(menu));
    engine.set_viewport(&mut s, Viewport::new(280., 200.));
    assert_eq!(s.open_menu(), Some(menu));
    // the finger lifts: no click follows the hold
    send(
        &mut engine,
        &mut s,
        Input::TouchEnd {
            x: 10.,
            y: 10.,
            ms: 700,
        },
    );
    assert_eq!(s.open_menu(), Some(menu));
    send(
        &mut engine,
        &mut s,
        Input::Wheel {
            x: 10.,
            y: 10.,
            dx: 0.,
            dy: 5.,
        },
    );
    assert_eq!(s.open_menu(), None);
}

/// N5: a new scroll offset cancels a touch press. The menu a finger already opened stays
/// for that change; a later hold does not open one at the old point, and the same offset
/// again leaves the press alone.
#[test]
fn a_new_scroll_offset_cancels_a_touch_press() {
    let (mut engine, mut s) = load(TALL, 300., 300.);
    send(&mut engine, &mut s, Input::TouchStart { x: 10., y: 10., ms: 0 });
    assert!(s.elements.finger_down());
    assert!(!engine.set_scroll(&mut s, 0., 40.));
    assert!(!s.elements.finger_down());
    assert_eq!(s.elements.scroll, (0., 40.));
    send(&mut engine, &mut s, Input::Hold { ms: 600 });
    assert_eq!(s.open_menu(), None);

    // the same offset again is no scroll, so a press started after it still holds
    send(
        &mut engine,
        &mut s,
        Input::TouchStart {
            x: 10.,
            y: 10.,
            ms: 1000,
        },
    );
    assert!(!engine.set_scroll(&mut s, 0., 40.));
    assert!(s.elements.finger_down());
    send(&mut engine, &mut s, Input::Hold { ms: 1600 });
    let menu = named(&s, "lm-menu");
    assert_eq!(s.open_menu(), Some(menu));
    // the finger was down, so this change keeps the menu and cancels the press
    assert!(!engine.set_scroll(&mut s, 0., 80.));
    assert_eq!(s.open_menu(), Some(menu));
    assert!(!s.elements.finger_down());
    // the press is gone, so the next change closes the menu
    assert!(engine.set_scroll(&mut s, 0., 0.));
    assert_eq!(s.open_menu(), None);
}

/// N5: a non-finite scroll offset is ignored. It is not stored, it does not count as a new
/// offset, and it does not cancel a press or close a menu.
#[test]
fn a_non_finite_scroll_offset_is_ignored() {
    let (mut engine, mut s) = load(TALL, 300., 300.);
    assert!(!engine.set_scroll(&mut s, 12., 34.));
    assert_eq!(s.elements.scroll, (12., 34.));
    send(&mut engine, &mut s, Input::TouchStart { x: 10., y: 10., ms: 0 });
    send(
        &mut engine,
        &mut s,
        Input::Pointer {
            x: 10.,
            y: 10.,
            secondary: true,
        },
    );
    let menu = named(&s, "lm-menu");
    assert_eq!(s.open_menu(), Some(menu));
    for (x, y) in [
        (f32::NAN, 0.),
        (0., f32::NAN),
        (f32::INFINITY, 1.),
        (1., f32::NEG_INFINITY),
        (f32::NAN, f32::NAN),
    ] {
        assert!(!engine.set_scroll(&mut s, x, y));
        assert_eq!(s.elements.scroll, (12., 34.));
        assert!(s.elements.finger_down());
        assert_eq!(s.open_menu(), Some(menu));
    }
    send(&mut engine, &mut s, Input::Hold { ms: 600 });
    assert_eq!(s.open_menu(), Some(menu));
    assert!(s.elements.finger_down());
}

/// M3: with no `--lm-*`, the controls take the apps' own theme variables: a dark page keeps
/// its contrast.
#[test]
fn controls_follow_the_apps_dark_theme_variables() {
    let (_, s) = load(
        "<style>:root{--panel:#1e222d;--text:#d1d4dc;--accent:#2962ff}\
         body{margin:0;color:#d1d4dc;background-color:#131722}</style>\
         <lm-api-cards><lm-card title=Alpha>a</lm-card><lm-card title=Beta>b</lm-card></lm-api-cards>",
        300.,
        200.,
    );
    let items = &s.rendered().display_list.items;
    assert!(
        items
            .iter()
            .any(|i| matches!(i, DisplayItem::Rect { color, .. } if (color.r, color.g, color.b) == (0x1e, 0x22, 0x2d)))
    );
    assert!(
        !items
            .iter()
            .any(|i| matches!(i, DisplayItem::Rect { color, .. } if (color.r, color.g, color.b) == (0xe4, 0xe9, 0xef)))
    );
    let label = items
        .iter()
        .find_map(|i| match i {
            DisplayItem::Text(t) if t.text.contains("Alpha") => Some(t.color),
            _ => None,
        })
        .unwrap();
    assert_eq!((label.r, label.g, label.b), (0xd1, 0xd4, 0xdc));
}

/// M7: title, empty line, the only card open, fold memory through the host, https links only.
#[test]
fn api_cards_keep_folds_through_the_host_and_link_https_only() {
    let (mut engine, mut s) = load(
        "<lm-api-cards heading='External APIs' empty='No APIs yet'></lm-api-cards>",
        400.,
        300.,
    );
    let cards = named(&s, "lm-api-cards");
    assert!(painted(&s).contains("External APIs"));
    assert!(painted(&s).contains("No APIs yet"));
    let card = |title: &str, docs: &str, open: Option<bool>| ApiCard {
        title: title.into(),
        key: format!("plugin:{title}"),
        documentation: Some(docs.into()),
        parts: vec![format!("{title} parts")],
        open,
        ..Default::default()
    };
    // the only card is open at first (apis.js: a plugin's only API)
    engine.set_element_data(
        &mut s,
        cards,
        ElementData::ApiCards(ApiCards {
            title: Some("APIs".into()),
            cards: vec![card("Only", "https://example.com/only", None)],
            ..Default::default()
        }),
    );
    assert!(painted(&s).contains("APIs"));
    assert!(!painted(&s).contains("No APIs yet"));
    assert_eq!(region(&s, "Only").expanded, Some(true));
    let input = click(&s, "Only", false);
    assert_eq!(
        send(&mut engine, &mut s, input),
        [HostEvent::Fold {
            node: cards,
            key: "plugin:Only".into(),
            open: false
        }]
    );
    // two cards: folded at first, unless the host remembers one open
    engine.set_element_data(
        &mut s,
        cards,
        ElementData::ApiCards(ApiCards {
            cards: vec![
                card("Relative", "/docs/x", Some(true)),
                card("Script", "javascript:alert(1)", Some(true)),
                card("Closed", "https://example.com/c", None),
            ],
            ..Default::default()
        }),
    );
    assert_eq!(region(&s, "Relative").expanded, Some(true));
    assert_eq!(region(&s, "Closed").expanded, Some(false));
    assert!(find(&s, "Documentation for Relative", "link").is_none());
    assert!(find(&s, "Documentation for Script", "link").is_none());
    // a non-https link cannot be followed even by keyboard
    let link = s
        .elements
        .parts
        .iter()
        .find(|(_, p)| p.name == "Documentation for Relative")
        .map(|(&n, _)| n)
        .unwrap();
    let mut change = input::Change::default();
    s.elements.activate(&mut s.document, link, &mut change);
    assert_eq!(change.event, None);
}

/// M11: the address in the platform's grammar, read back by navigate.
#[test]
fn tab_addresses_round_trip_with_the_platform() {
    let (mut engine, mut s) = load(
        "<lm-tabs name='my plugin'><lm-tab value=main>M</lm-tab><lm-tab value='a/b c%'>A</lm-tab></lm-tabs>\
         <lm-tabs><lm-tab value=x>X</lm-tab><lm-tab value=y>Y</lm-tab></lm-tabs>",
        400.,
        300.,
    );
    let input = click(&s, "a/b c%", false);
    let events = send(&mut engine, &mut s, input);
    assert_eq!(events, [HostEvent::Fragment("#my%20plugin/a/b%20c%25".into())]);
    let HostEvent::Fragment(address) = &events[0] else {
        unreachable!()
    };
    assert_eq!(parse_address(address), ("my plugin".into(), "a/b c%".into()));
    // the selected tab again: nothing
    let input = click(&s, "a/b c%", false);
    assert_eq!(send(&mut engine, &mut s, input), []);
    // Back: the first tab is the bare name
    assert!(engine.navigate(&mut s, "#my%20plugin"));
    assert_eq!(find(&s, "main", "tab").unwrap().selected, Some(true));
    assert!(!engine.navigate(&mut s, "#my plugin"));
    // decoded as a whole, then split
    assert!(engine.navigate(&mut s, "#my%20plugin%2Fa%2Fb%20c%25"));
    assert_eq!(find(&s, "a/b c%", "tab").unwrap().selected, Some(true));
    assert!(!engine.navigate(&mut s, "#other/main"));
    // an unknown key: the first tab
    assert!(engine.navigate(&mut s, "#my%20plugin/gone"));
    assert_eq!(find(&s, "main", "tab").unwrap().selected, Some(true));
    // the first tab, clicked: the bare name
    assert!(engine.navigate(&mut s, "#my%20plugin/a%2Fb%20c%25"));
    let input = click(&s, "main", false);
    assert_eq!(
        send(&mut engine, &mut s, input),
        [HostEvent::Fragment("#my%20plugin".into())]
    );
    // an lm-tabs without a name selects without an address
    let input = click(&s, "y", false);
    assert_eq!(send(&mut engine, &mut s, input), []);
    assert_eq!(find(&s, "y", "tab").unwrap().selected, Some(true));
    assert_eq!(tab_address("p", None), "#p");
    assert_eq!(tab_address("p", Some("api")), "#p/api");
}

/// m10: theme names match exactly at load and on update, as theme.js; lm-theme draws nothing.
#[test]
fn theme_names_match_exactly_and_draw_nothing() {
    let (mut engine, mut s) = load("<body><lm-theme name=Paper></lm-theme><p>text", 200., 100.);
    let body = s.document().body().unwrap();
    assert_eq!(s.document().attr(body, "data-theme"), Some("dark"));
    assert!(!painted(&s).contains("dark"));
    let theme = named(&s, "lm-theme");
    for (name, applied) in [("paper", "paper"), ("Paper", "dark"), ("light", "light")] {
        engine.set_element_data(
            &mut s,
            theme,
            ElementData::Theme(Theme {
                name: name.into(),
                ..Default::default()
            }),
        );
        assert_eq!(s.document().attr(body, "data-theme"), Some(applied), "{name}");
        assert_eq!(s.document().text_content(theme), applied);
    }
}

/// m11, m12: non-finite input is dropped; Up and Down do not move along tabs; Space does
/// not follow a link.
#[test]
fn bad_input_and_keys_that_do_not_belong_are_ignored() {
    let (mut engine, mut s) = page();
    send(
        &mut engine,
        &mut s,
        Input::Pointer {
            x: f32::NAN,
            y: 5.,
            secondary: true,
        },
    );
    assert_eq!(s.open_menu(), None);
    assert_eq!(
        send(
            &mut engine,
            &mut s,
            Input::Wheel {
                x: 1.,
                y: 1.,
                dx: f32::INFINITY,
                dy: 0.
            }
        ),
        []
    );
    let input = click(&s, "API", false);
    send(&mut engine, &mut s, input);
    for key in [Key::Up, Key::Down] {
        assert_eq!(send(&mut engine, &mut s, Input::Key(key)), []);
        assert_eq!(find(&s, "API", "tab").unwrap().selected, Some(true));
    }
    let input = click(&s, "Identity", false);
    send(&mut engine, &mut s, input);
    let link = s
        .document()
        .node_id(region(&s, "Documentation for Identity").node as usize);
    s.elements.focus = link;
    assert_eq!(send(&mut engine, &mut s, Input::Key(Key::Space)), []);
    assert_eq!(
        send(&mut engine, &mut s, Input::Key(Key::Enter)),
        [HostEvent::OpenDocumentation("https://example.com/docs/identity".into())]
    );
}

/// m13, Q4: the menu button toggles its menu and opens it under itself; a menu with neither
/// `for` nor `global` is not the page's context menu.
#[test]
fn the_menu_button_toggles_and_menus_need_a_target() {
    let (mut engine, mut s) = load(
        "<body style='margin:0'><p id=here>here</p><lm-menu title=Tools><lm-item value=a>Alpha</lm-item></lm-menu>",
        300.,
        200.,
    );
    send(
        &mut engine,
        &mut s,
        Input::Pointer {
            x: 2.,
            y: 2.,
            secondary: true,
        },
    );
    assert_eq!(s.open_menu(), None);
    let button = region(&s, "Tools").bounds;
    let input = click(&s, "Tools", false);
    send(&mut engine, &mut s, input);
    assert_eq!(s.open_menu(), Some(named(&s, "lm-menu")));
    let popup = find(&s, "Tools", "menu").unwrap().bounds;
    assert_eq!((popup.x, popup.y), (button.x, button.y + button.height));
    let input = click(&s, "Tools", false);
    send(&mut engine, &mut s, input);
    assert_eq!(s.open_menu(), None);
    // `global` makes it the page's
    let (mut engine, mut s) = load(
        "<p>here</p><lm-menu title=Tools global><lm-item value=a>Alpha</lm-item></lm-menu>",
        300.,
        200.,
    );
    let here = region(&s, "Tools").bounds;
    send(
        &mut engine,
        &mut s,
        Input::Pointer {
            x: here.x + 1.,
            y: 12.,
            secondary: true,
        },
    );
    assert!(s.open_menu().is_some());
}

/// m14: tab panels are labelled tabpanels; each docs link names its API.
#[test]
fn panels_and_links_have_their_own_names() {
    let (_, s) = page();
    assert_eq!(find(&s, "API", "tabpanel").unwrap().role, "tabpanel");
    let (mut engine, mut s) = page();
    let input = click(&s, "Identity", false);
    send(&mut engine, &mut s, input);
    assert!(find(&s, "Documentation for Identity", "link").is_some());
    assert!(find(&s, "Documentation", "link").is_none());
}

/// M5: named icons and icons.js's data states with their words (the marks are stand-ins).
#[test]
fn icons_draw_named_icons_and_data_states() {
    let (mut engine, mut s) = load(
        "<lm-icon name=lambda aria-label=Liminal></lm-icon><lm-icon name=nothing></lm-icon>\
         <lm-icon letters=AAPL state=backfilling progress=0.4></lm-icon>",
        300.,
        100.,
    );
    let icons: Vec<_> = s
        .document()
        .descendants(NodeId::DOCUMENT)
        .filter(|&n| s.document().is_html_element(n, "lm-icon"))
        .collect();
    assert_eq!(s.document().text_content(icons[0]), "λ");
    assert_eq!(region(&s, "Liminal").role, "img");
    assert_eq!(s.document().text_content(icons[1]), "⏚");
    assert_eq!(s.document().text_content(icons[2]), "AAPL ⇤");
    assert!(find(&s, "AAPL: Backfilling history (40%)", "img").is_some());
    engine.set_element_data(
        &mut s,
        icons[2],
        ElementData::Icon(Icon {
            letters: "AAPL".into(),
            state: Some("current".into()),
            ..Default::default()
        }),
    );
    assert!(find(&s, "AAPL: Up to date", "img").is_some());
    assert_eq!(data_label("fetching", None), "Fetching now");
    assert_eq!(data_label("odd", None), "odd");
    assert_eq!(data_label("backfilling", Some(0.123)), "Backfilling history (12%)");
}

/// M9: names an author makes too long are cut to the display list's limit, so the list
/// still validates; every role the engine gives is one the format knows.
#[test]
fn region_names_and_roles_stay_within_the_format() {
    let long = "é".repeat(3000);
    let (_, s) = load(
        &format!(
            "<lm-menu title='{long}' global><lm-item value=a>{long}</lm-item></lm-menu>             <lm-tabs name=t><lm-tab value=a label='{long}'>x</lm-tab></lm-tabs>             <lm-api-cards><lm-card title=A>a</lm-card></lm-api-cards><lm-icon letters=L state=current></lm-icon>             <lm-side></lm-side><lm-theme></lm-theme>"
        ),
        400.,
        300.,
    );
    let list = &s.rendered().display_list;
    assert_eq!(list.validate(), Ok(()));
    let longest = list.accessibility.iter().map(|r| r.name.len()).max().unwrap();
    assert!((lhtml_display_list::MAX_NAME_BYTES - 1..=lhtml_display_list::MAX_NAME_BYTES).contains(&longest));
    for r in &list.accessibility {
        assert!(lhtml_display_list::ROLES.contains(&r.role.as_str()), "{}", r.role);
    }
}
