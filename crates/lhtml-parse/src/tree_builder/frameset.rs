use super::*;
use InsertionMode::{AfterAfterFrameset, AfterFrameset, InFrameset};

impl TreeBuilder {
    pub(super) fn frameset_in_body(&mut self, tag: Tag) {
        self.error("frameset in body");
        if self.frameset_ok
            && let Some(&body) = self.open.get(1)
            && self.doc.is_html_element(body, "body")
            && self.can_fit(1, attribute_bytes(&tag.attrs))
        {
            self.doc.detach(body);
            self.open.truncate(1, &self.doc);
            self.insert_html(tag);
            self.mode = InFrameset;
        }
    }

    pub(super) fn frameset_mode(&mut self, token: Token, switch: &mut Option<TokenizerState>) -> Step {
        match token {
            Token::Characters(mut text) => {
                // The tokenizer can coalesce whitespace and ignored characters into one token.
                text.retain(|c| {
                    if is_space(c) {
                        true
                    } else {
                        self.error("non-whitespace character in or after frameset");
                        false
                    }
                });
                self.insert_text(&text);
            }
            Token::Comment(text) => {
                let parent = (self.mode == AfterAfterFrameset).then_some(NodeId::DOCUMENT);
                self.insert_comment(text, parent);
            }
            Token::Doctype(_) => self.error("unexpected DOCTYPE"),
            Token::StartTag(tag) if tag.name == "html" => return self.in_body(Token::StartTag(tag), switch),
            Token::StartTag(tag) if tag.name == "noframes" => return self.in_head(Token::StartTag(tag), switch),
            Token::StartTag(tag) if self.mode == InFrameset && tag.name == "frameset" => {
                self.insert_html(tag);
            }
            Token::StartTag(tag) if self.mode == InFrameset && tag.name == "frame" => self.insert_void(tag),
            Token::EndTag(tag) if self.mode == InFrameset && tag.name == "frameset" => {
                if self.current_is(&["html"]) {
                    self.error("frameset end tag without a frameset");
                } else {
                    self.open.pop(&self.doc);
                    if self.context.is_none() && !self.current_is(&["frameset"]) {
                        self.mode = AfterFrameset;
                    }
                }
            }
            Token::EndTag(tag) if self.mode == AfterFrameset && tag.name == "html" => {
                self.mode = AfterAfterFrameset;
            }
            Token::Eof => {
                if self.mode == InFrameset && !self.current_is(&["html"]) {
                    self.error("end of file in frameset");
                }
            }
            _ => self.error("unexpected tag in or after frameset"),
        }
        Step::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParseOptions, parse_fragment, parse_str};

    #[test]
    fn nested_framesets_keep_frames_whitespace_and_trailing_comments() {
        let html = "<!doctype html><p><input type=hidden><frameset><frameset><frame></frameset>a b</frameset><!--outer--></html><!--last-->";
        let parsed = parse_str(html, "about:blank".parse().unwrap(), &ParseOptions::default());
        assert_eq!(
            parsed.document.dump(),
            "| <!DOCTYPE html>\n| <html>\n|   <head>\n|   <frameset>\n|     <frameset>\n|       <frame>\n|     \" \"\n|   <!-- outer -->\n| <!-- last -->\n"
        );
        assert_eq!(parsed.errors.len(), 3);
    }

    #[test]
    fn nonspace_foreign_text_keeps_the_body_and_fragment_end_tag_keeps_the_root() {
        let url: url::Url = "about:blank".parse().unwrap();
        let opts = ParseOptions::default();
        let parsed = parse_str("<!doctype html><svg>x</svg><frameset>", url.clone(), &opts);
        assert!(!parsed.document.dump().contains("<frameset>"));
        let fragment = parse_fragment(QualName::html("frameset"), "</frameset><frame>", url, &opts);
        assert_eq!(fragment.document.dump_children(fragment.root), "| <frame>\n");
        assert_eq!(fragment.errors.len(), 1);
    }
}
