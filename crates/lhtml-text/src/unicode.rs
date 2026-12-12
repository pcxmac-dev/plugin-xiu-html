//! Unicode below layout, in our own types: where lines may break (UAX #14), bidi levels and
//! reordering (UAX #9), script runs (UAX #24) and grapheme clusters (UAX #29), over the
//! unicode-linebreak, unicode-bidi, unicode-script and unicode-segmentation crates.

use std::ops::Range;

use unicode_bidi::{BidiInfo, Level};
use unicode_script::UnicodeScript;
use unicode_segmentation::UnicodeSegmentation;

use crate::Direction;

/// A place a line may break.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BreakOpportunity {
    /// The line must break here (after a newline, at the end of the text).
    Mandatory,
    /// The line may break here.
    Allowed,
}

/// Every line breaking opportunity in `text` by UAX #14's default rules, as the byte offset
/// the next line would start at, in order. The end of the text is always mandatory.
pub fn line_breaks(text: &str) -> Vec<(usize, BreakOpportunity)> {
    unicode_linebreak::linebreaks(text)
        .map(|(offset, opportunity)| {
            let opportunity = match opportunity {
                unicode_linebreak::BreakOpportunity::Mandatory => BreakOpportunity::Mandatory,
                unicode_linebreak::BreakOpportunity::Allowed => BreakOpportunity::Allowed,
            };
            (offset, opportunity)
        })
        .collect()
}

/// CSS Text's `word-break: break-all`. Treat line-break classes AL, NU, and SA, and
/// Hebrew letters (HL: they are letter units), as ID, then let UAX #14 keep its
/// punctuation and space rules. Ambiguous (AI) and Unknown (XX) stay out of that
/// set: the default breaker resolves them like AL, and AL does not break against
/// itself. unicode-linebreak accepts only text. The parallel offsets map its answer
/// back to the original UTF-8, and admit breaks only between extended grapheme clusters.
pub fn break_all_opportunities(text: &str) -> Vec<(usize, BreakOpportunity)> {
    use unicode_linebreak::{BreakClass, break_property};

    let mut proxy = String::with_capacity(text.len());
    let mut boundaries = Vec::new();
    for (start, unit) in text.grapheme_indices(true) {
        boundaries.push((proxy.len(), start));
        let mut chars = unit.chars();
        let first = chars.next().unwrap();
        match break_property(first as u32) {
            BreakClass::Alphabetic | BreakClass::Numeric | BreakClass::ComplexContext | BreakClass::HebrewLetter => {
                proxy.push('田')
            }
            _ => proxy.push(first),
        }
        proxy.extend(chars);
    }
    boundaries.push((proxy.len(), text.len()));
    let mut boundaries = boundaries.into_iter().peekable();
    line_breaks(&proxy)
        .into_iter()
        .filter_map(|(offset, kind)| {
            while boundaries.next_if(|&(pos, _)| pos < offset).is_some() {}
            boundaries
                .next_if(|&(pos, _)| pos == offset)
                .map(|(_, start)| (start, kind))
        })
        .collect()
}

/// UAX #14 opportunities between CSS typographic character units. UAX #14 alone
/// can offer a break inside a grapheme, such as a space followed by a combining mark.
pub fn normal_opportunities(text: &str) -> Vec<(usize, BreakOpportunity)> {
    word_opportunities(text, false)
}

/// CSS Text's `word-break: keep-all` suppresses an implicit break only when both
/// typographic units are letter units or of class NU, AL, AI, ID, SA, or HL.
/// Mandatory breaks stay, as do breaks beside a space or any other class.
pub fn keep_all_opportunities(text: &str) -> Vec<(usize, BreakOpportunity)> {
    word_opportunities(text, true)
}

/// Sticky for `word-break: keep-all`: a CSS letter unit, or line-break class NU, AL,
/// AI, ID, SA, or HL. The class check covers ideographs that are not letters (U+3012).
fn keep_all_sticky(unit: &str) -> bool {
    let Some(first) = unit.chars().next() else {
        return false;
    };
    first.is_alphanumeric()
        || matches!(
            unicode_linebreak::break_property(first as u32),
            unicode_linebreak::BreakClass::Numeric
                | unicode_linebreak::BreakClass::Alphabetic
                | unicode_linebreak::BreakClass::Ambiguous
                | unicode_linebreak::BreakClass::Ideographic
                | unicode_linebreak::BreakClass::ComplexContext
                | unicode_linebreak::BreakClass::HebrewLetter
        )
}

fn word_opportunities(text: &str, keep_all: bool) -> Vec<(usize, BreakOpportunity)> {
    let mut boundaries = line_breaks(text).into_iter().peekable();
    let mut retained = Vec::new();
    let mut previous_sticky = false;
    for (start, unit) in text.grapheme_indices(true) {
        let sticky = keep_all && keep_all_sticky(unit);
        while boundaries.next_if(|&(pos, _)| pos < start).is_some() {}
        if let Some((pos, kind)) = boundaries.next_if(|&(pos, _)| pos == start)
            && (kind == BreakOpportunity::Mandatory || !(previous_sticky && sticky))
        {
            retained.push((pos, kind));
        }
        previous_sticky = sticky;
    }
    // The final grapheme can also contain an unwanted opportunity before end of text.
    retained.extend(boundaries.find(|&(pos, _)| pos == text.len()));
    retained
}

/// A run of text at one bidi embedding level, in logical order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BidiRun {
    /// Byte offsets in the text.
    pub range: Range<usize>,
    /// The embedding level: even is left to right, odd right to left.
    pub level: u8,
}

impl BidiRun {
    pub fn direction(&self) -> Direction {
        if self.level & 1 == 1 {
            Direction::Rtl
        } else {
            Direction::Ltr
        }
    }
}

