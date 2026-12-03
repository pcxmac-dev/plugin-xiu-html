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
/// CSS's `line-break`, `word-break` and `overflow-wrap` tailorings are layout's to apply on
/// top (GAPS.md).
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
