//! Read html5lib tree-construction sections without trimming the input or the dumped node values.

use std::collections::BTreeMap;

use lhtml_dom::{Namespace, QualName};
use lhtml_parse::{ParseOptions, parse_fragment, parse_str};

use crate::{Case, Outcome};

pub(crate) fn run(source: &str, scripted_directory: bool) -> Result<Vec<Case>, String> {
    let lines: Vec<_> = source.lines().collect();
    let mut blocks = lines.split(|line| *line == "#data");
    if blocks.next().unwrap_or_default().iter().any(|line| !line.is_empty()) {
        return Err("content before #data".into());
    }
    let mut cases = Vec::new();
    for (index, block) in blocks.enumerate() {
        let id = (index + 1).to_string();
        cases.push(run_case(&id, block, scripted_directory).map_err(|reason| format!("case {id}: {reason}"))?);
    }
    if cases.is_empty() {
        return Err("no #data cases".into());
    }
    Ok(cases)
}

fn run_case(id: &str, lines: &[&str], scripted_directory: bool) -> Result<Case, String> {
    let mut sections = BTreeMap::<&str, Vec<&str>>::new();
    let mut section = "#data";
    sections.insert(section, Vec::new());
    for &line in lines {
        match line {
            "#errors" | "#new-errors" | "#document" | "#document-fragment" | "#script-on" | "#script-off" => {
                if sections.insert(line, Vec::new()).is_some() {
                    return Err(format!("duplicate {line}"));
                }
                section = line;
            }
            _ => sections.get_mut(section).unwrap().push(line),
        }
    }
    let data = sections["#data"].join("\n");
    let expected = sections.get("#document").ok_or("missing #document")?.join("\n");
    // A blank line separates test cases and is not part of the dump. A multiline text
    // node ends with a quote, so trimming here preserves newlines *inside* its value.
    let expected = expected.trim_end_matches('\n');
    let context = sections
        .get("#document-fragment")
        .map(|lines| fragment_name(&lines.join("\n")))
        .transpose()?;
    // Measure the requested #errors list. Keep any #new-errors annotations in their
    // own section so they cannot inflate that count or become part of the dump.
    let expected_errors = sections
        .get("#errors")
        .ok_or("missing #errors")?
        .iter()
        .filter(|line| !line.trim().is_empty())
        .count();
    if sections.contains_key("#script-on") && sections.contains_key("#script-off") {
        return Err("conflicting scripting flags".into());
    }
    for flag in ["#script-on", "#script-off"] {
        if sections
            .get(flag)
            .is_some_and(|lines| lines.iter().any(|line| !line.is_empty()))
        {
            return Err(format!("unexpected content under {flag}"));
        }
    }
    let id = id.to_owned();
    if sections.contains_key("#script-on") || (scripted_directory && !sections.contains_key("#script-off")) {
        return Ok(Case {
            id,
            output: Outcome::Skip("no script engine (D13)".into()),
            errors: Outcome::Skip("no script engine (D13)".into()),
        });
    }

    let url = "about:blank".parse().expect("valid static URL");
    let options = ParseOptions::default();
    let (dump, error_count, limit) = if let Some(context) = context {
        let parsed = parse_fragment(context, &data, url, &options);
        (
            parsed.document.dump_children(parsed.root),
            parsed.errors.len() + parsed.errors_dropped,
            parsed.tree_limit,
        )
    } else {
        let parsed = parse_str(&data, url, &options);
        (
            parsed.document.dump(),
            parsed.errors.len() + parsed.errors_dropped,
            parsed.tree_limit,
        )
    };
    if let Some(limit) = limit {
        let reason = format!("tree construction stopped at the {limit:?} limit");
        return Ok(Case {
            id,
            output: Outcome::Fail(reason.clone()),
            errors: Outcome::Fail(reason),
        });
    }
    Ok(Case {
        id,
        output: compare_dump(expected, dump.strip_suffix('\n').unwrap_or(&dump)),
        errors: if expected_errors == error_count {
            Outcome::Pass
        } else {
            Outcome::Fail(format!("expected {expected_errors} errors, got {error_count}"))
        },
    })
}

