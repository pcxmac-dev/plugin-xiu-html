//! The input stream: bytes decoded, then preprocessed as the standard says (13.2.3.5).

use encoding_rs::Encoding;

/// Decodes a document's bytes with the chosen encoding (the Encoding Standard's "decode",
/// which also drops a BOM); malformed sequences become U+FFFD.
pub fn decode(bytes: &[u8], encoding: &'static Encoding) -> String {
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

/// Normalizes newlines: each CR LF pair, and each CR alone, becomes LF.
///
/// The standard's other preprocessing (reporting surrogates, noncharacters and control
/// characters as parse errors) belongs with the full tokenizer, which knows the positions.
pub fn preprocess(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newlines_are_normalized() {
        assert_eq!(preprocess("a\r\nb\rc\nd"), "a\nb\nc\nd");
    }

    #[test]
    fn decoding_uses_the_encoding_and_drops_a_bom() {
        assert_eq!(decode(b"caf\xE9", encoding_rs::WINDOWS_1252), "caf\u{e9}");
        assert_eq!(decode(b"\xEF\xBB\xBFok", encoding_rs::UTF_8), "ok");
    }
}
