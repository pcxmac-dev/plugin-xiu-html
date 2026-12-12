//! Eligibility for the recorded XHTML-as-HTML mode. WPT uses an XML parser
//! (tools/manifest/sourcefile.py:186–205). Our engine accepts text/html only.

use lhtml_dom::{Document, NodeId, is_void_element};
use lhtml_parse::{EncodingDecision, EncodingSniffer, EncodingSource, ParseOptions, WhatwgSniffer, parse_document};
use url::Url;

#[derive(Debug)]
pub struct Prepared {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub mode: &'static str,
    pub document: Document,
}

pub fn prepare(path: &str, bytes: &[u8], url: &Url) -> Result<Prepared, String> {
    if path
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("xht") || ext.eq_ignore_ascii_case("xhtml"))
    {
        prepare_xht(bytes, url).map_err(|reason| format!("unsupported:xhtml-needs-xml-parser:{reason}"))
    } else {
        Ok(Prepared {
            bytes: bytes.to_vec(),
            media_type: "text/html".into(),
            mode: "html",
            document: parse_document(bytes, "text/html", url.clone()),
        })
    }
}

type ScanResult<T> = Result<T, &'static str>;

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|s| s == needle)
}

fn xml_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

fn skip_space(bytes: &[u8]) -> &[u8] {
    &bytes[bytes.iter().position(|&b| !xml_space(b)).unwrap_or(bytes.len())..]
}

/// Split a tag at its closing '>', ignoring delimiters within quoted values.
fn tag_end(bytes: &[u8], doctype: bool) -> ScanResult<usize> {
    let mut quote = None;
    for (i, &b) in bytes.iter().enumerate() {
        match (quote, b) {
            (Some(q), b) if q == b => quote = None,
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return Ok(i),
            (None, b'[') if doctype => return Err("doctype-subset"),
            _ => {}
        }
    }
    Err("xml-syntax")
}

fn name(bytes: &[u8]) -> ScanResult<(&str, &[u8])> {
    let len = bytes
        .iter()
        .take_while(|&&c| c.is_ascii_alphanumeric() || b"_:.-".contains(&c))
        .count();
    if len == 0 || !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return Err("xml-syntax");
    }
    Ok((std::str::from_utf8(&bytes[..len]).expect("ASCII name"), &bytes[len..]))
}

/// XML attribute values are quoted. Inspect names and values separately so a
/// comment or an author string that *mentions* an xml: attribute is harmless.
fn attributes(mut bytes: &[u8]) -> ScanResult<Vec<(&str, &[u8])>> {
    let mut result = Vec::new();
    while !bytes.is_empty() {
        if !xml_space(bytes[0]) {
            return Err("xml-syntax");
        }
        bytes = skip_space(bytes);
        if bytes.is_empty() {
            break;
        }
        let (key, rest) = name(bytes)?;
        if key.starts_with("xml:") {
            return Err("xml-attribute");
        }
        if result.iter().any(|(other, _)| *other == key) {
            return Err("xml-syntax");
        }
        let rest = skip_space(skip_space(rest).strip_prefix(b"=").ok_or("xml-syntax")?);
        let (&quote @ (b'"' | b'\''), rest) = rest.split_first().ok_or("xml-syntax")? else {
            return Err("xml-syntax");
        };
        let end = rest.iter().position(|&b| b == quote).ok_or("xml-syntax")?;
        let value = &rest[..end];
        if value.contains(&b'&') {
            return Err("entity");
        }
        if value.contains(&b'<') {
            return Err("xml-syntax");
        }
        result.push((key, value));
        bytes = &rest[end + 1..];
    }
    Ok(result)
}

fn declaration(bytes: &[u8]) -> ScanResult<(&str, &[u8])> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if !bytes.starts_with(b"<?xml") || !bytes.get(5).is_some_and(|&b| xml_space(b)) {
        return Ok(("utf-8", bytes));
    }
    let end = find(bytes, b"?>").ok_or("xml-syntax")?;
    let attrs = attributes(&bytes[5..end])?;
    let label = attrs
        .iter()
        .find(|(n, _)| *n == "encoding")
        .map_or(b"utf-8".as_slice(), |(_, v)| *v);
    if label.is_empty() || !label.iter().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(b)) {
        return Err("encoding");
    }
    Ok((
        std::str::from_utf8(label).expect("ASCII encoding label"),
        &bytes[end + 2..],
    ))
}

