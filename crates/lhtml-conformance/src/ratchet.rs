use std::collections::{BTreeMap, BTreeSet};

use crate::Outcome;

/// Read the checked-in baseline without ever updating it during a run.
fn read_expected(source: &str) -> Result<BTreeMap<&str, &str>, String> {
    let mut cases = BTreeMap::new();
    for (index, line) in source.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let malformed = || format!("baseline line {}: expected pass/fail/skip<TAB>case-id", index + 1);
        let (status, id) = line.split_once('\t').ok_or_else(malformed)?;
        if !matches!(status, "pass" | "fail" | "skip") || id.is_empty() || id.contains('\t') {
            return Err(malformed());
        }
        if cases.insert(id, status).is_some() {
            return Err(format!("baseline line {} repeats {id}", index + 1));
        }
    }
    Ok(cases)
}

/// Only an explicitly unavailable corpus/suite can account for missing cases.
/// A newly discovered case has no previous result to regress from.
pub(crate) fn check(
    expected: &str,
    actual: &BTreeMap<String, Outcome>,
    unavailable: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let baseline = read_expected(expected)?;
    let mut messages = Vec::new();
    let mut regressed = false;

    for &id in baseline.keys().filter(|&&id| !actual.contains_key(id)) {
        let not_run = unavailable
            .iter()
            .any(|entry| entry == id || (entry.ends_with('/') && id.starts_with(entry.as_str())));
        if !not_run {
            messages.push(format!("missing case {id} (expected {})", baseline[id]));
            regressed = true;
        }
    }

    for (id, result) in actual {
        let old = baseline.get(id.as_str()).copied();
        let current = result.status();
        if old == Some(current) {
            continue;
        }
        if current == "pass" {
            messages.push(format!("new pass {id} (previously {})", old.unwrap_or("unbaselined")));
        } else {
            let change = match old {
                Some("pass") => {
                    regressed = true;
                    "regression from pass"
                }
                Some(other) => other,
                None => "unbaselined",
            };
            messages.push(format!("{id}: {change} -> {current}: {}", result.detail()));
        }
    }
    if regressed {
        Err(messages.join("\n"))
    } else {
        Ok(messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scratch_change_to_a_passing_tree_is_a_regression() {
        const FIXTURE: &str = "#data\nx\n#errors\n#document-fragment\ndiv\n#document\n| \"x\"\n";
        fn observed(source: &str) -> BTreeMap<String, Outcome> {
            crate::tree::run(source, false)
                .unwrap()
                .into_iter()
                .map(|case| (format!("local/tree-construction/scratch.dat#{}", case.id), case.output))
                .collect()
        }
        let baseline = "pass\tlocal/tree-construction/scratch.dat#1";
        let unavailable = BTreeSet::new();
        assert!(check(baseline, &observed(FIXTURE), &unavailable).unwrap().is_empty());
        let scratch = FIXTURE.replace("| \"x\"", "| \"y\"");
        let message = check(baseline, &observed(&scratch), &unavailable).unwrap_err();
        assert!(
            message.contains("scratch.dat#1: regression from pass -> fail"),
            "{message}"
        );
    }

    #[test]
    fn improvements_discovery_and_new_skips_remain_visible() {
        let expected = "fail\ta\nskip\tb\npass\tc\n";
        let mut actual = BTreeMap::from([
            ("a".into(), Outcome::Pass),
            ("b".into(), Outcome::Pass),
            ("c".into(), Outcome::Pass),
            ("d".into(), Outcome::Fail("different tokens".into())),
        ]);
        let messages = check(expected, &actual, &BTreeSet::new()).unwrap();
        assert_eq!(messages.len(), 3);
        assert!(messages[0].contains("new pass a"));
        assert!(messages[1].contains("new pass b"));
        assert!(messages[2].contains("unbaselined -> fail"));
        actual.insert("c".into(), Outcome::Skip("no script engine (D13)".into()));
        let message = check(expected, &actual, &BTreeSet::new()).unwrap_err();
        assert!(message.contains("new pass a") && message.contains("regression from pass -> skip"));
    }

    #[test]
    fn a_missing_suite_does_not_excuse_a_vanished_case_in_an_available_suite() {
        let baseline = "pass\tupstream/tree-construction/a.dat#1\nfail\tlocal/tree-construction/b.dat#2";
        let actual = BTreeMap::new();
        let unavailable = BTreeSet::from(["upstream/tree-construction/".into()]);
        let message = check(baseline, &actual, &unavailable).unwrap_err();
        assert_eq!(message, "missing case local/tree-construction/b.dat#2 (expected fail)");
    }

    #[test]
    fn malformed_and_duplicate_baseline_rows_are_errors() {
        for invalid in ["passed\ta", "pass a", "pass\t", "pass\ta\tb", "pass\ta\nfail\ta"] {
            assert!(read_expected(invalid).is_err(), "{invalid:?}");
        }
        let baseline = read_expected("# status and case id\r\n\r\npass\ta\r\n").unwrap();
        assert_eq!(baseline.get("a"), Some(&"pass"));
    }
}
