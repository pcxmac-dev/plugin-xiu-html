//! Offline parser conformance runner. Fixtures and upstream results have separate IDs.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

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
    output: Outcome,
    errors: Outcome,
}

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
            let cases = match suite {
                Suite::Trees => tree::run(&source, path.starts_with(dir.join("scripted"))),
                Suite::Tokens => tokens::run(&source),
            }
            .map_err(|e| format!("{name}: {e}"))?;
            if cases.is_empty() {
                return Err(format!("{name}: no cases"));
            }
            let mut ids = BTreeSet::new();
            for case in &cases {
                if !ids.insert(&case.id) {
                    return Err(format!("{name}: duplicate case {}", case.id));
                }
            }
            self.files.push(SuiteFile { suite, name, cases });
        }
        Ok(found)
    }

    fn results(&self, suite: Suite, errors: bool) -> BTreeMap<String, Outcome> {
        let mut results = BTreeMap::new();
        for file in self.files.iter().filter(|file| file.suite == suite) {
            for case in &file.cases {
                let value = if errors { &case.errors } else { &case.output };
                results.insert(format!("{}#{}", file.name, case.id), value.clone());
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
