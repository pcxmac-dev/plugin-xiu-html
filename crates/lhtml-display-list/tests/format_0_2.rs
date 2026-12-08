//! The 0.2 fixtures (`fixtures/0.2`): the 0.1 list with an accessible region of every role,
//! in both forms. Every later reader of major version 0 must read them as they are
//! (`FormatVersion`'s rules); a change that breaks these tests is a new major version.
//!
//! The fixtures were written by this crate's 0.2 writer (`write_the_0_2_fixtures`, run once
//! by hand) and are never rewritten.

#[path = "format_0_1/sample.rs"]
mod sample;

use lhtml_display_list::{AccessibleRegion, DisplayList, FormatVersion, ROLES, Rect};

const BINARY: &[u8] = include_bytes!("../fixtures/0.2/every-item.lhdl");
const JSON: &str = include_str!("../fixtures/0.2/every-item.json");

/// The 0.1 sample at 0.2, with one region of every role: every optional field set and
/// unset, a name with markup and one outside ASCII.
fn every_item() -> DisplayList {
    let mut list = sample::every_item();
    list.version = FormatVersion { major: 0, minor: 2 };
    list.accessibility = ROLES
        .iter()
        .enumerate()
        .map(|(i, role)| AccessibleRegion {
            node: i as u32 * 7,
            role: (*role).to_string(),
            name: match i {
                0 => "<b>not markup</b>".to_string(),
                1 => "Λ · Ünïcode".to_string(),
                2 => String::new(),
                _ => format!("{role} {i}"),
            },
            bounds: Rect::new(i as f32 * 10.0, -5.0 + i as f32, 40.5, 12.25),
            focused: i == 3,
            selected: [None, Some(true), Some(false)][i % 3],
            expanded: [Some(false), None, Some(true)][i % 3],
        })
        .collect();
    list
}

#[test]
fn the_0_2_fixtures_are_read() {
    let expected = every_item();
    assert_eq!(expected.validate(), Ok(()));
    assert_eq!(DisplayList::from_bytes(BINARY), Ok(expected.clone()));
    assert_eq!(DisplayList::from_json(JSON), Ok(expected));
}

/// While the writer is at 0.2 it writes the fixtures byte for byte: any change to the
/// encoding shows here, and needs a new version instead.
#[test]
fn the_0_2_writer_writes_the_fixtures() {
    assert!(FormatVersion::CURRENT.reads(FormatVersion { major: 0, minor: 2 }));
    if FormatVersion::CURRENT != (FormatVersion { major: 0, minor: 2 }) {
        return;
    }
    let list = every_item();
    assert_eq!(list.to_bytes(), BINARY);
    assert_eq!(list.to_json(), JSON);
}

/// The fixtures hold every role.
#[test]
fn the_fixtures_hold_every_0_2_role() {
    for role in ROLES {
        assert!(JSON.contains(&format!("\"role\": \"{role}\"")), "{role}");
    }
}

/// Writes the fixtures: run once by hand when a version is frozen
/// (`cargo test -p lhtml-display-list --test format_0_2 -- --ignored`), never again.
#[test]
#[ignore]
fn write_the_0_2_fixtures() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/0.2");
    let list = every_item();
    std::fs::write(dir.join("every-item.lhdl"), list.to_bytes()).unwrap();
    std::fs::write(dir.join("every-item.json"), list.to_json()).unwrap();
}
