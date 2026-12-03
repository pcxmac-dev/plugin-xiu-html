//! Presentational hints: old presentational markup (`bgcolor`, `<font>`, `align`, `width`
//! and `height` attributes, body margins) turned into CSS declarations, as the HTML
//! standard's Rendering section maps them, so that everything draws through one cascade
//! (D13). The hook is a trait, so Standardized HTML's translation can turn them off.

use lhtml_dom::{Document, Element, Namespace, NodeId};

use crate::properties::{FontFamily, FontSize, GenericFamily, PropertyDeclaration, TextAlign};
use crate::values::{Color, Length, LengthPercentage, LengthPercentageOrAuto, Rgba, hex_color, named_color};

/// The hook for presentational hints.
pub trait PresentationalHints: Send + Sync {
    /// Appends the declarations `element`'s attributes ask for. The cascade applies them at
    /// the author level with specificity zero, before every author style sheet (CSS Cascade
    /// 4, 6.1.3).
    fn hints(&self, doc: &Document, element: NodeId, out: &mut Vec<PropertyDeclaration>);
}

/// No hints at all.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoHints;

impl PresentationalHints for NoHints {
    fn hints(&self, _doc: &Document, _element: NodeId, _out: &mut Vec<PropertyDeclaration>) {}
}

/// The HTML standard's mapping (15.3 and 15.4), for the properties the registry has.
#[derive(Clone, Copy, Debug, Default)]
pub struct HtmlPresentationalHints;

impl PresentationalHints for HtmlPresentationalHints {
    fn hints(&self, doc: &Document, element: NodeId, out: &mut Vec<PropertyDeclaration>) {
        use PropertyDeclaration as D;
        let Some(e) = doc.element(element) else {
            return;
        };
        if e.name.ns != Namespace::Html {
            return;
        }
        let local = e.name.local.as_str();
        if matches!(
            local,
            "body" | "table" | "thead" | "tbody" | "tfoot" | "tr" | "td" | "th" | "marquee"
        ) && let Some(color) = e.attr("bgcolor").and_then(parse_legacy_color)
        {
            out.push(D::BackgroundColor(Color::Rgba(color)));
        }
        match local {
            "body" => body_hints(e, out),
            "font" => font_hints(e, out),
            _ => {}
        }
        if matches!(
            local,
            "div"
                | "p"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "caption"
                | "thead"
                | "tbody"
                | "tfoot"
                | "tr"
                | "td"
                | "th"
                | "legend"
        ) && let Some(align) = e.attr("align")
        {
            let align = match align.trim().to_ascii_lowercase().as_str() {
                "left" => Some(TextAlign::Left),
                "right" => Some(TextAlign::Right),
                "center" | "middle" => Some(TextAlign::Center),
                "justify" => Some(TextAlign::Justify),
                _ => None,
            };
            if let Some(align) = align {
                out.push(D::TextAlign(align));
            }
        }
        if matches!(
            local,
            "img" | "table" | "td" | "th" | "col" | "iframe" | "embed" | "object" | "video" | "canvas" | "hr"
        ) {
            if let Some(width) = e.attr("width").and_then(parse_dimension) {
                out.push(D::Width(LengthPercentageOrAuto::LengthPercentage(width)));
            }
            if local != "hr"
                && let Some(height) = e.attr("height").and_then(parse_dimension)
            {
                out.push(D::Height(LengthPercentageOrAuto::LengthPercentage(height)));
            }
        }
        if matches!(local, "img" | "embed" | "object" | "iframe" | "video") {
            let margin = |attr: &str| {
                e.attr(attr)
                    .and_then(parse_dimension)
                    .map(LengthPercentageOrAuto::LengthPercentage)
            };
            if let Some(h) = margin("hspace") {
                out.extend([D::MarginLeft(h), D::MarginRight(h)]);
            }
            if let Some(v) = margin("vspace") {
                out.extend([D::MarginTop(v), D::MarginBottom(v)]);
            }
        }
    }
}

