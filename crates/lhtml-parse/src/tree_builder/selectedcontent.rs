//! Populate the button of a single-select from the final, script-free option tree.

use super::*;
use lhtml_dom::NodeData;

// A single select defaults to one row. Parse the HTML non-negative integer
// prefix only until it exceeds one, so even an arbitrarily large size fits.
fn has_multiple_rows(size: &str) -> bool {
    let value = size.trim_start_matches(is_space);
    let digits = value.strip_prefix('+').unwrap_or(value);
    let mut rows = 0;
    for digit in digits.bytes().take_while(u8::is_ascii_digit) {
        rows = 10 * rows + (digit - b'0');
        if rows > 1 {
            return true;
        }
    }
    false
}

impl TreeBuilder {
    pub(super) fn update_selectedcontent(&mut self) {
        // Find targets in tree order before creating any copies. Count a template's
        // contents as children of its host when computing the available depth.
        let mut pending = vec![(NodeId::DOCUMENT, 0)];
        let mut targets = Vec::new();
        let mut seen = std::collections::HashSet::new();
        while let Some((node, depth)) = pending.pop() {
            if let Some(sibling) = self.doc.next_sibling(node) {
                pending.push((sibling, depth));
            }
            if let Some(child) = self.first_content_child(node) {
                pending.push((child, depth + 1));
            }
            if self.doc.is_html_element(node, "selectedcontent")
                && let Some(select) = self.select_for_button_content(node)
                && seen.insert(select)
            {
                targets.push((select, node, depth));
            }
        }
        for (select, target, depth) in targets.into_iter().rev() {
            if let Some(option) = self.selected_option(select)
                && !self.doc.is_inclusive_ancestor(option, target)
            {
                while let Some(child) = self.doc.first_child(target) {
                    self.doc.detach(child);
                }
                self.copy_option_children(option, target, depth);
                if self.limit_reached.is_some() {
                    break;
                }
            }
        }
    }

    fn first_content_child(&self, node: NodeId) -> Option<NodeId> {
        let parent = self.doc.element(node).and_then(|e| e.template_contents).unwrap_or(node);
        self.doc.first_child(parent)
    }

    fn select_for_button_content(&self, node: NodeId) -> Option<NodeId> {
        let button = self.doc.ancestors(node).find(|&n| {
            ["button", "option", "select", "selectedcontent"]
                .iter()
                .any(|name| self.doc.is_html_element(n, name))
        })?;
        let select = self.doc.parent(button)?;
        (self.doc.is_html_element(button, "button")
            && self.doc.is_html_element(select, "select")
            && self.doc.attr(select, "multiple").is_none()
            && self.doc.children(select).find(|&c| self.doc.is_element(c)) == Some(button))
        .then_some(select)
    }

    fn selected_option(&self, select: NodeId) -> Option<NodeId> {
        let mut first_enabled = None;
        let mut selected = None;
        let mut pending = vec![(self.doc.first_child(select)?, false)];
        while let Some((node, group_disabled)) = pending.pop() {
            if let Some(sibling) = self.doc.next_sibling(node) {
                pending.push((sibling, group_disabled));
            }
            if self.doc.is_html_element(node, "option") {
                if !group_disabled && self.doc.attr(node, "disabled").is_none() {
                    first_enabled.get_or_insert(node);
                }
                if self.doc.attr(node, "selected").is_some() {
                    selected = Some(node);
                }
            } else if !self.doc.is_html_element(node, "select")
                && !self.doc.is_html_element(node, "datalist")
                && let Some(child) = self.doc.first_child(node)
            {
                let disabled = group_disabled
                    || (self.doc.is_html_element(node, "optgroup") && self.doc.attr(node, "disabled").is_some());
                pending.push((child, disabled));
            }
        }
        let multiple_rows = self.doc.attr(select, "size").is_some_and(has_multiple_rows);
        selected.or(first_enabled.filter(|_| !multiple_rows))
    }

