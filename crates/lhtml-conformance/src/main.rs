//! Offline parser conformance runner. Fixtures and upstream results have separate IDs.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sha2::{Digest, Sha256};

#[cfg(test)]
mod ratchet;
mod report;
mod tokens;
mod tree;

const CRATE_DIR: &str = env!("CARGO_MANIFEST_DIR");

#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    Pass,
    Fail(String),
    Skip(String),
}

impl Outcome {
    fn status(&self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail(_) => "fail",
            Self::Skip(_) => "skip",
        }
    }

    fn detail(&self) -> &str {
        match self {
            Self::Pass => "",
            Self::Fail(reason) | Self::Skip(reason) => reason,
        }
    }
}

struct Case {
    id: String,
    label: String,
    output: Outcome,
    errors: Outcome,
}

// Hash the defining fields in a fixed order. Frame each UTF-8 string so neither
// concatenation nor an absent vs empty optional field can alias another input.
fn case_id(fields: &[Option<&str>]) -> String {
    let mut digest = Sha256::new();
    for field in fields {
        match field {
            Some(value) => {
                digest.update([1]);
                digest.update((value.len() as u64).to_be_bytes());
                digest.update(value.as_bytes());
            }
            None => digest.update([0]),
        }
    }
    format!("{:x}", digest.finalize())
}

// Both upstream suites repeat identical inputs within individual files. Preserve
// their multiplicity, but never bind a pass to a different duplicate's failure.
fn index_repeats(cases: &mut [Case]) -> Result<(), String> {
    let mut seen = BTreeMap::new();
    for index in 0..cases.len() {
        let case = &cases[index];
        let (first_index, count) = seen.entry(case.id.clone()).or_insert((index, 0));
        *count += 1;
        if *count > 1 {
            let first = &cases[*first_index];
            if first.output != case.output || first.errors != case.errors {
                return Err(format!(
                    "identical input {} has conflicting results at labels {} and {}",
                    case.id, first.label, case.label
                ));
            }
            cases[index].id = format!("{}~{count}", case.id);
        }
    }
    Ok(())
}

struct Observation<'a> {
    label: &'a str,
    outcome: &'a Outcome,
}

type Results<'a> = BTreeMap<String, Observation<'a>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Suite {
    Trees,
    Tokens,
}

impl Suite {
    fn dir(self) -> &'static str {
        match self {
            Self::Trees => "tree-construction",
            Self::Tokens => "tokenizer",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Trees => "dat",
            Self::Tokens => "test",
        }
    }
}

struct SuiteFile {
    suite: Suite,
    name: String,
    cases: Vec<Case>,
}

struct NotRun {
    suite: Suite,
    reason: &'static str,
}

#[derive(Default)]
struct Run {
    files: Vec<SuiteFile>,
    not_run: Vec<NotRun>,
    unavailable: BTreeSet<String>,
}

const TABLES: [(Suite, bool, &str); 4] = [
    (Suite::Trees, false, "trees"),
    (Suite::Trees, true, "tree-errors"),
    (Suite::Tokens, false, "tokens"),
    (Suite::Tokens, true, "tokenizer-errors"),
];

fn upstream_dir() -> Option<PathBuf> {
    env::var_os("LHTML_HTML5LIB_TESTS")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

// Some tree suites have nested directories. Sort paths for identical tables across platforms.
fn discover(dir: &Path, suite: Suite, paths: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            discover(&path, suite, paths)?;
        } else if path.extension().is_some_and(|e| e == suite.extension()) {
            paths.push(path);
        }
    }
    Ok(())
}

impl Run {
    fn collect(local: &Path, upstream: Option<&Path>) -> Result<Self, String> {
        let mut run = Self::default();
        for suite in [Suite::Trees, Suite::Tokens] {
            if !run.load(local, "local", suite)? {
                return Err(format!("missing local {} fixtures", suite.dir()));
            }
            let reason = match upstream {
                None => "LHTML_HTML5LIB_TESTS unset or empty",
                Some(root) if !root.try_exists().map_err(|e| e.to_string())? => "corpus directory missing",
                Some(root) => {
                    if run.load(root, "upstream", suite)? {
                        continue;
                    }
                    run.not_run.push(NotRun {
                        suite,
                        reason: "suite directory or files missing",
                    });
                    // The supplied corpus can be checked against any recorded case IDs.
                    continue;
                }
            };
            run.not_run.push(NotRun { suite, reason });
            run.unavailable.insert(format!("upstream/{}/", suite.dir()));
        }
        Ok(run)
    }