fn body_hints(body: &Element, out: &mut Vec<PropertyDeclaration>) {
    use PropertyDeclaration as D;
    if let Some(color) = body.attr("text").and_then(parse_legacy_color) {
        out.push(D::Color(Color::Rgba(color)));
    }
    // 15.3.2: the body's margins from its old attributes, the first one present winning
    let margin = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| body.attr(n).and_then(parse_dimension))
            .map(LengthPercentageOrAuto::LengthPercentage)
    };
    if let Some(m) = margin(&["marginheight", "topmargin"]) {
        out.push(D::MarginTop(m));
    }
    if let Some(m) = margin(&["marginheight", "bottommargin"]) {
        out.push(D::MarginBottom(m));
    }
    if let Some(m) = margin(&["marginwidth", "leftmargin"]) {
        out.push(D::MarginLeft(m));
    }
    if let Some(m) = margin(&["marginwidth", "rightmargin"]) {
        out.push(D::MarginRight(m));
    }
}

fn font_hints(font: &Element, out: &mut Vec<PropertyDeclaration>) {
    use PropertyDeclaration as D;
    if let Some(color) = font.attr("color").and_then(parse_legacy_color) {
        out.push(D::Color(Color::Rgba(color)));
    }
    if let Some(face) = font.attr("face") {
        let families: Vec<FontFamily> = face
            .split(',')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(|f| match f.to_ascii_lowercase().as_str() {
                "serif" => FontFamily::Generic(GenericFamily::Serif),
                "sans-serif" => FontFamily::Generic(GenericFamily::SansSerif),
                "monospace" => FontFamily::Generic(GenericFamily::Monospace),
                _ => FontFamily::Named(f.to_string()),
            })
            .collect();
        if !families.is_empty() {
            out.push(D::FontFamily(families));
        }
    }
    if let Some(size) = font.attr("size").and_then(parse_legacy_font_size) {
        out.push(D::FontSize(size));
    }
}

/// HTML's "rules for parsing a legacy colour value" (2.3.6): what `bgcolor="chucknorris"`
/// means, as browsers have always read it.
pub fn parse_legacy_color(input: &str) -> Option<Rgba> {
    let input = input.trim_matches(|c: char| c.is_ascii_whitespace());
    if input.is_empty() || input.eq_ignore_ascii_case("transparent") {
        return None;
    }
    if let Some(color) = named_color(input) {
        return Some(color);
    }
    if input.len() == 4
        && let Some(hex) = input.strip_prefix('#')
        && let Some(color) = hex_color(hex)
    {
        return Some(color);
    }
    // code points beyond the BMP count as "00"
    let mut text: String = input
        .chars()
        .map(|c| {
            if (c as u32) > 0xffff {
                "00".to_string()
            } else {
                c.to_string()
            }
        })
        .collect();
    if text.chars().count() > 128 {
        text = text.chars().take(128).collect();
    }
    if let Some(rest) = text.strip_prefix('#') {
        text = rest.to_string();
    }
    let mut digits: Vec<char> = text
        .chars()
        .map(|c| if c.is_ascii_hexdigit() { c } else { '0' })
        .collect();
    while digits.is_empty() || !digits.len().is_multiple_of(3) {
        digits.push('0');
    }
    let length = digits.len() / 3;
    let mut parts: Vec<Vec<char>> = digits.chunks(length).map(<[char]>::to_vec).collect();
    if length > 8 {
        for part in &mut parts {
            part.drain(..length - 8);
        }
    }
    while parts[0].len() > 2 && parts.iter().all(|p| p[0] == '0') {
        for part in &mut parts {
            part.remove(0);
        }
    }
    for part in &mut parts {
        part.truncate(2);
    }
    let channel = |p: &Vec<char>| u8::from_str_radix(&p.iter().collect::<String>(), 16).ok();
    Some(Rgba::new(
        channel(&parts[0])?,
        channel(&parts[1])?,
        channel(&parts[2])?,
        255,
    ))
}

