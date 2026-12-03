// Third-party text: the named character references below (names and code points) and the C1 replacement table in
// `numeric_value` are copied from the WHATWG HTML Standard (13.5, named character references; 13.2.5.80, the numeric
// character reference end state). Copyright © WHATWG (Apple, Google, Mozilla, Microsoft); these portions are under
// the BSD 3-Clause License, whose notice is in this repository's LICENSE.md. The rest of the file is 0BSD.

//! Named character references: the part of the standard's table the stub knows.
//!
//! The standard's table has 2,231 names (`entities.json`); this one has the legacy names
//! that may appear without a semicolon (`&amp`, `&nbsp`, Latin-1's letters: pages from
//! HTML's first versions lean on them) and the punctuation pages use most. The whole table
//! comes with the full tokenizer.

/// Latin-1's names, U+00A0 to U+00FF in order: all legacy (a semicolon is optional).
const LATIN1: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf", "laquo", "not", "shy",
    "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro", "para", "middot", "cedil", "sup1", "ordm",
    "raquo", "frac14", "frac12", "frac34", "iquest", "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig",
    "Ccedil", "Egrave", "Eacute", "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve",
    "Oacute", "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute", "THORN",
    "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil", "egrave", "eacute", "ecirc",
    "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde", "ograve", "oacute", "ocirc", "otilde", "ouml",
    "divide", "oslash", "ugrave", "uacute", "ucirc", "uuml", "yacute", "thorn", "yuml",
];

/// The other legacy names.
const LEGACY: &[(&str, char)] = &[
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("AMP", '&'),
    ("LT", '<'),
    ("GT", '>'),
    ("QUOT", '"'),
    ("COPY", '\u{a9}'),
    ("REG", '\u{ae}'),
];

/// Names that need their semicolon.
const OTHERS: &[(&str, char)] = &[
    ("apos", '\''),
    ("OElig", '\u{152}'),
    ("oelig", '\u{153}'),
    ("Scaron", '\u{160}'),
    ("scaron", '\u{161}'),
    ("Yuml", '\u{178}'),
    ("fnof", '\u{192}'),
    ("circ", '\u{2c6}'),
    ("tilde", '\u{2dc}'),
    ("ensp", '\u{2002}'),
    ("emsp", '\u{2003}'),
    ("thinsp", '\u{2009}'),
    ("zwnj", '\u{200c}'),
    ("zwj", '\u{200d}'),
    ("lrm", '\u{200e}'),
    ("rlm", '\u{200f}'),
    ("ndash", '\u{2013}'),
    ("mdash", '\u{2014}'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("sbquo", '\u{201a}'),
    ("ldquo", '\u{201c}'),
    ("rdquo", '\u{201d}'),
    ("bdquo", '\u{201e}'),
    ("dagger", '\u{2020}'),
    ("Dagger", '\u{2021}'),
    ("bull", '\u{2022}'),
    ("hellip", '\u{2026}'),
    ("permil", '\u{2030}'),
    ("prime", '\u{2032}'),
    ("Prime", '\u{2033}'),
    ("lsaquo", '\u{2039}'),
    ("rsaquo", '\u{203a}'),
    ("euro", '\u{20ac}'),
    ("trade", '\u{2122}'),
    ("larr", '\u{2190}'),
    ("uarr", '\u{2191}'),
    ("rarr", '\u{2192}'),
    ("darr", '\u{2193}'),
    ("harr", '\u{2194}'),
    ("minus", '\u{2212}'),
    ("infin", '\u{221e}'),
    ("ne", '\u{2260}'),
    ("le", '\u{2264}'),
    ("ge", '\u{2265}'),
    ("spades", '\u{2660}'),
    ("clubs", '\u{2663}'),
    ("hearts", '\u{2665}'),
    ("diams", '\u{2666}'),
];

/// A reference's character and whether it may appear without a semicolon.
fn entry(name: &str) -> Option<(char, bool)> {
    if let Some(i) = LATIN1.iter().position(|&n| n == name) {
        return char::from_u32(0xa0 + i as u32).map(|c| (c, true));
    }
    if let Some(&(_, c)) = LEGACY.iter().find(|(n, _)| *n == name) {
        return Some((c, true));
    }
    OTHERS.iter().find(|(n, _)| *n == name).map(|&(_, c)| (c, false))
}

/// A named reference matched at the start of `input` (the characters after `&`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NamedMatch {
    /// How many characters of `input` the reference used, its `;` included.
    pub len: usize,
    pub value: char,
    /// Whether it ended with `;`.
    pub semicolon: bool,
}

/// The longest named reference at the start of `input`: the whole name with its `;`, or a
/// legacy name without one.
pub(crate) fn match_named(input: &[char]) -> Option<NamedMatch> {
    let word_len = input.iter().take(32).take_while(|c| c.is_ascii_alphanumeric()).count();
    let word: String = input[..word_len].iter().collect();
    if input.get(word_len) == Some(&';')
        && let Some((value, _)) = entry(&word)
    {
        return Some(NamedMatch {
            len: word_len + 1,
            value,
            semicolon: true,
        });
    }
    (1..=word_len).rev().find_map(|len| match entry(&word[..len]) {
        Some((value, true)) => Some(NamedMatch {
            len,
            value,
            semicolon: false,
        }),
        _ => None,
    })
}

/// What a numeric reference's number stands for (the standard's numeric character
/// reference end state): 0, surrogates and numbers past Unicode become U+FFFD, and 0x80 to
/// 0x9F are read as windows-1252, as pages written for it meant.
pub(crate) fn numeric_value(number: u32) -> char {
    const C1: [u32; 32] = [
        0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d,
        0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d,
        0x17e, 0x178,
    ];
    match number {
        0 => '\u{fffd}',
        0x80..=0x9f => char::from_u32(C1[(number - 0x80) as usize]).unwrap_or('\u{fffd}'),
        n => char::from_u32(n).unwrap_or('\u{fffd}'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn names_with_and_without_semicolons() {
        let m = match_named(&chars("amp;x")).unwrap();
        assert_eq!((m.len, m.value, m.semicolon), (4, '&', true));
        let m = match_named(&chars("eacute")).unwrap();
        assert_eq!((m.len, m.value, m.semicolon), (6, '\u{e9}', false));
        // the legacy "not" is found inside an unknown name
        let m = match_named(&chars("notit;")).unwrap();
        assert_eq!((m.len, m.value), (3, '\u{ac}'));
        // a name that needs its semicolon is not matched without it
        assert_eq!(match_named(&chars("hellip x")), None);
        assert_eq!(match_named(&chars("hellip;")).unwrap().value, '\u{2026}');
    }

    #[test]
    fn numbers_follow_the_standard() {
        assert_eq!(numeric_value(65), 'A');
        assert_eq!(numeric_value(0), '\u{fffd}');
        assert_eq!(numeric_value(0x80), '\u{20ac}');
        assert_eq!(numeric_value(0xd800), '\u{fffd}');
        assert_eq!(numeric_value(0x11_0000), '\u{fffd}');
    }
}
