use std::collections::{BTreeMap, BTreeSet};

use crate::Results;

/// Read the checked-in baseline without ever updating it during a run.
fn read_expected(source: &str) -> Result<BTreeMap<&str, &str>, String> {
    let mut cases = BTreeMap::new();
    for (index, line) in source.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let malformed = || {
            format!(
                "baseline line {}: expected pass/fail/skip<TAB>case-id<TAB>label",
                index + 1
            )
        };
        let (status, rest) = line.split_once('\t').ok_or_else(malformed)?;
        let (id, label) = rest.split_once('\t').ok_or_else(malformed)?;
        if !matches!(status, "pass" | "fail" | "skip") || id.is_empty() || label.is_empty() || label.contains('\t') {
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
    actual: &Results<'_>,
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
        let current = result.outcome.status();
        if old == Some(current) {
            continue;
        }
        if current == "pass" {
            messages.push(format!(
                "new pass {id} (label {}, previously {})",
                result.label,
                old.unwrap_or("unbaselined")
            ));
        } else {
            let change = match old {
                Some(previous) => {
                    regressed = true;
                    previous
                }
                None => "unbaselined",
            };
            messages.push(format!(
                "{id} (label {}): {change} -> {current}: {}",
                result.label,
                result.outcome.detail()
            ));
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
    use crate::{Observation, Outcome, Run, Suite, SuiteFile, TABLES, index_repeats, tokens, tree};

    const TREE: &str = "#data\nx\n#errors\n#document-fragment\ndiv\n#document\n| \"x\"\n";
    const TOKEN: &str = r#"{"input":"x","output":[["Character","x"]]}"#;

    // Use both suite readers and the same result projection as the cargo test ratchet.
    fn scratch(tree_source: &str, token_cases: &str) -> Run {
        let mut run = Run::default();
        let token_source = format!(r#"{{"tests":[{token_cases}]}}"#);
        for (suite, name, mut cases) in [
            (
                Suite::Trees,
                "upstream/tree-construction/scratch.dat",
                tree::run(tree_source, false).unwrap(),
            ),
            (
                Suite::Tokens,
                "upstream/tokenizer/scratch.test",
                tokens::run(&token_source).unwrap(),
            ),
        ] {
            index_repeats(&mut cases).unwrap();
            run.files.push(SuiteFile {
                suite,
                name: name.into(),
                cases,
            });
        }
        run
    }

    #[test]
    fn a_prepended_pass_cannot_hide_broken_upstream_results_in_any_table() {
        let good = scratch(TREE, TOKEN);
        let extra_tree = TREE.replace('x', "y");
        let extra_token = TOKEN.replace('x', "y");
        let broken_tree = TREE
            .replace("#errors\n", "#errors\nwrong\n")
            .replace("| \"x\"", "| \"wrong\"");
        let broken_token = r#"{"input":"x","output":[],"errors":[{"code":"wrong","line":1,"col":1}]}"#;
        let shifted = scratch(&format!("{extra_tree}{TREE}"), &format!("{extra_token},{TOKEN}"));
        let broken = scratch(
            &format!("{extra_tree}{broken_tree}"),
            &format!("{extra_token},{broken_token}"),
        );
        for (suite, errors, table) in TABLES {
            let original = good.results(suite, errors);
            let (id, row) = original.first_key_value().unwrap();
            assert_eq!(row.outcome, &Outcome::Pass);
            let baseline = format!("pass\t{id}\t{}", row.label);

            let moved = shifted.results(suite, errors);
            assert_ne!(moved[id].label, row.label);
            assert_eq!(check(&baseline, &moved, &BTreeSet::new()).unwrap().len(), 1);
            let message = check(&baseline, &broken.results(suite, errors), &BTreeSet::new()).unwrap_err();
            assert!(
                message.contains(id) && message.contains("pass -> fail"),
                "{table}: {message}"
            );
        }
    }

    #[test]
    fn lost_coverage_and_failed_newly_runnable_cases_are_regressions() {
        let broken = scratch(&TREE.replace("| \"x\"", "| \"y\""), TOKEN);
        let actual = broken.results(Suite::Trees, false);
        let (id, row) = actual.first_key_value().unwrap();
        assert!(matches!(row.outcome, Outcome::Fail(_)));
        let unavailable = BTreeSet::new();
        let message = check(&format!("skip\t{id}\t1"), &actual, &unavailable).unwrap_err();
        assert!(message.contains("skip -> fail"), "{message}");

        let reason = Outcome::Skip("no script engine (D13)".into());
        let skipped = BTreeMap::from([(
            id.clone(),
            Observation {
                label: row.label,
                outcome: &reason,
            },
        )]);
        for status in ["pass", "fail"] {
            let message = check(&format!("{status}\t{id}\t1"), &skipped, &unavailable).unwrap_err();
            assert!(message.contains(&format!("{status} -> skip")), "{message}");
        }
    }

    #[test]
    fn improvements_and_discovery_remain_visible() {
        let expected = "fail\ta\t1\nskip\tb\t2\npass\tc\t3\n";
        let fail = Outcome::Fail("different tokens".into());
        let actual = BTreeMap::from([
            (
                "a".into(),
                Observation {
                    label: "1",
                    outcome: &Outcome::Pass,
                },
            ),
            (
                "b".into(),
                Observation {
                    label: "2",
                    outcome: &Outcome::Pass,
                },
            ),
            (
                "c".into(),
                Observation {
                    label: "3",
                    outcome: &Outcome::Pass,
                },
            ),
            (
                "d".into(),
                Observation {
                    label: "4",
                    outcome: &fail,
                },
            ),
        ]);
        let messages = check(expected, &actual, &BTreeSet::new()).unwrap();
        assert_eq!(messages.len(), 3);
        assert!(messages[0].contains("new pass a"));
        assert!(messages[1].contains("new pass b"));
        assert!(messages[2].contains("unbaselined -> fail"));
    }

    #[test]
    fn a_missing_suite_does_not_excuse_a_vanished_case_in_an_available_suite() {
        let baseline = "pass\tupstream/tree-construction/a.dat#x\t1\nfail\tlocal/tree-construction/b.dat#y\t2";
        let actual = BTreeMap::new();
        let unavailable = BTreeSet::from(["upstream/tree-construction/".into()]);
        let message = check(baseline, &actual, &unavailable).unwrap_err();
        assert_eq!(message, "missing case local/tree-construction/b.dat#y (expected fail)");
    }

    #[test]
    fn malformed_and_duplicate_baseline_rows_are_errors() {
        for invalid in [
            "passed\ta\t1",
            "pass a",
            "pass\t",
            "pass\ta",
            "pass\ta\t",
            "pass\ta\tb\tc",
            "pass\ta\t1\nfail\ta\t2",
        ] {
            assert!(read_expected(invalid).is_err(), "{invalid:?}");
        }
        let baseline = read_expected("# status and case id and label\r\n\r\npass\ta\t1\r\n").unwrap();
        assert_eq!(baseline.get("a"), Some(&"pass"));
    }
}