fn xml_character(entity: &[u8]) -> Option<char> {
    let value = match entity {
        b"amp" => return Some('&'),
        b"gt" => return Some('>'),
        b"lt" => return Some('<'),
        b"quot" => return Some('"'),
        b"apos" => return Some('\''),
        _ => {
            let (digits, base) = if let Some(hex) = entity.strip_prefix(b"#x") {
                (hex, 16)
            } else {
                (entity.strip_prefix(b"#")?, 10)
            };
            let digits = std::str::from_utf8(digits).ok()?;
            if digits.is_empty() || digits.starts_with('+') {
                return None;
            }
            u32::from_str_radix(digits, base).ok()?
        }
    };
    match value {
        9 | 10 | 13 | 0x20..=0xd7ff | 0xe000..=0xfffd | 0x10000..=0x10ffff => char::from_u32(value),
        _ => None,
    }
}

fn style_text(bytes: &[u8], output: &mut Vec<u8>, encoding: EncodingDecision) -> ScanResult<bool> {
    if let Some(start) = find(bytes, b"<![CDATA[") {
        let end = find(bytes, b"]]>").ok_or("cdata")?;
        if !bytes[..start].iter().copied().all(xml_space)
            || end < start + 9
            || !bytes[end + 3..].iter().copied().all(xml_space)
        {
            return Err("cdata");
        }
        output.extend_from_slice(&bytes[..start]);
        output.extend_from_slice(&bytes[start + 9..end]);
        output.extend_from_slice(&bytes[end + 3..]);
        return Ok(true);
    }
    if bytes.contains(&b'<') {
        return Err("style-markup");
    }
    let mut rest = bytes;
    let mut changed = false;
    while let Some(start) = rest.iter().position(|&c| c == b'&') {
        output.extend_from_slice(&rest[..start]);
        let end = rest[start..].iter().position(|&b| b == b';').ok_or("entity")? + start;
        let c = xml_character(&rest[start + 1..end]).ok_or("entity")?;
        let mut utf8 = [0; 4];
        let (encoded, _, errors) = encoding.encoding.encode(c.encode_utf8(&mut utf8));
        if errors {
            return Err("entity");
        }
        output.extend_from_slice(&encoded);
        changed = true;
        rest = &rest[end + 1..];
    }
    output.extend_from_slice(rest);
    Ok(changed)
}

