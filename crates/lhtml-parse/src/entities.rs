// Third-party text: the C1 replacement table in numeric_value comes from the WHATWG HTML
// Standard, numeric character reference end state. Copyright WHATWG (Apple, Google,
// Mozilla, Microsoft). These values are BSD-3-Clause; see LICENSE.md.

//! HTML named and numeric character references.

mod named;
use named::NAMED;

/// A named reference matched at the start of `input` (the characters after `&`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NamedMatch {
    /// How many characters of `input` the reference used, its `;` included.
    pub len: usize,
    pub value: &'static str,
    /// Whether it ended with `;`.
    pub semicolon: bool,
}

/// The longest named reference at the start of `input`: the whole name with its `;`, or a
/// legacy name without one.
pub(crate) fn match_named(input: &[char]) -> Option<NamedMatch> {
    // The longest spelling is 32 ASCII characters including its semicolon.
    // Keep lookup allocation-free even for arbitrarily long unknown names.
    let mut key = [0u8; 32];
    let mut len = 0;
    for (&c, slot) in input.iter().zip(&mut key) {
        if !c.is_ascii_alphanumeric() && c != ';' {
            break;
        }
        *slot = c as u8;
        len += 1;
        if c == ';' {
            break;
        }
    }
    let word = std::str::from_utf8(&key[..len]).ok()?;
    let value = |key: &str| {
        NAMED
            .binary_search_by_key(&key, |&(name, _)| name)
            .ok()
            .map(|i| NAMED[i].1)
    };
    if word.ends_with(';')
        && let Some(value) = value(word)
    {
        return Some(NamedMatch {
            len,
            value,
            semicolon: true,
        });
    }
    // Only the legacy keys can match a shorter prefix. Their longest spelling is six.
    (1..=word.trim_end_matches(';').len().min(6)).rev().find_map(|len| {
        value(&word[..len]).map(|value| NamedMatch {
            len,
            value,
            semicolon: false,
        })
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
        assert_eq!((m.len, m.value, m.semicolon), (4, "&", true));
        let m = match_named(&chars("eacute")).unwrap();
        assert_eq!((m.len, m.value, m.semicolon), (6, "\u{e9}", false));
        // the legacy "not" is found inside an unknown name
        let m = match_named(&chars("notit;")).unwrap();
        assert_eq!((m.len, m.value), (3, "\u{ac}"));
        // a name that needs its semicolon is not matched without it
        assert_eq!(match_named(&chars("hellip x")), None);
        assert_eq!(match_named(&chars("hellip;")).unwrap().value, "\u{2026}");
    }

    #[test]
    fn table_keys_are_sorted_and_fit_lookup_bounds() {
        assert_eq!(NAMED.len(), 2231);
        assert!(NAMED.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(
            NAMED
                .iter()
                .all(|(key, _)| key.is_ascii() && key.len() <= 32 && (key.ends_with(';') || key.len() <= 6))
        );
        for &(name, value) in NAMED {
            let found = match_named(&chars(name)).unwrap();
            assert_eq!(
                (found.len, found.value, found.semicolon),
                (name.len(), value, name.ends_with(';'))
            );
        }
        assert_eq!(match_named(&chars("NotEqualTilde;")).unwrap().value, "\u{2242}\u{338}");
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
