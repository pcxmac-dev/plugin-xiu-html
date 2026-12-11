use super::*;
use InsertionMode::*;

const SECTIONS: &[&str] = &["tbody", "thead", "tfoot"];
const CELLS: &[&str] = &["td", "th"];

impl TreeBuilder {
    /// Reset the insertion mode with the detached context standing in for the html root.
    /// A td, th or head only selects its own mode when it is an actual stack entry.
    pub(super) fn reset_fragment_mode(&mut self) {
        let names = [
            "td", "th", "tr", "tbody", "thead", "tfoot", "caption", "colgroup", "table", "template", "head", "body",
            "frameset",
        ];
        let open = names.iter().filter_map(|n| self.open.last_html(n)).max();
        let id = open.map(|i| self.open[i]).or(self.context).unwrap();
        let name = &self.doc.element(id).unwrap().name;
        self.mode = if name.ns == Namespace::Html {
            match name.local.as_str() {
                "td" | "th" if open.is_some() => InCell,
                "tr" => InRow,
                "tbody" | "thead" | "tfoot" => InTableBody,
                "caption" => InCaption,
                "colgroup" => InColumnGroup,
                "table" => InTable,
                "template" => self.template_modes.last().map_or(InTemplate, |t| t.active),
                "head" if open.is_some() => InHead,
                "frameset" => InFrameset,
                "html" if self.head.is_none() => BeforeHead,
                "html" => AfterHead,
                _ => InBody,
            }
        } else {
            InBody
        };
    }

    /// Clear the stack back to the table, section or row, or to the fragment root.
    /// The context supplies the mode but can never itself be popped.
    fn insert_table_child(&mut self, tag: Tag, parents: &[&str], mode: InsertionMode) {
        self.pop_to(parents);
        self.insert_html(tag);
        self.mode = mode;
    }

    fn close_table_part(&mut self, names: &[&str], next: InsertionMode) -> bool {
        if !self.in_scope(names, Boundary::Table) {
            self.error("table end tag without an open element");
            return false;
        }
        self.pop_until(names);
        self.mode = next;
        true
    }

    fn fragment_template(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        let start = match &token {
            Token::StartTag(tag) => tag.name.as_str(),
            Token::EndTag(_) => {
                self.error("unexpected end tag in template");
                return Step::Done;
            }
            _ => return self.in_body(token, switch),
        };
        if matches!(
            start,
            "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script" | "style" | "title"
        ) {
            return self.in_head(token, switch);
        }
        self.mode = match start {
            "caption" | "colgroup" | "tbody" | "tfoot" | "thead" => InTable,
            "col" => InColumnGroup,
            "tr" => InTableBody,
            "td" | "th" => InRow,
            _ => InBody,
        };
        self.template_modes.last_mut().unwrap().active = self.mode;
        Step::Reprocess(token)
    }

    pub(super) fn fragment_table_mode(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        let (start, end) = match &token {
            Token::StartTag(tag) => (tag.name.as_str(), ""),
            Token::EndTag(tag) => ("", tag.name.as_str()),
            _ => ("", ""),
        };
        if start == "template" || end == "template" {
            return self.in_head(token, switch);
        }
        if self.mode == InTemplate {
            return self.fragment_template(token, switch);
        }

        let section_start = matches!(start, "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead");
        let structural_start = TABLE_PARTS.contains(&start);
        match self.mode {
            InCell | InCaption => {
                let (names, next): (&[&str], _) = if self.mode == InCell {
                    (CELLS, InRow)
                } else {
                    (&["caption"], InTable)
                };
                if names.contains(&end) {
                    self.close_table_part(&[end], next);
                } else if structural_start
                    || end == "table"
                    || (self.mode == InCell && (SECTIONS.contains(&end) || end == "tr"))
                {
                    if !end.is_empty() && !self.in_scope(&[end], Boundary::Table) {
                        return Step::Done;
                    }
                    if self.close_table_part(names, next) {
                        return Step::Reprocess(token);
                    }
                } else if !TABLE_PARTS.contains(&end) {
                    return self.in_body(token, switch);
                }
            }
            InColumnGroup => match token {
                Token::StartTag(tag) if tag.name == "col" => self.insert_void(tag),
                Token::StartTag(tag) if tag.name == "html" => return self.in_body(Token::StartTag(tag), switch),
                Token::Characters(text) => {
                    let (space, rest) = split_leading_space(&text);
                    self.insert_text(space);
                    if !rest.is_empty() && self.current_is(&["colgroup"]) {
                        self.open.pop(&self.doc);
                        self.mode = InTable;
                        return Step::Reprocess(Token::Characters(rest.to_owned()));
                    }
                }
                Token::Comment(_) | Token::Eof => return self.in_body(token, switch),
                Token::Doctype(_) => self.error("unexpected DOCTYPE"),
                _ if end == "col" => (),
                _ if self.current_is(&["colgroup"]) => {
                    self.open.pop(&self.doc);
                    self.mode = InTable;
                    if end != "colgroup" {
                        return Step::Reprocess(token);
                    }
                }
                _ => (),
            },
            InRow if CELLS.contains(&start) => {
                if let Token::StartTag(tag) = token {
                    self.insert_table_child(tag, &["tr", "template", "html"], InCell);
                }
            }
            InRow if section_start || start == "tr" || end == "table" || end == "tr" || SECTIONS.contains(&end) => {
                if SECTIONS.contains(&end) && !self.in_scope(&[end], Boundary::Table) {
                    return Step::Done;
                }
                if self.close_table_part(&["tr"], InTableBody) && end != "tr" {
                    return Step::Reprocess(token);
                }
            }
            InTableBody if start == "tr" || CELLS.contains(&start) => {
                let parents = &["tbody", "thead", "tfoot", "template", "html"];
                if start == "tr" {
                    if let Token::StartTag(tag) = token {
                        self.insert_table_child(tag, parents, InRow);
                    }
                } else {
                    self.insert_table_child(
                        Tag {
                            name: "tr".into(),
                            ..Default::default()
                        },
                        parents,
                        InRow,
                    );
                    return Step::Reprocess(token);
                }
            }
            InTableBody if SECTIONS.contains(&end) => {
                self.close_table_part(&[end], InTable);
            }
            InTableBody if section_start || end == "table" => {
                if self.close_table_part(SECTIONS, InTable) {
                    return Step::Reprocess(token);
                }
            }
            _ => {
                let parents = &["table", "template", "html"];
                if matches!(start, "caption" | "colgroup") || SECTIONS.contains(&start) {
                    let mode = match start {
                        "caption" => InCaption,
                        "colgroup" => InColumnGroup,
                        _ => InTableBody,
                    };
                    if let Token::StartTag(tag) = token {
                        self.insert_table_child(tag, parents, mode);
                    }
                } else if structural_start {
                    let (name, mode) = if start == "col" {
                        ("colgroup", InColumnGroup)
                    } else {
                        ("tbody", InTableBody)
                    };
                    self.insert_table_child(
                        Tag {
                            name: name.into(),
                            ..Default::default()
                        },
                        parents,
                        mode,
                    );
                    return Step::Reprocess(token);
                } else if start == "table" || end == "table" {
                    if self.close_table_part(&["table"], InBody) {
                        self.reset_fragment_mode();
                        if start == "table" {
                            return Step::Reprocess(token);
                        }
                    }
                } else if !TABLE_PARTS.contains(&end) {
                    return self.in_body(token, switch);
                }
            }
        }
        Step::Done
    }
}
