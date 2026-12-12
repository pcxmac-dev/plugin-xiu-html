use lhtml_wpt::corpus::{PINNED_WPT_REVISION, configured};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn files(root: &Path, dir: &Path, found: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            files(root, &path, found)
        } else {
            found.insert(path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/"));
        }
    }
}

#[test]
fn every_vendored_byte_matches_its_pinned_source() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/wpt-sample");
    let sources = fs::read_to_string(root.join("SOURCES.md")).unwrap();
    assert!(sources.contains(PINNED_WPT_REVISION));
    let corpus = configured().unwrap();
    if corpus.is_none() {
        lhtml_wpt::corpus::report_unavailable("sample comparison with checkout");
    }
    let mut actual = BTreeSet::new();
    files(&root, &root, &mut actual);
    actual.remove("SOURCES.md");
    let mut size = sources.len();
    for line in sources.lines().filter(|line| line.starts_with("| ")).skip(2) {
        let (digest, path) = line
            .strip_prefix("| ")
            .unwrap()
            .strip_suffix(" |")
            .unwrap()
            .split_once(" | ")
            .unwrap();
        assert!(actual.remove(path), "unlisted or duplicate {path}");
        let bytes = fs::read(root.join(path)).unwrap();
        size += bytes.len();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), digest, "{path}");
        if let Some(corpus) = &corpus {
            assert_eq!(
                bytes,
                fs::read(corpus.join(path)).unwrap(),
                "{path} differs from pinned checkout"
            );
        }
    }
    assert!(actual.is_empty(), "missing provenance for {actual:?}");
    assert!(size <= 100_000);
    let ids = lhtml_wpt::expect::sample_ids();
    assert!((1..=16).contains(&ids.len()));
    assert_eq!(ids, lhtml_wpt::inventory::select(&root).unwrap().into_iter().collect());
}