    fn copy_option_children(&mut self, option: NodeId, target: NodeId, depth: usize) {
        let Some(first) = self.doc.first_child(option) else {
            return;
        };
        let (parent, depth) = if depth > MAX_TREE_DEPTH {
            (self.doc.parent(target).unwrap(), depth - 1)
        } else {
            (target, depth)
        };
        let mut pending = vec![(first, parent, depth)];
        while let Some((source, parent, depth)) = pending.pop() {
            let (nodes, bytes) = match self.doc.data(source) {
                NodeData::Element(e) => (element_slots(&e.name), attribute_bytes(&e.attrs)),
                NodeData::Text(s) | NodeData::Comment(s) => (1, s.len()),
                _ => continue,
            };
            if !self.fits(nodes, bytes) {
                return;
            }
            let copy = match self.doc.data(source) {
                NodeData::Element(e) => self.doc.create_element(e.name.clone(), e.attrs.clone()),
                NodeData::Text(s) => self.doc.create_text(s.clone()),
                NodeData::Comment(s) => self.doc.create_comment(s.clone()),
                _ => unreachable!(),
            };
            if let Some(sibling) = self.doc.next_sibling(source) {
                pending.push((sibling, parent, depth));
            }
            if let Some(contents) = self.doc.element(copy).and_then(|e| e.template_contents) {
                let host_depth = self.insert_template(copy, contents, parent, None, depth);
                if let Some(child) = self.first_content_child(source) {
                    pending.push((child, contents, host_depth));
                }
                continue;
            }
            self.doc.append_child(parent, copy);
            if let Some(child) = self.first_content_child(source) {
                if depth == MAX_TREE_DEPTH {
                    pending.push((child, parent, depth));
                } else {
                    pending.push((child, copy, depth + 1));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParseOptions, TreeLimit, parse_str};

    fn render(input: &str, options: &ParseOptions) -> crate::Parsed {
        parse_str(input, "about:blank".parse().unwrap(), options)
    }

    #[test]
    fn button_receives_the_chosen_options_children_including_template_contents() {
        let doc = render(
            "<select><button><selectedcontent>fallback</button><option>first<option selected><template><em>second</em></template><!--tail-->",
            &ParseOptions::default(),
        ).document;
        let target = doc
            .descendants(NodeId::DOCUMENT)
            .find(|&n| doc.is_html_element(n, "selectedcontent"))
            .unwrap();
        assert_eq!(doc.to_html(target), "<template><em>second</em></template><!--tail-->");
    }

    #[test]
    fn option_copy_charges_nodes_and_text_and_flattens_at_the_depth_limit() {
        let html = "<select><button><selectedcontent></button><option><span>text";
        let base = render(html, &ParseOptions::default()).document;
        let mut options = ParseOptions::default();
        options.tree_limits.max_nodes = base.len() - 1;
        let limited = render(html, &options);
        assert_eq!(limited.tree_limit, Some(TreeLimit::Nodes));
        assert_eq!(limited.document.len(), options.tree_limits.max_nodes);
        options = ParseOptions::default();
        options.tree_limits.max_text_bytes = 4;
        assert_eq!(render(html, &options).tree_limit, Some(TreeLimit::TextBytes));

        let deep = format!(
            "{}<select><button><selectedcontent></button><option><i><em>x",
            "<div>".repeat(507)
        );
        let doc = render(&deep, &ParseOptions::default()).document;
        let depth = doc
            .descendants(NodeId::DOCUMENT)
            .map(|n| doc.ancestors(n).count())
            .max()
            .unwrap();
        assert!(depth <= MAX_TREE_DEPTH + 1);
    }

    #[test]
    fn implicit_selection_skips_disabled_groups_and_requires_single_row_display() {
        for (attrs, options, want) in [
            ("", "<optgroup disabled><option>off</optgroup><option>on", "on"),
            ("", "<option disabled selected>chosen", "chosen"),
            ("", "", "fallback"),
            ("size=2", "<option>first<option>second", "fallback"),
            ("size=2", "<option>first<option selected>second", "second"),
        ] {
            let input = format!("<select {attrs}><button><selectedcontent>fallback</button>{options}");
            let doc = render(&input, &ParseOptions::default()).document;
            let target = doc
                .descendants(NodeId::DOCUMENT)
                .find(|&n| doc.is_html_element(n, "selectedcontent"))
                .unwrap();
            assert_eq!(doc.text_content(target), want, "{input}");
        }
    }

    #[test]
    fn implicit_selection_uses_the_html_size_prefix() {
        for (size, want) in [
            ("2abc", "fallback"),
            ("2 0", "fallback"),
            ("4294967296", "fallback"),
            (" \t\n\x0c+0002tail", "fallback"),
            ("00001tail", "first"),
            ("0", "first"),
            ("-0", "first"),
            ("-2", "first"),
            ("+ 2", "first"),
            ("\u{a0}2", "first"),
            ("\x0b2", "first"),
        ] {
            let input = format!("<select size='{size}'><button><selectedcontent>fallback</button><option>first");
            let doc = render(&input, &ParseOptions::default()).document;
            let target = doc
                .descendants(NodeId::DOCUMENT)
                .find(|&n| doc.is_html_element(n, "selectedcontent"))
                .unwrap();
            assert_eq!(doc.text_content(target), want, "{size:?}");
        }
    }
}
