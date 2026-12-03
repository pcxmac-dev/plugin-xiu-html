//! CSS Syntax Level 3, section 5: component values, rules and declarations.

use super::tokenizer::{Token, tokenize};

/// Which bracket a simple block was opened with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Brace,
    Bracket,
    Paren,
}

/// A component value: a token, a function with its arguments, or a simple block.
#[derive(Clone, Debug, PartialEq)]
pub enum ComponentValue {
    Token(Token),
    Function {
        name: String,
        args: Vec<ComponentValue>,
    },
    Block {
        kind: BlockKind,
        contents: Vec<ComponentValue>,
    },
}

impl ComponentValue {
    pub fn is_whitespace(&self) -> bool {
        matches!(self, ComponentValue::Token(Token::Whitespace))
    }

    /// The token, if this is one.
    pub fn token(&self) -> Option<&Token> {
        match self {
            ComponentValue::Token(token) => Some(token),
            _ => None,
        }
    }
}

/// A qualified rule (a style rule's selector and block, before either is interpreted).
#[derive(Clone, Debug, PartialEq)]
pub struct QualifiedRule {
    pub prelude: Vec<ComponentValue>,
    pub block: Vec<ComponentValue>,
}

/// An at-rule: its name, its prelude and its block if it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct AtRule {
    pub name: String,
    pub prelude: Vec<ComponentValue>,
    pub block: Option<Vec<ComponentValue>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    Qualified(QualifiedRule),
    At(AtRule),
}

/// A declaration: a property name as written, its value, and whether it was `!important`.
#[derive(Clone, Debug, PartialEq)]
pub struct Declaration {
    pub name: String,
    pub value: Vec<ComponentValue>,
    pub important: bool,
}

/// Parses text into component values.
pub fn parse_component_values(css: &str) -> Vec<ComponentValue> {
    let tokens = tokenize(css);
    let mut iter = tokens.into_iter();
    component_values(&mut iter, None)
}

/// Consumes component values until the end, or until `end` closes the block being read.
fn component_values(tokens: &mut impl Iterator<Item = Token>, end: Option<Token>) -> Vec<ComponentValue> {
    let mut out = Vec::new();
    while let Some(token) = tokens.next() {
        if end.as_ref() == Some(&token) {
            return out;
        }
        out.push(match token {
            Token::LeftBrace => ComponentValue::Block {
                kind: BlockKind::Brace,
                contents: component_values(tokens, Some(Token::RightBrace)),
            },
            Token::LeftBracket => ComponentValue::Block {
                kind: BlockKind::Bracket,
                contents: component_values(tokens, Some(Token::RightBracket)),
            },
            Token::LeftParen => ComponentValue::Block {
                kind: BlockKind::Paren,
                contents: component_values(tokens, Some(Token::RightParen)),
            },
            Token::Function(name) => ComponentValue::Function {
                name,
                args: component_values(tokens, Some(Token::RightParen)),
            },
            token => ComponentValue::Token(token),
        });
    }
    out
}

/// Parses a style sheet into its top-level rules ("parse a stylesheet": `<!--` and `-->`
/// are skipped at the top level; a qualified rule without a block is dropped).
pub fn parse_stylesheet(css: &str) -> Vec<Rule> {
    rules(&parse_component_values(css), true)
}

