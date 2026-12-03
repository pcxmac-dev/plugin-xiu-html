//! Media queries: the parts pages use most (Media Queries 4): media types, `not`, `only`,
//! `and`, commas, `min-`/`max-` and range forms of width and height, `orientation` and
//! `prefers-color-scheme`. A query the engine cannot read is false, as the standard says.

use crate::syntax::{BlockKind, ComponentValue, Token};
use crate::values::LengthUnit;

/// The user's colour scheme preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    #[default]
    Light,
    Dark,
}

/// What media queries are evaluated against: the viewport (in CSS px) and preferences.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaContext {
    pub width: f32,
    pub height: f32,
    pub color_scheme: ColorScheme,
    /// Device pixels per CSS pixel (Xiu's scale factor).
    pub device_pixel_ratio: f32,
}

impl MediaContext {
    /// A screen of this size in CSS px, light scheme, scale 1.
    pub fn screen(width: f32, height: f32) -> MediaContext {
        MediaContext {
            width,
            height,
            color_scheme: ColorScheme::Light,
            device_pixel_ratio: 1.0,
        }
    }
}

/// Whether a media query list (an `@media` prelude, or a `media` attribute's value)
/// matches. An empty list matches.
pub fn evaluate(prelude: &[ComponentValue], cx: &MediaContext) -> bool {
    let significant: Vec<&ComponentValue> = prelude.iter().filter(|v| !v.is_whitespace()).collect();
    if significant.is_empty() {
        return true;
    }
    significant
        .split(|v| matches!(v, ComponentValue::Token(Token::Comma)))
        .any(|query| query_matches(query, cx).unwrap_or(false))
}

fn query_matches(query: &[&ComponentValue], cx: &MediaContext) -> Option<bool> {
    let ident = |v: &ComponentValue| match v {
        ComponentValue::Token(Token::Ident(name)) => Some(name.to_ascii_lowercase()),
        _ => None,
    };
    let mut i = 0;
    let mut negate = false;
    if let Some(first) = query.first().and_then(|v| ident(v)) {
        if first == "not" {
            negate = true;
            i += 1;
        } else if first == "only" {
            i += 1;
        }
    }
    let mut result = true;
    let mut expect_condition = false;
    if let Some(media_type) = query.get(i).and_then(|v| ident(v)) {
        result = match media_type.as_str() {
            "all" | "screen" => true,
            "print" => false,
            _ => false,
        };
        i += 1;
        if i < query.len() {
            if ident(query[i])? != "and" {
                return None;
            }
            i += 1;
            expect_condition = true;
        }
    }
    while i < query.len() {
        let ComponentValue::Block {
            kind: BlockKind::Paren,
            contents,
        } = query[i]
        else {
            return None;
        };
        result &= feature_matches(contents, cx)?;
        expect_condition = false;
        i += 1;
        if i < query.len() {
            if ident(query[i])? != "and" {
                return None;
            }
            i += 1;
            expect_condition = true;
        }
    }
    if expect_condition {
        return None;
    }
    Some(result != negate)
}

/// A length in a media feature, in CSS px (`em` and `rem` are the initial font size).
fn length(v: &Token) -> Option<f32> {
    match v {
        Token::Number { value, .. } if *value == 0.0 => Some(0.0),
        Token::Dimension { value, unit, .. } => {
            let value = *value as f32;
            Some(match LengthUnit::from_name(unit)? {
                LengthUnit::Px => value,
                LengthUnit::Em | LengthUnit::Rem => value * 16.0,
                LengthUnit::In => value * 96.0,
                LengthUnit::Cm => value * 96.0 / 2.54,
                LengthUnit::Mm => value * 96.0 / 25.4,
                LengthUnit::Pt => value * 96.0 / 72.0,
                LengthUnit::Pc => value * 16.0,
                _ => return None,
            })
        }
        _ => None,
    }
}

