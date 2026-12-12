//! The tokenizer (HTML 13.2.5): characters in, tokens out.
//!
//! The interface is the standard's: [`Token`]s, and [`TokenizerState`] with all of the
//! standard's states, which the tree builder switches between ([`Tokenizer::set_state`]:
//! RCDATA after `<title>`, RAWTEXT after `<style>`, script data after `<script>`, PLAINTEXT
//! after `<plaintext>`).
//!
//! The tokenizer recognizes tags, attributes, comments, DOCTYPEs and character references.
//! The tree builder selects the text states and allows CDATA in foreign content. In the data
//! state U+0000 reaches tree construction, which ignores it in HTML body text and replaces it
//! in foreign text. Script data supports escaped and double-escaped text.

use std::collections::HashSet;

use lhtml_dom::Attribute;

use crate::entities::{match_named, numeric_value};
use crate::errors::{ParseError, ParseErrorCode, ParseErrors, SourcePosition};

/// A DOCTYPE token. An identifier is `None` when the DOCTYPE did not give one, which the
/// quirks-mode choice tells apart from an empty one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DoctypeToken {
    pub name: Option<String>,
    pub public_id: Option<String>,
    pub system_id: Option<String>,
    pub force_quirks: bool,
}

/// A start or end tag: its name in lowercase ASCII, its attributes in source order (the
/// first of any duplicates kept), and whether it ended `/>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub attrs: Vec<Attribute>,
    pub self_closing: bool,
}

impl Tag {
    /// The value of the tag's attribute with this name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.name.local == name)
            .map(|a| a.value.as_str())
    }
}

/// What the tokenizer emits. Character tokens come as runs of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    Doctype(DoctypeToken),
    StartTag(Tag),
    EndTag(Tag),
    Comment(String),
    Characters(String),
    Eof,
}

/// Every state of the standard's tokenizer (13.2.5.1 to 13.2.5.80).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenizerState {
    Data,
    RcData,
    RawText,
    ScriptData,
    PlainText,
    TagOpen,
    EndTagOpen,
    TagName,
    RcDataLessThanSign,
    RcDataEndTagOpen,
    RcDataEndTagName,
    RawTextLessThanSign,
    RawTextEndTagOpen,
    RawTextEndTagName,
    ScriptDataLessThanSign,
    ScriptDataEndTagOpen,
    ScriptDataEndTagName,
    ScriptDataEscapeStart,
    ScriptDataEscapeStartDash,
    ScriptDataEscaped,
    ScriptDataEscapedDash,
    ScriptDataEscapedDashDash,
    ScriptDataEscapedLessThanSign,
    ScriptDataEscapedEndTagOpen,
    ScriptDataEscapedEndTagName,
    ScriptDataDoubleEscapeStart,
    ScriptDataDoubleEscaped,
    ScriptDataDoubleEscapedDash,
    ScriptDataDoubleEscapedDashDash,
    ScriptDataDoubleEscapedLessThanSign,
    ScriptDataDoubleEscapeEnd,
    BeforeAttributeName,
    AttributeName,
    AfterAttributeName,
    BeforeAttributeValue,
    AttributeValueDoubleQuoted,
    AttributeValueSingleQuoted,
    AttributeValueUnquoted,
    AfterAttributeValueQuoted,
    SelfClosingStartTag,
    BogusComment,
    MarkupDeclarationOpen,
    CommentStart,
    CommentStartDash,
    Comment,
    CommentLessThanSign,
    CommentLessThanSignBang,
    CommentLessThanSignBangDash,
    CommentLessThanSignBangDashDash,
    CommentEndDash,
    CommentEnd,
    CommentEndBang,
    Doctype,
    BeforeDoctypeName,
    DoctypeName,
    AfterDoctypeName,
    AfterDoctypePublicKeyword,
    BeforeDoctypePublicIdentifier,
    DoctypePublicIdentifierDoubleQuoted,
    DoctypePublicIdentifierSingleQuoted,
    AfterDoctypePublicIdentifier,
    BetweenDoctypePublicAndSystemIdentifiers,
    AfterDoctypeSystemKeyword,
    BeforeDoctypeSystemIdentifier,
    DoctypeSystemIdentifierDoubleQuoted,
    DoctypeSystemIdentifierSingleQuoted,
    AfterDoctypeSystemIdentifier,
    BogusDoctype,
    CdataSection,
    CdataSectionBracket,
    CdataSectionEnd,
    CharacterReference,
    NamedCharacterReference,
    AmbiguousAmpersand,
    NumericCharacterReference,
    HexadecimalCharacterReferenceStart,
    DecimalCharacterReferenceStart,
    HexadecimalCharacterReference,
    DecimalCharacterReference,
    NumericCharacterReferenceEnd,
}

/// What a `<` turned out to start.
enum Markup {
    Token(Token),
    /// Not markup after all: the characters are text.
    Text(&'static str),
    /// Nothing to emit (`</>`).
    Skip,
}

#[cfg(not(test))]
type AttributeNames = HashSet<String>;
#[cfg(test)]
type AttributeNames = HashSet<tests::CountedName, std::hash::BuildHasherDefault<std::hash::DefaultHasher>>;

struct TagAttributes {
    names: AttributeNames,
    longest_name: usize,
    bytes_left: usize,
}

fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{c}' | ' ')
}

fn is_noncharacter(c: u32) -> bool {
    (0xfdd0..=0xfdef).contains(&c) || c & 0xffff >= 0xfffe
}

fn is_non_whitespace_control(c: u32) -> bool {
    matches!(c, 0x01..=0x08 | 0x0b | 0x0e..=0x1f | 0x7f..=0x9f)
}

/// The tokenizer over preprocessed input (newlines already normalized).
#[derive(Clone, Debug)]
pub struct Tokenizer {
    input: Vec<char>,
    pos: usize,
    reported_input_error_at: Option<usize>,
    line: u32,
    column: u32,
    state: TokenizerState,
    last_start_tag: Option<String>,
    pub(crate) errors: ParseErrors,
    /// Whether `<![CDATA[` starts a CDATA section: the adjusted current node is not an
    /// HTML element (13.2.5.42).
    cdata_allowed: bool,
}

impl Tokenizer {
    pub fn new(input: &str) -> Tokenizer {
        Tokenizer {
            input: input.chars().collect(),
            pos: 0,
            reported_input_error_at: None,
            line: 1,
            column: 1,
            state: TokenizerState::Data,
            last_start_tag: None,
            errors: ParseErrors::default(),
            cdata_allowed: false,
        }
    }

    /// The tree builder's hook for the markup declaration open state: whether there is an
    /// adjusted current node and it is not an element in the HTML namespace. Set before each
    /// token ([`crate::tree_builder::TreeBuilder::adjusted_current_node_is_foreign`]).
    pub fn set_cdata_allowed(&mut self, allowed: bool) {
        self.cdata_allowed = allowed;
    }

