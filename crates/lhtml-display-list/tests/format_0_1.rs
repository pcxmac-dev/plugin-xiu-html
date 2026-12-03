//! The 0.1 fixtures (`fixtures/0.1`): a list with every item and every variant, in both
//! forms. Every later reader of major version 0 must read them as they are
//! (`FormatVersion`'s rules); a change that breaks these tests is a new major version.
//!
//! The fixtures were written by this crate's 0.1 writer and are never rewritten.

#[path = "format_0_1/sample.rs"]
mod sample;

use lhtml_display_list::{DisplayList, FormatVersion};

const BINARY: &[u8] = include_bytes!("../fixtures/0.1/every-item.lhdl");
const JSON: &str = include_str!("../fixtures/0.1/every-item.json");

#[test]
fn the_0_1_fixtures_are_read() {
    let expected = sample::every_item();
    assert_eq!(expected.validate(), Ok(()));
    assert_eq!(DisplayList::from_bytes(BINARY), Ok(expected.clone()));
    assert_eq!(DisplayList::from_json(JSON), Ok(expected));
}

/// While the writer is at 0.1 it writes the fixtures byte for byte: any change to the
/// encoding shows here, and needs a new version instead.
#[test]
fn the_0_1_writer_writes_the_fixtures() {
    if FormatVersion::CURRENT != (FormatVersion { major: 0, minor: 1 }) {
        return;
    }
    let list = sample::every_item();
    assert_eq!(list.to_bytes(), BINARY);
    assert_eq!(list.to_json(), JSON);
}

/// The fixtures hold every variant of every enum in the 0.1 format, so a reader that
/// renumbered or renamed one would fail above.
#[test]
fn the_fixtures_hold_every_0_1_variant() {
    let variants = [
        // DisplayItem
        "\"Rect\"",
        "\"Border\"",
        "\"Text\"",
        "\"Image\"",
        "\"PushClip\"",
        "\"PopClip\"",
        "\"PushTransform\"",
        "\"PopTransform\"",
        "\"PushStackingContext\"",
        "\"PopStackingContext\"",
        // BorderStyle
        "\"None\"",
        "\"Hidden\"",
        "\"Dotted\"",
        "\"Dashed\"",
        "\"Solid\"",
        "\"Double\"",
        "\"Groove\"",
        "\"Ridge\"",
        "\"Inset\"",
        "\"Outset\"",
        // ImageRendering
        "\"Auto\"",
        "\"Smooth\"",
        "\"CrispEdges\"",
        "\"Pixelated\"",
        // FontSource
        "\"Local\"",
        "\"Data\"",
        "\"Builtin\"",
        // FontStyle
        "\"Normal\"",
        "\"Italic\"",
        "\"Oblique\"",
    ];
    for variant in variants {
        assert!(JSON.contains(variant), "{variant} is not in the fixture");
    }
    assert_eq!(&BINARY[..8], b"LHDL\x00\x00\x01\x00");
}