fn feature_matches(contents: &[ComponentValue], cx: &MediaContext) -> Option<bool> {
    let tokens: Vec<&Token> = contents
        .iter()
        .filter(|v| !v.is_whitespace())
        .map(ComponentValue::token)
        .collect::<Option<_>>()?;
    let size = |name: &str| match name {
        "width" => Some(cx.width),
        "height" => Some(cx.height),
        _ => None,
    };
    match tokens.as_slice() {
        [Token::Ident(name)] => Some(match name.to_ascii_lowercase().as_str() {
            "width" => cx.width > 0.0,
            "height" => cx.height > 0.0,
            "color" => true,
            _ => false,
        }),
        [Token::Ident(name), Token::Colon, value] => {
            let name = name.to_ascii_lowercase();
            if let Some(feature) = name.strip_prefix("min-").and_then(size) {
                return Some(feature >= length(value)?);
            }
            if let Some(feature) = name.strip_prefix("max-").and_then(size) {
                return Some(feature <= length(value)?);
            }
            if let Some(feature) = size(&name) {
                return Some(feature == length(value)?);
            }
            let Token::Ident(value) = value else {
                return None;
            };
            let value = value.to_ascii_lowercase();
            match name.as_str() {
                "orientation" => Some(match value.as_str() {
                    "portrait" => cx.height >= cx.width,
                    "landscape" => cx.width > cx.height,
                    _ => return None,
                }),
                "prefers-color-scheme" => Some(match value.as_str() {
                    "light" => cx.color_scheme == ColorScheme::Light,
                    "dark" => cx.color_scheme == ColorScheme::Dark,
                    _ => return None,
                }),
                _ => None,
            }
        }
        // the range form: (width >= 600px) and (600px <= width)
        [a, ops @ .., b] if !ops.is_empty() && ops.len() <= 2 => {
            let op: String = ops
                .iter()
                .map(|t| match t {
                    Token::Delim(c) => Some(*c),
                    _ => None,
                })
                .collect::<Option<_>>()?;
            let (feature, value, op) = match (a, b) {
                (Token::Ident(name), value) => (size(&name.to_ascii_lowercase())?, length(value)?, op),
                (value, Token::Ident(name)) => {
                    let flipped = match op.as_str() {
                        "<" => ">",
                        "<=" => ">=",
                        ">" => "<",
                        ">=" => "<=",
                        other => other,
                    };
                    (size(&name.to_ascii_lowercase())?, length(value)?, flipped.to_string())
                }
                _ => return None,
            };
            Some(match op.as_str() {
                "<" => feature < value,
                "<=" => feature <= value,
                ">" => feature > value,
                ">=" => feature >= value,
                "=" => feature == value,
                _ => return None,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse_component_values;

    fn query(css: &str, width: f32) -> bool {
        evaluate(&parse_component_values(css), &MediaContext::screen(width, 600.0))
    }

    #[test]
    fn types_and_widths() {
        assert!(query("", 800.0));
        assert!(query("screen", 800.0));
        assert!(!query("print", 800.0));
        assert!(query("not print", 800.0));
        assert!(query("(max-width: 1100px)", 800.0));
        assert!(!query("(max-width: 700px)", 800.0));
        assert!(query("screen and (min-width: 700px) and (max-width: 1100px)", 800.0));
        assert!(query("print, (min-width: 50em)", 800.0));
        assert!(!query("print, (min-width: 51em)", 800.0));
    }

    #[test]
    fn ranges_and_preferences() {
        assert!(query("(width >= 600px)", 800.0));
        assert!(query("(600px < width)", 800.0));
        assert!(!query("(width < 600px)", 800.0));
        assert!(query("(orientation: landscape)", 800.0));
        assert!(query("(prefers-color-scheme: light)", 800.0));
        assert!(!query("(hover: hover)", 800.0));
        assert!(!query("screen and", 800.0));
    }
}
