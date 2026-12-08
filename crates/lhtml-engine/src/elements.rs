//! Declarative controls for page L. The host parses data, performs I/O and owns the
//! address bar. Display strings always become text nodes.
mod input;
#[cfg(test)]
mod tests;
use lhtml_display_list::{AccessibleRegion, Rect};
use lhtml_dom::{Document, NodeId, QualName};
use lhtml_layout::{BoxFragment, Fragment};
use std::collections::{BTreeMap, HashMap};

/// The host maps its ui.json values to CSS variables. All values have a CSS type.
#[derive(Clone, Debug, PartialEq)]
pub enum ThemeValue {
    Color([u8; 4]),
    Pixels(f32),
    Number(f32),
    Text(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Theme {
    pub name: String,
    pub properties: BTreeMap<String, ThemeValue>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApiCard {
    pub title: String,
    pub documentation: Option<String>,
    pub parts: Vec<String>,
    pub used_calls: Vec<String>,
    pub unused_calls: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ElementData {
    Theme(Theme),
    SelectTab(String),
    ApiCards(Vec<ApiCard>),
    Side { tool: String, pick: String },
    Icon { letters: String, state: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    Fragment(String),
    MenuAction(String),
    OpenDocumentation(String),
    Scroll { target: Option<NodeId>, dx: f32, dy: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Tab,
    BackTab,
    Enter,
    Space,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Escape,
    ContextMenu,
}
/// Coordinates are document CSS pixels. A host sends Hold when the touch timer fires.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Pointer { x: f32, y: f32, secondary: bool },
    Key(Key),
    Wheel { x: f32, y: f32, dx: f32, dy: f32 },
    TouchStart { x: f32, y: f32, ms: u64 },
    TouchMove { x: f32, y: f32 },
    TouchEnd { x: f32, y: f32, ms: u64 },
    Hold { ms: u64 },
    TouchCancel,
}

#[derive(Clone, Debug)]
struct Part {
    owner: NodeId,
    role: &'static str,
    name: String,
    action: Action,
    selected: Option<bool>,
    expanded: Option<bool>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Read,
    Group,
    Tab(usize),
    Card(usize),
    Link(usize),
    Menu,
    Item(usize),
}

#[derive(Clone, Debug)]
struct Tab {
    key: String,
    button: NodeId,
    panel: NodeId,
}
#[derive(Clone, Debug)]
struct Card {
    button: NodeId,
    label: NodeId,
    detail: NodeId,
    description: NodeId,
    link: NodeId,
    open: bool,
    data: ApiCard,
}

#[derive(Clone, Debug)]
enum Control {
    Theme {
        label: NodeId,
    },
    Tabs {
        name: String,
        tabs: Vec<Tab>,
        selected: usize,
    },
    Cards(Vec<Card>),
    Icon {
        label: NodeId,
    },
    Side {
        tool: NodeId,
        pick: NodeId,
    },
    Menu {
        popup: NodeId,
        items: Vec<(NodeId, String)>,
        target: Option<String>,
    },
}
#[derive(Clone, Debug)]
struct OpenMenu {
    owner: NodeId,
    popup: NodeId,
    return_to: Option<NodeId>,
    x: f32,
    y: f32,
}
#[derive(Clone, Debug)]
struct Touch {
    x: f32,
    y: f32,
    ms: u64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Elements {
    controls: BTreeMap<NodeId, Control>,
    parts: HashMap<NodeId, Part>,
    hits: Vec<(NodeId, lhtml_layout::Rect)>,
    pub(super) focus: Option<NodeId>,
    open: Option<OpenMenu>,
    touch: Option<Touch>,
    pub(super) theme_css: String,
}

fn attr(doc: &Document, n: NodeId, key: &str) -> String {
    doc.attr(n, key).unwrap_or("").to_owned()
}
fn child(doc: &mut Document, parent: NodeId, tag: &str) -> NodeId {
    let node = doc.create_element(QualName::html(tag), vec![]);
    doc.append_child(parent, node);
    node
}
fn text(doc: &mut Document, parent: NodeId, value: &str) -> NodeId {
    let n = doc.create_text(value);
    doc.append_child(parent, n);
    n
}
fn visible(doc: &mut Document, n: NodeId, show: bool) {
    doc.set_attribute(n, "data-lm-hidden", if show { "no" } else { "yes" });
}
fn mark_selected(doc: &mut Document, n: NodeId, selected: bool) {
    doc.set_attribute(n, "data-lm-selected", if selected { "yes" } else { "no" });
}
fn badge(letters: &str, state: &str) -> String {
    let symbol = match state {
        "ready" => "●",
        "busy" => "◐",
        "error" => "!",
        "offline" => "○",
        other => other,
    };
    format!("{letters} {symbol}").trim().to_owned()
}

pub(super) const UA: &str = r#"
lm-theme,lm-tabs,lm-api-cards,lm-side,lm-menu,lm-tab,lm-popup,lm-card-details,lm-card-button,lm-item,lm-doc-link {display:block}
lm-icon,lm-tab-button,lm-menu-button {display:inline-block}
lm-tab-button,lm-card-button,lm-menu-button,lm-item {padding:3px 6px}
lm-tab-button[data-lm-selected=yes] {background-color:var(--lm-accent,#375a88);color:white}
lm-card-button,lm-menu-button {background-color:var(--lm-surface,#e4e9ef)}
lm-card-button {white-space:nowrap}
lm-card-details {padding:4px 8px}
lm-doc-link {color:var(--lm-accent,#375a88)}
lm-popup {width:160px;background-color:var(--lm-surface,#e4e9ef)}
lm-menu-slot {display:block;height:0}
[data-lm-hidden=yes] {display:none !important}
"#;

impl Elements {
    pub(super) fn is_empty(&self) -> bool {
        self.controls.is_empty()
    }
    fn part(&mut self, node: NodeId, owner: NodeId, role: &'static str, name: String, action: Action) {
        self.parts.insert(
            node,
            Part {
                owner,
                role,
                name,
                action,
                selected: None,
                expanded: None,
            },
        );
    }

    pub(super) fn discover(doc: &mut Document) -> Self {
        let mut ui = Self::default();
        let nodes: Vec<_> = doc.descendants(NodeId::DOCUMENT).collect();
        for n in nodes {
            let Some(element) = doc.element(n) else { continue };
            if element.name.ns != lhtml_dom::Namespace::Html || !element.name.local.starts_with("lm-") {
                continue;
            }
            let tag = element.name.local.clone();
            let title = doc
                .attr(n, "aria-label")
                .or(doc.attr(n, "title"))
                .unwrap_or(tag.trim_start_matches("lm-"))
                .to_owned();
            let children: Vec<_> = doc.children(n).collect();
            let (control, role, action) = match tag.as_str() {
                "lm-theme" => {
                    let name = doc.attr(n, "name").unwrap_or("dark").to_owned();
                    let label = text(doc, n, &name);
                    (Control::Theme { label }, "status", Action::Read)
                }
                "lm-icon" => {
                    let value = badge(&attr(doc, n, "letters"), &attr(doc, n, "state"));
                    let label = text(doc, n, &value);
                    (Control::Icon { label }, "img", Action::Read)
                }
                "lm-side" => {
                    let tool = attr(doc, n, "tool");
                    let pick = attr(doc, n, "pick");
                    let top = child(doc, n, "div");
                    let bottom = child(doc, n, "div");
                    let tool = text(doc, top, &tool);
                    let pick = text(doc, bottom, &pick);
                    (Control::Side { tool, pick }, "complementary", Action::Read)
                }
                "lm-tabs" => {
                    let name = attr(doc, n, "name");
                    let wanted = attr(doc, n, "selected");
                    let bar = doc.create_element(QualName::html("div"), vec![]);
                    doc.insert_before(n, bar, doc.first_child(n));
                    let caption = attr(doc, n, "title");
                    text(doc, bar, &caption);
                    let mut tabs = Vec::new();
                    for panel in children {
                        if !doc.is_html_element(panel, "lm-tab") {
                            continue;
                        }
                        let key = attr(doc, panel, "value");
                        let label = doc.attr(panel, "label").unwrap_or(&key).to_owned();
                        let button = child(doc, bar, "lm-tab-button");
                        text(doc, button, &label);
                        ui.part(button, n, "tab", label, Action::Tab(tabs.len()));
                        tabs.push(Tab { key, panel, button });
                    }
                    let selected = tabs.iter().position(|t| t.key == wanted).unwrap_or(0);
                    for (i, t) in tabs.iter().enumerate() {
                        visible(doc, t.panel, i == selected);
                        mark_selected(doc, t.button, i == selected);
                        ui.parts.get_mut(&t.button).unwrap().selected = Some(i == selected);
                    }
                    (Control::Tabs { name, tabs, selected }, "tablist", Action::Group)
                }
                "lm-api-cards" => {
                    let mut cards = Vec::new();
                    for row in children {
                        if !doc.is_html_element(row, "lm-card") {
                            continue;
                        }
                        let data = ApiCard {
                            title: attr(doc, row, "title"),
                            documentation: doc.attr(row, "docs").map(str::to_owned),
                            parts: vec![doc.text_content(row)],
                            ..Default::default()
                        };
                        doc.detach(row);
                        ui.add_card(doc, n, &mut cards, data);
                    }
                    (Control::Cards(cards), "list", Action::Group)
                }
                "lm-menu" => {
                    let target = doc.attr(n, "for").map(str::to_owned);
                    let button = child(doc, n, "lm-menu-button");
                    text(doc, button, &title);
                    let slot = child(doc, n, "lm-menu-slot");
                    let popup = child(doc, slot, "lm-popup");
                    visible(doc, popup, false);
                    ui.part(popup, n, "menu", title.clone(), Action::Group);
                    let mut items = Vec::new();
                    for item in children {
                        if !doc.is_html_element(item, "lm-item") {
                            continue;
                        }
                        let label = doc.text_content(item);
                        ui.part(item, n, "menuitem", label, Action::Item(items.len()));
                        items.push((item, attr(doc, item, "value")));
                        doc.append_child(popup, item);
                    }
                    (Control::Menu { popup, items, target }, "button", Action::Menu)
                }
                _ => continue,
            };
            ui.part(n, n, role, title, action);
            if action == Action::Menu {
                ui.parts.get_mut(&n).unwrap().expanded = Some(false);
            }
            if tag == "lm-theme" {
                let name = doc.attr(n, "name").unwrap_or("dark").to_ascii_lowercase();
                ui.theme_css = apply_theme_name(doc, &name);
                ui.theme_css.push('}');
            }
            ui.controls.insert(n, control);
        }
        ui
    }

    fn add_card(&mut self, doc: &mut Document, owner: NodeId, cards: &mut Vec<Card>, data: ApiCard) {
        let button = child(doc, owner, "lm-card-button");
        let label = text(doc, button, "");
        let detail = child(doc, owner, "lm-card-details");
        let description = text(doc, detail, "");
        let link = child(doc, detail, "lm-doc-link");
        text(doc, link, "Documentation");
        self.part(button, owner, "button", data.title.clone(), Action::Card(cards.len()));
        self.part(link, owner, "link", "Documentation".into(), Action::Link(cards.len()));
        cards.push(Card {
            button,
            label,
            detail,
            description,
            link,
            data,
            open: false,
        });
        self.show_card(doc, cards.last().unwrap());
    }
    fn show_card(&mut self, doc: &mut Document, c: &Card) {
        let p = self.parts.get_mut(&c.button).unwrap();
        p.name = c.data.title.clone();
        p.expanded = Some(c.open);
        let sign = if c.open { "−" } else { "+" };
        doc.set_text(c.label, format!("({sign}) {}", c.data.title));
        let mut description = c.data.parts.clone();
        for (label, values) in [("Used", &c.data.used_calls), ("Unused", &c.data.unused_calls)] {
            if !values.is_empty() {
                description.push(format!("{label}: {}", values.join(", ")))
            }
        }
        doc.set_text(c.description, description.join(" · "));
        visible(doc, c.detail, c.open);
        visible(doc, c.link, c.data.documentation.is_some());
    }

    fn select(&mut self, doc: &mut Document, n: NodeId, index: usize) -> Option<String> {
        let Control::Tabs { name, tabs, selected } = self.controls.get_mut(&n)? else {
            return None;
        };
        let chosen = tabs.get(index)?;
        let fragment = format!("#{}/{}", fragment_segment(name), fragment_segment(&chosen.key));
        *selected = index;
        for (i, t) in tabs.iter().enumerate() {
            self.parts.get_mut(&t.button).unwrap().selected = Some(i == index);
            mark_selected(doc, t.button, i == index);
            visible(doc, t.panel, i == index);
        }
        Some(fragment)
    }

    pub(super) fn set(&mut self, doc: &mut Document, n: NodeId, value: ElementData) -> bool {
        let Some(control) = self.controls.get_mut(&n) else {
            return false;
        };
        match (control, value) {
            (Control::Theme { label }, ElementData::Theme(theme)) => {
                doc.set_text(*label, theme.name.clone());
                self.theme_css = apply_theme_name(doc, &theme.name);
                for (key, value) in theme.properties {
                    if !key.starts_with("--")
                        || key.len() < 3
                        || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                    {
                        continue;
                    }
                    let css = match value {
                        ThemeValue::Color([r, g, b, a]) => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
                        ThemeValue::Pixels(v) if v.is_finite() => format!("{v}px"),
                        ThemeValue::Number(v) if v.is_finite() => v.to_string(),
                        ThemeValue::Text(s) => css_string(&s),
                        _ => continue,
                    };
                    self.theme_css.push_str(&format!("{key}:{css};"));
                }
                self.theme_css.push('}');
            }
            (Control::Tabs { tabs, .. }, ElementData::SelectTab(key)) => {
                let Some(index) = tabs.iter().position(|t| t.key == key) else {
                    return false;
                };
                self.select(doc, n, index);
            }
            (Control::Cards(cards), ElementData::ApiCards(data)) => {
                let mut rows = std::mem::take(cards);
                let count = data.len();
                for (i, data) in data.into_iter().enumerate() {
                    if let Some(c) = rows.get_mut(i) {
                        if c.data.title != data.title {
                            c.open = false
                        }
                        c.data = data;
                        visible(doc, c.button, true);
                        self.show_card(doc, c);
                    } else {
                        self.add_card(doc, n, &mut rows, data)
                    }
                }
                for c in &rows[count..] {
                    visible(doc, c.button, false);
                    visible(doc, c.detail, false)
                }
                self.controls.insert(n, Control::Cards(rows));
            }
            (Control::Side { tool, pick }, ElementData::Side { tool: a, pick: b }) => {
                doc.set_text(*tool, a);
                doc.set_text(*pick, b);
            }
            (Control::Icon { label }, ElementData::Icon { letters, state }) => {
                doc.set_text(*label, badge(&letters, &state))
            }
            _ => return false,
        }
        true
    }

    pub(super) fn overlay(&self) -> Option<(NodeId, f32, f32)> {
        self.open.as_ref().map(|m| (m.popup, m.x, m.y))
    }
    fn regions(&mut self, b: &BoxFragment, x: f32, y: f32, out: &mut Vec<AccessibleRegion>) {
        if self.hits.len() >= lhtml_display_list::MAX_ITEMS {
            return;
        }
        if let Some(n) = b.node
            && b.style.visibility == lhtml_css::properties::Visibility::Visible
        {
            let r = b.border_box().translate(x, y);
            self.hits.push((n, r));
            if let Some(p) = self.parts.get(&n) {
                out.push(AccessibleRegion {
                    node: n.index() as u32,
                    role: p.role.into(),
                    name: p.name.clone(),
                    bounds: Rect::new(
                        lhtml_css::clamp_length(r.x),
                        lhtml_css::clamp_length(r.y),
                        r.width,
                        r.height,
                    ),
                    focused: self.focus == Some(n),
                    selected: p.selected,
                    expanded: p.expanded,
                });
            }
        }
        self.children_regions(&b.children, x + b.content.x, y + b.content.y, out);
    }
    fn children_regions(&mut self, children: &[Fragment], x: f32, y: f32, out: &mut Vec<AccessibleRegion>) {
        for f in children {
            match f {
                Fragment::Box(b) => self.regions(b, x, y, out),
                Fragment::Line(l) => self.children_regions(&l.children, x + l.rect.x, y + l.rect.y, out),
                Fragment::Text(t) => {
                    if let Some(n) = t.node
                        && t.style.visibility == lhtml_css::properties::Visibility::Visible
                        && self.hits.len() < lhtml_display_list::MAX_ITEMS
                    {
                        self.hits.push((n, t.rect.translate(x, y)));
                    }
                }
            }
        }
    }
}
fn fragment_segment(s: &str) -> String {
    let mut result = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            result.push(b as char)
        } else {
            use std::fmt::Write;
            let _ = write!(result, "%{b:02X}");
        }
    }
    result
}

fn css_string(value: &str) -> String {
    use std::fmt::Write;
    let mut css = String::from("\"");
    for c in value.chars() {
        if c.is_control() || matches!(c, '"' | '\\') {
            let _ = write!(css, "\\{:x} ", c as u32);
        } else {
            css.push(c)
        }
    }
    css.push('"');
    css
}

fn apply_theme_name(doc: &mut Document, name: &str) -> String {
    let theme = match name {
        "paper" | "light" | "graphite" | "midnight" => name,
        _ => "dark",
    };
    let light = matches!(theme, "paper" | "light");
    let base = if light { "light" } else { "dark" };
    let variables = format!(":root {{--lm-theme:{theme};--lm-base:{base};");
    let Some(body) = doc.body() else { return variables };
    doc.set_attribute(body, "data-theme", theme);
    let mut classes: Vec<_> = attr(doc, body, "class")
        .split_ascii_whitespace()
        .filter(|s| *s != "light")
        .map(str::to_owned)
        .collect();
    if light {
        classes.push("light".into())
    }
    doc.set_attribute(body, "class", classes.join(" "));
    variables
}

/// A menu's slot has zero flow height. Lift its popup for both painting and hit testing,
/// leaving the retained layout in its original coordinate system for the next update.
pub(super) fn paint(
    ui: &mut Elements,
    tree: &mut lhtml_layout::FragmentTree,
    text: &dyn lhtml_text::TextSystem,
) -> (lhtml_display_list::DisplayList, Vec<lhtml_paint::LimitReached>) {
    use lhtml_display_list::{BorderStyle, Color, DisplayItem, MAX_ITEMS, Sides};
    let mut path = Vec::new();
    let mut original = None;
    let mut popup = None;
    if let Some((n, x, y)) = ui.overlay()
        && let Some(root) = tree.root.as_mut()
        && let Some(mut b) = detach(&mut root.children, n, &mut path)
    {
        let bounds = b.border_box();
        original = Some(b.content);
        b.content.x += x.clamp(0., (tree.viewport.width - bounds.width).max(0.)) - bounds.x;
        b.content.y += y.clamp(0., (tree.viewport.height - bounds.height).max(0.)) - bounds.y;
        popup = Some(b);
    }
    let (mut list, limits) = lhtml_paint::paint_with_overlay(tree, text, popup.as_ref());
    if !ui.is_empty() {
        ui.hits.clear();
        for b in tree.root.iter().chain(popup.iter()) {
            ui.regions(b, 0., 0., &mut list.accessibility);
        }
        if let Some(region) = list.accessibility.iter().find(|r| r.focused) {
            if list.items.len() < MAX_ITEMS {
                list.items.push(DisplayItem::Border {
                    rect: region.bounds,
                    widths: Sides::all(1.0),
                    styles: Sides::all(BorderStyle::Solid),
                    colors: Sides::all(Color::rgba(55, 120, 210, 255)),
                    radii: None,
                });
            }
        } else {
            ui.focus = None;
        }
    }
    if let (Some(mut popup), Some(original), Some(root)) = (popup, original, tree.root.as_mut()) {
        popup.content = original;
        let (slot, parents) = path.split_last().unwrap();
        let mut children = &mut root.children;
        for &index in parents {
            children = match &mut children[index] {
                Fragment::Box(b) => &mut b.children,
                Fragment::Line(l) => &mut l.children,
                Fragment::Text(_) => unreachable!("a popup ancestor holds children"),
            };
        }
        children.insert(*slot, Fragment::Box(popup));
    }
    (list, limits)
}

fn detach(children: &mut Vec<Fragment>, node: NodeId, path: &mut Vec<usize>) -> Option<BoxFragment> {
    for i in 0..children.len() {
        path.push(i);
        if matches!(&children[i], Fragment::Box(b) if b.node==Some(node))
            && let Fragment::Box(b) = children.remove(i)
        {
            return Some(b);
        }
        let popup = match &mut children[i] {
            Fragment::Box(b) => detach(&mut b.children, node, path),
            Fragment::Line(l) => detach(&mut l.children, node, path),
            _ => None,
        };
        if popup.is_some() {
            return popup;
        }
        path.pop();
    }
    None
}
