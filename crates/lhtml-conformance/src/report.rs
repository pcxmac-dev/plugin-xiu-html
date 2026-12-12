use super::{CRATE_DIR, Outcome, Run, TABLES};
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;

const BEGIN: &str = "<!-- BEGIN measured results -->";
const END: &str = "<!-- END measured results -->";

// Only the report command calls Git. An archive may identify its revision explicitly.
fn corpus_git(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(["--no-optional-locks", "-C"])
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| format!("inspect corpus revision: {e}"))?;
    if !output.status.success() {
        return Err("could not identify the revision or changes in the html5lib-tests checkout".into());
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

fn revision(root: Option<&Path>) -> Result<String, String> {
    let Some(root) = root.filter(|path| path.is_dir()) else {
        return Ok("unavailable (no corpus supplied)".into());
    };
    if root.join(".git").exists() {
        let head = corpus_git(root, &["rev-parse", "--verify", "HEAD"])?;
        let changes = corpus_git(
            root,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--",
                "tokenizer",
                "tree-construction",
            ],
        )?;
        let suffix = if changes.is_empty() {
            ""
        } else {
            " (suite files modified)"
        };
        return Ok(format!("{}{suffix}", head.trim()));
    }
    let Some(hash) = std::env::var_os("LHTML_HTML5LIB_REVISION") else {
        return Ok("unknown (archive without a recorded commit)".into());
    };
    let hash = hash.into_string().map_err(|_| "invalid archive commit")?;
    if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("expected a full hexadecimal html5lib-tests commit ID".into());
    }
    Ok(hash)
}

fn tables(run: &Run, revision: &str) -> String {
    let mut text = format!("Upstream html5lib-tests commit: {revision}.\n\n");
    text.push_str(
        "| Suite file | Comparison | Pass | Fail | Skip | Pass / total |\n| --- | --- | ---: | ---: | ---: | ---: |\n",
    );
    for (suite, errors, table) in TABLES {
        for missing in run.not_run.iter().filter(|m| m.suite == suite) {
            writeln!(
                text,
                "| upstream/{} | {table} | — | — | — | not run ({}) |",
                suite.dir(),
                missing.reason
            )
            .unwrap();
        }
        for file in run.files.iter().filter(|f| f.suite == suite) {
            let (mut pass, mut fail, mut skip) = (0, 0, 0);
            for case in &file.cases {
                match if errors { &case.errors } else { &case.output } {
                    Outcome::Pass => pass += 1,
                    Outcome::Fail(_) => fail += 1,
                    Outcome::Skip(_) => skip += 1,
                }
            }
            let rate = 100.0 * f64::from(pass) / file.cases.len() as f64;
            writeln!(
                text,
                "| {} | {table} | {pass} | {fail} | {skip} | {rate:.1}% |",
                file.name.replace('|', "\\|")
            )
            .unwrap();
        }
    }
    text
}

fn replace_tables(doc: &str, tables: &str) -> Result<String, String> {
    let (before, rest) = doc.split_once(BEGIN).ok_or("CONFORMANCE.md missing start of results")?;
    let (_, after) = rest.split_once(END).ok_or("CONFORMANCE.md missing end of results")?;
    Ok(format!("{before}{BEGIN}\n\n{tables}\n{END}{after}"))
}

pub(super) fn write(run: &Run, upstream: Option<&Path>) -> Result<(), String> {
    let workspace = Path::new(CRATE_DIR).parent().unwrap().parent().unwrap();
    let doc = workspace.join("CONFORMANCE.md");
    let text = tables(run, &revision(upstream)?);
    let updated = replace_tables(&super::read(&doc)?, &text)?;
    let dir = workspace.join("target/lhtml-conformance");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut differences = String::new();
    for (suite, errors, table) in TABLES {
        let mut observed = String::from("# status\tcase-id\tlabel\n");
        for (id, result) in run.results(suite, errors) {
            let outcome = result.outcome;
            writeln!(observed, "{}\t{id}\t{}", outcome.status(), result.label).unwrap();
            if !matches!(outcome, Outcome::Pass) {
                writeln!(
                    differences,
                    "{table}  {id} (label {})  {}: {}",
                    result.label,
                    outcome.status(),
                    outcome.detail()
                )
                .unwrap();
            }
        }
        fs::write(dir.join(format!("{table}.tsv")), observed).map_err(|e| e.to_string())?;
    }
    fs::write(dir.join("differences.txt"), differences).map_err(|e| e.to_string())?;
    fs::write(doc, updated).map_err(|e| e.to_string())?;
    println!("{text}\nWrote CONFORMANCE.md and observed results in target/lhtml-conformance/.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshing_the_measurement_preserves_the_gap_analysis() {
        let source = format!("heading\n{BEGIN}\nold\n{END}\ngaps\n");
        let updated = replace_tables(&source, "measurements\n").unwrap();
        assert_eq!(updated, format!("heading\n{BEGIN}\n\nmeasurements\n\n{END}\ngaps\n"));
        assert_eq!(replace_tables(&updated, "measurements\n").unwrap(), updated);
    }
}