    fn load(&mut self, root: &Path, origin: &str, suite: Suite) -> Result<bool, String> {
        let dir = root.join(suite.dir());
        if !dir.try_exists().map_err(|e| format!("{}: {e}", dir.display()))? {
            return Ok(false);
        }
        let mut paths = Vec::new();
        discover(&dir, suite, &mut paths).map_err(|e| format!("{}: {e}", dir.display()))?;
        paths.sort();
        let found = !paths.is_empty();
        for path in paths {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .ok_or("non-UTF-8 suite filename")?;
            let name = format!("{origin}/{}", relative.replace(std::path::MAIN_SEPARATOR, "/"));
            let source = read(&path)?;
            let mut cases = match suite {
                Suite::Trees => tree::run(&source, path.starts_with(dir.join("scripted"))),
                Suite::Tokens => tokens::run(&source),
            }
            .map_err(|e| format!("{name}: {e}"))?;
            if cases.is_empty() {
                return Err(format!("{name}: no cases"));
            }
            index_repeats(&mut cases).map_err(|e| format!("{name}: {e}"))?;
            self.files.push(SuiteFile { suite, name, cases });
        }
        Ok(found)
    }

    fn results(&self, suite: Suite, errors: bool) -> Results<'_> {
        let mut results = BTreeMap::new();
        for file in self.files.iter().filter(|file| file.suite == suite) {
            for case in &file.cases {
                results.insert(
                    format!("{}#{}", file.name, case.id),
                    Observation {
                        label: &case.label,
                        outcome: if errors { &case.errors } else { &case.output },
                    },
                );
            }
        }
        results
    }
}

fn execute() -> Result<(), String> {
    if env::args().skip(1).ne(["report"]) {
        return Err("usage: cargo run -p lhtml-conformance -- report".into());
    }
    let upstream = upstream_dir();
    let run = Run::collect(&Path::new(CRATE_DIR).join("fixtures"), upstream.as_deref())?;
    report::write(&run, upstream.as_deref())
}

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn hash_frames_field_boundaries_and_optional_values() {
        assert_ne!(case_id(&[Some("a"), Some("bc")]), case_id(&[Some("ab"), Some("c")]));
        assert_ne!(case_id(&[None]), case_id(&[Some("")]));
        assert_ne!(case_id(&[None, Some("")]), case_id(&[Some(""), None]));
    }

    #[test]
    fn repeats_retain_multiplicity_and_conflicting_duplicate_oracles_are_rejected() {
        const CASE: &str = "#data\nx\n#errors\n#document-fragment\ndiv\n#document\n| \"x\"\n";
        let mut repeated = tree::run(&CASE.repeat(2), false).unwrap();
        index_repeats(&mut repeated).unwrap();
        assert_eq!(repeated[1].id, format!("{}~2", repeated[0].id));
        let different = CASE.replace('x', "z");
        let mut shifted = tree::run(&format!("{different}{CASE}{different}{CASE}"), false).unwrap();
        index_repeats(&mut shifted).unwrap();
        assert_eq!(shifted[1].id, repeated[0].id);
        assert_eq!(shifted[3].id, repeated[1].id);
        let wrong_dump = CASE.replace("| \"x\"", "| \"other\"");
        let wrong_errors = CASE.replace("#errors\n", "#errors\nwrong\n");
        for changed in [wrong_dump, wrong_errors] {
            for source in [format!("{CASE}{changed}"), format!("{changed}{CASE}")] {
                let mut conflicting = tree::run(&source, false).unwrap();
                let reason = index_repeats(&mut conflicting).unwrap_err();
                assert!(reason.contains("conflicting results at labels 1 and 2"), "{reason}");
            }
        }
    }

    #[test]
    fn conformance_ratchet() -> Result<(), String> {
        let dir = Path::new(CRATE_DIR);
        let run = Run::collect(&dir.join("fixtures"), upstream_dir().as_deref())?;
        // libtest normally captures println! on success. Surface unavailable suites and new passes.
        let mut out = std::io::stderr().lock();
        for missing in &run.not_run {
            writeln!(
                out,
                "upstream/{} (output and errors): not run ({})",
                missing.suite.dir(),
                missing.reason
            )
            .unwrap();
        }
        let mut regressions = Vec::new();
        for (suite, errors, table) in TABLES {
            let expected = read(&dir.join("expected").join(format!("{table}.tsv")))?;
            let actual = run.results(suite, errors);
            match ratchet::check(&expected, &actual, &run.unavailable) {
                Ok(messages) => {
                    for message in messages {
                        writeln!(out, "{table}: {message}").unwrap();
                    }
                }
                Err(message) => regressions.push(format!("{table}: {message}")),
            }
        }
        if regressions.is_empty() {
            Ok(())
        } else {
            Err(regressions.join("\n"))
        }
    }

    #[test]
    fn an_absent_corpus_cannot_supply_passing_results() {
        let fixtures = Path::new(CRATE_DIR).join("fixtures");
        let run = Run::collect(&fixtures, None).unwrap();
        assert_eq!(run.not_run.len(), 2);
        assert!(run.files.iter().all(|file| file.name.starts_with("local/")));
        let supplied = Run::collect(&fixtures, Some(&fixtures)).unwrap();
        assert!(supplied.not_run.is_empty());
        assert_eq!(supplied.files.len(), 2 * run.files.len());
    }
}