/// The rules in a list of component values (a style sheet, or an at-rule's block).
pub fn rules(values: &[ComponentValue], top_level: bool) -> Vec<Rule> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < values.len() {
        match &values[i] {
            ComponentValue::Token(Token::Whitespace) => i += 1,
            ComponentValue::Token(Token::Cdo | Token::Cdc) if top_level => i += 1,
            ComponentValue::Token(Token::AtKeyword(name)) => {
                let name = name.clone();
                i += 1;
                let mut prelude = Vec::new();
                let mut block = None;
                while i < values.len() {
                    match &values[i] {
                        ComponentValue::Token(Token::Semicolon) => {
                            i += 1;
                            break;
                        }
                        ComponentValue::Block {
                            kind: BlockKind::Brace,
                            contents,
                        } => {
                            block = Some(contents.clone());
                            i += 1;
                            break;
                        }
                        value => prelude.push(value.clone()),
                    }
                    i += 1;
                }
                out.push(Rule::At(AtRule { name, prelude, block }));
            }
            _ => {
                let mut prelude = Vec::new();
                let mut block = None;
                while i < values.len() {
                    if let ComponentValue::Block {
                        kind: BlockKind::Brace,
                        contents,
                    } = &values[i]
                    {
                        block = Some(contents.clone());
                        i += 1;
                        break;
                    }
                    prelude.push(values[i].clone());
                    i += 1;
                }
                if let Some(block) = block {
                    out.push(Rule::Qualified(QualifiedRule { prelude, block }));
                }
            }
        }
    }
    out
}

/// Parses a declaration list (a `style` attribute's value).
pub fn parse_declaration_list(css: &str) -> Vec<Declaration> {
    declarations(&parse_component_values(css))
}

/// The declarations in a block's contents. Nested rules and at-rules are skipped for now
/// (CSS Nesting comes when a test or a page asks for it).
pub fn declarations(values: &[ComponentValue]) -> Vec<Declaration> {
    values
        .split(|v| matches!(v, ComponentValue::Token(Token::Semicolon)))
        .filter_map(declaration)
        .collect()
}

fn trim(values: &[ComponentValue]) -> &[ComponentValue] {
    let start = values.iter().position(|v| !v.is_whitespace()).unwrap_or(values.len());
    let end = values.iter().rposition(|v| !v.is_whitespace()).map_or(start, |e| e + 1);
    &values[start..end.max(start)]
}

fn declaration(values: &[ComponentValue]) -> Option<Declaration> {
    let values = trim(values);
    let ComponentValue::Token(Token::Ident(name)) = values.first()? else {
        return None;
    };
    let rest = trim(&values[1..]);
    let ComponentValue::Token(Token::Colon) = rest.first()? else {
        return None;
    };
    let mut value = trim(&rest[1..]).to_vec();
    let mut important = false;
    if let Some(ComponentValue::Token(Token::Ident(last))) = value.last()
        && last.eq_ignore_ascii_case("important")
    {
        let before = trim(&value[..value.len() - 1]);
        if let Some(ComponentValue::Token(Token::Delim('!'))) = before.last() {
            important = true;
            let keep = trim(&before[..before.len() - 1]).len();
            value.truncate(keep);
        }
    }
    Some(Declaration {
        name: name.clone(),
        value,
        important,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_and_their_blocks() {
        let rules = parse_stylesheet("<!-- p { color: red } @media screen { a { } } @import 'x.css'; -->");
        assert_eq!(rules.len(), 3);
        let Rule::Qualified(p) = &rules[0] else {
            panic!("a style rule first")
        };
        assert_eq!(
            p.prelude,
            vec![
                ComponentValue::Token(Token::Ident("p".into())),
                ComponentValue::Token(Token::Whitespace)
            ]
        );
        let Rule::At(media) = &rules[1] else {
            panic!("then @media")
        };
        assert_eq!(media.name, "media");
        assert!(media.block.is_some());
        let Rule::At(import) = &rules[2] else {
            panic!("then @import")
        };
        assert!(import.block.is_none());
    }

    #[test]
    fn declarations_and_important() {
        let decls = parse_declaration_list("color: red !important; ; margin:0 auto;bogus;width :1px");
        let names: Vec<&str> = decls.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["color", "margin", "width"]);
        assert!(decls[0].important);
        assert_eq!(decls[0].value, vec![ComponentValue::Token(Token::Ident("red".into()))]);
        assert!(!decls[1].important);
        assert_eq!(decls[1].value.len(), 3);
    }

    #[test]
    fn functions_hold_their_arguments() {
        let values = parse_component_values("rgb(1, 2, 3)");
        let [ComponentValue::Function { name, args }] = values.as_slice() else {
            panic!("one function")
        };
        assert_eq!(name, "rgb");
        assert_eq!(args.len(), 7);
    }
}