    pub fn state(&self) -> TokenizerState {
        self.state
    }

    /// Switches state, as the tree builder does after `<title>`, `<style>`, `<script>`,
    /// `<plaintext>` and the like.
    pub fn set_state(&mut self, state: TokenizerState) {
        self.state = state;
    }

    /// Initialize the appropriate-end-tag check when tokenization begins in a text state.
    /// The name is the lowercase name of a previously emitted start tag.
    pub fn set_last_start_tag(&mut self, name: Option<&str>) {
        self.last_start_tag = name.map(str::to_owned);
    }

    /// Where the next character is.
    pub fn position(&self) -> SourcePosition {
        SourcePosition {
            line: self.line,
            column: self.column,
        }
    }

    /// The parse errors found so far, handed over.
    pub fn take_errors(&mut self) -> Vec<ParseError> {
        std::mem::take(&mut self.errors.kept)
    }

    /// The next token; [`Token::Eof`] at the end, and again after it.
    pub fn next_token(&mut self) -> Token {
        self.next_token_with_attribute_budget(usize::MAX)
            .expect("unlimited attribute budget")
    }

    /// As in `next_token`, stopping within a tag if its attributes exceed the
    /// tree builder's remaining UTF-8 byte budget. A partial tag is never emitted.
    pub(crate) fn next_token_with_attribute_budget(&mut self, remaining: usize) -> Option<Token> {
        let token = match self.state {
            TokenizerState::PlainText => Some(self.plaintext()),
            TokenizerState::CdataSection => match self.cdata_section() {
                Some(token) => Some(token),
                None => self.data(remaining),
            },
            TokenizerState::RcData => self.raw_text(true, remaining),
            TokenizerState::RawText => self.raw_text(false, remaining),
            TokenizerState::ScriptData
            | TokenizerState::ScriptDataEscaped
            | TokenizerState::ScriptDataEscapedDash
            | TokenizerState::ScriptDataEscapedDashDash
            | TokenizerState::ScriptDataDoubleEscaped
            | TokenizerState::ScriptDataDoubleEscapedDash
            | TokenizerState::ScriptDataDoubleEscapedDashDash => self.script_data(remaining),
            _ => self.data(remaining),
        }?;
        if let Token::StartTag(tag) = &token {
            self.last_start_tag = Some(tag.name.clone());
        }
        Some(token)
    }

    // ---- reading the input ----

    fn peek(&self, offset: usize) -> Option<char> {
        self.input.get(self.pos + offset).copied()
    }

    /// Report preprocessing errors when the state first reads a character, including a
    /// character that will be reconsumed. Lookahead alone does not consume input.
    fn read_input(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        let code = if is_non_whitespace_control(c as u32) {
            ParseErrorCode::ControlCharacterInInputStream
        } else if c as u32 >= 0xfdd0 && is_noncharacter(c as u32) {
            ParseErrorCode::NoncharacterInInputStream
        } else {
            return Some(c);
        };
        if self.reported_input_error_at != Some(self.pos) {
            self.error(code);
            self.reported_input_error_at = Some(self.pos);
        }
        Some(c)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.read_input()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }

    /// Consume a character in a state that diagnoses and replaces nulls.
    fn bump_replacing_null(&mut self) -> Option<char> {
        if self.peek(0) == Some('\0') {
            self.error(ParseErrorCode::UnexpectedNullCharacter);
            self.bump();
            Some('\u{fffd}')
        } else {
            self.bump()
        }
    }

    fn bump_n(&mut self, n: usize) {
        for _ in 0..n {
            self.bump();
        }
    }