fn fragment_name(context: &str) -> Result<QualName, String> {
    let words: Vec<_> = context.split_ascii_whitespace().collect();
    match words.as_slice() {
        [local] | ["html", local] => Ok(QualName::html(*local)),
        ["svg", local] => Ok(QualName::new(Namespace::Svg, *local)),
        ["math", local] => Ok(QualName::new(Namespace::MathMl, *local)),
        _ => Err(format!("invalid #document-fragment context {context:?}")),
    }
}

fn compare_dump(expected: &str, actual: &str) -> Outcome {
    if expected == actual {
        return Outcome::Pass;
    }
    let common = expected
        .split('\n')
        .zip(actual.split('\n'))
        .take_while(|(want, got)| want == got)
        .count();
    let want = expected.split('\n').nth(common);
    let got = actual.split('\n').nth(common);
    Outcome::Fail(format!("dump line {}: expected {want:?}, got {got:?}", common + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str) -> Result<Vec<Case>, String> {
        super::run(source, false)
    }

    #[test]
    fn preserves_multiline_input_and_output_and_separates_cases() {
        let first =
            "#data\n left  \n\nright \n\n#errors\n#document-fragment\nspan\n#document\n| \" left  \n\nright \n\"\n";
        let second = "#data\n<mrow/>\n#errors\n#document-fragment\nmath math\n#document\n| <math mrow>\n";
        let source = format!("{first}\n{second}").replace('\n', "\r\n");
        let cases = run(&source).unwrap();
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[0].id, "1");
        assert_eq!(cases[1].id, "2");
        assert!(cases.iter().all(|c| matches!(c.output, Outcome::Pass)));
        assert!(cases.iter().all(|c| matches!(c.errors, Outcome::Pass)));
    }

    #[test]
    fn count_and_tree_are_graded_independently() {
        let source = "#data\nA\n#errors\nunexpected\n#document-fragment\ndiv\n#document\n| \"A\"";
        let cases = run(source).unwrap();
        assert!(matches!(cases[0].output, Outcome::Pass));
        assert!(matches!(cases[0].errors, Outcome::Fail(_)));
        let cases = run(&source
            .replace("#errors\nunexpected", "#errors")
            .replace("| \"A\"", "| \"B\""))
        .unwrap();
        assert!(matches!(cases[0].output, Outcome::Fail(_)));
        assert!(matches!(cases[0].errors, Outcome::Pass));
    }

    #[test]
    fn errors_beyond_parser_retention_still_count() {
        let count = ParseOptions::default().max_errors + 1;
        let data = "</article>".repeat(count);
        let errors = "unmatched end tag\n".repeat(count);
        let source = format!("#data\n{data}\n#errors\n{errors}#document-fragment\ndiv\n#document\n");
        let cases = run(&source).unwrap();
        assert!(matches!(cases[0].errors, Outcome::Pass));
        assert!(matches!(cases[0].output, Outcome::Pass));
    }

    #[test]
    fn scripting_markers_and_malformed_sections() {
        let source = "#data\n\n#errors\n#document-fragment\nsvg svg\n#script-on\n#document\n";
        let cases = run(source).unwrap();
        let implicit = super::run(&source.replace("#script-on\n", ""), true).unwrap();
        assert!(matches!(implicit[0].output, Outcome::Skip(_)));
        let off = super::run(&source.replace("#script-on", "#script-off"), true).unwrap();
        assert!(matches!(off[0].output, Outcome::Pass));
        assert!(matches!(cases[0].output, Outcome::Skip(_)));
        assert!(matches!(cases[0].errors, Outcome::Skip(_)));
        assert!(matches!(
            run(&source.replace("#script-on", "#script-off")).unwrap()[0].output,
            Outcome::Pass
        ));
        for bad in [
            source.replace("#document\n", ""),
            source.replace("#errors\n", ""),
            source.replace("#script-on", "#script-on\n#script-off"),
            source.replace("svg svg", "unknown svg"),
            source.replace("#document\n", "#document\n#document\n"),
            String::new(),
        ] {
            assert!(run(&bad).is_err(), "{bad:?}");
        }
    }
}