/// The bidi runs of `text`, in logical order, with their resolved levels (UAX #9 up to rule
/// I2, before line breaking; [`reorder_line`] reorders one line). `base` is the paragraph's
/// direction (CSS `direction` on the block), or `None` to find it from the text (rules P2
/// and P3).
pub fn bidi_runs(text: &str, base: Option<Direction>) -> Vec<BidiRun> {
    if text.is_empty() {
        return Vec::new();
    }
    let base = base.map(|d| match d {
        Direction::Ltr => Level::ltr(),
        Direction::Rtl => Level::rtl(),
    });
    let info = BidiInfo::new(text, base);
    let mut runs: Vec<BidiRun> = Vec::new();
    for (offset, c) in text.char_indices() {
        let level = info.levels[offset].number();
        match runs.last_mut() {
            Some(run) if run.level == level => run.range.end = offset + c.len_utf8(),
            _ => runs.push(BidiRun {
                range: offset..offset + c.len_utf8(),
                level,
            }),
        }
    }
    runs
}

/// The paragraph direction UAX #9 finds for `text` (rules P2 and P3: its first strong
/// character), or `None` when it has none.
pub fn paragraph_direction(text: &str) -> Option<Direction> {
    let info = BidiInfo::new(text, None);
    let paragraph = info.paragraphs.first()?;
    let has_strong = text[paragraph.range.clone()].chars().any(|c| {
        matches!(
            unicode_bidi::bidi_class(c),
            unicode_bidi::BidiClass::L | unicode_bidi::BidiClass::R | unicode_bidi::BidiClass::AL
        )
    });
    has_strong.then(|| {
        if paragraph.level.is_rtl() {
            Direction::Rtl
        } else {
            Direction::Ltr
        }
    })
}

/// The visual order of one line's items given their levels (UAX #9 rule L2): the result's
/// first entry is the index of the item drawn leftmost.
pub fn reorder_line(levels: &[u8]) -> Vec<usize> {
    let levels: Vec<Level> = levels
        .iter()
        .map(|&l| Level::new(l).unwrap_or_else(|_| Level::ltr()))
        .collect();
    BidiInfo::reorder_visual(&levels)
}

/// An ISO 15924 script code (`Latn`, `Arab`, `Hani`), as shaping takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Script(pub [u8; 4]);

impl Script {
    pub const COMMON: Script = Script(*b"Zyyy");
    pub const INHERITED: Script = Script(*b"Zinh");
    pub const UNKNOWN: Script = Script(*b"Zzzz");

    /// A character's script property.
    pub fn of(c: char) -> Script {
        <[u8; 4]>::try_from(c.script().short_name().as_bytes())
            .map(Script)
            .unwrap_or(Script::UNKNOWN)
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("Zzzz")
    }

    /// Common and Inherited: characters that take the script of the text around them.
    pub fn is_shared(self) -> bool {
        self == Script::COMMON || self == Script::INHERITED
    }
}

/// `text` split into runs of one script: Common and Inherited characters (spaces,
/// punctuation, combining marks) join the run around them, and leading ones join the first
/// run with a real script. Paired brackets are not matched yet (GAPS.md).
pub fn script_runs(text: &str) -> Vec<(Range<usize>, Script)> {
    let mut runs: Vec<(Range<usize>, Script)> = Vec::new();
    for (offset, c) in text.char_indices() {
        let end = offset + c.len_utf8();
        let script = Script::of(c);
        match runs.last_mut() {
            Some((range, run_script)) if script.is_shared() || *run_script == script => range.end = end,
            Some((range, run_script)) if run_script.is_shared() => {
                range.end = end;
                *run_script = script;
            }
            _ => runs.push((offset..end, script)),
        }
    }
    runs
}

/// The byte offsets where `text`'s extended grapheme clusters start (UAX #29), followed by
/// the text's length: the places a caret may stop or text may be cut.
pub fn grapheme_boundaries(text: &str) -> Vec<usize> {
    text.grapheme_indices(true)
        .map(|(offset, _)| offset)
        .chain(std::iter::once(text.len()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_break_after_spaces_and_must_break_after_newlines() {
        assert_eq!(
            line_breaks("ab cd\nef"),
            vec![
                (3, BreakOpportunity::Allowed),
                (6, BreakOpportunity::Mandatory),
                (8, BreakOpportunity::Mandatory),
            ]
        );
    }

    #[test]
    fn bidi_runs_follow_the_levels() {
        // "abc " then three Hebrew letters (two bytes each)
        let text = "abc \u{5d0}\u{5d1}\u{5d2}";
        let runs = bidi_runs(text, Some(Direction::Ltr));
        assert_eq!(
            runs,
            vec![BidiRun { range: 0..4, level: 0 }, BidiRun { range: 4..10, level: 1 },]
        );
        assert_eq!(runs[1].direction(), Direction::Rtl);
        assert_eq!(paragraph_direction(text), Some(Direction::Ltr));
        assert_eq!(paragraph_direction("\u{5d0} abc"), Some(Direction::Rtl));
        assert_eq!(paragraph_direction("123 ."), None);
        assert_eq!(reorder_line(&[0, 1, 1, 0]), vec![0, 2, 1, 3]);
        assert!(bidi_runs("", None).is_empty());
    }

    #[test]
    fn scripts_and_graphemes() {
        let runs = script_runs("Hi, \u{3b1}\u{3b2}!");
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].1.as_str(), "Latn");
        assert_eq!(runs[1].1.as_str(), "Grek");
        assert_eq!(script_runs("123")[0].1, Script::COMMON);
        // e and a combining acute accent are one cluster
        assert_eq!(grapheme_boundaries("e\u{301}x"), vec![0, 3, 4]);
        assert_eq!(grapheme_boundaries(""), vec![0]);
    }
}
