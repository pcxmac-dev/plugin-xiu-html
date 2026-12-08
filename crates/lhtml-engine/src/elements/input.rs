use super::*;

#[derive(Default)]
pub(crate) struct Change {
    pub dirty: Vec<NodeId>,
    pub event: Option<HostEvent>,
}

/// How long a touch must be held to open a context menu, and how far it may move (touch.js:35-36).
pub(crate) const HOLD_MS: u64 = 500;
pub(crate) const SLOP: f32 = 8.;

impl Input {
    /// Whether every coordinate and delta is finite (others are dropped).
    fn finite(&self) -> bool {
        match *self {
            Input::Pointer { x, y, .. }
            | Input::TouchStart { x, y, .. }
            | Input::TouchMove { x, y }
            | Input::TouchEnd { x, y, .. } => x.is_finite() && y.is_finite(),
            Input::Wheel { x, y, dx, dy } => [x, y, dx, dy].iter().all(|v| v.is_finite()),
            Input::Key(_) | Input::Hold { .. } | Input::TouchCancel | Input::Blur => true,
        }
    }
}

impl Elements {
    fn hit(&self, x: f32, y: f32) -> Option<NodeId> {
        self.hits
            .iter()
            .rev()
            .find_map(|(n, b)| (x >= b.x && x < b.right() && y >= b.y && y < b.bottom()).then_some(*n))
    }

    /// Whether a part takes focus: buttons, links, menu items and tabs.
    fn actionable(&self, n: NodeId) -> bool {
        self.parts
            .get(&n)
            .is_some_and(|p| matches!(p.role, "button" | "link" | "menuitem" | "tab"))
    }

    fn containing_part(&self, doc: &Document, hit: Option<NodeId>) -> Option<NodeId> {
        hit.and_then(|n| {
            std::iter::once(n)
                .chain(doc.ancestors(n))
                .find(|a| self.parts.contains_key(a))
        })
    }

    pub(crate) fn close(&mut self, doc: &mut Document, change: &mut Change) {
        if let Some(menu) = self.open.take() {
            visible(doc, menu.popup, false);
            self.parts.get_mut(&menu.owner).unwrap().expanded = Some(false);
            self.focus = menu.return_to;
            change.dirty.push(menu.owner);
        }
    }

    /// A new viewport closes an open menu (menu.js:89), but a menu opened by a long press
    /// stays when only the height changed (the on-screen keyboard's room).
    pub(crate) fn resized(&mut self, doc: &mut Document, width_changed: bool, height_changed: bool) -> Change {
        let mut change = Change::default();
        if let Some(menu) = &self.open
            && (width_changed || (height_changed && !menu.by_hold))
        {
            self.close(doc, &mut change);
        }
        change
    }

    #[allow(clippy::too_many_arguments)]
    fn open_menu_at(
        &mut self,
        doc: &mut Document,
        n: NodeId,
        return_to: Option<NodeId>,
        x: f32,
        y: f32,
        by_hold: bool,
        change: &mut Change,
    ) {
        self.close(doc, change);
        let Some(Control::Menu { popup, items, .. }) = self.controls.get(&n) else {
            return;
        };
        visible(doc, *popup, true);
        self.open = Some(OpenMenu {
            owner: n,
            popup: *popup,
            return_to,
            x,
            y,
            by_hold,
        });
        self.parts.get_mut(&n).unwrap().expanded = Some(true);
        self.focus = items.first().map(|i| i.0).or(Some(n));
        change.dirty.push(n);
    }

