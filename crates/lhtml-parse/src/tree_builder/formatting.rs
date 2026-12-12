//! Active formatting elements and the adoption agency (HTML 13.2.4.3 and 13.2.6.4.7).

use super::*;

impl TreeBuilder {
    /// Entries after the last marker belong to the current cell, caption, template or object.
    fn active_entries(&self) -> impl Iterator<Item = (usize, NodeId)> + '_ {
        self.formatting
            .iter()
            .enumerate()
            .rev()
            .map_while(|(pos, entry)| entry.map(|id| (pos, id)))
    }

    pub(super) fn clear_formatting(&mut self) {
        while self.formatting.pop().is_some_and(|entry| entry.is_some()) {}
    }

    fn open_position(&self, id: NodeId) -> Option<usize> {
        self.open.position_of_html(id, &self.doc.element(id)?.name.local)
    }

    pub(super) fn reconstruct_formatting(&mut self) {
        let start = self
            .active_entries()
            .take_while(|&(_, id)| self.open_position(id).is_none())
            .last()
            .map(|(pos, _)| pos);
        if let Some(start) = start {
            for pos in start..self.formatting.len() {
                let element = self.doc.element(self.formatting[pos].unwrap()).unwrap();
                let Some(id) = self.insert_element(element.name.clone(), element.attrs.clone()) else {
                    return;
                };
                self.formatting[pos] = Some(id);
            }
        }
    }

    pub(super) fn start_formatting(&mut self, tag: Tag) {
        if tag.name == "a" {
            let existing = self.active_entries().find(|&(_, id)| self.doc.is_html_element(id, "a"));
            if let Some((_, old)) = existing {
                self.error("nested a");
                self.adopt_formatting("a");
                self.formatting.retain(|entry| *entry != Some(old));
                if let Some(pos) = self.open_position(old) {
                    self.open.remove_at(pos, &self.doc);
                }
            }
        }
        self.reconstruct_formatting();
        if tag.name == "nobr" && self.in_scope(&["nobr"], Boundary::Default) {
            self.error("nested nobr");
            self.adopt_formatting("nobr");
            self.reconstruct_formatting();
        }
        let Some(id) = self.insert_html(tag) else { return };
        let new = self.doc.element(id).unwrap();
        // The fourth entry with the same attributes (in any order) evicts the oldest.
        let oldest = self
            .active_entries()
            .filter(|&(_, other)| {
                let old = self.doc.element(other).unwrap();
                old.name == new.name
                    && old.attrs.len() == new.attrs.len()
                    && old.attrs.iter().all(|attr| new.attrs.contains(attr))
            })
            .nth(2)
            .map(|(pos, _)| pos);
        if let Some(pos) = oldest {
            self.formatting.remove(pos);
        }
        self.formatting.push(Some(id));
    }

    fn clone_formatting(&mut self, id: NodeId) -> Option<NodeId> {
        if !self.fits(1, 0) {
            return None;
        }
        let e = self.doc.element(id).unwrap();
        Some(self.doc.create_element(e.name.clone(), e.attrs.clone()))
    }

    pub(super) fn adopt_formatting(&mut self, name: &str) {
        if self.current_is(&[name]) && !self.active_entries().any(|(_, id)| Some(id) == self.current()) {
            self.open.pop(&self.doc);
            return;
        }
        for _ in 0..8 {
            let entry = self
                .active_entries()
                .find(|&(_, id)| self.doc.is_html_element(id, name));
            let Some((list_pos, formatting)) = entry else {
                self.any_other_end_tag(name);
                return;
            };
            let Some(stack_pos) = self.open_position(formatting) else {
                self.error("formatting element no longer open");
                self.formatting.remove(list_pos);
                return;
            };
            if Some(stack_pos)
                < self
                    .open
                    .last_boundary(Boundary::Default)
                    .max(self.open.last_html("select"))
            {
                self.error("formatting element outside scope");
                return;
            }
            if self.current() != Some(formatting) {
                self.error("formatting end tag closes elements left open");
            }
            let block_pos = self.open[stack_pos + 1..]
                .iter()
                .position(|&node| is_special(self.doc.element(node).unwrap()))
                .map(|offset| stack_pos + 1 + offset);
            let Some(block_pos) = block_pos else {
                self.open.truncate(stack_pos, &self.doc);
                self.formatting.remove(list_pos);
                return;
            };

            // Once insertion has flattened this part of the stack, its nodes are siblings
            // in the DOM. Keep them flat instead of reparenting past the depth budget.
            if block_pos >= MAX_TREE_DEPTH {
                self.open.remove_at(stack_pos, &self.doc);
                self.formatting.remove(list_pos);
                return;
            }

            let block = self.open[block_pos];
            let common = self.open[stack_pos - 1];
            let tail = self.open[block_pos + 1..].to_vec();
            let mut bookmark = list_pos;
            let mut last = block;
            let mut replacements = Vec::new();
            for (index, pos) in (stack_pos + 1..block_pos).rev().enumerate() {
                let id = self.open[pos];
                let Some(list) = self.formatting.iter().rposition(|&entry| entry == Some(id)) else {
                    continue;
                };
                if index >= 3 {
                    self.formatting.remove(list);
                    bookmark -= usize::from(list < bookmark);
                    continue;
                }
                let Some(copy) = self.clone_formatting(id) else { return };
                self.formatting[list] = Some(copy);
                if last == block {
                    bookmark = list + 1;
                }
                self.doc.append_child(copy, last);
                last = copy;
                replacements.push(copy);
            }
            let (parent, before) = self.insertion_location(Some(common));
            self.doc.insert_before(parent, last, before);
            let Some(copy) = self.clone_formatting(formatting) else {
                return;
            };
            self.doc.move_children(block, copy);
            self.doc.append_child(block, copy);

            let list = self
                .formatting
                .iter()
                .position(|&entry| entry == Some(formatting))
                .unwrap();
            self.formatting.remove(list);
            bookmark -= usize::from(list < bookmark);
            self.formatting.insert(bookmark, Some(copy));
            // Rebuild just the affected suffix so scope/name indices stay in sync.
            self.open.truncate(stack_pos, &self.doc);
            for id in replacements.into_iter().rev().chain([block, copy]).chain(tail) {
                self.open.push(id, &self.doc);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{ParseOptions, parse_str};
    use url::Url;

    fn body(input: &str) -> String {
        let doc = parse_str(input, Url::parse("about:blank").unwrap(), &ParseOptions::default()).document;
        doc.to_html(doc.body().unwrap())
    }

    #[test]
    fn reopens_formatting_with_its_attributes() {
        assert_eq!(
            body("<p><b id=q><i>first</p>next</b>last"),
            "<p><b id=\"q\"><i>first</i></b></p><b id=\"q\"><i>next</i></b><i>last</i>"
        );
    }

    #[test]
    fn reparents_the_furthest_block_and_moves_its_children_into_the_copy() {
        assert_eq!(
            body("<b>first<i>second<div>inside</b>end"),
            "<b>first<i>second</i></b><i><div><b>inside</b>end</div></i>"
        );
    }
}