/// HTML's "rules for parsing dimension values" (2.3.4.4): `50%` or `120` (px).
pub fn parse_dimension(input: &str) -> Option<LengthPercentage> {
    let input = input.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let digits = input.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let mut end = digits;
    let rest = &input[digits..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let more = fraction.chars().take_while(char::is_ascii_digit).count();
        if more > 0 {
            end += 1 + more;
        }
    }
    let value: f32 = input[..end].parse().ok()?;
    if input[end..].starts_with('%') {
        Some(LengthPercentage::Percentage(value / 100.0))
    } else {
        Some(LengthPercentage::Length(Length::px(value)))
    }
}

/// HTML's "rules for parsing a legacy font size" (`<font size="+1">`), as the absolute-size
/// keyword it maps to (15.3.4).
pub fn parse_legacy_font_size(input: &str) -> Option<FontSize> {
    let input = input.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let (sign, rest) = match input.chars().next()? {
        '+' => (1, &input[1..]),
        '-' => (-1, &input[1..]),
        _ => (0, input),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let value: i64 = digits.parse().ok()?;
    let size = match sign {
        1 => 3 + value,
        -1 => 3 - value,
        _ => value,
    }
    .clamp(1, 7);
    let factor = match size {
        1 => 3.0 / 4.0,
        2 => 8.0 / 9.0,
        3 => 1.0,
        4 => 6.0 / 5.0,
        5 => 3.0 / 2.0,
        6 => 2.0,
        _ => 3.0,
    };
    Some(FontSize::Keyword(factor))
}

#[cfg(test)]
mod tests {
    use lhtml_dom::{Attribute, QualName};
    use url::Url;

    use super::*;

    #[test]
    fn legacy_colours_read_as_browsers_read_them() {
        assert_eq!(parse_legacy_color("red"), Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(parse_legacy_color("#0f0"), Some(Rgba::new(0, 255, 0, 255)));
        assert_eq!(parse_legacy_color("ff0000"), Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(parse_legacy_color("chucknorris"), Some(Rgba::new(0xc0, 0, 0, 255)));
        assert_eq!(parse_legacy_color("transparent"), None);
        assert_eq!(parse_legacy_color(""), None);
    }

    #[test]
    fn dimensions_and_font_sizes() {
        assert_eq!(
            parse_dimension(" 120px"),
            Some(LengthPercentage::Length(Length::px(120.0)))
        );
        assert_eq!(parse_dimension("50%"), Some(LengthPercentage::Percentage(0.5)));
        assert_eq!(parse_dimension("1.5"), Some(LengthPercentage::Length(Length::px(1.5))));
        assert_eq!(parse_dimension("x"), None);
        assert_eq!(parse_legacy_font_size("+1"), Some(FontSize::Keyword(6.0 / 5.0)));
        assert_eq!(parse_legacy_font_size("7"), Some(FontSize::Keyword(3.0)));
        assert_eq!(parse_legacy_font_size("-9"), Some(FontSize::Keyword(3.0 / 4.0)));
    }

    #[test]
    fn old_markup_becomes_declarations() {
        let mut doc = Document::new(Url::parse("file:///t.html").unwrap());
        let font = doc.create_element(
            QualName::html("font"),
            vec![Attribute::new("color", "blue"), Attribute::new("size", "5")],
        );
        let mut out = Vec::new();
        HtmlPresentationalHints.hints(&doc, font, &mut out);
        assert_eq!(
            out,
            vec![
                PropertyDeclaration::Color(Color::Rgba(Rgba::new(0, 0, 255, 255))),
                PropertyDeclaration::FontSize(FontSize::Keyword(1.5)),
            ]
        );
        let td = doc.create_element(
            QualName::html("td"),
            vec![Attribute::new("bgcolor", "#ffffff"), Attribute::new("align", "center")],
        );
        out.clear();
        HtmlPresentationalHints.hints(&doc, td, &mut out);
        assert_eq!(out.len(), 2);
    }
}