    pub(crate) fn activate(&mut self, doc: &mut Document, n: NodeId, change: &mut Change) {
        let Some(part) = self.parts.get(&n) else { return };
        let owner = part.owner;
        match part.action {
            Action::Tab(i) => {
                if let Some(address) = self.select(doc, owner, i) {
                    change.event = address.map(HostEvent::Fragment);
                    change.dirty.push(owner);
                }
            }
            Action::Card(i) => {
                let Some(Control::Cards { cards, .. }) = self.controls.get_mut(&owner) else {
                    return;
                };
                let c = &mut cards[i];
                c.open = !c.open;
                let c = c.clone();
                change.event = Some(HostEvent::Fold {
                    node: owner,
                    key: c.data.key.clone(),
                    open: c.open,
                });
                self.show_card(doc, &c);
                change.dirty.push(owner);
            }
            Action::Link(i) => {
                if let Some(Control::Cards { cards, .. }) = self.controls.get(&owner) {
                    change.event = cards[i]
                        .data
                        .documentation
                        .as_deref()
                        .and_then(safe_url)
                        .map(HostEvent::OpenDocumentation);
                }
            }
            Action::Menu => {
                // the button closes its own menu, and opens it under itself (m13)
                if self.open.as_ref().is_some_and(|m| m.owner == owner) {
                    self.close(doc, change);
                } else {
                    let (x, y) = self
                        .hits
                        .iter()
                        .find(|(h, _)| *h == n)
                        .map_or((0., 0.), |(_, r)| (r.x, r.bottom()));
                    self.open_menu_at(doc, owner, Some(n), x, y, false, change)
                }
            }
            Action::Item(i) => {
                if let Some(Control::Menu { items, .. }) = self.controls.get(&owner) {
                    change.event = Some(HostEvent::MenuAction(items[i].1.clone()));
                }
                self.close(doc, change);
            }
            _ => {}
        }
    }

    /// The context menu for `target`: the lm-menu `for` it (its `id` or an ancestor's), or
    /// one marked `global`; a menu with neither opens only from its own button.
    fn context(
        &mut self,
        doc: &mut Document,
        target: Option<NodeId>,
        x: f32,
        y: f32,
        by_hold: bool,
        change: &mut Change,
    ) {
        let matches = |id: &str| {
            target.is_some_and(|n| {
                std::iter::once(n)
                    .chain(doc.ancestors(n))
                    .any(|a| doc.attr(a, "id") == Some(id))
            })
        };
        let mut global = None;
        let specific = self.controls.iter().find_map(|(&n, c)| match c {
            Control::Menu { target: Some(id), .. } if matches(id) => Some(n),
            Control::Menu {
                target: None,
                global: true,
                ..
            } => {
                global.get_or_insert(n);
                None
            }
            _ => None,
        });
        if let Some(menu) = specific.or(global) {
            let return_to = self
                .containing_part(doc, target)
                .filter(|&n| self.actionable(n))
                .or(self.focus);
            self.open_menu_at(doc, menu, return_to, x, y, by_hold, change);
        }
    }

    /// Tab and Shift+Tab: buttons, links, open menus' items and each tablist's selected tab
    /// (one stop per tablist; arrows move inside it). Status lines, images, side panels,
    /// lists and the other tabs are not stops, as on today's pages.
    fn cycle(&mut self, doc: &Document, regions: &[AccessibleRegion], back: bool) {
        let mut order = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for r in regions {
            let stop = match r.role.as_str() {
                "button" | "link" | "menuitem" => true,
                "tab" => r.selected == Some(true),
                _ => false,
            };
            if stop
                && let Some(n) = doc.node_id(r.node as usize)
                && seen.insert(n)
            {
                order.push(n);
            }
        }
        if order.is_empty() {
            self.focus = None;
            return;
        }
        let current = order.iter().position(|&n| Some(n) == self.focus);
        let index = if back {
            current.unwrap_or(0).wrapping_add(order.len() - 1) % order.len()
        } else {
            current.map_or(0, |i| (i + 1) % order.len())
        };
        self.focus = Some(order[index]);
    }