fn prepare_xht(raw: &[u8], url: &Url) -> ScanResult<Prepared> {
    let (label, mut bytes) = declaration(raw)?;
    let encoding = WhatwgSniffer {
        default: ParseOptions::default().default_encoding,
        override_encoding: None,
    }
    .sniff(&[], Some(label));
    if encoding.source != EncodingSource::TransportLayer || !encoding.encoding.is_ascii_compatible() {
        return Err("encoding");
    }
    let mut output = b"<!DOCTYPE html>".to_vec();
    let mut stack = Vec::new();
    let mut sequence = Vec::new();
    let mut unwrapped = false;
    while !bytes.is_empty() {
        if bytes[0] != b'<' {
            let end = bytes.iter().position(|&b| b == b'<').unwrap_or(bytes.len());
            if bytes[..end].contains(&b'&') {
                return Err("entity");
            }
            output.extend_from_slice(&bytes[..end]);
            bytes = &bytes[end..];
        } else if bytes.starts_with(b"<!--") {
            let end = find(&bytes[4..], b"-->").ok_or("xml-syntax")? + 7;
            output.extend_from_slice(&bytes[..end]);
            bytes = &bytes[end..];
        } else if bytes.starts_with(b"<!DOCTYPE") {
            let end = tag_end(bytes, true)?;
            bytes = &bytes[end + 1..];
        } else if bytes.starts_with(b"<?") {
            return Err("processing-instruction");
        } else if bytes.starts_with(b"<![CDATA[") {
            return Err("cdata");
        } else {
            let end = tag_end(bytes, false)?;
            let tag = &bytes[1..end];
            output.extend_from_slice(&bytes[..end + 1]);
            bytes = &bytes[end + 1..];
            if let Some(closing) = tag.strip_prefix(b"/") {
                let (local, rest) = name(closing)?;
                if stack.pop() != Some(local) || !skip_space(rest).is_empty() {
                    return Err("xml-syntax");
                }
                continue;
            }
            let (local, rest) = name(tag)?;
            if local.contains(':') {
                return Err("prefixed-element");
            }
            let empty = rest.strip_suffix(b"/");
            attributes(empty.unwrap_or(rest))?;
            sequence.push((local, stack.len()));
            if empty.is_some() {
                if !is_void_element(local) {
                    return Err("self-closing-non-void");
                }
                continue;
            }
            stack.push(local);
            if local == "style" {
                let end = find(bytes, b"</style").ok_or("xml-syntax")?;
                let start = output.len();
                unwrapped |= style_text(&bytes[..end], &mut output, encoding)?;
                // Literal text produced by the conversion must not become a
                // closing raw-text tag when HTML tokenizes it.
                if output[start..].windows(7).any(|s| s.eq_ignore_ascii_case(b"</style")) {
                    return Err("style-markup");
                }
                bytes = &bytes[end..];
            }
        }
    }
    if !stack.is_empty() {
        return Err("xml-syntax");
    }
    let media_type = format!("text/html; charset={label}");
    let document = parse_document(&output, &media_type, url.clone());
    let actual = document.descendants(NodeId::DOCUMENT).filter_map(|id| {
        let local = document.local_name(id)?;
        let depth = document.ancestors(id).filter(|&n| document.is_element(n)).count();
        Some((local, depth))
    });
    if !actual.eq(sequence) {
        return Err("tree-differs");
    }
    Ok(Prepared {
        bytes: output,
        media_type,
        mode: if unwrapped { "xht-as-html+cdata" } else { "xht-as-html" },
        document,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(head: &str, body: &str) -> ScanResult<Prepared> {
        let page = format!("<html><head>{head}</head><body>{body}</body></html>");
        prepare_xht(page.as_bytes(), &Url::parse("about:blank").unwrap())
    }

    #[test]
    fn declaration_doctype_and_style_normalization() {
        let raw = b"<?xml version='1.0' encoding = \"windows-1252\"?><!DOCTYPE html SYSTEM 'old[1]'><html><head><style> <![CDATA[a > b {color:red}]]>\n</style><style>p::after{content:'&#xe9;&lt;&gt;&amp;&quot;&apos;&#65;'}</style></head><body><br/></body></html>";
        let page = prepare("/example.XHT", raw, &Url::parse("about:blank").unwrap()).unwrap();
        assert_eq!(page.mode, "xht-as-html+cdata");
        assert_eq!(page.media_type, "text/html; charset=windows-1252");
        assert!(page.bytes.starts_with(b"<!DOCTYPE html><html>"));
        assert!(find(&page.bytes, b" a > b {color:red}\n").is_some());
        assert!(find(&page.bytes, b"\xe9<>&\"'A").is_some());
        assert_eq!(
            check("", "").unwrap().document.quirks_mode(),
            lhtml_dom::QuirksMode::NoQuirks
        );
        assert_eq!(check("", "<!-- <a:x xml:lang='en'/> -->").unwrap().mode, "xht-as-html");
        assert_eq!(check("", "<p title='xml:lang > /'>ok</p>").unwrap().mode, "xht-as-html");
    }

    #[test]
    fn rejected_xml_constructs_are_distinct_from_tree_repairs() {
        for (head, body, reason) in [
            ("", "<?more data?>", "processing-instruction"),
            ("", "<![CDATA[content]]>", "cdata"),
            ("<style>/*<![CDATA[*/ red /*]]>*/</style>", "", "cdata"),
            ("<style>&nbsp;</style>", "", "entity"),
            ("<style>&#0;</style>", "", "entity"),
            ("", "a&amp;b", "entity"),
            ("", "<s:p></s:p>", "prefixed-element"),
            ("", "<p xml:lang='en'>hello</p>", "xml-attribute"),
            ("", "<div/>", "self-closing-non-void"),
            ("", "<!DOCTYPE html [<!ELEMENT html ANY>]>", "doctype-subset"),
            ("", "<table><tr><td></td></tr></table>", "tree-differs"),
            ("", "<p><div></div></p>", "tree-differs"),
            ("", "<table><div></div><tbody></tbody></table>", "tree-differs"),
        ] {
            assert_eq!(check(head, body).unwrap_err(), reason, "{head} {body}");
        }
    }
}