    fn lookahead(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| self.peek(i) == Some(c))
    }

    fn lookahead_ignore_case(&self, s: &str) -> bool {
        s.chars()
            .enumerate()
            .all(|(i, c)| self.peek(i).is_some_and(|p| p.eq_ignore_ascii_case(&c)))
    }

    fn skip_spaces(&mut self) {
        while self.peek(0).is_some_and(is_space) {
            self.bump();
        }
    }

    fn error(&mut self, code: ParseErrorCode) {
        let position = self.position();
        self.errors.record(position, || code);
    }

    /// The state diagnoses this character before reconsuming it in another state.
    fn error_on_current_input(&mut self, code: ParseErrorCode) {
        self.read_input();
        self.error(code);
    }

    // ---- the states ----

    fn data(&mut self, remaining: usize) -> Option<Token> {
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            match c {
                // the text before markup is returned first, the markup not yet read: the
                // tree builder's answer to the text (the CDATA hook) applies to what follows
                // (a `<` that cannot start markup is text, and stays in the run)
                '<' if !text.is_empty()
                    && self
                        .peek(1)
                        .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '!' | '/' | '?')) =>
                {
                    return Some(Token::Characters(text));
                }
                '<' => match self.markup(remaining)? {
                    Markup::Token(token) => return Some(token),
                    Markup::Text(chars) => text.push_str(chars),
                    Markup::Skip => {}
                },
                '&' => {
                    self.bump();
                    self.text_reference(&mut text);
                }
                '\0' => {
                    // emitted as it is: the tree builder drops it in HTML content and makes
                    // it U+FFFD in foreign content
                    self.error(ParseErrorCode::UnexpectedNullCharacter);
                    text.push('\0');
                    self.bump();
                }
                c => {
                    text.push(c);
                    self.bump();
                }
            }
        }
        Some(if text.is_empty() {
            Token::Eof
        } else {
            Token::Characters(text)
        })
    }

    fn plaintext(&mut self) -> Token {
        let mut text = String::new();
        while let Some(c) = self.bump_replacing_null() {
            text.push(c);
        }
        if text.is_empty() {
            Token::Eof
        } else {
            Token::Characters(text)
        }
    }

    /// RCDATA and RAWTEXT: text up to the appropriate end tag (the last start
    /// tag's name), which is then tokenized in the data state.
    fn raw_text(&mut self, character_references: bool, remaining: usize) -> Option<Token> {
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            if c == '<' && self.at_appropriate_end_tag() {
                self.state = TokenizerState::Data;
                break;
            }
            if c == '&' && character_references {
                self.bump();
                self.text_reference(&mut text);
            } else {
                text.push(self.bump_replacing_null().expect("peeked text character"));
            }
        }
        if !text.is_empty() {
            Some(Token::Characters(text))
        } else if self.state == TokenizerState::Data {
            self.data(remaining)
        } else {
            Some(Token::Eof)
        }
    }

    /// Script data, including comment-like escapes (HTML 13.2.5.4, 13.2.5.15-32).
    /// A delimited `<script` in escaped text starts a double escape. Its closing
    /// `</script` is still text, even when it looks like the appropriate end tag.
    fn script_data(&mut self, remaining: usize) -> Option<Token> {
        use TokenizerState::{
            ScriptData, ScriptDataDoubleEscaped as Double, ScriptDataDoubleEscapedDash as DoubleDash,
            ScriptDataDoubleEscapedDashDash as DoubleDashDash, ScriptDataEscaped as Escaped,
            ScriptDataEscapedDash as EscapedDash, ScriptDataEscapedDashDash as EscapedDashDash,
        };
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            let double = matches!(self.state, Double | DoubleDash | DoubleDashDash);
            if c == '<' && !double && self.at_appropriate_end_tag() {
                self.state = TokenizerState::Data;
                return if text.is_empty() {
                    self.data(remaining)
                } else {
                    Some(Token::Characters(text))
                };
            }
            if self.state == ScriptData && c == '<' && self.lookahead("<!--") {
                self.bump_n(4);
                text.push_str("<!--");
                self.state = EscapedDashDash;
                continue;
            }
            if self.state != ScriptData && c == '<' {
                let marker = if double { "</script" } else { "<script" };
                if self.lookahead_ignore_case(marker)
                    && self
                        .peek(marker.len())
                        .is_some_and(|d| is_space(d) || matches!(d, '/' | '>'))
                {
                    // Emit the spelling and delimiter unchanged.
                    text.extend(&self.input[self.pos..=self.pos + marker.len()]);
                    self.bump_n(marker.len() + 1);
                    self.state = if double { Escaped } else { Double };
                    continue;
                }
            }
            self.state = match (self.state, c) {
                (ScriptData, _) | (EscapedDashDash | DoubleDashDash, '>') => ScriptData,
                (Escaped, '-') => EscapedDash,
                (EscapedDash | EscapedDashDash, '-') => EscapedDashDash,
                (Double, '-') => DoubleDash,
                (DoubleDash | DoubleDashDash, '-') => DoubleDashDash,
                _ if double => Double,
                _ => Escaped,
            };
            if c == '\0' {
                self.error(ParseErrorCode::UnexpectedNullCharacter);
                text.push('\u{fffd}');
            } else {
                text.push(c);
            }
            self.bump();
        }
        if self.state != ScriptData {
            self.error(ParseErrorCode::EofInScriptHtmlCommentLikeText);
            self.state = ScriptData;
        }
        Some(if text.is_empty() {
            Token::Eof
        } else {
            Token::Characters(text)
        })
    }

    fn at_appropriate_end_tag(&self) -> bool {
        let Some(name) = &self.last_start_tag else {
            return false;
        };
        if !(self.peek(0) == Some('<') && self.peek(1) == Some('/')) {
            return false;
        }
        // The end tag name states accumulate only ASCII letters in the candidate.
        // The tree builder normally selects a letter-only name, but the public
        // tokenizer can enter one of these states after any start tag.
        let mut offset = 2;
        for c in name.bytes() {
            if !c.is_ascii_alphabetic() || !self.peek(offset).is_some_and(|p| p.eq_ignore_ascii_case(&(c as char))) {
                return false;
            }
            offset += 1;
        }
        self.peek(offset).is_some_and(|c| is_space(c) || c == '/' || c == '>')
    }

    /// At a `<`: a tag, a comment, a DOCTYPE, or text.
    fn markup(&mut self, remaining: usize) -> Option<Markup> {
        Some(match self.peek(1) {
            Some('!') => {
                self.bump_n(2);
                self.markup_declaration().map_or(Markup::Skip, Markup::Token)
            }
            Some('/') => {
                self.bump_n(2);
                match self.peek(0) {
                    Some(c) if c.is_ascii_alphabetic() => Markup::Token(self.tag(true, remaining)?),
                    Some('>') => {
                        self.error(ParseErrorCode::MissingEndTagName);
                        self.bump();
                        Markup::Skip
                    }
                    None => {
                        self.error(ParseErrorCode::EofBeforeTagName);
                        Markup::Text("</")
                    }
                    Some(_) => {
                        self.error_on_current_input(ParseErrorCode::InvalidFirstCharacterOfTagName);
                        Markup::Token(self.bogus_comment(""))
                    }
                }
            }
            Some(c) if c.is_ascii_alphabetic() => {
                self.bump();
                Markup::Token(self.tag(false, remaining)?)
            }
            Some('?') => {
                self.bump();
                self.error(ParseErrorCode::UnexpectedQuestionMarkInsteadOfTagName);
                Markup::Token(self.bogus_comment(""))
            }
            None => {
                self.bump();
                self.error(ParseErrorCode::EofBeforeTagName);
                Markup::Text("<")
            }
            Some(_) => {
                self.bump();
                self.error_on_current_input(ParseErrorCode::InvalidFirstCharacterOfTagName);
                Markup::Text("<")
            }
        })
    }

    /// A start or end tag, from its name's first character.
    fn tag(&mut self, end: bool, remaining: usize) -> Option<Token> {
        let mut tag = Tag::default();
        let mut attributes = TagAttributes {
            names: AttributeNames::default(),
            longest_name: 0,
            bytes_left: remaining,
        };
        while let Some(c) = self.peek(0) {
            if is_space(c) || c == '/' || c == '>' {
                break;
            }
            let c = self.bump_replacing_null().expect("peeked tag name character");
            tag.name.push(c.to_ascii_lowercase());
        }
        loop {
            self.skip_spaces();
            match self.peek(0) {
                None => {
                    self.error(ParseErrorCode::EofInTag);
                    return Some(Token::Eof);
                }
                Some('>') => break,
                Some('/') => {
                    self.bump();
                    if self.peek(0) == Some('>') {
                        tag.self_closing = true;
                        break;
                    }
                    if self.peek(0).is_some() {
                        self.error_on_current_input(ParseErrorCode::UnexpectedSolidusInTag);
                    }
                }
                Some(_) => self.attribute(&mut tag.attrs, &mut attributes)?,
            }
        }
        if end {
            if !tag.attrs.is_empty() {
                self.error(ParseErrorCode::EndTagWithAttributes);
                tag.attrs.clear();
            }
            if tag.self_closing {
                self.error(ParseErrorCode::EndTagWithTrailingSolidus);
            }
        }
        self.bump(); // The '>' that triggered tag emission.
        Some(if end { Token::EndTag(tag) } else { Token::StartTag(tag) })
    }

    /// One attribute: its name, then `=` and a quoted or unquoted value if there is one.
    fn attribute(&mut self, attrs: &mut Vec<Attribute>, tag: &mut TagAttributes) -> Option<()> {
        // A duplicate costs no bytes, even if the first spelling used up the budget.
        // Beyond the longest stored name a candidate can only be a new attribute.
        let name_limit = tag.bytes_left.max(tag.longest_name);
        if name_limit == 0 {
            return None;
        }
        let mut name = String::new();
        if self.peek(0) == Some('=') {
            self.error(ParseErrorCode::UnexpectedEqualsSignBeforeAttributeName);
            self.bump();
            name.push('=');
        }
        while let Some(c) = self.peek(0) {
            if is_space(c) || c == '/' || c == '>' || c == '=' {
                break;
            }
            if matches!(c, '"' | '\'' | '<') {
                self.error(ParseErrorCode::UnexpectedCharacterInAttributeName);
            }
            let c = self.bump_replacing_null().expect("peeked attribute name character");
            if c.len_utf8() > name_limit - name.len() {
                return None;
            }
            name.push(c.to_ascii_lowercase());
        }
        // The attribute name state checks for a duplicate upon leaving the state.
        // A discarded attribute's value is still tokenized and may report later errors.
        let duplicate = !tag.names.insert(name.as_str().into());
        if duplicate {
            self.error(ParseErrorCode::DuplicateAttribute);
        } else {
            tag.bytes_left = tag.bytes_left.checked_sub(name.len())?;
            tag.longest_name = tag.longest_name.max(name.len());
        }
        self.skip_spaces();
        let mut value = String::new();
        let mut append = |c: char| {
            if !duplicate {
                tag.bytes_left = tag.bytes_left.checked_sub(c.len_utf8())?;
                value.push(c);
            }
            Some(())
        };
        if self.peek(0) == Some('=') {
            self.bump();
            self.skip_spaces();
            match self.peek(0) {
                Some(q @ ('"' | '\'')) => {
                    self.bump();
                    loop {
                        match self.bump_replacing_null() {
                            // The enclosing tag consumes EOF and reports the unfinished tag.
                            None => break,
                            Some(c) if c == q => {
                                if self.peek(0).is_some_and(|c| !is_space(c) && !matches!(c, '/' | '>')) {
                                    self.error_on_current_input(ParseErrorCode::MissingWhitespaceBetweenAttributes);
                                }
                                break;
                            }
                            Some('&') => self.character_reference(true, &mut append)?,
                            Some(c) => append(c)?,
                        }
                    }
                }
                Some('>') => self.error(ParseErrorCode::MissingAttributeValue),
                _ => {
                    while let Some(c) = self.peek(0) {
                        if is_space(c) || c == '>' {
                            break;
                        }
                        if c == '&' {
                            self.bump();
                            self.character_reference(true, &mut append)?;
                        } else {
                            if matches!(c, '"' | '\'' | '<' | '=' | '`') {
                                self.error(ParseErrorCode::UnexpectedCharacterInUnquotedAttributeValue);
                            }
                            append(self.bump_replacing_null().expect("peeked attribute value character"))?;
                        }
                    }
                }
            }
        }
        if !duplicate {
            attrs.push(Attribute::new(name, value));
        }
        Some(())
    }

    /// After `<!`: a comment, a DOCTYPE, or a bogus comment.
    fn markup_declaration(&mut self) -> Option<Token> {
        if self.lookahead("--") {
            self.bump_n(2);
            return Some(self.comment());
        }
        if self.lookahead_ignore_case("doctype") {
            self.bump_n(7);
            return Some(self.doctype());
        }
        if self.lookahead("[CDATA[") {
            self.bump_n("[CDATA".len());
            if self.cdata_allowed {
                self.bump();
                return self.cdata_section();
            }
            self.error(ParseErrorCode::CdataInHtmlContent);
            self.bump();
            return Some(self.bogus_comment("[CDATA["));
        }
        self.error_on_current_input(ParseErrorCode::IncorrectlyOpenedComment);
        Some(self.bogus_comment(""))
    }

    /// A CDATA section's contents, up to `]]>`, as text (U+0000 included, as the standard
    /// emits it).
    fn cdata_section(&mut self) -> Option<Token> {
        let mut text = String::new();
        loop {
            if self.lookahead("]]>") {
                self.bump_n(3);
                break;
            }
            match self.bump() {
                Some(c) => text.push(c),
                None => {
                    self.error(ParseErrorCode::EofInCdata);
                    break;
                }
            }
        }
        self.state = TokenizerState::Data;
        (!text.is_empty()).then_some(Token::Characters(text))
    }

    fn comment(&mut self) -> Token {
        if self.lookahead("->") {
            self.bump();
        }
        if self.peek(0) == Some('>') {
            self.error(ParseErrorCode::AbruptClosingOfEmptyComment);
            self.bump();
            return Token::Comment(String::new());
        }
        use TokenizerState::{Comment, CommentEnd, CommentEndBang, CommentEndDash};
        let mut state = Comment;
        let mut text = String::new();
        while let Some(c) = self.peek(0) {
            match (state, c) {
                (Comment, '<') if self.lookahead("<!--") => {
                    self.bump_n(4);
                    text.push_str("<!");
                    if self.peek(0).is_some_and(|c| c != '>') {
                        self.error_on_current_input(ParseErrorCode::NestedComment);
                    }
                    state = CommentEnd;
                    continue;
                }
                (Comment, '-') => state = CommentEndDash,
                (Comment, '\0') => {
                    self.error(ParseErrorCode::UnexpectedNullCharacter);
                    text.push('\u{fffd}');
                }
                (Comment, _) => text.push(c),
                (CommentEndDash, '-') => state = CommentEnd,
                (CommentEnd, '-') => text.push('-'),
                (CommentEnd, '!') => state = CommentEndBang,
                (CommentEnd | CommentEndBang, '>') => {
                    if state == CommentEndBang {
                        self.error(ParseErrorCode::IncorrectlyClosedComment);
                    }
                    self.bump();
                    return Token::Comment(text);
                }
                _ => {
                    // Pending delimiters are appended only when they turn out to be text.
                    // Reconsume this character, including a new dash following "--!".
                    text.push_str(match state {
                        CommentEndDash => "-",
                        CommentEnd => "--",
                        _ => "--!",
                    });
                    state = Comment;
                    continue;
                }
            }
            self.bump();
        }
        self.error(ParseErrorCode::EofInComment);
        Token::Comment(text)
    }

    fn bogus_comment(&mut self, prefix: &str) -> Token {
        let mut text = String::from(prefix);
        while let Some(c) = self.bump_replacing_null() {
            match c {
                '>' => break,
                c => text.push(c),
            }
        }
        Token::Comment(text)
    }

    /// After `<!DOCTYPE`: the name, followed by optional public and system identifiers.
    fn doctype(&mut self) -> Token {
        let mut d = DoctypeToken::default();
        if self.peek(0).is_some_and(|c| !is_space(c) && c != '>') {
            self.error_on_current_input(ParseErrorCode::MissingWhitespaceBeforeDoctypeName);
        }
        self.skip_spaces();
        if self.peek(0) == Some('>') {
            self.error(ParseErrorCode::MissingDoctypeName);
            self.bump();
            d.force_quirks = true;
            return Token::Doctype(d);
        }
        let mut name = String::new();
        while let Some(c) = self.peek(0) {
            if is_space(c) || c == '>' {
                break;
            }
            if c == '\0' {
                self.error(ParseErrorCode::UnexpectedNullCharacter);
                name.push('\u{fffd}');
            } else {
                name.push(c.to_ascii_lowercase());
            }
            self.bump();
        }
        if !name.is_empty() {
            d.name = Some(name);
        }
        self.skip_spaces();
        if self.doctype_end(&mut d) {
            return Token::Doctype(d);
        }
        let public = self.lookahead_ignore_case("public");
        if !public && !self.lookahead_ignore_case("system") {
            self.error_on_current_input(ParseErrorCode::InvalidCharacterSequenceAfterDoctypeName);
            d.force_quirks = true;
            self.bogus_doctype();
            return Token::Doctype(d);
        }
        self.bump_n(6); // Both keywords have six letters.
        if matches!(self.peek(0), Some('"' | '\'')) {
            self.error(if public {
                ParseErrorCode::MissingWhitespaceAfterDoctypePublicKeyword
            } else {
                ParseErrorCode::MissingWhitespaceAfterDoctypeSystemKeyword
            });
        }
        self.skip_spaces();
        if !self.doctype_identifier(&mut d, public) {
            return Token::Doctype(d);
        }
        if public {
            let separated = self.peek(0).is_some_and(is_space);
            self.skip_spaces();
            if self.doctype_end(&mut d) {
                return Token::Doctype(d);
            }
            if !separated && matches!(self.peek(0), Some('"' | '\'')) {
                self.error(ParseErrorCode::MissingWhitespaceBetweenDoctypePublicAndSystemIdentifiers);
            }
            if !self.doctype_identifier(&mut d, false) {
                return Token::Doctype(d);
            }
        }
        self.skip_spaces();
        if !self.doctype_end(&mut d) {
            // A bogus tail *after* a complete system identifier preserves the quirks flag.
            self.error_on_current_input(ParseErrorCode::UnexpectedCharacterAfterDoctypeSystemIdentifier);
            self.bogus_doctype();
        }
        Token::Doctype(d)
    }

    /// A normal end to a DOCTYPE state, or the EOF error outside the bogus state.
    fn doctype_end(&mut self, d: &mut DoctypeToken) -> bool {
        match self.peek(0) {
            Some('>') => {
                self.bump();
                true
            }
            None => {
                self.error(ParseErrorCode::EofInDoctype);
                d.force_quirks = true;
                true
            }
            Some(_) => false,
        }
    }

    /// Read one quoted identifier. On failure finish the token before returning.
    fn doctype_identifier(&mut self, d: &mut DoctypeToken, public: bool) -> bool {
        let Some(quote @ ('"' | '\'')) = self.peek(0) else {
            d.force_quirks = true;
            match self.peek(0) {
                None => self.error(ParseErrorCode::EofInDoctype),
                Some('>') => {
                    self.error(if public {
                        ParseErrorCode::MissingDoctypePublicIdentifier
                    } else {
                        ParseErrorCode::MissingDoctypeSystemIdentifier
                    });
                    self.bump();
                }
                Some(_) => {
                    self.error_on_current_input(if public {
                        ParseErrorCode::MissingQuoteBeforeDoctypePublicIdentifier
                    } else {
                        ParseErrorCode::MissingQuoteBeforeDoctypeSystemIdentifier
                    });
                    self.bogus_doctype();
                }
            }
            return false;
        };
        self.bump();
        let id = if public { &mut d.public_id } else { &mut d.system_id }.insert(String::new());
        while let Some(c) = self.peek(0) {
            if c == quote {
                self.bump();
                return true;
            }
            if c == '>' {
                self.error(if public {
                    ParseErrorCode::AbruptDoctypePublicIdentifier
                } else {
                    ParseErrorCode::AbruptDoctypeSystemIdentifier
                });
                self.bump();
                d.force_quirks = true;
                return false;
            }
            if c == '\0' {
                self.error(ParseErrorCode::UnexpectedNullCharacter);
                id.push('\u{fffd}');
            } else {
                id.push(c);
            }
            self.bump();
        }
        self.error(ParseErrorCode::EofInDoctype);
        d.force_quirks = true;
        false
    }

    fn bogus_doctype(&mut self) {
        while let Some(c) = self.peek(0) {
            if c == '\0' {
                self.error(ParseErrorCode::UnexpectedNullCharacter);
            }
            self.bump();
            if c == '>' {
                break;
            }
        }
    }

    fn text_reference(&mut self, out: &mut String) {
        self.character_reference(false, |c| {
            out.push(c);
            Some(())
        })
        .expect("unlimited text output");
    }

    /// After `&`: emit the reference, or its original spelling. The attribute sink
    /// can stop even in the middle of an unknown name in the ambiguous ampersand state.
    fn character_reference(&mut self, in_attribute: bool, mut emit: impl FnMut(char) -> Option<()>) -> Option<()> {
        match self.peek(0) {
            Some('#') => {
                self.bump();
                let hex = matches!(self.peek(0), Some('x' | 'X'));
                let prefix = if hex { self.bump() } else { None };
                let radix = if hex { 16 } else { 10 };
                let mut number: u32 = 0;
                let mut digits = 0;
                while let Some(d) = self.peek(0).and_then(|c| c.to_digit(radix)) {
                    self.bump();
                    number = number.saturating_mul(radix).saturating_add(d).min(0x11_0000);
                    digits += 1;
                }
                if digits == 0 {
                    self.error_on_current_input(ParseErrorCode::AbsenceOfDigitsInNumericCharacterReference);
                    emit('&')?;
                    emit('#')?;
                    if let Some(x) = prefix {
                        emit(x)?;
                    }
                    return Some(());
                }
                if self.peek(0) == Some(';') {
                    self.bump();
                } else {
                    self.error_on_current_input(ParseErrorCode::MissingSemicolonAfterCharacterReference);
                }
                match number {
                    0 => self.error(ParseErrorCode::NullCharacterReference),
                    0x11_0000.. => self.error(ParseErrorCode::CharacterReferenceOutsideUnicodeRange),
                    0xd800..=0xdfff => self.error(ParseErrorCode::SurrogateCharacterReference),
                    n if is_noncharacter(n) => self.error(ParseErrorCode::NoncharacterCharacterReference),
                    n if n == 0x0d || is_non_whitespace_control(n) => {
                        self.error(ParseErrorCode::ControlCharacterReference)
                    }
                    _ => {}
                }
                emit(numeric_value(number))?;
            }
            Some(c) if c.is_ascii_alphanumeric() => {
                let rest = &self.input[self.pos..];
                match match_named(rest) {
                    Some(m) => {
                        let next = rest.get(m.len).copied();
                        if in_attribute && !m.semicolon && next.is_some_and(|n| n == '=' || n.is_ascii_alphanumeric()) {
                            // historical: left as written inside an attribute value
                            return emit('&');
                        }
                        self.bump_n(m.len);
                        if !m.semicolon {
                            self.error(ParseErrorCode::MissingSemicolonAfterCharacterReference);
                        }
                        for c in m.value.chars() {
                            emit(c)?;
                        }
                    }
                    None => {
                        emit('&')?;
                        // Ambiguous ampersand state: emit the name as it is consumed.
                        // A following semicolon gets the diagnostic at its own position.
                        while let Some(c) = self.peek(0).filter(char::is_ascii_alphanumeric) {
                            self.bump();
                            emit(c)?;
                        }
                        if self.peek(0) == Some(';') {
                            self.error(ParseErrorCode::UnknownNamedCharacterReference);
                        }
                    }
                }
            }
            _ => emit('&')?,
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::hash::{Hash, Hasher};

    // Count the operations actually performed by the index, including rehashes and
    // collision comparisons. A fixed hash seed makes the work bound reproducible.
    thread_local! { static NAME_OPERATIONS: Cell<usize> = const { Cell::new(0) }; }
    #[derive(Eq)]
    pub(super) struct CountedName(String);

    impl From<&str> for CountedName {
        fn from(name: &str) -> Self {
            Self(name.to_owned())
        }
    }

    impl Hash for CountedName {
        fn hash<H: Hasher>(&self, state: &mut H) {
            NAME_OPERATIONS.set(NAME_OPERATIONS.get() + 1);
            self.0.hash(state);
        }
    }

    impl PartialEq for CountedName {
        fn eq(&self, other: &Self) -> bool {
            NAME_OPERATIONS.set(NAME_OPERATIONS.get() + 1);
            self.0 == other.0
        }
    }

    #[test]
    fn distinct_attribute_names_take_linear_work() {
        for count in [64, 128, 256] {
            let mut html = String::from("<div");
            for i in 0..count {
                use std::fmt::Write;
                write!(&mut html, " a{i:03}=v").unwrap();
            }
            html.push('>');
            NAME_OPERATIONS.set(0);
            let Token::StartTag(tag) = Tokenizer::new(&html).next_token() else {
                panic!("expected div");
            };
            assert_eq!(tag.attrs.len(), count);
            let work = NAME_OPERATIONS.get();
            assert!(
                (count..8 * count).contains(&work),
                "{count} names needed {work} operations"
            );
        }
    }

    #[test]
    fn attribute_budget_stops_at_the_first_excess_byte() {
        for (html, budget, suffix) in [
            ("<i abcdef='v'>", 2, "def='v'>"),
            ("<i a='abcdef'>", 3, "def'>"),
            ("<i a=&unknown;>", 3, "known;>"),
            ("<i a=&#x100;more>", 2, "more>"),
            ("<i a='&acE;more'>", 4, "more'>"),
        ] {
            let mut t = Tokenizer::new(html);
            assert_eq!(t.next_token_with_attribute_budget(budget), None, "{html}");
            assert_eq!(t.input[t.pos..].iter().collect::<String>(), suffix);
        }

        let mut t = Tokenizer::new("<i A='&amp;' a='&unknown;' a=unused>");
        assert_eq!(t.next_token_with_attribute_budget(2), Some(start("i", &[("a", "&")])));
        assert!(
            t.take_errors()
                .iter()
                .any(|e| e.code == ParseErrorCode::UnknownNamedCharacterReference)
        );
    }

    fn tokens(input: &str) -> Vec<Token> {
        let mut t = Tokenizer::new(input);
        let mut out = Vec::new();
        loop {
            let token = t.next_token();
            if token == Token::Eof {
                return out;
            }
            out.push(token);
        }
    }

    fn start(name: &str, attrs: &[(&str, &str)]) -> Token {
        Token::StartTag(Tag {
            name: name.into(),
            attrs: attrs.iter().map(|(n, v)| Attribute::new(*n, *v)).collect(),
            self_closing: false,
        })
    }

    fn end(name: &str) -> Token {
        Token::EndTag(Tag {
            name: name.into(),
            ..Tag::default()
        })
    }

    #[test]
    fn tags_attributes_and_text() {
        assert_eq!(
            tokens("<P CLASS=a id='b' hidden>Hi</p>"),
            vec![
                start("p", &[("class", "a"), ("id", "b"), ("hidden", "")]),
                Token::Characters("Hi".into()),
                end("p"),
            ]
        );
    }

    #[test]
    fn unfinished_tags_report_a_single_eof() {
        for input in ["<pane/", "<pane title='x", "<pane data=\""] {
            let mut t = Tokenizer::new(input);
            assert_eq!(t.next_token(), Token::Eof);
            assert_eq!(
                t.take_errors().iter().map(|e| &e.code).collect::<Vec<_>>(),
                [&ParseErrorCode::EofInTag]
            );
        }
    }

    #[test]
    fn state_errors_identify_the_current_input_character() {
        use ParseErrorCode::*;
        for (input, expected) in [
            ("<?x>", vec![(UnexpectedQuestionMarkInsteadOfTagName, 2)]),
            ("<!--->", vec![(AbruptClosingOfEmptyComment, 6)]),
            ("<![CDATA[x]]>", vec![(CdataInHtmlContent, 9)]),
            (
                "</x 'a=q` />",
                vec![
                    (UnexpectedCharacterInAttributeName, 5),
                    (UnexpectedCharacterInUnquotedAttributeValue, 9),
                    (EndTagWithAttributes, 12),
                    (EndTagWithTrailingSolidus, 12),
                ],
            ),
        ] {
            let mut tokenizer = Tokenizer::new(&format!("first\n{input}"));
            while tokenizer.next_token() != Token::Eof {}
            let actual: Vec<_> = tokenizer
                .take_errors()
                .into_iter()
                .map(|e| (e.code, e.position))
                .collect();
            let expected: Vec<_> = expected
                .into_iter()
                .map(|(code, column)| (code, SourcePosition { line: 2, column }))
                .collect();
            assert_eq!(actual, expected, "{input}");
        }

        for state in [TokenizerState::RcData, TokenizerState::RawText] {
            let mut tokenizer = Tokenizer::new("first\n\u{1f642}\0");
            tokenizer.set_state(state);
            assert_eq!(
                tokenizer.next_token(),
                Token::Characters("first\n\u{1f642}\u{fffd}".into())
            );
            assert_eq!(
                tokenizer.take_errors()[0].position,
                SourcePosition { line: 2, column: 2 }
            );
        }
    }

    #[test]
    fn reports_adjacent_attributes_after_a_quoted_value() {
        let mut t = Tokenizer::new("<p a='b'c=\"d\"e>");
        assert_eq!(t.next_token(), start("p", &[("a", "b"), ("c", "d"), ("e", "")]));
        let errors = t.take_errors();
        assert_eq!(errors.len(), 2);
        assert!(
            errors
                .iter()
                .all(|e| e.code == ParseErrorCode::MissingWhitespaceBetweenAttributes)
        );
    }

    #[test]
    fn replaces_and_reports_nulls_in_names_values_and_bogus_comments() {
        let mut t = Tokenizer::new("<a\0 \0=\0 x='\0'><?\0>");
        assert_eq!(
            t.next_token(),
            start("a\u{fffd}", &[("\u{fffd}", "\u{fffd}"), ("x", "\u{fffd}")])
        );
        assert_eq!(t.next_token(), Token::Comment("?\u{fffd}".into()));
        assert_eq!(
            t.take_errors()
                .iter()
                .filter(|e| e.code == ParseErrorCode::UnexpectedNullCharacter)
                .count(),
            5
        );

        let mut t = Tokenizer::new("a\0b");
        t.set_state(TokenizerState::PlainText);
        assert_eq!(t.next_token(), Token::Characters("a\u{fffd}b".into()));
        assert_eq!(t.take_errors()[0].position.column, 2);
    }

    #[test]
    fn input_diagnostics_preserve_controls_and_noncharacters_in_all_states() {
        let mut t = Tokenizer::new("<p a='\u{b}'>\u{1fffe}&#65;\u{c}");
        assert_eq!(t.next_token(), start("p", &[("a", "\u{b}")]));
        assert_eq!(t.next_token(), Token::Characters("\u{1fffe}A\u{c}".into()));
        let errors = t.take_errors();
        assert_eq!(
            errors.iter().map(|e| &e.code).collect::<Vec<_>>(),
            [
                &ParseErrorCode::ControlCharacterInInputStream,
                &ParseErrorCode::NoncharacterInInputStream
            ]
        );
        assert_eq!(errors[0].position.column, 7);
    }

    #[test]
    fn preprocessing_precedes_state_errors_on_the_same_character() {
        use ParseErrorCode::*;
        for (input, stream, state) in [
            ("<\u{1}>", ControlCharacterInInputStream, InvalidFirstCharacterOfTagName),
            (
                "</\u{7f}>",
                ControlCharacterInInputStream,
                InvalidFirstCharacterOfTagName,
            ),
            (
                "<!DOCTYPE x PUBLIC \u{1fffe}>",
                NoncharacterInInputStream,
                MissingQuoteBeforeDoctypePublicIdentifier,
            ),
            (
                "<p x=''\u{b}>",
                ControlCharacterInInputStream,
                MissingWhitespaceBetweenAttributes,
            ),
            (
                "&#\u{1}",
                ControlCharacterInInputStream,
                AbsenceOfDigitsInNumericCharacterReference,
            ),
        ] {
            let mut t = Tokenizer::new(input);
            while t.next_token() != Token::Eof {}
            let errors = t.take_errors();
            assert_eq!(errors.len(), 2, "{input:?}");
            assert_eq!((&errors[0].code, &errors[1].code), (&stream, &state));
            assert_eq!(errors[0].position, errors[1].position);
        }
    }

    #[test]
    fn lookahead_preserves_the_order_of_tag_and_reference_errors() {
        use ParseErrorCode::*;
        let mut t = Tokenizer::new("</x a a/>\u{b}&amp\u{7f}&#0;\u{1}");
        assert!(matches!(t.next_token(), Token::EndTag(_)));
        assert_eq!(
            t.take_errors().into_iter().map(|e| e.code).collect::<Vec<_>>(),
            [DuplicateAttribute, EndTagWithAttributes, EndTagWithTrailingSolidus]
        );

        assert_eq!(t.next_token(), Token::Characters("\u{b}&\u{7f}\u{fffd}\u{1}".into()));
        assert_eq!(
            t.take_errors().into_iter().map(|e| e.code).collect::<Vec<_>>(),
            [
                ControlCharacterInInputStream,
                MissingSemicolonAfterCharacterReference,
                ControlCharacterInInputStream,
                NullCharacterReference,
                ControlCharacterInInputStream,
            ]
        );
    }

    #[test]
    fn self_closing_and_duplicates() {
        let mut t = Tokenizer::new("<br/><a x=1 x=2>");
        assert_eq!(
            t.next_token(),
            Token::StartTag(Tag {
                name: "br".into(),
                attrs: vec![],
                self_closing: true
            })
        );
        assert_eq!(t.next_token(), start("a", &[("x", "1")]));
        assert_eq!(t.take_errors()[0].code, ParseErrorCode::DuplicateAttribute);
    }

    #[test]
    fn duplicate_attribute_is_reported_before_tokenizing_its_value() {
        let mut t = Tokenizer::new("<x a=keep\nA ='\0'>");
        assert_eq!(t.next_token(), start("x", &[("a", "keep")]));
        let errors = t.take_errors();
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].code, ParseErrorCode::DuplicateAttribute);
        assert_eq!(errors[0].position, SourcePosition { line: 2, column: 2 });
        assert_eq!(errors[1].code, ParseErrorCode::UnexpectedNullCharacter);
        assert_eq!(errors[1].position, SourcePosition { line: 2, column: 5 });
    }

    #[test]
    fn comments_and_doctypes() {
        assert_eq!(
            tokens("<!-- a -- b --><!DOCTYPE html><!doctype HTML PUBLIC \"p\" 's'>"),
            vec![
                Token::Comment(" a -- b ".into()),
                Token::Doctype(DoctypeToken {
                    name: Some("html".into()),
                    ..DoctypeToken::default()
                }),
                Token::Doctype(DoctypeToken {
                    name: Some("html".into()),
                    public_id: Some("p".into()),
                    system_id: Some("s".into()),
                    force_quirks: false,
                }),
            ]
        );
        assert_eq!(tokens("<!-->"), vec![Token::Comment(String::new())]);
        assert_eq!(tokens("<?xml x?>"), vec![Token::Comment("?xml x?".into())]);
    }

    #[test]
    fn bogus_doctype_tail_preserves_a_completed_system_identifier() {
        for tail in [" tail", " 1 2 3>"] {
            let mut t = Tokenizer::new(&format!("<!DOCTYPE a SYSTEM 'system'{tail}"));
            let Token::Doctype(d) = t.next_token() else {
                panic!("expected DOCTYPE")
            };
            assert_eq!(d.system_id.as_deref(), Some("system"));
            assert!(!d.force_quirks);
            assert_eq!(
                t.take_errors().iter().map(|e| &e.code).collect::<Vec<_>>(),
                [&ParseErrorCode::UnexpectedCharacterAfterDoctypeSystemIdentifier]
            );
        }
        let mut t = Tokenizer::new("<!DOCTYPE a PUBLIC'one'\"two\">");
        let Token::Doctype(d) = t.next_token() else {
            panic!("expected DOCTYPE")
        };
        assert_eq!(
            (d.public_id.as_deref(), d.system_id.as_deref()),
            (Some("one"), Some("two"))
        );
        assert_eq!(t.take_errors().len(), 2);
    }

    #[test]
    fn comment_holds_delimiters_until_the_next_character() {
        for input in ["<!--park-", "<!--park--", "<!--park--!"] {
            let mut t = Tokenizer::new(input);
            assert_eq!(t.next_token(), Token::Comment("park".into()));
            assert_eq!(t.take_errors()[0].code, ParseErrorCode::EofInComment);
        }
        let mut t = Tokenizer::new("<!--a<!--b--!>");
        assert_eq!(t.next_token(), Token::Comment("a<!--b".into()));
        assert_eq!(
            t.take_errors().iter().map(|e| &e.code).collect::<Vec<_>>(),
            [
                &ParseErrorCode::NestedComment,
                &ParseErrorCode::IncorrectlyClosedComment
            ]
        );
    }

    #[test]
    fn character_references() {
        assert_eq!(
            tokens("&amp;&lt;&#65;&#x42;&eacute&nope; &"),
            vec![Token::Characters("&<AB\u{e9}&nope; &".into())]
        );
        // in an attribute, a legacy name followed by '=' stays as written
        assert_eq!(
            tokens("<a href=\"?a=1&copy=2\">"),
            vec![start("a", &[("href", "?a=1&copy=2")])]
        );
    }

    #[test]
    fn unknown_reference_is_diagnosed_at_its_semicolon() {
        let long_name = "q".repeat(2048);
        let mut t = Tokenizer::new(&format!("<p v='&{long_name};'>&unlisted;"));
        assert_eq!(t.next_token(), start("p", &[("v", &format!("&{long_name};"))]));
        assert_eq!(t.next_token(), Token::Characters("&unlisted;".into()));
        let errors = t.take_errors();
        assert_eq!(errors.len(), 2);
        assert!(
            errors
                .iter()
                .all(|e| e.code == ParseErrorCode::UnknownNamedCharacterReference)
        );
        assert_eq!(errors[0].position.column, 8 + long_name.len() as u32);
        assert_eq!(errors[1].position.column, 20 + long_name.len() as u32);
    }

    #[test]
    fn numeric_reference_diagnostics_precede_legacy_remapping() {
        let mut t = Tokenizer::new("&#x80;&#13;&#x10ffff;&#9;");
        assert_eq!(t.next_token(), Token::Characters("\u{20ac}\r\u{10ffff}\t".into()));
        assert_eq!(
            t.take_errors().iter().map(|e| &e.code).collect::<Vec<_>>(),
            [
                &ParseErrorCode::ControlCharacterReference,
                &ParseErrorCode::ControlCharacterReference,
                &ParseErrorCode::NoncharacterCharacterReference
            ]
        );
    }

    #[test]
    fn raw_end_tag_candidates_only_accumulate_ascii_letters() {
        for state in [
            TokenizerState::ScriptData,
            TokenizerState::RawText,
            TokenizerState::RcData,
        ] {
            let mut t = Tokenizer::new("<v2></v2>");
            assert_eq!(t.next_token(), start("v2", &[]));
            t.set_state(state);
            assert_eq!(t.next_token(), Token::Characters("</v2>".into()));
            assert_eq!(t.next_token(), Token::Eof);
        }
    }

    #[test]
    fn script_double_escape_emits_the_inner_end_tag_verbatim() {
        let mut t = Tokenizer::new("<script><!--<ScRiPt/inner</sCRIPT>outer</script><p>");
        assert_eq!(t.next_token(), start("script", &[]));
        t.set_state(TokenizerState::ScriptData);
        assert_eq!(
            t.next_token(),
            Token::Characters("<!--<ScRiPt/inner</sCRIPT>outer".into())
        );
        assert_eq!(t.next_token(), end("script"));
        assert_eq!(t.next_token(), start("p", &[]));
        assert!(t.take_errors().is_empty());
    }

    #[test]
    fn script_escape_reports_eof_once_and_closes_on_dash_dash_greater_than() {
        for (input, errors) in [("<!--", 1), ("<!--<script ", 1), ("<!-->", 0), ("<!--<script>-->", 0)] {
            let mut t = Tokenizer::new(input);
            t.set_state(TokenizerState::ScriptData);
            assert_eq!(t.next_token(), Token::Characters(input.into()));
            assert_eq!(t.next_token(), Token::Eof);
            assert_eq!(t.take_errors().len(), errors);
        }
    }

    #[test]
    fn raw_text_runs_to_its_end_tag() {
        let mut t = Tokenizer::new("<style>a</b> { }</STYLE>x");
        assert_eq!(t.next_token(), start("style", &[]));
        t.set_state(TokenizerState::RawText);
        assert_eq!(t.next_token(), Token::Characters("a</b> { }".into()));
        assert_eq!(t.next_token(), end("style"));
        assert_eq!(t.next_token(), Token::Characters("x".into()));
    }

    #[test]
    fn cdata_preserves_text_and_resumes_data_on_the_first_delimiter() {
        let mut t = Tokenizer::new("a&copy;\0]]]>&amp;");
        t.set_state(TokenizerState::CdataSection);
        assert_eq!(t.next_token(), Token::Characters("a&copy;\0]".into()));
        assert_eq!(t.next_token(), Token::Characters("&".into()));
        assert!(t.take_errors().is_empty());

        let mut t = Tokenizer::new("]]");
        t.set_state(TokenizerState::CdataSection);
        assert_eq!(t.next_token(), Token::Characters("]]".into()));
        assert_eq!(t.next_token(), Token::Eof);
        assert_eq!(t.take_errors()[0].code, ParseErrorCode::EofInCdata);
    }

    #[test]
    fn consecutive_empty_foreign_cdata_sections_emit_no_tokens() {
        let mut t = Tokenizer::new(&format!("{}x", "<![CDATA[]]>".repeat(4096)));
        t.set_cdata_allowed(true);
        assert_eq!(t.next_token(), Token::Characters("x".into()));
        assert_eq!(t.next_token(), Token::Eof);
        assert!(t.take_errors().is_empty());
    }

    #[test]
    fn a_lone_less_than_sign_is_text() {
        assert_eq!(tokens("a < b"), vec![Token::Characters("a < b".into())]);
        // the text before markup comes before the markup is read: `</>` (nothing) parts it
        assert_eq!(
            tokens("x</>y"),
            vec![Token::Characters("x".into()), Token::Characters("y".into())]
        );
    }
}