    fn key(&mut self, doc: &mut Document, regions: &[AccessibleRegion], key: Key, change: &mut Change) {
        if self.open.is_some() && matches!(key, Key::Escape | Key::Tab | Key::BackTab) {
            self.close(doc, change);
            return;
        }
        if matches!(key, Key::Tab | Key::BackTab) {
            self.cycle(doc, regions, key == Key::BackTab);
            return;
        }
        let Some(n) = self.focus else { return };
        let Some(r) = regions.iter().find(|r| r.node as usize == n.index()) else {
            return;
        };
        let (x, y) = (r.bounds.x, r.bounds.y + r.bounds.height);
        let Some(p) = self.parts.get(&n) else { return };
        // Space does not follow a link (m12)
        if key == Key::Enter || (key == Key::Space && p.role != "link") {
            self.activate(doc, n, change);
            return;
        }
        if key == Key::ContextMenu {
            self.context(doc, Some(n), x, y, false, change);
            return;
        }
        let owner = p.owner;
        match (&self.controls[&owner], p.action) {
            // a tablist moves along Left, Right, Home and End (internal.js:746)
            (Control::Tabs { tabs, .. }, Action::Tab(i)) => {
                if !matches!(key, Key::Up | Key::Down)
                    && let Some(index) = navigate(key, i, tabs.len())
                {
                    self.focus = Some(tabs[index].button);
                    if let Some(address) = self.select(doc, owner, index) {
                        change.event = address.map(HostEvent::Fragment);
                        change.dirty.push(owner);
                    }
                }
            }
            // a menu along Up, Down, Home and End (menu.js:80)
            (Control::Menu { items, .. }, Action::Item(i)) => {
                if !matches!(key, Key::Left | Key::Right)
                    && let Some(index) = navigate(key, i, items.len())
                {
                    self.focus = Some(items[index].0);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn input(&mut self, doc: &mut Document, regions: &[AccessibleRegion], input: Input) -> Change {
        let mut change = Change::default();
        if !input.finite() {
            return change;
        }
        match input {
            Input::Key(key) => self.key(doc, regions, key, &mut change),
            Input::Pointer { x, y, secondary } => self.pointer(doc, x, y, secondary, false, &mut change),
            Input::Wheel { x, y, dx, dy } => {
                // a scroll closes an open menu, unless a finger is still down (menu.js:90)
                if self.touch.is_none() {
                    self.close(doc, &mut change);
                }
                // and a scroll cancels a press (touch.js:320)
                self.touch = None;
                change.event = Some(HostEvent::Scroll {
                    target: self.containing_part(doc, self.hit(x, y)).or_else(|| self.hit(x, y)),
                    dx,
                    dy,
                });
            }
            Input::Blur => {
                self.touch = None;
                self.close(doc, &mut change);
            }
            Input::TouchStart { x, y, ms } => self.touch = Some(Touch { x, y, ms, fired: false }),
            Input::TouchMove { x, y } => {
                if self.touch.as_ref().is_some_and(|t| (t.x - x).hypot(t.y - y) > SLOP) {
                    self.touch = None
                }
            }
            Input::TouchCancel => self.touch = None,
            Input::Hold { ms } => {
                if let Some(t) = self.touch.as_mut()
                    && !t.fired
                    && ms.saturating_sub(t.ms) >= HOLD_MS
                {
                    // the finger stays down until TouchEnd, which then clicks nothing
                    t.fired = true;
                    let (x, y) = (t.x, t.y);
                    self.pointer(doc, x, y, true, true, &mut change);
                }
            }
            Input::TouchEnd { x, y, ms } => {
                if let Some(t) = self.touch.take()
                    && !t.fired
                    && (t.x - x).hypot(t.y - y) <= SLOP
                {
                    let held = ms.saturating_sub(t.ms) >= HOLD_MS;
                    self.pointer(doc, x, y, held, held, &mut change);
                }
            }
        }
        change
    }

    fn pointer(&mut self, doc: &mut Document, x: f32, y: f32, secondary: bool, by_hold: bool, change: &mut Change) {
        let hit = self.hit(x, y);
        let target = self.containing_part(doc, hit);
        if secondary {
            self.context(doc, hit, x, y, by_hold, change);
            return;
        }
        if let Some(menu) = &self.open
            && target.is_none_or(|n| self.parts[&n].owner != menu.owner)
        {
            self.close(doc, change);
        }
        self.focus = target.filter(|&n| self.actionable(n));
        if let Some(n) = target {
            self.activate(doc, n, change)
        }
    }
}

fn navigate(key: Key, current: usize, len: usize) -> Option<usize> {
    Some(match key {
        Key::Home => 0,
        Key::End => len - 1,
        Key::Left | Key::Up => (current + len - 1) % len,
        Key::Right | Key::Down => (current + 1) % len,
        _ => return None,
    })
}
