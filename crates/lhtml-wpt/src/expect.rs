//! Checked-in status ratchet, following lhtml-conformance/src/ratchet.rs.
use crate::report::Row;
use std::collections::{BTreeMap, BTreeSet};

pub const BASELINE: &str = include_str!("../expected/css-box-model.tsv");

/// IDs available in CI, independent of this run's classification and discovery.
pub fn sample_ids() -> BTreeSet<String> {
    include_str!("../fixtures/wpt-sample/SOURCES.md")
        .lines()
        .filter_map(|line| line.strip_prefix("- /").map(|id| format!("/{id}")))
        .collect()
}
pub fn header() -> String {
    format!(
        "# WPT {}\n# selection/css-box-model.txt\n# status is checked; reason is a stable code; numbers live in the report\n",
        crate::corpus::PINNED_WPT_REVISION
    )
}

pub fn valid_status(status: &str) -> bool {
    matches!(status, "pass" | "fail" | "unsupported" | "harness" | "error")
}

pub fn read(text: &str) -> Result<BTreeMap<String, (String, String)>, String> {
    let mut rows = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let columns: Vec<_> = line.split('\t').collect();
        let [status, id, reason] = columns.as_slice() else {
            return Err(format!("baseline line {}: expected three tab-separated fields", i + 1));
        };
        if !valid_status(status) || !id.starts_with('/') || id.len() == 1 || reason.trim().is_empty() {
            return Err(format!("invalid baseline line {}", i + 1));
        }
        if rows
            .insert((*id).to_owned(), ((*status).into(), (*reason).into()))
            .is_some()
        {
            return Err(format!("duplicate baseline id {id}"));
        }
    }
    Ok(rows)
}

/// With the external corpus unavailable, only the named sample cases are due.
pub fn check(expected: &str, rows: &[Row], available: Option<&BTreeSet<String>>) -> Result<Vec<String>, String> {
    let baseline = read(expected)?;
    let mut seen = BTreeSet::new();
    let mut notes = Vec::new();
    let mut regressions = Vec::new();
    for row in rows {
        if !valid_status(&row.status) || !seen.insert(&row.id) {
            return Err(format!("invalid or duplicate observed result {}", row.id));
        }
        let old = baseline.get(&row.id).map(|(s, _)| s.as_str());
        if old == Some(&row.status) {
            continue;
        }
        let change = format!(
            "{}: {} -> {} ({})",
            row.id,
            old.unwrap_or("unbaselined"),
            row.status,
            row.reason
        );
        if old.is_some() && row.status != "pass" {
            regressions.push(change)
        } else {
            notes.push(format!("{change}; update the expectations"))
        }
    }
    for id in baseline.keys() {
        if !seen.contains(id) && available.is_none_or(|sample| sample.contains(id)) {
            regressions.push(format!("missing case {id}"));
        }
    }
    if regressions.is_empty() {
        Ok(notes)
    } else {
        notes.extend(regressions);
        Err(notes.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(status: &str) -> Row {
        Row {
            status: status.into(),
            id: "/a".into(),
            reason: "-".into(),
            ..Row::default()
        }
    }

    #[test]
    fn compares_every_status_and_available_id() {
        for old in ["pass", "fail", "unsupported", "harness", "error"] {
            for new in ["pass", "fail", "unsupported", "harness", "error"] {
                let baseline = format!("{old}\t/a\tlabel");
                let result = check(&baseline, &[row(new)], None);
                assert_eq!(result.is_ok(), old == new || new == "pass", "{old} -> {new}");
                if new == "pass" && old != new {
                    assert!(result.unwrap()[0].contains("update the expectations"));
                }
            }
        }
        let baseline = "pass\t/a\t-\nfail\t/b\tfail:==/ref";
        assert!(
            check(baseline, &[row("pass")], None)
                .unwrap_err()
                .contains("missing case /b")
        );
        assert!(check(baseline, &[row("pass")], Some(&BTreeSet::from(["/a".into()]))).is_ok());
        assert!(check("", &[row("error")], None).unwrap()[0].contains("update the expectations"));
    }

    #[test]
    fn rejects_bad_rows_and_duplicates() {
        for bad in [
            "ok\t/a\t-",
            "pass\ta\t-",
            "pass\t/a",
            "pass\t/a\t",
            "pass\t/a\t-\t0",
            "pass\t/a\t-\nfail\t/a\t-",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert!(check("", &[row("pass"), row("pass")], None).is_err());
    }
}
