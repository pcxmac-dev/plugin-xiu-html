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
        let id = open.map(|i| self.open[i]).or(self.context).unwrap_or(self.open[0]);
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
        if matches!(mode, InCell | InCaption) {
            self.formatting.push(None);
        }
        self.insert_html(tag);
        self.mode = mode;
    }

    fn close_table_part(&mut self, names: &[&str], next: InsertionMode) -> bool {
        if !self.in_scope(names, Boundary::Table) {
            self.error("table end tag without an open element");
            return false;
        }
        if matches!(self.mode, InCell | InCaption) {
            self.generate_implied_end_tags(None);
            if !self.current_is(names) {
                self.error("elements left open at cell or caption end");
            }
        }
        self.pop_until(names);
        if matches!(self.mode, InCell | InCaption) {
            self.clear_formatting();
        }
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

    fn in_table_text(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        if let Token::Characters(mut text) = token {
            if text.contains('\0') {
                text.retain(|c| {
                    if c == '\0' {
                        self.error("U+0000 in table text");
                    }
                    c != '\0'
                });
            }
            // Preserve the completed prefix if the next chunk exceeds the text budget.
            if self.text_bytes.saturating_add(text.len()) > self.options.limits.max_text_bytes {
                self.flush_table_text(switch);
                self.fits(0, text.len());
                return Step::Done;
            }
            self.text_bytes += text.len();
            if self.pending_table_text.is_empty() {
                self.pending_table_text = text;
            } else {
                self.pending_table_text.push_str(&text);
            }
            return Step::Done;
        }
        self.flush_table_text(switch);
        Step::Reprocess(token)
    }

    pub(super) fn flush_table_text(&mut self, switch: &mut Option<TokenizerState>) {
        let pending = std::mem::take(&mut self.pending_table_text);
        self.text_bytes -= pending.len();
        self.mode = self.original_mode;
        if pending.chars().all(is_space) {
            self.insert_text(&pending);
        } else {
            self.foster_table_characters(pending, switch);
        }
    }

    // "In table text" reprocesses every pending character, including whitespace,
    // under the "anything else" entry of "in table". Keep DOM insertion batched.
    fn foster_table_characters(&mut self, text: String, switch: &mut Option<TokenizerState>) -> Step {
        for _ in text.chars() {
            self.error("unexpected character in table");
        }
        self.foster_body(Token::Characters(text), switch)
    }

    fn foster_body(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        self.foster = true;
        let step = self.in_body(token, switch);
        self.foster = false;
        step
    }

    pub(super) fn fragment_table_mode(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        if self.mode == InTableText {
            return self.in_table_text(token, switch);
        }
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
                        self.error("table end tag outside table scope");
                        return Step::Done;
                    }
                    if self.close_table_part(names, next) {
                        return Step::Reprocess(token);
                    }
                } else if TABLE_PARTS.contains(&end) || matches!(end, "html" | "body") {
                    self.error("unexpected end tag in cell or caption");
                } else {
                    return self.in_body(token, switch);
                }
            }
            InColumnGroup => match token {
                Token::StartTag(tag) if tag.name == "col" => self.insert_void(tag),
                Token::StartTag(tag) if tag.name == "html" => return self.in_body(Token::StartTag(tag), switch),
                Token::Characters(mut text) => {
                    if !self.current_is(&["colgroup"]) {
                        text.retain(|c| {
                            if !is_space(c) {
                                self.error("no open column group");
                                return false;
                            }
                            true
                        });
                        self.insert_text(&text);
                        return Step::Done;
                    }
                    let (space, rest) = split_leading_space(&text);
                    self.insert_text(space);
                    if !rest.is_empty() {
                        self.open.pop(&self.doc);
                        self.mode = InTable;
                        return Step::Reprocess(Token::Characters(rest.to_owned()));
                    }
                }
                Token::Comment(_) | Token::Eof => return self.in_body(token, switch),
                Token::Doctype(_) => self.error("unexpected DOCTYPE"),
                _ if end == "col" => self.error("unexpected col end tag"),
                _ if self.current_is(&["colgroup"]) => {
                    self.open.pop(&self.doc);
                    self.mode = InTable;
                    if end != "colgroup" {
                        return Step::Reprocess(token);
                    }
                }
                _ => self.error("no open column group"),
            },
            InRow if CELLS.contains(&start) => {
                if let Token::StartTag(tag) = token {
                    self.insert_table_child(tag, &["tr", "template", "html"], InCell);
                }
            }
            InRow if section_start || start == "tr" || end == "table" || end == "tr" || SECTIONS.contains(&end) => {
                if SECTIONS.contains(&end) && !self.in_scope(&[end], Boundary::Table) {
                    self.error("table section end outside table scope");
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
                    self.error("cell start tag without a row");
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
                    if start == "table" {
                        self.error("table start while in table");
                        if !self.in_scope(&["table"], Boundary::Table) {
                            return Step::Done;
                        }
                    }
                    if self.close_table_part(&["table"], InBody) {
                        self.reset_fragment_mode();
                        if start == "table" {
                            return Step::Reprocess(token);
                        }
                    }
                } else if !(TABLE_PARTS.contains(&end) || matches!(end, "html" | "body")) {
                    match token {
                        Token::Characters(_)
                            if self.current_is(&["table", "tbody", "template", "tfoot", "thead", "tr"]) =>
                        {
                            self.original_mode = self.mode;
                            self.mode = InTableText;
                            return Step::Reprocess(token);
                        }
                        Token::Comment(_) | Token::Doctype(_) | Token::Eof => return self.in_body(token, switch),
                        Token::Characters(text) => return self.foster_table_characters(text, switch),
                        Token::StartTag(ref tag) if matches!(tag.name.as_str(), "style" | "script") => {
                            return self.in_head(token, switch);
                        }
                        Token::StartTag(tag)
                            if tag.name == "input"
                                && tag.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")) =>
                        {
                            self.error("hidden input in table");
                            self.insert_void(tag);
                        }
                        Token::StartTag(tag) if tag.name == "form" => {
                            self.error("form in table");
                            if self.form.is_none()
                                && !self.template_on_stack()
                                && let Some(id) = self.insert_html(tag)
                            {
                                self.form = Some(FormPointer::Element(id));
                                self.open.pop(&self.doc);
                            }
                        }
                        _ => {
                            self.error("unexpected token in table");
                            return self.foster_body(token, switch);
                        }
                    }
                } else {
                    self.error("unexpected table end tag");
                }
            }
        }
        Step::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    #[test]
    fn table_fallback_counts_characters_and_colgroup_keeps_embedded_spaces() {
        let url: Url = "about:blank".parse().unwrap();
        let result = crate::parse_str(
            "<!doctype html><table><div>éβ</div></table>",
            url.clone(),
            &Default::default(),
        );
        assert_eq!(result.errors.len(), 4);
        let fragment = crate::parse_fragment(QualName::html("colgroup"), "x y\tz", url, &Default::default());
        assert_eq!(fragment.document.text_content(fragment.root), " \t");
        assert_eq!(fragment.errors.len(), 3);
    }

    #[test]
    fn table_modes_report_missing_rows_and_unclosed_cell_and_caption_contents() {
        let url = Url::parse("about:blank").unwrap();
        for (input, expected) in [
            ("<td>x</table>", 1),
            ("<tr><td><button></table>", 1),
            ("<caption><span></caption></table>", 1),
            ("<caption><p></caption></table>", 0),
            ("</body></html></table>", 2),
            ("<table></table>", 1),
        ] {
            let parsed = crate::parse_str(
                &format!("<!doctype html><table>{input}"),
                url.clone(),
                &Default::default(),
            );
            assert_eq!(parsed.errors.len(), expected, "{input}");
        }
    }

    #[test]
    fn foster_text_waits_for_the_whole_run_and_merges_before_the_table() {
        let mut builder = TreeBuilder::new(Document::new(Url::parse("about:blank").unwrap()), Default::default());
        let start = |name: &str| {
            Token::StartTag(Tag {
                name: name.into(),
                ..Default::default()
            })
        };
        for token in [
            start("body"),
            Token::Characters("before".into()),
            start("table"),
            Token::Characters("  ".into()),
            Token::Characters("word".into()),
            start("tbody"),
            Token::Characters("  ".into()),
            Token::Eof,
        ] {
            builder.process(token, Default::default());
        }
        let (doc, errors) = builder.finish();
        assert_eq!(
            errors
                .iter()
                .filter(|e| e.code.name() == "unexpected character in table")
                .count(),
            6
        );
        assert_eq!(
            doc.to_html(doc.body().unwrap()),
            "before  word<table><tbody>  </tbody></table>"
        );
    }

    #[test]
    fn pending_table_text_counts_scalars_including_whitespace() {
        let parse = |input: &str| {
            crate::parse_fragment(
                QualName::html("div"),
                input,
                Url::parse("about:blank").unwrap(),
                &Default::default(),
            )
        };
        // The numeric reference emits one scalar. Both adjacent whitespace
        // characters participate in the same pending run.
        let mixed = parse("<table> &#x1f412;\t<tr><td>x</table>");
        assert_eq!(mixed.errors.len(), 3);
        assert_eq!(mixed.errors_dropped, 0);
        assert_eq!(mixed.document.text_content(mixed.root), " 🐒\tx");
        let spaces = parse("<table> \t<tr><td>x</table>");
        assert!(spaces.errors.is_empty());
    }

    #[test]
    fn template_table_text_after_a_row_uses_the_whole_pending_run() {
        for (suffix, errors) in [(" \n", 0), (" x", 2)] {
            let parsed = crate::parse_str(
                &format!("<!doctype html><template><tr></tr>{suffix}</template>"),
                Url::parse("about:blank").unwrap(),
                &Default::default(),
            );
            assert_eq!(parsed.errors.len(), errors, "{suffix:?}");
            let template = parsed.document.first_child(parsed.document.head().unwrap()).unwrap();
            let content = parsed.document.element(template).unwrap().template_contents.unwrap();
            assert_eq!(parsed.document.text_content(content), suffix);
        }
    }

    #[test]
    fn table_text_budget_keeps_completed_chunks_and_merges_without_a_node() {
        let mut options = TreeBuilderOptions::default();
        options.limits.max_text_bytes = 4;
        options.limits.max_nodes = 6;
        let mut builder = TreeBuilder::new(Document::new(Url::parse("about:blank").unwrap()), options);
        let start = |name: &str| {
            Token::StartTag(Tag {
                name: name.into(),
                ..Default::default()
            })
        };
        for token in [
            start("body"),
            Token::Characters("a".into()),
            start("table"),
            Token::Characters("bc".into()),
            Token::Characters("ef".into()),
        ] {
            builder.process(token, Default::default());
        }
        assert_eq!(builder.limit_reached(), Some(crate::TreeLimit::TextBytes));
        let (doc, _) = builder.finish();
        assert_eq!(doc.len(), 6);
        assert_eq!(doc.to_html(doc.body().unwrap()), "abc<table></table>");
    }

    #[test]
    fn table_text_after_a_flattened_row_stays_in_the_template_at_the_depth_limit() {
        let divs = "<div>".repeat(MAX_TREE_DEPTH - 1);
        let fragment = crate::parse_fragment(
            QualName::html("body"),
            &format!("{divs}<template><tr>text"),
            Url::parse("about:blank").unwrap(),
            &Default::default(),
        );
        let doc = fragment.document;
        let contents = doc
            .descendants(fragment.root)
            .find_map(|id| doc.element(id)?.template_contents)
            .unwrap();
        assert_eq!(doc.to_html(contents), "<tr></tr>text");
        assert_eq!(doc.text_content(fragment.root), "");
    }
}
