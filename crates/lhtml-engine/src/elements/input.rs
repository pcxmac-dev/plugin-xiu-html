use super::*;

#[derive(Default)]
pub(crate) struct Change {
    pub dirty: Vec<NodeId>,
    pub event: Option<HostEvent>,
}

impl Elements {
    fn hit(&self, x: f32, y: f32) -> Option<NodeId> {
        self.hits
            .iter()
            .rev()
            .find_map(|(n, b)| (x >= b.x && x < b.right() && y >= b.y && y < b.bottom()).then_some(*n))
    }

    fn containing_part(&self, doc: &Document, hit: Option<NodeId>) -> Option<NodeId> {
        hit.and_then(|n| {
            std::iter::once(n)
                .chain(doc.ancestors(n))
                .find(|a| self.parts.contains_key(a))
        })
    }

    fn close(&mut self, doc: &mut Document, change: &mut Change) {
        if let Some(menu) = self.open.take() {
            visible(doc, menu.popup, false);
            self.parts.get_mut(&menu.owner).unwrap().expanded = Some(false);
            self.focus = menu.return_to;
            change.dirty.push(menu.owner);
        }
    }
    fn open_menu(
        &mut self,
        doc: &mut Document,
        n: NodeId,
        return_to: Option<NodeId>,
        x: f32,
        y: f32,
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
        });
        self.parts.get_mut(&n).unwrap().expanded = Some(true);
        self.focus = items.first().map(|i| i.0).or(Some(n));
        change.dirty.push(n);
    }

    fn activate(&mut self, doc: &mut Document, n: NodeId, x: f32, y: f32, change: &mut Change) {
        let Some(part) = self.parts.get(&n) else { return };
        let owner = part.owner;
        match part.action {
            Action::Tab(i) => {
                change.event = self.select(doc, owner, i).map(HostEvent::Fragment);
                change.dirty.push(owner);
            }
            Action::Card(i) => {
                let Some(Control::Cards(cards)) = self.controls.get_mut(&owner) else {
                    return;
                };
                let c = &mut cards[i];
                c.open = !c.open;
                let c = c.clone();
                self.show_card(doc, &c);
                change.dirty.push(owner);
            }
            Action::Link(i) => {
                if let Some(Control::Cards(cards)) = self.controls.get(&owner) {
                    change.event = cards[i].data.documentation.clone().map(HostEvent::OpenDocumentation);
                }
            }
            Action::Menu => self.open_menu(doc, owner, Some(n), x, y, change),
            Action::Item(i) => {
                if let Some(Control::Menu { items, .. }) = self.controls.get(&owner) {
                    change.event = Some(HostEvent::MenuAction(items[i].1.clone()));
                }
                self.close(doc, change);
            }
            _ => {}
        }
    }

    fn context(&mut self, doc: &mut Document, target: Option<NodeId>, x: f32, y: f32, change: &mut Change) {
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
            Control::Menu { target: None, .. } => {
                global.get_or_insert(n);
                None
            }
            _ => None,
        });
        if let Some(menu) = specific.or(global) {
            self.open_menu(
                doc,
                menu,
                self.containing_part(doc, target).or(self.focus),
                x,
                y,
                change,
            );
        }
    }

    fn cycle(&mut self, doc: &Document, regions: &[AccessibleRegion], back: bool) {
        let mut order = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for r in regions {
            if let Some(n) = doc.node_id(r.node as usize)
                && seen.insert(n)
                && r.role != "menu"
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
        if matches!(key, Key::Enter | Key::Space) {
            self.activate(doc, n, x, y, change);
            return;
        }
        if key == Key::ContextMenu {
            self.context(doc, Some(n), x, y, change);
            return;
        }
        let p = &self.parts[&n];
        let owner = p.owner;
        match (&self.controls[&owner], p.action) {
            (Control::Tabs { tabs, .. }, Action::Tab(i)) => {
                if let Some(index) = navigate(key, i, tabs.len()) {
                    self.focus = Some(tabs[index].button);
                    change.event = self.select(doc, owner, index).map(HostEvent::Fragment);
                    change.dirty.push(owner);
                }
            }
            (Control::Menu { items, .. }, Action::Item(i)) => {
                if let Some(index) = navigate(key, i, items.len()) {
                    self.focus = Some(items[index].0);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn input(&mut self, doc: &mut Document, regions: &[AccessibleRegion], input: Input) -> Change {
        let mut change = Change::default();
        match input {
            Input::Key(key) => self.key(doc, regions, key, &mut change),
            Input::Pointer { x, y, secondary } => {
                let hit = self.hit(x, y);
                let target = self.containing_part(doc, hit);
                if secondary {
                    self.context(doc, hit, x, y, &mut change);
                } else {
                    if let Some(menu) = &self.open
                        && target.is_none_or(|n| self.parts[&n].owner != menu.owner)
                    {
                        self.close(doc, &mut change);
                    }
                    self.focus = target;
                    if let Some(n) = target {
                        self.activate(doc, n, x, y, &mut change)
                    }
                }
            }
            Input::Wheel { x, y, dx, dy } => {
                change.event = Some(HostEvent::Scroll {
                    target: self.containing_part(doc, self.hit(x, y)).or_else(|| self.hit(x, y)),
                    dx,
                    dy,
                });
            }
            Input::TouchStart { x, y, ms } => self.touch = Some(Touch { x, y, ms }),
            Input::TouchMove { x, y } => {
                if self.touch.as_ref().is_some_and(|t| (t.x - x).hypot(t.y - y) > 8.) {
                    self.touch = None
                }
            }
            Input::TouchCancel => self.touch = None,
            Input::Hold { ms } => {
                if self.touch.as_ref().is_some_and(|t| ms.saturating_sub(t.ms) >= 500) {
                    let t = self.touch.take().unwrap();
                    return self.input(
                        doc,
                        regions,
                        Input::Pointer {
                            x: t.x,
                            y: t.y,
                            secondary: true,
                        },
                    );
                }
            }
            Input::TouchEnd { x, y, ms } => {
                if let Some(t) = self.touch.take()
                    && (t.x - x).hypot(t.y - y) <= 8.
                {
                    return self.input(
                        doc,
                        regions,
                        Input::Pointer {
                            x,
                            y,
                            secondary: ms.saturating_sub(t.ms) >= 500,
                        },
                    );
                }
            }
        }
        change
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
